//! The stock commodity exchange and mail over the game data: what is sold is typed a price, what is written is sent.

use openstar_lua::{ClientRequest, UnitState};
use openstar_protocol::wire::{
    AccountEntitlement, AccountEntitlements, AnyMessage, CommodityInfoResults, ItemAdd, ItemLocation, ItemRecord,
    PlayerCounterUpdate, RewardProperties, RewardPropertyEntry,
};

use super::progress_addons::{frames, run, world};
use super::LuaHost;

/// A material any player may sell, and one bound to the player.
const MATERIAL: u32 = 81821;
const FOR_SALE: u64 = 71;
const BOUND: u64 = 72;
const MAILBOX: u32 = 901;

/// Every error of the two addons, natives that are not built included.
fn check(host: &LuaHost, what: &str) {
    for addon in ["MarketplaceCommodity", "Mail"] {
        let errors = run(host, &format!("return table.concat(Apollo.GetAddonInfo('{addon}').arErrors or {{}}, '; ')"));
        assert_eq!(errors, "", "{addon} after {what}");
    }
}

/// Clicks the middle of the window `lua` gives.
pub(super) fn click(host: &mut LuaHost, lua: &str) {
    run(host, &format!("if Clicked then Clicked:SetName(ClickedName) end
        Clicked = {lua} ClickedName = Clicked:GetName() Clicked:SetName('ClickedByTest')"));
    let mut tree = host.tree.borrow_mut();
    let shown = tree.all_windows().into_iter().filter(|&id| tree.is_visible(id));
    let rect = shown.filter_map(|id| tree.get(id)).find(|w| w.name == "ClickedByTest").map(|w| w.rect).expect(lua);
    tree.mouse_move((rect.left + rect.right) * 0.5, (rect.top + rect.bottom) * 0.5);
    for down in [true, false] {
        tree.mouse_button(openstar_lua::openstar_ui::MouseButton::Left, down);
    }
}

/// Needs game data: `OPENSTAR_DATA_PATH=<Patch> OPENSTAR_USER_DIR=<an empty folder> cargo test -p openstar-client --
/// --ignored stock_market_addons`.
#[test]
#[ignore]
fn stock_market_addons_sell_a_commodity_and_send_a_mail() {
    let (mut game, mut host) = world();
    // The rights to trade, materials too, and to the exchange; and to the economy at all.
    let right = |property_id| RewardPropertyEntry { property_id, value_type: 1, value: 1, ..Default::default() };
    let entitlement = AccountEntitlement { entitlement_id: 15, count: 1 };
    let item = |item_guid, slot, flags| ItemRecord {
        item_guid,
        item_id: MATERIAL,
        location: ItemLocation { location: 1, slot },
        flags,
        stack_count: 20,
        durability: 1.0,
        ..Default::default()
    };
    for m in [
        AnyMessage::RewardProperties(RewardProperties { entries: [12, 14, 19].map(right).into() }),
        AnyMessage::AccountEntitlements(AccountEntitlements { entries: vec![entitlement] }),
        AnyMessage::PlayerCounterUpdate(PlayerCounterUpdate { r#type: 0, value: 1_000_000, ..Default::default() }),
        AnyMessage::ItemAdd(ItemAdd { item: item(FOR_SALE, 3, 0), reason: 49 }),
        AnyMessage::ItemAdd(ItemAdd { item: item(BOUND, 4, 1), reason: 49 }),
    ] {
        assert!(game.units.apply(&m), "{}", m.name());
    }
    game.units.insert(MAILBOX, UnitState { kind: 12, ..Default::default() });
    game.units.set_nearest_mailbox(Some((MAILBOX, 1.0)));
    frames(&mut game, &mut host, 60);
    check(&host, "loading");

    // The sell tab lists the material, whose button waits for a price.
    run(&host, "Event_FireGenericEvent('ToggleMarketplaceWindow')
        C = Apollo.GetAddon('MarketplaceCommodity')
        for _, name in ipairs({ 'wndBuyNowHeader', 'wndBuyOrderHeader', 'wndSellNowHeader' }) do C.tWndRefs[name]:SetCheck(false) end
        C.tWndRefs.wndSellOrderHeader:SetCheck(true)
        C:OnHeaderBtnToggle()");
    frames(&mut game, &mut host, 5);
    check(&host, "the sell tab");
    let mut prices = [0u8; 24];
    prices[0] = 5;
    let info = CommodityInfoResults {
        item_id: MATERIAL,
        buy_order_count: 1,
        top_buy_prices_raw: prices,
        sell_order_count: 1,
        top_sell_prices_raw: prices,
        ..Default::default()
    };
    game.units.apply(&AnyMessage::CommodityInfoResults(info));
    frames(&mut game, &mut host, 5);
    check(&host, "the prices");
    run(&host, &format!("Row = C.tWndRefs.wndMain:FindChild('MainScrollContainer'):FindChild('{MATERIAL}')
        assert(Row:IsShown() and not Row:FindChild('ListSubmitBtn'):IsEnabled(), 'it waits')
        Row:FindChild('ListInputPrice'):SetFocus()"));
    // The platinum's box is what the other three, 46 wide each, leave of the price's.
    let widths = {
        let tree = host.tree.borrow();
        let shown = tree.all_windows().into_iter().filter(|&id| tree.is_visible(id)).filter_map(|id| tree.get(id));
        let input = shown.into_iter().find(|w| w.name == "ListInputPrice").unwrap();
        let parts = &input.cash.as_ref().unwrap().parts;
        assert_eq!(tree.get(parts[0].form).unwrap().rect.left, input.client.left);
        parts.iter().map(|p| tree.get(p.form).unwrap().rect.width()).collect::<Vec<_>>()
    };
    println!("the boxes of a price: {widths:?}");
    assert_eq!(widths[1..], [46.0; 3]);
    host.tree.borrow_mut().text_input("2");
    frames(&mut game, &mut host, 5);
    check(&host, "typing a price");
    let price = "return tostring(Row:FindChild('ListSubmitBtn'):IsEnabled()) .. ' ' .. Row:FindChild('ListInputPrice'):GetAmount():GetAmount()";
    assert_eq!(run(&host, price), "true 2000005");
    game.units.drain_requests();
    click(&mut host, "Row:FindChild('ListSubmitBtn')");
    frames(&mut game, &mut host, 5);
    check(&host, "posting");
    let requests = game.units.drain_requests();
    assert!(requests.iter().any(|r| matches!(r, ClientRequest::PostCommodityOrder(_))), "{requests:?}");
    run(&host, "C:OnWindowClose()");

    // A mail with the material: its slot is locked while it is attached. The bound one is refused.
    run(&host, "Event_FireGenericEvent('ToggleMailWindow') M = Apollo.GetAddon('Mail')");
    frames(&mut game, &mut host, 5);
    click(&mut host, "M.wndMain:FindChild('NewMailBtn')");
    frames(&mut game, &mut host, 5);
    check(&host, "composing");
    run(&host, "Event_FireGenericEvent('MailAddAttachment', 256 + 3) Event_FireGenericEvent('MailAddAttachment', 256 + 4)
        Me = GameLib.GetPlayerUnit()
        assert(#M.luaComposeMail.arAttachments == 1, 'one is attached')
        assert(Me:IsInventorySlotLocked(259) and not Me:IsInventorySlotLocked(260), 'its slot is locked')
        local c = M.luaComposeMail
        c.wndNameEntry:SetText('Ana Bee') c.wndRealmEntry:SetText('Entity') c.wndSubjectEntry:SetText('Cloth')
        c.wndMessageEntryText:SetText('For you') c:UpdateControls()
        assert(c.wndSendBtn:IsEnabled(), 'it can be sent')");
    frames(&mut game, &mut host, 5);
    check(&host, "an attachment");
    game.units.drain_requests();
    click(&mut host, "M.luaComposeMail.wndSendBtn");
    frames(&mut game, &mut host, 5);
    check(&host, "sending");
    let requests = game.units.drain_requests();
    let sent = |r: &ClientRequest| {
        matches!(r, ClientRequest::MailSend(m) if m.attachment_item_ids[0] == FOR_SALE && m.mailbox_unit_id == MAILBOX)
    };
    assert!(requests.iter().any(sent), "{requests:?}");
    // Taking it off again, or closing the window, frees the slot.
    run(&host, "if M.luaComposeMail then M.luaComposeMail:OnClosed(M.luaComposeMail.wndMain) end
        assert(not Me:IsInventorySlotLocked(259), 'its slot is free')");
    frames(&mut game, &mut host, 5);
    check(&host, "closing");
}
