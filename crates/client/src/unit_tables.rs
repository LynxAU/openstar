//! The table rows behind the combat events that `openstar_lua::unit_extras` keeps, read once
//! with the rest of the unit store ([`crate::units::load`]).

use std::collections::HashMap;

use openstar_lua::combat_reward::CombatRewardRow;
use openstar_lua::unit_effects::{GibRow, WornEffect};
use openstar_lua::unit_extras::UnitExtraTables;
use openstar_tables::format::Tbl;
use openstar_vfs::FileSystem;

use crate::units::{columns, table};

const COMBAT_REWARD: &str = "ClientData://DB/CombatReward.tbl";
const CREATURE2: &str = "ClientData://DB/Creature2.tbl";
const CREATURE2_DISPLAY_GROUP_ENTRY: &str = "ClientData://DB/Creature2DisplayGroupEntry.tbl";
const CREATURE2_DISPLAY_INFO: &str = "ClientData://DB/Creature2DisplayInfo.tbl";
const FINISHING_MOVE_DEATH_VISUAL: &str = "ClientData://DB/FinishingMoveDeathVisual.tbl";
const SPELL4_EFFECTS: &str = "ClientData://DB/Spell4Effects.tbl";

/// `Spell4Effects.effectType`s.
const EFFECT_SHIELD_OVERLOAD: u32 = 64;
const EFFECT_CHANGE_NAME: u32 = 82;
const EFFECT_MIMIC_NAME: u32 = 99;

/// The big tables the caller has open.
pub(crate) struct Open<'a> {
    pub creature2: Option<&'a Tbl>,
    pub spell4_effects: Option<&'a Tbl>,
}

/// Column `value` of the table at `path` by `ID`, read by `get`.
fn by_id<T>(fs: &FileSystem, path: &str, value: &str, get: impl Fn(&Tbl, usize, usize) -> T) -> HashMap<u32, T> {
    let Some(t) = table(fs, path) else { return HashMap::new() };
    let Some([id, value]) = columns(&t, path, ["ID", value]) else { return HashMap::new() };
    (0..t.row_count).map(|r| (t.u32(r, id), get(&t, r, value))).collect()
}

/// The rows, with `text` the language file.
pub(crate) fn load(fs: &FileSystem, open: Open<'_>, text: &dyn Fn(u32) -> String) -> UnitExtraTables {
    UnitExtraTables {
        combat_rewards: combat_rewards(fs, text),
        gibs: gibs(fs),
        creature_materials: open.creature2.map(|t| creature_materials(fs, t)).unwrap_or_default(),
        worn_effects: open.spell4_effects.map(|t| worn_effects(t, text)).unwrap_or_default(),
    }
}

/// **PROVISIONAL**: what a creature is made of is taken from the first figure of its display group; 60 of the 12,391
/// groups mix materials.
fn creature_materials(fs: &FileSystem, t: &Tbl) -> HashMap<u32, u32> {
    let materials = by_id(fs, CREATURE2_DISPLAY_INFO, "creatureMaterialEnum", Tbl::u32);
    let Some(entries) = table(fs, CREATURE2_DISPLAY_GROUP_ENTRY) else { return HashMap::new() };
    let names = ["creature2DisplayGroupId", "creature2DisplayInfoId"];
    let Some([group, info]) = columns(&entries, CREATURE2_DISPLAY_GROUP_ENTRY, names) else { return HashMap::new() };
    let mut groups = HashMap::new();
    for r in 0..entries.row_count {
        let material = materials.get(&entries.u32(r, info)).copied().unwrap_or(0);
        groups.entry(entries.u32(r, group)).or_insert(material);
    }
    let Some([id, group]) = columns(t, CREATURE2, ["ID", "creature2DisplayGroupId"]) else { return HashMap::new() };
    let of = |r| groups.get(&t.u32(r, group)).copied().filter(|&m| m != 0).map(|m| (t.u32(r, id), m));
    (0..t.row_count).filter_map(of).collect()
}

fn combat_rewards(fs: &FileSystem, text: &dyn Fn(u32) -> String) -> Vec<CombatRewardRow> {
    let Some(t) = table(fs, COMBAT_REWARD) else { return Vec::new() };
    let names = ["ID", "combatRewardTypeEnum", "localizedTextIdCombatFloater", "localizedTextIdCombatLogMessage"];
    let Some([id, kind, floater, log]) = columns(&t, COMBAT_REWARD, names) else { return Vec::new() };
    let row = |r| CombatRewardRow {
        id: t.u32(r, id),
        kind: t.u32(r, kind),
        floater: text(t.u32(r, floater)),
        log: text(t.u32(r, log)),
    };
    (0..t.row_count).map(row).collect()
}

fn gibs(fs: &FileSystem) -> Vec<GibRow> {
    let Some(t) = table(fs, FINISHING_MOVE_DEATH_VISUAL) else { return Vec::new() };
    let names = ["damageTypeFlags", "creature2MinSize", "creature2MaxSize", "creatureMaterialEnum"];
    let Some([damage, min, max, material]) = columns(&t, FINISHING_MOVE_DEATH_VISUAL, names) else { return Vec::new() };
    let row = |r| GibRow {
        damage_types: t.u32(r, damage),
        size: (t.u32(r, min), t.u32(r, max)),
        material: t.u32(r, material),
    };
    (0..t.row_count).map(row).collect()
}

fn worn_effects(t: &Tbl, text: &dyn Fn(u32) -> String) -> HashMap<u32, WornEffect> {
    let Some([id, kind, data]) = columns(t, SPELL4_EFFECTS, ["ID", "effectType", "dataBits00"]) else {
        return HashMap::new();
    };
    let effect = |r| match t.u32(r, kind) {
        EFFECT_SHIELD_OVERLOAD => Some(WornEffect::ShieldOverload),
        EFFECT_CHANGE_NAME => Some(WornEffect::Name(text(t.u32(r, data)))),
        EFFECT_MIMIC_NAME => Some(WornEffect::MimicName),
        _ => None,
    };
    (0..t.row_count).filter_map(|r| Some((t.u32(r, id), effect(r)?))).collect()
}
