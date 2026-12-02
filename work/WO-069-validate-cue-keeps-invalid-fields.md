# WO-069: `validate_cue` lets invalid values of present fields through

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Cue loading and import |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `core/cues.rs` (confirmed by reading), during the 500-line split) |
| Reproduction test | `rust/app/src/core/cues/tests.rs` - `validate_cue_replaces_invalid_values_with_the_defaults`, `validate_cue_fixes_a_playlists_fields_too` |
| Related | - |

## Feature
Cue loading and import.

## Problem
`core/cues/validate.rs:49`: `jsv::spread(&mut v, &cue)` runs after the type checks and copies the raw values back, so `volume: "loud"`, non-number fade/trim/ducking times, non-boolean `loop` and an invalid `outputPatch` survive loading or import. Downstream code mostly defends itself. Inherited from the Node original (`...cue` last).

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Spread first, then apply the validated values; or validate the spread result. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. Root cause confirmed: `validate_cue` (`core/cues/validate.rs:49`
  before the fix) built the type-checked values (`num_or`, `bool_of`, `output_patch`) and then
  `jsv::spread(&mut v, &cue)` copied every raw field back over them. Tests written first and run
  against the unfixed code: `volume` came back `"loud"`, a playlist's `volume` came back `[]`.
- 2026-12-02: fixed in `core/cues/validate.rs`. The fields `validate_cue` checks the type of are
  listed in `TYPED_FIELDS` (`volume`, `fadeInTime`, `fadeOutTime`, `loop`, `trimStartTime`,
  `trimEndTime`, `isDuckingTrigger`, `enableDucking`, `duckingLevel`, `outputPatch`); their
  checked values are put back after the spread, on the same keys, so the key order of a saved
  cue doesn't change. The fallbacks are the ones the existing code already used: numbers keep a
  number and otherwise get 1 / 0 / 0 / 0 / 80; flags are JS truthiness (`"yes"` -> true,
  `""` -> false); `outputPatch` goes through `normalize_output_patch`. `trimEndTime` was an
  `||` default (`null`) before; it is now "a number, else `null`" (0 stays 0, as it did after the
  spread). Fields without a type check (`id`, `name`, `type`, `status`, `retriggerBehavior`,
  times, unknown fields) keep their value as before, and nothing makes `validate_cue` reject a
  cue it accepted before - a project is never refused over one bad field. Playlist fields were
  already checked after the spread and are unchanged.
- 2026-12-02: tests in `rust/app/src/core/cues/tests.rs`:
  `validate_cue_replaces_invalid_values_with_the_defaults`,
  `validate_cue_fixes_a_playlists_fields_too`, and
  `validate_cue_keeps_valid_values_and_fields_it_does_not_know` (valid values, an empty name and
  unknown fields come through untouched, key order kept). All pass. No recorded HTTP case
  changed (none has invalid typed values).
- 2026-12-02: verified. In `rust/app`: `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings` clean; `cargo test --release` all pass (60 lib tests). `npm run build`, then
  `test/projects-restart.test.js`, `test/workspaces.test.js`, `test/projects.test.js` (42/42) and
  `test/cue-properties`, `stop-and-fade`, `playlist-advance`, `legacy-spotify-cues`,
  `cue-type-change`, `smoke` (79/79) pass. Recorded HTTP replay: 166/167 - only 1002-remote-info
  fails, which is WO-089 and unrelated; no recorded case changed.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
