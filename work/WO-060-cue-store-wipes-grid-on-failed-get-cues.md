# WO-060: A failed or timed-out `get-cues` empties the cue grid

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Browser UI start-up (cue store) |
| Opened | 2026-12-02, by Claude (found by Claude, while investigating WO-059 (confirmed by reading), during the 500-line split) |
| Reproduction test | `test/e2e/app-shell.spec.js` - "the cues stay on the grid when the start-up cue-list request fails"; also "a failed start-up cue-list request is retried" |
| Related | WO-059 |

## Feature
Browser UI start-up (cue store).

## Problem
If `get-cues` fails or times out (10 s), `cueStore.loadCuesFromServer` sets `cues = []` (`src/frontend/cueStore.js:158`, `:163`) and `ui.loadAndRenderCues` draws "No cues yet" over the cues the queued `cues-updated` broadcast already drew. The grid stays empty until the next broadcast. Found with WO-059.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
On failure keep the cues the store already has (and retry), instead of replacing them with an empty list. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. Root cause confirmed: `loadCuesFromServer` set
  `cues = []` on an invalid reply
  (`src/frontend/cueStore.js:158`) and on an error or the 10 s timeout
  (`:163`); `ui.loadAndRenderCues` (`src/frontend/ui.js:300`) then drew the
  empty state over the cues the queued `cues-updated` broadcast had drawn.
  Nothing retried, so the grid stayed empty until the next broadcast.
  Tests (Playwright, `test/e2e/app-shell.spec.js`; the page's WebSocket is
  routed through the test with the new `routeAppWebSocket` helper in
  `test/e2e/helpers.js`, which answers `get-cues` with an error):
  - "the cues stay on the grid when the start-up cue-list request fails" -
    failed before the fix (cue button not found: grid showed "No cues yet").
  - "a failed start-up cue-list request is retried" - the first `get-cues`
    fails and the server's cue-list broadcast is dropped, so only a retry can
    fill the grid; failed before the fix (cue button never appeared).
- 2026-12-02: fixed in `src/frontend/cueStore.js`. A failed or invalid reply
  keeps the cues the store has (`fetchCues`, `:200`) and `loadCuesFromServer`
  (`:185`) schedules a background retry with exponential backoff - 1, 2, 4, 8,
  16 s, then it gives up with a console error (`LOAD_RETRY_DELAYS_MS`, `:16`;
  `scheduleLoadRetry`, `:28`). A successful retry stores the list and redraws
  the grid. Any `cues-updated` broadcast (the server's full list) cancels
  pending retries, and a retry already in flight is then ignored (a
  generation counter), so it can't overwrite a newer list (`:82`). Related
  hardening in `src/frontend/renderer.js` (made for WO-076): a request whose
  socket closes now fails at once instead of after the 10 s timeout, so a
  retry isn't held up by a dead connection.
- 2026-12-02: `test.fail` markers removed; both tests pass. Full
  `npx playwright test` run - see the result in the WO-076 entry (same run).

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
