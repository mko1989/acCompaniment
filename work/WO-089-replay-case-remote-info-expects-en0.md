# WO-089: Recorded case 1002 fails unless the Mac's network interface is `en0`

| | |
|---|---|
| Status | Done |
| Severity | Low |
| Feature | Recorded HTTP cases (`rust-anything app replay`) - tests only |
| Opened | 2026-12-02, by Claude (replay run after the 500-line split: 166/167) |
| Reproduction test | `rust/app-cases/http/1002-remote-info` - failed when the active interface was not `en0` |
| Related | WO-067 (the same response's hard-coded version) |

## Feature
The 167 recorded HTTP cases replay requests against the Rust build and
compare the responses with what was recorded.

## Problem
`GET /api/remote/info` lists the machine's network interfaces. The recorded
body (`rust/app-cases/http/1002-remote-info.body`) wildcards the address and
URLs (`[..]`) but not the interface name, `"en0"`. On 2026-12-02 this Mac's
active interface was `en6` (a dock or USB adapter), so the case failed:

```
- "networkInterfaces":[{"name":"en0","address":"[..]",...
+ "networkInterfaces":[{"name":"en6","address":"192.168.8.243",...
```

The response is right; the fixture depends on the machine's network. Not
caused by the split (interface listing wasn't touched).

## Proposed solution
Wildcard the interface name in the recorded body (`"name":"[..]"`), as the
address already is. Acceptance: case 1002 passes on `en0` and on `en6`.

## What has been done
- 2026-12-02: seen in the replay run after the split; cause read from the
  report diff.
- 2026-12-02: fixed: `rust/app-cases/http/1002-remote-info.body` now has
  `"name":"[..]"` for the interface, as the address and URLs already were. Done
  together with WO-067, which changed the same body's `"version"` to `"[..]"`.
  Note: the recorded body still lists exactly one interface, so the case would
  still fail on a machine with two active non-internal IPv4 interfaces (e.g. Wi-Fi
  and Ethernet both up); not seen here, left as it is.
- 2026-12-02: results: replay 167/167, with this Mac on `en6` (192.168.8.x), the
  interface that failed the case before.

## Decision
- 2026-12-02, owner: "fix all the bugs based on best practises" - the proposed
  solution above, done the idiomatic way.
