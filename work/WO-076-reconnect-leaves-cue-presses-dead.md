# WO-076: After the WebSocket reconnects, clicking cues does nothing until a reload

| | |
|---|---|
| Status | Done |
| Severity | High |
| Feature | Browser UI (reconnect after a server restart) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for the frontend (confirmed by reading; checked by Claude), during the 500-line split) |
| Reproduction test | `test/e2e/app-shell.spec.js` - "after the connection drops and comes back, clicking a cue plays it"; also "after a reconnect, a cue that stopped while the page was cut off no longer shows as playing" |
| Related | - |

## Feature
Browser UI (reconnect after a server restart).

## Problem
`src/frontend/renderer.js:51-60` reconnects with a new `WebSocket`, but `src/frontend/audio/audioController.js:276` keeps the socket it was given at init (`renderer.js:328`); its send (`audioController.js:26`) then refuses with "not connected". The server restarts while the page is open: the grid repaints from the reconnect broadcast, cue presses do nothing.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Have the audio controller send through the renderer's current socket (e.g. the `websocketBindings.send`), not a copy. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. Root cause confirmed: `initWebSocket`'s `onclose`
  (`src/frontend/renderer.js:51-60`) reconnects with a new `WebSocket`, but
  `audioController.init` (`src/frontend/audio/audioController.js:274-276`)
  kept the socket it was given at start-up (`src/frontend/renderer.js:328`),
  and its `sendServerMessage` (`audioController.js:25-31`) refused with "not
  connected" from then on: cue presses, Stop All, XFADE and the playlist
  arrows all went through it. The test drops the connection with the new
  `routeAppWebSocket` helper (`test/e2e/helpers.js`: Playwright
  `page.routeWebSocket`, closing the server side as a restart would; the page
  reconnects after its 3 s delay and the test waits for the server's second
  cue list). "after the connection drops and comes back, clicking a cue plays
  it" failed before the fix (cue status stayed "stopped").
- 2026-12-02: checked every other module for a captured socket. None: the
  cue store, UI, app config, properties sidebar, modals and waveform modules
  all hold the `websocketBindings` object, whose `send`/`invoke` read the
  renderer's current socket. Two related problems in the renderer, fixed
  here: `invoke` added its reply listener to the socket current at the call
  but removed it on timeout from whatever socket was current then, and a
  request whose socket closed waited out the full 10 s; and
  `export { websocket }` invited the same copy-the-socket mistake (nothing
  imported it).
- 2026-12-02: re-sync after a reconnect. The server sends a new connection
  the cue list, then `cue_status` only for cues playing, paused or cued
  (`rust/app/src/server/ws/mod.rs`, `send_initial_data`), plus crossfade
  mode, config and workspace. The page kept its playback state from before
  the drop, so a cue that stopped while it was cut off still showed as
  playing after the reconnect. Test "after a reconnect, a cue that stopped
  while the page was cut off no longer shows as playing" failed before the
  fix (button kept `playing`). Crossfade mode, config and the workspace are
  re-sent whole and were already handled.
- 2026-12-02: fixed.
  - `src/frontend/audio/audioController.js`: `init(cueStore, bindings)` takes
    the renderer's `websocketBindings`; `sendServerMessage` (`:28`) sends
    through `websocketBindings.send`. New `clearServerPlaybackState()` (`:75`).
  - `src/frontend/renderer.js`: the socket stays private to the renderer,
    the one source of truth (`websocket` is no longer exported); the audio
    controller is given `websocketBindings` (`:365`); `send` returns whether
    the message went out; `invoke` uses the socket the request went out on
    for its listeners, clears its timeout on a reply, and fails at once if
    that socket closes (`:230`). On a reconnect's `open` - which comes before
    any message on the new socket - `handleReconnected` (`:91`) clears the
    cached playback state; the server's cue list that follows redraws every
    button from it, and its `cue_status` messages mark what is still
    playing, paused or cued.
- 2026-12-02: `test.fail` markers removed; both tests pass (the first also
  checks Stop All works after the reconnect).
- 2026-12-02: full `npx playwright test` (with WO-060, WO-073 and WO-074):
  196 passed, 1 failed - "remote page: a continue playlist stays playing
  across its items and goes idle at the end" (`playlist-playback.spec.js`),
  a timing check on the /remote page, which loads none of the changed files;
  it passed on a rerun (machine loaded by parallel test runs).

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
