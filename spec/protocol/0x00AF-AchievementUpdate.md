---
opcode: 0x00AF
name: AchievementUpdate
direction: S2C
client_functions:
  read: FUN_14008c590
  handler: FUN_140611f20 (world dispatcher case 0x1403eed64)
  uses: FUN_14008c450, FUN_140643f00
status: derived
date: 2026-11-18
---

# 0x00AF AchievementUpdate (S2C)

Applies one or more live achievement updates, completions, or revocations (`silent = 0`), firing `AlertAchievement`, `AchievementGranted`, `AchievementUpdated`, `ProfessionAchievementUpdated`, `TradeskillAchievementUpdate`, and `TradeskillAchievementComplete` as applicable.

**Where in the flow:** in world (Level 1+): live achievement progress, grant, or reset.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 1 | bool | `revoke` | `0` = create/update achievement progress; `1` = destroy and erase progress entry from `DAT_140c65c28 + 0x68` (`+0x00`) |
| 1 | 32 | u32 | `count` | number of `AchievementRecord` entries (`+0x04`) |
| 2 | count x struct | AchievementRecord[count] | `records` | updated achievement records (`*(+0x08)`, `143` bits each via `FUN_14008c450`) |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## What each record fires

`FUN_140643f00(mgr, id, mask, count, filetime, silent, revoke)` `[code]`, with a record that is not silent (0x00AF) and
not revoked; its row is `Achievement.tbl`'s, its root the category above all others (`FUN_140644d30`):

1. For a row without `flags & 0x2` and with a `localizedTextIdTitle`:
   - not completed, under the root 5 and not of the progress kind 5 (`FUN_1406428d0`):
     `TradeskillAchievementUpdate(ach, nCompleted, nNeeded)` (`"aii"`; `FUN_14048c3d0`, `FUN_14048c320`);
   - completed: unless the manager's send limit (`FUN_1400a7fd0`, its window not read) holds it back,
     `AlertAchievement(strText)` (`"S"`), a text whose argument `achievement` is the title with the player's sex, and
     tutorial 0x48; then under the root 5 `TradeskillAchievementComplete(idAchievement)`.
2. `AchievementGranted(ach)` (`"a"`) for any completed one.
3. The points, and the recent list ([_STRUCTS.md](_STRUCTS.md) `AchievementRecord`).

Then `FUN_140611f20`, revoked or not, for a row without `flags & 0x2`: `AchievementUpdated(ach)`, or under the roots 5 and
46 `ProfessionAchievementUpdated(ach)` (both `"a"`) `[code]`. A record whose id has no row ends the message: the ones after
it are not applied `[code]`.

## Confidence and open questions

- Wire layout (`bool revoke`, `u32 count`, `AchievementRecord[count]`) and all event/revocation branches in `FUN_140611f20` / `FUN_140643f00` are `[code][table]`-proven.
