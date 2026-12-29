//! `Apollo.IconButton` (method table `0x140c5e540`): what its icon stands for, one thing at a time. `openstar_ui::icon_button`
//! draws it.
//!
//! - `SetItemInfo(item, nCount)` (`FUN_1406cfc90`), `SetMoneyInfo(eType, nAmount[, eAltType])` (`FUN_1406cff10`) and
//!   `SetSpellInfo(spell)` (`FUN_1406d0020`) keep it and show the button, or hide it for a count or amount of 0. An
//!   argument that is no item or spell changes nothing.
//! - `ClearInfo([bHide])` (`FUN_1406cfbe0`) forgets it and hides the button; 0 leaves the button as it is.
//! - `SetIcon(strSprite)` (`FUN_1406cfdc0`) shows another sprite, `SetStockCnt(nCount)` (`FUN_1406d02a0`) the count left.
//!
//! The icon (`FUN_1406ce710`): the item's, none and the button hidden for an item the tables do not have; for a currency
//! `sprLargeCashPlatinum` (credits), the `CurrencyType.tbl` row's `iconName` or, without a row, a bag; for war coins theirs;
//! the spell's. The mouse over it asks for `GenerateTooltip` with the item's data and count, the money or the spell
//! (`FUN_1406cde90`).
//!
//! Not built, as no stock script calls them: `SetReputationInfo`, `SetXpInfo`, `SetTradeSkillInfo`, `SetTradeSkillXpInfo`
//! and the flags `ShowBuyPrice`, `ShowSellPrice` and `ShowBuybackPrice`. An item's icon is its `buttonIcon`; the client
//! takes its `buttonTemplate` first (row `+0xb8`), which four rows of the shipped `Item2.tbl` have and only item 12568's is
//! another sprite.

use mlua::{Lua, UserDataMethods, Value, Variadic};
use openstar_ui::WindowId;

use crate::item::LuaItem;
use crate::money::{currency_type, Money};
use crate::window::{int_arg, number_arg, read, ui, write, Wnd};

/// What an IconButton stands for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Content {
    /// An `Item2` row and how many (`+0x8a0`, `+0x8c0`).
    Item(u32, u32),
    /// `+0x8a8` / `+0x8ac` / `+0x8c0`.
    Money(Money),
    /// A `Spell4` id (`+0x8b0`).
    Spell(u32),
}

/// The type `SetMoneyInfo` takes no currency from without an alternate one, and its war coins.
const NO_CURRENCY: i32 = currency_type::GROUP_CURRENCY;
const WAR_COINS: i32 = 1;

fn is_icon_button(lua: &Lua, id: WindowId) -> mlua::Result<bool> {
    let class = read(lua, id, |w| w.icon_button.is_none().then(|| w.class.clone()))?;
    if let Some(Some(class)) = &class {
        ui(lua)?.warn_once(&format!("{class}:IconButton"));
    }
    Ok(matches!(class, Some(None)))
}

/// The icon of `content` (`FUN_1406ce710`).
fn icon(lua: &Lua, content: &Content) -> Option<String> {
    match content {
        Content::Item(id, _) => crate::item::data(lua).items.get(id).map(|i| i.icon.clone()),
        Content::Money(m) if m.money_type == currency_type::CREDITS => Some("sprLargeCashPlatinum".into()),
        Content::Money(m) if m.money_type == NO_CURRENCY => {
            Some(if m.alt_type == WAR_COINS { "Icon_Windows_UI_CRB_Coin_War" } else { "" }.into())
        }
        Content::Money(m) => {
            let rows = crate::window::currency_data(lua);
            let row = u32::try_from(m.money_type).ok().and_then(|t| rows.currencies.get(&t));
            Some(row.map_or_else(|| "Icon_ItemMisc_bag_0004".into(), |r| r.icon.clone()))
        }
        Content::Spell(id) => crate::unit::units(lua).map(|u| u.spells.icon(*id).to_string()),
    }
}

/// Has the button stand for `content`, and shows it if it does.
fn set(lua: &Lua, id: WindowId, content: Option<Content>) -> mlua::Result<()> {
    let icon = content.as_ref().and_then(|c| icon(lua, c));
    let content = content.filter(|_| icon.is_some());
    write(lua, id, |w| {
        w.shown = content.is_some();
        put(w, icon.unwrap_or_default(), &content);
    })?;
    keep(lua, id, content)
}

fn put(w: &mut openstar_ui::Window, icon: String, content: &Option<Content>) {
    if let Some(b) = &mut w.icon_button {
        let items = if let Some(Content::Item(_, n)) = content { (*n).into() } else { 0 };
        (b.icon, b.items, b.stock) = (icon, items, 0);
    }
}

fn keep(lua: &Lua, id: WindowId, content: Option<Content>) -> mlua::Result<()> {
    let ui = ui(lua)?;
    let mut all = ui.icon_buttons.borrow_mut();
    match content {
        Some(c) => all.insert(id, c),
        None => all.remove(&id),
    };
    Ok(())
}

/// The arguments of `GenerateTooltip` for the button `id`: the type of the tooltip and what it is of. **PROVISIONAL**: the
/// client asks again as long as the mouse is on it, also when it has a tooltip.
pub(crate) fn tooltip_args(lua: &Lua, id: WindowId) -> mlua::Result<Option<Vec<Value>>> {
    let content = ui(lua)?.icon_buttons.borrow().get(&id).copied();
    Ok(match content {
        None => None,
        Some(Content::Item(item, n)) => {
            let item = lua.create_userdata(LuaItem::Data(item))?;
            Some(vec![Value::Integer(crate::window::generate::ITEM_DATA), Value::UserData(item), Value::Integer(n.into())])
        }
        Some(Content::Money(m)) => {
            Some(vec![Value::Integer(crate::window::generate::MONEY), Value::UserData(lua.create_userdata(m)?)])
        }
        Some(Content::Spell(spell)) => {
            let spell = lua.create_userdata(crate::buff::LuaSpell(spell))?;
            Some(vec![Value::Integer(crate::window::generate::SPELL), Value::UserData(spell)])
        }
    })
}

pub(crate) fn add_methods<M: UserDataMethods<Wnd>>(m: &mut M) {
    m.add_method("SetItemInfo", |lua, this, (item, count): (Value, Value)| {
        if !is_icon_button(lua, this.0)? {
            return Ok(());
        }
        let Some(id) = crate::item::data_id(lua, &item) else { return Ok(()) };
        let count = int_arg(Some(&count)) as u32;
        set(lua, this.0, (count != 0).then_some(Content::Item(id, count)))
    });
    m.add_method("SetMoneyInfo", |lua, this, args: Variadic<Value>| {
        if !is_icon_button(lua, this.0)? {
            return Ok(());
        }
        let [kind, amount, alt] = [0, 1, 2].map(|i| int_arg(args.get(i)));
        let known = kind < NO_CURRENCY || (kind == NO_CURRENCY && alt != 0);
        let money = Money { amount: amount.into(), alt_type: alt, ..Money::new(kind) };
        set(lua, this.0, (known && amount != 0).then_some(Content::Money(money)))
    });
    m.add_method("SetSpellInfo", |lua, this, spell: Value| {
        if !is_icon_button(lua, this.0)? {
            return Ok(());
        }
        let Value::UserData(spell) = &spell else { return Ok(()) };
        let Ok(id) = spell.borrow::<crate::buff::LuaSpell>().map(|s| s.0) else { return Ok(()) };
        set(lua, this.0, Some(Content::Spell(id)))
    });
    m.add_method("ClearInfo", |lua, this, hide: Value| {
        if !is_icon_button(lua, this.0)? {
            return Ok(());
        }
        let hide = matches!(hide, Value::Nil) || int_arg(Some(&hide)) != 0;
        write(lua, this.0, |w| {
            w.shown &= !hide;
            put(w, String::new(), &None);
        })?;
        keep(lua, this.0, None)
    });
    m.add_method("SetIcon", |lua, this, icon: Option<String>| {
        if is_icon_button(lua, this.0)? {
            write(lua, this.0, |w| {
                if let Some(b) = &mut w.icon_button {
                    b.icon = icon.unwrap_or_default();
                }
            })?;
        }
        Ok(())
    });
    m.add_method("SetStockCnt", |lua, this, count: Value| {
        if is_icon_button(lua, this.0)? {
            let count = number_arg(&count).map_or(0, |n| n as i32);
            write(lua, this.0, |w| {
                if let Some(b) = &mut w.icon_button {
                    b.stock = count;
                }
            })?;
        }
        Ok(())
    });
}
