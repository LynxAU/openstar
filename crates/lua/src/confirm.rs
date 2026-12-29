//! The `ActionConfirmButton` window class: `Window:SetActionData(eType, data)` and what a click does.
//!
//! `SetActionData` (`FUN_140526610`) frees the button's previous action object (`+0x5c0`), stores the type
//! (`+0x5b8`), builds the action object for it (a switch over `GameLib.CodeEnumConfirmButtonType`, each type its
//! own vtable) and hands the Lua arguments to the object's `vtable+0x18`. A click runs the object's `vtable+0x08`. What
//! the first raises is an argument error of `SetActionData`, after which the button does nothing.
//!
//! - `SaveKeyBinding` (35, vtable `0x140b6ac40`): `FUN_140521a70` reads one record per entry of the table (the
//!   second argument) with `FUN_1406f4860`: `idAction`, then `arInputs[1..3]` each read like
//!   `GetInputKeyNameText`'s argument (`FUN_1406f46d0`: `eDevice`, and for a device other than 0 `nCode` and
//!   `eModifier`). The click is `FUN_1405212e0` ([`crate::unit::Units::save_key_bindings`]), which ends by firing
//!   the window event `KeyBindingSaved` on the button (`FUN_1400d4040`).
//!
//! - `DeleteItem` (3), `SalvageItem` (4) and `EquipItem` (5): the item's place as `GetInventoryId` gives it, for
//!   the last with an optional destination. The clicks (`FUN_140516160`, `FUN_1405156d0`, `FUN_140516320`) send
//!   0x0149, 0x015E or 0x0182 ([`crate::bag_window`]) and fire `DeleteItemRequested(iData)`,
//!   `SalvageItemRequested(iData)` or `EquipItemRequested(iData)` on the button. `SetActionData` answers whether the place
//!   is one ([`Place`]); a button without one does nothing.
//! - `LootItem` (6): a drop's id; `SetActionData` answers whether the drop is there (`FUN_1405169f0`). The click
//!   (`FUN_140516ae0`) sends 0x014F with `confirmed` ([`crate::loot`]) and fires `LootItemRequested(nLootId)` on the button.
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
//! - `MatchingGameRespondToPending` (21): whether to join. The click (`FUN_14051c7d0`), while a game is pending
//!   ([`crate::unit::Units::has_pending_game`]), sends 0x05C8 if the ready timer still runs
//!   ([`crate::unit::Units::respond_to_pending_game`]) and fires `MatchingGameRespondedToPending(bResponse)` on the button.
//! - `DecorColorShift` (38) and `PurchaseDecorColorShift` (39): a dye for a decor, and a dyed decor bought
//!   ([`crate::decor::DecorConfirm`]).
//!
//! The mail's, the marketplace's and the support ticket's buttons are in [`crate::market_confirm`], those of the taxi map,
//! the paths, the runes, the account's items, the communities and the rest in [`crate::feature_confirm`].
//!
//! **Not built**: `SavePrimalMatrix` (41). Its data (`FUN_1405239b0`) is the matrix window, of which `FUN_1406e6910` takes
//! the changed nodes; the click (`FUN_140523a60`) sends 0x0072, has the window play its saving effect and fires
//! `PrimalMatrixSaving`. The message's writer (`FUN_14008be20`) was not read, so nothing is sent and the button is told
//! nothing: the click is logged. The types 8 and 9 have no action object.
//!
//! **PROVISIONAL**: the button also signals `ButtonSignal` like a push button; whether the client's class does is not
//! traced. Of the stock forms only the trade window's `AcceptBtn` binds it, to a function its addon does not have.
//! `ForgetCostumeItem` answers whether the item can be forgotten (`FUN_1403b91d0`), and `CastSpellService` and
//! `WakeHereService` hand back their last argument, none of which is done here.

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

/// An item's place as a button is given it (`FUN_140515230`): `GetInventoryId`'s integer, or none.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place(Option<i64>);

impl Place {
    /// None for nil and a negative number.
    pub(crate) fn read(lua: &Lua, v: &Value) -> Place {
        let place = crate::costume::to_integer(lua, v);
        Place((!v.is_nil() && place >= 0).then_some(place & 0xffff))
    }

    /// The place, if it is one: of what is worn only the first 31 slots are.
    pub(crate) fn valid(self) -> Option<i64> {
        self.0.filter(|&place| place >> 8 != 0 || place < 0x1f)
    }
}

/// The argument error of `SetActionData` for the `i`th argument after the type (from 0).
pub(crate) fn bad_arg(i: usize, what: &str) -> mlua::Error {
    mlua::Error::runtime(format!("bad argument #{} to 'SetActionData' ({what})", i + 2))
}

/// Lua's truth of an argument.
pub(crate) fn truthy(v: &Value) -> bool {
    !matches!(v, Value::Nil | Value::Boolean(false))
}

/// A text argument, "" for what is none.
pub(crate) fn text_arg(lua: &Lua, v: &Value) -> mlua::Result<String> {
    Ok(lua.coerce_string(v.clone())?.map(|s| s.to_string_lossy()).unwrap_or_default())
}

/// What `SetActionData` stored on a button.
#[derive(Debug, Clone)]
pub(crate) enum ActionData {
    SaveKeyBinding(Vec<SavedBinding>),
    /// The item's place.
    DeleteItem(Place),
    /// The item's place.
    SalvageItem(Place),
    /// The item's place and where it goes (0 for wherever it fits).
    EquipItem(Place, i64),
    /// The drop.
    LootItem(i64),
    CommitTrade,
    CraftingAbandon,
    /// The item's place.
    UnlockCostumeItem(Place),
    /// The `Item2` id.
    ForgetCostumeItem(i64),
    /// The costume, if one was given, and whether Service Tokens pay for it.
    SaveCostumeChanges(Option<Box<Costume>>, bool),
    /// The costume window, if one was given, and whether Service Tokens pay for it.
    CommitCustomization(Option<(WindowId, bool)>),
    WakeHereService,
    /// A mail, marketplace or support ticket button.
    Market(crate::market_confirm::MarketAction),
    /// A button of [`crate::feature_confirm`].
    Feature(crate::feature_confirm::FeatureAction),
    /// A dyed decor.
    Decor(crate::decor::DecorConfirm),
    /// Whether to join the pending game.
    RespondToPendingGame(bool),
    /// A type not built yet.
    Other(i64),
}

/// `Window:SetActionData(eType, ...)`: what the button's action answers, `None` for one that answers nothing.
pub(crate) fn set_action_data(lua: &Lua, id: WindowId, kind: i64, args: MultiValue) -> mlua::Result<Option<bool>> {
    let ui = ui(lua)?;
    // The old action goes first, also when the new one's data is refused.
    ui.action_data.borrow_mut().remove(&id);
    let store = |action: ActionData, answer: Option<bool>| {
        ui.action_data.borrow_mut().insert(id, action);
        Ok(answer)
    };
    if let Some(action) = crate::market_confirm::read(lua, kind, &args)? {
        return store(ActionData::Market(action), None);
    }
    if let Some((action, answer)) = crate::feature_confirm::read(lua, kind, &args)? {
        return store(ActionData::Feature(action), answer);
    }
    if let Some(action) = crate::decor::DecorConfirm::read(lua, kind, &args)? {
        return store(ActionData::Decor(action), None);
    }
    let mut args = args.into_iter();
    let mut next = || args.next().unwrap_or(Value::Nil);
    let (data, more) = (next(), next());
    let int = |v: &Value| crate::costume::to_integer(lua, v);
    // What is no place at all is not answered.
    let place = Place::read(lua, &data);
    let is_place = place.0.map(|_| place.valid().is_some());
    let mut answer = None;
    let stored = match kind {
        CONFIRM_DELETE_ITEM | CONFIRM_SALVAGE_ITEM | CONFIRM_EQUIP_ITEM | CONFIRM_UNLOCK_COSTUME_ITEM => {
            answer = is_place;
            match kind {
                CONFIRM_DELETE_ITEM => ActionData::DeleteItem(place),
                CONFIRM_SALVAGE_ITEM => ActionData::SalvageItem(place),
                CONFIRM_EQUIP_ITEM => ActionData::EquipItem(place, int(&more)),
                _ => ActionData::UnlockCostumeItem(place),
            }
        }
        CONFIRM_LOOT_ITEM => {
            let drop = int(&data);
            answer = Some(units(lua).is_some_and(|u| u.loot_owner(drop as u32).is_some()));
            ActionData::LootItem(drop)
        }
        CONFIRM_COMMIT_TRADE => ActionData::CommitTrade,
        CONFIRM_CRAFTING_ABANDON => ActionData::CraftingAbandon,
        CONFIRM_FORGET_COSTUME_ITEM => ActionData::ForgetCostumeItem(int(&data)),
        CONFIRM_SAVE_COSTUME_CHANGES => {
            let costume = crate::costume::costume_of(&data).map(Box::new);
            answer = Some(costume.is_some());
            ActionData::SaveCostumeChanges(costume, truthy(&more))
        }
        CONFIRM_COMMIT_CUSTOMIZATION => {
            let what = crate::customize::commit_args(&data, &more);
            answer = Some(what.is_some());
            ActionData::CommitCustomization(what)
        }
        CONFIRM_WAKE_HERE_SERVICE => ActionData::WakeHereService,
        CONFIRM_MATCHING_GAME_RESPOND => ActionData::RespondToPendingGame(truthy(&data)),
        CONFIRM_SAVE_KEY_BINDING => ActionData::SaveKeyBinding(match data {
            Value::Table(t) => read_key_bindings(&t)?,
            _ => Vec::new(),
        }),
        other => ActionData::Other(other),
    };
    store(stored, answer)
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
        ActionData::DeleteItem(place) => {
            let Some(item) = place.valid() else { return Ok(()) };
            crate::bag_window::delete_confirmed(lua, item);
            ui.tree.borrow_mut().push_event("DeleteItemRequested", id, vec![EventArg::Int(item)]);
        }
        ActionData::SalvageItem(place) => {
            let Some(item) = place.valid() else { return Ok(()) };
            crate::bag_window::salvage_confirmed(lua, item);
            ui.tree.borrow_mut().push_event("SalvageItemRequested", id, vec![EventArg::Int(item)]);
        }
        ActionData::EquipItem(place, to) => {
            let Some(item) = place.valid() else { return Ok(()) };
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
        ActionData::UnlockCostumeItem(place) => {
            if let Some(item) = place.valid() {
                crate::costume::unlock_confirmed(lua, item);
            }
        }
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
        ActionData::Feature(action) => crate::feature_confirm::clicked(lua, id, action)?,
        ActionData::Decor(action) => {
            if units(lua).is_some_and(|u| u.decor_confirmed(action)) {
                ui.tree.borrow_mut().push_event("HousingColorShifted", id, Vec::new());
            }
        }
        ActionData::RespondToPendingGame(accept) => {
            if let Some(u) = units(lua).filter(|u| u.has_pending_game()) {
                u.respond_to_pending_game(accept);
                let args = vec![EventArg::Bool(accept)];
                ui.tree.borrow_mut().push_event("MatchingGameRespondedToPending", id, args);
            }
        }
        ActionData::Other(kind) => ui.warn_once(&format!("ActionConfirmButton type {kind}")),
    }
    Ok(())
}
