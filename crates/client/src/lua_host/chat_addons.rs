//! The stock chat log over the game data: an item that was looted is a link in its line, which opens the item's tooltip, and
//! goes into the input and out to the server as one.

use openstar_lua::openstar_ui::render::run_at;
use openstar_lua::openstar_ui::MouseButton;
use openstar_lua::ClientRequest;
use openstar_protocol::wire::{AnyMessage, ChatFormatBody, ItemAdd, ItemLocation, ItemRecord};

use super::progress_addons::{frames, run, world};
use super::LuaHost;

const ITEM: u32 = 81821;
const GUID: u64 = 71;
/// An `Item.CodeEnumItemUpdateReason` the loot channel tells of (`crates/lua/src/loot.rs`).
const LOOTED: u8 = 4;

/// Moves the mouse onto the first shown text whose element is called `node`.
fn move_to(host: &mut LuaHost, node: &str) -> bool {
    let mut tree = host.tree.borrow_mut();
    let mut res = host.res.borrow_mut();
    let shown: Vec<_> = tree.all_windows().into_iter().filter(|&id| tree.is_visible(id)).collect();
    let has_node = |r: &openstar_lua::openstar_ui::aml::Run| r.node.as_ref().is_some_and(|n| n.name == node);
    for id in shown {
        let Some(w) = tree.get(id).filter(|w| w.ml.iter().flatten().flat_map(|p| &p.runs).any(has_node)) else { continue };
        let r = w.client;
        for (x, y) in (0..r.height() as i32).flat_map(|y| (0..r.width() as i32).map(move |x| (x, y))) {
            let (x, y) = (r.left + x as f32 + 0.5, r.top + y as f32 + 0.5);
            if run_at(&mut res, w, x, y).is_some_and(|r| has_node(&r)) {
                tree.mouse_move(x, y);
                return true;
            }
        }
    }
    false
}

/// Needs game data: `OPENSTAR_DATA_PATH=<Patch> OPENSTAR_USER_DIR=<an empty folder> cargo test -p openstar-client --
/// --ignored stock_chat`.
#[test]
#[ignore]
fn stock_chat_links_a_looted_item() {
    let (mut game, mut host) = world();
    frames(&mut game, &mut host, 60);
    let item = ItemRecord {
        item_guid: GUID,
        item_id: ITEM,
        location: ItemLocation { location: 1, slot: 3 },
        stack_count: 1,
        durability: 1.0,
        ..Default::default()
    };
    game.units.apply(&AnyMessage::ItemAdd(ItemAdd { item, reason: LOOTED }));
    frames(&mut game, &mut host, 30);
    let link = "C = Apollo.GetAddon('ChatLog') local n = 0
        for _, l in pairs(C.tLinks) do if l.uItem then n = n + 1 Name = l.strText end end
        return n .. ' ' .. tostring(Name)";
    let name = run(&host, &format!("return '[' .. require('Item').GetDataFromId({ITEM}):GetName() .. ']'"));
    assert_eq!(run(&host, link), format!("1 {name}"));

    // The line shows it, and a click opens its tooltip.
    assert!(move_to(&mut host, "Link"), "the link is on screen");
    let click = |host: &mut LuaHost| {
        for down in [true, false] {
            host.tree.borrow_mut().mouse_button(MouseButton::Left, down);
        }
    };
    click(&mut host);
    frames(&mut game, &mut host, 5);
    let tooltips = "return tostring(#C.tWndItemLinkTooltips)";
    assert_eq!(run(&host, tooltips), "1");

    // Into the input, as a click with shift held or one in the bags has it, and out to the server as the item's guid.
    run(&host, "Event_FireGenericEvent('GenericEvent_LinkItemToChat', C.tLinks[1].uItem)
        Edit = C:HelperGetCurrentEditbox()");
    let links = "return Edit:GetText() .. ' ' .. #Edit:GetAllLinks()";
    assert_eq!(run(&host, links), format!("{name} 1"));
    game.units.drain_requests();
    host.tree.borrow_mut().key_down(openstar_lua::openstar_ui::Key::Enter);
    frames(&mut game, &mut host, 5);
    let requests = game.units.drain_requests();
    let of_item = |f: &openstar_protocol::wire::ChatFormat| matches!(&f.body, ChatFormatBody::ItemGuid(g) if g.item_guid == GUID);
    let sent = |r: &ClientRequest| matches!(r, ClientRequest::ChatSend(m) if m.text.formats.iter().any(of_item));
    assert!(requests.iter().any(sent), "{requests:?}");
}
