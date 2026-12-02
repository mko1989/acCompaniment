# WO-065: The engine's period and "stream open" log use the requested buffer size, not the opened one

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Audio engine (stream open) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `audio/engine.rs` (medium confidence), during the 500-line split) |
| Reproduction test | `test/audio/config-changes.test.js` - "the stream-open log gives the buffer size the stream opened with, not the one asked for (WO-065)"; `rust/app/src/audio/engine/tests.rs` - "the_opened_buffer_size_is_what_the_backend_reports" |
| Related | - |

## Feature
Audio engine (stream open).

## Problem
`audio/engine/stream.rs:337`, `:344` use the requested size; it may have been clamped (`:212`) or fallen back to the device default (`:247`). `settled_report` then gives up sooner than one real period; the log is misleading.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Use the size the stream actually opened with. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: root cause confirmed: `open_at` (`audio/engine/stream.rs:337` and `:344` before the
  fix) computed `period_sec` and logged the buffer from `audioBufferSize`, while `open_stream`
  asks for that size clamped into the device's range (`:212`) and falls back to the device's own
  size when it is refused (`:245-249`). `settled_report` waits `3 x period_sec + 20 ms`, so with
  a larger real buffer it gave up early and applied the commands itself (WO-024's path).
- 2026-12-02: reproduced in the loopback suite (it needs a real device):
  "the stream-open log gives the buffer size the stream opened with, not the one asked for
  (WO-065)" (`test/audio/config-changes.test.js`: asks for 1048576 frames) failed: the log said
  "buffer 1048576". Marked `todo` first. The suite's `loopback.js` gained `serverOutput()` (the
  server's stdout/stderr) for it.
- 2026-12-02: fixed. `open_stream` (`audio/engine/stream.rs`) returns the size the stream runs
  at: what cpal 0.18's `Stream::buffer_size()` reports, else the fixed (clamped) size it
  accepted, else unknown (`opened_buffer_frames`, `:269`); the host thread replies with an
  `Opened { device_name, sample_rate, buffer_frames }` (`:35`). `open_at` sets `period_sec` from
  it (`:368`; the size asked for only when unknown) and logs it with the size asked for when
  they differ (`buffer_description`, `:275`), e.g. "buffer 4096 (asked for 1048576)". Unit test
  "the_opened_buffer_size_is_what_the_backend_reports" for the two helpers. Marker removed.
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
