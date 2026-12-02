# WO-077: A crossfade time of 0 shows as 2000 in settings

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Settings sidebar |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `appConfigUI.js` (confirmed by reading), during the 500-line split) |
| Reproduction test | `test/e2e/config-sidebar.spec.js` - "a crossfade time of 0 shows as 0, not 2000 (WO-077)" |
| Related | - |

## Feature
Settings sidebar.

## Problem
`src/frontend/ui/appConfigUI.js:160`: `crossfadeTime || 2000` where the other fields use `??`. Only changed fields are saved, so 0 isn't overwritten, but the form shows 2000.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Use `?? 2000`. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced, and the premise corrected. The server refuses to *save* a
  crossfade under 100 ms (`validate_config`, `rust/app/src/core/config.rs:281`), so a 0
  can't arrive through the API, but `load_config` (`config.rs:70`) loads the config file
  as it finds it. A 0 there (written by hand, or by an older version) reaches the sidebar,
  and `populateConfigSidebar` showed it as 2000 (`ui/appConfigUI.js:160`:
  `crossfadeTime || 2000`). The test stands in for that file: `page.routeWebSocket` sets
  `crossfadeTime: 0` in the server's `get-app-config_response`. Failed with
  `Expected: "0", Received: "2000"`.
- 2026-12-02: fixed: `?? 2000`, like the other fields (`ui/appConfigUI.js:163`); the
  form's `gatherConfigFromUI` already used `??`. Removed the `test.fail` marker; the test
  passes, and fails again with the old line put back.
- 2026-12-02: found while doing this, not fixed (reported to the owner for a work
  order): with an out-of-range crossfade in the config file, every settings save fails.
  `update_config` validates the whole merged config (`config.rs:143`), not just the
  changed fields, so the stored 0 fails "Crossfade time must be between 100ms and
  10000ms" whatever the user changed. The sidebar now shows the 0 (and its `min="100"`
  marks it invalid), so the user can see which field to correct.
- 2026-12-02: verified: full `npx playwright test` (with the fixes for WO-075, WO-077,
  WO-078 and WO-079 together): 199 passed, none failed or flaky.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
