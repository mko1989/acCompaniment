# WO-079: A settings edit made while the device list loads is not saved

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Settings sidebar |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `appConfigUI.js` (suspected), and WO-059, during the 500-line split) |
| Reproduction test | `test/e2e/config-sidebar.spec.js` - "a setting changed while the device list is loading is saved (WO-079)" and "a setting changed just before the device list arrives is saved (WO-079)" |
| Related | WO-059 |

## Feature
Settings sidebar.

## Problem
`src/frontend/ui/appConfigUI.js:132` ignores field changes while `isLoadingDevices`; and a device-list reload during the 500 ms save debounce snapshots `savedUiConfig` with the unsaved edit (`ui/appConfigUI/devices.js:68`), so the debounced save finds no change. Since WO-059 the list loads in the background after the UI is usable, so the window is reachable.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Don't suppress user changes during the device load (programmatic changes fire no `change` events); take the `savedUiConfig` snapshot only of the device fields. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced both halves. (1) With `**/api/audio/output-devices` held back
  by `page.route`, the crossfade time was edited in the open sidebar: never saved
  (`handleAppConfigChange` returned early while `isLoadingDevices`,
  `ui/appConfigUI.js:132`). (2) After the list had loaded, the crossfade time was edited
  and the list reloaded at once (`loadAudioOutputDevices()`, as on a `devicechange`, with
  the route answering immediately): never saved. The reload's
  `setSavedUiConfig(gatherConfigFromUI())` (`ui/appConfigUI/devices.js:68`) took the
  whole form, unsaved edit included, as saved, so the debounced save 500 ms later found
  nothing changed. Both failed with `Expected: 4321, Received: 2000`.
- 2026-12-02: verified the suppression wasn't needed: the device load sets the dropdowns
  only from code (`innerHTML`, `.value`), which fires no `change` events, so only user
  edits ever reached `handleAppConfigChange` during the load.
- 2026-12-02: found that removing the suppression alone would open a WO-001-style hole:
  the load emptied the device dropdown to "System Default" *before* the fetch
  (`devices.js:38-43`), so a save of another setting during the load would have sent
  `audioOutputDeviceId: 'default'` and replaced the configured device.
- 2026-12-02: fixed.
  - `ui/appConfigUI.js`: `handleAppConfigChange` no longer ignores changes during the
    device load (`isLoadingDevices` removed from `devices.js` too).
  - `ui/appConfigUI/devices.js` `loadAudioOutputDevices`: the dropdowns keep what they
    show until the list is in, then the options are swapped in at once
    (`replaceChildren`). The `savedUiConfig` snapshot updates only the device fields
    (`audioOutputDeviceId`, `audioOutputChannelCount`), and not one that has an unsaved
    change; that field also keeps the user's choice through the reload instead of being
    reset to the configured value (`selectConfiguredDevice` takes the value to select
    as an optional argument). The error path is unchanged.
  - `index.html`: the device dropdown starts with a "System Default" option, so it shows
    that while the first list loads (the load no longer puts one in before fetching).
- 2026-12-02: tests (`test/e2e/config-sidebar.spec.js`). Removed the `test.fail` markers
  from both reproduction tests and added "a configured device stays configured when
  another setting saves while the device list loads (WO-079)", "the device dropdown shows
  "System Default" while the list loads" and "a device picked while the list reloads
  stays picked and saves (WO-079)". `config-sidebar.spec.js` and `app-shell.spec.js` (incl.
  "the cues appear even when the server is slow to list its audio devices"): all passed.
- 2026-12-02: found while doing this, not fixed (reported to the owner for a work
  order): when the device list fails to load, the dropdown is replaced by "System Default
  (server unavailable)" (`devices.js`, the `catch` in `loadAudioOutputDevices`) but
  `savedUiConfig` still holds the configured device, so the next save of *any* setting
  sends `audioOutputDeviceId: 'default'` and replaces the configured device.
- 2026-12-02: verified: full `npx playwright test` (with the fixes for WO-075, WO-077,
  WO-078 and WO-079 together): 199 passed, none failed or flaky.
- 2026-12-02 (Claude, merging): the `index.html` change (the device select
  starts with a "System Default" option) changes the served page, so the
  recorded replay cases `1047-static-root` and `1049-static-index` were
  updated with the same one-line change; nothing else differs.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
