# Work orders

Every bug is resolved through a work order - see "Bugs are resolved through
work orders" in [CLAUDE.md](../CLAUDE.md) for the workflow and template.

| WO | Title | Severity | Status | Decision needed |
|---|---|---|---|---|
| [WO-001](WO-001-config-save-resets-output-device.md) | Saving any setting in the config sidebar can move the show output to the system default device | Critical | Done | - |
| [WO-002](WO-002-rest-config-not-applied-to-engine.md) | Audio settings changed over REST are saved but not applied | Medium | Done | - |
| [WO-003](WO-003-playlist-items-use-cue-trim.md) | Playlist items all play with the cue's trim instead of their own | High | Done | - |
| [WO-004](WO-004-mono-files-3db-quiet.md) | Mono files play 3 dB quieter than the file | Medium | Done | - |
| [WO-005](WO-005-output-patch-drops-right-channel.md) | Patching both sides of a cue to one output drops the file's right channel | Medium | Done | - |
| [WO-006](WO-006-playlist-join-gap.md) | Up to 10.7 ms of silence between playlist items | Low | Done | - |
| [WO-007](WO-007-playlist-status-flicker.md) | A playing playlist briefly reads as "stopped" between items | Low | Done | - |
| [WO-008](WO-008-companion-play-cue-toggles.md) | Companion's "Play Cue" can pause, stop or restart a playing cue | Medium | Done | - |
| [WO-009](WO-009-audio-dropouts.md) | Audible dropouts during playback (investigation) | Medium | Won't fix | - (environmental; guard test kept) |
| [WO-010](WO-010-recordings-deleted-by-playwright.md) | Loopback suite recordings are deleted by the next Playwright run | Low | Done | - |
| [WO-011](WO-011-cross-built-installers-ship-mac-rtaudio.md) | Windows and Linux installers built on a Mac contain the macOS audio engine binary | Critical | Done | - |
| [WO-012](WO-012-windows-no-audio-devices-abort.md) | On Windows with no audio devices, probing devices aborts the process | High | Won't fix | - (Node app removed, ADR-020; Rust check in Wave C) |
| [WO-013](WO-013-shutdown-waits-for-websocket-clients.md) | Shutdown stalls and ends in SIGKILL while a WebSocket client is connected | Low | Done | - |
| [WO-014](WO-014-tests-read-voices-before-mixer-reports.md) | Smoke tests read the mixer's voices before the worker has reported them (intermittent failure) | Low | Done | - |
| [WO-015](WO-015-moved-data-dir-cues-silent.md) | After the data dir moves, no cue plays (files looked up at their old absolute path) | High | Done | - |
| [WO-016](WO-016-audio-settings-not-validated.md) | Invalid audio settings are saved, and then no cue plays | Medium | Done | - |
| [WO-017](WO-017-engine-stays-dead-after-failed-reopen.md) | After a failed engine reopen, no cue plays until the app restarts | Medium | Done | - |
| [WO-018](WO-018-nan-sample-right-channel.md) | A NaN sample on a file's right channel reaches the output and spoils other cues | Low | Done | - |
| [WO-019](WO-019-long-filenames-lose-extension.md) | Files with names over 200 characters can't be added (the extension is cut off) | Low | Done | - |
| [WO-020](WO-020-windows-reserved-filenames.md) | Windows reserved names (CON, NUL, COM1, ...) are used as library file names | Low | Done | - |
| [WO-021](WO-021-companion-test-misses-early-reply.md) | The Companion "play_cue" test can miss its reply (intermittent failure) | Low | Done | - |
| [WO-022](WO-022-playlist-index-out-of-range.md) | A playlist whose current item was removed can't be triggered | Medium | Done | - |
| [WO-023](WO-023-relative-data-dir-replace-deletes-file.md) | With a relative data dir, "replace file" deletes the file it just replaced | Medium | Done | - |
| [WO-024](WO-024-rust-voices-stale-after-stream-stall.md) | Rust core: the playback status can miss the last command when the stream has stalled | Low | Done | - |
| [WO-025](WO-025-rust-stream-dies-on-device-rate-change.md) | Rust core: when another app changes the device's sample rate, playing cues go silent and never end | High | Done | - |
| [WO-026](WO-026-retrigger-test-counts-boundary-slot.md) | The "play_new_instance" loopback test counts a segment boundary as a third copy (intermittent failure) | Low | Done | - |
| [WO-027](WO-027-rust-first-press-slower.md) | Rust core: a press just after the stream opens sounds ~15-20 ms later than on Node | Low | Won't fix | - (only in the first second after the stream opens) |
| [WO-028](WO-028-rust-overload-treated-as-dead-stream.md) | Rust core: an audio overload (xrun) or a default-device change is treated as a dead stream | Medium | Done | - |
| [WO-029](WO-029-rust-dropouts-not-reported.md) | Rust core: audio dropouts are not logged | Low | Done | - |
| [WO-030](WO-030-playlist-highlight-returns-after-stop.md) | A playlist item can stay highlighted in the properties sidebar after the playlist stops | Low | Done | - |
| [WO-031](WO-031-loopback-recorder-late-input-unnoticed.md) | Loopback suites: when the recorder itself loses input, the test fails instead of retrying | Medium | Done | - |
| [WO-032](WO-032-tray-interface-setting-has-no-effect.md) | The launcher's "Interface" setting (localhost / 0.0.0.0) is saved but never applied | Low | Done | - (the select is removed; the server listens on every interface) |
| [WO-033](WO-033-windows-checkout-crlf-breaks-recorded-fixtures.md) | On Windows, Git checks the recorded fixtures out with CRLF and the byte-for-byte tests fail | Medium | Done | - (tests only) |
| [WO-034](WO-034-replace-test-needs-ffmpeg-on-path.md) | The smoke test "Replace with a different file type..." needs an ffmpeg on the PATH | Low | Done | - (tests only) |
| [WO-035](WO-035-tray-tests-miss-exe-suffix.md) | The tray's supervisor tests look for the server without `.exe` on Windows | Low | Done | - (tests only) |
| [WO-036](WO-036-persisted-test-reads-temp-file.md) | The smoke test "the created cue was persisted to disk" can read a save's temp file after it is renamed | Low | Done | - (tests only) |
| [WO-037](WO-037-linux-playback-position-lags.md) | On Linux (CI, PulseAudio null sink) the playback position lags the clock | Medium | Open | - (on hold with Linux) |
| [WO-038](WO-038-windows-paths-not-recognised.md) | On Windows the server can't start: absolute Windows paths are taken as relative | Critical | Done | - (Windows) |
| [WO-039](WO-039-windows-static-path-traversal.md) | On Windows a request with `..\` could read files outside the browser UI folder | High | Done | - (Windows; security) |
| [WO-040](WO-040-typing-caret-jumps-on-update.md) | The cursor in a properties field can jump to the start when another cue is updated while typing | Medium | Open | - (intermittent) |
| [WO-041](WO-041-trim-drag-not-saved.md) | Dragging the trim region on the waveform is sometimes not saved (the test dragged before the sidebar had opened) | Low | Done | - (tests only) |
| [WO-042](WO-042-linux-plays-to-alsa-null.md) | On Linux the app can pick ALSA's "null" device, so nothing is heard and cues end at once | Critical | Done | - (Linux) |
| [WO-043](WO-043-tray-tests-need-staged-sidecar.md) | `npm run test:unit` fails on a fresh clone: the tray build needs the staged server | Low | Done | - (tests only) |
| [WO-044](WO-044-rtaudio-needs-pulse-headers.md) | `npm ci` fails on Linux without the PulseAudio headers | Low | Done | - (tests only) |
| [WO-045](WO-045-buffer-size-refused.md) | A device that refuses the configured buffer size plays nothing | Critical | Done | - (Linux, maybe Windows) |
| [WO-046](WO-046-windows-audio-file-not-found.md) | On Windows no cue plays: "Audio file not found" | Critical | Done | - (Windows) |
| [WO-047](WO-047-backups-same-millisecond.md) | Autosave backups made in the same millisecond overwrite each other | Low | Open | - |
| [WO-048](WO-048-release-signs-with-empty-certificate.md) | The macOS release build fails when no signing certificate is set | High | Done | - (release) |
| [WO-049](WO-049-windows-no-graceful-stop.md) | On Windows the server can't be stopped gracefully, so its last save is lost | High | Done | - (Windows) |
| [WO-050](WO-050-windows-smoke-hangs.md) | On Windows CI the smoke suite hangs after the project-restart tests | Medium | Done | - (Windows CI) |
| [WO-051](WO-051-relative-dir-test-across-drives.md) | The relative-data-dir test can't set up on Windows CI (temp folder on another drive) | Low | Done | - (tests only) |
| [WO-052](WO-052-release-misses-installers.md) | The draft release gets only the headless packages, not the installers | High | Done | - (release) |
| [WO-053](WO-053-windows-empty-console-window.md) | On Windows the tray app opens an empty console window | High | In progress | - (Windows) |
| [WO-054](WO-054-windows-playlist-stops-after-each-item.md) | On Windows a playlist set to "Continue to next item" stops after each item | High | Awaiting decision | - (Windows) |
| [WO-055](WO-055-human-press-retrigger-intermittent.md) | The human-length press test sometimes fails to find the cue name to press | Low | Done | - (tests only) |
| [WO-056](WO-056-playlist-highlight-flickers.md) | The playing playlist item's highlight in the sidebar flickers off on every time update | Medium | Done | - (properties sidebar) |
| [WO-057](WO-057-fade-countdown-format-jumps.md) | The fade countdown on a cue switches from seconds to milliseconds and jumps sideways | Low | Done | - (cue buttons) |
| [WO-058](WO-058-fade-color-hidden-under-mouse.md) | A fading cue under the mouse shows the hover color instead of the fade | Low | Done | - (cue buttons) |
| [WO-059](WO-059-cue-grid-empty-while-devices-load.md) | The cue grid stays empty until the server's audio device list arrives | Medium | Done | - (A and B) |
| [WO-060](WO-060-cue-store-wipes-grid-on-failed-get-cues.md) | A failed or timed-out `get-cues` empties the cue grid | Medium | Done | - |
| [WO-061](WO-061-sample-rate-change-plays-old-buffers.md) | After changing the sample rate, cached cues play at the wrong speed and pitch | High | Done | - |
| [WO-062](WO-062-audio-callback-allocates-peaks.md) | The audio callback allocates memory about every 100 ms while anything plays | Medium | Done | - |
| [WO-063](WO-063-ws-messages-run-out-of-order.md) | WebSocket messages from one client can be handled out of order | Medium | Done | - |
| [WO-064](WO-064-ws-new-client-stale-initial-state.md) | A client connecting during a change can be left with stale state | Low | Done | - |
| [WO-065](WO-065-stream-period-uses-requested-buffer.md) | The engine's period and "stream open" log use the requested buffer size, not the opened one | Low | Done | - |
| [WO-066](WO-066-full-event-queue-loses-complete.md) | A full engine event queue drops events; a cue can stay "playing" for ever | Low | Done | - |
| [WO-067](WO-067-remote-info-hardcoded-version.md) | `/api/remote/info` reports version 0.3.0 | Low | Done | - |
| [WO-068](WO-068-corrupted-workspace-backed-up-repeatedly.md) | A corrupted project file is copied into backups on every project listing | Medium | Done | - |
| [WO-069](WO-069-validate-cue-keeps-invalid-fields.md) | `validate_cue` lets invalid values of present fields through | Low | Done | - |
| [WO-070](WO-070-startup-unloadable-project-loses-edits.md) | When the last project fails to load at start-up, no project is open and edits are silently lost | Medium | Done | - |
| [WO-071](WO-071-put-workspace-overwrites-pending-edits.md) | `PUT /api/workspaces/:id` on the open project can lose recent edits and leaves the engine out of sync | Medium | Done | - |
| [WO-072](WO-072-queued-next-not-cleared.md) | `queued_next` isn't cleared by Stop All or a project switch | Low | Done | - |
| [WO-073](WO-073-reorder-listeners-pile-up.md) | Drag-to-reorder listeners pile up on the grid; one drop saves the order many times | Medium | Done | - |
| [WO-074](WO-074-drag-disabled-after-mode-switch.md) | Cues can't be dragged after switching from Show to Edit mode until something re-renders the grid | Medium | Done | - |
| [WO-075](WO-075-waveform-zoom-listeners-pile-up.md) | Waveform zoom gets faster each time a cue's properties are opened | Medium | Done | - |
| [WO-076](WO-076-reconnect-leaves-cue-presses-dead.md) | After the WebSocket reconnects, clicking cues does nothing until a reload | High | Done | - |
| [WO-077](WO-077-crossfade-zero-shows-2000.md) | A crossfade time of 0 shows as 2000 in settings | Low | Done | - |
| [WO-078](WO-078-waveform-time-shows-0-60.md) | The waveform time readout can show `0:60.000` | Low | Done | - |
| [WO-079](WO-079-config-edit-during-device-load-lost.md) | A settings edit made while the device list loads is not saved | Low | Done | - |
| [WO-080](WO-080-replace-in-subfolder-overwrites-other-file.md) | Replacing a file in a library subfolder moves it to the root and can overwrite another file | High | Done | - |
| [WO-081](WO-081-metadata-save-failures-silent.md) | A failed metadata save is silent, and the upload still reports success | Medium | Done | - |
| [WO-082](WO-082-tray-restart-dead-after-give-up.md) | The tray's "Restart Server" does nothing after the supervisor has given up | Medium | Done | - |
| [WO-083](WO-083-tray-never-running-after-slow-start.md) | The tray never shows "running" when the server takes over 60 s to start | Low | Done | - |
| [WO-084](WO-084-move-path-case-only-rename-deletes.md) | `move_path` can delete the file on a case-only rename (case-insensitive disk) | Low | Done | - |
| [WO-085](WO-085-tray-log-rotation-race.md) | The tray's server log rotation can lose the rotated log | Low | Done | - |
| [WO-086](WO-086-atomic-write-leaves-temp-files.md) | A failed atomic JSON write leaves its temp file behind | Low | Done | - |
| [WO-087](WO-087-media-duration-rereads-file-under-lock.md) | `get-media-duration` re-reads whole files under the core lock, every time | Medium | Done | - |
| [WO-088](WO-088-pcm-warm-thread-per-file.md) | A bulk upload starts one PCM-decoding thread per file at once | Low | Done | - |
| [WO-089](WO-089-replay-case-remote-info-expects-en0.md) | Recorded case 1002 fails unless the Mac's network interface is `en0` | Low | Done | - (tests only) |
| [WO-090](WO-090-remote-page-stale-state-after-reconnect.md) | The /remote page keeps a stopped cue marked playing after a reconnect | Low | Open | - |
| [WO-091](WO-091-drop-on-empty-grid-moves-cue-first.md) | Dropping a cue on the grid's empty space moves it to the first place | Low | Open | - |
| [WO-092](WO-092-first-get-cues-overwrites-newer-broadcast.md) | The first `get-cues` reply can overwrite a newer `cues-updated` broadcast | Low | Open | - |
| [WO-093](WO-093-invalid-stored-config-blocks-saves.md) | One invalid value in the config file makes every settings save fail | Medium | Open | - |
| [WO-094](WO-094-failed-device-load-resets-device.md) | A failed device-list load makes the next settings save reset the output device | Medium | Open | - |
| [WO-095](WO-095-move-path-missing-source-deletes-dest.md) | `move_path` deletes the destination when the source is missing | Medium | Done | - |
| [WO-096](WO-096-pcm-cache-store-leaves-temp.md) | `pcm_cache::store` leaves its temp file when the write fails | Low | Open | - |
| [WO-097](WO-097-replay-case-1002-one-interface.md) | Recorded case 1002 fails on a machine with two active network interfaces | Low | Open | - |
| [WO-098](WO-098-delete-workspace-route-deletes-open-project.md) | `DELETE /api/workspaces/:id` can delete the open project | Medium | Done | - |
| [WO-099](WO-099-null-cue-makes-project-unopenable.md) | One `null` entry in a project's cues makes the whole project impossible to open | Medium | Open | - |
| [WO-100](WO-100-old-workspace-routes-skip-cue-manager.md) | `POST /api/workspaces/save` and `GET /api/workspaces/:id` bypass the cue manager | Low | Done | - |
| [WO-101](WO-101-audio-thread-frees-large-buffers.md) | The audio thread can free large decoded buffers inside the callback | Medium | Open | - |
| [WO-102](WO-102-windows-supervisor-test-helper.md) | Windows Clippy rejects an unused supervisor test helper | Low | Done | - |
| [WO-103](WO-103-error-banner-blocks-stop-all.md) | The audio error banner covers Stop All | High | Done | - |
