# WO-087: `get-media-duration` re-reads whole files under the core lock, every time

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Media durations (performance) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `audio_files.rs` (confirmed by reading), during the 500-line split) |
| Reproduction test | `test/media-library.test.js` - "the duration of a file found in the folder is probed once and kept in its record" |
| Related | - |

## Feature
Media durations (performance).

## Problem
Records for files found in the folder (`ensure_metadata_for_discovered_file`, `rust/app/src/core/audio_files/records.rs:67`) are never probed and have no `duration`; each WebSocket `get-media-duration` for one falls through to `validate_audio_file`, which reads the whole file (up to 100 MB, `core/probe/mod.rs:155`) while holding the core lock, and doesn't save the result. Every other request waits meanwhile.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Save the probed duration in the record; probe outside the core lock. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced: a WAV dropped into the library folder, then `get-media-duration` over
  the WebSocket; the duration came back but neither the listed record nor its JSON on disk had
  one. Root cause confirmed: `media_duration` (`rust/app/src/server/ws/invoke.rs:149-173`,
  before the fix) ran inside `op` (the core lock) and fell through to `validate_audio_file`
  (`core/audio_files/import.rs:15`), which reads the whole file (`core/probe/mod.rs:155`), and
  nothing stored the result. The test (`todo` at first) failed: "the record has the duration".
- 2026-12-02: fixed in three steps (`server/ws/invoke.rs` `media_duration`): (1) under the lock,
  `known_duration` looks the file up as before and answers from `metadata.duration` /
  `duration` when the record has one; otherwise it hands back the record id and an
  `AudioValidator`; (2) with no lock, on a blocking thread, `AudioValidator::check` does what
  `validateAudioFile` did (now split out in `core/audio_files/import.rs`;
  `validate_audio_file` is a thin wrapper, so POST `/api/audio/validate` is unchanged); (3)
  under the lock, `AudioFileManager::remember_duration` (`records.rs`) writes the duration into
  the record and saves it - unless the record's path changed, it already has a duration (e.g.
  a Replace meanwhile) or the file's size / mtime changed since the probe. The answer and the
  errors are the same as before. `todo` removed. Results as in WO-080.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
