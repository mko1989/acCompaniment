# WO-097: Recorded case 1002 fails on a machine with two active network interfaces

| | |
|---|---|
| Status | Open |
| Severity | Low |
| Feature | Recorded HTTP cases - tests only |
| Opened | 2026-12-02, by Claude (found by the WO-063/064/067/089 fix agent (noted in WO-089), while fixing WO-060..089) |
| Reproduction test | Not written yet |
| Related | - |

## Feature
Recorded HTTP cases - tests only.

## Problem
`rust/app-cases/http/1002-remote-info.body` lists exactly one network interface; with Wi-Fi and Ethernet both up the response has two and the case fails.

## Proposed solution
Let the matcher accept a list of any length there, or record the case so it doesn't depend on the interfaces. Acceptance: a reproduction test that fails now and passes after.

## What has been done
- 2026-12-02: opened from the fix agent's report; not reproduced yet.

## Decision
Pending.
