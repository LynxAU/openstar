//! `Game.Decor`, a piece of housing decor: one that is placed on a residence ([`crate::residence`]), one being edited,
//! or the preview `HousingLib.PreviewVendorDecor` / `PreviewCrateDecor` puts there.
//!
//! The object (`FUN_1406ae160`) holds a 32-bit handle at `+0x08` and a 64-bit decor id at `+0x10`, the id of the
//! decor the handle finds when the object is made (its `+0x58`), else 0. Every method finds the decor again: by
//! the handle when the id is 0 (`FUN_1404c9b90`: the plot `handle >> 24` in the housing state's plot list
//! `DAT_140c659f8 + 0x70`, then the decor in it), else by the id (`FUN_1404b6e50`).
//!
//! `PreviewVendorDecor(idDecorInfo)` (`FUN_140731eb0` -> `FUN_1404b7d40`) and `PreviewCrateDecor(idLow, idHi)`
//! (`FUN_140732d70` -> `FUN_1404b7ec0`) read their arguments as integers (`FUN_1400f26a0`: 0 when absent or not a
//! number) and ask the current residence (`FUN_1405b1510(&DAT_140c7dfb0)`) to place a preview, by the decor info's hook
//! type (0xc, 0x16, 0x35 or 0x36). They always return a `Game.Decor`, never nil: with no residence the handle is 0. The
//! `...AtLocation` two (`FUN_140731f40` / `FUN_140732e20`) take a place, three angles in degrees and a scale more.
//!
//! What the methods (table `0x140c5dc40`) give for a decor they do not find: `GetName` (`FUN_1406ae240`) `""`; `GetId`
//! (`FUN_1406ae360`) `0, 0`; `GetHandle` (`FUN_1406ae430`) the handle; `GetDecorInfoId` / `GetDecorType` /
//! `GetHookType` 0; `GetBuffSpell`, `GetDecorIconInfo`, `GetAttachedUnit`, the colours, `GetChildren` and `GetParent`
//! nil; `IsPreview` true; the other checks false; and nothing for the edit actions.
//!
//! The edit natives (`SetPosition`, `SetRotation`, `SetScale`, `SetColor`, `Translate`, `Rotate`, `ResetOrientation`)
//! need their object's decor, the current residence and a decor being edited, and change the one being edited
//! (`DAT_140c659f8 + 200`), whichever object they are called on. `Select` (`FUN_1406afce0`) first gives up every edit
//! and preview (`FUN_1405aaeb0`), then takes its decor by id: a preview is gone by then. `Deselect` (`FUN_1406afda0`)
//! only lets go of the decor, `CancelTransform` (`FUN_1406afed0`) also undoes what was done to it.
//!
//! An edit is kept beside the saved transform and colour (`+0x90..+0xac` against `+0x200..+0x21c`, `+0x2a0` against
//! `+0x2a4`) until `Place` (`FUN_1406af9f0`) sends it as 0x050B UpdateHousingDecor
//! (`spec/protocol/0x050B-UpdateHousingDecor.md`), which the server answers with 0x04DE. A colour other than the saved
//! one is not placed that way (`GenericError` 0x67): it is paid for on a confirm button
//! ([`Units::confirm_decor_color`], [`Units::buy_preview`]). `Place` puts the decor linked to its own in the same
//! message. A decor that was not changed sends nothing and fires `HousingMyResidenceDecorChanged(decor)`
//! (`FUN_1404b92a0`); one in a bad place gives `GenericError` 0x67. `Crate` (`FUN_1406afe60`) sends the decor and the
//! unlinking of those linked to it at once.
//!
//! A place is good (`ValidatePlacement`, `FUN_1406b0a20` -> `FUN_1404c2a60`) for a decor outside while it is above the
//! line under which houses are and at most `GameFormula` 976 above the surface, for one inside while it is below that
//! line; a warplot's always is. A move to a bad place is not made, but the decor is not valid until the next good one.
//!
//! Events from the mouse in the scene, with no scene to raise them here: [`Units::decor_clicked`]
//! (`HousingFreePlaceDecorSelected` / `HousingFreePlaceDecorQuery`), [`Units::decor_drag`]
//! (`HousingFreePlaceDecorMoveBegin` / `MoveEnd`) and [`Units::cancel_decor_edit`] (`HousingFreePlaceDecorCancelled`).
//! Their conditions are the client's; the host calls them when it can tell what is under the mouse. What an addon moves
//! by itself fires `HousingFreePlaceDecorMoving(decor)`, and for a preview `HousingFreePlaceDecorPlaced(decor)`, or
//! `HousingHookDecorPlaced(decor)` for one on a hook (`FUN_1404c19c0`).
//!
//! **PROVISIONAL**, what the object that holds the edit (its class is not read) does with a change, and the scene:
//! - **A deliberate deviation**: a preview without a place starts where the player stands, turned as the world is. The client
//!   puts it where its housing manager's cursor is (`DAT_140c659f0 + 0xb0`, `FUN_1404b7d40`), which follows the mouse, and at
//!   the world's origin, far from the plot, before there is one (`spec/rules/housing.md` section 4.2). There is no such cursor
//!   here, and from the origin no small move leads to a place that is allowed. With the player off the residence it stands at
//!   the residence's own origin and is not valid until it is moved.
//!   **To undo**: this stands only until the housing cursor is built (mouse placement of decor); start the preview at the
//!   cursor then, as the client does, and take this deviation out here and in `docs/LUA_API.md`.
//! - A place below `GameFormula` 1099 `datafloat01` is not good. The zone of the ground under a decor, the box about the arrival point and the plugs that allow no
//!   decor (`FUN_1404c3730`) are not checked.
//! - `Translate` and `Rotate` go along the decor's own axes in the `Local` control mode, else the residence's; a scale is
//!   kept within the decor's; decor linked to the one that moves stay where they are.
//! - `GetDecorIconInfo` says the decor is off the screen, as nothing draws it. `IsChair` (`+0x28c`) and `IsUsable`
//!   (`+0x290`) are false: what sets the two flags is not read.
//! - The decor being edited is let go when the server's record of it comes. The plot a decor stands on is only known for
//!   one the server placed.

use mlua::{IntoLua, IntoLuaMulti, Lua, MetaMethod, MultiValue, UserData, UserDataMethods, Value};
use openstar_wire::{DecorEntry, UpdateHousingDecor};

use crate::buff::LuaSpell;
use crate::confirm::{bad_arg, truthy};
use crate::housing::{int_arg, number_arg, DecorInfoRow};
use crate::residence::{id_halves, Residence, ERROR_DECOR_PLACE};
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, LuaUnit, Units};

/// `HousingLib.CodeEnumDecorHookType`: a decor's local kind (`+0x80`).
pub const KIND_WALLPAPER: u32 = 4;
const KIND_FREE_PLACE: u32 = 5;
const KIND_WARPLOT: u32 = 6;
const KIND_HOOK: u32 = 7;
pub const KIND_CRATE: u32 = 8;
const KIND_LANDSCAPE: u32 = 9;
const KIND_MANNEQUIN: u32 = 10;

/// `CodeEnumConfirmButtonType.DecorColorShift` and `PurchaseDecorColorShift`.
const CONFIRM_DECOR_COLOR: i64 = 38;
const CONFIRM_BUY_DECOR: i64 = 39;

/// 0x050B's `mode`.
pub(crate) const MODE_PLACE: u8 = 0;
pub(crate) const MODE_MODIFY: u8 = 1;
pub(crate) const MODE_DESTROY: u8 = 2;
/// `plot_index` of a decor that stands on no plot.
const NO_PLOT: u32 = 0x7fff_ffff;
/// `GameFormula.tbl` row whose `datafloat0` is how far above the surface decor may stand, and the value without the row.
const OUTSIDE_HEIGHT_FORMULA: u32 = 0x3d0;
const OUTSIDE_HEIGHT_DEFAULT: f32 = 30.0;
/// `ResidenceCustomizationMode` in which a click on nothing is not a query (`FUN_1405ad3b0`).
const CUSTOMIZATION_NO_QUERY: u32 = 1;

/// The local kind of 0x04DE's `wire_decor_type`; `None` for one the client skips.
pub(crate) fn kind_of_wire(wire: u32) -> Option<u32> {
    Some(match wire {
        0 => KIND_CRATE,
        2 => KIND_HOOK,
        3 => KIND_WALLPAPER,
        4 => KIND_FREE_PLACE,
        6 => KIND_LANDSCAPE,
        7 => KIND_WARPLOT,
        8 => KIND_MANNEQUIN,
        _ => return None,
    })
}

/// The local kind of a preview, by its `HousingDecorInfo.hookTypeId`.
fn preview_kind(hook_type: u32) -> Option<u32> {
    Some(match hook_type {
        0xc => KIND_FREE_PLACE,
        0x16 => KIND_LANDSCAPE,
        0x35 => KIND_WARPLOT,
        0x36 => KIND_MANNEQUIN,
        _ => return None,
    })
}

/// The `wire_decor_type` a decor is placed as, by its `hookTypeId` (`FUN_1404b92a0`).
fn wire_type(hook_type: u32) -> u32 {
    match hook_type {
        0xc => 4,
        0x16 => 6,
        0x35 => 7,
        0x36 => 8,
        _ => 2,
    }
}

/// The transform of a residence's surface (`FUN_1405b0600`), which the places of its decor are relative to: the middle of
/// plot 0's world socket, 715 below the world's origin, turned by the property's facing.
pub(crate) struct Surface {
    pub position: [f32; 3],
    rotation: [f32; 4],
}

/// The height every residence's surface has.
const SURFACE_HEIGHT: f32 = -715.0;

impl Surface {
    /// `None` without the socket. **PROVISIONAL**: the angle of `housingFacingEnum`, which the decompilation loses. For 2, the
    /// facing of every property in use, it is a quarter turn: the real client gave the world's origin as
    /// `(1440, 715, -1472)` turned by -90 on property 35 (2026-12-29). 0, 1 and 3 are taken as north, south and west.
    pub(crate) fn of(p: &crate::housing::PropertyRow) -> Option<Surface> {
        if p.main_bounds == [0; 4] {
            return None;
        }
        let edge = |i: usize| (p.main_bounds[i] as f32 / 2048.0 - 0.5) * 65536.0;
        let yaw = match p.facing {
            0 => 0.0,
            1 => 180.0,
            2 => 90.0,
            _ => 270.0,
        };
        let position = [(edge(2) + edge(0)) * 0.5, SURFACE_HEIGHT, (edge(3) + edge(1)) * 0.5];
        Some(Surface { position, rotation: rotation_of([0.0, 0.0, yaw]) })
    }

    /// The place of `at` in the world, turned as the world is.
    pub(crate) fn place(&self, at: [f32; 3]) -> Transform {
        let [x, y, z, w] = self.rotation;
        let rotation = [-x, -y, -z, w];
        let position = turn(rotation, std::array::from_fn(|i| at[i] - self.position[i]));
        Transform { position, rotation, scale: 1.0 }
    }
}

/// Where a decor stands, relative to its residence's surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub position: [f32; 3],
    /// A quaternion, x, y, z, w.
    pub rotation: [f32; 4],
    pub scale: f32,
}

impl Default for Transform {
    fn default() -> Transform {
        Transform { position: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: 1.0 }
    }
}

/// A decor on a residence.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Decor {
    /// `+0x1f0`.
    pub handle: u32,
    /// `+0x58`: 0 for a preview from the vendor.
    pub id: u64,
    /// `+0x60`: the `HousingDecorInfo.tbl` id, or the `HousingWallpaperInfo.tbl` id of a wallpaper.
    pub info: u32,
    /// `+0x80`: `CodeEnumDecorHookType`.
    pub kind: u32,
    pub type_data: u32,
    pub sector: u32,
    pub hook_index: u32,
    /// `+0x7c`: the plot it stands on.
    pub plot: u32,
    pub saved: Transform,
    pub edited: Transform,
    /// The unit that stands for it, 0 for none.
    pub unit: u32,
    /// The decor it is linked to, 0 for none.
    pub parent: u64,
    /// `ColorShift.tbl` ids: the saved one, and the one being tried.
    pub color: u32,
    pub edited_color: u32,
    /// `+0x130`.
    pub preview: bool,
    /// Whether it has been given a place.
    pub positioned: bool,
    /// Whether the last place it was given was not good, so that it stayed where it was.
    pub refused: bool,
}

impl Decor {
    pub(crate) fn revert(&mut self) {
        self.edited = self.saved;
        self.edited_color = self.color;
        self.refused = false;
    }

    /// Whether it stands in a house, by the inside's height (`FUN_1404c19c0`); a warplot's never does.
    pub(crate) fn is_inside(&self, line: f32) -> bool {
        self.kind != KIND_WARPLOT && self.edited.position[1] < line
    }

    /// `ValidatePlacement` (`+0x284` and `+0x288`): it has a place, and the last one it was given was good.
    fn placement_valid(&self) -> bool {
        self.positioned && !self.refused
    }

    /// Whether it can be moved about (`FUN_1404c5930`).
    fn is_free(&self) -> bool {
        matches!(self.kind, KIND_FREE_PLACE | KIND_WARPLOT | KIND_LANDSCAPE | KIND_MANNEQUIN)
    }
}

/// The quaternion of a pitch, a roll and a yaw in degrees (`FUN_140731f40`): roll about z, then pitch about x, then yaw about
/// y (`FUN_1408fe3d0` is the sine and `FUN_1408fc950` the cosine, by the matrix `FUN_1405b0600` makes of them).
fn rotation_of([pitch, roll, yaw]: [f64; 3]) -> [f32; 4] {
    let half = |deg: f64| (deg as f32 * std::f32::consts::PI * 0.005_555_555_7 * 0.5).sin_cos();
    let ((sp, cp), (sr, cr), (sy, cy)) = (half(pitch), half(roll), half(yaw));
    [
        cr * cy * sp + sy * cp * sr,
        cr * sy * cp - cy * sp * sr,
        cy * cp * sr - cr * sy * sp,
        cr * cy * cp + sy * sp * sr,
    ]
}

/// The pitch, roll and yaw of a quaternion in degrees, [`rotation_of`] backwards.
fn angles_of([x, y, z, w]: [f32; 4]) -> [f64; 3] {
    let [x, y, z, w] = [x, y, z, w].map(f64::from);
    let pitch = (2.0 * (x * w - y * z)).clamp(-1.0, 1.0).asin();
    let yaw = (2.0 * (x * z + y * w)).atan2(1.0 - 2.0 * (x * x + y * y));
    let roll = (2.0 * (x * y + z * w)).atan2(1.0 - 2.0 * (x * x + z * z));
    [pitch, roll, yaw].map(f64::to_degrees)
}

fn multiply([ax, ay, az, aw]: [f32; 4], [bx, by, bz, bw]: [f32; 4]) -> [f32; 4] {
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// `v` turned by `q`.
fn turn(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let back = [-q[0], -q[1], -q[2], q[3]];
    let [x, y, z, _] = multiply(multiply(q, [v[0], v[1], v[2], 0.0]), back);
    [x, y, z]
}

/// The 0x050B entry of `d` as it is being edited (`FUN_1404b89a0`), of wire type `wire`.
fn entry(u: &Units, r: &Residence, d: &Decor, wire: u32) -> DecorEntry {
    let known = (!d.preview && d.edited == d.saved).then_some(d.plot);
    let plot_index = known.unwrap_or(if d.is_inside(u.inside_height()) { 0 } else { NO_PLOT });
    DecorEntry {
        residence: r.wire_id(),
        decor_id: d.id,
        decor_type: wire,
        type_data: d.type_data,
        hook_sector: d.sector,
        hook_index: d.hook_index,
        plot_index,
        scale: d.edited.scale,
        position: d.edited.position,
        rotation: d.edited.rotation,
        info_id: d.info,
        unit_id: 0,
        parent_decor_id: d.parent,
        color: d.edited_color as u16,
    }
}

impl Units {
    /// The `HousingDecorInfo.tbl` row `id`.
    pub(crate) fn decor_row(&self, id: u32) -> Option<&DecorInfoRow> {
        self.housing_tables.decor.get(*self.housing_decor_rows.get(&id)?)
    }

    /// 0x050B with one entry.
    pub(crate) fn send_decor(&self, mode: u8, entry: DecorEntry, service_tokens: bool) {
        self.send_batch(mode, vec![(entry, service_tokens)]);
    }

    /// 0x050B with what was queued (`FUN_1404b95d0`), if anything was.
    fn send_batch(&self, mode: u8, batch: Vec<(DecorEntry, bool)>) {
        if !batch.is_empty() {
            let (entries, flags) = batch.into_iter().unzip();
            self.push_request(ClientRequest::UpdateHousingDecor(UpdateHousingDecor { mode, entries, flags }));
        }
    }

    /// Whether the decor `d` may be moved to the height `y` (`FUN_1404c2a60`): one that stays at its height always may, any other
    /// stays on the side of the line it is saved on, a preview on the one it started on.
    fn height_valid(&self, d: &Decor, y: f32) -> bool {
        let line = self.inside_height();
        let same = d.positioned && y == d.edited.position[1];
        d.kind == KIND_WARPLOT || same || (self.height_allowed(y) && (y < line) == (d.saved.position[1] < line))
    }

    /// Whether decor may stand at the height `y`, outside or inside.
    fn height_allowed(&self, y: f32) -> bool {
        let line = self.inside_height();
        let highest = self.formulas().row(OUTSIDE_HEIGHT_FORMULA).map_or(OUTSIDE_HEIGHT_DEFAULT, |r| r.floats[0]);
        self.inside_floor() < y && y != line && y <= highest
    }

    /// The entry of `d` as it is now; a mannequin's preview gets the first free slot, in pose 1.
    fn decor_entry_of(&self, r: &Residence, d: &Decor) -> DecorEntry {
        let mut e = entry(self, r, d, wire_type(self.decor_row(d.info).map_or(0, |row| row.hook_type)));
        if d.preview && d.kind == KIND_MANNEQUIN {
            let taken = |n: &u32| r.placed().any(|o| o.kind == KIND_MANNEQUIN && o.type_data & 0xffff == *n);
            e.type_data = (0..).find(|n| !taken(n)).unwrap_or(0) | 0x10000;
        }
        e
    }

    /// `Decor:Place([bUseServiceTokens])` (`FUN_1406af9f0`): a preview from the vendor is bought ([`Units::buy_preview`]),
    /// any other decor put where it is now, with those linked to it.
    pub(crate) fn place_decor(&self, handle: u32, id: u64, service_tokens: bool) {
        let Some((handle, unpaid, vendor)) = self.residences.borrow().decor(handle, id).map(|(_, d)| {
            (d.handle, d.edited_color != 0 && d.edited_color != d.color, d.preview && d.id == 0)
        }) else {
            return;
        };
        if unpaid {
            return self.generic_error(ERROR_DECOR_PLACE);
        }
        if vendor {
            return self.buy_preview(handle, service_tokens);
        }
        let mut batch = Vec::new();
        self.queue_decor(handle, false, &mut batch);
        for linked in self.linked_decor(handle) {
            self.queue_decor(linked, false, &mut batch);
        }
        self.send_batch(MODE_MODIFY, batch);
    }

    /// The decor linked to `handle`, and those linked to them (`FUN_1406b0f90`).
    fn linked_decor(&self, handle: u32) -> Vec<u32> {
        let mut found = vec![handle];
        let mut next = 0;
        while let Some(&parent) = found.get(next) {
            next += 1;
            let id = self.residences.borrow().decor(parent, 0).map_or(0, |(_, d)| d.id);
            for (child, _) in self.decor_children(id) {
                if !found.contains(&child) {
                    found.push(child);
                }
            }
        }
        found.split_off(1)
    }

    /// `FUN_1404b92a0` with argument 3 clear: queues the decor as it is now, for 0x050B mode 1. One that was not changed
    /// ends the edit instead. Whether it was queued.
    fn queue_decor(&self, handle: u32, service_tokens: bool, batch: &mut Vec<(DecorEntry, bool)>) -> bool {
        enum Next {
            Refuse,
            Same,
            Queue(DecorEntry),
        }
        let next = {
            let s = self.residences.borrow();
            let Some((r, d)) = s.decor(handle, 0) else { return false };
            if !d.placement_valid() {
                Next::Refuse
            } else if !d.preview && d.edited == d.saved && d.edited_color == d.color {
                Next::Same
            } else if r.main_plot_busy() || self.decor_row(d.info).is_none() {
                return false;
            } else {
                Next::Queue(self.decor_entry_of(r, d))
            }
        };
        match next {
            Next::Refuse => self.generic_error(ERROR_DECOR_PLACE),
            Next::Same => {
                self.residences.borrow_mut().selected = 0;
                self.fire("HousingMyResidenceDecorChanged", vec![EventArg::Decor(handle)]);
            }
            Next::Queue(e) => {
                batch.push((e, service_tokens));
                return true;
            }
        }
        false
    }

    /// `FUN_1404b8b40`: buys the preview `handle` and places it, 0x050B mode 0. The preview goes, also when the player owns
    /// too much decor; it stays in a bad place and while the main house is built.
    pub(crate) fn buy_preview(&self, handle: u32, service_tokens: bool) {
        let entry = {
            let s = self.residences.borrow();
            let Some((r, d)) = s.decor(handle, 0) else { return };
            if !d.placement_valid() {
                None
            } else if r.main_plot_busy() {
                return;
            } else {
                Some((!self.decor_is_full(r)).then(|| self.decor_entry_of(r, d)))
            }
        };
        let Some(entry) = entry else { return self.generic_error(ERROR_DECOR_PLACE) };
        if let Some(e) = entry {
            self.send_decor(MODE_PLACE, e, service_tokens);
        }
        let mut s = self.residences.borrow_mut();
        s.selected = 0;
        s.drop_previews();
    }

    /// `FUN_1404b8110`, the click on a `DecorColorShift` confirm button: sends the decor being edited with its new colour,
    /// or gives the edit up when there is nothing to send, and lets go of it.
    pub(crate) fn confirm_decor_color(&self, service_tokens: bool) {
        let selected = self.residences.borrow().selected;
        if selected == 0 || self.current_residence().is_none() {
            return;
        }
        let mut batch = Vec::new();
        let queued = self.queue_decor(selected, service_tokens, &mut batch);
        self.send_batch(MODE_MODIFY, batch);
        if !queued {
            self.cancel_decor_edit();
        }
        self.residences.borrow_mut().selected = 0;
    }

    /// The entry of a decor that is no preview with `change` made to it, unless the main house is being built.
    fn changed_entry(&self, handle: u32, id: u64, change: impl FnOnce(&mut DecorEntry)) -> Option<DecorEntry> {
        let s = self.residences.borrow();
        let (r, d) = s.decor(handle, id).filter(|(r, d)| !d.preview && !r.main_plot_busy())?;
        let mut e = self.decor_entry_of(r, d);
        change(&mut e);
        Some(e)
    }

    /// Sends the decor's entry with `change` made to it, as 0x050B mode 1.
    fn modify_decor(&self, handle: u32, id: u64, change: impl FnOnce(&mut DecorEntry)) {
        if let Some(e) = self.changed_entry(handle, id, change) {
            self.send_decor(MODE_MODIFY, e, false);
        }
    }

    /// `Decor:Crate()`: the decor with wire type 0 (`FUN_1404b92a0` with argument 3), and those linked to it unlinked.
    fn crate_decor(&self, handle: u32, id: u64) {
        let Some(e) = self.changed_entry(handle, id, |e| e.decor_type = 0) else { return };
        let mut batch = vec![(e, false)];
        batch.extend(self.unlinked_children(batch[0].0.decor_id));
        self.send_batch(MODE_MODIFY, batch);
    }

    /// The decor linked to `parent` (`FUN_1404b8440`).
    fn decor_children(&self, parent: u64) -> Vec<(u32, u64)> {
        let s = self.residences.borrow();
        let linked = |d: &&Decor| parent != 0 && d.parent == parent;
        s.list.iter().flat_map(|r| r.placed()).filter(linked).map(|d| (d.handle, d.id)).collect()
    }

    /// The entries that unlink every decor linked to `id` (`FUN_1404b8440`).
    fn unlinked_children(&self, id: u64) -> Vec<(DecorEntry, bool)> {
        let unlink = |(handle, id)| self.changed_entry(handle, id, |e| e.parent_decor_id = 0);
        self.decor_children(id).into_iter().filter_map(unlink).map(|e| (e, false)).collect()
    }

    /// Links the decor to another (`FUN_1404b84d0`): both free placed or on the ground (hook types 0xc and 0x16).
    fn link_decor(&self, child: LuaDecor, parent: LuaDecor) {
        let to = {
            let s = self.residences.borrow();
            let linkable = |d: &LuaDecor| {
                let (_, d) = s.decor(d.handle, d.decor_id)?;
                self.decor_row(d.info).filter(|row| matches!(row.hook_type, 0xc | 0x16))?;
                Some(d.id).filter(|&id| id != 0)
            };
            linkable(&child).zip(linkable(&parent)).filter(|(a, b)| a != b).map(|(_, b)| b)
        };
        if let Some(to) = to {
            self.modify_decor(child.handle, child.decor_id, |e| e.parent_decor_id = to);
        }
    }

    /// Changes the place of the decor being edited, and says so: `HousingFreePlaceDecorMoving(decor)`, and for a preview
    /// that it was put there. Nothing for a decor that does not move about, or without `on`'s decor and a residence. One
    /// that may not stand at the new height stays where it is and is no longer well placed, with no event, as when the mouse
    /// moves it (`FUN_1404c3fd0`); a `SetPosition` of the real client did the same (checked on 2026-12-29).
    fn move_decor(&self, on: &LuaDecor, change: impl FnOnce(&mut Transform, (f32, f32))) {
        let Some(selected) = self.edited_for(on) else { return };
        let scales = self.residences.borrow().decor(selected, 0).and_then(|(_, d)| self.decor_row(d.info));
        let scales = scales.map_or((0.0, 0.0), |row| (row.min_scale, row.max_scale));
        let moved = {
            let mut s = self.residences.borrow_mut();
            let Some(d) = s.decor_mut(selected, 0) else { return };
            if !d.is_free() {
                return;
            }
            let mut to = d.edited;
            change(&mut to, scales);
            d.refused = !self.height_valid(d, to.position[1]);
            if d.refused {
                return;
            }
            d.edited = to;
            d.positioned = true;
            (d.handle, d.preview)
        };
        self.fire("HousingFreePlaceDecorMoving", vec![EventArg::Decor(moved.0)]);
        if moved.1 {
            self.preview_placed(moved.0);
        }
    }

    /// The decor an edit native changes (`DAT_140c659f8 + 200`), when the one it is called on and a residence are there.
    fn edited_for(&self, on: &LuaDecor) -> Option<u32> {
        self.current_residence()?;
        let s = self.residences.borrow();
        s.decor(on.handle, on.decor_id)?;
        Some(s.selected).filter(|&h| h != 0)
    }

    /// `FUN_1404c19c0` for a preview: `HousingFreePlaceDecorPlaced(decor)`, or `HousingHookDecorPlaced(decor)`.
    fn preview_placed(&self, handle: u32) {
        let kind = self.residences.borrow().decor(handle, 0).map(|(_, d)| d.kind);
        let event = match kind {
            Some(KIND_HOOK) => "HousingHookDecorPlaced",
            Some(KIND_FREE_PLACE | KIND_WARPLOT | KIND_LANDSCAPE | KIND_MANNEQUIN) => "HousingFreePlaceDecorPlaced",
            _ => return,
        };
        self.fire(event, vec![EventArg::Decor(handle)]);
    }

    /// Puts a preview of the decor info `info` on the current residence, at `place` if it has one: its handle, or 0. Either
    /// way it is there at once, with the event of [`Units::preview_placed`] (checked against the real client on 2026-12-29).
    fn preview_decor(&self, info: u32, id: u64, color: u32, place: Option<Transform>) -> u32 {
        let Some(kind) = self.decor_row(info).and_then(|row| preview_kind(row.hook_type)) else { return 0 };
        let Some(residence) = self.current_residence() else { return 0 };
        let place = place.or_else(|| self.with_current_residence(|r| self.place_on(r)).flatten());
        let saved = place.unwrap_or_default();
        let decor = Decor {
            id,
            info,
            kind,
            plot: NO_PLOT,
            saved,
            edited: saved,
            color,
            edited_color: color,
            positioned: place.is_some(),
            refused: kind != KIND_WARPLOT && !self.height_allowed(saved.position[1]),
            ..Default::default()
        };
        let handle = self.residences.borrow_mut().add_preview(residence, decor);
        if handle != 0 {
            self.preview_placed(handle);
        }
        handle
    }

    /// `FUN_1405ad3b0`: a click in the scene while decorating, on the decor `handle` or on none (0). It is selected with
    /// `HousingFreePlaceDecorSelected(decor)`; a preview is left alone; anything else is a `HousingFreePlaceDecorQuery`,
    /// which a click on nothing is not in customization mode 1.
    pub fn decor_clicked(&self, handle: u32) {
        let mode = self.with_current_residence(|r| r.customization);
        if handle == 0 && mode.is_none_or(|m| m == CUSTOMIZATION_NO_QUERY) {
            return;
        }
        let kind = self.residences.borrow().decor(handle, 0).map(|(_, d)| (d.kind, d.preview));
        match kind {
            Some((_, true)) => {}
            Some((kind, _)) if !(1..=4).contains(&kind) => {
                self.residences.borrow_mut().selected = handle;
                self.fire("HousingFreePlaceDecorSelected", vec![EventArg::Decor(handle)]);
            }
            _ => self.fire("HousingFreePlaceDecorQuery", vec![]),
        }
    }

    /// The mouse takes hold of the selected decor, or lets it go (`FUN_1404b5d10`, in the edit mode only):
    /// `HousingFreePlaceDecorMoveBegin(decor)` / `HousingFreePlaceDecorMoveEnd(decor)`.
    pub fn decor_drag(&self, held: bool) {
        let selected = {
            let s = self.residences.borrow();
            s.decor(s.selected, 0).filter(|_| s.edit_mode).map(|(_, d)| d.handle)
        };
        if let Some(handle) = selected.filter(|_| self.current_residence().is_some()) {
            let event = if held { "HousingFreePlaceDecorMoveBegin" } else { "HousingFreePlaceDecorMoveEnd" };
            self.fire(event, vec![EventArg::Decor(handle)]);
        }
    }

    /// `FUN_1404b8050`: the edit of the selected decor is given up, `HousingFreePlaceDecorCancelled(decor)`. Whether one was
    /// being edited, which keeps Escape from going on (`FUN_1404d8a90`).
    pub fn cancel_decor_edit(&self) -> bool {
        let selected = {
            let s = self.residences.borrow();
            s.decor(s.selected, 0).map(|(_, d)| d.handle)
        };
        if let Some(handle) = selected.filter(|_| self.current_residence().is_some()) {
            self.fire("HousingFreePlaceDecorCancelled", vec![EventArg::Decor(handle)]);
            self.revert_decor_edits();
        }
        selected.is_some()
    }
}

/// What `SetActionData` gave a confirm button about a decor and its colour.
///
/// Read by `FUN_140522520` and `FUN_140522a40`, with an argument error for a decor or a `ColorShift.tbl` row that is not
/// there. The clicks (`FUN_140522600`, `FUN_140522c10`) send 0x050B (`spec/protocol/0x050B-UpdateHousingDecor.md`) and fire
/// `HousingColorShifted` on the button while the decor is there.
///
/// **DELIBERATE DEVIATION**, agreed with the owner on 2026-12-29: the button is not told of a decor bought into the crate.
/// The client fires `HousingColorShifted` for that too (`0x140522c10`, after `FUN_1404b8f30`), and the stock handler,
/// `HousingDecorate:OnBuyToCrateBtn`, answers with `HousingLib.PurchaseDecorIntoCrate`: the player pays for a second decor,
/// without the dye, that they did not ask for.
///
/// What the click buys into the crate is paid for in credits even with `bServiceTokens`, as on the client, which does not
/// hand it on (`FUN_1404b8f30`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DecorConfirm {
    /// `DecorColorShift, decor, bServiceTokens`: the colour of the decor being edited.
    Color { decor: LuaDecor, service_tokens: bool },
    /// `PurchaseDecorColorShift, false, decorPreview, bServiceTokens`.
    Preview { decor: LuaDecor, service_tokens: bool },
    /// `PurchaseDecorColorShift, true, idDecorInfo, idColorShift, bServiceTokens`.
    Crate { info: u32, color: u32 },
}

impl DecorConfirm {
    /// Reads the arguments after `eType`, `None` for a type that is not one of the two.
    pub(crate) fn read(lua: &Lua, kind: i64, args: &MultiValue) -> mlua::Result<Option<DecorConfirm>> {
        let arg = |i: usize| args.get(i).unwrap_or(&Value::Nil);
        let on = |i: usize| truthy(arg(i));
        let decor = |i: usize| {
            let there = |d: &LuaDecor| units(lua).is_some_and(|u| u.residences.borrow().decor(d.handle, d.decor_id).is_some());
            decor_of(arg(i)).filter(there).ok_or_else(|| bad_arg(i, "not a valid decor"))
        };
        Ok(Some(match kind {
            CONFIRM_DECOR_COLOR => DecorConfirm::Color { decor: decor(0)?, service_tokens: on(1) },
            CONFIRM_BUY_DECOR if on(0) => {
                let color = int_arg(arg(2)) as u32;
                if units(lua).is_none_or(|u| !u.housing_tables.color_shifts.contains_key(&color)) {
                    return Err(bad_arg(2, "not a valid color shift id"));
                }
                DecorConfirm::Crate { info: int_arg(arg(1)) as u32, color }
            }
            CONFIRM_BUY_DECOR => DecorConfirm::Preview { decor: decor(1)?, service_tokens: on(2) },
            _ => return Ok(None),
        }))
    }
}

impl Units {
    /// A click on a decor's confirm button; whether the button is told.
    pub(crate) fn decor_confirmed(&self, action: DecorConfirm) -> bool {
        let find = |d: LuaDecor| self.residences.borrow().decor(d.handle, d.decor_id).map(|(_, d)| d.handle);
        match action {
            DecorConfirm::Color { decor, service_tokens } => {
                if find(decor).is_none() {
                    return false;
                }
                self.confirm_decor_color(service_tokens);
            }
            DecorConfirm::Preview { decor, service_tokens } => {
                let Some(handle) = find(decor) else { return false };
                self.buy_preview(handle, service_tokens);
            }
            DecorConfirm::Crate { info, color } => {
                self.buy_into_crate(info, color);
                return false;
            }
        }
        true
    }
}

/// A `Game.Decor`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LuaDecor {
    /// `+0x08`.
    pub handle: u32,
    /// `+0x10`.
    pub decor_id: u64,
}

fn decor_of(v: &Value) -> Option<LuaDecor> {
    match v {
        Value::UserData(ud) => ud.borrow::<LuaDecor>().ok().map(|d| *d),
        _ => None,
    }
}

/// `FUN_1406ae160`: the object for the decor with `handle`.
pub(crate) fn decor_value(lua: &Lua, handle: u32) -> mlua::Result<Value> {
    let decor_id = units(lua).and_then(|u| u.residences().decor(handle, 0).map(|(_, d)| d.id)).unwrap_or(0);
    LuaDecor { handle, decor_id }.into_lua(lua)
}

/// Runs `f` on the object's decor, `None` when it is not there.
fn with<R>(lua: &Lua, this: &LuaDecor, f: impl FnOnce(&Units, &Decor) -> R) -> Option<R> {
    let u = units(lua)?;
    let s = u.residences.borrow();
    s.decor(this.handle, this.decor_id).map(|(_, d)| f(&u, d))
}

/// Runs `f` on the row of the decor's `HousingDecorInfo`.
fn with_row<R>(lua: &Lua, this: &LuaDecor, f: impl FnOnce(&DecorInfoRow) -> R) -> Option<R> {
    with(lua, this, |u, d| u.decor_row(d.info).map(f)).flatten()
}

/// The three numbers a move takes, 0 for one that is missing.
fn three(args: &MultiValue) -> [f64; 3] {
    std::array::from_fn(|i| args.get(i).map_or(0.0, number_arg))
}

/// `GetDecorIconInfo` (`FUN_1406ae730`): where the decor is and how it is turned and scaled; no value at all without a
/// current residence, nil without a `HousingDecorInfo.tbl` row.
fn icon_info(lua: &Lua, this: &LuaDecor) -> mlua::Result<MultiValue> {
    let Some(place) = with(lua, this, |_, d| d.edited) else { return Value::Nil.into_lua_multi(lua) };
    if units(lua).is_none_or(|u| u.current_residence().is_none()) {
        return Ok(MultiValue::new());
    }
    let Some((min, max)) = with_row(lua, this, |row| (row.min_scale, row.max_scale)) else {
        return Value::Nil.into_lua_multi(lua);
    };
    let t = lua.create_table()?;
    for (key, v) in ["fWorldPosX", "fWorldPosY", "fWorldPosZ"].into_iter().zip(place.position) {
        t.set(key, v)?;
    }
    for (key, v) in ["fPitch", "fRoll", "fYaw"].into_iter().zip(angles_of(place.rotation)) {
        t.set(key, v)?;
    }
    t.set("fScaleCurrent", place.scale)?;
    t.set("fScaleMin", min)?;
    t.set("fScaleMax", max)?;
    for key in ["nScreenPosX", "nScreenPosY"] {
        t.set(key, 0)?;
    }
    for key in ["bOnScreen", "bWasDrawn"] {
        t.set(key, false)?;
    }
    t.into_lua_multi(lua)
}

impl UserData for LuaDecor {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_function(MetaMethod::Eq, |_, (a, b): (Value, Value)| {
            Ok(matches!((decor_of(&a), decor_of(&b)),
                (Some(a), Some(b)) if a.handle == b.handle || a.decor_id == b.decor_id))
        });
        m.add_method("GetName", |lua, this, _: MultiValue| {
            Ok(with_row(lua, this, |row| row.name.clone()).unwrap_or_default())
        });
        m.add_method("GetId", |lua, this, _: MultiValue| Ok(id_halves(with(lua, this, |_, d| d.id).unwrap_or(0))));
        m.add_method("GetHandle", |_, this, _: MultiValue| Ok(this.handle as i32));
        m.add_method("GetDecorInfoId", |lua, this, _: MultiValue| Ok(with(lua, this, |_, d| d.info).unwrap_or(0)));
        m.add_method("GetDecorType", |lua, this, _: MultiValue| Ok(with_row(lua, this, |row| row.decor_type).unwrap_or(0)));
        m.add_method("GetHookType", |lua, this, _: MultiValue| Ok(with(lua, this, |_, d| d.kind).unwrap_or(0)));
        m.add_method("GetBuffSpell", |lua, this, _: MultiValue| {
            let spell = with_row(lua, this, |row| row.interior_buff);
            Ok(spell.filter(|&id| units(lua).is_some_and(|u| u.spells.get(id).is_some())).map(LuaSpell))
        });
        m.add_method("GetDecorIconInfo", |lua, this, _: MultiValue| icon_info(lua, this));
        m.add_method("GetAttachedUnit", |lua, this, _: MultiValue| {
            Ok(with(lua, this, |u, d| u.get(d.unit).map(|_| LuaUnit(d.unit))).flatten())
        });
        m.add_method("GetDecorColor", |lua, this, _: MultiValue| Ok(with(lua, this, |_, d| d.edited_color)));
        m.add_method("GetSavedDecorColor", |lua, this, _: MultiValue| Ok(with(lua, this, |_, d| d.color)));
        m.add_method("IsPreview", |lua, this, _: MultiValue| Ok(with(lua, this, |_, d| d.preview).unwrap_or(true)));
        for name in ["IsChair", "IsUsable"] {
            m.add_method(name, |_, _, _: MultiValue| Ok(false));
        }
        m.add_method("ValidatePlacement", |lua, this, _: MultiValue| {
            Ok(with(lua, this, |_, d| d.placement_valid()).unwrap_or(false))
        });

        m.add_method("IsParent", |lua, this, _: MultiValue| {
            let id = with(lua, this, |_, d| d.id).unwrap_or(0);
            Ok(units(lua).is_some_and(|u| !u.decor_children(id).is_empty()))
        });
        m.add_method("IsChild", |lua, this, _: MultiValue| Ok(with(lua, this, |_, d| d.parent != 0).unwrap_or(false)));
        m.add_method("GetChildren", |lua, this, _: MultiValue| {
            let (Some(u), Some(id)) = (units(lua), with(lua, this, |_, d| d.id)) else { return Ok(None) };
            let children = u.decor_children(id).into_iter().map(|(handle, _)| decor_value(lua, handle));
            lua.create_sequence_from(children.collect::<mlua::Result<Vec<_>>>()?).map(Some)
        });
        m.add_method("GetParent", |lua, this, _: MultiValue| {
            let parent = with(lua, this, |_, d| d.parent).filter(|&id| id != 0);
            let handle = parent.and_then(|id| units(lua)?.residences().decor(0, id).map(|(_, d)| d.handle));
            handle.map(|h| decor_value(lua, h)).transpose()
        });

        m.add_method("Select", |lua, this, _: MultiValue| {
            let (Some(u), Some(id)) = (units(lua), with(lua, this, |_, d| d.id)) else { return Ok(()) };
            let Some(current) = u.current_residence() else { return Ok(()) };
            u.revert_decor_edits();
            let mut s = u.residences.borrow_mut();
            let found = s.get(current).and_then(|r| r.decor.iter().find(|d| id != 0 && d.id == id)).map(|d| d.handle);
            s.selected = found.unwrap_or(0);
            Ok(())
        });
        m.add_method("Deselect", |lua, this, _: MultiValue| {
            if let (Some(u), Some(handle)) = (units(lua), with(lua, this, |_, d| d.handle)) {
                let mut s = u.residences.borrow_mut();
                if s.selected == handle {
                    s.selected = 0;
                }
            }
            Ok(())
        });
        // A preview goes (`FUN_1404c7770`), any other decor is as it was saved.
        m.add_method("CancelTransform", |lua, this, _: MultiValue| {
            let (Some(u), Some((handle, preview))) = (units(lua), with(lua, this, |_, d| (d.handle, d.preview))) else {
                return Ok(());
            };
            let current = u.current_residence();
            let mut s = u.residences.borrow_mut();
            if s.selected == handle {
                s.selected = 0;
            }
            if current.is_none() || s.decor(handle, 0).map(|(r, _)| r.id) != current {
                return Ok(());
            }
            if preview {
                s.drop_previews();
            } else if let Some(d) = s.decor_mut(handle, 0) {
                d.revert();
            }
            Ok(())
        });
        m.add_method("Crate", |lua, this, _: MultiValue| {
            units(lua).inspect(|u| u.crate_decor(this.handle, this.decor_id));
            Ok(())
        });
        // FUN_1404b9660: 0x050B mode 2 with the decor's ids.
        m.add_method("DestroyDecor", |lua, this, _: MultiValue| {
            let Some(u) = units(lua) else { return Ok(()) };
            let entry = {
                let s = u.residences();
                s.decor(this.handle, this.decor_id).filter(|(r, d)| !d.preview && !r.main_plot_busy()).map(|(r, d)| DecorEntry {
                    residence: r.wire_id(),
                    decor_id: d.id,
                    decor_type: wire_type(u.decor_row(d.info).map_or(0, |row| row.hook_type)),
                    info_id: d.info,
                    ..Default::default()
                })
            };
            if let Some(e) = entry {
                u.send_decor(MODE_DESTROY, e, false);
            }
            Ok(())
        });
        m.add_method("Place", |lua, this, tokens: Value| {
            let tokens = !matches!(tokens, Value::Nil | Value::Boolean(false));
            units(lua).inspect(|u| u.place_decor(this.handle, this.decor_id, tokens));
            Ok(())
        });

        m.add_method("SetPosition", |lua, this, args: MultiValue| {
            let at = three(&args).map(|v| v as f32);
            units(lua).inspect(|u| u.move_decor(this, |t, _| t.position = at));
            Ok(())
        });
        m.add_method("SetRotation", |lua, this, args: MultiValue| {
            let rotation = rotation_of(three(&args));
            units(lua).inspect(|u| u.move_decor(this, |t, _| t.rotation = rotation));
            Ok(())
        });
        m.add_method("SetScale", |lua, this, scale: Value| {
            let scale = number_arg(&scale) as f32;
            units(lua).inspect(|u| {
                u.move_decor(this, |t, (min, max)| t.scale = if min < max { scale.clamp(min, max) } else { scale });
            });
            Ok(())
        });
        m.add_method("Translate", |lua, this, args: MultiValue| {
            let by = three(&args).map(|v| v as f32);
            units(lua).inspect(|u| {
                let local = u.control_mode() == crate::housing::CONTROL_LOCAL;
                u.move_decor(this, |t, _| {
                    let by = if local { turn(t.rotation, by) } else { by };
                    t.position = std::array::from_fn(|i| t.position[i] + by[i]);
                });
            });
            Ok(())
        });
        m.add_method("Rotate", |lua, this, args: MultiValue| {
            let by = rotation_of(three(&args));
            units(lua).inspect(|u| {
                let local = u.control_mode() == crate::housing::CONTROL_LOCAL;
                u.move_decor(this, |t, _| {
                    t.rotation = if local { multiply(t.rotation, by) } else { multiply(by, t.rotation) };
                });
            });
            Ok(())
        });
        m.add_method("ResetOrientation", |lua, this, _: MultiValue| {
            units(lua).inspect(|u| {
                u.move_decor(this, |t, _| t.rotation = Transform::default().rotation);
            });
            Ok(())
        });

        // 0, or a `ColorShift.tbl` row (**PROVISIONAL**: the check is not in the native, `FUN_1406b08b0`).
        m.add_method("SetColor", |lua, this, color: Value| {
            let color = int_arg(&color) as u32;
            if let Some(u) = units(lua).filter(|u| color == 0 || u.housing_tables.color_shifts.contains_key(&color)) {
                let selected = u.edited_for(this).unwrap_or(0);
                if let Some(d) = u.residences.borrow_mut().decor_mut(selected, 0) {
                    d.edited_color = color;
                }
            }
            Ok(())
        });
        // Not back to a saved colour that `ColorShift.tbl` has no row for (`FUN_1404b8110` does the same).
        m.add_method("RevertDecorColor", |lua, this, _: MultiValue| {
            if let Some(u) = units(lua) {
                if let Some(d) = u.residences.borrow_mut().decor_mut(this.handle, this.decor_id) {
                    if d.color == 0 || u.housing_tables.color_shifts.contains_key(&d.color) {
                        d.edited_color = d.color;
                    }
                }
            }
            Ok(())
        });
        m.add_method("Link", |lua, this, to: Value| {
            if let (Some(u), Some(to)) = (units(lua), decor_of(&to)) {
                u.link_decor(*this, to);
            }
            Ok(())
        });
        m.add_method("Unlink", |lua, this, _: MultiValue| {
            if with(lua, this, |_, d| d.parent != 0) == Some(true) {
                units(lua).inspect(|u| u.modify_decor(this.handle, this.decor_id, |e| e.parent_decor_id = 0));
            }
            Ok(())
        });
        m.add_method("UnlinkAllChildren", |lua, this, _: MultiValue| {
            if let (Some(u), Some(id)) = (units(lua), with(lua, this, |_, d| d.id)) {
                u.send_batch(MODE_MODIFY, u.unlinked_children(id));
            }
            Ok(())
        });
    }
}

/// The place of an `...AtLocation` preview: position, pitch, roll and yaw in degrees, and scale, 0 for a missing one.
fn place_arg(args: &[Value]) -> Transform {
    let n = |i: usize| args.get(i).map_or(0.0, number_arg);
    Transform { position: [n(0) as f32, n(1) as f32, n(2) as f32], rotation: rotation_of([n(3), n(4), n(5)]), scale: n(6) as f32 }
}

/// `PreviewVendorDecor(idDecorInfo)`, and with a place `PreviewVendorDecorAtLocation`.
pub(crate) fn preview_vendor(lua: &Lua, args: &MultiValue, at_location: bool) -> mlua::Result<Value> {
    let args: Vec<Value> = args.iter().cloned().collect();
    let info = args.first().map_or(0, int_arg) as u32;
    let place = at_location.then(|| place_arg(args.get(1..).unwrap_or_default()));
    let handle = units(lua).map_or(0, |u| u.preview_decor(info, 0, 0, place));
    decor_value(lua, handle)
}

/// `PreviewCrateDecor(idLow, idHi)`, and with a place `PreviewCrateDecorAtLocation`: a decor in the current crate.
pub(crate) fn preview_crate(lua: &Lua, args: &MultiValue, at_location: bool) -> mlua::Result<Value> {
    let args: Vec<Value> = args.iter().cloned().collect();
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Nil);
    let id = crate::residence::decor_id(&arg(0), &arg(1));
    let place = at_location.then(|| place_arg(args.get(2..).unwrap_or_default()));
    let handle = units(lua).map_or(0, |u| {
        let held = u.with_current_residence(|r| r.crate_items.iter().find(|d| d.id == id).copied()).flatten();
        held.map_or(0, |d| u.preview_decor(d.info, d.id, d.color, place))
    });
    decor_value(lua, handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_come_back_from_the_rotation() {
        for angles in [[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [0.0, 45.0, 0.0], [0.0, 0.0, -120.0], [10.0, 20.0, 30.0]] {
            let back = angles_of(rotation_of(angles));
            assert!(back.iter().zip(angles).all(|(a, b)| (a - b).abs() < 1e-3), "{angles:?} -> {back:?}");
        }
        // A pitch alone turns about x, a yaw about y.
        let [x, y, z, w] = rotation_of([90.0, 0.0, 0.0]);
        assert!((x - 0.5f32.sqrt()).abs() < 1e-6 && y == 0.0 && z == 0.0 && (w - 0.5f32.sqrt()).abs() < 1e-6);
        assert!(rotation_of([0.0, 0.0, 90.0])[1] > 0.0);
    }

    /// Where the real client had a preview that stood at the world's origin on a skyplot.
    #[test]
    fn places_are_relative_to_the_surface() {
        let property = crate::housing::PropertyRow { main_bounds: [1069, 1068, 1071, 1070], facing: 2, ..Default::default() };
        let surface = Surface::of(&property).unwrap();
        assert_eq!(surface.position, [1472.0, -715.0, 1440.0]);
        let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
        let origin = surface.place([0.0; 3]);
        assert!(near(origin.position.map(f64::from), [1440.0, 715.0, -1472.0]), "{origin:?}");
        assert!(near(angles_of(origin.rotation), [0.0, 0.0, -90.0]), "{origin:?}");
    }

    #[test]
    fn a_vector_turns_with_the_rotation() {
        // 90 degrees about x takes y to z.
        let [x, y, z] = turn(rotation_of([90.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
        assert!(x.abs() < 1e-6 && y.abs() < 1e-6 && (z - 1.0).abs() < 1e-6);
    }
}
