---
opcode: 0x045A
name: ZoneMapPing
direction: S2C
client_functions:
  read: FUN_140085060
  handler: inline in FUN_1403ec6a0 (world dispatcher case 0x1403f07a3)
  uses: FUN_1403d9500
status: derived
date: 2026-12-28
---

# 0x045A ZoneMapPing (S2C)

Shows a group member's ping on the maps: fires `ZoneMapPing(nUnitId, tPosition)`.

**Where in the flow:** in world, after a group member's [0x0459 MapPingRequest](0x0459-MapPingRequest.md).

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | struct | ItemCharacterIdentity | `character` | who pinged, `(realm_id, character_id)` (`+0x00..+0x0f`), looked up among the units the client has (`FUN_1403d9500`) `[code]` |
| 1 | 32 | f32 | `pos_x` | world X (`+0x10`) `[code]` |
| 2 | 32 | f32 | `pos_y` | world Y (`+0x14`) `[code]` |
| 3 | 32 | f32 | `pos_z` | world Z (`+0x18`) `[code]` |

Types: `f32` = 32-bit IEEE 754 float; nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Behaviour

- Dropped when no unit the client has is of that character. Else `ZoneMapPing(nUnitId, tPosition)` (`"iv"`) `[code]`; the stock MiniMap shows the ping for a second and plays `PlayUIMiniMapPing` `[lua]`.

## Confidence and open questions

- Handler and format from [_GROUPS.md](_GROUPS.md) and the event's fire site `0x1403ec6ee` `[code]`.
