# WO-075: Waveform zoom gets faster each time a cue's properties are opened

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Waveform (zoom) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `waveformControls.js` (confirmed by reading), during the 500-line split) |
| Reproduction test | `test/e2e/waveform.spec.js` - "one wheel notch zooms the waveform one step, however many cues have been opened (WO-075)" and "one wheel notch zooms the expanded editor one step, however often it has been opened (WO-075)" |
| Related | - |

## Feature
Waveform (zoom).

## Problem
`src/frontend/ui/waveformControls/display.js:48` calls `setupZoom()` on every `loadWaveform`; `:128` adds `wheel` and `dblclick` listeners to the persistent `#waveformDisplay` each time. After N cues opened, one wheel notch zooms N steps. Same in the expanded view (`waveformControls/expanded.js:90`, `:160`), each listener with its own `expandedZoomLevel`.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Add the listeners once, or remove the old ones before adding. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. The tests wrap `WaveSurfer.create` in the page to record every
  `zoom()` call, then turn the wheel one notch. Sidebar: after opening cue A, cue B and
  cue A again, one notch made 3 calls (levels 1, 2, 3). Expanded editor: after opening,
  closing and reopening it, one notch made 2 calls. Root cause confirmed as described:
  `loadWaveform` called `setupZoom()` (`waveformControls/display.js:48`) on every cue, and
  it added a `wheel` and a `dblclick` listener (`:128`, `:166`) to `#waveformDisplay`,
  which stays in the page while waveforms come and go; `initializeExpandedWaveform` did
  the same to `#expandedWaveformDisplay` (`expanded.js:90` -> `setupExpandedZoom`,
  listeners at `:160`, `:198`, each with its own closure `expandedZoomLevel`). Nothing
  ever removed them.
- 2026-12-02: fixed. New `src/frontend/ui/waveformControls/zoom.js`: `attachZoom(container,
  waveform)` adds the wheel/double-click listeners with an `AbortController` signal and
  returns a function that removes them; the zoom level lives in it, so it belongs to that
  one waveform and starts at 0. The sidebar and the expanded editor both use it, so the
  two copies of the zoom code are gone (`setupZoom`, `resetZoom`, `setupExpandedZoom`,
  and `zoomLevel`/`minZoom`/`maxZoom` on the instance). The listeners are removed
  wherever a waveform is destroyed or replaced: `destroyWaveform` (`display.js`, both
  views), `initializeExpandedWaveform` and `collapseExpandedWaveform` (`expanded.js`).
  The wheel listener is registered `passive: false`, since it calls `preventDefault()`.
  Files: `ui/waveformControls.js`, `ui/waveformControls/display.js`,
  `ui/waveformControls/expanded.js`, `ui/waveformControls/zoom.js` (new).
- 2026-12-02: tests. Removed the `test.fail` markers from both reproduction tests, and
  added "zoom starts over for each cue opened and each opening of the expanded editor; a
  double-click resets it (WO-075)" (`test/e2e/waveform.spec.js`). `waveform.spec.js`:
  29 passed.
- 2026-12-02: verified: full `npx playwright test` (with the fixes for WO-075, WO-077,
  WO-078 and WO-079 together): 199 passed, none failed or flaky.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
