//! The inventory slots the addons lock while they hold on to an item (`world + 0x73d0`): the Mail addon locks each it
//! attaches. `Unit:LockInventorySlot` (`FUN_14065c960` -> `FUN_14053bab0`), `UnlockInventorySlot` (`FUN_14065ca30` ->
//! `FUN_14053bba0`), `IsInventorySlotLocked` (`FUN_14065cb00`) and `UnlockAllInventorySlots` (`FUN_14065cc80`) take an
//! inventory id (`location << 8 | slot`) and work on the local player alone.
//!
//! The map counts how often a slot was locked; each unlock takes one off, down to 0, which is unlocked. Nothing else of the
//! client is told.

use mlua::{Lua, UserDataMethods, Value};

use crate::unit::{units, LuaUnit, Units};

/// The locations below 300 keep their id; the client keeps the location as one byte of it (`FUN_14065cb00`).
fn slot_id(v: &Value) -> u32 {
    crate::quest_log::number_arg(v) & 0xffff
}

impl Units {
    /// Whether the slot with this inventory id is locked.
    pub fn slot_locked(&self, inventory_id: u32) -> bool {
        self.extras.locked_slots.borrow().contains_key(&inventory_id)
    }
}

fn with_player(lua: &Lua, unit: u32, f: impl FnOnce(&Units)) {
    if let Some(u) = units(lua).filter(|u| u.player() == Some(unit) && u.get(unit).is_some()) {
        f(&u);
    }
}

pub(crate) fn add_methods<M: UserDataMethods<LuaUnit>>(m: &mut M) {
    m.add_method("LockInventorySlot", |lua, this, id: Value| {
        with_player(lua, this.0, |u| *u.extras.locked_slots.borrow_mut().entry(slot_id(&id)).or_default() += 1);
        Ok(())
    });
    m.add_method("UnlockInventorySlot", |lua, this, id: Value| {
        with_player(lua, this.0, |u| {
            let mut locked = u.extras.locked_slots.borrow_mut();
            if let Some(times) = locked.get_mut(&slot_id(&id)) {
                *times -= 1;
                if *times == 0 {
                    locked.remove(&slot_id(&id));
                }
            }
        });
        Ok(())
    });
    m.add_method("IsInventorySlotLocked", |lua, this, id: Value| {
        let mut locked = false;
        with_player(lua, this.0, |u| locked = u.slot_locked(slot_id(&id)));
        Ok(locked)
    });
    m.add_method("UnlockAllInventorySlots", |lua, this, ()| {
        with_player(lua, this.0, |u| u.extras.locked_slots.borrow_mut().clear());
        Ok(())
    });
}
