# WO-090: The /remote page keeps a stopped cue marked playing after a reconnect

| | |
|---|---|
| Status | Open |
| Severity | Low |
| Feature | Remote control page |
| Opened | 2026-12-02, by Claude (found by the WO-060/073/074/076 fix agent, while fixing WO-060..089) |
| Reproduction test | Not written yet |
| Related | - |

## Feature
Remote control page.

## Problem
`src/frontend/remote_control/remote.html` (`connect()`, ~lines 200-271) doesn't clear `liveState` when the socket reconnects; the server re-sends status only for active cues, so a cue that stopped while the page was cut off stays marked as playing. Presses still work (REST). Same problem WO-076 fixed for the main page.

## Proposed solution
Clear `liveState` on reconnect, before the server's re-sent state arrives. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

## Decision
Pending.
