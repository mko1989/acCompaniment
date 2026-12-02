# WO-067: `/api/remote/info` reports version 0.3.0

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | HTTP remote API |
| Opened | 2026-12-02, by Claude (found by the 500-line split agent for `server/routes.rs` (certain), during the 500-line split) |
| Reproduction test | `test/remote-api.test.js` - "remote info reports the app's own version" |
| Related | - |

## Feature
HTTP remote API.

## Problem
`server/routes/remote.rs:169` returns a hard-coded `"version": "0.3.0"`; the app is 2.0.0-beta.2.

Line numbers are for the layout after the 500-line split (2026-12-02).

## Proposed solution
Report `env!("CARGO_PKG_VERSION")`. Check whether Companion reads the field. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the split report; not reproduced yet.
- 2026-12-02: root cause confirmed: `server/routes/remote.rs:169` had
  `"version": "0.3.0"` (copied from the Node original).
- 2026-12-02: Companion: the module (`companion-module-highpass-accompaniment/`,
  local) never calls `/api/remote/info` and reads no `version` field from the app -
  nothing in its source or built `pkg/` refers to it. Nothing in `src/frontend/`
  calls the endpoint either; only the tests do. So the change affects no client.
- 2026-12-02: reproduction: `test/remote-api.test.js` - "remote info reports the
  app's own version" (asserts `info.version` equals `package.json`'s version).
  Before the fix: expected '2.0.0-beta.2', actual '0.3.0'. Run unmarked against
  the unfixed build, fixed in the same session.
- 2026-12-02: fixed: `rust/app/src/server/routes/remote.rs:169` now reports
  `env!("CARGO_PKG_VERSION")` (kept in step with `package.json` by the version
  bumps). Recorded replay case `rust/app-cases/http/1002-remote-info.body` expected
  `"version":"0.3.0"`; it now has `"version":"[..]"`, so the fixture doesn't need
  editing at every version bump - the exact value is checked by the smoke test
  above. (The same edit wildcards the interface name: WO-089.)
- 2026-12-02: results: `test/remote-api.test.js` passes; cargo fmt, clippy,
  `cargo test --release` pass; replay 167/167.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
