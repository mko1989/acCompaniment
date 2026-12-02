# WO-063: WebSocket messages from one client can be handled out of order

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Server WebSocket (UI, remote, Companion) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `server/ws.rs` (confirmed by reading; checked by Claude), during the 500-line split) |
| Reproduction test | `test/websocket-ordering.test.js` - "a burst of update_cue from one client is applied in the order it was sent", "an invoke sent after an event sees that event's effect" |
| Related | - |

## Feature
Server WebSocket (UI, remote, Companion).

## Problem
`server/ws/mod.rs:60` spawns a task per incoming message; each races for the core lock. The Node server handled one client's messages in arrival order. A fast `stop_cue` then `trigger_cue` from Companion, or a burst of `update_cue` from a volume slider, can be applied in another order - the last value sent may not be the one that sticks.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Handle one connection's messages in order (one task per connection, or a per-connection queue). Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: root cause confirmed: `server/ws/mod.rs:60` (before the fix) did
  `tokio::spawn(async move { handle_message(..) })` for every incoming message, so
  each message became its own task; each `op()` then runs on a blocking thread and
  they race for the core `Mutex` (not fair), so they are applied in whatever order
  the threads get the lock.
- 2026-12-02: reproduced in `test/websocket-ordering.test.js` (new file):
  - "a burst of update_cue from one client is applied in the order it was sent" -
    300 `update_cue` renames (`seq-0000`..`seq-0299`) sent without waiting; checks
    the last one sticks (REST read) and that the sender's `cue_update` /
    `cues-updated` broadcasts never go back. Before the fix it failed on every run
    (e.g. "the cue went back from seq-0007 to seq-0006").
  - "an invoke sent after an event sees that event's effect" - 50 pairs of
    `update_cue` + `get-cues` invoke; each `get-cues` must read the rename sent just
    before it. Before the fix: "get-cues sent after update 2 read seq-0003".
  Both were run unmarked against the unfixed build to confirm the failure, then
  the fix went in in the same session, so they were never committed with a `todo`.
- 2026-12-02: fixed in `rust/app/src/server/ws/mod.rs`: the connection's read loop
  now awaits `handle_message` itself (`:59`) instead of spawning a task, so one
  connection's messages are handled one at a time, in arrival order. Each
  connection already runs in its own task (axum's upgrade), so a slow message only
  holds up its own client; other connections are unaffected. Replies and broadcasts
  are unchanged (same handler, same writer task). The module doc says so. While a
  message is being handled the socket isn't read, so a ping is answered after it -
  every handler is one short `op()` under the core lock, which serialized them
  anyway. (Node started handlers in arrival order but let their `await`s
  interleave; handling them strictly one after another is the stronger, intended
  guarantee.)
- 2026-12-02: results: both tests pass (3 runs each); `test/websocket-protocol.test.js`,
  `test/companion-protocol.test.js`, `test/remote-api.test.js` pass; cargo fmt,
  clippy, `cargo test --release` pass; replay 167/167.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
