---
opcode: 0x0441
name: GroupMentorChanged
direction: S2C
client_functions:
  read: FUN_140083c60 (nested FUN_1400852f0)
  handler: FUN_140603a60
  uses: FUN_140604c70 (link the pair, Group_MentorRelationship), FUN_1404274c0 (Group_Mentor)
status: partial
date: 2026-12-28
---

# 0x0441 GroupMentorChanged (S2C)

A member of a group starts or stops mentoring another ([_GROUPS.md](_GROUPS.md)).

**Where in the flow:** in world, grouped: the answer to [0x043E GroupAcceptMentoring](0x043E-GroupAcceptMentoring.md) and [0x043B GroupCancelMentoring](0x043B-GroupCancelMentoring.md) `[inferred]`. A pair that exists when the player joins comes in [0x0427](0x0427-GroupJoined.md)'s `mentor`.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 64 | u64 | `group_id` | (`+0x00`) |
| 1 | 32 | u32 | `unknown_8` | (`+0x08`) not read by the handler |
| 2 | struct | ItemCharacterIdentity | `member` | the mentor (`+0x10`) |
| 3 | struct | ItemCharacterIdentity | `mentee` | who it mentors (`+0x20`) |
| 4 | 1 | bool | `stop` | the pair ends (`+0x30`) |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Linking a pair (`FUN_140604c70(manager, mentor, mentee)`)

Nothing happens without a primary group (`manager + 0x40`) or either member, for a mentee of a higher level (`+0x78`) than the mentor, or for one that mentors someone itself (`+0x110` / `+0x118` both non-zero). Otherwise `[code]`:

1. A mentor that mentored someone already leaves that member's list of mentors (`+0x120`, count `+0x128`).
2. One that did not, but is mentored itself, is let go by its mentors: each has its `+0x110` / `+0x118` zeroed (for the player's own row `FUN_140604f10(manager, 0, 0)` runs, not read), and the list is emptied.
3. The mentor's `+0x110` / `+0x118` become the mentee, and the mentor joins the mentee's list.
4. `Group_MentorRelationship` fires with two units (`"UU"`, `0x140604dab`) looked up by identity (`FUN_1403d9500`): the second is the mentee's, the first by the decompiler's lost argument the mentor's `[inferred]`.

`FUN_1404274c0(uiManager, bCurrentlyMentoring, bUpdateOnly, force)` fires `Group_Mentor(tMemberList, bCurrentlyMentoring, bUpdateOnly)` (`"Tbb"`) with the list of `GroupLib.GetMentoringList()` (`FUN_1406069b0`), but not for an empty list unless `force` is set `[code]`. The names of the two flags are the stock `GroupDisplay.lua`'s.

## Confidence and open questions

- Fields and their order are [_GROUPS.md](_GROUPS.md)'s reading of `FUN_140083c60`; the linking and the two events are read from their functions.
- `[unproven]`: the body of `FUN_140603a60`: how `stop` ends the pair, its system chat line, and which calls of `FUN_1404274c0` it makes. What else calls that function, that is, what opens the mentoring window, is not known either.
