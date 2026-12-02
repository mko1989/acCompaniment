# WO-073: Drag-to-reorder listeners pile up on the grid; one drop saves the order many times

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Cue grid (drag to reorder) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `cueGrid.js` (confirmed by reading; checked by Claude), during the 500-line split) |
| Reproduction test | `test/e2e/cue-reorder.spec.js` - "dropping a cue on the grid's empty space saves the new order once, however often the grid has redrawn" |
| Related | - |

## Feature
Cue grid (drag to reorder).

## Problem
`src/frontend/ui/cueGrid.js:259` calls `bindContainerReorderDrag()` (`ui/cueGrid/dragReorder.js:160`) on every `renderCues` in edit mode; it adds anonymous `dragover`/`drop` listeners to the persistent `#cueGridContainer`. After N renders one drop on empty space runs N handlers and sends `save-reordered-cues` N times; each save broadcasts and re-renders, adding another.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Bind the container listeners once (at init), not per render. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. Root cause confirmed: `renderCues`
  (`src/frontend/ui/cueGrid.js:258-260`) called `bindContainerReorderDrag()`
  (`src/frontend/ui/cueGrid/dragReorder.js:160`) on every render in edit
  mode, adding another anonymous `dragover`/`drop` pair to the persistent
  `#cueGridContainer` each time. Test: "dropping a cue on the grid's empty
  space saves the new order once, however often the grid has redrawn" (new
  `test/e2e/cue-reorder.spec.js`; counts `save-reordered-cues` frames the page
  sends) - failed before the fix with 5 saves for one drop (2 renders at
  start-up + 3 cue-list broadcasts).
- 2026-12-02: fixed. `bindContainerReorderDrag` is called once, from
  `initCueGrid` (`src/frontend/ui/cueGrid.js:44`), and guards against a second
  binding (`src/frontend/ui/cueGrid/dragReorder.js`). The handlers already
  check the mode, so binding them in every mode is safe. Per-button handlers
  are still bound per render - each render makes new buttons, so they can't
  pile up.
- 2026-12-02: the drag-to-reorder tests moved from `cue-grid.spec.js` (which
  would have passed 500 lines) to the new `test/e2e/cue-reorder.spec.js`
  ("edit mode: dragging a cue onto another reorders them, and the order is
  saved" moved unchanged). `test.fail` marker removed; the test passes. Full
  `npx playwright test` run - see the result in the WO-076 entry (same run).

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
