# WO-082: The tray's "Restart Server" does nothing after the supervisor has given up

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Tray app (server supervisor) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `supervisor.rs` (confirmed by reading), during the 500-line split) |
| Reproduction test | `rust/tray/src/supervisor/tests/restart.rs` - "restart_server_starts_the_server_again_after_the_supervisor_gave_up" (Unix), "restart_server_starts_the_server_after_it_failed_to_spawn" |
| Related | - |

## Feature
Tray app (server supervisor).

## Problem
`rust/tray/src/supervisor/mod.rs:147-154`: `set_port` restarts only when `running || child.is_some()`. After the "GaveUp" notice, or when the server binary failed to spawn, neither is true, and the menu item (`main.rs` `restart_server` -> `set_port`) only stores the port.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Restart Server always (re)starts the server. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: root cause confirmed: `Supervisor::set_port` (`rust/tray/src/supervisor/mod.rs:147-163`
  before the fix) restarted only when `st.running || st.child.is_some()`. After the GaveUp
  notice (`exit.rs` `restart_after_crash`) or a failed spawn (`spawn.rs` `spawn`, `Err` arm)
  both are false, so Restart Server (`main.rs:179-183` `restart_server` -> `set_port`) only
  stored the port. `restart_attempts` also stayed at 3 after GaveUp.
- 2026-12-02: reproduced. The supervisor's waits are now injectable for tests (`Timing` in
  `supervisor/mod.rs`: start window, start poll, crash backoff, Restart Server's pause; the
  defaults are the old constants). Two tests, run `#[ignore]`d first, both failed on
  "timed out waiting: running":
  - "restart_server_starts_the_server_again_after_the_supervisor_gave_up" (Unix): a script
    standing in for the server exits 1 until GaveUp, is then changed to `exec` the real server,
    and Restart Server is picked.
  - "restart_server_starts_the_server_after_it_failed_to_spawn": the server binary is missing
    at start, then copied in before Restart Server.
- 2026-12-02: fixed. `set_port` is now `Supervisor::restart(port)` (`supervisor/mod.rs:196`),
  called by `main.rs` `restart_server`: it stops our server first only when there is one
  (running or starting), then always resets `restart_attempts` and starts; it does nothing
  after shutdown. `Inner::start` (`spawn.rs:17-33`) now also returns when a start is already
  under way (`starting`, set there under the lock), so Restart Server during a crash restart's
  backoff, or two quick clicks, spawn one server, not two.
- 2026-12-02: tests: the two above, un-ignored, pass; added
  "restart_server_restarts_a_running_server_on_the_port_in_the_config" (the stop-then-start
  branch: new port from the config, old port freed). Tray tests moved to
  `supervisor/tests/` (`mod.rs`, `restart.rs`, `log_rotation.rs`) to stay under 500 lines.
  `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --release`
  in `rust/tray`: see the results entry below.
- 2026-12-02: results in `rust/tray` (server built with `npm run build`, sidecar staged):
  `cargo fmt --check` clean, `cargo clippy --all-targets -- -D warnings` clean,
  `cargo test --release` 15 passed, 0 failed, 0 ignored (9 before + 6 new for WO-082, WO-083,
  WO-085). The Windows `cfg` paths were not checked: no Windows target is installed here.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
