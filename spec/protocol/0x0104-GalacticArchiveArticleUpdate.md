---
opcode: 0x0104
name: GalacticArchiveArticleUpdate
direction: S2C
client_functions:
  read: FUN_14007bb10
  handler: FUN_14049a860 (world dispatcher case 0x1403ef622)
  uses: FUN_140499a20
status: derived
date: 2026-11-18
---

# 0x0104 GalacticArchiveArticleUpdate (S2C)

Updates the unlocked-entry bitmask and viewed-entry bitmask for a single `ArchiveArticle.tbl` row in `DAT_140c65990`, firing `GalacticArchiveArticleAdded` and `GalacticArchiveEntryAdded` when newly unlocked during live play.

**Where in the flow:** world entry and in world (Level 1+): initial archive sync (`world+0x6648 < 9` suppresses popups) and live lore/scientist unlocks.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 14 | bits | `article_id` | `ArchiveArticle.tbl` row ID (`+0x00`, `maxid = 1264`) |
| 1 | 32 | u32 | `unlock_mask` | unlocked bitmask (`+0x04`, stored at `node + 0x10` via `FUN_140499a20`): bit 31 (`0x80000000`) = base article unlocked (`GalacticArchiveArticleAdded`), bits `0..15` = `archiveEntryId00..15` unlocked (`GalacticArchiveEntryAdded` + sound `0x6f`) |
| 2 | 32 | u32 | `viewed_mask` | viewed bitmask (`+0x08`, stored at `node + 0x14`): bit 30 (`0x40000000`) = base article viewed, bits `0..15` = `archiveEntryId00..15` viewed (`GalacticArchiveArticle:IsViewed`) |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Handling

- `FUN_14049a860` looks the article up in `DAT_140c65990 + 0x10`. With no entry it builds one (vtable `0x140b67610`) only when the static definitions (`DAT_140c65998 + 0x10`, `ArchiveArticle.tbl` by id) have the id; an unknown id is dropped. It then stores `viewed_mask` at `+0x14` and passes `unlock_mask` to `FUN_140499a20`.
- `FUN_140499a20` fires `GalacticArchiveRefresh` when the old mask was not 0 and the new one is, `GalacticArchiveArticleAdded(article)` when bit 31 turns on, and `GalacticArchiveEntryAdded(article, entry)` plus sound `0x6f` for each of bits `0..15` that turns on and whose entry the definition names (its `+0x18` virtual).
- `GalacticArchiveArticle.GetArticles` (`FUN_14066ad50`) lists the entries whose `+0x48` virtual (`0x14049b010`: `unlocked & 0x80000000`) is set, in id order.

- `GalacticArchiveEntry:GetProgress` (`FUN_14066d280` -> `FUN_140499b40`) is how much of a locked entry is done, in whole
  percent, 100 for an unlocked one; false without a player or for an article the server has not sent. It is the best of the
  entry's `ArchiveEntryUnlockRule.tbl` rows (`DAT_140c65998 + 0xe8`), each over its non-zero `object00..05` by
  `archiveEntryUnlockRuleEnum`: 0 an achievement (1 once completed, else its count over `value`), 1 a path mission (1 once
  complete, else `FUN_14056d0d0` over `FUN_14056d330`), 2 a quest (1 in state 3, else 0). With `archiveEntryUnlockRuleFlags`
  bit 0 clear a row counts its best object, with it set their average, a mission without a record that the player does not
  see (`FUN_1403d7c30`) left out `[code]`.

## Confidence and open questions

- Wire layout (`14 + 32 + 32 = 78` bits) and bitmask semantics (`0x80000000` base unlock, `0x40000000` base viewed, bits `0..15` entries `0..15`) across `FUN_14049a860`, `FUN_140499a20`, and `FUN_14066c1a0` are `[code][table][lua]`-proven.
