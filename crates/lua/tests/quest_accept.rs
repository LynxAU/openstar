//! `Units::quest_accept_check` (`FUN_140552550`, `spec/rules/quests.md` §1.3): reputation, the required item, the
//! exclusions, the episode and the periodic and contract pools.

use openstar_lua::openstar_rules::{Factions, Formulas};
use openstar_lua::openstar_wire::{
    AnyMessage, ContractGoodQualityChanged, ItemAdd, ItemLocation, ItemRecord, QuestInit, QuestPeriodicReset,
    QuestState, RewardProperties, RewardPropertyEntry,
};
use openstar_lua::periodic::{PeriodicData, PeriodicGroupRow, PeriodicSetRow};
use openstar_lua::quest_log::{EpisodeQuestRow, QuestData, QuestGates, QuestRow, ReputationGate};
use openstar_lua::{UnitState, Units};

const PLAYER: u32 = 0x10;
const EXILE: u32 = 167;

fn units(data: QuestData) -> Units {
    let factions = Factions::from_rows([(EXILE, 0), (500, 0)], [(EXILE, 500, 3)]);
    let units = Units::new(Formulas::from_rows([])).with_quest_data(data).with_factions(factions);
    units.insert(PLAYER, UnitState { kind: 20, level: 3, initial_faction: EXILE, ..Default::default() });
    units.set_player(Some(PLAYER));
    units
}

fn quests(rows: impl IntoIterator<Item = (u32, QuestRow)>) -> QuestData {
    QuestData { quests: rows.into_iter().collect(), ..Default::default() }
}

fn gated(gates: QuestGates) -> QuestRow {
    QuestRow { gates, ..QuestRow::default() }
}

fn set_state(units: &Units, quest_id: u16, state: u32) {
    units.apply(&AnyMessage::QuestState(QuestState { quest_id, state: state as _, dynamic_objective_id: 0 }));
}

#[test]
fn a_level_or_quests_gate_needs_both_bits() {
    let gates = QuestGates { flags: 0x2, quests: [1, 0, 0], ..Default::default() };
    let units = units(quests([(1, QuestRow::default()), (2, QuestRow { min_level: 9, gates, ..Default::default() })]));
    assert_eq!(units.quest_accept_check(2, 0x42), 3);
    assert_eq!(units.quest_accept_check(2, 0x2), 0);
    assert_eq!(units.quest_accept_check(2, 0x40), 0);
}

#[test]
fn reputation_levels_gate_both_ways() {
    let rep = |level, at_most| {
        let gate = ReputationGate { faction: 500, level, at_most };
        gated(QuestGates { reputations: [ReputationGate::default(), gate, ReputationGate::default()], ..Default::default() })
    };
    let units = units(quests([(1, rep(3, false)), (2, rep(4, false)), (3, rep(3, true)), (4, rep(2, true))]));
    assert_eq!([1, 2, 3, 4].map(|q| units.quest_accept_check(q, 0x10)), [0, 6, 0, 6]);
}

#[test]
fn the_required_item_is_worn_or_carried() {
    let units = units(quests([(1, gated(QuestGates { item: 700, ..Default::default() }))]));
    assert_eq!(units.quest_accept_check(1, !0), 7);
    let item = ItemRecord { item_id: 700, location: ItemLocation { location: 1, slot: 0 }, ..Default::default() };
    units.apply(&AnyMessage::ItemAdd(ItemAdd { item, reason: 0 }));
    assert_eq!(units.quest_accept_check(1, !0), 0);
}

#[test]
fn exclusions_count_quests_in_the_log_or_completed() {
    let excluding = |flags| gated(QuestGates { flags, exclusions: [1, 2, 0], ..Default::default() });
    let units = units(quests([(1, QuestRow::default()), (2, QuestRow::default()), (3, excluding(0)), (4, excluding(0x20))]));
    let codes = || [3, 4].map(|q| units.quest_accept_check(q, 0x80));
    assert_eq!(codes(), [0, 0]);
    // Abandoned does not count.
    set_state(&units, 1, 6);
    assert_eq!(codes(), [0, 0]);
    set_state(&units, 1, 1);
    assert_eq!(codes(), [9, 0]);
    set_state(&units, 2, 3);
    assert_eq!(codes(), [9, 9]);
}

#[test]
fn a_finished_episode_takes_no_new_quest() {
    let link = |episode, quest, flags| EpisodeQuestRow { episode, quest, order: 0, flags };
    let mut data = quests([1, 2, 3].map(|q| (q, QuestRow::default())));
    data.episodes = [5, 6].into();
    // Quest 2 is optional in episode 5, and required in episode 6, which is not asked. Quest 3 has no episode.
    data.episode_quests = vec![link(5, 1, 0), link(5, 2, 0x1), link(6, 2, 0)];
    let units = units(data);
    let codes = || [1, 2, 3].map(|q| units.quest_accept_check(q, 0x100));
    assert_eq!(codes(), [0, 0, 0]);
    set_state(&units, 1, 3);
    assert_eq!(codes(), [0, 10, 0]);
}

/// Quests 1 (daily), 2 and 3 (contracts of type 2, quality 2), 4 (quality 4) and 5 (quality 1).
fn pools() -> Units {
    let group = |id, contract_type, quality| PeriodicGroupRow {
        id,
        set: 1,
        offered: 2,
        max_allowed: 2,
        weight: 1,
        contract_type,
        quality,
    };
    let periodic = |periodic_group, flags| QuestRow {
        flags,
        repeat_period: 1,
        periodic_group,
        periodic_weight: 1,
        ..QuestRow::default()
    };
    let mut data = quests([
        (1, periodic(1, 0)),
        (2, periodic(2, 0x8_0000)),
        (3, periodic(2, 0x8_0000)),
        (4, periodic(3, 0x8_0000)),
        (5, periodic(4, 0x8_0000)),
    ]);
    data.periodic = PeriodicData {
        groups: vec![group(1, 0, 0), group(2, 2, 2), group(3, 2, 4), group(4, 2, 1)],
        sets: [(1, PeriodicSetRow { category: 1, offered: 4, weight: 1 })].into(),
        categories: [(1, 1)].into(),
    };
    units(data)
}

fn init(units: &Units) {
    units.apply(&AnyMessage::QuestInit(QuestInit { periodic_reset_time: 1, ..Default::default() }));
}

#[test]
fn a_periodic_quest_is_taken_once_a_period() {
    let units = pools();
    let code = || units.quest_accept_check(1, 0x4000);
    // Nothing is offered before the stamp arrives.
    assert_eq!(code(), 16);
    init(&units);
    assert_eq!(code(), 0);
    set_state(&units, 1, 1);
    assert_eq!(code(), 16);
    set_state(&units, 1, 3);
    assert_eq!(code(), 16);
    let reset = |periodic_reset_time, periods| {
        units.apply(&AnyMessage::QuestPeriodicReset(QuestPeriodicReset { periodic_reset_time, periods }));
    };
    // The stored stamp again, then a new one without the daily bit, then with it.
    reset(1, 0x1);
    assert_eq!(code(), 16);
    reset(2, 0x2);
    assert_eq!(code(), 16);
    reset(3, 0x1);
    assert_eq!(code(), 0);
}

#[test]
fn contracts_are_limited_by_type_and_quality() {
    let units = pools();
    init(&units);
    let codes = || [2, 3, 4, 5].map(|q| units.quest_accept_check(q, 0x8000));
    // No limit has arrived, and no good contract has been named.
    assert_eq!(codes(), [17, 17, 0, 17]);
    let entry = RewardPropertyEntry { property_id: 37, value_type: 1, value: 1, ..Default::default() };
    units.apply(&AnyMessage::RewardProperties(RewardProperties { entries: vec![entry] }));
    units.apply(&AnyMessage::ContractGoodQualityChanged(ContractGoodQualityChanged {
        pve_contract_id: 5,
        ..Default::default()
    }));
    assert_eq!(codes(), [0, 0, 0, 0]);
    // The quality 4 contract does not count against the limit, and is one at a time.
    set_state(&units, 4, 1);
    assert_eq!(codes(), [0, 0, 17, 0]);
    set_state(&units, 2, 1);
    assert_eq!(codes(), [17, 17, 17, 17]);
}
