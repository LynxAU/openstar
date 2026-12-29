//! `/who` (0x0959, 0x095A) and `/played` (0x0693, 0x0694).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{AnyMessage, PlayedTimeResponse, WhoFilterBody, WhoResponse, WhoResponseEntry};
use openstar_lua::player_info::ClassNames;
use openstar_lua::wall_clock::{civil_from_filetime, CivilTime, WallClock};
use openstar_lua::zone::ZoneRow;
use openstar_lua::{ChatSystemLib, ClientRequest, EventArg, LuaRuntime, UnitState, Units};

fn text(id: u32) -> Option<String> {
    let s = match id {
        0x50e7e => "who",
        0x6a9de => "played",
        0x54ea6 => "or",
        0x1b150 => "Soldier",
        0x1b151 => "Settler",
        0x1b152 => "Scientist",
        0x1b153 => "Explorer",
        0x6aa15 => "$1n was created on $2n.",
        0x6a9ef => "Total: $1c days, $2c hours, $3c minutes, $4c seconds.",
        0x6aa12 => "Level: $1c days, $2c hours, $3c minutes, $4c seconds.",
        0x6acbd => "Session: $1c hours, $2c minutes, $3c seconds.",
        0x5b86d => "level",
        0x5b86c => "race",
        0x5b86b => "path",
        0x5b86a => "class",
        0x5b869 => "zone",
        0x5b868 => "guild",
        0x5b867 => "player",
        0xbbf5f => "faction",
        0x20dbc => "Dominion",
        0x72132 => "Exile",
        5 => "Warrior",
        6 => "Chua",
        _ => return None,
    };
    Some(s.to_string())
}

/// 2026-01-02 03:04:05 UTC, for a host seven hours behind.
const NOW: u64 = 134_118_830_450_000_000;

#[derive(Debug)]
struct Clock;

impl WallClock for Clock {
    fn local_now(&self) -> CivilTime {
        civil_from_filetime(NOW - 7 * 3600 * 10_000_000).unwrap()
    }
    fn utc_now(&self) -> u64 {
        NOW
    }
    fn format_time(&self, t: &CivilTime) -> Option<String> {
        Some(format!("{:02}h{:02}", t.hour, t.minute))
    }
    fn format_date(&self, t: &CivilTime) -> Option<String> {
        Some(format!("{}.{}.{}", t.day, t.month, t.year))
    }
}

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let zone = |name: &str, parent| ZoneRow { name: name.into(), parent, ..Default::default() };
    let units = Units::new(Formulas::from_rows([]))
        .with_chat_text_opt(Some(Arc::new(text)))
        .with_class_names(HashMap::from([(1, ClassNames { name: 5, female: 5 })]))
        .with_race_names(HashMap::from([(13, ClassNames { name: 6, female: 6 })]))
        .with_world_zones(HashMap::from([(1, zone("Algoroc", 0)), (2, zone("Gallow", 1)), (3, zone("", 0))]));
    units.set_wall_clock(Arc::new(Clock));
    units.insert(1, UnitState { name: "Ana".into(), ..Default::default() });
    units.set_player(Some(1));
    let units = Rc::new(units);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(ChatSystemLib).unwrap();
    rt.eval("t", "C = require 'ChatSystemLib'").unwrap();
    units.set_clock(10_000);
    (rt, units)
}

#[test]
fn who_sends_a_filter_per_word() {
    let (rt, units) = runtime();
    rt.eval("t", "C.Command('/who 10-20 warrior or chua settler Gallow bob')").unwrap();
    let sent = units.drain_requests();
    let [ClientRequest::Who(m)] = &sent[..] else { panic!("{sent:?}") };
    assert_eq!(m.or_split_indices, [2]);
    let WhoFilterBody::Level(level) = &m.filters[0].body else { panic!() };
    assert_eq!((level.min_level, level.max_level_exclusive), (10, 21));
    let words: Vec<_> = m.filters[1..]
        .iter()
        .map(|f| match &f.body {
            WhoFilterBody::FreeText(t) => (t.text.to_string_lossy(), t.race_id, t.path_id, t.class_id, t.world_zone_id),
            other => panic!("{other:?}"),
        })
        .collect();
    let word = |s: &str, race, path, class, zone| (s.to_string(), race, path, class, zone);
    assert_eq!(
        words,
        [
            word("warrior", 0, 4, 1, 0),
            word("chua", 13, 4, 0, 0),
            word("settler", 0, 1, 0, 0),
            word("Gallow", 0, 4, 0, 2),
            word("bob", 0, 4, 0, 0)
        ]
    );
    // Once in five seconds.
    rt.eval("t", "C.Command('/who bob')").unwrap();
    assert!(units.drain_requests().is_empty());
    units.set_clock(15_000);
    rt.eval("t", "C.Command('/who bob')").unwrap();
    assert_eq!(units.drain_requests().len(), 1);
}

#[test]
fn a_keyword_says_what_the_next_word_is() {
    let (rt, units) = runtime();
    let line = r#"level 5 Race chua path EXPLORER class warrior zone gallow guild "The Few" player bo faction exile 7-3 0x class"#;
    rt.eval("t", &format!("C.Command([[/who {line}]])")).unwrap();
    let sent = units.drain_requests();
    let [ClientRequest::Who(m)] = &sent[..] else { panic!("{sent:?}") };
    let show = |b: &WhoFilterBody| match b {
        WhoFilterBody::Level(l) => format!("level {} {}", l.min_level, l.max_level_exclusive),
        WhoFilterBody::Race(r) => format!("race {}", r.id),
        WhoFilterBody::Path(p) => format!("path {}", p.path_id),
        WhoFilterBody::Class(c) => format!("class {}", c.id),
        WhoFilterBody::Zone(z) => format!("zone {}", z.world_zone_id),
        WhoFilterBody::Guild(g) => format!("guild {}", g.pattern.to_string_lossy()),
        WhoFilterBody::Player(p) => format!("player {}", p.pattern.to_string_lossy()),
        WhoFilterBody::Faction(f) => format!("faction {}", f.id),
        WhoFilterBody::FreeText(t) => format!("text {}", t.text.to_string_lossy()),
    };
    let shown: Vec<String> = m.filters.iter().map(|f| show(&f.body)).collect();
    assert_eq!(
        shown,
        [
            "level 5 6", "race 13", "path 3", "class 1", "zone 2", "guild The Few", "player bo", "faction 167", "level 7 8",
            "text 0x", "text class"
        ]
    );
}

#[test]
fn the_players_found_have_their_names_and_zones() {
    let (rt, units) = runtime();
    rt.eval("t", "C.Command('/who all')").unwrap();
    units.drain_ui_events();
    let found = |name: &str, zone| WhoResponseEntry {
        name: name.into(),
        level: 12,
        race_id: 13,
        class_id: 1,
        path_id: 2,
        world_zone_id: zone,
        ..Default::default()
    };
    // The last is in a zone without a row.
    let results = vec![found("Bo", 2), found("Cy", 1), found("Di", 9)];
    units.apply(&AnyMessage::WhoResponse(WhoResponse { results, result: 1 }));
    let events = units.drain_ui_events();
    assert_eq!(events[0].name, "WhoResponse");
    let [EventArg::List(list), EventArg::Int(1), EventArg::Str(search)] = &events[0].args[..] else { panic!("{events:?}") };
    assert_eq!((search.as_str(), list.len()), ("all", 2));
    let s = |s: &str| Some(EventArg::Str(s.to_string()));
    let bo = &list[0];
    assert_eq!(bo.get("strName").cloned(), s("Bo"));
    assert_eq!(bo.get("nLevel"), Some(&EventArg::Int(12)));
    assert_eq!([bo.get("strRace").cloned(), bo.get("strClass").cloned(), bo.get("strPath").cloned()], [s("Chua"), s("Warrior"), s("Scientist")]);
    assert_eq!([bo.get("strZone").cloned(), bo.get("strSubZone").cloned()], [s("Algoroc"), s("Gallow")]);
    assert_eq!([list[1].get("strZone").cloned(), list[1].get("strSubZone").cloned()], [s("Algoroc"), s("")]);
}

#[test]
fn played_tells_the_times() {
    let (rt, units) = runtime();
    rt.eval("t", "C.Command('/played')").unwrap();
    assert!(matches!(units.drain_requests()[..], [ClientRequest::PlayedTime(_)]));
    units.drain_ui_events();
    units.apply(&AnyMessage::PlayedTimeResponse(PlayedTimeResponse {
        creation_filetime: NOW,
        session_seconds: 3 * 3600 + 61,
        total_seconds: 2 * 86_400 + 5,
        level_seconds: 7200,
    }));
    let events = units.drain_ui_events();
    let args: Vec<String> = events[0]
        .args
        .iter()
        .map(|a| match a {
            EventArg::Str(s) => s.clone(),
            EventArg::Int(i) => i.to_string(),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(events[0].name, "PlayedTime");
    let at = civil_from_filetime(NOW - 7 * 3600 * 10_000_000).unwrap();
    let date = format!("{}.{}.{} {:02}h{:02}", at.day, at.month, at.year, at.hour, at.minute);
    assert_eq!(
        args,
        [
            format!("Ana was created on {date}."),
            "Total: 2 days, 0 hours, 0 minutes, 5 seconds.".into(),
            "Level: 0 days, 2 hours, 0 minutes, 0 seconds.".into(),
            "Session: 3 hours, 1 minutes, 1 seconds.".into(),
            date,
            "172805".into(),
            "7200".into(),
            "10861".into(),
        ]
    );
}
