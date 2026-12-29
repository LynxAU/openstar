//! The in-game globals: the ones built follow their natives, the others name the native they stand for.

use std::rc::Rc;

use openstar_lua::ingame::install_ingame_globals;
use openstar_lua::openstar_rules::formula::Formulas;
use openstar_lua::{LuaRuntime, Units};

fn runtime() -> LuaRuntime {
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::new(Units::new(Formulas::default())));
    install_ingame_globals(rt.lua()).unwrap();
    rt
}

fn eval(rt: &LuaRuntime, code: &str) -> Vec<String> {
    rt.eval("t", code).unwrap().iter().map(|v| format!("{v:?}")).collect()
}

#[test]
fn every_global_is_installed() {
    let rt = runtime();
    assert_eq!(
        eval(&rt, "return type(Print), type(GetMapTrackedUnitData), type(Event_CancelCommunityRegistration)"),
        ["String(\"function\")", "String(\"function\")", "String(\"function\")"]
    );
}

#[test]
fn event_fire_generic_event_reaches_handlers_with_its_arguments() {
    let rt = runtime();
    assert_eq!(
        eval(
            &rt,
            "Got = nil Obj = {} function Obj:OnPing(a, b) Got = a .. b end \
             Apollo.RegisterEventHandler('Ping', 'OnPing', Obj) \
             Event_FireGenericEvent('Ping', 'x', 'y') return Got"
        ),
        ["String(\"xy\")"]
    );
}

#[test]
fn the_simple_globals_answer_as_the_client_does() {
    let rt = runtime();
    assert_eq!(
        eval(
            &rt,
            "return IsInGame(), IsGameValid(), IsDemo(), GetDemoType(), select('#', GetUnit(42)), \
             select('#', GetMouseOverUnit()), String_GetWeaselString('$1n has $2c', 'Bob', 3)"
        ),
        [
            "Boolean(true)",
            "Boolean(true)",
            "Boolean(false)",
            "Integer(0)",
            "Integer(0)",
            "Integer(0)",
            "String(\"Bob has 3\")"
        ]
    );
}

#[test]
fn an_unbuilt_global_names_its_native() {
    let rt = runtime();
    let out = eval(&rt, "local ok, err = pcall(SetQuestItem) return ok, err");
    assert_eq!(out[0], "Boolean(false)");
    assert!(out[1].contains("_G.SetQuestItem is not implemented (client "), "{}", out[1]);
}

#[test]
fn the_constant_globals_answer() {
    let rt = runtime();
    assert_eq!(
        eval(&rt, "return GetResolutionCount(), GetNthResolution(0), GetNthResolution(2), GetNthResolution(3), GetDemoTimeRemaining()"),
        ["Integer(3)", r#"String("1024x768")"#, r#"String("1600x1200")"#, r#"String("Invalid Resolution")"#, "Integer(0)"]
    );
    assert_eq!(eval(&rt, "return select('#', GetItemInfo(1))"), ["Integer(0)"]);
}

#[test]
fn a_levels_colour_is_its_con_to_the_player() {
    use openstar_lua::quest_log::{LevelDifferentialRow, QuestData};
    let row = |id: u32| LevelDifferentialRow { id, value: id as i32 - 5, quest_xp: 1.0 };
    let quests = QuestData { level_differentials: (1..=9).map(row).collect(), ..Default::default() };
    let units = Units::new(Formulas::default()).with_quest_data(quests);
    units.insert(1, openstar_lua::UnitState { level: 20, ..Default::default() });
    units.set_player(Some(1));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::new(units));
    install_ingame_globals(rt.lua()).unwrap();
    assert_eq!(
        eval(&rt, "return GetConColor(1), GetConColor(20), GetConColor(23), GetConColor(50)"),
        [r#"String("ffb0b0b0")"#, r#"String("ffffffff")"#, r#"String("ffff0000")"#, r#"String("ff8D38C9")"#]
    );
}

/// A runtime recording each event of `names` as "name(first argument)" in the global `Log`.
fn recording(units: Units, names: &[&str]) -> (LuaRuntime, Rc<Units>) {
    let units = Rc::new(units);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    install_ingame_globals(rt.lua()).unwrap();
    rt.eval("t", "Log = {} Obj = {}").unwrap();
    for name in names {
        let on = format!(
            "function Obj:On{name}(a) Log[#Log + 1] = '{name}(' .. tostring(a) .. ')' end \
             Apollo.RegisterEventHandler('{name}', 'On{name}', Obj)"
        );
        rt.eval("t", &on).unwrap();
    }
    (rt, units)
}

#[test]
fn the_window_globals_fire_their_event() {
    let (rt, units) = recording(Units::new(Formulas::default()), &["HideQuestLog", "ShowQuestLog", "HideBank", "ShowInventory"]);
    let code = "Event_HideQuestLog() Event_ShowQuestLog(12) Event_ShowQuestLog() Event_CloseBankWindow() \
                ShowInventory(true) ShowInventory() ToggleCharacterWindow() return table.concat(Log, ' ')";
    let want = "HideQuestLog(nil) ShowQuestLog(12) ShowQuestLog(0) HideBank(nil) ShowInventory(true) ShowInventory(false)";
    assert_eq!(eval(&rt, code), [format!("String({want:?})")]);
    // No bank was open to end.
    assert!(units.drain_requests().is_empty());
}

#[test]
fn a_communicator_message_goes_to_the_datachron_channel_in_the_creatures_name() {
    use openstar_lua::chat::ChatChannelRow;
    use openstar_lua::EventArg;
    let row = ChatChannelRow { id: 0x17, flags: 0x8, name: "Datachron".into(), ..Default::default() };
    let units = Units::new(Formulas::default())
        .with_chat_channels(vec![row])
        .with_creature_names([(500, "Dorian Walker".to_string())].into());
    let (rt, units) = recording(units, &[]);
    units.drain_ui_events();
    // An empty text and a creature without a row post nothing.
    rt.eval("t", "Chat_PostDatachronMsg(500, '') Chat_PostDatachronMsg(501, 'x') Chat_PostDatachronMsg(500, 'Look alive!')").unwrap();
    let lines = units.drain_ui_events();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].args[0], EventArg::ChatChannel(0x17, 0));
    assert_eq!(lines[0].args[1].get("strSender"), Some(&EventArg::Str("Dorian Walker".into())));
}

#[test]
fn the_globals_that_only_answer() {
    let rt = runtime();
    assert_eq!(
        eval(
            &rt,
            "Opened = 0 E = {} function E:On() Opened = Opened + 1 end Apollo.RegisterEventHandler('ToggleErrorDialog', 'On', E) \
             ReportError() RechargeItemVendor(3) Interaction_Result(1) \
             return Opened, IsRechargeVendor(), IsInVehicle(), GetResolutionCount(), String_GetString(5)"
        ),
        ["Integer(1)", "Boolean(false)", "Boolean(false)", "Integer(3)", "String(\"\")"]
    );
}
