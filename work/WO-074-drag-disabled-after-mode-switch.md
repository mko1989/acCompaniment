# WO-074: Cues can't be dragged after switching from Show to Edit mode until something re-renders the grid

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Cue grid (drag to reorder, modes) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `cueGrid.js` (confirmed by reading), during the 500-line split) |
| Reproduction test | `test/e2e/cue-reorder.spec.js` - "edit mode: cues can be dragged after a trip to show mode during which the grid redrew"; also "show mode: holding Shift lets cues be dragged to reorder them" and "show mode: cue buttons can't be dragged; back in edit mode they can" |
| Related | - |

## Feature
Cue grid (drag to reorder, modes).

## Problem
`draggable` and the drag handlers are set only inside `renderCues` (`src/frontend/ui/cueGrid.js:251-253`); `toggleMode`/`updateModeUI` (`src/frontend/ui.js:262`) don't re-render. Switch to Show, any `cues-updated` re-renders, switch back to Edit: no dragging. Shift (temporary Edit) never enables dragging.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Toggle `draggable` on mode change (the handlers already check `isEditMode()`), or re-render on mode change. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. Root cause confirmed: `draggable` and the
  per-button drag handlers were set only inside `renderCues`, and only when
  the grid was drawn in edit mode (`src/frontend/ui/cueGrid.js:251-253`);
  `toggleMode`/`updateModeUI` (`src/frontend/ui.js:262`, `:268`) don't
  re-render. Found besides: buttons drawn in edit mode stayed draggable in
  show mode, where a press that moves a little starts a native drag (the
  `dragstart` handler returned without cancelling it). Tests (new
  `test/e2e/cue-reorder.spec.js`), all failed before the fix:
  - "show mode: cue buttons can't be dragged; back in edit mode they can" -
    `draggable` stayed "true" in show mode.
  - "edit mode: cues can be dragged after a trip to show mode during which the
    grid redrew" - the drag did nothing (order unchanged).
  - "show mode: holding Shift lets cues be dragged to reorder them" - same.
- 2026-12-02: fixed. New `updateCueDraggability()`
  (`src/frontend/ui/cueGrid/dragReorder.js:14`) sets `draggable` (and the
  `draggable-cue` class) on every cue button from `uiCore.isEditMode()`, which
  includes Shift. It runs at the end of every `renderCues`
  (`src/frontend/ui/cueGrid.js:258`) and from `ui.updateModeUI`
  (`src/frontend/ui.js:298`), which the mode button and Shift down/up both
  call. `renderCues` now binds every button's drag handlers in any mode (they
  check the mode), and `dragstart` cancels the drag when not in edit mode.
- 2026-12-02: `test.fail` markers removed; all three tests pass. Full
  `npx playwright test` run - see the result in the WO-076 entry (same run).

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
