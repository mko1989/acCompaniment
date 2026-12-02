# WO-061: After changing the sample rate, cached cues play at the wrong speed and pitch

| | |
|---|---|
| Status | Done |
| Severity | High |
| Feature | Audio engine (sample rate setting) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `audio/engine.rs` (confirmed by reading; checked by Claude), during the 500-line split) |
| Reproduction test | `rust/app/src/audio/engine/tests.rs` - "a_sample_rate_change_decodes_cached_buffers_again_at_the_new_rate"; `test/audio/config-changes.test.js` - "a cue decoded before a sample-rate change plays in tune after it (WO-061)" |
| Related | - |

## Feature
Audio engine (sample rate setting).

## Problem
`audio/engine/audio_engine.rs:76` - after `audioSampleRate` changes, the comment says "The decoded buffers are at the old rate." but nothing clears `self.buffers`. The cache is keyed by path only (`audio/engine/playback.rs:20`); decoding resamples to the engine rate (`playback.rs:30`); the mixer steps one buffer frame per output frame at its own rate (`core/soundboard_mixer/`). Play a cue at 48 kHz, change to 44.1 kHz, play it again: about 8.8 % slow and lower in pitch until the buffer is evicted.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Clear the decoded-buffer cache (or key it by rate) when the rate changes. Reproduce in the loopback suite. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: root cause confirmed. `CpalEngine::load` (`audio/engine/playback.rs:20` before the fix)
  returned the LRU entry for the path whatever rate it had been decoded at; `apply_audio_config`
  (`audio/engine/audio_engine.rs:75-76`) changed the rate with only a comment ("The decoded buffers
  are at the old rate."). The mixer steps one buffer frame per output frame
  (`core/soundboard_mixer/mixer.rs` `render`), so a 44.1 kHz buffer on a 48 kHz stream plays 8.8 %
  fast and high, and the other way round slow and low.
- 2026-12-02: reproduced. Rust: "a_sample_rate_change_decodes_cached_buffers_again_at_the_new_rate"
  (`rust/app/src/audio/engine/tests.rs`, writes a 0.1 s 48 kHz WAV, loads it, changes the rate
  with `apply_values`, loads it again) failed: `left: 48000, right: 44100`. Loopback:
  "a cue decoded before a sample-rate change plays in tune after it (WO-061)"
  (`test/audio/config-changes.test.js`, a new file; the cue is decoded by its warm-up play at
  44.1 kHz, then played and recorded at 48 kHz) failed: "played length: expected 2.000 ± 0.08,
  got 1.840" (2 s x 44100/48000 = 1.84 s). Both marked as known failures first.
- 2026-12-02: fixed the "key it by rate" way: `load` (`audio/engine/playback.rs:26-34`) treats a
  cached buffer whose `sample_rate` isn't the engine's as a miss, decodes again at the new rate
  and the new buffer replaces the stale one under the path. Not cleared eagerly when the rate
  changes: at that moment the voices being stopped hold the buffers, so clearing the cache would
  leave their last reference to the audio thread, which would free them (possibly hundreds of MB)
  in a callback; replaced at the next load they are freed on the core's thread. Every way the
  rate can change is covered (it is checked where the buffer is used). The misleading comment in
  `audio_engine.rs` now says this. The PCM disk cache was already keyed by rate
  (`audio/pcm_cache.rs` `get_cached`).
- 2026-12-02: markers removed; both tests pass (results below).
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
