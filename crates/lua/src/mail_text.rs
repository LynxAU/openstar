//! The bodies of the mails the auction house, the commodity exchange and the store send (`FUN_1406b1300`): a text of the
//! client's with arguments out of the mail's own body, which holds numbers with `:` between them (`0x1409f69e4`).
//!
//! What the numbers are goes by the mail's `template_type`; with fewer than a type has, the text gets no arguments:
//!
//! | type | numbers | arguments |
//! |---|---|---|
//! | 1, 2, 3, 28, 29 | -, item, count, price, reserve price | `item`, `price`, `reservePrice`, `total` = count x price |
//! | 4 | -, item, bid, rake | `item`, `bid`, `rake`, `total` = bid - rake |
//! | 5 | -, item, bid | `item`, `bid` |
//! | 6 | -, item, old bid, new bid | `item`, `oldBid`, `newBid` |
//! | 7, 8 | -, item, least bid, buyout | `item`, `minBid`, `buyout` |
//! | 27 | -, item, count, price, rake | `item`, `price`, `rake`, `total` = count x price - rake |
//! | 61, 69 | item | `item` |
//! | 70, 71 | item, ... | `items`: their names, joined by the text 0xb399a |
//! | 95, 96 | character, realm, account item, ... | `gifter`, and `purchase`: the names, joined by the text 0xb8d6e |
//!
//! **PROVISIONAL**: how the client writes a sum of money into a text (`FUN_1404dd8f0`) is taken to be the money's string
//! without the coins there are none of.

use mlua::Lua;
use openstar_wire::ChatCharacterIdentity;

use crate::item::ItemData;
use crate::money::{currency_data, Money};
use crate::unit::Units;
use crate::weasel::Arg;

/// The text of `$1n, $2n`, and of `$(existing), $(new)`.
const JOIN_ITEMS: u32 = 0xb399a;
const JOIN_PURCHASES: u32 = 0xb8d6e;
/// "Unknown".
const UNKNOWN_TEXT: u32 = 0x6c;
/// `GameFormula.tbl` 1214: `dataint0` is the item named in place of one that has no name (`FUN_1404dc4f0`).
const NAMELESS_ITEM_FORMULA: u32 = 0x4be;

/// `text` cut at each of `separators` (`FUN_14018f570`): what is in `"` stays whole, and `\` keeps the character after it.
/// **PROVISIONAL** (the function is not read): empty pieces are left out.
pub(crate) fn split(text: &str, separators: &[char]) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        let piece = out.last_mut().expect("never empty");
        match c {
            '"' => quoted = !quoted,
            '\\' => piece.extend(chars.next()),
            c if !quoted && separators.contains(&c) => out.push(String::new()),
            c => piece.push(c),
        }
    }
    out.retain(|piece| !piece.is_empty());
    out
}

struct Texts<'a> {
    lua: &'a Lua,
    units: &'a Units,
    items: std::rc::Rc<ItemData>,
}

fn named(key: &str, arg: Arg) -> Arg {
    Arg { keys: vec![key.to_string()], ..arg }
}

impl Texts<'_> {
    /// `FUN_1404dc4f0`: `count` of an item.
    fn item(&self, id: i64, count: i64) -> Arg {
        let name = |id: u32| self.items.items.get(&id).map(|i| self.items.text(i.name_text)).filter(|n| !n.is_empty());
        let other = || self.units.formulas().int(NAMELESS_ITEM_FORMULA, 0, 0);
        let name = u32::try_from(id).ok().and_then(name).or_else(|| name(other())).map(str::to_owned);
        Arg { name, count: count as i32, float: count as f32, ..Arg::default() }
    }

    /// `FUN_1404dd880`.
    fn credits(&self, amount: i64) -> Arg {
        self.money(Money::credits(amount))
    }

    fn money(&self, money: Money) -> Arg {
        Arg::text(money.money_string(&currency_data(self.lua), true))
    }

    /// `FUN_1404dc5e0`: what an account item gives, by the item's, the currency's, the entitlement's or the unlock's name.
    fn account_item(&self, id: i64) -> Arg {
        let tables = &self.units.account_item_tables;
        let Some(row) = u32::try_from(id).ok().and_then(|id| tables.items.get(&id)) else { return self.item(0, 1) };
        if self.items.items.get(&row.item_id).is_some_and(|i| !self.items.text(i.name_text).is_empty()) {
            return self.item(row.item_id.into(), 1);
        }
        if row.account_currency != 0 {
            return self.money(Money::account(row.account_currency as i32, row.account_currency_amount as i64));
        }
        if let Some(e) = tables.entitlements.get(&row.entitlement_id).filter(|e| row.entitlement_id != 0 && !e.name.is_empty()) {
            let count = row.entitlement_count;
            return Arg { count: count as i32, float: count as f32, ..Arg::text(e.name.as_str()) };
        }
        match self.units.store_tables.displays.get(&row.store_display) {
            Some(display) if row.unlock_set != 0 => Arg::text(display.name.as_str()),
            _ => self.item(0, 1),
        }
    }

    /// The text `id` with these arguments, as an argument that is not formatted again (`FUN_1404ddb40`).
    fn joined(&self, id: u32, args: &[Arg]) -> Arg {
        Arg { literal: true, ..Arg::text(self.units.format_args(&self.units.dialog_text(id), args)) }
    }

    fn args(&self, mail_id: u64, template: u16, n: &[i64]) -> Vec<Arg> {
        let item = |key: &str, count: i64| named(key, self.item(n[1], count));
        let credits = |key: &str, amount: i64| named(key, self.credits(amount));
        match (template, n.len()) {
            (1 | 2 | 3 | 28 | 29, 5..) => vec![
                item("item", n[2]),
                credits("price", n[3]),
                credits("reservePrice", n[4]),
                credits("total", n[2].wrapping_mul(n[3])),
            ],
            (4, 4..) => vec![
                item("item", 1),
                credits("bid", n[2]),
                credits("rake", n[3]),
                credits("total", n[2].wrapping_sub(n[3])),
            ],
            (5, 3..) => vec![item("item", 1), credits("bid", n[2])],
            (6, 4..) => vec![item("item", 1), credits("oldBid", n[2]), credits("newBid", n[3])],
            (7 | 8, 4..) => vec![item("item", 1), credits("minBid", n[2]), credits("buyout", n[3])],
            (27, 5..) => vec![
                item("item", n[2]),
                credits("price", n[3]),
                credits("rake", n[4]),
                credits("total", n[2].wrapping_mul(n[3]).wrapping_sub(n[4])),
            ],
            (61 | 69, 1..) => vec![named("item", self.item(n[0], 1))],
            (70 | 71, 1..) => {
                let more = n[1..].iter().filter(|&&id| id != 0);
                let all = more.fold(self.item(n[0], 1), |list, &id| self.joined(JOIN_ITEMS, &[list, self.item(id, 1)]));
                vec![named("items", all)]
            }
            (95 | 96, 3..) => {
                let who = ChatCharacterIdentity { realm_id: n[1] as u16, character_id: n[0] as u64 };
                let gifter = self.units.sender_name(mail_id, &who).unwrap_or_else(|| self.units.dialog_text(UNKNOWN_TEXT));
                let all = n[3..].iter().fold(self.account_item(n[2]), |list, &id| {
                    let new = named("new", self.account_item(id));
                    self.joined(JOIN_PURCHASES, &[named("existing", list), new])
                });
                vec![named("gifter", Arg::text(gifter)), named("purchase", all)]
            }
            _ => Vec::new(),
        }
    }
}

/// The body of a mail that names the text `text` and has `body` of its own, for `strBody`.
pub(crate) fn template_body(lua: &Lua, units: &Units, mail_id: u64, template: u16, text: u32, body: &str) -> String {
    // FUN_14018e820 / FUN_14018e8f0: a piece that is no number is 0.
    let numbers: Vec<i64> = split(body, &[':']).iter().map(|n| n.trim().parse().unwrap_or(0)).collect();
    let texts = Texts { lua, units, items: crate::item::data(lua) };
    units.format_args(&units.dialog_text(text), &texts.args(mail_id, template, &numbers))
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn a_body_is_cut_at_its_separators() {
        assert_eq!(split("1:22:333", &[':']), ["1", "22", "333"]);
        assert_eq!(split("red  \"big hat\" a\\ b", &[' ', '\t']), ["red", "big hat", "a b"]);
        assert!(split("", &[':']).is_empty());
    }
}
