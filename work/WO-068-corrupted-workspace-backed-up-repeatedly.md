# WO-068: A corrupted project file is copied into backups on every project listing

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Projects (workspaces, backups) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `core/cues.rs` (confirmed by reading), during the 500-line split) |
| Reproduction test | `test/projects-restart.test.js` - "a project file that is not valid JSON is moved aside once, not copied on every listing"; `rust/app/src/core/cues/tests.rs` - `a_corrupted_project_file_is_moved_aside_once`, `corrupted_copies_do_not_push_good_backups_out` |
| Related | - |

## Feature
Projects (workspaces, backups).

## Problem
`core/cues/workspaces.rs:331` (`get_all_workspaces`): a file that fails to parse is copied to `backups/corrupted_<ms>_<file>` but left in place; `GET /api/workspaces`, `list_projects` and `initialize` all call it, so each call adds a copy. `prune_backups` (`core/cues/workspace_files.rs:43`) only runs on a normal save; it sorts by name, so `corrupted_...` names sort after the timestamp names and count toward the limit without being removed. Inherited from the Node original.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Move the corrupted file out of the workspaces directory once (or back it up once), and prune corrupted copies. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. Root cause confirmed: `get_all_workspaces`
  (`core/cues/workspaces.rs:325-334` before the fix) copied a file that failed to parse (or
  parsed to `null`) to `backups/corrupted_<ms>_<file>` and left it in `workspaces/`, so every
  listing (`GET /api/workspaces`, `list_projects`, start-up) added a copy. `prune_backups`
  (`core/cues/workspace_files.rs:43-55`) counted those copies with the save backups and sorted by
  name, so the `corrupted_...` names (after the ISO-time names) were never removed and pushed a
  project's real backups out: with 20 corrupted copies of a project file, every save's backup was
  deleted at once. Tests written first and run against the unfixed code: the smoke test failed
  ("the corrupted file is no longer among the projects"), the Rust tests failed (file still
  there; 0 good backups kept, expected 1; 0 of 3 save backups kept).
- 2026-12-02: fixed.
  - `core/cues/workspaces.rs`: `get_all_workspaces` reads each file through a new `list_entry`,
    which tells a corrupted file (invalid JSON, `null`) apart from one that can't be read
    (`Unlisted`). A corrupted file is moved aside once; an unreadable one is logged and left
    alone (it may be a passing I/O error - it used to be "backed up" too).
  - `core/cues/workspace_files.rs`: new `set_aside_corrupted` moves the file (`nfs::move_path`,
    no overwrite) to `backups/corrupted_<ms>_<file>` - the same name the copies had - logs it,
    and prunes; if the move fails it is logged and nothing is copied. `prune_backups` now
    partitions a file's backups into save backups and corrupted copies and keeps the newest
    `BACKUPS_PER_PROJECT` (20) of each separately, so corrupted copies (including the many an
    older version left behind) can't push good backups out, and are themselves bounded.
  - `core/cues/mod.rs`: `CORRUPTED_PREFIX` constant.
- 2026-12-02: tests. `test/projects-restart.test.js` - "a project file that is not valid JSON is
  moved aside once, not copied on every listing" (start-up plus 3 x `GET /api/workspaces` and
  `GET /api/projects`: the file is gone from `workspaces/`, exactly one copy, byte-identical).
  `rust/app/src/core/cues/tests.rs` - `a_corrupted_project_file_is_moved_aside_once`,
  `corrupted_copies_do_not_push_good_backups_out`, `corrupted_copies_are_pruned_on_their_own`.
  All pass; `projects.test.js` "autosave keeps only the newest 20 backups per project" still
  passes.
- 2026-12-02: verified. In `rust/app`: `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings` clean; `cargo test --release` all pass (60 lib tests). `npm run build`, then
  `test/projects-restart.test.js`, `test/workspaces.test.js`, `test/projects.test.js` (42/42) and
  `test/cue-properties`, `stop-and-fade`, `playlist-advance`, `legacy-spotify-cues`,
  `cue-type-change`, `smoke` (79/79) pass. Recorded HTTP replay: 166/167 - only 1002-remote-info
  fails, which is WO-089 and unrelated; no recorded case changed.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
