---
opcode: 0x0150
name: ResetAttributePoints
direction: C2S
client_functions:
  size: FUN_140001b70
  write: FUN_140001ba0
  sender: FUN_1406fed20
  uses: FUN_1403a1230
status: derived
date: 2026-12-29
---

# 0x0150 ResetAttributePoints (C2S)

Asks for the attribute points spent to be given back (`GameLib.ResetAttributePoints`, `FUN_1406fed20`). Sent through `FUN_1403f4900`: `0x0244{0x038C{frame}}` with `0x038C` selector `3`. No stock addon calls it.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| - | 0 | - | (empty) | no payload; `FUN_140001ba0` is the empty writer [0x00C0](0x00C0-LogoutConfirm.md) shares `[code]` |

Sent only for a living player, and when `FUN_1403a1230` allows it: the controlled unit (`world + 0x6490`), if there is one, out of combat (`+0x2ac`), and the current match's `MatchingGameType` row (`DAT_140c65b98 + 0x108`), if there is one, without `matchingGameTypeEnumFlags` bit `0x10`.
