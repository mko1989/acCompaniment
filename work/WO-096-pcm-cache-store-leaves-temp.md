# WO-096: `pcm_cache::store` leaves its temp file when the write fails

| | |
|---|---|
| Status | Open |
| Severity | Low |
| Feature | PCM cache |
| Opened | 2026-12-02, by Claude (found by the WO-080..088 fix agent (noted in WO-086), while fixing WO-060..089) |
| Reproduction test | Not written yet |
| Related | - |

## Feature
PCM cache.

## Problem
`rust/app/src/audio/pcm_cache.rs` (`store`) writes `<key>.json.tmp.<pid>` and leaves it on a failed write or rename - the WO-086 gap in another function.

## Proposed solution
Remove the temp file on failure (as WO-086 did). Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

## Decision
Pending.
