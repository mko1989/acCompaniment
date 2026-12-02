# WO-058: A fading cue under the mouse shows the hover color instead of the fade

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Cue button fade colors |
| Opened | 2026-12-02, by Claude (seen in screenshots while working on WO-057) |
| Reproduction test | `test/e2e/cue-grid.spec.js` - "a fading-out button under the mouse shows the fade, not the hover color" |
| Related | WO-057 |

## Feature
While a cue fades, its button's background shows that it is fading.

## Problem
Click a playing cue whose retrigger is "Fade out and stop": the mouse is
still on the button, and the button stays hover-green (`#4CAF50`) for the
whole fade instead of showing the fade-out color. The fade color only shows
once the pointer moves away - so the operator who just pressed the cue
usually never sees it.

Root cause: `.cue-button.playing:hover` (`src/frontend/styles/cue-grid.css:262`)
has higher specificity (0,3,0) than `.cue-button.fading-out` /
`.cue-button.fading-in` (0,2,0, `cue-grid.css:363-370`).

## Proposed solution
Make the fade's background win over hover while the cue fades.

The owner's fade animation request (2026-12-02, below) replaces the static
fade colors with an animation from gray to green (or back). A running CSS
animation overrides normal declarations, `:hover` included, so it fixes this
as well. Acceptance: the reproduction test passes - while fading under the
mouse, the button is not the hover green.

## What has been done
- 2026-12-02: reproduction test written (`test.fail` with WO-058); it fails
  on the current code (background `rgb(76, 175, 80)` mid-fade).
- 2026-12-02: fixed with the fade animation.
  - `src/frontend/styles/cue-grid.css`: the static `.fading-in` (blue) and
    `.fading-out` (red) backgrounds are replaced by keyframe animations,
    gray (`--cue-default-bg`) to green (`--cue-playing-bg`) and back, lasting
    `--cue-fade-ms`. A running animation overrides `:hover`.
  - `src/frontend/ui/cueGrid.js` (`_updateFadeCountdown`): sets
    `--cue-fade-ms` on the button to the fade time left when a fade starts,
    removes it when the fade ends.
  - Tests: `test.fail` removed from the reproduction test, which passes. New:
    "the background fades from gray to green over a fade-in, and back over a
    fade-out" samples the background on every frame, with the mouse on the
    button. Both 3/3 with `--repeat-each 3`. Full e2e: 188 passed.
  - Checked by hand: `playing` and `fading-in` arrive in the same frame, so
    the button doesn't flash green before the fade-in starts.

## Decision
- 2026-12-02, owner: "id like to add a fading animation to the cue button's
  bg color, so the color fades from default gray bg to green bg (or the other
  way round for fade out) in the set fade time". For that to be visible to the
  operator who just pressed the cue, the fade has to win over hover; fixed as
  part of that change. To be confirmed by the owner.
