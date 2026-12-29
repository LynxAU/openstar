---
opcode: 0x0965
name: ZoneMapUpdateHexGroup
direction: S2C
client_functions:
  read: FUN_1400a4f60
  handler: FUN_1404b4400 (world dispatcher case 0x1403f0b98)
status: derived
date: 2026-11-18
---

# 0x0965 ZoneMapUpdateHexGroup (S2C)

Adds, replaces, or removes a dynamic hex-group overlay entry in `DAT_140c659e8` and fires Apollo event `ZoneMapUpdateHexGroup(hexGroup)` (`"h"`, a `Game.HexGroups`).

**Where in the flow:** in world (Level 1+): dynamic zone-map hex region highlighting.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 14 | bits | `hex_group_id` | `MapZoneHexGroup.tbl` ID (`+0x00`, key in `DAT_140c659e8 + 0x08`; `maxid = 1712`; `HexGroups:GetId`) `[code][table]` |
| 1 | 21 | bits | `tooltip_text_id` | `LocalizedText.tbl` ID of the area's tooltip (`+0x04`; `HexGroups:GetTooltip`) `[inferred]` |
| 2 | 32 | u32 | `color` | the area's colour, stored at `entry + 0x08` (`+0x08`; `HexGroups:GetColor`): `0` red, `1` blue, `2` grey, `3` teal, else the client's default `[inferred]` |
| 3 | 1 | bool | `visible` | `1` = insert/replace entry in `DAT_140c659e8`; `0` = remove existing entry (`+0x0c`; `HexGroups:IsVisible`) |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit.

## The `Game.HexGroups` object

`+0x08` the group's id, `+0x0c` the tooltip's text id, `+0x10` whether it is visible and `+0x14` the colour `[code]`:

- `GetId` (`FUN_14069fa60`), `IsVisible` (`FUN_14069fac0`);
- `GetHexes(nMapZoneId)` (`FUN_14069fb20`): the group's hexes as a list of `Vector2`. `FUN_140448a80` looks the map zone up, then the group among the zone's own, and puts its hexes in an ordered set; a group of another zone has none;
- `GetTooltip` (`FUN_14069fe20`): the `LocalizedText`;
- `GetColor` (`FUN_14069feb0`): a `CColor` of `(0.6, 0, 0)`, `(0, 0, 0.6)`, `(0.467, 0.467, 0.467)` or `(0, 0.6, 0.6)` for 0 to 3, else red, `(1, 0, 0)` (`DAT_140c77810`, [matrix-window.md](../rules/matrix-window.md) §6).

## Confidence and open questions

- Wire layout (`14 + 21 + 32 + 1 = 68` bits), insert/remove logic in `DAT_140c659e8`, and `ZoneMapUpdateHexGroup` emission are `[code][table]`-proven.
- The meanings of the first three fields follow from the object the event passes, read on 2026-12-28: `GetHexes` looks `+0x08` up as a hex group, `GetTooltip` reads a text id and `GetColor` compares its field with 0 to 3. Every other 21-bit field of the protocol is a `LocalizedText` id, and `MapZoneHexGroup.tbl`'s ids fit in 14 bits. Before that the first was read as an overlay id and the second as the hex group. `FUN_1404b4400`, read on 2026-12-29, keeps the message's four words in order (`+0x00` the key, `+0x0c` whether to keep it) and hands the event the message itself. The object has the last two the other way round (`+0x10` visible, `+0x14` colour): `GetColor` tells four values apart, which the message's single bit cannot be. What makes the object from the message (the event's argument `h`) is not read.
