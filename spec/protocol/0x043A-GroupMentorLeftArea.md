---
opcode: 0x043A
name: GroupMentorLeftArea
direction: S2C
client_functions:
  read: FUN_14007c340
  handler: FUN_1403cc420
status: derived
date: 2026-12-28
---

# 0x043A GroupMentorLeftArea (S2C)

The player's mentoring ends soon because the pair is too far apart, or no longer does; opens or closes the "left the area" dialog of `GroupDisplay.lua`.

**Where in the flow:** in world, mentoring: the dialog's close button answers with [0x0439 GroupMentorAreaDialogClosed](0x0439-GroupMentorAreaDialogClosed.md).

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 32 | u32 | `time_ms` | time until the mentoring ends (`+0x00`); Lua gets whole seconds (`/ 1000`) |
| 1 | 1 | bool | `clear` | the dialog closes (`+0x04`) |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit.

## Behaviour

`FUN_1403cc420` does nothing while the player's unit is in no group (`unit + 0x18a0`, the group id of [0x0936](0x0936-UnitGroupChanged.md), is 0; it returns 1). Else it fires `Group_MentorLeftAOI(nTimeUntilMentoringDisabled, bClearUI)` (`"ib"`) `[code]`.

## Confidence and open questions

- The handler is read from its decompilation; the names of the event's arguments are `GroupDisplay.lua`'s.
- Fields from [_GROUPS.md](_GROUPS.md)'s reading of `FUN_14007c340`.
