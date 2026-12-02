# WO-070: When the last project fails to load at start-up, no project is open and edits are silently lost

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Start-up (reopening the last project) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `core/cue_engine.rs` (confirmed by reading), during the 500-line split) |
| Reproduction test | `test/projects-restart.test.js` - "if the last opened project can't be loaded, start-up opens a new project and keeps edits", "if the last opened project can't be loaded, start-up opens another existing project" |
| Related | - |

## Feature
Start-up (reopening the last project).

## Problem
`core/cue_engine/lifecycle.rs:14-27`: `initialize` ignores the result of `self.cdm.load_workspace(&id)`. If the project is listed but fails `read_workspace` (non-UUID `id`, `null` in `cues`), the app starts with no current workspace and doesn't fall back or create one; cue edits go into memory and every debounced save fails with "No active workspace to save", discarded by `let _ =`.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Fall back to another project or a new one, and surface the error. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. Root cause confirmed: `initialize`
  (`core/cue_engine/lifecycle.rs:14-34` before the fix) picked the last opened project (or the
  most recently changed one) and ignored the result of `self.cdm.load_workspace(&id)`. A listed
  project that fails `read_workspace` (non-UUID `id`; a `null` in `cues`) left no project open.
  Both smoke tests failed against the unfixed binary: `GET /api/projects/current` answered 404
  "No project is open".
- 2026-12-02: fixed in `core/cue_engine/lifecycle.rs`: new `open_startup_project` tries the
  last opened project, then every other listed project, most recently changed first, and opens
  the first that loads; each one that doesn't load is logged to stderr ("Projects: could not
  open project <id>: <error>"). If none loads (or there are none) it creates a new
  "Default Workspace" project - the project the app creates on a first start - and logs that it
  did. The broken project file is left untouched on disk, and `lastOpenedProjectId` isn't
  changed by start-up (as before), so a project that is repaired opens again next time; until
  then each start falls back the same way, to the most recently changed project that loads (the
  one the user worked in), so no further new projects pile up. The normal case (the last opened
  project loads) behaves as before. The failure is surfaced in the server log only: the UI has
  no channel for start-up warnings.
- 2026-12-02: tests in `test/projects-restart.test.js`: "if the last opened project can't be
  loaded, start-up opens a new project and keeps edits" (last opened has `cues: [null]` and is
  the only project: a new project opens, the error is on stderr, a cue added survives a restart,
  the broken file is unchanged) and "if the last opened project can't be loaded, start-up opens
  another existing project" (last opened has id `not-a-uuid`: the other, valid project opens and
  no new one is made). Both pass.
- 2026-12-02: verified. In `rust/app`: `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings` clean; `cargo test --release` all pass (60 lib tests). `npm run build`, then
  `test/projects-restart.test.js`, `test/workspaces.test.js`, `test/projects.test.js` (42/42) and
  `test/cue-properties`, `stop-and-fade`, `playlist-advance`, `legacy-spotify-cues`,
  `cue-type-change`, `smoke` (79/79) pass. Recorded HTTP replay: 166/167 - only 1002-remote-info
  fails, which is WO-089 and unrelated; no recorded case changed.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
