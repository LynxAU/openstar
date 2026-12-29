//! What the server puts on the maps: tracked things (0x0849, 0x0848, `GetMapTrackedUnitData`), hex groups (0x0965), generic
//! map nodes (0x0737) and a group member's ping (0x045A).

use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::map_overlay::{GenericMapNodeRow, HexGroupRow, MapOverlayTables, TrackingSlotRow};
use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{
    AnyMessage, GenericMapNodeState, ItemCharacterIdentity, MapTrackedUnitDisable, MapTrackedUnitUpdate, ZoneMapPing,
    ZoneMapUpdateHexGroup,
};
use openstar_lua::{ingame, LuaRuntime, UnitState, Units};

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let tables = MapOverlayTables {
        tracking_slots: HashMap::from([(117, TrackingSlotRow { label: "Boss".into(), icon: "Icon".into() })]),
        hex_groups: HashMap::from([(5, HexGroupRow { map_zone: 34, hexes: vec![(9, 4), (8, 3), (7, 4)] })]),
        generic_nodes: HashMap::from([(
            1,
            GenericMapNodeRow { map: 2, name: "Shop".into(), description: "Buy".into(), sprite: "House".into(), kind: 1, ..Default::default() },
        )]),
        ..Default::default()
    };
    let units = Rc::new(Units::new(Formulas::from_rows([])).with_map_overlays(tables));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    ingame::install_ingame_globals(rt.lua()).unwrap();
    rt.eval(
        "t",
        "Got = {} H = setmetatable({}, { __index = function(_, name) return function(_, ...) Got[name] = { ... } end end }) \
         for _, e in ipairs({ 'MapTrackedUnitUpdate', 'MapTrackedUnitDisable', 'ZoneMapUpdateHexGroup', 'GenericMapNodeEnabled', \
             'GenericMapNodeDisabled', 'ZoneMapPing' }) do Apollo.RegisterEventHandler(e, e, H) end",
    )
    .unwrap();
    (rt, units)
}

fn ask(rt: &LuaRuntime, e: &str) -> String {
    format!("{:?}", rt.eval("t", &format!("return {e}")).unwrap())
}

#[test]
fn tracked_things_have_a_place_a_label_and_an_icon() {
    let (rt, units) = runtime();
    let at = MapTrackedUnitUpdate { tracking_slot_id: 117, pos_x: 1.0, pos_y: 2.0, pos_z: 3.0, world_id: 22 };
    assert!(units.apply(&AnyMessage::MapTrackedUnitUpdate(at)));
    assert!(units.apply(&AnyMessage::MapTrackedUnitDisable(MapTrackedUnitDisable { tracking_slot_id: 117 })));
    rt.fire_unit_events();
    assert_eq!(
        ask(&rt, "Got.MapTrackedUnitUpdate[1], Got.MapTrackedUnitUpdate[2].x, Got.MapTrackedUnitUpdate[2].z, Got.MapTrackedUnitDisable[1]"),
        "MultiValue([Integer(117), Integer(1), Integer(3), Integer(117)])"
    );
    assert_eq!(
        ask(&rt, "GetMapTrackedUnitData(117).label, GetMapTrackedUnitData(117).iconPath, select('#', GetMapTrackedUnitData(3))"),
        "MultiValue([String(\"Boss\"), String(\"Icon\"), Integer(0)])"
    );
}

#[test]
fn a_hex_group_lists_its_hexes_in_its_zone() {
    let (rt, units) = runtime();
    let m = ZoneMapUpdateHexGroup { hex_group_id: 5, tooltip_text_id: 0, color: 3, visible: true };
    assert!(units.apply(&AnyMessage::ZoneMapUpdateHexGroup(m.clone())));
    rt.fire_unit_events();
    rt.eval("t", "G = Got.ZoneMapUpdateHexGroup[1] X = G:GetHexes(34)").unwrap();
    assert_eq!(
        ask(&rt, "G:GetId(), G:IsVisible(), G:GetTooltip(), #X, X[1].x, X[2].x, X[3].x, X[3].y, #G:GetHexes(1), G:GetColor().g > 0.5"),
        "MultiValue([Integer(5), Boolean(true), String(\"\"), Integer(3), Integer(8), Integer(7), Integer(9), Integer(4), \
         Integer(0), Boolean(true)])"
    );
    // A colour past the four there are is red.
    units.apply(&AnyMessage::ZoneMapUpdateHexGroup(ZoneMapUpdateHexGroup { color: 9, ..m.clone() }));
    rt.fire_unit_events();
    assert_eq!(
        ask(&rt, "Got.ZoneMapUpdateHexGroup[1]:GetColor().r, Got.ZoneMapUpdateHexGroup[1]:GetColor().g"),
        "MultiValue([Integer(1), Integer(0)])"
    );
    units.apply(&AnyMessage::ZoneMapUpdateHexGroup(ZoneMapUpdateHexGroup { visible: false, ..m }));
    rt.fire_unit_events();
    assert_eq!(
        ask(&rt, "Got.ZoneMapUpdateHexGroup[1]:IsVisible(), Got.ZoneMapUpdateHexGroup[1] == G"),
        "MultiValue([Boolean(false), Boolean(true)])"
    );
}

#[test]
fn generic_map_nodes_read_their_row() {
    let (rt, units) = runtime();
    units.apply(&AnyMessage::GenericMapNodeState(GenericMapNodeState { node_id: 1, enabled: true }));
    units.apply(&AnyMessage::GenericMapNodeState(GenericMapNodeState { node_id: 99, enabled: false }));
    rt.fire_unit_events();
    rt.eval("t", "N = Got.GenericMapNodeEnabled[1] M = Got.GenericMapNodeDisabled[1]").unwrap();
    assert_eq!(
        ask(&rt, "N:GetId(), N:GetMapId(), N:GetName(), N:GetDescription(), N:GetSprite(), N:GetType(), N:GetPosition()"),
        "MultiValue([Integer(1), Integer(2), String(\"Shop\"), String(\"Buy\"), String(\"House\"), Integer(1), Nil])"
    );
    assert_eq!(ask(&rt, "M:GetId(), M:GetName(), M:GetSprite(), M:GetType()"), "MultiValue([Integer(0), String(\"\"), Nil, Nil])");
}

#[test]
fn a_ping_needs_the_members_unit() {
    let (rt, units) = runtime();
    let ping = |character_id| {
        AnyMessage::ZoneMapPing(ZoneMapPing {
            character: ItemCharacterIdentity { realm_id: 1, character_id },
            pos_x: 4.0,
            pos_y: 5.0,
            pos_z: 6.0,
        })
    };
    units.insert(20, UnitState { character: Some((1, 8)), ..Default::default() });
    assert!(units.apply(&ping(9)));
    rt.fire_unit_events();
    assert_eq!(ask(&rt, "Got.ZoneMapPing"), "MultiValue([Nil])");
    assert!(units.apply(&ping(8)));
    rt.fire_unit_events();
    assert_eq!(
        ask(&rt, "Got.ZoneMapPing[1], Vector3.Is(Got.ZoneMapPing[2]), Got.ZoneMapPing[2].z"),
        "MultiValue([Integer(20), Boolean(true), Integer(6)])"
    );
}
