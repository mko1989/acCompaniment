# WO-066: A full engine event queue drops events; a cue can stay "playing" for ever

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Audio engine (events) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `audio/engine.rs` (low likelihood), during the 500-line split) |
| Reproduction test | `rust/app/src/audio/engine/tests.rs` - "a_cue_that_ends_while_the_event_queue_is_full_still_ends" |
| Related | - |

## Feature
Audio engine (events).

## Problem
`audio/engine/audio_thread.rs:144`: `let _ = self.events.push(event)`. If the 4096-slot queue fills (e.g. the core stalled by a long lock), a `Complete` event is lost.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Count dropped events and reconcile (e.g. a status sweep), or make `Complete` events lossless. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: root cause confirmed: `forward_events` (`audio/engine/audio_thread.rs:144` before
  the fix) ignored a failed push (`let _ = self.events.push(event)`). With the 4096-slot queue
  full, a cue's `Complete` was lost: the voice is gone, but the engine kept the cue in `cues` and
  `playing`, so the app showed it playing for ever (and a playlist never went on).
- 2026-12-02: reproduced: "a_cue_that_ends_while_the_event_queue_is_full_still_ends"
  (`rust/app/src/audio/engine/tests.rs`: fills the event queue, renders a 48-frame cue to its
  end) failed: "the cue's end is reported". Marked `#[ignore = "WO-066: ..."]` first.
- 2026-12-02: fixed with the first option (count and reconcile), as a status sweep:
  - the audio thread counts an event that doesn't fit (`AudioState::dropped_events`,
    `audio_thread.rs:153`) and publishes the count in the status report with the voices and
    `applied` (`Report::dropped_events`, `:166`), so they form one consistent snapshot; a drop
    makes a status due at once. Nothing is allocated, locked or blocked for it.
  - `sync` (`audio/engine/sync.rs`) now reads the status *before* taking the events: the callback
    pushes its events before it writes the status, so every event sent before that snapshot is
    in the queue when the core drains it.
  - when the count went up, `reconcile_dropped_events` (`sync.rs:116`) ends each cue whose latest
    play that status reflects (`CueTrack::posted_at <= applied`, set in `do_play`) and which has no
    voice in it: its `Complete` was lost. It ends `"stopped"` if it was fading out after a stop
    (`CueTrack::stopping`, set in `stop_cue_impl`) - so a stopped playlist doesn't go on to its
    next item - else `"completed"`. Logged as "AudioEngine: N event(s) lost ...".
  - A lost `Advanced` (a playlist going on into its queued next item) isn't recovered: the cue
    plays on and its end is still reported; only the UI's "advanced" step is missed.
  Tests added: "the_reconcile_leaves_a_cue_whose_play_the_audio_thread_has_not_taken",
  "a_cue_stopped_with_a_fade_is_reconciled_as_stopped", "a_cue_that_ends_reports_its_end_once".
  Marker removed; all pass.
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
