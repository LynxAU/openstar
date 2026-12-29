//! The store's offers (`openstar_lua::store_offers`): the catalog 0x0988, 0x098B and 0x0987 build, what the store's
//! `StorefrontLib` says of it, the links, the purchases and the account inventory's requests.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::openstar_rules::{FormulaRow, Formulas};
use openstar_lua::openstar_wire::{
    AccountEntitlementUpdate, AccountItemAdd, AccountItemRecord, AccountOperationResults, AccountPendingItemAdd, AccountPendingItemRecord, AnyMessage,
    CharacterFriendEntry, FriendshipAdded, ItemCharacterIdentity,
    StoreCatalogHeader, StoreCatalogOffers, StoreCatalogReady, StoreCategoryEntry, StoreGiftOfferResult, StoreHistoryEntry,
    StoreOffer, StoreOfferDiscount, StoreOfferGroup, StoreOfferItem, StoreOfferItemGameItem, StoreOfferItemSubscription,
    StoreOfferItemTarget, StorePurchaseHistory, StorePurchaseOfferResult, StorePurchaseVirtualCurrencyPackageResult,
};
use openstar_lua::store_offers::{LinkTarget, StoreDisplayRow, StoreLinkRow, StoreTables};
use openstar_lua::store_ui::{self, StoreRequest};
use openstar_lua::wall_clock::{CivilTime, WallClock};
use openstar_lua::{
    AccountItemLib, AccountItemRow, AccountItemTables, ClientRequest, EntitlementRow, GameInfo, LuaRuntime, MoneyLib,
    StorefrontLib, UnitState, Units,
};

const NOW: u64 = 134_419_842_050_000_000;
const LATER: u64 = NOW + 36_000_000_000;

#[derive(Debug)]
struct FixedClock;

impl WallClock for FixedClock {
    fn local_now(&self) -> CivilTime {
        CivilTime::default()
    }
    fn utc_now(&self) -> u64 {
        NOW
    }
    fn format_time(&self, _: &CivilTime) -> Option<String> {
        None
    }
}

fn units() -> Rc<Units> {
    let slots = AccountItemRow { entitlement_id: 7, entitlement_count: 1, entitlement_scope: 2, store_display: 3, ..Default::default() };
    let coins = AccountItemRow { account_currency: 5, account_currency_amount: 9, flags: 1, store_display: 2, ..Default::default() };
    let gated = AccountItemRow { account_currency: 13, purchase_entitlement: 63, store_display: 2, ..Default::default() };
    let items = AccountItemTables {
        items: HashMap::from([(100, slots), (101, coins), (102, gated)]),
        entitlements: HashMap::from([(7, EntitlementRow { max_count: 2, name: "Slots".into(), ..Default::default() })]),
    };
    let display = |kind, value, name: &str, keywords: &[&str]| StoreDisplayRow {
        kind,
        value,
        name: name.into(),
        camera: "Paperdoll".into(),
        keywords: keywords.iter().map(|k| k.to_string()).collect(),
        camera_id: 4,
    };
    let store = StoreTables {
        displays: HashMap::from([
            (2, display(1, 72087, "Fortune Coins", &["shiny", "gamble"])),
            (3, display(2, 421, "Costume Slot", &["clothes"])),
        ]),
        links: HashMap::from([
            (1, StoreLinkRow { category: 78, account_item: 0 }),
            (3, StoreLinkRow { category: 0, account_item: 100 }),
            (4, StoreLinkRow { category: 999, account_item: 0 }),
            (5, StoreLinkRow { category: 0, account_item: 555 }),
        ]),
    };
    let tutorial = (2356, FormulaRow { ints: [10, 11, 12, 0, 101], ..Default::default() });
    let units = Units::new(Formulas::from_rows([tutorial])).with_account_item_tables(items).with_store_tables(store);
    units.set_wall_clock(Arc::new(FixedClock));
    units.insert(1, UnitState { kind: 20, character: Some((3, 42)), ..Default::default() });
    units.set_player(Some(1));
    units.set_store_built(true);
    Rc::new(units)
}

fn environment(units: &Rc<Units>) -> LuaRuntime {
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(units));
    store_ui::mark(&rt);
    rt.register(MoneyLib).unwrap();
    rt.register(StorefrontLib).unwrap();
    rt.register(AccountItemLib { info: Some(Rc::new(GameInfo::default())) }).unwrap();
    store_ui::install_globals(&rt).unwrap();
    rt.eval("t", "S = require 'StorefrontLib' A = require 'AccountItemLib' function L(t) return t and table.concat(t, ' ') end")
        .unwrap();
    rt
}

fn eval(rt: &LuaRuntime, code: &str) -> String {
    rt.eval("t", code).unwrap().iter().map(|v| format!("{v:?}")).collect::<Vec<_>>().join(" ")
}

fn game_item(id: u16, count: u32) -> StoreOfferItem {
    StoreOfferItem { target: StoreOfferItemTarget::GameItem(StoreOfferItemGameItem { account_item_id: id }), count }
}

fn offer(id: u32, premium: f32, other: f32, items: Vec<StoreOfferItem>) -> StoreOffer {
    StoreOffer {
        offer_id: id,
        base_price_premium: premium,
        base_price_alternative: other,
        expiration_filetime: LATER,
        items,
        ..Default::default()
    }
}

fn group(id: u32, flags: u32, categories: &[(u32, u32)], offers: Vec<StoreOffer>) -> StoreOfferGroup {
    StoreOfferGroup {
        offer_group_id: id,
        display_flags: flags,
        offers,
        category_ids: categories.iter().map(|c| c.0).collect(),
        category_priorities: categories.iter().map(|c| c.1).collect(),
        ..Default::default()
    }
}

/// Category 78 holds the groups 10 (a slot, two offers), 11 (coins) and 12 (a gated token); 214 holds 13, a subscription.
fn catalog(units: &Units) {
    let category = |id| StoreCategoryEntry { category_id: id, parent_id: 26, displayable: true, ..Default::default() };
    let header = StoreCatalogHeader { categories: vec![category(78), category(214)], ..Default::default() };
    units.apply(&AnyMessage::StoreCatalogHeader(header));
    let sale = StoreOfferDiscount {
        currency_type: 11,
        discounted_price: 75.0,
        discount_type: 2,
        discount_amount: 25.0,
        start_filetime: 0,
        end_filetime: LATER,
    };
    let mut cheap = offer(500, 100.0, 40.0, vec![game_item(100, 1)]);
    cheap.discounts = vec![StoreOfferDiscount { discount_type: 0, ..sale.clone() }, sale];
    cheap.variant_name = "x1".into();
    let days = StoreOfferItemTarget::Subscription(StoreOfferItemSubscription { unit_type: 4, duration: 30 });
    let mut old = offer(504, 5.0, 0.0, vec![game_item(101, 1)]);
    old.expiration_filetime = NOW - 1;
    let first = vec![
        group(12, 0, &[(78, 0)], vec![offer(503, 900.0, 0.0, vec![game_item(102, 1)])]),
        group(10, 3, &[(78, 2)], vec![cheap, offer(501, 180.0, 0.0, vec![game_item(100, 2)])]),
    ];
    let second = vec![
        // Both ids are taken already.
        group(10, 0, &[(78, 9)], vec![offer(999, 1.0, 0.0, Vec::new())]),
        group(11, 8, &[(78, 1)], vec![offer(502, 0.0, 30.0, vec![game_item(101, 3)]), offer(500, 1.0, 1.0, Vec::new())]),
        group(13, 0, &[(214, 1)], vec![offer(505, 1.0, 0.0, vec![StoreOfferItem { target: days, count: 1 }])]),
        group(14, 0, &[(78, 1)], vec![old]),
    ];
    for groups in [first, second] {
        units.apply(&AnyMessage::StoreCatalogOffers(StoreCatalogOffers { groups }));
    }
    units.apply(&AnyMessage::StoreCatalogReady(StoreCatalogReady {}));
}

#[test]
fn a_categorys_offers_are_listed() {
    let units = units();
    let rt = environment(&units);
    // Offers without a header are not taken.
    let stray = vec![group(1, 0, &[(78, 1)], vec![offer(1, 1.0, 0.0, Vec::new())])];
    units.apply(&AnyMessage::StoreCatalogOffers(StoreCatalogOffers { groups: stray }));
    catalog(&units);
    // By priority; the expired one is not there.
    let of = |args: &str| eval(&rt, &format!("return L(S.GetOfferGroupsForCategory({args}))"));
    assert_eq!(of("78, {}, 0"), r#"String("12 11 10")"#);
    assert_eq!([of("78"), of("78, {}, 15")], [of("78, {}, 0"), of("78, {}, 0")]);
    // Those limited in time first.
    assert_eq!(of("78, { eDisplayFlag = 8 }"), r#"String("11 12 10")"#);
    assert_eq!(of("77, {}, 0"), "Nil");
    // Recommended, then what is limited in time.
    assert_eq!(of("78, {}, 2"), r#"String("10")"#);
    assert_eq!(of("78, {}, 8"), r#"String("11")"#);
    // By the price in Protobucks (75 on sale, 900), those not sold for them last.
    assert_eq!(of("78, { eCurrency = 11, bIncreasingOrder = true }, 0"), r#"String("10 12 11")"#);
    assert_eq!(of("78, { eCurrency = 11, bIncreasingOrder = false }, 0"), r#"String("12 10 11")"#);
    assert_eq!(eval(&rt, "return S.GetCategoryTree()[1].nOfferCount"), "Integer(3)");

    // By name, or by a keyword of what they give.
    let search = |text: &str| eval(&rt, &format!("return L(S.GetOfferGroupsForSearchStr('{text}', {{}}, 0))"));
    assert_eq!(search("costume"), r#"String("10")"#);
    assert_eq!(search("Shiny"), r#"String("11 12")"#);
    assert_eq!(search("shiny GAMBLE"), r#"String("11 12")"#);
    assert_eq!(search("shiny clothes"), r#"String("")"#);
    assert_eq!(search(""), r#"String("10 11 12 13")"#);

    // A new catalog starts empty.
    units.apply(&AnyMessage::StoreCatalogHeader(StoreCatalogHeader::default()));
    assert_eq!(eval(&rt, "return S.GetOfferGroupInfo(10)"), "Nil");
}

#[test]
fn a_group_and_its_offers() {
    let units = units();
    let rt = environment(&units);
    catalog(&units);
    let code = "local g = S.GetOfferGroupInfo(10) return g.nId, g.strName, g.nDisplayInfoOverride, g.nNumVariants, \
        g.tFlags.bNew, g.tFlags.bRecommended, g.tFlags.bPopular";
    assert_eq!(
        eval(&rt, code),
        "Integer(10) String(\"Costume Slot\") Integer(0) Integer(2) Boolean(true) Boolean(true) Boolean(false)"
    );
    // On sale for Protobucks for another hour, not for OmniBits.
    let code = "O = S.GetOfferInfo(10, 1) local p, a = O.tPrices.tPremium, O.tPrices.tAlternative \
        return O.nId, O.strVariantName, p.eCurrencyType, p.monPrice:GetAmount(), p.monBasePrice:GetAmount(), \
        p.eDiscountType, p.nDiscountAmount, p.nDiscountTimeRemaining, a.eCurrencyType, a.monPrice:GetAmount(), \
        a.nDiscountAmount, p.monPrice:GetAccountCurrencyType()";
    assert_eq!(
        eval(&rt, code),
        "Integer(500) String(\"x1\") Integer(11) Integer(75) Integer(100) Integer(2) Integer(25) Integer(3600) \
         Integer(6) Integer(40) Nil Integer(11)"
    );
    let code = "local i = O.tItems[1] return O.nRequiredTier, O.bCanPurchase, O.bItemsAreGiftable, \
        O.bAccountLevelItemsOnly, L(O.tDisplayInfos), #O.tItems, i.eItemType, i.nId, i.nCount, i.entitlement.name, \
        i.entitlement.eScope, i.eClaimState, i.multiRedeem";
    assert_eq!(
        eval(&rt, code),
        "Integer(0) Boolean(true) Boolean(true) Boolean(true) String(\"3\") Integer(1) Integer(0) Integer(100) \
         Integer(1) String(\"Slots\") Integer(2) Integer(0) Boolean(false)"
    );
    assert_eq!(eval(&rt, "return S.GetOfferInfo(10, 2).nId, S.GetOfferInfo(10, 3), S.GetOfferInfo(14, 1)"), "Integer(501) Nil Nil");
    // What cannot be given away, and what asks for an entitlement.
    let code = "local o = S.GetOfferInfo(11, 1) return o.bItemsAreGiftable, o.tPrices.tPremium, o.tItems[1].monCurrency:GetAmount()";
    assert_eq!(eval(&rt, code), "Boolean(false) Nil Integer(9)");
    let code = "local o = S.GetOfferInfo(12, 1) return o.bCanPurchase, L(o.arRequiredEntitlements), o.bAccountLevelItemsOnly";
    assert_eq!(eval(&rt, code), "Boolean(false) String(\"63\") Boolean(true)");
    units.apply(&AnyMessage::AccountEntitlementUpdate(AccountEntitlementUpdate { entitlement_id: 63, count: 1 }));
    assert_eq!(eval(&rt, code), "Boolean(true) String(\"63\") Boolean(true)");
    // Category 214 is for Signature players.
    let code = "local o = S.GetOfferInfo(13, 1) local i = o.tItems[1] return o.nRequiredTier, i.eItemType, i.nDuration, i.eUnitType";
    assert_eq!(eval(&rt, code), "Integer(1) Integer(1) Integer(30) Integer(4)");

    let code = "local d, e = S.GetStoreDisplayInfo(2), S.GetStoreDisplayInfo(3) return d.eDisplayType, d.idCreature, \
        d.strModelCamera, d.strName, e.idDecor, S.GetStoreDisplayInfo(9)";
    assert_eq!(
        eval(&rt, code),
        "Integer(1) Integer(72087) String(\"Paperdoll\") String(\"Fortune Coins\") Integer(421) Nil"
    );
}

#[test]
fn links_lead_to_categories_and_offers() {
    let units = units();
    let rt = environment(&units);
    let valid = "local s = '' for _, l in ipairs({ -1, 1, 3, 4, 5, 6 }) do s = s .. tostring(S.IsLinkValid(l)) .. ' ' end return s";
    assert_eq!(eval(&rt, valid), r#"String("true false false false false false ")"#);
    catalog(&units);
    assert_eq!(eval(&rt, valid), r#"String("true true true false false false ")"#);
    let info = "local a = S.GetLinkInfo(3) return a.nOfferGroupId, a.nVariantIndex, S.GetLinkInfo(4)";
    assert_eq!(eval(&rt, info), "Integer(10) Integer(1) Nil");
    assert_eq!((units.store_link(1), units.store_link(3)), (Some(LinkTarget::Category(78)), Some(LinkTarget::Offer(10, 0))));

    rt.eval("t", "S.OpenLink(1) S.OpenLink(3) S.OpenLink(4)").unwrap();
    let requests = units.take_store_requests();
    assert_eq!(requests, [StoreRequest::OpenCategory(78), StoreRequest::OpenOffer(10, 1)]);
    rt.eval("t", "Log = {} O = {} for _, n in ipairs({ 'OpenStore', 'OpenStoreLinkCategory', 'OpenStoreLinkSingle' }) do \
        O[n] = function(_, ...) Log[#Log + 1] = n .. '(' .. table.concat({ ... }, ' ') .. ')' end \
        Apollo.RegisterEventHandler(n, n, O) end")
        .unwrap();
    requests.into_iter().for_each(|r| store_ui::carry_out(&rt, r));
    assert_eq!(
        eval(&rt, "return table.concat(Log, ',')"),
        r#"String("OpenStore(),OpenStoreLinkCategory(78),OpenStore(),OpenStoreLinkSingle(10 1)")"#
    );
}

#[test]
fn purchases_are_sent_and_answered() {
    let units = units();
    let rt = environment(&units);
    catalog(&units);
    let who = ItemCharacterIdentity { realm_id: 3, character_id: 77 };
    let entry = CharacterFriendEntry { friendship_uuid: 5, character: who, ..Default::default() };
    units.apply(&AnyMessage::FriendshipAdded(FriendshipAdded { entry }));
    let _ = units.drain_requests();
    let _ = units.drain_store_events();
    rt.eval("t", "local p = S.GetOfferInfo(10, 1).tPrices S.PurchaseOffer(500, p.tPremium.monPrice, 78) \
        S.PurchaseOffer(500, p.tAlternative.monPrice, 78, 1, 0, 'Durek') S.PurchaseOffer(500, p.tPremium.monPrice, 0, 1, 1, 'Durek') \
        S.PurchaseOffer(500, p.tPremium.monPrice, 0, 1, 99, 'Durek') \
        S.PurchaseOffer(1, p.tPremium.monPrice, 78) S.PurchaseOffer(502, p.tPremium.monPrice, 78)")
        .unwrap();
    match units.drain_requests().as_slice() {
        [ClientRequest::StorefrontPurchase(a), ClientRequest::StorefrontGift(b), ClientRequest::StorefrontGift(c)] => {
            let p = &a.purchase;
            assert_eq!((p.offer_id, p.currency_type, p.unit_price, p.category_id, p.quantity), (500, 11, 75.0, 78, 1));
            assert_eq!((p.buyer.realm_id, p.buyer.character_id), (3, 42));
            assert_eq!((b.purchase.currency_type, b.purchase.unit_price, b.recipient.character_id), (6, 40.0, 0));
            assert_eq!(b.recipient_character_name.to_string_lossy(), "Durek");
            assert_eq!((c.recipient.realm_id, c.recipient.character_id), (3, 77));
            assert_eq!(c.recipient_character_name.to_string_lossy(), "");
        }
        other => panic!("{other:?}"),
    }

    // The friend 99 is nobody.
    let errors: Vec<_> = units.drain_store_events().into_iter().map(|e| (e.name, format!("{:?}", e.args))).collect();
    assert_eq!(errors, [("StoreError", "[Int(18)]".to_owned())]);
    let _ = units.drain_ui_events();
    units.apply(&AnyMessage::StorePurchaseOfferResult(StorePurchaseOfferResult { success: true, error_code: 0 }));
    units.apply(&AnyMessage::StoreGiftOfferResult(StoreGiftOfferResult { success: false, error_code: 18 }));
    units.apply(&AnyMessage::AccountOperationResults(AccountOperationResults { operation_type: 5, result_code: 0 }));
    let quote = StorePurchaseVirtualCurrencyPackageResult {
        success: 1,
        url_privacy_policy: "null".into(),
        masked_card_or_account: "1234".into(),
        payment_method_label: "Card".into(),
        subtotal: 5.0,
        total: 6.0,
        ..Default::default()
    };
    units.apply(&AnyMessage::StorePurchaseVirtualCurrencyPackageResult(quote));
    let shown = |events: Vec<openstar_lua::ui_event::UiEvent>| -> Vec<String> {
        events.into_iter().map(|e| format!("{} {:?}", e.name, e.args)).collect()
    };
    assert_eq!(shown(units.drain_store_events()), [
        "StorePurchaseOfferResult [Bool(true), Int(0)]",
        "StorePurchaseOfferResult [Bool(false), Int(18)]",
        "AccountOperationResults [Int(5), Int(0)]",
        "StorePurchaseVirtualCurrencyPackageResult [Bool(true), Int(0), Bool(true), Bool(false), Bool(true), Bool(true), \
         Bool(true), Str(\"1234\"), Str(\"Card\"), Float(5.0), Float(0.0), Float(6.0), Str(\"\")]",
    ]);
    // Only the account's own reaches the in-game addons.
    assert_eq!(shown(units.drain_ui_events()), ["AccountOperationResults [Int(5), Int(0)]"]);
}

#[test]
fn the_purchase_history() {
    let units = units();
    let rt = environment(&units);
    let row = StoreHistoryEntry { purchase_id: 9, purchase_filetime: NOW, name: "Slot".into(), price: 75.0, ..Default::default() };
    let entries = vec![
        StoreHistoryEntry { account_currency: 11, refunded: true, ..row.clone() },
        StoreHistoryEntry { real_currency: 2, price: 4.5, refunded: true, refunded_filetime: 5000, quantity: 3, ..row },
    ];
    units.apply(&AnyMessage::StorePurchaseHistory(StorePurchaseHistory { entries }));
    assert!(units.drain_store_events().iter().any(|e| e.name == "StorePurchaseHistoryReady"));
    let code = "local a, b = unpack(S.GetPurchaseHistory()) return a.strPurchaseId, a.strName, a.bRefunded, \
        a.monPrice:GetAmount(), a.eRealCurrency, a.strTimestamp, a.nTimestamp == 134419842050000, b.eRealCurrency, b.nPrice, \
        b.monPrice, b.bRefunded, b.nRefundedTimestamp, b.nQuantity";
    assert_eq!(
        eval(&rt, code),
        "String(\"9\") String(\"Slot\") Nil Integer(75) Nil String(\"12/17/2026 12:30:05\") Boolean(true) Integer(2) \
         Number(4.5) Nil Boolean(true) Integer(5) Integer(3)"
    );
}

#[test]
fn what_was_bought_is_claimed_and_taken() {
    let units = units();
    let rt = environment(&units);
    catalog(&units);
    let pending = AccountPendingItemRecord { guid: 5, account_item_id: 100, group_id: "g1".into(), ..Default::default() };
    units.apply(&AnyMessage::AccountPendingItemAdd(AccountPendingItemAdd { item: pending.clone() }));
    // One slot waits: with it the account would have the two it may.
    assert_eq!(eval(&rt, "return S.GetOfferInfo(10, 1).tItems[1].eClaimState"), "Integer(0)");
    let pending = AccountPendingItemRecord { guid: 6, group_id: "g2".into(), ..pending };
    units.apply(&AnyMessage::AccountPendingItemAdd(AccountPendingItemAdd { item: pending }));
    assert_eq!(eval(&rt, "return S.GetOfferInfo(10, 1).tItems[1].eClaimState"), "Integer(3)");

    let bound = AccountItemRecord { guid: 8, account_item_id: 100, ..Default::default() };
    units.apply(&AnyMessage::AccountItemAdd(AccountItemAdd { item: bound }));
    let _ = units.drain_requests();
    rt.eval("t", "A.ClaimPendingItemGroup(2) A.ClaimPendingItemGroup(3) A.TakeAccountItem(1) A.TakeAccountItem(2) \
        A.TakeAccountItem(0) A.RedeemCREDD() A.GiftPendingItemGroupToAccount(1, 4)")
        .unwrap();
    match units.drain_requests().as_slice() {
        [ClientRequest::ClaimPendingItemGroup(a), ClientRequest::TakeAccountItem(b)] => {
            assert_eq!((a.group_id.to_string_lossy(), b.guid), ("g2".into(), 8));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_tutorial_and_the_protobucks() {
    let units = units();
    let rt = environment(&units);
    let tutorial = "local t = S.GetStoreTutorialOffer() return t and t.nCategoryId, t and t.nSubCategoryId, t and t.nOfferGroupId";
    assert_eq!(eval(&rt, tutorial), "Nil Nil Nil");
    let category = |id, parent_id| StoreCategoryEntry { category_id: id, parent_id, displayable: parent_id != 0, ..Default::default() };
    let categories = vec![category(31, 26), category(33, 31), category(216, 0)];
    units.apply(&AnyMessage::StoreCatalogHeader(StoreCatalogHeader { categories, ..Default::default() }));
    let groups = vec![
        group(20, 0, &[(33, 1)], vec![offer(600, 5.0, 0.0, vec![game_item(101, 1)])]),
        group(21, 0, &[(216, 1)], vec![offer(601, 7.0, 0.0, vec![game_item(101, 50)])]),
    ];
    units.apply(&AnyMessage::StoreCatalogOffers(StoreCatalogOffers { groups }));
    units.apply(&AnyMessage::StoreCatalogReady(StoreCatalogReady {}));
    // A character of neither faction is not asked for the quest; an Exile without it is told nothing.
    assert_eq!(eval(&rt, tutorial), "Integer(31) Integer(33) Integer(20)");
    units.update(1, |u| u.faction = 167);
    assert_eq!(eval(&rt, tutorial), "Nil Nil Nil");

    let code = "local p = S.GetProtobucksOffers() local t = p[1].tPrice return #p, p[1].nId, p[1].nCount, t.eCurrencyType, \
        t.monPrice:GetAmount()";
    assert_eq!(eval(&rt, code), "Integer(1) Integer(601) Integer(50) Integer(7) Integer(7)");
}
