//! The `Game.ItemData` methods no other module has. As its others they take an item or an `Item2` id, but for the ones
//! that ask what kind of reference an item is and those of an instance alone.
//!
//! **PROVISIONAL**, in the methods that say so: the talent bonuses of an additive (0x084C) are none here, as in
//! [`crate::tradeskill`], and `IsTradeableTo` is false for every bound item, where the client goes by the
//! characters a drop may still be traded to and for how long (`item + 0x128`, `+0x138`, 0x007E), for an item
//! `FUN_140569a20` lets through, which was not read.

use mlua::{Lua, Table, UserDataMethods, Value};
use openstar_wire::{ItemFromSupplySatchel, ItemLocation, ItemToSupplySatchel};

use crate::item::{instance_of, item_id_of, item_of, with_def, ItemDef, LuaItem, EQUIPPED_LOCATION};
use crate::quest_log::number_arg;
use crate::unit::{units, ClientRequest, LuaUnit, Units};

/// `FUN_1403ac840`'s masks of the equipped items and the bank.
const MASK_EQUIPPED: u32 = 0x1;
const MASK_BANK: u32 = 0x4;
/// The location and slot 0x0184 names for "wherever there is room" (`0xffffffff0000012c`).
const ANYWHERE: ItemLocation = ItemLocation { location: 300, slot: u32::MAX };
/// `Item2.flags`: gone as the player logs out, and as they change zone.
const DESTROY_ON_LOGOUT: u32 = 0x40;
const DESTROY_ON_ZONE: u32 = 0x80;

/// `TradeskillCatalyst.tradeskillCatalystEnum00..04` that work on the additive thrown (`FUN_1405be320`).
mod catalyst {
    pub const SCALE_X: u32 = 1;
    pub const SCALE_Y: u32 = 2;
    pub const SWAP: u32 = 3;
    pub const ROTATE: u32 = 4;
    pub const INVERT: u32 = 5;
    pub const SCALE_RADIUS: u32 = 6;
    pub const RAISE_INNER_RADIUS: u32 = 7;
    pub const START_ANGLE: u32 = 8;
    pub const ARC: u32 = 9;
    pub const SCALE: u32 = 14;
    /// What works on the whole craft (`FUN_14041aa90`).
    pub const CRIT: u32 = 11;
    pub const CRAFT: u32 = 12;
    pub const DISCOVERY: u32 = 13;

    /// 11 to 16 but for 14: a catalyst of the whole craft.
    pub fn is_global(kind: u32) -> bool {
        (CRIT..=16).contains(&kind) && kind != SCALE
    }
}

/// How an additive moves the marker of a coordinate craft.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Throw {
    x: f32,
    y: f32,
    radius_min: f32,
    radius_max: f32,
    start_angle: f32,
    arc: f32,
}

impl Throw {
    /// `FUN_1405be320` (`spec/rules/tradeskills.md` §5.3 C): what a catalyst makes of it.
    fn catalyse(&mut self, kinds: &[u32; 5], values: &[f32; 5]) {
        for (&kind, &v) in kinds.iter().zip(values) {
            match kind {
                catalyst::SCALE_X => self.x *= v,
                catalyst::SCALE_Y => self.y *= v,
                catalyst::SWAP => (self.x, self.y) = (self.y, self.x),
                catalyst::ROTATE => {
                    let (sin, cos) = v.to_radians().sin_cos();
                    (self.x, self.y) = (self.x * cos - self.y * sin, self.x * sin + self.y * cos);
                }
                catalyst::INVERT => (self.x, self.y) = (-self.x, -self.y),
                catalyst::SCALE_RADIUS => self.radius_max *= v,
                catalyst::RAISE_INNER_RADIUS => self.radius_min += (self.radius_max - self.radius_min) * v,
                catalyst::START_ANGLE => self.start_angle = v.to_radians(),
                catalyst::ARC => self.arc = v.to_radians(),
                catalyst::SCALE => (self.x, self.y) = (self.x * v, self.y * v),
                _ => {}
            }
        }
    }
}

/// `GetAdditiveInfo([itemCatalyst])` (`FUN_14041a270`): what the additive does with the current craft's catalyst and the
/// one given; nil for an item that is none. `fRadius` is given before the catalysts change it, as the client pushes it.
fn additive_info(lua: &Lua, item: &Value, with: &Value) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    let tables = u.tradeskill_tables();
    let additive = with_def(lua, item, None, |_, i| tables.additives.get(&i.tradeskill_additive).copied());
    let Some(a) = additive else { return Ok(None) };
    let mut throw = Throw {
        x: a.vector.0,
        y: a.vector.1,
        radius_min: 0.0,
        radius_max: a.radius,
        start_angle: 0.0,
        arc: std::f32::consts::TAU,
    };
    let craft = u.current_craft().global_catalyst;
    for catalyst in [Value::Integer(craft.into()), with.clone()] {
        let row = with_def(lua, &catalyst, None, |_, i| tables.catalysts.get(&i.tradeskill_catalyst).copied());
        if let Some(c) = row {
            throw.catalyse(&c.kinds, &c.values);
        }
    }
    let t = lua.create_table()?;
    t.set("eTradeskillId", a.tradeskill)?;
    t.set("nTier", a.tier)?;
    t.set("fVectorX", throw.x)?;
    t.set("fVectorY", throw.y)?;
    t.set("fRadius", a.radius)?;
    t.set("fRadiusMin", throw.radius_min)?;
    t.set("fRadiusMax", throw.radius_max)?;
    t.set("fStartAngle", throw.start_angle)?;
    t.set("fMaxRotation", throw.arc)?;
    Ok(Some(t))
}

/// `GetGlobalCatalystInfo` (`FUN_14041aa90`): the multipliers a catalyst of the whole craft gives; nil for any other
/// item.
fn global_catalyst_info(lua: &Lua, item: &Value) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    let row = with_def(lua, item, None, |_, i| u.tradeskill_tables().catalysts.get(&i.tradeskill_catalyst).copied());
    let Some(c) = row.filter(|c| c.kinds.iter().any(|&k| catalyst::is_global(k))) else { return Ok(None) };
    let product = |kind| c.kinds.iter().zip(&c.values).filter(|(&k, _)| k == kind).map(|(_, v)| v).product::<f32>();
    let t = lua.create_table()?;
    t.set("eTradeskillid", c.tradeskill)?;
    t.set("nTier", c.tier)?;
    t.set("fCraftMultiplier", product(catalyst::CRAFT))?;
    t.set("fCritMultiplier", product(catalyst::CRIT))?;
    t.set("fDiscoveryMultiplier", product(catalyst::DISCOVERY))?;
    Ok(Some(t))
}

/// `GetSetBonuses` (`FUN_14041b190`): the rune sets of an item of the player's, or, for no item, of everything they
/// wear, item by item.
fn set_bonuses(lua: &Lua, item: &Value) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(out) };
    let items: Vec<LuaItem> = match item_of(item) {
        Some(item) => vec![item],
        None => {
            let worn = u.items().into_iter().filter(|i| i.location == EQUIPPED_LOCATION);
            worn.map(|i| LuaItem::Instance(i.guid)).collect()
        }
    };
    for item in items {
        for set in crate::item_tooltip::item_sets(lua, &u, item)? {
            out.raw_push(set)?;
        }
    }
    Ok(out)
}

/// `GetProficiencyInfo` (`FUN_1404187e0`): nil for an item whose category needs none. The misspelt key is the client's.
fn proficiency_info(lua: &Lua, item: &Value) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    let row = with_def(lua, item, None, |d, i| {
        let mask = *d.proficiencies.get(&i.proficiency)?;
        let name = d.proficiency_texts.get(&i.proficiency).map_or("", |&t| d.text(t));
        Some((i.proficiency, mask, name.to_owned()))
    });
    let Some((id, mask, name)) = row else { return Ok(None) };
    let t = lua.create_table()?;
    t.set("idItemProfeciency", id)?;
    t.set("bHasProficiency", mask == 0 || u.item_proficiencies() & mask != 0)?;
    t.set("strName", name)?;
    Ok(Some(t))
}

/// `GetUnlocks` (`FUN_140418240`): the generic unlocks using the item gives, nil for one that gives none.
fn unlocks(lua: &Lua, item: &Value) -> mlua::Result<Option<Table>> {
    let Some((u, id)) = units(lua).zip(item_id_of(lua, item)) else { return Ok(None) };
    let g = u.generic_unlocks.borrow();
    let Some(set) = g.item_sets.get(&id) else { return Ok(None) };
    let list = lua.create_table()?;
    for flags in g.sets.get(set).iter().flat_map(|r| &r.entries).filter_map(|&e| g.flags_of(e)) {
        list.raw_push(crate::generic_unlock::unlock_table(lua, &g, &flags)?)?;
    }
    Ok(Some(list))
}

/// `GetRequiredRace` (`FUN_140419770`): the `Race.enumName` of each race in `raceRequired`, nil for an item any may use.
fn required_races(lua: &Lua, item: &Value) -> Option<Vec<String>> {
    let u = units(lua)?;
    let mask = with_def(lua, item, 0, |_, i| i.race_required);
    let race = |bit: u32| u.extras.tables.race_enum_names.get(&(bit + 1)).cloned();
    let names: Vec<String> = (0..16).filter(|b| mask >> b & 1 != 0).filter_map(race).collect();
    (!names.is_empty()).then_some(names)
}

impl Units {
    /// The ms left of an item that does not last (`item + 0x120`), `None` for an item the player does not have.
    fn item_time_left(&self, guid: u64) -> Option<u32> {
        let item = self.item(guid)?;
        if item.expires_at == 0 {
            return Some(0);
        }
        Some((item.expires_at.wrapping_sub(self.clock()) as i32).max(0) as u32)
    }
}

/// `GetItemPower` (`FUN_140418400`): ten times its power, truncated; 0 for what has none.
fn item_power(lua: &Lua, item: &Value) -> i64 {
    let power = units(lua).and_then(|u| crate::item_tooltip::item_power(lua, &u, item)).unwrap_or(0.0);
    if power > 0.0 { (power * 10.0) as i64 } else { 0 }
}

fn add_kinds<M: UserDataMethods<LuaItem>>(m: &mut M) {
    // FUN_1404175f0: one of the player's items.
    m.add_function("isInstance", |_, v: Value| Ok(matches!(item_of(&v), Some(LuaItem::Instance(_)))));
    // FUN_140417470 / FUN_1404174f0. PROVISIONAL: every reference has an item's data and its levels block.
    m.add_function("isData", |_, v: Value| Ok(item_of(&v).is_some()));
    m.add_function("isModdableData", |_, v: Value| Ok(item_of(&v).is_some()));
    // FUN_140417570: rune data is not modelled.
    m.add_function("isRuneData", |_, _: Value| Ok(false));
    // FUN_140418cb0: false for a reference without an instance.
    m.add_function("IsSoulbound", |lua, this: Value| {
        let Some(i) = instance_of(lua, &this) else { return Ok(false) };
        Ok(with_def(lua, &this, false, |_, def| i.is_bound(def)))
    });
    // FUN_14041cbf0.
    m.add_function("IsCommodity", |lua, this: Value| {
        Ok(with_def(lua, &this, false, |_, i| crate::marketplace::commodity(i)))
    });
    // FUN_14041cb40 -> FUN_14056a2b0: nil without an item of the player's or a unit the client knows; false for a player of
    // another realm. PROVISIONAL (module docs).
    m.add_function("IsTradeableTo", |lua, (this, unit): (Value, Value)| {
        let unit = unit.as_userdata().and_then(|u| u.borrow::<LuaUnit>().ok()).map(|u| u.0);
        let Some(u) = units(lua).filter(|u| unit.is_some_and(|id| u.get(id).is_some())) else { return Ok(None) };
        let Some(i) = instance_of(lua, &this) else { return Ok(None) };
        // Only a player has an identity.
        let realm = |id: Option<u32>| id.and_then(|id| u.get(id)?.character).map(|c| c.0).filter(|&r| r != 0);
        let near = u.player().is_none() || realm(unit).is_none_or(|r| realm(u.player()) == Some(r));
        Ok(Some(near && with_def(lua, &this, false, |_, def| u.is_tradeable(def, &i))))
    });
    for (name, flag) in [("IsDestroyOnLogout", DESTROY_ON_LOGOUT), ("IsDestroyOnZone", DESTROY_ON_ZONE)] {
        // FUN_14041cfa0 / FUN_14041d000: nil for no item.
        m.add_function(name, move |lua, this: Value| Ok(with_def(lua, &this, None, |_, i| Some(i.flags & flag != 0))));
    }
}

fn add_data<M: UserDataMethods<LuaItem>>(m: &mut M) {
    // FUN_1404191e0 -> FUN_14040fe30: the text under a tooltip without the blanks about it, nil for no item.
    m.add_function("GetItemFlavor", |lua, this: Value| {
        Ok(with_def(lua, &this, None, |d, i| Some(d.text(i.tooltip_text).trim_matches([' ', '\r', '\n']).to_owned())))
    });
    m.add_function("GetSetBonuses", |lua, this: Value| set_bonuses(lua, &this));
    m.add_function("GetAdditiveInfo", |lua, (this, catalyst): (Value, Value)| additive_info(lua, &this, &catalyst));
    m.add_function("GetGlobalCatalystInfo", |lua, this: Value| global_catalyst_info(lua, &this));
    m.add_function("GetItemPower", |lua, this: Value| Ok(item_power(lua, &this)));
    m.add_function("GetProficiencyInfo", |lua, this: Value| proficiency_info(lua, &this));
    m.add_function("GetUnlocks", |lua, this: Value| unlocks(lua, &this));
    m.add_function("GetRequiredRace", |lua, this: Value| Ok(required_races(lua, &this)));
    // FUN_140419900: the `Faction2` name, nil without one.
    m.add_function("GetRequiredFaction", |lua, this: Value| {
        Ok(with_def(lua, &this, None, |d, i| {
            d.faction_texts.get(&i.faction_required).map(|&t| d.text(t).to_owned())
        }))
    });
    // FUN_140419a40: the schematic a one-use recipe is (record `+0x1cc`), nil for any other item.
    m.add_function("GetTradeskillSchematicId", |lua, this: Value| {
        let Some((u, id)) = units(lua).zip(item_id_of(lua, &this)) else { return Ok(None) };
        Ok(u.tradeskill_tables().one_use.get(&id).and_then(|l| l.first().copied()))
    });
    // FUN_14041ca00: 0 for an item that is no decor.
    m.add_function("GetHousingDecorInfoId", |lua, this: Value| Ok(with_def(lua, &this, 0, |_, i| i.housing_decor)));
    for (name, mask) in [("GetEquippedCount", MASK_EQUIPPED), ("GetBankCount", MASK_BANK)] {
        // FUN_1404180e0 / FUN_140418160: nil for no item.
        m.add_function(name, move |lua, this: Value| {
            let Some((u, id)) = units(lua).zip(with_def(lua, &this, None, |_, i: &ItemDef| Some(i.id))) else {
                return Ok(None);
            };
            Ok(Some(u.item_count(mask, id)))
        });
    }
    // FUN_14041ce30: how long it lasts, in minutes and 0 seconds; nil for no item.
    m.add_function("GetDurationTotal", |lua, this: Value| {
        Ok(with_def(lua, &this, (None, None), |_, i| (Some(i.expiration_minutes), Some(0))))
    });
    // FUN_14041ceb0: what is left of that, in minutes and seconds; nothing for an item the player does not have.
    m.add_function("GetDurationRemaining", |lua, this: Value| {
        let left = match item_of(&this) {
            Some(LuaItem::Instance(guid)) => units(lua).and_then(|u| u.item_time_left(guid)),
            _ => None,
        };
        let seconds = left.map(|ms| ms / 1000);
        Ok((seconds.map(|s| s / 60), seconds.map(|s| s % 60)))
    });
}

fn add_satchel<M: UserDataMethods<LuaItem>>(m: &mut M) {
    // FUN_140419e70: one of the player's items that is a crafting material (record `+0x1c8`).
    m.add_function("CanMoveToSupplySatchel", |lua, this: Value| {
        let Some((u, i)) = units(lua).zip(instance_of(lua, &this)) else { return Ok(false) };
        Ok(u.material_of(i.item_id) != 0)
    });
    // FUN_140419ef0: 0x012A for `nCount` of it, or its whole stack. The native says it returns a value and pushes none,
    // so Lua gets its last argument.
    m.add_function("MoveToSupplySatchel", |lua, (this, count): (Value, Value)| {
        if let Some((u, i)) = units(lua).zip(instance_of(lua, &this)) {
            let all = i.stack_count.max(1);
            let count = if count.is_nil() { all } else { number_arg(&count) };
            u.push_request(ClientRequest::ItemToSupplySatchel(ItemToSupplySatchel { item_guid: i.guid, count }));
        }
        Ok(())
    });
    // FUN_14041a050: 0x0184 for `nCount` of a material the satchel holds, or all of it.
    m.add_function("TakeFromSupplySatchel", |lua, (this, count): (Value, Value)| {
        if let Some((u, id)) = units(lua).zip(item_id_of(lua, &this)) {
            let material = u.material_of(id);
            let held = if material == 0 { 0 } else { u.satchel_count(material) };
            let count = if count.is_nil() { held } else { number_arg(&count) };
            let m = ItemFromSupplySatchel { material_id: material as u16, count, destination: ANYWHERE };
            u.push_request(ClientRequest::ItemFromSupplySatchel(m));
        }
        Ok(())
    });
}

pub(crate) fn add_methods<M: UserDataMethods<LuaItem>>(m: &mut M) {
    add_kinds(m);
    add_data(m);
    add_satchel(m);
}

#[cfg(test)]
mod tests {
    use super::*;

    const THROW: Throw = Throw { x: 1.0, y: 0.0, radius_min: 0.0, radius_max: 0.4, start_angle: 0.0, arc: 6.0 };

    fn with(kind: u32, value: f32) -> Throw {
        let mut t = THROW;
        t.catalyse(&[kind, 0, 0, 0, 0], &[value, 0.0, 0.0, 0.0, 0.0]);
        t
    }

    #[test]
    fn a_catalyst_changes_the_throw() {
        assert_eq!(with(catalyst::SWAP, 0.0), Throw { x: 0.0, y: 1.0, ..THROW });
        assert_eq!(with(catalyst::SCALE, 2.0), Throw { x: 2.0, ..THROW });
        assert_eq!(with(catalyst::SCALE_RADIUS, 0.5), Throw { radius_max: 0.2, ..THROW });
        assert_eq!(with(catalyst::RAISE_INNER_RADIUS, 0.5), Throw { radius_min: 0.2, ..THROW });
        let turned = with(catalyst::ROTATE, 90.0);
        assert!(turned.x.abs() < 1e-6 && (turned.y - 1.0).abs() < 1e-6);
        assert_eq!(with(catalyst::CRAFT, 3.0), THROW, "one of the whole craft leaves the throw alone");
    }
}
