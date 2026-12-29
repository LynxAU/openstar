//! The confirm buttons ([`crate::confirm`]) of the taxi map, the paths, the runes, the account's items, the essence
//! exchange, the communities, the player reports, the generic maps and the Eldan Forge, and the one that copies a text.
//! Each click sends through the module of its feature and fires a window event on the button.
//!
//! - `EldanForge` (7): four items' places (`FUN_140515a40`). The click (`FUN_140515fe0`) sends 0x059F and fires
//!   `EldanForgeRequested(iData1, iData2, iData3, iData4)` ([`crate::bag_window`]). No stock addon has such a button.
//! - `AccountClaimItem` (14) and `AccountGiftItemReturn` (17): a pending group's index, from 1 (`FUN_1405188d0`; an
//!   argument error without that group, and for the second for one with an item nobody gave). The clicks (`FUN_140518b70`, `FUN_140519440`) send 0x0233 or 0x07C6 and fire
//!   `AccountPendingItemsClaimed` or `AccountPendingItemsReturned`.
//! - `AccountTakeItem` (15): a bound item's index, from 1 (`FUN_140519030`; an argument error for one that may not be
//!   taken). The click (`FUN_140518be0`) sends 0x0839 and fires `AccountPendingItemTook`.
//! - `AccountGiftItem` (16): a pending group's index and, as the third, the `nId` of a friend or an account friend
//!   (`FUN_1405192e0`; an error for neither, and the argument error for a group with an item that may not be given on). The click (`FUN_140519260`) sends 0x03F2 or 0x03F1 and fires
//!   `AccountPendingItemsGifted`.
//! - `AccountCreddRedeem` (19), no data, an argument error without a C.R.E.D.D. (`0x14051b9e0`): the click
//!   (`FUN_14051b690`) sends 0x0770 and fires `AccountCREDDRedeemed`.
//! - `CopyToClipboard` (20): a text (`FUN_14051b4f0`; an argument error for an empty one), which the click
//!   (`FUN_14051b300`) puts on the clipboard ([`Units::set_clipboard`](crate::unit::Units)); it fires
//!   `StringCopiedToClipboard`.
//! - `GenericMapNodeChoose` (22): a `Game.GenericMapNode` (`FUN_14051d200`). The click (`FUN_14051cec0`) sends 0x0754 and
//!   fires `GenericMapNodeChosen`.
//! - `ReportPlayer` (23): a `Game.IncidentReport` or nil (`FUN_14051cdc0`). The click (`FUN_14051c9d0`) sends 0x06C5 the
//!   first time for that report, and fires `ReportPlayerComplete` always.
//! - `RuneSlotReroll` (25), `RuneSlotAdd` (26) and `RuneSlotClear` (27): one of the player's items (an argument error for
//!   any other), then `nSlot[, eRuneType]`, `eRuneType` or `nSlot, bSaveRune, bServiceTokens`, the slot from 1
//!   (`FUN_14051e420`, `FUN_14051f300`, `FUN_14051ebd0`). A type but the six elements is 0, one at random; the stock addon
//!   gives `RuneSlotAdd` the slot there, and so an item's seventh and eighth slot ask for an element. The clicks
//!   (`FUN_14051dc00`, `FUN_14051ed80`, `FUN_14051e580`) send 0x085C, 0x0859 and 0x085A ([`crate::runecrafting`]) and fire
//!   `RuneSlotRerolled(nSlot, eRuneType)`, `RuneSlotAdded(eRuneType)` and `RuneSlotCleared(nSlot, bSaveRune,
//!   bServiceTokens)`, their slots from 0.
//! - `RapidTransport` (32): a `TaxiNode` id (`FUN_140520660`). The click (`FUN_140520710`) sends 0x0141 ([`crate::taxi`])
//!   and fires `RapidTransportResult(idNode, eResult)`, whatever came of it.
//! - `UnlockPath` (36) and `ChangePath` (37): a path (`FUN_140521d80`, `FUN_140522130`). A change made while the swap
//!   cooldown runs, when `SetActionData` is called, is paid for with Service Tokens. The clicks (`FUN_140521e00`,
//!   `FUN_1405221c0`) send 0x06BD and 0x06B2 ([`crate::path`]) and fire `PathUnlockResult(eResult)` and
//!   `PathChangeResult(eResult)` whatever came of it. The events of the server's answers have the same names, but go to
//!   the addons, not to the button.
//! - `ResourceConversion` (40): a conversion and how many times (`FUN_140523050`; argument errors for one that is not
//!   there or needs a creature, and for 0 times). The click (`FUN_1405231a0`) sends 0x00D7
//!   ([`crate::resource_conversion`]) and fires `ResourceConversioning`.
//! - `PurchaseCommunity` (42) and `RenameCommunity` (43): a name and whether the other price is paid (`FUN_140524020`).
//!   The first's click (`FUN_140524160`) sends 0x0481 ([`crate::guild`]) and fires nothing; the second's
//!   (`FUN_140524710`) sends 0x0788 ([`crate::housing`]) and fires `CommunityRenameResult(eResult)` whatever came of it.
//!
//! - `SavePrimalMatrix` (41): a `MatrixWindow` (`FUN_1405239b0`), whose ranks that are not saved are taken then. The click
//!   (`FUN_140523a60`), when there are any, sends 0x0072 ([`crate::primal_matrix`]) and fires `PrimalMatrixSaving`; they are
//!   gone after it.
//!
//! The buttons of the account's groups and items do nothing on a second click: the index they had is gone.
//!
//! `SetActionData` asks each item of a pending group whether it may be given or returned (the action's `vtable+0x50`,
//! `0x1405191f0` and `0x1405193f0`); any may be claimed. **PROVISIONAL**: that the account's requests are not for the Chinese
//! client (`DAT_140c635f0 + 0x1708`) is taken as given.

use mlua::{Lua, MultiValue, Value};
use openstar_ui::{EventArg, WindowId};

use crate::confirm::{bad_arg, text_arg, truthy, Place};
use crate::incident_report::LuaIncidentReport;
use crate::map_overlay::LuaGenericMapNode;
use crate::unit::{units, ClientRequest, Units};
use crate::window::{ui, wnd_arg};

/// `GameLib.CodeEnumConfirmButtonType`.
const ELDAN_FORGE: i64 = 7;
const ACCOUNT_CLAIM: i64 = 14;
const ACCOUNT_TAKE: i64 = 15;
const ACCOUNT_GIFT: i64 = 16;
const ACCOUNT_RETURN: i64 = 17;
const CREDD_REDEEM: i64 = 19;
const COPY_TO_CLIPBOARD: i64 = 20;
const GENERIC_MAP_NODE: i64 = 22;
const REPORT_PLAYER: i64 = 23;
const RUNE_SLOT_REROLL: i64 = 25;
const RUNE_SLOT_ADD: i64 = 26;
const RUNE_SLOT_CLEAR: i64 = 27;
const RAPID_TRANSPORT: i64 = 32;
const UNLOCK_PATH: i64 = 36;
const CHANGE_PATH: i64 = 37;
const RESOURCE_CONVERSION: i64 = 40;
const SAVE_PRIMAL_MATRIX: i64 = 41;
const PURCHASE_COMMUNITY: i64 = 42;
const RENAME_COMMUNITY: i64 = 43;

/// What one of these buttons was given.
#[derive(Debug, Clone)]
pub(crate) enum FeatureAction {
    /// The four items' places, `None` when one was no place.
    EldanForge(Option<[i64; 4]>),
    /// The group's index, from 1.
    Claim(usize),
    /// The bound item's index, from 1.
    Take(usize),
    /// The group's index, the friend's id and whether it is an account friend's.
    Gift(usize, u32, bool),
    /// The group's index, from 1.
    Return(usize),
    RedeemCredd,
    Copy(String),
    /// The `GenericMapNode` id.
    MapNode(u32),
    Report(Option<LuaIncidentReport>),
    /// The item's guid, the slot from 0 and the element, 0 for any.
    RuneReroll(u64, u32, u8),
    /// The item's guid and the element, 0 for any.
    RuneAdd(u64, u8),
    /// The item's guid, the slot from 0, whether the rune is kept and whether Service Tokens pay.
    RuneClear(u64, u32, bool, bool),
    /// The `TaxiNode` id.
    RapidTransport(u32),
    UnlockPath(i64),
    /// The path, and whether the swap cooldown is paid for.
    ChangePath(i64, bool),
    /// The conversion and how many times.
    Convert(u32, u32),
    /// The nodes with ranks that are not saved, and how many each.
    SaveMatrix(Vec<(u32, u8)>),
    /// The name, and whether the other price is paid.
    PurchaseCommunity(String, bool),
    RenameCommunity(String, bool),
}

/// `SetActionData`'s arguments after the type, with what it answers if anything; `None` for a type that is not one of
/// these.
pub(crate) fn read(lua: &Lua, kind: i64, args: &MultiValue) -> mlua::Result<Option<(FeatureAction, Option<bool>)>> {
    let arg = |i: usize| args.get(i).unwrap_or(&Value::Nil);
    let int = |i: usize| crate::costume::to_integer(lua, arg(i));
    // An index from 1; anything below is past every list's end.
    let index = |i: usize| usize::try_from(int(i)).unwrap_or(0);
    let world = || crate::gamelib::game_info(lua).map_or(0, |i| i.world_id.get());
    let group = |passes: fn(&Units, usize) -> bool| match units(lua).is_some_and(|u| passes(&u, index(0))) {
        true => Ok(index(0)),
        false => Err(bad_arg(0, "must be a valid pending account item group")),
    };
    // FUN_14040f320: the six elements, not `Fusion`.
    let element = |i: usize| u8::try_from(int(i)).ok().filter(|e| (7..=12).contains(e)).unwrap_or(0);
    let item = || crate::item::instance_of(lua, arg(0)).map(|i| i.guid).ok_or_else(|| bad_arg(0, "must be a valid item"));
    let slot = || (int(1) as u32).wrapping_sub(1);
    let action = match kind {
        ELDAN_FORGE => {
            let places: Vec<i64> = (0..4).map_while(|i| Place::read(lua, arg(i)).valid()).collect();
            let places = <[i64; 4]>::try_from(places).ok();
            let can = places.is_some_and(|p| crate::bag_window::can_forge(lua, p));
            return Ok(Some((FeatureAction::EldanForge(places), Some(can))));
        }
        ACCOUNT_CLAIM => FeatureAction::Claim(group(Units::has_pending_group)?),
        ACCOUNT_RETURN => FeatureAction::Return(group(Units::may_return_group)?),
        ACCOUNT_TAKE => match units(lua).is_some_and(|u| u.may_take_account_item(index(0))) {
            true => FeatureAction::Take(index(0)),
            false => return Err(bad_arg(0, "must be a valid account item")),
        },
        ACCOUNT_GIFT => {
            let friend = int(2) as u32;
            let (character, account) = units(lua).map_or((false, false), |u| {
                let f = u.friendships.borrow();
                (f.friend(friend).is_some(), f.account(friend).is_some())
            });
            if !character && !account {
                return Err(mlua::Error::runtime("must be valid friend"));
            }
            FeatureAction::Gift(group(Units::may_gift_group)?, friend, account)
        }
        CREDD_REDEEM if units(lua).is_some_and(|u| u.has_credd()) => FeatureAction::RedeemCredd,
        CREDD_REDEEM => return Err(bad_arg(0, "must be at least 1 C.R.E.D.D. to redeem")),
        COPY_TO_CLIPBOARD => match text_arg(lua, arg(0))? {
            text if text.is_empty() => return Err(bad_arg(0, "can not copy an empty string")),
            text => FeatureAction::Copy(text),
        },
        GENERIC_MAP_NODE => match arg(0) {
            Value::UserData(ud) if ud.is::<LuaGenericMapNode>() => {
                FeatureAction::MapNode(ud.borrow::<LuaGenericMapNode>()?.0)
            }
            _ => return Err(bad_arg(0, "Game.GenericMapNode expected")),
        },
        REPORT_PLAYER => FeatureAction::Report(match arg(0) {
            Value::Nil => None,
            Value::UserData(ud) if ud.is::<LuaIncidentReport>() => Some(ud.borrow::<LuaIncidentReport>()?.clone()),
            _ => return Err(bad_arg(0, "Game.IncidentReport expected")),
        }),
        RUNE_SLOT_REROLL => FeatureAction::RuneReroll(item()?, slot(), element(2)),
        RUNE_SLOT_ADD => FeatureAction::RuneAdd(item()?, element(1)),
        RUNE_SLOT_CLEAR => FeatureAction::RuneClear(item()?, slot(), truthy(arg(2)), truthy(arg(3))),
        RAPID_TRANSPORT => {
            let node = int(0) as u32;
            let allowed = units(lua).is_some_and(|u| u.rapid_transport_allowed(node, world()));
            return Ok(Some((FeatureAction::RapidTransport(node), Some(allowed))));
        }
        UNLOCK_PATH => FeatureAction::UnlockPath(int(0)),
        CHANGE_PATH => {
            let cooldown = units(lua).and_then(|u| u.paths().map(|p| u.path_change_cooldown(&p))).unwrap_or(0);
            FeatureAction::ChangePath(int(0), cooldown != 0)
        }
        RESOURCE_CONVERSION => {
            let (id, times) = (int(0) as u32, int(1) as u32);
            let refused = units(lua).map_or(Some("Must be a valid conversion"), |u| u.exchange_refused(id));
            if let Some(why) = refused {
                return Err(bad_arg(0, why));
            }
            if times == 0 {
                return Err(bad_arg(1, "Must be non zero amount"));
            }
            FeatureAction::Convert(id, times)
        }
        SAVE_PRIMAL_MATRIX => {
            let changes = match wnd_arg(arg(0)) {
                Some(window) => crate::primal_matrix::graph(lua, window, |m| m.changes())?,
                None => None,
            };
            FeatureAction::SaveMatrix(changes.ok_or_else(|| bad_arg(0, "MatrixWindow expected"))?)
        }
        PURCHASE_COMMUNITY => FeatureAction::PurchaseCommunity(text_arg(lua, arg(0))?, truthy(arg(1))),
        RENAME_COMMUNITY => FeatureAction::RenameCommunity(text_arg(lua, arg(0))?, truthy(arg(1))),
        _ => return Ok(None),
    };
    Ok(Some((action, None)))
}

/// A click: sends the request, then fires the button's window event.
pub(crate) fn clicked(lua: &Lua, id: WindowId, action: FeatureAction) -> mlua::Result<()> {
    let Some(u) = units(lua) else { return Ok(()) };
    let ui = ui(lua)?;
    let fire = |name: &str, args: Vec<EventArg>| ui.tree.borrow_mut().push_event(name, id, args);
    let int = |v: u32| EventArg::Int(v.into());
    // The index of a group or an item goes with the click.
    let spent = || ui.action_data.borrow_mut().remove(&id);
    match action {
        FeatureAction::EldanForge(Some(places)) => {
            if crate::bag_window::forge_confirmed(lua, places) {
                fire("EldanForgeRequested", places.map(EventArg::Int).to_vec());
            }
        }
        FeatureAction::EldanForge(None) => {}
        FeatureAction::Claim(group) if u.has_pending_group(group) => {
            u.claim_pending_group(group);
            spent();
            fire("AccountPendingItemsClaimed", Vec::new());
        }
        FeatureAction::Return(group) if u.has_pending_group(group) => {
            u.return_pending_group(group);
            spent();
            fire("AccountPendingItemsReturned", Vec::new());
        }
        FeatureAction::Gift(group, friend, account) if u.has_pending_group(group) => {
            match account {
                true => u.send_group_to_account(group, friend),
                false => u.gift_pending_to_character(group, friend),
            }
            spent();
            fire("AccountPendingItemsGifted", Vec::new());
        }
        FeatureAction::Claim(_) | FeatureAction::Return(_) | FeatureAction::Gift(..) => {}
        FeatureAction::Take(index) => {
            if u.take_account_item(index) {
                spent();
                fire("AccountPendingItemTook", Vec::new());
            }
        }
        FeatureAction::RedeemCredd => {
            if u.has_credd() {
                u.redeem_credd();
                fire("AccountCREDDRedeemed", Vec::new());
            }
        }
        FeatureAction::Copy(text) => {
            u.set_clipboard(text);
            fire("StringCopiedToClipboard", Vec::new());
        }
        FeatureAction::MapNode(0) => {}
        FeatureAction::MapNode(node) => {
            let request = openstar_wire::GenericMapNodeSelect { node_id: node as u16 };
            u.push_request(ClientRequest::GenericMapNodeSelect(request));
            fire("GenericMapNodeChosen", Vec::new());
        }
        FeatureAction::Report(report) => {
            if let Some(report) = &report {
                u.send_report(report);
            }
            fire("ReportPlayerComplete", Vec::new());
        }
        FeatureAction::RuneReroll(item, slot, element) => {
            if u.reroll_rune_slot(item, slot, element) {
                fire("RuneSlotRerolled", vec![int(slot), int(element.into())]);
            }
        }
        FeatureAction::RuneAdd(item, element) => {
            if u.add_rune_slot(item, element) {
                fire("RuneSlotAdded", vec![int(element.into())]);
            }
        }
        FeatureAction::RuneClear(item, slot, save, tokens) => {
            if u.clear_rune_slot(item, slot, save, tokens) {
                fire("RuneSlotCleared", vec![int(slot), EventArg::Bool(save), EventArg::Bool(tokens)]);
            }
        }
        FeatureAction::RapidTransport(node) => {
            let world = crate::gamelib::game_info(lua).map_or(0, |i| i.world_id.get());
            let result = u.rapid_transport(node, world);
            fire("RapidTransportResult", vec![int(node), int(result.into())]);
        }
        FeatureAction::UnlockPath(path) => {
            let result = u.request_path_unlock(path);
            fire("PathUnlockResult", vec![int(result.into())]);
        }
        FeatureAction::ChangePath(path, bypass) => {
            let result = u.request_path_change(path, bypass);
            fire("PathChangeResult", vec![int(result.into())]);
        }
        FeatureAction::Convert(conversion, times) => {
            if u.exchange_resource(conversion, times) {
                fire("ResourceConversioning", Vec::new());
            }
        }
        FeatureAction::SaveMatrix(changes) => {
            if !changes.is_empty() {
                u.save_matrix(changes);
                spent();
                fire("PrimalMatrixSaving", Vec::new());
            }
        }
        FeatureAction::PurchaseCommunity(name, alternate) => crate::guild::purchase_community(lua, &name, alternate),
        FeatureAction::RenameCommunity(name, alternate) => {
            let result = crate::housing::rename_community(lua, &name, alternate);
            fire("CommunityRenameResult", vec![EventArg::Int(result)]);
        }
    }
    Ok(())
}
