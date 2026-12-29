---
opcode: 0x094F
name: SpellCastWithServiceToken
direction: C2S
client_functions:
  write: FUN_140091a80
  size: FUN_14007cb20
  sender: FUN_1403991b0
status: derived
date: 2026-11-18
---

# 0x094F SpellCastWithServiceToken (C2S)

Casts the spell of a warplot boss token for the player's war party. The name is a misreading kept so that the code using the message does not change: a cast paid with Service Tokens is [0x00C2 CastServiceTokenSpell](0x00C2-CastServiceTokenSpell.md). Sent through `FUN_1403f4900`: `0x0244{0x038C{frame}}` with `0x038C` selector `3`.

**Where in the flow:** in world: `FUN_140399d40` (a click on a boss token of the `BTBar`, [_ITEM-USE-ACTION-BARS.md](_ITEM-USE-ACTION-BARS.md)) finds the item's `Item2.housingWarplotBossTokenId` and that row's spell, and `FUN_1403991b0` sends this when the player is in a guild of type 3 (`DAT_140c7de18`, record `+0x10`) and the cast passes its checks.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | struct | ItemCharacterIdentity | `character` | the guild: 14-bit realm (`DAT_140c635f0 + 0x1680`) + 64-bit guild id (`+0x00..+0x0f`, `FUN_140085170`) `[code]` |
| 1 | 18 | bits | `spell_id` | the token's `Item2.tbl` ID (`+0x10`, the first field of the item row), not a spell `[code]` |
| 2 | 32 | u32 | `target_or_context_id` | the client's counter of the pending cast (`+0x14`, `cast + 0x60`) `[code]` |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Confidence and open questions

- Wire layout (`ItemCharacterIdentity` 78b + `18`b + `32`b = `128` bits `0x80`) and sender `FUN_1403991b0` are `[code]`-proven.
