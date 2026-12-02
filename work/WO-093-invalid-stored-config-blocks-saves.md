# WO-093: One invalid value in the config file makes every settings save fail

| | |
|---|---|
| Status | Open |
| Severity | Medium |
| Feature | Settings (server config) |
| Opened | 2026-12-02, by Claude (found by the WO-075/077/078/079 fix agent (noted in WO-077), while fixing WO-060..089) |
| Reproduction test | Not written yet |
| Related | - |

## Feature
Settings (server config).

## Problem
`rust/app/src/core/config.rs:143` (`update_config`) validates the whole merged config, not the changed fields; `load_config` (`:70`) loads the file unchecked. With e.g. `crossfadeTime: 0` stored, every save from the sidebar fails with "Crossfade time must be between 100ms and 10000ms", whatever was changed.

## Proposed solution
Validate (and repair to defaults, with a log line) the config on load; validate only changed fields on update. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

## Decision
Pending.
