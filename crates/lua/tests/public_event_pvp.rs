//! What the match and stats windows read of a joined public event: the live scoreboard (0x06FA, 0x0130), its columns and
//! the final stats (0x00D6), the capture points, contested areas and depots, the marked units, parents, live events and
//! the way to it.

use std::rc::Rc;

use openstar_lua::live_event::{LiveEventRow, LiveEventTables};
use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::*;
use openstar_lua::path_episode::{PathData, WorldLocation};
use openstar_lua::public_event::{LuaPublicEvent, LuaPublicEventObjective, PublicEventObjectiveRow, PublicEventTables};
use openstar_lua::public_event_stats::{CustomStatRow, StatDisplayRow};
use openstar_lua::ui_event::EventArg;
use openstar_lua::{ClientRequest, LuaRuntime, PublicEventLib, UnitState, Units};

const ME: u32 = 1;
const FOE: u32 = 2;

/// Event 5, of type 6 and of live event 9, with the parent 4 and the player's team 3 of 2 and 3. Objectives 50 a capture
/// point, 51 a contested area, 52 a depot of virtual items and 53 a script without a maximum, 50's.
fn event() -> (LuaRuntime, Rc<Units>) {
    let row = PublicEventObjectiveRow { event: 5, team: 2, ..Default::default() };
    let tables = PublicEventTables {
        names: [(5, "Sabotage".to_string())].into(),
        events: [(5, false)].into(),
        types: [(5, 6)].into(),
        live_events: [(5, 9)].into(),
        parents: [(5, 4)].into(),
        locations: [(5, 70)].into(),
        team_names: [(2, "Red".to_string()), (3, "Blue".to_string())].into(),
        custom_stats: vec![
            CustomStatRow { event_type: 6, index: 1, name: "Captures".into(), icon: "Flag".into(), ..Default::default() },
            CustomStatRow { event_type: 6, index: 0, name: "Bombs".into(), ..Default::default() },
            CustomStatRow { event_type: 6, index: 2, ..Default::default() },
            CustomStatRow { event_type: 7, index: 0, name: "Other".into(), ..Default::default() },
        ],
        stat_displays: vec![
            StatDisplayRow { event_type: 7, event: 0, flags: 0x3ffff },
            StatDisplayRow { event_type: 6, event: 0, flags: 1 << 3 | 1 << 14 },
        ],
        objectives: [
            (50, PublicEventObjectiveRow { kind: 30, type_flags: 0x180, medal_points: 250, ..row }),
            (51, PublicEventObjectiveRow { kind: 23, live_event: 10, ..row }),
            (52, PublicEventObjectiveRow { kind: 28, ..row }),
            (53, PublicEventObjectiveRow { kind: 25, parent: 50, live_event: 9, team: 3, ..row }),
        ]
        .into(),
        ..Default::default()
    };
    let live = |flags| LiveEventRow { flags, name: "Games".into(), summary: "Play.".into(), ..Default::default() };
    let live = LiveEventTables { rows: [(9, live(0)), (10, live(0x8))].into() };
    let mut path = PathData::default();
    path.world_locations.insert(70, WorldLocation { position: [30.0, 0.0, 0.0], phases: 1, ..Default::default() });
    let units = Units::new(Formulas::from_rows([]))
        .with_public_event_tables(tables)
        .with_live_event_tables(live)
        .with_path_data(path);
    let units = Rc::new(units);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(PublicEventLib).unwrap();
    for (id, name) in [(ME, "Me"), (FOE, "Foe")] {
        units.insert(id, UnitState { name: name.to_string(), ..Default::default() });
    }
    units.set_player(Some(ME));
    rt.lua().globals().set("E", LuaPublicEvent(5)).unwrap();
    for id in 50..=53 {
        rt.lua().globals().set(format!("O{id}"), LuaPublicEventObjective(id)).unwrap();
    }
    (rt, units)
}

fn objective(objective_id: u16, count: u32, progress_ratio: f32, extra: PublicEventObjectiveExtra) -> PublicEventObjectiveEntry {
    let state = PublicEventObjectiveState { status: 1, count, progress_ratio, extra, ..Default::default() };
    PublicEventObjectiveEntry { objective_id, state, ..Default::default() }
}

fn join(units: &Units) {
    let item = |virtual_item_id, count| PublicEventCustomStatPair { virtual_item_id, count };
    let items = PublicEventObjectiveCustomStats { entries: vec![item(8, 2)] };
    units.apply(&AnyMessage::PublicEventJoin(PublicEventJoin {
        public_event_id: 5,
        joined_team_id: 3,
        objectives: vec![
            objective(50, 0, 0.5, PublicEventObjectiveExtra::OwningTeamId(CommandU32 { value: 2 })),
            objective(51, 0, 0.25, PublicEventObjectiveExtra::default()),
            objective(52, 0, 0.0, PublicEventObjectiveExtra::VirtualDepotItems(items)),
            objective(53, 0, 0.0, PublicEventObjectiveExtra::default()),
        ],
        ..Default::default()
    }));
    units.drain_ui_events();
}

fn lua(rt: &LuaRuntime, code: &str) -> String {
    let values = rt.eval("t", code).unwrap();
    values.iter().map(|v| v.to_string().unwrap()).collect::<Vec<_>>().join(" ")
}

fn stats(stat_bitmask: u32, values: &[u32]) -> PublicEventStatSet {
    PublicEventStatSet { stat_bitmask, values: values.to_vec() }
}

fn participant(team_id: u16, unit_id: u32, character_id: u64, kills: u32) -> PublicEventParticipantStats {
    PublicEventParticipantStats {
        team_id,
        unit_id,
        identity: CharacterIdentity { realm_id: 1, character_id },
        class_id: 7,
        path_or_faction_id: 3,
        stats: stats(1 << 3 | 1 << 18, &[kills, 9]),
    }
}

#[test]
fn the_scoreboard_is_asked_for_once_and_kept() {
    let (rt, units) = event();
    lua(&rt, "E:RequestScoreboard(true)");
    assert!(units.drain_requests().is_empty(), "not joined");
    assert_eq!(lua(&rt, "return E:GetLiveStats(), E:GetJoinedTeam(), E:GetTeamCount()"), "nil 0 0");
    join(&units);
    assert_eq!(lua(&rt, "return E:GetJoinedTeam(), E:GetTeamCount()"), "3 2");
    lua(&rt, "E:RequestScoreboard(true) E:RequestScoreboard(1) E:RequestScoreboard(false)");
    let ask = |enable| {
        ClientRequest::PublicEventRequestScoreboard(PublicEventRequestScoreboard { public_event_id: 5, enable })
    };
    assert_eq!(units.drain_requests(), [ask(true), ask(false)]);

    let team = |team_id, kills| PublicEventTeamStats { team_id, stats: stats(1 << 3, &[kills]) };
    let update = |teams, participants| {
        let m = PublicEventLiveStatsUpdate { public_event_id: 5, teams, participants };
        units.apply(&AnyMessage::PublicEventLiveStatsUpdate(m));
        let events: Vec<_> = units.drain_ui_events().into_iter().map(|e| (e.name, e.args)).collect();
        assert_eq!(events, [("PublicEventLiveStatsUpdate", vec![EventArg::PublicEvent(5)])]);
    };
    update(vec![team(2, 4), team(3, 5)], vec![participant(3, ME, 100, 1), participant(2, FOE, 200, 2)]);
    // The foe is gone and has another kill; someone of no team is not shown.
    units.apply(&AnyMessage::UnitDestroy(UnitDestroy { unit_id: FOE, ..Default::default() }));
    units.drain_ui_events();
    update(vec![team(2, 6)], vec![participant(2, FOE, 200, 3), participant(9, 77, 300, 8)]);
    let teams = "local t = E:GetLiveStats().arTeamStats return #t, t[1].strTeamName, t[1].bIsMyTeam, t[1].nKills, \
                 t[2].strTeamName, t[2].bIsMyTeam, t[2].nKills, t[2].nDamage";
    assert_eq!(lua(&rt, teams), "2 Red false 6 Blue true 5 0");
    let participants = "local t = E:GetLiveStats().arParticipantStats local f = t[2] return #t, t[1].strName, \
                        t[1].unitParticipant ~= nil, f.strName, f.unitParticipant, f.strTeamName, f.nKills, f.eClass, \
                        f.ePlayerPath, #f.arCustomStats, f.arCustomStats[1].strName, f.arCustomStats[1].nValue, \
                        f.arCustomStats[2].strIcon, f.rptParticipant";
    assert_eq!(lua(&rt, participants), "2 Me true Foe nil Red 3 7 3 3 Bombs 9 Flag nil");
    let report = "local r = E:PrepareInfractionReport(2) return r:GetName(), r:GetSource(), r:GetReason(), \
                  E:PrepareInfractionReport(2, 1):GetReason(), E:PrepareInfractionReport(0), E:PrepareInfractionReport(4)";
    assert_eq!(lua(&rt, report), "Foe 7 3 1 nil nil");
    assert_eq!(lua(&rt, "return table.concat(E:GetStatsToDisplay(), ' ')"), "nKills nMaxMultiKills");

    // The end has the same lists, with a report on each.
    let end = PublicEventEnd {
        public_event_id: 5,
        result: 1,
        teams: vec![team(3, 7)],
        participants: vec![participant(3, ME, 100, 6)],
        ..Default::default()
    };
    units.apply(&AnyMessage::PublicEventEnd(end));
    let events = units.drain_ui_events();
    // The player's stats are told first.
    assert_eq!(events[0].name, "PublicEventStatsUpdate");
    let e = events.into_iter().find(|e| e.name == "PublicEventEnd").unwrap();
    let mine = e.args[2].get("arPersonalStats").unwrap();
    let name = |key| mine.get(key).cloned();
    assert_eq!((name("strName"), name("strTeamName")), (Some(EventArg::Str("Me".into())), Some(EventArg::Str("Blue".into()))));
    let list = |key| match e.args[2].get(key) {
        Some(EventArg::List(l)) => l.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(list("arTeamStats")[0].get("strTeamName"), Some(&EventArg::Str("Blue".into())));
    let me = &list("arParticipantStats")[0];
    assert_eq!((me.get("nKills"), me.get("strTeamName")), (Some(&EventArg::Int(6)), Some(&EventArg::Str("Blue".into()))));
    assert!(matches!(me.get("rptParticipant"), Some(EventArg::IncidentReport(_))));
    assert_eq!(lua(&rt, "return E:GetLiveStats()"), "nil");
}

#[test]
fn objectives_tell_who_holds_them() {
    let (rt, units) = event();
    let held = "return O50:GetOwningTeam(), O51:GetContestedAreaOwningTeam(), O51:GetContestedAreaRatio()";
    assert_eq!(lua(&rt, held), "0 0 0", "not joined");
    join(&units);
    // Nobody has the area, and it goes to the other team.
    assert_eq!(lua(&rt, held), "2 0 -25");
    let state = |objective_id, count, extra| {
        let state = PublicEventObjectiveState { status: 1, count, progress_ratio: 0.25, extra, ..Default::default() };
        units.apply(&AnyMessage::PublicEventObjectiveStateUpdate(PublicEventObjectiveStateUpdate { objective_id, state }));
    };
    state(50, 0, PublicEventObjectiveExtra::OwningTeamId(CommandU32 { value: 3 }));
    state(51, 3, PublicEventObjectiveExtra::default());
    assert_eq!(lua(&rt, held), "3 3 75");
    state(51, 2, PublicEventObjectiveExtra::default());
    assert_eq!(lua(&rt, held), "3 2 25");
    // Another type's answers are its own.
    assert_eq!(lua(&rt, "return O53:GetContestedAreaRatio(), O53:GetOwningTeam()"), "0 0");
    let at = "local t = O50:GetWarplotLocation() local u = O51:GetWarplotLocation() \
              return t.bNorthSide, t.bRedSide, t.bCenter, u.bNorthSide, u.bRedSide";
    assert_eq!(lua(&rt, at), "true true false false nil");
}

#[test]
fn objectives_and_events_tell_what_they_belong_to() {
    let (rt, units) = event();
    let of = "return O53:GetParentObjective() and O53:GetParentObjective():GetObjectiveId(), O50:GetParentObjective(), \
              O53:GetLiveEventName(), O53:GetLiveEventSummary(), O50:GetLiveEventName(), E:GetLiveEvent() ~= nil, \
              E:GetParentEvent():GetId()";
    assert_eq!(lua(&rt, of), "nil nil nil nil nil false 4");
    join(&units);
    assert_eq!(lua(&rt, of), "50 nil Games Play. nil true 4");
    let shown = "return O50:ShouldShowRequiredCount(), O53:ShouldShowRequiredCount(), O50:GetMedalPoints()";
    assert_eq!(lua(&rt, shown), "true false 250");
    // The spell 0x0176 offers for it.
    assert_eq!(lua(&rt, "return O50:GetSpell()"), "nil");
    let shortcut = ContextSpellShortcut { spell4_id: 77, owner_type: 3, owner_id: 50, add: true };
    units.apply(&AnyMessage::ContextSpellShortcut(shortcut));
    assert_eq!(lua(&rt, "return O50:GetSpell() ~= nil, O51:GetSpell()"), "true nil");
    // The units marked as theirs, those that are here.
    let mark = |ref_type, target_id| {
        let refs = vec![PublicEventUnitRef { ref_type, target_id }];
        units.apply(&AnyMessage::PublicEventUnitSnapshot(PublicEventUnitSnapshot { unit_id: FOE, refs }));
    };
    mark(0, 5);
    mark(2, 50);
    let marked = "return #E:GetTrackedUnits(), #E:GetTrackedSpawns(), #O50:GetTrackedUnits(), #O51:GetTrackedUnits()";
    assert_eq!(lua(&rt, marked), "1 1 1 0");
    // The way there.
    lua(&rt, "E:ShowHintArrow()");
    assert_eq!(units.hint_arrow_views()[0].target, [30.0, 0.0, 0.0]);
    // One of its units is nearer: the unit's own arrow, until the unit is gone.
    units.set_unit_positions([(FOE, [12.0, 0.0, 0.0])].into_iter());
    lua(&rt, "E:ShowHintArrow()");
    assert_eq!(units.hint_arrow_views().iter().map(|v| v.target).collect::<Vec<_>>(), [[12.0, 0.0, 0.0]]);
    units.set_unit_positions([(FOE, [90.0, 0.0, 0.0])].into_iter());
    units.hint_arrow_ended(units.hint_arrow_views()[0].key);
    lua(&rt, "E:ShowHintArrow()");
    assert_eq!(units.hint_arrow_views()[0].target, [30.0, 0.0, 0.0]);
    // The objective is nowhere, and has no arrow until it is somewhere.
    lua(&rt, "O50:ShowHintArrow()");
    assert_eq!(units.hint_arrow_views().len(), 1);
    let place = |op, target_id| PublicEventLocationUpdate { op, target_id, world_location_id: 70 };
    units.apply(&AnyMessage::PublicEventLocationUpdate(place(2, 50)));
    lua(&rt, "O50:ShowHintArrow()");
    assert_eq!(units.hint_arrow_views().len(), 2);
    // It stays when the place goes.
    units.apply(&AnyMessage::PublicEventLocationUpdate(place(3, 50)));
    assert_eq!(units.hint_arrow_views().len(), 2);
}
