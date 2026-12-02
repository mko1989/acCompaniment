# WO-059: The cue grid stays empty until the server's audio device list arrives

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Browser UI startup (cue grid); server audio device listing |
| Opened | 2026-12-02, by the owner (seen after starting the server from the terminal and hard-refreshing: "the cue grid was empty for at least 30s") |
| Reproduction test | `test/e2e/app-shell.spec.js` - "the cues appear even when the server is slow to list its audio devices" |
| Related | - |

## Feature
When the browser UI opens, it connects to the server and shows the
project's cues in the grid. The audio output device list (for the settings
sidebar) is loaded at the same time.

## Problem
The owner started the server (`npm run start`) and hard-refreshed the page;
the cue grid stayed empty for at least 30 s before the cues appeared.

Not reproduced as such: on a copy of the owner's data (10 cues) the grid
fills in ~1 s, and `GET /api/audio/output-devices` answers in ~17 ms. What
the investigation confirmed is that the first render waits on every step of
start-up before it, the audio device list included, so any one slow step
leaves the grid empty:

- `src/frontend/renderer.js:298-349`: start-up is one `await` chain -
  WebSocket, then `appConfigUI.init` (303), then `ui.init`, `cueStore.init`
  (321), `audioController.init`, and only then `ui.loadAndRenderCues()` (349).
- `src/frontend/ui/appConfigUI.js:57` -> `forceLoadAndApplyAppConfiguration`
  (247-262): `invoke('get-app-config')` (10 s timeout, `renderer.js:239-242`),
  then `await loadAudioOutputDevices()` -> `fetch('/api/audio/output-devices')`
  (`ui/appConfigUI/devices.js:45`), with no timeout.
- The server sends the cue list as soon as the WebSocket connects (seen at
  ~0.6 s). It is not lost - `renderer.js:94` queues it and `:277-285` replays
  it when `cueStore.init` registers (`renderer.js:321`), despite the warning
  at `:92` - but that registration comes after `appConfigUI.init`, so the
  grid draws only then.
- A further way to an empty grid: if `get-cues` fails or times out (10 s),
  `cueStore.loadCuesFromServer` sets `cues = []` (`cueStore.js:158`, `:163`)
  and `ui.loadAndRenderCues` draws "No cues yet" over the cues the queued
  broadcast drew, until the next broadcast.
- Server side, `GET /api/audio/output-devices` (`rust/app/src/server/routes.rs:718`)
  runs inside `op`, i.e. holding the core lock, and calls
  `DeviceRegistry::devices()` (`rust/app/src/audio/devices.rs:89`), which
  probes every CoreAudio device on each call. While a probe is slow, every
  other request that needs the core waits as well - not only the page's
  start-up but also cue presses from the UI, the remote and Companion.

Likely trigger (suspected, not confirmed): CoreAudio answering slowly while
it loads a virtual device driver. This Mac has several (NDI Audio, NoMachine
Audio Adapter, Microsoft Teams Audio, BlackHole); those can take seconds to
answer, e.g. shortly after login or while their helper service starts.

The reproduction test holds `/api/audio/output-devices` back for 15 s and
expects the cue to be visible within 3 s; it fails (the grid stays empty).

Line numbers re-verified 2026-12-02 after the 500-line split of
`appConfigUI.js` and `ui.js`. Worst case without a hang: ~10 s (config) +
the device probe (unbounded) + 10 s (cues).

## Proposed solution
Options (they combine):

A. **UI: draw the cues without waiting for the device list** (recommended).
   Load the device list in the background and fill the Audio Output select
   when it arrives; keep the cue list pushed on connect instead of dropping
   it (or register the store's callback before anything else is awaited).
   Fixes the empty grid whatever the cause of the slow step.
B. **Server: don't probe devices under the core lock** (recommended as well).
   Keep the last device list and answer from it; probe on a separate thread,
   refreshing on a device-change notification and when the list is asked for
   (with a time limit). Stops a slow CoreAudio from also stalling cue presses.
C. **Only a timeout** on the device fetch in the UI. Smallest change, but the
   grid still waits up to the timeout and the server still stalls.

Recommendation: A and B.

Acceptance: the reproduction test passes; with the device list delayed, the
cue grid still shows within 3 s, the device select fills in when the list
arrives; a server-side test that a slow probe doesn't block `GET /api/cues`
(if B).

## What has been done
- 2026-12-02: investigated on a copy of the owner's data dir (APFS clone in
  the session scratchpad, server on port 4555): first cue button at ~1.0 s,
  device list ~17 ms; console log showed the dropped `cues-updated`. Read the
  start-up chain and the device route. Reproduction test written
  (`test.fail` with WO-059); it fails on the current code.
- 2026-12-02: corrected the Problem section (from the frontend split
  agent's reading, checked): the cue list pushed on connect is queued and
  replayed, not dropped; the grid still waits for it until `cueStore.init`.
  Added the `get-cues` failure path. Line numbers updated to the split files.
- 2026-12-02: A implemented. `src/frontend/ui/appConfigUI.js`
  (`forceLoadAndApplyAppConfiguration`) no longer awaits
  `loadAudioOutputDevices()`; it handles its own errors. Saving was checked
  first: only changed fields are saved and the configured device is shown
  before the list arrives, so a background load can't overwrite the device
  setting. `test.fail` removed from the reproduction test, which now holds
  the list back 6 s, expects the cue within 3 s, then the dropdown to fill
  with every device. app-shell + config-sidebar e2e: 32 passed.
- 2026-12-02: B implemented.
  - `rust/app/src/audio/devices.rs` -> `devices/mod.rs` + `devices/coreaudio.rs`
    (it was 490 lines; the CoreAudio probe moved as is). New:
    `probe_devices()`, `probe_within(probe, limit, busy)` (own thread, at most
    `limit`, one at a time), `Registry::merge(found)` (what `devices()` did
    after probing) and `Registry::known()`.
  - `AudioEngine::output_devices_from(probed)` (`core/cue_engine/mod.rs`,
    default: the old `output_devices()`); `CpalEngine` merges the probed list,
    or answers the known list when the probe was slow
    (`audio/engine/audio_engine.rs`).
  - `GET /api/audio/output-devices` (`server/routes/audio.rs`) probes with
    `probe_within(.., 2 s, &PROBING)` on a blocking thread before `op`, so
    the core lock is only taken to number and format the list.
  - Tests: `a_slow_probe_is_given_up_on_after_the_limit_and_runs_one_at_a_time`,
    `a_merged_probe_keeps_each_devices_number_and_numbers_new_ones`. clippy
    clean.
  - Not changed: the engine still probes under the lock when it opens a
    stream or changes device (`registry.resolve`), which needs a fresh list.
    A slow CoreAudio still delays the first cue press after start-up.
  - Not changed: the `get-cues` failure path above (the store wipes the grid
    on a failed or timed-out `get-cues`) - outside the decision; WO-060.
- 2026-12-02: verified with everything merged (the 500-line split included):
  `cargo fmt --check` and `clippy -D warnings` clean (app, tray); `npm test`
  - Rust tests ok (48 lib incl. the 2 new), node unit 8, smoke 314, e2e 189
  (incl. the reproduction test); replay 166/167 (the one failure is the
  machine's network interface name, WO-089).

## Decision
- 2026-12-02, owner: "both" - A (the UI draws the cues without waiting for the
  device list) and B (the server lists devices outside the core lock).
