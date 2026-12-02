# WO-071: `PUT /api/workspaces/:id` on the open project can lose recent edits and leaves the engine out of sync

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Projects API |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `core/cues.rs` (confirmed by reading), during the 500-line split) |
| Reproduction test | `test/workspaces.test.js` - "PUT on the open project keeps a cue edit made just before it, and tells the clients", "PUT with new cues on the open project sends them to the clients" |
| Related | - |

## Feature
Projects API.

## Problem
`core/cues/workspaces.rs:235` (`update_workspace_by_id`, called straight from the route, not through `CueManager`) reads the workspace from disk and replaces the in-memory workspace and cues. An edit less than 300 ms old (still in the debounced save) is overwritten; no `cues_update`/`workspace_update` is broadcast; `cue_states`/`shuffle_orders` aren't reset.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Flush the pending save first and go through `CueManager` (broadcast, reset state) - or edit the in-memory workspace when it's the open one. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. Root cause confirmed: the route (`server/routes/workspaces.rs:126`)
  called `CueDataManager::update_workspace_by_id` (`core/cues/workspaces.rs:235`) directly. It
  reads the project from disk, so for the open project an edit still in the 300 ms debounced
  save was replaced by the older disk copy (in memory too, `set_current_shared`), and nothing was
  broadcast or reset. Against the unfixed binary the first smoke test got the cue name
  "Before the PUT" instead of "Edited just now", the second got no `cues-updated`.
- 2026-12-02: fixed.
  - `core/cue_engine/projects.rs`: new `CueManager::update_project_by_id`. For another project
    it is `update_workspace_by_id` as before. For the open project it first flushes a pending
    debounced save (if that save fails it returns the failure and changes nothing, rather than
    dropping the edits), then updates the file and the project in memory, broadcasts
    `workspace-updated` (the UI only updates the name for the same project id), and - when the
    update has a new cue list - stops every cue and forgets their live state (`cue_states`,
    `playing_cues`, `shuffle_orders`, `queued_next`), as opening a project does, and broadcasts
    the cues. That reset is now one helper, `reset_playback_state`, which `switch_project` uses
    too. A name/description/layout-only update leaves playback alone.
  - `server/routes/workspaces.rs`: `PUT /api/workspaces/:id` calls `c.cm.update_project_by_id`.
    Responses are unchanged.
- 2026-12-02: tests. `test/workspaces.test.js`: "PUT on the open project keeps a cue edit made
  just before it, and tells the clients" and "PUT with new cues on the open project sends them to
  the clients". `rust/app/src/core/cue_engine/tests.rs` (on a new test-only `test_support.rs`:
  a silent engine and a recording broadcaster): `updating_the_open_project_keeps_a_pending_edit`,
  `new_cues_for_the_open_project_reset_the_cues_live_state`,
  `updating_another_project_leaves_the_open_one_alone`. All pass.
- 2026-12-02: verified. In `rust/app`: `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings` clean; `cargo test --release` all pass (60 lib tests). `npm run build`, then
  `test/projects-restart.test.js`, `test/workspaces.test.js`, `test/projects.test.js` (42/42) and
  `test/cue-properties`, `stop-and-fade`, `playlist-advance`, `legacy-spotify-cues`,
  `cue-type-change`, `smoke` (79/79) pass. Recorded HTTP replay: 166/167 - only 1002-remote-info
  fails, which is WO-089 and unrelated; no recorded case changed.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
