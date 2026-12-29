//! The events the server names: 0x0359 with a `LuaEvent.tbl` row, and the bombs of 0x06F5 and 0x06F6.

use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::*;
use openstar_lua::server_event::LuaEventRow;
use openstar_lua::ui_event::EventArg;
use openstar_lua::{UnitState, Units};

fn store() -> Units {
    let row = |name: &str, parameters: &str| LuaEventRow::new(name.to_owned(), parameters.to_owned());
    let events = [
        (64, row("NWADV_ShowUI", "")),
        (90, row("AdvLevianBayUpdatePosition", "iiib")),
        (13, row("StoryPanelDialogShow", "isi")),
        (1, row("Everything", "UoQ")),
    ];
    let units = Units::new(Formulas::from_rows([])).with_lua_events(events.into());
    units.insert(5, UnitState::default());
    units.drain_ui_events();
    units
}

fn fire(units: &Units, lua_event_id: u16, values: Vec<LuaEventValue>) -> Vec<(&'static str, Vec<EventArg>)> {
    let params = values.into_iter().map(|value| LuaEventParam { value }).collect();
    let m = AnyMessage::ServerLuaEvent(ServerLuaEvent { lua_event_id, params });
    // Over the wire and back, as a string is a narrow one there.
    let again = AnyMessage::decode(ServerLuaEvent::OPCODE, &m.encode_payload().unwrap()).unwrap();
    assert_eq!(again, m);
    units.apply(&again);
    units.drain_ui_events().into_iter().map(|e| (e.name, e.args)).collect()
}

fn int(value: u32) -> LuaEventValue {
    LuaEventValue::Int(LuaEventInt { value })
}

#[test]
fn the_server_fires_an_event_by_its_row() {
    let u = store();
    assert_eq!(fire(&u, 64, vec![]), [("NWADV_ShowUI", vec![])]);
    let b = LuaEventValue::Bool(LuaEventBool { value: true });
    let args = vec![EventArg::Int(1), EventArg::Int(-2), EventArg::Int(3), EventArg::Bool(true)];
    let position = fire(&u, 90, vec![int(1), int(-2i32 as u32), int(3), b.clone()]);
    assert_eq!(position, [("AdvLevianBayUpdatePosition", args)]);
    let body = AsciiStringBody::Short(AsciiStringShort { chars: b"Hello".to_vec() });
    let text = LuaEventValue::String(LuaEventString { value: AsciiString { body } });
    let args = vec![EventArg::Int(7), EventArg::Str("Hello".into()), EventArg::Int(8)];
    assert_eq!(fire(&u, 13, vec![int(7), text, int(8)]), [("StoryPanelDialogShow", args)]);
    // Arguments of other types than the row's, or no row.
    assert!(fire(&u, 90, vec![int(1), int(2), int(3)]).is_empty());
    assert!(fire(&u, 90, vec![int(1), int(2), b, int(3)]).is_empty());
    assert!(fire(&u, 65, vec![]).is_empty());
}

#[test]
fn units_items_and_quests_are_told_when_they_are_known() {
    let u = store();
    let values = |unit_id, object_id, quest_id| {
        vec![
            LuaEventValue::Unit(LuaEventUnit { unit_id }),
            LuaEventValue::Object(LuaEventObject { object_id }),
            LuaEventValue::Quest(LuaEventQuest { quest_id }),
        ]
    };
    assert_eq!(fire(&u, 1, values(5, 900, 1)), [("Everything", vec![EventArg::Unit(5), EventArg::Item(900), EventArg::Nil])]);
    assert_eq!(fire(&u, 1, values(6, 0, 0)), [("Everything", vec![EventArg::Nil; 3])]);
}

#[test]
fn bombs_are_carried_and_dropped() {
    let u = store();
    u.apply(&PublicEventBombStatus { team_id: 6, carrier_unit_id: 5, time_ms: 30_000 }.into());
    u.apply(&PublicEventBombDropped { carrier_unit_id: 5, flag: true }.into());
    let events: Vec<_> = u.drain_ui_events().into_iter().map(|e| (e.name, e.args)).collect();
    let status = vec![EventArg::Int(30_000), EventArg::Unit(5), EventArg::Int(6)];
    let dropped = vec![EventArg::Int(5), EventArg::Bool(true)];
    assert_eq!(events, [("PublicEventBombStatus", status), ("PublicEventBombDropped", dropped)]);
}
