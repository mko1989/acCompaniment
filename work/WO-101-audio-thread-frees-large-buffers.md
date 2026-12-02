# WO-101: The audio thread can free large decoded buffers inside the callback

| | |
|---|---|
| Status | Open |
| Severity | Medium |
| Feature | Audio engine (real-time callback) |
| Opened | 2026-12-02, by Claude (found by the WO-061/062/065/066 fix agent) |
| Reproduction test | Not written yet |
| Related | WO-061, WO-062 |

## Feature
Audio engine (real-time callback).

## Problem
A voice holds its decoded buffer as an `Arc<[f32]>`. When the buffer cache no
longer holds that buffer - evicted while it played (over 50 entries or
512 MB: long playlists, big files) or removed by `forget_buffer` - the
voice's reference is the last, and the audio callback frees it when the
voice is dropped: possibly hundreds of MB, a slow `munmap` on the real-time
thread (dropouts, cf. WO-009). Places in
`rust/app/src/core/soundboard_mixer/mixer.rs`: voice removal in `render`
(`shift_remove_index`), `v.buffer = next.buffer` on a playlist advance, and
`voices.retain` in `play_cue`. Minor, overflow path only: an event dropped
because the queue is full frees its token `Value` and cue id on the audio
thread.

## Proposed solution
Send buffers (and anything else heap-owned) that the callback lets go back
to the core over a lock-free queue and drop them there. Acceptance: a test
that the last reference to a buffer is never dropped on the audio thread.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

## Decision
Pending.
