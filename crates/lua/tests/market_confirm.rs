//! The confirm buttons that send a mail, a bid, a sale and a commodity order, and `Game.ItemAuction` with the auction
//! house's messages.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::bug_report::TicketTables;
use openstar_lua::openstar_rules::{Formulas, SpellCast, SpellCasts};
use openstar_lua::openstar_ui::{MouseButton, UiFiles, UiResources, WindowTree};
use openstar_lua::openstar_wire::{
    AccountCurrencyEntry, AccountCurrencyList, AnyMessage, ItemAdd, ItemAuctionBidPosted, ItemAuctionBidResult, ItemAuctionCancelResult, ItemAuctionRecord,
    ItemAuctionSearchResults, ItemAuctionWon, ItemLocation, ItemRecord, OwnedItemAuctions, PostItemAuctionResult,
    RewardProperties, RewardPropertyEntry,
};
use openstar_lua::wall_clock::{CivilTime, WallClock};
use openstar_lua::{
    ClientRequest, EventArg, GameInfo, GameLib, Item2Row, ItemData, ItemKindRow, LuaRuntime, MailSystemLib, MoneyLib, UnitState, Units,
};

const NOW: u64 = 134_419_842_050_000_000;
/// A spell with a price in Service Tokens.
const SPELL: u32 = 8568;
/// The player's character id.
const ME: u64 = 42;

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

struct Files;

impl UiFiles for Files {
    fn read(&self, _path: &str) -> Option<Vec<u8>> {
        Some(FORMS.as_bytes().to_vec())
    }
    fn list(&self, _dir: &str) -> Vec<String> {
        Vec::new()
    }
}

const FORMS: &str = r#"<Forms>
  <Form Class="Window" Name="Main" LAnchorPoint="0" TAnchorPoint="0" RAnchorPoint="1" BAnchorPoint="1">
    <Control Class="ActionConfirmButton" Name="Button" RAnchorOffset="100" BAnchorOffset="50">
      <Event Name="EmailSent" Function="OnSent"/>
      <Event Name="ItemAuctionSellOrderSubmitted" Function="OnSold"/>
      <Event Name="MarketplaceCommoditiesSubmitted" Function="OnOrdered"/>
      <Event Name="CREDDExchangeOrderSubmitted" Function="OnCredd"/>
      <Event Name="ServiceTokenCastResult" Function="OnCast"/>
      <Event Name="ItemAuctionBuyOrderSubmitted" Function="OnBid"/>
      <Event Name="SupportTicketSubmitted" Function="OnTicket"/>
    </Control>
  </Form>
</Forms>"#;

const SCRIPT: &[u8] = br#"
    Money = require "Money" CommodityOrder = require "CommodityOrder" MailSystemLib = require "MailSystemLib"
    ItemAuction = require "ItemAuction"
    Log = {}
    H = {}
    function H:OnSent(wndHandler, wndControl, bSuccess) Log[#Log + 1] = "sent " .. tostring(bSuccess) end
    function H:OnSold() Log[#Log + 1] = "sold" end
    function H:OnOrdered(wndHandler, wndControl, bSuccess) Log[#Log + 1] = "ordered " .. tostring(bSuccess) end
    function H:OnBid(wndHandler, wndControl, bSuccess) Log[#Log + 1] = "bid " .. tostring(bSuccess) end
    function H:OnTicket() Log[#Log + 1] = "ticket" end
    function H:OnCredd() Log[#Log + 1] = "credd" end
    function H:OnCast(wndHandler, wndControl, nSpellId, eResult) Log[#Log + 1] = "cast " .. nSpellId .. " " .. eResult end
    function Credits(n) local m = Money.new() m:SetAmount(n) return m end
    for _, name in ipairs({ "OwnedItemAuctions", "ItemAuctionSearchResults", "ItemAuctionBidPosted", "ItemAuctionWon",
        "ItemAuctionBidResult", "ItemCancelResult", "PostItemAuctionResult" }) do
        H[name] = function(self, ...) Got = { ... } Log[#Log + 1] = name end
        Apollo.RegisterEventHandler(name, name, H)
    end
    B = Apollo.LoadForm(XmlDoc.CreateFromFile("UI/Test/Test.xml"), "Main", nil, H):FindChild("Button")
"#;

struct Setup {
    rt: LuaRuntime,
    units: Rc<Units>,
    tree: Rc<RefCell<WindowTree>>,
}

impl Setup {
    fn new() -> Setup {
        let mut spells = SpellCasts::from_spells([(SPELL, SpellCast::default())]);
        spells.set_service_token_cost(SPELL, 4);
        let tickets = TicketTables {
            categories: vec![(3, None), (4, None)],
            subcategories: vec![(11, 3, None), (21, 4, None)],
        };
        let units = Rc::new(Units::new(Formulas::from_rows([])).with_spells(spells).with_ticket_tables(tickets));
        units.set_wall_clock(Arc::new(FixedClock));
        units.insert(1, UnitState { kind: 20, level: 10, character: Some((1, ME)), ..UnitState::default() });
        units.set_player(Some(1));
        let mut rt = LuaRuntime::new().unwrap();
        let tree = Rc::new(RefCell::new(WindowTree::new(&["Top", "DefaultStratum"])));
        let res = Rc::new(RefCell::new(UiResources::empty()));
        rt.attach_ui(Rc::clone(&tree), Rc::clone(&res), Rc::new(Files));
        rt.attach_units(Rc::clone(&units));
        let rows: Vec<Item2Row> = [7, 8].into_iter().map(|id| Item2Row { id, ..Item2Row::default() }).collect();
        // Of a kind that does not bind by itself.
        let kinds = HashMap::from([(0, ItemKindRow { flags: 0x80, ..Default::default() })]);
        rt.attach_items(Rc::new(ItemData::from_rows(&rows, kinds, HashMap::new(), HashMap::new(), HashMap::new())));
        let info = GameInfo::default();
        *info.character_names.borrow_mut() = vec!["Tess".into(), "Durek".into()];
        rt.register(GameLib::new(Rc::new(info))).unwrap();
        rt.register(MailSystemLib).unwrap();
        rt.register(MoneyLib).unwrap();
        rt.register_catalog().unwrap();
        tree.borrow_mut().set_screen_size(800.0, 600.0);
        rt.exec("Test", "t.lua", SCRIPT).unwrap();
        tree.borrow_mut().layout(&res.borrow());
        let _ = units.drain_requests();
        Setup { rt, units, tree }
    }

    fn eval(&self, code: &str) -> String {
        self.rt.eval("t", code).unwrap().iter().map(|v| format!("{v:?}")).collect::<Vec<_>>().join(" ")
    }

    /// Gives the button these arguments, clicks it, and returns what was sent and logged.
    fn click(&self, args: &str) -> (Vec<ClientRequest>, String) {
        self.eval(&format!("B:SetActionData({args})"));
        self.click_as_it_is()
    }

    /// Clicks the button with what it has.
    fn click_as_it_is(&self) -> (Vec<ClientRequest>, String) {
        self.eval("Log = {}");
        self.tree.borrow_mut().mouse_move(50.0, 20.0);
        self.tree.borrow_mut().mouse_button(MouseButton::Left, true);
        self.tree.borrow_mut().mouse_button(MouseButton::Left, false);
        self.rt.dispatch_ui_events();
        (self.units.drain_requests(), self.eval("return table.concat(Log, ',')"))
    }

    fn results(&self) -> Vec<Vec<EventArg>> {
        self.units.drain_ui_events().into_iter().filter(|e| e.name == "MailResult").map(|e| e.args).collect()
    }

    fn add(&self, guid: u64, slot: u32, flags: u8) {
        let location = ItemLocation { location: 1, slot };
        let item = ItemRecord { item_guid: guid, item_id: 7, location, flags, ..Default::default() };
        assert!(self.units.apply(&AnyMessage::ItemAdd(ItemAdd { item, reason: 49 })));
    }
}

const NOTHING: &str = r#"String("")"#;

#[test]
fn a_mail_without_items() {
    let s = Setup::new();
    let (sent, log) = s.click("1, 'Someone Else', 'Realm', 'Hello', 'How are you', {}, 1, Credits(5), Credits(70)");
    match sent.as_slice() {
        [ClientRequest::MailSend(m)] => {
            assert_eq!(m.recipient_name.to_string_lossy(), "Someone Else");
            assert_eq!(m.recipient_realm.to_string_lossy(), "Realm");
            assert_eq!((m.subject.to_string_lossy(), m.body.to_string_lossy()), ("Hello".into(), "How are you".into()));
            // Money goes, a cash on delivery without items does not, and no mailbox is named.
            assert_eq!((m.gift_amount, m.cod_amount, m.delivery_speed, m.mailbox_unit_id), (70, 0, 1, 0));
            assert_eq!(m.attachment_item_ids, [0; 10]);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(log, r#"String("sent true")"#);

    // Not a first and a last name.
    let (sent, log) = s.click("1, 'No 4ody!', 'Realm', 'Hello', 'How are you', {}, 1, 0, 0");
    assert!(sent.is_empty());
    assert_eq!(log, r#"String("sent false")"#);
    assert_eq!(s.results(), [vec![EventArg::Int(53)]]);
}

#[test]
fn a_mail_with_items() {
    let s = Setup::new();
    s.add(900, 3, 0);
    s.add(901, 4, 0x41);
    let to = |who: &str, items: &str| s.click(&format!("1, '{who}', 'Realm', 'Hello', 'Hi', {{ {items} }}, 0, Credits(5), 0"));
    let refused = |code: i64| {
        assert_eq!(s.results(), [vec![EventArg::Int(code)]]);
    };
    // No mailbox near: only the button is told.
    assert_eq!(to("Someone", "0x103"), (Vec::new(), r#"String("sent false")"#.to_owned()));
    assert!(s.results().is_empty());
    s.units.insert(50, UnitState { kind: 12, ..Default::default() });
    s.units.set_unit_positions([(50, [3.0, 0.0, 0.0])].into_iter());
    // The account may not trade.
    assert!(to("Someone", "0x103").0.is_empty());
    refused(158);
    let entry = RewardPropertyEntry { property_id: 14, value_type: 1, value: 1, ..Default::default() };
    s.units.apply(&AnyMessage::RewardProperties(RewardProperties { entries: vec![entry] }));
    // What the addon asks before it attaches one: neither bound nor kept from trade.
    s.add(902, 5, 1);
    let of = |place: &str| s.eval(&format!("return MailSystemLib.GetItemFromInventoryId({place}):IsAlwaysTradeable()"));
    assert_eq!([of("0x103"), of("0x104"), of("0x105")], ["Boolean(true)", "Boolean(false)", "Boolean(false)"]);
    // An account-bound item goes to the account's own characters only.
    assert!(to("Someone", "0x103, 0x104").0.is_empty());
    refused(158);
    // A place without an item is left out.
    let (sent, log) = to("durek", "0x103, 0x104, 0x109");
    match sent.as_slice() {
        [ClientRequest::MailSend(m)] => {
            assert_eq!((m.cod_amount, m.gift_amount, m.mailbox_unit_id), (5, 0, 50));
            assert_eq!(m.attachment_item_ids, [900, 901, 0, 0, 0, 0, 0, 0, 0, 0]);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(log, r#"String("sent true")"#);
}

fn auction(id: u64, owner: u64, seconds: u64) -> ItemAuctionRecord {
    ItemAuctionRecord {
        auction_id: id,
        owner_character_id: owner,
        min_bid: 10,
        buyout_price: 500,
        current_bid: 20,
        top_bidder_character_id: 43,
        time_remaining_sec: seconds,
        item_id: 7,
        stack_count: 3,
        ..Default::default()
    }
}

#[test]
fn an_auction_and_its_events() {
    let s = Setup::new();
    let fire = |m: AnyMessage| {
        assert!(s.units.apply(&m));
        s.rt.fire_unit_events();
    };
    let page = vec![auction(1, ME, 100), auction(2, 9, 3600)];
    fire(AnyMessage::ItemAuctionSearchResults(ItemAuctionSearchResults { total_results: 62, page: 1, auctions: page }));
    let code = "Mine, Other = Got[3][1], Got[3][2] return Got[1], Got[2], #Got[3], ItemAuction.is(Mine), \
        Mine:GetItem():GetItemId(), Mine:GetCount(), Mine:GetMinBid():GetAmount(), Mine:GetBuyoutPrice():GetAmount(), \
        Mine:GetCurrentBid():GetAmount(), Mine:IsOwned(), Other:IsOwned(), Mine:IsTopBidder()";
    assert_eq!(
        s.eval(code),
        "Integer(1) Integer(62) Integer(2) Boolean(true) Integer(7) Integer(3) Integer(10) Integer(500) Integer(20) \
         Boolean(true) Boolean(false) Boolean(false)"
    );
    // Without the formula: up to 300 s is the first, up to 7200 the third. Only the seller sees when it ends.
    let code = "return Mine:GetTimeRemainingEnum(), Other:GetTimeRemainingEnum(), tostring(Mine:GetExpirationTime()), \
        Other:GetExpirationTime()";
    assert_eq!(s.eval(code), r#"Integer(0) Integer(2) String("12/17/2026 12:31:45") Nil"#);

    s.eval("Mine:Cancel()");
    match s.units.drain_requests().as_slice() {
        [ClientRequest::CancelItemAuction(m)] => assert_eq!((m.item_id, m.auction_id), (7, 1)),
        other => panic!("{other:?}"),
    }
    let e = s.rt.eval("t", "Other:Cancel()").unwrap_err().to_string();
    assert!(e.contains("cannot cancel an order you do not own"), "{e}");

    let one = || auction(5, 9, 100000);
    s.eval("Log = {}");
    fire(AnyMessage::OwnedItemAuctions(OwnedItemAuctions { auctions: vec![one()] }));
    assert_eq!(s.eval("return #Got[1], Got[1][1]:GetTimeRemainingEnum()"), "Integer(1) Integer(4)");
    fire(AnyMessage::ItemAuctionBidPosted(ItemAuctionBidPosted { auction: one() }));
    fire(AnyMessage::ItemAuctionWon(ItemAuctionWon { auction: one() }));
    assert_eq!(s.eval("return Got[1]:GetCount()"), "Integer(3)");
    // The result comes first in each, wherever the message has it.
    fire(AnyMessage::ItemAuctionBidResult(ItemAuctionBidResult { result_code: 97, auction: one() }));
    assert_eq!(s.eval("return Got[1], Got[2]:GetCount()"), "Integer(97) Integer(3)");
    fire(AnyMessage::ItemAuctionCancelResult(ItemAuctionCancelResult { auction: one(), result_code: 100 }));
    assert_eq!(s.eval("return Got[1], Got[2]:GetCount()"), "Integer(100) Integer(3)");
    fire(AnyMessage::PostItemAuctionResult(PostItemAuctionResult { result_code: 0, auction: one() }));
    assert_eq!(
        s.eval("return table.concat(Log, ' ')"),
        r#"String("OwnedItemAuctions ItemAuctionBidPosted ItemAuctionWon ItemAuctionBidResult ItemCancelResult PostItemAuctionResult")"#
    );
}

#[test]
fn bids_sales_and_orders() {
    let s = Setup::new();
    s.add(900, 3, 0);
    s.units.apply(&AnyMessage::OwnedItemAuctions(OwnedItemAuctions { auctions: vec![auction(5, 9, 100)] }));
    s.rt.fire_unit_events();
    s.eval("Auc = Got[1][1] Mine = MailSystemLib.GetItemFromInventoryId(0x103)");
    s.units.apply(&AnyMessage::OwnedItemAuctions(OwnedItemAuctions { auctions: vec![auction(6, ME, 100)] }));
    s.rt.fire_unit_events();
    s.eval("Own = Got[1][1]");

    let bid = |args: &str| match s.click(args).0.as_slice() {
        [ClientRequest::PlaceItemAuctionBid(m)] => Some((m.item_id, m.auction_id, m.bid_amount)),
        [] => None,
        other => panic!("{other:?}"),
    };
    assert_eq!(bid("12, Auc, true"), Some((7, 5, 500)));
    assert_eq!(bid("12, Auc, false, Credits(35)"), Some((7, 5, 35)));
    assert_eq!(bid("12, Auc, false, 36"), Some((7, 5, 36)));
    assert_eq!(s.click("12, Auc, true").1, r#"String("bid true")"#);
    let refused = |args: &str, why: &str| {
        let e = s.rt.eval("t", &format!("B:SetActionData({args})")).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
        // The button's old action is gone as well.
        assert_eq!(s.click_as_it_is(), (Vec::new(), NOTHING.to_owned()), "{args}");
    };
    refused("12, Auc, false", "bad argument #4 to 'SetActionData' (Game.Money expected)");
    refused("12, nil, true", "bad argument #2 to 'SetActionData' (Game.ItemAuction expected)");
    refused("12, Own, true", "cannot bid on your own order");

    let (sent, log) = s.click("11, Mine, Credits(20), Credits(90)");
    match sent.as_slice() {
        [ClientRequest::PostItemAuction(m)] => assert_eq!((m.item_guid, m.min_bid, m.buyout_price), (900, 20, 90)),
        other => panic!("{other:?}"),
    }
    assert_eq!(log, r#"String("sold")"#);
    refused("11, Mine, Credits(0), Credits(90)", "must be greater than zero");
    refused("11, Mine, Credits(20), Credits(19)", "bad argument #4 to 'SetActionData' (must be greater than bid)");
    refused("11, nil, Credits(20), Credits(90)", "item is not valid");
    // No buyout price.
    assert_eq!(s.click("11, Mine, Credits(20), Credits(0)").0.len(), 1);

    s.eval("Order = CommodityOrder.newBuyOrder(8) Order:SetCount(12) Order:SetPrices(Credits(30))");
    let (sent, log) = s.click("13, Order");
    match sent.as_slice() {
        [ClientRequest::PostCommodityOrder(m)] => {
            assert_eq!((m.order.item_id, m.order.count, m.order.price_per_unit, m.order.is_buy), (8, 12, 30, true));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(log, r#"String("ordered true")"#);
    // The order went with the click.
    assert_eq!(s.click_as_it_is(), (Vec::new(), NOTHING.to_owned()));
    refused("13, nil", "Game.CommodityOrder expected");
}

#[test]
fn a_support_ticket_needs_a_category_and_one_of_its_own() {
    let s = Setup::new();
    let refused = |args: &str, why: &str| {
        let e = s.rt.eval("t", &format!("B:SetActionData(24, {args})")).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    };
    refused("-1, 1, 'A', 'B'", "must be a valid type");
    refused("3, 9, 'A', 'B'", "must be a valid subtype");
    refused("3, 21, 'A', 'B'", "subtype is not valid for type");
    let (sent, log) = s.click("24, 3, 11, string.rep('s', 120), string.rep('b', 600)");
    match sent.as_slice() {
        [ClientRequest::SubmitSupportTicket(m)] => {
            assert_eq!((m.category_id, m.subcategory_id), (3, 11));
            assert_eq!((m.subject.to_string_lossy().len(), m.body.to_string_lossy().len()), (100, 500));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(log, r#"String("ticket")"#);
}

#[test]
fn credd_orders_and_service_token_casts() {
    let s = Setup::new();
    let (sent, log) = s.click("18, true, Credits(700), false");
    match sent.as_slice() {
        [ClientRequest::PostCreddBuyOrder(m)] => assert_eq!((m.price, m.immediate), (700, false)),
        other => panic!("{other:?}"),
    }
    assert_eq!(log, r#"String("credd")"#);
    match s.click("18, false, Credits(650), true").0.as_slice() {
        [ClientRequest::PostCreddSellOrder(m)] => assert_eq!((m.price, m.immediate, m.unknown_0, m.unknown_8), (650, true, 0, 0)),
        other => panic!("{other:?}"),
    }
    let e = s.rt.eval("t", "B:SetActionData(18, true, Credits(0), true)").unwrap_err().to_string();
    assert!(e.contains("must be greater than zero"), "{e}");
    let e = s.rt.eval("t", "local m = Money.new(2) m:SetAmount(5) B:SetActionData(18, true, m)").unwrap_err().to_string();
    assert!(e.contains("must be in credits"), "{e}");

    // Without the tokens, and a spell that has no price in them.
    assert_eq!(s.click("33, 8568"), (Vec::new(), r#"String("cast 8568 331")"#.to_owned()));
    let entries = vec![AccountCurrencyEntry { currency_type: 9, amount: 4 }];
    s.units.apply(&AnyMessage::AccountCurrencyList(AccountCurrencyList { entries }));
    assert_eq!(s.click("33, 5"), (Vec::new(), r#"String("cast 5 331")"#.to_owned()));
    let (sent, log) = s.click("33, 8568");
    match sent.as_slice() {
        [ClientRequest::CastServiceTokenSpell(m)] => assert_eq!((m.spell_id, m.client_cast_id), (SPELL, 1)),
        other => panic!("{other:?}"),
    }
    assert_eq!(log, r#"String("cast 8568 0")"#);
}
