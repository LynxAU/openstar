//! The achievement manager (`DAT_140c65c28`) as far as the achievement points, and
//! `AchievementsLib.GetAchievementPoints`.
//!
//! 0x00AE AchievementList (the snapshot, `0x1403ecc20`) and 0x00AF AchievementUpdate (`FUN_140611f20`) apply each
//! `AchievementRecord` through `FUN_140643f00` (`spec/protocol/0x00AE-AchievementSnapshot.md`,
//! `0x00AF-AchievementUpdate.md`):
//! - the progress map (`mgr + 0x68`, by id) gains a new entry only for an id the client has an `Achievement.tbl`
//!   row for (`FUN_140643e20`); an existing one is overwritten, and a revoke (0x00AF's flag) erases it;
//! - then, when an entry is left and its completion time is non-zero, the row's points are added: 0 when its
//!   `flags` has bit 2, else 10, 25 or 50 for `achievementPointEnum` 1, 2 or 3 (0 otherwise). A row with `flags`
//!   bit 4 adds to the guild's points (`world + 0x7f78`), the rest to the character's (`world + 0x7f74`).
//!
//! The points are added again every time a completed record is applied, as the client does: they are never
//! recomputed or reset. `GetAchievementPoints` (`0x14074fe60`) reads the character's, 0 with no world.
//!
//! The manager is created (`FUN_14048c540`) with an empty entry for every row whose `percCompletionToShow` is not
//! above 0, so those are in the map before the server sends anything.
//!
//! `GetAchievementCategoryTree` (`FUN_14074e4f0`) lists the category tree (`mgr + 0x88`), built at load
//! (`FUN_1406431b0` -> `FUN_140644c60`): each `AchievementCategory.tbl` row in table order goes under its parent's
//! node (`achievementCategoryIdParent`, the parent's node made first if it has none yet), children appended in that
//! order. Only the categories in the set `FUN_1406449a0` builds are listed: for each entry of the progress map whose
//! row has `flags` bit 1 clear, `flags` bit 2 equal to the argument's truth (guild achievements), a root category
//! (`FUN_140644d30`) other than 5 and 46, and a `prerequisiteId` of 0 or one the player passes, its category and
//! all the categories above it.
//!
//! Each completed record applied also pushes its id onto the recent list (`mgr + 0x100`) when the row lacks `flags`
//! bit 1 and its root category is not 5 or 46, duplicates included, and the list is sorted newest first
//! (`0x140642c30`). `GetRecentCompletedAchievements(nMax = 5, bGuild)` (`FUN_14074d090`) walks it, skipping ids no
//! longer in the map or of the other kind, and returns up to `nMax` `Game.Achievement` objects.
//!
//! `Game.Achievement` wraps the manager's static entry for a row (`mgr + 0x18`, `0x30` bytes: the row, its parent
//! tier and its first child tier in table order, linked at load from `achievementIdParentTier`).
//!
//! The tradeskill achievements live under the roots 5 and 46, which the lists above leave out, and are listed by their
//! own natives:
//! - `GetTradeskillAchievementCategoryTree(nTradeskillId)` (`FUN_14074f1e0`): the `Tradeskill.tbl` row's
//!   `achievementCategoryId` (`+0x14`) is looked for among the children of the roots 5 and 46 (in tree order, a
//!   root without an `AchievementCategory.tbl` row skipped), and the first match with a row is returned as
//!   `{nGroupId, strGroupName, tSubGroups = {{nSubGroupId, strSubGroupName}}}`, its children without a row left out.
//!   Nothing is returned for a tradeskill without a row or a category not found there.
//! - `GetTradeskillAchievementLayout(nCategoryId)` (`FUN_14074fa90`): the progress map's entries in id order whose row
//!   has `flags` bits 1 and 2 clear, a `prerequisiteId` of 0 or one the player passes, `achievementCategoryId` equal
//!   to the argument and a `TradeskillAchievementLayout.tbl` row, as `Game.Achievement` objects.
//! - `Game.Achievement:GetTradeskillLayout()` (`0x140693ff0`): the layout row (`mgr + 0xc0`, keyed by
//!   `achievementId`, the first row of an id kept), as `{x = gridX, y = gridY, arParents = {{x, y}, ...}}`, the
//!   parents those of `achievementIdParent00..04` that are non-zero and have a layout row themselves, in that order;
//!   nil without a layout row.
//!
//! **The events** (0x00AF alone; the snapshot is silent). `FUN_140643f00` fires, for a record that is not revoked:
//! - for a row without `flags` bit 1 and with a title: while it is not completed and lies under the root 5 without a
//!   tradeskill checklist (kind 5), `TradeskillAchievementUpdate(achUpdated, nCompleted, nNeeded)` (`"aii"`); once it is
//!   completed `AlertAchievement(strText)` with tutorial 0x48, and `TradeskillAchievementComplete(idAchievement)` under
//!   the root 5;
//! - `AchievementGranted(achComplete)` for any completed one.
//!
//! Then `FUN_140611f20` fires `AchievementUpdated(ach)` for a row without `flags` bit 1, `ProfessionAchievementUpdated`
//! instead under the roots 5 and 46, revoked or not. A record without a row ends the message there.
//!
//! **The checklists** (`AchievementChecklist.tbl`): an entry's text is the name of what its `objectId` is, by the
//! achievement's type ([`Units::checklist_text`]). A row whose `objectId` names nothing is no entry: the counts skip it too
//! ([`Units::achievement_completed`], [`Units::achievement_needed`]), and a checklist's `value` is never read.
//!
//! **PROVISIONAL**:
//! - the alert's text (its id is lost to the decompiler) and that the manager's send limit (`FUN_1400a7fd0`), whose window
//!   `FUN_140642d10` sets, never holds one back;
//! - `GetDateCompleted`'s format, `12/26/2026 11:01:06 PM`, is what the real client gave on 2026-12-29 on a machine set to
//!   American English: `FUN_14034bfc0`, which has the UTC time from `FUN_14048bf80`, was not read;
//! - the item prerequisites of [`Units::achievement_schematics`] (`FUN_14049c010`);
//! - which achievements the categories of a zone come from ([`categories_for_zone`]);
//! - the order of `GetTradeskillAchievements`: its comparator (`0x14074e100`) was not read.

use std::cell::RefCell;
use std::collections::HashMap;

use mlua::{Lua, MetaMethod, MultiValue, Table, UserData, UserDataMethods, Value};
use openstar_wire::{AchievementRecord, AnyMessage};

use crate::module::ApiModule;
use crate::ui_event::EventArg;
use crate::unit::{units, Units};
use crate::weasel::Arg;

/// What `FUN_140643f00` reads of an `Achievement.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AchievementRow {
    /// `flags`: bit 2 gives no points, bit 4 makes it a guild achievement.
    pub flags: u32,
    /// `achievementPointEnum`.
    pub point_enum: u32,
    /// `achievementCategoryId` (`+0x08`).
    pub category: u32,
    /// `percCompletionToShow` (`+0x20`): not above 0, the row is in the map from the start.
    pub perc_to_show: f32,
    /// `prerequisiteId` (`+0x34`).
    pub prerequisite: u32,
    /// `achievementTypeId` (`+0x04`).
    pub type_id: u32,
    /// `objectId` (`+0x24`).
    pub object_id: u32,
    /// `objectIdAlt` (`+0x28`).
    pub object_alt: u32,
    /// `prerequisiteIdObjective` (`+0x3c`): what the item to craft has to pass.
    pub prerequisite_objective: u32,
    /// `achievementIdParentTier` (`+0x44`).
    pub parent_tier: u32,
    /// `localizedTextIdTitle` (`+0x14`), `localizedTextIdDesc` (`+0x18`) and `localizedTextIdProgress` (`+0x1c`).
    pub texts: [u32; 3],
    /// `worldZoneId` (`+0x10`).
    pub zone: u32,
    /// `value`: how many it needs.
    pub value: u32,
    /// `characterTitleId` (`+0x30`): the title it gives.
    pub character_title: u32,
    /// `achievementGroupId` (`+0x4c`).
    pub group: u32,
    /// `achievementSubGroupId` (`+0x50`).
    pub sub_group: u32,
}

/// An `AchievementChecklist.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChecklistRow {
    /// `bit`: its place in the progress mask.
    pub bit: u32,
    /// `objectId` (`+0x0c`): what it asks for, by the achievement's type.
    pub object: u32,
    /// `prerequisiteId` (`+0x14`).
    pub prerequisite: u32,
}

/// The tables behind an achievement's details.
#[derive(Debug, Clone, Default)]
pub struct AchievementDetails {
    /// `AchievementChecklist.tbl`, by `achievementId`.
    pub checklists: HashMap<u32, Vec<ChecklistRow>>,
    /// `AchievementText.tbl`'s texts: the checklist entries that are nothing else.
    pub checklist_texts: HashMap<u32, String>,
    /// `AchievementGroup.tbl`'s texts.
    pub groups: HashMap<u32, String>,
    /// `AchievementSubGroup.tbl`'s texts.
    pub sub_groups: HashMap<u32, String>,
}

/// A checklist of a tradeskill's (`progress_kind` 5): `TradeskillAchievementUpdate` is not fired for it.
const KIND_TRADESKILL_CHECKLIST: u32 = 5;
/// The root category of the tradeskill achievements.
const ROOT_TRADESKILL: u32 = 5;
/// The root category of the other tradeskill achievements.
const ROOT_HOBBY: u32 = 0x2e;
/// "Achievement Granted: $1n". **PROVISIONAL** (module docs).
const TEXT_GRANTED: u32 = 0x83ee;
/// The achievement types whose progress is crafting an item: the row's own, and any of its checklist's.
const TYPE_CRAFT_ITEM: u32 = 0x23;
const TYPE_CRAFT_ANY: u32 = 0x4c;
/// The other types [`Units::achievement_schematics`] answers for.
const TYPES_CRAFT_OTHER: [u32; 3] = [0x21, 0x26, 0x4d];
/// The type that asks for a standing (`objectIdAlt`) with a faction (`objectId`), and the one that asks for a level.
const TYPE_REPUTATION: u32 = 0x2a;
const TYPE_LEVEL: u32 = 0x36;
/// The checklist types that ask for tradeskill items (`FUN_140694a00`): crafting an item, learning a schematic.
const TYPE_CRAFT_EACH: u32 = 0x28;
const TYPE_LEARN_EACH: u32 = 0x2c;

/// `FUN_1406428d0`: the kind of progress an `achievementTypeId` keeps; 1, 3 and 5 are checklists.
pub fn progress_kind(type_id: u32) -> u32 {
    match type_id {
        5..=9 | 0x10 | 0x1c | 0x50 | 0x65 | 0x68 | 0x79 | 0x8c | 0x8d => 1,
        0xd | 0x26..=0x28 | 0x2c | 0x2f | 0x31 | 0x33 => 5,
        0x16 => 3,
        0x25 | 0x2a | 0x35 | 0x37 | 0x41 | 0x42 | 0x45 | 0x46 | 0x49 | 0x4a | 0x52 | 0x60 | 0x6a..=0x6d | 0x72
        | 0x86 | 0x9d => 4,
        0x2d | 0x34 | 0x4c | 0x4d | 0x75 => 7,
        0x36 | 0x40 | 0x5e | 0x66 | 0x6f | 0x70 | 0x76 | 0x8a | 0x8b => 8,
        99 => 2,
        0x74 => 9,
        _ => 0,
    }
}

/// An `AchievementCategory.tbl` row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AchievementCategoryRow {
    /// `ID`.
    pub id: u32,
    /// `localizedTextId`'s text.
    pub name: String,
    /// `achievementCategoryIdParent`.
    pub parent: u32,
}

/// A `TradeskillAchievementLayout.tbl` row: an achievement's place in a tradeskill tree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TradeskillLayout {
    /// `achievementId` (`+0x04`), the key of the layout map.
    pub achievement: u32,
    /// `achievementIdParent00..04` (`+0x08`).
    pub parents: [u32; 5],
    /// `gridX` (`+0x1c`).
    pub x: u32,
    /// `gridY` (`+0x20`).
    pub y: u32,
}

/// A node of the category tree (`0x18` bytes: the id and the children).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CategoryNode {
    pub id: u32,
    pub children: Vec<CategoryNode>,
}

impl AchievementRow {
    /// The points a completion adds, and whether they go to the guild.
    pub fn points(&self) -> (u32, bool) {
        let by_enum = match self.point_enum {
            1 => 10,
            2 => 25,
            3 => 50,
            _ => 0,
        };
        let guild = self.flags & 4 != 0;
        let points = if self.flags & 2 != 0 { 0 } else { by_enum };
        (points, guild)
    }
}

/// The achievement manager's state.
#[derive(Debug, Clone, Default)]
pub struct AchievementState {
    /// `Achievement.tbl`, by id.
    pub rows: HashMap<u32, AchievementRow>,
    /// `mgr + 0x68`: the progress records, by id.
    pub progress: HashMap<u32, AchievementRecord>,
    /// `world + 0x7f74`.
    pub points: u32,
    /// `world + 0x7f78`.
    pub guild_points: u32,
    /// `AchievementCategory.tbl`, by id.
    pub categories: HashMap<u32, AchievementCategoryRow>,
    /// `mgr + 0x88`: the category tree's roots.
    pub tree: Vec<CategoryNode>,
    /// The first child tier of each row, in table order (`entry + 0x10`).
    pub child_tier: HashMap<u32, u32>,
    /// The rows' texts, by text id.
    pub texts: HashMap<u32, String>,
    /// `mgr + 0x100`: the recently completed achievements, newest first.
    pub recent: Vec<u32>,
    /// `mgr + 0xc0`: the tradeskill trees' layout rows, by achievement id.
    pub tradeskill_layouts: HashMap<u32, TradeskillLayout>,
    /// The checklists, groups and sub groups.
    pub details: AchievementDetails,
}

/// `FUN_140644c60`: the node of `id` in `roots`, made (with its parents) if missing; `None` when a row is missing.
fn category_node<'a>(
    roots: &'a mut Vec<CategoryNode>,
    rows: &HashMap<u32, AchievementCategoryRow>,
    id: u32,
    depth: u32,
) -> Option<&'a mut CategoryNode> {
    let row = rows.get(&id)?;
    // A cycle in the data would recurse forever in the client; stop it here.
    if depth > 32 {
        return None;
    }
    let list = if row.parent == 0 {
        roots
    } else {
        &mut category_node(roots, rows, row.parent, depth + 1)?.children
    };
    let i = match list.iter().position(|n| n.id == id) {
        Some(i) => i,
        None => {
            list.push(CategoryNode { id, children: Vec::new() });
            list.len() - 1
        }
    };
    list.get_mut(i)
}

impl AchievementState {
    /// `FUN_140644d30`: the root above `category` (the last one whose row exists).
    fn root_category(&self, category: u32) -> u32 {
        let mut id = category;
        for _ in 0..32 {
            match self.categories.get(&id) {
                Some(row) if row.parent != 0 => id = row.parent,
                _ => break,
            }
        }
        id
    }
}

impl AchievementState {
    /// `FUN_140643f00`, as far as the progress map and the points.
    pub fn apply(&mut self, r: &AchievementRecord, revoke: bool) {
        let id = u32::from(r.achievement_id);
        let Some(row) = self.rows.get(&id).copied() else {
            // A new entry needs the row; an existing one cannot lack it, since only rows make entries.
            return;
        };
        if revoke {
            self.progress.remove(&id);
            return;
        }
        self.progress.insert(id, r.clone());
        if r.value_c != 0 {
            let (points, guild) = row.points();
            let total = if guild { &mut self.guild_points } else { &mut self.points };
            *total = total.wrapping_add(points);
            if row.flags & 2 == 0 && !matches!(self.root_category(row.category), 5 | 0x2e) {
                self.recent.push(id);
                // `0x140642c30`: the later completion first. PROVISIONAL: ties keep their order (a stable sort).
                let time = |id: &u32| self.progress.get(id).map_or(0, |r| r.value_c);
                let mut recent = std::mem::take(&mut self.recent);
                recent.sort_by_key(|id| std::cmp::Reverse(time(id)));
                self.recent = recent;
            }
        }
    }

    /// Whether `category` lies under one of the tradeskills' roots.
    fn is_tradeskill(&self, category: u32) -> bool {
        matches!(self.root_category(category), ROOT_TRADESKILL | ROOT_HOBBY)
    }

    /// The checklist of `id`, by bit; a row past the 32 bits is no entry.
    fn checklist(&self, id: u32) -> Vec<ChecklistRow> {
        let mut rows = self.details.checklists.get(&id).cloned().unwrap_or_default();
        rows.retain(|r| r.bit < 32);
        rows.sort_by_key(|r| r.bit);
        rows
    }

    /// The text of the row's `slot`th text id (title, description, progress).
    fn text(&self, id: u32, slot: usize) -> String {
        let Some(row) = self.rows.get(&id) else { return String::new() };
        self.texts.get(&row.texts[slot]).cloned().unwrap_or_default()
    }
}

/// The achievement manager, kept in [`Units`].
pub type AchievementCell = RefCell<AchievementState>;

impl Units {
    /// The `Achievement.tbl` rows.
    /// Like the manager's creation (`FUN_14048c540`), the rows whose `percCompletionToShow` is not above 0 get an
    /// empty entry.
    /// The rows in table order: a row's child tier is the first row naming it as `achievementIdParentTier`.
    pub fn with_achievements(self, rows: impl IntoIterator<Item = (u32, AchievementRow)>) -> Units {
        {
            let rows: Vec<(u32, AchievementRow)> = rows.into_iter().collect();
            let mut a = self.achievements.borrow_mut();
            for (id, row) in &rows {
                if row.parent_tier != 0 {
                    a.child_tier.entry(row.parent_tier).or_insert(*id);
                }
            }
            let rows: HashMap<u32, AchievementRow> = rows.into_iter().collect();
            for (&id, row) in &rows {
                if row.perc_to_show <= 0.0 {
                    if let Ok(achievement_id) = u16::try_from(id) {
                        a.progress.entry(id).or_insert(AchievementRecord { achievement_id, ..Default::default() });
                    }
                }
            }
            a.rows = rows;
        }
        self
    }

    /// The checklists, groups and sub groups.
    pub fn with_achievement_details(self, details: AchievementDetails) -> Units {
        self.achievements.borrow_mut().details = details;
        self
    }

    /// `FUN_14048c100`: the text of a checklist entry of an achievement of `type_id`: the name of the creature, quest,
    /// achievement, zone, item, schematic, taxi node, challenge or housing plug its `objectId` is, or a text of
    /// `AchievementText.tbl`. `None` when there is no such row, and then there is no entry; a row without a text gives "".
    /// The client also asks the item database about an item (`FUN_140444550`), taken to be whether it has the item.
    pub(crate) fn checklist_text(&self, lua: &Lua, type_id: u32, object: u32) -> Option<String> {
        let items = crate::item::data(lua);
        let item = |id: u32| items.items.get(&id).map(|r| crate::weasel::plain_name(items.text(r.name_text)));
        match type_id {
            5 | 16 | 104 => self.creature_names.get(&object).cloned(),
            6 => self.quest_data.texts.get(&object).map(|t| t.title.clone()),
            7 => self.achievement_title(object),
            8 => self.world_zones.get(&object).map(|z| z.name.clone()),
            9 | 38 | TYPE_CRAFT_EACH | 80 | 141 => item(object),
            13 => self.achievements.borrow().details.checklist_texts.get(&object).cloned(),
            TYPE_LEARN_EACH => {
                let t = self.tradeskill_tables();
                t.schematics.get(&object).map(|_| t.schematic_names.get(&object).cloned().unwrap_or_default())
            }
            101 => self.taxi_nodes.get(&object).map(|n| n.name.clone()),
            121 => self.challenge_tables.defs.get(&object).map(|c| c.name.clone()),
            140 => self.housing_tables.plug_items.get(&object).map(|p| p.name.clone()),
            _ => None,
        }
    }

    /// The entries of `id`'s checklist, by bit; `None` for a type that keeps none.
    fn checklist_entries(&self, lua: &Lua, id: u32) -> Option<Vec<(ChecklistRow, String)>> {
        let (type_id, rows) = {
            let a = self.achievements.borrow();
            let type_id = a.rows.get(&id).map(|r| r.type_id).filter(|&t| matches!(progress_kind(t), 1 | 3 | 5))?;
            (type_id, a.checklist(id))
        };
        Some(rows.into_iter().filter_map(|c| Some((c, self.checklist_text(lua, type_id, c.object)?))).collect())
    }

    /// `FUN_14048c3d0`: how far achievement `id` is, 0 without a progress entry: the checked entries of a checklist, the
    /// player's reputation with the faction or level, else the record's count, the word a checklist has its mask in
    /// (checked against the real client on 2026-12-29). At 0 a tier tells how far the one before it is.
    pub fn achievement_completed(&self, lua: &Lua, id: u32) -> u32 {
        let mut id = id;
        // The client recurses; the bound is for a cycle in the data.
        for _ in 0..32 {
            let (row, progress) = {
                let a = self.achievements.borrow();
                let (Some(row), Some(r)) = (a.rows.get(&id), a.progress.get(&id)) else { return 0 };
                (*row, r.value_a)
            };
            let done = match self.checklist_entries(lua, id) {
                Some(entries) => entries.iter().filter(|(c, _)| progress >> c.bit & 1 != 0).count() as u32,
                None if row.type_id == TYPE_REPUTATION => self.reputation(row.object_id).unwrap_or(0.0).max(0.0) as u32,
                None if row.type_id == TYPE_LEVEL => self.player().and_then(|p| self.get(p)).map_or(0, |p| p.level),
                None => progress,
            };
            if done != 0 || row.parent_tier == 0 {
                return done;
            }
            id = row.parent_tier;
        }
        0
    }

    /// `FUN_14048c320`: what achievement `id` needs: a checklist's entries, the reputation the standing starts at, else
    /// the row's `value`. **PROVISIONAL**: that the standing is `objectIdAlt` (the argument is lost to the decompiler; it
    /// is 10, Beloved, in every row, as their texts ask).
    pub fn achievement_needed(&self, lua: &Lua, id: u32) -> u32 {
        let Some(row) = self.achievements.borrow().rows.get(&id).copied() else { return 0 };
        match self.checklist_entries(lua, id) {
            Some(entries) => entries.len() as u32,
            None if row.type_id == TYPE_REPUTATION => {
                openstar_rules::faction::level_threshold(row.object_alt).max(0.0) as u32
            }
            None => row.value,
        }
    }

    /// An achievement's `localizedTextIdTitle` as text, `None` without its row.
    pub(crate) fn achievement_title(&self, id: u32) -> Option<String> {
        let a = self.achievements.borrow();
        let title = a.rows.get(&id)?.texts[0];
        Some(a.texts.get(&title).cloned().unwrap_or_default())
    }

    /// The texts the rows name.
    pub fn with_achievement_texts(self, texts: HashMap<u32, String>) -> Units {
        self.achievements.borrow_mut().texts = texts;
        self
    }

    /// `AchievementCategory.tbl` in table order, and the tree built from it (`FUN_1406431b0`).
    pub fn with_achievement_categories(self, rows: Vec<AchievementCategoryRow>) -> Units {
        {
            let mut a = self.achievements.borrow_mut();
            a.categories = rows.iter().map(|r| (r.id, r.clone())).collect();
            let mut tree = Vec::new();
            for r in &rows {
                category_node(&mut tree, &a.categories, r.id, 0);
            }
            a.tree = tree;
        }
        self
    }

    /// `TradeskillAchievementLayout.tbl` in table order (`FUN_1406431b0`): the first row of an achievement is kept.
    pub fn with_tradeskill_layouts(self, rows: Vec<TradeskillLayout>) -> Units {
        {
            let mut a = self.achievements.borrow_mut();
            for r in rows {
                a.tradeskill_layouts.entry(r.achievement).or_insert(r);
            }
        }
        self
    }

    /// `FUN_14074fa90`: the entries, in id order, of `category` placed in a tradeskill tree.
    /// PROVISIONAL: a prerequisite the checker here cannot evaluate fails.
    pub fn tradeskill_layout_achievements(&self, category: u32) -> Vec<u32> {
        let a = self.achievements.borrow();
        let mut ids: Vec<u32> = a.progress.keys().copied().filter(|id| a.tradeskill_layouts.contains_key(id)).collect();
        ids.sort_unstable();
        ids.retain(|id| {
            a.rows.get(id).is_some_and(|row| {
                row.flags & 6 == 0
                    && row.category == category
                    && (row.prerequisite == 0
                        || self.check_prerequisite(self.player().unwrap_or(0), row.prerequisite) == Some(true))
            })
        });
        ids
    }

    /// `FUN_1406449a0`: the categories with a listed achievement of the kind (`guild`), and those above them.
    /// PROVISIONAL: a prerequisite the checker here cannot evaluate fails.
    pub fn achievement_categories(&self, guild: bool) -> std::collections::HashSet<u32> {
        let a = self.achievements.borrow();
        let mut set = std::collections::HashSet::new();
        for id in a.progress.keys() {
            let Some(row) = a.rows.get(id).filter(|r| self.achievement_listed(&a, r, guild)) else { continue };
            let mut c = row.category;
            for _ in 0..32 {
                if c == 0 || !set.insert(c) {
                    break;
                }
                match a.categories.get(&c) {
                    Some(r) => c = r.parent,
                    None => break,
                }
            }
        }
        set
    }

    /// What `FUN_1406449a0` and `FUN_140644610` keep of the manager's entries: `flags` bit 1 clear, bit 2 matching
    /// `guild`, a root category other than 5 and 46, and a `prerequisiteId` of 0 or one the player passes.
    /// PROVISIONAL: a prerequisite the checker here cannot evaluate fails.
    fn achievement_listed(&self, a: &AchievementState, row: &AchievementRow, guild: bool) -> bool {
        row.flags & 2 == 0
            && (row.flags & 4 != 0) == guild
            && !matches!(a.root_category(row.category), 5 | 0x2e)
            && (row.prerequisite == 0
                || self.check_prerequisite(self.player().unwrap_or(0), row.prerequisite) == Some(true))
    }

    /// `FUN_140644610`: the listed entries, in id order, in `category` (or, with `nested`, under it).
    pub fn achievements_in_category(&self, category: u32, nested: bool, guild: bool) -> Vec<u32> {
        let a = self.achievements.borrow();
        let mut ids: Vec<u32> = a.progress.keys().copied().collect();
        ids.sort_unstable();
        ids.retain(|id| {
            let Some(row) = a.rows.get(id).filter(|r| self.achievement_listed(&a, r, guild)) else { return false };
            if !nested {
                return row.category == category;
            }
            let mut c = row.category;
            for _ in 0..32 {
                if c == 0 {
                    break;
                }
                if c == category {
                    return true;
                }
                match a.categories.get(&c) {
                    Some(r) => c = r.parent,
                    None => break,
                }
            }
            false
        });
        ids
    }

    /// The character's and the guild's achievement points.
    pub fn achievement_points(&self) -> (u32, u32) {
        let a = self.achievements.borrow();
        (a.points, a.guild_points)
    }

    /// Applies `msg` if it is 0x00AE or 0x00AF; returns whether it was.
    pub(crate) fn apply_achievement(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::AchievementList(m) => {
                let mut a = self.achievements.borrow_mut();
                for r in &m.achievements {
                    a.apply(r, false);
                }
            }
            // FUN_140611f20.
            AnyMessage::AchievementUpdate(m) => {
                for r in &m.achievements {
                    let id = u32::from(r.achievement_id);
                    let Some(row) = self.achievements.borrow().rows.get(&id).copied() else { break };
                    self.achievements.borrow_mut().apply(r, m.flag);
                    if !m.flag {
                        self.announce_achievement(id, &row, r.value_c != 0);
                    }
                    if row.flags & 2 == 0 {
                        let profession = self.achievements.borrow().is_tradeskill(row.category);
                        let name = if profession { "ProfessionAchievementUpdated" } else { "AchievementUpdated" };
                        self.fire(name, vec![EventArg::Achievement(id)]);
                    }
                }
            }
            other => return self.apply_character_title(other),
        }
        true
    }

    /// What `FUN_140643f00` says of a record that is not silent (module docs).
    fn announce_achievement(&self, id: u32, row: &AchievementRow, complete: bool) {
        let root = self.achievements.borrow().root_category(row.category);
        if row.flags & 2 == 0 && row.texts[0] != 0 {
            if !complete {
                if root == ROOT_TRADESKILL && progress_kind(row.type_id) != KIND_TRADESKILL_CHECKLIST {
                    let count = |needed| EventArg::AchievementCount { id, needed };
                    let args = vec![EventArg::Achievement(id), count(false), count(true)];
                    self.fire("TradeskillAchievementUpdate", args);
                }
            } else {
                self.fire("AlertAchievement", vec![EventArg::AchievementGranted(id)]);
                self.show_tutorial(crate::tutorial::raised::ACHIEVEMENT);
                if root == ROOT_TRADESKILL {
                    self.fire("TradeskillAchievementComplete", vec![EventArg::Int(id.into())]);
                }
            }
        }
        if complete {
            self.fire("AchievementGranted", vec![EventArg::Achievement(id)]);
        }
    }

    /// Every listed achievement of the kind, in id order (`FUN_1406444c0`).
    pub fn all_achievements(&self, guild: bool) -> Vec<u32> {
        let a = self.achievements.borrow();
        let mut ids: Vec<u32> = a.progress.keys().copied().collect();
        ids.retain(|id| a.rows.get(id).is_some_and(|r| self.achievement_listed(&a, r, guild)));
        ids.sort_unstable();
        ids
    }

    /// `FUN_14074e150`: a tradeskill's achievements, those in its category (`Tradeskill.tbl` `achievementCategoryId`) or
    /// in one right under it; `None` for a tradeskill without a row or a category. The client sorts them by the first
    /// schematic each rewards; here they are in id order.
    pub fn tradeskill_achievements(&self, tradeskill: u32) -> Option<Vec<u32>> {
        let tables = self.tradeskill_tables();
        let category = tables.tradeskills.get(&tradeskill).map(|d| d.achievement_category).filter(|&c| c != 0)?;
        let a = self.achievements.borrow();
        let mut ids: Vec<u32> = a.progress.keys().copied().collect();
        ids.retain(|id| {
            a.rows.get(id).is_some_and(|r| {
                r.flags & 6 == 0
                    && (r.category == category || a.categories.get(&r.category).is_some_and(|c| c.parent == category))
            })
        });
        ids.sort_unstable();
        Some(ids)
    }

    /// The schematics an achievement that asks for crafting is met by (`FUN_1405e6ad0`), in table order (by id). Its
    /// category has to lie right under the category of a tradeskill the player has a profession of. Of that tradeskill's
    /// schematics with a tier, those are kept whose output is the row's `objectId` (any for 0) and passes its
    /// `prerequisiteIdObjective`, and, but for [`TYPE_CRAFT_ITEM`], also is the object of a checklist row or passes its
    /// `prerequisiteId`.
    ///
    /// **PROVISIONAL**: a prerequisite about the item (`FUN_14049c010`: types 133 to 137 and 146, which nothing here
    /// knows) is taken as not passed. That leaves the 24 rows of [`TYPE_CRAFT_ITEM`] that have one without schematics.
    pub fn achievement_schematics(&self, id: u32) -> Vec<u32> {
        let a = self.achievements.borrow();
        let Some(row) = a.rows.get(&id) else { return Vec::new() };
        if !matches!(row.type_id, TYPE_CRAFT_ITEM | TYPE_CRAFT_ANY | TYPE_CRAFT_EACH) && !TYPES_CRAFT_OTHER.contains(&row.type_id) {
            return Vec::new();
        }
        let tables = self.tradeskill_tables();
        let Some(parent) = a.categories.get(&row.category).map(|c| c.parent) else { return Vec::new() };
        let tradeskill = tables.tradeskills.iter().filter(|(_, d)| d.achievement_category == parent).map(|(&id, _)| id).min();
        let Some(tradeskill) = tradeskill.filter(|&t| t != 0 && self.profession(t).is_some()) else { return Vec::new() };
        let passes = |preq: u32| self.check_prerequisite(self.player().unwrap_or(0), preq) == Some(true);
        let checklist = a.checklist(id);
        let made = tables.schematics.iter().filter(|(_, s)| {
            s.tradeskill == tradeskill
                && s.tier != 0
                && (row.object_id == 0 || row.object_id == s.output)
                && (row.prerequisite_objective == 0 || passes(row.prerequisite_objective))
                && (row.type_id == TYPE_CRAFT_ITEM
                    || checklist.iter().any(|c| c.object == s.output || (c.prerequisite != 0 && passes(c.prerequisite))))
        });
        let mut ids: Vec<u32> = made.map(|(&id, _)| id).collect();
        ids.sort_unstable();
        ids
    }

    /// The schematics whose output is one of `items`, in id order.
    fn schematics_making(&self, items: &[u32]) -> Vec<u32> {
        let tables = self.tradeskill_tables();
        let made = tables.schematics.iter().filter(|(_, s)| s.output != 0 && items.contains(&s.output));
        let mut ids: Vec<u32> = made.map(|(&id, _)| id).collect();
        ids.sort_unstable();
        ids
    }
}

/// `AchievementsLib` (preloaded). Natives not built here raise the catalogue's errors.
#[derive(Default)]
pub struct AchievementsLib;

impl ApiModule for AchievementsLib {
    fn name(&self) -> &'static str {
        "AchievementsLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        // `0x14074fe60`: world `+0x7f74`, 0 with no world.
        t.set(
            "GetAchievementPoints",
            lua.create_function(|lua, ()| Ok(units(lua).map_or(0, |u| u.achievement_points().0)))?,
        )?;
        // `0x14074feb0`: world `+0x7f78` (the guild points 0x00AE / 0x00AF accumulate), 0 with no world.
        t.set(
            "GetGuildAchievementPoints",
            lua.create_function(|lua, ()| Ok(units(lua).map_or(0, |u| u.achievement_points().1)))?,
        )?;
        // FUN_14074d350: the category's `achievementCategoryIdParent` (`+0x0c`), nil for an id without a row.
        t.set(
            "GetCategoryParent",
            lua.create_function(|lua, id: Value| {
                let id = crate::quest_log::number_arg(&id);
                Ok(units(lua).and_then(|u| u.achievements.borrow().categories.get(&id).map(|r| r.parent)))
            })?,
        )?;
        t.set("GetCategoryForMatchingGame", lua.create_function(category_for_matching_game)?)?;
        t.set("GetAchievementCategoryTree", lua.create_function(category_tree)?)?;
        t.set("GetRecentCompletedAchievements", lua.create_function(recent_completed)?)?;
        t.set("GetTradeskillAchievementCategoryTree", lua.create_function(tradeskill_category_tree)?)?;
        // FUN_14074fa90.
        t.set(
            "GetTradeskillAchievementLayout",
            lua.create_function(|lua, category: Value| {
                let out = lua.create_table()?;
                let Some(u) = units(lua) else { return Ok(out) };
                for id in u.tradeskill_layout_achievements(crate::quest_log::number_arg(&category)) {
                    out.raw_push(Achievement(id))?;
                }
                Ok(out)
            })?,
        )?;
        // FUN_14074d400: (nCategoryId, bIncludeSubcategories, bGuild).
        t.set(
            "GetAchievementsForCategory",
            lua.create_function(|lua, (category, nested, guild): (Option<u32>, Value, Value)| {
                let out = lua.create_table()?;
                let Some(u) = units(lua) else { return Ok(out) };
                for id in u.achievements_in_category(category.unwrap_or(0), truthy(&nested), truthy(&guild)) {
                    out.raw_push(Achievement(id))?;
                }
                Ok(out)
            })?,
        )?;
        // FUN_14074ce20.
        t.set(
            "GetAchievements",
            lua.create_function(|lua, guild: Value| {
                let ids = units(lua).map(|u| u.all_achievements(truthy(&guild))).unwrap_or_default();
                lua.create_sequence_from(ids.into_iter().map(Achievement))
            })?,
        )?;
        // FUN_14074e150: nothing for a tradeskill without achievements.
        t.set(
            "GetTradeskillAchievements",
            lua.create_function(|lua, tradeskill: Value| {
                let id = crate::quest_log::number_arg(&tradeskill);
                let Some(ids) = units(lua).and_then(|u| u.tradeskill_achievements(id)) else {
                    return Ok(MultiValue::new());
                };
                let list = lua.create_sequence_from(ids.into_iter().map(Achievement))?;
                Ok(MultiValue::from_vec(vec![Value::Table(list)]))
            })?,
        )?;
        t.set("GetAchievementZones", lua.create_function(achievement_zones)?)?;
        t.set("GetCategoriesForZone", lua.create_function(categories_for_zone)?)?;
        crate::catalog::set_library_constants(lua, &t, "AchievementsLib")?;
        Ok(t)
    }
}

/// `AchievementsLib.GetAchievementZones()` (`FUN_14074d6e0`): `{ nId, strName }` for each zone with a row that an
/// `Achievement.tbl` row names, listed or not, by zone id (`FUN_140644800`).
fn achievement_zones(lua: &Lua, _: MultiValue) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(out) };
    let a = u.achievements.borrow();
    let zones: std::collections::BTreeSet<u32> = a.rows.values().map(|r| r.zone).collect();
    for (id, zone) in zones.iter().filter_map(|id| Some((*id, u.world_zones.get(id)?))) {
        let t = lua.create_table()?;
        t.set("nId", id)?;
        t.set("strName", zone.name.as_str())?;
        out.raw_push(t)?;
    }
    Ok(out)
}

/// `AchievementsLib.GetCategoriesForZone(idZone)` (`FUN_14074d930`): `{ nCategoryId, strCategoryName }` for each category
/// with a row of the achievements of the zone and of the zones it lies in (`FUN_140644ee0`). The decompilation loses the
/// second key; it is the category tree's. **PROVISIONAL**: that the zone's node (`FUN_14043ed60`) goes on to its parent
/// (`+0x10`), that the lists by zone (`mgr + 0x118`, filled by `FUN_1406431b0`) hold the listed achievements' categories,
/// and that `FUN_1403d2b70` sorts them and drops the repeated ones.
fn categories_for_zone(lua: &Lua, zone: Value) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(out) };
    let zone = crate::quest_log::number_arg(&zone);
    let ids = u.all_achievements(false);
    let a = u.achievements.borrow();
    let in_zone = ids.iter().filter_map(|id| a.rows.get(id)).filter(|r| r.zone != 0 && u.is_zone_in_zone(zone, r.zone));
    let categories: std::collections::BTreeSet<u32> = in_zone.map(|r| r.category).collect();
    for row in categories.iter().filter_map(|c| a.categories.get(c)) {
        let t = lua.create_table()?;
        t.set("nCategoryId", row.id)?;
        t.set("strCategoryName", row.name.as_str())?;
        out.raw_push(t)?;
    }
    Ok(out)
}

fn truthy(v: &Value) -> bool {
    !matches!(v, Value::Nil | Value::Boolean(false))
}

/// The category a random queue of `match_type` names (`FUN_14074dd70`'s switch): Battleground and Open Arena 70,
/// Dungeon, Prime Dungeon and Prime Expedition 65, Adventure 78, Expedition and its kin 162, any other 363.
pub fn random_match_category(match_type: u32) -> u32 {
    match match_type {
        0 | 5 => 0x46,
        1 | 10 | 14 => 0x41,
        2 => 0x4e,
        8 | 11 | 15 => 0xa2,
        _ => 0x16b,
    }
}

/// `AchievementsLib.GetCategoryForMatchingGame(matchingGame)` (`FUN_14074dd70`): nil unless the argument is a
/// `Game.MatchMakingEntry`; else `{ nCategoryId, strCategoryName }` of
/// - a random entry (no game type, `+0x18`): the category of its `MatchType` ([`random_match_category`]);
/// - an entry with a map (`+0x10`): the map's `achievementCategoryId` (`MatchingGameMap` `+0x1c`); a map with none
///   gives an empty table;
/// - an entry with a game type but no map: the first `MatchingGameMap` row, in table order, of the same game type
///   with a category that has a row.
///
/// A category id without an `AchievementCategory.tbl` row gives nil.
fn category_for_matching_game(lua: &Lua, entry: Value) -> mlua::Result<Value> {
    let Some(e) = crate::content_finder::entry_of(&entry) else { return Ok(Value::Nil) };
    let Some(u) = units(lua) else { return Ok(Value::Nil) };
    let a = u.achievements.borrow();
    let row = |id: u32| a.categories.get(&id);
    let found = match (&e.game_type, &e.map) {
        (None, _) => row(random_match_category(e.match_type)),
        (Some(_), Some(m)) if m.achievement_category == 0 => return Ok(Value::Table(lua.create_table()?)),
        (Some(_), Some(m)) => row(m.achievement_category),
        (Some(t), None) => u
            .content_finder
            .maps
            .iter()
            .filter(|m| m.achievement_category != 0)
            .filter(|m| u.content_finder.types.get(&m.game_type_id).is_some_and(|mt| mt.id == t.id))
            .find_map(|m| row(m.achievement_category)),
    };
    let Some(r) = found else { return Ok(Value::Nil) };
    let t = lua.create_table()?;
    t.set("nCategoryId", r.id)?;
    t.set("strCategoryName", r.name.as_str())?;
    Ok(Value::Table(t))
}

/// `AchievementsLib.GetAchievementCategoryTree(bGuild)` (`FUN_14074e4f0`): the tree's first three levels, each node
/// in the set as `{nCategoryId, strCategoryName, tGroups = {{nGroupId, strGroupName, tSubGroups = {{nSubGroupId,
/// strSubGroupName}}}}}`. A node out of the set is left out with everything under it.
fn category_tree(lua: &Lua, guild: Value) -> mlua::Result<Table> {
    let guild = truthy(&guild);
    let out = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(out) };
    let set = u.achievement_categories(guild);
    let a = u.achievements.borrow();
    let name = |id: u32| a.categories.get(&id).map(|r| r.name.clone()).unwrap_or_default();
    for c in a.tree.iter().filter(|n| set.contains(&n.id)) {
        let ct = lua.create_table()?;
        ct.set("nCategoryId", c.id)?;
        ct.set("strCategoryName", name(c.id))?;
        let groups = lua.create_table()?;
        for g in c.children.iter().filter(|n| set.contains(&n.id)) {
            let gt = lua.create_table()?;
            gt.set("nGroupId", g.id)?;
            gt.set("strGroupName", name(g.id))?;
            let subs = lua.create_table()?;
            for s in g.children.iter().filter(|n| set.contains(&n.id)) {
                let st = lua.create_table()?;
                st.set("nSubGroupId", s.id)?;
                st.set("strSubGroupName", name(s.id))?;
                subs.raw_push(st)?;
            }
            gt.set("tSubGroups", subs)?;
            groups.raw_push(gt)?;
        }
        ct.set("tGroups", groups)?;
        out.raw_push(ct)?;
    }
    Ok(out)
}

/// `AchievementsLib.GetTradeskillAchievementCategoryTree(nTradeskillId)` (`FUN_14074f1e0`).
fn tradeskill_category_tree(lua: &Lua, tradeskill: Value) -> mlua::Result<MultiValue> {
    let Some(u) = units(lua) else { return Ok(MultiValue::new()) };
    let Some(target) = u
        .tradeskill_tables()
        .tradeskills
        .get(&crate::quest_log::number_arg(&tradeskill))
        .map(|d| d.achievement_category)
    else {
        return Ok(MultiValue::new());
    };
    let a = u.achievements.borrow();
    let roots = a.tree.iter().filter(|n| matches!(n.id, 5 | 0x2e) && a.categories.contains_key(&n.id));
    let Some((group, row)) =
        roots.flat_map(|r| &r.children).filter(|g| g.id == target).find_map(|g| Some((g, a.categories.get(&g.id)?)))
    else {
        return Ok(MultiValue::new());
    };
    let out = lua.create_table()?;
    out.set("nGroupId", row.id)?;
    out.set("strGroupName", row.name.as_str())?;
    let subs = lua.create_table()?;
    for s in group.children.iter().filter_map(|s| a.categories.get(&s.id)) {
        let st = lua.create_table()?;
        st.set("nSubGroupId", s.id)?;
        st.set("strSubGroupName", s.name.as_str())?;
        subs.raw_push(st)?;
    }
    out.set("tSubGroups", subs)?;
    Ok(MultiValue::from_vec(vec![Value::Table(out)]))
}

/// `AchievementsLib.GetRecentCompletedAchievements(nMax = 5, bGuild)` (`FUN_14074d090`).
fn recent_completed(lua: &Lua, (max, guild): (Option<i64>, Value)) -> mlua::Result<Table> {
    let max = max.unwrap_or(5);
    let guild = !matches!(guild, Value::Nil | Value::Boolean(false));
    let out = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(out) };
    let a = u.achievements.borrow();
    let mut n = 0;
    for &id in &a.recent {
        if n >= max {
            break;
        }
        let Some(row) = a.progress.contains_key(&id).then(|| a.rows.get(&id)).flatten() else { continue };
        if (row.flags & 4 != 0) == guild {
            out.raw_push(Achievement(id))?;
            n += 1;
        }
    }
    Ok(out)
}

/// `Game.Achievement`: an `Achievement.tbl` row's static entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Achievement(pub u32);

/// The id and the row of the achievement a Lua value holds.
fn row_of(lua: &Lua, v: &Value) -> Option<(u32, AchievementRow)> {
    let a = Achievement::held(v)?;
    Some((a.0, a.row(lua)?))
}

/// A name out of the manager's tables for the value's achievement, "" without one.
fn named(
    lua: &Lua,
    v: &Value,
    pick: impl for<'a> Fn(&'a AchievementState, &AchievementRow) -> Option<&'a String>,
) -> String {
    let (Some((_, row)), Some(u)) = (row_of(lua, v), units(lua)) else { return String::new() };
    let a = u.achievements.borrow();
    pick(&a, &row).cloned().unwrap_or_default()
}

/// A count of the value's achievement, 0 without a progress entry (`FUN_140643ea0`).
fn count(lua: &Lua, v: &Value, of: impl Fn(&Units, &Lua, u32) -> u32) -> u32 {
    let (Some(Achievement(id)), Some(u)) = (Achievement::held(v), units(lua)) else { return 0 };
    let tracked = u.achievements.borrow().progress.contains_key(&id);
    if tracked { of(&u, lua, id) } else { 0 }
}

/// `Achievement:GetChecklistItems()` (`FUN_140694a00`): `{ strChecklistEntry, bIsComplete, idSchematic }` for each bit
/// with a text; nil without a progress entry or for a type without a checklist. `idSchematic` is there for the types
/// that want an item crafted (the item's schematic, `+0x1cc` of its record, when it has one) and a schematic learned.
fn checklist_items(lua: &Lua, this: &Value) -> mlua::Result<Option<Table>> {
    let (Some((id, row)), Some(u)) = (row_of(lua, this), units(lua)) else { return Ok(None) };
    let Some(mask) = u.achievements.borrow().progress.get(&id).map(|r| r.value_a) else { return Ok(None) };
    let Some(entries) = u.checklist_entries(lua, id) else { return Ok(None) };
    let out = lua.create_table()?;
    for (c, text) in entries {
        let t = lua.create_table()?;
        // The texts of type 13 name creatures by their tokens (`$(creature=75460)`).
        let text = if text.contains('$') { crate::spell_tokens::format(lua, &text, &[]) } else { text };
        t.set("strChecklistEntry", text)?;
        t.set("bIsComplete", mask >> c.bit & 1 != 0)?;
        let schematic = match row.type_id {
            TYPE_CRAFT_EACH => u.schematics_making(&[c.object]).first().copied(),
            TYPE_LEARN_EACH => Some(c.object),
            _ => None,
        };
        t.set("idSchematic", schematic)?;
        out.raw_push(t)?;
    }
    Ok(Some(out))
}

/// `Achievement:GetTradeskillRewards()` (`FUN_140694fe0`): nil without a `TradeskillAchievementReward.tbl` row; else
/// `{ idFaction, nFactionAmount, nTalentPoints, arSchematics = {{ idSchematic, itemCrafted }}, arBonuses = {{ strIcon,
/// strName, strTooltip }} }`, the first two only with a faction. A schematic without its row or its output item is left
/// out. The bonuses are the `TradeskillBonus.tbl` rows naming the achievement (`DAT_140c65b90 + 0x50`).
fn tradeskill_rewards(lua: &Lua, this: &Value) -> mlua::Result<Option<Table>> {
    let (Some((id, _)), Some(u)) = (row_of(lua, this), units(lua)) else { return Ok(None) };
    let tables = u.tradeskill_tables();
    let Some(reward) = tables.rewards_of_achievement.get(&id) else { return Ok(None) };
    let t = lua.create_table()?;
    if reward.faction != 0 {
        t.set("idFaction", reward.faction)?;
        t.set("nFactionAmount", reward.faction_amount)?;
    }
    t.set("nTalentPoints", reward.talent_points)?;
    let items = crate::item::data(lua);
    let schematics = lua.create_table()?;
    for &s in reward.schematics.iter().filter(|&&s| s != 0) {
        let Some(output) = tables.schematics.get(&s).map(|s| s.output).filter(|o| items.items.contains_key(o)) else {
            continue;
        };
        let st = lua.create_table()?;
        st.set("idSchematic", s)?;
        st.set("itemCrafted", crate::item::LuaItem::Data(output))?;
        schematics.raw_push(st)?;
    }
    t.set("arSchematics", schematics)?;
    let bonuses = lua.create_table()?;
    for b in tables.bonuses_of_achievement.get(&id).into_iter().flatten().filter_map(|b| tables.bonuses.get(b)) {
        let bt = lua.create_table()?;
        bt.set("strIcon", b.icon.as_str())?;
        bt.set("strName", b.name.as_str())?;
        bt.set("strTooltip", b.tooltip.as_str())?;
        bonuses.raw_push(bt)?;
    }
    t.set("arBonuses", bonuses)?;
    Ok(Some(t))
}

impl Achievement {
    /// The achievement a Lua value holds.
    fn held(v: &Value) -> Option<Achievement> {
        v.as_userdata().and_then(|u| u.borrow::<Achievement>().ok()).map(|a| *a)
    }

    fn row(&self, lua: &Lua) -> Option<AchievementRow> {
        units(lua).and_then(|u| u.achievements.borrow().rows.get(&self.0).copied())
    }

    fn text(&self, lua: &Lua, slot: usize) -> String {
        let Some(u) = units(lua) else { return String::new() };
        let text = u.achievements.borrow().text(self.0, slot);
        if !text.contains('$') {
            return text;
        }
        crate::spell_tokens::format(lua, &text, &u.player_arg().into_iter().collect::<Vec<_>>())
    }

    /// `FUN_140643ea0`: the progress entry, if the map has one.
    fn completion(&self, lua: &Lua) -> Option<u64> {
        units(lua).and_then(|u| u.achievements.borrow().progress.get(&self.0).map(|r| r.value_c))
    }

    /// An achievement object for `id`, nil when no row has it.
    pub(crate) fn of(lua: &Lua, id: u32) -> Option<Achievement> {
        units(lua).filter(|u| u.achievements.borrow().rows.contains_key(&id)).map(|_| Achievement(id))
    }
}

/// The text of `AlertAchievement`: the title, formatted with the player's sex, is the argument `achievement`. It is made
/// when the event reaches the scripts, as a title may name an item (`$(item=81281)`).
pub(crate) fn granted_text(lua: &Lua, id: u32) -> String {
    let Some(u) = units(lua) else { return String::new() };
    let title = Achievement(id).text(lua, 0);
    let arg = Arg { keys: vec!["achievement".into()], ..Arg::text(&title) };
    crate::spell_tokens::format(lua, &u.dialog_text(TEXT_GRANTED), &[arg])
}

impl UserData for Achievement {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        // FUN_1406934a0.
        m.add_method("GetId", |lua, a, ()| Ok(a.row(lua).map_or(0, |_| a.0)));
        // FUN_140693520 / FUN_140693740 / FUN_140693920: the title, description and progress texts, with the player as
        // their unit argument. PROVISIONAL: the title is known to have it, the others are taken to; their
        // `$m(item=...)` and `$m(schematic=...)` are written out.
        m.add_method("GetName", |lua, a, ()| Ok(a.text(lua, 0)));
        m.add_method("GetDescription", |lua, a, ()| Ok(a.text(lua, 1)));
        m.add_method("GetProgressText", |lua, a, ()| Ok(a.text(lua, 2)));
        // FUN_140693d00.
        m.add_method("GetCategoryId", |lua, a, ()| Ok(a.row(lua).map_or(0, |r| r.category)));
        // FUN_140694370: an entry with a completion time.
        m.add_method("IsComplete", |lua, a, ()| Ok(a.completion(lua).is_some_and(|t| t != 0)));
        // FUN_140694530.
        m.add_method("GetPoints", |lua, a, ()| Ok(a.row(lua).map_or(0, |r| r.points().0)));
        // FUN_1406945e0 / FUN_140694670.
        m.add_method("GetParentTier", |lua, a, ()| {
            Ok(a.row(lua).and_then(|r| (r.parent_tier != 0).then(|| Achievement::of(lua, r.parent_tier)).flatten()))
        });
        m.add_method("GetChildTier", |lua, a, ()| {
            let child = units(lua).and_then(|u| u.achievements.borrow().child_tier.get(&a.0).copied());
            Ok(child.and_then(|c| Achievement::of(lua, c)))
        });
        // 0x140693ff0.
        m.add_method("GetTradeskillLayout", |lua, a, ()| {
            let Some(u) = units(lua) else { return Ok(None) };
            let layouts = &u.achievements.borrow().tradeskill_layouts;
            let Some(l) = layouts.get(&a.0) else { return Ok(None) };
            let out = lua.create_table()?;
            out.set("x", l.x)?;
            out.set("y", l.y)?;
            let parents = lua.create_table()?;
            for p in l.parents.iter().filter(|&&p| p != 0).filter_map(|p| layouts.get(p)) {
                let pt = lua.create_table()?;
                pt.set("x", p.x)?;
                pt.set("y", p.y)?;
                parents.raw_push(pt)?;
            }
            out.set("arParents", parents)?;
            Ok(Some(out))
        });
        // FUN_140694780: `flags` bit 2.
        m.add_method("IsGuildAchievement", |lua, a, ()| Ok(a.row(lua).map(|r| r.flags & 4 != 0)));
        // FUN_140694940: an entry whose type keeps a checklist.
        m.add_method("IsChecklist", |lua, a, ()| {
            Ok(a.completion(lua).is_some() && a.row(lua).is_some_and(|r| matches!(progress_kind(r.type_id), 1 | 3 | 5)))
        });
        // FUN_1406958a0 / FUN_140695940: type 0x4B shows a currency, its `objectId` the system.
        m.add_method("IsCurrencyShown", |lua, a, ()| Ok(a.row(lua).map(|r| r.type_id == 0x4b)));
        m.add_method("GetCurrencySystem", |lua, a, ()| Ok(a.row(lua).filter(|r| r.type_id == 0x4b).map(|r| r.object_id)));
        // FUN_140693b00: the category's text ("" without its row).
        m.add_function("GetCategory", |lua, this: Value| {
            Ok(named(lua, &this, |a, r| a.categories.get(&r.category).map(|c| &c.name)))
        });
        // FUN_140693c00: a full name no category of build 16042 has, so "" (59 achievements checked against the real client
        // on 2026-12-29).
        m.add_function("GetCategoryFullName", |_, _: Value| Ok(""));
        // FUN_140693d70 / FUN_140693ef0.
        m.add_function("GetGroup", |lua, this: Value| Ok(named(lua, &this, |a, r| a.details.groups.get(&r.group))));
        m.add_function("GetSubGroup", |lua, this: Value| {
            Ok(named(lua, &this, |a, r| a.details.sub_groups.get(&r.sub_group)))
        });
        // FUN_140693e70 / FUN_140694700.
        m.add_function("GetSubGroupId", |lua, this: Value| Ok(row_of(lua, &this).map_or(0, |(_, r)| r.sub_group)));
        m.add_function("GetWorldZoneId", |lua, this: Value| Ok(row_of(lua, &this).map_or(0, |(_, r)| r.zone)));
        // FUN_140694400 -> FUN_14048bf80: "" without a progress entry or a completion time, else the UTC date.
        // PROVISIONAL: its format (module docs).
        m.add_function("GetDateCompleted", |lua, this: Value| {
            let time = Achievement::held(&this).and_then(|a| a.completion(lua));
            let date = time.filter(|&t| t != 0).and_then(crate::wall_clock::civil_from_filetime);
            Ok(date.map_or_else(String::new, |t| {
                let (hour, half) = (if t.hour % 12 == 0 { 12 } else { t.hour % 12 }, if t.hour < 12 { "AM" } else { "PM" });
                format!("{}/{}/{} {hour}:{:02}:{:02} {half}", t.month, t.day, t.year, t.minute, t.second)
            }))
        });
        // FUN_140694800 / FUN_1406948a0: 0 without a progress entry.
        m.add_function("GetNumCompleted", |lua, this: Value| Ok(count(lua, &this, Units::achievement_completed)));
        m.add_function("GetNumNeeded", |lua, this: Value| Ok(count(lua, &this, Units::achievement_needed)));
        m.add_function("GetChecklistItems", |lua, this: Value| checklist_items(lua, &this));
        // FUN_140694ee0: `{ strTitle }`, a `Game.CharacterTitle`, empty for one that gives no title.
        m.add_function("GetRewards", |lua, this: Value| {
            let Some((_, row)) = row_of(lua, &this) else { return Ok(None) };
            let t = lua.create_table()?;
            if row.character_title != 0 {
                t.set("strTitle", crate::character_title::CharacterTitle(row.character_title))?;
            }
            Ok(Some(t))
        });
        m.add_function("GetTradeskillRewards", |lua, this: Value| tradeskill_rewards(lua, &this));
        // FUN_140695720.
        m.add_function("GetTradeskillSchematicsRequired", |lua, this: Value| {
            let Some((id, _)) = row_of(lua, &this) else { return Ok(None) };
            let ids = units(lua).map(|u| u.achievement_schematics(id)).unwrap_or_default();
            lua.create_sequence_from(ids).map(Some)
        });
        // FUN_140693090: false unless both are achievements with the same id.
        m.add_meta_function(MetaMethod::Eq, |_, (a, b): (Value, Value)| {
            let id = |v: &Value| match v {
                Value::UserData(u) => u.borrow::<Achievement>().ok().map(|a| a.0),
                _ => None,
            };
            Ok(matches!((id(&a), id(&b)), (Some(a), Some(b)) if a == b))
        });
    }
}
