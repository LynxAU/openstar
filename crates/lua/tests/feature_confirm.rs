//! The confirm buttons of the taxi map, the paths, the runes, the account's items, the essence exchange, the communities,
//! the player reports, the generic maps, the Eldan Forge and the clipboard, and what `SetActionData` answers and refuses.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::incident_report::REPORT_TEXTS;
use openstar_lua::map_overlay::{GenericMapNodeRow, MapOverlayTables};
use openstar_lua::openstar_rules::{FormulaRow, Formulas, SpellCast, SpellCasts};
use openstar_lua::openstar_ui::{MouseButton, UiFiles, UiResources, WindowTree};
use openstar_lua::openstar_wire::{
    AccountCurrencyEntry, AccountCurrencyList, AccountFriendEntry, AccountItemAdd, AccountItemRecord,
    AccountPendingItemAdd, AccountPendingItemRecord, AnyMessage, CharacterInitialize, FriendshipAccountFriendsSnapshot,
    GenericMapNodeState, GuildInfo, GuildJoined, GuildMemberEntry, ItemAdd, ItemCharacterIdentity, ItemLocation, ItemRecord,
    MatchReady, PathInitialization, PlayerCounterUpdate, SpellCooldown,
};
use openstar_lua::primal_matrix::{MatrixNodeRow, PrimalMatrixTables};
use openstar_lua::path_episode::{PathData, WorldLocation};
use openstar_lua::resource_conversion::{ResourceConversionRow, ResourceConversions};
use openstar_lua::taxi::TaxiNodeRow;
use openstar_lua::{
    AccountItemRow, AccountItemTables, ClientRequest, EntitlementRow, GameInfo, GameLib, Item2Row, ItemData, ItemKindRow, LuaRuntime, UnitState,
    Units,
};

/// Every window event of these buttons.
const EVENTS: [&str; 22] = [
    "EldanForgeRequested", "AccountPendingItemsClaimed", "AccountPendingItemTook", "AccountPendingItemsGifted",
    "AccountPendingItemsReturned", "AccountCREDDRedeemed", "StringCopiedToClipboard", "GenericMapNodeChosen",
    "PrimalMatrixSaving", "ReportPlayerComplete", "RuneSlotRerolled", "RuneSlotAdded", "RuneSlotCleared", "RapidTransportResult",
    "PathUnlockResult", "PathChangeResult", "ResourceConversioning", "CommunityRenameResult",
    "MatchingGameRespondedToPending", "DeleteItemRequested", "SalvageItemRequested", "EquipItemRequested",
];

struct Files;

impl UiFiles for Files {
    fn read(&self, _path: &str) -> Option<Vec<u8>> {
        let events: String = EVENTS.iter().map(|e| format!(r#"<Event Name="{e}" Function="{e}"/>"#)).collect();
        let form = format!(
            r#"<Forms><Form Class="Window" Name="Main" RAnchorOffset="300" BAnchorOffset="200">
               <Control Class="ActionConfirmButton" Name="Button" RAnchorOffset="100" BAnchorOffset="50">{events}</Control>
               <Control Class="MatrixWindow" Name="Matrix" LAnchorOffset="100" RAnchorOffset="300" BAnchorOffset="200"/>
               </Form></Forms>"#
        );
        Some(form.into_bytes())
    }
    fn list(&self, _dir: &str) -> Vec<String> {
        Vec::new()
    }
}

const CASH_SPELL: u32 = 82922;
const TOKEN_SPELL: u32 = 82956;
const WORLD: u32 = 22;
const REALM: u16 = 7;
/// The item with a rune in its second slot, at 0x103.
const ITEM: u64 = 900;

struct Setup {
    rt: LuaRuntime,
    units: Rc<Units>,
    tree: Rc<RefCell<WindowTree>>,
}

impl Setup {
    fn new() -> Setup {
        let row = |ints: [u32; 5], floats: [f32; 5]| FormulaRow { ints, floats };
        let formulas = Formulas::from_rows([
            (1307, row([CASH_SPELL, TOKEN_SPELL, 0, 0, 0], [0.0; 5])),
            (1310, row([2, 10, 0, 0, 0], [40.0, 2500.0, 2.0, 0.0, 0.0])),
            (952, row([0; 5], [100.0, 0.0, 0.0, 0.0, 0.0])),
            (1323, row([0; 5], [200.0, 0.0, 0.0, 0.0, 0.0])),
            // 60 Service Tokens for a path; half an hour between two changes, or 10 of them.
            (2365, row([60, 0, 0, 0, 0], [0.0; 5])),
            (2366, row([1800, 10, 0, 0, 0], [0.0; 5])),
        ]);
        let location = |x: f32| WorldLocation { position: [x, 0.0, 0.0], world: WORLD, ..Default::default() };
        let paths = PathData { world_locations: [(1, location(1000.0)), (2, location(50.0))].into(), ..Default::default() };
        let node = |id, world_location| TaxiNodeRow { id, world_location, flags: 1, content_tier: 1, ..Default::default() };
        let conversion = |id, flags| ResourceConversionRow {
            id,
            kind: 4,
            source_id: 11,
            source_count: 200,
            target_id: 13,
            target_count: 200,
            surcharge_id: 9,
            surcharge_count: 5,
            flags,
        };
        let item = |instant_event, entitlement_id| AccountItemRow { instant_event, entitlement_id, ..Default::default() };
        let credd = AccountItemRow { account_currency: 1, ..Default::default() };
        let account = AccountItemTables {
            items: HashMap::from([(100, item(0, 0)), (101, item(3, 0)), (102, item(0, 7)), (103, credd)]),
            entitlements: HashMap::from([(7, EntitlementRow::default())]),
        };
        let matrix_node = MatrixNodeRow { id: 4, flags: 1, max_allocations: 5, costs: [100, 0, 0, 0], ..Default::default() };
        let map_node = GenericMapNodeRow { map: 2, ..Default::default() };
        let overlays = MapOverlayTables { generic_nodes: HashMap::from([(31, map_node)]), ..Default::default() };
        let texts = REPORT_TEXTS.iter().map(|&id| (id, format!("text {id:x}")));
        let ranks = [(0x3abbf, "Leader"), (0x3abc0, "Council"), (0x3abc1, "Member")].map(|(id, t)| (id, t.to_owned()));
        let units = Units::new(formulas)
            .with_spells(SpellCasts::from_spells([CASH_SPELL, TOKEN_SPELL].map(|id| (id, SpellCast::default()))))
            .with_path_data(paths)
            .with_taxi_nodes([node(5, 1), node(6, 2)])
            .with_resource_conversions(ResourceConversions::new(vec![conversion(85, 1), conversion(12, 0)], Vec::new()))
            .with_account_item_tables(account)
            .with_primal_matrix(PrimalMatrixTables::new(vec![matrix_node], HashMap::new()))
            .with_map_overlays(overlays)
            .with_ui_texts(texts.chain(ranks).collect());
        let units = Rc::new(units);
        units.insert(1, UnitState { kind: 20, level: 50, initial_faction: 167, ..UnitState::default() });
        units.set_player(Some(1));
        let mut rt = LuaRuntime::new().unwrap();
        let tree = Rc::new(RefCell::new(WindowTree::new(&["Top", "DefaultStratum"])));
        let res = Rc::new(RefCell::new(UiResources::empty()));
        rt.attach_ui(Rc::clone(&tree), Rc::clone(&res), Rc::new(Files));
        rt.attach_units(Rc::clone(&units));
        // Item 8 is of another quality.
        let rows = [7, 8].map(|id| Item2Row { id, quality: id - 3, ..Item2Row::default() });
        let kinds = HashMap::from([(0, ItemKindRow { flags: 0x20000, ..Default::default() })]);
        rt.attach_items(Rc::new(ItemData::from_rows(&rows, kinds, HashMap::new(), HashMap::new(), HashMap::new())));
        let info = GameInfo::default();
        info.world_id.set(WORLD);
        info.realm_id.set(REALM);
        rt.register(GameLib::new(Rc::new(info))).unwrap();
        rt.register_catalog().unwrap();
        tree.borrow_mut().set_screen_size(800.0, 600.0);
        let script = format!(
            "GameLib = require 'GameLib' Log, H = {{}}, {{}}
             for _, name in ipairs({{ '{}' }}) do
                 H[name] = function(self, wndHandler, wndControl, ...)
                     local s = name
                     for i = 1, select('#', ...) do s = s .. ' ' .. tostring((select(i, ...))) end
                     Log[#Log + 1] = s
                 end
             end
             function H:OnNode(node) Node = node end
             Apollo.RegisterEventHandler('GenericMapNodeEnabled', 'OnNode', H)
             B = Apollo.LoadForm(XmlDoc.CreateFromFile('UI/Test/Test.xml'), 'Main', nil, H):FindChild('Button')",
            EVENTS.join("', '")
        );
        rt.exec("Test", "t.lua", script.as_bytes()).unwrap();
        tree.borrow_mut().layout(&res.borrow());
        let _ = units.drain_requests();
        Setup { rt, units, tree }
    }

    fn eval(&self, code: &str) -> String {
        let r = self.rt.eval("t", code).unwrap_or_else(|e| panic!("{code}: {e}"));
        r.iter().map(|v| v.to_string().unwrap_or_default()).collect::<Vec<_>>().join(" ")
    }

    /// Gives the button these arguments; what that answered, or the error.
    fn set(&self, args: &str) -> String {
        match self.rt.eval("t", &format!("return B:SetActionData({args})")) {
            Ok(r) => r.iter().map(|v| v.to_string().unwrap_or_default()).collect::<Vec<_>>().join(" "),
            Err(e) => e.to_string().lines().find(|l| l.contains("bad argument") || l.contains("must be")).unwrap().to_owned(),
        }
    }

    /// Clicks the button; what was sent and what it was told.
    fn click(&self) -> (Vec<ClientRequest>, String) {
        self.eval("Log = {}");
        self.tree.borrow_mut().mouse_move(50.0, 20.0);
        self.tree.borrow_mut().mouse_button(MouseButton::Left, true);
        self.tree.borrow_mut().mouse_button(MouseButton::Left, false);
        self.rt.dispatch_ui_events();
        (self.units.drain_requests(), self.eval("return table.concat(Log, ', ')"))
    }

    /// The same with these arguments.
    fn click_with(&self, args: &str) -> (Vec<ClientRequest>, String) {
        assert_eq!(self.set(args), "", "{args}");
        self.click()
    }

    /// The arguments are refused for `why`, and the button then does nothing.
    fn refused(&self, args: &str, why: &str) {
        let answer = self.set(args);
        assert!(answer.contains(why), "{args}: {answer}");
        assert_eq!(self.click(), (Vec::new(), String::new()), "{args}");
    }

    fn apply(&self, m: AnyMessage) {
        assert!(self.units.apply(&m), "{}", m.name());
        self.rt.fire_unit_events();
    }

    fn account_currency(&self, currency_type: u8, amount: u64) {
        let entries = vec![AccountCurrencyEntry { currency_type, amount }];
        self.apply(AnyMessage::AccountCurrencyList(AccountCurrencyList { entries }));
    }

    /// The character's currencies, all none but one.
    fn currency(&self, kind: usize, amount: u64) {
        let mut totals = [0u64; 15];
        totals[kind - 1] = amount;
        self.apply(AnyMessage::CharacterInitialize(CharacterInitialize { currency_totals: totals, ..Default::default() }));
        // The character's arrival asks for more.
        let _ = self.units.drain_requests();
    }

    fn add_item(&self, guid: u64, slot: u32) {
        self.add_item_of(guid, slot, 7);
    }

    fn add_item_of(&self, guid: u64, slot: u32, item_id: u32) {
        let location = ItemLocation { location: 1, slot };
        let runes = vec![0, 20, 0, 0, 0, 0, 0, 0];
        let item = ItemRecord { item_guid: guid, item_id, location, unknown_88: runes, ..Default::default() };
        self.apply(AnyMessage::ItemAdd(ItemAdd { item, reason: 49 }));
    }
}

#[test]
fn rapid_transport_is_paid_in_credits_or_while_on_cooldown_in_tokens() {
    let s = Setup::new();
    s.currency(1, 100_000);
    // Too near, and no node at all: the button still says how it went.
    for node in [6, 99] {
        assert_eq!(s.set(&format!("32, {node}")), "false");
        assert_eq!(s.click(), (Vec::new(), format!("RapidTransportResult {node} 330")));
    }
    assert_eq!(s.set("32, 5"), "true");
    let (sent, log) = s.click();
    match sent.as_slice() {
        [ClientRequest::RapidTransport(m)] => assert_eq!((m.taxi_node_id, m.client_cast_id), (5, 1)),
        other => panic!("{other:?}"),
    }
    assert_eq!(log, "RapidTransportResult 5 0");
    // Not enough credits.
    s.currency(1, 100);
    assert_eq!(s.click(), (Vec::new(), "RapidTransportResult 5 331".to_owned()));
    // The spell for tokens while the other cools down.
    s.apply(AnyMessage::SpellCooldown(SpellCooldown {
        r#type: 1,
        spell4_id: CASH_SPELL,
        cooldown_id: CASH_SPELL,
        duration_ms: 60_000,
    }));
    assert_eq!(s.click(), (Vec::new(), "RapidTransportResult 5 331".to_owned()));
    s.account_currency(9, 2);
    let (sent, log) = s.click();
    assert!(matches!(sent.as_slice(), [ClientRequest::RapidTransport(m)] if m.taxi_node_id == 5), "{sent:?}");
    assert_eq!(log, "RapidTransportResult 5 0");
}

#[test]
fn paths_are_unlocked_and_changed() {
    let s = Setup::new();
    // Before the paths are known.
    assert_eq!(s.click_with("36, 2"), (Vec::new(), "PathUnlockResult 1".to_owned()));
    // A Settler with the Explorer's path too, who changed an hour ago.
    let paths = |days| PathInitialization { active_path: 1, path_xp: [0; 4], unlocked_paths: 0b1010, last_change_days: days };
    s.apply(AnyMessage::PathInitialization(paths(-1.0 / 24.0)));

    assert_eq!(s.click_with("36, 4").1, "PathUnlockResult 1");
    assert_eq!(s.click_with("36, 3").1, "PathUnlockResult 162");
    assert_eq!(s.click_with("36, 2"), (Vec::new(), "PathUnlockResult 163".to_owned()));
    s.account_currency(9, 60);
    let (sent, log) = s.click_with("36, 2");
    assert!(matches!(sent.as_slice(), [ClientRequest::PathUnlock(m)] if m.path == 2), "{sent:?}");
    assert_eq!(log, "PathUnlockResult 168");

    // The active path, a locked one, and in combat.
    assert_eq!(s.click_with("37, 1"), (Vec::new(), "PathChangeResult 0".to_owned()));
    assert_eq!(s.click_with("37, 0"), (Vec::new(), "PathChangeResult 165".to_owned()));
    s.units.update(1, |u| u.in_combat = true);
    assert_eq!(s.click_with("37, 3"), (Vec::new(), "PathChangeResult 63".to_owned()));
    s.units.update(1, |u| u.in_combat = false);
    let changed = |s: &Setup, bypass: bool| {
        let (sent, log) = s.click();
        assert!(matches!(sent.as_slice(), [ClientRequest::PathChange(m)] if m.path == 3 && m.pay_bypass == bypass), "{sent:?}");
        assert_eq!(log, "PathChangeResult 167");
        assert_eq!(s.units.paths().unwrap().pending, 3);
    };
    s.set("37, 3");
    changed(&s, false);

    // Within the half hour it costs tokens, which `SetActionData` finds out.
    s.apply(AnyMessage::PathInitialization(paths(0.0)));
    assert_eq!(s.click(), (Vec::new(), "PathChangeResult 166".to_owned()));
    s.set("37, 3");
    changed(&s, true);
    s.account_currency(9, 9);
    assert_eq!(s.click(), (Vec::new(), "PathChangeResult 164".to_owned()));
}

#[test]
fn rune_slots_are_added_rerolled_and_cleared() {
    let s = Setup::new();
    s.add_item(ITEM, 3);
    s.eval("Mine = GameLib.GetPlayerUnit():GetInventoryItems()[1].itemInBag");
    s.refused("25, nil, 1", "bad argument #2 to 'SetActionData' (must be a valid item)");

    // The first slot is empty, the second holds a rune: from 1 in Lua, from 0 on the wire.
    let (sent, log) = s.click_with("25, Mine, 1");
    match sent.as_slice() {
        [ClientRequest::RuneSlotReroll(m)] => assert_eq!((m.item_guid, m.slot_index, m.microchip_type), (ITEM, 0, 0)),
        other => panic!("{other:?}"),
    }
    assert_eq!(log, "RuneSlotRerolled 0 0");
    let (sent, log) = s.click_with("25, Mine, 1, 9");
    assert!(matches!(sent.as_slice(), [ClientRequest::RuneSlotReroll(m)] if m.microchip_type == 9), "{sent:?}");
    assert_eq!(log, "RuneSlotRerolled 0 9");
    assert_eq!(s.click_with("25, Mine, 2"), (Vec::new(), String::new()));

    // The stock addon gives the slot where the element goes.
    let add = |args: &str| match s.click_with(args) {
        (sent, log) => match sent.as_slice() {
            [ClientRequest::RuneSlotAdd(m)] => (m.item_guid, m.has_chosen_type, m.microchip_type, log),
            other => panic!("{other:?}"),
        },
    };
    assert_eq!(add("26, Mine, 3"), (ITEM, false, 0, "RuneSlotAdded 0".into()));
    assert_eq!(add("26, Mine, 12"), (ITEM, true, 12, "RuneSlotAdded 12".into()));
    assert_eq!(add("26, Mine, 13"), (ITEM, false, 0, "RuneSlotAdded 0".into()));

    let (sent, log) = s.click_with("27, Mine, 2, true, false");
    match sent.as_slice() {
        [ClientRequest::RuneSlotClear(m)] => {
            assert_eq!((m.item_guid, m.slot_index, m.save_rune, m.use_service_tokens), (ITEM, 1, true, false));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(log, "RuneSlotCleared 1 true false");
    assert_eq!(s.click_with("27, Mine, 1, true, false"), (Vec::new(), String::new()));
}

#[test]
fn account_items_are_claimed_taken_given_and_returned() {
    let s = Setup::new();
    let pending = |guid, group: &str| {
        let item = AccountPendingItemRecord { guid, account_item_id: 100, group_id: group.into(), ..Default::default() };
        s.apply(AnyMessage::AccountPendingItemAdd(AccountPendingItemAdd { item }));
    };
    pending(1, "g1");
    pending(2, "g2");
    s.refused("14, 3", "bad argument #2 to 'SetActionData' (must be a valid pending account item group)");
    let (sent, log) = s.click_with("14, 2, true");
    assert!(matches!(sent.as_slice(), [ClientRequest::ClaimPendingItemGroup(m)] if m.group_id.to_string_lossy() == "g2"));
    assert_eq!(log, "AccountPendingItemsClaimed");
    // The index went with the click.
    assert_eq!(s.click(), (Vec::new(), String::new()));
    // Nobody gave it.
    s.refused("17, 1", "must be a valid pending account item group");
    let gifter = ItemCharacterIdentity { realm_id: 1, character_id: 5 };
    let item = AccountPendingItemRecord { guid: 3, account_item_id: 100, group_id: "g3".into(), can_return_flag: 1, gifter, ..Default::default() };
    s.apply(AnyMessage::AccountPendingItemAdd(AccountPendingItemAdd { item }));
    let (sent, log) = s.click_with("17, 3");
    assert!(matches!(sent.as_slice(), [ClientRequest::ReturnPendingGift(m)] if m.group_id.to_string_lossy() == "g3"));
    assert_eq!(log, "AccountPendingItemsReturned");

    let friend = AccountFriendEntry { account_key: 9, friend_uuid: 600, ..Default::default() };
    let friends = FriendshipAccountFriendsSnapshot { friends: vec![friend] };
    s.apply(AnyMessage::FriendshipAccountFriendsSnapshot(friends));
    s.refused("16, 1, true, 77", "must be valid friend");
    // A gift that can be returned is not given on.
    s.refused("16, 3, true, 1", "must be a valid pending account item group");
    let (sent, log) = s.click_with("16, 1, true, 1");
    match sent.as_slice() {
        [ClientRequest::GiftPendingToAccount(m)] => {
            assert_eq!((m.group_id.to_string_lossy(), m.friend_account_id), ("g1".into(), 600));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(log, "AccountPendingItemsGifted");

    // Bound: one to take, one that happens at once, and one whose entitlement the account may not hold.
    for (guid, account_item_id) in [(8, 100), (9, 101), (10, 102)] {
        let item = AccountItemRecord { guid, account_item_id, ..Default::default() };
        s.apply(AnyMessage::AccountItemAdd(AccountItemAdd { item }));
    }
    for index in [0, 2, 3, 4] {
        s.refused(&format!("15, {index}"), "must be a valid account item");
    }
    let (sent, log) = s.click_with("15, 1");
    assert!(matches!(sent.as_slice(), [ClientRequest::TakeAccountItem(m)] if m.guid == 8), "{sent:?}");
    assert_eq!(log, "AccountPendingItemTook");

    s.refused("19", "must be at least 1 C.R.E.D.D. to redeem");
    let item = AccountItemRecord { guid: 11, account_item_id: 103, ..Default::default() };
    s.apply(AnyMessage::AccountItemAdd(AccountItemAdd { item }));
    let (sent, log) = s.click_with("19");
    assert!(matches!(sent.as_slice(), [ClientRequest::RedeemCredd(_)]), "{sent:?}");
    assert_eq!(log, "AccountCREDDRedeemed");
}

#[test]
fn essence_is_exchanged() {
    let s = Setup::new();
    s.currency(11, 450);
    s.refused("40, 84, 1", "bad argument #2 to 'SetActionData' (Must be a valid conversion)");
    s.refused("40, 12, 1", "Provided conversion must be done with a creature");
    s.refused("40, 85, 0", "bad argument #3 to 'SetActionData' (Must be non zero amount)");
    // Without the tokens for both.
    s.account_currency(9, 9);
    assert_eq!(s.click_with("40, 85, 2"), (Vec::new(), String::new()));
    s.account_currency(9, 15);
    let (sent, log) = s.click_with("40, 85, 2");
    match sent.as_slice() {
        [ClientRequest::ConvertResource(m)] => assert_eq!((m.conversion_id, m.count, m.item_guid), (85, 400, 0)),
        other => panic!("{other:?}"),
    }
    assert_eq!(log, "ResourceConversioning");
    // More than there is.
    assert_eq!(s.click_with("40, 85, 3"), (Vec::new(), String::new()));
}

#[test]
fn a_community_is_bought_and_renamed() {
    let s = Setup::new();
    // The button is told nothing.
    let (sent, log) = s.click_with("42, 'Our Place', true");
    match sent.as_slice() {
        [ClientRequest::GuildCreate(m)] => {
            let c = &m.charter;
            assert_eq!((c.guild_type, c.name.to_string_lossy(), c.use_alternate_cost), (7, "Our Place".into(), true));
            assert_eq!((c.master_rank_name.to_string_lossy(), c.member_rank_name.to_string_lossy()), ("Leader".into(), "Member".into()));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(log, "");

    assert_eq!(s.click_with("43, 'New Place', false"), (Vec::new(), "CommunityRenameResult 56".to_owned()));
    let joined = |rank_index| {
        let info = GuildInfo { guild_id: 44, guild_type: 7, ..Default::default() };
        let self_member = GuildMemberEntry { rank_index, ..Default::default() };
        AnyMessage::GuildJoined(GuildJoined { info, self_member, ..Default::default() })
    };
    s.apply(joined(1));
    assert_eq!(s.click(), (Vec::new(), "CommunityRenameResult 14".to_owned()));
    s.apply(joined(0));
    let (sent, log) = s.click();
    match sent.as_slice() {
        [ClientRequest::RenameCommunity(m)] => {
            assert_eq!((m.community.realm_id, m.community.guild_id), (REALM, 44));
            assert_eq!((m.name.to_string_lossy(), m.use_alternate_cost), ("New Place".into(), false));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(log, "CommunityRenameResult 64");
}

#[test]
fn the_primal_matrix_is_saved() {
    let s = Setup::new();
    s.apply(AnyMessage::PlayerCounterUpdate(PlayerCounterUpdate { r#type: 10, value: 250, ..Default::default() }));
    s.eval("M = B:GetParent():FindChild('Matrix')");
    s.rt.update(0.0);
    s.refused("41, nil", "MatrixWindow expected");
    assert_eq!(s.click_with("41, M"), (Vec::new(), String::new()));
    // Two ranks of the starter node, in the middle of the window.
    for _ in 0..2 {
        let mut tree = s.tree.borrow_mut();
        tree.mouse_move(200.0, 100.0);
        tree.mouse_button(MouseButton::Left, true);
        tree.mouse_button(MouseButton::Left, false);
    }
    s.rt.dispatch_ui_events();
    // The button has what there was when it was given the window.
    assert_eq!(s.click(), (Vec::new(), String::new()));
    let (sent, log) = s.click_with("41, M");
    match sent.as_slice() {
        [ClientRequest::PrimalMatrixSave(m)] => assert_eq!((m.node_ids.as_slice(), m.added_ranks.as_slice()), (&[4][..], &[2][..])),
        other => panic!("{other:?}"),
    }
    assert_eq!(log, "PrimalMatrixSaving");
    assert_eq!(s.click(), (Vec::new(), String::new()));
}

#[test]
fn a_player_is_reported_once() {
    let s = Setup::new();
    s.eval("R = GameLib.PrepareInfractionReport('Bad Bot', 2) R:SetPermanentIgnore(true)");
    s.units.set_clock(s.units.clock() + 43_200_000);
    let (sent, log) = s.click_with("23, R");
    match sent.as_slice() {
        [ClientRequest::ReportPlayer(m)] => {
            assert_eq!((m.report_reason, m.report_source, m.permanent_ignore), (2, 0, true));
            assert_eq!((m.comment.to_string_lossy(), m.context_id), ("Bad Bot".into(), 0));
            // Half a day after it was made.
            assert_eq!(m.context_timestamp_or_value, -0.5);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(log, "ReportPlayerComplete");
    assert_eq!(s.click(), (Vec::new(), "ReportPlayerComplete".to_owned()));
    assert_eq!(s.click_with("23, nil"), (Vec::new(), "ReportPlayerComplete".to_owned()));
}

#[test]
fn a_map_node_a_text_and_four_items() {
    let s = Setup::new();
    s.apply(AnyMessage::GenericMapNodeState(GenericMapNodeState { node_id: 31, enabled: true }));
    let (sent, log) = s.click_with("22, Node");
    assert!(matches!(sent.as_slice(), [ClientRequest::GenericMapNodeSelect(m)] if m.node_id == 31), "{sent:?}");
    assert_eq!(log, "GenericMapNodeChosen");

    s.refused("20, ''", "bad argument #2 to 'SetActionData' (can not copy an empty string)");
    assert_eq!(s.click_with("20, 'Two\\nlines'"), (Vec::new(), "StringCopiedToClipboard".to_owned()));
    assert_eq!(s.units.take_clipboard().as_deref(), Some("Two\nlines"));

    for slot in 3..6 {
        s.add_item(ITEM + u64::from(slot), slot);
    }
    assert_eq!(s.set("7, 0x103, 0x104, 0x105, 0x106"), "false");
    assert_eq!(s.click(), (Vec::new(), String::new()));
    s.add_item_of(1001, 7, 8);
    assert_eq!(s.set("7, 0x103, 0x104, 0x105, 0x107"), "false", "not of one quality");
    s.add_item(1000, 6);
    assert_eq!(s.set("7, 0x103, 0x104, 0x105, 0x106"), "true");
    let (sent, log) = s.click();
    match sent.as_slice() {
        [ClientRequest::EldanForge(m)] => {
            assert_eq!(m.locations.each_ref().map(|l| (l.location, l.slot)), [(1, 3), (1, 4), (1, 5), (1, 6)]);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(log, "EldanForgeRequested 259 260 261 262");
    assert_eq!(s.set("7, 0x103, 0x104, 0x105"), "false");
}

#[test]
fn the_ready_check_is_answered_while_somebody_waits() {
    let s = Setup::new();
    assert_eq!(s.click_with("21, true"), (Vec::new(), String::new()));
    s.apply(AnyMessage::MatchReady(MatchReady { match_type: 1, allies_pending: 2, enemies_pending: 0 }));
    let (sent, log) = s.click();
    assert!(matches!(sent.as_slice(), [ClientRequest::MatchReadyResponse(m)] if m.accept), "{sent:?}");
    assert_eq!(log, "MatchingGameRespondedToPending true");
    // The timer went with the answer, but allies have not accepted yet.
    assert_eq!(s.click(), (Vec::new(), "MatchingGameRespondedToPending true".to_owned()));
}

#[test]
fn a_button_without_a_place_does_nothing() {
    let s = Setup::new();
    s.add_item(ITEM, 3);
    for kind in [3, 4, 5, 28] {
        // Nothing is answered for what is no place, false for a slot that is not worn anywhere.
        assert_eq!(s.eval(&format!("return select('#', B:SetActionData({kind}, nil)), select('#', B:SetActionData({kind}, -1))")), "0 0");
        assert_eq!(s.click(), (Vec::new(), String::new()));
        assert_eq!(s.set(&format!("{kind}, 31")), "false");
        assert_eq!(s.click(), (Vec::new(), String::new()));
        assert_eq!(s.set(&format!("{kind}, 0x103")), "true");
    }
    assert_eq!(s.set("3, 0x103"), "true");
    let (sent, log) = s.click();
    assert!(matches!(sent.as_slice(), [ClientRequest::ItemDelete(m)] if (m.location, m.slot) == (1, 3)), "{sent:?}");
    assert_eq!(log, "DeleteItemRequested 259");
    assert_eq!(s.set("6, 5"), "false");
}
