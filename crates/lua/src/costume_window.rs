//! The `CostumeWindow` class's natives (method table `0x140c59430`) over [`openstar_ui::costume`]: which model a
//! window shows, what it wears, and how it is looked at. The client renders it and answers a model with the window's
//! `ModelLoaded` event ([`openstar_ui::WindowTree::model_loaded`]). Written up in `spec/rules/costume-window.md`.
//!
//! The bodies of `IsSheathed`, `StopTalkSequence` and `SetFallbackCamera` are not
//! read: **PROVISIONAL**, what they do comes from their names and from how the stock addons call them.
//!
//! The character customization's natives are in [`crate::customize`]. Not built (logged no-ops):
//! `SetVisualFromItem`, which plays the effects of a spell on the model, as no costume window draws effects; and `SetOverlay`
//! and `SetQuality`, whose use was not read (`spec/rules/costume-window.md` §7).

use std::rc::Rc;

use mlua::{Lua, UserDataMethods, Value, Variadic};
use openstar_ui::{CostumeData, CostumeFace, CostumeItem, CostumeSource, Spin, WindowId};

use crate::costume::{to_integer, DYED};
use crate::item::{instance_of, with_def};
use crate::stage::{actor_arg, Dress, Figure, Stage};
use crate::unit::{units, LuaUnit};
use crate::window::{read, string_arg, ui, wnd_arg, Wnd};

pub(crate) type Args = Variadic<Value>;

/// Runs `f` on a costume window's state; nothing on a window of another class.
pub(crate) fn with(lua: &Lua, id: WindowId, f: impl FnOnce(&mut CostumeData)) -> mlua::Result<()> {
    let ui = ui(lua)?;
    if let Some(c) = ui.tree.borrow_mut().costume_mut(id) {
        f(c);
    }
    Ok(())
}

pub(crate) fn int(lua: &Lua, args: &Args, i: usize) -> i64 {
    args.get(i).map_or(0, |v| to_integer(lua, v))
}

pub(crate) fn number(lua: &Lua, args: &Args, i: usize) -> f32 {
    args.get(i).and_then(|v| lua.coerce_number(v.clone()).ok().flatten()).map_or(0.0, |n| n as f32)
}

/// An integer argument that is there and not negative.
fn id(lua: &Lua, args: &Args, i: usize) -> Option<u32> {
    args.get(i).filter(|v| !v.is_nil()).and_then(|v| u32::try_from(to_integer(lua, v)).ok())
}

fn truthy(args: &Args, i: usize) -> bool {
    !matches!(args.get(i), None | Some(Value::Nil | Value::Boolean(false)))
}

/// The slot (item record `+0x17c`) and display (`+0x184`) of a `Game.ItemData` that shows on a figure, in its own
/// colours (`+0x188`) and those its instance is dyed (instance `+0x88`).
fn worn(lua: &Lua, v: &Value) -> Option<(u16, CostumeItem)> {
    let def = |_: &_, d: &crate::item::ItemDef| Some((d.item_slot as u16, d.item_display, d.color_set));
    let (slot, display, color_set) = with_def(lua, v, None, def)?;
    let dye = instance_of(lua, v).map_or(0, |i| i.dyes);
    (slot != 0 && display != 0).then_some((slot, CostumeItem { display, color_set, dye }))
}

/// Show `figure` in the window.
fn dress_as(c: &mut CostumeData, figure: &Figure) {
    let item = |d: &Dress| CostumeItem { display: d.display, color_set: d.color_set, dye: d.dye };
    let face = match &figure.character_bones {
        Some(bones) => CostumeFace::Bones(bones.iter().map(|b| b.to_bits()).collect()),
        None => {
            let moved = figure.custom.sliders().iter().filter(|s| s.1 != 0.0);
            CostumeFace::Sliders(moved.map(|&(id, value)| (id, value.to_bits())).collect())
        }
    };
    let items = figure.dress.iter().map(|(&slot, d)| (slot as u16, item(d)));
    c.dress(figure.custom.race() as u8, figure.custom.sex() as u8, items, face);
}

/// Show `figure` in the costume window a script's value names (`CharacterScreenLib.ApplyCharacterToCostumeWindow`,
/// `FUN_1404f87c0`).
pub fn dress_window(lua: &Lua, window: &Value, figure: &Figure) -> mlua::Result<()> {
    match wnd_arg(window) {
        Some(id) => with(lua, id, |c| dress_as(c, figure)),
        None => Ok(()),
    }
}

/// A layer of a guild standard as the banner wears it: the part's `itemDisplayIdStandard` in the slot of its item type, dyed as
/// its three `DyeColorRamp` ids say, dyed also by none (`FUN_14057aa00`). `None` for one without a part.
fn layer(lua: &Lua, l: &openstar_wire::GuildStandardPartGroup) -> Option<(u16, CostumeItem)> {
    let u = units(lua)?;
    let display = u.guilds().tables().standard_part_rows.iter().find(|r| r.id == u32::from(l.part_id))?.display;
    let slot = crate::customize::host(lua)?.display_slot(display)?;
    let dye = DYED | u.costume_tables.pack([l.dye_ramp_1, l.dye_ramp_2, l.dye_ramp_3].map(u32::from));
    Some((slot as u16, CostumeItem { display, color_set: 0, dye }))
}

/// The most items `SetItemDye` takes in a table.
const DYE_ITEMS: usize = 6;

pub(crate) fn add_costume_methods<M: UserDataMethods<Wnd>>(m: &mut M) {
    // 0x1404f8a40: a unit, and for the Holo-Wardrobe whether its weapon is sheathed.
    m.add_method("SetCostume", |lua, this, args: Args| {
        let unit = match args.first() {
            Some(Value::UserData(ud)) => ud.borrow::<LuaUnit>().ok().map(|u| u.0),
            _ => None,
        };
        with(lua, this.0, |c| {
            c.show(unit.map_or(CostumeSource::None, CostumeSource::Unit));
            c.sheathed = truthy(&args, 1);
        })?;
        // Whether it took: what makes it fail is in `FUN_1404f69b0`, not read. **PROVISIONAL**: only no unit.
        Ok(unit.is_some())
    });
    // 0x1404f8b00: a `Creature2` id.
    m.add_method("SetCostumeToCreatureId", |lua, this, args: Args| {
        let id = int(lua, &args, 0) as u32;
        with(lua, this.0, |c| c.show(if id == 0 { CostumeSource::None } else { CostumeSource::Creature(id) }))
    });
    // 0x1404f9390.
    m.add_method("SetCostumeToRaceGender", |lua, this, args: Args| {
        let (race, sex) = (int(lua, &args, 0) as u8, int(lua, &args, 1) as u8);
        with(lua, this.0, |c| c.show(CostumeSource::Figure { race, sex }))
    });
    // 0x1404f9500 (`FUN_1404f73e0`): an actor of the PreGame stage as it is now; nothing for one that is no figure.
    m.add_method("SetCostumeToActor", |lua, this, actor: Value| {
        let Some(stage) = lua.app_data_ref::<Rc<Stage>>().map(|s| Rc::clone(&s)) else { return Ok(()) };
        let Some(figure) = actor_arg(&actor).and_then(|a| stage.figure(a)) else { return Ok(()) };
        with(lua, this.0, |c| dress_as(c, &figure))
    });
    // 0x1404f9ee0: the items of a `CharacterCreation.tbl` row, over what the model has on.
    m.add_method("SetItemsByCreationId", |lua, this, args: Args| {
        let Some(stage) = lua.app_data_ref::<Rc<Stage>>().map(|s| Rc::clone(&s)) else { return Ok(()) };
        let gear = stage.creation_gear(int(lua, &args, 0) as u32);
        with(lua, this.0, |c| {
            for (slot, display) in gear.unwrap_or_default() {
                c.set_item(slot as u16, Some(CostumeItem { display, ..CostumeItem::default() }));
            }
        })
    });
    // 0x1404f9580: the banner's model with each layer in its slot, seen by the `Paperdoll` camera. What is no standard is a
    // bare banner.
    m.add_method("SetCostumeToGuildStandard", |lua, this, args: Args| {
        let layers = match (args.first(), units(lua)) {
            (Some(Value::Table(t)), Some(u)) => {
                let s = crate::guild::standard(t, &u.guilds().tables().standard_parts)?;
                [s.background_icon, s.foreground_icon, s.scan_lines].iter().filter_map(|l| layer(lua, l)).collect()
            }
            _ => Vec::new(),
        };
        with(lua, this.0, |c| {
            c.show(CostumeSource::GuildStandard);
            for (slot, item) in layers {
                c.set_item(slot, Some(item));
            }
            c.set_camera("Paperdoll");
        })
    });
    // 0x1404f9ca0: one layer (`{ idPart, idColor1, idColor2, idColor3 }`), on whatever model there is.
    m.add_method("SetGuildStandardPart", |lua, this, args: Args| {
        let (Some(Value::Table(t)), Some(u)) = (args.first(), units(lua)) else { return Ok(()) };
        let part = crate::guild::standard_part(Some(t), &u.guilds().tables().standard_parts)?;
        let Some((slot, item)) = layer(lua, &part) else { return Ok(()) };
        with(lua, this.0, |c| if c.look.source != CostumeSource::None { c.set_item(slot, Some(item)) })
    });
    // 0x1404f9970: the player with its weapon sheathed, customized as the other window's figure is; what that one wears is
    // not taken over. False without a window or a player.
    m.add_method("SetCostumeFromCostumeWindow", |lua, this, args: Args| {
        let other = match args.first().and_then(wnd_arg) {
            Some(id) if read(lua, id, |w| w.costume.is_some())? == Some(true) => id,
            _ => return Ok(false),
        };
        let Some(player) = units(lua).and_then(|u| u.player()) else { return Ok(false) };
        // Read before, as a window can be given what it shows itself.
        let figure = crate::customize::figure(lua, other)?;
        with(lua, this.0, |c| {
            c.show(CostumeSource::Unit(player));
            c.sheathed = true;
        })?;
        if let Some(figure) = figure {
            crate::customize::take(lua, this.0, &figure)?;
        }
        Ok(true)
    });
    // 0x1404fa0b0, 0x1404fa280 (an item or a table of them and three `DyeColorRamp` ids; a channel whose id has no
    // row keeps the item's own colour), 0x1404fa200.
    m.add_method("SetItem", |lua, this, args: Args| {
        let Some((slot, item)) = args.first().and_then(|v| worn(lua, v)) else { return Ok(()) };
        with(lua, this.0, |c| c.set_item(slot, Some(item)))
    });
    m.add_method("SetItemDye", |lua, this, args: Args| {
        let items: Vec<(u16, CostumeItem)> = match args.first() {
            Some(Value::Table(t)) => {
                let items = t.pairs::<Value, Value>().filter_map(|p| p.ok());
                items.filter_map(|(_, v)| worn(lua, &v)).take(DYE_ITEMS).collect()
            }
            v => v.and_then(|v| worn(lua, v)).into_iter().collect(),
        };
        let ids = [1, 2, 3].map(|i| int(lua, &args, i) as u32);
        let dye = units(lua).map_or(0, |u| u.costume_tables.pack(ids));
        with(lua, this.0, |c| {
            for (slot, item) in items {
                c.set_item(slot, Some(CostumeItem { dye, ..item }));
            }
        })
    });
    m.add_method("RemoveItem", |lua, this, args: Args| {
        let slot = int(lua, &args, 0) as u16;
        with(lua, this.0, |c| c.set_item(slot, None))
    });
    // 0x1404fa760: an `ItemSlot` (a mount's 65 to 69) and an `ItemDisplay` id.
    m.add_method("SetAttachment", |lua, this, args: Args| {
        let (Some(slot), Some(display)) = (id(lua, &args, 0), id(lua, &args, 1)) else { return Ok(()) };
        with(lua, this.0, |c| c.attach(slot as u16, display))
    });
    // 0x1404f8870, a `ModelCamera.EnumName`.
    m.add_method("SetCamera", |lua, this, args: Args| {
        let name = string_arg(args.first());
        with(lua, this.0, |c| c.set_camera(&name))
    });
    m.add_method("SetFallbackCamera", |lua, this, args: Args| {
        let name = string_arg(args.first());
        with(lua, this.0, |c| c.fallback_camera = openstar_ui::costume::model_camera(&name).or(c.fallback_camera))
    });
    // 0x1404f8b40.
    m.add_method("SetMask", |lua, this, args: Args| {
        let mask = string_arg(args.first());
        crate::movie_window::set_mask(lua, this.0, mask.clone())?;
        with(lua, this.0, |c| c.mask = mask)
    });
    // 0x1404f8bb0, 0x1404f8d00 (a `ModelSequence` id).
    m.add_method("SetAnimated", |lua, this, args: Args| with(lua, this.0, |c| c.animated = truthy(&args, 0)));
    m.add_method("SetModelSequence", |lua, this, args: Args| {
        let sequence = u16::try_from(int(lua, &args, 0)).ok().filter(|&s| s != 0);
        with(lua, this.0, |c| c.sequence = sequence)
    });
    // 0x1404f8c60, 0x1404f8cb0.
    m.add_method("SetFrame", |lua, this, args: Args| {
        let frame = int(lua, &args, 0) as i32;
        with(lua, this.0, |c| c.play_from(frame, c.speed))
    });
    m.add_method("SetSpeed", |lua, this, args: Args| {
        let speed = number(lua, &args, 0);
        with(lua, this.0, |c| c.play_from(c.frame, speed))
    });
    // 0x1404f8d90, 0x1404f8dc0: the communicator's portraits while their unit talks (`CommDisplay.lua`).
    m.add_method("PlayTalkSequence", |lua, this, _: Args| with(lua, this.0, CostumeData::talk));
    m.add_method("StopTalkSequence", |lua, this, _: Args| with(lua, this.0, |c| c.sequence = None));
    // 0x1404f8ea0, 0x1404f8f60.
    m.add_method("SetSheathed", |lua, this, args: Args| with(lua, this.0, |c| c.sheathed = truthy(&args, 0)));
    m.add_method("IsSheathed", |lua, this, ()| {
        Ok(read(lua, this.0, |w| w.costume.as_ref().is_some_and(|c| c.sheathed))?.unwrap_or(false))
    });
    // 0x1404f9000, 0x1404f90c0, 0x1404f9190, 0x1404f9260.
    m.add_method("SetSpin", |lua, this, args: Args| {
        let degrees = number(lua, &args, 0) as i32;
        with(lua, this.0, |c| c.set_spin(degrees))
    });
    // Only `true` counts as held.
    let held = |args: &Args| matches!(args.first(), Some(Value::Boolean(true)));
    m.add_method("ToggleLeftSpin", move |lua, this, args: Args| {
        with(lua, this.0, |c| c.toggle_spin(Spin::Left, held(&args)))
    });
    m.add_method("ToggleRightSpin", move |lua, this, args: Args| {
        with(lua, this.0, |c| c.toggle_spin(Spin::Right, held(&args)))
    });
    m.add_method("ResetSpin", |lua, this, _: Args| with(lua, this.0, CostumeData::reset_spin));
    m.add_method("SetToolEquipped", |lua, this, args: Args| with(lua, this.0, |c| c.equip_tool(truthy(&args, 0))));
}

/// The class's `SetZoom` (0x1404f92a0), and its `ResetZoom` (0x1404f9360) without a zoom.
pub(crate) fn set_zoom(lua: &Lua, id: WindowId, zoom: Option<&Args>) -> mlua::Result<()> {
    let zoom = zoom.map_or(0.0, |args| number(lua, args, 0));
    with(lua, id, |c| c.set_zoom(zoom))
}
