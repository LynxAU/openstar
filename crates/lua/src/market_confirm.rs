//! The confirm buttons ([`crate::confirm`]) of the mail, the marketplace, the support ticket and the Service Token casts:
//! nothing else sends a mail, a bid, a sale, an order, a ticket or such a cast.
//!
//! - `SendMail` (1): `strTo, strRealm, strSubject, strMessage, arAttachments, eDeliverySpeed, monCoD, monGift`. The click
//!   (`FUN_140517890`) sends 0x0168 (`spec/protocol/0x0168-MailSendRequest.md`; [`send_mail`]) and fires
//!   `EmailSent(true)` on the button.
//! - `MarketplaceAuctionSellSubmit` (11): `item, monBid, monBuyout` (`FUN_140519ec0`). The click (`FUN_140519a00`) sends
//!   0x06DC and fires `ItemAuctionSellOrderSubmitted`.
//! - `MarketplaceAuctionBuySubmit` (12): `auction, bBuyout, monBid` (`FUN_14051a130`). The click (`FUN_1406a0740`) sends
//!   0x055E with the auction's buyout price or the bid.
//! - `MarketplaceCommoditiesSubmit` (13): an order, as it is when `SetActionData` is called. The click (`FUN_1406a0570`)
//!   sends 0x06DA and fires `MarketplaceCommoditiesSubmitted`.
//! - `CREDDExchangeSubmit` (18): `bBuy, monPrice, bNow` (`FUN_140519840`; a price that is not in credits or not above 0 is an
//!   argument error). The click (`FUN_1405194b0`) sends 0x0265 to buy and 0x026B to sell and fires
//!   `CREDDExchangeOrderSubmitted`.
//! - `CastSpellService` (33): a `Spell4` id (`FUN_140520b90`). The click (`FUN_140520c10` -> `FUN_1403994f0`) sends 0x00C2 when
//!   the account holds the spell's price in Service Tokens and fires `ServiceTokenCastResult(nSpellId, eResult)`: 0, or
//!   331 (`ServiceTokens_InsufficentFunds`).
//! - `SubmitSupportTicket` (24): `nCategory, nSubCategory, strSubject, strBody`. The click (`FUN_14051d2e0`) sends 0x06D1
//!   with where the player stands and fires `SupportTicketSubmitted`; neither category may be -1.
//!
//! **PROVISIONAL**: a button whose item, auction or order is not there, or whose price is not above 0, sends nothing and
//! fires nothing. A C.R.E.D.D. order the player cannot pay is not refused by `SetActionData` ("not enough credits" there
//! compares the price the button had before, which the reader has just cleared). A sitting player who casts with Service
//! Tokens does not stand up first (0x037E, `FUN_1403a2550`).

use mlua::{Lua, MultiValue, Value};
use openstar_ui::{EventArg as UiArg, WindowId};
use openstar_wire::{
    CastServiceTokenSpell, ItemAuctionRecord, MailSend, PlaceItemAuctionBid, PostCREDDBuyOrder, PostCREDDSellOrder,
    PostCommodityOrder, PostItemAuction, SubmitSupportTicket,
};

use crate::commodity_order::{can_post, max_count, CommodityOrder};
use crate::item::ItemInstance;
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};
use crate::user_text::CHARACTER_NAME;

/// `GameLib.CodeEnumConfirmButtonType`.
const SEND_MAIL: i64 = 1;
const AUCTION_SELL: i64 = 11;
const AUCTION_BUY: i64 = 12;
const COMMODITY: i64 = 13;
const CREDD: i64 = 18;
const SUPPORT_TICKET: i64 = 24;
const CAST_SPELL: i64 = 33;

/// `GameLib.CodeEnumGenericError` `Mail_CannotFindPlayer`, `Mail_MailBoxOutOfRange` and `Mail_CannotSendAttachments`.
const CANNOT_FIND_PLAYER: i64 = 0x35;
const OUT_OF_RANGE: i64 = 0x41;
const CANNOT_SEND_ATTACHMENTS: i64 = 0x9e;
/// `Spell4CastResult` `ServiceTokens_InsufficentFunds`.
const NOT_ENOUGH_TOKENS: i64 = 331;
/// `AccountItemLib.CodeEnumAccountCurrency.ServiceToken`.
const SERVICE_TOKENS: i32 = 9;
/// `AccountItemLib.CodeEnumRewardProperty.Trading`.
const TRADING: u32 = 14;

/// What one of these buttons was given.
#[derive(Debug, Clone)]
pub(crate) enum MarketAction {
    SendMail(Box<Draft>),
    /// The item's guid, the least bid and the buyout price.
    Sell(Option<u64>, i64, i64),
    /// The auction and what to pay: its buyout price or a bid.
    Buy(Option<Box<ItemAuctionRecord>>, i64),
    Order(Option<Box<CommodityOrder>>),
    /// Whether to buy, the price and whether at once.
    Credd(bool, u64, bool),
    /// The spell.
    Cast(u32),
    /// The category, the subcategory, the subject and the body.
    Ticket(i64, i64, String, String),
}

/// A mail to send.
#[derive(Debug, Clone, Default)]
pub(crate) struct Draft {
    to: String,
    realm: String,
    subject: String,
    body: String,
    /// The attached items' places (`location << 8 | slot`).
    attachments: Vec<i64>,
    speed: i64,
    cod: i64,
    gift: i64,
}

/// An amount given as a `Game.Money` or a number.
fn amount(lua: &Lua, v: &Value) -> i64 {
    crate::money::money_of(v).map_or_else(|| crate::costume::to_integer(lua, v), |m| m.amount)
}

/// `SetActionData`'s arguments after the type; `None` for a type that is not one of these.
pub(crate) fn read(lua: &Lua, kind: i64, args: &MultiValue) -> mlua::Result<Option<MarketAction>> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Nil);
    let text = |i: usize| Ok::<_, mlua::Error>(lua.coerce_string(arg(i))?.map(|s| s.to_string_lossy()).unwrap_or_default());
    Ok(Some(match kind {
        SEND_MAIL => {
            let mut attachments = Vec::new();
            if let Value::Table(t) = arg(4) {
                for pair in t.pairs::<Value, Value>() {
                    attachments.push(crate::costume::to_integer(lua, &pair?.1));
                }
            }
            MarketAction::SendMail(Box::new(Draft {
                to: text(0)?,
                realm: text(1)?,
                subject: text(2)?,
                body: text(3)?,
                attachments,
                speed: crate::costume::to_integer(lua, &arg(5)),
                cod: amount(lua, &arg(6)),
                gift: amount(lua, &arg(7)),
            }))
        }
        AUCTION_SELL => {
            let item = crate::item::instance_of(lua, &arg(0)).map(|i| i.guid);
            MarketAction::Sell(item, amount(lua, &arg(1)), amount(lua, &arg(2)))
        }
        AUCTION_BUY => {
            let auction = crate::item_auction::auction_of(&arg(0));
            let buyout = !matches!(arg(1), Value::Nil | Value::Boolean(false));
            let price = match &auction {
                Some(a) if buyout => a.buyout_price as i64,
                _ => amount(lua, &arg(2)),
            };
            MarketAction::Buy(auction.map(Box::new), price)
        }
        COMMODITY => MarketAction::Order(crate::commodity_order::order_of(&arg(0)).map(Box::new)),
        CREDD => {
            let yes = |i: usize| !matches!(arg(i), Value::Nil | Value::Boolean(false));
            let price = match crate::money::money_of(&arg(1)) {
                None => 0,
                Some(m) if m.money_type != crate::money::currency_type::CREDITS => {
                    return Err(mlua::Error::runtime("bad argument #3 to 'SetActionData' (must be in credits)"));
                }
                Some(m) if m.amount < 1 => {
                    return Err(mlua::Error::runtime("bad argument #3 to 'SetActionData' (must be greater than zero)"));
                }
                Some(m) => m.amount as u64,
            };
            MarketAction::Credd(yes(0), price, price != 0 && yes(2))
        }
        CAST_SPELL => MarketAction::Cast(crate::costume::to_integer(lua, &arg(0)) as u32),
        SUPPORT_TICKET => {
            let id = |i: usize| crate::costume::to_integer(lua, &arg(i));
            MarketAction::Ticket(id(0), id(1), text(2)?, text(3)?)
        }
        _ => return Ok(None),
    }))
}

/// A click: sends the request, then fires the button's window event.
pub(crate) fn clicked(lua: &Lua, id: WindowId, action: MarketAction) -> mlua::Result<()> {
    let Some(u) = units(lua) else { return Ok(()) };
    let fire = |name: &'static str, args: Vec<UiArg>| -> mlua::Result<()> {
        crate::window::ui(lua)?.tree.borrow_mut().push_event(name, id, args);
        Ok(())
    };
    match action {
        MarketAction::SendMail(draft) => {
            if send_mail(lua, &u, &draft) {
                fire("EmailSent", vec![UiArg::Bool(true)])?;
            }
        }
        MarketAction::Sell(Some(item_guid), bid, buyout) if bid > 0 && u.item(item_guid).is_some() => {
            let request = PostItemAuction { item_guid, min_bid: bid as u64, buyout_price: buyout.max(0) as u64 };
            u.push_request(ClientRequest::PostItemAuction(request));
            fire("ItemAuctionSellOrderSubmitted", Vec::new())?;
        }
        MarketAction::Buy(Some(a), price) if price > 0 => {
            u.push_request(ClientRequest::PlaceItemAuctionBid(PlaceItemAuctionBid {
                item_id: a.item_id,
                auction_id: a.auction_id,
                bid_amount: price as u64,
            }));
        }
        MarketAction::Order(Some(order)) if can_post(&order, max_count(Some(&u))) => {
            u.push_request(ClientRequest::PostCommodityOrder(PostCommodityOrder { order: *order }));
            fire("MarketplaceCommoditiesSubmitted", Vec::new())?;
        }
        MarketAction::Credd(buy, price, immediate) => {
            u.push_request(match buy {
                true => ClientRequest::PostCreddBuyOrder(PostCREDDBuyOrder { price, immediate }),
                false => {
                    ClientRequest::PostCreddSellOrder(PostCREDDSellOrder { unknown_0: 0, unknown_8: 0, price, immediate })
                }
            });
            fire("CREDDExchangeOrderSubmitted", Vec::new())?;
        }
        MarketAction::Cast(spell) => {
            let price = u.spells.service_token_cost(spell);
            let result = if price == 0 || u.wallet().account_currency(SERVICE_TOKENS) < u64::from(price) {
                NOT_ENOUGH_TOKENS
            } else {
                let client_cast_id = u.new_own_cast(spell, u.player().unwrap_or(0));
                u.push_request(ClientRequest::CastServiceTokenSpell(CastServiceTokenSpell { spell_id: spell, client_cast_id }));
                0
            };
            fire("ServiceTokenCastResult", vec![UiArg::Int(spell.into()), UiArg::Int(result)])?;
        }
        MarketAction::Ticket(category, sub, subject, body) if category != -1 && sub != -1 => {
            let [pos_x, pos_y, pos_z] = u.player_position.get();
            u.push_request(ClientRequest::SubmitSupportTicket(Box::new(SubmitSupportTicket {
                category_id: category as u16,
                subcategory_id: sub as u16,
                pos_x,
                pos_y,
                pos_z,
                subject: subject.as_str().into(),
                body: body.as_str().into(),
                language_id: 1,
            })));
            fire("SupportTicketSubmitted", Vec::new())?;
        }
        _ => {}
    }
    Ok(())
}

/// Whether an item goes only to the account's own characters: `None` when it cannot be mailed at all. (`item vtable +
/// 0x68`, which is not read; these are `Item:IsAlwaysTradeable` and `IsAccountTradeable`.)
fn account_bound(lua: &Lua, item: &ItemInstance) -> Option<bool> {
    if item.flags & 0x81 == 0 {
        return Some(false);
    }
    crate::item_tooltip::account_tradeable(lua, item).then_some(true)
}

/// `FUN_14062a4c0`, a mail with no items, and `FUN_14062a5f0`, one with up to ten; returns whether 0x0168 was sent.
///
/// Both pass the mail system's rate limit. Without items the name must be a valid one (`MailResult(53)`), and neither
/// the mailbox nor a cash on delivery is sent, though money is. With items the account must be allowed to trade
/// (`MailResult(158)`), a mailbox in range (`MailResult(65)`), and each item one that may go to the recipient
/// (`MailResult(158)`), who may be another character of the account.
///
/// **PROVISIONAL**: the button's own look for a mailbox before `FUN_14062a5f0` answers as that does; an attachment that is
/// not there is left out.
fn send_mail(lua: &Lua, u: &Units, draft: &Draft) -> bool {
    let refuse = |code: i64| {
        u.fire("MailResult", vec![EventArg::Int(code)]);
        false
    };
    if !u.mail_allowed() {
        return false;
    }
    let mut mail = MailSend {
        recipient_name: draft.to.as_str().into(),
        recipient_realm: draft.realm.as_str().into(),
        subject: draft.subject.as_str().into(),
        body: draft.body.as_str().into(),
        gift_amount: draft.gift.max(0) as u64,
        delivery_speed: (draft.speed & 3) as u8,
        ..MailSend::default()
    };
    if draft.attachments.is_empty() {
        if !crate::user_text::is_valid_text(lua, &draft.to, CHARACTER_NAME) {
            return refuse(CANNOT_FIND_PLAYER);
        }
    } else {
        if u.reward_property_int(TRADING, 0) == 0 {
            return refuse(CANNOT_SEND_ATTACHMENTS);
        }
        let Some((mailbox, _)) = u.nearest_mailbox() else { return refuse(OUT_OF_RANGE) };
        let to_own = crate::gamelib::game_info(lua).is_some_and(|i| {
            i.character_names.borrow().iter().any(|name| name.to_lowercase() == draft.to.to_lowercase())
        });
        let items = draft.attachments.iter().filter_map(|&place| {
            u.item_at((place >> 8 & 0xff) as u16, (place & 0xff) as u32)
        });
        for (slot, item) in mail.attachment_item_ids.iter_mut().zip(items) {
            match account_bound(lua, &item) {
                Some(bound) if to_own || !bound => *slot = item.guid,
                _ => return refuse(CANNOT_SEND_ATTACHMENTS),
            }
            *slot = item.guid;
        }
        mail.mailbox_unit_id = mailbox;
        mail.cod_amount = draft.cod.max(0) as u64;
    }
    u.push_request(ClientRequest::MailSend(Box::new(mail)));
    true
}
