//! What the server puts on the maps besides the units: tracked things, hex groups and the generic maps' nodes, with the
//! pings, and the objects their events pass.
//!
//! - **Tracked things**: 0x0849 MapTrackedUnitUpdate keeps a `TrackingSlot.tbl` row's place (`world + 0x7f30`) and fires
//!   `MapTrackedUnitUpdate(idTrackedUnit, { x, y, z })` (`FUN_140430f80`); 0x0848 MapTrackedUnitDisable drops it and fires
//!   `MapTrackedUnitDisable(idTrackedUnit)` (`FUN_1403f4200`). The global `GetMapTrackedUnitData(idTrackedUnit)`
//!   (`FUN_140511c80`) is the row's `{ label, iconPath }`, nothing without one. **PROVISIONAL**: that the messages' key is
//!   the slot (`spec/protocol/0x0849-MapTrackedUnitUpdate.md`).
//! - **Hex groups**: 0x0965 ZoneMapUpdateHexGroup (`FUN_1404b4400`) puts an area on the zone map or takes it off, and fires
//!   `ZoneMapUpdateHexGroup(hexGroup)` with a `Game.HexGroups` over a copy of it ([`LuaHexGroup`]). **PROVISIONAL**: which
//!   field of the message is which of the object's (`spec/protocol/0x0965-ZoneMapUpdateHexGroup.md`), and that
//!   `GetHexes(nMapZoneId)` (`FUN_14069fb20` -> `FUN_140448a80`, not read) lists the group's `MapZoneHexGroupEntry.tbl` rows
//!   when the group's `mapZoneId` is the zone asked for, else none.
//! - **Generic maps**: 0x0737 GenericMapNodeState (`0x1403ee75a`) fires `GenericMapNodeEnabled(node)` or
//!   `GenericMapNodeDisabled(node)` with a `Game.GenericMapNode` ([`LuaGenericMapNode`]). Not yet: 0x0758 GenericMapShow,
//!   whose first argument comes from a `GenericMap.tbl` column that is not known, and the `GenericMap` window; no stock
//!   addon uses either.
//! - **Pings**: a click with mouse button 1 on a minimap (`FUN_1406bfa00`, [`Units::ping_map`]) sends 0x0459 and fires
//!   `ZoneMapPing(idUnit, tPosition)`; 0x045A fires it for the group member whose unit the client has.
//! - **Links**: a click on a `Location:<WorldLocation2 id>` link in a text (`FUN_140431a00` -> `FUN_140426630`,
//!   `show_location`) fires `ShowLocOnWorldMap({ zoneMap, worldLoc })` with the zone `FUN_140448be0` finds there.

use std::collections::{BTreeMap, HashMap};

use mlua::{Lua, MetaMethod, MultiValue, Table, UserData, UserDataMethods, Value};
use openstar_wire::{AnyMessage, ItemCharacterIdentity, MapPingRequest};

use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};

/// A `TrackingSlot.tbl` row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackingSlotRow {
    /// `localizedTextIdLabel`, as text.
    pub label: String,
    /// `iconPath`.
    pub icon: String,
}

/// A `MapZoneHexGroup.tbl` row with its `MapZoneHexGroupEntry.tbl` hexes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HexGroupRow {
    /// `mapZoneId`.
    pub map_zone: u32,
    /// `hexX`, `hexY`.
    pub hexes: Vec<(i32, i32)>,
}

/// A `GenericMapNode.tbl` row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GenericMapNodeRow {
    /// `genericMapId` (`+0x04`).
    pub map: u32,
    /// `worldLocation2Id` (`+0x08`).
    pub location: u32,
    /// `localizedTextIdName` (`+0x0c`), as text.
    pub name: String,
    /// `localizedTextIdDescription` (`+0x10`), as text.
    pub description: String,
    /// `spritePath` (`+0x18`).
    pub sprite: String,
    /// `genericMapNodeTypeEnum` (`+0x20`).
    pub kind: u32,
}

/// The tables behind the maps' overlays, by `ID`.
#[derive(Debug, Clone, Default)]
pub struct MapOverlayTables {
    pub tracking_slots: HashMap<u32, TrackingSlotRow>,
    pub hex_groups: HashMap<u32, HexGroupRow>,
    pub generic_nodes: HashMap<u32, GenericMapNodeRow>,
}

/// The overlays as the server has them.
#[derive(Debug, Default)]
pub(crate) struct MapOverlays {
    pub(crate) tables: MapOverlayTables,
    /// The tracked things' places by slot (`world + 0x7f30`).
    tracked: BTreeMap<u32, [f32; 3]>,
    /// The hex groups on the map by group (`DAT_140c659e8 + 0x08`).
    hex_groups: BTreeMap<u32, LuaHexGroup>,
}


fn position([x, y, z]: [f32; 3]) -> EventArg {
    EventArg::Table(vec![("x", EventArg::Float(x.into())), ("y", EventArg::Float(y.into())), ("z", EventArg::Float(z.into()))])
}

impl Units {
    /// Sets the overlays' tables.
    pub fn with_map_overlays(self, tables: MapOverlayTables) -> Units {
        self.map_overlays.borrow_mut().tables = tables;
        self
    }

    /// Applies `msg` if it is one of the messages above; returns whether it was.
    pub(crate) fn apply_map_overlay(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::MapTrackedUnitUpdate(m) => {
                let at = [m.pos_x, m.pos_y, m.pos_z];
                self.map_overlays.borrow_mut().tracked.insert(m.tracking_slot_id, at);
                self.fire("MapTrackedUnitUpdate", vec![EventArg::Int(m.tracking_slot_id.into()), position(at)]);
            }
            AnyMessage::MapTrackedUnitDisable(m) => {
                self.map_overlays.borrow_mut().tracked.remove(&m.tracking_slot_id);
                self.fire("MapTrackedUnitDisable", vec![EventArg::Int(m.tracking_slot_id.into())]);
            }
            AnyMessage::ZoneMapUpdateHexGroup(m) => {
                let group = LuaHexGroup {
                    id: m.hex_group_id.into(),
                    tooltip: m.tooltip_text_id,
                    visible: m.visible,
                    color: m.color,
                };
                {
                    let mut o = self.map_overlays.borrow_mut();
                    if group.visible {
                        o.hex_groups.insert(group.id, group);
                    } else {
                        o.hex_groups.remove(&group.id);
                    }
                }
                self.fire("ZoneMapUpdateHexGroup", vec![EventArg::HexGroup(group)]);
            }
            AnyMessage::GenericMapNodeState(m) => {
                let event = if m.enabled { "GenericMapNodeEnabled" } else { "GenericMapNodeDisabled" };
                self.fire(event, vec![EventArg::GenericMapNode(m.node_id.into())]);
            }
            AnyMessage::ZoneMapPing(m) => {
                let who = (m.character.realm_id, m.character.character_id);
                if let Some(unit) = self.unit_of_character(who) {
                    self.map_ping(unit, [m.pos_x, m.pos_y, m.pos_z]);
                }
            }
            _ => return false,
        }
        true
    }

    fn map_ping(&self, unit: u32, at: [f32; 3]) {
        self.fire("ZoneMapPing", vec![EventArg::Int(unit.into()), EventArg::Vector3(at)]);
    }

    /// The player pings the world place `(x, z)` on a minimap (`FUN_1406bfa00`): 0x0459 and `ZoneMapPing`, with a
    /// controlled unit only.
    pub(crate) fn ping_map(&self, x: f32, z: f32) {
        let (Some(unit), Some((realm_id, character_id))) = (self.controlled_unit(), self.player_character()) else { return };
        let at = [x, self.player_position.get()[1], z];
        self.push_request(ClientRequest::MapPing(MapPingRequest {
            character: ItemCharacterIdentity { realm_id, character_id },
            pos_x: at[0],
            pos_y: at[1],
            pos_z: at[2],
        }));
        self.map_ping(unit, at);
    }
}

/// `FUN_140426630`: a click on a location's link. Fires `ShowLocOnWorldMap` with the table of the map zone at the place and
/// the place; nothing for no such row, or where no map zone is or the map does not show it.
pub(crate) fn show_location(lua: &Lua, location: u32) -> mlua::Result<()> {
    let Some(u) = units(lua) else { return Ok(()) };
    let zone = u.location_map_zone(location);
    let Some(at) = u.path_data.world_locations.get(&location).map(|l| l.position) else { return Ok(()) };
    let Some(zone) = crate::map_zone::zone_info(lua, zone)? else { return Ok(()) };
    let t = lua.create_table()?;
    t.set("zoneMap", zone)?;
    t.set("worldLoc", crate::vector::new_vector3(lua, at)?)?;
    crate::host::host(lua).fire(lua, "ShowLocOnWorldMap", &MultiValue::from_vec(vec![Value::Table(t)]));
    Ok(())
}

/// `GetMapTrackedUnitData(idTrackedUnit)` (`FUN_140511c80`).
pub(crate) fn tracked_unit_data(lua: &Lua, id: u32) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    let Some(row) = u.map_overlays.borrow().tables.tracking_slots.get(&id).cloned() else { return Ok(None) };
    let t = lua.create_table()?;
    t.set("label", row.label)?;
    t.set("iconPath", row.icon)?;
    Ok(Some(t))
}

/// `Game.HexGroups` (`FUN_14069f8d0`, table `0x140c5d2f0`): the fields of the object at `+0x08`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LuaHexGroup {
    /// `+0x08`: the `MapZoneHexGroup.tbl` id.
    pub id: u32,
    /// `+0x0c`: the tooltip's `LocalizedText` id.
    pub tooltip: u32,
    /// `+0x10`.
    pub visible: bool,
    /// `+0x14`.
    pub color: u32,
}

impl UserData for LuaHexGroup {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        // FUN_14069fa60, FUN_14069fac0.
        m.add_method("GetId", |_, this, ()| Ok(this.id));
        m.add_method("IsVisible", |_, this, ()| Ok(this.visible));
        // FUN_14069fb20: `{ Vector2, ... }`, ordered by row, then column, as the client's set is.
        m.add_method("GetHexes", |lua, this, zone: Value| {
            let zone = crate::window::int_arg(Some(&zone)) as u32;
            let list = lua.create_table()?;
            let Some(u) = units(lua) else { return Ok(list) };
            let mut hexes = match u.map_overlays.borrow().tables.hex_groups.get(&this.id) {
                Some(g) if g.map_zone == zone => g.hexes.clone(),
                _ => Vec::new(),
            };
            hexes.sort_unstable_by_key(|&(x, y)| (y, x));
            hexes.dedup();
            for (x, y) in hexes {
                let v = lua.create_table()?;
                v.set("x", x as f32)?;
                v.set("y", y as f32)?;
                list.raw_push(v)?;
            }
            Ok(list)
        });
        // FUN_14069fe20.
        m.add_method("GetTooltip", |lua, this, ()| Ok(units(lua).map(|u| u.chat_text(this.tooltip))));
        // FUN_14069feb0. **PROVISIONAL**: any other colour is the client's `DAT_140c77810`, not read; taken as white.
        m.add_method("GetColor", |lua, this, ()| {
            let rgba = match this.color {
                0 => [0.6, 0.0, 0.0, 1.0],
                1 => [0.0, 0.0, 0.6, 1.0],
                2 => [0.467, 0.467, 0.467, 1.0],
                3 => [0.0, 0.6, 0.6, 1.0],
                _ => [1.0; 4],
            };
            crate::ccolor::new_color(lua, rgba)
        });
        m.add_meta_function(MetaMethod::Eq, |_, (a, b): (Value, Value)| {
            let get = |v: &Value| match v {
                Value::UserData(ud) => ud.borrow::<LuaHexGroup>().ok().map(|g| g.id),
                _ => None,
            };
            Ok(matches!((get(&a), get(&b)), (Some(a), Some(b)) if a == b))
        });
    }
}

/// `Game.GenericMapNode` (`FUN_1406a2450`, table `0x140c5d550`) over a `GenericMapNode.tbl` id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaGenericMapNode(pub u32);

impl UserData for LuaGenericMapNode {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        fn row(lua: &Lua, id: u32) -> Option<GenericMapNodeRow> {
            units(lua)?.map_overlays.borrow().tables.generic_nodes.get(&id).cloned()
        }
        // FUN_1406a2690, FUN_1406a2710: 0 without a row.
        m.add_method("GetId", |lua, this, ()| Ok(row(lua, this.0).map_or(0, |_| this.0)));
        m.add_method("GetMapId", |lua, this, ()| Ok(row(lua, this.0).map_or(0, |r| r.map)));
        // FUN_1406a2790: the `WorldLocation2` row's place, nil without either row.
        m.add_method("GetPosition", |lua, this, ()| {
            let at = row(lua, this.0).zip(units(lua)).and_then(|(r, u)| u.path_data.world_locations.get(&r.location).map(|l| l.position));
            at.map(|at| crate::vector::new_vector3(lua, at)).transpose()
        });
        // FUN_1406a2980, FUN_1406a2a40: "" without a row.
        m.add_method("GetName", |lua, this, ()| Ok(row(lua, this.0).map(|r| r.name).unwrap_or_default()));
        m.add_method("GetDescription", |lua, this, ()| Ok(row(lua, this.0).map(|r| r.description).unwrap_or_default()));
        // FUN_1406a2890, FUN_1406a2b00: nil without a row, and for a row without a sprite.
        m.add_method("GetSprite", |lua, this, ()| Ok(row(lua, this.0).map(|r| r.sprite).filter(|s| !s.is_empty())));
        m.add_method("GetType", |lua, this, ()| Ok(row(lua, this.0).map(|r| r.kind)));
        m.add_meta_function(MetaMethod::Eq, |_, (a, b): (Value, Value)| {
            let get = |v: &Value| match v {
                Value::UserData(ud) => ud.borrow::<LuaGenericMapNode>().ok().map(|n| n.0),
                _ => None,
            };
            Ok(matches!((get(&a), get(&b)), (Some(a), Some(b)) if a == b))
        });
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use openstar_rules::Formulas;

    use super::*;
    use crate::map_zone::{hex_corner, MapZoneRow, MapZones};
    use crate::path_episode::{PathData, WorldLocation};
    use crate::LuaRuntime;

    #[test]
    fn a_locations_link_shows_its_zone_and_place() {
        let zone = MapZoneRow {
            id: 20,
            continent: 1,
            name: "Top".into(),
            hex_lim: (9, 9),
            worlds: vec![22],
            ..Default::default()
        };
        let (x, z) = hex_corner(4, 4);
        let mut paths = PathData::default();
        paths.world_locations.insert(7, WorldLocation { position: [x, 5.0, z], world: 22, ..Default::default() });
        let units = Units::new(Formulas::from_rows([]))
            .with_map_zones(MapZones::new(vec![zone], HashMap::from([(1, 4)]), HashMap::new()))
            .with_path_data(paths);
        let mut rt = LuaRuntime::new().unwrap();
        rt.attach_units(Rc::new(units));
        rt.eval("t", "N = 0 E = {} function E:On(t) N = N + 1 T = t end Apollo.RegisterEventHandler('ShowLocOnWorldMap', 'On', E)")
            .unwrap();
        show_location(rt.lua(), 7).unwrap();
        // No such row.
        show_location(rt.lua(), 8).unwrap();
        let got = rt.eval("t", "return N, T.zoneMap.id, T.zoneMap.strName, T.worldLoc.y").unwrap();
        assert_eq!(format!("{got:?}"), r#"MultiValue([Integer(1), Integer(20), String("Top"), Integer(5)])"#);
    }
}
