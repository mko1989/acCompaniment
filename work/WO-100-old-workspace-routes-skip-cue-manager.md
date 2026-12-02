# WO-100: `POST /api/workspaces/save` and `GET /api/workspaces/:id` bypass the cue manager

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Projects API (old REST routes) |
| Opened | 2026-12-02, by Claude (found by the WO-068..072 fix agent, while fixing WO-060..089) |
| Reproduction test | `test/workspaces.test.js` — reading the open workspace by ID includes a pending edit, and saving explicitly consumes the pending save |
| Related | - |

## Feature
Projects API (old REST routes).

## Problem
`POST /api/workspaces/save` calls `cdm.save_workspace` directly without cancelling the pending debounced save; `GET /api/workspaces/:id` on the open project reads the disk copy, up to 300 ms stale.

## Proposed solution
Go through `CueManager` (flush/cancel the debounce; answer the open project from memory). Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

- 2026-12-02 — Confirmed both failures through HTTP. Reading by ID returned an empty cue list immediately after cue creation, and the debounce rewrote the project roughly 300 ms after an explicit save. The cue manager now reads the open project from memory and cancels its pending save after a successful explicit write. Reads of other projects still use their stored files. Regression tests check the cue, supplied metadata, and the saved file after the debounce interval.

- 2026-12-02 — Both regressions failed against the previous server. With the fix, all 330 smoke tests passed on macOS.

## Decision
- 2026-12-02 — Codex, while continuing the open work orders. Use the cue manager for explicit saves and reads of the open project.
