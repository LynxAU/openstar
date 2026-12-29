//! The confirm buttons ([`crate::confirm`]) of the mail, the marketplace, the support ticket and the Service Token casts:
//! nothing else sends a mail, a bid, a sale, an order, a ticket or such a cast.
//!
//! - `SendMail` (1): `strTo, strRealm, strSubject, strMessage, arAttachments, eDeliverySpeed, monCoD, monGift`. The click
//!   (`FUN_140517890`) sends 0x0168 (`spec/protocol/0x0168-MailSendRequest.md`; [`send_mail`]) and fires
//!   `EmailSent(bSuccess)` on the button, also when nothing was sent.
//! - `MarketplaceAuctionSellSubmit` (11): `item, monBid, monBuyout` (`FUN_140519ec0`; argument errors for an item that is
//!   not the player's or not auctionable, a bid that is not in credits or not above 0, and a buyout below it but not 0).
//!   The click (`FUN_140519a00`) sends 0x06DC while the item is there and fires `ItemAuctionSellOrderSubmitted`.
//! - `MarketplaceAuctionBuySubmit` (12): `auction, bBuyout, monBid`, the bid a number too (`FUN_14051a590`; argument
//!   errors for the player's own auction and a bid that is not in credits). The click (`FUN_14051a0e0` ->
//!   `FUN_1406a0740`) sends 0x055E with the auction's buyout price or the bid and fires
//!   `ItemAuctionBuyOrderSubmitted(bSuccess)`, which no stock form waits for.
//! - `MarketplaceCommoditiesSubmit` (13): an order, as it is when `SetActionData` is called (`FUN_14051b0f0`; argument
//!   errors for one that is posted or cannot be). The click (`FUN_14051a740` -> `FUN_1406a0570`) sends 0x06DA and fires
//!   `MarketplaceCommoditiesSubmitted(bSuccess)`; the order is gone after it.
//! - `CREDDExchangeSubmit` (18): `bBuy, monPrice, bNow` (`FUN_140519840`; a price that is not in credits or not above 0 is an
//!   argument error). The click (`FUN_1405194b0`) sends 0x0265 to buy and 0x026B to sell and fires
//!   `CREDDExchangeOrderSubmitted`.
//! - `CastSpellService` (33): a `Spell4` id (`FUN_140520b90`). The click (`FUN_140520c10` -> `FUN_1403994f0`) sends 0x00C2 when
//!   the account holds the spell's price in Service Tokens and fires `ServiceTokenCastResult(nSpellId, eResult)`: 0, or
//!   331 (`ServiceTokens_InsufficentFunds`).
//! - `SubmitSupportTicket` (24): `nCategory, nSubCategory, strSubject, strBody` (`FUN_14051d860`; argument errors for ids
//!   that are no `TicketCategory.tbl` row and no `TicketSubCategory.tbl` row of it). The subject keeps 100 characters, the
//!   body 500. The click (`FUN_14051d2e0`) sends 0x06D1 with where the player stands and fires `SupportTicketSubmitted`.
//!
//! **PROVISIONAL**: two more tests of an item for sale (its `vtable+0x60` and `FUN_140569f10`) were not read, and what a
//! button does with a value that is no item, auction, order or money at all is taken to be the argument error Lua's own
//! library gives. A C.R.E.D.D. order the player cannot pay is not refused by `SetActionData` ("not enough credits" there
//! compares the price the button had before, which the reader has just cleared). A sitting player who casts with Service
//! Tokens does not stand up first (0x037E, `FUN_1403a2550`).

use mlua::{Lua, MultiValue, Value};
use openstar_ui::{EventArg as UiArg, WindowId};
use openstar_wire::{
    CastServiceTokenSpell, ItemAuctionRecord, MailSend, PlaceItemAuctionBid, PostCREDDBuyOrder, PostCREDDSellOrder,
    PostCommodityOrder, PostItemAuction, SubmitSupportTicket,
};

use crate::commodity_order::{can_post, max_count, CommodityOrder};
use crate::confirm::{bad_arg, text_arg, truthy};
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

/// How many items a mail takes.
const MAX_ATTACHMENTS: usize = 10;

/// What one of these buttons was given.
#[derive(Debug, Clone)]
pub(crate) enum MarketAction {
    SendMail(Box<Draft>),
    /// The item's guid, the least bid and the buyout price.
    Sell(u64, i64, i64),
    /// The auction and what to pay: its buyout price or a bid.
    Buy(Box<ItemAuctionRecord>, i64),
    Order(Box<CommodityOrder>),
    /// Whether to buy, the price and whether at once.
    Credd(bool, u64, bool),
    /// The spell.
    Cast(u32),
    /// The category, the subcategory, the subject and the body.
    Ticket(u32, u32, String, String),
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

/// The amount of a `Game.Money` argument in credits, `what` naming the error for another currency.
fn credits(args: &MultiValue, i: usize, what: &str) -> mlua::Result<i64> {
    match args.get(i).and_then(crate::money::money_of) {
        None => Err(bad_arg(i, "Game.Money expected")),
        Some(m) if m.money_type != crate::money::currency_type::CREDITS => Err(bad_arg(i, what)),
        Some(m) => Ok(m.amount),
    }
}

/// The first `max` characters of `text`, as the client counts them.
fn shortened(text: &str, max: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().take(max).collect();
    String::from_utf16_lossy(&units)
}

/// `SetActionData`'s arguments after the type; `None` for a type that is not one of these.
pub(crate) fn read(lua: &Lua, kind: i64, args: &MultiValue) -> mlua::Result<Option<MarketAction>> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Nil);
    let text = |i: usize| text_arg(lua, &arg(i));
    // Money only as a `Game.Money`.
    let money = |i: usize| crate::money::money_of(&arg(i)).map_or(0, |m| m.amount);
    Ok(Some(match kind {
        SEND_MAIL => {
            let mut attachments = Vec::new();
            if let Value::Table(t) = arg(4) {
                for pair in t.pairs::<Value, Value>() {
                    let place = crate::costume::to_integer(lua, &pair?.1) & 0xffff;
                    let there = units(lua).is_some_and(|u| u.item_at((place >> 8) as u16, (place & 0xff) as u32).is_some());
                    if there && attachments.len() < MAX_ATTACHMENTS {
                        attachments.push(place);
                    }
                }
            }
            MarketAction::SendMail(Box::new(Draft {
                to: text(0)?,
                realm: text(1)?,
                subject: text(2)?,
                body: text(3)?,
                attachments,
                speed: crate::costume::to_integer(lua, &arg(5)),
                cod: money(6),
                gift: money(7),
            }))
        }
        AUCTION_SELL => {
            const CURRENCY: &str = "must be in credits";
            let item = crate::item::instance_of(lua, &arg(0)).ok_or_else(|| bad_arg(0, "item is not valid"))?;
            if !crate::item::data(lua).items.get(&item.item_id).is_some_and(crate::marketplace::auctionable) {
                return Err(bad_arg(0, "item is not auctionable"));
            }
            let bid = credits(args, 1, CURRENCY)?;
            if bid < 1 {
                return Err(bad_arg(1, "must be greater than zero"));
            }
            let buyout = credits(args, 2, CURRENCY)?;
            if buyout != 0 && buyout < bid {
                return Err(bad_arg(2, "must be greater than bid"));
            }
            MarketAction::Sell(item.guid, bid, buyout)
        }
        AUCTION_BUY => {
            let auction = crate::item_auction::auction_of(&arg(0)).ok_or_else(|| bad_arg(0, "Game.ItemAuction expected"))?;
            if is_own(lua, &auction) {
                return Err(bad_arg(0, "cannot bid on your own order"));
            }
            let price = match lua.coerce_number(arg(2)) {
                _ if truthy(&arg(1)) => auction.buyout_price as i64,
                Ok(Some(n)) => n as i64,
                _ => credits(args, 2, "bid must be in credits")?,
            };
            MarketAction::Buy(Box::new(auction), price)
        }
        COMMODITY => {
            let order = crate::commodity_order::order_of(&arg(0)).ok_or_else(|| bad_arg(0, "Game.CommodityOrder expected"))?;
            if order.order_id != 0 {
                return Err(bad_arg(0, "Error posting: commodity order is already posted"));
            }
            if !can_post(&order, max_count(units(lua).as_deref())) {
                return Err(bad_arg(0, "Error posting: invalid commodity order"));
            }
            MarketAction::Order(Box::new(order))
        }
        CREDD => {
            let yes = |i: usize| truthy(&arg(i));
            let price = match crate::money::money_of(&arg(1)) {
                None => 0,
                Some(m) if m.money_type != crate::money::currency_type::CREDITS => {
                    return Err(bad_arg(1, "must be in credits"));
                }
                Some(m) if m.amount < 1 => {
                    return Err(bad_arg(1, "must be greater than zero"));
                }
                Some(m) => m.amount as u64,
            };
            MarketAction::Credd(yes(0), price, price != 0 && yes(2))
        }
        CAST_SPELL => MarketAction::Cast(crate::costume::to_integer(lua, &arg(0)) as u32),
        SUPPORT_TICKET => {
            let id = |i: usize| crate::costume::to_integer(lua, &arg(i));
            let row = |v: i64| u32::try_from(v).ok();
            let (category, sub) = (row(id(0)), row(id(1)));
            let u = units(lua);
            let tables = u.as_ref().map(|u| &u.ticket_tables);
            let Some(category) = category.filter(|&c| tables.is_some_and(|t| t.categories.iter().any(|r| r.0 == c))) else {
                return Err(bad_arg(0, "must be a valid type"));
            };
            let of = tables.zip(sub).and_then(|(t, sub)| t.subcategories.iter().find(|r| r.0 == sub));
            let sub = match of {
                None => return Err(bad_arg(1, "must be a valid subtype")),
                Some(r) if r.1 != category => return Err(bad_arg(1, "subtype is not valid for type")),
                Some(r) => r.0,
            };
            if u.as_ref().is_none_or(|u| u.player().is_none()) {
                return Err(mlua::Error::runtime("no player unit exists"));
            }
            MarketAction::Ticket(category, sub, shortened(&text(2)?, 100), shortened(&text(3)?, 500))
        }
        _ => return Ok(None),
    }))
}

/// Whether the player is the auction's seller.
fn is_own(lua: &Lua, auction: &ItemAuctionRecord) -> bool {
    units(lua).and_then(|u| u.player_character()).is_some_and(|(_, id)| id == auction.owner_character_id)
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
            // FUN_1406b4cf0: with items, a mailbox first, whose lack only the button is told of.
            let ready = draft.attachments.is_empty() || u.nearest_mailbox().is_some();
            let sent = ready && send_mail(lua, &u, &draft);
            fire("EmailSent", vec![UiArg::Bool(sent)])?;
        }
        MarketAction::Sell(item_guid, bid, buyout) if u.item(item_guid).is_some() => {
            let request = PostItemAuction { item_guid, min_bid: bid as u64, buyout_price: buyout.max(0) as u64 };
            u.push_request(ClientRequest::PostItemAuction(request));
            fire("ItemAuctionSellOrderSubmitted", Vec::new())?;
        }
        MarketAction::Sell(..) => {}
        MarketAction::Buy(a, price) => {
            let foreign = !is_own(lua, &a);
            if foreign {
                u.push_request(ClientRequest::PlaceItemAuctionBid(PlaceItemAuctionBid {
                    item_id: a.item_id,
                    auction_id: a.auction_id,
                    bid_amount: price as u64,
                }));
            }
            fire("ItemAuctionBuyOrderSubmitted", vec![UiArg::Bool(foreign)])?;
        }
        MarketAction::Order(order) => {
            let valid = can_post(&order, max_count(Some(&u)));
            if valid {
                u.push_request(ClientRequest::PostCommodityOrder(PostCommodityOrder { order: *order }));
            }
            crate::window::ui(lua)?.action_data.borrow_mut().remove(&id);
            fire("MarketplaceCommoditiesSubmitted", vec![UiArg::Bool(valid)])?;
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
        MarketAction::Ticket(category, sub, subject, body) => {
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
    }
    Ok(())
}

/// `FUN_14062a4c0`, a mail with no items, and `FUN_14062a5f0`, one with up to ten; returns whether 0x0168 was sent.
///
/// Both pass the mail system's rate limit. Without items the name must be a valid one (`MailResult(53)`), and neither
/// the mailbox nor a cash on delivery is sent, though money is. With items the account must be allowed to trade
/// (`MailResult(158)`), a mailbox in range (`MailResult(65)`), and each item one that may go to the recipient
/// (`MailResult(158)`), who may be another character of the account; one that is not there is left out.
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
        let own = crate::gamelib::game_info(lua).is_some_and(|i| {
            i.character_names.borrow().iter().any(|name| name.to_lowercase() == draft.to.to_lowercase())
        });
        let items = draft.attachments.iter().filter_map(|&place| {
            u.item_at((place >> 8 & 0xff) as u16, (place & 0xff) as u32)
        });
        let to = if own { crate::item::TradeTo::Own } else { crate::item::TradeTo::Anyone };
        let items_data = crate::item::data(lua);
        for (slot, item) in mail.attachment_item_ids.iter_mut().zip(items) {
            let def = items_data.items.get(&item.item_id);
            if !def.is_some_and(|def| u.is_tradeable_to(def, &item, to)) {
                return refuse(CANNOT_SEND_ATTACHMENTS);
            }
            *slot = item.guid;
        }
        mail.mailbox_unit_id = mailbox;
        mail.cod_amount = draft.cod.max(0) as u64;
    }
    u.push_request(ClientRequest::MailSend(Box::new(mail)));
    true
}
