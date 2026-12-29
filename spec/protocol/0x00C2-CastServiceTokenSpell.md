---
opcode: 0x00C2
name: CastServiceTokenSpell
direction: C2S
client_functions:
  write: FUN_140089570
  size: FUN_140089560
  sender: FUN_1403994f0 (ActionConfirmButton CastSpellService)
status: derived
date: 2026-12-29
---

# 0x00C2 CastServiceTokenSpell (C2S)

Casts a spell that is on cooldown for its price in Service Tokens. Sent through `FUN_1403f4900`: `0x0244{0x038C{frame}}` with `0x038C` selector `3`.

**Where in the flow:** in world, when the player confirms the window that `SpellCastWithServiceToken(nSpellId)` opened (`ServiceTokenConfirmation.lua`). Answered like any cast.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 18 | bits | `spell_id` | `+0x00`: `Spell4.tbl` ID `[code]` |
| 1 | 32 | u32 | `client_cast_id` | `+0x04`: the client's counter of the pending cast (`cast + 0x60`) `[code]` |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Behaviour

- `ActionConfirmButton` type 33 (`CastSpellService`, vtable `0x140b6ac90`): `FUN_140520b90` reads the spell's id and keeps its price
  (`FUN_1405a4d90`, `Spell4ServiceTokenCost.tbl`) `[code]`.
- The click (`FUN_140520c10`): a spell without bit `0x20000000` of its descriptor's `+0x108` gives 331 (`ServiceTokens_InsufficentFunds`)
  without sending. All 6 spells with a `Spell4ServiceTokenCost` row, and no other, have `Spell4.propertyFlags` bit 31, which that bit is taken to
  be `[code][table]`.
- `FUN_1403994f0`: a sitting player stands up first (`FUN_1403a2550`), a pending cast on the player is made (`FUN_140561780`), and with fewer tokens
  than the price the result is 331; else the message goes out and the result is 0 `[code]`.
- Either way the window event `ServiceTokenCastResult(nSpellId, eResult)` fires on the button `[code]`.

## Confidence and open questions

- The layout (`FUN_140089570`) and the sender are `[code]`-proven.
- The boss token of a war party is another message, [0x094F WarPartyUseBossToken](0x094F-WarPartyUseBossToken.md), which an earlier version of its spec took for this one.
