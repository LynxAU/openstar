---
opcode: 0x0459
name: MapPingRequest
direction: C2S
client_functions:
  write: FUN_140084f80
  size: FUN_140083180
  sender: FUN_1406bfa00
status: derived
date: 2026-12-28
---

# 0x0459 MapPingRequest (C2S)

Tells the server that the player pinged a place on the minimap. Sent through `FUN_1403f4900`: `0x0244{0x038C{frame}}` with `0x038C` selector `3`.

**Where in the flow:** in world, on mouse button 1 inside the minimap (vtable `+0x140` of the `MiniMapWindow`, `FUN_1406bfa00`; [../rules/minimap-window.md](../rules/minimap-window.md) §8). The others of the group hear of it through [0x045A ZoneMapPing](0x045A-ZoneMapPing.md).

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | struct | ItemCharacterIdentity | `character` | the player's own `(realm_id, character_id)` (`+0x00..+0x0f`, copied from `unit + 0x1a0` / `+0x1a8`) `[code]` |
| 1 | 32 | f32 | `pos_x` | world X of the point under the mouse (`+0x10`) `[code]` |
| 2 | 32 | f32 | `pos_y` | the map's own height, the player's (`+0x14`, `window + 0x764`) `[code]` |
| 3 | 32 | f32 | `pos_z` | world Z of the point under the mouse (`+0x18`) `[code]` |

Types: `f32` = 32-bit IEEE 754 float; nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Behaviour

- The place is the map's centre (`window + 0x760..0x76c`) plus the mouse's distance from the middle of the client rect times the scale (`window + 0x750`), with north up: the map's turn is not taken into account `[code]`.
- With no controlled unit (`world + 0x6490`) nothing is sent. Right after sending, the client fires `ZoneMapPing(nUnitId, tPosition)` (`"iv"`) itself, with the controlled unit's id `[code]`.

## Confidence and open questions

- The fields and their sources are read from `FUN_1406bfa00`; the widths from the struct size (32 bytes) and [_GROUPS.md](_GROUPS.md) `[code]`.
