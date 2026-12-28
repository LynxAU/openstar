//! The keyset natives (`spec/rules/key-bindings.md` §5): the current keyset, the server's keysets and the requests
//! for them, `GetInputKeySet`, `IsKeyBindable`, `GetInputActionCategories` and `PauseGameActionInput`.

use std::rc::Rc;

use openstar_lua::keybinding::{is_key_bindable, InputAction, InputActionCategory, KeyBindings, KeyTexts};
use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{
    AnyMessage, CharacterInitialize, InputKeySetRequest, KeyBindingSetData, RegisterUnitKind20, RegisterUnitKindBody,
    RegisterWorldUnit, SetCurrentInputKeySet,
};
use openstar_lua::{ClientRequest, GameInfo, GameLib, LuaRuntime, Units};

const MAP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<InputBindings>
    <Input Name="Interact">
        <Key Order="0" Device="Keyboard" Code="33" EventType="Raw" MetaKeys=""/>
    </Input>
</InputBindings>"#;

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let mut b = KeyBindings::from_input_map(MAP, KeyTexts::default()).unwrap();
    b.list = vec![InputAction { id: 5, name: "Interact".into(), category: 2, ..Default::default() }];
    let category = |id, name: &str| InputActionCategory { id, name: name.into() };
    b.categories =
        vec![category(1, ""), category(2, "UI"), category(3, "Movement"), category(9, "Debug"), category(11, "Chat")];
    let units = Rc::new(Units::new(Formulas::from_rows([])).with_key_bindings(b));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    rt.eval(
        "t",
        "require 'GameLib' Updates = 0 Obj = { OnKeyBindingUpdated = function() Updates = Updates + 1 end } \
         Apollo.RegisterEventHandler('KeyBindingUpdated', 'OnKeyBindingUpdated', Obj)",
    )
    .unwrap();
    (rt, units)
}

fn eval(rt: &LuaRuntime, code: &str) -> String {
    format!("{:?}", rt.eval("t", code).unwrap())
}

fn updates(rt: &LuaRuntime) -> String {
    rt.fire_unit_events();
    eval(rt, "return Updates")
}

fn request(owner_id: u64) -> ClientRequest {
    ClientRequest::KeySetRequest(InputKeySetRequest { owner_id })
}

fn delivered(owner_id: u64) -> AnyMessage {
    AnyMessage::KeyBindingSetData(KeyBindingSetData { entries: Vec::new(), key_set_owner_id: owner_id })
}

#[test]
fn character_initialize_sets_the_keyset_and_asks_for_the_account_set() {
    let (rt, units) = runtime();
    // Anything but 3 or 4 becomes 3, whose bindings the server keeps under owner 0.
    units.apply(&AnyMessage::CharacterInitialize(CharacterInitialize { unknown_d0: 7, ..Default::default() }));
    assert_eq!(eval(&rt, "return GameLib.GetCurrInputKeySet()"), "MultiValue([Integer(3)])");
    assert_eq!(units.drain_requests(), [request(0)]);
    // The answer for the current keyset fires KeyBindingUpdated; then the keyset is complete.
    units.apply(&delivered(0));
    assert_eq!(updates(&rt), "MultiValue([Integer(1)])");
    assert_eq!(eval(&rt, "return GameLib.SetCurrInputKeySet(3)"), "MultiValue([Boolean(true)])");
    assert_eq!(units.drain_requests(), [ClientRequest::SetKeySet(SetCurrentInputKeySet { key_set: 3 })]);
}

#[test]
fn the_character_set_is_asked_for_by_the_character_id() {
    let (rt, units) = runtime();
    let body = RegisterUnitKind20 { character_key_08: 77, ..Default::default() };
    let kind_body_08 = RegisterUnitKindBody::PlayerCandidate(body);
    let m = RegisterWorldUnit { unit_id: 0x10, kind_body_08, ..Default::default() };
    units.apply(&AnyMessage::RegisterWorldUnit(m));
    units.set_player(Some(0x10));
    // Not delivered yet: false, a 0x0570 for the character and the 0x0571.
    assert_eq!(eval(&rt, "return GameLib.SetCurrInputKeySet(4)"), "MultiValue([Boolean(false)])");
    assert_eq!(
        units.drain_requests(),
        [request(77), ClientRequest::SetKeySet(SetCurrentInputKeySet { key_set: 4 })]
    );
    assert_eq!(eval(&rt, "return GameLib.GetCurrInputKeySet()"), "MultiValue([Integer(4)])");
    // The account's set does not update the character's keyset.
    units.apply(&delivered(0));
    assert_eq!(updates(&rt), "MultiValue([Integer(0)])");
    units.apply(&delivered(77));
    assert_eq!(updates(&rt), "MultiValue([Integer(1)])");
    // The stock keysets need nothing from the server.
    assert_eq!(eval(&rt, "return GameLib.SetCurrInputKeySet(1)"), "MultiValue([Boolean(true)])");
    assert_eq!(units.drain_requests(), [ClientRequest::SetKeySet(SetCurrentInputKeySet { key_set: 1 })]);
}

#[test]
fn get_input_key_set_lists_the_bindings_or_nothing_while_incomplete() {
    let (rt, units) = runtime();
    assert_eq!(
        eval(&rt, "local t = GameLib.GetInputKeySet(0) return #t, t[1].strAction, t[1].arInputs[1].nCode"),
        r#"MultiValue([Integer(1), String("Interact"), Integer(33)])"#
    );
    assert!(units.drain_requests().is_empty());
    assert_eq!(eval(&rt, "return select('#', GameLib.GetInputKeySet(3))"), "MultiValue([Integer(0)])");
    assert_eq!(units.drain_requests(), [request(0)]);
    // Asking does not change the current keyset.
    assert_eq!(eval(&rt, "return GameLib.GetCurrInputKeySet()"), "MultiValue([Integer(3)])");
}

#[test]
fn modifiers_enter_slash_and_alt_f4_cannot_be_bound() {
    for code in [28, 29, 42, 53, 54, 56, 285, 312] {
        assert!(!is_key_bindable(code, 0), "{code}");
    }
    assert!(!is_key_bindable(62, 4));
    assert!(is_key_bindable(62, 2));
    assert!(is_key_bindable(33, 0));
    assert!(is_key_bindable(57, 0));
    let (rt, _units) = runtime();
    assert_eq!(
        eval(&rt, "return GameLib.IsKeyBindable(42, 0), GameLib.IsKeyBindable(33, 4), GameLib.IsKeyBindable(-1, 0)"),
        "MultiValue([Boolean(false), Boolean(true), Boolean(true)])"
    );
}

#[test]
fn categories_leave_out_1_and_9() {
    let (rt, _units) = runtime();
    assert_eq!(
        eval(
            &rt,
            "local t = GameLib.GetInputActionCategories() \
             return #t, t[1].nCategoryId, t[1].strName, t[2].nCategoryId, t[3].nCategoryId, t[3].strName"
        ),
        r#"MultiValue([Integer(3), Integer(2), String("UI"), Integer(3), Integer(11), String("Chat")])"#
    );
}

#[test]
fn pause_game_action_input_takes_the_argument_s_truth() {
    let (rt, units) = runtime();
    assert!(!units.game_action_input_paused());
    assert_eq!(eval(&rt, "return select('#', GameLib.PauseGameActionInput(true))"), "MultiValue([Integer(0)])");
    assert!(units.game_action_input_paused());
    eval(&rt, "GameLib.PauseGameActionInput()");
    assert!(!units.game_action_input_paused());
    eval(&rt, "GameLib.PauseGameActionInput(0)");
    assert!(units.game_action_input_paused());
}

#[test]
fn the_stun_breakout_actions_have_their_own_lookup_group() {
    let mut b = KeyBindings::from_input_map(MAP, KeyTexts::default()).unwrap();
    b.list = vec![
        InputAction { id: 5, name: "Interact".into(), category: 2, ..Default::default() },
        InputAction { id: 200, name: "StunBreakoutUp".into(), category: 3, ..Default::default() },
    ];
    let units = Rc::new(Units::new(Formulas::from_rows([])).with_key_bindings(b));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    assert_eq!(
        eval(&rt, "require 'GameLib' local t = GameLib.GetKeyBindings() return t[1].iInputKeyLookupGroup, t[2].iInputKeyLookupGroup"),
        "MultiValue([Integer(0), Integer(1)])"
    );
}

/// A keyset's entry takes its columns' conditions (`FUN_1404d7330`): slot 1 answers with the mouse free and slot 2
/// while a mouse look holds it, whatever the base map says of the slot. So a key in one action's "Mouse Look"
/// column and another's "Mouse Pointer" column finds each in its own mode.
#[test]
fn a_keysets_slots_answer_by_column() {
    use openstar_lua::keybinding::CONTEXT_AUTOMATIC_MOUSE_MODE as LOOK;
    use openstar_lua::openstar_wire::KeyBindingEntry;
    const MAP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<InputBindings>
    <Input Name="LimitedActionSet1">
        <Key Order="0" Device="Keyboard" Code="2" EventType="Raw" MetaKeys=""/>
        <Key Order="2" Device="Mouse" Code="0" EventType="Raw" MetaKeys="" AutomaticMouseMode="True"/>
    </Input>
    <Input Name="LimitedActionSet3">
        <Key Order="0" Device="Keyboard" Code="4" EventType="Raw" MetaKeys=""/>
    </Input>
</InputBindings>"#;
    let mut b = KeyBindings::from_input_map(MAP, KeyTexts::default()).unwrap();
    b.list = vec![
        InputAction { id: 100, name: "LimitedActionSet1".into(), category: 2, ..Default::default() },
        InputAction { id: 102, name: "LimitedActionSet3".into(), category: 2, ..Default::default() },
    ];
    let units = Rc::new(Units::new(Formulas::from_rows([])).with_key_bindings(b));
    units.apply(&AnyMessage::CharacterInitialize(CharacterInitialize::default()));
    let pressed = |context: u32, now: u32| -> Vec<u32> {
        let keys = units.key_bindings();
        let down = keys.press(1, 2, 0, context, now).iter().map(|e| e.action).collect();
        keys.release(1, 2, now + 1);
        down
    };
    // The base map alone: key "1" is the first action's either way.
    assert_eq!(pressed(0, 0), [100]);
    assert_eq!(pressed(LOOK, 1000), [100]);
    // The keyset: "1" casts the first action with the mouse free and the third while it is held.
    let entry = |action_id, pointer: u32, look: (u32, u32)| KeyBindingEntry {
        action_id,
        slot1_device: 1,
        slot1_code: pointer,
        slot2_device: look.0,
        slot2_code: look.1,
        ..Default::default()
    };
    units.apply(&AnyMessage::KeyBindingSetData(KeyBindingSetData {
        entries: vec![entry(100, 2, (2, 0)), entry(102, 4, (1, 2))],
        key_set_owner_id: 0,
    }));
    assert_eq!(pressed(0, 2000), [100]);
    assert_eq!(pressed(LOOK, 3000), [102]);
}
