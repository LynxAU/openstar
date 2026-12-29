//! `HousingLib` (preloaded, `FUN_140737da0`): the edit mode, control mode, dyes, decor lists and plug items, the
//! neighbor list and the community requests. The residences, their plots and their decor are in [`crate::residence`].
//!
//! The housing manager finds the current residence with `FUN_1405b1510` ([`Units::current_residence`]); what each native
//! gives without one is below.
//! - `SetEditMode(bEdit)` (`FUN_140736a50`): when `bEdit` differs from the edit flag at `*DAT_140c659f0`
//!   (`IsInEditMode`, `0x140736ad0`), calls `FUN_1404b59b0`, which stores it, sends 0x053C for a residence the player may
//!   edit and fires `HousingEditModeChanged` with the new flag (format `"b"`, `DAT_1409ec214`), with or without a residence
//!   and whether or not the player may edit it.
//! - `GetControlMode()` (`FUN_140736cb0`): 1 with no residence or one whose `+0xc0` is 4, else `DAT_140c659f0 + 0xd4`.
//! - `SetControlMode(eMode)` (`FUN_140736d30`): with a residence whose `+0xc0` is not 4, stores the mode (a number,
//!   else 0) at `DAT_140c659f8 + 0xd4`; nothing otherwise.
//! - `GetDecorColorOptions()` (`FUN_1407324b0`): a list with one `{ id, strName, strPreviewSwatch }` per id in the dye set at
//!   `DAT_140c659f8 + 0xe8` that has a `ColorShift.tbl` row. That set holds every row of the table, by id, outside a
//!   residence too (checked against the real client on 2026-12-29).
//!
//! - 0x010E HousingIdentifiers (`FUN_1403cd6d0`) stores the owned residence id (`world + 0x7508`), fires
//!   `HousingBasicsUpdated`, and `HousingPrivacyUpdated` when the privacy flags' bit 0x1 changes
//!   (`spec/protocol/0x010E-HousingIdentifiers.md`); `IsResidenceOwner()` (`0x140731aa0`) is whether that id is
//!   not 0.
//!
//! - `RefreshUI()` (`FUN_140733330`): see [`Units::refresh_housing_ui`].
//! - `GetPlot(n)` (`FUN_140736270`): the current residence's plot `n`; no value at all without a residence.
//! - `RequestVendorList()` (`FUN_1407363b0`): sends 0x0525 for the current residence (`+0x08` / `+0x10`); none
//!   without one.
//! - `GetResidence()` (`FUN_140736230`): the current residence (`FUN_1405b1510`) as a `Residence` object
//!   (`FUN_1404339c0`); with none it returns no value at all. `GetResidenceCount()` (`0x140731cf0`) counts the listed ones.
//!
//! - `IsHousingWorld()` (`FUN_140731a20`): whether the current world's `World.tbl` type is 2, 5 or 7 (mask 0xa4);
//!   false with no row.
//!
//! - `IsOnMyResidence()` (`FUN_140731ad0`): whether the current residence's owner (`+0x20`) is the player
//!   (`DAT_140c635f0 + 0x16a0`); false with no residence.
//!
//! - `IsOnMyCommunity()` (`0x140731b30`): whether a listed residence of type 5 belongs to the player's community
//!   (guild type 7).
//!
//! - `GetDecorColorInfo(id)` (`FUN_140732910`) and `GetDecorColorPrice(id[, bServiceTokens])` (`FUN_140732b20` ->
//!   `FUN_1404b8680`) read `ColorShift.tbl` and `GameFormula` 0x941.
//! - The remodel lists: the sky, music, ground and interior wallpaper lists (`FUN_140734670`) are the
//!   `HousingWallpaperInfo.tbl` rows with `flags` 0x40, 0x100, 0x200 or the interior option's, but not row 5, each
//!   built by [`wallpaper_entry`] with its place in the list as `eType`; the exterior wallpapers (`FUN_140734a10`) those
//!   with flag 2, for a house whose `HousingResidenceInfo` row has a default one. Without a residence they return no
//!   value at all. The roof, entry and door lists are the decor list (`FUN_140734230`) for the hook type of the house's
//!   default one, 0x3f without. **PROVISIONAL**: the client reads the exterior wallpapers from a list of ids
//!   (`residence + 0xd0`) whose filler is not traced.
//! - `GetWarplotMaintenanceCost()` / `GetWarplotValue()` (`FUN_140737060` / `FUN_140736de0`): the sums over the warplot's
//!   plugs of `HousingWarplotPlugInfo.maintenanceCost`, or of their war coin costs with those of its decor; 0 without one.
//! - `GetPlugItem(id)` (`FUN_140736310` -> `FUN_1406a6c80`): a `HousingPlugItem.tbl` row with its costs, repairs,
//!   prerequisites and warplot info.
//! - `GetDecorCatalogList(filter)` (`FUN_140735880`): the decor list for hook types 0xc, 0x36 and 0x16 in one
//!   table (0x35 alone with a warplot); `GetDecorTypeList()` (`FUN_140735980`) the `HousingDecorType.tbl` rows, only those
//!   named `WARPLOT -` with a warplot, and no value at all with no residence.
//! - 0x0508 HousingPlugCatalog (`FUN_1404bb220`, selector 0) replaces the vendor list (`DAT_140c659f0 + 0xf0`) and
//!   fires `HousingVendorListRecieved` [sic]; `GetVendorList()` (`FUN_1407333a0`) builds its plugs, without the
//!   hidden ones and those whose unlock prerequisite fails (no store offer keeps them listed here).
//! - `AddItemToCrate(nLocationSlot)` (`FUN_140733280` -> `FUN_1404b99b0`) sends 0x04E7 for the item at that
//!   inventory location (bits 8..15) and slot (bits 0..7) when it places decor. `CrateAllDecor()` (`FUN_140732450`)
//!   sends 0x04EC when `CanCrateAllDecor()` (`FUN_140732410`), and `PurchaseDecorIntoCrate(idDecorInfo, idColor)`
//!   (`FUN_140732390` -> `FUN_1404b8f30`) 0x050B mode 0. `ShowMoveControls` and `ShowRotateControls` show the 3D controls
//!   of a scene there is not.
//! - `PreviewVendorDecor(idDecorInfo)` / `PreviewCrateDecor(idLow, idHi)` and their `...AtLocation`: see [`crate::decor`].
//!
//! - The neighbor list (`DAT_140c659f0 + 0x1f0`, newest first): 0x0507 HousingNeighborRecords (`FUN_1404ba660`)
//!   clears it (`FUN_1404b4c40`), adds each record that is not the player's own character and whose
//!   `(realm, character)` is not listed yet, with local id `++(mgr + 0x170)` (constructor `FUN_1404b4d50`), and
//!   fires `HousingNeighborsLoaded`, even for an empty list. 0x0519 HousingNeighborUpdate (`FUN_1404bb790`): op 0
//!   adds, 1 sets the permission, 3 refreshes, each firing `HousingNeighborUpdate(nId)`; op 2 removes and fires
//!   `HousingNeighborsLoaded`, and takes the right to edit the neighbor's residence when the player stands in it
//!   (`FUN_1405b1800` with 3); 4..7 are ignored.
//!   `GetNeighborList()` (`FUN_140735cc0` -> `FUN_1404b4e40`) gives each neighbor's `nId`, `fLastOnline`,
//!   `strWorldZone` / `strCharacterName` / `strRealmName` when known, `nLevel`, `nFactionId` and
//!   `ePermissionNeighbor` (`nClassId` / `nPathId` once the class is known).
//! - `NeighborInviteByName(strName)` (`FUN_140735eb0`): 0x0512 with no character and the name, unchecked.
//!   `NeighborSetPermission(nId, ePermission)` (`FUN_1407360b0`): an unknown local id fires `HousingResult("", 3)`;
//!   else 0x0518 for a permission below 3 (the local one waits for 0x0519 op 1).
//! - `IsMyResidenceOnCommunity()` (`FUN_140731be0`): whether the player's own residence and a community are listed.
//! - `RequestRandomResidenceList()` / `RequestRandomCommunityList()` (`FUN_140736410` / `FUN_140736500`): each
//!   lets one call through per 1000 ms of the client clock, and sends 0x052D / 0x052C with a player unit of kind 20.
//! - 0x0527 HousingResidenceSearchRecords (`FUN_1404baca0`) / 0x0526 HousingCommunitySearchRecords (`FUN_1404bada0`)
//!   replace the random residence / community list (`+0x200` / `+0x220`) and fire
//!   `HousingRandomResidenceListRecieved` [sic] / `HousingRandomCommunityListReceived`, even for an empty list.
//!   `GetRandomResidenceList()` / `GetRandomCommunityList()` (`FUN_140733570` / `FUN_140733960`) give one table per
//!   entry: `nId` its 1-based place, then `strCharacterName` and `strResidenceName` / `strResidenceName` and
//!   `strCommunityLeader` (the record's strings at `+0x10` and `+0x18`). `RequestRandomVisit(nId)` /
//!   `RequestRandomCommunityVisit(nId)` (`FUN_140736630` / `FUN_140736700`) send 0x0531 with that entry in the
//!   character / community slot, or fire `HousingResult("", 3)` for an id not listed.
//! - 0x0514 HousingNeighborInvite (`FUN_1404bba70`) keeps the inviter's `(realm, character)` (housing manager
//!   `+0x158` / `+0x160`) and name (`+0x168`) and fires `HousingNeighborInviteRecieved(strName)` [sic]. Nothing
//!   clears it. `PrepareInfractionReport()` (`FUN_140737ce0`) reports that inviter (`incident_report`).
//! - `RequestTakeMeHome()` (`FUN_140736370`): 0x052E with a player unit of kind 20. `NeighborInviteAccept()` /
//!   `NeighborInviteDecline()` (`FUN_140736050` / `FUN_140736080`): 0x0513 with 1 / 0, the inviter kept.
//!   `NeighborEvict(nId)` /
//!   `VisitNeighborResidence(nId)` (`FUN_140735fb0` / `FUN_140736180`): the neighbor by local id, else
//!   `HousingResult("", 3)`; then 0x0515 with its character, or 0x0531 with it in the character slot.
//! - `GetMannequinPoseList()` (`FUN_140733d50`): `{ nId, strPoseName, nModelSequence }` per `HousingMannequinPose.tbl`
//!   row. `GetMannequinPose()` (`0x140736b00`) is the mannequin's pose, 0 as there is no mannequin;
//!   `SetMannequinPose(n)` (`FUN_140736b40` -> `FUN_1404b8870`) needs the mannequin, so does nothing.
//! - `ReserveCommunityPlot(n)` (`FUN_140737350` -> `FUN_14057fe90`): 0x04B1 GuildOperation op 0x29 with the plot
//!   index; `SetCommunityPrivacyLevel(e)` (`FUN_1407376f0`): 0x0538 for 0 or 3; `GetCommunityPrivacyLevel()`
//!   (`FUN_140737680`): 3 when the community's flags (`+0x14`) have 0x10, else 0. All for the first guild of type
//!   7; with none the requests send nothing and the level is 0.
//! - `RemoveCommunityPlotReservation(str)` (`FUN_140737400` -> `FUN_14057ff10`): 0x04B1 op 0x2a with the string in
//!   the text slot; `RequestCommunityVisit()` (`FUN_140736990`): 0x0531 with the community in the community slot.
//!   Both need a community. `RequestCommunityPlacedResidencesList()` (`FUN_1407365f0`): 0x052A with a player unit
//!   of kind 20. `RequestCommunityPlacement(n)` / `RequestCommunityRemoveResidence()` (`FUN_1404b6b90` /
//!   `FUN_1404b6c80`): 0x052B with the player's residence and `n - 1`, 0x04EA with it when it is listed; both need a
//!   community.
//! - `CanRenameCommunity()` (`0x140737c70`): the player's rank in the community (`guild + 0x304`) is 0;
//!   `CanReserveCommunityPlot()` / `CanRevokeCommunityPlotReservations()` / `CanSetCommunityPrivacyLevel()`
//!   (`0x1407378a0` / `0x140737940` / `0x140737800`): the rank's permissions have bit 1 / 14 / 31 (none past rank
//!   9). `GetReservedCommunityPlotIndex()` (`FUN_140737470`): `{ bHasReservation, nPlotIndex }` from the player's
//!   roster entry (`+0x50`, 0xffffffff for none). All false / no reservation without a community.
//!
//! **PROVISIONAL**: the character details each neighbor handler requests (`FUN_1403f8660` / `FUN_1403ee6c0`,
//! callback `FUN_1404bc210`) are not built, so the neighbors keep the constructor's name, realm, class (0x17), path
//! (4), level, zone, faction and an unset last-online time (`fLastOnline` 0); the local id counter is taken not to
//! be reset by the clear; op 0 for a listed pair fires nothing and op 2 fires `HousingNeighborsLoaded` either way;
//! the player's own character is read from the player unit (`+0x1a8`) rather than `DAT_140c635f0 + 0x16a0`; a negative
//! plot index is sign-extended. The realm id the community requests carry (`DAT_140c635f0 + 0x1680`) is
//! [`crate::GameInfo::realm_id`], which the hosts set from the net thread's `RealmId`.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use mlua::{Lua, Table, Value};

use crate::buff::LuaSpell;
use crate::item::LuaItem;
use crate::module::ApiModule;
use crate::money::Money;
use crate::ui_event::EventArg;
use openstar_wire::{AnyMessage, HousingNeighborEntry};

use crate::unit::{units, ClientRequest, Units};

/// What 0x010E sets: `world + 0x7508` and the flags at `+0x7518`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HousingBasics {
    pub owned_residence_id: u64,
    pub flags: u32,
}

impl Units {
    /// `HousingLib.RefreshUI` (`FUN_140733330`): updates the housing panels ([`Units::refresh_housing_panel`]). The client
    /// first asks the community guild (type 3) for its plots when the residence manager has a warplot
    /// (`DAT_140c7dfe0`), which is not built.
    pub(crate) fn refresh_housing_ui(&self) {
        self.refresh_housing_panel();
    }

    /// Applies 0x010E, 0x0507, 0x0508, 0x0514, 0x0519, 0x0526, 0x0527 or a residence message
    /// ([`Units::apply_residence`]); returns whether `msg` was one of them.
    pub(crate) fn apply_housing(&self, msg: &AnyMessage) -> bool {
        if self.apply_residence(msg) {
            return true;
        }
        match msg {
            AnyMessage::HousingIdentifiers(m) => {
                let basics = HousingBasics { owned_residence_id: m.owned_residence_id, flags: m.flags };
                let old = self.housing_basics.replace(basics);
                self.fire("HousingBasicsUpdated", vec![]);
                if (old.flags ^ m.flags) & 1 != 0 {
                    self.fire("HousingPrivacyUpdated", vec![]);
                }
            }
            AnyMessage::HousingNeighborRecords(m) => self.neighbor_records(&m.entries),
            AnyMessage::HousingNeighborUpdate(m) => self.neighbor_update(&m.entry, m.op),
            // FUN_1404bba70.
            AnyMessage::HousingNeighborInvite(m) => {
                let name = m.inviter_name.to_string_lossy();
                self.housing_neighbors.borrow_mut().inviter = NeighborInviter {
                    character: (m.inviter.realm_id, m.inviter.character_id),
                    name: name.clone(),
                };
                self.fire("HousingNeighborInviteRecieved", vec![EventArg::Str(name)]);
            }
            // FUN_1404baca0 / FUN_1404bada0: replace the list and fire, even for an empty one.
            AnyMessage::HousingResidenceSearchRecords(m) => {
                *self.housing_random_residences.borrow_mut() = m.records.clone();
                self.fire("HousingRandomResidenceListRecieved", vec![]);
            }
            // FUN_1404bb220: selector 0 only; replaces the vendor list and fires, even for an empty one.
            AnyMessage::HousingPlugCatalog(m) => {
                if m.selector == 0 {
                    *self.housing_vendor_list.borrow_mut() = m.entries.iter().map(|e| e.plug_item_id).collect();
                    self.fire("HousingVendorListRecieved", vec![]);
                }
            }
            AnyMessage::HousingCommunitySearchRecords(m) => {
                *self.housing_random_communities.borrow_mut() = m.records.clone();
                self.fire("HousingRandomCommunityListReceived", vec![]);
            }
            other => return self.apply_reward_track(other),
        }
        true
    }

    /// The inviter 0x0514 kept, when its realm and character id are both not 0 (as `FUN_140737ce0` checks).
    pub fn housing_neighbor_inviter(&self) -> Option<NeighborInviter> {
        let n = self.housing_neighbors.borrow();
        (n.inviter.character.0 != 0 && n.inviter.character.1 != 0).then(|| n.inviter.clone())
    }

    /// 0x0507 (`FUN_1404ba660`): clears the list (`FUN_1404b4c40`), adds each record that is not the player's and
    /// whose `(realm, character)` is not listed yet, then fires `HousingNeighborsLoaded`, even for an empty list.
    fn neighbor_records(&self, entries: &[HousingNeighborEntry]) {
        let me = self.own_character_id();
        {
            let mut n = self.housing_neighbors.borrow_mut();
            n.list.clear();
            for e in entries {
                if Some(e.character.character_id) == me || n.find(identity(e)).is_some() {
                    continue;
                }
                n.add(e);
            }
        }
        self.fire("HousingNeighborsLoaded", vec![]);
    }

    /// 0x0519 (`FUN_1404bb790`): op 0 adds, 1 sets the permission, 2 removes, 3 refreshes; 4..7 are ignored. The
    /// character details each op requests (`FUN_1403ee6c0`, callback `FUN_1404bc210`) are not built.
    fn neighbor_update(&self, e: &HousingNeighborEntry, op: u8) {
        let event = {
            let mut n = self.housing_neighbors.borrow_mut();
            match op {
                // **PROVISIONAL**: a pair already listed is left as it is and nothing fires.
                0 => (n.find(identity(e)).is_none()).then(|| n.add(e)),
                1 => n.find(identity(e)).map(|i| {
                    n.list[i].permission = e.permission;
                    n.list[i].local_id
                }),
                2 => {
                    // **PROVISIONAL**: `HousingNeighborsLoaded` fires whether or not the pair was listed.
                    if let Some(i) = n.find(identity(e)) {
                        n.list.remove(i);
                    }
                    drop(n);
                    // `FUN_1405b1800` with 3 for the residence the player stands in, when it is that neighbor's.
                    let theirs = self.with_current_residence(|r| (r.owner == e.character.character_id).then_some(r.id));
                    if let Some(id) = theirs.flatten() {
                        self.residence_privilege(id, 3);
                    }
                    self.fire("HousingNeighborsLoaded", vec![]);
                    return;
                }
                3 => n.find(identity(e)).map(|i| n.list[i].local_id),
                _ => None,
            }
        };
        if let Some(id) = event {
            self.fire("HousingNeighborUpdate", vec![EventArg::Int(i64::from(id))]);
        }
    }
}

/// A record's `(realm, character)` pair.
fn identity(e: &HousingNeighborEntry) -> (u16, u64) {
    (e.character.realm_id, e.character.character_id)
}

/// One housing neighbor as the constructor `FUN_1404b4d50` builds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Neighbor {
    /// `+0x00`: the record's `neighbor_record_id`.
    pub record_id: u64,
    /// `+0x08`: the local id the Lua natives use.
    pub local_id: u32,
    /// `+0xb8` / `+0xc0`: the neighbor's character `(realm, character id)`.
    pub character: (u16, u64),
    /// `+0xe4`: `NeighborPermissionLevel` (0 Normal, 1 Roommate, 2 Account).
    pub permission: u32,
    /// `+0x0c`: the character's name, empty until the character details arrive.
    pub name: String,
    /// `+0x4e`: the realm's name, likewise.
    pub realm_name: String,
    /// `+0xd0`: the class, 0x17 until known.
    pub class: u32,
    /// `+0xd4`: the path, 4 until known.
    pub path: u32,
    /// `+0xd8`.
    pub level: u32,
    /// `+0xdc`: a `WorldZone.tbl` id.
    pub zone: u32,
    /// `+0xe0`.
    pub faction: u32,
    /// `+0xe8`: whether the class and path are known.
    pub class_known: bool,
    /// `+0xf0`: set by the handlers once the neighbor is listed.
    pub loaded: bool,
}

/// The last neighbor invite's inviter (0x0514).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NeighborInviter {
    /// Housing manager `+0x158` / `+0x160`: `(realm, character id)`.
    pub character: (u16, u64),
    /// `+0x168`.
    pub name: String,
}

/// The neighbor list (`DAT_140c659f0 + 0x1f0`), newest first, the local id counter (`+0x170`) and the last
/// invite's inviter.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Neighbors {
    pub list: Vec<Neighbor>,
    /// The last neighbor invite's inviter, kept until the next one.
    pub inviter: NeighborInviter,
    /// **PROVISIONAL**: the clear (`FUN_1404b4c40`) does not reset it as far as read, so ids keep counting up.
    pub last_local_id: u32,
}

impl Neighbors {
    /// The index of the neighbor with that `(realm, character)` pair (the list at `+0x1c8`).
    fn find(&self, who: (u16, u64)) -> Option<usize> {
        self.list.iter().position(|n| n.character == who)
    }

    /// The neighbor with that local id (`FUN_1404b7220`).
    fn by_local_id(&self, id: u32) -> Option<&Neighbor> {
        self.list.iter().find(|n| n.local_id == id)
    }

    /// Adds a neighbor for `e` at the head of the list with the next local id; returns the id.
    fn add(&mut self, e: &HousingNeighborEntry) -> u32 {
        self.last_local_id = self.last_local_id.wrapping_add(1);
        let local_id = self.last_local_id;
        self.list.insert(
            0,
            Neighbor {
                record_id: e.id_0,
                local_id,
                character: identity(e),
                permission: e.permission,
                name: String::new(),
                realm_name: String::new(),
                class: 0x17,
                path: 4,
                level: 0,
                zone: 0,
                faction: 0,
                class_known: false,
                loaded: true,
            },
        );
        local_id
    }
}

/// A `ColorShift.tbl` row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColorShiftRow {
    /// `localizedTextId` as text.
    pub name: String,
    /// `previewSwatchIcon`.
    pub preview_swatch: String,
}

/// A `HousingDecorInfo.tbl` row, the columns the decor lists read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DecorInfoRow {
    pub id: u32,
    /// `housingDecorTypeId`.
    pub decor_type: u32,
    /// `hookTypeId`.
    pub hook_type: u32,
    /// `localizedTextIdName` as text.
    pub name: String,
    /// `flags`.
    pub flags: u32,
    /// `hookAssetId`.
    pub hook_asset_id: u32,
    /// `cost`.
    pub cost: u32,
    /// `costCurrencyTypeId`.
    pub currency_type: u32,
    /// `prerequisiteIdUnlock`.
    pub prerequisite_unlock: u32,
    /// `spell4IdInteriorBuff`.
    pub interior_buff: u32,
    /// `housingDecorLimitCategoryId`.
    pub limit_category: u32,
    /// `minScale` / `maxScale`.
    pub min_scale: f32,
    pub max_scale: f32,
}

/// A `HousingWallpaperInfo.tbl` row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WallpaperRow {
    pub id: u32,
    /// `localizedTextId` as text.
    pub name: String,
    /// `cost`.
    pub cost: u32,
    /// `costCurrencyTypeId`.
    pub currency_type: u32,
    /// `flags`: 0x2 an exterior wallpaper, 0x40 a sky, 0x100 music, 0x200 the ground, and the interior options'
    /// ([`crate::residence`]).
    pub flags: u32,
    /// `prerequisiteIdUnlock`.
    pub prerequisite_unlock: u32,
    /// `prerequisiteIdUse`.
    pub prerequisite_use: u32,
    /// `unlockIndex`: its bit in the residence's unlocks.
    pub unlock_index: u32,
    /// `accountItemIdUpsell`.
    pub upsell: u32,
}

/// A `HousingPropertyInfo.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PropertyRow {
    /// `worldZoneId`.
    pub zone: u32,
    /// `worldLocation2Id`: where one arrives.
    pub location: u32,
    /// The `worldSocketId` of its plot 0 in `HousingPlotInfo.tbl`.
    pub main_socket: u32,
    /// `bounds0..3` of that socket in `WorldSocket.tbl`: its first and last 32 m chunk, x and z, 1024 at the world's origin.
    pub main_bounds: [u32; 4],
    /// `housingFacingEnum`: how the residence is turned.
    pub facing: u32,
}

/// A `HousingResidenceInfo.tbl` row: the house's default remodel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HouseRow {
    /// `housingDecorInfoIdDefaultRoof`, `housingDecorInfoIdDefaultEntryway` and `housingDecorInfoIdDefaultDoor`.
    pub roof: u32,
    pub entryway: u32,
    pub door: u32,
    /// `housingWallpaperInfoIdDefault`.
    pub wallpaper: u32,
}

/// A `HousingPlugItem.tbl` row, the columns `GetPlugItem` reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlugItemRow {
    /// `housingPlotTypeId`.
    pub plot_type: u32,
    /// `localizedTextIdName` as text.
    pub name: String,
    /// `localizedTextIdTooltip` as text.
    pub tooltip: String,
    /// `flags`.
    pub flags: u32,
    /// `screenshotSprite00..04`.
    pub screenshots: [String; 5],
    /// `housingUpkeepTypeEnum`.
    pub upkeep_type: u32,
    /// `housingContributionInfoId00..04`.
    pub contributions: [u32; 5],
    /// `housingContributionInfoIdUpkeepCost00..04`.
    pub upkeep_contributions: [u32; 5],
    /// `prerequisiteId00..02`.
    pub prerequisites: [u32; 3],
    /// `localizedTextIdPrereqTooltip00..02` as text.
    pub prerequisite_tooltips: [String; 3],
    /// `prerequisiteIdUnlock` (`+0x78`): a plug the player fails it for is left out of the vendor list.
    pub prerequisite_unlock: u32,
    /// `accountItemIdUpsell` (`+0xd4`): the account item whose store offer keeps such a plug listed.
    pub upsell: u32,
    /// `housingPlugItemIdNextUpgrade` (`+0x5c`).
    pub next_upgrade: u32,
    /// `housingResourceIdProvided00..04`.
    pub resources_provided: [u32; 5],
    /// `housingResourceIdPrerequisite00..02`.
    pub resources_needed: [u32; 3],
}

/// A `HousingContributionInfo.tbl` row, the columns `GetPlugItem` reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContributionInfoRow {
    /// `housingContributionTypeId`.
    pub kind: u32,
    /// `contributionPointRequirement`.
    pub point_requirement: u32,
    /// `item2IdTier00`.
    pub item: u32,
    /// `contributionPointValueTier00`.
    pub point_value: u32,
    /// `item2IdTier00..04`.
    pub items: [u32; 5],
}

/// A `HousingWarplotPlugInfo.tbl` row, the columns `GetPlugItem` reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WarplotPlugInfoRow {
    /// `housingPlugItemId`.
    pub plug_item: u32,
    /// `maintenanceCost`.
    pub maintenance_cost: u32,
    /// `upgradeCost00..02`.
    pub upgrade_costs: [u32; 3],
    /// `spell4IdAbility00..02` (the native reads only the first three).
    pub abilities: [u32; 3],
}

/// The housing tables the natives read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HousingTables {
    /// `ColorShift.tbl` by `ID`.
    pub color_shifts: HashMap<u32, ColorShiftRow>,
    /// `HousingDecorInfo.tbl` in row order.
    pub decor: Vec<DecorInfoRow>,
    /// `HousingPlugItem.tbl` by `ID`.
    pub plug_items: HashMap<u32, PlugItemRow>,
    /// `HousingContributionInfo.tbl` by `ID`.
    pub contributions: HashMap<u32, ContributionInfoRow>,
    /// `HousingWarplotPlugInfo.tbl` in row order.
    pub warplot_plugs: Vec<WarplotPlugInfoRow>,
    /// `HousingMannequinPose.tbl` in row order: `ID`, the `localizedTextId` text and `modelSequenceId`.
    pub mannequin_poses: Vec<(u32, String, u32)>,
    /// `HousingWallpaperInfo.tbl` in row order.
    pub wallpapers: Vec<WallpaperRow>,
    /// `HousingPropertyInfo.tbl` by `ID`.
    pub properties: HashMap<u32, PropertyRow>,
    /// `HousingPlotInfo.tbl`'s `plotType` by `ID`.
    pub plots: HashMap<u32, u32>,
    /// `HousingResidenceInfo.tbl` by `ID`.
    pub houses: HashMap<u32, HouseRow>,
    /// `HousingDecorType.tbl` in row order: `ID`, the `localizedTextId` text and `luaString`.
    pub decor_types: Vec<(u32, String, String)>,
    /// `HousingDecorLimitCategory.tbl`'s `decorLimit` by `ID`.
    pub decor_limits: HashMap<u32, u32>,
}

impl Units {
    /// Sets `ColorShift.tbl` and the housing decor and plug tables.
    pub fn with_housing_tables(mut self, tables: HousingTables) -> Units {
        self.housing_decor_rows = tables.decor.iter().enumerate().map(|(i, row)| (row.id, i)).collect();
        self.housing_tables = tables;
        self
    }

    /// The housing tables.
    pub fn housing_tables(&self) -> &HousingTables {
        &self.housing_tables
    }

    /// The `HousingWallpaperInfo.tbl` row `id`.
    pub(crate) fn wallpaper_row(&self, id: u32) -> Option<&WallpaperRow> {
        self.housing_tables.wallpapers.iter().find(|row| row.id == id)
    }

    /// `HousingLib.GetControlMode` (`FUN_140736cb0`): `Local` with no residence or in customization mode 4.
    pub(crate) fn control_mode(&self) -> u32 {
        let free = self.with_current_residence(|r| r.customization != 4) == Some(true);
        self.residences().control_mode.filter(|_| free).unwrap_or(CONTROL_LOCAL)
    }

    /// The housing commands of `CodeEnumGameCommandType` (30 to 35) where they can be pressed
    /// ([`Units::may_decorate`]): the event that opens or closes its window, or the edit mode turned on or off.
    /// **PROVISIONAL**: when they can is read (`FUN_140780350` for a window's, `FUN_140780500` for the edit mode's), what a
    /// press does is not: the commands' order is theirs in the enumeration, and the edit mode's is taken to toggle it, as
    /// its button shows whether it is on.
    pub fn housing_command(&self, command: i32) {
        if self.with_current_residence(|r| self.may_decorate(r, command == 35)) != Some(true) {
            return;
        }
        let event = match command {
            30 => "HousingButtonLandscape",
            31 => "HousingButtonRemodel",
            32 => "HousingButtonCrate",
            33 => "HousingButtonVendor",
            34 => "HousingButtonList",
            35 => {
                let on = !self.residences().edit_mode;
                return self.set_edit_mode(on);
            }
            _ => return,
        };
        self.fire(event, vec![]);
    }

    /// `FUN_1404b59b0`: the edit mode on or off. It is stored and told whether or not the player may edit; 0x053C goes out
    /// only for a residence the player may.
    fn set_edit_mode(&self, on: bool) {
        self.residences.borrow_mut().edit_mode = on;
        let residence = self.with_current_residence(|r| self.may_edit(r).then(|| r.wire_id())).flatten();
        if let Some(residence) = residence {
            self.push_request(ClientRequest::SetResidenceEditMode(openstar_wire::SetResidenceEditMode {
                residence,
                enabled: on,
            }));
        }
        self.fire("HousingEditModeChanged", vec![EventArg::Bool(on)]);
    }

    /// `FUN_1404b8f30`: 0x050B mode 0 for a decor bought into the crate. An unknown one, or of a hook type that cannot be
    /// there, gives `GenericError` 0x67; one for a community is held back past 10 in a second. It is never paid for in
    /// Service Tokens: the function is not told of them and its flag (`local_98`) is 0.
    pub(crate) fn buy_into_crate(&self, info: u32, color: u32) {
        let Some(community) = self.with_current_residence(|r| r.kind == crate::residence::KIND_COMMUNITY) else { return };
        if community && self.community_crate_limited() {
            return;
        }
        let row = self.decor_row(info);
        if row.is_some() && self.with_current_residence(|r| r.main_plot_busy()) == Some(true) {
            return;
        }
        let Some(row) = row.filter(|row| matches!(row.hook_type, 3 | 12 | 22 | 53 | 54)) else {
            return self.generic_error(crate::residence::ERROR_DECOR_PLACE);
        };
        let residence = self.with_current_residence(|r| (!self.decor_is_full(r)).then(|| r.wire_id()));
        if let Some(residence) = residence.flatten() {
            let entry = openstar_wire::DecorEntry { residence, info_id: row.id, color: color as u16, ..Default::default() };
            self.send_decor(crate::decor::MODE_PLACE, entry, false);
        }
    }

    /// `FUN_1404b9a20`: the residence whose decor can all be crated, the player's own or community the player stands in
    /// whose main plot is not being built.
    fn crate_all_target(&self) -> Option<openstar_wire::HousingIdentity> {
        self.with_current_residence(|r| {
            let mine = self.is_own_residence(r) || self.is_own_community(r);
            (mine && !r.plots.is_empty() && !r.main_plot_busy()).then(|| r.wire_id())
        })
        .flatten()
    }

    /// The sum of `value` over the warplot's plugs.
    fn warplot_sum(&self, value: impl Fn(u32) -> u32) -> u32 {
        let s = self.residences();
        let warplot = s.list.iter().find(|r| self.is_warplot(r));
        warplot.map_or(0, |r| r.plots.iter().map(|p| value(p.plug)).sum())
    }

    /// `FUN_140736de0`: the war coins the warplot's plugs and decor (kind 6) cost.
    fn warplot_value(&self) -> u32 {
        let tables = &self.housing_tables;
        let coins = |plug: u32| {
            let Some(row) = tables.plug_items.get(&plug) else { return 0 };
            let costs = row.contributions.iter().filter_map(|id| tables.contributions.get(id)).filter(|c| c.kind == 4);
            costs.map(|c| if row.upkeep_type == 5 && c.point_value != 0 { c.point_requirement / c.point_value } else { c.point_requirement }).sum()
        };
        let plugs = self.warplot_sum(coins);
        let s = self.residences();
        let decor = s.list.iter().find(|r| self.is_warplot(r)).into_iter().flat_map(|r| r.placed());
        plugs + decor.filter(|d| d.kind == 6).filter_map(|d| self.decor_row(d.info)).map(|row| row.cost).sum::<u32>()
    }
}

/// `HousingLib.DecorControlMode.Local`.
pub(crate) const CONTROL_LOCAL: u32 = 1;

/// `GameFormula.tbl` row with a decor dye's price (`FUN_1404b8680`).
const DECOR_COLOR_FORMULA: u32 = 0x941;

/// The hook type the roof, entry and door lists use without a house (`FUN_140734ec0` and the others).
const NO_RESIDENCE_HOOK_TYPE: u32 = 0x3f;

/// `FUN_1400f26a0`: argument `v` as an integer, 0 when it is not a number or a numeric string.
pub(crate) fn int_arg(v: &Value) -> i64 {
    match v {
        Value::Integer(i) => *i,
        Value::Number(n) => *n as i64,
        Value::String(s) => s.to_str().ok().and_then(|s| s.trim().parse::<f64>().ok()).map_or(0, |n| n as i64),
        _ => 0,
    }
}

/// A number argument (`FUN_140056c40`), 0 when it is none.
pub(crate) fn number_arg(v: &Value) -> f64 {
    match v {
        Value::Integer(i) => *i as f64,
        Value::Number(n) => *n,
        Value::String(s) => s.to_str().ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0.0),
        _ => 0.0,
    }
}

/// An optional name filter argument: a string (or a number, as `lua_tostring` gives it); empty means none.
fn filter_arg(v: &Value) -> String {
    match v {
        Value::String(s) => s.to_string_lossy().to_string(),
        Value::Integer(i) => i.to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// `FUN_1406a9170`: a `hookTypeId` as the `HousingLib.CodeEnumDecorHookType` the decor entry gives.
pub fn decor_hook_type(hook_type: u32) -> u32 {
    match hook_type {
        2 | 15 | 18 | 20 | 25 | 28 | 31 | 34 | 37 | 40 | 43 | 46 | 49 | 52 | 59 | 62 => 2,
        3 => 7,
        4..=9 | 13 | 16 | 19 | 23 | 26 | 29 | 32 | 35 | 38 | 41 | 44 | 47 | 50 | 57 | 60 => 1,
        14 | 17 | 21 | 24 | 27 | 30 | 33 | 36 | 39 | 42 | 45 | 48 | 51 | 58 | 61 => 3,
        22 => 9,
        53 => 6,
        54 => 10,
        _ => 5,
    }
}

/// `FUN_1403ac840(inventory, 2, item)` ([`Units::item_count`]): the stack counts of the items with that id in the
/// inventory (location 1), each at least 1, and the supply satchel's count of the item's material (bit 2 is one of
/// the satchel bits 0x42).
fn inventory_count(u: &Units, item: u32) -> u32 {
    u.item_count(2, item)
}

/// The prerequisite check on the player. **PROVISIONAL**: with no player, or a condition `crate::prerequisite`
/// does not build, it fails.
fn player_meets(u: &Units, prerequisite: u32) -> bool {
    u.player().is_some_and(|p| u.check_prerequisite(p, prerequisite) == Some(true))
}

/// `FUN_140734230(L, hookType, tbl)`: the `HousingDecorInfo.tbl` rows, in table order, whose name contains
/// `filter` (case-sensitive; empty is no filter), without flag 1, without flag 8 (kept with a residence that is no
/// community), of hook type `hook_type` (0 keeps all), each built by
/// [`decor_entry`] (which skips a row whose unlock prerequisite fails).
fn decor_list(lua: &Lua, hook_type: u32, filter: &str) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    decor_list_into(lua, &list, hook_type, filter)?;
    Ok(list)
}

/// [`decor_list`] appending to `list`, as `FUN_140734230` does to the table it is given.
fn decor_list_into(lua: &Lua, list: &Table, hook_type: u32, filter: &str) -> mlua::Result<()> {
    let Some(u) = units(lua) else { return Ok(()) };
    let at_home = u.with_current_residence(|r| r.kind != crate::residence::KIND_COMMUNITY) == Some(true);
    let rows = u.housing_tables.decor.iter().filter(|r| {
        (filter.is_empty() || r.name.contains(filter))
            && r.flags & 1 == 0
            && (r.flags & 8 == 0 || at_home)
            && (hook_type == 0 || r.hook_type == hook_type)
    });
    for row in rows {
        if let Some(e) = decor_entry(lua, &u, row)? {
            list.push(e)?;
        }
    }
    Ok(())
}

/// Whether `FUN_1406a6c80(L, row, list, 0)` (`GetVendorList`) lists the plug: not hidden (`flags & 2`), and either
/// no `prerequisiteIdUnlock`, one the player meets, or an `accountItemIdUpsell` with a live store offer
/// ([`Units::upsell_link`]), whose link is then its `kUpsellLink`. Returns that link, 0 for a plug the player may have.
fn vendor_lists(u: &Units, row: &PlugItemRow) -> Option<u32> {
    if row.flags & 2 != 0 {
        return None;
    }
    if row.prerequisite_unlock == 0 || player_meets(u, row.prerequisite_unlock) {
        return Some(0);
    }
    u.upsell_link(row.upsell)
}

/// `FUN_1406ad5f0(L, row, list)`: a decor entry, or `None` when the row's `prerequisiteIdUnlock` is set and the
/// player fails it.
pub(crate) fn decor_entry(lua: &Lua, u: &Units, row: &DecorInfoRow) -> mlua::Result<Option<Table>> {
    if row.prerequisite_unlock != 0 && !player_meets(u, row.prerequisite_unlock) {
        return Ok(None);
    }
    decor_fields(lua, u, row).map(Some)
}

/// The fields of a decor entry. With a warplot (`DAT_140c7dfe0`) `eCurrencyType` is `GroupCurrency` (15) and
/// `eGroupCurrencyType` 1, else the row's currency and 0.
pub(crate) fn decor_fields(lua: &Lua, u: &Units, row: &DecorInfoRow) -> mlua::Result<Table> {
    let (currency, group) = if u.has_warplot() { (15, 1) } else { (row.currency_type, 0) };
    let t = lua.create_table()?;
    t.set("nId", row.id)?;
    t.set("nCost", row.cost)?;
    t.set("eCurrencyType", currency)?;
    t.set("eGroupCurrencyType", group)?;
    t.set("nHookAssetId", row.hook_asset_id)?;
    t.set("nFlags", row.flags)?;
    t.set("strName", row.name.as_str())?;
    t.set("eHookType", decor_hook_type(row.hook_type))?;
    t.set("eDecorType", row.decor_type)?;
    // FUN_1403acd90 + FUN_1403d3470: a `Game.Spell` when the spell exists.
    if u.spells.get(row.interior_buff).is_some() {
        t.set("splBuff", LuaSpell(row.interior_buff))?;
    }
    Ok(t)
}

/// `FUN_1406ad9f0(L, eType, row, list)`: a wallpaper, sky, music or ground entry, or `None` when the player fails its
/// `prerequisiteIdUse` while it is not in use, or it is locked: neither unlocked nor in use, with a `prerequisiteIdUnlock`
/// the player fails and nothing in the store that sells its `accountItemIdUpsell`. One the store sells is listed with that
/// link as its `kUpsellLink` ([`Units::upsell_link`]), every other with 0. It is unlocked by its bit of the current
/// residence, on a community also of the player's own; only a sky, music or ground counts as in use.
///
/// **PROVISIONAL**: `eGroupCurrencyType` is taken to be 0, as a wallpaper has no group's price.
pub(crate) fn wallpaper_entry(lua: &Lua, u: &Units, kind: u32, row: &WallpaperRow) -> mlua::Result<Option<Table>> {
    let state = u.with_current_residence(|r| {
        let worn = match row.flags {
            f if f & 0x200 != 0 => r.baked.ground,
            f if f & 0x40 != 0 => r.baked.sky,
            f if f & 0x100 != 0 => r.baked.music,
            _ => 0,
        };
        (r.is_unlocked(row.unlock_index), worn == row.id, r.kind == crate::residence::KIND_COMMUNITY)
    });
    let (mut unlocked, worn, community) = state.unwrap_or_default();
    if !unlocked && community {
        let own = u.own_residence();
        unlocked = own.and_then(|id| u.residences().get(id).map(|r| r.is_unlocked(row.unlock_index))) == Some(true);
    }
    let fails = |prerequisite: u32| prerequisite != 0 && !player_meets(u, prerequisite);
    let locked = !unlocked && fails(row.prerequisite_unlock);
    let link = if locked { u.upsell_link(row.upsell) } else { Some(0) };
    if !worn && (link.is_none() || fails(row.prerequisite_use)) {
        return Ok(None);
    }
    let t = lua.create_table()?;
    t.set("strName", row.name.as_str())?;
    t.set("nId", row.id)?;
    t.set("nCost", row.cost)?;
    t.set("eCurrencyType", row.currency_type)?;
    t.set("eGroupCurrencyType", 0)?;
    t.set("eType", kind)?;
    t.set("kUpsellLink", link.unwrap_or(0))?;
    Ok(Some(t))
}

/// `FUN_140734670(L, flags, filter)` and `FUN_140734a10`: the wallpapers with one of `flags`, but not the one that stands
/// for none, whose name contains `filter`; no value at all without a residence.
fn wallpaper_list(lua: &Lua, flags: u32, filter: &str) -> mlua::Result<mlua::MultiValue> {
    let Some(u) = units(lua).filter(|u| u.current_residence().is_some()) else { return Ok(mlua::MultiValue::new()) };
    let list = lua.create_table()?;
    let mut kind = 1;
    let of_kind = |row: &&WallpaperRow| row.flags & flags != 0 && row.id != crate::residence::NO_WALLPAPER;
    for row in u.housing_tables.wallpapers.iter().filter(of_kind).filter(|row| row.name.contains(filter)) {
        if let Some(e) = wallpaper_entry(lua, &u, kind, row)? {
            list.push(e)?;
            kind += 1;
        }
    }
    mlua::IntoLuaMulti::into_lua_multi(list, lua)
}

/// `FUN_1406a8160`: `{ nMaintenanceCost, tUpgradeCost, tSpell4IdAbility }` from the plug's first `HousingWarplotPlugInfo`
/// row.
pub(crate) fn warplot_plug_info(lua: &Lua, u: &Units, plug: u32) -> mlua::Result<Option<Table>> {
    let row = u.housing_tables.warplot_plugs.iter().find(|w| w.plug_item == plug);
    row.map(|w| warplot_info_table(lua, w)).transpose()
}

/// `{ nMaintenanceCost, tUpgradeCost, tSpell4IdAbility }` of a `HousingWarplotPlugInfo` row.
pub(crate) fn warplot_info_table(lua: &Lua, w: &WarplotPlugInfoRow) -> mlua::Result<Table> {
    let info = lua.create_table()?;
    info.set("nMaintenanceCost", w.maintenance_cost)?;
    info.set("tUpgradeCost", lua.create_sequence_from(w.upgrade_costs)?)?;
    info.set("tSpell4IdAbility", lua.create_sequence_from(w.abilities)?)?;
    Ok(info)
}

/// `FUN_1406a6c80(L, row, nil, 1)` for `GetPlugItem`: with the 4th argument 1 the hidden check (`flags & 2`) and
/// the unlock-prerequisite upsell are skipped, so `kUpsellLink` is 0.
pub(crate) fn plug_item(lua: &Lua, u: &Units, id: u32, row: &PlugItemRow) -> mlua::Result<Table> {
    let tables = &u.housing_tables;
    let t = lua.create_table()?;
    t.set("nId", id)?;
    t.set("nCost", 0)?;
    t.set("eType", row.plot_type)?;
    t.set("strName", row.name.as_str())?;
    t.set("strTooltip", row.tooltip.as_str())?;
    t.set("kUpsellLink", 0)?;
    t.set("tWarplotPlugInfo", warplot_plug_info(lua, u, id)?)?;
    let shots = lua.create_table()?;
    for s in row.screenshots.iter().filter(|s| !s.is_empty()) {
        let e = lua.create_table()?;
        e.set("strSprite", s.as_str())?;
        shots.push(e)?;
    }
    t.set("tScreenshots", shots)?;
    let flags = lua.create_table()?;
    flags.set("bIsUnique", row.flags & 4 != 0)?;
    flags.set("bIsUniqueHarvest", row.flags & 8 != 0)?;
    flags.set("bIsUniqueGarden", row.flags & 0x20 != 0)?;
    flags.set("bIsRotatable", row.flags & 0x10 != 0)?;
    t.set("tFlags", flags)?;

    let items = crate::item::data(lua);
    let mut cost_met = true;
    let costs = lua.create_table()?;
    for c in row.contributions.iter().filter_map(|id| tables.contributions.get(id)) {
        let mut cost = c.point_requirement;
        if row.upkeep_type == 5 && c.point_value != 0 {
            cost /= c.point_value;
        }
        let e = lua.create_table()?;
        e.set("eType", c.kind)?;
        e.set("strName", row.name.as_str())?;
        e.set("nRequiredCost", cost)?;
        match c.kind {
            2 => {
                // An item that does not exist leaves the entry out.
                if !items.items.contains_key(&c.item) {
                    continue;
                }
                let count = inventory_count(u, c.item);
                e.set("itemCostReq", LuaItem::Data(c.item))?;
                e.set("nAvailableCount", count)?;
                cost_met &= count >= cost;
            }
            // Credits (`world + 0x15f8`).
            1 => cost_met &= u.wallet().currency(1) >= u64::from(cost),
            // `world + 0x1600`: currency type 2.
            3 => cost_met &= u.wallet().currency(2) >= u64::from(cost),
            // **PROVISIONAL**: a war party's (guild type 3) `+0x1f8` is not kept, so this never fails.
            _ => {}
        }
        costs.push(e)?;
    }
    t.set("tCostRequirements", costs)?;

    let repairs = lua.create_table()?;
    let ids = if row.upkeep_type.wrapping_sub(4) < 2 { &row.contributions } else { &row.upkeep_contributions };
    for c in ids.iter().filter_map(|id| tables.contributions.get(id)) {
        let e = lua.create_table()?;
        e.set("eType", c.kind)?;
        e.set("strName", row.name.as_str())?;
        // **PROVISIONAL**: the repair cost's source is not traced past `contributionPointRequirement`.
        e.set("nRequiredCost", c.point_requirement)?;
        if c.kind == 2 {
            if !items.items.contains_key(&c.item) {
                continue;
            }
            e.set("itemRepairReq", LuaItem::Data(c.item))?;
            e.set("nAvailableCount", inventory_count(u, c.item))?;
        }
        repairs.push(e)?;
    }
    t.set("tRepairRequirements", repairs)?;

    let prerequisites = lua.create_table()?;
    for (&p, tooltip) in row.prerequisites.iter().zip(&row.prerequisite_tooltips) {
        if p == 0 || !u.prerequisites.contains_key(&p) {
            continue;
        }
        let met = player_meets(u, p);
        cost_met &= met;
        let e = lua.create_table()?;
        e.set("bPrerequisiteMet", met)?;
        e.set("strTooltip", tooltip.as_str())?;
        prerequisites.push(e)?;
    }
    t.set("tPrerequisites", prerequisites)?;
    t.set("bAreCostRequirementsMet", cost_met)?;
    // **PROVISIONAL**: the source of this flag is not traced; true.
    t.set("bAreRepairRequirementsMet", true)?;
    Ok(t)
}

/// Adds the decor dye, remodel list, warplot and plug natives.
/// `{ id, strName, strPreviewSwatch }` of a `ColorShift.tbl` row.
fn color_shift(lua: &Lua, id: u32, row: &ColorShiftRow) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("id", id)?;
    t.set("strName", row.name.as_str())?;
    t.set("strPreviewSwatch", row.preview_swatch.as_str())?;
    Ok(t)
}

/// `GetDecorColorOptions()` (module docs).
fn decor_color_options(lua: &Lua) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    if let Some(u) = units(lua) {
        let mut rows: Vec<_> = u.housing_tables.color_shifts.iter().collect();
        rows.sort_unstable_by_key(|(&id, _)| id);
        for (&id, row) in rows {
            list.raw_push(color_shift(lua, id, row)?)?;
        }
    }
    Ok(list)
}

fn add_decor_natives(lua: &Lua, t: &Table) -> mlua::Result<()> {
    // FUN_140732910: `{ id, strName, strPreviewSwatch }` for a `ColorShift.tbl` row, else no value at all.
    t.set(
        "GetDecorColorInfo",
        lua.create_function(|lua, v: Value| {
            let id = int_arg(&v) as u32;
            let Some(u) = units(lua) else { return Ok(mlua::MultiValue::new()) };
            let Some(row) = u.housing_tables.color_shifts.get(&id) else { return Ok(mlua::MultiValue::new()) };
            mlua::IntoLuaMulti::into_lua_multi(color_shift(lua, id, row)?, lua)
        })?,
    )?;
    // FUN_140732b20 -> FUN_1404b8680: `{ monPrice1 }`, credits from `GameFormula` 0x941 `dataint0` (10000 without
    // the row), or with a true argument 2 Service Tokens (money type 15, account currency 9) from `dataint01` (1
    // without the row). `monPrice2` is never filled. An unknown dye raises an argument error on argument 1.
    t.set(
        "GetDecorColorPrice",
        lua.create_function(|lua, (v, tokens): (Value, Value)| {
            let id = int_arg(&v) as u32;
            let u = units(lua).filter(|u| u.housing_tables.color_shifts.contains_key(&id));
            let Some(u) = u else {
                return Err(mlua::Error::runtime("bad argument #1 to 'GetDecorColorPrice' (Not a valid color shift)"));
            };
            let tokens = !matches!(tokens, Value::Nil | Value::Boolean(false));
            let f = u.formulas();
            let price = if tokens {
                Money::account(SERVICE_TOKENS, i64::from(f.int(DECOR_COLOR_FORMULA, 1, 1)))
            } else {
                Money::credits(i64::from(f.int(DECOR_COLOR_FORMULA, 0, 10000)))
            };
            let t = lua.create_table()?;
            t.set("monPrice1", price)?;
            Ok(t)
        })?,
    )?;
    // FUN_1407352d0, FUN_140735460 and FUN_1407356f0: the skies, the music and the grounds, argument 1 the name filter.
    for (name, flags) in
        [("GetRemodelSkyExteriorList", 0x40), ("GetRemodelMusicExteriorList", 0x100), ("GetRemodelGroundList", 0x200)]
    {
        t.set(name, lua.create_function(move |lua, filter: Value| wallpaper_list(lua, flags, &filter_arg(&filter)))?)?;
    }
    // FUN_1407350c0: `(eType, strFilter)`; an unknown option lists nothing.
    t.set(
        "GetRemodelWallpaperInteriorList",
        lua.create_function(|lua, (option, filter): (Value, Value)| {
            let option = usize::try_from(int_arg(&option) - 1).ok();
            let flags = option.and_then(|i| crate::residence::INTERIOR_OPTION_FLAGS.get(i)).copied().unwrap_or(0);
            wallpaper_list(lua, flags, &filter_arg(&filter))
        })?,
    )?;
    // FUN_140734a10: no value for a house without a row, and an empty list for one without a default wallpaper.
    t.set(
        "GetRemodelWallpaperExteriorList",
        lua.create_function(|lua, filter: Value| {
            let house = units(lua).and_then(|u| u.housing_tables.houses.get(&u.with_current_residence(|r| r.house)?).copied());
            match house {
                None => Ok(mlua::MultiValue::new()),
                Some(h) => wallpaper_list(lua, if h.wallpaper == 0 { 0 } else { 0x2 }, &filter_arg(&filter)),
            }
        })?,
    )?;
    // FUN_140734ec0 / FUN_140734fc0 / FUN_1407355f0: the decor list (FUN_140734230) for the hook type of the house's
    // default roof, entryway or door, 0x3f without one, with argument 1 as the name filter.
    type Part = fn(&HouseRow) -> u32;
    let parts: [(&str, Part); 3] =
        [("GetRemodelRoofList", |h| h.roof), ("GetRemodelEntryList", |h| h.entryway), ("GetRemodelDoorList", |h| h.door)];
    for (name, part) in parts {
        t.set(
            name,
            lua.create_function(move |lua, filter: Value| {
                let hook_type = units(lua).and_then(|u| {
                    let house = u.housing_tables.houses.get(&u.with_current_residence(|r| r.house)?).copied()?;
                    u.decor_row(part(&house)).map(|row| row.hook_type)
                });
                decor_list(lua, hook_type.unwrap_or(NO_RESIDENCE_HOOK_TYPE), &filter_arg(&filter))
            })?,
        )?;
    }
    t.set(
        "GetWarplotMaintenanceCost",
        lua.create_function(|lua, ()| {
            Ok(units(lua).map_or(0, |u| {
                let rows = &u.housing_tables.warplot_plugs;
                u.warplot_sum(|plug| rows.iter().find(|w| w.plug_item == plug).map_or(0, |w| w.maintenance_cost))
            }))
        })?,
    )?;
    t.set("GetWarplotValue", lua.create_function(|lua, ()| Ok(units(lua).map_or(0, |u| u.warplot_value())))?)?;
    // 0x140736b00: the housing mannequin's pose (`DAT_140c4df28 + 0x66`, u16), 0 without one. Only the housing code
    // sets the mannequin (see `CostumesLib.GetActiveMannequinCostume`), so 0.
    t.set("GetMannequinPose", lua.create_function(|_, ()| Ok(0))?)?;
    // FUN_140736b40 -> FUN_1404b8870: needs a current residence and the mannequin, then stores the pose and sends 0x050B.
    // There is never a mannequin here, so nothing happens; the argument (a number or numeric string, else 0) is not checked.
    t.set("SetMannequinPose", lua.create_function(|_, _: mlua::MultiValue| Ok(()))?)?;
    // FUN_140733d50: one `{ nId, strPoseName, nModelSequence }` per `HousingMannequinPose.tbl` row, in row order.
    t.set(
        "GetMannequinPoseList",
        lua.create_function(|lua, ()| {
            let list = lua.create_table()?;
            let Some(u) = units(lua) else { return Ok(list) };
            for (id, name, sequence) in &u.housing_tables.mannequin_poses {
                let e = lua.create_table()?;
                e.set("nId", *id)?;
                e.set("strPoseName", name.as_str())?;
                e.set("nModelSequence", *sequence)?;
                list.push(e)?;
            }
            Ok(list)
        })?,
    )?;
    // FUN_140735980: with no current residence (`FUN_1405b1510(*(DAT_140c659f0 + 0x338))`) no value at all;
    // otherwise the `HousingDecorType.tbl` rows (only the "WARPLOT -" ones with a warplot). **PROVISIONAL**: the entries'
    // fields are the ones the stock `HousingDecorate` reads.
    t.set(
        "GetDecorTypeList",
        lua.create_function(|lua, _: mlua::MultiValue| {
            let Some(u) = units(lua).filter(|u| u.current_residence().is_some()) else { return Ok(mlua::MultiValue::new()) };
            let list = lua.create_table()?;
            let warplot = u.has_warplot();
            for (id, name, key) in &u.housing_tables.decor_types {
                if warplot && !key.starts_with("WARPLOT -") {
                    continue;
                }
                let e = lua.create_table()?;
                e.set("nId", *id)?;
                e.set("strName", name.as_str())?;
                // `luaString` (checked against the real client on 2026-12-29).
                e.set("strLuaVariable", key.as_str())?;
                list.push(e)?;
            }
            mlua::IntoLuaMulti::into_lua_multi(list, lua)
        })?,
    )?;
    // FUN_140735880: one table, the decor list (FUN_140734230, argument 1 the name filter) of hook type 0xc, then
    // 0x36, then 0x16; with a warplot (`DAT_140c7dfe0`) of hook type 0x35 alone.
    t.set(
        "GetDecorCatalogList",
        lua.create_function(|lua, filter: Value| {
            let filter = filter_arg(&filter);
            let list = lua.create_table()?;
            let warplot = units(lua).is_some_and(|u| u.has_warplot());
            let hook_types: &[u32] = if warplot { &[0x35] } else { &[0xc, 0x36, 0x16] };
            for &hook_type in hook_types {
                decor_list_into(lua, &list, hook_type, &filter)?;
            }
            Ok(list)
        })?,
    )?;
    // FUN_1407333a0: the plugs of the vendor list 0x0508 set (`DAT_140c659f0 + 0xf8..0x100`), each a
    // `HousingPlugItem.tbl` row built by FUN_1406a6c80 with argument 4 0 ([`vendor_lists`]); a plug id with no row
    // is skipped.
    t.set(
        "GetVendorList",
        lua.create_function(|lua, ()| {
            let list = lua.create_table()?;
            let Some(u) = units(lua) else { return Ok(list) };
            let ids = u.housing_vendor_list.borrow().clone();
            for id in ids {
                let Some(row) = u.housing_tables.plug_items.get(&id) else { continue };
                if let Some(link) = vendor_lists(&u, row) {
                    let plug = plug_item(lua, &u, id, row)?;
                    plug.set("kUpsellLink", link)?;
                    list.push(plug)?;
                }
            }
            Ok(list)
        })?,
    )?;
    // FUN_140736bb0 / FUN_140736c30: with a current residence whose `+0xc0` is not 4, show or hide the 3D move or
    // rotate control (FUN_1404c98f0). There is no scene to show them in, so nothing; no value.
    for name in ["ShowMoveControls", "ShowRotateControls"] {
        t.set(name, lua.create_function(|_, _: mlua::MultiValue| Ok(()))?)?;
    }
    // FUN_140732410 -> FUN_1404b9a20, and FUN_140732450: when that holds, 0x04EC with the residence.
    t.set(
        "CanCrateAllDecor",
        lua.create_function(|lua, _: mlua::MultiValue| Ok(units(lua).is_some_and(|u| u.crate_all_target().is_some())))?,
    )?;
    t.set(
        "CrateAllDecor",
        lua.create_function(|lua, _: mlua::MultiValue| {
            let Some(u) = units(lua) else { return Ok(()) };
            if let Some(residence) = u.crate_all_target() {
                u.push_request(ClientRequest::CrateAllDecor(openstar_wire::CrateAllDecor { residence }));
            }
            Ok(())
        })?,
    )?;
    // FUN_140732390 -> FUN_1404b8f30.
    t.set(
        "PurchaseDecorIntoCrate",
        lua.create_function(|lua, (info, color): (Value, Value)| {
            units(lua).inspect(|u| u.buy_into_crate(int_arg(&info) as u32, int_arg(&color) as u32));
            Ok(())
        })?,
    )?;
    // FUN_140731eb0 / FUN_140731f40 and FUN_140732d70 / FUN_140732e20: a preview decor (`decor`).
    for (name, at_location) in [("PreviewVendorDecor", false), ("PreviewVendorDecorAtLocation", true)] {
        let f = move |lua: &Lua, args: mlua::MultiValue| crate::decor::preview_vendor(lua, &args, at_location);
        t.set(name, lua.create_function(f)?)?;
    }
    for (name, at_location) in [("PreviewCrateDecor", false), ("PreviewCrateDecorAtLocation", true)] {
        let f = move |lua: &Lua, args: mlua::MultiValue| crate::decor::preview_crate(lua, &args, at_location);
        t.set(name, lua.create_function(f)?)?;
    }
    // FUN_140733280: argument 1 (FUN_1400f26a0: an integer, 0 when not a number) packs an inventory location in
    // bits 8..15 and a slot in bits 0..7; 0 does nothing. The item there (FUN_1403ac780) goes to FUN_1404b99b0,
    // which sends 0x04E7 with its guid when the item's `Item2.housingDecorInfoId` (`+0x1d0`) is a
    // `HousingDecorInfo.tbl` row. No residence is needed. No value.
    t.set(
        "AddItemToCrate",
        lua.create_function(|lua, v: Value| {
            let packed = int_arg(&v) as u32;
            if packed == 0 {
                return Ok(());
            }
            let Some(u) = units(lua) else { return Ok(()) };
            let Some(item) = u.item_at(((packed >> 8) & 0xff) as u16, packed & 0xff) else { return Ok(()) };
            let decor = crate::item::data(lua).items.get(&item.item_id).map_or(0, |d| d.housing_decor);
            if decor != 0 && u.housing_tables.decor.iter().any(|r| r.id == decor) {
                u.push_request(ClientRequest::DepositDecorItem(openstar_wire::DepositDecorItem {
                    item_location: item.guid,
                }));
            }
            Ok(())
        })?,
    )?;
    // FUN_140736310: the `HousingPlugItem.tbl` row (FUN_140206c60) as FUN_1406a6c80 builds it, else no value.
    t.set(
        "GetPlugItem",
        lua.create_function(|lua, v: Value| {
            let id = int_arg(&v) as u32;
            let Some(u) = units(lua) else { return Ok(mlua::MultiValue::new()) };
            let Some(row) = u.housing_tables.plug_items.get(&id) else { return Ok(mlua::MultiValue::new()) };
            mlua::IntoLuaMulti::into_lua_multi(plug_item(lua, &u, id, row)?, lua)
        })?,
    )?;
    Ok(())
}

/// `luaL_checkinteger` (`FUN_140056d60`): a number, or a string that converts to one, truncated; else an error.
fn check_integer(v: &Value, arg: usize, name: &str) -> mlua::Result<i64> {
    let n = match v {
        Value::Integer(i) => return Ok(*i),
        Value::Number(n) => Some(*n),
        Value::String(s) => s.to_str().ok().and_then(|s| s.trim().parse::<f64>().ok()),
        _ => None,
    };
    n.map(|n| n as i64).ok_or_else(|| {
        let got = if matches!(v, Value::Nil) { "no value" } else { v.type_name() };
        mlua::Error::runtime(format!("bad argument #{arg} to '{name}' (number expected, got {got})"))
    })
}

/// `FUN_140056bb0`: a string argument, numbers as Lua formats them; anything else reads as `""`.
fn opt_string(lua: &Lua, v: Value) -> String {
    match v {
        Value::String(s) => s.to_string_lossy(),
        Value::Integer(_) | Value::Number(_) => {
            lua.coerce_string(v).ok().flatten().map(|s| s.to_string_lossy()).unwrap_or_default()
        }
        _ => String::new(),
    }
}

/// The current realm id (`DAT_140c635f0 + 0x1680`) the community requests carry; see [`crate::GameInfo::realm_id`].
fn realm_id(lua: &Lua) -> u16 {
    crate::gamelib::game_info(lua).map_or(0, |i| i.realm_id.get())
}

/// `HousingResult`'s `eResult` for a neighbor that is not listed (`NeighborSetPermission`).
const RESULT_NEIGHBOR_NOT_FOUND: i64 = 3;
/// `GuildOperation`'s op for `ReserveCommunityPlot` (`FUN_14057fe90`).
const OP_RESERVE_COMMUNITY_PLOT: u8 = 0x29;
/// `GuildOperation`'s op for `RemoveCommunityPlotReservation` (`FUN_14057ff10`).
const OP_REMOVE_COMMUNITY_PLOT_RESERVATION: u8 = 0x2a;
/// The unit kind the random list requests need the player unit to be (`unit + 0x80`).
pub(crate) const PLAYER_UNIT_KIND: u32 = 20;
/// The least time between two sends of one random list request, in client ms.
const RANDOM_LIST_INTERVAL_MS: u32 = 1000;

/// One neighbor as `FUN_1404b4e40` gives it to `GetNeighborList`.
pub(crate) fn neighbor_table(lua: &Lua, u: &Units, n: &Neighbor) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("nId", n.local_id)?;
    if !n.loaded {
        return Ok(t);
    }
    if n.class_known {
        t.set("nClassId", n.class)?;
        t.set("nPathId", n.path)?;
    }
    // **PROVISIONAL**: the last-online time (`+0xc8`) comes with the character details, which are not built; unset
    // it reads 0.0 (with a time it would be the days since).
    t.set("fLastOnline", 0.0)?;
    if let Some(z) = u.world_zones.get(&n.zone) {
        t.set("strWorldZone", z.name.as_str())?;
    }
    if !n.name.is_empty() {
        t.set("strCharacterName", n.name.as_str())?;
    }
    if !n.realm_name.is_empty() {
        t.set("strRealmName", n.realm_name.as_str())?;
    }
    t.set("nLevel", n.level)?;
    t.set("nFactionId", n.faction)?;
    t.set("ePermissionNeighbor", n.permission)?;
    Ok(t)
}

/// A random list request (`FUN_140736410` / `FUN_140736500`): its own limiter (statics) lets one call through per
/// [`RANDOM_LIST_INTERVAL_MS`] on the client clock (`DAT_140c636a8`), the first always, and counts the call even
/// when the player check then fails; with a player unit of kind 20 the request is queued.
fn random_list_native(lua: &Lua, request: fn() -> ClientRequest) -> mlua::Result<mlua::Function> {
    let last: Rc<Cell<Option<u32>>> = Rc::new(Cell::new(None));
    lua.create_function(move |lua, _: mlua::MultiValue| {
        let Some(u) = units(lua) else { return Ok(()) };
        let now = u.clock();
        if last.get().is_some_and(|t| now.wrapping_sub(t) < RANDOM_LIST_INTERVAL_MS) {
            return Ok(());
        }
        last.set(Some(now));
        if u.player().and_then(|p| u.get(p)).is_some_and(|p| p.kind == PLAYER_UNIT_KIND) {
            u.push_request(request());
        }
        Ok(())
    })
}

/// `RequestRandomVisit` / `RequestRandomCommunityVisit`: the random list entry at `nId` into 0x0531.
fn random_visit(lua: &Lua, v: &Value, community: bool, name: &str) -> mlua::Result<()> {
    let n = check_integer(v, 1, name)? as u32;
    let Some(u) = units(lua) else { return Ok(()) };
    let list = if community { &u.housing_random_communities } else { &u.housing_random_residences };
    let Some(r) = n.checked_sub(1).and_then(|i| list.borrow().get(i as usize).cloned()) else {
        u.fire("HousingResult", vec![EventArg::Str(String::new()), EventArg::Int(RESULT_NEIGHBOR_NOT_FOUND)]);
        return Ok(());
    };
    let mut m = openstar_wire::VisitHousingResidence::default();
    if community {
        m.community = r.ident;
    } else {
        m.character = openstar_wire::CharacterIdentity { realm_id: r.ident.realm_id, character_id: r.ident.id };
    }
    u.push_request(ClientRequest::VisitHousingResidence(m));
    Ok(())
}

/// Adds the neighbor, random list and community natives.
fn add_community_natives(lua: &Lua, t: &Table) -> mlua::Result<()> {
    // FUN_140735cc0: one table per neighbor, newest first.
    t.set(
        "GetNeighborList",
        lua.create_function(|lua, ()| {
            let list = lua.create_table()?;
            let Some(u) = units(lua) else { return Ok(list) };
            let neighbors = u.housing_neighbors.borrow();
            for n in &neighbors.list {
                list.push(neighbor_table(lua, &u, n)?)?;
            }
            Ok(list)
        })?,
    )?;
    // FUN_140735eb0: 0x0512 with no character and the name; no check, no event.
    t.set(
        "NeighborInviteByName",
        lua.create_function(|lua, v: Value| {
            let name = opt_string(lua, v);
            if let Some(u) = units(lua) {
                let name = name.as_str().into();
                let m = openstar_wire::InviteHousingNeighbor { character: Default::default(), name };
                u.push_request(ClientRequest::InviteHousingNeighbor(m));
            }
            Ok(())
        })?,
    )?;
    // FUN_1407360b0: the neighbor by local id, else `HousingResult("", 3)`; then 0x0518 for a permission below 3
    // (unsigned). The local permission waits for the server's 0x0519 op 1.
    t.set(
        "NeighborSetPermission",
        lua.create_function(|lua, (id, permission): (Value, Value)| {
            let id = check_integer(&id, 1, "NeighborSetPermission")? as u32;
            let Some(u) = units(lua) else { return Ok(()) };
            let Some(who) = u.housing_neighbors.borrow().by_local_id(id).map(|n| n.character) else {
                u.fire("HousingResult", vec![EventArg::Str(String::new()), EventArg::Int(RESULT_NEIGHBOR_NOT_FOUND)]);
                return Ok(());
            };
            let permission = check_integer(&permission, 2, "NeighborSetPermission")? as u32;
            if permission < 3 {
                u.push_request(ClientRequest::SetNeighborPermission(openstar_wire::SetNeighborPermission {
                    character: openstar_wire::CharacterIdentity { realm_id: who.0, character_id: who.1 },
                    name: "".into(),
                    permission,
                }));
            }
            Ok(())
        })?,
    )?;
    // FUN_140731be0: whether a listed residence (`DAT_140c7dfc0`..`DAT_140c7dfc8`) is the player's (`+0x20`) and a
    // listed residence (not necessarily the same) is of type 5 (`+0x30`).
    t.set(
        "IsMyResidenceOnCommunity",
        lua.create_function(|lua, ()| {
            let Some(u) = units(lua) else { return Ok(false) };
            let community = u.residences().list.iter().any(|r| r.kind == crate::residence::KIND_COMMUNITY);
            Ok(community && u.own_residence().is_some())
        })?,
    )?;
    t.set(
        "RequestRandomResidenceList",
        random_list_native(lua, || ClientRequest::RequestRandomResidenceList(Default::default()))?,
    )?;
    t.set(
        "RequestRandomCommunityList",
        random_list_native(lua, || ClientRequest::RequestRandomCommunityList(Default::default()))?,
    )?;
    // FUN_140733570 / FUN_140733960: one table per listed entry, `nId` its 1-based place.
    t.set(
        "GetRandomResidenceList",
        lua.create_function(|lua, ()| {
            let list = lua.create_table()?;
            let Some(u) = units(lua) else { return Ok(list) };
            for (i, r) in u.housing_random_residences.borrow().iter().enumerate() {
                let e = lua.create_table()?;
                e.set("nId", i as u32 + 1)?;
                e.set("strCharacterName", r.name.to_string_lossy())?;
                e.set("strResidenceName", r.owner_name.to_string_lossy())?;
                list.push(e)?;
            }
            Ok(list)
        })?,
    )?;
    t.set(
        "GetRandomCommunityList",
        lua.create_function(|lua, ()| {
            let list = lua.create_table()?;
            let Some(u) = units(lua) else { return Ok(list) };
            for (i, r) in u.housing_random_communities.borrow().iter().enumerate() {
                let e = lua.create_table()?;
                e.set("nId", i as u32 + 1)?;
                e.set("strResidenceName", r.name.to_string_lossy())?;
                e.set("strCommunityLeader", r.owner_name.to_string_lossy())?;
                list.push(e)?;
            }
            Ok(list)
        })?,
    )?;
    // FUN_140736630 / FUN_140736700: the entry at `nId` (1-based) into 0x0531's character or community slot, else
    // `HousingResult("", 3)`.
    t.set(
        "RequestRandomVisit",
        lua.create_function(|lua, v: Value| random_visit(lua, &v, false, "RequestRandomVisit"))?,
    )?;
    t.set(
        "RequestRandomCommunityVisit",
        lua.create_function(|lua, v: Value| random_visit(lua, &v, true, "RequestRandomCommunityVisit"))?,
    )?;
    // FUN_140736370: 0x052E with a player unit of kind 20.
    t.set(
        "RequestTakeMeHome",
        lua.create_function(|lua, ()| {
            if let Some(u) = units(lua) {
                if u.player().and_then(|p| u.get(p)).is_some_and(|p| p.kind == PLAYER_UNIT_KIND) {
                    u.push_request(ClientRequest::RequestReturnHome(Default::default()));
                }
            }
            Ok(())
        })?,
    )?;
    // FUN_140736050 / FUN_140736080: 0x0513 with 1 / 0, unconditionally.
    for (name, accept) in [("NeighborInviteAccept", true), ("NeighborInviteDecline", false)] {
        t.set(
            name,
            lua.create_function(move |lua, ()| {
                if let Some(u) = units(lua) {
                    u.push_request(ClientRequest::AnswerNeighborInvite(openstar_wire::AnswerNeighborInvite { accept }));
                }
                Ok(())
            })?,
        )?;
    }
    // FUN_140737ce0: a report on the kept neighbor inviter, nil without one.
    t.set(
        "PrepareInfractionReport",
        lua.create_function(|lua, ()| Ok(crate::incident_report::prepare_for_neighbor_invite(lua)))?,
    )?;
    // FUN_140735fb0 / FUN_140736180: the neighbor by local id (`FUN_1404b7220`), else `HousingResult("", 3)`; then
    // 0x0515 with its character and no name, or 0x0531 with its character in the character slot.
    for (name, evict) in [("NeighborEvict", true), ("VisitNeighborResidence", false)] {
        t.set(
            name,
            lua.create_function(move |lua, v: Value| {
                let id = check_integer(&v, 1, name)? as u32;
                let Some(u) = units(lua) else { return Ok(()) };
                let Some(who) = u.housing_neighbors.borrow().by_local_id(id).map(|n| n.character) else {
                    u.fire("HousingResult", vec![EventArg::Str(String::new()), EventArg::Int(RESULT_NEIGHBOR_NOT_FOUND)]);
                    return Ok(());
                };
                let character = openstar_wire::CharacterIdentity { realm_id: who.0, character_id: who.1 };
                u.push_request(if evict {
                    ClientRequest::EvictHousingNeighbor(openstar_wire::EvictHousingNeighbor { character, name: "".into() })
                } else {
                    ClientRequest::VisitHousingResidence(openstar_wire::VisitHousingResidence {
                        character,
                        ..Default::default()
                    })
                });
                Ok(())
            })?,
        )?;
    }
    // FUN_140737350 -> FUN_14057fe90: with a community, 0x04B1 op 0x29 with the plot index. **PROVISIONAL**: a
    // negative index is sign-extended into `arg_u64`.
    t.set(
        "ReserveCommunityPlot",
        lua.create_function(|lua, v: Value| {
            let index = int_arg(&v) as i32;
            let (Some(u), Some((id, _))) = (units(lua), community(lua)) else { return Ok(()) };
            u.push_request(ClientRequest::GuildOperation(openstar_wire::GuildOperation {
                guild: openstar_wire::GuildIdentity { realm_id: realm_id(lua), guild_id: id },
                arg_u32: 0,
                arg_u64: i64::from(index) as u64,
                arg_str: "".into(),
                op: OP_RESERVE_COMMUNITY_PLOT,
            }));
            Ok(())
        })?,
    )?;
    // FUN_140737400 -> FUN_14057ff10: with a community, 0x04B1 op 0x2a with the string argument in the text slot.
    t.set(
        "RemoveCommunityPlotReservation",
        lua.create_function(|lua, v: Value| {
            let who = opt_string(lua, v);
            let (Some(u), Some((id, _))) = (units(lua), community(lua)) else { return Ok(()) };
            u.push_request(ClientRequest::GuildOperation(openstar_wire::GuildOperation {
                guild: openstar_wire::GuildIdentity { realm_id: realm_id(lua), guild_id: id },
                arg_u32: 0,
                arg_u64: 0,
                arg_str: who.as_str().into(),
                op: OP_REMOVE_COMMUNITY_PLOT_RESERVATION,
            }));
            Ok(())
        })?,
    )?;
    // 0x140737c70: the player is the community's leader (rank 0, `guild + 0x304`). 0x1407378a0 / 0x140737940 /
    // 0x140737800: the player's rank has `GuildPermission.tbl` bit 1 / 14 / 31. All false without a community.
    t.set(
        "CanRenameCommunity",
        lua.create_function(|lua, ()| Ok(community_guild(lua).is_some_and(|g| g.my_rank == 0)))?,
    )?;
    for (name, bit) in [
        ("CanReserveCommunityPlot", 1),
        ("CanRevokeCommunityPlotReservations", 14),
        ("CanSetCommunityPrivacyLevel", 31),
    ] {
        t.set(name, lua.create_function(move |lua, ()| Ok(community_guild(lua).is_some_and(|g| g.my_rank_has(bit))))?)?;
    }
    // FUN_140737470: `{ bHasReservation, nPlotIndex }`, the index only with a reservation: the player's roster
    // entry in the community (`FUN_14057ff90`), its `+0x50` not 0xffffffff.
    t.set(
        "GetReservedCommunityPlotIndex",
        lua.create_function(|lua, ()| {
            let r = lua.create_table()?;
            let plot = community_guild(lua).map_or(u32::MAX, |g| g.my_reserved_plot);
            if plot != u32::MAX {
                r.set("nPlotIndex", plot)?;
            }
            r.set("bHasReservation", plot != u32::MAX)?;
            Ok(r)
        })?,
    )?;
    // FUN_1407365f0: 0x052A with a player unit of kind 20.
    t.set(
        "RequestCommunityPlacedResidencesList",
        lua.create_function(|lua, ()| {
            let Some(u) = units(lua) else { return Ok(()) };
            if u.player().and_then(|p| u.get(p)).is_some_and(|p| p.kind == PLAYER_UNIT_KIND) {
                u.push_request(ClientRequest::RequestHousingPlacedResidences(Default::default()));
            }
            Ok(())
        })?,
    )?;
    // FUN_140736990: with a community, 0x0531 with it in the community slot.
    t.set(
        "RequestCommunityVisit",
        lua.create_function(|lua, ()| {
            let (Some(u), Some((id, _))) = (units(lua), community(lua)) else { return Ok(()) };
            u.push_request(ClientRequest::VisitHousingResidence(openstar_wire::VisitHousingResidence {
                community: openstar_wire::HousingIdentity { realm_id: realm_id(lua), id },
                ..Default::default()
            }));
            Ok(())
        })?,
    )?;
    // FUN_140736950 -> FUN_1404b6b90: with a community, 0x052B with the player's residence, listed or as 0x010E gave it,
    // and the 1-based plot less 1 (0xffffffff for one that is no number).
    t.set(
        "RequestCommunityPlacement",
        lua.create_function(|lua, plot: Value| {
            let (Some(u), Some(_)) = (units(lua), community(lua)) else { return Ok(()) };
            let owned = u.housing_basics.get().owned_residence_id;
            let id = u.own_residence().or((owned != 0).then(|| (realm_id(lua), owned)));
            if let Some((realm_id, id)) = id {
                let plot = if matches!(plot, Value::Integer(_) | Value::Number(_) | Value::String(_)) { int_arg(&plot) } else { 0 };
                u.push_request(ClientRequest::RequestCommunityPlacement(openstar_wire::RequestCommunityPlacement {
                    residence: openstar_wire::HousingIdentity { realm_id, id },
                    plot_index: (plot as u32).wrapping_sub(1),
                }));
            }
            Ok(())
        })?,
    )?;
    // FUN_1404b6c80: with a community, 0x04EA with the player's listed residence.
    t.set(
        "RequestCommunityRemoveResidence",
        lua.create_function(|lua, _: mlua::MultiValue| {
            let (Some(u), Some(_)) = (units(lua), community(lua)) else { return Ok(()) };
            if let Some((realm_id, id)) = u.own_residence() {
                let residence = openstar_wire::HousingIdentity { realm_id, id };
                u.push_request(ClientRequest::RequestCommunityRemoveResidence(
                    openstar_wire::RequestCommunityRemoveResidence { residence },
                ));
            }
            Ok(())
        })?,
    )?;
    // FUN_1407376f0: with a community, 0x0538 for `Public` (0) or `Private` (3) only.
    t.set(
        "SetCommunityPrivacyLevel",
        lua.create_function(|lua, v: Value| {
            let level = int_arg(&v) as i32;
            if level != 0 && level != 3 {
                return Ok(());
            }
            let (Some(u), Some((id, _))) = (units(lua), community(lua)) else { return Ok(()) };
            u.push_request(ClientRequest::SetCommunityPrivacy(openstar_wire::SetCommunityPrivacy {
                community: openstar_wire::HousingIdentity { realm_id: realm_id(lua), id },
                private: level == 3,
            }));
            Ok(())
        })?,
    )?;
    Ok(())
}

/// `HousingLib`. Natives not built here raise the catalogue's errors.
#[derive(Default)]
pub struct HousingLib;

/// `GameFormula.tbl` row with a community's rename cost (`FUN_1407379f0`).
const COMMUNITY_RENAME_FORMULA: u32 = 0x95b;

/// Account currency 9, Service Tokens.
const SERVICE_TOKENS: i32 = 9;

/// The first community (`GuildType` 7) in the guild list (`FUN_140731c90`'s search): its id and flags.
fn community(lua: &Lua) -> Option<(u64, u32)> {
    let u = units(lua)?;
    let g = u.guilds();
    g.list().iter().find(|g| g.kind == 7).map(|g| (g.id, g.flags))
}

/// The first community, as [`community`] finds it.
fn community_guild(lua: &Lua) -> Option<crate::guild::Guild> {
    let u = units(lua)?;
    let g = u.guilds();
    g.list().iter().find(|g| g.kind == 7).cloned()
}

/// `FUN_1404b87b0`, the `RenameCommunity` confirm button's request: 0x0788 for the player's community, which only its
/// leader may rename. The `HousingLib.HousingResult_*` of the button's `CommunityRenameResult`: 0x40 when it was sent.
pub(crate) fn rename_community(lua: &Lua, name: &str, use_alternate_cost: bool) -> i64 {
    const INVALID_PERMISSIONS: i64 = 0xe;
    const NO_COMMUNITY: i64 = 0x38;
    const SENT: i64 = 0x40;
    let (Some(u), Some(guild)) = (units(lua), community_guild(lua)) else { return NO_COMMUNITY };
    if guild.my_rank != 0 {
        return INVALID_PERMISSIONS;
    }
    u.push_request(ClientRequest::RenameCommunity(openstar_wire::RenameCommunity {
        community: openstar_wire::GuildIdentity { realm_id: realm_id(lua), guild_id: guild.id },
        name: name.into(),
        use_alternate_cost,
    }));
    SENT
}

impl ApiModule for HousingLib {
    fn name(&self) -> &'static str {
        "HousingLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        // FUN_140736a50: Lua truthiness of argument 1.
        t.set(
            "SetEditMode",
            lua.create_function(|lua, v: Value| {
                let on = !matches!(v, Value::Nil | Value::Boolean(false));
                units(lua).filter(|u| u.residences().edit_mode != on).inspect(|u| u.set_edit_mode(on));
                Ok(())
            })?,
        )?;
        t.set("IsInEditMode", lua.create_function(|lua, ()| Ok(units(lua).is_some_and(|u| u.residences().edit_mode)))?)?;
        t.set("GetResidenceCount", lua.create_function(|lua, ()| Ok(units(lua).map_or(0, |u| u.residences().list.len())))?)?;
        t.set(
            "IsResidenceOwner",
            lua.create_function(|lua, ()| Ok(units(lua).is_some_and(|u| u.housing_basics.get().owned_residence_id != 0)))?,
        )?;
        // 0x140731c90: whether the guild list (`DAT_140c7de18`) has a community (type 7).
        t.set("HasCommunity", lua.create_function(|lua, ()| Ok(community(lua).is_some()))?)?;
        // FUN_140737680: the community's privacy, `Private` (3) when its flag 0x10 (`guild + 0x14`) is set, else
        // `Public` (0); `Public` (0) without a community.
        t.set(
            "GetCommunityPrivacyLevel",
            lua.create_function(|lua, ()| {
                Ok(community(lua).map_or(0, |(_, flags)| if flags & 0x10 != 0 { 3 } else { 0 }))
            })?,
        )?;
        // FUN_1407379f0: with a community, `{ monCreditCost, monServiceTokenCost }` from `GameFormula` 0x95b
        // (`dataint0` credits, `dataint01` Service Tokens: money type 15, account currency 9; 0 without the row);
        // no value at all without one (its nil is not among the 0 results it returns).
        t.set(
            "GetCommunityRenameCosts",
            lua.create_function(|lua, ()| {
                let Some(u) = units(lua).filter(|_| community(lua).is_some()) else { return Ok(mlua::MultiValue::new()) };
                let t = lua.create_table()?;
                t.set("monCreditCost", Money::credits(i64::from(u.formulas().int(COMMUNITY_RENAME_FORMULA, 0, 0))))?;
                t.set(
                    "monServiceTokenCost",
                    Money::account(SERVICE_TOKENS, i64::from(u.formulas().int(COMMUNITY_RENAME_FORMULA, 1, 0))),
                )?;
                Ok(mlua::MultiValue::from_vec(vec![Value::Table(t)]))
            })?,
        )?;
        // FUN_1407367d0 / FUN_140736890: 0x0531 with only the character / community name set; an empty name fires
        // `HousingResult("", 3)` / `HousingResult("", 62)` (format `Si`) instead.
        for (name, result, by_character) in [("RequestVisitPlayer", 3, true), ("RequestVisitCommunityByName", 62, false)]
        {
            t.set(
                name,
                lua.create_function(move |lua, v: Value| {
                    let Some(u) = units(lua) else { return Ok(()) };
                    let text = match &v {
                        Value::String(s) => s.to_string_lossy().to_string(),
                        Value::Integer(i) => i.to_string(),
                        Value::Number(n) => n.to_string(),
                        _ => String::new(),
                    };
                    if text.is_empty() {
                        u.fire("HousingResult", vec![EventArg::Str(String::new()), EventArg::Int(result)]);
                        return Ok(());
                    }
                    let mut m = openstar_wire::VisitHousingResidence::default();
                    if by_character {
                        m.character_name = text.as_str().into();
                    } else {
                        m.community_name = text.as_str().into();
                    }
                    u.push_request(ClientRequest::VisitHousingResidence(m));
                    Ok(())
                })?,
            )?;
        }
        t.set("GetControlMode", lua.create_function(|lua, ()| Ok(units(lua).map_or(CONTROL_LOCAL, |u| u.control_mode())))?)?;
        // FUN_140736d30: with a residence whose `+0xc0` is not 4, stores argument 1 (a number, else 0) at
        // `DAT_140c659f8 + 0xd4` and passes it to the placement control; nothing otherwise. No error either way.
        t.set(
            "SetControlMode",
            lua.create_function(|lua, mode: Value| {
                let Some(u) = units(lua) else { return Ok(()) };
                if u.with_current_residence(|r| r.customization != 4) == Some(true) {
                    u.residences.borrow_mut().control_mode = Some(int_arg(&mode) as u32);
                }
                Ok(())
            })?,
        )?;
        // The dye set is empty (see the module notes).
        t.set("GetDecorColorOptions", lua.create_function(|lua, ()| decor_color_options(lua))?)?;
        // FUN_140736230.
        t.set("GetResidence", lua.create_function(|lua, ()| crate::residence::current_residence_value(lua))?)?;
        // FUN_1407363b0: 0x0525 with the current residence's `+0x08` / `+0x10` and kind 0.
        t.set(
            "RequestVendorList",
            lua.create_function(|lua, ()| {
                let Some(u) = units(lua) else { return Ok(()) };
                if let Some(residence) = u.with_current_residence(|r| r.wire_id()) {
                    u.push_request(ClientRequest::RequestPlugCatalog(openstar_wire::RequestPlugCatalog { residence, kind: 0 }));
                }
                Ok(())
            })?,
        )?;
        // FUN_140736270: the current residence's plot `n` (1-based, `+0xe8`, `0xc0` bytes each, count `+0x110`) as
        // a plot object (`FUN_1406a5110`). **PROVISIONAL**: no value for a plot that is not there.
        t.set("GetPlot", lua.create_function(|lua, n: Value| crate::residence::plot_value(lua, int_arg(&n)))?)?;
        // FUN_140731a20: the current world's `World.tbl` row (`FUN_14024acc0`); false without one, else whether its
        // type is at most 7 and in the mask 0xa4 (types 2, 5 and 7).
        t.set(
            "IsHousingWorld",
            lua.create_function(|lua, ()| {
                let Some(u) = units(lua) else { return Ok(false) };
                let world = crate::gamelib::game_info(lua).map_or(0, |i| i.world_id.get());
                Ok(u.map_zones().world_type(world).is_some_and(|t| t <= 7 && (0xa4u32 >> t) & 1 != 0))
            })?,
        )?;
        // FUN_140731ad0: whether the current residence's owner at `+0x20` is the player's id at `DAT_140c635f0 + 0x16a0`.
        t.set(
            "IsOnMyResidence",
            lua.create_function(|lua, _: mlua::MultiValue| {
                Ok(units(lua).is_some_and(|u| u.with_current_residence(|r| u.is_own_residence(r)) == Some(true)))
            })?,
        )?;
        // 0x140731b30: with a community among the guilds (`DAT_140c7de18`, type 7 at `+0x10`), whether a listed
        // residence (`DAT_140c7dfc0`..`DAT_140c7dfc8`) of type 5 (`+0x30`) belongs to it (`+0x28` against the
        // community's id).
        t.set(
            "IsOnMyCommunity",
            lua.create_function(|lua, ()| {
                Ok(units(lua).is_some_and(|u| u.residences().list.iter().any(|r| u.is_own_community(r))))
            })?,
        )?;
        t.set(
            "RefreshUI",
            lua.create_function(|lua, ()| {
                if let Some(u) = units(lua) {
                    u.refresh_housing_ui();
                }
                Ok(())
            })?,
        )?;
        add_decor_natives(lua, &t)?;
        add_community_natives(lua, &t)?;
        crate::catalog::set_library_constants(lua, &t, "HousingLib")?;
        Ok(t)
    }
}
