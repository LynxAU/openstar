//! The store's offers (`spec/protocol/_STORE.md`): what 0x098B adds to the catalog, the links they and the categories
//! resolve, the purchases and the purchase history, for the store's `StorefrontLib` ([`crate::store_ui`]).
//!
//! The manager (`DAT_140c65908`) takes offer groups (`+0x58`) and their offers (`+0x68`) only between 0x0988
//! StoreCatalogHeader, which drops the old ones, and 0x0987 StoreCatalogReady (`FUN_14044b750`); a group or an offer
//! whose id is there already is left out. 0x0987 then resolves the links (`FUN_14044d450`): a `StoreLink.tbl` row leads to
//! its category (`categoryData`) when the catalog has it, or to the offer with the lowest id that holds its
//! `accountItemId`.
//!
//! - `GetOfferGroupsForCategory(nId, tSort, nFlags)` (`0x1404ebe50`) and `GetOfferGroupsForSearchStr(str, tSort, nFlags)`
//!   (`0x1404ec560`): the ids of groups; see [`category_groups`] and [`search_groups`].
//! - `GetOfferGroupInfo(nId)` (`0x1404ecf40`), `GetOfferInfo(nId, nVariant)` (`FUN_1404ed920`) and
//!   `GetStoreDisplayInfo(nId)` (`0x1404eeec0`): see [`group_info`], [`offer_info`] and [`display_info`].
//! - `PurchaseOffer(nOfferId, monPrice, nCategoryId, nCount, nFriendId, strCharacter)` (`0x1404f1150` ->
//!   `FUN_140450720` / `FUN_1404507e0`): 0x082A, or 0x0828 for somebody else; see [`Units::purchase_offer`]. 0x098C and
//!   0x098D answer with `StorePurchaseOfferResult(bSuccess, eError)` (`FUN_14044c780`).
//! - `GetPurchaseHistory()` (`FUN_1404efb10`): 0x098E's entries, told of by `StorePurchaseHistoryReady`
//!   (`FUN_14044c540`).
//!
//! An offer past its expiration is left out here as it is asked for; the client's timer (`FUN_14044da90`,
//! `FUN_14044e0d0`) deletes it.
//!
//! **PROVISIONAL**: of these natives only `FUN_1404ed920`'s prices and tier and `FUN_1404efb10` are read (`_STORE.md`).
//! The tables' other fields are those the stock `Storefront` addon reads, filled from what their names say, and marked
//! where they are used. Not modelled: the links of `AccountItem.storeIdentifierUpsell`, whose numbers are not in
//! `CodeEnumStoreLink`; the generic unlocks an item gives (`bAccountUnlockAlreadyOwned`).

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

/// Categories whose offers are priced in other currencies (`FUN_1404ed920`): the Protobucks top-up's in NCoins and the
/// Cosmic Rewards' in loyalty points; and the one only Signature players may buy from.
const TOP_UP_CATEGORY: u32 = 216;
const LOYALTY_CATEGORY: u32 = 166;
const SIGNATURE_CATEGORY: u32 = 214;
/// `AccountItemLib.CodeEnumAccountCurrency`.
const NCOINS: u32 = 7;
const LOYALTY: u32 = 8;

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

/// `FILETIME` ticks in a second.
const SECOND_TICKS: u64 = 10_000_000;

/// A `StoreDisplayInfo.tbl` row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoreDisplayRow {
    /// `displayType`.
    pub kind: u32,
    /// `displayValue`: a `Creature2` id for types 1, 3 and 5, a `HousingDecorInfo` id for 2, the `Spell4Base` id of the mount for 4.
    pub value: u32,
    /// `ModelCamera.EnumName` of `modelCameraId`.
    pub camera: String,
    /// `localizedTextIdName`, as text.
    pub name: String,
    /// The row's `StoreKeyword.keyword`s, in lower case.
    pub keywords: Vec<String>,
}

/// A `StoreLink.tbl` row.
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

/// An offer's prices: in the premium currency and in the other one (`FUN_1404ed920`).
fn prices(group: &StoreOfferGroup, offer: &StoreOffer, now: u64) -> [Option<Price>; 2] {
    let within = |category: u32| group.category_ids.contains(&category);
    let premium = if within(TOP_UP_CATEGORY) { NCOINS } else { crate::account_item::PREMIUM_CURRENCY };
    let other = if within(LOYALTY_CATEGORY) { LOYALTY } else { crate::account_item::ALTERNATIVE_CURRENCY };
    [price(offer, premium, offer.base_price_premium, now), price(offer, other, offer.base_price_alternative, now)]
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
    /// (0x082A) or for somebody else (0x0828): the character named, or else the account friend `friend`. Returns whether
    /// the offer is there and sold for that currency; if not, nothing is sent.
    pub fn purchase_offer(
        &self,
        offer_id: u32,
        currency: u32,
        category_id: u32,
        quantity: u32,
        friend: u64,
        character: &str,
    ) -> bool {
        let now = self.store_now();
        let price = {
            let offers = self.store_offers.borrow();
            let found = offers.groups.iter().find_map(|g| g.offers.iter().find(|o| o.offer_id == offer_id).map(|o| (g, o)));
            found.and_then(|(g, o)| prices(g, o, now).into_iter().flatten().find(|p| p.currency == currency))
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
        self.push_request(if friend == 0 && character.is_empty() {
            ClientRequest::StorefrontPurchase(StorefrontPurchaseOffer { purchase })
        } else {
            let character_id = if character.is_empty() { friend } else { 0 };
            ClientRequest::StorefrontGift(Box::new(StorefrontGiftOffer {
                purchase,
                zero: 0,
                recipient: ItemCharacterIdentity { realm_id: 0, character_id },
                recipient_character_name: character.into(),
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

/// How the groups of a list are ordered and which are in it.
struct Listing {
    /// The currency to order by the price in, and whether the lowest comes first.
    by_price: Option<(u32, bool)>,
    /// `CodeEnumStoreDisplayFlag`s, any of which a group must have; 0 for all groups.
    flags: u32,
}

impl Listing {
    /// `{ eCurrency, bIncreasingOrder }` and the flags. **PROVISIONAL**: the order is as the field is named, though the
    /// stock button that asks for the increasing one has the tooltip `Storefront_PremiumCurrencyHighToLow`.
    fn read(lua: &Lua, sort: &Value, flags: &Value) -> mlua::Result<Listing> {
        let by_price = match sort {
            Value::Table(t) => match t.get::<Option<u32>>("eCurrency")? {
                Some(currency) => Some((currency, t.get::<Option<bool>>("bIncreasingOrder")?.unwrap_or(false))),
                None => None,
            },
            _ => None,
        };
        Ok(Listing { by_price, flags: crate::costume::to_integer(lua, flags) as u32 })
    }

    /// The ids of `groups`, which come with their place in the list, in order. A group that is not sold for the currency
    /// comes last.
    fn ids<'a>(&self, now: u64, groups: impl Iterator<Item = (u32, &'a StoreOfferGroup)>) -> Vec<u32> {
        let shown = |g: &StoreOfferGroup| self.flags == 0 || g.display_flags & self.flags != 0;
        let running = |g: &StoreOfferGroup| g.offers.iter().any(|o| o.expiration_filetime > now);
        let mut list: Vec<_> = groups
            .filter(|(_, g)| shown(g) && running(g))
            .map(|(place, g)| {
                let cost = self.by_price.and_then(|(currency, _)| {
                    let offer = g.offers.iter().find(|o| o.expiration_filetime > now)?;
                    prices(g, offer, now).into_iter().flatten().find(|p| p.currency == currency).map(|p| p.price)
                });
                (cost, place, g.offer_group_id)
            })
            .collect();
        // A place of 0 comes after the others.
        list.sort_by_key(|&(_, place, id)| (place.wrapping_sub(1), id));
        if let Some((_, increasing)) = self.by_price {
            list.sort_by(|a, b| match (a.0, b.0) {
                (Some(a), Some(b)) if increasing => a.total_cmp(&b),
                (Some(a), Some(b)) => b.total_cmp(&a),
                (a, b) => b.is_some().cmp(&a.is_some()),
            });
        }
        list.into_iter().map(|(_, _, id)| id).collect()
    }
}

/// `GetOfferGroupsForCategory`: the category's groups by their priority in it, 0 last, `None` for a category the catalog
/// does not have.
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

/// `GetOfferGroupsForSearchStr`: the groups whose name, or a keyword of whose display rows (`StoreKeyword.tbl`), holds
/// the text, in any case. **PROVISIONAL**: how `0x1404ec560` matches is not read.
pub(crate) fn search_groups(lua: &Lua, text: &str, sort: &Value, flags: &Value) -> mlua::Result<Vec<u32>> {
    let text = text.trim().to_lowercase();
    let Some(u) = units(lua).filter(|_| !text.is_empty()) else { return Ok(Vec::new()) };
    let listing = Listing::read(lua, sort, flags)?;
    let offers = u.store_offers.borrow();
    let found = offers.groups.iter().filter(|g| {
        let keywords = |id: u32| u.store_tables.displays.get(&id).is_some_and(|d| d.keywords.iter().any(|k| k.contains(&text)));
        u.group_name(g).to_lowercase().contains(&text)
            || keywords(g.display_info_override.into())
            || g.offers.iter().flat_map(|o| u.offer_items(o)).any(|(_, _, row)| keywords(row.store_display))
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
/// nDiscountTimeRemaining }` (seconds) while there is a discount. `nRequiredTier` is 1 in the category of goods for
/// Signature players, else 0. The offer can be bought while the account holds each entitlement its items ask for
/// (`AccountItem.entitlementIdPurchase`, `FUN_140450160`).
pub(crate) fn offer_info(lua: &Lua, id: u32, variant: usize) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    let now = u.store_now();
    let offer = u.with_group(id, |g, offers| Some((g.clone(), (*offers.get(variant.checked_sub(1)?)?).clone()))).flatten();
    let Some((group, offer)) = offer else { return Ok(None) };
    let t = lua.create_table()?;
    t.set("nId", offer.offer_id)?;
    t.set("strVariantName", offer.variant_name.to_string_lossy())?;
    t.set("strVariantDescription", offer.variant_description.to_string_lossy())?;
    t.set("ePurchaseResultDisplayType", offer.purchase_result_display_type)?;
    t.set("nRequiredTier", u32::from(group.category_ids.contains(&SIGNATURE_CATEGORY)))?;

    let costs = lua.create_table()?;
    for (name, price) in ["tPremium", "tAlternative"].into_iter().zip(prices(&group, &offer, now)) {
        let Some(p) = price else { continue };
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
        costs.set(name, c)?;
    }
    t.set("tPrices", costs)?;

    let rows: Vec<_> = u.offer_items(&offer).collect();
    let missing = rows.iter().map(|(_, _, r)| r.purchase_entitlement).filter(|&e| e != 0 && u.account_entitlement(e) == 0);
    let missing: Vec<u32> = missing.collect();
    t.set("bCanPurchase", missing.is_empty())?;
    t.set("arRequiredEntitlements", missing)?;
    let games_only = rows.len() == offer.items.len() && !rows.is_empty();
    t.set("bItemsAreGiftable", games_only && rows.iter().all(|(_, _, r)| r.flags & NOT_GIFTABLE == 0))?;
    // What goes to the account and not to a character: its currencies and its entitlements.
    let to_account = |r: &AccountItemRow| {
        r.account_currency != 0 || (r.entitlement_id != 0 && r.entitlement_scope == SCOPE_ACCOUNT)
    };
    t.set("bAccountLevelItemsOnly", rows.iter().all(|(_, _, r)| to_account(r)))?;
    let bound = |id: u32| u.account_inventory.borrow().bound.iter().any(|b| b.account_item_id == id);
    let again = rows.iter().any(|(id, _, r)| r.flags & MULTI_REDEEM != 0 && bound(*id));
    t.set("bAlreadyOwnBoundMultiRedeem", again)?;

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
    t.set("bAccountUnlockAlreadyOwned", false)?;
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
    }
    Ok(Some(t))
}

/// `GetStoreDisplayInfo`: a `StoreDisplayInfo.tbl` row with what it shows: `idCreature`, `idDecor`, or, for a mount, the
/// creature, board and customization its item's spell summons.
pub(crate) fn display_info(lua: &Lua, id: u32) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    let Some(row) = u.store_tables.displays.get(&id) else { return Ok(None) };
    let t = lua.create_table()?;
    t.set("nId", id)?;
    t.set("eDisplayType", row.kind)?;
    t.set("strName", row.name.as_str())?;
    t.set("strModelCamera", row.camera.as_str())?;
    match row.kind {
        DISPLAY_CREATURE | DISPLAY_CUSTOM_MANNEQUIN => t.set("idCreature", row.value)?,
        DISPLAY_DECOR => t.set("idDecor", row.value)?,
        DISPLAY_MOUNT => u.mount_display(&t, row.value)?,
        _ => {}
    }
    Ok(Some(t))
}

/// `GetPurchaseHistory` (`FUN_1404efb10`): a purchase costs `monPrice` of an account currency, or `nPrice` of a real one
/// (`eRealCurrency`). **PROVISIONAL**: `nTimestamp`, which the stock list sorts by, is the time in seconds since 1601,
/// and `strTimestamp` it as a `Time` writes itself.
pub(crate) fn purchase_history(lua: &Lua) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(out) };
    for e in &u.store_offers.borrow().history {
        let t = lua.create_table()?;
        t.set("strPurchaseId", e.purchase_id.to_string())?;
        t.set("strName", e.name.to_string_lossy())?;
        t.set("nTimestamp", (e.purchase_filetime / SECOND_TICKS) as f64)?;
        let time = Value::UserData(lua.create_userdata(LuaTime(e.purchase_filetime))?);
        t.set("strTimestamp", time.to_string().unwrap_or_default())?;
        t.set("bRefunded", e.refunded)?;
        if e.account_currency != 0 {
            t.set("monPrice", Money::account(e.account_currency.into(), e.price as i64))?;
        } else {
            t.set("eRealCurrency", e.real_currency)?;
            t.set("nPrice", e.price)?;
        }
        out.push(t)?;
    }
    Ok(out)
}
