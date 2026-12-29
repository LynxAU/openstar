//! `ContractsLib` (`FUN_140762f10`, `FUN_140762ac0`, `FUN_140762620`, `FUN_140762ed0`).

use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::activation::{ActivationTables, CreatureActivation};
use openstar_lua::dialog::DialogData;
use openstar_lua::openstar_rules::{FormulaRow, Formulas};
use openstar_lua::openstar_wire::{
    AnyMessage, ContractGoodQualityChanged, ItemLocation, QuestAccept, QuestComplete, QuestInit, QuestState,
    RewardProperties, RewardPropertyEntry,
};
use openstar_lua::periodic::{PeriodicData, PeriodicGroupRow, PeriodicSetRow};
use openstar_lua::quest_log::{QuestData, QuestRow};
use openstar_lua::ui_event::EventArg;
use openstar_lua::{ClientRequest, ContractsLib, LuaRuntime, UnitState, Units};

#[test]
fn the_contract_limit_is_reward_property_37() {
    let units = Rc::new(Units::new(Formulas::from_rows([])));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(ContractsLib).unwrap();
    let max = |rt: &LuaRuntime| {
        format!(
            "{:?}",
            rt.eval("t", "return require('ContractsLib').GetMaxActiveContracts()")
                .unwrap()
        )
    };
    assert_eq!(max(&rt), "MultiValue([Integer(0)])");
    let m = RewardProperties {
        entries: vec![RewardPropertyEntry {
            property_id: 37,
            object_id: 0,
            value_type: 1,
            value: 3,
            ..Default::default()
        }],
    };
    units.apply(&AnyMessage::RewardProperties(m));
    assert_eq!(max(&rt), "MultiValue([Integer(3)])");
}

#[test]
fn the_contract_lists_are_per_type_and_empty() {
    let mut rt = LuaRuntime::new().unwrap();
    rt.register(ContractsLib).unwrap();
    let v = rt
        .eval(
            "t",
            "local C = require('ContractsLib') local a, p = C.GetActiveContracts(), C.GetPeriodicContracts() \
             return #a[1], #a[2], #p[1], #p[2], a[3], C.IsAtContractBoard(), C.ContractType.Pve",
        )
        .unwrap();
    assert_eq!(
        format!("{v:?}"),
        "MultiValue([Integer(0), Integer(0), Integer(0), Integer(0), Nil, Boolean(false), Integer(2)])"
    );
}

const PLAYER: u32 = 1;
const BOARD: u32 = 2;

/// Contracts of PvE (2 and 3 of quality 2, 5 of quality 1, 9 of quality 4) and PvP (7, of quality 3), and a plain daily
/// (1).
fn contract_quests() -> QuestData {
    let group = |id, contract_type, quality| PeriodicGroupRow {
        id,
        set: 1,
        offered: 9,
        max_allowed: 9,
        weight: 1,
        contract_type,
        quality,
    };
    let quest = |id: u32, periodic_group, flags| {
        (id, QuestRow { flags, repeat_period: 1, periodic_group, periodic_weight: 1, ..QuestRow::default() })
    };
    QuestData {
        quests: [
            quest(1, 1, 0),
            quest(2, 2, 0x8_0000),
            quest(3, 2, 0x8_0000),
            quest(5, 3, 0x8_0000),
            quest(7, 4, 0x8_0000),
            quest(9, 5, 0x8_0000),
        ]
        .into(),
        periodic: PeriodicData {
            groups: vec![group(1, 0, 0), group(2, 2, 2), group(3, 2, 1), group(4, 1, 3), group(5, 2, 4)],
            sets: [(1, PeriodicSetRow { category: 1, offered: 9, weight: 1 })].into(),
            categories: [(1, 1)].into(),
        },
        ..QuestData::default()
    }
}

/// A player with room for one contract of a type, `far` metres from a contract board.
fn world(far: f32) -> (Rc<Units>, LuaRuntime) {
    let board = CreatureActivation { flags: 0x800_0000, ..Default::default() };
    let tables = ActivationTables { creatures: HashMap::from([(10, board)]), ..Default::default() };
    let data = DialogData { text: Some(std::sync::Arc::new(|id| Some(format!("text {id:#x}")))), ..Default::default() };
    let units = Units::new(Formulas::from_rows([(0x4a9, FormulaRow { ints: [21, 101, 201, 501, 0], ..Default::default() })]))
        .with_quest_data(contract_quests())
        .with_activation_tables(tables)
        .with_dialog_data(data);
    units.insert(PLAYER, UnitState { kind: 20, level: 50, ..Default::default() });
    units.insert(BOARD, UnitState { creature_id: 10, ..Default::default() });
    units.set_player(Some(PLAYER));
    units.set_player_position([0.0; 3]);
    units.set_unit_positions([(BOARD, [0.0, 0.0, -far])].into_iter());
    let entry = RewardPropertyEntry { property_id: 37, value_type: 1, value: 1, ..Default::default() };
    units.apply(&AnyMessage::RewardProperties(RewardProperties { entries: vec![entry] }));
    units.apply(&AnyMessage::QuestInit(QuestInit { periodic_reset_time: 1, ..Default::default() }));
    units.activations_changed();
    units.drain_ui_events();
    units.drain_requests();
    let units = Rc::new(units);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(ContractsLib).unwrap();
    rt.register(openstar_lua::catalog::catalog_lib("Contract")).unwrap();
    (units, rt)
}

fn eval(rt: &LuaRuntime, script: &str) -> String {
    let prelude = "local L = require('ContractsLib') local Contract = require('Contract') \
        local function ids(t) local s = '' for _, c in ipairs(t) do s = s .. c:GetId() .. ' ' end return s end ";
    let v = rt.eval("t", &format!("{prelude}{script}")).unwrap();
    v.iter().map(|v| v.to_string().unwrap()).collect::<Vec<_>>().join("|")
}

fn set_state(units: &Units, quest_id: u16, state: u32) {
    units.apply(&AnyMessage::QuestState(QuestState { quest_id, state, dynamic_objective_id: 0 }));
}

#[test]
fn the_board_lists_what_was_rolled_and_the_named_good_contract() {
    let (units, rt) = world(2.0);
    let lists = "local p, a = L.GetPeriodicContracts(), L.GetActiveContracts() \
        return ids(p[1]), ids(p[2]), ids(a[1]), ids(a[2])";
    // Each starts with the good one, 0 while there is none.
    assert_eq!(eval(&rt, lists), "0 7 |0 2 3 ||");
    let good = ContractGoodQualityChanged { pve_contract_id: 5, ..Default::default() };
    units.apply(&AnyMessage::ContractGoodQualityChanged(good));
    let fired = units.drain_ui_events();
    let args = &fired.iter().find(|e| e.name == "ContractGoodQualityChanged").unwrap().args;
    assert_eq!(*args, [EventArg::Nil, EventArg::Contract(5)]);
    set_state(&units, 2, 1);
    // The good one first; the one of quality 4 is not on the board.
    assert_eq!(eval(&rt, lists), "0 7 |5 2 3 ||2 ");
}

#[test]
fn a_contract_tells_its_group_and_its_state() {
    let (units, rt) = world(2.0);
    let of = |kind: u32, i: u32, get: &str| {
        eval(&rt, &format!("local c = L.GetPeriodicContracts()[{kind}][{i}] return {get}"))
    };
    let all = "Contract.is(c), c:GetType(), c:GetQuality(), c:GetRewardTrackType(), c:GetRewardTrackValue()";
    assert_eq!(of(2, 2, all), "true|2|2|1|101");
    assert_eq!(of(1, 2, all), "true|1|3|0|201");
    assert_eq!(of(2, 2, "c == L.GetPeriodicContracts()[2][2], c == L.GetPeriodicContracts()[2][3]"), "true|false");
    // The good one there is not: a contract without a quest or a group.
    let none = "Contract.is(c), c:GetId(), c:GetQuest(), c:GetType(), c:GetQuality(), c:IsAvailable(), c:IsAccepted(), c:IsAchieved()";
    assert_eq!(of(1, 1, none), "true|0|nil|nil|nil|false|false|false");
    assert_eq!(of(2, 2, "c:GetQuest():GetId(), c.GetId(nil), c.GetType(nil)"), "2|0|nil");
    let state = || of(2, 2, "c:IsAvailable(), c:IsAccepted(), c:IsAchieved(), c:IsCompleted()");
    assert_eq!(state(), "true|false|false|false");
    // Without objectives an accepted quest is achieved at once.
    set_state(&units, 2, 1);
    assert_eq!(state(), "false|false|true|false");
    set_state(&units, 2, 3);
    assert_eq!(state(), "false|false|false|true");
}

#[test]
fn accept_and_complete_need_a_board_in_range() {
    let (units, rt) = world(20.0);
    let call = |rt: &LuaRuntime, m: &str| eval(rt, &format!("return tostring(L.GetPeriodicContracts()[2][2]:{m})"));
    let floaters = |units: &Units| {
        let events = units.drain_ui_events();
        events.into_iter().filter(|e| e.name == "GenericFloater").map(|e| e.args[1].clone()).collect::<Vec<_>>()
    };
    assert_eq!(eval(&rt, "return L.IsAtContractBoard()"), "false");
    assert_eq!(call(&rt, "Accept()"), "nil");
    assert_eq!(call(&rt, "Complete(4)"), "nil");
    assert_eq!(floaters(&units), [(); 2].map(|()| EventArg::Str("text 0x9ef9e".into())));
    assert!(units.drain_requests().is_empty());

    let (units, rt) = world(2.0);
    assert_eq!(eval(&rt, "return L.IsAtContractBoard()"), "true");
    assert_eq!(call(&rt, "Accept()"), "true");
    assert_eq!(call(&rt, "Complete(4)"), "true");
    let giver_item = ItemLocation { location: 300, slot: u32::MAX };
    assert_eq!(
        units.drain_requests(),
        [
            ClientRequest::QuestAccept(QuestAccept { giver_item, quest_id: 2 }),
            ClientRequest::QuestComplete(QuestComplete { quest_id: 2, reward_id: 4, by_communicator: false }),
        ]
    );
    // Taken, it is refused with the reason.
    set_state(&units, 2, 1);
    units.drain_ui_events();
    assert_eq!(call(&rt, "Accept()"), "nil");
    assert_eq!(floaters(&units), [EventArg::Str("text 0x1860d".into())]);
}
