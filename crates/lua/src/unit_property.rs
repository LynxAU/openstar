//! `Unit:GetUnitProperty(eProperty)` (`FUN_140651850`): a player's property as `{ idProperty, fValue, fBase,
//! strDisplayName, nTooltipDisplayOrder }`.
//!
//! Only a player (kinds 20 and 23) answers, and only for a `UnitProperty2.tbl` row whose `flags` have 0x20 or 0x40;
//! anything else gives nil. `FUN_140651400` then fills the table for a row whose `flags` have 0x4 and not 0x8, and
//! leaves it empty otherwise: `fValue` and `fBase` are the unit's `+0x5c4` / `+0x5c0 + id * 8`, which 0x0262's
//! entries and 0x093A UnitProperties set from each entry's `value` and `base_value` (`FUN_140466a90`),
//! `strDisplayName` the row's `localizedTextId` text and `nTooltipDisplayOrder` its `tooltipDisplayOrder`.
//!
//! `GameLib.GetPlayerBuffWindowProperties()` (`FUN_1406f7e40`): the same table of the player for each row that has an
//! `enumName`, `flags` 0x100 and 0x20 or 0x40, by that name.
//!
//! **PROVISIONAL**: the base a property starts from (`FUN_1404584b0`'s synthesized or default values) is not
//! traced, so a property no message has set reads its value as its base.

use std::collections::HashMap;

use mlua::{Lua, Table, UserDataMethods};

use crate::unit::{units, LuaUnit, Units};

/// The `UnitProperty2.tbl` columns `GetUnitProperty` reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PropertyRow {
    /// `enumName` (`+0x10`).
    pub enum_name: String,
    /// `flags` (`+0x24`).
    pub flags: u32,
    /// `localizedTextId` (`+0x1c`), as text.
    pub name: String,
    /// `tooltipDisplayOrder` (`+0x28`).
    pub tooltip_order: u32,
}

impl Units {
    /// The same store with these `UnitProperty2.tbl` rows by `ID`.
    pub fn with_property_rows(mut self, rows: HashMap<u32, PropertyRow>) -> Units {
        self.property_rows = rows;
        self
    }
}

/// Property `id` of `unit` as `FUN_140651400` fills its table; `None` for a property the table lacks.
pub(crate) fn property_table(lua: &Lua, u: &Units, unit: u32, id: u32) -> mlua::Result<Option<Table>> {
    let (Some(unit), Some(row)) = (u.get(unit), u.property_rows.get(&id)) else { return Ok(None) };
    let t = lua.create_table()?;
    if row.flags & 0x4 != 0 && row.flags & 0x8 == 0 {
        let value = unit.props.get(id);
        t.set("idProperty", id)?;
        t.set("fValue", f64::from(value))?;
        t.set("fBase", f64::from(unit.prop_bases.get(&id).copied().unwrap_or(value)))?;
        t.set("strDisplayName", row.name.clone())?;
        t.set("nTooltipDisplayOrder", row.tooltip_order)?;
    }
    Ok(Some(t))
}

/// Adds `GetUnitProperty`.
pub(crate) fn add_property_methods<M: UserDataMethods<LuaUnit>>(m: &mut M) {
    m.add_method("GetUnitProperty", |lua, this, property: i64| {
        let Some(u) = units(lua) else { return Ok(None) };
        if !u.get(this.0).is_some_and(|s| s.kind == 20 || s.kind == 23) {
            return Ok(None);
        }
        let id = property as u32;
        if u.property_rows.get(&id).is_none_or(|r| r.flags & 0x60 == 0) {
            return Ok(None);
        }
        property_table(lua, &u, this.0, id)
    });
}

/// `GameLib.GetPlayerBuffWindowProperties` (module docs); empty without a player.
pub(crate) fn buff_window_properties(lua: &Lua) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(out) };
    let Some(player) = u.player() else { return Ok(out) };
    let shown = |r: &PropertyRow| !r.enum_name.is_empty() && r.flags & 0x100 != 0 && r.flags & 0x60 != 0;
    for (&id, row) in u.property_rows.iter().filter(|(_, r)| shown(r)) {
        out.set(row.enum_name.as_str(), property_table(lua, &u, player, id)?)?;
    }
    Ok(out)
}
