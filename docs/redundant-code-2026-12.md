# Redundant code found during the 500-line split (2026-12-02)

Found while splitting the files over 500 lines. Nothing here has been removed:
the split only moved code. Bugs found at the same time are work orders
WO-060 to WO-088. Paths are for the layout after the split.

## Rust server and engine (`rust/app/src/`)

**Left over from the differential check against Node** (its driver,
`rust/scripts/drive-data.js`, is gone; nothing calls these):
- `CueManager::debug_state` (`core/cue_engine/events.rs:147`), `CueManager::advance_clock` (`events.rs:40`)
- `AudioEngine::as_any_mut` (`core/cue_engine/mod.rs`, implemented in `audio/engine/audio_engine.rs` and `server/engine.rs`)
- the injectable `rng` field on `CueManager` (`core/cue_engine/mod.rs:174`)

**No callers:**
- `CueManager::stop_all` (`core/cue_engine/transport.rs:74`), `CueDataManager::set_current_workspace` (`core/cues/workspaces.rs:70`)
- `AudioEngine::set_playback_end_callback` / `set_playback_advance_callback` / `set_engine_error_callback`: no-ops in both engines; events come through `take_events`
- Unreachable `Ok(Value::Null)` after an endless loop (`core/audio_files/import.rs:195`); `let _ = e;` (`server/ws/mod.rs:355`)
- `toggle_cue` is an alias of `trigger_cue` (`core/cue_engine/trigger.rs:30`)

**Duplicates:**
- `js_max`/`js_min` twice: `core/cue_engine/helpers.rs:25,32` and `core/soundboard_mixer/mod.rs:24,37` (the latter orders -0/+0 like JS)
- `js_trim` (`core/cue_engine/helpers.rs:102`) = `s.trim_matches(jsv::is_js_space)`, already used in `cues`
- the mixer driver's `truthy` (`core/soundboard_mixer/driver.rs:15`) ≈ `jsv::truthy_opt`
- `Math.max(0, Number(x) || 0)` in `fade_out_ms_for` (`trigger.rs:91`) and `stop_cue_playback` (`transport.rs:82`)
- `navigate_playlist_now` / `jump_now` (`core/cue_engine/playlist.rs:21`, `:73`) repeat the restart-or-cue block
- `PUT /api/config` validates the merged config (`server/routes/config.rs:28`) and `update_config` validates it again (`core/config.rs:143`); `propagate_config` and `save_app_config` (`server/ws/invoke.rs:135`) apply and broadcast config the same way
- the "thrown → 500, success → 200, else 400" response block (~20 times across `server/routes/`); pagination in `routes/audio.rs` and `routes/workspaces.rs`
- `add_file` / `replace_file` share the discard-on-error pattern (`core/audio_files/import.rs`); the `cwd` + `=X:` block in `nodepath_win32/resolve.rs` (`resolve` and `relative`)
- `audio/decode.rs:64` parses the file again only for its channel tags (each decode reads the file twice)
- small: an arm equal to `_` in `with_hidden_cues` (`core/cues/mod.rs:324`); an always-`Some` in `create_workspace` (`core/cues/workspaces.rs:117`)
- `get_all_audio_files` checks a `Vec` with `contains`, O(n²) in library size (`core/audio_files/records.rs:101`)

**Endpoints with the same job, or no caller in the UI** (check Companion and the
recorded replay cases before removing any):
- `/api/workspaces` (POST, `:id/load`) = `/api/projects` (POST, `:id/open`); all of `/api/workspaces/*` has no UI caller
- `GET /api/cues/status/playback` = `GET /api/remote/status`
- no UI caller: `/api/audio/import`, `/api/audio/validate`, `/api/audio/search/:q`, `/api/audio/stats/overview`; WebSocket `get-crossfade-mode` / `set-crossfade-mode` (no caller, not even tests); `get-media-duration` (tests only)

## Tray (`rust/tray/src/`)
- the "adopt the server" block twice: `supervisor/spawn.rs` `adopt_if_healthy` and `supervisor/exit.rs` `handle_port_conflict`

## Browser UI (`src/frontend/`)
- `ui/cueGrid/time.js`: `updateCueButtonTime` / `updateCueButtonTimeWithData` are near-duplicates, and every `playback-time-update` runs both - `ui/core/playbackStatus.js:67` writes the time, then `:77` -> `updateButtonPlayingState` -> `updateCueButtonTime` overwrites it from the audio controller's cache, rebuilding the name HTML and the status `<img>` each tick (`ui/cueGrid/buttonState.js:191`, `:201`)
- never called: `updateAllCueButtonTimes` (`ui/cueGrid/time.js:174`), `getDragAfterElement` (`ui/cueGrid/dragReorder.js:252`, `propertiesSidebarUtils.js` has its own), `updateTrimProperty` (`ui/waveformControls.js:40`)
- `dragDrop.initializeCueButtonDragDrop` doesn't exist (`ui/cueGrid.js:115`, `:262`): both calls are dead
- unreachable: the crossfade-text branch of `updateButtonPlayingState` (`ui/cueGrid/buttonState.js:64-101`, every caller passes `null`); `if (!activeAppConfig)` (`ui/core/fileDrop.js:56`); the `acSend` fallback in the waveform class (its `audioController` is always null)
- unused: `cueButtonMap`, `dragOverCueId` (`ui/cueGrid/context.js:8-9`); `formatTime` import (`ui/cueGrid.js:5`); `websocketBindings` in `ui.js`; `window.uiModules`, `refreshCueGrid`, `getCurrentAppMode` exports; `milliseconds` (`ui/waveformControls/display.js:210`, `ui/waveformControls.js:202`); `cueStore` set twice in the waveform `init` (`:133`)
- `formatWaveformTime` copies the class's `formatTime`; `dragDropHandler.js:106`/`:165` "Direct" fallbacks duplicate `ui/core/fileDrop.js` and aren't reached
- `defaultVolume` read from config, but no such field (`ui/core/fileDrop.js`): new cues always get 1.0
- settings DOM refs never used (`configSidebar`, `configHttpRemotePortGroup`, `configHttpRemoteLinksGroup`) or always null (`configCuesFilePath`, `configAutoLoadLastWorkspace`, `configLastOpenedWorkspacePath`, `configDefaultCueType` - not in `index.html`), in `ui/appConfigUI/dom.js`; a `blur` listener on top of `change` for the port field (`ui/appConfigUI.js:116`)
- Electron leftovers are now only comments ("Changed from ipcRenderer…", `Companion_soundboard/src/renderer` headers); nothing reaches `window.electronAPI` or ipc
