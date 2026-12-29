//! The Settler hubs and infrastructures (the settler hub manager, `DAT_140c65960`, built by `FUN_1404931c0`;
//! `spec/rules/paths.md` §2.1, §2.4) and the `PlayerPathLib` natives that read them: `GetSettlerHubValues`,
//! `GetCurrentSettlerHubMission`, `GetCurrentSettlerInfrastructure` and `GetInfrastructureStatusForMission`.
//!
//! **Static data** ([`crate::path_episode::PathData`]): a hub per `PathSettlerHub.tbl` row (`+0x30`, by ID,
//! `FUN_140432960`); the `PathSettlerInfrastructure.tbl` rows with `count` and `creature2IdDepot` nonzero (`+0xa8`,
//! `FUN_1403d2d60`), each also listed under its hubs `pathSettlerHubId00` / `01` in table order (`hub + 0x38`); and
//! the depots (`+0x88`), `PathSettlerImprovementGroup.tbl` `creature2IdDepot` to its hub. A hub's missions
//! (`hub + 0x70`, `FUN_140494f70`) are the `PathMission.tbl` rows whose `objectId` is the hub, of type 0x13 (Settler
//! Hub), then 0x1B, then 0x15.
//!
//! **State**: 0x08B7 SettlerHubValues writes a hub's three avenue totals (`hub + 0x60..+0x68`, `FUN_140611eb0`) and
//! fires `SettlerHubUpdated`; 0x0674 SettlerInfrastructureUpdate an infrastructure's state (`infra + 0x10`, 0
//! Inactive, 1 Building, 2 Built) and percent (`infra + 0x14`, f32 0..100) and fires `SettlerInfrastructureUpdated`
//! (no arguments: its format string is empty, `0x1403ed0cf`); 0x0675 fires `SettlerInfrastructureStarted`; 0x066D
//! SettlerDepotOpen opens a depot's window, `InvokeSettlerBuild(unit, improvements)` (`FUN_14042dfd0`), with a list of
//! `Game.SettlerImprovement`s.
//!
//! **Improvement groups** (`DAT_140c65960`'s, by ID, each in its hub's map at `hub + 0x18`): a `PathSettlerImprovementGroup.tbl`
//! row with up to four `PathSettlerImprovement.tbl` tiers. 0x066E SettlerHubStatus (`FUN_140618400`) and 0x0671
//! SettlerGroupStatus (`FUN_1406185a0`) set how long a group has left (`+0x68`, ms) and which tier stands (`+0x6c`, -1 for
//! none), and fire `SettlerBuildStatusUpdate(nHub, unitDepot)` when one of them is built at the depot whose window is open.
//! `BuildTier` asks for a tier with 0x0670, and 0x066C (`0x1403ed026`) answers: `SettlerBuildResult(eResult, strName)`.
//! 0x066F (`0x1403edb4b`) fires `SettlerHubReward(strText)`, 0x0672 (`FUN_14042dcb0`) `SettlerNotifyUse(strPlayer,
//! strImprovement)` and 0x0673 (`0x1403ed10a`) `SettlerInfrastructureComplete()`.
//!
//! A hub's missions of one type and a zone's hubs come in the tables' order, which is that of the IDs
//! (`0x1404911c0..0x14049124b`, `0x140493458..0x14049353b`). The hub's vtable `+8`, which `FUN_1405746c0` asks, always
//! answers 0 (`0x140001ba0`).
//!
//! **PROVISIONAL**:
//! - the hub's public-event branch (`flags & 1`, `FUN_1403d6400`) is left out: no shipped row sets the flag, and a
//!   hub with it never counts as live here;
//! - the zone a hub is looked up from (`world + 0x7150`) is taken to be the current zone (`world + 0x74ec`), as in
//!   [`crate::quest_direction`];
//! - a target unit's `Creature2` row is taken to exist when its creature id is nonzero;
//! - a mission prerequisite this crate cannot evaluate counts as met;
//! - the "world" the natives need is taken to be the local player;
//! - a depot named by two improvement groups keeps the first group's hub;
//! - an improvement group of 0x066D is left out when it has no row or its hub has none (the client tests the pointer
//!   at the group's `+0x20`, taken to be the hub); the depot's UI sound 0x62 is not played;
//! - 0x0674 stores the state where the client calls the infrastructure's vtable `+8` with it (on a change).

use mlua::{Lua, MetaMethod, MultiValue, UserData, UserDataMethods, Value};
use openstar_wire::{
    SettlerBuildResult, SettlerBuildTier, SettlerDepotOpen, SettlerGroupRecord, SettlerGroupStatus, SettlerHubReward,
    SettlerHubStatus, SettlerHubValues, SettlerImprovementUsed, SettlerInfrastructureUpdate,
};

use crate::path_episode::{LuaPathMission, PathMissionRow};
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};

/// A `PathSettlerHub.tbl` row (`hub + 0x08`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettlerHubRow {
    /// `maxAvenueEconomy` / `maxAvenueSecurity` / `maxAvenueQualityOfLife` (`+0x04..+0x0c`).
    pub max_avenue: [u32; 3],
    /// `localizedTextIdEconomy` / `localizedTextIdSecurity` / `localizedTextIdQualityOfLife` (`+0x10..+0x18`) as
    /// text.
    pub improvement: [String; 3],
    /// `worldZoneId` (`+0x1c`).
    pub world_zone: u32,
    /// `flags` (`+0x24`): bit 0 makes the hub live through its public event objectives.
    pub flags: u32,
    /// `item2IdResource00..02` (`+0x28..+0x30`).
    pub resources: [u32; 3],
    /// `worldLocation2IdMapResource00Loc00..Resource02Loc03` (`+0x40..+0x6c`): where each resource is on the map.
    pub resource_locations: [[u32; 4]; 3],
    /// `localizedTextIdRewardNotify` (`+0x70`) as text.
    pub reward_text: String,
}

/// A `PathSettlerInfrastructure.tbl` row (`infra + 0x08`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettlerInfrastructureRow {
    /// `ID` (`+0x00`).
    pub id: u32,
    /// `pathSettlerHubId00` / `pathSettlerHubId01` (`+0x04`, `+0x08`).
    pub hubs: [u32; 2],
    /// `localizedTextIdObjective` (`+0x0c`) as text.
    pub objective: String,
    /// `worldZoneId` (`+0x14`).
    pub world_zone: u32,
    /// `count` (`+0x18`).
    pub count: u32,
    /// `maxTime` (`+0x1c`, ms).
    pub max_time: u32,
    /// `creature2IdDepot` (`+0x20`).
    pub depot: u32,
}

/// A `PathSettlerImprovementGroup.tbl` row (`group + 0x18`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettlerImprovementGroupRow {
    /// `pathSettlerHubId` (`+0x04`).
    pub hub: u32,
    /// `localizedTextIdName` (`+0x10`) as text.
    pub name: String,
    /// `settlerAvenueTypeEnum` (`+0x14`).
    pub avenue: u32,
    /// `creature2IdDepot` (`+0x0c`), 0 for what no depot builds.
    pub depot: u32,
    /// `contributionValue` (`+0x18`) and `perTierBonusContributionValue` (`+0x1c`).
    pub contribution: u32,
    pub tier_bonus: u32,
    /// `durationPerBundleMs` (`+0x20`), [`FOREVER`] for one that stays.
    pub duration_ms: u32,
    /// `pathSettlerImprovementGroupIdOutpostRequired` (`+0x28`), 0 for none.
    pub outpost: u32,
    /// `pathSettlerImprovementIdTier00..03` (`+0x2c`), those with a row, in order.
    pub tiers: Vec<u32>,
    /// `worldLocation2IdDisplayPoint` (`+0x3c`).
    pub location: u32,
}

/// 0x066E's and 0x0671's tier when none stands.
const NO_TIER: u32 = u32::MAX;
/// 0x0672's chat line, "$(person) used your improvement $(improvement)", and its channel type.
const USED_TEXT: u32 = 0x4d443;
const USED_CHANNEL: u32 = 0x1f;

/// `durationPerBundleMs` of an improvement that stays.
pub const FOREVER: u32 = u32::MAX;

/// A `PathSettlerImprovement.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SettlerImprovementRow {
    /// `countResource00..02` (`+0x04`): what it takes to build, of the hub's resources.
    pub cost: [u32; 3],
    /// `countRecontributionResource00..02` (`+0x10`): and for a player who has done all of the hub's missions.
    pub recontribution: [u32; 3],
    /// `spell4IdDisplay` (`+0x1c`).
    pub spell: u32,
}

/// What the server has said of the hubs and infrastructures.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettlerState {
    /// Each hub's avenue totals (`hub + 0x60..+0x68`), 0 until 0x08B7.
    pub hub_values: std::collections::HashMap<u32, [u32; 3]>,
    /// Each infrastructure's state (`infra + 0x10`) and percent (`infra + 0x14`), (0, 0.0) until 0x0674.
    pub infrastructures: std::collections::HashMap<u32, (u32, f32)>,
    /// Each improvement group's standing tier (`group + 0x6c`), `None` for none, and time left (`+0x68`, ms).
    groups: std::collections::HashMap<u32, (Option<u32>, u32)>,
}

/// Texts 0x20928 / 0x20929 / 0x2092a (table `0x140b72540`): the avenues' names, Economy, Security and Quality of
/// Life.
pub const AVENUE_TEXTS: [u32; 3] = [0x20928, 0x20929, 0x2092a];

/// `PathSettlerHub.tbl` `flags` bit 0: the public-event hub.
const PUBLIC_EVENT_HUB: u32 = 1;
/// The Settler path (`DAT_140c65970 + 0x08`).
const SETTLER: u32 = 1;
/// `pathMissionTypeEnum` of a Settler infrastructure mission.
const INFRASTRUCTURE_MISSION: u32 = 0x15;
/// The hub mission types, in the order `FUN_140494f70` adds them.
const HUB_MISSION_TYPES: [u32; 3] = [0x13, 0x1b, 0x15];
/// `GameFormula.tbl` 514 (`0x202`): `datafloat0` scales an infrastructure's `maxTime` to `nTimePerContribution`
/// (0.1 in the shipped table; `DAT_140dc4bd0`, 0 without the row).
const TIME_PER_CONTRIBUTION_FORMULA: u32 = 0x202;
/// `0x140b79d3c`.
const PERCENT: f32 = 0.01;
/// A bound on the zone parent walk.
const MAX_ZONE_DEPTH: usize = 64;

impl crate::path_episode::PathData {
    /// `hub + 0x70` (`FUN_140494f70`): the missions the static path data files under the hub (the multimap at
    /// `+0x110`, `spec/rules/paths.md` §1.5), by type 0x13, 0x1b, 0x15, each type in table order (the missions are
    /// kept by ID, which is `PathMission.tbl`'s order), of those the static data has (`FUN_140491c60`).
    pub fn hub_missions(&self, hub: u32) -> Vec<u32> {
        let mut out = Vec::new();
        for ty in HUB_MISSION_TYPES {
            out.extend(
                self.missions
                    .iter()
                    .filter(|(&id, m)| m.mission_type == ty && self.mission_hub(m) == hub && self.mission(id).is_some())
                    .map(|(&id, _)| id),
            );
        }
        out
    }

    /// The key a mission has in that multimap: its `objectId`, but for a scout (0x1b) or infrastructure (0x15) mission
    /// the hub of its area or infrastructure (`0x1404911c0..0x14049124b`), 0 without one.
    fn mission_hub(&self, m: &PathMissionRow) -> u32 {
        match m.mission_type {
            0x15 | 0x1b => self.settler_mission_hubs.get(&(m.mission_type, m.object_id)).copied().unwrap_or(0),
            _ => m.object_id,
        }
    }
}

impl Units {
    /// `FUN_1406848f0`: whether every mission of the hub that the player sees is complete.
    fn hub_missions_done(&self, hub: u32) -> bool {
        self.path_data.hub_missions(hub).into_iter().all(|m| {
            let listed = self.path_data.mission(m).is_some_and(|row| self.mission_listed(row));
            !listed || self.mission_record(m).is_some_and(|r| r.complete)
        })
    }

    /// `FUN_140684a40`: what building `tier` takes of each resource: its own `countResource0N` and those of the tiers between
    /// the standing one and it, or with the hub's missions `done` the `countRecontributionResource0N`. Nothing when a tier the
    /// group does not have stands.
    fn tier_cost(&self, group: &SettlerImprovementGroupRow, standing: Option<u32>, tier: u32, done: bool) -> [u32; 3] {
        let mut cost = [0u32; 3];
        if standing.is_some_and(|s| s as usize >= group.tiers.len()) {
            return cost;
        }
        let first = standing.map_or(0, |s| s + 1).min(tier);
        for improvement in &group.tiers[first as usize..=tier as usize] {
            let of = self.path_data.settler_improvements.get(improvement).copied().unwrap_or_default();
            for (sum, count) in cost.iter_mut().zip(if done { of.recontribution } else { of.cost }) {
                *sum = sum.wrapping_add(count);
            }
        }
        cost
    }

    /// 0x08B7 (`FUN_140611eb0`): a known hub's three avenue totals, then `SettlerHubUpdated`.
    pub(crate) fn settler_hub_values_received(&self, m: &SettlerHubValues) {
        let hub = u32::from(m.hub_id);
        if !self.path_data.settler_hubs.contains_key(&hub) {
            return;
        }
        self.settler.borrow_mut().hub_values.insert(hub, m.avenue_values);
        self.fire("SettlerHubUpdated", Vec::new());
    }

    /// 0x0674 (`0x1403ed09d`): with a local player (`world + 0x78`) and a known infrastructure (`FUN_1403d2d60`),
    /// its state and percent, then `SettlerInfrastructureUpdated`.
    pub(crate) fn settler_infrastructure_update(&self, m: &SettlerInfrastructureUpdate) {
        if self.player().is_none() || self.settler_infrastructure(m.infrastructure_id).is_none() {
            return;
        }
        self.settler.borrow_mut().infrastructures.insert(m.infrastructure_id, (u32::from(m.state), m.percent));
        self.fire("SettlerInfrastructureUpdated", Vec::new());
    }

    /// 0x0675 (`0x1403ed0e0`): `SettlerInfrastructureStarted`; the message's word is not read.
    pub(crate) fn settler_infrastructure_started(&self) {
        self.fire("SettlerInfrastructureStarted", Vec::new());
    }

    /// 0x066D (`0x1403ece32`, `FUN_14042dfd0`): with the interaction `SettlerImprovement` open, a known depot and some
    /// groups, `InvokeSettlerBuild(unit, improvements)`.
    pub(crate) fn settler_depot_open(&self, m: &SettlerDepotOpen) {
        let open = self.interaction().1 == crate::activation::rows::SETTLER_IMPROVEMENT;
        if self.player().is_none() || !open || m.group_ids.is_empty() || self.get(m.depot_unit_id).is_none() {
            return;
        }
        let known = |id: &&u32| {
            let group = self.path_data.settler_groups.get(id);
            group.is_some_and(|g| self.path_data.settler_hubs.contains_key(&g.hub))
        };
        let list = m.group_ids.iter().filter(known).map(|&id| EventArg::SettlerImprovement(id)).collect();
        self.fire("InvokeSettlerBuild", vec![EventArg::Unit(m.depot_unit_id), EventArg::List(list)]);
    }

    /// The improvement group's standing tier, from 0, and its time left in ms.
    fn settler_group_state(&self, group: u32) -> (Option<u32>, u32) {
        self.settler.borrow().groups.get(&group).copied().unwrap_or_default()
    }

    /// The statuses of a hub's groups, and `SettlerBuildStatusUpdate(nHub, unitDepot)` when one is the open depot's.
    fn settler_groups_received<'a>(&self, hub: u16, groups: impl IntoIterator<Item = &'a SettlerGroupRecord>) {
        let hub = u32::from(hub);
        if !self.path_data.settler_hubs.contains_key(&hub) {
            return;
        }
        let (unit, kind) = self.interaction();
        let open = (kind == crate::activation::rows::SETTLER_IMPROVEMENT).then(|| self.get(unit)).flatten();
        let depot = open.map(|u| u.creature_id);
        let mut at_depot = false;
        for g in groups {
            let id = u32::from(g.group_id);
            let Some(row) = self.path_data.settler_groups.get(&id).filter(|r| r.hub == hub) else { continue };
            let tier = Some(g.current_tier).filter(|&t| t != NO_TIER);
            self.settler.borrow_mut().groups.insert(id, (tier, g.remaining_ms));
            at_depot |= depot == Some(row.depot);
        }
        if at_depot {
            self.fire("SettlerBuildStatusUpdate", vec![EventArg::Int(hub.into()), EventArg::Unit(unit)]);
        }
    }

    pub(crate) fn settler_hub_status(&self, m: &SettlerHubStatus) {
        self.settler_groups_received(m.hub_id, &m.groups);
    }

    pub(crate) fn settler_group_status(&self, m: &SettlerGroupStatus) {
        self.settler_groups_received(m.hub_id, [&m.group]);
    }

    /// 0x066C: with a local player and the interaction `SettlerImprovement` open.
    pub(crate) fn settler_build_result(&self, m: &SettlerBuildResult) {
        if self.player().is_none() || self.interaction().1 != crate::activation::rows::SETTLER_IMPROVEMENT {
            return;
        }
        let group = self.path_data.settler_groups.get(&m.group_id.into()).filter(|_| m.has_name != 0);
        let name = group.map_or_else(String::new, |g| g.name.clone());
        self.fire("SettlerBuildResult", vec![EventArg::Int(i64::from(m.result as i32)), EventArg::Str(name)]);
    }

    /// 0x066F, for a hub it knows.
    pub(crate) fn settler_hub_reward(&self, m: &SettlerHubReward) {
        if let Some(hub) = self.path_data.settler_hubs.get(&m.hub_id.into()) {
            self.fire("SettlerHubReward", vec![EventArg::Str(hub.reward_text.clone())]);
        }
    }

    /// 0x0672, for a group it knows: the event, and a chat line. PROVISIONAL: in that order.
    pub(crate) fn settler_improvement_used(&self, m: &SettlerImprovementUsed) {
        if let Some(group) = self.path_data.settler_groups.get(&m.group_id.into()) {
            let args = vec![EventArg::Str(m.player_name.to_string_lossy()), EventArg::Str(group.name.clone())];
            self.fire("SettlerNotifyUse", args);
            let names = [("person", m.player_name.to_string_lossy()), ("improvement", group.name.clone())];
            let line = crate::weasel::format_named(&self.chat_text(USED_TEXT), &names);
            self.system_line(USED_CHANNEL, 0, line.encode_utf16().collect(), String::new());
        }
    }

    /// A hub's avenue totals (`hub + 0x60..+0x68`).
    pub fn settler_hub_avenues(&self, hub: u32) -> [u32; 3] {
        self.settler.borrow().hub_values.get(&hub).copied().unwrap_or_default()
    }

    /// An infrastructure's state and percent (`infra + 0x10`, `+0x14`).
    pub fn settler_infrastructure_state(&self, id: u32) -> (u32, f32) {
        self.settler.borrow().infrastructures.get(&id).copied().unwrap_or_default()
    }

    /// `FUN_1403d2d60`: the infrastructure, if the manager keeps it.
    pub(crate) fn settler_infrastructure(&self, id: u32) -> Option<&SettlerInfrastructureRow> {
        self.path_data.settler_infrastructures.iter().find(|i| i.id == id)
    }

    /// `FUN_1403d7c30(mission, player, 0)` ([`Units::mission_open_to_player`]) for a mission the static data has.
    fn hub_mission_open(&self, mission: u32) -> bool {
        let Some(row) = self.path_data.mission(mission) else { return false };
        self.mission_open_to_player(row).unwrap_or(true)
    }

    /// `FUN_1405746c0(hub, player)` and, with `need_record`, `FUN_1403d6310`: whether the hub is live for the local
    /// player. The Settler path must be active, and one of the hub's missions open to the player (and, with
    /// `need_record`, held in the player's episodes, `FUN_14047c430` -> `FUN_1403d7bc0`).
    fn settler_hub_live(&self, hub: u32, need_record: bool) -> bool {
        let Some(row) = self.path_data.settler_hubs.get(&hub) else { return false };
        if row.flags & PUBLIC_EVENT_HUB != 0 || self.player().is_none() {
            return false;
        }
        if self.paths().is_none_or(|p| p.active != SETTLER) {
            return false;
        }
        self.path_data
            .hub_missions(hub)
            .into_iter()
            .any(|m| (!need_record || self.mission_record(m).is_some()) && self.hub_mission_open(m))
    }

    /// `FUN_1403d3950(_, creature, player)`: the hub whose depot is the creature, when it is live
    /// (`FUN_1403d6310`).
    pub(crate) fn settler_depot_hub(&self, creature: u32) -> Option<u32> {
        if creature == 0 {
            return None;
        }
        let hub = *self.path_data.settler_depots.get(&creature)?;
        self.settler_hub_live(hub, true).then_some(hub)
    }

    /// `FUN_1405744f0(zone, player)`: from the `WorldZone.tbl` row `zone` up its `parentZoneId` chain, the first
    /// live hub ([`Units::settler_hub_live`]) whose `worldZoneId` is the zone.
    fn settler_zone_hub(&self, zone: u32) -> Option<u32> {
        let mut z = zone;
        for _ in 0..MAX_ZONE_DEPTH {
            let row = self.world_zones.get(&z)?;
            let found = self
                .path_data
                .settler_hubs
                .iter()
                .find(|(&id, h)| h.world_zone == z && self.settler_hub_live(id, false))
                .map(|(&id, _)| id);
            if found.is_some() {
                return found;
            }
            z = row.parent;
        }
        None
    }

    /// The current zone's hub ([`Units::settler_zone_hub`] from `world + 0x7150`).
    fn current_zone_hub(&self) -> Option<u32> {
        self.settler_zone_hub(self.zone_state().current)
    }

    /// `FUN_1405721c0`: the current hub mission. The hub is that of the depot the controlled unit (`world + 0x6490`)
    /// targets (`+0x108`, its creature, [`Units::settler_depot_hub`]), else the current zone's. Its first mission in
    /// the current episode (`FUN_1403d83c0`, `mgr + 0x58`) with a record there that is open to the player.
    pub fn current_settler_hub_mission(&self) -> Option<u32> {
        self.player()?;
        let target = self.controlled_unit().and_then(|c| self.get(c)).map_or(0, |c| c.target);
        let by_depot = (target != 0)
            .then(|| self.get(target))
            .flatten()
            .and_then(|t| self.settler_depot_hub(t.creature_id));
        let hub = by_depot.or_else(|| self.current_zone_hub())?;
        let current = self.path_episodes.borrow().current?;
        self.path_data.hub_missions(hub).into_iter().find(|&m| {
            self.path_data.mission(m).is_some_and(|r| r.episode == current)
                && self.mission_record(m).is_some()
                && self.hub_mission_open(m)
        })
    }

    /// `FUN_140618780(hub)`: the hub's first infrastructure (table order) whose `worldZoneId` holds the current zone
    /// (`FUN_1403c92e0`: the zone or one of its parents).
    fn hub_infrastructure(&self, hub: u32) -> Option<&SettlerInfrastructureRow> {
        let zone = self.zone_state().current;
        self.path_data
            .settler_infrastructures
            .iter()
            .find(|i| i.hubs.contains(&hub) && self.is_zone_in_zone(zone, i.world_zone))
    }

    /// The player's mission of the infrastructure.
    fn infrastructure_mission(&self, infra: u32) -> Option<u32> {
        self.mission_of_object(INFRASTRUCTURE_MISSION, infra)
    }
}

/// A `Game.SettlerImprovement`: the `PathSettlerImprovementGroup.tbl` ID (the object holds the group,
/// `FUN_1404342e0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaSettlerImprovement(pub u32);

impl UserData for LuaSettlerImprovement {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        // FUN_140678810.
        m.add_meta_function(MetaMethod::Eq, |_, (a, b): (Value, Value)| {
            let id = |v: &Value| match v {
                Value::UserData(ud) => ud.borrow::<LuaSettlerImprovement>().ok().map(|i| i.0),
                _ => None,
            };
            Ok(id(&a).is_some() && id(&a) == id(&b))
        });
        // FUN_140681170: the row's name, "" when not ready.
        m.add_method("GetName", |lua, this, ()| {
            let row = ready(lua).and_then(|u| u.path_data().settler_groups.get(&this.0).cloned());
            Ok(row.map_or_else(String::new, |r| r.name))
        });
        // FUN_140681660: 0 when not ready.
        m.add_method("GetAvenueType", |lua, this, ()| {
            Ok(ready(lua).and_then(|u| u.path_data().settler_groups.get(&this.0).map(|r| r.avenue)).unwrap_or(0))
        });
        // FUN_140681240: `worldLocation2IdDisplayPoint` as a `Vector3` when it is in this world, else nil.
        m.add_method("GetPosition", |lua, this, ()| {
            let place = ready(lua).and_then(|u| Some((u.path_data.settler_groups.get(&this.0)?.location, u)));
            place.map_or(Ok(Value::Nil), |(location, u)| crate::path_episode::place_vector(lua, &u, location))
        });
        // FUN_140681390: `(nTier)` from 1: what the tier adds to the avenue, over the standing one; 0 for a lower one or
        // none such.
        m.add_method("GetContributionValue", |lua, this, tier: Value| {
            let tier = crate::costume::int_arg(lua, tier, 0, "GetContributionValue")?;
            let Some((row, standing, _)) = group(lua, this.0) else { return Ok(0) };
            let above = u32::try_from(tier - 1).ok().filter(|&t| (t as usize) < row.tiers.len());
            let above = above.and_then(|t| t.checked_sub(standing.unwrap_or(0)));
            Ok(above.map_or(0, |n| row.contribution.wrapping_add(row.tier_bonus.wrapping_mul(n)) as i32))
        });
        // FUN_1406814c0: ms as the server last said, 0 for one that stays. FUN_140681540, FUN_1406815d0: the standing
        // tier from 0, -1 for none.
        m.add_method("GetRemainingTime", |lua, this, ()| {
            Ok(group(lua, this.0).filter(|(row, ..)| row.duration_ms != FOREVER).map_or(0, |(_, _, left)| left as i32))
        });
        m.add_method("IsInfiniteDuration", |lua, this, ()| {
            Ok(group(lua, this.0).is_some_and(|(row, ..)| row.duration_ms == FOREVER))
        });
        m.add_method("GetCurrentTier", |lua, this, ()| {
            Ok(group(lua, this.0).map_or(0, |(_, standing, _)| standing.map_or(-1, i64::from)))
        });
        m.add_method("GetImprovements", |lua, this, ()| improvements(lua, this.0));
        // FUN_140682320: `(nTier)` from 1: 0x0670 for a tier the group has.
        m.add_method("BuildTier", |lua, this, tier: Value| {
            let tier = crate::costume::int_arg(lua, tier, 0, "BuildTier")?;
            let (Some(u), Some((row, ..))) = (ready(lua), group(lua, this.0)) else { return Ok(()) };
            if let Some(tier_index) = u32::try_from(tier - 1).ok().filter(|&t| (t as usize) < row.tiers.len()) {
                let request = SettlerBuildTier { group_id: this.0 as u16, tier_index };
                u.push_request(ClientRequest::SettlerBuildTier(request));
            }
            Ok(())
        });
    }
}

/// The improvement group's row, standing tier and time left.
fn group(lua: &Lua, id: u32) -> Option<(SettlerImprovementGroupRow, Option<u32>, u32)> {
    let u = units(lua)?;
    let (standing, left) = u.settler_group_state(id);
    Some((u.path_data.settler_groups.get(&id)?.clone(), standing, left))
}

/// `SettlerImprovement:GetImprovements()` (`FUN_140681700`): a table a tier, in order, empty without a local player or the
/// group's hub:
/// - `arItems`: `{ itemResource, nCount, bHasEnough }` for each of the hub's resources it takes any of ([`Units::tier_cost`]);
///   left out when it takes none. Only a hub of a public event (`flags & 1`, none shipped) has `arObjectives` in its place, not built;
/// - `splDisplay`, `idImprovement`, `bIsPublicEvent` (the hub's flag);
/// - `bIsActive`: it stands; `bObsolete`: a higher one does;
/// - `bCanPlace`: the outpost it needs stands, else `setRequiredOutpost` names it; there is enough of everything; and none
///   stands, or a lower one, or for an improvement with a duration this one.
fn improvements(lua: &Lua, id: u32) -> mlua::Result<mlua::Table> {
    let list = lua.create_table()?;
    let (Some(u), Some((row, standing, _))) = (ready(lua), group(lua, id)) else { return Ok(list) };
    let Some(hub) = u.path_data.settler_hubs.get(&row.hub) else { return Ok(list) };
    let items = crate::item::data(lua);
    let outpost = u.path_data.settler_groups.get(&row.outpost);
    let outpost = outpost.filter(|o| u.path_data.settler_hubs.contains_key(&o.hub));
    let done = u.hub_missions_done(row.hub);
    let outpost_missing = outpost.is_some() && u.settler_group_state(row.outpost).0.is_none();
    for (tier, improvement) in row.tiers.iter().enumerate() {
        let tier = tier as u32;
        let of = u.path_data.settler_improvements.get(improvement).copied().unwrap_or_default();
        let counts = u.tier_cost(&row, standing, tier, done);
        let needed = lua.create_table()?;
        let mut enough = true;
        for (&item, count) in hub.resources.iter().zip(counts) {
            if count == 0 || !items.items.contains_key(&item) {
                continue;
            }
            let has = u.item_count(2, item) >= count;
            enough &= has;
            let n = lua.create_table()?;
            n.set("itemResource", crate::item::LuaItem::Data(item))?;
            n.set("nCount", count)?;
            n.set("bHasEnough", has)?;
            needed.raw_push(n)?;
        }
        let t = lua.create_table()?;
        if !needed.is_empty() {
            t.set("arItems", needed)?;
        }
        if of.spell != 0 {
            t.set("splDisplay", crate::buff::LuaSpell(of.spell))?;
        }
        let above = standing.is_none_or(|s| if row.duration_ms == FOREVER { s < tier } else { s <= tier });
        t.set("idImprovement", *improvement)?;
        t.set("bIsActive", standing == Some(tier))?;
        t.set("bCanPlace", !outpost_missing && enough && above)?;
        t.set("bObsolete", standing.is_some_and(|s| s > tier))?;
        t.set("bIsPublicEvent", hub.flags & PUBLIC_EVENT_HUB != 0)?;
        if outpost_missing {
            t.set("setRequiredOutpost", LuaSettlerImprovement(row.outpost))?;
        }
        list.raw_push(t)?;
    }
    Ok(list)
}

/// The store, when it has a path manager and a local player (the natives' world).
fn ready(lua: &Lua) -> Option<std::rc::Rc<Units>> {
    units(lua).filter(|u| u.paths().is_some() && u.player().is_some())
}

/// `PlayerPathLib.GetSettlerHubValues([pmMission])` (`FUN_1406ef8d0`): the hub of the mission's `objectId`
/// (`FUN_140432960`, any mission type). The mission is the argument's record (`FUN_1403d7bc0`), else the current
/// hub mission ([`Units::current_settler_hub_mission`]); nil without one, or without the hub.
///
/// `{ arAvenues = { [1..3] = { strName, strImprovement, nValue, nMax } }, arResources = { { itemResource, nCount },
/// ... }, pmHubMission, pmInfrastructure }`: the avenue's static name ([`AVENUE_TEXTS`]), the row's text, the total
/// capped at the row's maximum (unsigned) and that maximum; each `item2IdResource0i` with an `Item2.tbl` row and its
/// count in containers of scan mask 2 (`FUN_1403ac840(world + 0xa0, 2, id)`, the supply satchel's included); the
/// mission (`FUN_140491c60`); and the hub's infrastructure mission (`FUN_140618780`, `FUN_1404804a0`) when there is
/// one.
pub(crate) fn settler_hub_values(lua: &Lua, args: MultiValue) -> mlua::Result<Value> {
    let Some(u) = ready(lua) else { return Ok(Value::Nil) };
    let mission = match args.front() {
        None | Some(Value::Nil) => u.current_settler_hub_mission(),
        Some(v) => crate::path_episode::mission_of(v).filter(|&m| u.mission_record(m).is_some()),
    };
    let Some(mission) = mission else { return Ok(Value::Nil) };
    let Some(row) = u.path_data().mission(mission) else { return Ok(Value::Nil) };
    let hub_id = row.object_id;
    let Some(hub) = u.path_data().settler_hubs.get(&hub_id) else { return Ok(Value::Nil) };
    let values = u.settler_hub_avenues(hub_id);
    let avenues = lua.create_table()?;
    for i in 0..3 {
        let a = lua.create_table()?;
        a.set("strName", u.ui_texts.get(&AVENUE_TEXTS[i]).cloned().unwrap_or_default())?;
        a.set("strImprovement", hub.improvement[i].clone())?;
        a.set("nValue", values[i].min(hub.max_avenue[i]))?;
        a.set("nMax", hub.max_avenue[i])?;
        avenues.raw_set(i + 1, a)?;
    }
    let items = crate::item::data(lua);
    let resources = lua.create_table()?;
    for &item in &hub.resources {
        if !items.items.contains_key(&item) {
            continue;
        }
        let r = lua.create_table()?;
        r.set("itemResource", crate::item::LuaItem::Data(item))?;
        r.set("nCount", u.item_count(2, item))?;
        resources.raw_push(r)?;
    }
    let t = lua.create_table()?;
    t.set("arAvenues", avenues)?;
    t.set("arResources", resources)?;
    t.set("pmHubMission", LuaPathMission(mission))?;
    if let Some(m) = u.hub_infrastructure(hub_id).and_then(|i| u.infrastructure_mission(i.id)) {
        t.set("pmInfrastructure", LuaPathMission(m))?;
    }
    Ok(Value::Table(t))
}

/// `PlayerPathLib.GetCurrentSettlerHubMission()` (`FUN_1406eff70`): [`Units::current_settler_hub_mission`].
pub(crate) fn current_settler_hub_mission(lua: &Lua, _: ()) -> mlua::Result<Option<LuaPathMission>> {
    Ok(ready(lua).and_then(|u| u.current_settler_hub_mission()).map(LuaPathMission))
}

/// `PlayerPathLib.GetCurrentSettlerInfrastructure()` (`FUN_1406effe0`): the current zone's hub (no depot route),
/// its infrastructure and the player's mission of it, as `{ eState, nPercent, strObjective, pmInfrastructure }`
/// (keys `0x140b3ff50`, `0x140b3ff38`, `0x140b3ff18`, `0x140b3fef0`); `nPercent` is the percent truncated
/// (`cvttss2si`). nil when any is missing.
pub(crate) fn current_settler_infrastructure(lua: &Lua, _: ()) -> mlua::Result<Value> {
    let Some(u) = ready(lua) else { return Ok(Value::Nil) };
    let Some(hub) = u.current_zone_hub() else { return Ok(Value::Nil) };
    let Some(infra) = u.hub_infrastructure(hub) else { return Ok(Value::Nil) };
    let Some(mission) = u.infrastructure_mission(infra.id) else { return Ok(Value::Nil) };
    let (state, percent) = u.settler_infrastructure_state(infra.id);
    let t = lua.create_table()?;
    t.set("eState", state)?;
    t.set("nPercent", percent as i64)?;
    t.set("strObjective", infra.objective.clone())?;
    t.set("pmInfrastructure", LuaPathMission(mission))?;
    Ok(Value::Table(t))
}

/// `PlayerPathLib.GetInfrastructureStatusForMission(pmMission)` (`FUN_1406f0270`): for a `Game.PathMission` with a
/// record, of type 0x15, whose infrastructure (`objectId`, `FUN_1403d2d60`) the manager keeps; nil otherwise.
/// Every product is in f32, truncated toward zero; a number its state does not set is 0:
/// - `eState`, and `nPercent` (the percent truncated) in every state;
/// - Building (1): `nCurrentCount = count * pct * 0.01`, `nMaxCount = count`;
/// - Built (2): `nRemainingTime = maxTime * pct * 0.01`, `nMaxTime = maxTime`, `nTimePerContribution = maxTime *
///   GameFormula 514 datafloat0`;
/// - `strObjective` and `pmInfrastructure` (the mission).
pub(crate) fn infrastructure_status_for_mission(lua: &Lua, args: MultiValue) -> mlua::Result<Value> {
    let Some(u) = ready(lua) else { return Ok(Value::Nil) };
    let Some(mission) = args.front().and_then(crate::path_episode::mission_of) else { return Ok(Value::Nil) };
    if u.mission_record(mission).is_none() {
        return Ok(Value::Nil);
    }
    let Some(row) = u.path_data().mission(mission).filter(|r| r.mission_type == INFRASTRUCTURE_MISSION) else {
        return Ok(Value::Nil);
    };
    let Some(infra) = u.settler_infrastructure(row.object_id) else { return Ok(Value::Nil) };
    let (state, pct) = u.settler_infrastructure_state(infra.id);
    let (count, max_time) = (infra.count as f32, infra.max_time as f32);
    let (mut current, mut max_count, mut remaining, mut max, mut per) = (0i64, 0i64, 0i64, 0i64, 0i64);
    match state {
        1 => {
            current = (count * pct * PERCENT) as i64;
            max_count = i64::from(infra.count);
        }
        2 => {
            remaining = (max_time * pct * PERCENT) as i64;
            max = i64::from(infra.max_time);
            per = (max_time * u.formulas().float(TIME_PER_CONTRIBUTION_FORMULA, 0, 0.0)) as i64;
        }
        _ => {}
    }
    let t = lua.create_table()?;
    t.set("eState", state)?;
    t.set("nCurrentCount", current)?;
    t.set("nMaxCount", max_count)?;
    t.set("nRemainingTime", remaining)?;
    t.set("nMaxTime", max)?;
    t.set("nTimePerContribution", per)?;
    t.set("nPercent", pct as i64)?;
    t.set("strObjective", infra.objective.clone())?;
    t.set("pmInfrastructure", LuaPathMission(mission))?;
    Ok(Value::Table(t))
}
