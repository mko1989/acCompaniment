# WO-098: `DELETE /api/workspaces/:id` can delete the open project

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Projects API (old REST routes) |
| Opened | 2026-12-02, by Claude (found by the WO-068..072 fix agent, while fixing WO-060..089) |
| Reproduction test | `test/workspaces.test.js` — deleting the open workspace is rejected and its cues stay saved |
| Related | - |

## Feature
Projects API (old REST routes).

## Problem
`rust/app/src/server/routes/workspaces.rs` (~158) calls `cdm.delete_workspace` directly, skipping the "the open project cannot be deleted" check in `CueManager::delete_project`; afterwards no project is open and edits are silently lost (as in WO-070).

## Proposed solution
Route it through `CueManager::delete_project`. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

- 2026-12-02 — Reproduced through HTTP. The old route returned 200 for deleting the open project. It now uses the same deletion guard as the projects API. The regression checks HTTP 400, the active project ID, and the saved cue after switching away and reopening.

- 2026-12-02 — The full smoke suite passed on macOS, including deletion of both open and inactive projects.

## Decision
- 2026-12-02 — Codex, while continuing the open work orders. Apply the existing open-project deletion guard to the legacy workspace route.
