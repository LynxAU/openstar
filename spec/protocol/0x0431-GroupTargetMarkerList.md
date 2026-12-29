---
opcode: 0x0431
name: GroupTargetMarkerList
direction: S2C
client_functions:
  read: FUN_140084740 (nested FUN_140080710)
  handler: FUN_140607310
status: derived
date: 2026-12-28
---

# 0x0431 GroupTargetMarkerList (S2C)

Sets several target marks of a group at once, each as [0x045B GroupTargetMarkerSet](0x045B-GroupTargetMarkerSet.md) sets one ([_GROUPS.md](_GROUPS.md)).

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 64 | u64 | `group_id` | (`+0x00`) |
| 1 | 32 | u32 | `mark_count` | (`+0x08`) |
| 2 | mark_count x struct | GroupMarkEntry[mark_count] | `marks` | `{u32 marker_id, u32 unit_id}` (`*(+0x10)`, `FUN_140080710`), as in [0x0427](0x0427-GroupJoined.md) |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Behaviour

Each mark goes through `FUN_1406014b0`: stored under its marker, and `Group_SetMark(eMarker, unit)` for the primary group when the unit is 0 or known `[code]`.

## Confidence and open questions

- From [_GROUPS.md](_GROUPS.md)'s reading of the reader and the handler.
