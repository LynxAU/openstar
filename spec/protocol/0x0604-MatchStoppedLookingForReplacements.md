---
opcode: 0x0604
name: MatchStoppedLookingForReplacements
direction: S2C
client_functions:
  read: FUN_14007d8e0
  dispatcher: 0x1403efc3a
  handler: FUN_1405c24a0
status: verified
date: 2026-11-18
---

# 0x0604 MatchStoppedLookingForReplacements (S2C)

Clears the active replacement-search state on the current match.

| # | bits | type | name | meaning |
|---|---|---|---|---|
| - | 0 | - | (empty) | No payload bits (`FUN_14007d8e0`) |

`FUN_1405c24a0` (`0x1403efc3a`) clears `mgr+0xa4` (`role_check_active`) and `mgr+0x14c` (`looking_for_replacements`), fires `MatchStoppedLookingForReplacements` (`0x1405c24d4`), and posts a system chat line (channel 2: `0x57bbd`, or `0x4b889` when the `MatchType` 16 entry is queued as a group, `FUN_1405bed30`) without altering queue memberships ([0x05E3](0x05E3-QueueState.md)).

## Second-reading verification

Independent binary re-derivation (`FUN_14006c290` at `0x140075f7d`, `FUN_14007d8e0`, `FUN_1405c24a0`) matched the existing specification field-for-field with all fields proven. Promoted `status` from `derived` to `verified`.
