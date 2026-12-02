# WO-103 — The audio error banner covers Stop All

| | |
|---|---|
| Status | Done |
| Severity | High |
| Feature | Browser playback controls |
| Opened | 2026-12-02, from beta.3 CI |
| Reproduction test | test/e2e/app-shell.spec.js |

## Problem

The fixed full-width audio error banner intercepts pointer input over Stop All. Linux CI timed out clicking Stop All in the two-page playback test.

## Proposed solution

Give the banner its own space in the layout. A visible, dismissible audio error and a working Stop All button must coexist.

## What has been done

- Confirmed in [the main-branch CI run](https://github.com/mko1989/acCompaniment/actions/runs/46894965432).

- Reproduced the obstruction in Chromium by sending a multiline audio-engine-error through the WebSocket while a looping cue played. The original toolbar click timed out. The alert now occupies its own row in the app layout and long diagnostics scroll inside the message. The test stops playback with a normal button click, checks server state, and dismisses the alert. Both this regression and the original two-page playback test pass.

## Decision

- 2026-12-02, owner requested the fix.
