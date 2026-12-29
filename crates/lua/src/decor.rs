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
//! An edit is kept beside the saved transform and colour (`+0x90..+0xac` against `+0x200..+0x21c`, `+0x2a0` against
//! `+0x2a4`) until `Place` sends it as 0x050B UpdateHousingDecor (`spec/protocol/0x050B-UpdateHousingDecor.md`), which
//! the server answers with 0x04DE. `Place` of a decor that was not changed sends nothing and fires
//! `HousingMyResidenceDecorChanged(decor)` (`FUN_1404b92a0`); one in a bad place gives `GenericError` 0x67.
//!
//! Events from the mouse in the scene, with no scene to raise them here: [`Units::decor_clicked`]
//! (`HousingFreePlaceDecorSelected` / `HousingFreePlaceDecorQuery`), [`Units::decor_drag`]
//! (`HousingFreePlaceDecorMoveBegin` / `MoveEnd`) and [`Units::cancel_decor_edit`] (`HousingFreePlaceDecorCancelled`).
//! Their conditions are the client's; the host calls them when it can tell what is under the mouse. What an addon moves
//! by itself fires `HousingFreePlaceDecorMoving(decor)`, and for a preview `HousingFreePlaceDecorPlaced(decor)`, or
//! `HousingHookDecorPlaced(decor)` for one on a hook (`FUN_1404c19c0`).
//!
//! **PROVISIONAL**: the methods themselves are not read past what they give without a decor; what they do with one is
//! from the requests' spec and from how the stock housing addons use them:
//! - A preview has no place until it is given one (the client puts it under the mouse), and is not valid before.
//! - Any place it was given is valid: the property's bounds, the ground and the plugs that allow no decor
//!   (`FUN_1404c2a60`, `FUN_1404c3730`) are not checked.
//! - `Translate` and `Rotate` go along the decor's own axes in the `Local` control mode, else the residence's.
//! - `GetDecorIconInfo` says the decor is off the screen, as nothing draws it. `IsChair` and `IsUsable` are false.
//! - A preview is gone once its request is sent, and the plot a decor stands on is only known for one the server placed.

use mlua::{IntoLua, Lua, MetaMethod, MultiValue, UserData, UserDataMethods, Value};
use openstar_wire::{DecorEntry, UpdateHousingDecor};

use crate::buff::LuaSpell;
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

/// 0x050B's `mode`.
pub(crate) const MODE_PLACE: u8 = 0;
pub(crate) const MODE_MODIFY: u8 = 1;
pub(crate) const MODE_DESTROY: u8 = 2;
/// `plot_index` of a decor that stands on no plot.
const NO_PLOT: u32 = 0x7fff_ffff;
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
}

impl Decor {
    pub(crate) fn revert(&mut self) {
        self.edited = self.saved;
        self.edited_color = self.color;
    }

    /// Whether it stands in a house, by the inside's height (`FUN_1404c19c0`); a warplot's never does.
    pub(crate) fn is_inside(&self, line: f32) -> bool {
        self.kind != KIND_WARPLOT && self.edited.position[1] < line
    }

    /// Whether it can be moved about (`FUN_1404c5930`).
    fn is_free(&self) -> bool {
        matches!(self.kind, KIND_FREE_PLACE | KIND_WARPLOT | KIND_LANDSCAPE | KIND_MANNEQUIN)
    }
}

/// The quaternion of a pitch, a roll and a yaw in degrees (`FUN_140731f40`): yaw backwards about y, then pitch about x,
/// then roll backwards about z.
fn rotation_of([pitch, roll, yaw]: [f64; 3]) -> [f32; 4] {
    let half = |deg: f64| (deg as f32 * std::f32::consts::PI * 0.005_555_555_7 * 0.5).sin_cos();
    let ((sp, cp), (sr, cr), (sy, cy)) = (half(pitch), half(roll), half(yaw));
    [
        cr * cy * sp + sy * cp * sr,
        cy * sp * sr - cr * sy * cp,
        cr * sy * sp - cy * cp * sr,
        cr * cy * cp + sy * sp * sr,
    ]
}

/// The pitch, roll and yaw of a quaternion in degrees, [`rotation_of`] backwards.
fn angles_of([x, y, z, w]: [f32; 4]) -> [f64; 3] {
    let [x, y, z, w] = [x, y, z, w].map(f64::from);
    let pitch = (-2.0 * (y * z - x * w)).clamp(-1.0, 1.0).asin();
    let yaw = -(2.0 * (x * z + y * w)).atan2(1.0 - 2.0 * (x * x + y * y));
    let roll = -(2.0 * (x * y + z * w)).atan2(1.0 - 2.0 * (x * x + z * z));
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
        self.push_request(ClientRequest::UpdateHousingDecor(UpdateHousingDecor {
            mode,
            entries: vec![entry],
            flags: vec![service_tokens],
        }));
    }

    /// `Decor:Place([bUseServiceTokens])`: a preview from the vendor is bought and placed (0x050B mode 0,
    /// `FUN_1404b8b40`), a crated or placed one put where it is now (mode 1, `FUN_1404b92a0` / `FUN_1404b95d0`).
    pub(crate) fn place_decor(&self, handle: u32, id: u64, service_tokens: bool) {
        let send = {
            let s = self.residences.borrow();
            let Some((r, d)) = s.decor(handle, id) else { return };
            if !d.positioned {
                None
            } else if !d.preview && d.edited == d.saved && d.edited_color == d.color {
                let handle = d.handle;
                drop(s);
                self.residences.borrow_mut().selected = 0;
                return self.fire("HousingMyResidenceDecorChanged", vec![EventArg::Decor(handle)]);
            } else if r.main_plot_busy() || (d.id == 0 && self.decor_is_full(r)) {
                return;
            } else {
                let mut e = entry(self, r, d, wire_type(self.decor_row(d.info).map_or(0, |row| row.hook_type)));
                if d.preview && d.kind == KIND_MANNEQUIN {
                    // The first free mannequin slot, in pose 1.
                    let taken = |n: &u32| r.placed().any(|o| o.kind == KIND_MANNEQUIN && o.type_data & 0xffff == *n);
                    e.type_data = (0..).find(|n| !taken(n)).unwrap_or(0) | 0x10000;
                }
                Some((if d.id == 0 { MODE_PLACE } else { MODE_MODIFY }, e, d.preview))
            }
        };
        let Some((mode, e, preview)) = send else { return self.generic_error(ERROR_DECOR_PLACE) };
        self.send_decor(mode, e, service_tokens);
        let mut s = self.residences.borrow_mut();
        s.selected = 0;
        if preview {
            s.drop_previews();
        }
    }

    /// Sends the decor's entry with `change` made to it, as 0x050B mode 1.
    fn modify_decor(&self, handle: u32, id: u64, change: impl FnOnce(&mut DecorEntry)) {
        let e = {
            let s = self.residences.borrow();
            let Some((r, d)) = s.decor(handle, id).filter(|(r, d)| !d.preview && !r.main_plot_busy()) else { return };
            let mut e = entry(self, r, d, wire_type(self.decor_row(d.info).map_or(0, |row| row.hook_type)));
            change(&mut e);
            e
        };
        self.send_decor(MODE_MODIFY, e, false);
    }

    /// The decor linked to `parent` (`FUN_1404b8440`).
    fn decor_children(&self, parent: u64) -> Vec<(u32, u64)> {
        let s = self.residences.borrow();
        let linked = |d: &&Decor| parent != 0 && d.parent == parent;
        s.list.iter().flat_map(|r| r.placed()).filter(linked).map(|d| (d.handle, d.id)).collect()
    }

    fn unlink_children(&self, id: u64) {
        for (handle, id) in self.decor_children(id) {
            self.modify_decor(handle, id, |e| e.parent_decor_id = 0);
        }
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
    /// that it was put there. Nothing for a decor that does not move about.
    fn move_decor(&self, handle: u32, id: u64, change: impl FnOnce(&mut Transform)) {
        let moved = {
            let mut s = self.residences.borrow_mut();
            let Some(d) = s.decor_mut(handle, id) else { return };
            if !d.is_free() {
                return;
            }
            change(&mut d.edited);
            d.positioned = true;
            (d.handle, d.preview)
        };
        self.fire("HousingFreePlaceDecorMoving", vec![EventArg::Decor(moved.0)]);
        if moved.1 {
            self.preview_placed(moved.0);
        }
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

    /// Puts a preview of the decor info `info` on the current residence, at `place` if it has one: its handle, or 0.
    fn preview_decor(&self, info: u32, id: u64, color: u32, place: Option<Transform>) -> u32 {
        let Some(kind) = self.decor_row(info).and_then(|row| preview_kind(row.hook_type)) else { return 0 };
        let Some(residence) = self.current_residence() else { return 0 };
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
            ..Default::default()
        };
        let handle = self.residences.borrow_mut().add_preview(residence, decor);
        if handle != 0 && place.is_some() {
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

    /// `FUN_1404b8050`: the edit of the selected decor is given up, `HousingFreePlaceDecorCancelled(decor)`.
    pub fn cancel_decor_edit(&self) {
        let selected = {
            let s = self.residences.borrow();
            s.decor(s.selected, 0).map(|(_, d)| d.handle)
        };
        if let Some(handle) = selected.filter(|_| self.current_residence().is_some()) {
            self.fire("HousingFreePlaceDecorCancelled", vec![EventArg::Decor(handle)]);
            self.revert_decor_edits();
        }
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

/// `GetDecorIconInfo` (`FUN_1406ae730`): where the decor is and how it is turned and scaled.
fn icon_info(lua: &Lua, this: &LuaDecor) -> mlua::Result<Value> {
    let found = with(lua, this, |u, d| (d.edited, u.decor_row(d.info).map(|row| (row.min_scale, row.max_scale))));
    let Some((place, scales)) = found else { return Ok(Value::Nil) };
    let t = lua.create_table()?;
    for (key, v) in ["fWorldPosX", "fWorldPosY", "fWorldPosZ"].into_iter().zip(place.position) {
        t.set(key, v)?;
    }
    for (key, v) in ["fPitch", "fRoll", "fYaw"].into_iter().zip(angles_of(place.rotation)) {
        t.set(key, v)?;
    }
    let (min, max) = scales.unwrap_or_default();
    t.set("fScaleCurrent", place.scale)?;
    t.set("fScaleMin", min)?;
    t.set("fScaleMax", max)?;
    for key in ["nScreenPosX", "nScreenPosY"] {
        t.set(key, 0)?;
    }
    for key in ["bOnScreen", "bWasDrawn"] {
        t.set(key, false)?;
    }
    Ok(Value::Table(t))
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
            Ok(with(lua, this, |_, d| d.positioned).unwrap_or(false))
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
            if let (Some(u), Some(handle)) = (units(lua), with(lua, this, |_, d| d.handle)) {
                u.residences.borrow_mut().selected = handle;
            }
            Ok(())
        });
        // An edit that is given up: a preview goes, any other decor is as it was saved.
        for name in ["Deselect", "CancelTransform"] {
            m.add_method(name, |lua, this, _: MultiValue| {
                let (Some(u), Some((handle, preview))) = (units(lua), with(lua, this, |_, d| (d.handle, d.preview))) else {
                    return Ok(());
                };
                let mut s = u.residences.borrow_mut();
                if preview {
                    s.drop_previews();
                } else if let Some(d) = s.decor_mut(handle, 0) {
                    d.revert();
                }
                if s.selected == handle {
                    s.selected = 0;
                }
                Ok(())
            });
        }
        // FUN_1404b92a0 with argument 3: 0x050B mode 1 with wire type 0, then the decor linked to it is unlinked.
        m.add_method("Crate", |lua, this, _: MultiValue| {
            let Some(u) = units(lua) else { return Ok(()) };
            let id = with(lua, this, |_, d| d.id).unwrap_or(0);
            u.modify_decor(this.handle, this.decor_id, |e| e.decor_type = 0);
            u.unlink_children(id);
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
            units(lua).inspect(|u| u.move_decor(this.handle, this.decor_id, |t| t.position = at));
            Ok(())
        });
        m.add_method("SetRotation", |lua, this, args: MultiValue| {
            let rotation = rotation_of(three(&args));
            units(lua).inspect(|u| u.move_decor(this.handle, this.decor_id, |t| t.rotation = rotation));
            Ok(())
        });
        m.add_method("SetScale", |lua, this, scale: Value| {
            let scale = number_arg(&scale) as f32;
            let limits = with_row(lua, this, |row| (row.min_scale, row.max_scale)).filter(|(min, max)| min < max);
            let scale = limits.map_or(scale, |(min, max)| scale.clamp(min, max));
            units(lua).inspect(|u| u.move_decor(this.handle, this.decor_id, |t| t.scale = scale));
            Ok(())
        });
        m.add_method("Translate", |lua, this, args: MultiValue| {
            let by = three(&args).map(|v| v as f32);
            units(lua).inspect(|u| {
                let local = u.control_mode() == crate::housing::CONTROL_LOCAL;
                u.move_decor(this.handle, this.decor_id, |t| {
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
                u.move_decor(this.handle, this.decor_id, |t| {
                    t.rotation = if local { multiply(t.rotation, by) } else { multiply(by, t.rotation) };
                });
            });
            Ok(())
        });
        m.add_method("ResetOrientation", |lua, this, _: MultiValue| {
            units(lua).inspect(|u| {
                u.move_decor(this.handle, this.decor_id, |t| t.rotation = Transform::default().rotation);
            });
            Ok(())
        });

        // 0, or a `ColorShift.tbl` row.
        m.add_method("SetColor", |lua, this, color: Value| {
            let color = int_arg(&color) as u32;
            if let Some(u) = units(lua).filter(|u| color == 0 || u.housing_tables.color_shifts.contains_key(&color)) {
                if let Some(d) = u.residences.borrow_mut().decor_mut(this.handle, this.decor_id) {
                    d.edited_color = color;
                }
            }
            Ok(())
        });
        m.add_method("RevertDecorColor", |lua, this, _: MultiValue| {
            if let Some(u) = units(lua) {
                if let Some(d) = u.residences.borrow_mut().decor_mut(this.handle, this.decor_id) {
                    d.edited_color = d.color;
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
                u.unlink_children(id);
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
        // A pitch alone turns about x; a yaw backwards about y.
        let [x, y, z, w] = rotation_of([90.0, 0.0, 0.0]);
        assert!((x - 0.5f32.sqrt()).abs() < 1e-6 && y == 0.0 && z == 0.0 && (w - 0.5f32.sqrt()).abs() < 1e-6);
        assert!(rotation_of([0.0, 0.0, 90.0])[1] < 0.0);
    }

    #[test]
    fn a_vector_turns_with_the_rotation() {
        // 90 degrees about x takes y to z.
        let [x, y, z] = turn(rotation_of([90.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
        assert!(x.abs() < 1e-6 && y.abs() < 1e-6 && (z - 1.0).abs() < 1e-6);
    }
}
