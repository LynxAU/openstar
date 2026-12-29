---
opcode: 0x05DC
name: MatchLeft
direction: S2C
client_functions:
  read: FUN_14007e950
  dispatcher: 0x1403ef96e
  handler: FUN_1405c1850
status: derived
date: 2026-11-18
---

# 0x05DC MatchLeft (S2C)

Ends the player's membership in the active match.

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 5 | bits | `unknown_0` | Decoded 5-bit value unread by `FUN_1403ef96e` / `FUN_1405c1850` (`+0x00`; likely `MatchType`, unproven) |

Dispatch branch `0x1403ef96e` ignores the decoded 5-bit field and calls `FUN_1405c1850(mgr + 0x108)`, which zeroes `mgr+0x108` (`matching_game_map_id`), `mgr+0x14c` (`looking_for_replacements`), `mgr+0x150` (`in_instance`), and `mgr+0x154` (`finished`), resets `mgr+0x10c = 16` and `mgr+0x110 = 16`, and fires `MatchLeft` (`0x1405c18ba`). It also ends the surrender vote (`+0x148`) and forgets the vote-kick target (`+0x138`, `+0x140`) and both vote cooldowns (`+0x120..+0x130`: code `52`, now, no time). The PvP state (`+0x114` on, the lives, the teams) stays until the next match writes it `[code]`. Leaving the instance without ending match membership uses [0x05C0](0x05C0-MatchExited.md).

## Second-reading verification

Independent binary re-derivation (`FUN_14006c290` at `0x1400760d4`, `FUN_14007e950`, `0x1403ef96e`, `FUN_1405c1850`) matched the existing specification field-for-field. Kept `status: derived` because the 5-bit payload is unread by the client.
