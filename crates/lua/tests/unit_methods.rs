//! The rest of the `Unit`, `Game.ItemData`, `Game.Spell` and `Game.Quest` methods (`unit_methods`, `item_methods`,
//! `spell_methods`, `quest_methods`), `Unit:Inspect` and its answer, and the unit events of the stats and clicks.

use std::collections::HashMap;
use std::rc::Rc;

use mlua::Value;
use openstar_lua::openstar_rules::{Formulas, SpellCast, SpellCasts};
use openstar_lua::openstar_wire::{
    AnyMessage, ContextSpellShortcut, InspectUnitResponse, ItemAdd, ItemLocation, ItemRecord, MountUnlocked, PetCustomizationFailed,
    RegisterUnitKind20, RegisterUnitKindBody, RegisterWorldUnit, UnitDisplayFlags, UnitStatFloat, UnitStatInteger,
};
use openstar_lua::quest_log::{QuestData, QuestObjectiveRow, QuestRow};
use openstar_lua::tradeskill::{AdditiveRow, CatalystRow};
use openstar_lua::ui_event::{EventArg, UiEvent};
use openstar_lua::unit_extras::{CreatureRow, QuestExtraRow, SpellRow, UnitExtraTables};
use openstar_lua::{ClientRequest, Item2Row, ItemData, ItemKindRow, ItemLib, LuaRuntime, LuaUnit, MoneyLib, Units};

const ME: u32 = 7;
const OTHER: u32 = 8;
const TERMINAL: u32 = 9;

const CLOTH: u32 = 1;
const ADDITIVE: u32 = 2;
const CATALYST: u32 = 3;
const HELM: u32 = 4;
const SPELL: u32 = 500;
const BEFORE: u32 = 501;
const QUEST: u32 = 60;

fn items() -> ItemData {
    let row = |id, item_type| Item2Row { id, item_type, max_stack: 100, name_text: 70, tooltip_text: 71, ..Item2Row::default() };
    let rows = [
        Item2Row { flags: 0x40, expiration_minutes: 90, ..row(CLOTH, 100) },
        Item2Row { tradeskill_additive: 11, housing_decor: 33, ..row(ADDITIVE, 100) },
        Item2Row { tradeskill_catalyst: 12, race_required: 0b101, ..row(CATALYST, 100) },
        Item2Row { power_level: 50, ..row(HELM, 200) },
    ];
    let types = HashMap::from([
        (100, ItemKindRow { flags: 0x8084, ..Default::default() }),
        (200, ItemKindRow { flags: 0x480, item_slot: 3, ..Default::default() }),
    ]);
    let mut d = ItemData::from_rows(&rows, types, HashMap::new(), HashMap::new(), HashMap::from([(3, 4)]));
    d.texts = HashMap::from([(70, "Cloth".into()), (71, " Soft.\r\n".into())]);
    d
}

fn tables() -> UnitExtraTables {
    let terminal = CreatureRow { bind_point: 21, station: 2, cluster_contribution: 1.5, flags: 0x2000, portal_type: None };
    let spell = SpellRow {
        target_angle: 60.0,
        target_innate: (7, 30, 2),
        reagents: [(2, 1, CLOTH), (0, 0, 0), (1, 3, 999)],
        prerequisite_base: 40,
        prerequisite_flags: 0b1001,
        ..Default::default()
    };
    let quest = QuestExtraRow {
        group: Some("Group (3+)".into()),
        zone: 44,
        items: [(5, 1), (6, 2), (0, 0), (0, 0), (0, 0), (0, 0)],
    };
    UnitExtraTables {
        creatures: HashMap::from([(900, terminal)]),
        spells: HashMap::from([(SPELL, spell)]),
        spell_prices: HashMap::from([((2, SPELL), 150)]),
        quests: HashMap::from([(QUEST, quest)]),
        race_enum_names: [(1, "Human".to_owned()), (3, "Granok".to_owned())].into(),
        ..Default::default()
    }
}

fn quests() -> QuestData {
    let mut row = QuestRow { flags: 0x10_0000, objectives: [71, 72, 0, 0, 0, 0], ..QuestRow::default() };
    row.gates.path = 2;
    let craft = QuestObjectiveRow { kind: 33, data: 88, count: 1, max_time: 5000, ..Default::default() };
    let many = QuestObjectiveRow { kind: 4, count: 4, ..Default::default() };
    QuestData {
        quests: HashMap::from([(QUEST, row)]),
        objectives: HashMap::from([(71, craft), (72, many)]),
        ..Default::default()
    }
}

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let mut spells = SpellCasts::from_spells([
        (SPELL, SpellCast { base_id: 39, tier: 1, global_cooldown_id: 5, ..Default::default() }),
        (BEFORE, SpellCast { base_id: 40, tier: 1, ..Default::default() }),
    ]);
    spells.add_tier(40, 1, BEFORE);
    spells.add_cooldown_row(5, 1250);
    let mut crafting = openstar_lua::crafting::CraftingTables::default();
    let additive = AdditiveRow { tradeskill: 16, tier: 1, vector: (1.0, 2.0), radius: 0.4 };
    let catalyst = CatalystRow { tradeskill: 16, tier: 1, kinds: [3, 12, 0, 0, 0], values: [0.0, 1.25, 0.0, 0.0, 0.0] };
    crafting.tradeskill.additives = HashMap::from([(11, additive)]);
    crafting.tradeskill.catalysts = HashMap::from([(12, catalyst)]);
    let units = Rc::new(
        Units::new(Formulas::from_rows([]))
            .with_spells(spells)
            .with_crafting_tables(crafting)
            .with_bind_points(HashMap::from([(21, "Thayd".into())]))
            .with_ui_texts(HashMap::from([(0x3f6b, "Level %d".into()), (0xb78d1, "You added $1n.".into())]))
            .with_quest_data(quests())
            .with_unit_extras(tables()),
    );
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.attach_items(Rc::new(items()));
    rt.register(ItemLib).unwrap();
    rt.register(MoneyLib).unwrap();
    rt.eval("t", "Item = require 'Item'; Money = require 'Money'").unwrap();
    for (id, name) in [(ME, "Deadeye"), (OTHER, "Dorian")] {
        let body = RegisterUnitKind20 { name_18: name.into(), character_key_08: u64::from(id), ..Default::default() };
        let kind_body_08 = RegisterUnitKindBody::PlayerCandidate(body);
        units.apply(&AnyMessage::RegisterWorldUnit(RegisterWorldUnit { unit_id: id, kind_body_08, ..Default::default() }));
    }
    units.insert(TERMINAL, openstar_lua::UnitState { creature_id: 900, level: 5, ..Default::default() });
    units.set_player(Some(ME));
    units.update(ME, |u| (u.class_id, u.level) = (2, 11));
    for (name, id) in [("me", ME), ("other", OTHER), ("terminal", TERMINAL), ("gone", 99)] {
        rt.lua().globals().set(name, LuaUnit(id)).unwrap();
    }
    units.drain_ui_events();
    (rt, units)
}

fn give(units: &Units, guid: u64, item_id: u32, location: u16, slot: u32, stack_count: u32) {
    let item = ItemRecord {
        item_guid: guid, item_id, location: ItemLocation { location, slot }, stack_count, ..ItemRecord::default()
    };
    assert!(units.apply(&AnyMessage::ItemAdd(ItemAdd { item, reason: 49 })));
}

#[track_caller]
fn holds(rt: &LuaRuntime, code: &str) {
    for line in code.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match rt.eval("t", &format!("return {line}")) {
            Ok(v) if v.front() == Some(&Value::Boolean(true)) => {}
            other => panic!("{line}: {other:?}"),
        }
    }
}

#[test]
fn plain_unit_getters() {
    let (rt, units) = runtime();
    holds(
        &rt,
        r#"
        next(me:GetInfo()) == nil and gone:GetInfo() == nil
        me:GetLevelString() == "Level 11" and gone:GetLevelString() == nil
        me:HasTitle() == false and gone:HasTitle() == false
        terminal:GetBindPointString() == "Thayd" and me:GetBindPointString() == ""
        terminal:IsCurrentBindPoint() == false
        terminal:GetClusterContributionValue() == 1.5
        terminal:CanGrantXp() == false and me:CanGrantXp() == true and gone:CanGrantXp() == false
        terminal:GetMouseOverType() == "Normal"
        me:ShouldShowBreathBar() == false and me:ShouldShowCraftingBar() == false
        me:GetMountHealth() == 0 and me:ShouldDisplayMountHealth() == true
        me:IsOccluded() == false and me:HasTitle() == false
        me:GetSpellMechanicId() == 7 and gone:GetSpellMechanicId() == nil
        me:GetAttachmentPosition(1).bFound == false and me:GetAttachmentPosition(1).tLocation.x == 0
        math.abs(me:GetFacing().z + 1) < 1e-6 and gone:GetFacing() == nil
        not pcall(gone.GetMouseOverType, gone)
        "#,
    );
    // 0x0889's word replaces the creature's own flags.
    units.apply(&AnyMessage::UnitDisplayFlags(UnitDisplayFlags { unit_id: TERMINAL, flags_24: 0, flags_28: 4 }));
    holds(&rt, "terminal:CanGrantXp() == true and terminal:GetLevelString() == nil");
    units.apply(&AnyMessage::UnitStatFloat(UnitStatFloat { unit_id: ME, stat: 19, value: 60.0 }));
    holds(&rt, "me:ShouldShowBreathBar() == true");
}

#[test]
fn a_unit_can_be_invited_reported_and_inspected() {
    let (rt, units) = runtime();
    rt.eval("t", "other:InviteToGroup() other:Inspect() gone:Inspect()").unwrap();
    let asked = units.drain_requests();
    assert!(matches!(&asked[0], ClientRequest::GroupInvite(m) if m.name.to_string_lossy() == "Dorian"));
    assert!(matches!(&asked[1], ClientRequest::InspectUnit(m) if m.target_unit_id == OTHER));
    assert_eq!(asked.len(), 2);
    holds(
        &rt,
        r#"
        other:PrepareInfractionReport():GetName() == "Dorian"
        other:PrepareInfractionReport(4) == nil and terminal:PrepareInfractionReport() == nil
        other:SetTargetMarker(1) == false and other:ClearTargetMarker() == false
        "#,
    );
}

#[test]
fn what_another_wears_comes_as_items_without_an_instance() {
    let (rt, units) = runtime();
    let helm = ItemRecord { item_guid: 77, item_id: HELM, ..ItemRecord::default() };
    units.apply(&AnyMessage::InspectUnitResponse(InspectUnitResponse { unit_id: OTHER, items: vec![helm] }));
    let told = units.drain_ui_events();
    let list = EventArg::List(vec![EventArg::ItemInspected(77)]);
    assert_eq!(told, [UiEvent::new("Inspect", vec![EventArg::Unit(OTHER), list])]);
    rt.eval("t", "Log = {}").unwrap();
    rt.lua().globals().set("helm", openstar_lua::item::LuaItem::Inspected(77)).unwrap();
    holds(
        &rt,
        "helm:GetItemId() == 4 and helm:isInstance() == false and helm:isData() == true
        helm:GetName() == 'Cloth' and Item.isInstance(helm) == false",
    );
}

#[test]
fn slots_lock_and_items_are_counted() {
    let (rt, units) = runtime();
    give(&units, 1, CLOTH, 1, 3, 20);
    give(&units, 2, CLOTH, 2, 0, 5);
    holds(
        &rt,
        r#"
        me:GetInventorySlotsInUseCount() == 1 and other:GetInventorySlotsInUseCount() == 0
        #me:GetBankItems() == 1 and me:GetBankItems()[1].itemInSlot:GetStackCount() == 5
        me:IsInventorySlotLocked(259) == false
        "#,
    );
    rt.eval("t", "me:LockInventorySlot(259) other:LockInventorySlot(258)").unwrap();
    holds(&rt, "me:IsInventorySlotLocked(259) and not me:IsInventorySlotLocked(258)");
    rt.eval("t", "me:UnlockInventorySlot(259) me:LockInventorySlot(1)").unwrap();
    holds(&rt, "not me:IsInventorySlotLocked(259) and me:IsInventorySlotLocked(1)");
    rt.eval("t", "me:UnlockAllInventorySlots()").unwrap();
    holds(&rt, "not me:IsInventorySlotLocked(1)");
}

#[test]
fn item_getters() {
    let (rt, units) = runtime();
    give(&units, 1, CLOTH, 1, 3, 20);
    holds(
        &rt,
        r##"
        me:GetInventoryItems()[1].itemInBag:isInstance() and me:GetInventoryItems()[1].itemInBag:IsSoulbound()
        Item.GetDataFromId(1):IsSoulbound() == false and Item.GetDataFromId(1):isInstance() == false
        Item.GetDataFromId(1):GetItemFlavor() == "Soft."
        Item.GetDataFromId(2):IsCommodity() and not Item.GetDataFromId(4):IsCommodity()
        Item.GetDataFromId(1):IsDestroyOnLogout() and not Item.GetDataFromId(1):IsDestroyOnZone()
        Item.GetDataFromId(1):GetDurationTotal() == 90
        me:GetInventoryItems()[1].itemInBag:GetDurationRemaining() == 0
        Item.GetDataFromId(2):GetHousingDecorInfoId() == 33 and Item.GetDataFromId(1):GetHousingDecorInfoId() == 0
        Item.GetDataFromId(1):GetEquippedCount() == 0 and Item.GetDataFromId(1):GetBankCount() == 0
        table.concat(Item.GetDataFromId(3):GetRequiredRace(), ",") == "Human,Granok"
        Item.GetDataFromId(1):GetRequiredRace() == nil and Item.GetDataFromId(1):GetUnlocks() == nil
        Item.GetDataFromId(1):CanMoveToSupplySatchel() == false
        #Item.GetSetBonuses() == 0 and #Item.GetDataFromId(4):GetSetBonuses() == 0
        me:GetInventoryItems()[1].itemInBag:IsTradeableTo(gone) == nil
        "##,
    );
}

#[test]
fn additives_and_catalysts() {
    let (rt, _units) = runtime();
    holds(
        &rt,
        r#"
        Item.GetDataFromId(1):GetAdditiveInfo() == nil and Item.GetDataFromId(1):GetGlobalCatalystInfo() == nil
        Item.GetDataFromId(2):GetAdditiveInfo().eTradeskillId == 16
        Item.GetDataFromId(2):GetAdditiveInfo().fVectorY == 2
        Item.GetDataFromId(2):GetAdditiveInfo(Item.GetDataFromId(3)).fVectorY == 1
        Item.GetDataFromId(3):GetGlobalCatalystInfo().fCraftMultiplier == 1.25
        Item.GetDataFromId(3):GetGlobalCatalystInfo().fCritMultiplier == 1
        "#,
    );
}

#[test]
fn the_satchel_is_asked() {
    let (rt, units) = runtime();
    give(&units, 1, CLOTH, 1, 3, 20);
    rt.eval("t", "local i = me:GetInventoryItems()[1].itemInBag i:MoveToSupplySatchel() i:MoveToSupplySatchel(3)").unwrap();
    rt.eval("t", "Item.GetDataFromId(1):TakeFromSupplySatchel(4)").unwrap();
    let asked = units.drain_requests();
    assert!(matches!(&asked[0], ClientRequest::ItemToSupplySatchel(m) if (m.item_guid, m.count) == (1, 20)));
    assert!(matches!(&asked[1], ClientRequest::ItemToSupplySatchel(m) if m.count == 3));
    assert!(matches!(&asked[2], ClientRequest::ItemFromSupplySatchel(m) if m.count == 4 && m.destination.location == 300));
}

#[test]
fn spell_getters() {
    let (rt, _units) = runtime();
    rt.lua().globals().set("spell", openstar_lua::buff::LuaSpell(SPELL)).unwrap();
    rt.lua().globals().set("none", openstar_lua::buff::LuaSpell(1)).unwrap();
    holds(
        &rt,
        r#"
        spell:GetGCDTime() == 1.25 and none:GetGCDTime() == 0
        spell:GetPrice():GetAmount() == 150 and none:GetPrice() == nil
        spell:GetTargetAngle() == 60 and none:GetTargetAngle() == nil
        spell:GetTargetInnateRequirements()[1].nValue == 30
        #spell:GetReagents() == 2 and spell:GetReagents()[1].itemReagent:GetItemId() == 1
        spell:GetReagents()[2].itemReagent == nil and spell:GetReagents()[2].eType == 3
        spell:GetPrerequisites().splBase:GetId() == 501 and spell:GetPrerequisites().bTargetFierce
        spell:GetPrerequisites().bTargetBlocked == false
        #spell:GetProxyChannelData() == 0 and spell:GetRequiredWorldZone() == nil
        spell:IsNew() == false
        "#,
    );
}

#[test]
fn quest_getters() {
    let (rt, _units) = runtime();
    rt.lua().globals().set("quest", openstar_lua::quest::LuaQuest(QUEST)).unwrap();
    holds(
        &rt,
        r#"
        quest:GetGroup() == "Group (3+)" and quest:GetZoneId() == 44
        quest:IsOnlyAdvanceInPvp() and not quest:IsAbleToAdvanceInRaid() and not quest:IsMoreInfoNonSequential()
        quest:IsPathQuest() and quest:GetPathQuestType() == 2
        quest:GetQuestItemCount() == 2 and quest:GetQuestItemData(2).idItem == 6 and quest:GetQuestItemData(0) == nil
        quest:GetObjectiveCount() == 2 and quest:GetObjectiveMaxTime(0) == 5000
        quest:GetObjectiveNeeded(0) == 1 and quest:GetObjectiveNeeded(1) == 100 and quest:GetObjectiveNeeded(5) == 0
        quest:GetObjectiveCompleted(1) == 0
        quest:ObjectiveIsReward(2) and quest:ObjectiveIsReward() and not quest:ObjectiveIsReward(0)
        table.concat(quest:GetTradeskillSchematicsRequired(), ",") == "88"
        quest:IsSelectedInLog() == false
        quest:GetTrackBlinkTime() == 0
        "#,
    );
    rt.eval("t", "quest:SetSelectedInLog() quest:PulseTrackBlinkTime(2)").unwrap();
    holds(&rt, "quest:IsSelectedInLog() and quest:GetTrackBlinkTime() == 2");
}

#[test]
fn a_level_is_told_of_any_unit() {
    let (_rt, units) = runtime();
    let level = |unit_id, stat, value| {
        units.apply(&AnyMessage::UnitStatInteger(UnitStatInteger { unit_id, stat, value }));
        units.drain_ui_events()
    };
    let told = |id| UiEvent::new("UnitLevelChanged", vec![EventArg::Unit(id)]);
    assert_eq!(level(OTHER, 10, 12), [told(OTHER)]);
    assert_eq!(level(OTHER, 11, 6), [told(OTHER)]);
    assert!(level(OTHER, 0, 100).is_empty());
    let mine = level(ME, 10, 12);
    assert!(mine.starts_with(&[told(ME), UiEvent::new("UI_LevelChanged", vec![EventArg::Int(12)])]), "{mine:?}");
}

#[test]
fn a_mount_and_a_quests_spell_are_told() {
    let (_rt, units) = runtime();
    let failed = PetCustomizationFailed { result: 3, pet_type: 1, pet_id: SPELL, flair_slot_index: 2, flair_id: 9 };
    units.apply(&AnyMessage::PetCustomizationFailed(failed));
    let told = units.drain_ui_events();
    assert_eq!((told[0].name, &told[0].args[0]), ("PetCustomizationFailed", &EventArg::Int(3)));
    assert_eq!(told[0].args[1].get("nFlairSlotIndex"), Some(&EventArg::Int(2)));
    assert_eq!(told[0].args[1].get("pcFlair"), None, "the table has no such flair");

    units.apply(&AnyMessage::MountUnlocked(MountUnlocked { spell_id: SPELL }));
    assert_eq!(units.drain_ui_events().last(), Some(&UiEvent::new("MountUnlocked", vec![EventArg::Int(SPELL.into())])));

    let shortcut = |add| ContextSpellShortcut { spell4_id: SPELL, owner_type: 3, owner_id: 12, add };
    let args = vec![EventArg::Spell(SPELL), EventArg::Int(3), EventArg::Int(12)];
    let tell = |add| {
        units.apply(&AnyMessage::ContextSpellShortcut(shortcut(add)));
        units.drain_ui_events()
    };
    assert!(tell(false).is_empty(), "there is none to take away");
    assert_eq!(tell(true), [UiEvent::new("AddSpellShortcut", args.clone())]);
    assert!(tell(true).is_empty(), "it is there already");
    assert_eq!(tell(false), [UiEvent::new("RemoveSpellShortcut", args)]);
}

#[test]
fn a_click_is_told_with_what_it_hits() {
    let (_rt, units) = runtime();
    units.select(true, false, false);
    assert_eq!(units.drain_ui_events(), [UiEvent::new("GameClickUnit", vec![EventArg::Nil])]);
    assert!(units.clicks_world());
    units.world_clicked(None);
    units.world_clicked(Some([1.0, 2.0, 3.0]));
    let told = units.drain_ui_events();
    assert_eq!(told[0], UiEvent::new("GameClickSky", Vec::new()));
    assert_eq!(told[1].args[0].get("y"), Some(&EventArg::Float(2.0)));
}
