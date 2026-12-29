//! A guild's or War Party's bank (`crate::guild`): its tabs, items, item transfers and logs.
//!
//! A tab is an item location: `100 +` its 0-based index for a guild (type 1), `200 +` it for any other type. Lua counts
//! tabs and slots from 1. An item of a bank is a `Game.ItemData` like the player's own ([`Units::item`]).
//!
//! - 0x0478 (`FUN_14057d6e0`) adds tabs (`GuildBankTabCount`), 0x0479 (`FUN_14057d5b0`) names them
//!   (`GuildBankTabRename`).
//! - `Guild:OpenBankTab(nTab)` (`FUN_14057ee50`) asks for a tab's items with 0x0477 the first time; 0x047A
//!   (`FUN_14057cdc0`) brings them, marks the tab loaded and open, and fires `GuildBankTab(guild, nTab)`, which a loaded
//!   tab fires at once. A tab the guild does not have is `GuildResult` 0x40.
//! - 0x046F (`FUN_14057d190`), 0x0470 (`FUN_14057d370`) and 0x0476 (`FUN_14057d530`) put, take and recount an item:
//!   `GuildBankItem(guild, nTab, nSlot, item, bRemoved)` (`FUN_1404277d0`).
//! - Moving an item (`FUN_14057f0b0`, [`transfer`]): 0x0471 within the bank, 0x0473 between it and the inventory.
//! - 0x0489 with its bank flag: `GuildBankLog(guild, arLogs)` once the names of all who are in it are known.
//!
//! **PROVISIONAL**: a removed item's event carries the item as its data and stack, as the instance is gone by the time
//! the handlers run; an item that comes with a guid the bank has moves without an event for the slot it left; an item
//! line of the log counts its `nTab` from 1, as the other events do (`FUN_14057dbd0`; the decompilation leaves out
//! whether it adds one).

use std::collections::HashMap;

use openstar_wire::{
    AnyMessage, GuildBankMoveItem, GuildBankOpenTab, GuildBankTransferItem, GuildEventLogEntry, GuildIdentity,
    ItemLocation, WString,
};

use crate::guild::Guild;
use crate::guild_roster::entry_args;
use crate::item::ItemInstance;
use crate::money::Money;
use crate::ui_event::EventArg;
use crate::unit::{ClientRequest, Units};

/// `GuildLib.GuildType_Guild`, the type whose tabs start at location 100.
const TYPE_GUILD: u32 = 1;
/// The most tabs a bank has.
const MAX_TABS: u32 = 10;
/// The open tab (`+0x280`) when none is.
pub(crate) const NO_TAB: u32 = 300;
/// The item location of the inventory.
const INVENTORY: u16 = 1;
/// `GuildLib.GuildResult_*` 0x44, for a move of nothing or with a tab of another kind of organization.
const RESULT_NO_ITEM: i64 = 0x44;
/// `EndBankItemTransfer` when the picked item is not where it was picked.
const RESULT_ITEM_MOVED: i64 = 0x45;
/// What a tab the guild does not have raises.
const RESULT_INVALID_TAB: i64 = 0x40;
/// `GuildLib.GuildType_WarParty`, whose tabs start at location 200.
const TYPE_WAR_PARTY: u32 = 3;

/// One bank tab (0x28 bytes).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BankTab {
    /// `+0x00`: 0x047A brought its items.
    pub loaded: bool,
    /// `+0x18`, unset until the server names it.
    pub name: Option<String>,
    /// `+0x20`: the items the player took from it today.
    pub withdrawn_today: u32,
}

/// A bank.
#[derive(Debug, Clone, PartialEq)]
pub struct GuildBank {
    /// `+0x270` / `+0x278`.
    pub tabs: Vec<BankTab>,
    /// `+0x298`: the items by guid; each has its tab and slot.
    pub(crate) items: HashMap<u64, ItemInstance>,
    /// `+0x280`: the open tab's location, [`NO_TAB`] for none.
    pub open: u32,
    pub(crate) picked: Option<Picked>,
}

/// The item `BeginBankItemTransfer` picked (`FUN_14057f6a0`), where it was, and how many of it, 0 for all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Picked {
    pub item: u64,
    pub at: (u16, u32),
    pub count: u32,
}

impl Default for GuildBank {
    fn default() -> GuildBank {
        GuildBank { tabs: Vec::new(), items: HashMap::new(), open: NO_TAB, picked: None }
    }
}

impl GuildBank {
    /// Tabs are added up to `count`, never taken away (`FUN_14057d6e0`); whether any was.
    pub(crate) fn set_tab_count(&mut self, count: u32) -> bool {
        let count = count.min(MAX_TABS) as usize;
        let more = count > self.tabs.len();
        if more {
            self.tabs.resize(count, BankTab::default());
        }
        more
    }

    pub(crate) fn set_tab_names(&mut self, names: &[WString; 10]) {
        for (tab, name) in self.tabs.iter_mut().zip(names) {
            tab.name = Some(name.to_string_lossy());
        }
    }

    pub(crate) fn set_withdrawn(&mut self, items: &[u32; 10]) {
        for (tab, &n) in self.tabs.iter_mut().zip(items) {
            tab.withdrawn_today = n;
        }
    }
}

impl Guild {
    /// The location of its bank's first tab.
    pub fn bank_base(&self) -> u32 {
        if self.kind == TYPE_GUILD { 100 } else { 200 }
    }

    /// Its bank's tab `tab`, counted from 1.
    pub(crate) fn bank_tab(&self, tab: i64) -> Option<&BankTab> {
        self.bank.tabs.get(usize::try_from(tab.checked_sub(1)?).ok()?)
    }

    /// The items of tab `tab` (from 1) by slot.
    pub(crate) fn bank_tab_items(&self, tab: i64) -> Vec<ItemInstance> {
        let at = i64::from(self.bank_base()) + tab - 1;
        let mut items: Vec<_> = self.bank.items.values().filter(|i| i64::from(i.location) == at).copied().collect();
        items.sort_by_key(|i| i.slot);
        items
    }
}

/// A rank's rights to a tab, 6 bits of its `bank_tab_permissions` each (`FUN_140699e60`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TabRights {
    /// Bits 0..2: the row of `GuildLib.GetBankWithdrawLimits`, from 0.
    pub withdraw_limit: u32,
    /// Bits 3, 4 and 5.
    pub visible: bool,
    pub deposit: bool,
    pub authenticator: bool,
}

impl TabRights {
    fn shift(tab: u32) -> u32 {
        tab.wrapping_mul(6) & 0x3f
    }

    /// The rights to tab `tab`, from 0, in a rank's word.
    pub fn of(word: u64, tab: u32) -> TabRights {
        let bits = word >> TabRights::shift(tab);
        TabRights {
            withdraw_limit: (bits & 7) as u32,
            visible: bits & 8 != 0,
            deposit: bits & 0x10 != 0,
            authenticator: bits & 0x20 != 0,
        }
    }

    /// `word` with these rights to tab `tab`. A limit past 7 leaves the word's.
    pub fn put(self, word: u64, tab: u32) -> u64 {
        let shift = TabRights::shift(tab);
        let flag = |on: bool, bit: u64| if on { bit } else { 0 };
        let flags = flag(self.visible, 8) | flag(self.deposit, 0x10) | flag(self.authenticator, 0x20);
        let mut out = word & !(0x38 << shift) | flags << shift;
        if self.withdraw_limit < 8 {
            out = out & !(7 << shift) | u64::from(self.withdraw_limit) << shift;
        }
        out
    }
}

/// The lines of a bank log (0x0489), as they came.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BankLog {
    pub guild: u64,
    pub entries: Vec<GuildEventLogEntry>,
}

impl Units {
    /// The bank messages; returns whether `msg` was one.
    pub(crate) fn apply_guild_bank(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::GuildBankTabCountUpdate(m) => {
                let id = m.guild.guild_id;
                if self.with_guild_mut(id, |g| g.bank.set_tab_count(m.tab_count)) == Some(true) {
                    self.fire("GuildBankTabCount", vec![EventArg::Guild(id)]);
                }
            }
            AnyMessage::GuildBankTabNamesUpdate(m) => {
                self.guild_updated(m.guild.guild_id, "GuildBankTabRename", |g| g.bank.set_tab_names(&m.tab_names));
            }
            AnyMessage::GuildBankTabSnapshot(m) => {
                let (id, clock) = (m.guild.guild_id, self.clock());
                let tab = self.with_guild_mut(id, |g| {
                    let tab = u32::from(m.tab_location).wrapping_sub(g.bank_base());
                    g.bank.tabs.get_mut(tab as usize)?.loaded = true;
                    for r in &m.items {
                        g.bank.items.entry(r.item_guid).or_insert_with(|| ItemInstance::from_record(r, clock));
                    }
                    g.bank.open = m.tab_location.into();
                    Some(tab)
                });
                match tab {
                    Some(Some(tab)) => self.tab_event(id, tab),
                    Some(None) => self.guild_result(id, String::new(), 0, RESULT_INVALID_TAB),
                    None => {}
                }
            }
            AnyMessage::GuildBankItemAdded(m) => {
                let item = ItemInstance::from_record(&m.item, self.clock());
                if self.with_guild_mut(m.guild.guild_id, |g| {
                    g.bank.items.retain(|_, i| (i.location, i.slot) != (item.location, item.slot));
                    g.bank.items.insert(item.guid, item);
                })
                .is_some()
                {
                    self.bank_item_event(m.guild.guild_id, &item, false);
                }
            }
            AnyMessage::GuildBankItemRemoved(m) => {
                let gone = self.with_guild_mut(m.guild.guild_id, |g| g.bank.items.remove(&m.item_guid)).flatten();
                if let Some(item) = gone {
                    self.bank_item_event(m.guild.guild_id, &item, true);
                }
            }
            AnyMessage::GuildBankItemStackUpdate(m) => {
                let item = self.with_guild_mut(m.guild.guild_id, |g| {
                    let i = g.bank.items.get_mut(&m.item_guid)?;
                    i.stack_count = m.stack_count;
                    Some(*i)
                });
                if let Some(item) = item.flatten() {
                    self.bank_item_event(m.guild.guild_id, &item, false);
                }
            }
            other => return self.apply_iccomm(other) || self.apply_housing(other),
        }
        true
    }

    /// `GuildBankTab(guild, nTab)`, the tab counted from 0 here.
    fn tab_event(&self, id: u64, tab: u32) {
        self.fire("GuildBankTab", vec![EventArg::Guild(id), EventArg::Int(i64::from(tab) + 1)]);
    }

    /// `FUN_1404277d0`.
    fn bank_item_event(&self, id: u64, item: &ItemInstance, removed: bool) {
        let Some(base) = self.guilds().get(id).map(Guild::bank_base) else { return };
        let value = if removed {
            EventArg::ItemStack(item.item_id, item.stack_count)
        } else {
            EventArg::ItemInstance(item.guid)
        };
        let args = vec![
            EventArg::Guild(id),
            EventArg::Int(i64::from(item.location) - i64::from(base) + 1),
            EventArg::Int(i64::from(item.slot) + 1),
            value,
            EventArg::Bool(removed),
        ];
        self.fire("GuildBankItem", args);
    }

    /// An item of a guild's bank.
    pub(crate) fn guild_bank_item(&self, guid: u64) -> Option<ItemInstance> {
        self.guilds().list().iter().find_map(|g| g.bank.items.get(&guid).copied())
    }

    /// `FUN_14057ee50`: opens the tab at `location`, asking for its items when they never came.
    pub(crate) fn open_bank_tab(&self, guild: GuildIdentity, location: u32) {
        let id = guild.guild_id;
        let loaded = self.with_guild_mut(id, |g| {
            let tab = location.wrapping_sub(g.bank_base());
            let loaded = g.bank.tabs.get(tab as usize).is_some_and(|t| t.loaded);
            if loaded {
                g.bank.open = location;
            }
            loaded.then_some(tab)
        });
        match loaded.flatten() {
            Some(tab) => self.tab_event(id, tab),
            None => self.push_request(ClientRequest::GuildBankOpenTab(GuildBankOpenTab {
                guild,
                tab_location: location as u16 & 0x1ff,
            })),
        }
    }

    /// `FUN_14057f730`: `EndBankItemTransfer`, the picked item to `to`.
    pub(crate) fn end_bank_transfer(&self, guild: GuildIdentity, to: ItemLocation) {
        let picked = self.with_guild_mut(guild.guild_id, |g| g.bank.picked.take()).flatten();
        match picked.filter(|p| self.item(p.item).is_some_and(|i| (i.location, i.slot) == p.at)) {
            Some(p) => self.transfer(guild, p.item, p.count, to, false),
            None => self.guild_result(guild.guild_id, String::new(), 0, RESULT_ITEM_MOVED),
        }
    }

    /// `FUN_14057f0b0`: moves `count` of an item (0 for all of it) to `to`; with `auto` the server finds the slot. A move
    /// that is not from or to a bank tab is `GuildResult` 0x40, one of no item or with a tab of another kind of
    /// organization than the guild (only a guild and a War Party have a bank) 0x44.
    pub(crate) fn transfer(&self, guild: GuildIdentity, item: u64, count: u32, to: ItemLocation, auto: bool) {
        let Some(kind) = self.guilds().get(guild.guild_id).map(|g| g.kind) else { return };
        let refuse = |result| self.guild_result(guild.guild_id, String::new(), 0, result);
        let Some(item) = self.item(item) else { return refuse(RESULT_NO_ITEM) };
        let of_bank = |l: u16| (100..300).contains(&l);
        let of_this_bank = |l: u16| match kind {
            TYPE_GUILD => (100..200).contains(&l),
            TYPE_WAR_PARTY => (200..300).contains(&l),
            _ => false,
        };
        let from = ItemLocation { location: item.location, slot: item.slot };
        let there = |to: &ItemLocation| {
            if auto {
                None
            } else if of_bank(to.location) {
                let at = |i: &&ItemInstance| (i.location, i.slot) == (to.location, to.slot);
                self.guilds().get(guild.guild_id).and_then(|g| g.bank.items.values().find(at).copied())
            } else {
                self.item_at(to.location, to.slot)
            }
        };
        if [from.location, to.location].into_iter().any(|l| of_bank(l) && !of_this_bank(l)) {
            // A tab's items that go neither to a bag nor to a tab, or come from neither, are refused for that first.
            let others = [from.location, to.location].into_iter().filter(|&l| !of_bank(l));
            return refuse(if others.clone().all(|l| l == INVENTORY) { RESULT_NO_ITEM } else { RESULT_INVALID_TAB });
        }
        let other = there(&to);
        let other_guid = other.map_or(0, |i| i.guid);
        let request = match (of_bank(from.location), of_bank(to.location)) {
            (true, true) => ClientRequest::GuildBankMoveItem(GuildBankMoveItem {
                guild,
                source_item_guid: item.guid,
                dest_item_guid: other_guid,
                source_location: from,
                dest_location: to,
                stack_count: count,
            }),
            (true, false) if to.location == INVENTORY => ClientRequest::GuildBankTransferItem(GuildBankTransferItem {
                guild,
                bank_item_guid: item.guid,
                inventory_item_guid: other_guid,
                bank_item_id: item.item_id,
                dest_location: to,
                source_location: from,
                auto_place: auto,
                stack_count: count,
            }),
            (false, true) if from.location == INVENTORY => ClientRequest::GuildBankTransferItem(GuildBankTransferItem {
                guild,
                bank_item_guid: other_guid,
                inventory_item_guid: item.guid,
                bank_item_id: other.map_or(0, |i| i.item_id),
                dest_location: to,
                source_location: from,
                auto_place: auto,
                stack_count: count,
            }),
            _ => return refuse(RESULT_INVALID_TAB),
        };
        self.push_request(request);
    }

    /// `FUN_1406d34c0` with a bank open: a right click on an item of the inventory puts it in the open tab of the
    /// guild (`kind` 1) or War Party (3) whose bank it is.
    pub(crate) fn deposit_in_open_tab(&self, kind: u32, realm_id: u16, item: u64) {
        let open = self.guilds().list().iter().find(|g| g.kind == kind).map(|g| (g.id, g.bank.open));
        if let Some((guild_id, location)) = open.filter(|&(_, l)| l != NO_TAB) {
            let to = ItemLocation { location: location as u16, slot: 0 };
            self.transfer(GuildIdentity { realm_id, guild_id }, item, 0, to, true);
        }
    }

    /// `FUN_1406d50f0` for a drag of the bank of the guild of type `kind`: the picked item to `to` in the bags.
    pub(crate) fn take_picked_bank_item(&self, kind: u32, realm_id: u16, to: ItemLocation) {
        let guild_id = self.guilds().list().iter().find(|g| g.kind == kind && g.bank.picked.is_some()).map(|g| g.id);
        if let Some(guild_id) = guild_id {
            self.end_bank_transfer(GuildIdentity { realm_id, guild_id }, to);
        }
    }

    /// `GuildBankLog(guild, arLogs)` (`FUN_14057dbd0`), or keeps the lines until the names in them are known.
    pub(crate) fn bank_log(&self, log: BankLog) {
        let Some(realm) = self.guilds().get(log.guild).map(|g| g.me.0) else { return };
        let names: Vec<_> = log.entries.iter().map(|e| self.wanted_name((realm, entry_args(e)[0]))).collect();
        let Ok(names) = names.into_iter().collect::<Result<Vec<_>, ()>>() else {
            self.guild_names.borrow_mut().bank_logs.push(log);
            return;
        };
        let lines = log
            .entries
            .iter()
            .zip(names)
            .map(|(e, name)| EventArg::Table(log_line(e, name.unwrap_or_else(|| self.unknown_name()))))
            .collect();
        self.fire("GuildBankLog", vec![EventArg::Guild(log.guild), EventArg::List(lines)]);
    }
}

/// One line of the bank log.
fn log_line(e: &GuildEventLogEntry, name: String) -> Vec<(&'static str, EventArg)> {
    let [_, item, amount, _] = entry_args(e);
    let mut t = vec![("strName", EventArg::Str(name)), ("fOccuredAgoDays", EventArg::Float((-e.elapsed_days).into()))];
    let money = || EventArg::Money(Money::credits(amount as i64));
    let mut stack = |key| {
        t.push((key, EventArg::Item(item as u32)));
        t.push(("nTab", EventArg::Int(i64::from((e.event_type - 100_000) / 1000) + 1)));
        t.push(("nStack", EventArg::Int((amount as i32).into())));
    };
    match e.event_type {
        1000 => t.push(("uMoneyDeposit", money())),
        1001 => t.push(("uMoneyWithdraw", money())),
        2000 => t.push(("uRepairWithdraw", money())),
        n @ 100_000.. if n % 1000 == 0 => stack("uItemDeposit"),
        n @ 100_000.. if n % 1000 == 1 => stack("uItemWithdraw"),
        _ => {}
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_rights_take_six_bits_each() {
        let second = TabRights { withdraw_limit: 5, visible: true, deposit: false, authenticator: true };
        let word = second.put(0, 1);
        assert_eq!(word, 0b101_101 << 6);
        assert_eq!(TabRights::of(word, 1), second);
        assert_eq!(TabRights::of(word, 0), TabRights::default());
        // Only the tab's own bits change, and a limit out of range leaves the one there.
        let word = TabRights { withdraw_limit: u32::MAX, deposit: true, ..Default::default() }.put(word | 7, 1);
        assert_eq!(word, 0b010_101 << 6 | 7);
    }
}
