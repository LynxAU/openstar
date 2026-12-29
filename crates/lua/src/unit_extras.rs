//! The table rows and the state behind the events of [`crate::stun_breakout`], [`crate::combat_reward`] and
//! [`crate::unit_effects`].

use std::cell::RefCell;
use std::collections::HashMap;

use crate::combat_reward::CombatRewardRow;
use crate::stun_breakout::Breakout;
use crate::unit::Units;
use crate::unit_effects::{GibRow, WornEffect, WornState};

/// The `LocalizedText` ids the events here show.
pub const UNIT_TEXTS: [u32; 3] = [
    crate::combat_reward::EVADED_TEXT,
    crate::collectibles::MOUNT_ADDED_TEXT,
    crate::collectibles::SERVER_TEXT,
];

/// The tables.
#[derive(Debug, Clone, Default)]
pub struct UnitExtraTables {
    /// `CombatReward.tbl` in table order.
    pub combat_rewards: Vec<CombatRewardRow>,
    /// `FinishingMoveDeathVisual.tbl` in table order.
    pub gibs: Vec<GibRow>,
    /// The `Creature2DisplayInfo.creatureMaterialEnum` of each creature's figure, by `Creature2` id.
    pub creature_materials: HashMap<u32, u32>,
    /// The `Spell4Effects` rows that rename a unit or overload its shield, by ID.
    pub worn_effects: HashMap<u32, WornEffect>,
}

/// The tables and what the messages keep.
#[derive(Debug, Default)]
pub(crate) struct UnitExtras {
    pub tables: UnitExtraTables,
    /// The stun breakout (`world + 0x6388..0x63c8`, [`crate::stun_breakout`]).
    pub breakout: RefCell<Breakout>,
    /// What the worn effects did to the units ([`crate::unit_effects`]).
    pub worn: RefCell<WornState>,
}

impl Units {
    /// The same store with these tables.
    pub fn with_unit_extras(mut self, tables: UnitExtraTables) -> Units {
        self.extras.tables = tables;
        self
    }

    /// Forgets what is kept of the world's units (a world change).
    pub(crate) fn clear_unit_extras(&self) {
        self.reset_breakout();
        *self.extras.worn.borrow_mut() = WornState::default();
    }
}
