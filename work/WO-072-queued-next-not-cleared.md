# WO-072: `queued_next` isn't cleared by Stop All or a project switch

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Playlists (gapless queueing) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `core/cue_engine.rs` (confirmed by reading; low impact), during the 500-line split) |
| Reproduction test | `rust/app/src/core/cue_engine/tests.rs` - `stop_all_forgets_the_queued_next_item`, `stop_all_with_a_fade_forgets_the_queued_next_item`, `switching_project_forgets_the_queued_next_item` |
| Related | - |

## Feature
Playlists (gapless queueing).

## Problem
`core/cue_engine/transport.rs:30` (`stop_all_cues`) and `core/cue_engine/projects.rs:22` (`switch_project`) don't clear `queued_next`, unlike `stop_cue_playback`. Tokens prevent a wrong advance; it leaves stale state.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Clear it in both. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. Root cause confirmed: `stop_all_cues`
  (`core/cue_engine/transport.rs:30`) and `switch_project` (`core/cue_engine/projects.rs:22`)
  never touched `queued_next`; `stop_cue_playback` (`transport.rs:81`) does. The state isn't
  visible over HTTP, so the tests are Rust unit tests on a cue manager with a silent engine
  (`core/cue_engine/test_support.rs`, test-only). All three failed against the unfixed code.
- 2026-12-02: fixed. `stop_all_cues` clears `queued_next` first, whether it stops at once or
  fades out (a fading cue is stopping and must not move on, as with `stop_cue_playback`, which
  clears it regardless of the fade); the engine already drops its own queued item in
  `stop_cue_impl`. A project switch goes through Stop All, and its reset
  (`reset_playback_state`, `core/cue_engine/projects.rs`) also clears `queued_next` with the
  other per-cue state.
- 2026-12-02: tests in `rust/app/src/core/cue_engine/tests.rs`:
  `stop_all_forgets_the_queued_next_item`, `stop_all_with_a_fade_forgets_the_queued_next_item`,
  `switching_project_forgets_the_queued_next_item`. All pass.
- 2026-12-02: verified. In `rust/app`: `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings` clean; `cargo test --release` all pass (60 lib tests). `npm run build`, then
  `test/projects-restart.test.js`, `test/workspaces.test.js`, `test/projects.test.js` (42/42) and
  `test/cue-properties`, `stop-and-fade`, `playlist-advance`, `legacy-spotify-cues`,
  `cue-type-change`, `smoke` (79/79) pass. Recorded HTTP replay: 166/167 - only 1002-remote-info
  fails, which is WO-089 and unrelated; no recorded case changed.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
