# WO-078: The waveform time readout can show `0:60.000`

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Waveform (time readout, trim fields) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `waveformControls.js` (confirmed by arithmetic), during the 500-line split) |
| Reproduction test | `test/e2e/waveform.spec.js` - "waveform times are rounded to the millisecond before being split into minutes (WO-078)" |
| Related | - |

## Feature
Waveform (time readout, trim fields).

## Problem
`src/frontend/ui/waveformControls/display.js:212` (`formatTime`): 59.9996 s rounds the seconds part to 60.000 without carrying to the minute. Also used for the trim fields via `formatWaveformTime`.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Round to milliseconds first, then split into minutes and seconds. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. The test imports `formatWaveformTime` from
  `/ui/waveformControls.js` in the page: 59.9996 gave `0:60.000`, 119.9999 `1:60.000` and
  3599.9996 `59:60.000`. Root cause confirmed: `formatTime` (`waveformControls/display.js:205`)
  split the time into minutes first and then rounded the seconds part with `toFixed(3)`
  (`:212`), so a time a fraction of a millisecond under a whole minute rounded up to 60
  without carrying. The module-level `formatWaveformTime` (`ui/waveformControls.js:194`)
  delegated to it and had a second copy of the same code as a fallback. It is used by the
  readouts (sidebar and expanded editor), the trim point fields
  (`propertiesSidebarForm.js:321`) and playlist item durations
  (`propertiesSidebarPlaylist.js:124`).
- 2026-12-02: fixed. New `src/frontend/ui/waveformControls/time.js` with the one
  `formatWaveformTime`: rounds to whole milliseconds, then splits into minutes, seconds
  and milliseconds (integer arithmetic). Anything that isn't a positive finite number
  reads `0:00.000`, as `0`/`NaN`/`undefined` already did. A negative time (a remaining
  time a hair below zero) used to come out as e.g. `-1:-0.000`. `display.js` uses it for
  the readouts, `waveformControls.js` re-exports it (the instance method `formatTime`
  and the fallback copy are gone), so the trim fields and playlist durations use it too.
  Files: `ui/waveformControls.js`, `ui/waveformControls/display.js`,
  `ui/waveformControls/time.js` (new).
- 2026-12-02: tests. Removed the `test.fail` marker; the test also checks 0.0004, -0.0004,
  `NaN` and `undefined`. Passes.
- 2026-12-02: verified: full `npx playwright test` (with the fixes for WO-075, WO-077,
  WO-078 and WO-079 together): 199 passed, none failed or flaky.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
