//! Looking at what another player wears: `Unit:Inspect` (`FUN_140661cd0`) asks with 0x0552 InspectUnitRequest, and
//! 0x0553 InspectUnitResponse (`FUN_1403deff0`) answers with the items, which `Inspect(unitTarget, arItems)` hands to
//! the Character addon's window.
//!
//! The items are not the player's: each `Game.ItemData` is a reference made of its record (`FUN_140411b60`), with an
//! item's data and what is set in it but no instance, so `isInstance` is false of it. An item `Item2.tbl` lacks is left
//! out. The answer also gives the unit its average item level (`unit + 0xd4c`), which `Unit:GetEffectiveItemLevel`
//! reads: over the items given, whatever slot they are in, with the local player's level for the empty slots
//! ([`openstar_rules::creature::average_item_level`]).

use mlua::{Lua, UserDataMethods};
use openstar_wire::{InspectUnitRequest, InspectUnitResponse};

use crate::item::{data, ItemInstance};
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, LuaUnit, Units};

impl Units {
    /// 0x0553.
    pub(crate) fn unit_inspected(&self, m: &InspectUnitResponse) {
        let items: Vec<ItemInstance> = m.items.iter().map(|r| ItemInstance::from_record(r, self.clock())).collect();
        let guids: Vec<u64> = items.iter().map(|i| i.guid).collect();
        {
            // The items of whoever was inspected before go: only one is looked at.
            let mut kept = self.extras.inspected_items.borrow_mut();
            kept.clear();
            kept.extend(items.into_iter().map(|i| (i.guid, i)));
        }
        let mut whose = self.extras.inspected_units.borrow_mut();
        whose.clear();
        whose.insert(m.unit_id, guids.clone());
        drop(whose);
        let list = guids.into_iter().map(EventArg::ItemInspected).collect();
        self.fire("Inspect", vec![self.unit_arg(m.unit_id), EventArg::List(list)]);
    }

    /// An item of the unit inspected last.
    pub(crate) fn inspected_item(&self, guid: u64) -> Option<ItemInstance> {
        self.extras.inspected_items.borrow().get(&guid).copied()
    }
}

/// The average item level of an inspected unit, `None` for one that was not. PROVISIONAL: an item's level is its
/// `powerLevel`, as for the player's own ([`crate::item::average_item_level`]).
pub(crate) fn inspected_item_level(lua: &Lua, u: &Units, unit: u32) -> Option<f32> {
    let guids = u.extras.inspected_units.borrow().get(&unit).cloned()?;
    let d = data(lua);
    let worn = guids.iter().filter_map(|&g| d.items.get(&u.inspected_item(g)?.item_id));
    let level = u.player().and_then(|p| u.get(p)).map_or(0, |p| {
        openstar_rules::creature::effective_level(p.level, p.scaled_level)
    });
    let worn: Vec<_> = worn.map(|i| (i.item_slot, i.power_level)).collect();
    Some(openstar_rules::creature::average_item_level(worn, &d.slot_weights, level))
}

pub(crate) fn add_methods<M: UserDataMethods<LuaUnit>>(m: &mut M) {
    // FUN_140661cd0: nothing for a unit the client does not know.
    m.add_method("Inspect", |lua, this, ()| {
        if let Some(u) = units(lua).filter(|u| u.get(this.0).is_some()) {
            u.push_request(ClientRequest::InspectUnit(InspectUnitRequest { target_unit_id: this.0 }));
        }
        Ok(())
    });
}
