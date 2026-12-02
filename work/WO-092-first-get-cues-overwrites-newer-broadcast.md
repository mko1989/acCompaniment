# WO-092: The first `get-cues` reply can overwrite a newer `cues-updated` broadcast

| | |
|---|---|
| Status | Open |
| Severity | Low |
| Feature | Browser UI start-up (cue store) |
| Opened | 2026-12-02, by Claude (found by the WO-060/073/074/076 fix agent, while fixing WO-060..089) |
| Reproduction test | Not written yet |
| Related | - |

## Feature
Browser UI start-up (cue store).

## Problem
`src/frontend/cueStore.js`: a `cues-updated` broadcast arriving while the initial `get-cues` is in flight is replaced when the (older) reply lands. WO-060 guarded only the retries with a generation counter.

## Proposed solution
Apply the same generation guard to the first request. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

## Decision
Pending.
