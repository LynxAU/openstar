//! `Apollo.WorldFixedWindow`: the windows that hang from a place in the world, as the nameplates do
//! (`spec/rules/nameplate-placement.md` §2).
//!
//! `SetUnit(unit, nAttachment)` binds one to a unit's attachment point (`ModelAttachment.tbl`, `NAME` by default).
//! Every frame the host hands its camera and models to [`LuaRuntime::place_world_windows`] as a [`WorldView`], and
//! each bound window moves to where its point is on the screen (`FUN_1406c2fc0`): the mount's point for a rider when
//! the form has `UseMountUnit`, the unit's own position when its model has no such point or is not drawn, and the last
//! place seen while the player is blinded. `WorldLocationOnScreen(wndHandler, wndControl, bOnScreen)` tells the form
//! when the point comes on or goes off the screen.
//!
//! **PROVISIONAL / not modelled:**
//! - `SetUnit` places its window at once in the client; here the host does, before the frame is drawn, so
//!   `IsOnScreen` is false until then and the event says so when it is not.
//! - Occlusion (`FUN_140379f70`, a GPU query): `IsOccluded` is always false, `UnitOcclusionChanged` never fires, and
//!   `ui.occludeNameplatePositions` therefore holds nothing back.
//! - The second reason to hold a window's place, a hostile unit the player cannot see while both are PvP flagged
//!   (`FUN_1403d2400`), which needs the occlusion too.
//! - `SetWorldLocation`, and the unit a platform carries (`unit + 0xf00`).
//! - When the event fires, beyond on a change: its call was not read. An unbound window is off the screen and says
//!   nothing.

use mlua::Value;
use openstar_ui::tree::EventArg;
use openstar_ui::WindowId;

use crate::host::{host, CVar};
use crate::unit::{units, LuaUnit, Units};
use crate::window::ui;
use crate::LuaRuntime;

/// The class these windows have.
pub(crate) const CLASS: &str = "WorldFixedWindow";
/// The stratum whose windows are ordered by depth (`FUN_1404218a0` gives it `bSortByDepth`).
const DEPTH_STRATUM: &str = "InWorldHudStratum";
/// `ModelAttachment.tbl` 1, `NAME`: the point used when `SetUnit` names none.
const ATTACHMENT_NAME: u32 = 1;
/// `ModelAttachment.tbl` 25, `TEXT`: the speech bubble's point.
const ATTACHMENT_TEXT: u32 = 25;
/// `CCStates.tbl` 15, `Blind`.
const CC_BLIND: u8 = 15;
/// The unit kind of a mount.
const KIND_MOUNT: u32 = 7;

/// A place of the world on the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScreenPoint {
    /// Pixels from the screen's top left corner.
    pub x: f32,
    pub y: f32,
    /// How deep it is: greater is farther from the camera.
    pub depth: f32,
    /// In front of the camera and inside the viewport.
    pub on_screen: bool,
}

/// The world's camera by value: how a place of it gets onto the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenCamera {
    /// The view and projection as one matrix, by columns; its clip space has y up and z from 0 at the near plane.
    pub view_proj: [[f32; 4]; 4],
    /// The screen in pixels.
    pub size: (f32, f32),
}

impl ScreenCamera {
    /// Where a place of the world is on the screen (`FUN_1406c2fc0`, `spec/rules/nameplate-placement.md` §2.3 step 6): the
    /// clip position over |w|, so a place behind the camera still has one, with a negative depth. It is on the screen in front
    /// of the camera and inside the viewport.
    pub fn project(&self, [x, y, z]: [f32; 3]) -> ScreenPoint {
        let m = &self.view_proj;
        let clip = |row: usize| m[0][row] * x + m[1][row] * y + m[2][row] * z + m[3][row];
        let w = clip(3).abs().max(f32::MIN_POSITIVE);
        let (width, height) = self.size;
        let (x, y, depth) = ((clip(0) / w + 1.0) * 0.5 * width, (1.0 - clip(1) / w) * 0.5 * height, clip(2) / w);
        let on_screen = depth >= 0.0 && (0.0..=width).contains(&x) && (0.0..=height).contains(&y);
        ScreenPoint { x, y, depth, on_screen }
    }
}

/// What the host's world lends the windows: its models and its camera.
pub trait WorldView {
    /// Attachment point `id` (`ModelAttachment.tbl`) of `unit`'s model in the world; `None` when the unit is not
    /// drawn or its model lacks the point.
    fn attachment(&self, unit: u32, id: u32) -> Option<[f32; 3]>;
    /// Where a place of the world is on the screen.
    fn project(&self, at: [f32; 3]) -> ScreenPoint;
    /// The camera [`project`](Self::project) goes by, kept for the scripts that ask between two frames.
    fn camera(&self) -> Option<ScreenCamera> {
        None
    }
}

/// Which windows to place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placing {
    /// All of them: once a frame.
    All,
    /// Those bound since they were last placed, before the frame that shows them is drawn.
    New,
}

/// What a `WorldFixedWindow` keeps.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct WorldWindow {
    /// The unit it follows (`+0x430`), `None` for nowhere (`+0x43c`).
    unit: Option<u32>,
    /// The attachment point (`+0x438`).
    attachment: u32,
    /// The last place its point had while the player could see (`+0x410`), kept when it gets another unit.
    seen: Option<[f32; 3]>,
    /// `IsOnScreen` (`+0x43d`).
    on_screen: bool,
    /// Placed since it was bound.
    placed: bool,
}

/// `WorldFixedWindow:SetUnit` (`FUN_1406c3700` -> `FUN_1406c2f10`): follow the `given` unit's point `attachment`,
/// `NAME` when it is 0 or less, or nothing for nil.
pub(crate) fn set_unit(lua: &mlua::Lua, id: WindowId, given: &Value, attachment: Option<f64>) -> mlua::Result<()> {
    let unit = match given {
        Value::UserData(ud) => ud.borrow::<LuaUnit>().ok().map(|u| u.0),
        _ => None,
    };
    let ui = ui(lua)?;
    if unit.is_none() && !given.is_nil() {
        ui.warn_once(&format!("{CLASS}:SetUnit with an actor"));
    }
    let mut windows = ui.world_windows.borrow_mut();
    let w = windows.entry(id).or_default();
    w.unit = unit;
    w.attachment = attachment.map(|a| a as i32).filter(|&a| a > 0).map_or(ATTACHMENT_NAME, |a| a as u32);
    w.on_screen = false;
    w.placed = false;
    Ok(())
}

/// `WorldFixedWindow:GetUnit` (`FUN_1406c37a0`): the unit it follows, nil for none or one that is gone.
pub(crate) fn unit_of(lua: &mlua::Lua, id: WindowId) -> mlua::Result<Value> {
    let unit = ui(lua)?.world_windows.borrow().get(&id).and_then(|w| w.unit);
    match (unit, crate::unit::units(lua)) {
        (Some(unit), Some(units)) => crate::unit::push_unit(lua, &units, unit),
        _ => Ok(Value::Nil),
    }
}

/// `WorldFixedWindow:IsOnScreen` (`FUN_1406c3610`).
pub(crate) fn is_on_screen(lua: &mlua::Lua, id: WindowId) -> mlua::Result<bool> {
    Ok(ui(lua)?.world_windows.borrow().get(&id).is_some_and(|w| w.on_screen))
}

/// The unit whose point a window bound to `unit` hangs from: its mount when the form asks for it and the unit rides
/// one that lives (`FUN_14047bd80`, `FUN_14047b6d0`).
fn carrier(units: &Units, unit: u32, use_mount: bool) -> u32 {
    let mount = units.get(unit).map_or(0, |u| u.riding.0);
    let rides = use_mount && mount != 0 && units.get(mount).is_some_and(|m| m.kind == KIND_MOUNT && !m.dead);
    if rides { mount } else { unit }
}

/// `Unit:GetOverheadAnchor` (0x140659ce0 -> `FUN_1404775f0`): `{x, y}`, where the unit's `TEXT` point, else its
/// `NAME` one, is on the screen. **PROVISIONAL**: kept for the dialog's NPC only, the one unit the addons ask for; the
/// screen's corner for the others and until the host has drawn a frame.
pub(crate) fn add_overhead_anchor<M: mlua::UserDataMethods<LuaUnit>>(m: &mut M) {
    m.add_method("GetOverheadAnchor", |lua, this, ()| {
        let Some(u) = crate::unit::units(lua).filter(|u| u.get(this.0).is_some()) else { return Ok(None) };
        let (unit, at) = u.overhead_anchor.get();
        let [x, y] = if unit == this.0 { at } else { [0.0; 2] };
        let t = lua.create_table()?;
        t.set("x", x)?;
        t.set("y", y)?;
        Ok(Some(t))
    });
}

/// Adds `GameLib.WorldLocToScreenPoint(vecPosition)` (`FUN_1406fdf20`), a `Vector3` of the point on the screen in the UI's
/// pixels and its depth, and `GetUnitScreenPosition(unit)` (`FUN_140702900`), `{ nX, nY, bOnScreen }` of the place the unit
/// stands at. Both go by the camera of the last frame and give nothing before the first.
///
/// **PROVISIONAL**: the keys come from `GameLib`'s string constants, as the decompiler hides the calls' arguments, and with
/// them that the unit's place is over the UI's scale too; a unit's place frozen for a blinded player (`FUN_1403d2400`) is not
/// modelled.
pub(crate) fn add_screen_natives(lua: &mlua::Lua, t: &mlua::Table) -> mlua::Result<()> {
    fn project(lua: &mlua::Lua, at: [f32; 3]) -> Option<ScreenPoint> {
        let p = units(lua)?.camera.get()?.project(at);
        let scale = ui(lua).ok()?.tree.borrow().display().scale;
        Some(ScreenPoint { x: p.x / scale, y: p.y / scale, ..p })
    }
    t.set(
        "WorldLocToScreenPoint",
        lua.create_function(|lua, at: mlua::Table| {
            let at = [at.get("x")?, at.get("y")?, at.get("z")?];
            Ok(match project(lua, at) {
                Some(p) => mlua::MultiValue::from_vec(vec![crate::vector::new_vector3(lua, [p.x, p.y, p.depth])?]),
                None => mlua::MultiValue::new(),
            })
        })?,
    )?;
    t.set(
        "GetUnitScreenPosition",
        lua.create_function(|lua, unit: mlua::AnyUserData| {
            let at = unit.borrow::<LuaUnit>().ok().and_then(|unit| units(lua)?.unit_position(unit.0));
            let Some(p) = at.and_then(|at| project(lua, at)) else { return Ok(mlua::MultiValue::new()) };
            let t = lua.create_table()?;
            t.set("nX", p.x)?;
            t.set("nY", p.y)?;
            t.set("bOnScreen", p.on_screen)?;
            Ok(mlua::MultiValue::from_vec(vec![mlua::Value::Table(t)]))
        })?,
    )?;
    Ok(())
}

impl LuaRuntime {
    /// Moves the `WorldFixedWindow`s to where their units are on the screen (`FUN_1406c3500` -> `FUN_1406c2fc0`) and
    /// orders them by depth. Not while the world loads, when the client leaves them where they are.
    pub fn place_world_windows(&self, view: &dyn WorldView, which: Placing) {
        let (Ok(ui), Some(units)) = (ui(self.lua()), self.units()) else { return };
        units.camera.set(view.camera());
        // The pixels over the UI's scale (`ui + 0x58`), as the client's.
        let scale = ui.tree.borrow().display().scale;
        // The dialog's NPC, for `Unit:GetOverheadAnchor`.
        let npc = units.dialog_npc();
        let point = view.attachment(npc, ATTACHMENT_TEXT).or_else(|| view.attachment(npc, ATTACHMENT_NAME));
        if let Some(at) = point.or_else(|| units.unit_position(npc)).filter(|_| npc != 0) {
            let p = view.project(at);
            units.overhead_anchor.set((npc, [p.x / scale, p.y / scale]));
        }
        let mut windows = ui.world_windows.borrow_mut();
        if windows.is_empty() {
            return;
        }
        let blind = units
            .player()
            .and_then(|p| units.get(p).map(|u| u.cc.iter().any(|c| c.state == CC_BLIND)))
            .unwrap_or(false);
        let threshold = {
            let cvars = &host(self.lua()).cvars;
            let cvars = cvars.borrow();
            match (cvars.value("ui.smoothNameplatePositions"), cvars.value("ui.smoothNameplateThresh")) {
                (Some(CVar::Bool(true)), Some(CVar::Number(t))) => *t as f32,
                _ => 0.0,
            }
        };
        let mut gone = Vec::new();
        {
            let mut tree = ui.tree.borrow_mut();
            for (&id, w) in windows.iter_mut() {
                if which == Placing::New && w.placed {
                    continue;
                }
                let (Some(unit), Some(window)) = (w.unit, tree.get(id)) else { continue };
                let flag = |name: &str| window.attr(name).is_some_and(|v| v.trim() == "1");
                if units.get(unit).is_none() {
                    if flag("AutoDestroyWithUnit") {
                        gone.push(id);
                    }
                    w.unit = None;
                    w.on_screen = false;
                    continue;
                }
                let carrier = carrier(&units, unit, flag("UseMountUnit"));
                let anchor = window.world_anchor;
                let at = match w.seen.filter(|_| blind) {
                    Some(seen) => seen,
                    None => {
                        let point = if blind { None } else { view.attachment(carrier, w.attachment) };
                        let Some(at) = point.or_else(|| units.unit_position(carrier)) else { continue };
                        if !blind {
                            w.seen = Some(at);
                        }
                        at
                    }
                };
                let p = view.project(at);
                let p = ScreenPoint { x: p.x / scale, y: p.y / scale, ..p };
                // A step below the threshold (squared, in the UI's units) leaves the window where it is.
                let near = |[x, y, _]: [f32; 3]| (p.x - x).powi(2) + (p.y - y).powi(2) < threshold;
                if !(w.placed && anchor.is_some_and(near)) {
                    tree.set_world_anchor(id, [p.x, p.y, p.depth]);
                }
                w.placed = true;
                if w.on_screen != p.on_screen {
                    w.on_screen = p.on_screen;
                    tree.push_event("WorldLocationOnScreen", id, vec![EventArg::Bool(p.on_screen)]);
                }
            }
            tree.sort_by_depth(DEPTH_STRATUM);
        }
        drop(windows);
        for id in gone {
            let destroyed = ui.tree.borrow_mut().destroy(id);
            ui.forget(&destroyed);
        }
    }
}
