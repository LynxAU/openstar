//! The store's offers (`spec/protocol/_STORE.md`): what 0x098B adds to the catalog, the links they and the categories
//! resolve, the purchases and the purchase history, for the store's `StorefrontLib` ([`crate::store_ui`]).
//!
//! The manager (`DAT_140c65908`) takes offer groups (`+0x58`) and their offers (`+0x68`) only between 0x0988
//! StoreCatalogHeader, which drops the old ones, and 0x0987 StoreCatalogReady (`FUN_14044b750`); a group or an offer
//! whose id is there already is left out. 0x0987 then resolves the links (`FUN_14044d450`): a `StoreLink.tbl` row leads to
//! its category (`categoryData`) when the catalog has it, or to the offer with the lowest id that holds its
//! `accountItemId`. An `AccountItem.tbl` row with a `storeIdentifierUpsell` has a link too, [`FIRST_UPSELL_LINK`] and
//! its row's place from 0 (`FUN_14044ad50`), to such an offer; [`Units::upsell_link`] finds it by the account item. Those
//! links are not among `CodeEnumStoreLink`'s names, which no stock script reads.
//!
//! - `GetOfferGroupsForCategory(nId, tSort, nFlags)` (`0x1404ebe50`) and `GetOfferGroupsForSearchStr(str, tSort, nFlags)`
//!   (`0x1404ec560`): the ids of groups; see [`category_groups`] and [`search_groups`].
//! - `GetOfferGroupInfo(nId)` (`0x1404ecf40`), `GetOfferInfo(nId, nVariant)` (`FUN_1404ed920`) and
//!   `GetStoreDisplayInfo(nId)` (`0x1404eeec0`): see [`group_info`], [`offer_info`] and [`display_info`].
//! - `GetLinkInfo(eLink)` (`0x1404f1730`), `GetStoreTutorialOffer()` (`0x1404ee970`), `GetProtobucksOffers()`
//!   (`0x1404f1e50`) and `GetPetFlairUnlockedFromItem(item)` (`0x1404ef570`): see [`link_info`], [`tutorial_offer`],
//!   [`protobucks_offers`] and [`item_flair`].
//! - `PurchaseOffer(nOfferId, monPrice, nCategoryId, nCount, nFriendId, strCharacter)` (`0x1404f1150` ->
//!   `FUN_140450720` / `FUN_1404507e0`): 0x082A, or 0x0828 for somebody else; see [`Units::purchase_offer`]. 0x098C and
//!   0x098D answer with `StorePurchaseOfferResult(bSuccess, eError)` (`FUN_14044c780`).
//! - `GetPurchaseHistory()` (`FUN_1404efb10`): 0x098E's entries, told of by `StorePurchaseHistoryReady`
//!   (`FUN_14044c540`).
//!
//! An offer past its expiration is left out here as it is asked for; the client's timer (`FUN_14044da90`,
//! `FUN_14044e0d0`) deletes it.
//!
//! The keys the decompiler drops were found in the client's strings (`0x140b0d480` to `0x140b0df50`) and matched to the stock
//! `Storefront` addon's reads. **PROVISIONAL**: groups the client's order leaves equal stay in id order (its sort,
//! `FUN_1404f4660`, is not read).

use std::collections::HashMap;

use mlua::{Lua, Table, Value};
use openstar_wire::{
    ItemCharacterIdentity, StoreHistoryEntry, StoreOffer, StoreOfferGroup, StoreOfferItemTarget, StorePurchaseOfferCore,
    StorefrontGiftOffer, StorefrontPurchaseOffer,
};

use crate::account_inventory::AccountItemRow;
use crate::money::Money;
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};
use crate::wall_clock::LuaTime;

/// The category of the Protobucks sold for NCoins (`FUN_1404f1e50`), and the one only Signature players may buy from
/// (`FUN_1404ed920`).
const TOP_UP_CATEGORY: u32 = 216;
const SIGNATURE_CATEGORY: u32 = 214;
/// `AccountItemLib.CodeEnumAccountCurrency`.
const NCOINS: u32 = 7;
/// `GameFormula.tbl` 2356: `dataint0` is the quest of the store's tutorial, `dataint01` the Exiles' and `dataint02` the
/// Dominion's, `dataint04` the account item it has the player buy (`FUN_1404ee970`).
const TUTORIAL_FORMULA: u32 = 0x934;
const FACTION_DOMINION: u32 = 166;
const FACTION_EXILE: u32 = 167;
/// The display flags that together mean every group (`0x1404ebe50`).
const ALL_FLAGS: u32 = 0xf;
/// What the client cuts a search at (`0x140b033e0`).
const SEARCH_SEPARATORS: [char; 4] = [' ', '\t', '\r', '\n'];
/// `StorefrontLib.CodeEnumStoreError.IneligibleGiftRecipient`.
const NO_SUCH_FRIEND: u8 = 0x12;

/// `StorefrontLib.CodeEnumStoreItemType`.
const GAME_ITEM: u32 = 0;
const SUBSCRIPTION: u32 = 1;
/// `StorefrontLib.CodeEnumClaimItemState`.
const CAN_CLAIM: u32 = 0;
const CHARACTER_MAXED: u32 = 1;
const ACCOUNT_MAXED: u32 = 2;
const ACCOUNT_MAXED_WITH_PENDING: u32 = 3;
/// `StorefrontLib.CodeEnumEntitlementScope.Account`, `AccountItem.entitlementScopeEnum`.
const SCOPE_ACCOUNT: u32 = 2;
/// `AccountItem.flags`: it cannot be given away, and every character may take it once.
const NOT_GIFTABLE: u32 = 1;
const MULTI_REDEEM: u32 = 2;

/// `StorefrontLib.CodeEnumStoreDisplayInfoDisplayType`.
const DISPLAY_CREATURE: u32 = 1;
const DISPLAY_DECOR: u32 = 2;
const DISPLAY_MOUNT: u32 = 4;
const DISPLAY_CUSTOM_MANNEQUIN: u32 = 5;

/// `FILETIME` ticks in a second, and in one of the history's `nTimestamp` (`FUN_1404ef920`).
const SECOND_TICKS: u64 = 10_000_000;
const STAMP_TICKS: u64 = 1000;

/// A `StoreDisplayInfo.tbl` row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoreDisplayRow {
    /// `displayType`.
    pub kind: u32,
    /// `displayValue`: a `Creature2` id for types 1, 3 and 5, a `HousingDecorInfo` id for 2, the `Spell4Base` id of the mount for 4.
    pub value: u32,
    /// `modelCameraId`, and its row's `ModelCamera.EnumName`.
    pub camera_id: u32,
    pub camera: String,
    /// `localizedTextIdName`, as text.
    pub name: String,
    /// The row's `StoreKeyword.keyword`s, in lower case.
    pub keywords: Vec<String>,
}

/// The link of `AccountItem.tbl`'s first row, for a row with a `storeIdentifierUpsell` (`FUN_14044ad50`; 206 rows on,
/// account item 236 has link 226 in the real client, checked on 2026-12-29).
pub const FIRST_UPSELL_LINK: u32 = 20;

/// A `StoreLink.tbl` row, or the link of an account item's `storeIdentifierUpsell`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StoreLinkRow {
    /// `categoryData`, 0 for none (`categoryDataPTR` on the test realms, which are not modelled).
    pub category: u32,
    /// `accountItemId`, 0 for none.
    pub account_item: u32,
}

/// The store's tables, by `ID`.
#[derive(Debug, Clone, Default)]
pub struct StoreTables {
    pub displays: HashMap<u32, StoreDisplayRow>,
    pub links: HashMap<u32, StoreLinkRow>,
}

/// Where a link leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkTarget {
    Category(u32),
    /// An offer group and which of its offers, from 0.
    Offer(u32, usize),
}

/// The offers and what comes with them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Offers {
    /// `+0x08`: 0x0988 came and 0x0987 did not yet.
    building: bool,
    /// `+0x58`, by id.
    groups: Vec<StoreOfferGroup>,
    /// `+0x78`: the links that lead somewhere.
    links: HashMap<i32, LinkTarget>,
    /// `+0x10`: the purchase history.
    history: Vec<StoreHistoryEntry>,
}

/// What an offer costs in one currency.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Price {
    currency: u32,
    base: f32,
    price: f32,
    /// The type, the amount and the end of the discount that holds.
    discount: Option<(u8, f32, u64)>,
}

/// `FUN_14044fa30`: an offer's price in one of its two currencies, `None` when it is not sold for it. A discount counts
/// when it has a type, is in the currency and holds at `now`.
fn price(offer: &StoreOffer, currency: u32, base: f32, now: u64) -> Option<Price> {
    if base == 0.0 {
        return None;
    }
    let discount = offer.discounts.iter().find(|d| {
        d.discount_type != 0 && u32::from(d.currency_type) == currency && d.start_filetime <= now && now < d.end_filetime
    });
    Some(Price {
        currency,
        base,
        price: discount.map_or(base, |d| d.discounted_price),
        discount: discount.map(|d| (d.discount_type, d.discount_amount, d.end_filetime)),
    })
}

/// An offer's price in `currency`: OmniBits have the second base price, every other currency the first (`FUN_140450ce0`,
/// `FUN_1404f1e50`).
fn price_in(offer: &StoreOffer, currency: u32, now: u64) -> Option<Price> {
    let base = match currency {
        crate::account_item::ALTERNATIVE_CURRENCY => offer.base_price_alternative,
        _ => offer.base_price_premium,
    };
    price(offer, currency, base, now)
}

/// A price as the addons read it (`FUN_1404ed2d0`).
fn price_table(lua: &Lua, p: &Price, now: u64) -> mlua::Result<Table> {
    let money = |amount: f32| Money::account(p.currency as i32, amount as i64);
    let c = lua.create_table()?;
    c.set("eCurrencyType", p.currency)?;
    c.set("monPrice", money(p.price))?;
    c.set("monBasePrice", money(p.base))?;
    if let Some((kind, amount, end)) = p.discount {
        c.set("eDiscountType", kind)?;
        c.set("nDiscountAmount", amount)?;
        c.set("nDiscountTimeRemaining", (end - now) / SECOND_TICKS)?;
    }
    Ok(c)
}

impl Units {
    /// The same store with these tables.
    pub fn with_store_tables(mut self, tables: StoreTables) -> Units {
        self.store_tables = tables;
        self
    }

    /// 0x0988: the old catalog's offers go (`FUN_14044dcc0`).
    pub(crate) fn begin_store_offers(&self) {
        let mut offers = self.store_offers.borrow_mut();
        offers.groups.clear();
        offers.links.clear();
        offers.building = true;
    }

    /// 0x098B (`FUN_14044b750`).
    pub(crate) fn add_store_offers(&self, groups: &[StoreOfferGroup]) {
        let mut offers = self.store_offers.borrow_mut();
        if !offers.building {
            return;
        }
        for group in groups {
            let Err(at) = offers.groups.binary_search_by_key(&group.offer_group_id, |g| g.offer_group_id) else { continue };
            let mut group = group.clone();
            group.offers.retain(|o| offers.groups.iter().all(|g| g.offers.iter().all(|p| p.offer_id != o.offer_id)));
            offers.groups.insert(at, group);
        }
    }

    /// 0x0987: the catalog is whole, and its links are resolved (`FUN_14044d450`).
    pub(crate) fn finish_store_offers(&self) {
        let catalog = self.store_catalog.borrow();
        let mut offers = self.store_offers.borrow_mut();
        offers.building = false;
        let holds = |offer: &StoreOffer, item: u32| {
            offer.items.iter().any(|i| matches!(&i.target, StoreOfferItemTarget::GameItem(g) if u32::from(g.account_item_id) == item))
        };
        let links = self.store_tables.links.iter().filter_map(|(&id, row)| {
            let target = if row.category != 0 {
                let known = catalog.categories.iter().any(|c| c.category_id == row.category);
                known.then_some(LinkTarget::Category(row.category))
            } else {
                let all = offers.groups.iter().flat_map(|g| g.offers.iter().enumerate().map(move |(i, o)| (o, g.offer_group_id, i)));
                let sold = all.filter(|(o, ..)| row.account_item != 0 && holds(o, row.account_item));
                sold.min_by_key(|(o, ..)| o.offer_id).map(|(_, group, i)| LinkTarget::Offer(group, i))
            };
            target.map(|t| (id as i32, t))
        });
        let links = links.collect();
        offers.links = links;
    }

    /// Where a link leads (`FUN_14044fac0`), `None` until the catalog is here or when it holds nothing for it.
    pub fn store_link(&self, link: i32) -> Option<LinkTarget> {
        self.store_ready().then(|| self.store_offers.borrow().links.get(&link).copied()).flatten()
    }

    /// `FUN_14044fb30`: the first link of account item `item` that leads somewhere, `None` without one.
    /// **PROVISIONAL**: an item's links (`+0x90`) are taken in the order of their numbers.
    pub fn upsell_link(&self, item: u32) -> Option<u32> {
        let links = self.store_tables.links.iter().filter(|(_, row)| item != 0 && row.account_item == item);
        links.map(|(&link, _)| link).filter(|&link| self.store_link(link as i32).is_some()).min()
    }

    /// 0x098C and 0x098D (`FUN_14044c780`).
    pub(crate) fn store_purchase_result(&self, success: bool, error: u8) {
        self.fire("StorePurchaseOfferResult", vec![EventArg::Bool(success), EventArg::Int(error.into())]);
    }

    /// 0x098E (`FUN_14044c540`).
    pub(crate) fn store_history(&self, entries: &[StoreHistoryEntry]) {
        self.store_offers.borrow_mut().history = entries.to_vec();
        self.fire("StorePurchaseHistoryReady", Vec::new());
    }

    /// 0x0991 (`FUN_14044c840`): what a real-money order comes to. Each of the five links is there unless its URL is the
    /// word `null`; the masked card comes before the way of paying.
    pub(crate) fn store_order_quote(&self, m: &openstar_wire::StorePurchaseVirtualCurrencyPackageResult) {
        let has = |url: &openstar_wire::WString| EventArg::Bool(url.to_string_lossy() != "null");
        let text = |s: &openstar_wire::WString| EventArg::Str(s.to_string_lossy());
        self.fire(
            "StorePurchaseVirtualCurrencyPackageResult",
            vec![
                EventArg::Bool(m.success != 0),
                EventArg::Int(m.error_code.into()),
                has(&m.url_terms_of_service),
                has(&m.url_privacy_policy),
                has(&m.url_legal_notice),
                has(&m.url_privacy_rights),
                has(&m.url_cookies),
                text(&m.masked_card_or_account),
                text(&m.payment_method_label),
                EventArg::Float(m.subtotal.into()),
                EventArg::Float(m.tax.into()),
                EventArg::Float(m.total.into()),
                text(&m.redirect_url),
            ],
        );
    }

    /// Now, as the offers' `FILETIME`s count it; 0 without a wall clock, and then nothing expires.
    fn store_now(&self) -> u64 {
        self.utc_now().unwrap_or(0)
    }

    /// `f` of the offer group `id` with those of its offers that still run, if there are any.
    fn with_group<R>(&self, id: u32, f: impl FnOnce(&StoreOfferGroup, &[&StoreOffer]) -> R) -> Option<R> {
        let now = self.store_now();
        let offers = self.store_offers.borrow();
        let group = offers.groups.iter().find(|g| g.offer_group_id == id)?;
        let running: Vec<&StoreOffer> = group.offers.iter().filter(|o| o.expiration_filetime > now).collect();
        (!running.is_empty()).then(|| f(group, &running))
    }

    /// The `AccountItem.tbl` rows an offer gives, with their ids and counts.
    fn offer_items<'a>(&'a self, offer: &'a StoreOffer) -> impl Iterator<Item = (u32, u32, &'a AccountItemRow)> + 'a {
        offer.items.iter().filter_map(|i| match &i.target {
            StoreOfferItemTarget::GameItem(g) => {
                let id = u32::from(g.account_item_id);
                Some((id, i.count, self.account_item_tables.items.get(&id)?))
            }
            _ => None,
        })
    }

    /// The `StoreDisplayInfo` row a group shows itself with (`FUN_14044d0a0`): its own, else its items' first.
    fn group_display(&self, group: &StoreOfferGroup) -> Option<&StoreDisplayRow> {
        let id = match u32::from(group.display_info_override) {
            0 => group.offers.iter().flat_map(|o| self.offer_items(o)).map(|(_, _, row)| row.store_display).find(|&d| d != 0)?,
            own => own,
        };
        self.store_tables.displays.get(&id)
    }

    /// A group's name: its own, else its display row's.
    fn group_name(&self, group: &StoreOfferGroup) -> String {
        let own = group.name.to_string_lossy();
        if own.is_empty() { self.group_display(group).map(|d| d.name.clone()).unwrap_or_default() } else { own }
    }

    /// `FUN_140450720` / `FUN_1404507e0`: buys `count` of an offer at the price it has now in `currency`, for the account
    /// (0x082A) or for somebody else (0x0828): the character of the friend with the `nId` `friend`, or else the one named.
    /// Returns whether the offer is there and sold for that currency; if not, nothing is sent. A friend that is not there
    /// fires `StoreError(18)` (`0x1404f1150`).
    pub fn purchase_offer(
        &self,
        offer_id: u32,
        currency: u32,
        category_id: u32,
        quantity: u32,
        friend: u32,
        character: &str,
    ) -> bool {
        let to_friend = match friend {
            0 => None,
            id => match self.friendships.borrow().friend(id).map(|f| f.character.clone()) {
                None => {
                    crate::store_ui::store_error(self, NO_SUCH_FRIEND);
                    return false;
                }
                found => found,
            },
        };
        let now = self.store_now();
        let price = {
            let offers = self.store_offers.borrow();
            let found = offers.groups.iter().flat_map(|g| &g.offers).find(|o| o.offer_id == offer_id);
            found.and_then(|o| price_in(o, currency, now))
        };
        let Some(price) = price else { return false };
        let purchase = StorePurchaseOfferCore {
            offer_id,
            currency_type: currency as u8,
            unit_price: price.price,
            language_id: 1,
            category_id,
            buyer: self.store_buyer(),
            quantity,
        };
        self.push_request(if to_friend.is_none() && character.is_empty() {
            ClientRequest::StorefrontPurchase(StorefrontPurchaseOffer { purchase })
        } else {
            ClientRequest::StorefrontGift(Box::new(StorefrontGiftOffer {
                purchase,
                zero: 0,
                recipient_character_name: if to_friend.is_some() { "" } else { character }.into(),
                recipient: to_friend.unwrap_or(ItemCharacterIdentity { realm_id: 0, character_id: 0 }),
            }))
        });
        true
    }

    /// The player's character, `{0, 0}` before the world.
    pub(crate) fn store_buyer(&self) -> ItemCharacterIdentity {
        let (realm_id, character_id) = self.player_character().unwrap_or_default();
        ItemCharacterIdentity { realm_id, character_id }
    }
}

/// What a list of groups is ordered by.
#[derive(Clone, Copy, PartialEq)]
enum Order {
    /// The priority in the category (`FUN_140450ad0`).
    Place,
    /// Those with one of these display flags first (`FUN_140450bc0`).
    Flag(u32),
    /// The price of the first offer in a currency, and whether the lowest comes first (`FUN_140450ce0`).
    Price(u32, bool),
}

/// How the groups of a list are ordered and which are in it.
struct Listing {
    order: Order,
    /// `CodeEnumStoreDisplayFlag`s, any of which a group must have; none or all four for every group.
    flags: u32,
}

impl Listing {
    /// `{ eCurrency, bIncreasingOrder }` or `{ eDisplayFlag }`, whose values must be of the right type, and the flags, all
    /// without a number (`0x1404ebe50`, `0x1404ec560`).
    fn read(lua: &Lua, sort: &Value, flags: &Value) -> mlua::Result<Listing> {
        let mut order = Order::Place;
        if let Value::Table(t) = sort {
            let number = |key: &str| {
                Ok::<_, mlua::Error>(match t.get::<Value>(key)? {
                    v @ (Value::Integer(_) | Value::Number(_)) => Some(crate::costume::to_integer(lua, &v) as u32),
                    _ => None,
                })
            };
            if let Some(currency) = number("eCurrency")? {
                order = Order::Price(currency, matches!(t.get::<Value>("bIncreasingOrder")?, Value::Boolean(true)));
            } else if let Some(flag) = number("eDisplayFlag")? {
                order = Order::Flag(flag);
            }
        }
        let flags = if flags.is_nil() { ALL_FLAGS } else { crate::costume::to_integer(lua, flags) as u32 };
        Ok(Listing { order, flags })
    }

    /// The ids of `groups`, which come with their place in the list, in order. A group that is not sold for the currency
    /// comes last.
    fn ids<'a>(&self, now: u64, groups: impl Iterator<Item = (u32, &'a StoreOfferGroup)>) -> Vec<u32> {
        let all = self.flags == 0 || self.flags & ALL_FLAGS == ALL_FLAGS;
        let mut list: Vec<_> = groups
            .filter(|(_, g)| all || g.display_flags & self.flags != 0)
            .filter_map(|(place, g)| {
                let offer = g.offers.iter().find(|o| o.expiration_filetime > now)?;
                let first = match self.order {
                    Order::Flag(flag) => g.display_flags & flag == 0,
                    _ => false,
                };
                let cost = match self.order {
                    Order::Price(currency, _) => price_in(offer, currency, now).map(|p| p.price).filter(|&p| p != 0.0),
                    _ => None,
                };
                Some((first, cost, place, g.offer_group_id))
            })
            .collect();
        list.sort_by(|a, b| {
            let by_cost = match (a.1, b.1, self.order) {
                (Some(a), Some(b), Order::Price(_, true)) => a.total_cmp(&b),
                (Some(a), Some(b), _) => b.total_cmp(&a),
                (a, b, _) => b.is_some().cmp(&a.is_some()),
            };
            a.0.cmp(&b.0).then(by_cost).then((a.2, a.3).cmp(&(b.2, b.3)))
        });
        list.into_iter().map(|(.., id)| id).collect()
    }
}

/// `GetOfferGroupsForCategory`: the category's groups, by their priority in it unless asked otherwise, `None` for a
/// category the catalog does not have.
pub(crate) fn category_groups(lua: &Lua, id: u32, sort: &Value, flags: &Value) -> mlua::Result<Option<Vec<u32>>> {
    let Some(u) = units(lua) else { return Ok(None) };
    if !u.store_catalog.borrow().categories.iter().any(|c| c.category_id == id) {
        return Ok(None);
    }
    let listing = Listing::read(lua, sort, flags)?;
    let offers = u.store_offers.borrow();
    let within = offers.groups.iter().filter_map(|g| {
        let at = g.category_ids.iter().position(|&c| c == id)?;
        Some((g.category_priorities.get(at).copied().unwrap_or(0), g))
    });
    Ok(Some(listing.ids(u.store_now(), within)))
}

/// `GetOfferGroupsForSearchStr` (`FUN_140450340`): the groups in which each word of the text is in the name or in a keyword
/// of one of its display rows (`StoreKeyword.tbl`); every group for no text. Words in quotes count as one.
/// **PROVISIONAL**: the comparison (`FUN_14018e520`) is taken to ignore case.
pub(crate) fn search_groups(lua: &Lua, text: &str, sort: &Value, flags: &Value) -> mlua::Result<Vec<u32>> {
    let words = crate::mail_text::split(&text.to_lowercase(), &SEARCH_SEPARATORS);
    let Some(u) = units(lua) else { return Ok(Vec::new()) };
    let listing = Listing::read(lua, sort, flags)?;
    let offers = u.store_offers.borrow();
    let found = offers.groups.iter().filter(|g| {
        let name = u.group_name(g).to_lowercase();
        let rows = g.offers.iter().flat_map(|o| u.offer_items(o)).map(|(_, _, row)| row.store_display);
        let rows: Vec<u32> = rows.chain([g.display_info_override.into()]).collect();
        let keywords = || rows.iter().filter_map(|id| u.store_tables.displays.get(id)).flat_map(|d| &d.keywords);
        words.iter().all(|word| name.contains(word) || keywords().any(|k| k.contains(word)))
    });
    Ok(listing.ids(u.store_now(), found.map(|g| (0, g))))
}

/// How many of a category's groups the store lists (`nOfferCount`).
pub(crate) fn category_count(u: &Units, id: u32) -> usize {
    let now = u.store_now();
    let running = |g: &&StoreOfferGroup| g.offers.iter().any(|o| o.expiration_filetime > now);
    u.store_offers.borrow().groups.iter().filter(|g| g.category_ids.contains(&id)).filter(running).count()
}

/// `GetOfferGroupInfo`: a group, `None` when there is none.
pub(crate) fn group_info(lua: &Lua, id: u32) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    let row = u.with_group(id, |g, offers| {
        let t = lua.create_table()?;
        t.set("nId", g.offer_group_id)?;
        t.set("strName", u.group_name(g))?;
        t.set("strDescription", g.description.to_string_lossy())?;
        t.set("nDisplayInfoOverride", g.display_info_override)?;
        t.set("nNumVariants", offers.len())?;
        t.set("nFlags", g.display_flags)?;
        let flags = lua.create_table()?;
        for (name, bit) in [("bNew", 1), ("bRecommended", 2), ("bPopular", 4), ("bLimitedTime", 8)] {
            flags.set(name, g.display_flags & bit != 0)?;
        }
        t.set("tFlags", flags)?;
        Ok(t)
    });
    row.transpose()
}

/// `GetOfferInfo` (`FUN_1404ed920`): one of a group's offers, from 1; `None` when there is none.
///
/// A price is `{ eCurrencyType, monPrice, monBasePrice }`, with `{ eDiscountType, nDiscountAmount,
/// nDiscountTimeRemaining }` (seconds) while there is a discount: `tPremium` in Protobucks and `tAlternative` in OmniBits,
/// whatever the category. `nRequiredTier` is 1 in the category of goods for Signature players, else 0. The offer can be
/// bought while the account holds each entitlement its items ask for (`AccountItem.entitlementIdPurchase`, all of them
/// `arRequiredEntitlements`, `FUN_140450160`), and given while none of its items has flag 1 (`FUN_140450280`).
/// `bAccountLevelItemsOnly` is false with an item for a character among them: an `Item2` or an entitlement of another
/// scope. `ePurchaseResultDisplayType` is 0 here: the client only gives another in the China build.
pub(crate) fn offer_info(lua: &Lua, id: u32, variant: usize) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    let now = u.store_now();
    let offer = u.with_group(id, |g, offers| Some((g.clone(), (*offers.get(variant.checked_sub(1)?)?).clone()))).flatten();
    let Some((group, offer)) = offer else { return Ok(None) };
    let t = lua.create_table()?;
    t.set("nId", offer.offer_id)?;
    t.set("strVariantName", offer.variant_name.to_string_lossy())?;
    t.set("strVariantDescription", offer.variant_description.to_string_lossy())?;
    t.set("ePurchaseResultDisplayType", 0)?;
    t.set("nRequiredTier", u32::from(group.category_ids.contains(&SIGNATURE_CATEGORY)))?;

    let costs = lua.create_table()?;
    for (name, currency) in
        [("tPremium", crate::account_item::PREMIUM_CURRENCY), ("tAlternative", crate::account_item::ALTERNATIVE_CURRENCY)]
    {
        if let Some(p) = price_in(&offer, currency, now) {
            costs.set(name, price_table(lua, &p, now)?)?;
        }
    }
    t.set("tPrices", costs)?;

    let rows: Vec<_> = u.offer_items(&offer).collect();
    let needs: Vec<u32> = rows.iter().map(|(_, _, r)| r.purchase_entitlement).filter(|&e| e != 0).collect();
    t.set("bCanPurchase", needs.iter().all(|&e| u.account_entitlement(e) != 0))?;
    t.set("arRequiredEntitlements", needs)?;
    t.set("bItemsAreGiftable", rows.iter().all(|(_, _, r)| r.flags & NOT_GIFTABLE == 0))?;
    let for_character = |r: &AccountItemRow| {
        r.item_id != 0
            || (r.entitlement_scope != SCOPE_ACCOUNT && u.account_item_tables.entitlements.contains_key(&r.entitlement_id))
    };
    t.set("bAccountLevelItemsOnly", !rows.iter().any(|(_, _, r)| for_character(r)))?;

    let mut displays: Vec<u32> = Vec::new();
    for (_, _, r) in &rows {
        if r.store_display != 0 && !displays.contains(&r.store_display) {
            displays.push(r.store_display);
        }
    }
    t.set("tDisplayInfos", displays)?;

    let items = lua.create_table()?;
    for item in &offer.items {
        if let Some(row) = item_info(lua, &u, item)? {
            items.push(row)?;
        }
    }
    t.set("tItems", items)?;
    Ok(Some(t))
}

/// One of an offer's items (`FUN_1404ee030`): a subscription's time, or what an `AccountItem.tbl` row gives with whether
/// the player can have more of it. `None` for the kind the client does not show and for a row that is not there.
fn item_info(lua: &Lua, u: &Units, item: &openstar_wire::StoreOfferItem) -> mlua::Result<Option<Table>> {
    let t = lua.create_table()?;
    t.set("nCount", item.count)?;
    let id = match &item.target {
        StoreOfferItemTarget::GameItem(g) => u32::from(g.account_item_id),
        StoreOfferItemTarget::Subscription(s) => {
            t.set("eItemType", SUBSCRIPTION)?;
            t.set("eUnitType", s.unit_type)?;
            t.set("nDuration", s.duration)?;
            return Ok(Some(t));
        }
        _ => return Ok(None),
    };
    let Some(row) = u.account_item_tables.items.get(&id) else { return Ok(None) };
    t.set("eItemType", GAME_ITEM)?;
    t.set("nId", id)?;
    t.set("nStoreDisplayInfoId", row.store_display)?;
    t.set("strIcon", row.button_icon.as_str())?;
    let multi = row.flags & MULTI_REDEEM != 0;
    t.set("multiRedeem", multi)?;
    let inv = u.account_inventory.borrow();
    let pending = inv.groups.iter().flat_map(|g| &g.items).chain(&inv.singles).filter(|p| p.account_item_id == id).count();
    t.set("bAlreadyOwnPendingMultiRedeem", multi && pending != 0)?;
    t.set("bAlreadyOwnBoundMultiRedeem", multi && inv.bound.iter().any(|b| b.account_item_id == id))?;
    // Its own set, else its item's.
    let item_set = u.generic_unlocks.borrow().item_sets.get(&row.item_id).copied().unwrap_or(0);
    let set = if row.unlock_set != 0 { row.unlock_set } else { item_set };
    t.set("bAccountUnlockAlreadyOwned", u.unlock_set_owned(set))?;
    if row.item_id != 0 && crate::item::data(lua).items.contains_key(&row.item_id) {
        t.set("item", crate::item::LuaItem::Data(row.item_id))?;
    }
    if row.account_currency != 0 {
        t.set("monCurrency", Money::account(row.account_currency as i32, row.account_currency_amount as i64))?;
    }
    if let Some(e) = u.account_item_tables.entitlements.get(&row.entitlement_id).filter(|_| row.entitlement_id != 0) {
        let et = lua.create_table()?;
        et.set("name", e.name.as_str())?;
        et.set("description", e.description.as_str())?;
        et.set("count", row.entitlement_count)?;
        et.set("maxCount", e.max_count)?;
        et.set("icon", e.button_icon.as_str())?;
        et.set("eScope", row.entitlement_scope)?;
        t.set("entitlement", et)?;
        // `FUN_1400068f0` counts what the account holds, `FUN_140006930` that with what waits to be claimed.
        let waiting = pending as u32 * row.entitlement_count;
        let state = if row.entitlement_scope == SCOPE_ACCOUNT {
            let held = u.account_entitlement(row.entitlement_id);
            match held {
                _ if held >= e.max_count => ACCOUNT_MAXED,
                _ if held + waiting >= e.max_count => ACCOUNT_MAXED_WITH_PENDING,
                _ => CAN_CLAIM,
            }
        } else if u.entitlement_count(row.entitlement_id) >= e.max_count {
            CHARACTER_MAXED
        } else {
            CAN_CLAIM
        };
        t.set("eClaimState", state)?;
        t.set("eScope", row.entitlement_scope)?;
    }
    Ok(Some(t))
}

/// `GetStoreDisplayInfo` (`0x1404eeec0`): a `StoreDisplayInfo.tbl` row with what it shows: `idCreature`, `idDecor`, or, for a
/// mount, the creature, board and customization its item's spell summons; nil for a mount whose spell is not known.
pub(crate) fn display_info(lua: &Lua, id: u32) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    let Some(row) = u.store_tables.displays.get(&id) else { return Ok(None) };
    let t = lua.create_table()?;
    t.set("nId", id)?;
    t.set("eDisplayType", row.kind)?;
    t.set("strName", row.name.as_str())?;
    t.set("strModelCamera", if row.camera.is_empty() { "Paperdoll" } else { row.camera.as_str() })?;
    t.set("eModelCamera", row.camera_id)?;
    let mut known = true;
    match row.kind {
        DISPLAY_CREATURE | DISPLAY_CUSTOM_MANNEQUIN => t.set("idCreature", row.value)?,
        DISPLAY_DECOR => t.set("idDecor", row.value)?,
        DISPLAY_MOUNT => known = u.mount_display(&t, row.value)?,
        _ => {}
    }
    Ok(known.then_some(t))
}

/// `GetLinkInfo` (`0x1404f1730`): the group and the variant (from 1) a link leads to, nothing for one that leads nowhere.
/// **PROVISIONAL**: a link to a category, which no stock script asks for, gives 0 for both.
pub(crate) fn link_info(lua: &Lua, link: i32) -> mlua::Result<Option<Table>> {
    let Some(target) = units(lua).and_then(|u| u.store_link(link)) else { return Ok(None) };
    let (group, variant) = match target {
        LinkTarget::Offer(group, at) => (group, at + 1),
        LinkTarget::Category(_) => (0, 0),
    };
    let t = lua.create_table()?;
    t.set("nOfferGroupId", group)?;
    t.set("nVariantIndex", variant)?;
    Ok(Some(t))
}

/// `GetStoreTutorialOffer` (`0x1404ee970`): where the store's tutorial leads while the player has its quest or his
/// faction's: `{ nCategoryId, nSubCategoryId, nOfferGroupId }` of the offer with the tutorial's account item, the first of its
/// group's categories the store shows and that one's parent.
///
/// **PROVISIONAL**: the quest counts while it is accepted or achieved (`FUN_140552f50` is not read), and a category that
/// has no shown parent is `nCategoryId` itself, with 0 for the other.
pub(crate) fn tutorial_offer(lua: &Lua) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    let value = |i: usize| u.formulas().int(TUTORIAL_FORMULA, i, 0);
    let own = match u.player().and_then(|id| u.get(id)).map(|p| p.faction) {
        Some(FACTION_EXILE) => Some(value(1)),
        Some(FACTION_DOMINION) => Some(value(2)),
        _ => None,
    };
    let has = |quest: u32| matches!(u.quest_state(quest), 1 | 2);
    if own.is_some_and(|own| !has(value(0)) && !has(own)) {
        return Ok(None);
    }
    let now = u.store_now();
    let offers = u.store_offers.borrow();
    let all = offers.groups.iter().flat_map(|g| g.offers.iter().map(move |o| (o, g)));
    let sold = all.filter(|(o, _)| o.expiration_filetime > now && u.offer_items(o).any(|(id, ..)| id == value(4)));
    let Some((_, group)) = sold.min_by_key(|(o, _)| o.offer_id).filter(|_| u.store_ready()) else { return Ok(None) };

    let catalog = u.store_catalog.borrow();
    let shown = |id: u32| catalog.categories.iter().find(|c| c.category_id == id && c.displayable);
    let mut categories = group.category_ids.clone();
    categories.sort_unstable();
    let (mut category, mut sub) = (0, 0);
    for c in categories.into_iter().filter_map(shown) {
        category = c.category_id;
        if let Some(parent) = shown(c.parent_id) {
            (category, sub) = (parent.category_id, c.category_id);
            break;
        }
    }
    let t = lua.create_table()?;
    t.set("nCategoryId", category)?;
    t.set("nSubCategoryId", sub)?;
    t.set("nOfferGroupId", group.offer_group_id)?;
    Ok(Some(t))
}

/// `GetProtobucksOffers` (`0x1404f1e50`): what category 216 sells for NCoins, `{ nId, tPrice, nCount }` with the first offer of
/// each group and the count of its first item; nil without the category.
pub(crate) fn protobucks_offers(lua: &Lua) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    if !u.store_catalog.borrow().categories.iter().any(|c| c.category_id == TOP_UP_CATEGORY) {
        return Ok(None);
    }
    let now = u.store_now();
    let out = lua.create_table()?;
    let offers = u.store_offers.borrow();
    for group in offers.groups.iter().filter(|g| g.category_ids.contains(&TOP_UP_CATEGORY)) {
        let Some(offer) = group.offers.iter().find(|o| o.expiration_filetime > now) else { continue };
        let t = lua.create_table()?;
        t.set("nId", offer.offer_id)?;
        if let Some(p) = price_in(offer, NCOINS, now) {
            t.set("tPrice", price_table(lua, &p, now)?)?;
        }
        t.set("nCount", offer.items.first().map_or(0, |i| i.count))?;
        out.push(t)?;
    }
    Ok(Some(out))
}

/// `GetPetFlairUnlockedFromItem` (`0x1404ef570`): the flair the spell of an item unlocks (its first effect of type 123).
pub(crate) fn item_flair(lua: &Lua, item: &Value) -> Option<crate::collectibles::LuaPetFlair> {
    let d = crate::item::data(lua);
    let def = d.items.get(&crate::item::item_id_of(lua, item)?)?;
    let spell = d.specials.get(&def.special).filter(|_| def.special != 0)?.spell_on_activate;
    units(lua)?.flair_of_spell(spell)
}

/// `GetPurchaseHistory` (`FUN_1404efb10`): a purchase costs `monPrice` of an account currency, or `nPrice` of a real one
/// (`eRealCurrency`), and only the latter says whether it was refunded and when. **PROVISIONAL**: a time is written as a
/// `Time` writes itself (`FUN_14018cf50` is not read).
pub(crate) fn purchase_history(lua: &Lua) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(out) };
    for e in &u.store_offers.borrow().history {
        let t = lua.create_table()?;
        // FUN_1404ef920.
        let stamp = |text: &str, number: &str, time: u64| {
            t.set(number, (time / STAMP_TICKS) as f64)?;
            t.set(text, Value::UserData(lua.create_userdata(LuaTime(time))?).to_string().unwrap_or_default())
        };
        t.set("strPurchaseId", e.purchase_id.to_string())?;
        t.set("strName", e.name.to_string_lossy())?;
        t.set("nQuantity", e.quantity)?;
        stamp("strTimestamp", "nTimestamp", e.purchase_filetime)?;
        if e.account_currency != 0 {
            t.set("monPrice", Money::account(e.account_currency.into(), e.price as i64))?;
        } else {
            t.set("eRealCurrency", e.real_currency)?;
            t.set("nPrice", e.price)?;
            t.set("bRefunded", e.refunded)?;
            if e.refunded {
                stamp("strRefundedTimestamp", "nRefundedTimestamp", e.refunded_filetime)?;
            }
        }
        out.push(t)?;
    }
    Ok(out)
}
