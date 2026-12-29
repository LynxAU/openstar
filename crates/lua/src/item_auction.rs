//! `Game.ItemAuction`, the auction house's listings (`spec/protocol/_STRUCTS.md` `ItemAuctionRecord`), and the messages
//! that bring them.
//!
//! An auction is the 0x70-byte record (`+0x08` of a reference-counted object, `FUN_140433750` wraps one) with the
//! `FILETIME` it came at (`+0x88`): the server gives the seconds that are left (`+0x38` of the object).
//!
//! The class: `GetItem` (`FUN_1406a1530`, nil for an unknown item), `GetCount` (`FUN_1406a1a60`), `GetMinBid` /
//! `GetBuyoutPrice` / `GetCurrentBid` (`FUN_1406a1ae0` / `be0` / `ce0`, credits), `GetExpirationTime` (`FUN_1406a1de0`:
//! a `Time`, only for the player's own auction, else nil), `GetTimeRemainingEnum` (`FUN_1406a1e80`, [`remaining`]),
//! `IsOwned` / `IsTopBidder` (`FUN_1406a1fc0` / `FUN_1406a2040`: whether the seller or the leading bidder is the player's
//! character) and `Cancel` (`FUN_1406a20c0`: 0x0094, an argument error for an auction of somebody else).
//!
//! The messages fire, each with new objects: 0x064D `OwnedItemAuctions(arAuctions)` (`FUN_14042b770`), 0x0563
//! `ItemAuctionSearchResults(nPage, nTotalResults, arAuctions)` (`FUN_14042b880`), 0x055F `ItemAuctionBidPosted`, 0x0561
//! `ItemAuctionExpired`, 0x0562 `ItemAuctionOutbid` and 0x0564 `ItemAuctionWon` with the auction, and 0x0560
//! `ItemAuctionBidResult`, 0x0565 `ItemCancelResult` and 0x06DD `PostItemAuctionResult` with the result
//! (`MarketplaceLib.AuctionPostResult`) and the auction. Bidding and selling are confirm buttons
//! ([`crate::market_confirm`]).
//!
//! **PROVISIONAL**: `GetItem` gives the `Item2` row's item, without what this one has of its own (the schematic, runes,
//! random stats and dyes of the record, which the client puts on the item it builds).

use mlua::{UserData, UserDataMethods, Value};
use openstar_wire::{AnyMessage, CancelItemAuction, ItemAuctionRecord};

use crate::item::LuaItem;
use crate::money::Money;
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};
use crate::wall_clock::LuaTime;

/// `FILETIME` ticks in a second.
const SECOND_TICKS: u64 = 10_000_000;
/// `GameFormula.tbl` row whose `dataint0..03` are the seconds up to which an auction is `Expiring`, `LessThanHour` and
/// so on (`FUN_1406a1e80`), and what stands without the row.
const REMAINING_FORMULA: u32 = 0x420;
const MISSING_REMAINING: [u32; 4] = [300, 1800, 7200, 43200];

/// A `Game.ItemAuction`: its own copy of the record.
#[derive(Debug, Clone, PartialEq)]
pub struct LuaItemAuction {
    pub record: ItemAuctionRecord,
    /// `+0x88`: when it came, a `FILETIME`.
    pub received: u64,
}

/// `ItemAuction.CodeEnumAuctionRemaining` of an auction with `seconds` left: the first of the row's four spans that
/// holds it, else 4. The seconds are those it came with.
pub fn remaining(units: Option<&Units>, seconds: u64) -> usize {
    let span = |i: usize| match units {
        Some(u) => u.formulas().int(REMAINING_FORMULA, i, MISSING_REMAINING[i]) as i32 as i64 as u64,
        None => u64::from(MISSING_REMAINING[i]),
    };
    (0..MISSING_REMAINING.len()).position(|i| seconds <= span(i)).unwrap_or(MISSING_REMAINING.len())
}

/// The player's character id (`DAT_140c635f0 + 0x16a0`).
fn is_player(lua: &mlua::Lua, character_id: u64) -> bool {
    units(lua).and_then(|u| u.player_character()).is_some_and(|(_, id)| id == character_id)
}

impl UserData for LuaItemAuction {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("GetItem", |lua, this, ()| {
            let id = this.record.item_id;
            Ok(crate::item::data(lua).items.contains_key(&id).then_some(LuaItem::Data(id)))
        });
        m.add_method("GetCount", |_, this, ()| Ok(this.record.stack_count as i32));
        m.add_method("GetMinBid", |_, this, ()| Ok(Money::credits(this.record.min_bid as i64)));
        m.add_method("GetBuyoutPrice", |_, this, ()| Ok(Money::credits(this.record.buyout_price as i64)));
        m.add_method("GetCurrentBid", |_, this, ()| Ok(Money::credits(this.record.current_bid as i64)));
        m.add_method("GetExpirationTime", |lua, this, ()| {
            let left = this.record.time_remaining_sec.wrapping_mul(SECOND_TICKS);
            Ok(is_player(lua, this.record.owner_character_id).then_some(LuaTime(this.received.wrapping_add(left))))
        });
        m.add_method("GetTimeRemainingEnum", |lua, this, ()| {
            Ok(remaining(units(lua).as_deref(), this.record.time_remaining_sec))
        });
        m.add_method("IsOwned", |lua, this, ()| Ok(is_player(lua, this.record.owner_character_id)));
        m.add_method("IsTopBidder", |lua, this, ()| Ok(is_player(lua, this.record.top_bidder_character_id)));
        m.add_method("Cancel", |lua, this, ()| {
            if !is_player(lua, this.record.owner_character_id) {
                return Err(mlua::Error::runtime("bad argument #1 to 'Cancel' (cannot cancel an order you do not own)"));
            }
            if let Some(u) = units(lua) {
                u.push_request(ClientRequest::CancelItemAuction(CancelItemAuction {
                    item_id: this.record.item_id,
                    auction_id: this.record.auction_id,
                }));
            }
            Ok(())
        });
    }
}

/// The auction a value names.
pub(crate) fn auction_of(v: &Value) -> Option<ItemAuctionRecord> {
    let Value::UserData(ud) = v else { return None };
    ud.borrow::<LuaItemAuction>().ok().map(|a| a.record.clone())
}

impl Units {
    /// Applies `msg` if it is one of the auction house's (module docs); returns whether it was.
    pub(crate) fn apply_item_auction(&self, msg: &AnyMessage) -> bool {
        // FUN_1406a0620. Without a wall clock the times count from 0.
        let received = self.utc_now().unwrap_or(0);
        let auction = |record: &ItemAuctionRecord| {
            EventArg::ItemAuction(Box::new(LuaItemAuction { record: record.clone(), received }))
        };
        let list = |records: &[ItemAuctionRecord]| EventArg::List(records.iter().map(auction).collect());
        let code = |result: u8| EventArg::Int(result.into());
        let (name, args) = match msg {
            AnyMessage::OwnedItemAuctions(m) => ("OwnedItemAuctions", vec![list(&m.auctions)]),
            AnyMessage::ItemAuctionSearchResults(m) => {
                let (page, total) = (EventArg::Int(m.page.into()), EventArg::Int(m.total_results.into()));
                ("ItemAuctionSearchResults", vec![page, total, list(&m.auctions)])
            }
            AnyMessage::ItemAuctionBidPosted(m) => ("ItemAuctionBidPosted", vec![auction(&m.auction)]),
            AnyMessage::ItemAuctionExpired(m) => ("ItemAuctionExpired", vec![auction(&m.auction)]),
            AnyMessage::ItemAuctionOutbid(m) => ("ItemAuctionOutbid", vec![auction(&m.auction)]),
            AnyMessage::ItemAuctionWon(m) => ("ItemAuctionWon", vec![auction(&m.auction)]),
            AnyMessage::ItemAuctionBidResult(m) => {
                ("ItemAuctionBidResult", vec![code(m.result_code), auction(&m.auction)])
            }
            AnyMessage::ItemAuctionCancelResult(m) => {
                ("ItemCancelResult", vec![code(m.result_code), auction(&m.auction)])
            }
            AnyMessage::PostItemAuctionResult(m) => {
                ("PostItemAuctionResult", vec![code(m.result_code), auction(&m.auction)])
            }
            _ => return false,
        };
        self.fire(name, args);
        true
    }
}
