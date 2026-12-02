# WO-102 — Windows Clippy rejects an unused supervisor test helper

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Tray supervisor tests |
| Opened | 2026-12-02, from beta.3 CI |
| Reproduction test | Windows CI, cargo clippy --release --all-targets -- -D warnings |

## Problem

The Windows lint job for beta.3 failed with dead_code on wait_for_threads_to_end. Its only caller is a Unix test.

## Proposed solution

Compile the helper on the same platforms as its caller. The Windows all-targets Clippy check must pass.

## What has been done

- Confirmed in [the main-branch CI run](https://github.com/mko1989/acCompaniment/actions/runs/46894965432).

- Moved the thread-count assertion into its only caller, the Unix slow-poller shutdown test. The assertion still runs on Unix. Local tray formatting and release Clippy checks passed with all targets and warnings treated as errors.

## Decision

- 2026-12-02, owner requested the fix.
