//! The `Game.Quest` methods no other module has: what the quest window of an older UI asked, which no stock addon calls
//! any more but `GetTradeskillSchematicsRequired`'s namesake on an achievement.
//!
//! An objective is given by its slot, from 0; `GetQuestItemData` counts from 1.

use mlua::{Lua, UserDataMethods, Value};

use crate::quest::{objective_text, LuaQuest};
use crate::quest_log::{number_arg, QuestObjectiveRow, QuestRow};
use crate::unit::{units, Units};
use crate::unit_extras::QuestExtraRow;

/// `Quest2.flags` the getters name.
const FLAG_MORE_INFO_ANY_ORDER: u32 = 0x2_0000;
const FLAG_ADVANCES_IN_RAID: u32 = 0x4_0000;
const FLAG_ONLY_IN_PVP: u32 = 0x10_0000;
/// `subMissionPathType` below which a quest is a path's.
const PATHS: u32 = 4;
/// `QuestObjective.type`: collect an item, and make what a schematic gives.
const OBJECTIVE_COLLECT: u32 = 4;
const OBJECTIVE_CRAFT: u32 = 33;

/// Runs `f` on a quest's row.
fn row<R>(lua: &Lua, quest: u32, none: R, f: impl FnOnce(&QuestRow) -> R) -> R {
    units(lua).and_then(|u| u.quest_data.quests.get(&quest).map(f)).unwrap_or(none)
}

fn extra<R>(lua: &Lua, quest: u32, f: impl FnOnce(&QuestExtraRow) -> R) -> R {
    match units(lua) {
        Some(u) => f(u.extras.tables.quests.get(&quest).unwrap_or(&QuestExtraRow::default())),
        None => f(&QuestExtraRow::default()),
    }
}

/// An objective's slot in the arguments, when the quest has it.
fn slot(lua: &Lua, quest: u32, index: &Value) -> Option<(u32, QuestObjectiveRow)> {
    let index = if index.is_nil() { return None } else { number_arg(index) };
    units(lua)?.quest_objective(quest, index).map(|(_, o)| (index, o))
}

impl Units {
    /// How far the objective in slot `idx` is, as shown: (needed, completed), a percentage where it is one
    /// (`FUN_1406687a0`, `FUN_140665900`).
    fn quest_objective_shown(&self, quest: u32, idx: u32) -> (u32, u32) {
        let Some((_, o)) = self.quest_objective(quest, idx) else { return (0, 0) };
        let (needed, done) = self.quest_objective_count(quest, idx).unwrap_or((o.needed(), 0));
        if o.as_percentage() { (100, self.quest_objective_percent(quest, idx)) } else { (needed, done) }
    }

    /// `FUN_1405e6da0`: the schematics a quest has made: those its objectives of type 33 name, and those of the items its
    /// objectives of type 4 collect that are one-use recipes.
    fn quest_schematics(&self, quest: u32) -> Vec<u32> {
        let slots = 0..self.quest_objective_slots(quest);
        let schematic = |(_, o): (u32, QuestObjectiveRow)| match o.kind {
            OBJECTIVE_CRAFT => Some(o.data),
            OBJECTIVE_COLLECT => self.tradeskill_tables().one_use.get(&o.data)?.first().copied(),
            _ => None,
        };
        slots.filter_map(|i| self.quest_objective(quest, i).and_then(schematic)).collect()
    }
}

pub(crate) fn add_methods<M: UserDataMethods<LuaQuest>>(m: &mut M) {
    // FUN_1406633a0: the `QuestGroup` text, "" for a quest in none.
    m.add_method("GetGroup", |lua, q, ()| Ok(extra(lua, q.0, |r| r.group.clone().unwrap_or_default())));
    // FUN_140669e30.
    m.add_method("GetZoneId", |lua, q, ()| Ok(extra(lua, q.0, |r| r.zone)));
    for (name, flag) in [
        ("IsMoreInfoNonSequential", FLAG_MORE_INFO_ANY_ORDER),
        ("IsAbleToAdvanceInRaid", FLAG_ADVANCES_IN_RAID),
        ("IsOnlyAdvanceInPvp", FLAG_ONLY_IN_PVP),
    ] {
        // FUN_140663c50, FUN_140664670 and FUN_140669ef0.
        m.add_method(name, move |lua, q, ()| Ok(row(lua, q.0, false, |r| r.flags & flag != 0)));
    }
    // FUN_140668200 / FUN_140668270: `subMissionPathType`.
    m.add_method("IsPathQuest", |lua, q, ()| Ok(row(lua, q.0, false, |r| r.gates.path < PATHS)));
    m.add_method("GetPathQuestType", |lua, q, ()| Ok(row(lua, q.0, i32::MAX, |r| r.gates.path as i32)));
    // FUN_140668570: the items it hands out, up to the first slot without an item or a count.
    m.add_method("GetQuestItemCount", |lua, q, ()| {
        Ok(extra(lua, q.0, |r| r.items.iter().take_while(|(item, count)| *item != 0 && *count != 0).count()))
    });
    // FUN_140668600: nil below 1. PROVISIONAL: the name of a second field, the count beside the item, is lost; it is
    // left out. The client reads past the six slots for a greater number; that gives item 0 here.
    m.add_method("GetQuestItemData", |lua, q, index: Value| {
        let Some(i) = (number_arg(&index) as i32).checked_sub(1).and_then(|i| usize::try_from(i).ok()) else {
            return Ok(None);
        };
        let item = extra(lua, q.0, |r| r.items.get(i).map_or(0, |e| e.0));
        let t = lua.create_table()?;
        t.set("idItem", item)?;
        Ok(Some(t))
    });
    // FUN_140665170 / FUN_1406681b0: the one quest the manager has selected (`+0x90`).
    m.add_method("IsSelectedInLog", |lua, q, ()| Ok(units(lua).is_some_and(|u| u.extras.selected_quest.get() == q.0)));
    m.add_method("SetSelectedInLog", |lua, q, ()| {
        if let Some(u) = units(lua) {
            u.extras.selected_quest.set(q.0);
        }
        Ok(())
    });
    // FUN_140664f30 -> FUN_14054f4f0: the client clock, in seconds, the tracker blinks for the quest until; not what is
    // left of it. 0 for a quest without an active entry or that never blinked.
    m.add_method("GetTrackBlinkTime", |lua, q, ()| {
        let until = units(lua).and_then(|u| u.quest_log.borrow().active.get(&q.0).map(|e| e.blink_until));
        Ok(f64::from(until.unwrap_or(0)) * 0.001)
    });
    // FUN_140664fb0 -> FUN_14054f560: for this many seconds from now.
    m.add_method("PulseTrackBlinkTime", |lua, q, seconds: Option<f64>| {
        if let Some(u) = units(lua) {
            u.blink_quest(q.0, (seconds.unwrap_or(0.0) as f32 * 1000.0) as i64 as u32);
        }
        Ok(())
    });
    // FUN_140663930 -> FUN_140550550: `localizedTextIdGiverTextUnknown` once the quest is active or complete, else "".
    m.add_method("GetIntroductionText", |lua, q, ()| Ok(crate::quest::introduction(lua, q.0)));
    m.add_method("GetTradeskillSchematicsRequired", |lua, q, ()| {
        Ok(units(lua).map(|u| u.quest_schematics(q.0)).unwrap_or_default())
    });
    add_objective_methods(m);
}

fn add_objective_methods<M: UserDataMethods<LuaQuest>>(m: &mut M) {
    // FUN_140665270.
    m.add_method("GetObjectiveCount", |lua, q, ()| Ok(units(lua).map_or(0, |u| u.quest_objective_slots(q.0))));
    // FUN_1406687a0 / FUN_140665900: 0 for a slot it does not have.
    m.add_method("GetObjectiveNeeded", |lua, q, index: Value| {
        Ok(slot(lua, q.0, &index).zip(units(lua)).map_or(0, |((i, _), u)| u.quest_objective_shown(q.0, i).0))
    });
    m.add_method("GetObjectiveCompleted", |lua, q, index: Value| {
        Ok(slot(lua, q.0, &index).zip(units(lua)).map_or(0, |((i, _), u)| u.quest_objective_shown(q.0, i).1))
    });
    // FUN_1406680f0: `maxTimeAllowedMS`, in ms.
    m.add_method("GetObjectiveMaxTime", |lua, q, index: Value| Ok(slot(lua, q.0, &index).map_or(0, |(_, o)| o.max_time)));
    // FUN_140668890: "" for a slot it does not have.
    m.add_method("GetObjectiveDescription", |lua, q, index: Value| {
        Ok(slot(lua, q.0, &index).map(|(i, _)| objective_text(lua, q.0, i, false)).unwrap_or_default())
    });
    // FUN_1406659f0: the slot after the last, and none, are the turn-in.
    m.add_method("ObjectiveIsReward", |lua, q, index: Value| {
        let slots = units(lua).map_or(0, |u| u.quest_objective_slots(q.0));
        let index = if index.is_nil() { -1 } else { number_arg(&index) as i32 };
        Ok(index < 0 || index as u32 == slots)
    });
    // FUN_140668b50: the turn-in's slot is one of them.
    m.add_method("ObjectiveIsVisible", |lua, q, index: Value| {
        let Some(u) = units(lua).filter(|_| !index.is_nil()) else { return Ok(false) };
        let index = number_arg(&index);
        Ok(u.quest_visible_objectives(q.0).iter().any(|o| o.index == index))
    });
}
