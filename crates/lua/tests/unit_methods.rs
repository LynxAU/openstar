//! The rest of the `Unit`, `Game.ItemData`, `Game.Spell` and `Game.Quest` methods (`unit_methods`, `item_methods`,
//! `spell_methods`, `quest_methods`), `Unit:Inspect` and its answer, and the unit events of the stats and clicks.

use std::collections::HashMap;
use std::rc::Rc;

use mlua::Value;
use openstar_lua::dialog::{DialogData, QuestDialogText};
use openstar_lua::openstar_rules::tooltip_data::{AoeRow, SpellExtra, TooltipData};
use openstar_lua::openstar_rules::{Formulas, SpellCast, SpellCasts};
use openstar_lua::openstar_wire::{
    AnyMessage, ContextSpellShortcut, InspectUnitResponse, ItemAdd, ItemLocation, ItemRecord, MountUnlocked, PetCustomizationFailed, QuestState,
    RealmNameLookupResponse, RegisterUnitKind20, RegisterUnitKindBody, RegisterWorldUnit, UnitDisplayFlags, UnitStatFloat,
    UnitStatInteger,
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
    let mut dialog = DialogData::default();
    dialog.quests.insert(QUEST, QuestDialogText { vo_texts: std::array::from_fn(|i| u32::from(i == 0) * 90), ..Default::default() });
    dialog.text = Some(std::sync::Arc::new(|id| (id == 90).then(|| "Help me.".to_owned())));
    let mut tooltips = TooltipData::default();
    let aoe = AoeRow { id: 4, max_range: 8.0, target_count: 5, angle: 90.0, selection: 3, ..Default::default() };
    tooltips.spells.insert(SPELL, SpellExtra { aoe, ..Default::default() });
    let units = Rc::new(
        Units::new(Formulas::from_rows([]))
            .with_spells(spells)
            .with_crafting_tables(crafting)
            .with_bind_points(HashMap::from([(21, "Thayd".into())]))
            .with_ui_texts(HashMap::from([(0x3f6b, "Level %d".into()), (0xb78d1, "You added $1n.".into())]))
            .with_quest_data(quests())
            .with_dialog_data(dialog)
            .with_tooltip_data(tooltips)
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
        me:GetStandState() == "Stand" and gone:GetStandState() == nil
        terminal:GetEliteness() == 0 and not pcall(gone.GetEliteness, gone)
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
fn every_units_facing_and_points_come_from_the_host() {
    let (rt, units) = runtime();
    units.set_player_yaw(0.5);
    units.set_unit_yaws([(OTHER, std::f32::consts::FRAC_PI_2)].into_iter());
    units.set_unit_positions([(OTHER, [1.0, 2.0, 3.0])].into_iter());
    holds(
        &rt,
        r#"
        me:GetHeading() == 0.5 and math.abs(other:GetHeading() - math.pi / 2) < 1e-6 and gone:GetHeading() == nil
        math.abs(other:GetFacing().x + 1) < 1e-6 and math.abs(other:GetFacing().z) < 1e-6
        terminal:GetHeading() == 0
        other:GetAttachmentPosition(14).bFound == false and other:GetAttachmentPosition(14).tLocation.y == 2
        "#,
    );
    // Only what was asked for is looked up.
    units.place_points(|unit, point| (assert_eq!((unit, point), (OTHER, 14)), Some([1.0, 4.0, 3.0])).1);
    holds(
        &rt,
        r#"
        other:GetAttachmentPosition(14).bFound and other:GetAttachmentPosition(14).tLocation.y == 4
        other:GetAttachmentPosition(-1).bFound == false
        "#,
    );
    units.place_points(|_, _| None);
    holds(&rt, "other:GetAttachmentPosition(14).bFound == false");
}

#[test]
fn how_hard_a_unit_is_goes_by_its_level() {
    let (rt, units) = runtime();
    // The player is of level 11, the terminal of 5, and its flags have no 0x8.
    holds(&rt, "me:GetConValue(terminal) == -6 and terminal:GetConValue(me) == 6 and me:GetConValue(gone) == nil");
    holds(&rt, "me:GetConValue(other) == 0 and me:GetConValue() == nil");
    units.update(TERMINAL, |u| u.level = 30);
    holds(&rt, "me:GetConValue(terminal) == 7");
    units.update(TERMINAL, |u| u.flags = Some(8));
    holds(&rt, "me:GetConValue(terminal) == 0");
}

#[test]
fn a_nameplates_colour() {
    let (rt, units) = runtime();
    let is = |unit: &str, argb: &str| holds(&rt, &format!("{unit}:GetNameplateColor():GetColorString() == '{argb}'"));
    is("terminal", "FFFFFF00");
    // It fights the player; then the player tagged it; then it is dead.
    units.update(TERMINAL, |u| u.target = ME);
    is("terminal", "FFFF0000");
    units.update(TERMINAL, |u| (u.target, u.tagged_by_me) = (0, true));
    is("terminal", "FFFF0000");
    units.update(TERMINAL, |u| u.dead = true);
    is("terminal", "FF545454");
    holds(&rt, "not pcall(gone.GetNameplateColor, gone)");
}

#[test]
fn a_units_arrow_is_its_own_and_ends_with_it() {
    use openstar_lua::world_state::NavArrow;
    let (rt, units) = runtime();
    units.set_unit_positions([(OTHER, [20.0, 0.0, 0.0]), (TERMINAL, [0.0, 50.0, 8.0])].into_iter());
    units.update(OTHER, |u| u.dead = false);
    let models = |units: &Units| units.hint_arrow_views().iter().map(|v| (v.key, v.model)).collect::<Vec<_>>();
    rt.eval("t", "other:ShowHintArrow() terminal:ShowHintArrow() gone:ShowHintArrow()").unwrap();
    assert_eq!(models(&units), [(1, NavArrow::Explorer), (2, NavArrow::NearUnit)]);
    rt.eval("t", "other:ShowHintArrow()").unwrap();
    assert_eq!(models(&units), [(2, NavArrow::NearUnit), (3, NavArrow::Explorer)]);
    units.hint_arrow_ended(3);
    units.update(TERMINAL, |u| u.dead = true);
    assert!(models(&units).is_empty());
}

#[test]
fn a_units_realm_is_told_once_its_name_is_known() {
    let (rt, units) = runtime();
    units.entered_world();
    units.update(OTHER, |u| u.character = Some((3, 10)));
    units.drain_ui_events();
    rt.eval("t", "other:RequestRealmName() other:RequestRealmName() terminal:RequestRealmName() gone:RequestRealmName()").unwrap();
    assert!(matches!(&units.drain_requests()[..], [ClientRequest::RealmName(m)] if m.realm_id == 3));
    let answer = RealmNameLookupResponse { realm_id: 3, realm_name: "Entity".into() };
    units.apply(&AnyMessage::RealmNameLookupResponse(answer));
    let told: Vec<_> = units.drain_ui_events().iter().map(|e| (e.name, e.args[1].clone())).collect();
    assert_eq!(told[0], ("PlayerRealmName", EventArg::Str("Entity".into())));
    holds(&rt, "not other:HasTextBubble() and not gone:HasTextBubble()");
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
        me:GetBankItems()[1].nBagSlot == 0 and me:GetInventoryItems()[1].nBagSlot == 3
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
fn a_class_resource_is_told_as_a_share() {
    let (rt, units) = runtime();
    units.update(ME, |u| {
        u.resources[1] = 25.0;
        u.resources[8] = 5.0;
        u.props.set(10, 100.0);
        u.props.set(50, 0.0);
    });
    holds(
        &rt,
        r#"
        me:GetSpellMechanicPercentage(1) == 0.25 and me:GetSpellMechanicPercentage(1.9) == 0.25
        me:GetSpellMechanicPercentage(8) == 0 and me:GetSpellMechanicPercentage(11) == 0
        me:GetSpellMechanicPercentage() == 0 and other:GetSpellMechanicPercentage(1) == 0
        gone:GetSpellMechanicPercentage(1) == nil
        me:GetResourceIcon(1) == "" and me:GetResourceTooltip() == ""
        other:GetResourceIcon(1) == nil and gone:GetResourceTooltip(1) == nil
        "#,
    );
}

#[test]
fn a_units_level_has_a_colour() {
    let (rt, units) = runtime();
    // No level differential rows: id 1, the grey.
    holds(
        &rt,
        r#"
        terminal:GetConColor() == CColor.new(0.5, 0.5, 0.5, 1) and gone:GetConColor() == nil
        "#,
    );
    units.set_player(None);
    holds(&rt, "terminal:GetConColor() == nil");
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
        spell:GetPrerequisites() == spell and spell:GetPrerequisites(3) == 3 and none:GetPrerequisites() == nil
        #spell:GetProxyChannelData() == 0 and spell:GetRequiredWorldZone() == nil
        spell:IsNew() == false
        spell:GetAOETargetInfo().nTargetCount == 5 and spell:GetAOETargetInfo().fAngle == 90
        spell:GetAOETargetInfo().eSelectionType == 3 and spell:GetAOETargetInfo().fMaximumRange == 8
        none:GetAOETargetInfo() == nil
        "#,
    );
}

#[test]
fn quest_getters() {
    let (rt, units) = runtime();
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
        quest:GetTrackBlinkTime() == 0 and quest:GetIntroductionText() == ""
        "#,
    );
    rt.eval("t", "quest:SetSelectedInLog() quest:PulseTrackBlinkTime(2)").unwrap();
    holds(&rt, "quest:IsSelectedInLog() and quest:GetTrackBlinkTime() == 0");
    // Only one in the log blinks, and what it says is when that ends.
    units.set_clock(3000);
    let accepted = QuestState { quest_id: QUEST as u16, state: 1, ..Default::default() };
    units.apply(&AnyMessage::QuestState(accepted));
    rt.eval("t", "quest:PulseTrackBlinkTime(2)").unwrap();
    units.set_clock(9000);
    holds(&rt, "quest:GetTrackBlinkTime() == 5 and quest:GetIntroductionText() == 'Help me.'");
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
