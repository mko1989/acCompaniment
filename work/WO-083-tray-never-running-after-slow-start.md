# WO-083: The tray never shows "running" when the server takes over 60 s to start

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Tray app (server supervisor) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `supervisor.rs` (confirmed by reading), during the 500-line split) |
| Reproduction test | `rust/tray/src/supervisor/tests/restart.rs` - "a_server_that_answers_after_the_start_window_is_shown_running" (Unix) |
| Related | - |

## Feature
Tray app (server supervisor).

## Problem
`rust/tray/src/supervisor/spawn.rs:176-186`: after the 60 s window `starting = false` and `TakingTooLong` is sent; there is no later health check, so `running` stays false while the server works - though the notice says it "may still finish starting".

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Keep polling health (at a slower rate) after the window. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: root cause confirmed: `Inner::wait_ready` (`rust/tray/src/supervisor/spawn.rs:148-188`
  before the fix) polled health every 500 ms until the 60 s deadline, then set
  `starting = false`, sent TakingTooLong and returned. Nothing else sets `running` for a server
  we spawned, so one that answered later stayed "Server Stopped" (Open Browser UI disabled)
  until it exited.
- 2026-12-02: reproduced with the window injectable (`Timing`, see WO-082): a script that
  sleeps 1 s and then `exec`s the real server, with a 300 ms window. Run `#[ignore]`d, it got
  the TakingTooLong notice and then failed on "timed out waiting: running".
- 2026-12-02: fixed. `wait_ready` (`spawn.rs:152`) probes every `ready_poll` (500 ms) for
  `ready_timeout` (60 s); then, after telling the user once (unchanged: `starting = false`,
  TakingTooLong), every `slow_poll` (5 s, new in `Timing`) until the server answers - then
  `running`, as within the window - or stops being ours to watch. That is `State::watching`
  (`mod.rs:136`): same generation, child alive, not shutting down. It waits between probes on
  the state's condvar (`Inner::wait_watching`, `spawn.rs:199`, `wait_timeout_while`), which
  every state change notifies, so the poller ends at once when the server exits, is stopped or
  restarted (new generation) or the supervisor shuts down; `Drop for Supervisor` now notifies
  too. The module doc says health is probed only while starting.
- 2026-12-02: tests: the reproduction test, un-ignored, passes; added
  "the_health_poller_ends_when_a_slow_server_is_restarted_or_stopped" (Unix): a server that
  never answers, a one-minute slow poll; after a Restart Server and a shutdown every
  supervisor thread has ended within 5 s (checked by the `Arc` count of the shared state).
  Checked that it catches a leak: with the condvar wait replaced by a plain sleep it fails on
  "timed out waiting: the supervisor's threads to end".
- 2026-12-02: results in `rust/tray` (server built with `npm run build`, sidecar staged):
  `cargo fmt --check` clean, `cargo clippy --all-targets -- -D warnings` clean,
  `cargo test --release` 15 passed, 0 failed, 0 ignored (9 before + 6 new for WO-082, WO-083,
  WO-085). The Windows `cfg` paths were not checked: no Windows target is installed here.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
