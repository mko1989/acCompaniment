# WO-088: A bulk upload starts one PCM-decoding thread per file at once

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Media library (PCM cache warming) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `audio_files.rs` (confirmed by reading), during the 500-line split) |
| Reproduction test | `rust/app/src/core/audio_files/tests.rs` - `pcm_warming_decodes_one_file_at_a_time` |
| Related | - |

## Feature
Media library (PCM cache warming).

## Problem
`rust/app/src/core/audio_files/mod.rs:92` spawns a thread per added or replaced file; N uploads decode N files concurrently, which can starve the audio thread (cf. WO-009).

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
One warming worker with a queue. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced with a test-only gauge in `pcm_cache::warm`
  (`audio/pcm_cache.rs`, `#[cfg(test)] mod gauge`: warms running at once per cache folder):
  six 20 s files added in a row with `warm_pcm` on reached `max_running: 2` on this machine.
  Root cause confirmed: `AudioFileManager::warm` (`core/audio_files/mod.rs:92`, before the fix)
  spawned a thread per file. The test (`#[ignore]` at first) failed with `max_running` 2.
- 2026-12-02: fixed with a new `audio/pcm_warmer.rs`: `PcmWarmer`, one worker thread (named
  `pcm-warm`, started with the first job, ending when the manager is dropped) fed by a bounded
  queue (`sync_channel`, 256 jobs). A file already waiting (same path, cache folder and rate)
  is not queued twice; a file taken off the queue to decode can be queued again (a Replace
  meanwhile). A full queue drops the job with a log line - that file decodes when first played,
  as any file not in the cache does. A panic in one decode is caught and logged, so warming
  goes on. `AudioFileManager` owns one warmer; `warm` enqueues. `#[ignore]` removed; unit tests
  added in `pcm_warmer.rs`: `one_job_at_a_time_and_no_duplicates`,
  `a_full_queue_drops_the_job`, `a_panicking_job_does_not_stop_the_worker`. Results:
  `cargo test --release` passes; suites as in WO-080.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
