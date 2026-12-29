---
opcode: 0x0438
name: GroupMemberOrder
direction: S2C
client_functions:
  read: FUN_140083990 (nested FUN_1400852f0)
  handler: FUN_140602ed0
status: derived
date: 2026-12-28
---

# 0x0438 GroupMemberOrder (S2C)

The places of a group's members in the raid frames ([_GROUPS.md](_GROUPS.md)); follows [0x045C GroupSetMemberOrder](0x045C-GroupSetMemberOrder.md) and [0x0463 GroupSwapMemberOrder](0x0463-GroupSwapMemberOrder.md) `[inferred]`.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 64 | u64 | `group_id` | (`+0x00`) |
| 1 | 32 | u32 | `unknown_8` | (`+0x08`) not read by the handler |
| 2 | 32 | u32 | `count` | length of both lists (`+0x0c`) |
| 3 | count x struct | ItemCharacterIdentity[count] | `members` | (`*(+0x10)`) |
| 4 | count x 32 | u32[count] | `orders` | each one's place (`*(+0x18)`, raw), stored at `member + 0x0C`; Lua `nOrder` is one more |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Behaviour

Sets the order of each member the group has. For the primary group it then fires `Group_MemberOrderChanged(tMembers)` (`"T"`): a list with an entry for each member of the message, in its order, that is the member's 1-based index in the group (`0` for one the group lacks) `[code]`. No stock addon handles the event `[lua]`.

## Confidence and open questions

- Fields from [_GROUPS.md](_GROUPS.md)'s reading of the reader; the behaviour is read from `FUN_140602ed0`.
