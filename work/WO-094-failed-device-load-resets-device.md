# WO-094: A failed device-list load makes the next settings save reset the output device

| | |
|---|---|
| Status | Open |
| Severity | Medium |
| Feature | Settings (audio output device) |
| Opened | 2026-12-02, by Claude (found by the WO-075/077/078/079 fix agent (noted in WO-079), while fixing WO-060..089) |
| Reproduction test | Not written yet |
| Related | - |

## Feature
Settings (audio output device).

## Problem
When `loadAudioOutputDevices` fails (`src/frontend/ui/appConfigUI/devices.js`, `catch`), the dropdown becomes "System Default (server unavailable)" while `savedUiConfig` still holds the configured device; the next save of any setting sends `audioOutputDeviceId: 'default'`. Same kind as WO-001.

## Proposed solution
On failure keep showing (and keep) the configured device. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

## Decision
Pending.
