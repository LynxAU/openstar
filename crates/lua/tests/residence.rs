//! The housing residences: their messages, `Game.Residence`, `Game.HousingPlot`, `Game.Decor` and the parts of
//! `HousingLib` that need one (`residence.rs`, `decor.rs`, `housing.rs`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::housing::{
    ColorShiftRow, ContributionInfoRow, DecorInfoRow, HouseRow, HousingTables, PlugItemRow, PropertyRow, WallpaperRow,
    WarplotPlugInfoRow,
};
use openstar_lua::map_zone::MapZones;
use openstar_lua::openstar_rules::FormulaRow;
use openstar_lua::openstar_ui::{MouseButton, UiFiles, UiResources, WindowTree};
use openstar_lua::openstar_wire::*;
use openstar_lua::store_offers::{StoreLinkRow, StoreTables};
use openstar_lua::unit::ClientRequest;
use openstar_lua::{HousingLib, LuaRuntime, UnitState, Units};
use openstar_rules::formula::Formulas;

const REALM: u16 = 7;
const ME: u64 = 100;
const HOME: u64 = 5000;
/// The skyplot's property and zone.
const PROPERTY: u32 = 35;
const ZONE: u32 = 1136;
const WORLD: u32 = 1229;

fn tables() -> HousingTables {
    let decor = |id, hook_type, name: &str| DecorInfoRow { id, hook_type, name: name.into(), max_scale: 2.0, ..Default::default() };
    let paper = |id, flags| WallpaperRow { id, name: format!("Paper {id}"), flags, cost: id * 10, currency_type: 1, unlock_index: id, ..Default::default() };
    let plug = |name: &str| PlugItemRow { name: name.into(), tooltip: format!("About {name}"), ..Default::default() };
    HousingTables {
        color_shifts: HashMap::from([(9, ColorShiftRow { name: "Red".into(), ..Default::default() })]),
        decor: vec![
            decor(1, 4, "Roof"),
            decor(2, 2, "Entry"),
            decor(3, 3, "Door"),
            DecorInfoRow { decor_type: 4, limit_category: 2, ..decor(10, 12, "Lamp") },
            DecorInfoRow { flags: 8, ..decor(11, 12, "Chair") },
            decor(12, 22, "Tree"),
            decor(13, 54, "Mannequin"),
            decor(14, 40, "Hooked"),
        ],
        plug_items: HashMap::from([
            (20, PlugItemRow { contributions: [1, 0, 0, 0, 0], ..plug("House") }),
            (21, PlugItemRow { flags: 0x10, next_upgrade: 22, resources_provided: [4, 0, 0, 0, 0], ..plug("Generator") }),
            (22, PlugItemRow { upkeep_type: 1, resources_needed: [4, 0, 0], ..plug("Mine") }),
            (23, PlugItemRow { upkeep_type: 4, contributions: [1, 2, 0, 0, 0], ..plug("Tower") }),
            (24, PlugItemRow { upkeep_type: 2, ..plug("Trap") }),
        ]),
        contributions: HashMap::from([
            (1, ContributionInfoRow { kind: 1, point_requirement: 500, ..Default::default() }),
            (2, ContributionInfoRow { kind: 4, point_requirement: 30, ..Default::default() }),
        ]),
        warplot_plugs: vec![WarplotPlugInfoRow { plug_item: 23, maintenance_cost: 6, ..Default::default() }],
        wallpapers: vec![paper(5, 29), paper(6, 2), paper(7, 0x40), paper(8, 0x100), paper(9, 0x200), paper(30, 1), paper(31, 4),
            WallpaperRow { prerequisite_unlock: 99, ..paper(32, 1) }, WallpaperRow { prerequisite_unlock: 99, upsell: 236, ..paper(33, 0x40) }],
        properties: HashMap::from([
            (PROPERTY, PropertyRow { zone: ZONE, main_socket: 1159, ..Default::default() }),
            (100, PropertyRow { zone: 1161, main_socket: 2304, ..Default::default() }),
            (105, PropertyRow { zone: 1265, main_socket: 2381, ..Default::default() }),
        ]),
        plots: HashMap::from([(165, 42), (166, 2), (167, 1)]),
        houses: HashMap::from([(1, HouseRow { roof: 1, entryway: 2, door: 3, wallpaper: 6 })]),
        decor_types: vec![(1, "Doors".into(), "BAKED - Doors".into()), (2, "Traps".into(), "WARPLOT - Trap".into())],
        decor_limits: HashMap::from([(2, 40)]),
        ..Default::default()
    }
}

struct World {
    units: Rc<Units>,
    rt: LuaRuntime,
}

impl World {
    /// The player on a skyplot map.
    fn new() -> World {
        World::with(tables())
    }

    fn with(tables: HousingTables) -> World {
        let row = |ints| FormulaRow { ints, ..Default::default() };
        let formulas = Formulas::from_rows([
            (0x40b, row([1000, 100, 5000, 0, 0])),
            (0x449, row([500, 4000, 0, 0, 0])),
            (0x49a, row([450, 0, 0, 0, 0])),
            (1099, FormulaRow { floats: [-60.0, -300.0, 0.0, 0.0, 0.0], ..Default::default() }),
        ]);
        let types = HashMap::from([(WORLD, 5)]);
        let units = Units::new(formulas)
            .with_housing_tables(tables)
            .with_store_tables(StoreTables {
                links: HashMap::from([(226, StoreLinkRow { category: 0, account_item: 236 })]),
                ..Default::default()
            })
            .with_map_zones(MapZones::new(vec![], Default::default(), types));
        let units = Rc::new(units);
        units.insert(1, UnitState { kind: 20, character: Some((REALM, ME)), ..Default::default() });
        units.set_player(Some(1));
        units.set_current_world(WORLD);
        units.set_player_zone(ZONE);
        let mut rt = LuaRuntime::new().unwrap();
        rt.attach_units(Rc::clone(&units));
        rt.register(HousingLib).unwrap();
        units.drain_ui_events();
        World { units, rt }
    }

    /// The same with the player's own house on it: a house, a generator and an empty plot.
    fn home() -> World {
        World::home_with(tables())
    }

    fn home_with(tables: HousingTables) -> World {
        let w = World::with(tables);
        w.units.apply(&residences(vec![record(HOME, ME)]));
        w.units.apply(&plots(vec![plot(165, 20), plot(166, 21), plot(167, 0)]));
        w.units.drain_ui_events();
        w
    }

    fn eval(&self, code: &str) -> String {
        let code = format!("local H = require('HousingLib'); local r = H.GetResidence(); {code}");
        let out = self.rt.eval("t", &code).unwrap();
        let text = |v: &mlua::Value| match v {
            mlua::Value::String(s) => s.to_string_lossy(),
            mlua::Value::Integer(i) => i.to_string(),
            mlua::Value::Number(n) => n.to_string(),
            mlua::Value::Boolean(b) => b.to_string(),
            mlua::Value::Nil => "nil".into(),
            other => format!("{other:?}"),
        };
        out.iter().map(text).collect::<Vec<_>>().join(",")
    }

    fn events(&self) -> Vec<String> {
        self.units.drain_ui_events().into_iter().map(|e| format!("{}{:?}", e.name, e.args)).collect()
    }

    fn requests(&self) -> Vec<ClientRequest> {
        self.units.drain_requests()
    }
}

fn ident(id: u64) -> HousingIdentity {
    HousingIdentity { realm_id: REALM, id }
}

fn record(id: u64, owner: u64) -> HousingResidenceRecord {
    HousingResidenceRecord {
        residence: ident(id),
        owner_character_id: owner,
        residence_type: 1,
        name: "Home".into(),
        property_info_id: PROPERTY,
        residence_info_id: 1,
        exterior_wallpaper: 6,
        entryway: 2,
        roof: 1,
        door: 3,
        sky: 7,
        music: 8,
        ground: 9,
        flags: 1,
        harvest_split: 2,
        garden_split: 3,
        ..Default::default()
    }
}

fn residences(records: Vec<HousingResidenceRecord>) -> AnyMessage {
    AnyMessage::HousingResidenceRecords(HousingResidenceRecords { records })
}

fn plot(info: u32, plug: u32) -> HousingPlotRecord {
    HousingPlotRecord { plot_info_id: info, plug_item_id: plug, state: if plug == 0 { 0 } else { 4 }, ..Default::default() }
}

fn plots(plots: Vec<HousingPlotRecord>) -> AnyMessage {
    AnyMessage::HousingPlotRecords(HousingPlotRecords { residence: ident(HOME), plots })
}

fn decor(id: u64, wire: u32, info: u32, y: f32) -> DecorEntry {
    DecorEntry {
        residence: ident(HOME),
        decor_id: id,
        decor_type: wire,
        info_id: info,
        scale: 1.0,
        position: [1.0, y, 3.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        ..Default::default()
    }
}

fn decor_records(entries: Vec<DecorEntry>) -> AnyMessage {
    AnyMessage::HousingDecorRecords(HousingDecorRecords { pending: 0, entries })
}

#[test]
fn the_own_residence_arrives() {
    let w = World::new();
    assert_eq!(w.eval("return r, H.GetResidenceCount(), H.IsOnMyResidence()"), "nil,0,false");
    w.units.apply(&residences(vec![record(HOME, ME)]));
    assert_eq!(
        w.events(),
        [
            "HousingPanelControlClose[]".into(),
            format!("HousingPanelControlOpen[Int({PROPERTY}), Int({ZONE}), Bool(false)]"),
            "HousingPlotsRecieved[]".into(),
            "HousingOwnershipRecieved[]".into(),
            "HousingPropertiesRecieved[]".into(),
        ]
    );
    assert_eq!(w.eval("return H.GetResidenceCount(), H.IsOnMyResidence(), r:GetPropertyName(), r:GetPlotCount()"), "1,true,Home,0");
    assert_eq!(w.eval("return r:IsWarplotResidence(), r:IsCommunityResidence(), r:GetResidencePrivileges(), r:CanDeleteDecor()"), "false,false,1,true");
    assert_eq!(w.eval("return r:GetNeighborHarvestSplit(), r:GetNeighborGardenSplit(), r:IsGroundClutterHidden(), r:AreSkyplotsHidden()"), "2,3,true,false");
    // A record of an unknown property is left out.
    w.units.apply(&residences(vec![HousingResidenceRecord { property_info_id: 1, ..record(1, 2) }]));
    assert_eq!(w.events(), ["HousingPropertiesRecieved[]"]);
    assert_eq!(w.eval("return H.GetResidenceCount()"), "1");
    // Taken away: the object over it answers as for none.
    w.rt.eval("t", "gone = require('HousingLib').GetResidence()").unwrap();
    w.units.apply(&residences(vec![HousingResidenceRecord { remove: true, ..record(HOME, ME) }]));
    assert_eq!(w.events(), ["HousingOwnershipRecieved[]", "HousingPropertiesRecieved[]"]);
    assert_eq!(w.eval("return gone:GetPropertyName(), gone:GetPlotCount(), gone:IsGroundClutterHidden(), r"), "nil,0,false,nil");
    // One to remove that is not listed ends the message.
    w.units.apply(&residences(vec![HousingResidenceRecord { remove: true, ..record(HOME, ME) }]));
    assert!(w.events().is_empty());
}

#[test]
fn the_current_residence_is_where_the_player_stands() {
    let w = World::new();
    let community = HousingResidenceRecord { residence_type: 5, property_info_id: 105, ..record(1, 0) };
    let mine = HousingResidenceRecord { property_info_id: 100, name: "Mine".into(), ..record(HOME, ME) };
    w.units.apply(&residences(vec![community, mine]));
    // Neither: with a community listed there is none, else the player's own.
    assert_eq!(w.eval("return r, H.IsMyResidenceOnCommunity()"), "nil,true");
    w.units.set_player_zone(1161);
    assert_eq!(w.eval("return r:GetPropertyName(), H.IsOnMyResidence()"), "Mine,true");
    w.units.set_player_zone(1265);
    assert_eq!(w.eval("return r:IsCommunityResidence(), H.IsOnMyResidence()"), "true,false");
}

#[test]
fn the_own_residence_is_the_characters() {
    let w = World::new();
    // The character the world is entered with, whatever the player's unit says; and of the same realm.
    w.units.set_own_character(REALM, 77);
    w.units.apply(&residences(vec![record(HOME, 77)]));
    assert_eq!(w.eval("return H.IsOnMyResidence()"), "true");
    w.units.set_own_character(REALM + 1, 77);
    assert_eq!(w.eval("return H.IsOnMyResidence()"), "false");
    // 0x010E names the residence that is renamed, not the one that is the player's.
    w.units.set_own_character(REALM, 78);
    w.units.apply(&AnyMessage::HousingIdentifiers(HousingIdentifiers { owned_residence_id: HOME, unknown_8: 0, flags: 0 }));
    assert_eq!(w.eval("return H.IsOnMyResidence()"), "false");
}

#[test]
fn the_panels_follow_the_player() {
    let w = World::home();
    let open = |inside| format!("HousingPanelControlOpen[Int({PROPERTY}), Int({ZONE}), Bool({inside})]");
    let refreshed = |w: &World| {
        w.eval("H.RefreshUI()");
        w.events()
    };
    // Opening them makes the customization simple; one that was chosen stays.
    assert_eq!(w.eval("return r:GetCustomizationMode()"), "4");
    assert_eq!(refreshed(&w), ["HousingPanelControlClose[]".to_string(), open(false)]);
    w.eval("r:SetCustomizationMode(3)");
    refreshed(&w);
    assert_eq!(w.eval("return r:GetCustomizationMode()"), "3");
    // Off the land they close, and nothing is customized.
    w.units.set_player_zone(9);
    assert_eq!(w.events(), ["HousingPanelControlClose[]", "WarPartyBattleClose[]"]);
    assert_eq!(w.eval("return r:GetCustomizationMode()"), "1");
}

#[test]
fn a_visitor_may_edit_by_privilege_only() {
    let w = World::new();
    w.units.apply(&residences(vec![record(HOME, 55)]));
    w.events();
    // The mode is stored and told all the same, but the server does not hear of it.
    assert_eq!(w.eval("H.SetEditMode(true); return H.IsInEditMode(), r:GetResidencePrivileges(), r:CanDeleteDecor()"), "true,2,false");
    assert_eq!(w.events(), ["HousingEditModeChanged[Bool(true)]"]);
    w.eval("H.SetEditMode(false)");
    w.events();
    assert!(w.requests().is_empty());
    let privilege = |p| AnyMessage::HousingResidencePrivilege(HousingResidencePrivilege { residence: ident(HOME), privilege: p });
    w.units.apply(&privilege(1));
    let close = || "HousingPanelControlClose[]".to_string();
    let open = || format!("HousingPanelControlOpen[Int({PROPERTY}), Int({ZONE}), Bool(false)]");
    assert_eq!(w.events(), [close(), open(), "HousingOwnershipRecieved[]".into(), close(), open()]);
    assert_eq!(w.eval("H.SetEditMode(true); return H.IsInEditMode()"), "true");
    assert_eq!(w.events(), ["HousingEditModeChanged[Bool(true)]"]);
    let sent = SetResidenceEditMode { residence: ident(HOME), enabled: true };
    assert_eq!(w.requests(), [ClientRequest::SetResidenceEditMode(sent)]);
    // The panels are for whoever stands there, so they come back when the right goes.
    w.units.apply(&privilege(0));
    assert_eq!(w.events(), [close(), close(), open(), close(), open()]);
}

#[test]
fn plots_show_their_plugs() {
    let w = World::home();
    assert_eq!(w.eval("return r:GetPlotCount(), select('#', H.GetPlot(4)), H.GetPlot(2):GetIndex()"), "3,0,2");
    assert_eq!(
        w.eval("local p = H.GetPlot(2); return p:GetPlugName(), p:GetPlugTooltip(), p:GetPlugItemId(), p:GetPlotType(), p:GetPlugFacing()"),
        "Generator,About Generator,21,2,0"
    );
    assert_eq!(
        w.eval("local p = H.GetPlot(2); return p:IsBuilding(), p:IsActive(), p:HasUpgrade(), p:NeedsRepair(), p:CanBeRotated(), p:GetUpkeepType()"),
        "false,true,true,false,true,0"
    );
    assert_eq!(w.eval("return H.GetPlot(2):GetPlugItemUpgrade().strName, H.GetPlot(1):GetPlugItemUpgrade()"), "Mine,nil");
    // An empty plot.
    assert_eq!(w.eval("local p = H.GetPlot(3); return p:GetPlugName(), p:GetPlugItemId(), p:IsActive(), p:HasUpgrade()"), "nil,0,true,false");
}

#[test]
fn a_plug_is_built_and_then_there() {
    let w = World::home();
    // The plug on plot 3 comes building; the house was built before.
    let building = HousingPlotRecord { state: 1, build_days: 0.5, ..plot(167, 23) };
    w.units.apply(&plots(vec![plot(165, 20), plot(166, 21), building]));
    assert_eq!(w.events(), ["HousingBuildStarted[Int(3)]", "HousingPlotsRecieved[]"]);
    assert_eq!(w.eval("local p = H.GetPlot(3); return p:IsBuilding(), p:GetBuildTimeRemaining()"), "true,43200");
    w.units.set_clock(3_600_000);
    assert_eq!(w.eval("return H.GetPlot(3):GetBuildTimeRemaining()"), "39600");
    let stage = |index, state| {
        let m = HousingPlotPresentationUpdate { residence: ident(HOME), plot_index: index, build_stage: 1, state };
        w.units.apply(&AnyMessage::HousingPlotPresentationUpdate(m));
        w.events()
    };
    // A further stage says nothing, nor does state 0 or a plot that is not there.
    assert!(stage(2, 2).is_empty() && stage(2, 0).is_empty() && stage(9, 4).is_empty());
    assert!(stage(2, 4).is_empty());
    assert_eq!(w.eval("return H.GetPlot(3):IsBuilding()"), "false");
    // The house says when it is there.
    assert_eq!(stage(0, 1), ["HousingBuildStarted[Int(1)]"]);
    assert_eq!(stage(0, 4), ["HousingBuildComplete[Int(1)]"]);
    // Another plug on a built plot ends the one before it.
    w.units.apply(&plots(vec![plot(165, 20), plot(166, 24)]));
    assert_eq!(w.events(), ["HousingBuildComplete[Int(2)]", "HousingPlotsRecieved[]"]);
    // The event comes for a residence that is not listed, too.
    w.units.apply(&AnyMessage::HousingPlotRecords(HousingPlotRecords { residence: ident(9), plots: vec![] }));
    assert_eq!(w.events(), ["HousingPlotsRecieved[]"]);
}

#[test]
fn upkeep_and_repairs() {
    let w = World::home();
    let timed = HousingPlotRecord { upkeep_days: 1.0, ..plot(166, 22) };
    let short = HousingPlotRecord { contribution_totals: [500, 10, 0, 0, 0], charges_remaining: 3, ..plot(167, 23) };
    w.units.apply(&plots(vec![plot(165, 20), timed, short]));
    assert_eq!(w.eval("local p = H.GetPlot(2); return p:IsActive(), p:GetTimeRemaining()"), "true,86400");
    w.units.set_clock(86_400_001);
    assert_eq!(w.eval("local p = H.GetPlot(2); return p:IsActive(), p:GetTimeRemaining()"), "false,0");
    assert_eq!(w.eval("local p = H.GetPlot(3); return p:NeedsRepair(), p:GetChargesRemaining(), p:GetUpkeepType()"), "true,3,4");
    assert_eq!(
        w.eval("local c = H.GetPlot(3):GetRepairCosts(); return #c, c[1].eType, c[1].nRequiredCost, c[2].eType, c[2].nRequiredCost, c[2].strName"),
        "2,1,0,4,20,Tower"
    );
    assert_eq!(
        w.eval("local c = H.GetPlot(3):GetRepairCosts()[2]; return c.nPlotInfoId, c.nRequiredPoints, c.nCurrentPoints, c.nPointValue"),
        "167,30,10,0"
    );
    // The client looks the row up by its place, which is the plug's id: none for these.
    assert_eq!(w.eval("return H.GetPlot(3):GetWarplotPlugInfo(), H.GetPlot(1):GetWarplotPlugInfo()"), "nil,nil");
    // No charges left; an empty plot gives the first row.
    w.units.apply(&plots(vec![plot(165, 20), plot(166, 24), plot(167, 0)]));
    assert_eq!(w.eval("return H.GetPlot(3):GetWarplotPlugInfo().nMaintenanceCost"), "6");
    assert_eq!(w.eval("return H.GetPlot(2):IsActive()"), "false");
}

#[test]
fn plugs_are_placed_turned_removed_and_repaired() {
    let w = World::home();
    let sent = |w: &World| {
        let one = |r: ClientRequest| match r {
            ClientRequest::UpdateHousingPlug(m) => (m.op, m.plot_info_id, m.plug_item_id, m.facing, m.costs.map(|c| c.words[0])),
            other => panic!("{other:?}"),
        };
        w.requests().into_iter().map(one).collect::<Vec<_>>()
    };
    // An empty plot takes it at once, facing the default way.
    w.eval("H.GetPlot(3):PlacePlug(23)");
    assert_eq!(w.events(), ["HousingBuildStarted[Int(3)]"]);
    assert_eq!(sent(&w), [(1, 167, 23, 4, [500, 30, 0, 0, 0])]);
    // Another one asks first.
    w.eval("H.GetPlot(1):PlacePlug(23)");
    assert_eq!(w.events(), ["HousingConfirmReplace[Int(165), Int(23)]"]);
    assert!(sent(&w).is_empty());
    w.eval("H.GetPlot(1):PlacePlug(23, true)");
    assert_eq!(sent(&w), [(1, 165, 23, 4, [500, 30, 0, 0, 0])]);
    w.events();
    // Only a plug that turns does, and only to another side.
    w.eval("H.GetPlot(2):SetPlugRotation(0); H.GetPlot(1):SetPlugRotation(2)");
    assert!(w.events().is_empty() && sent(&w).is_empty());
    w.eval("H.GetPlot(2):SetPlugRotation(2)");
    assert_eq!(sent(&w), [(1, 166, 21, 2, [0; 5])]);
    w.events();
    // One that works and needs no repair is left alone.
    w.eval("H.GetPlot(2):RemovePlug(); H.GetPlot(1):RepairPlug()");
    assert_eq!(sent(&w), [(2, 166, 0, 0, [0; 5])]);
    w.units.apply(&plots(vec![plot(165, 20), plot(166, 21), plot(167, 23)]));
    w.eval("H.GetPlot(3):RepairPlug()");
    assert_eq!(sent(&w), [(4, 167, 0, 0, [500, 30, 0, 0, 0])]);
    // The mine needs what the generator gives.
    w.units.apply(&plots(vec![plot(165, 20), plot(166, 21), plot(167, 22)]));
    w.events();
    w.eval("H.GetPlot(2):RemovePlug(); H.GetPlot(2):PlacePlug(23, true)");
    assert_eq!(w.events(), ["HousingTheseResourcesRequired[]", "HousingTheseResourcesRequired[]"]);
    assert!(sent(&w).is_empty());
}

#[test]
fn decor_is_placed_and_crated() {
    let w = World::home();
    w.units.apply(&decor_records(vec![
        decor((1 << 32) | 5, 0, 10, 0.0),
        decor(6, 0, 10, 0.0),
        decor(7, 4, 10, 2.0),
        decor(8, 4, 11, -200.0),
        // Skipped by the client.
        decor(9, 5, 11, 0.0),
    ]));
    let handles = 1u32 << 24;
    let changed = |h: u32| format!("HousingMyResidenceDecorChanged[Decor({h})]");
    assert_eq!(w.events(), [changed(0), changed(0), changed(handles + 1), changed(handles + 2)]);
    assert_eq!(w.eval("return r:GetNumPlacedDecorExterior(), r:GetNumPlacedDecorInterior(), r:GetNumCratedDecor(), r:GetNumOwnedDecor()"), "1,1,2,4");
    assert_eq!(w.eval("return r:GetMaxOwnedDecor(), r:GetCurrentMaxPlacedDecorInterior(), r:GetCurrentMaxPlacedDecorExterior()"), "1000,450,500");
    assert_eq!(w.eval("return r:GetMaxPlacedDecorInterior(), r:GetMaxPlacedDecorExterior()"), "450,500");
    assert_eq!(w.eval("return r:GetNumPlacedDecorFromCategory(2), r:GetMaxPlacedDecorFromCategory(2), select('#', r:GetMaxPlacedDecorFromCategory(3))"), "1,40,0");
    // The crate by kind, with each decor's id in two halves.
    assert_eq!(
        w.eval("local l = r:GetDecorCrateList(''); local e = l[1]; local d = e.tDecorItems[1]
                return #l, e.nId, e.strName, e.eDecorType, e.nCount, d.nDecorId, d.nDecorIdHi, d.idColorShift"),
        "1,10,Lamp,4,2,5,1,0"
    );
    // Its cost, but not in what.
    assert_eq!(w.eval("local e = r:GetDecorCrateList('')[1]; return e.nCost, e.eCurrencyType, e.eGroupCurrencyType"), "0,nil,nil");
    assert_eq!(w.eval("return #r:GetDecorCrateList('lamp'), #r:GetDecorCrateList('am')"), "0,1");
    assert_eq!(w.eval("local l = r:GetPlacedDecorList(); return #l, l[1]:GetName(), l[2]:GetName(), #r:GetPlacedDecorList('Cha')"), "2,Lamp,Chair,1");
    assert_eq!(
        w.eval("local d = r:GetDecorById(7, 0); return d:GetName(), d:GetDecorInfoId(), d:GetDecorType(), d:GetHookType(), d:IsPreview(), d:GetId()"),
        "Lamp,10,4,5,false,7,0"
    );
    assert_eq!(w.eval("local d = r:GetDecorById(77, 0); return d:GetHandle(), d:GetName(), r:GetDecorByHandle(12345):GetHandle()"), "0,,0");
    // A plug taken off its plot puts what stood on it in the crate; removal by a record without a decor info.
    w.units.apply(&AnyMessage::HousingPlotDecorCrated(HousingPlotDecorCrated { residence: ident(HOME), plot_index: 0 }));
    assert_eq!(w.events(), [changed(0)]);
    assert_eq!(w.eval("return r:GetNumCratedDecor(), #r:GetPlacedDecorList()"), "4,0");
    w.units.apply(&decor_records(vec![decor(7, 4, 0, 0.0)]));
    assert_eq!(w.events(), [changed(0)]);
    assert_eq!(w.eval("return r:GetNumCratedDecor()"), "3");
}

#[test]
fn placed_decor_is_edited_and_sent() {
    let w = World::home();
    w.units.apply(&decor_records(vec![decor(7, 4, 10, 2.0), decor(8, 6, 12, 2.0)]));
    w.events();
    let one = |w: &World| {
        let mut r = w.requests();
        assert_eq!(r.len(), 1, "{r:?}");
        match r.remove(0) {
            ClientRequest::UpdateHousingDecor(m) => (m.mode, m.entries[0].clone(), m.flags),
            other => panic!("{other:?}"),
        }
    };
    let handle = (1 << 24) + 1;
    // Not moved: nothing to send.
    w.rt.eval("t", "d = require('HousingLib').GetResidence():GetDecorById(7, 0); d:Select(); d:Place()").unwrap();
    assert!(w.requests().is_empty());
    let changed = format!("HousingMyResidenceDecorChanged[Decor({handle})]");
    assert_eq!(w.events(), [changed.clone()]);
    // No decor is being edited now, so there is nothing to move.
    w.eval("d:SetPosition(4, 5, 6)");
    assert!(w.events().is_empty());
    // Moved, turned and scaled within its limits, each told; the one being edited, whichever it is asked of.
    w.eval("d:Select(); r:GetDecorById(8, 0):SetPosition(4, 5, 6); d:SetScale(9); d:SetRotation(10, 20, 30); d:SetColor(9); d:SetColor(1234)");
    assert_eq!(w.events(), vec![format!("HousingFreePlaceDecorMoving[Decor({handle})]"); 3]);
    assert_eq!(
        w.eval("local i = d:GetDecorIconInfo(); return i.fWorldPosX, i.fWorldPosY, i.fWorldPosZ, i.fScaleCurrent, i.fScaleMax,
                math.floor(i.fPitch + 0.5), math.floor(i.fRoll + 0.5), math.floor(i.fYaw + 0.5), d:GetDecorColor(), d:GetSavedDecorColor(),
                r:GetSelectedDecor() == d"),
        "4,5,6,2,2,10,20,30,9,0,true"
    );
    // A new colour is not placed for nothing.
    w.eval("d:Place()");
    assert!(w.requests().is_empty() && w.events()[0].starts_with("GenericError[Int(103)"));
    w.eval("d:RevertDecorColor(); d:Place(true)");
    let (mode, e, tokens) = one(&w);
    assert_eq!((mode, e.decor_id, e.decor_type, e.info_id, e.position, e.scale, e.color), (1, 7, 4, 10, [4.0, 5.0, 6.0], 2.0, 0));
    assert_eq!((tokens, e.residence), (vec![false], ident(HOME)));
    // The server's record ends the edit.
    w.units.apply(&decor_records(vec![decor(7, 4, 10, 2.0)]));
    assert_eq!(w.eval("return select('#', r:GetSelectedDecor())"), "0");
    // Let go it stays where it was put, given up it goes back.
    w.eval("d:Select(); d:SetPosition(4, 5, 6); d:Deselect()");
    assert_eq!(w.eval("return d:GetDecorIconInfo().fWorldPosX, select('#', r:GetSelectedDecor())"), "4,0");
    w.eval("d:CancelTransform()");
    assert_eq!(w.eval("return d:GetDecorIconInfo().fWorldPosX, d:GetDecorColor()"), "1,0");
    w.eval("d:Crate()");
    let (mode, e, _) = one(&w);
    assert_eq!((mode, e.decor_id, e.decor_type), (1, 7, 0));
    w.eval("d:DestroyDecor()");
    assert_eq!((one(&w).0, w.eval("return d:GetName()")), (2, "Lamp".into()));
    // Linked, as the server then says.
    w.eval("d:Link(r:GetDecorById(8, 0))");
    assert_eq!(one(&w).1.parent_decor_id, 8);
    w.units.apply(&decor_records(vec![DecorEntry { parent_decor_id: 8, ..decor(7, 4, 10, 2.0) }]));
    assert_eq!(w.eval("local p = r:GetDecorById(8, 0); return d:IsChild(), p:IsParent(), d:GetParent() == p, #p:GetChildren(), p:IsChild()"), "true,true,true,1,false");
    w.eval("r:GetDecorById(8, 0):UnlinkAllChildren()");
    let (_, e, _) = one(&w);
    assert_eq!((e.decor_id, e.parent_decor_id), (7, 0));
    // The other decor goes into the crate and unlinks this one in the same message.
    w.eval("r:GetDecorById(8, 0):Crate()");
    let ClientRequest::UpdateHousingDecor(m) = w.requests().remove(0) else { panic!() };
    let sent: Vec<_> = m.entries.iter().map(|e| (e.decor_id, e.decor_type, e.parent_decor_id)).collect();
    assert_eq!((m.mode, sent, m.flags), (1, vec![(8, 0, 0), (7, 4, 0)], vec![false, false]));
    // Placed, it takes the linked one with it, which here did not move.
    w.events();
    w.eval("local p = r:GetDecorById(8, 0); p:Select(); p:SetPosition(1, 3, 3); p:Place()");
    assert_eq!(one(&w).1.decor_id, 8);
    assert_eq!(w.events().last(), Some(&changed));
}

#[test]
fn decor_keeps_to_its_side_of_the_ground() {
    let w = World::home();
    w.units.apply(&decor_records(vec![decor(7, 4, 10, 2.0), decor(8, 4, 10, -200.0)]));
    let valid = |id: u32, y: i32| {
        w.eval(&format!("local d = r:GetDecorById({id}, 0); d:Select(); d:SetPosition(1, {y}, 3); return d:ValidatePlacement()"))
    };
    // Without `GameFormula` 976, 30 above the surface is the highest.
    assert_eq!([valid(7, 30), valid(7, 31), valid(7, -59), valid(7, -60)], ["true", "false", "true", "false"]);
    assert_eq!([valid(8, -61), valid(8, -60), valid(8, 5)], ["true", "false", "false"]);
    w.events();
    w.eval("r:GetDecorById(8, 0):Place()");
    assert!(w.requests().is_empty() && w.events()[0].starts_with("GenericError[Int(103)"));
}

struct Files(&'static str);

impl UiFiles for Files {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        path.eq_ignore_ascii_case("UI/Test/Test.xml").then(|| self.0.as_bytes().to_vec())
    }
    fn list(&self, _dir: &str) -> Vec<String> {
        Vec::new()
    }
}

const FORMS: &str = r#"<Forms>
  <Form Class="Window" Name="Main" LAnchorPoint="0" TAnchorPoint="0" RAnchorPoint="1" BAnchorPoint="1">
    <Control Class="ActionConfirmButton" Name="Confirm" ButtonType="PushButton" LAnchorOffset="10" TAnchorOffset="10"
             RAnchorOffset="50" BAnchorOffset="50">
      <Event Name="HousingColorShifted" Function="OnShifted"/>
    </Control>
    <Control Class="ActionBarButton" Name="Slot" ContentType="SBar" ContentId="85" LAnchorOffset="110" TAnchorOffset="10"
             RAnchorOffset="150" BAnchorOffset="50"/>
  </Form>
</Forms>"#;

/// The forms on the screen, with the confirm button as `F` and how often it was told in `T`.
fn with_forms(w: &mut World) -> Rc<RefCell<WindowTree>> {
    let tree = Rc::new(RefCell::new(WindowTree::new(&["DefaultStratum"])));
    let res = Rc::new(RefCell::new(UiResources::empty()));
    w.rt.attach_ui(tree.clone(), res.clone(), Rc::new(Files(FORMS)));
    let script = br#"
        T = 0
        X = { OnShifted = function() T = T + 1 end }
        W = Apollo.LoadForm(XmlDoc.CreateFromFile("UI/Test/Test.xml"), "Main", nil, X)
        F = W:FindChild("Confirm")
    "#;
    w.rt.exec("Test", "t.lua", script).unwrap();
    tree.borrow_mut().set_screen_size(800.0, 600.0);
    tree.borrow_mut().layout(&res.borrow());
    tree
}

fn click(w: &World, tree: &RefCell<WindowTree>, x: f32) -> Vec<ClientRequest> {
    w.events();
    tree.borrow_mut().mouse_move(x, 20.0);
    tree.borrow_mut().mouse_button(MouseButton::Left, true);
    tree.borrow_mut().mouse_button(MouseButton::Left, false);
    w.rt.dispatch_ui_events();
    w.requests()
}

#[test]
fn a_command_on_a_floating_bar_is_pressed() {
    let mut w = World::home();
    let tree = with_forms(&mut w);
    let bar = ActionBarShortcutDynamic { bar_index: 7, unit_id: 0, object_ids: vec![30, 32], shortcut_types: vec![3, 3] };
    w.units.apply(&AnyMessage::ActionBarShortcutDynamic(bar));
    click(&w, &tree, 120.0);
    assert_eq!(w.events(), ["HousingButtonCrate[]"]);
    // A shortcut of another type with the same number is no command.
    let bar = ActionBarShortcutDynamic { bar_index: 7, unit_id: 0, object_ids: vec![30, 32], shortcut_types: vec![6, 6] };
    w.units.apply(&AnyMessage::ActionBarShortcutDynamic(bar));
    click(&w, &tree, 120.0);
    assert!(w.events().is_empty());
}

#[test]
fn a_dye_is_paid_for_on_a_confirm_button() {
    let mut w = World::home();
    w.units.apply(&decor_records(vec![decor(7, 4, 10, 2.0)]));
    let tree = with_forms(&mut w);
    // The decor being edited, in its new colour, for tokens.
    w.eval("local d = r:GetDecorById(7, 0); d:Select(); d:SetColor(9); F:SetActionData(38, d, true)");
    let sent = click(&w, &tree, 20.0);
    let [ClientRequest::UpdateHousingDecor(m)] = sent.as_slice() else { panic!("{sent:?}") };
    assert_eq!((m.mode, m.entries[0].decor_id, m.entries[0].color, m.flags.clone()), (1, 7, 9, vec![true]));
    assert_eq!(w.eval("return T, select('#', r:GetSelectedDecor())"), "1,0");
    // A preview is bought in its colour and goes.
    w.eval("local p = H.PreviewVendorDecorAtLocation(10, 1, 2, 3, 0, 0, 0, 1); p:SetColor(9); F:SetActionData(39, false, p, false)");
    let sent = click(&w, &tree, 20.0);
    let [ClientRequest::UpdateHousingDecor(m)] = sent.as_slice() else { panic!("{sent:?}") };
    assert_eq!((m.mode, m.entries[0].decor_type, m.entries[0].color, m.flags.clone()), (0, 4, 9, vec![false]));
    assert_eq!(w.eval("return T, r:GetNumPlacedDecorExterior()"), "2,1");
    // One into the crate, which is not paid for in tokens.
    w.eval("F:SetActionData(39, true, 10, 9, true)");
    let sent = click(&w, &tree, 20.0);
    let [ClientRequest::UpdateHousingDecor(m)] = sent.as_slice() else { panic!("{sent:?}") };
    assert_eq!((m.mode, m.entries[0].decor_type, m.entries[0].info_id, m.entries[0].color, m.flags.clone()), (0, 0, 10, 9, vec![false]));
    // A colour or a decor there is not is refused.
    for (args, why) in [("39, true, 10, 8, true", "not a valid color shift id"), ("38, nil, true", "not a valid decor")] {
        let e = w.rt.eval("t", &format!("F:SetActionData({args})")).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    }
}

/// The stock `HousingDecorate:OnBuyToCrateBtn` buys the decor again without its dye when its button is told of the purchase.
#[test]
fn a_dyed_decor_is_bought_into_the_crate_once() {
    let mut w = World::home();
    let tree = with_forms(&mut w);
    w.eval("X.OnShifted = function() T = T + 1 H.PurchaseDecorIntoCrate(10) end F:SetActionData(39, true, 10, 9, false)");
    let sent = click(&w, &tree, 20.0);
    let [ClientRequest::UpdateHousingDecor(m)] = sent.as_slice() else { panic!("{sent:?}") };
    assert_eq!((m.entries.len(), m.entries[0].info_id, m.entries[0].color), (1, 10, 9));
    assert_eq!(w.eval("return T"), "0");
}

#[test]
fn previews_are_placed_where_they_are_put() {
    let w = World::home();
    // Without a place it cannot be placed: the client's error, and nothing sent.
    w.rt.eval("t", "p = require('HousingLib').PreviewVendorDecor(10)").unwrap();
    assert_eq!(w.eval("return p:IsPreview(), p:ValidatePlacement(), p:GetName(), r:GetNumOwnedDecor(), #r:GetPlacedDecorList()"), "true,false,Lamp,0,1");
    let handle = (1 << 24) + 1;
    assert_eq!(w.events(), [format!("HousingFreePlaceDecorPlaced[Decor({handle})]")]);
    w.eval("p:Place()");
    assert!(w.requests().is_empty());
    assert!(w.events()[0].starts_with("GenericError[Int(103)"));
    w.eval("p:SetPosition(1, 2, 3)");
    assert_eq!(w.events(), [format!("HousingFreePlaceDecorMoving[Decor({handle})]"), format!("HousingFreePlaceDecorPlaced[Decor({handle})]")]);
    // A bad place is not taken, and nothing says so but the check: far under the house, and too high.
    for bad in ["1475, -715, 1443", "1, 1000, 3"] {
        assert_eq!(w.eval(&format!("p:SetPosition({bad}); return p:ValidatePlacement(), p:GetDecorIconInfo().fWorldPosY")), "false,2");
        assert!(w.events().is_empty());
        w.eval("p:Place()");
        assert!(w.requests().is_empty());
        w.events();
    }
    w.eval("p:SetPosition(1, 2, 3)");
    assert_eq!(w.eval("return p:ValidatePlacement()"), "true");
    w.eval("p:Place()");
    let ClientRequest::UpdateHousingDecor(m) = w.requests().remove(0) else { panic!() };
    assert_eq!((m.mode, m.entries[0].decor_id, m.entries[0].decor_type, m.entries[0].position), (0, 0, 4, [1.0, 2.0, 3.0]));
    assert_eq!(w.eval("return p:GetName()"), "");
    // One from the crate keeps its id.
    w.units.apply(&decor_records(vec![DecorEntry { color: 9, ..decor(6, 0, 12, 0.0) }]));
    w.events();
    w.rt.eval("t", "p = require('HousingLib').PreviewCrateDecorAtLocation(6, 0, 1, 2, 3, 90, 0, 0, 1.5)").unwrap();
    assert_eq!(w.eval("return p:GetHookType(), p:GetDecorColor(), p:GetId()"), "9,9,6,0");
    w.eval("p:Place()");
    let ClientRequest::UpdateHousingDecor(m) = w.requests().remove(0) else { panic!() };
    assert_eq!((m.mode, m.entries[0].decor_id, m.entries[0].decor_type, m.entries[0].scale), (1, 6, 6, 1.5));
    // It is the decor once the server has placed it.
    w.units.apply(&decor_records(vec![decor(6, 6, 12, 2.0)]));
    assert_eq!(w.eval("return p:IsPreview(), r:GetNumCratedDecor(), #r:GetPlacedDecorList()"), "false,0,1");
    // Selecting any decor drops the preview there is.
    assert_eq!(w.eval("local q = H.PreviewVendorDecor(10); p:Select(); return q:GetName(), r:GetSelectedDecor() == p"), ",true");
    // No preview of a decor that hangs on a hook, nor of one that is not in the crate.
    assert_eq!(w.eval("return H.PreviewVendorDecor(14):GetHandle(), H.PreviewCrateDecor(66, 0):GetHandle()"), "0,0");
}

#[test]
fn a_preview_starts_where_the_player_stands() {
    let mut tables = tables();
    let property = tables.properties.get_mut(&PROPERTY).unwrap();
    (property.main_bounds, property.facing) = ([1069, 1068, 1071, 1070], 2);
    let w = World::home_with(tables);
    let place = "local i = H.PreviewVendorDecor(10):GetDecorIconInfo(); return math.floor(i.fWorldPosX + 0.5), i.fWorldPosY, \
        math.floor(i.fWorldPosZ + 0.5), math.floor(i.fYaw + 0.5), r:GetPlacedDecorList()[1]:ValidatePlacement()";
    // Ten along the world's x from the middle of the plot is ten along the residence's z.
    w.units.set_player_position([1482.0, -710.0, 1440.0]);
    assert_eq!(w.eval(place), "0,5,10,-90,true");
    // In the house, where it stays on that side of the line.
    w.units.set_player_position([1472.0, -915.0, 1440.0]);
    assert_eq!(w.eval(place), "0,-200,0,-90,true");
    assert_eq!(w.eval("local p = r:GetPlacedDecorList()[1]; p:SetPosition(0, 5, 0); return p:ValidatePlacement()"), "false");
    assert_eq!(w.eval("local p = r:GetPlacedDecorList()[1]; p:SetPosition(1, -199, 0); return p:ValidatePlacement()"), "true");
}

#[test]
fn the_mouse_picks_and_moves_decor() {
    let w = World::home();
    w.units.apply(&decor_records(vec![decor(7, 4, 10, 2.0)]));
    w.eval("H.SetEditMode(true)");
    w.events();
    let handle = (1 << 24) + 1;
    w.units.decor_drag(true);
    assert!(w.events().is_empty());
    w.units.decor_clicked(0);
    w.units.decor_clicked(handle);
    w.units.decor_drag(true);
    w.units.decor_drag(false);
    assert!(w.units.cancel_decor_edit());
    assert!(!w.units.cancel_decor_edit());
    let of = |name: &str| format!("HousingFreePlaceDecor{name}[Decor({handle})]");
    assert_eq!(w.events(), ["HousingFreePlaceDecorQuery[]".to_string(), of("Selected"), of("MoveBegin"), of("MoveEnd"), of("Cancelled")]);
    w.eval("r:SetCustomizationMode(1); r:SetCustomizationMode(5)");
    w.units.decor_clicked(0);
    assert!(w.events().is_empty());
    assert_eq!(w.eval("return r:GetCustomizationMode()"), "1");
}

#[test]
fn the_crate_is_filled_emptied_and_donated() {
    let w = World::home();
    w.units.apply(&decor_records(vec![decor(5, 0, 10, 0.0), decor(6, 0, 11, 0.0)]));
    w.eval("H.PurchaseDecorIntoCrate(10, 9); H.CrateAllDecor(); r:DestroyDecorFromCrate(5, 0); r:DestroyDecorFromCrate(55, 0)");
    let r = w.requests();
    assert_eq!(r.len(), 3, "{r:?}");
    let ClientRequest::UpdateHousingDecor(m) = &r[0] else { panic!() };
    assert_eq!((m.mode, m.entries[0].decor_type, m.entries[0].info_id, m.entries[0].color), (0, 0, 10, 9));
    assert_eq!(r[1], ClientRequest::CrateAllDecor(CrateAllDecor { residence: ident(HOME) }));
    let ClientRequest::UpdateHousingDecor(m) = &r[2] else { panic!() };
    assert_eq!((m.mode, m.entries[0].decor_id, m.entries[0].info_id), (2, 5, 10));
    // A decor that hangs on a hook is not for the crate.
    w.events();
    w.eval("H.PurchaseDecorIntoCrate(14)");
    assert!(w.requests().is_empty() && w.events()[0].starts_with("GenericError[Int(103)"));
    // Not what cannot be given; whether there is a community is not asked.
    assert_eq!(w.eval("return r:CanDonateDecorToCommunity(5, 0), r:CanDonateDecorToCommunity(6, 0)"), "true,false");
    let guild = GuildInfo { guild_id: 70, guild_type: 7, ..Default::default() };
    w.units.apply(&AnyMessage::GuildSnapshot(GuildSnapshot { nameplate_index: u32::MAX, guilds: vec![guild], ..Default::default() }));
    w.eval("r:DonateDecorToCommunityFromCrate(5, 0); r:DonateDecorToCommunityFromCrate(6, 0)");
    let r = w.requests();
    let [ClientRequest::DonateDecorToCommunity(m)] = r.as_slice() else { panic!("{r:?}") };
    assert_eq!((m.entries[0].decor_id, m.entries[0].info_id), (5, 10));
    // Ten a second, counting the two above.
    w.eval("for i = 1, 12 do r:DonateDecorToCommunityFromCrate(5, 0) end");
    assert_eq!(w.requests().len(), 8);
    w.units.set_clock(w.units.clock() + 1001);
    w.eval("r:DonateDecorToCommunityFromCrate(5, 0)");
    assert_eq!(w.requests().len(), 1);
    // The community's plots: 1-based in Lua.
    w.eval("H.RequestCommunityPlacement(2); H.RequestCommunityRemoveResidence()");
    assert_eq!(
        w.requests(),
        [
            ClientRequest::RequestCommunityPlacement(RequestCommunityPlacement { residence: ident(HOME), plot_index: 1 }),
            ClientRequest::RequestCommunityRemoveResidence(RequestCommunityRemoveResidence { residence: ident(HOME) }),
        ]
    );
}

#[test]
fn a_house_being_built_refuses_decor() {
    let w = World::home();
    w.units.apply(&decor_records(vec![decor(5, 0, 10, 0.0), decor(7, 4, 10, 2.0)]));
    let m = HousingPlotPresentationUpdate { residence: ident(HOME), plot_index: 0, build_stage: 0, state: 1 };
    w.units.apply(&AnyMessage::HousingPlotPresentationUpdate(m));
    assert_eq!(w.eval("return H.CanCrateAllDecor()"), "false");
    w.eval("H.PurchaseDecorIntoCrate(10); H.CrateAllDecor(); r:DestroyDecorFromCrate(5, 0); r:GetDecorById(7, 0):Crate(); r:ModifyResidenceDecor(1)");
    w.eval("r:PurchaseInteriorWallpaper(30)");
    assert!(w.requests().is_empty());
}

#[test]
fn a_locked_sky_the_store_sells_is_listed_with_its_link() {
    let w = World::home();
    let skies = "local s = '' for _, t in ipairs(H.GetRemodelSkyExteriorList()) do s = s .. t.nId .. ':' .. t.kUpsellLink .. ' ' end return s";
    let sell = |account_item_id| {
        let target = StoreOfferItemTarget::GameItem(StoreOfferItemGameItem { account_item_id, ..Default::default() });
        let offer = StoreOffer { offer_id: 5, items: vec![StoreOfferItem { target, count: 1 }], ..Default::default() };
        let groups = vec![StoreOfferGroup { offer_group_id: 4, offers: vec![offer], ..Default::default() }];
        w.units.apply(&AnyMessage::StoreCatalogHeader(StoreCatalogHeader::default()));
        w.units.apply(&AnyMessage::StoreCatalogOffers(StoreCatalogOffers { groups }));
        w.units.apply(&AnyMessage::StoreCatalogReady(StoreCatalogReady {}));
    };
    sell(235);
    assert_eq!(w.eval(skies), "7:0 ");
    sell(236);
    assert_eq!(w.eval(skies), "7:0 33:226 ");
}

#[test]
fn remodels_are_listed_and_sent() {
    let w = World::home();
    let list = |code: &str| w.eval(&format!("local s = '' for _, t in ipairs({code}) do s = s .. (t.eType or 'd') .. ':' .. t.nId .. ' ' end return s"));
    assert_eq!(list("r:GetBakedDecorDetails()"), "d:1 2:6 d:2 d:3 5:7 6:8 7:9 ");
    assert_eq!(list("H.GetRemodelSkyExteriorList()"), "1:7 ");
    assert_eq!(list("H.GetRemodelGroundList('Paper')") + &list("H.GetRemodelGroundList('x')"), "1:9 ");
    assert_eq!(list("H.GetRemodelWallpaperExteriorList()"), "1:6 ");
    // Not the one that stands for none, nor one that is locked.
    assert_eq!(list("H.GetRemodelWallpaperInteriorList(1)"), "1:30 ");
    assert_eq!(list("H.GetRemodelRoofList()") + &list("H.GetRemodelDoorList()"), "d:1 d:3 ");
    let mut open = record(HOME, ME);
    open.raw_68[4] = 1;
    w.units.apply(&residences(vec![open]));
    assert_eq!(list("H.GetRemodelWallpaperInteriorList(1)"), "1:30 2:32 ");
    assert_eq!(w.eval("local l = H.GetDecorTypeList(); return #l, l[1].nId, l[1].strName"), "2,1,Doors");

    w.eval("r:ModifyResidenceDecor(1, 2, 3, 4, 5, 6, 7)");
    let sent = ModifyResidenceDecor {
        residence: ident(HOME),
        roof: 1,
        exterior_wallpaper: 2,
        entry: 3,
        door: 4,
        sky: 5,
        music: 6,
        ground: 7,
        unknown_tail: 1,
    };
    assert_eq!(w.requests(), [ClientRequest::ModifyResidenceDecor(sent)]);
    // The interior by the zone the player is in; the paper that is there already and one of another option count as none.
    w.units.apply(&decor_records(vec![DecorEntry { hook_sector: ZONE, hook_index: 1, ..decor(40, 3, 30, 0.0) }]));
    assert_eq!(list(&format!("r:GetDecorDetailsBySector({ZONE})")) + &list("r:GetDecorDetailsBySector(1)"), "1:30 ");
    w.eval("r:PurchaseInteriorWallpaper(30); r:PurchaseInteriorWallpaper(32, 31, 30); r:RemoveInteriorWallpaper(1); r:RemoveInteriorWallpaper(2)");
    let r = w.requests();
    let [ClientRequest::UpdateInteriorWallpaper(buy), ClientRequest::UpdateInteriorWallpaper(reset)] = r.as_slice() else { panic!("{r:?}") };
    assert_eq!(buy.replaces_existing, [1, 0, 0, 0, 0, 0]);
    assert_eq!(buy.entries.clone().map(|e| (e.decor_id, e.hook_index, e.info_id)), [(40, 1, 32), (0, 2, 31), (0, 0, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0)]);
    assert_eq!((reset.entries[0].decor_id, reset.entries[0].info_id, reset.entries[0].hook_sector), (40, 5, ZONE));
    w.eval("r:PreviewResidenceBakedDecor(1, 2); r:PreviewResidenceSectorDecor(30)");
    assert_eq!(w.units.residences().list[0].preview_exterior, [1, 2, 0, 0, 0, 0, 0]);
}

#[test]
fn residence_options_are_sent() {
    let w = World::home();
    w.eval("r:SetNeighborHarvestSplit(5); r:SetNeighborGardenSplit(6); r:SetGroundClutterHidden(false); r:SetSkyplotsHidden(true)");
    let options = |flags, harvest_split| {
        ClientRequest::SetResidenceOptions(SetResidenceOptions { residence: ident(HOME), flags, harvest_split, garden_split: 3 })
    };
    assert_eq!(w.requests(), [options(1, 5), options(0, 2), options(3, 2)]);
    // Only the residence 0x010E names is renamed.
    w.eval("r:RenameProperty('New Home')");
    assert!(w.requests().is_empty());
    w.units.apply(&AnyMessage::HousingIdentifiers(HousingIdentifiers { owned_residence_id: HOME, unknown_8: 0, flags: 0 }));
    w.events();
    w.eval("r:SetResidencePrivacyLevel(2); H.RequestVendorList(); r:RenameProperty('New Home')");
    let r = w.requests();
    assert_eq!(r[0], ClientRequest::SetResidencePrivacy(SetResidencePrivacy { privacy_level: 2 }));
    assert_eq!(r[1], ClientRequest::RequestPlugCatalog(RequestPlugCatalog { residence: ident(HOME), kind: 0 }));
    assert_eq!(r[2], ClientRequest::RenameResidence(RenameResidence { residence: ident(HOME), name: "New Home".into() }));
    w.eval("r:RenameProperty('')");
    assert!(w.requests().is_empty() && w.events().is_empty());
    // The level from 0x010E's flags.
    for (flags, level) in [(0, "0"), (1, "3"), (3, "1"), (4, "2")] {
        w.units.apply(&AnyMessage::HousingIdentifiers(HousingIdentifiers { owned_residence_id: HOME, unknown_8: 0, flags }));
        assert_eq!(w.eval("return r:GetResidencePrivacyLevel()"), level);
    }
}

#[test]
fn control_mode_needs_the_advanced_customization() {
    let w = World::home();
    assert_eq!(w.eval("H.SetControlMode(0); return H.GetControlMode(), r:GetCustomizationMode()"), "1,4");
    assert_eq!(w.eval("r:SetCustomizationMode(3); H.SetControlMode(0); return H.GetControlMode()"), "0");
}

#[test]
fn results_and_lists_reach_the_addons() {
    let w = World::home();
    let result = |name: &str, result| {
        w.units.apply(&AnyMessage::HousingResult(HousingResult { residence: ident(0), name: name.into(), result }));
        w.events()
    };
    assert_eq!(result("Ann", 16), [r#"HousingNeighborInviteAccepted[Str("Ann")]"#]);
    assert_eq!(result("Ann", 13), [r#"HousingNeighborInviteDeclined[Str("Ann")]"#]);
    assert_eq!(result("Ann", 44), [r#"HousingNeighborInviteDeclined[Str("Ann")]"#]);
    assert_eq!(result("", 14), [r#"HousingResult[Str(""), Int(14)]"#]);
    // A refused decor takes the preview back.
    w.eval("H.PreviewVendorDecorAtLocation(10, 1, 2, 3, 0, 0, 0, 1)");
    w.events();
    assert_eq!(result("", 21), [r#"HousingResult[Str(""), Int(21)]"#]);
    assert!(w.units.residences().list[0].decor.is_empty());
    assert!(result("", 61)[0].starts_with("GenericError[Int(174)"));

    let entry = HousingPlacedResidence { player_name: "Ann".into(), property_index: 2, ..Default::default() };
    w.units.apply(&AnyMessage::HousingPlacedResidences(HousingPlacedResidences { entries: vec![entry] }));
    // The index as it came: the addon adds the 1.
    assert_eq!(
        w.events(),
        [r#"HousingCommunityPlacedResidencesListRecieved[List([Table([("nPropertyIndex", Int(2)), ("strPlayerName", Str("Ann"))])])]"#]
    );
    let hood = HousingNeighborhoodRecord { name: "Hood".into(), ..Default::default() };
    w.units.apply(&AnyMessage::HousingNeighborhoodRecords(HousingNeighborhoodRecords { unknown_0: 0, records: vec![hood] }));
    assert_eq!(w.events(), ["HousingNeighborhoodRecieved[]"]);
}

#[test]
fn an_unnamed_property_asks_for_a_name() {
    let w = World::new();
    w.units.apply(&residences(vec![HousingResidenceRecord { name: "".into(), ..record(HOME, ME) }]));
    w.events();
    w.units.entered_world();
    assert!(w.events().contains(&"HousingNamePropertyOpen[]".to_string()));
    w.units.apply(&residences(vec![record(HOME, ME)]));
    w.events();
    w.units.entered_world();
    assert!(!w.events().contains(&"HousingNamePropertyOpen[]".to_string()));
    // The residences go with the world.
    w.units.change_world(1);
    assert_eq!(w.eval("return H.GetResidenceCount()"), "0");
}

#[test]
fn a_warplot_belongs_to_the_warparty() {
    let w = World::home();
    let guild = GuildInfo { guild_id: 90, guild_type: 3, ..Default::default() };
    w.units.apply(&AnyMessage::GuildSnapshot(GuildSnapshot { nameplate_index: u32::MAX, guilds: vec![guild], ..Default::default() }));
    assert_eq!(w.eval("return H.GetWarplotMaintenanceCost(), H.GetWarplotValue()"), "0,0");
    let plot_id = 6000;
    w.units.apply(&residences(vec![HousingResidenceRecord { guild_id: 90, residence_type: 2, ..record(plot_id, 0) }]));
    w.units.apply(&AnyMessage::HousingPlotRecords(HousingPlotRecords { residence: ident(plot_id), plots: vec![plot(165, 23)] }));
    assert_eq!(w.eval("return r:IsWarplotResidence(), H.GetWarplotMaintenanceCost(), H.GetWarplotValue(), r:GetMaxOwnedDecor()"), "true,6,30,100");
    assert_eq!(w.eval("local l = H.GetDecorTypeList(); return #l, l[1].strName"), "1,Traps");
}

#[test]
fn a_residence_names_its_zone() {
    let w = World::new();
    w.units.set_player_zone(1161);
    let community = HousingResidenceRecord { residence_type: 5, property_info_id: 105, name: "Commons".into(), ..record(1, 0) };
    let mine = HousingResidenceRecord { property_info_id: 100, ..record(HOME, ME) };
    w.units.apply(&residences(vec![community, mine]));
    let record = HousingNeighborhoodRecord { name: "Valley".into(), ..Default::default() };
    w.units.apply(&AnyMessage::HousingNeighborhoodName(HousingNeighborhoodName { record }));
    w.events();
    let enter = |zone| {
        w.units.set_player_zone(zone);
        w.units.set_clock(w.units.clock() + 600);
        w.units.set_player_zone(zone);
        let named = |e: &String| e.starts_with("SubZoneChanged");
        w.events().into_iter().filter(named).collect::<Vec<_>>()
    };
    assert_eq!(enter(1265), [r#"SubZoneChanged[Int(1265), Str("Commons")]"#]);
    assert_eq!(enter(1161), [r#"SubZoneChanged[Int(1161), Str("Home")]"#]);
    assert_eq!(enter(9), [r#"SubZoneChanged[Int(9), Str("Valley")]"#]);
}

#[test]
fn the_housing_commands_open_their_windows() {
    let w = World::home();
    let press = |w: &World, command| {
        w.units.housing_command(command);
        w.events()
    };
    assert_eq!(press(&w, 30), ["HousingButtonLandscape[]"]);
    assert_eq!(press(&w, 31), ["HousingButtonRemodel[]"]);
    assert_eq!(press(&w, 32), ["HousingButtonCrate[]"]);
    assert_eq!(press(&w, 33), ["HousingButtonVendor[]"]);
    assert_eq!(press(&w, 34), ["HousingButtonList[]"]);
    assert_eq!([press(&w, 35), press(&w, 35)], [["HousingEditModeChanged[Bool(true)]"], ["HousingEditModeChanged[Bool(false)]"]]);
    // Not on another's land.
    let w = World::new();
    w.units.apply(&residences(vec![record(HOME, 55)]));
    w.events();
    assert!(press(&w, 32).is_empty());
}

#[test]
fn the_objects_are_known_by_their_class() {
    let w = World::home();
    assert_eq!(w.eval("return r == H.GetResidence(), H.GetPlot(1) == H.GetPlot(1), H.GetPlot(1) == H.GetPlot(2)"), "true,true,false");
}
