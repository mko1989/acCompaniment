# WO-084: `move_path` can delete the file on a case-only rename (case-insensitive disk)

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | File handling (nodefs) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `nodefs.rs` (suspected), during the 500-line split) |
| Reproduction test | `rust/app/src/core/nodefs/tests.rs` - `move_path_changes_only_the_case` (skips itself on a case-sensitive temp folder) |
| Related | - |

## Feature
File handling (nodefs).

## Problem
`rust/app/src/core/nodefs/fs_extra.rs:128-133` compares resolved paths as strings. On macOS, moving `A.mp3` to `a.mp3` with overwrite: the destination "exists", the strings differ, so `remove(dest)` deletes the source itself. fs-extra compares inodes. No caller is known to hit it today.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Compare file identity (dev + inode), as fs-extra does. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced on this Mac's APFS (case-insensitive). Root cause confirmed in
  `move_path` (`rust/app/src/core/nodefs/fs_extra.rs:128-133`, before the fix): `Song.mp3` ->
  `song.mp3` with overwrite found the destination "existing", the resolved path strings
  differed, so `remove(dest)` deleted the source and the rename failed with `ENOENT` - the
  file was gone. Without overwrite the same move failed with "dest already exists.". The test
  (`#[ignore]` at first) failed with that `ENOENT`.
- 2026-12-02: fixed as fs-extra does (`checkPaths` / `areIdentical`): a new `same_file` compares
  `lstat` dev + inode on Unix; elsewhere (Windows - its file index is not in stable Rust) both
  paths are canonicalized, which resolves to the on-disk file whatever the case. A destination
  that is the source itself is not in the way: the rename just changes the case (or does
  nothing for the same path, as before). Two different names of one file (hard links) are
  refused with fs-extra's "Source and destination must not be the same." instead of a rename
  that would do nothing. The `#[ignore]` is removed; `move_path_over_another_file` was added
  (a different file: refused without overwrite, replaced with it; a file onto itself is left
  alone). Only built and tested on macOS: the `cfg(not(unix))` branch could not be compiled
  here (no Windows target installed).
- 2026-12-02: results: `cargo test --release` (56 lib tests) passes; the case test ran (did not
  skip) on this machine. Suites as in WO-080.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
