# WO-062: The audio callback allocates memory about every 100 ms while anything plays

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Audio engine (real-time callback) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `audio/engine.rs` (confirmed by reading; checked by Claude), during the 500-line split) |
| Reproduction test | `rust/app/src/audio/engine/tests.rs` - "the_status_reports_peak_list_keeps_its_capacity_across_syncs" |
| Related | - |

## Feature
Audio engine (real-time callback).

## Problem
`audio/engine/sync.rs:76` takes the report's peak list with `std::mem::take(&mut r.peaks)`, leaving an empty Vec with no capacity; the next `report.peaks.push` in the callback (`audio/engine/audio_thread.rs:171`) allocates. The capacity reserved at `audio/engine/mod.rs:281` is lost after the first take. Allocation on the audio thread can cause dropouts (cf. WO-009, WO-029). Smaller: the playlist-advance event clones a `serde_json::Value` token in the callback (`audio_thread.rs:135`).

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Swap with a pre-allocated spare Vec (double-buffer) instead of `take`; avoid the clone. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: root cause confirmed: `sync` (`audio/engine/sync.rs:76` before the fix) took the
  report's peak list with `std::mem::take`, leaving a Vec with no capacity, so the callback's next
  `report.peaks.push` (`audio/engine/audio_thread.rs` `publish_status`) allocated - about every
  status report (40 ms) while anything played. Also confirmed: `forward_events`
  (`audio_thread.rs:135` before) cloned each event's `serde_json::Value` token (a playlist item
  token: an allocation in the callback) and each cue id `Arc` (a refcount, harmless).
- 2026-12-02: reproduced: "the_status_reports_peak_list_keeps_its_capacity_across_syncs"
  (`rust/app/src/audio/engine/tests.rs`: pushes a peak as the callback does, syncs, three rounds)
  failed: "round 1: the callback's peak list has capacity 0". Marked `#[ignore = "WO-062: ..."]`
  first.
- 2026-12-02: fixed. Double buffer: `CpalEngine::peak_spare` (`audio/engine/mod.rs`, reserved with
  the report's list in `ensure_mixer`, `PEAK_CAPACITY` = 256) is swapped with the report's list
  under the lock (`sync.rs:32`) and drained after it (`sync.rs:88`), so both lists keep their
  capacity and the callback pushes into one that has room. Events are now moved out of the mixer,
  not cloned: new `Mixer::drain_events` (`core/soundboard_mixer/mixer.rs:276`, a `Vec::drain`
  that keeps capacity) used by `forward_events` (`audio_thread.rs:138`). Marker removed; the test
  passes. Not covered (outside this work order): applying a play or queue command still
  allocates in the callback (documented in `audio/engine/mod.rs`), and see the new bug reported
  with this fix about the audio thread freeing buffers.
- 2026-12-02: results (all four of WO-061/062/065/066 fixed together, in `rust/app/src/audio/engine/`):
  `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` clean; `cargo test --release`
  all pass, none ignored; `npm run build` ok. Loopback (BlackHole), `node --test
  --test-concurrency=1` over config-changes, engine-44k, playlists, transport, retrigger,
  device-rate-change, cue-options, control-surfaces and formats: 84 of 85 passed; the one failure,
  formats' "a very short file (50 ms) plays whole", counted 1 s of sound because a steady 440 Hz
  tone from another process was on the loopback device for the whole take (measured in its
  recording, also before the trigger); rerun alone it passed. `config-changes.test.js` rerun
  after the last edit: 2/2 pass.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
