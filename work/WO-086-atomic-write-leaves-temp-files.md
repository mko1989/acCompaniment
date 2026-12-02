# WO-086: A failed atomic JSON write leaves its temp file behind

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | File handling (metadata, projects) |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `nodefs.rs` (suspected), during the 500-line split) |
| Reproduction test | `rust/app/src/core/nodefs/tests.rs` - `write_json_atomic_cleans_up_after_a_failure` |
| Related | - |

## Feature
File handling (metadata, projects).

## Problem
`rust/app/src/core/nodefs/fs_extra.rs` (`write_json_atomic`, ~189): the `.tmp.<pid>.<ms>.<n>` file isn't removed when the write, fsync or rename fails. The index ignores them, but they accumulate.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Remove the temp file on failure. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: reproduced: a non-empty folder where the file should go makes the final rename
  fail; `project.json.tmp.<pid>.<ms>.<n>` stayed next to it. Root cause confirmed in
  `write_json_atomic` (`rust/app/src/core/nodefs/fs_extra.rs:178-189`, before the fix): each `?`
  after creating the temp file returned without removing it.
- 2026-12-02: fixed: open, write, fsync and rename run as one step; on any error the temp file
  is removed (best effort) and the error returned unchanged. `#[ignore]` removed;
  `write_json_atomic_writes_the_file` added (two writes, one file, the latest content). Results
  as in WO-084.
- 2026-12-02: noted, not changed: `audio/pcm_cache.rs` `store` has its own
  `json.tmp.<pid>` write with the same gap; it is not `write_json_atomic` and was left alone
  (reported to the lead).

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
