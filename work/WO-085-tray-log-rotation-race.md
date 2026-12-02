# WO-085: The tray's server log rotation can lose the rotated log

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Tray app (server log) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `supervisor.rs` (suspected), during the 500-line split) |
| Reproduction test | `rust/tray/src/supervisor/tests/log_rotation.rs` - "rotating_the_log_from_several_threads_at_once_keeps_the_rotated_log" |
| Related | - |

## Feature
Tray app (server log).

## Problem
`rust/tray/src/supervisor/server_log.rs:40-46`: the stdout and stderr reader threads both call `append_log`; if both see the file over 5 MB, the second rename can overwrite the rotated `.old` with the fresh small log, losing 5 MB of history.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Rotate under a lock shared by both threads. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: root cause confirmed: `append_log` (`rust/tray/src/supervisor/server_log.rs:40-55`
  before the fix) checked the size, renamed to `.log.old` and appended with no lock. It is
  called from the stdout and stderr reader threads (`spawn.rs` `read_output`), `wait_exit`,
  and the tray's Show Logs. Two callers that both see the log over 5 MB both rename: the
  second moves the fresh log (the first's new lines) over the rotated one, losing up to 5 MB
  of history - and the lines written in between can go with it.
- 2026-12-02: reproduced. The rotation is now `append_rotating(path, text, limit)` with
  `append_log` calling it with the 5 MB limit, so the test can use 64 bytes: 8 threads start
  together (a `Barrier`) on a log just over the limit, 300 rounds; it checks `.log.old` holds
  exactly the old log and the new log has all 8 lines. Run `#[ignore]`d it failed in round 0:
  `.log.old` was "line 6\n".
- 2026-12-02: fixed. `append_rotating` holds a process-wide `static LOG_LOCK: Mutex<()>`
  (`server_log.rs:48-52`) across the size check, rotation and append, so every writer of the
  log in the tray - both reader threads included - rotates and appends one at a time (a
  poisoned lock is still used: the guarded data is `()`).
- 2026-12-02: the reproduction test, un-ignored, passes.
- 2026-12-02: results in `rust/tray` (server built with `npm run build`, sidecar staged):
  `cargo fmt --check` clean, `cargo clippy --all-targets -- -D warnings` clean,
  `cargo test --release` 15 passed, 0 failed, 0 ignored (9 before + 6 new for WO-082, WO-083,
  WO-085). The Windows `cfg` paths were not checked: no Windows target is installed here.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
