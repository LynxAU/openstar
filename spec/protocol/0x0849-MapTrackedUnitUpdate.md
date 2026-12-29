---
opcode: 0x0849
name: MapTrackedUnitUpdate
direction: S2C
client_functions:
  read: FUN_1400a6c10
  handler: FUN_1403f4170 (world dispatcher case 0x1403f0ba7)
  uses: FUN_140496ca0, FUN_140430f80
status: derived
date: 2026-11-18
---

# 0x0849 MapTrackedUnitUpdate (S2C)

Updates the place of a tracked `TrackingSlot.tbl` row (a world boss, an open-world event), keeping its world in `world + 0x7f30`, and fires Apollo event `MapTrackedUnitUpdate(idTrackedUnit, tPos)` (`"iT"`).

**Where in the flow:** in world (Level 1+): tracks VIPs, bosses, group objectives, or event carriers across the zone map (cleared by [0x0848 MapTrackedUnitDisable](0x0848-MapTrackedUnitDisable.md)).

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 32 | u32 | `tracking_slot_id` | `TrackingSlot.tbl` row ID (`+0x00`, key in `world + 0x7f30`), which supplies `label` and `iconPath` in `GetMapTrackedUnitData` (`FUN_140511c80`) `[code]` |
| 1 | 32 | f32 | `pos_x` | world X coordinate (`+0x04`, `FUN_14006c1c0`) |
| 2 | 32 | f32 | `pos_y` | world Y coordinate (`+0x08`, `FUN_14006c1c0`) |
| 3 | 32 | f32 | `pos_z` | world Z coordinate (`+0x0c`, `FUN_14006c1c0`) |
| 4 | 15 | bits | `world_id` | `World.tbl` row ID (`+0x10`), the value `world + 0x7f30` keeps for the slot `[inferred]` |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Confidence and open questions

- Wire layout (`32 + 32 + 32 + 32 + 15 = 143` bits), `world + 0x7f30` storage, `TrackingSlot.tbl` lookup, and `MapTrackedUnitUpdate` emission (`FUN_140430f80`) are `[code][table]`-proven.
- Which field is the slot (2026-12-28): `GetMapTrackedUnitData(id)` looks its argument up in `TrackingSlot.tbl` directly (`FUN_140242900`), the stock ZoneMap passes it the event's id, and takes the marker off by the id of `MapTrackedUnitDisable`, which is 0x0848's only field. So the 32-bit key is the slot (the table's ids go to 196, one row per tracked thing) and not a unit. `FUN_1403f4170`, read on 2026-12-29, settles it: it stores the 15-bit field (`+0x10`) under the 32-bit one (`+0x00`) in `world + 0x7f30`, gives the place under the same key to the object `DAT_140c65988` finds for the slot (`FUN_140496ca0`), and passes the key and the place to the event (`FUN_140430f80`). That the 15-bit field is a world still follows from its width alone.
