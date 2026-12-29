//! The Explorer's own missions: the power maps (type 0x12, "surveillance" and "tracking"), the scavenger hunts (0xd),
//! what the path action does, and the `Game.PathMission` methods for them (`spec/rules/paths.md` §3).
//!
//! **Power maps.** A mission of type 0x12 has a component (`PEMP`, vtable `+0x80(0x504d4550)`) with the unit to follow
//! (`+0x18`), how much is collected (`+0x1c`), whether it waits (`+0x20`) and whether the player is where it starts
//! (`+0x24`): [`PowerMap`]. The server moves it, for an active mission of the player's (`FUN_1404804a0`, vtable `+0x28`),
//! each message firing its event:
//! - 0x00F6 / 0x00F7 (`FUN_1405725f0`, `FUN_140572670`): in or out of the start; `PlayerPathExplorerPowerMapEntered` /
//!   `PlayerPathExplorerPowerMapExited(mission)`;
//! - 0x00F5 (`FUN_140572360`): the unit, and no longer at the start; `PlayerPathExplorerPowerMapStarted(mission, unit)`;
//! - 0x00F4 (`FUN_140572430`): one more collected; `PlayerPathMissionAdvanced(mission)`;
//! - 0x00FA (`FUN_1405724b0`): it waits; `PlayerPathExplorerPowerMapWaiting(mission, victoryPauseMS)`;
//! - 0x00F8 (`FUN_140572550`): no unit, nothing collected, no wait; `PlayerPathExplorerPowerMapFailed(mission)`.
//!
//! **Scavenger hunts.** The path manager keeps where the clues are: units (`mgr + 0x80`, 0x06B9 adds, 0x06B6 takes one
//! out, 0x06B7 all of a clue) and places (`mgr + 0xa0`, 0x06B8, gone with 0x06B7). [`Units::clue_ratio`] tells how
//! near the player is.
//!
//! **The path action** (`FUN_14056fbe0`, and the Settler's `FUN_1405700f0`): the first of these that can be done: a
//! node the player is near enough to is placed (0x00F3), a power map whose start they are in begins (0x00F9), and else the
//! ground is searched for the best of the open clues to dig for (0x0099, with GameFormula 1012's spell).
//!
//! **PROVISIONAL**:
//! - a place effect (`visualEffectIdInactive`, `FUN_14056b870`) is not shown;
//! - a power map whose unit is not here has ratio 0;
//! - `victoryPauseMS` 0 stands for a formula that was not read; every shipped row has one;
//! - the state of a power map goes when 0x06B5 rebuilds its episode, whose missions are new objects then;
//! - of several nodes or power maps that could be acted on, the lowest mission's is; and of a clue's units only those with a
//!   known place count;
//! - someone who rides is asked off before the search, and the search goes out at once.

use std::collections::{BTreeSet, HashMap};

use mlua::{Lua, UserDataMethods, Value};
use openstar_wire::{
    CastTableSpell, PathNodeActivate, PowerMapCollected, PowerMapEntered, PowerMapExited, PowerMapFailed,
    PowerMapStartRequest, PowerMapStarted, PowerMapWaiting, ScavengerClueLocation, ScavengerClueRemove,
    ScavengerClueUnitRemove, ScavengerClueUnits,
};

use crate::hint_arrow::PlaceOf;
use crate::path_episode::{is_node_mission, mission_state, node_ratio, LuaPathMission, MissionRecord};
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};

const EXPLORER: u32 = 3;
/// `pathMissionTypeEnum` of a scavenger hunt, a power map and a Settler's scout.
const HUNT_MISSION: u32 = 0xd;
const POWER_MAP_MISSION: u32 = 0x12;
const SCOUT_MISSION: u32 = 0x1b;
/// `explorerScavengerClueTypeEnum`: one on units, by how near they are, and one dug for. The rest are at a place.
const CLUE_ON_UNITS: u32 = 1;
const CLUE_DIG: u32 = 2;
/// GameFormula 1012: the spells of a search, far from the clue, nearer and near, with the client's own for no row.
const DIG_FORMULA: u32 = 0x3f4;
const DIG_SPELLS: [u32; 3] = [0x6c40, 0x6c41, 0x6c42];

/// A `PathExplorerScavengerHunt.tbl` row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScavengerHuntRow {
    /// `creature2IdStart` (`+0x04`).
    pub start_creature: u32,
    /// `pathExplorerScavengerClueId00..06` (`+0x08`), those with a row, in order.
    pub clues: Vec<u32>,
    /// `localizedTextIdStart` (`+0x24`) as text.
    pub start_text: String,
    /// `spell4IdRelic` (`+0x28`).
    pub relic_spell: u32,
    /// `assetPathSprite` (`+0x30`).
    pub sprite: String,
}

/// A `PathExplorerScavengerClue.tbl` row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScavengerClueRow {
    /// `localizedTextIdClue` (`+0x04`) as text.
    pub text: String,
    /// `explorerScavengerClueTypeEnum` (`+0x08`).
    pub kind: u32,
    /// `activeRadius` (`+0x14`): how far from its units a clue is felt.
    pub radius: f32,
    /// `worldLocation2IdMiniMap` (`+0x18`).
    pub location: u32,
}

/// A `PathExplorerPowerMap.tbl` row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PowerMapRow {
    /// `distanceThreshold` (`+0x04`), in metres.
    pub distance: u32,
    /// `collectQuantity` (`+0x08`), 0 for one that only follows.
    pub needed: u32,
    /// `victoryPauseMS` (`+0x0c`).
    pub pause_ms: u32,
    /// `localizedTextIdInfo` (`+0x18`) as text.
    pub info: String,
}

/// A `PathExplorerDoor.tbl` row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExplorerDoorRow {
    /// `worldZoneIdInsideMicro` (`+0x04`).
    pub inside_zone: u32,
    /// `worldLocation2IdSurfaceRevealed` of the `PathExplorerDoorEntrance.tbl` rows naming it, in table order.
    pub entrances: Vec<u32>,
}

/// A power map mission's component (module docs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PowerMap {
    /// `+0x18`: the unit to follow, 0 while it does not run.
    pub target: u32,
    /// `+0x1c`.
    pub collected: u32,
    /// `+0x20`.
    pub waiting: bool,
    /// `+0x24`: the player is where it starts.
    pub at_start: bool,
}

/// What the server has said of the Explorer's missions.
#[derive(Debug, Clone, Default)]
pub struct ExplorerState {
    /// The power maps by mission; one not here has not begun.
    pub(crate) power_maps: HashMap<u32, PowerMap>,
    /// `mgr + 0x80`: the `(clue, unit)` pairs.
    clue_units: BTreeSet<(u32, u32)>,
    /// `mgr + 0xa0`: the clues' `WorldLocation2` ids.
    clue_locations: HashMap<u32, u32>,
}

impl Units {
    /// The power map of mission `mission`.
    pub(crate) fn power_map(&self, mission: u32) -> PowerMap {
        self.explorer.borrow().power_maps.get(&mission).copied().unwrap_or_default()
    }

    /// Changes the power map of the player's active mission of `PathExplorerPowerMap` row `id`; the mission.
    fn with_power_map(&self, id: u16, change: impl FnOnce(&mut PowerMap)) -> Option<u32> {
        let mission = self.mission_of_object(POWER_MAP_MISSION, id.into()).filter(|&m| self.mission_active(m))?;
        change(self.explorer.borrow_mut().power_maps.entry(mission).or_default());
        Some(mission)
    }

    pub(crate) fn power_map_entered(&self, m: &PowerMapEntered) {
        if let Some(mission) = self.with_power_map(m.power_map_id, |p| p.at_start = true) {
            self.fire("PlayerPathExplorerPowerMapEntered", vec![EventArg::PathMission(mission)]);
        }
    }

    pub(crate) fn power_map_exited(&self, m: &PowerMapExited) {
        if let Some(mission) = self.with_power_map(m.power_map_id, |p| p.at_start = false) {
            self.fire("PlayerPathExplorerPowerMapExited", vec![EventArg::PathMission(mission)]);
        }
    }

    pub(crate) fn power_map_started(&self, m: &PowerMapStarted) {
        let started = |p: &mut PowerMap| (p.at_start, p.target) = (false, m.unit_id);
        if let Some(mission) = self.with_power_map(m.power_map_id, started) {
            let args = vec![EventArg::PathMission(mission), self.unit_arg(m.unit_id)];
            self.fire("PlayerPathExplorerPowerMapStarted", args);
        }
    }

    pub(crate) fn power_map_collected(&self, m: &PowerMapCollected) {
        if let Some(mission) = self.with_power_map(m.power_map_id, |p| p.collected += 1) {
            self.fire("PlayerPathMissionAdvanced", vec![EventArg::PathMission(mission)]);
        }
    }

    pub(crate) fn power_map_waiting(&self, m: &PowerMapWaiting) {
        if let Some(mission) = self.with_power_map(m.power_map_id, |p| p.waiting = true) {
            let pause = self.path_data.power_maps.get(&m.power_map_id.into()).map_or(0, |r| r.pause_ms);
            let args = vec![EventArg::PathMission(mission), EventArg::Int(pause.into())];
            self.fire("PlayerPathExplorerPowerMapWaiting", args);
        }
    }

    pub(crate) fn power_map_failed(&self, m: &PowerMapFailed) {
        let failed = |p: &mut PowerMap| *p = PowerMap { at_start: p.at_start, ..Default::default() };
        if let Some(mission) = self.with_power_map(m.power_map_id, failed) {
            self.fire("PlayerPathExplorerPowerMapFailed", vec![EventArg::PathMission(mission)]);
        }
    }

    /// `FUN_14056b7b0`: how far the player is from the unit, of the farthest they may be, from 0 to 1.
    fn power_map_ratio(&self, map: PowerMap, row: &PowerMapRow) -> f32 {
        let Some(at) = self.unit_position(map.target).filter(|_| row.distance != 0) else { return 0.0 };
        (metres(self.player_position.get(), at) / row.distance as f32).clamp(0.0, 1.0)
    }

    /// Whether the clue messages apply: a path manager, a local player and a row for the clue (`FUN_140722000`).
    fn clue_known(&self, clue: u16) -> bool {
        self.paths().is_some() && self.player().is_some() && self.path_data.scavenger_clues.contains_key(&clue.into())
    }

    /// 0x06B9 (`FUN_140571ed0`): the clue is on these units too.
    pub(crate) fn clue_units_added(&self, m: &ScavengerClueUnits) {
        if self.clue_known(m.clue_id) {
            let pairs = m.unit_ids.iter().map(|&u| (m.clue_id.into(), u));
            self.explorer.borrow_mut().clue_units.extend(pairs);
        }
    }

    /// 0x06B6 (`FUN_140572030`): the clue is no longer on that unit.
    pub(crate) fn clue_unit_removed(&self, m: &ScavengerClueUnitRemove) {
        self.explorer.borrow_mut().clue_units.remove(&(m.clue_id.into(), m.unit_id));
    }

    /// 0x06B7 (`FUN_140572120`): nor on any, nor anywhere.
    pub(crate) fn clue_removed(&self, m: &ScavengerClueRemove) {
        let clue = u32::from(m.clue_id);
        let mut state = self.explorer.borrow_mut();
        state.clue_units.retain(|&(c, _)| c != clue);
        state.clue_locations.remove(&clue);
    }

    /// 0x06B8 (`0x1403ecdf3`): the clue is at that place.
    pub(crate) fn clue_location(&self, m: &ScavengerClueLocation) {
        if self.clue_known(m.clue_id) {
            self.explorer.borrow_mut().clue_locations.insert(m.clue_id.into(), m.world_location_id);
        }
    }

    /// `FUN_140571c60`: how near the player is to the clue: 1 at it, 0 at the edge of where it is felt, less
    /// beyond; 0 for one that is nowhere. One on units is where they are on average.
    pub(crate) fn clue_ratio(&self, clue: u32) -> f32 {
        let (Some(row), Some(_)) = (self.path_data.scavenger_clues.get(&clue), self.player()) else { return 0.0 };
        let state = self.explorer.borrow();
        let found = if row.kind == CLUE_ON_UNITS {
            let on = state.clue_units.range((clue, 0)..=(clue, u32::MAX));
            let places: Vec<_> = on.filter_map(|&(_, u)| self.unit_position(u)).collect();
            let sum = |i: usize| places.iter().map(|p| p[i]).sum::<f32>() / places.len() as f32;
            (!places.is_empty()).then(|| (std::array::from_fn(sum), row.radius))
        } else {
            let place = state.clue_locations.get(&clue).and_then(|l| self.path_data.world_locations.get(l));
            place.map(|l| (l.position, l.radius))
        };
        found.filter(|&(_, radius)| radius > 0.0).map_or(0.0, |(at, r)| 1.0 - metres(self.player_position.get(), at) / r)
    }

    /// Where the clue of an open hunt is on the map, 0 once it is found.
    pub(crate) fn clue_place(&self, mission: u32, index: u32, world: u32) -> u32 {
        let Some(row) = self.path_data.mission(mission).filter(|r| r.mission_type == HUNT_MISSION) else { return 0 };
        let found = self.mission_record(mission).is_none_or(|r| r.complete || r.progress >> (index & 31) & 1 != 0);
        let hunt = self.path_data.scavenger_hunts.get(&row.object_id).filter(|_| !found);
        let clue = hunt.and_then(|h| self.path_data.scavenger_clues.get(h.clues.get(index as usize)?));
        clue.map(|c| c.location).filter(|&l| self.location_in_world(world, l)).unwrap_or(0)
    }

    /// The missions of the current episode that are active, with their type, object and record, in ID order.
    fn active_missions(&self) -> Vec<(u32, u32, u32, MissionRecord)> {
        let active: Vec<u32> = self.path_episodes.borrow().active.iter().copied().collect();
        let of = |m: u32| {
            let (row, record) = (self.path_data.mission(m)?, self.mission_record(m)?);
            Some((m, row.mission_type, row.object_id, record))
        };
        active.into_iter().filter_map(of).collect()
    }

    /// 0x00F3 for the first active node mission (a scout, or one of the Explorer's) whose next node the player is near
    /// enough to place (`FUN_140720b10`).
    pub(crate) fn place_node(&self, scout: bool) -> bool {
        let nodes = |&(_, kind, ..): &(u32, u32, u32, MissionRecord)| is_node_mission(kind) && (kind == SCOUT_MISSION) == scout;
        let near = self.active_missions().into_iter().filter(nodes).find_map(|(mission, ..)| {
            let (index, node) = self.next_explorer_node(mission)?;
            let place = self.path_data.world_locations.get(&node.world_location);
            node_ratio(place, self.player_position.get()).0.then_some((mission, index))
        });
        let Some((mission, index)) = near else { return false };
        let request = PathNodeActivate { mission_id: mission as u16, node_index: index as u32 };
        self.push_request(ClientRequest::PathNodeActivate(request));
        true
    }

    /// The Explorer's path action (`FUN_14056fbe0`).
    pub(crate) fn explorer_action(&self) {
        if self.place_node(false) {
            return;
        }
        let missions = self.active_missions();
        let ready = missions.iter().find(|&&(m, kind, ..)| kind == POWER_MAP_MISSION && self.power_map(m).at_start);
        if let Some(&(_, _, id, _)) = ready {
            let request = PowerMapStartRequest { power_map_id: id as u16 };
            self.push_request(ClientRequest::PowerMapStart(request));
            return;
        }
        let hunts = missions.iter().filter(|&&(m, kind, ..)| kind == HUNT_MISSION && self.mission_state(m) == Some(3));
        let open = hunts.flat_map(|&(_, _, id, record)| {
            let clues = self.path_data.scavenger_hunts.get(&id).map_or(&[][..], |h| &h.clues);
            clues.iter().enumerate().filter(move |&(i, _)| record.progress >> i & 1 == 0).map(|(_, &clue)| clue)
        });
        let digs = open.filter(|c| self.path_data.scavenger_clues.get(c).is_some_and(|r| r.kind == CLUE_DIG));
        let best = digs.map(|c| (c, self.clue_ratio(c))).reduce(|a, b| if b.1 > a.1 { b } else { a });
        if let Some((clue, ratio)) = best {
            self.search_ground(clue, ratio);
        }
    }

    /// `FUN_14039bf20`: searches the ground for the clue, the longer the nearer it is.
    fn search_ground(&self, clue: u32, ratio: f32) {
        let band = if ratio <= 0.0 { 0 } else if ratio <= 0.5 { 1 } else { 2 };
        if self.player_ridden(&[crate::vehicle::KIND_MOUNT, crate::vehicle::KIND_VEHICLE]).is_some() {
            self.disembark();
        }
        let client_cast_id = self.next_client_cast();
        self.begin_own_cast(client_cast_id, self.formulas().int(DIG_FORMULA, band, DIG_SPELLS[band]), 0);
        let request = CastTableSpell { client_cast_id, proximity: band as u8, clue_id: clue as u16 };
        self.push_request(ClientRequest::CastTableSpell(request));
    }
}

fn metres(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum::<f32>().sqrt()
}

/// A hunt mission `this` names in `state` or beyond, with its row and record.
fn hunt(u: &Units, id: u32, s: u32, state: u32) -> Option<(&ScavengerHuntRow, MissionRecord)> {
    let row = u.path_data.mission(id).filter(|r| r.mission_type == HUNT_MISSION && s >= state)?;
    Some((u.path_data.scavenger_hunts.get(&row.object_id)?, u.mission_record(id)?))
}

/// `read` of the started hunt's clue `index` (from 0) with whether it is found; `None` for no such hunt or clue.
fn of_clue<R>(
    lua: &Lua,
    this: &Value,
    index: Value,
    read: impl FnOnce(&Units, u32, &ScavengerClueRow, bool) -> R,
) -> mlua::Result<Option<R>> {
    let Some((u, id, s)) = mission_state(lua, this) else { return Ok(None) };
    let Some((hunt, record)) = hunt(&u, id, s, 3) else { return Ok(None) };
    let index = lua.unpack::<i32>(index)? as u32;
    let Some(&clue) = hunt.clues.get(index as usize) else { return Ok(None) };
    let Some(row) = u.path_data.scavenger_clues.get(&clue) else { return Ok(None) };
    Ok(Some(read(&u, clue, row, record.progress >> index & 1 != 0)))
}

/// The power map of an active mission `this` that shows, for an Explorer (`DAT_140c65970 + 0x08`).
fn power_map(lua: &Lua, this: &Value) -> Option<(std::rc::Rc<Units>, u32, u32)> {
    let (u, id, s) = mission_state(lua, this)?;
    let row = u.path_data.mission(id).filter(|r| r.mission_type == POWER_MAP_MISSION && s >= 2)?;
    let object = row.object_id;
    (u.paths().is_some_and(|p| p.active == EXPLORER) && u.mission_active(id)).then_some((u, id, object))
}

pub(crate) fn add_mission_methods<M: UserDataMethods<LuaPathMission>>(m: &mut M) {
    // FUN_14067ed30: how many nodes the mission's area has (`+0x18`), 0 for a mission without one or that does not show.
    m.add_function("GetExplorerNodeCount", |lua, this: Value| {
        let Some((u, id, s)) = mission_state(lua, &this) else { return Ok(0) };
        let row = u.path_data.mission(id).filter(|_| s >= 2);
        Ok(row.and_then(|r| u.explorer_area(r)).map_or(0, <[_]>::len))
    });
    // FUN_14067edd0, FUN_14067ee70, FUN_14067ef90: the hunt's `creature2IdStart`, 0 for no hunt that shows; its start
    // text and its sprite, "".
    m.add_function("GetExplorerHuntStartCreature", |lua, this: Value| {
        let Some((u, id, s)) = mission_state(lua, &this) else { return Ok(0) };
        Ok(hunt(&u, id, s, 2).map_or(0, |(h, _)| h.start_creature))
    });
    for (name, text) in [
        ("GetExplorerHuntStartText", (|h| &h.start_text) as fn(&ScavengerHuntRow) -> &String),
        ("GetExplorerHuntSprite", |h| &h.sprite),
    ] {
        m.add_function(name, move |lua, this: Value| {
            let Some((u, id, s)) = mission_state(lua, &this) else { return Ok(String::new()) };
            Ok(hunt(&u, id, s, 2).map_or_else(String::new, |(h, _)| text(h).clone()))
        });
    }
    // FUN_14067f0e0, FUN_14067f1e0, FUN_14067f2f0, FUN_14067f4b0, each with the clue's index from 0, for a hunt that has
    // started (state 3 or more): whether it is found (false), how near it is while it is not (0), its text ("") and its
    // type ("").
    m.add_function("GetExplorerClueStatus", |lua, (this, i): (Value, Value)| {
        Ok(of_clue(lua, &this, i, |_, _, _, found| found)?.unwrap_or(false))
    });
    m.add_function("GetExplorerClueRatio", |lua, (this, i): (Value, Value)| {
        let ratio = of_clue(lua, &this, i, |u, clue, _, found| if found { 0.0 } else { u.clue_ratio(clue) })?;
        Ok(f64::from(ratio.unwrap_or(0.0)))
    });
    m.add_function("GetExplorerClueString", |lua, (this, i): (Value, Value)| {
        Ok(of_clue(lua, &this, i, |_, _, row, _| row.text.clone())?.unwrap_or_default())
    });
    m.add_function("GetExplorerClueType", |lua, (this, i): (Value, Value)| {
        match of_clue(lua, &this, i, |_, _, row, _| row.kind)? {
            Some(kind) => Ok(Value::Integer(kind.into())),
            None => Ok(Value::String(lua.create_string("")?)),
        }
    });
    // FUN_14067fd70: the way to the clue of a hunt in state 3 (`FUN_14077d240`); whether there is one.
    m.add_function("ShowExplorerClueHintArrow", |lua, (this, i): (Value, i32)| {
        let Some((u, id, 3)) = mission_state(lua, &this) else { return Ok(false) };
        let hunt = u.path_data.mission(id).is_some_and(|r| r.mission_type == HUNT_MISSION);
        Ok(hunt && u.show_place_arrow(PlaceOf::Clue(id, i as u32)))
    });
    // FUN_14067f670: `localizedTextIdInfo` of an active power map, nil for anything else.
    m.add_function("GetExplorerPowerMapReadyText", |lua, this: Value| {
        let Some((u, _, object)) = power_map(lua, &this) else { return Ok(None) };
        Ok(u.path_data.power_maps.get(&object).map(|r| r.info.clone()))
    });
    // FUN_14067f780: `{ bIsWaiting, nCompleted, nNeeded, nWaitDuration, strInfo, fRatio }` of one that runs, nil for
    // anything else. The names are the literals beside `bIsWaiting` at `0x140b308d0..0x140b30ad0`. PROVISIONAL: that
    // `nWaitDuration` is the row's `victoryPauseMS`, as no stock addon reads it.
    m.add_function("GetExplorerPowerMapInfo", |lua, this: Value| {
        let Some((u, id, object)) = power_map(lua, &this) else { return Ok(None) };
        let map = u.power_map(id);
        let Some(row) = u.path_data.power_maps.get(&object).filter(|_| map.target != 0) else { return Ok(None) };
        let t = lua.create_table()?;
        t.set("bIsWaiting", map.waiting)?;
        t.set("nCompleted", map.collected)?;
        t.set("nNeeded", row.needed)?;
        t.set("nWaitDuration", row.pause_ms)?;
        t.set("strInfo", row.info.as_str())?;
        t.set("fRatio", f64::from(u.power_map_ratio(map, row)))?;
        Ok(Some(t))
    });
    // FUN_14067fbf0, FUN_14067fcb0: whether it runs (`+0x18`), and whether the player is where it starts (`+0x24`).
    m.add_function("IsExplorerPowerMapActive", |lua, this: Value| {
        Ok(power_map(lua, &this).is_some_and(|(u, id, _)| u.power_map(id).target != 0))
    });
    m.add_function("IsExplorerPowerMapReady", |lua, this: Value| {
        Ok(power_map(lua, &this).is_some_and(|(u, id, _)| u.power_map(id).at_start))
    });
}

/// `PlayerPathLib.ExplorerApplyRelicSpell(splRelic)` (`FUN_1406ef7e0`): casts the ability of the relic's base for a living
/// Explorer, for a spell the explorer manager lists (`DAT_140c65978 + 0xd0`). **PROVISIONAL**: the list is taken to be the
/// hunts' `spell4IdRelic`.
pub(crate) fn apply_relic_spell(lua: &Lua, spell: Value) -> mlua::Result<()> {
    let Some(u) = units(lua).filter(|u| u.paths().is_some_and(|p| p.active == EXPLORER)) else { return Ok(()) };
    let alive = u.player().and_then(|p| u.get(p)).is_some_and(|p| !p.dead);
    let Value::UserData(ud) = &spell else { return Ok(()) };
    let Ok(spell) = ud.borrow::<crate::buff::LuaSpell>().map(|s| s.0) else { return Ok(()) };
    if alive && spell != 0 && u.path_data.scavenger_hunts.values().any(|h| h.relic_spell == spell) {
        let ability = u.spells.get(spell).and_then(|s| u.ability_by_base(s.base_id));
        if let Some((index, id)) = ability {
            u.cast_ability(index, id, crate::action_bar::ActionBarSettings::read(&crate::host::host(lua).cvars));
        }
    }
    Ok(())
}
