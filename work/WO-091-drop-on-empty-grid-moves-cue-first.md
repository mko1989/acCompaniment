# WO-091: Dropping a cue on the grid's empty space moves it to the first place

| | |
|---|---|
| Status | Open |
| Severity | Low |
| Feature | Cue grid (drag to reorder) |
| Opened | 2026-12-02, by Claude (found by the WO-060/073/074/076 fix agent, while fixing WO-060..089) |
| Reproduction test | Not written yet |
| Related | - |

## Feature
Cue grid (drag to reorder).

## Problem
The container drop handler in `src/frontend/ui/cueGrid/dragReorder.js` puts the cue first, even when dropped after the last cue; most grids put it last.

## Proposed solution
Drop on empty space after the last cue moves it to the end (by drop position). Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

## Decision
Pending.
