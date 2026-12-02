# WO-064: A client connecting during a change can be left with stale state

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Server WebSocket (initial data) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `server/ws.rs` (confirmed by reading; race window small), during the 500-line split) |
| Reproduction test | `test/websocket-ordering.test.js` - "a client connecting during a burst of changes gets its initial state first, and never an older one after it" |
| Related | - |

## Feature
Server WebSocket (initial data).

## Problem
The initial messages are built under the lock but sent after it is released (`server/ws/mod.rs:115`), while the client is already on the broadcast list (`:35`). A change broadcast in that window reaches the client first; the older initial `cues-updated` then overwrites it.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Send the initial data before adding the client to the broadcast list, or under the same lock. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: root cause confirmed, slightly wider than described: before the fix
  `server/ws/mod.rs:35` added the client to the broadcast set first; `:73` built the
  initial messages under the core lock; `:115` sent them after the lock was
  released. So (a) every change made while the new client waited for the lock was
  broadcast to it before its initial data (harmless but out of order), and (b) a
  change broadcast between releasing the lock and sending the initial data reached
  the client first, and the older initial `cues-updated` then overwrote it.
- 2026-12-02: reproduced in `test/websocket-ordering.test.js` - "a client connecting
  during a burst of changes gets its initial state first, and never an older one
  after it": one client sends 1500 `update_cue` renames in batches over about a
  second while 25 clients connect one after another; each joining client's first
  message must be the initial `cues-updated`, and the cue name it believes in
  (initial list, then broadcasts) must never go back. With WO-063 fixed and this
  not, it failed on every run ("client 1: the first message was cue_update, not
  the initial cue list"); with the first-message assertion disabled, the stale
  overwrite itself showed in 1 of 3 runs ("client 18: the cue went back from
  seq-1095 to seq-1094 (message 1 of 811)" - a broadcast, then the older initial
  list). Also added "a client that connects after the changes starts from the
  latest state" (passes before and after; guards the plain case). Run unmarked
  against the unfixed build, fixed in the same session, so never committed with a
  `todo`.
- 2026-12-02: fixed in `rust/app/src/server/ws/mod.rs`: `join()` (`:74`) builds the
  initial messages (`initial_data()`, `:86`, the old `send_initial_data` body),
  queues them on the client's channel and only then adds the client to the
  broadcast set, all inside one `op()` - i.e. under the core lock. Every broadcast
  is made under that lock (`Core::settle`, `server/mod.rs:72`, run by `op()`), so a
  change is either in the initial data or broadcast after it, and the writer task
  sends the channel in order. Anything the engine reports during that `op()` (its
  `settle`) is broadcast after the initial data, which is the right order too.
  The only broadcast not made under the lock is a client's own
  `playback-time-update` relayed to everyone (`ws/mod.rs`, `"playback-time-update"`
  arm) - a transient time display, not state, so it is left as it is.
- 2026-12-02: results: the new test passes (3 runs); `test/websocket-protocol.test.js`,
  `test/companion-protocol.test.js`, `test/remote-api.test.js` pass; cargo fmt,
  clippy, `cargo test --release` pass; replay 167/167.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
