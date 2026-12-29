---
opcode: 0x094F
name: WarPartyUseBossToken
direction: C2S
client_functions:
  write: FUN_140091a80
  size: FUN_14007cb20
  sender: FUN_1403991b0 (from FUN_140399d40, Game.Guild:UseBossToken FUN_140699d40)
status: derived
date: 2026-11-18
---

# 0x094F WarPartyUseBossToken (C2S)

Uses a Warplot Boss Token of the player's War Party: casts the spell that summons its boss (`HousingWarplotBossToken.tbl` `spell4IdSummon` of the item's `Item2.housingWarplotBossTokenId`) and spends one token of the War Party's ([0x0951](0x0951-WarPartyBossTokensUpdate.md)). Sent through `FUN_1403f4900`: `0x0244{0x038C{frame}}` with `0x038C` selector `3`.

**Where in the flow:** in world (Level 50 Warplots): sent by `FUN_1403991b0` for `Game.Guild:UseBossToken(idItem)` (`FUN_140699d40`, which wants the token in the guild's list) and for a click on a `BTBar` button (`FUN_1405c9b90`, [_ITEM-USE-ACTION-BARS.md](_ITEM-USE-ACTION-BARS.md)), both through `FUN_140399d40`. It goes out when the player could cast the spell on themselves (`FUN_1403986f0`, `FUN_1403988d0`; else `SpellCastFailed`), while they are not getting up first (`player + 0x1cc`).

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | struct | GuildIdentity | `guild` | the client's realm id and the id of the first War Party (type 3) of the guild list (`+0x00..+0x0f`, `FUN_140085170`) |
| 1 | 18 | bits | `item_id` | the token's `Item2.tbl` ID (`+0x10`, `0x12` bits) |
| 2 | 32 | u32 | `client_cast_id` | the id of the cast the client has begun (`cast + 0x60`, `+0x14`), as in [0x0943](0x0943-ItemUseRequest.md) |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Confidence and open questions

- Wire layout (14 + 64 + 18 + 32 = `128` bits `0x80`), the sender's three values and the table rows are `[code][table]`-proven. An earlier version of this spec took the message for a service token's cast, which is [0x00C2 CastServiceTokenSpell](0x00C2-CastServiceTokenSpell.md).
- That the server spends the token is taken from the count 0x0951 carries `[unproven]`.
