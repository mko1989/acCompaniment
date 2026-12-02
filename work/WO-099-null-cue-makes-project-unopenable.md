# WO-099: One `null` entry in a project's cues makes the whole project impossible to open

| | |
|---|---|
| Status | Open |
| Severity | Medium |
| Feature | Project loading |
| Opened | 2026-12-02, by Claude (found by the WO-068..072 fix agent, while fixing WO-060..089) |
| Reproduction test | Not written yet |
| Related | - |

## Feature
Project loading.

## Problem
`read_workspace` -> `validate_all` -> `validate_cue(null)` fails, so the project can't be opened at all (since WO-070 start-up falls back to another project, but the project stays unopenable).

## Proposed solution
Drop (and log) entries that aren't cues instead of rejecting the project. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

## Decision
Pending.
