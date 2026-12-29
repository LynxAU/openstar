//! The Settler hubs (`spec/rules/paths.md` §2.1, §2.4): 0x08B7's avenue totals, 0x0674's infrastructure state,
//! 0x0675, and `PlayerPathLib.GetSettlerHubValues`, `GetCurrentSettlerHubMission`,
//! `GetCurrentSettlerInfrastructure` and `GetInfrastructureStatusForMission`. Synthetic data only.

use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::openstar_rules::{FormulaRow, Formulas};
use openstar_lua::openstar_wire::{
    AnyMessage, ItemAdd, ItemLocation, ItemRecord, PathEpisodeSnapshot, PathInitialization, PathMissionRecord,
    PathSetCurrentEpisode, SettlerBuildResult, SettlerBuildTier, SettlerGroupRecord, SettlerGroupStatus, SettlerHubReward,
    SettlerHubStatus, SettlerHubValues, SettlerImprovementUsed, SettlerInfrastructureStarted, SettlerInfrastructureUpdate,
};
use openstar_lua::path_episode::{PathData, PathEpisodeRow, PathMissionRow, WorldLocation};
use openstar_lua::settler_hub::{
    SettlerHubRow, SettlerImprovementGroupRow, SettlerImprovementRow, SettlerInfrastructureRow, AVENUE_TEXTS, FOREVER,
};
use openstar_lua::ui_event::EventArg;
use openstar_lua::zone::ZoneRow;
use openstar_lua::{
    ClientRequest, Item2Row, ItemData, LuaRuntime, PathEpisodeLib, PathMissionLib, PlayerPathLib, UnitState, Units,
};

const PLAYER: u32 = 0x10;
const DEPOT_UNIT: u32 = 0x30;
const HUB: u32 = 7;
const OTHER_HUB: u32 = 8;
const INFRA: u32 = 50;
const DEPOT: u32 = 6000;
const LUMBER: u32 = 900;

/// Settler episode 30 in zone 100: hub mission 301 (hub 7, zone 100), hub mission 302 (hub 8, reached through its
/// depot only) and infrastructure mission 303 (infrastructure 50 of hub 7).
fn data() -> PathData {
    let mut d = PathData::default();
    d.episodes.insert(30, PathEpisodeRow { name: "Outpost".into(), world_zone: 100, path_type: 1, ..Default::default() });
    let mission = |mission_type, object_id| PathMissionRow {
        path_type: 1,
        mission_type,
        object_id,
        episode: 30,
        world_locations: [1, 2, 3, 4],
        ..Default::default()
    };
    d.missions.insert(301, mission(0x13, HUB));
    d.missions.insert(302, mission(0x13, OTHER_HUB));
    d.missions.insert(303, mission(0x15, INFRA));
    d.settler_mission_hubs.insert((0x15, INFRA), HUB);
    let hub = |world_zone| SettlerHubRow {
        max_avenue: [10, 20, 30],
        improvement: ["Shops".into(), "Guards".into(), "Parks".into()],
        world_zone,
        flags: 0,
        resources: [LUMBER, 901, 0],
        reward_text: "Well built".into(),
        ..Default::default()
    };
    d.settler_hubs.insert(HUB, hub(100));
    d.settler_hubs.insert(OTHER_HUB, hub(999));
    d.settler_infrastructures.push(SettlerInfrastructureRow {
        id: INFRA,
        hubs: [HUB, 0],
        objective: "Build the wall".into(),
        world_zone: 100,
        count: 40,
        max_time: 60000,
        depot: 5000,
    });
    d.settler_depots.insert(DEPOT, OTHER_HUB);
    // A kiosk with a time, in two tiers of 2 and 5 lumber, 1 each once the hub's missions are done; and an outpost that stays and is needed for a third.
    let group = |name: &str, duration_ms, outpost, tiers| SettlerImprovementGroupRow {
        hub: OTHER_HUB,
        name: name.into(),
        depot: DEPOT,
        contribution: 20,
        tier_bonus: 15,
        duration_ms,
        outpost,
        tiers,
        location: 3,
        ..Default::default()
    };
    d.settler_groups.insert(40, group("Kiosk", 60_000, 0, vec![1, 2]));
    d.settler_groups.insert(41, group("Outpost", FOREVER, 0, vec![1, 2]));
    d.settler_groups.insert(42, group("Guard", 60_000, 41, vec![3]));
    let improvement = |lumber, spell| SettlerImprovementRow { cost: [lumber, 0, 0], recontribution: [1, 0, 0], spell };
    d.settler_improvements.extend([(1, improvement(2, 24941)), (2, improvement(5, 0)), (3, improvement(0, 0))]);
    for id in 1..=4 {
        let loc = WorldLocation { radius: 5.0, position: [id as f32, 0.0, 0.0], world: 0, phases: 1, ..Default::default() };
        d.world_locations.insert(id, loc);
    }
    d
}

fn items() -> ItemData {
    let rows = [Item2Row { id: LUMBER, max_stack: 50, name_text: 1, ..Item2Row::default() }];
    ItemData::from_rows(&rows, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new())
}

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let texts: HashMap<u32, String> =
        AVENUE_TEXTS.iter().zip(["Economy", "Security", "Quality of Life"]).map(|(&id, s)| (id, s.into())).collect();
    let formula = FormulaRow { floats: [0.1, 0.0, 0.0, 0.0, 0.0], ..Default::default() };
    let zones = HashMap::from([(100, ZoneRow::default()), (101, ZoneRow { parent: 100, ..ZoneRow::default() })]);
    let units = Rc::new(
        Units::new(Formulas::from_rows([(514, formula)]))
            .with_path_data(data())
            .with_ui_texts(texts)
            .with_world_zones(zones),
    );
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.attach_items(Rc::new(items()));
    rt.register(PlayerPathLib).unwrap();
    rt.register(PathEpisodeLib).unwrap();
    rt.register(PathMissionLib).unwrap();
    rt.eval("t", "require 'PlayerPathLib' require 'PathEpisode' require 'PathMission'").unwrap();
    units.insert(PLAYER, UnitState { kind: 20, path: 1, ..Default::default() });
    units.set_player(Some(PLAYER));
    units.insert(DEPOT_UNIT, UnitState { kind: 1, creature_id: DEPOT, ..Default::default() });
    let m = PathInitialization { active_path: 1, path_xp: [0; 4], unlocked_paths: 0b1111, last_change_days: -1.0 };
    units.apply(&AnyMessage::PathInitialization(m));
    let missions = [301, 302, 303]
        .into_iter()
        .map(|mission_id| PathMissionRecord { mission_id, complete: false, progress: 0, state: 0 })
        .collect();
    units.apply(&AnyMessage::PathEpisodeSnapshot(PathEpisodeSnapshot { episode_id: 30, missions }));
    units.apply(&AnyMessage::PathSetCurrentEpisode(PathSetCurrentEpisode { zone_id: 0, episode_id: 30 }));
    units.set_player_zone(101);
    rt.fire_unit_events();
    (rt, units)
}

fn eval(rt: &LuaRuntime, code: &str) -> Vec<String> {
    rt.eval("t", code).unwrap().iter().map(|v| format!("{v:?}")).collect()
}

const MISSIONS: &str =
    "local m = {} for _, x in ipairs(PlayerPathLib.GetCurrentEpisode():GetMissions()) do m[x:GetId()] = x end ";

/// A hub's scout and infrastructure missions are those whose area or infrastructure names it, not those whose
/// `objectId` is its ID (`spec/rules/paths.md` §1.5).
#[test]
fn a_hubs_missions_are_found_through_their_areas_and_infrastructures() {
    let mut d = data();
    let mission =
        |mission_type, object_id| PathMissionRow { mission_type, object_id, episode: 30, ..Default::default() };
    d.missions.insert(299, mission(0x1b, 77));
    // Object IDs that equal the hub's ID name another hub, or none.
    d.missions.insert(304, mission(0x1b, HUB));
    d.missions.insert(305, mission(0x15, HUB));
    d.settler_mission_hubs.insert((0x1b, 77), HUB);
    d.settler_mission_hubs.insert((0x1b, HUB), OTHER_HUB);
    assert_eq!(d.hub_missions(HUB), [301, 299, 303]);
    assert_eq!(d.hub_missions(OTHER_HUB), [302, 304]);
}

#[test]
fn the_current_hub_is_the_zones_unless_a_depot_is_targeted() {
    let (rt, units) = runtime();
    assert_eq!(eval(&rt, "return PlayerPathLib.GetCurrentSettlerHubMission():GetId()"), ["Integer(301)"]);
    // Targeting hub 8's depot picks hub 8's mission.
    units.update(PLAYER, |u| u.target = DEPOT_UNIT);
    assert_eq!(eval(&rt, "return PlayerPathLib.GetCurrentSettlerHubMission():GetId()"), ["Integer(302)"]);
    // Another path: no hub is live.
    units.update(PLAYER, |u| u.target = 0);
    let m = PathInitialization { active_path: 0, path_xp: [0; 4], unlocked_paths: 0b1111, last_change_days: -1.0 };
    units.apply(&AnyMessage::PathInitialization(m));
    assert_eq!(eval(&rt, "return PlayerPathLib.GetCurrentSettlerHubMission()"), ["Nil"]);
}

#[test]
fn the_hub_values_cap_the_totals_and_count_the_resources() {
    let (rt, units) = runtime();
    rt.eval("t", "seen = 0 H = {} function H:U() seen = seen + 1 end \
                  Apollo.RegisterEventHandler('SettlerHubUpdated', 'U', H)").unwrap();
    // An unknown hub is dropped.
    units.apply(&AnyMessage::SettlerHubValues(SettlerHubValues { hub_id: 99, avenue_values: [1, 1, 1] }));
    units.apply(&AnyMessage::SettlerHubValues(SettlerHubValues { hub_id: HUB as u16, avenue_values: [4, 25, 30] }));
    rt.fire_unit_events();
    let record = ItemRecord {
        item_guid: 1,
        item_id: LUMBER,
        location: ItemLocation { location: 1, slot: 0 },
        stack_count: 6,
        durability: 1.0,
        ..ItemRecord::default()
    };
    assert!(units.apply(&AnyMessage::ItemAdd(ItemAdd { item: record, reason: 49 })));
    assert_eq!(
        eval(&rt, "local v = PlayerPathLib.GetSettlerHubValues() local a = v.arAvenues \
                   return seen, a[1].strName, a[1].strImprovement, a[1].nValue, a[1].nMax, a[2].strName, a[2].nValue, \
                      a[3].strImprovement, a[3].nValue, #v.arResources, v.arResources[1].itemResource:GetItemId(), \
                      v.arResources[1].nCount, v.pmHubMission:GetId(), v.pmInfrastructure:GetId()"),
        ["Integer(1)", r#"String("Economy")"#, r#"String("Shops")"#, "Integer(4)", "Integer(10)",
         r#"String("Security")"#, "Integer(20)", r#"String("Parks")"#, "Integer(30)", "Integer(1)",
         "Integer(900)", "Integer(6)", "Integer(301)", "Integer(303)"]
    );
    // With a mission argument, its `objectId`'s hub: the infrastructure mission names no hub.
    assert_eq!(eval(&rt, &format!("{MISSIONS} return PlayerPathLib.GetSettlerHubValues(m[303])")), ["Nil"]);
    assert_eq!(
        eval(&rt, &format!("{MISSIONS} return PlayerPathLib.GetSettlerHubValues(m[302]).arAvenues[1].nValue")),
        ["Integer(0)"]
    );
}

#[test]
fn the_infrastructure_status_follows_its_state() {
    let (rt, units) = runtime();
    rt.eval("t", "seen = '' H = {} function H:U(...) seen = seen .. 'u' .. select('#', ...) end \
                  function H:S(...) seen = seen .. 's' .. select('#', ...) end \
                  Apollo.RegisterEventHandler('SettlerInfrastructureUpdated', 'U', H) \
                  Apollo.RegisterEventHandler('SettlerInfrastructureStarted', 'S', H)").unwrap();
    let status = format!(
        "{MISSIONS} local s = PlayerPathLib.GetInfrastructureStatusForMission(m[303]) \
         return s.eState, s.nCurrentCount, s.nMaxCount, s.nRemainingTime, s.nMaxTime, s.nTimePerContribution, \
            s.nPercent, s.strObjective, s.pmInfrastructure:GetId()"
    );
    // Inactive: every number 0 but the percent.
    assert_eq!(
        eval(&rt, &status),
        ["Integer(0)", "Integer(0)", "Integer(0)", "Integer(0)", "Integer(0)", "Integer(0)", "Integer(0)",
         r#"String("Build the wall")"#, "Integer(303)"]
    );
    let update = |state, percent| {
        let m = SettlerInfrastructureUpdate { infrastructure_id: INFRA, state, percent };
        units.apply(&AnyMessage::SettlerInfrastructureUpdate(m));
    };
    update(1, 37.5);
    units.apply(&AnyMessage::SettlerInfrastructureStarted(SettlerInfrastructureStarted { unused: 9 }));
    rt.fire_unit_events();
    // Building: 40 * 37.5% = 15 of 40.
    assert_eq!(
        eval(&rt, &status),
        ["Integer(1)", "Integer(15)", "Integer(40)", "Integer(0)", "Integer(0)", "Integer(0)", "Integer(37)",
         r#"String("Build the wall")"#, "Integer(303)"]
    );
    // Built: 60000 ms * 50% left, 60000 * 0.1 per contribution.
    update(2, 50.0);
    rt.fire_unit_events();
    assert_eq!(
        eval(&rt, &status),
        ["Integer(2)", "Integer(0)", "Integer(0)", "Integer(30000)", "Integer(60000)", "Integer(6000)",
         "Integer(50)", r#"String("Build the wall")"#, "Integer(303)"]
    );
    assert_eq!(eval(&rt, "return seen"), [r#"String("u0s0u0")"#]);
    // Not an infrastructure mission.
    assert_eq!(eval(&rt, &format!("{MISSIONS} return PlayerPathLib.GetInfrastructureStatusForMission(m[301])")), ["Nil"]);
    assert_eq!(
        eval(&rt, "local s = PlayerPathLib.GetCurrentSettlerInfrastructure() \
                   return s.eState, s.nPercent, s.strObjective, s.pmInfrastructure:GetId()"),
        ["Integer(2)", "Integer(50)", r#"String("Build the wall")"#, "Integer(303)"]
    );
    // Outside the infrastructure's zone there is none.
    units.set_player_zone(999);
    assert_eq!(eval(&rt, "return PlayerPathLib.GetCurrentSettlerInfrastructure()"), ["Nil"]);
}

#[test]
fn an_infrastructure_mission_points_at_its_state_s_locations() {
    let (rt, units) = runtime();
    let regions = format!("{MISSIONS} return #m[303]:GetMapRegions()");
    assert_eq!(eval(&rt, &regions), ["Integer(1)"]);
    let m = SettlerInfrastructureUpdate { infrastructure_id: INFRA, state: 1, percent: 10.0 };
    units.apply(&AnyMessage::SettlerInfrastructureUpdate(m));
    assert_eq!(eval(&rt, &regions), ["Integer(3)"]);
}

/// Opens the depot's window and hands its improvements to Lua as `Kiosk`, `Outpost` and `Guard`.
fn at_depot(rt: &LuaRuntime, units: &Units) {
    units.set_unit_positions([(DEPOT_UNIT, [1.0, 0.0, 0.0])].into_iter());
    units.set_player_position([0.0; 3]);
    units.activations_changed();
    assert!(units.act_on(DEPOT_UNIT));
    for (name, id) in [("Kiosk", 40), ("Outpost", 41), ("Guard", 42)] {
        rt.lua().globals().set(name, openstar_lua::settler_hub::LuaSettlerImprovement(id)).unwrap();
    }
    units.drain_ui_events();
    units.drain_requests();
}

fn text(rt: &LuaRuntime, code: &str) -> String {
    rt.eval("t", code).unwrap().iter().map(|v| v.to_string().unwrap()).collect::<Vec<_>>().join(" ")
}

fn group(group_id: u16, tier: Option<u32>, remaining_ms: u32) -> SettlerGroupRecord {
    SettlerGroupRecord { group_id, current_tier: tier.unwrap_or(u32::MAX), remaining_ms, ..Default::default() }
}

#[test]
fn a_depots_improvements_tell_their_tiers() {
    let (rt, units) = runtime();
    at_depot(&rt, &units);
    let item = ItemRecord {
        item_guid: 1,
        item_id: LUMBER,
        location: ItemLocation { location: 1, slot: 0 },
        stack_count: 3,
        ..Default::default()
    };
    units.apply(&AnyMessage::ItemAdd(ItemAdd { item, ..Default::default() }));
    units.drain_ui_events();
    let state = "return Kiosk:GetCurrentTier(), Kiosk:GetRemainingTime(), Kiosk:IsInfiniteDuration(), \
                 Outpost:IsInfiniteDuration(), Kiosk:GetContributionValue(1), Kiosk:GetContributionValue(2), \
                 Kiosk:GetContributionValue(3), Kiosk:GetContributionValue(0)";
    assert_eq!(text(&rt, state), "-1 0 false true 20 35 0 0");
    let tiers = |name: &str| {
        text(&rt, &format!(
            "local out = {{}} for i, t in ipairs({name}:GetImprovements()) do \
             local item = t.arItems and t.arItems[1] \
             out[i] = t.idImprovement .. ':' .. (item and item.nCount .. (item.bHasEnough and '+' or '-') or '') .. \
             (t.bIsActive and 'active ' or '') .. (t.bCanPlace and 'place ' or '') .. (t.bObsolete and 'old ' or '') .. \
             (t.splDisplay and 'spell ' or '') .. (t.setRequiredOutpost and t.setRequiredOutpost:GetName() or '') end \
             return table.concat(out, '|')"
        ))
    };
    // The second tier takes the first's too.
    assert_eq!(tiers("Kiosk"), "1:2+place spell |2:7-");
    // The guard needs the outpost.
    assert_eq!(tiers("Guard"), "3:Outpost");

    // The first tier of each stands: the kiosk's can be kept, the outpost's not.
    let statuses = SettlerHubStatus { hub_id: OTHER_HUB as u16, groups: vec![group(40, Some(0), 30_000), group(41, Some(0), 0)] };
    units.apply(&AnyMessage::SettlerHubStatus(statuses));
    let events: Vec<_> = units.drain_ui_events().into_iter().map(|e| (e.name, e.args)).collect();
    let update = vec![EventArg::Int(OTHER_HUB.into()), EventArg::Unit(DEPOT_UNIT)];
    assert_eq!(events, [("SettlerBuildStatusUpdate", update)]);
    assert_eq!(text(&rt, state), "0 30000 false true 20 35 0 0");
    assert_eq!(tiers("Kiosk"), "1:2+active place spell |2:5-");
    assert_eq!(tiers("Outpost"), "1:2+active spell |2:5-");
    assert_eq!(tiers("Guard"), "3:place ");
    units.apply(&AnyMessage::SettlerGroupStatus(SettlerGroupStatus { hub_id: OTHER_HUB as u16, group: group(40, Some(1), 9) }));
    assert_eq!(tiers("Kiosk"), "1:2+old spell |2:5-active ");
    // Another hub's group is not this one's.
    units.drain_ui_events();
    units.apply(&AnyMessage::SettlerGroupStatus(SettlerGroupStatus { hub_id: HUB as u16, group: group(40, None, 0) }));
    assert!(units.drain_ui_events().is_empty());
    assert_eq!(text(&rt, "return Kiosk:GetCurrentTier()"), "1");
}

#[test]
fn a_tier_is_asked_for_and_answered() {
    let (rt, units) = runtime();
    at_depot(&rt, &units);
    rt.eval("t", "Kiosk:BuildTier(2) Kiosk:BuildTier(3) Kiosk:BuildTier(0)").unwrap();
    let tier = SettlerBuildTier { group_id: 40, tier_index: 1 };
    assert_eq!(units.drain_requests(), [ClientRequest::SettlerBuildTier(tier)]);
    let result = |has_name| AnyMessage::SettlerBuildResult(SettlerBuildResult { result: 1, has_name, group_id: 40 });
    units.apply(&result(1));
    units.apply(&result(0));
    units.apply(&AnyMessage::SettlerHubReward(SettlerHubReward { hub_id: HUB as u16 }));
    let used = SettlerImprovementUsed { group_id: 41, player_name: "Ann".into() };
    units.apply(&AnyMessage::SettlerImprovementUsed(used));
    let string = |s: &str| EventArg::Str(s.into());
    let events: Vec<_> = units.drain_ui_events().into_iter().map(|e| (e.name, e.args)).collect();
    let expected = [
        ("SettlerBuildResult", vec![EventArg::Int(1), string("Kiosk")]),
        ("SettlerBuildResult", vec![EventArg::Int(1), string("")]),
        ("SettlerHubReward", vec![string("Well built")]),
        ("SettlerNotifyUse", vec![string("Ann"), string("Outpost")]),
    ];
    assert_eq!(events, expected);
    // Without the window nothing is said of a build.
    units.end_interaction();
    units.drain_ui_events();
    units.apply(&result(1));
    assert!(units.drain_ui_events().is_empty());
}
