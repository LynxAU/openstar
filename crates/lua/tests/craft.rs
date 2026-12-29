//! `CraftingLib.CraftItem`, `AddAdditive` and `CompleteCraft`, the requests they send, the talents' bonuses from 0x084C and
//! a circuit board's sums in `GetCurrentCraft` (`spec/rules/tradeskills.md` §3.3, §5).

use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::activation::{ActivationTables, CreatureActivation};
use openstar_lua::crafting::CraftingTables;
use openstar_lua::openstar_rules::{FormulaRow, Formulas};
use openstar_lua::openstar_wire::{
    AnyMessage, CraftingAdditive, CraftingComplete, CraftingCompleteCircuit, CraftingCraftItem,
    CraftingCraftItemCatalyst, CraftingCurrentCraft, ItemAdd, ItemLocation, ItemRecord, PlayerCounterUpdate,
    ProfessionModifiers, ProfessionsLoad, SpellCastResult, SpellFinishWithReason, SpellStartOwn, TradeskillBonusEntry,
    TradeskillRecord,
};
use openstar_lua::runecrafting::RuneProperty;
use openstar_lua::tradeskill::{AdditiveRow, CatalystRow, SchematicRow, TierRow, TradeskillDef, TradeskillTables};
use openstar_lua::ui_event::EventArg;
use openstar_lua::{ClientRequest, CraftingLib, ItemData, ItemDef, ItemLib, LuaRuntime, MoneyLib, UnitState, Units};

const PLAYER: u32 = 1;
const STATION: u32 = 7;
/// A coordinate profession, a circuit board one, and Runecrafting.
const TECHNOLOGIST: u32 = 16;
const ARMORER: u32 = 12;
const RUNECRAFTING: u32 = 22;
/// A coordinate schematic, one crafted at once, a circuit board's, a Master Craftsman's and one of a higher tier.
const GRID: u32 = 200;
const AUTO: u32 = 201;
const BOARD: u32 = 202;
const UNIVERSAL: u32 = 203;
const HIGH: u32 = 204;
const RUNE: u32 = 205;
const METAL: u32 = 600;
const ADDITIVE: u32 = 800;
const DEAR_ADDITIVE: u32 = 801;
const CATALYST: u32 = 810;
const TRIAL_CATALYST: u32 = 811;
const CORE: u32 = 820;
const HELMET: u32 = 700;

fn tables() -> CraftingTables {
    let mut t = TradeskillTables::default();
    let tier = |required_xp| TierRow { required_xp, ..TierRow::default() };
    for (id, flags) in [(TECHNOLOGIST, 8), (ARMORER, 4), (RUNECRAFTING, 0)] {
        let def = TradeskillDef { flags, max_additives: 2, tiers: vec![tier(0), tier(500)], ..TradeskillDef::default() };
        t.tradeskills.insert(id, def);
    }
    let row = |tradeskill, output, tier, flags| SchematicRow {
        tradeskill,
        output,
        output_count: 2,
        tier,
        flags,
        materials: [METAL, 0, 0, 0, 0],
        costs: [3, 0, 0, 0, 0],
        radius: 1.0,
        ..SchematicRow::default()
    };
    t.index_schematics([
        (GRID, row(TECHNOLOGIST, 500, 1, 1)),
        (AUTO, row(TECHNOLOGIST, 500, 1, 1 | 8)),
        (BOARD, row(ARMORER, HELMET, 1, 1)),
        (UNIVERSAL, SchematicRow { materials: [650, 0, 0, 0, 0], costs: [1, 0, 0, 0, 0], ..row(ARMORER, HELMET, 0, 4) }),
        (HIGH, row(ARMORER, HELMET, 2, 1)),
        (RUNE, row(RUNECRAFTING, 900, 1, 1)),
    ]);
    let additive = |tier, vector| AdditiveRow { tradeskill: TECHNOLOGIST, tier, vector, radius: 0.4 };
    t.additives = HashMap::from([(5, additive(1, (0.0, 1.0))), (6, additive(1, (-1.0, 0.0)))]);
    let catalyst = |kind| CatalystRow { tradeskill: 0, tier: 1, kinds: [kind, 0, 0, 0, 0], ..Default::default() };
    t.catalysts = HashMap::from([(5, catalyst(12)), (6, catalyst(4))]);
    let mut out = CraftingTables { tradeskill: t, ..CraftingTables::default() };
    let property = |id, group_mask| RuneProperty { id, flags: 0x254, group_mask, ..RuneProperty::default() };
    out.runes.properties = vec![property(3, 0b001), property(4, 0b010)];
    out
}

fn items() -> ItemData {
    let mut d = ItemData::default();
    let credits = |id, amount| ItemDef { id, buy_currency: [1, 0], buy_amount: [amount, 0], ..ItemDef::default() };
    for item in [
        ItemDef { item_type: 391, ..credits(500, 10) },
        ItemDef { item_type: 77, ..credits(METAL, 1) },
        ItemDef { item_type: 77, ..credits(601, 1) },
        credits(650, 1),
        ItemDef { tradeskill_additive: 5, ..credits(ADDITIVE, 100) },
        ItemDef { tradeskill_additive: 6, ..credits(DEAR_ADDITIVE, 5000) },
        ItemDef { tradeskill_catalyst: 5, ..credits(CATALYST, 1) },
        ItemDef { tradeskill_catalyst: 6, ..credits(TRIAL_CATALYST, 1) },
        ItemDef { category: 143, quality: 3, power_level: 10, ..credits(CORE, 1) },
        ItemDef { stat: 440, budget: 60, support_power: -0.5, required_item_level: 20, required_level: 14, ..credits(HELMET, 1000) },
        ItemDef { family: 0x21, ..credits(900, 40) },
    ] {
        d.items.insert(item.id, item);
    }
    // One socket for any of the six groups, with the whole budget.
    d.stats.insert(440, ([4, 0, 0, 0, 0], [0x3f, 0, 0, 0, 0]));
    d.budgets.insert(60, [1.0, 0.0, 0.0, 0.0, 0.0]);
    d
}

/// A player with the three professions in tier 1, `far` metres from a unit that is every kind of station, with 10 of the
/// metal, a blueprint, a catalyst of each kind and 1000 copper.
fn world(far: f32) -> (LuaRuntime, Rc<Units>) {
    // 79 `EngravingStation` and 87 `MasterCraftsman`, and any profession's crafting station.
    let creature = CreatureActivation { flags: 0x4040_0000, tradeskill_station: u32::MAX, ..Default::default() };
    let activations = ActivationTables { creatures: HashMap::from([(10, creature)]), ..Default::default() };
    // Gear has 40 budget points up to level 50.
    let points = |id, level, points| {
        (id, FormulaRow { ints: [level, 0, 0, 0, 0], floats: [points, 0.0, 0.0, 0.0, 0.0] })
    };
    let formulas = Formulas::from_rows([points(1028, 0, 40.0), points(1027, 50, 0.0), points(1255, 100, 0.0)]);
    let units = Units::new(formulas).with_crafting_tables(tables()).with_activation_tables(activations);
    units.insert(PLAYER, UnitState { kind: 20, level: 50, ..Default::default() });
    units.insert(STATION, UnitState { creature_id: 10, ..Default::default() });
    units.set_player(Some(PLAYER));
    units.set_player_position([0.0; 3]);
    units.set_unit_positions([(STATION, [0.0, 0.0, -far])].into_iter());
    let units = Rc::new(units);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.attach_items(Rc::new(items()));
    rt.register(CraftingLib).unwrap();
    rt.register(ItemLib).unwrap();
    rt.register(MoneyLib).unwrap();
    rt.eval("t", "C = require 'CraftingLib' Item = require 'Item'").unwrap();
    let record = |tradeskill_id| TradeskillRecord { tradeskill_id, flags: 1, ..TradeskillRecord::default() };
    let tradeskills = [TECHNOLOGIST, ARMORER, RUNECRAFTING].map(record).to_vec();
    units.apply(&AnyMessage::ProfessionsLoad(ProfessionsLoad { tradeskills, ..ProfessionsLoad::default() }));
    for (i, (item_id, stack_count)) in [(METAL, 10), (650, 1), (CATALYST, 1), (TRIAL_CATALYST, 1)].into_iter().enumerate() {
        let location = ItemLocation { location: 1, slot: i as u32 };
        let item = ItemRecord { item_guid: i as u64 + 1, item_id, location, stack_count, durability: 1.0, ..Default::default() };
        units.apply(&AnyMessage::ItemAdd(ItemAdd { item, reason: 49 }));
    }
    units.apply(&AnyMessage::PlayerCounterUpdate(PlayerCounterUpdate { r#type: 0, value: 1000, ..Default::default() }));
    units.activations_changed();
    units.drain_requests();
    units.drain_ui_events();
    (rt, units)
}

/// Runs `code` and gives the requests it made and the events it fired, but for the station's own.
fn done(rt: &LuaRuntime, units: &Units, code: &str) -> (Vec<ClientRequest>, Vec<&'static str>) {
    rt.eval("t", code).unwrap();
    let events = units.drain_ui_events().into_iter().map(|e| e.name);
    (units.drain_requests(), events.filter(|&name| name != "UnitActivationTypeChanged").collect())
}

fn ask(rt: &LuaRuntime, e: &str) -> String {
    let v = rt.eval("t", &format!("return {e}")).unwrap();
    v.iter().map(|v| v.to_string().unwrap()).collect::<Vec<_>>().join("|")
}

/// 0x0854 for `schematic`.
fn current(units: &Units, schematic: u32, more: CraftingCurrentCraft) {
    let m = CraftingCurrentCraft {
        schematic_id: schematic as u16,
        schematic_count: 1,
        radius_multiplier: 1.0,
        discovery_multiplier: 1.0,
        ..more
    };
    units.apply(&AnyMessage::CraftingCurrentCraft(m));
    units.drain_ui_events();
}

fn bonuses(units: &Units, entries: &[(u32, [u32; 3], f32, u32)]) {
    let entry = |&(slot, [filter1, filter2, filter3], value, int_value): &(u32, [u32; 3], f32, u32)| TradeskillBonusEntry {
        slot,
        filter1,
        filter2,
        filter3,
        value,
        int_value,
    };
    let entries = entries.iter().map(entry).collect();
    units.apply(&AnyMessage::ProfessionModifiers(ProfessionModifiers { entries }));
}

const REFUSED: (Vec<ClientRequest>, Vec<&str>) = (Vec::new(), Vec::new());

fn interrupted() -> (Vec<ClientRequest>, Vec<&'static str>) {
    (Vec::new(), vec!["CraftingInterrupted"])
}

#[test]
fn a_coordinate_craft_starts_with_its_catalyst() {
    let (rt, units) = world(50.0);
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({GRID})")), interrupted(), "no station in range");
    let (rt, units) = world(2.0);
    let sent = |catalyst_item_id| {
        let m = CraftingCraftItemCatalyst { cast_token: 0, station_unit_id: STATION, schematic_id: GRID, count: 1, catalyst_item_id };
        (vec![ClientRequest::CraftingCraftItemCatalyst(m)], Vec::new())
    };
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({GRID})")), sent(0));
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({GRID}, Item.GetDataFromId({CATALYST}))")), sent(CATALYST));
    // A catalyst for one additive, and two crafts at once.
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({GRID}, Item.GetDataFromId({TRIAL_CATALYST}))")), interrupted());
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({GRID}, nil, 2)")), interrupted());
    // Nothing starts while a craft runs.
    current(&units, GRID, Default::default());
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({GRID})")), interrupted());
}

#[test]
fn a_circuit_board_starts_without_a_cast() {
    let (rt, units) = world(2.0);
    let sent = |schematic_id| {
        let m = CraftingCraftItem { cast_token: 0, station_unit_id: STATION, schematic_id, count: 1 };
        (vec![ClientRequest::CraftingCraftItem(m)], Vec::new())
    };
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({BOARD})")), sent(BOARD));
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({HIGH})")), interrupted(), "a tier above the player's");
    // A Master Craftsman's asks for the blueprint, not the profession.
    units.apply(&AnyMessage::ProfessionsLoad(ProfessionsLoad::default()));
    units.activations_changed();
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({BOARD})")), interrupted());
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({UNIVERSAL})")), sent(UNIVERSAL));
}

#[test]
fn a_craft_wants_its_materials_as_the_talents_have_them() {
    let (rt, units) = world(2.0);
    let info = |e: &str| ask(&rt, &format!("(function(t) return {e} end)(C.GetSchematicInfo({GRID}))"));
    assert_eq!(info("t.arMaterials[1].nNeeded, t.nCreateCount, t.nMaxAdditives, t.fRadius"), "3|2|2|1");
    // One less of the metal's type for this output's; half as many more made; one more additive; a wider target.
    bonuses(&units, &[
        (6, [TECHNOLOGIST, 391, 77], 1.0, 0),
        (6, [ARMORER, 0, 0], 9.0, 0),
        (10, [TECHNOLOGIST, 0, 0], 1.5, 0),
        (26, [TECHNOLOGIST, 0, 0], 1.0, 0),
        (17, [0, 0, 0], 1.5, 0),
    ]);
    assert_eq!(info("t.arMaterials[1].nNeeded, t.nCreateCount, t.nMaxAdditives, t.fRadius"), "2|3|3|1.5");
    // Another item in the metal's place, which the player has none of.
    bonuses(&units, &[(7, [TECHNOLOGIST, 0, METAL], 0.0, 601)]);
    assert_eq!(info("t.arMaterials[1].itemMaterial:GetItemId(), t.arMaterials[1].nOwned"), "601|0");
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({GRID})")), interrupted());
    // All of it saved.
    bonuses(&units, &[(6, [0, 0, 0], 3.0, 0)]);
    assert_eq!(info("#t.arMaterials"), "0");
    assert_eq!(done(&rt, &units, &format!("C.CraftItem({GRID})")).0.len(), 1);
}

#[test]
fn an_auto_craft_is_a_cast_and_ends_with_it() {
    let (rt, units) = world(2.0);
    let (requests, events) = done(&rt, &units, &format!("C.CraftItem({AUTO})"));
    let [ClientRequest::CraftingCraftItem(m)] = &requests[..] else { panic!("{requests:?}") };
    assert_eq!((m.station_unit_id, m.schematic_id, m.count, events.len()), (STATION, AUTO, 1, 0));
    assert_ne!(m.cast_token, 0);
    assert_eq!(units.current_craft().schematic, AUTO);
    // The server starts the cast, and it is broken off.
    let start = SpellStartOwn { client_cast_id: m.cast_token, casting_id: 77, ..Default::default() };
    units.apply(&AnyMessage::SpellStartOwn(start));
    units.drain_ui_events();
    units.apply(&AnyMessage::SpellFinishWithReason(SpellFinishWithReason { casting_id: 77, reason: 6, ..Default::default() }));
    assert!(units.drain_ui_events().iter().any(|e| e.name == "CraftingInterrupted"));
    assert_eq!(units.current_craft().schematic, 0);
    // The same when the server refuses the cast.
    let (requests, _) = done(&rt, &units, &format!("C.CraftItem({RUNE})"));
    let [ClientRequest::CraftingCraftItem(m)] = &requests[..] else { panic!("{requests:?}") };
    assert_eq!(ask(&rt, "C.GetCurrentCraft().tResult.monCraftingCost:GetAmount()"), "40");
    units.apply(&AnyMessage::SpellCastResult(SpellCastResult { client_cast_id: m.cast_token, reason: 5, ..Default::default() }));
    assert_eq!(units.current_craft().schematic, 0);
}

#[test]
fn an_additive_is_asked_for_within_the_craft_s_limits() {
    let (rt, units) = world(2.0);
    let add = |item: u32| format!("C.AddAdditive(Item.GetDataFromId({item}))");
    assert_eq!(done(&rt, &units, &add(ADDITIVE)), REFUSED, "no craft");
    current(&units, GRID, Default::default());
    let sent = |additive_item_id, catalyst_item_id| {
        let m = CraftingAdditive { station_unit_id: STATION, additive_item_id, catalyst_item_id };
        (vec![ClientRequest::CraftingAdditive(m)], Vec::new())
    };
    assert_eq!(done(&rt, &units, &add(ADDITIVE)), sent(ADDITIVE, 0));
    let with = |c: u32| format!("C.AddAdditive(Item.GetDataFromId({ADDITIVE}), Item.GetDataFromId({c}))");
    assert_eq!(done(&rt, &units, &with(TRIAL_CATALYST)), sent(ADDITIVE, TRIAL_CATALYST));
    assert_eq!(done(&rt, &units, &with(CATALYST)), REFUSED, "a catalyst for the whole craft");
    // 5000 copper with 1000 to spend, until the talents make additives to the left (3) cost a tenth.
    assert_eq!(done(&rt, &units, &add(DEAR_ADDITIVE)), REFUSED);
    bonuses(&units, &[(14, [TECHNOLOGIST, 0, 1], 0.1, 0)]);
    assert_eq!(done(&rt, &units, &add(DEAR_ADDITIVE)), REFUSED);
    bonuses(&units, &[(14, [TECHNOLOGIST, 0, 3], 0.1, 0)]);
    assert_eq!(done(&rt, &units, &add(DEAR_ADDITIVE)), sent(DEAR_ADDITIVE, 0));
    // The craft takes two.
    current(&units, GRID, CraftingCurrentCraft { additive_count: 2, ..Default::default() });
    rt.eval("t", &add(ADDITIVE)).unwrap();
    assert!(units.drain_requests().is_empty());
    let events = units.drain_ui_events();
    assert_eq!((events[0].name, &events[0].args[0]), ("GenericError", &EventArg::Int(0x55)));
}

#[test]
fn a_craft_is_completed_with_a_cast() {
    let (rt, units) = world(2.0);
    current(&units, GRID, Default::default());
    assert_eq!(ask(&rt, "C.CompleteCraft()"), "true");
    let requests = units.drain_requests();
    let [ClientRequest::CraftingComplete(m)] = &requests[..] else { panic!("{requests:?}") };
    assert_ne!(m.cast_token, 0);
    assert_eq!(*m, CraftingComplete { cast_token: m.cast_token, station_unit_id: STATION, schematic_id: GRID });

    current(&units, BOARD, Default::default());
    let made = format!(
        "{{ nApSpSplitDelta = 1, itemPowerCore = Item.GetDataFromId({CORE}), \
           arStats = {{ {{ nChargeDelta = -2, eProperty = 4 }}, [3] = {{ nChargeDelta = 1, eProperty = 0 }} }} }}"
    );
    assert_eq!(ask(&rt, &format!("C.CompleteCraft({made})")), "true");
    let requests = units.drain_requests();
    let [ClientRequest::CraftingCompleteCircuit(m)] = &requests[..] else { panic!("{requests:?}") };
    let sent = CraftingCompleteCircuit {
        cast_token: m.cast_token,
        station_unit_id: STATION,
        schematic_id: BOARD,
        packed_socket_properties: 0x0100_0000_0001_0005,
        power_core_item_id: CORE,
        ap_sp_split_delta: 1,
        charge_deltas: vec![-2i32 as u32, 0, 1, 0, 0],
    };
    assert_eq!(*m, sent);
}

#[test]
fn a_circuit_board_tells_what_the_choices_come_to() {
    let (rt, units) = world(2.0);
    let info = format!("C.GetSchematicInfo({BOARD})");
    assert_eq!(ask(&rt, &format!("#{info}.arStats, {info}.arStats[1].eItemStatType, #{info}.arStats[1].arCraftingGroups")), "1|4|6");
    // An eighth of the price.
    assert_eq!(ask(&rt, &format!("{info}.monMaxCraftingCost:GetAmount(), {info}.nPowerCoreMaximumLevel")), "125|14");
    // The server drew the group 2 (bit 1) and put property 3 in the socket.
    current(&units, BOARD, CraftingCurrentCraft { packed_groups: 1 | 2 << 8, packed_parameters: 4, ..Default::default() });
    let craft = |made: &str, e: &str| ask(&rt, &format!("(function(t) return {e} end)(C.GetCurrentCraft({made}))"));
    assert_eq!(craft("", "#t.arStats, t.arStats[1].eCraftingGroup, t.arStats[1].eProperty, t.itemPowerCore"), "1|2|3|nil");
    let settings = "t.tSettings.nChargeIncrement, t.tSettings.nChargeMaxDelta, t.tSettings.nApSpSplitMaxDelta";
    assert_eq!(craft("", settings), "32|4|1");
    // Once there are choices, a socket without one is empty, and nothing can be made.
    let made = |property: &str, charge: i32| {
        format!("{{ itemPowerCore = Item.GetDataFromId({CORE}), arStats = {{ {{ nChargeDelta = {charge}, eProperty = {property} }} }} }}")
    };
    assert_eq!(craft("{ arStats = {} }", "t.arStats[1].eProperty, t.tResult.bIsValidCraft"), "nil|false");
    let empty = "t.arStats[1].fBudget, t.arStats[1].fValue, t.tResult.nBudget, t.tResult.nFailChance, t.tResult.monCraftingCost";
    assert_eq!(craft("{ arStats = {} }", empty), "0|nil|0|100|nil");
    assert_eq!(ask(&rt, &format!("C.GetPreviewInfo({BOARD}, {{ arStats = {{}} }})")), "nil");
    // Without a power core it is sure to fail, but there is a fee.
    let bare = "{ arStats = { { nChargeDelta = 0, eProperty = 4 } } }";
    assert_eq!(craft(bare, "t.tResult.nFailChance, t.tResult.bIsValidCraft, t.tResult.monCraftingCost:GetAmount()"), "100|false|125");
    // The split goes from 0 to its step.
    let split = |n: i32| {
        let made = format!("{{ nApSpSplitDelta = {n}, itemPowerCore = Item.GetDataFromId({CORE}), arStats = {{ {{ eProperty = 4 }} }} }}");
        craft(&made, "t.tResult.bIsValidCraft")
    };
    assert_eq!([-1, 0, 1, 2].map(split), ["false", "true", "true", "false"]);
    let result = "t.tResult.nFailChance, t.tResult.nFailCap, t.tResult.bIsValidCraft, t.tResult.monCraftingCost:GetAmount()";
    // Property 4 is of the group: no risk, then 29 percent for a step past the budget, then too much.
    assert_eq!(craft(&made("4", 0), result), "0|30|true|125");
    assert_eq!(craft(&made("4", 1), result), "29|30|true|125");
    assert_eq!(craft(&made("4", 2), result), "59|30|false|125");
    assert_eq!(craft(&made("4", 0), "t.itemPowerCore:GetItemId(), t.tResult.fCraftedBudget == t.tResult.nBudget"), format!("{CORE}|true"));
    // Property 3 is not, and costs a quarter more: worth four steps.
    assert_eq!(craft(&made("3", 0), result), "100|30|false|125");
    assert_eq!(craft(&made("3", -4), result), "0|30|true|125");
    // The preview is the item, whatever is chosen.
    assert_eq!(ask(&rt, &format!("C.GetPreviewInfo({BOARD}, {}):GetItemId()", made("4", 0))), HELMET.to_string());
    // Talents: finer steps, a higher cap and no fee worth the name.
    bonuses(&units, &[(9, [ARMORER, 0, 0], 1.0, 0), (2, [ARMORER, 0, 0], 12.5, 0), (22, [0, 0, 0], 0.5, 0)]);
    assert_eq!(craft(&made("4", 2), result), "29|42|true|62");
}
