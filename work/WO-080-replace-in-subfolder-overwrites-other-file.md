# WO-080: Replacing a file in a library subfolder moves it to the root and can overwrite another file

| | |
|---|---|
| Status | Done |
| Severity | High |
| Feature | Media library (Replace file) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `audio_files.rs` (confirmed by reading; checked by Claude), during the 500-line split) |
| Reproduction test | `test/media-library.test.js` - "Replace keeps a file in its subfolder and never touches a same-named file elsewhere" |
| Related | - |

## Feature
Media library (Replace file).

## Problem
`rust/app/src/core/audio_files/import.rs:257` sets `target_name = basename(rec_path)`, dropping the subfolder. With the same extension nothing checks for a name clash, and `move_path(.., overwrite = true)` (`:273`) replaces whatever is at `audio_dir/<name>`; `:275` then deletes the original. Library has `x.mp3` (record A) and `sub/x.mp3` (record B, from the recursive scan); replacing B overwrites A's audio - A now plays B's new audio with a stale hash - and B's `relativePath` becomes `x.mp3`. Probably carried over from the Node original.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Keep the replacement in the original's folder (use the record's relative path), and never overwrite a file that belongs to another record. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced. Root cause confirmed in `replaceFile`
  (`rust/app/src/core/audio_files/import.rs:257`, before the fix): the target name was
  `basename(record.path)`, joined to the library root (`:271`); with the same extension
  nothing checked for a clash, `move_path(.., overwrite = true)` (`:273`) replaced the root
  file of that name and `:275` deleted the original in the subfolder. With a new extension the
  free name was looked for in the root (`:265`), so the file still moved to the root. The
  reproduction test (`todo` at first) failed on the old binary with `relativePath`
  `'Twin.wav'` where `'sub/Twin.wav'` was expected.
- 2026-12-02: fixed in `replace_file` (`rust/app/src/core/audio_files/import.rs`): the new
  version goes where the old one is - the record's own file with the same extension, otherwise
  a free name (`Name.ext`, `Name (2).ext`, ...) in the record's own folder - and
  `relativePath` comes from the target (`PathManager::to_relative_path`), so it keeps the
  subfolder. `move_path` overwrites only when the target is the record's own file, so another
  record's file is never replaced, even if one appeared meanwhile. The old version is removed
  only once the new record is saved (see WO-081). Files at the library root behave exactly as
  before. `todo` removed; the test also covers a new extension in a subfolder
  (`sub/Swap.wav` -> `sub/Swap.flac`, nothing in the root).
- 2026-12-02: results: `test/media-library.test.js`, `audio-files`, `websocket-protocol`,
  `relative-data-dir`, `moved-data-dir`, `projects`, `api-extras` all pass;
  Playwright `media-library.spec.js` + `file-handling.spec.js` 23 passed; `cargo test
  --release`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` clean; the
  recorded HTTP replay 166/167 (only 1002, WO-089) - no recorded case changed.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
