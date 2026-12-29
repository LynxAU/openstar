//! The `ActionConfirmButton` window class: `Window:SetActionData(eType, data)` and what a click does.
//!
//! `SetActionData` (`FUN_140526610`) frees the button's previous action object (`+0x5c0`), stores the type
//! (`+0x5b8`), builds the action object for it (a switch over `GameLib.CodeEnumConfirmButtonType`, each type its
//! own vtable) and hands the Lua arguments to the object's `vtable+0x18`. A click runs the object's `vtable+0x08`.
//!
//! Built so far:
//! - `SaveKeyBinding` (35, vtable `0x140b6ac40`): `FUN_140521a70` reads one record per entry of the table (the
//!   second argument) with `FUN_1406f4860`: `idAction`, then `arInputs[1..3]` each read like
//!   `GetInputKeyNameText`'s argument (`FUN_1406f46d0`: `eDevice`, and for a device other than 0 `nCode` and
//!   `eModifier`). The click is `FUN_1405212e0` ([`crate::unit::Units::save_key_bindings`]), which ends by firing
//!   the window event `KeyBindingSaved` on the button (`FUN_1400d4040`).
//!
//! - `DeleteItem` (3), `SalvageItem` (4) and `EquipItem` (5): the item's place as `GetInventoryId` gives it, for
//!   the last with an optional destination. The clicks (`FUN_140516160`, `FUN_1405156d0`, `FUN_140516320`) send
//!   0x0149, 0x015E or 0x0182 ([`crate::bag_window`]) and fire `DeleteItemRequested(iData)`,
//!   `SalvageItemRequested(iData)` or `EquipItemRequested(iData)` on the button.
//! - `LootItem` (6): a drop's id. The click (`FUN_140516ae0`) sends 0x014F with `confirmed` ([`crate::loot`]) and fires
//!   `LootItemRequested(nLootId)` on the button.
//! - `CraftingAbandon` (10), no data: the click (`FUN_14051ba60`) sends 0x084D for the current craft and fires
//!   `CraftingBotched` on the button.
//! - `UnlockCostumeItem` (28): the item's place. The click (`FUN_14051f440`) sends 0x090F and fires the event
//!   `CostumeUnlockResult` ([`crate::costume::unlock_confirmed`]).
//! - `ForgetCostumeItem` (29): the `Item2` id. The click (`FUN_14051fa40`) sends 0x038B and fires the event
//!   `CostumeForgetResult` ([`crate::costume::forget_confirmed`]).
//! - `SaveCostumeChanges` (30): a `Game.Costume` and whether to pay with Service Tokens. The click (`FUN_14051fe90`)
//!   sends 0x0255 and fires the event `CostumeSaveResult` ([`crate::costume::save_confirmed`]). **PROVISIONAL**: the
//!   costume is kept as it is when `SetActionData` is called (the stock addon calls it again after every change).
//! - `CommitCustomizationChanges` (31): a costume window and whether to pay with Service Tokens. The click
//!   (`FUN_140520280`) sends 0x0144 for what the window shows ([`crate::customize`]) and fires
//!   `CommitCustomizationChangesResult` on the button.
//! - `WakeHereService` (34), no data: the click (`FUN_140520f80`), when the account holds the Service Token price
//!   and the player has a unit, sends 0x015A with type 0x40 ([`crate::unit::Units::resurrect_with_service_tokens`])
//!   and fires `WakeHereServiceTokenCompleted` on the button.
//!
//! - `MatchingGameRespondToPending` (21): whether to join. The click sends 0x05C8
//!   ([`crate::unit::Units::respond_to_pending_game`]) and fires `MatchingGameRespondedToPending(bResponse)` on the button.
//!   **PROVISIONAL**: the click's function was not read; the event and its argument are the stock MatchMaker's.
//! - `DecorColorShift` (38) and `PurchaseDecorColorShift` (39): a dye for a decor, and a dyed decor bought
//!   ([`crate::decor::DecorConfirm`]).
//!
//! The mail's, the marketplace's and the support ticket's buttons are in [`crate::market_confirm`].
//!
//! Every other type is stored and its click logged, unbuilt. PROVISIONAL: the button also signals `ButtonSignal`
//! like a push button; whether the client's class does is not traced (the stock forms bind none on it).

use mlua::{Lua, MultiValue, Table, Value};
use openstar_ui::{EventArg, WindowId};

use crate::costume::Costume;
use crate::keybinding::{Key, SavedBinding, SAVED_SLOTS};
use crate::unit::{units, ClientRequest};
use crate::window::ui;

/// `GameLib.CodeEnumConfirmButtonType.SaveKeyBinding`.
pub const CONFIRM_SAVE_KEY_BINDING: i64 = 35;
/// `CodeEnumConfirmButtonType.CommitTrade`.
const CONFIRM_COMMIT_TRADE: i64 = 2;
/// `CodeEnumConfirmButtonType.DeleteItem`, `SalvageItem` and `EquipItem`.
const CONFIRM_DELETE_ITEM: i64 = 3;
const CONFIRM_SALVAGE_ITEM: i64 = 4;
const CONFIRM_EQUIP_ITEM: i64 = 5;
/// `CodeEnumConfirmButtonType.LootItem`.
const CONFIRM_LOOT_ITEM: i64 = 6;
/// `CodeEnumConfirmButtonType.CraftingAbandon`.
const CONFIRM_CRAFTING_ABANDON: i64 = 10;
/// `CodeEnumConfirmButtonType.UnlockCostumeItem`.
const CONFIRM_UNLOCK_COSTUME_ITEM: i64 = 28;
/// `CodeEnumConfirmButtonType.ForgetCostumeItem`.
const CONFIRM_FORGET_COSTUME_ITEM: i64 = 29;
/// `CodeEnumConfirmButtonType.SaveCostumeChanges`.
const CONFIRM_SAVE_COSTUME_CHANGES: i64 = 30;
/// `CodeEnumConfirmButtonType.CommitCustomizationChanges`.
const CONFIRM_COMMIT_CUSTOMIZATION: i64 = 31;
/// `CodeEnumConfirmButtonType.WakeHereService`.
const CONFIRM_WAKE_HERE_SERVICE: i64 = 34;

/// `CodeEnumConfirmButtonType.MatchingGameRespondToPending`.
const CONFIRM_MATCHING_GAME_RESPOND: i64 = 21;

/// What `SetActionData` stored on a button.
#[derive(Debug, Clone)]
pub(crate) enum ActionData {
    SaveKeyBinding(Vec<SavedBinding>),
    /// The item's place.
    DeleteItem(i64),
    /// The item's place.
    SalvageItem(i64),
    /// The item's place and where it goes (0 for wherever it fits).
    EquipItem(i64, i64),
    /// The drop.
    LootItem(i64),
    CommitTrade,
    CraftingAbandon,
    /// The item's place.
    UnlockCostumeItem(i64),
    /// The `Item2` id.
    ForgetCostumeItem(i64),
    /// The costume, if one was given, and whether Service Tokens pay for it.
    SaveCostumeChanges(Option<Box<Costume>>, bool),
    /// The costume window, if one was given, and whether Service Tokens pay for it.
    CommitCustomization(Option<(WindowId, bool)>),
    WakeHereService,
    /// A mail, marketplace or support ticket button.
    Market(crate::market_confirm::MarketAction),
    /// A dyed decor.
    Decor(crate::decor::DecorConfirm),
    /// Whether to join the pending game.
    RespondToPendingGame(bool),
    /// A type not built yet.
    Other(i64),
}

/// `Window:SetActionData(eType, ...)`.
pub(crate) fn set_action_data(lua: &Lua, id: WindowId, kind: i64, args: MultiValue) -> mlua::Result<()> {
    if let Some(action) = crate::market_confirm::read(lua, kind, &args)? {
        ui(lua)?.action_data.borrow_mut().insert(id, ActionData::Market(action));
        return Ok(());
    }
    if let Some(action) = crate::decor::DecorConfirm::read(kind, &args) {
        ui(lua)?.action_data.borrow_mut().insert(id, ActionData::Decor(action));
        return Ok(());
    }
    let mut args = args.into_iter();
    let mut next = || args.next().unwrap_or(Value::Nil);
    let (data, more) = (next(), next());
    let place = |v: &Value| crate::costume::to_integer(lua, v);
    let stored = match kind {
        CONFIRM_DELETE_ITEM => ActionData::DeleteItem(place(&data)),
        CONFIRM_SALVAGE_ITEM => ActionData::SalvageItem(place(&data)),
        CONFIRM_EQUIP_ITEM => ActionData::EquipItem(place(&data), place(&more)),
        CONFIRM_LOOT_ITEM => ActionData::LootItem(place(&data)),
        CONFIRM_COMMIT_TRADE => ActionData::CommitTrade,
        CONFIRM_CRAFTING_ABANDON => ActionData::CraftingAbandon,
        CONFIRM_UNLOCK_COSTUME_ITEM => ActionData::UnlockCostumeItem(place(&data)),
        CONFIRM_FORGET_COSTUME_ITEM => ActionData::ForgetCostumeItem(place(&data)),
        CONFIRM_SAVE_COSTUME_CHANGES => {
            let tokens = !matches!(more, Value::Nil | Value::Boolean(false));
            ActionData::SaveCostumeChanges(crate::costume::costume_of(&data).map(Box::new), tokens)
        }
        CONFIRM_COMMIT_CUSTOMIZATION => ActionData::CommitCustomization(crate::customize::commit_args(&data, &more)),
        CONFIRM_WAKE_HERE_SERVICE => ActionData::WakeHereService,
        CONFIRM_MATCHING_GAME_RESPOND => {
            ActionData::RespondToPendingGame(!matches!(data, Value::Nil | Value::Boolean(false)))
        }
        CONFIRM_SAVE_KEY_BINDING => ActionData::SaveKeyBinding(match data {
            Value::Table(t) => read_key_bindings(&t)?,
            _ => Vec::new(),
        }),
        other => ActionData::Other(other),
    };
    ui(lua)?.action_data.borrow_mut().insert(id, stored);
    Ok(())
}

/// `FUN_140521a70`: the records of `arKeyBindings`. PROVISIONAL: the client reads as many entries as the input
/// manager's list holds (`vtable+0x140`); the table's sequence is read here.
fn read_key_bindings(t: &Table) -> mlua::Result<Vec<SavedBinding>> {
    let mut out = Vec::new();
    for entry in t.sequence_values::<Table>() {
        let entry = entry?;
        let mut keys = [Key::default(); SAVED_SLOTS];
        if let Some(inputs) = entry.get::<Option<Table>>("arInputs")? {
            for (i, k) in keys.iter_mut().enumerate() {
                if let Some(input) = inputs.get::<Option<Table>>(i + 1)? {
                    *k = read_input(&input)?;
                }
            }
        }
        out.push(SavedBinding { action_id: int(&entry, "idAction")?, keys });
    }
    Ok(out)
}

/// `FUN_1406f46d0`: one input key table.
fn read_input(t: &Table) -> mlua::Result<Key> {
    let device = int(t, "eDevice")?;
    Ok(match device {
        0 => Key::default(),
        _ => Key { device, code: int(t, "nCode")?, modifiers: int(t, "eModifier")? },
    })
}

/// A number field as the client's 32-bit value; missing fields read as 0.
fn int(t: &Table, k: &str) -> mlua::Result<u32> {
    Ok(t.get::<Option<f64>>(k)?.map_or(0, |v| v as i64 as u32))
}

/// A click on `id`: runs its action if `SetActionData` gave it one.
pub(crate) fn clicked(lua: &Lua, id: WindowId) -> mlua::Result<()> {
    let ui = ui(lua)?;
    let Some(data) = ui.action_data.borrow().get(&id).cloned() else { return Ok(()) };
    match data {
        ActionData::SaveKeyBinding(records) => {
            if let Some(u) = units(lua) {
                u.save_key_bindings(&records);
            }
            ui.tree.borrow_mut().push_event("KeyBindingSaved", id, Vec::new());
        }
        ActionData::DeleteItem(item) => {
            crate::bag_window::delete_confirmed(lua, item);
            ui.tree.borrow_mut().push_event("DeleteItemRequested", id, vec![EventArg::Int(item)]);
        }
        ActionData::SalvageItem(item) => {
            crate::bag_window::salvage_confirmed(lua, item);
            ui.tree.borrow_mut().push_event("SalvageItemRequested", id, vec![EventArg::Int(item)]);
        }
        ActionData::EquipItem(item, to) => {
            crate::bag_window::equip_confirmed(lua, item, to);
            ui.tree.borrow_mut().push_event("EquipItemRequested", id, vec![EventArg::Int(item)]);
        }
        ActionData::LootItem(drop) => {
            if units(lua).is_some_and(|u| u.request_loot(drop as u32, true)) {
                ui.tree.borrow_mut().push_event("LootItemRequested", id, vec![EventArg::Int(drop)]);
            }
        }
        ActionData::CommitTrade => {
            if let Some(u) = units(lua) {
                u.commit_trade(true);
            }
        }
        ActionData::CraftingAbandon => {
            if units(lua).is_some_and(|u| u.abandon_craft()) {
                ui.tree.borrow_mut().push_event("CraftingBotched", id, Vec::new());
            }
        }
        ActionData::UnlockCostumeItem(item) => crate::costume::unlock_confirmed(lua, item),
        ActionData::ForgetCostumeItem(item) => crate::costume::forget_confirmed(lua, item),
        ActionData::SaveCostumeChanges(costume, tokens) => {
            if let Some(c) = costume {
                crate::costume::save_confirmed(lua, &c, tokens);
            }
        }
        ActionData::CommitCustomization(what) => {
            if let Some((window, tokens)) = what {
                if crate::customize::commit(lua, window, tokens)? {
                    ui.tree.borrow_mut().push_event("CommitCustomizationChangesResult", id, Vec::new());
                }
            }
        }
        ActionData::WakeHereService => {
            if let Some((u, request)) = units(lua).and_then(|u| u.resurrect_with_service_tokens().map(|r| (u, r))) {
                u.push_request(ClientRequest::Resurrect(request));
                ui.tree.borrow_mut().push_event("WakeHereServiceTokenCompleted", id, Vec::new());
            }
        }
        ActionData::Market(action) => crate::market_confirm::clicked(lua, id, action)?,
        ActionData::Decor(action) => {
            if units(lua).is_some_and(|u| u.decor_confirmed(action)) {
                ui.tree.borrow_mut().push_event("HousingColorShifted", id, Vec::new());
            }
        }
        ActionData::RespondToPendingGame(accept) => {
            if units(lua).is_some_and(|u| u.respond_to_pending_game(accept)) {
                let args = vec![EventArg::Bool(accept)];
                ui.tree.borrow_mut().push_event("MatchingGameRespondedToPending", id, args);
            }
        }
        ActionData::Other(kind) => ui.warn_once(&format!("ActionConfirmButton type {kind}")),
    }
    Ok(())
}
