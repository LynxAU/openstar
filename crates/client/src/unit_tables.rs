//! The table rows behind the `Unit`, `Game.Spell` and `Game.Quest` methods and the combat events that
//! `openstar_lua::unit_extras` keeps, read once with the rest of the unit store ([`crate::units::load`]).

use std::collections::HashMap;

use openstar_lua::combat_reward::CombatRewardRow;
use openstar_lua::unit_effects::{GibRow, WornEffect};
use openstar_lua::unit_extras::{CreatureRow, QuestExtraRow, SpellRow, UnitExtraTables};
use openstar_tables::format::Tbl;
use openstar_vfs::FileSystem;

use crate::units::{columns, table};

const COMBAT_REWARD: &str = "ClientData://DB/CombatReward.tbl";
const CREATURE2: &str = "ClientData://DB/Creature2.tbl";
const CREATURE2_DIFFICULTY: &str = "ClientData://DB/Creature2Difficulty.tbl";
const CREATURE2_DISPLAY_GROUP_ENTRY: &str = "ClientData://DB/Creature2DisplayGroupEntry.tbl";
const CREATURE2_DISPLAY_INFO: &str = "ClientData://DB/Creature2DisplayInfo.tbl";
const FINISHING_MOVE_DEATH_VISUAL: &str = "ClientData://DB/FinishingMoveDeathVisual.tbl";
const INSTANCE_PORTAL: &str = "ClientData://DB/InstancePortal.tbl";
const QUEST2: &str = "ClientData://DB/Quest2.tbl";
const QUEST_GROUP: &str = "ClientData://DB/QuestGroup.tbl";
const RACE: &str = "ClientData://DB/Race.tbl";
const SPELL_LEVEL: &str = "ClientData://DB/SpellLevel.tbl";
const SPELL4: &str = "ClientData://DB/Spell4.tbl";
const SPELL4_BASE: &str = "ClientData://DB/Spell4Base.tbl";
const SPELL4_EFFECTS: &str = "ClientData://DB/Spell4Effects.tbl";
const SPELL4_PREREQUISITES: &str = "ClientData://DB/Spell4Prerequisites.tbl";
const SPELL4_REAGENT: &str = "ClientData://DB/Spell4Reagent.tbl";
const SPELL4_TARGET_ANGLE: &str = "ClientData://DB/Spell4TargetAngle.tbl";

/// `Spell4Effects.effectType`s.
const EFFECT_PROXY: u32 = 26;
const EFFECT_SHIELD_OVERLOAD: u32 = 64;
const EFFECT_CHANGE_NAME: u32 = 82;
const EFFECT_MIMIC_NAME: u32 = 99;

/// The big tables the caller has open.
pub(crate) struct Open<'a> {
    pub creature2: Option<&'a Tbl>,
    pub spell4: Option<&'a Tbl>,
    pub spell4_base: Option<&'a Tbl>,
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
        creatures: open.creature2.map(|t| creatures(fs, t)).unwrap_or_default(),
        spells: open.spell4.zip(open.spell4_base).map(|(s, b)| spells(fs, s, b, open.spell4_effects)).unwrap_or_default(),
        spell_prices: spell_prices(fs),
        quests: quests(fs, text),
        combat_rewards: combat_rewards(fs, text),
        gibs: gibs(fs),
        creature_materials: open.creature2.map(|t| creature_materials(fs, t)).unwrap_or_default(),
        worn_effects: open.spell4_effects.map(|t| worn_effects(t, text)).unwrap_or_default(),
        race_enum_names: by_id(fs, RACE, "enumName", Tbl::str).into_iter().collect(),
    }
}

fn creatures(fs: &FileSystem, t: &Tbl) -> HashMap<u32, CreatureRow> {
    let names =
        ["ID", "flags", "bindPointId", "tradeSkillIdStation", "creature2DifficultyId", "instancePortalId"];
    let Some([id, flags, bind_point, station, difficulty, portal]) = columns(t, CREATURE2, names) else {
        return HashMap::new();
    };
    let contributions = by_id(fs, CREATURE2_DIFFICULTY, "clusterContributionValueDifficulty", Tbl::f32);
    let portals = by_id(fs, INSTANCE_PORTAL, "instancePortalTypeEnum", Tbl::u32);
    let row = |r| CreatureRow {
        flags: t.u32(r, flags),
        bind_point: t.u32(r, bind_point),
        station: t.u32(r, station) as i32,
        cluster_contribution: contributions.get(&t.u32(r, difficulty)).copied().unwrap_or(0.0),
        portal_type: portals.get(&t.u32(r, portal)).copied(),
    };
    (0..t.row_count).map(|r| (t.u32(r, id), row(r))).filter(|(_, c)| *c != CreatureRow::default()).collect()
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

fn spells(fs: &FileSystem, t: &Tbl, base: &Tbl, effects: Option<&Tbl>) -> HashMap<u32, SpellRow> {
    let base_names =
        ["ID", "spell4TargetAngleId", "worldZoneIdZoneRequired", "spell4BaseIdPrerequisiteSpell", "spell4PrerequisiteId"];
    let names = [
        "ID",
        "spell4BaseIdBaseSpell",
        "targetBeginInnateRequirement",
        "targetBeginInnateRequirementValue",
        "targetBeginInnateRequirementEval",
        "spell4ReagentId00",
        "spell4ReagentId01",
        "spell4ReagentId02",
    ];
    let (Some(b), Some(c)) = (columns(base, SPELL4_BASE, base_names), columns(t, SPELL4, names)) else {
        return HashMap::new();
    };
    let angles = by_id(fs, SPELL4_TARGET_ANGLE, "targetAngle", Tbl::f32);
    let flags = by_id(fs, SPELL4_PREREQUISITES, "flags", Tbl::u32);
    let reagents = reagent_rows(fs);
    let bases: HashMap<u32, SpellRow> = (0..base.row_count)
        .map(|r| {
            let row = SpellRow {
                target_angle: angles.get(&base.u32(r, b[1])).copied().unwrap_or(0.0),
                world_zone: base.u32(r, b[2]),
                prerequisite_base: base.u32(r, b[3]),
                prerequisite_flags: flags.get(&base.u32(r, b[4])).copied().unwrap_or(0),
                ..SpellRow::default()
            };
            (base.u32(r, b[0]), row)
        })
        .collect();
    let proxies = effects.map(proxies).unwrap_or_default();
    let mut out = HashMap::new();
    for r in 0..t.row_count {
        let id = t.u32(r, c[0]);
        let row = SpellRow {
            target_innate: (t.u32(r, c[2]), t.u32(r, c[3]), t.u32(r, c[4])),
            reagents: [c[5], c[6], c[7]].map(|c| reagents.get(&t.u32(r, c)).copied().unwrap_or_default()),
            proxies: proxies.get(&id).copied().unwrap_or_default(),
            ..bases.get(&t.u32(r, c[1])).cloned().unwrap_or_default()
        };
        if row != SpellRow::default() {
            out.insert(id, row);
        }
    }
    out
}

/// `reagentCount`, `reagentType` and `reagentTypeObjectId` by `ID`.
fn reagent_rows(fs: &FileSystem) -> HashMap<u32, (u32, u32, u32)> {
    let Some(t) = table(fs, SPELL4_REAGENT) else { return HashMap::new() };
    let names = ["ID", "reagentCount", "reagentType", "reagentTypeObjectId"];
    let Some([id, count, kind, object]) = columns(&t, SPELL4_REAGENT, names) else { return HashMap::new() };
    (0..t.row_count).map(|r| (t.u32(r, id), (t.u32(r, count), t.u32(r, kind), t.u32(r, object)))).collect()
}

/// By spell, how many effects of type 26 it has and its first effect's `dataBits00` (`FUN_1405eda10`). The first is the
/// one of the least `orderIndex`.
fn proxies(t: &Tbl) -> HashMap<u32, (u32, u32)> {
    let names = ["spellId", "effectType", "dataBits00", "orderIndex"];
    let Some([spell, kind, data, order]) = columns(t, SPELL4_EFFECTS, names) else { return HashMap::new() };
    let mut out: HashMap<u32, (u32, u32)> = HashMap::new();
    for r in (0..t.row_count).filter(|&r| t.u32(r, kind) == EFFECT_PROXY) {
        out.entry(t.u32(r, spell)).or_default().0 += 1;
    }
    let mut first: HashMap<u32, u32> = HashMap::new();
    for r in 0..t.row_count {
        let Some(entry) = out.get_mut(&t.u32(r, spell)) else { continue };
        let at = first.entry(t.u32(r, spell)).or_insert(u32::MAX);
        if t.u32(r, order) < *at {
            (*at, entry.1) = (t.u32(r, order), t.u32(r, data));
        }
    }
    out
}

fn spell_prices(fs: &FileSystem) -> HashMap<(u32, u32), i32> {
    let Some(t) = table(fs, SPELL_LEVEL) else { return HashMap::new() };
    let Some([class, spell, cost]) = columns(&t, SPELL_LEVEL, ["classId", "spell4Id", "costMultiplier"]) else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    for r in 0..t.row_count {
        out.entry((t.u32(r, class), t.u32(r, spell))).or_insert(t.f32(r, cost) as i32);
    }
    out
}

fn quests(fs: &FileSystem, text: &dyn Fn(u32) -> String) -> HashMap<u32, QuestExtraRow> {
    let Some(t) = table(fs, QUEST2) else { return HashMap::new() };
    let Some([id, group, zone]) = columns(&t, QUEST2, ["ID", "groupId", "worldZoneId"]) else { return HashMap::new() };
    // The first of each is named with one digit less.
    let six = |name: &str| {
        let names: [String; 6] =
            std::array::from_fn(|i| if i == 0 { format!("{name}0") } else { format!("{name}{i:02}") });
        columns(&t, QUEST2, names.each_ref().map(String::as_str))
    };
    let (Some(items), Some(counts)) = (six("pushed_itemId"), six("pushed_itemCount")) else { return HashMap::new() };
    let groups = by_id(fs, QUEST_GROUP, "localizedTextId", |t, r, c| text(t.u32(r, c)));
    let row = |r| QuestExtraRow {
        group: Some(t.u32(r, group)).filter(|&g| g != 0).map(|g| groups.get(&g).cloned().unwrap_or_default()),
        zone: t.u32(r, zone),
        items: std::array::from_fn(|i| (t.u32(r, items[i]), t.u32(r, counts[i]))),
    };
    (0..t.row_count).map(|r| (t.u32(r, id), row(r))).collect()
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
