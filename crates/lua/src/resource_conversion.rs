//! The resource conversions (`DAT_140c659c8`, built by `FUN_1404ab490`) and `MatrixWindow:GetResourceConversions`.
//!
//! **Store** (`FUN_1404ab490`): every `ResourceConversion.tbl` row with a non-zero `ID`, `sourceCount` and
//! `targetCount` (by `ID`, the first row of an id kept), then every `ResourceConversionGroup.tbl` row with a non-zero
//! `ID` (the first row of an id kept): its `resourceConversionId00..05` that name a stored conversion of the same
//! `resourceConversionTypeEnum` as the first one found, by conversion id. A group with none is dropped.
//!
//! **`GetResourceConversions()`** (`FUN_1406ecd40`; the argument must be a window, `FUN_1406e8880`): a list built
//! over the groups `GameFormula.tbl` row 0x955 names in `dataint0..3` (read once, `DAT_140c8b048..54`), each
//! group's conversions in id order. Each conversion gets a table with `idConversion`; one of type 4 (currency) also
//! gets `idSource` (`sourceId`), `monSource` (a `Game.Money` of `sourceCount` of currency `sourceId`), `idTarget`
//! and `monTarget` likewise. When it has a `surchargeId` whose `AccountCurrencyType.tbl` row exists
//! (`FUN_1401e87e0`) and a positive `surchargeCount`, it also gets `surchargeSprite` (the row's `iconName`),
//! `surchargeTooltip` (its `localizedTextId`, `FUN_14034bdd0`), `monSurcharge` (`surchargeCount`, money type 1,
//! account currency `surchargeId`), `nSourceCount`, `nAvailableCount` (`FUN_1404ab2b0`), `eType` and
//! `nTargetCount`, and only then is it added to the list.
//!
//! **`nAvailableCount`** (`FUN_1404ab2b0`) for type 4: the player's currency `sourceId` (world `+0x15f0`, ids
//! 1..=14) less its remainder by `sourceCount`, as an int, 0 unless positive. Types below 2 count an item and type 3
//! an account currency; the list never shows them.
//!
//! **`Unit:GetResourceConversions()`** and **`Unit:ConvertResource(idConversion, nCount)`** (`FUN_14065eec0`): the
//! conversions of the unit's creature's `resourceConversionGroupId`, and 0x00D7 for one of them
//! (`spec/protocol/0x00D7-ConvertResource.md`). **PROVISIONAL**: the first native was not read; its keys are the ones
//! `ResourceConversion.lua` reads, with `idTtarget` as it spells it.

//! **`Unit:GetRepTurninItems()`** (`FUN_14065c020`): nil unless the group of the unit's creature has flag 4
//! ([`FLAG_REP_TURN_IN`]); else `{ idRep, nRepAmount, itemRequired }` for each of the player's items (worn, carried and in
//! locations 8 and 9) an item conversion of the group takes, in the group's order. The decompilation loses the first
//! two names, which are Carbine's own (`UI/LuaDocData/data.xml`). **PROVISIONAL**: `idRep` and `nRepAmount` are taken
//! to be the conversion's target and `targetCount`. **Not built**: the group's flag 2, which has the amount worked out
//! from the item (`FUN_140648120`, not read), so it is left out; and type 2, any item that meets the prerequisite
//! `sourceId`. In build 16042 only group 14 has flag 4, and no `Creature2.tbl` row names it, so the answer is always nil.

use std::collections::{BTreeMap, HashMap};

use mlua::{Lua, Table, UserDataMethods};

use crate::money::Money;
use crate::item::LuaItem;
use crate::unit::{units, ClientRequest, LuaUnit, Units};

/// The `GameFormula.tbl` row naming the Primal Matrix's conversion groups (`FUN_1406ecd40`).
const MATRIX_GROUPS_FORMULA: u32 = 0x955;

/// `resourceConversionTypeEnum`: an item into an item, an item into reputation, an account currency into reputation.
const TYPE_ITEM_TO_ITEM: u32 = 0;
const TYPE_ITEM_TO_REP: u32 = 1;
const TYPE_ACCOUNT_CURRENCY_TO_REP: u32 = 3;
/// `ResourceConversionGroup.flags`: the group is of items that count as reputation, and each item is worth its own.
const FLAG_REP_TURN_IN: u32 = 0x4;
const FLAG_REP_BY_ITEM: u32 = 0x2;
/// The containers a conversion takes its items from: the inventory and the supply satchel ([`Units::item_count`]).
const SOURCE_CONTAINERS: u32 = 0x2;
/// `ResourceConversion.flags`: made on the `ResourceConversion` confirm button, away from a creature.
const FLAG_ANYWHERE: u32 = 0x1;
/// `resourceConversionTypeEnum` of a currency-to-currency conversion.
const TYPE_CURRENCY: u32 = 4;

/// A `ResourceConversion.tbl` row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResourceConversionRow {
    /// `ID`.
    pub id: u32,
    /// `resourceConversionTypeEnum` (`+0x04`).
    pub kind: u32,
    /// `sourceId` (`+0x08`).
    pub source_id: u32,
    /// `sourceCount` (`+0x0c`).
    pub source_count: u32,
    /// `targetId` (`+0x10`).
    pub target_id: u32,
    /// `targetCount` (`+0x14`).
    pub target_count: u32,
    /// `surchargeId` (`+0x18`), an `AccountCurrencyType.tbl` id.
    pub surcharge_id: u32,
    /// `surchargeCount` (`+0x1c`).
    pub surcharge_count: u32,
    /// `flags` (`+0x20`): bit 0, it needs no creature ([`FLAG_ANYWHERE`]).
    pub flags: u32,
}

/// The conversion store: groups by id, each its conversions by id.
#[derive(Debug, Clone, Default)]
pub struct ResourceConversions {
    /// Every conversion by id (`DAT_140c659c8 + 0x30`).
    rows: BTreeMap<u32, ResourceConversionRow>,
    groups: BTreeMap<u32, BTreeMap<u32, ResourceConversionRow>>,
    /// `ResourceConversionGroup.flags` (`+0x04`) by group.
    flags: HashMap<u32, u32>,
}

impl ResourceConversions {
    /// `FUN_1404ab490` over the tables: the conversions, and the groups as (`ID`, `resourceConversionId00..05`).
    pub fn new(rows: Vec<ResourceConversionRow>, groups: Vec<(u32, [u32; 6])>) -> ResourceConversions {
        let mut by_id = BTreeMap::new();
        for r in rows.into_iter().filter(|r| r.id != 0 && r.source_count != 0 && r.target_count != 0) {
            by_id.entry(r.id).or_insert(r);
        }
        let mut out = BTreeMap::new();
        for (id, members) in groups {
            if id == 0 || out.contains_key(&id) {
                continue;
            }
            let mut kind = None;
            let mut group = BTreeMap::new();
            for m in members.into_iter().filter(|&m| m != 0) {
                let Some(r) = by_id.get(&m) else { continue };
                if *kind.get_or_insert(r.kind) != r.kind {
                    continue;
                }
                group.insert(r.id, r.clone());
            }
            if !group.is_empty() {
                out.insert(id, group);
            }
        }
        ResourceConversions { rows: by_id, groups: out, flags: HashMap::new() }
    }

    /// The same store with the groups' `flags`.
    pub fn with_flags(self, flags: HashMap<u32, u32>) -> ResourceConversions {
        ResourceConversions { flags, ..self }
    }

    /// `FUN_140527630`: a conversion by its id.
    pub fn get(&self, id: u32) -> Option<&ResourceConversionRow> {
        self.rows.get(&id)
    }

    /// A group's conversions in id order.
    pub fn group(&self, id: u32) -> impl Iterator<Item = &ResourceConversionRow> {
        self.groups.get(&id).into_iter().flat_map(|g| g.values())
    }
}

impl Units {
    /// Sets the conversion store.
    pub fn with_resource_conversions(mut self, conversions: ResourceConversions) -> Units {
        self.resource_conversions = conversions;
        self
    }

    /// `FUN_1404ab2b0`: what the player has of the source less its remainder by `sourceCount`, 0 unless positive.
    fn available_count(&self, r: &ResourceConversionRow) -> i32 {
        let held = match r.kind {
            TYPE_ITEM_TO_ITEM | TYPE_ITEM_TO_REP => i64::from(self.item_count(SOURCE_CONTAINERS, r.source_id)),
            TYPE_ACCOUNT_CURRENCY_TO_REP => self.wallet().account_currency(r.source_id as i32) as i64,
            TYPE_CURRENCY if (1..=14).contains(&r.source_id) => self.wallet().currency(r.source_id as i32) as i64,
            _ => 0,
        };
        let n = held - held % i64::from(r.source_count.max(1));
        if n > 0 { n as i32 } else { 0 }
    }

    /// What `SetActionData` refuses a `ResourceConversion` confirm button's conversion for (`FUN_140523050`).
    pub(crate) fn exchange_refused(&self, id: u32) -> Option<&'static str> {
        match self.resource_conversions.get(id) {
            None => Some("Must be a valid conversion"),
            Some(r) if r.flags & FLAG_ANYWHERE == 0 => Some("Provided conversion must be done with a creature"),
            Some(_) => None,
        }
    }

    /// The `ResourceConversion` confirm button's click (`FUN_1405231a0` -> `FUN_1404ab3b0`): 0x00D7 for `times` the
    /// conversion's source, when the player has that and the surcharge. Whether it was sent.
    pub(crate) fn exchange_resource(&self, id: u32, times: u32) -> bool {
        let Some(r) = self.resource_conversions.get(id).filter(|r| r.flags & FLAG_ANYWHERE != 0) else { return false };
        let count = times.wrapping_mul(r.source_count);
        if !self.can_convert(r, count) {
            return false;
        }
        let m = openstar_wire::ConvertResource { conversion_id: r.id as _, count, item_guid: 0 };
        self.push_request(ClientRequest::ConvertResource(m));
        true
    }

    /// `FUN_1404ab150`: whether the player can convert `count` of a conversion's source: at least its `sourceCount`, no more
    /// than they have once what is left over is taken off, and with the surcharge in its account currency for each time.
    fn can_convert(&self, r: &ResourceConversionRow, count: u32) -> bool {
        let count = count - count % r.source_count.max(1);
        let surcharge = u64::from((count / r.source_count.max(1)).wrapping_mul(r.surcharge_count));
        count as i32 > 0
            && i64::from(count) <= i64::from(self.available_count(r))
            && (r.surcharge_id == 0 || self.wallet().account_currency(r.surcharge_id as i32) >= surcharge)
    }

    /// `FUN_1404ab040` for an item sold to a conversion NPC: 0x00D7 for `count` of it, by the conversion of the NPC's
    /// group that takes the item.
    pub(crate) fn convert_item(&self, unit: u32, item: &crate::item::ItemInstance, count: u32) {
        let group = self.creature_activation(unit).conversion_group;
        let takes = |r: &&ResourceConversionRow| {
            matches!(r.kind, TYPE_ITEM_TO_ITEM | TYPE_ITEM_TO_REP) && r.source_id == item.item_id
        };
        let Some(r) = self.resource_conversions.group(group).find(takes) else { return };
        if !self.can_convert(r, count) {
            return;
        }
        let m = openstar_wire::ConvertResource { conversion_id: r.id as _, count, item_guid: item.guid };
        self.push_request(ClientRequest::ConvertResource(m));
    }
}

/// The conversion NPCs' `Unit` methods (module docs).
pub(crate) fn add_conversion_methods<M: UserDataMethods<LuaUnit>>(m: &mut M) {
    m.add_method("GetResourceConversions", |lua, this, ()| {
        let Some(u) = units(lua) else { return Ok(None) };
        let group = u.creature_activation(this.0).conversion_group;
        if group == 0 {
            return Ok(None);
        }
        let data = crate::money::currency_data(lua);
        let list = lua.create_table()?;
        for r in u.resource_conversions.group(group) {
            let t = lua.create_table()?;
            t.set("idConversion", r.id)?;
            t.set("eType", r.kind)?;
            t.set("nSourceCount", r.source_count)?;
            t.set("nTargetCount", r.target_count)?;
            t.set("nAvailableCount", u.available_count(r))?;
            if matches!(r.kind, TYPE_ITEM_TO_ITEM | TYPE_ITEM_TO_REP) {
                t.set("itemSource", LuaItem::Data(r.source_id))?;
            }
            if r.kind == TYPE_ACCOUNT_CURRENCY_TO_REP {
                let row = data.account_currencies.get(&r.source_id);
                t.set("accountCurrencySprite", row.map_or("", |c| c.icon.as_str()))?;
                let text = row.and_then(|c| data.texts.get(&c.text_id));
                t.set("accountCurrencyTooltip", text.map_or("", String::as_str))?;
            }
            if r.kind == TYPE_ITEM_TO_ITEM {
                t.set("itemTarget", LuaItem::Data(r.target_id))?;
            } else {
                t.set("idTtarget", r.target_id)?;
                t.set("strName", u.quest_data.factions.get(&r.target_id).map_or("", |f| f.name.as_str()))?;
            }
            list.raw_push(t)?;
        }
        Ok(Some(list))
    });
    m.add_method("GetRepTurninItems", |lua, this, ()| rep_turnin_items(lua, this.0));
    // FUN_1404ab040 for the item conversions, FUN_1404ab3b0 for the rest.
    m.add_method("ConvertResource", |lua, this, (id, count): (Option<f64>, Option<f64>)| {
        let Some(u) = units(lua) else { return Ok(()) };
        let (id, count) = (id.unwrap_or(0.0) as i64 as u32, count.unwrap_or(0.0) as i64 as u32);
        let group = u.creature_activation(this.0).conversion_group;
        let Some(r) = u.resource_conversions.group(group).find(|r| group != 0 && r.id == id) else { return Ok(()) };
        if !u.can_convert(r, count) {
            return Ok(());
        }
        let of_item = matches!(r.kind, TYPE_ITEM_TO_ITEM | TYPE_ITEM_TO_REP);
        let item = u.items().into_iter().find(|i| of_item && i.item_id == r.source_id);
        let m = openstar_wire::ConvertResource { conversion_id: id as _, count, item_guid: item.map_or(0, |i| i.guid) };
        u.push_request(ClientRequest::ConvertResource(m));
        Ok(())
    });
}

/// `Unit:GetRepTurninItems` (module docs).
fn rep_turnin_items(lua: &Lua, unit: u32) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua).filter(|u| u.get(unit).is_some() && u.player().is_some()) else { return Ok(None) };
    let group = u.creature_activation(unit).conversion_group;
    let flags = u.resource_conversions.flags.get(&group).copied().unwrap_or(0);
    if flags & FLAG_REP_TURN_IN == 0 {
        return Ok(None);
    }
    let list = lua.create_table()?;
    let mut held = u.items();
    held.retain(|i| crate::repair::REPAIR_LOCATIONS.contains(&i.location));
    for r in u.resource_conversions.group(group).filter(|r| r.kind <= TYPE_ITEM_TO_REP) {
        for i in held.iter().filter(|i| i.item_id == r.source_id) {
            let t = lua.create_table()?;
            t.set("idRep", r.target_id)?;
            if flags & FLAG_REP_BY_ITEM == 0 {
                t.set("nRepAmount", r.target_count)?;
            }
            t.set("itemRequired", LuaItem::Instance(i.guid))?;
            list.raw_push(t)?;
        }
    }
    Ok(Some(list))
}

/// `MatrixWindow:GetResourceConversions` (`FUN_1406ecd40`).
pub(crate) fn resource_conversions(lua: &Lua) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(list) };
    let groups = u.formulas().row(MATRIX_GROUPS_FORMULA).map(|f| [f.ints[0], f.ints[1], f.ints[2], f.ints[3]]);
    let data = crate::money::currency_data(lua);
    for group in groups.unwrap_or_default().into_iter().filter(|&g| g != 0) {
        for r in u.resource_conversions.group(group) {
            if r.kind != TYPE_CURRENCY {
                continue;
            }
            let Some(surcharge) = data.account_currencies.get(&r.surcharge_id).filter(|_| r.surcharge_id != 0) else {
                continue;
            };
            if r.surcharge_count == 0 {
                continue;
            }
            let t = lua.create_table()?;
            t.set("idConversion", r.id)?;
            t.set("idSource", r.source_id)?;
            t.set("monSource", Money { amount: r.source_count.into(), ..Money::new(r.source_id as i32) })?;
            t.set("idTarget", r.target_id)?;
            t.set("monTarget", Money { amount: r.target_count.into(), ..Money::new(r.target_id as i32) })?;
            t.set("surchargeSprite", surcharge.icon.as_str())?;
            t.set("surchargeTooltip", data.texts.get(&surcharge.text_id).map_or("", String::as_str))?;
            t.set(
                "monSurcharge",
                Money { amount: r.surcharge_count.into(), account_currency: r.surcharge_id as i32, ..Money::new(1) },
            )?;
            t.set("nSourceCount", r.source_count)?;
            t.set("nAvailableCount", u.available_count(r))?;
            t.set("eType", r.kind)?;
            t.set("nTargetCount", r.target_count)?;
            list.raw_push(t)?;
        }
    }
    Ok(list)
}
