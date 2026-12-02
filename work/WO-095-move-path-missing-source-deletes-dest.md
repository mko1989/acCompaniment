# WO-095: `move_path` deletes the destination when the source is missing

| | |
|---|---|
| Status | Done |
| Severity | Medium |
| Feature | File handling (nodefs) |
| Opened | 2026-12-02, by Claude (found by the WO-080..088 fix agent, while fixing WO-060..089) |
| Reproduction test | `rust/app/src/core/nodefs/tests.rs` — `move_missing_source_keeps_destination` |
| Related | - |

## Feature
File handling (nodefs).

## Problem
`rust/app/src/core/nodefs/fs_extra.rs` (`move_path`): with overwrite, a missing source still gets `remove(dest)` before the rename fails with ENOENT, so the destination is lost. fs-extra checks the source first.

## Proposed solution
Check the source exists before removing anything. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

- 2026-12-02 — Reproduced with `move_missing_source_keeps_destination`. The destination disappeared before the fix. move_path now checks source metadata before touching the destination and uses the native replacement rename for ordinary files.

- 2026-12-02 — The six nodefs unit tests passed, including the missing-source, case-only rename, and overwrite cases. Cross-volume regular file replacements stage the copy beside the destination before renaming it.

## Decision
- 2026-12-02 — Codex, while continuing the open work orders. Preserve existing data when the source cannot be moved.
