//! The joined public events (0x0112, 0x0113, 0x00D6) and `PublicEvent.GetActiveEvents`.

use std::rc::Rc;

use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{AnyMessage, PublicEventEnd, PublicEventJoin, PublicEventLeave};
use openstar_lua::{LuaRuntime, PublicEventLib, Units};

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let units = Rc::new(Units::new(Formulas::from_rows([])));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(PublicEventLib).unwrap();
    (rt, units)
}

const COUNT: &str = "require 'PublicEvent' return #PublicEvent.GetActiveEvents()";

#[test]
fn no_events_gives_an_empty_list() {
    let (rt, _units) = runtime();
    assert_eq!(format!("{:?}", rt.eval("t", COUNT).unwrap()), "MultiValue([Integer(0)])");
}

#[test]
fn joined_events_are_kept_until_left() {
    let (rt, units) = runtime();
    let join = PublicEventJoin { public_event_id: 667, joined_team_id: 1, ..Default::default() };
    units.apply(&AnyMessage::PublicEventJoin(join));
    assert_eq!(units.public_events()[&667].team, 1);
    assert_eq!(format!("{:?}", rt.eval("t", COUNT).unwrap()), "MultiValue([Integer(1)])");
    units.apply(&AnyMessage::PublicEventEnd(PublicEventEnd { public_event_id: 667, result: 1, ..Default::default() }));
    assert_eq!(units.public_events()[&667].result, Some(1));
    assert_eq!(format!("{:?}", rt.eval("t", COUNT).unwrap()), "MultiValue([Integer(0)])");
    // It ended already: leaving says nothing more.
    units.drain_ui_events();
    units.apply(&AnyMessage::PublicEventLeave(PublicEventLeave { public_event_id: 667, reason: 0 }));
    assert_eq!(units.public_events()[&667].result, Some(1));
    assert!(units.drain_ui_events().is_empty());
}

#[test]
fn active_public_event_list_from_0x0700() {
    use openstar_lua::openstar_wire::ActivePublicEventState;
    use openstar_lua::public_event::PublicEventTables;
    // 10 and 11 have rows; 11's live event is flagged 0x8; 12 has none.
    let tables = PublicEventTables { events: [(10, false), (11, true)].into(), ..Default::default() };
    let units = Rc::new(Units::new(Formulas::from_rows([])).with_public_event_tables(tables));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(openstar_lua::PublicEventsLib).unwrap();
    for id in [10, 11, 12] {
        units.apply(&AnyMessage::ActivePublicEventState(ActivePublicEventState { public_event_id: id, active: true }));
    }
    let names: Vec<_> = units.drain_ui_events().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["PublicEventStart", "PublicEventStart"]);
    let r = rt
        .eval("t", "local l = require('PublicEventsLib').GetActivePublicEventList() return l[10] ~= nil, l[11], l[12]")
        .unwrap();
    assert_eq!(format!("{r:?}"), "MultiValue([Boolean(true), Nil, Nil])");
    units.apply(&AnyMessage::ActivePublicEventState(ActivePublicEventState { public_event_id: 10, active: false }));
    let names: Vec<_> = units.drain_ui_events().into_iter().map(|e| e.name).collect();
    assert_eq!(names, ["PublicEventCleared"]);
    let r = rt.eval("t", "return next(require('PublicEventsLib').GetActivePublicEventList())").unwrap();
    assert_eq!(format!("{r:?}"), "MultiValue([Nil])");
}

#[test]
fn objectives_are_empty_for_an_event_not_joined() {
    use openstar_lua::public_event::LuaPublicEvent;
    use openstar_lua::UnitState;
    let (rt, units) = runtime();
    rt.lua().globals().set("E", LuaPublicEvent(667)).unwrap();
    // No player: empty.
    assert_eq!(format!("{:?}", rt.eval("t", "return #E:GetObjectives()").unwrap()), "MultiValue([Integer(0)])");
    units.insert(1, UnitState::default());
    units.set_player(Some(1));
    assert_eq!(format!("{:?}", rt.eval("t", "return #E:GetObjectives()").unwrap()), "MultiValue([Integer(0)])");
    // Joined with no objectives: still empty.
    let join = PublicEventJoin { public_event_id: 667, joined_team_id: 1, ..Default::default() };
    units.apply(&AnyMessage::PublicEventJoin(join));
    assert_eq!(format!("{:?}", rt.eval("t", "return #E:GetObjectives()").unwrap()), "MultiValue([Integer(0)])");
}

#[test]
fn event_type_of_any_row_and_live_stats_of_joined_pvp_events() {
    use openstar_lua::public_event::{LuaPublicEvent, PublicEventTables};
    use openstar_lua::UnitState;
    // World event, dungeon, Warplot, Sabotage, the first adventure, arena.
    let types = [(1, 0), (667, 1), (253, 2), (246, 6), (53, 7), (205, 10)];
    let tables = PublicEventTables { types: types.into(), ..Default::default() };
    let units = Rc::new(Units::new(Formulas::from_rows([])).with_public_event_tables(tables));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    let read = |id: u32| {
        rt.lua().globals().set("E", LuaPublicEvent(id)).unwrap();
        format!("{:?}", rt.eval("t", "return E:GetEventType(), E:HasLiveStats()").unwrap())
    };
    // No player.
    assert_eq!(read(253), "MultiValue([Nil, Boolean(false)])");
    units.insert(1, UnitState::default());
    units.set_player(Some(1));
    // Not joined: the type is known, the live stats are not there. No row: no type.
    assert_eq!(read(253), "MultiValue([Integer(2), Boolean(false)])");
    assert_eq!(read(9), "MultiValue([Nil, Boolean(false)])");
    for (id, kind) in types {
        let join = PublicEventJoin { public_event_id: id as u16, joined_team_id: 1, ..Default::default() };
        units.apply(&AnyMessage::PublicEventJoin(join));
        let live = matches!(id, 253 | 246 | 205);
        assert_eq!(read(id), format!("MultiValue([Integer({kind}), Boolean({live})])"));
    }
}

#[test]
fn map_regions_are_the_hexes_around_the_events_location() {
    use openstar_lua::path_episode::{PathData, WorldLocation};
    use openstar_lua::openstar_wire::{PublicEventObjectiveEntry, PublicEventObjectiveRegionUpdate, PublicEventRegionPair};
    use openstar_lua::public_event::{LuaPublicEvent, LuaPublicEventObjective, PublicEventObjectiveRow, PublicEventTables};
    use openstar_lua::{GameInfo, GameLib, UnitState};
    // The centre of hex (683, 591), as in the path missions' test.
    let (x, z) = (683.0 * 48.0 - 32768.0, 1183.0f32 * 32.0 * 0.866_025_4 - 32768.0);
    let loc = |world: u32, phases: u32| WorldLocation { radius: 1.0, position: [x, 5.0, z], world, phases, zone: 0, max_vertical: 0.0 };
    let mut data = PathData::default();
    data.world_locations.insert(501, loc(7, 1));
    data.world_locations.insert(502, loc(8, 1));
    data.world_locations.insert(503, loc(7, 2));
    // 10 is at 501; 11 in another world; 12 out of the player's phases; 13 has no location.
    let tables = PublicEventTables {
        events: [(10, false), (11, false), (12, false), (13, false)].into(),
        locations: [(10, 501), (11, 502), (12, 503)].into(),
        objectives: [(90, PublicEventObjectiveRow { event: 13, location: 501, ..Default::default() })].into(),
        ..Default::default()
    };
    let units =
        Rc::new(Units::new(Formulas::from_rows([])).with_path_data(data).with_public_event_tables(tables));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(PublicEventLib).unwrap();
    let info = Rc::new(GameInfo::default());
    info.world_id.set(7);
    rt.register(GameLib::new(Rc::clone(&info))).unwrap();
    let get = |id: u32| {
        rt.lua().globals().set("E", LuaPublicEvent(id)).unwrap();
        let r = rt
            .eval(
                "t",
                "local r = E:GetMapRegions() local out = { #r } \
                 for _, g in ipairs(r) do local h = {} for _, v in ipairs(g.tHexes) do h[#h + 1] = v.x .. ',' .. v.y end \
                 out[#out + 1] = table.concat(h, ' ') .. ' @' .. g.tIndicator.y end \
                 return table.concat(out, ' | ')",
            )
            .map(|v| format!("{v:?}"));
        r.map_err(|e| e.to_string())
    };
    // No player: empty.
    assert_eq!(get(10).unwrap(), "MultiValue([String(\"0\")])");
    units.insert(1, UnitState::default());
    units.set_player(Some(1));
    assert_eq!(get(10).unwrap(), "MultiValue([String(\"1 | 683,591 @5\")])");
    for id in [11, 12, 13] {
        assert_eq!(get(id).unwrap(), "MultiValue([String(\"0\")])", "event {id}");
    }
    // Joined: the server's locations join the row's.
    let region = |hex_group_id| PublicEventRegionPair { world_zone_id: 0, hex_group_id };
    let objective = PublicEventObjectiveEntry {
        objective_id: 90,
        location_ids: vec![501],
        regions: vec![region(501), region(502)],
        ..Default::default()
    };
    let join = PublicEventJoin {
        public_event_id: 13,
        joined_team_id: 1,
        location_ids: vec![501, 502],
        objectives: vec![objective],
        ..Default::default()
    };
    units.apply(&AnyMessage::PublicEventJoin(join));
    assert_eq!(get(13).unwrap(), "MultiValue([String(\"1 | 683,591 @5\")])");
    // An objective's: its row's, the server's, though it is the same, and those with a socket (0x0138).
    rt.lua().globals().set("O", LuaPublicEventObjective(90)).unwrap();
    let count = || rt.lua().load("return #O:GetMapRegions()").eval::<u32>().unwrap();
    assert_eq!(count(), 3);
    units.drain_ui_events();
    for (op, id, left, told) in [
        (3, 501, 2, "PublicEventObjectiveLocationRemoved"),
        (3, 501, 2, ""),
        (2, 501, 3, "PublicEventObjectiveLocationAdded"),
        (2, 501, 3, ""),
    ] {
        let m = PublicEventObjectiveRegionUpdate { objective_id: 90, op, region: region(id) };
        units.apply(&AnyMessage::PublicEventObjectiveRegionUpdate(m));
        assert_eq!(count(), left);
        assert_eq!(units.drain_ui_events().first().map_or("", |e| e.name), told);
    }
}

#[test]
fn an_event_is_active_while_joined() {
    use openstar_lua::public_event::LuaPublicEvent;
    use openstar_lua::UnitState;
    let (rt, units) = runtime();
    rt.lua().globals().set("E", LuaPublicEvent(667)).unwrap();
    let active = || format!("{:?}", rt.eval("t", "return E:IsActive()").unwrap());
    let join = PublicEventJoin { public_event_id: 667, joined_team_id: 1, ..Default::default() };
    units.apply(&AnyMessage::PublicEventJoin(join));
    // No player: false.
    assert_eq!(active(), "MultiValue([Boolean(false)])");
    units.insert(1, UnitState::default());
    units.set_player(Some(1));
    assert_eq!(active(), "MultiValue([Boolean(true)])");
    units.apply(&AnyMessage::PublicEventLeave(PublicEventLeave { public_event_id: 667, reason: 0 }));
    assert_eq!(active(), "MultiValue([Boolean(false)])");
}

mod votes {
    use super::*;
    use openstar_lua::openstar_wire::{
        PublicEventVoteEnd, PublicEventVoteStart, PublicEventVoteSync, PublicEventVoteTallied, PublicEventVoteTally,
    };
    use openstar_lua::public_event::{PublicEventTables, VoteRow};
    use openstar_lua::ClientRequest;

    fn runtime() -> (LuaRuntime, Rc<Units>) {
        let row = VoteRow {
            title: "Pick".into(),
            description: "Which way".into(),
            options: ["Go left".into(), "".into(), "Go right".into(), "".into(), "".into()],
            labels: [Some("Left".into()), None, None, None, None],
            duration_ms: 30000,
            sprite: String::new(),
        };
        let tables = PublicEventTables { votes: [(7, row)].into(), ..Default::default() };
        let units = Rc::new(Units::new(Formulas::from_rows([])).with_public_event_tables(tables));
        let mut rt = LuaRuntime::new().unwrap();
        rt.attach_units(Rc::clone(&units));
        rt.register(PublicEventLib).unwrap();
        (rt, units)
    }

    fn names(units: &Units) -> Vec<String> {
        units.drain_ui_events().into_iter().map(|e| e.name.to_string()).collect()
    }

    const ACTIVE: &str = "require 'PublicEvent' local v = PublicEvent.GetActiveVote() if not v then return nil end \
        local o = {} for _, x in ipairs(v.arOptions) do \
        o[#o + 1] = x.nChoice .. ':' .. x.strChoiceDescription .. ':' .. tostring(x.strLabel) .. ':' .. x.nTally end \
        return v.strTitle, v.strDescription, v.fTimeRemaining, table.concat(o, ',')";

    #[test]
    fn a_started_vote_is_active_and_votable() {
        let (rt, units) = runtime();
        assert_eq!(format!("{:?}", rt.eval("t", ACTIVE).unwrap()), "MultiValue([Nil])");
        units.set_clock(1000);
        let start = PublicEventVoteStart { public_event_id: 3, vote_id: 7, vote_context_id: 9 };
        units.apply(&AnyMessage::PublicEventVoteStart(start.clone()));
        // A second start for the same vote is ignored; a row the table lacks adds nothing.
        units.apply(&AnyMessage::PublicEventVoteStart(start));
        units.apply(&AnyMessage::PublicEventVoteStart(PublicEventVoteStart { vote_id: 8, ..Default::default() }));
        assert_eq!(names(&units), ["PublicEventInitiateVote"]);
        units.set_clock(11000);
        let r = rt.eval("t", ACTIVE).unwrap();
        assert_eq!(
            format!("{r:?}"),
            "MultiValue([String(\"Pick\"), String(\"Which way\"), Integer(20), \
             String(\"0:Go left:Left:0,2:Go right:nil:0\")])"
        );
        assert_eq!(format!("{:?}", rt.eval("t", "return PublicEvent.CanVote()").unwrap()), "MultiValue([Boolean(true)])");

        // Choice 1 has no description: nothing is sent and the vote stays votable.
        rt.eval("t", "PublicEvent.CastVote(1)").unwrap();
        assert!(units.drain_requests().is_empty());
        rt.eval("t", "PublicEvent.CastVote(2)").unwrap();
        let sent = units.drain_requests();
        assert!(matches!(
            sent.as_slice(),
            [ClientRequest::PublicEventCastVote(m)]
                if (m.public_event_id, m.vote_id, m.vote_context_id, m.choice_index) == (3, 7, 9, 2)
        ));
        assert_eq!(format!("{:?}", rt.eval("t", "return PublicEvent.CanVote()").unwrap()), "MultiValue([Boolean(false)])");
    }

    #[test]
    fn tallies_and_the_end_fire_for_the_front_vote() {
        let (rt, units) = runtime();
        units.set_clock(50000);
        let sync = PublicEventVoteSync {
            public_event_id: 3,
            vote_id: 7,
            vote_context_id: 9,
            tallies: vec![
                PublicEventVoteTally { choice_index: 2, vote_count: 4 },
                PublicEventVoteTally { choice_index: 2, vote_count: 9 },
            ],
            can_vote: false,
            elapsed_time_ms: 25000,
        };
        units.apply(&AnyMessage::PublicEventVoteSync(sync));
        assert_eq!(names(&units), ["PublicEventInitiateVote"]);
        assert!(!units.public_event_votes()[0].can_vote);
        let tallied = PublicEventVoteTallied { public_event_id: 3, vote_id: 7, choice_index: 2 };
        units.apply(&AnyMessage::PublicEventVoteTallied(tallied.clone()));
        // A tally for a vote not listed changes nothing and fires nothing.
        units.apply(&AnyMessage::PublicEventVoteTallied(PublicEventVoteTallied { public_event_id: 4, ..tallied }));
        assert_eq!(names(&units), ["PublicEventVoteTallied"]);
        let r = rt.eval("t", ACTIVE).unwrap();
        assert!(format!("{r:?}").contains("Integer(5), String(\"0:Go left:Left:0,2:Go right:nil:5\")"), "{r:?}");

        units.apply(&AnyMessage::PublicEventVoteEnd(PublicEventVoteEnd { public_event_id: 3, vote_id: 7, winning_choice: 2 }));
        let events = units.drain_ui_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].name, "PublicEventVoteEnded");
        assert!(units.public_event_votes().is_empty());
        assert_eq!(format!("{:?}", rt.eval("t", ACTIVE).unwrap()), "MultiValue([Nil])");
    }
}

#[test]
fn an_objectives_counts_go_by_its_type() {
    use openstar_lua::openstar_wire::{PublicEventAuxValueUpdate, PublicEventObjectiveEntry, PublicEventObjectiveState};
    use openstar_lua::public_event::{PublicEventObjectiveRow, PublicEventTables};
    // The counts of an objective of `kind` with 40 in its row, when the server tells `count` of `required` and `ratio`.
    let counts = |row: PublicEventObjectiveRow, (count, required_count, progress_ratio): (u32, u32, f32)| {
        let row = PublicEventObjectiveRow { event: 5, count: 40, team: 1, ..row };
        let tables = PublicEventTables { objectives: [(50, row)].into(), ..Default::default() };
        let units = Units::new(Formulas::from_rows([])).with_public_event_tables(tables);
        units.set_clock(10_000);
        let state = PublicEventObjectiveState { status: 1, count, required_count, progress_ratio, ..Default::default() };
        let entry = PublicEventObjectiveEntry { objective_id: 50, state, elapsed_time_ms: 3_000, ..Default::default() };
        let join = PublicEventJoin { public_event_id: 5, joined_team_id: 1, objectives: vec![entry], ..Default::default() };
        units.apply(&AnyMessage::PublicEventJoin(join));
        let size = PublicEventAuxValueUpdate { public_event_id: 5, joined_team_participant_count: 3 };
        units.apply(&AnyMessage::PublicEventAuxValueUpdate(size));
        units.set_clock(12_500);
        units.event_objective_counts(50).unwrap()
    };
    let kind = |kind| PublicEventObjectiveRow { kind, ..Default::default() };
    assert_eq!(counts(kind(0), (7, 0, 0.0)), (7, 40));
    assert_eq!(counts(kind(0), (7, 9, 0.0)), (7, 9));
    // A checklist's count is a mask, and the server's number counts only with something done.
    assert_eq!(counts(kind(4), (0b1011, 9, 0.0)), (3, 9));
    assert_eq!(counts(kind(18), (0, 9, 0.0)), (0, 40));
    // A turnstile takes so many of each in the team.
    assert_eq!(counts(kind(19), (2, 0, 0.0)), (2, 120));
    assert_eq!(counts(kind(13), (0, 60_000, 0.0)), (5, 60));
    assert_eq!(counts(kind(27), (2_500, 9_000, 0.0)), (2, 9));
    assert_eq!(counts(kind(30), (0, 0, 0.5)), (50, 0));
    assert_eq!(counts(kind(25), (12, 0, 0.0)), (12, 0));
    // As a percentage, and with a health bar, which only some types have.
    assert_eq!(counts(PublicEventObjectiveRow { flags: 0x4000, ..kind(5) }, (10, 0, 0.0)), (25, 100));
    assert_eq!(counts(PublicEventObjectiveRow { type_flags: 2, ..kind(20) }, (10, 0, 0.0)), (25, 100));
    assert_eq!(counts(PublicEventObjectiveRow { type_flags: 2, ..kind(0) }, (10, 0, 0.0)), (10, 40));
}

mod joined {
    use super::*;
    use openstar_lua::live_event::{LiveEventRow, LiveEventTables};
    use openstar_lua::openstar_wire::{
        PublicEventLocationUpdate, PublicEventObjectiveEntry, PublicEventObjectiveStartNotify,
        PublicEventObjectiveState, PublicEventObjectiveStateUpdate, PublicEventSelfStatsUpdate,
        PublicEventSingleStatUpdate, PublicEventStatSet, PublicEventTimerUpdate,
    };
    use openstar_lua::public_event::{ObjectiveText, PublicEventObjectiveRow, PublicEventTables};
    use openstar_lua::UnitState;

    /// Event 5 (timed, medals on Normal) with: 50 a counted main objective, 51 always hidden, 52 hidden while busy and
    /// timed, 53 a counter of a live event that raises no updates, 54 an inactive one.
    fn event() -> (LuaRuntime, Rc<Units>) {
        let row = PublicEventObjectiveRow { event: 5, team: 1, count: 12, ..Default::default() };
        let objectives = [
            (50, PublicEventObjectiveRow { display_order: 2, category: 1, ..row }),
            (51, PublicEventObjectiveRow { flags: 0x200, ..row }),
            (52, PublicEventObjectiveRow { flags: 0x800, failure_time_ms: 60_000, ..row }),
            (53, PublicEventObjectiveRow { live_event: 9, ..row }),
            (54, row),
        ];
        let text = |short: &str, join: &str, start: &str| ObjectiveText {
            short: short.to_string(),
            other_short: "other".to_string(),
            join: join.to_string(),
            start: start.to_string(),
            ..Default::default()
        };
        let tables = PublicEventTables {
            names: [(5, "Hold".to_string())].into(),
            events: [(5, false)].into(),
            flags: [(5, 0x1000)].into(),
            failure_times: [(5, 90_000)].into(),
            objectives: objectives.into(),
            objective_texts: [(50, text("Free them", "Joined", "")), (54, text("Later", "Joined", "Go"))].into(),
            ..Default::default()
        };
        let live = LiveEventRow { flags: 0x8, max_value: 100, ..Default::default() };
        let live = LiveEventTables { rows: [(9, live)].into() };
        let units = Units::new(Formulas::from_rows([])).with_public_event_tables(tables).with_live_event_tables(live);
        let units = Rc::new(units);
        let mut rt = LuaRuntime::new().unwrap();
        rt.attach_units(Rc::clone(&units));
        rt.register(PublicEventLib).unwrap();
        units.insert(1, UnitState { name: "Me".to_string(), ..Default::default() });
        units.set_player(Some(1));
        units.set_clock(10_000);
        units.drain_ui_events();
        (rt, units)
    }

    fn entry(objective_id: u16, status: u32, count: u32, is_busy: bool) -> PublicEventObjectiveEntry {
        let state = PublicEventObjectiveState { status, count, ..Default::default() };
        PublicEventObjectiveEntry { objective_id, state, is_busy, elapsed_time_ms: 1_000, ..Default::default() }
    }

    fn join(units: &Units) {
        units.apply(&AnyMessage::PublicEventJoin(PublicEventJoin {
            public_event_id: 5,
            joined_team_id: 1,
            elapsed_time_ms: 4_000,
            objectives: vec![
                entry(50, 1, 3, false),
                entry(51, 1, 0, false),
                entry(52, 1, 0, false),
                entry(53, 1, 0, false),
                entry(54, 0, 0, false),
            ],
            reward_type: 1,
            reward_thresholds: [1500, 6000, 7600],
            ..Default::default()
        }));
    }

    fn names(units: &Units) -> Vec<&'static str> {
        units.drain_ui_events().into_iter().map(|e| e.name).collect()
    }

    fn lua(rt: &LuaRuntime, code: &str) -> String {
        let code = format!("require 'PublicEvent' local e = PublicEvent.GetActiveEvents()[1] {code}");
        let values = rt.eval("t", &code).unwrap();
        let text = |v: &openstar_lua::mlua::Value| v.to_string().unwrap();
        values.iter().map(text).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn joining_lists_the_event_and_its_shown_objectives() {
        let (rt, units) = event();
        join(&units);
        // Only the active objective with a banner raises the joined message.
        assert_eq!(names(&units), ["PublicEventStart", "PublicEventObjectiveJoinedMessage"]);
        units.set_clock(12_500);
        let event = "return e:GetName(), e:IsActive(), e:GetElapsedTime(), e:GetTotalTime()";
        assert_eq!(lua(&rt, event), "Hold true 6500 90000");
        let ids = "local out = {} for _, o in ipairs(e:GetObjectives()) do out[#out + 1] = o:GetObjectiveId() end \
                   return table.concat(out, ',')";
        assert_eq!(lua(&rt, ids), "50,52,53,54");
        let objective = "local o = e:GetObjective(50) return o:GetStatus(), o:GetCount(), o:GetRequiredCount(), \
                         o:GetShortDescription(), o:GetCategory(), o:GetDisplayOrder(), o:IsHidden(), \
                         e:GetObjective(51):IsHidden(), e:GetObjective(99)";
        assert_eq!(lua(&rt, objective), "1 3 12 Free them 1 2 false true nil");
        // Medals show for the row's difficulty only; before 0x00F1 there is none.
        let medals = "return e:ShouldShowMedalsUI(), e:GetRewardType(), e:GetRewardThreshold(0), \
                      e:GetRewardThreshold(1), e:GetRewardThreshold(3)";
        assert_eq!(lua(&rt, medals), "false 1 0 1500 7600");
        units.world_settings(&Default::default());
        assert_eq!(lua(&rt, "return e:ShouldShowMedalsUI()"), "true");
    }

    #[test]
    fn objective_updates_and_their_timers() {
        let (rt, units) = event();
        join(&units);
        units.drain_ui_events();
        let timed = "local o = e:GetObjective(52) return o:GetElapsedTime(), o:GetTotalTime(), o:IsBusy(), o:IsHidden()";
        units.set_clock(12_000);
        assert_eq!(lua(&rt, timed), "3000 60000 false false");
        // Busy, it is hidden and its time stands.
        units.apply(&AnyMessage::PublicEventObjectiveSnapshot(
            openstar_lua::openstar_wire::PublicEventObjectiveSnapshot { objective: entry(52, 1, 0, true) },
        ));
        assert_eq!(names(&units), ["PublicEventObjectiveUpdate"]);
        units.set_clock(20_000);
        assert_eq!(lua(&rt, timed), "1000 60000 true true");
        // So does it while the event's clock is stopped, and with it the event's time.
        units.apply(&AnyMessage::PublicEventObjectiveSnapshot(
            openstar_lua::openstar_wire::PublicEventObjectiveSnapshot { objective: entry(52, 1, 0, false) },
        ));
        let paused = PublicEventTimerUpdate { public_event_id: 5, elapsed_time_ms: 9_000, timer_paused: true };
        units.apply(&AnyMessage::PublicEventTimerUpdate(paused));
        assert_eq!(names(&units), ["PublicEventObjectiveUpdate", "PublicEventUpdate"]);
        units.set_clock(30_000);
        assert_eq!(lua(&rt, timed), "1000 60000 true true");
        assert_eq!(lua(&rt, "return e:GetElapsedTime()"), "9000");
        // Done, it stops where it was.
        let state = |objective_id| {
            let state = PublicEventObjectiveState { status: 2, count: 12, ..Default::default() };
            AnyMessage::PublicEventObjectiveStateUpdate(PublicEventObjectiveStateUpdate { objective_id, state })
        };
        units.apply(&state(50));
        units.apply(&state(53));
        // The live event's counter is silent.
        assert_eq!(names(&units), ["PublicEventObjectiveUpdate"]);
        let done = "local o = e:GetObjective(50) return o:GetStatus(), o:GetCount()";
        assert_eq!(lua(&rt, done), "2 12");
        // A start banner only for a row with its text.
        for objective_id in [50, 54] {
            let start = PublicEventObjectiveStartNotify { objective_id };
            units.apply(&AnyMessage::PublicEventObjectiveStartNotify(start));
        }
        assert_eq!(names(&units), ["PublicEventObjectiveStartMessage"]);
    }

    #[test]
    fn joining_tells_of_each_location_and_texts_may_be_missing() {
        let (rt, units) = event();
        let join = PublicEventJoin { public_event_id: 5, joined_team_id: 1, location_ids: vec![700, 701], ..Default::default() };
        units.apply(&AnyMessage::PublicEventJoin(join));
        assert_eq!(names(&units), ["PublicEventLocationAdded", "PublicEventLocationAdded", "PublicEventStart"]);
        // 50 has a join banner and no start banner; the event has no end text.
        rt.lua().globals().set("O", openstar_lua::public_event::LuaPublicEventObjective(50)).unwrap();
        let banners = "return O:GetJoinMessage(), tostring(O:GetStartMessage()), tostring(e:GetEndMessage())";
        assert_eq!(lua(&rt, banners), "Joined nil nil");
    }

    #[test]
    fn locations_and_stats() {
        let (rt, units) = event();
        join(&units);
        units.drain_ui_events();
        let add = |target_id, op| {
            let m = PublicEventLocationUpdate { target_id, op, world_location_id: 700 };
            AnyMessage::PublicEventLocationUpdate(m)
        };
        units.apply(&add(5, 0));
        units.apply(&add(5, 0));
        units.apply(&add(50, 2));
        units.apply(&add(50, 3));
        let expected = ["PublicEventLocationAdded", "PublicEventObjectiveLocationAdded", "PublicEventObjectiveLocationRemoved"];
        assert_eq!(names(&units), expected);
        // Damage (bit 0), deaths (bit 4) and the medal points (bit 13).
        let set = PublicEventStatSet { stat_bitmask: 0x2011, values: vec![900, 2, 375] };
        let stats = PublicEventSelfStatsUpdate { public_event_id: 5, stats: set };
        units.apply(&AnyMessage::PublicEventSelfStatsUpdate(stats));
        let one = PublicEventSingleStatUpdate { public_event_id: 5, stat_enum: 13, value: 500 };
        units.apply(&AnyMessage::PublicEventSingleStatUpdate(one));
        assert_eq!(names(&units), ["PublicEventStatsUpdate", "PublicEventStatsUpdate"]);
        let mine = "local s = e:GetMyStats() return e:GetStat(13), e:GetStat(4), s.nDamage, s.nDeaths, s.strPlayerName, \
                    #s.arCustomStats";
        assert_eq!(lua(&rt, mine), "500 2 900 2 Me 0");
    }

    #[test]
    fn leaving_after_the_world_change_still_tells_the_addons() {
        let (rt, units) = event();
        join(&units);
        units.change_world(990);
        assert!(units.public_events().is_empty());
        units.drain_ui_events();
        let leave = AnyMessage::PublicEventLeave(PublicEventLeave { public_event_id: 5, reason: 0 });
        units.apply(&leave);
        assert_eq!(names(&units), ["PublicEventLeave"]);
        assert_eq!(format!("{:?}", rt.eval("t", COUNT).unwrap()), "MultiValue([Integer(0)])");
    }
}
