# WO-081: A failed metadata save is silent, and the upload still reports success

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | Media library (metadata) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `audio_files.rs` (confirmed by reading), during the 500-line split) |
| Reproduction test | `test/media-library.test.js` - "an upload whose library record cannot be saved fails and leaves nothing behind" |
| Related | - |

## Feature
Media library (metadata).

## Problem
`rust/app/src/core/audio_files/records.rs:13` says "errors are only logged", but lines 20-30 `return` without logging. If the save fails inside `add_file` (e.g. disk full), the upload reports success with a record never written; the next scan gives the file a new id and cues pointing at the old id break.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Log the error and fail the upload when its record can't be saved. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced by making `audio/metadata` read-only (`chmod 555`; skipped on
  Windows and as root, where that does not stop a write). Root cause confirmed:
  `save_audio_file_metadata` (`rust/app/src/core/audio_files/records.rs:14-33`, before the
  fix) returned `()` and dropped both the `ensure_dir` and the `write_json_atomic` error
  without logging, so `add_file` (`import.rs:176`) answered `success: true`. The reproduction
  test (`todo` at first) failed on the old binary: `success` was `true`.
- 2026-12-02: fixed. `save_audio_file_metadata` now logs the error and returns it
  (`NResult<()>`); the index is only updated after a successful write. Callers:
  - `add_file` (upload, import, project import): removes the file it just put in the library
    and fails with the error (`{ success: false, error }`, so the upload route answers 400, as
    for the other failures inside `addFile`, e.g. a failed move).
  - `replace_file`: fails with the error; with a new extension the new file is removed and the
    old version and its record stay; the index is rebuilt from disk.
  - `update_audio_file_metadata` (PUT `/api/audio/:id`): `{ success: false, error }`.
  - `ensure_metadata_for_discovered_file` and the hash filled in by `record_for_library_file`:
    logged only - the file stays listed (its id lasts until the next scan), and a missing hash
    is worked out again.
  `todo` removed. Results as in WO-080 (same suites).

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
