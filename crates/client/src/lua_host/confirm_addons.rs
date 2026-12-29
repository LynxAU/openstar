//! The stock addons whose confirm buttons send something, over the game data: their windows opened, their buttons clicked,
//! what goes out and what the addon does once its button is told.

use openstar_lua::{ClientRequest, UnitState};
use openstar_protocol::wire::{
    AccountCurrencyEntry, AccountCurrencyList, AnyMessage, ItemAdd, ItemLocation, ItemRecord, PathInitialization,
    PathUnlockResult, PlayerCounterUpdate, PrimalMatrixStateUpdate, RewardProperties, RewardPropertyEntry,
};

use super::market_addons::click;
use super::progress_addons::{frames, run, world};
use super::LuaHost;
use crate::ingame_ui::GameState;

/// An armour piece of level 50 with rune slots, and a rune.
const RUNED_ITEM: u32 = 37527;
const RUNED: u64 = 71;
const SOCKETED: u32 = 29213;
const OTHER_PLAYER: u32 = 902;

/// Every error of these addons.
fn check(host: &LuaHost, what: &str) {
    for addon in ["PlayerPath", "ServiceTokenConfirmation", "Runecrafting", "TaxiMap", "PrimalMatrix", "ReportPlayer", "GuildRegistration"] {
        let errors = run(host, &format!("return table.concat(Apollo.GetAddonInfo('{addon}').arErrors or {{}}, '; ')"));
        assert_eq!(errors, "", "{addon} after {what}");
    }
}

/// Clicks a confirm button and gives what was sent.
fn sent(game: &mut GameState, host: &mut LuaHost, button: &str) -> Vec<ClientRequest> {
    // Whatever tab it is on.
    run(host, &format!("local w = {button}:GetParent() while w do w:Show(true) w = w:GetParent() end"));
    frames(game, host, 5);
    check(host, &format!("showing {button}"));
    game.units.drain_requests();
    click(host, button);
    frames(game, host, 5);
    check(host, &format!("clicking {button}"));
    game.units.drain_requests()
}

/// The prompt for a price, and whether it is up.
const PROMPT: &str = "Apollo.GetAddon('ServiceTokenConfirmation').wndMain:FindChild('ConfirmBtn')";
const PROMPTED: &str = "return tostring(Apollo.GetAddon('ServiceTokenConfirmation').wndMain ~= nil)";

/// Needs game data: `OPENSTAR_DATA_PATH=<Patch> OPENSTAR_USER_DIR=<an empty folder> cargo test -p openstar-client --
/// --ignored stock_confirm_addons`.
#[test]
#[ignore]
fn stock_confirm_addons_send_what_the_player_confirms() {
    let (mut game, mut host) = world();
    let tokens = AccountCurrencyEntry { currency_type: 9, amount: 1000 };
    let right = |property_id, value| RewardPropertyEntry { property_id, value_type: 1, value, ..Default::default() };
    // An hour since the last change of path.
    let paths = |last_change_days, unlocked_paths| {
        AnyMessage::PathInitialization(PathInitialization { active_path: 0, path_xp: [0; 4], unlocked_paths, last_change_days })
    };
    for m in [
        AnyMessage::AccountCurrencyList(AccountCurrencyList { entries: vec![tokens] }),
        AnyMessage::RewardProperties(RewardProperties { entries: vec![right(21, 1)] }),
        AnyMessage::PlayerCounterUpdate(PlayerCounterUpdate { r#type: 0, value: 90_000_000, ..Default::default() }),
        AnyMessage::PlayerCounterUpdate(PlayerCounterUpdate { r#type: 10, value: 5_000, ..Default::default() }),
        paths(-1.0 / 24.0, 1),
    ] {
        assert!(game.units.apply(&m), "{}", m.name());
    }
    frames(&mut game, &mut host, 120);
    check(&host, "loading");

    // The Scientist's path is unlocked at a price.
    run(&host, "Event_FireGenericEvent('PL_TogglePlayerPath') P = Apollo.GetAddon('PlayerPath')
        P.ePlayerPath = 2 P:OnUnlockPath()");
    let requests = sent(&mut game, &mut host, PROMPT);
    assert!(requests.iter().any(|r| matches!(r, ClientRequest::PathUnlock(m) if m.path == 2)), "{requests:?}");
    assert_eq!(run(&host, PROMPTED), "false");
    assert_eq!(run(&host, "return tostring(P.wndMissionLog:FindChild('ConfirmationOverlay'):IsShown())"), "false");
    game.units.apply(&AnyMessage::PathUnlockResult(PathUnlockResult { result: 0, unlocked_mask: 0b101 }));
    // It is chosen without a price, and with one right after another change.
    run(&host, "P.ePlayerPath = 2 P:OnSelectPath()");
    let button = "P.wndMissionLog:FindChild('ConfirmationOverlay:ConfirmActivate:ActionConfirmButton')";
    let requests = sent(&mut game, &mut host, button);
    let changed = |rs: &[ClientRequest], paid| rs.iter().any(|r| matches!(r, ClientRequest::PathChange(m) if m.path == 2 && m.pay_bypass == paid));
    assert!(changed(&requests, false), "{requests:?}");
    game.units.apply(&paths(0.0, 0b101));
    frames(&mut game, &mut host, 5);
    run(&host, "P.ePlayerPath = 2 P:OnSelectPath()");
    let requests = sent(&mut game, &mut host, PROMPT);
    assert!(changed(&requests, true), "{requests:?}");
    assert_eq!(run(&host, PROMPTED), "false");
    run(&host, "g_wndProgressLog:Show(false)");

    // Another element for an empty rune slot, at random and one of the player's choice; and a rune out of the other.
    let location = ItemLocation { location: 1, slot: 3 };
    let runes = vec![0, SOCKETED, 0, 0, 0, 0, 0, 0];
    let item = ItemRecord {
        item_guid: RUNED,
        item_id: RUNED_ITEM,
        location,
        // Each slot's element, the first four and those again.
        unknown_30: (0..8).fold(0, |layout, slot| layout | (1 + slot % 4) << (7 + 3 * slot)),
        unknown_88: runes,
        stack_count: 1,
        durability: 1.0,
        ..Default::default()
    };
    assert!(game.units.apply(&AnyMessage::ItemAdd(ItemAdd { item, reason: 49 })));
    frames(&mut game, &mut host, 5);
    run(&host, "R = Apollo.GetAddon('Runecrafting')
        Mine = require('CraftingLib').GetItemsWithRuneSlots(true, true)[1]
        R:InitEditWindow(Mine)
        Slots = R.wndMain:FindChild('EquipRunesContainer:EquipRuneSingleItem:RuneContainer'):GetChildren()
        assert(#Slots >= 2, #Slots .. ' slots')");
    frames(&mut game, &mut host, 5);
    run(&host, "local b = Slots[1]:FindChild('RerollBtn') R:BuildRerollOptions(b, b)");
    let requests = sent(&mut game, &mut host, "R.wndSelection:FindChild('SelectionContainer'):GetChildren()[1]");
    let rerolled = |rs: &[ClientRequest], chosen| {
        rs.iter().any(|r| matches!(r, ClientRequest::RuneSlotReroll(m) if m.item_guid == RUNED && m.slot_index == 0 && (m.microchip_type != 0) == chosen))
    };
    assert!(rerolled(&requests, false), "{requests:?}");
    run(&host, "local b = Slots[1]:FindChild('RerollBtn') R:BuildRerollOptions(b, b)
        local w = R.wndSelection:FindChild('SelectionContainer'):GetChildren()[2] R:OnPurchaseWithServiceTokens(w, w)");
    let requests = sent(&mut game, &mut host, PROMPT);
    assert!(rerolled(&requests, true), "{requests:?}");
    assert_eq!(run(&host, PROMPTED), "false");
    run(&host, "local b = Slots[2]:FindChild('RuneSlotBtn') R:BuildRemoveOptions(b:GetData(), b)");
    let requests = sent(&mut game, &mut host, "R.wndSelection:FindChild('SelectionContainer'):GetChildren()[2]");
    let cleared = |r: &ClientRequest| matches!(r, ClientRequest::RuneSlotClear(m) if (m.slot_index, m.save_rune, m.use_service_tokens) == (1, true, false));
    assert!(requests.iter().any(cleared), "{requests:?}");
    run(&host, "R:OnClose()");

    // To the first place the map offers.
    run(&host, "T = Apollo.GetAddon('TaxiMap') Event_FireGenericEvent('InvokeTaxiWindow')
        for _, t in ipairs(GameLib.GetRapidTransportDestinationsForWorld(51)) do Node = Node or t.bTransportAllowed and t.idNode end
        T.tWndRefs.wndRapidTransportPrompt:Invoke()
        Button = T.tWndRefs.wndRapidTransportPrompt:FindChild('RapidTransportConfirm') Button:Show(true) Button:Enable(true)
        T.tWndRefs.wndRapidTransportPrompt:FindChild('BuyBtn'):Show(false)
        assert(Button:SetActionData(GameLib.CodeEnumConfirmButtonType.RapidTransport, Node), 'it may be travelled to')");
    let requests = sent(&mut game, &mut host, "Button");
    assert!(requests.iter().any(|r| matches!(r, ClientRequest::RapidTransport(_))), "{requests:?}");
    assert_eq!(run(&host, "return tostring(T.tWndRefs.wndMain)"), "nil");

    // Red essence into another.
    run(&host, "M = Apollo.GetAddon('PrimalMatrix') Event_FireGenericEvent('TogglePrimalMatrix')");
    frames(&mut game, &mut host, 10);
    run(&host, "for _, s in pairs(M.tSources) do for _, t in pairs(s.tTargets) do if t.idConversion == 85 then Conversion = t end end end
        local w = M.tWndRefs.wndHeaderExchangeCosts:GetChildren()[1]:FindChild('SelectBtn') w:SetData(Conversion)
        M:OnConversionTargetCheck(w, w)
        Button = M.tWndRefs.wndHeaderExchangeExchangeBtn");
    let requests = sent(&mut game, &mut host, "Button");
    let exchanged = |r: &ClientRequest| matches!(r, ClientRequest::ConvertResource(m) if (m.conversion_id, m.count) == (85, 200));
    assert!(requests.iter().any(exchanged), "{requests:?}");
    // The starter node's first rank, saved; the server's word takes the window back to what is saved.
    let node = {
        let mut tree = host.tree.borrow_mut();
        let id = tree.shown_matrices()[0];
        let m = tree.matrix_mut(id).unwrap();
        let i = m.nodes.iter().position(|n| n.starter).unwrap();
        assert!(m.click(i, openstar_lua::openstar_ui::MouseButton::Left, 0.0).is_some());
        m.nodes[i].id
    };
    run(&host, "M:CheckPendingState() local w = M.tWndRefs.wndPendingSaveBtn M:OnSaveChanges(w, w)");
    let requests = sent(&mut game, &mut host, "M.tWndRefs.wndConfirmSaveSaveBtn");
    let saved = |r: &ClientRequest| matches!(r, ClientRequest::PrimalMatrixSave(m) if m.node_ids == [node] && m.added_ranks == [1]);
    assert!(requests.iter().any(saved), "{requests:?}");
    assert_eq!(run(&host, "return tostring(M.tWndRefs.wndConfirmSave:IsShown())"), "false");
    let update = PrimalMatrixStateUpdate { node_ids: vec![node], allocations: vec![1], bonus_amp_power: 0 };
    assert!(game.units.apply(&AnyMessage::PrimalMatrixStateUpdate(update)));
    frames(&mut game, &mut host, 5);
    check(&host, "the saved ranks");
    let counts = "local w = M.tWndRefs.wndMatrix return w:GetAllocationCount() .. ' ' .. w:GetPendingAllocationCount()";
    assert_eq!(run(&host, counts), "1 0");
    run(&host, "M.tWndRefs.wndMain:Close()");

    // A player nearby is reported.
    let other = UnitState { kind: 20, name: "Bad Bot".into(), character: Some((1, 77)), ..Default::default() };
    game.units.insert(OTHER_PLAYER, other);
    frames(&mut game, &mut host, 5);
    run(&host, &format!("Event_FireGenericEvent('GenericEvent_ReportPlayerUnit', GameLib.GetUnitById({OTHER_PLAYER}))"));
    let requests = sent(&mut game, &mut host, "Apollo.GetAddon('ReportPlayer').wndMain:FindChild('YesButton')");
    let reported = |r: &ClientRequest| matches!(r, ClientRequest::ReportPlayer(m) if m.reported_player.character_id == 77 && m.permanent_ignore);
    assert!(requests.iter().any(reported), "{requests:?}");
    assert_eq!(run(&host, "local w = Apollo.GetAddon('ReportPlayer').wndMain return tostring(w and w:IsValid() or false)"), "false");

    // A community is bought; the prompt stays for the server's answer.
    run(&host, "Event_FireGenericEvent('CommunityRegistrarOpen')
        C = Apollo.FindWindowByName('CommunityRegistrationForm'):FindChild('CommunityRegistrationWnd')
        C:FindChild('GuildNameString'):SetFocus()");
    host.tree.borrow_mut().text_input("Our Place");
    frames(&mut game, &mut host, 5);
    run(&host, "local w = C:FindChild('RegisterServiceTokenBtn')
        assert(w:IsShown() and w:IsEnabled(), C:FindChild('GuildNameString'):GetText() .. ' ' .. tostring(w:IsShown())
            .. ' ' .. tostring(GuildLib.CanCreate(GuildLib.GuildType_Community)))");
    click(&mut host, "C:FindChild('RegisterServiceTokenBtn')");
    frames(&mut game, &mut host, 5);
    check(&host, "naming a community");
    let requests = sent(&mut game, &mut host, PROMPT);
    let founded = |r: &ClientRequest| {
        matches!(r, ClientRequest::GuildCreate(m) if m.charter.guild_type == 7
            && m.charter.use_alternate_cost && m.charter.name.to_string_lossy() == "Our Place" && m.charter.master_rank_name.to_string_lossy() == "Leader")
    };
    assert!(requests.iter().any(founded), "{requests:?}");
}
