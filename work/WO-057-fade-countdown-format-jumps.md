# WO-057: The fade countdown on a cue switches from seconds to milliseconds and jumps sideways

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Cue button fade countdown ("Fading: ...") |
| Opened | 2026-12-02, by the owner (user report on 2.0.0-beta.2) |
| Reproduction test | `test/e2e/cue-grid.spec.js` - "the fade-out countdown shows above the timers as ↘ and milliseconds, centered, without moving anything" (first written as "the fade countdown stays in milliseconds all the way down, without shifting sideways") |
| Related | - |

## Feature
While a cue fades in or out, its button replaces the time display with a
countdown of the fade time left ("Fading: ...").

## Problem
Reported on 2.0.0-beta.2: with a fade-out longer than 1000 ms the countdown
shows tenths of a second ("Fading: 2.5s") down to one second, then switches
to milliseconds ("Fading: 950 ms"). The label is centered, so its width
changes with the format and it looks jerky.

Root cause: `src/frontend/ui/cueGrid.js:862-864` (`_updateButtonTimeDisplay`)
picks the format by `fadeTimeRemainingMs >= 1000`; the container
`.cue-time-display-container` (`src/frontend/styles/cue-grid.css:227`) is
`justify-content: center` with proportional digits, so every change of
width moves the whole label.

## Proposed solution
One format for the whole countdown, and a label that doesn't move:
- Options: tenths of a second throughout, or milliseconds throughout.
- While a cue is fading, align the time display to the left and use
  tabular (fixed-width) digits, so "Fading:" stays put and only the number
  changes.

Acceptance: during a 1500 ms fade every label matches `Fading: <n> ms`,
values are seen both above and below 1000, and the label's left edge never
moves.

## What has been done
- 2026-12-02: reproduction test written (`test.fail` with WO-057); it fails
  on the current code (labels in "x.xs" above one second, label re-centered
  as it shrinks).
- 2026-12-02: fixed.
  - `src/frontend/ui/cueGrid.js` (`_updateButtonTimeDisplay`): the label is
    always `Fading: <n> ms`.
  - `src/frontend/styles/cue-grid.css`: `.cue-button.fading
    .cue-time-display-container` is left-aligned (`justify-content:
    flex-start`) with `font-variant-numeric: tabular-nums`.
  - `test.fail` marker removed; the test passes (3/3 with `--repeat-each 3`).
  - `npm test`: Rust unit tests ok, node unit 8 pass, smoke 314 pass,
    Playwright e2e 186 pass. Loopback suites not run: the change is visual
    only.

- 2026-12-02: reworked after the owner's second and third decisions below.
  - `src/frontend/ui/cueGrid.js`: a new `.cue-fade-countdown` line is built
    above the time display; `_updateFadeCountdown` fills it with ↗ (fading
    in) or ↘ (fading out) and the time left in ms, and empties it when the
    fade ends. The timers are no longer replaced during a fade. The number
    span has a `min-width` in `ch` equal to the most digits it has shown in
    this fade, so the centered line doesn't shift at 1000 -> 999 or 100 -> 99.
  - `src/frontend/styles/cue-grid.css`: the left-alignment from the first fix
    is removed; `.cue-fade-countdown` is centered with tabular digits and
    shown only on `.cue-button.fading`.
  - Tests: the reproduction test now checks the arrow and ms format, that the
    text is centered on the button (within 2 px), never moves sideways, and
    that the timers keep counting under it. "Fade Out and Stop" (cue-grid)
    and both tests in `stop-all-fade.spec.js` check the arrow instead of
    "Fading:"; the fade-in test now checks ↗.
  - Results: the reproduction test 3/3 with `--repeat-each 3`; full e2e 186
    passed. Screenshots checked by eye: line directly above the timers, both
    arrows.
  - Seen while checking: a fading-out button under the mouse stays green
    (`.cue-button.playing:hover` wins over `.fading-out`) - not part of this
    work order (WO-058).
- 2026-12-02: after the owner's fourth decision below. The countdown line was
  in the button's flex column, so showing it shrank the name container and
  the centered name moved up (149 px -> 141 px in the test).
  - `src/frontend/ui/cueGrid.js`: the countdown element is now inside
    `.cue-time-display-container` instead of a sibling before it.
  - `src/frontend/styles/cue-grid.css`: the timer row is `position: relative`;
    the countdown is `position: absolute; bottom: 100%` across its width, so it
    sits just above the timers and takes no space.
  - Tests: the reproduction test also checks that the name's position doesn't
    change during the fade and that the countdown sits directly above the
    timers (it failed with 149 vs 141 before the change). Fade tests 2/2 with
    `--repeat-each 2`; full e2e 188 passed. Screenshots checked by eye,
    one-line and two-line names.

## Decision
- 2026-12-02, owner: "fix this issue" ... "the fading should always be in ms
  i guess". The report suggested "maybe not center it"; done as part of the fix.
- 2026-12-02, owner: "so fading should appear over the timers in the cue
  button and should be centered, like the timers". Replaces "not centered"
  above: the countdown gets its own centered line above the timers.
- 2026-12-02, owner: "change the fading to a diagonal arrow (up-right for
  fading in, down-right for fading out)".
- 2026-12-02, owner: "i dont like that the fading countdown moves the title of
  the cue up. it looks bad". The countdown no longer takes space in the layout.
