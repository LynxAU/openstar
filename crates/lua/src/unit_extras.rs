//! The table rows and the state behind the `Unit`, `Game.ItemData`, `Game.Spell` and `Game.Quest` methods of
//! [`crate::unit_methods`], [`crate::item_methods`], [`crate::spell_methods`] and [`crate::quest_methods`], and the
//! events of [`crate::stun_breakout`], [`crate::combat_reward`], [`crate::inspect`] and [`crate::unit_effects`].

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::combat_reward::CombatRewardRow;
use crate::item::ItemInstance;
use crate::stun_breakout::Breakout;
use crate::unit::Units;
use crate::unit_effects::{GibRow, WornEffect, WornState};

/// The `LocalizedText` ids the methods and events here show.
pub const UNIT_TEXTS: [u32; 4] = [
    crate::unit_methods::LEVEL_TEXT,
    crate::combat_reward::EVADED_TEXT,
    crate::collectibles::MOUNT_ADDED_TEXT,
    crate::collectibles::SERVER_TEXT,
];

/// What the `Unit` methods read of a `Creature2` row beyond [`openstar_rules::CreatureStats`]; the offsets are those of
/// the client's creature record (`unit + 0x18`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CreatureRow {
    /// `flags` (`+0x90`), which a unit starts its `+0x24` from.
    pub flags: u32,
    /// `bindPointId` (`+0x6c`).
    pub bind_point: u32,
    /// `tradeSkillIdStation` (`+0x44`): -1 for a station of every tradeskill.
    pub station: i32,
    /// `Creature2Difficulty.clusterContributionValueDifficulty` (`+0x0c`) of its difficulty.
    pub cluster_contribution: f32,
    /// `InstancePortal.instancePortalTypeEnum` (`+0x14`) of its `instancePortalId` (`+0x14c`), `None` without one.
    pub portal_type: Option<u32>,
}

/// What the `Game.Spell` methods read of a `Spell4` row beyond [`openstar_rules::SpellCast`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpellRow {
    /// `Spell4TargetAngle.targetAngle` of `Spell4Base.spell4TargetAngleId` (descriptor `+0x78`).
    pub target_angle: f32,
    /// `Spell4Base.worldZoneIdZoneRequired` (descriptor `+0x164`).
    pub world_zone: u32,
    /// `Spell4.targetBeginInnateRequirement`, `...Value` and `...Eval` (the innate record's `+0x18..+0x20`).
    pub target_innate: (u32, u32, u32),
    /// `Spell4Reagent.reagentCount`, `reagentType` and `reagentTypeObjectId` of `spell4ReagentId00..02`.
    pub reagents: [(u32, u32, u32); 3],
    /// `Spell4Base.spell4BaseIdPrerequisiteSpell` (descriptor `+0x11c`).
    pub prerequisite_base: u32,
    /// `Spell4Prerequisites.flags` of `Spell4Base.spell4PrerequisiteId` (descriptor `+0x118`).
    pub prerequisite_flags: u32,
    /// For a spell with effects of type 26 (`Proxy`): how many, and the first effect's `dataBits00`.
    pub proxies: (u32, u32),
}

/// What the `Game.Quest` methods read of a `Quest2` row beyond [`crate::quest_log::QuestRow`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QuestExtraRow {
    /// `groupId` (`+0xac`) and its `QuestGroup.localizedTextId` as text, `None` for a quest in none.
    pub group: Option<String>,
    /// `worldZoneId` (`+0x38`).
    pub zone: u32,
    /// `pushed_itemId0..05` (`+0x48`) with `pushed_itemCount0..05` (`+0x60`).
    pub items: [(u32, u32); 6],
}

/// The tables.
#[derive(Debug, Clone, Default)]
pub struct UnitExtraTables {
    /// By `Creature2` id; a creature whose row would be the default is left out.
    pub creatures: HashMap<u32, CreatureRow>,
    /// By `Spell4` id, as the creatures.
    pub spells: HashMap<u32, SpellRow>,
    /// `SpellLevel.costMultiplier`, truncated, by `classId` and `spell4Id`: the first row of each.
    pub spell_prices: HashMap<(u32, u32), i32>,
    /// By `Quest2` id.
    pub quests: HashMap<u32, QuestExtraRow>,
    /// `CombatReward.tbl` in table order.
    pub combat_rewards: Vec<CombatRewardRow>,
    /// `FinishingMoveDeathVisual.tbl` in table order.
    pub gibs: Vec<GibRow>,
    /// The `Creature2DisplayInfo.creatureMaterialEnum` of each creature's figure, by `Creature2` id.
    pub creature_materials: HashMap<u32, u32>,
    /// The `Spell4Effects` rows that rename a unit or overload its shield, by ID.
    pub worn_effects: HashMap<u32, WornEffect>,
    /// `Race.enumName` by `ID`.
    pub race_enum_names: BTreeMap<u32, String>,
}

/// Places of attachment points, by unit and point; `None` where the unit's model has none.
type AskedPoints = HashMap<(u32, u16), Option<[f32; 3]>>;

/// The tables and what the methods and messages keep.
#[derive(Debug, Default)]
pub(crate) struct UnitExtras {
    pub tables: UnitExtraTables,
    /// The stun breakout (`world + 0x6388..0x63c8`, [`crate::stun_breakout`]).
    pub breakout: RefCell<Breakout>,
    /// The inventory slots `Unit:LockInventorySlot` locked (`world + 0x73d0`), by inventory id, with their count.
    pub locked_slots: RefCell<BTreeMap<u32, u32>>,
    /// The items of the units inspected last, by guid, and which are whose ([`crate::inspect`]).
    pub inspected_items: RefCell<HashMap<u64, ItemInstance>>,
    pub inspected_units: RefCell<HashMap<u32, Vec<u64>>>,
    /// The items the chat's lines linked, by guid, as they came last, and the character that made each ([`crate::chat`]).
    pub linked_items: RefCell<HashMap<u64, (ItemInstance, u64)>>,
    /// The `Spell4Base` ids `Spell:SetNewFlag` marked (`ability item + 0x48`).
    pub new_abilities: RefCell<HashSet<u32>>,
    /// The quest selected in the log (quest manager `+0x90`).
    pub selected_quest: Cell<u32>,
    /// What the worn effects did to the units ([`crate::unit_effects`]).
    pub worn: RefCell<WornState>,
    /// The way each unit but the player faces (`unit + 0x12c0`), as the host last said.
    pub yaws: RefCell<HashMap<u32, f32>>,
    /// The attachment points `Unit:GetAttachmentPosition` was asked for, by unit and point, each where the host last found
    /// it.
    pub points: RefCell<AskedPoints>,
}

impl Units {
    /// The same store with these tables.
    pub fn with_unit_extras(mut self, tables: UnitExtraTables) -> Units {
        self.extras.tables = tables;
        self
    }

    /// Sets the way the units but the player face: radians from north (-z), growing to the west.
    pub fn set_unit_yaws(&self, units: impl Iterator<Item = (u32, f32)>) {
        let mut all = self.extras.yaws.borrow_mut();
        all.clear();
        all.extend(units);
    }

    /// The way `unit` faces, 0 while the host has not said.
    pub(crate) fn unit_yaw(&self, unit: u32) -> f32 {
        if self.player() == Some(unit) {
            return self.player_yaw.get();
        }
        self.extras.yaws.borrow().get(&unit).copied().unwrap_or(0.0)
    }

    /// Has `find` say where each attachment point that was asked for is, `None` for a model without it.
    pub fn place_points(&self, find: impl Fn(u32, u16) -> Option<[f32; 3]>) {
        let mut points = self.extras.points.borrow_mut();
        points.retain(|&(unit, _), _| self.get(unit).is_some());
        for (&(unit, point), at) in points.iter_mut() {
            *at = find(unit, point);
        }
    }

    /// Where attachment point `point` of `unit` is, `None` without one. The host is asked for it from the first call on.
    pub(crate) fn unit_point(&self, unit: u32, point: u16) -> Option<[f32; 3]> {
        *self.extras.points.borrow_mut().entry((unit, point)).or_default()
    }

    /// The `Creature2` row of unit `id`'s creature; `None` for a unit without one.
    pub(crate) fn creature_row(&self, id: u32) -> Option<CreatureRow> {
        let creature = self.get(id)?.creature_id;
        (creature != 0).then(|| self.extras.tables.creatures.get(&creature).copied().unwrap_or_default())
    }

    /// Forgets what is kept of the world's units (a world change).
    pub(crate) fn clear_unit_extras(&self) {
        self.reset_breakout();
        self.extras.locked_slots.borrow_mut().clear();
        self.extras.inspected_items.borrow_mut().clear();
        self.extras.inspected_units.borrow_mut().clear();
        *self.extras.worn.borrow_mut() = WornState::default();
        self.extras.yaws.borrow_mut().clear();
        self.extras.points.borrow_mut().clear();
        self.clear_unit_hint_arrows();
    }
}
