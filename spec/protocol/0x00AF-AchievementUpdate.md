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
   - completed: unless the manager's send limit (`FUN_1400a7fd0`, its window, set by `FUN_140642d10`, not read) holds it back,
     `AlertAchievement(strText)` (`"S"`), a text whose argument `achievement` is the title with the player's sex, and
     tutorial 0x48; then under the root 5 `TradeskillAchievementComplete(idAchievement)`.
2. `AchievementGranted(ach)` (`"a"`) for any completed one.
3. The points, and the recent list ([_STRUCTS.md](_STRUCTS.md) `AchievementRecord`).

Then `FUN_140611f20`, revoked or not, for a row without `flags & 0x2`: `AchievementUpdated(ach)`, or under the roots 5 and
46 `ProfessionAchievementUpdated(ach)` (both `"a"`) `[code]`. A record whose id has no row ends the message: the ones after
it are not applied `[code]`.

## How far an achievement is `[code]`

`FUN_14048c100(entry, bit)` is the text of a checklist's entry: the name of what `AchievementChecklist.objectId` is by the
achievement's `achievementTypeId`, and nothing for a bit without a row, a type not named here or an id without a row:

| Types | `objectId` |
|---|---|
| `0x05`, `0x10`, `0x68` | `Creature2` |
| `0x06` / `0x07` / `0x08` | `Quest2` / `Achievement` / `WorldZone` |
| `0x09`, `0x26`, `0x28`, `0x50`, `0x8d` | `Item2`, which the item database must have too (`FUN_140444550`) |
| `0x0d` | `AchievementText` |
| `0x2c` | `TradeskillSchematic2`, by its own `localizedTextIdName`, not its output's |
| `0x65` / `0x79` / `0x8c` | `TaxiNode` / `Challenge` / `HousingPlugItem` |

`FUN_14048c3d0`, how much is done, is 0 without a progress record, else:

- for the progress kinds 1, 3 and 5 (`FUN_1406428d0`), the bits 0 to 31 that have an entry text and are set in the mask;
- for type `0x2a`, the player's reputation with faction `objectId`, truncated, 0 when not above 0;
- for type `0x36`, the player's level (`unit + 0x38`);
- else `FUN_140642b30(record)`, the record's count: the word a checklist has its mask in (the function was not read; checked
  against the real client on 2026-12-29);
- and when that gives 0, the same of the tier before it (`achievementIdParentTier`).

`FUN_14048c320`, how much it needs, is the number of entries with a text for the kinds 1, 3 and 5, whatever `value` says (the
data's `value` differs from it, 28 for the 26 entries of "Up to the Challenge: Algoroc"); for type `0x2a` the reputation the
standing starts at (`FUN_1407a2950`; its argument is lost, `objectIdAlt` in the data, 10 in all 26 rows); else `value`.

`FUN_14048bf80`, the date: empty for a time of 0, else the UTC system time through `FUN_14034bfc0` (not read).

`FUN_1405e6ad0`, the schematics required, answers for the types `0x21`, `0x23`, `0x26`, `0x28`, `0x4c` and `0x4d` whose
category's parent is the `achievementCategoryId` of a `Tradeskill` row (the first) the player has a profession of. Of that
tradeskill's schematics, in table order, it keeps those with a `tier`, whose output is the row's `objectId` (any for 0) and
passes `prerequisiteIdObjective` (`FUN_14049c010`, a prerequisite about the item, not read). Type `0x23` takes them all; the
others only those whose output is the `objectId` of a checklist row or passes its `prerequisiteId`.

## Confidence and open questions

- Wire layout (`bool revoke`, `u32 count`, `AchievementRecord[count]`) and all event/revocation branches in `FUN_140611f20` / `FUN_140643f00` are `[code][table]`-proven.
