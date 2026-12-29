---
opcode: 0x0978
name: CREDDOperationHistoryResults
direction: S2C
client_functions:
  read: FUN_1400a0160
  dispatcher: FUN_140003fb0
  handler: FUN_140005350 -> FUN_14042c760
status: derived
date: 2026-12-29
---

# 0x0978 CREDDOperationHistoryResults (S2C)

What the account did on the C.R.E.D.D. exchange, firing `CREDDOperationHistoryResults(arHistory)`.

**Where in the flow:** the answer to [0x03E7 RequestCREDDHistory](0x03E7-RequestCREDDHistory.md) (`MarketplaceCREDD.lua` `OnCREDDOperationHistoryResults`). The account item manager keeps the list (`mgr+0xa8`) and, in the world, tells the addons.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 32 | u32 | `count` | `+0x00` `[code]` |
| 1 | count x struct | CREDDHistoryEntry[count] | `entries` | `*(+0x08)`, 0x40 bytes each (`FUN_1400a00b0`) `[code]` |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Behaviour

- `FUN_140005350` refuses unless the game mode is 0, and dates each entry: now plus `age_minutes` minutes (as `FILETIME`, `600000000` a minute) `[code]`.
- `FUN_14042c760` gives each entry `eOperation` ([CodeEnumAccountOperation](0x0970-AccountOperationResults.md)), `bInitiator`, `monAmount` (credits; the
  decompiler drops the key, the stock window reads it), `nLogAge` (the time between the date and now in days, `0.000001` at the least) and, when an
  account friend has `account_uuid` as its `friend_uuid` (`FUN_1405e2120`), `nFriendId` with that friend's `nId` `[code][lua]`.

## Confidence and open questions

- The layout (`FUN_1400a0160`, `FUN_1400a00b0`) and both handlers are `[code]`-proven.
- Which party each of the two `(14, 64)` pairs names is not known: the client keeps both and shows neither `[unproven]`.
