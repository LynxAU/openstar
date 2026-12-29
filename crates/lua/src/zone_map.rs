//! What a `ZoneMapWindow` shows (`spec/rules/zone-map-window.md`): each frame the zone's picture, its points of
//! interest and the player go into the window's [`ZoneMapData`], which `openstar_ui::zone_map` draws; and the natives
//! that ask about the map's zones or set how it looks. The projection and the display modes are in
//! [`crate::window`].

use std::sync::Arc;

use mlua::{Lua, MultiValue, UserDataMethods, Value, Variadic};
use openstar_ui::geom::Rect;
use openstar_ui::zone_map::{ArtReady, HexSprites, HexState, MapPicture, MapPoint, MAP_SIZE};
use openstar_ui::WindowId;

use crate::map_zone::{hex_at, hex_corner, hex_middle, zone_edges, MapZoneRow};
use crate::unit::{units, Units};
use crate::window::{self, ui, Wnd};
use crate::zone_map_marks::{string_arg, Marks};

/// What a zone map keeps besides its window's properties.
#[derive(Default)]
pub(crate) struct MapState {
    picture: Option<Picture>,
    /// Whether the player does not show (`+0x534` is 0; the constructor sets 1).
    player_off: bool,
    /// Whether the points of interest do not show (`+0x53c` is 0; the constructor sets 1).
    points_off: bool,
    /// Ghost mode (`+0x4c0`), which only the natives know here.
    ghost: bool,
    /// The player's position the map last followed (`+0x550`).
    followed: Option<(f32, f32)>,
    pub(crate) marks: Marks,
}

/// The part of the world a map shows (`FUN_14052b1a0`): the rect it is drawn in, relative to the window, what lies in
/// its middle and the world units a pixel spans.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Area {
    pub(crate) rect: [i32; 4],
    pub(crate) centre: (f32, f32),
    pub(crate) scale: f32,
}

impl Area {
    /// Of `edges` (west, north, east, south) drawn over `rect`, with `scale` world units to a pixel.
    fn over([west, north, east, south]: [f32; 4], rect: [i32; 4], scale: f32) -> Area {
        Area { rect, centre: ((west + east) * 0.5, (north + south) * 0.5), scale }
    }

    /// The pixel of a world place over a continent (`FUN_14052ab00`), rounded half up.
    fn pixel(&self, [west, north, ..]: [f32; 4], x: f32, z: f32) -> (i32, i32) {
        let [l, t, ..] = self.rect;
        (((x - west) / self.scale + 0.5) as i32 + l, ((z - north) / self.scale + 0.5) as i32 + t)
    }

    /// The world x and z under a pixel over a continent, the way back of [`Area::pixel`] (`FUN_14052af60`): from the
    /// corner, not from the middle, which the rect's whole pixels put elsewhere.
    fn world_at(&self, [west, north, ..]: [f32; 4], px: i32, py: i32) -> (f32, f32) {
        let [l, t, ..] = self.rect;
        (west + (px - l) as f32 * self.scale, north + (py - t) as f32 * self.scale)
    }
}

/// What a map shows: the area, and the zones whose objects and regions are on it.
pub(crate) struct Shown {
    pub(crate) area: Area,
    pub(crate) zones: Vec<u32>,
}

/// `FUN_14052b1a0`: the loaded zone's area in the modes 1 to 3, its continent's in the Continent mode.
pub(crate) fn shown_area(lua: &Lua, id: WindowId) -> mlua::Result<Option<Shown>> {
    let Some((u, (row, client))) = units(lua).zip(window::zone_map_view(lua, id)?) else { return Ok(None) };
    let mode = window::zone_map_int(lua, id, "zone_map_mode", 3)?;
    if mode == 4 {
        let zones = u.map_zones();
        let Some(c) = zones.continent(row.continent).filter(|c| c.art().is_some()) else { return Ok(None) };
        let rect = c.projected(window::fit_map(client, c.image_size, false));
        let edges @ [west, _, east, _] = c.edges();
        let area = Area::over(edges, rect, (east - west) / (rect[2] - rect[0]) as f32);
        return Ok(Some(Shown { area, zones: zones.zones_of(c.id).collect() }));
    }
    if mode > 4 {
        return Ok(None);
    }
    let rect @ [l, t, r, b] = window::zone_map_drawn_rect(&row, client, mode);
    let edges @ [west, north, east, south] = zone_edges(&row);
    let area = if mode == 3 {
        let scale = if south - north <= east - west { (east - west) / (r - l) as f32 } else { (south - north) / (b - t) as f32 };
        Area::over(edges, rect, scale)
    } else {
        let scale = window::zone_map_base_scale(&row) * if mode == 1 { 0.5 } else { 1.0 };
        let pan = window::zone_map_pan(lua, id)?;
        let middle = |from: f32, pan: f32, size: i32| from + scale * pan + size as f32 * scale * 0.5;
        Area { rect, centre: (middle(west, pan.0, r - l), middle(north, pan.1, b - t)), scale }
    };
    Ok(Some(Shown { area, zones: vec![row.id] }))
}

/// The world x and z under a pixel of the map in the Continent mode ([`Area::world_at`]), `None` without a continent.
pub(crate) fn continent_world_at(lua: &Lua, id: WindowId, px: i32, py: i32) -> mlua::Result<Option<(f32, f32)>> {
    let Some((u, row)) = units(lua).zip(window::zone_map_row(lua, id)?) else { return Ok(None) };
    let area = shown_area(lua, id)?.map(|s| s.area);
    Ok(area.zip(u.map_zones().continent(row.continent)).map(|(a, c)| a.world_at(c.edges(), px, py)))
}

/// The picture of a zone and what it was made from.
struct Picture {
    zone: u32,
    /// The exploration's version ([`crate::map_zone::ZoneExploration`]).
    explored: u32,
    /// The overlay's version ([`Marks::version`]).
    overlay: u32,
    picture: Arc<MapPicture>,
}

/// Each frame: what every zone map on the screen shows follows its zone, the exploration and the player.
pub(crate) fn update(lua: &Lua) {
    let Ok(host) = ui(lua) else { return };
    let maps: Vec<WindowId> = host.tree.borrow().shown_zone_maps();
    let Some(u) = units(lua).filter(|_| !maps.is_empty()) else { return };
    for id in maps {
        if let Err(e) = update_map(lua, &u, id) {
            log::warn!(target: "lua", "zone map: {e}");
        }
    }
}

/// Changes what map `id` keeps.
pub(crate) fn with_state<R>(lua: &Lua, id: WindowId, f: impl FnOnce(&mut MapState) -> R) -> mlua::Result<R> {
    Ok(f(ui(lua)?.zone_maps.borrow_mut().entry(id).or_default()))
}

/// The map's frame update (`FUN_14052a8c0`): when the player moved, which the first time counts as, whether they show
/// is worked out again and in the panning modes the map centres on them (`FUN_14052e160`). In the client the square
/// of the way must be over 1e-5 (`DAT_140c46288`); here any move counts.
fn follow_player(lua: &Lua, u: &Units, id: WindowId) -> mlua::Result<()> {
    let [x, _, z] = u.player_position.get();
    if u.player().is_none() || with_state(lua, id, |s| s.followed.replace((x, z)) == Some((x, z)))? {
        return Ok(());
    }
    player_indicator(lua, id)?;
    window::zone_map_center(lua, id)
}

fn update_map(lua: &Lua, u: &Units, id: WindowId) -> mlua::Result<()> {
    follow_player(lua, u, id)?;
    let mode = window::zone_map_int(lua, id, "zone_map_mode", 3)?;
    let view = window::zone_map_view(lua, id)?;
    let (mut picture, mut continent, mut points, mut arrow) = (None, None, Vec::new(), None);
    let (marks, lines) = match shown_area(lua, id)? {
        Some(s) => with_state(lua, id, |m| {
            let shows = |z| s.zones.contains(&z);
            (m.marks.drawn(&s.area, |unit| u.unit_position(unit), shows), m.marks.lines_drawn(&s.area, shows))
        })?,
        None => Default::default(),
    };
    if let Some((row, client)) = &view {
        let rect = |[l, t, r, b]: [i32; 4]| Rect::new(l as f32, t as f32, r as f32, b as f32);
        // FUN_14052bd40: the player shows with `+0x534` set, a player and a continent that holds the world.
        let on = u.player().is_some() && u.map_zones().continent_holds(row.continent, world(lua));
        let on = on && with_state(lua, id, |s| !s.player_off)?;
        let [x, _, z] = u.player_position.get();
        // The arrow turns by `2 pi` less the unit's facing (`+0x12c0`), which grows to the west from north.
        let turn = -u.player_yaw.get();
        if mode == 4 {
            // FUN_1405286f0: the continent's art over the drawn rect.
            if let Some(c) = u.map_zones().continent(row.continent).filter(|c| c.art().is_some()) {
                let (w, h) = c.image_size;
                let dst = window::fit_map(*client, (w, h), false);
                let art = c.art().unwrap_or_default();
                continent = Some((Arc::from(art), rect(dst), Rect::new(0.0, 0.0, w as f32, h as f32)));
                if let Some(s) = shown_area(lua, id)?.filter(|_| on) {
                    arrow = Some((s.area.pixel(c.edges(), x, z), turn));
                }
            }
        } else if mode < 4 {
            let pan = window::zone_map_pan(lua, id)?;
            let dst = window::zone_map_drawn_rect(row, *client, mode);
            let hexes = zone_picture(lua, u, id, row)?;
            picture = Some((hexes, rect(dst), source_rect(row, dst, mode, pan)));
            let to_window = |x: f32, z: f32| {
                let (px, py) = window::zone_map_pixel(row, *client, mode, x, z);
                if mode < 3 { (px - pan.0 as i32, py - pan.1 as i32) } else { (px, py) }
            };
            if with_state(lua, id, |s| !s.points_off)? {
                points = shown_points(u, row, *client, to_window);
            }
            if on {
                arrow = Some((to_window(x, z), turn));
            }
        }
    }
    let host = ui(lua)?;
    if let Some(m) = host.tree.borrow_mut().get_mut(id).and_then(|w| w.zone_map.as_mut()) {
        (m.picture, m.continent, m.points, m.arrow, m.marks) = (picture, continent, points, arrow, marks);
        m.lines = lines;
    }
    Ok(())
}

/// The part of the zone's art the drawn rect `dst` shows, in map pixels (`FUN_14052bd40`): all of the zone (without
/// the margins of `FUN_14052b810`) in the Scaled mode; in the panning modes as much as fits from the pan on, half as
/// much each way in SuperPanning.
fn source_rect(row: &MapZoneRow, dst: [i32; 4], mode: i64, pan: (f32, f32)) -> Rect {
    let (w, h) = window::zone_map_size(row);
    let (mx, my) = ((MAP_SIZE - w as f32) * 0.5, (MAP_SIZE - h as f32) * 0.5);
    if mode >= 3 {
        return Rect::new(mx, my, mx + w as f32, my + h as f32);
    }
    let zoom = if mode == 1 { 0.5 } else { 1.0 };
    let (l, t) = (mx + pan.0 * zoom, my + pan.1 * zoom);
    Rect::new(l, t, l + (dst[2] - dst[0]) as f32 * zoom, t + (dst[3] - dst[1]) as f32 * zoom)
}

/// The picture of `row` for map `id`, made again when the zone or its exploration changed.
fn zone_picture(lua: &Lua, u: &Units, id: WindowId, row: &MapZoneRow) -> mlua::Result<Arc<MapPicture>> {
    let explored = u.zone_exploration_version(row.id);
    with_state(lua, id, |s| {
        if let Some(p) = s.picture.as_ref().filter(|p| (p.zone, p.explored, p.overlay) == (row.id, explored, s.marks.version)) {
            return p.picture.clone();
        }
        let ready = s.picture.as_ref().filter(|p| p.zone == row.id).map(|p| p.picture.ready.clone());
        let picture = Arc::new(make_picture(u, row, &s.marks, ready.unwrap_or_default()));
        s.picture = Some(Picture { zone: row.id, explored, overlay: s.marks.version, picture: picture.clone() });
        picture
    })
}

/// The art and the hexes of `row`: `FUN_14052d5c0` and `FUN_14052d8a0` for the cells, the constants of
/// `FUN_14052db00` for where the art lies in the world.
fn make_picture(u: &Units, row: &MapZoneRow, marks: &Marks, ready: ArtReady) -> MapPicture {
    let overlay = marks.overlay_cells(row.id);
    let bounds @ [x0, y0, x1, y1] = row.bounds();
    let mut cells = Vec::with_capacity(((x1 - x0).max(0) * (y1 - y0).max(0)) as usize);
    for y in y0..y1 {
        for x in x0..x1 {
            let state = match row.hex_flags((x, y)) {
                f if f & 1 != 0 => HexState::Outside,
                _ if u.hex_explored(row, (x, y)) => HexState::Explored,
                _ => HexState::Unexplored,
            };
            cells.push([state as u8, overlay.get(&(x, y)).copied().unwrap_or(MapPicture::NO_OVERLAY)]);
        }
    }
    let scale = window::zone_map_base_scale(row);
    let (w, h) = window::zone_map_size(row);
    let (west, north) = hex_corner(x0, y0);
    let margin = |size: i32| (2048 - size) as f32 * 0.5 * scale;
    MapPicture {
        art: format!("UI/Maps/{}/UI_CRB_Revealed.tex", row.folder).into(),
        ready,
        bounds,
        scale,
        origin: [west - margin(w), north - margin(h)],
        cells,
        overlay: marks.colors(),
    }
}

/// The zone's points of interest inside `client` whose hexes are explored. **PROVISIONAL**: the client also wants the
/// hex's byte in the array `+0x548` set; what fills it is not read.
fn shown_points(
    u: &Units,
    row: &MapZoneRow,
    [l, t, r, b]: [i32; 4],
    to_window: impl Fn(f32, f32) -> (i32, i32),
) -> Vec<MapPoint> {
    row.points
        .iter()
        .map(|p| (p, to_window(p.position.0, p.position.1)))
        .filter(|(p, (x, y))| {
            let hex = hex_at(p.position.0, p.position.1);
            l <= *x && *x < r && t <= *y && *y < b && row.holds(hex) && u.hex_explored(row, hex)
        })
        .map(|(p, at)| MapPoint { at, sprite: p.sprite.clone(), label: p.name.clone() })
        .collect()
}

/// What `GetHexAtPoint` (`FUN_140531050`) adds in the Continent mode for the zone of the map's continent under `hex`
/// (`FUN_140449420`): its name, its id, and the pixel (`FUN_14052ab00`) of the middle of its bounds' middle hex.
pub(crate) fn add_zone_label(lua: &Lua, id: WindowId, hex: (i32, i32), t: &mlua::Table) -> mlua::Result<()> {
    if window::zone_map_int(lua, id, "zone_map_mode", 3)? != 4 {
        return Ok(());
    }
    let Some((u, row)) = units(lua).zip(window::zone_map_row(lua, id)?) else { return Ok(()) };
    let zones = u.map_zones();
    let Some(zone) = zones.zone_under(row.continent, hex).and_then(|id| zones.get(id)) else { return Ok(()) };
    t.set("strZone", zone.name.as_str())?;
    t.set("idZone", zone.id)?;
    let Some((c, s)) = zones.continent(row.continent).zip(shown_area(lua, id)?) else { return Ok(()) };
    let [x0, y0, x1, y1] = zone.bounds();
    let (x, z) = hex_middle(((x0 + x1) >> 1, (y0 + y1) >> 1));
    let (px, py) = s.area.pixel(c.edges(), x, z);
    t.set("nLabelX", px)?;
    t.set("nLabelY", py)
}

/// The world the player is in.
pub(crate) fn world(lua: &Lua) -> u32 {
    crate::gamelib::game_info(lua).map_or(0, |i| i.world_id.get())
}

/// `FUN_140529ff0`: whether the player shows (`+0x534`): on a map without a zone, else with a player, and over a
/// zone with a parent only while they are in that very zone. **PROVISIONAL**: `FUN_14052b8d0`, which finds the zone
/// they are in, is not read; taken as `GetCurrentZoneMap`'s search. The other rules for a player inside a building
/// are not modelled, as whether one is inside is not known.
fn player_shown(lua: &Lua, u: &Units, id: WindowId) -> mlua::Result<bool> {
    let Some(row) = window::zone_map_row(lua, id)? else { return Ok(true) };
    if u.player().is_none() {
        return Ok(false);
    }
    Ok(row.parent == 0 || u.current_map_zone(world(lua), None).is_some_and(|z| z.id == row.id))
}

/// Sets `+0x534` again, as `SetZone`, `SetDisplayMode` and the frame update do; a change fires
/// `ZoneMapPlayerIndicatorUpdated` with the new value.
pub(crate) fn player_indicator(lua: &Lua, id: WindowId) -> mlua::Result<()> {
    let Some(u) = units(lua) else { return Ok(()) };
    let on = player_shown(lua, &u, id)?;
    if with_state(lua, id, |s| std::mem::replace(&mut s.player_off, !on) == on)? {
        let args = MultiValue::from_vec(vec![Value::Boolean(on)]);
        crate::host::host(lua).fire(lua, "ZoneMapPlayerIndicatorUpdated", &args);
    }
    Ok(())
}

/// Adds the natives of this module to the `ZoneMapWindow` class.
pub(crate) fn add_methods<M: UserDataMethods<Wnd>>(m: &mut M) {
    add_hex_methods(m);
    // The setters of what the paint reads: `+0x530`, `+0x470` and `+0x408`.
    m.add_method("ShowLabels", |lua, this, args: Variadic<Value>| {
        let on = args.first().is_some_and(|v| !matches!(v, Value::Nil | Value::Boolean(false)));
        set(lua, this.0, |m| m.show_labels = on)
    });
    m.add_method("SetLabelTextColor", |lua, this, color: Value| {
        match window::color_arg(lua, &color) {
            Some(c) => set(lua, this.0, |m| m.label_color = c),
            None => Ok(()),
        }
    });
    m.add_method("SetPlayerArrowSprite", |lua, this, sprite: Option<String>| {
        set(lua, this.0, |m| m.arrow_sprite = sprite.unwrap_or_default())
    });
    // FUN_14052ebc0: `+0x530`.
    m.add_method("IsShowLabelsOn", |lua, this, _args: Variadic<Value>| {
        let on = window::read(lua, this.0, |w| w.zone_map.as_ref().map(|m| m.show_labels))?.flatten();
        Ok(on.map(Value::Boolean).into_iter().collect::<MultiValue>())
    });
    // FUN_140536930: `+0x438`.
    m.add_method("SetLabelBackerSprite", |lua, this, args: Variadic<Value>| {
        set(lua, this.0, |m| m.label_backer = string_arg(args.first()))
    });
    // FUN_14052ec10: `+0x534`, until the map works it out again; no event tells of it.
    m.add_method("ShowPlayer", |lua, this, args: Variadic<Value>| {
        let off = matches!(args.first(), None | Some(Value::Nil | Value::Boolean(false)));
        with_state(lua, this.0, |s| s.player_off = off)
    });
    // FUN_14052eaf0: whether the loaded zone's art is there (`+0x584` is 2), false for another window. The client loads
    // the art with the zone; here it is there once the map has been drawn with it, so never without a renderer.
    m.add_method("IsZoneReady", |lua, this, _args: Variadic<Value>| {
        let Some(row) = window::zone_map_row(lua, this.0)? else { return Ok(false) };
        with_state(lua, this.0, |s| s.picture.as_ref().is_some_and(|p| p.zone == row.id && p.picture.ready.get()))
    });
    // FUN_14052f7b0.
    m.add_method("GetAllZoneInfo", |lua, this, _args: Variadic<Value>| {
        if !window::is_zone_map(lua, this.0)? {
            return Ok(MultiValue::new());
        }
        Ok(maybe(Some(crate::map_zone::all_zone_tables(lua)?)))
    });
    // FUN_14052fa80: the ids of the continents that have a map.
    m.add_method("GetContinents", |lua, this, _args: Variadic<Value>| {
        let Some(u) = units(lua).filter(|_| window::is_zone_map(lua, this.0).unwrap_or(false)) else {
            return Ok(MultiValue::new());
        };
        Ok(maybe(Some(lua.create_sequence_from(u.map_zones().listed_continents(world(lua)))?)))
    });
    // FUN_14052fa00: not an index, the id of the map's continent (`+0x4a8`), 0 without one.
    m.add_method("GetCurrentContinentIndex", |lua, this, _args: Variadic<Value>| {
        if !window::is_zone_map(lua, this.0)? {
            return Ok(MultiValue::new());
        }
        let row = window::zone_map_row(lua, this.0)?.zip(units(lua));
        let id = row.and_then(|(r, u)| u.map_zones().continent(r.continent).map(|c| c.id)).unwrap_or(0);
        Ok(MultiValue::from_vec(vec![Value::Integer(id.into())]))
    });
    // FUN_14052f370: the zone's table, as `GetContinentZoneInfo` lists it; the loaded zone's without an id or with a
    // negative one.
    m.add_method("GetZoneInfo", |lua, this, args: Variadic<Value>| {
        let id = match args.first() {
            None | Some(Value::Nil) => -1,
            v => window::int_arg(v).into(),
        };
        let id = if id < 0 { window::zone_map_int(lua, this.0, "zone_map_zone", 0)? } else { id };
        Ok(maybe(crate::map_zone::zone_info(lua, id as u32)?))
    });
    // FUN_14052f4e0: the zones whose parent the given one is.
    m.add_method("GetAllSubZoneInfo", |lua, _this, args: Variadic<Value>| {
        Ok(maybe(crate::map_zone::sub_zone_tables(lua, window::int_arg(args.first()) as u32)?))
    });
    // FUN_14052fc40.
    m.add_method("GetContinentInfo", |lua, _this, args: Variadic<Value>| {
        crate::map_zone::continent_info(lua, window::int_arg(args.first()) as u32)
    });
    // FUN_140530160: with a zone loaded, whether its art, 2048 pixels square or twice that in the SuperPanning mode, is
    // wider or higher than the client rect.
    m.add_method("CanZoomZone", |lua, this, _args: Variadic<Value>| {
        let size = if window::zone_map_int(lua, this.0, "zone_map_mode", 3)? == 1 { 4096 } else { 2048 };
        Ok(window::zone_map_view(lua, this.0)?.is_some_and(|(_, [l, t, r, b])| size > r - l || size > b - t))
    });
    // FUN_140536ec0: whether the points of interest show; not a toggle, for all its name.
    m.add_method("TogglePOIs", |lua, this, args: Variadic<Value>| {
        let off = matches!(args.first(), None | Some(Value::Nil | Value::Boolean(false)));
        with_state(lua, this.0, |s| s.points_off = off)
    });
    // FUN_140536e00 / FUN_140536e80. **PROVISIONAL**: only kept: how see-through the ghost map is comes from
    // `DAT_140c4a0b0`, and what writes that is not read.
    m.add_method("SetGhostWindow", |lua, this, args: Variadic<Value>| {
        let on = !matches!(args.first(), None | Some(Value::Nil | Value::Boolean(false)));
        with_state(lua, this.0, |s| s.ghost = on)
    });
    m.add_method("IsShowingGhostWindow", |lua, this, _args: Variadic<Value>| with_state(lua, this.0, |s| s.ghost));
    // FUN_14052ec80: `+0x534`.
    m.add_method("IsShowPlayerOn", |lua, this, _args: Variadic<Value>| with_state(lua, this.0, |s| !s.player_off));
}

/// The first argument as an id, read only when it is given and not nil, and then checked (`FUN_140056d60`).
pub(crate) fn id_arg(args: &[Value], name: &str) -> mlua::Result<u32> {
    match args.first() {
        None | Some(Value::Nil) => Ok(0),
        Some(v) => crate::chat::check_integer(v, 1, name).map(|n| n as u32),
    }
}

/// The natives about the map's hexes, its nemesis regions and its level bands. Each gives nothing for a window that is
/// not a zone map (`FUN_14052e9b0`).
fn add_hex_methods<M: UserDataMethods<Wnd>>(m: &mut M) {
    /// The loaded zone's id.
    fn loaded(lua: &Lua, id: WindowId) -> mlua::Result<Option<u32>> {
        Ok(window::zone_map_row(lua, id)?.map(|z| z.id))
    }
    // FUN_14052ecd0: `+0x538`.
    m.add_method("ShowLevelBandLabels", |lua, this, args: Variadic<Value>| {
        let on = !matches!(args.first(), None | Some(Value::Nil | Value::Boolean(false)));
        set(lua, this.0, |m| m.show_level_bands = on)
    });
    // FUN_140530210: the loaded zone's regions.
    m.add_method("GetAllNemesisRegionInfo", |lua, this, _args: Variadic<Value>| {
        let Some(zone) = loaded(lua, this.0)? else { return Ok(MultiValue::new()) };
        Ok(maybe(crate::map_overlay::nemesis_regions(lua, zone)?))
    });
    // FUN_140530620: `(idRegion)`, of any zone, but only with one loaded.
    m.add_method("GetNemesisRegionInfo", |lua, this, args: Variadic<Value>| {
        if loaded(lua, this.0)?.is_none() {
            return Ok(MultiValue::new());
        }
        Ok(maybe(crate::map_overlay::nemesis_region(lua, id_arg(&args, "GetNemesisRegionInfo")?)?))
    });
    // FUN_140530990: `(idMapZone)`; the loaded zone does not matter.
    m.add_method("GetLevelBandRegionInfo", |lua, this, args: Variadic<Value>| {
        if !window::is_zone_map(lua, this.0)? {
            return Ok(MultiValue::new());
        }
        Ok(maybe(Some(crate::map_overlay::level_bands(lua, id_arg(&args, "GetLevelBandRegionInfo")?)?)))
    });
    // FUN_1405318e0: `(idMapZone, idHexGroup)`, 0 for the loaded zone, which the client then reads without a check; here
    // a map without one has no hexes.
    m.add_method("GetHexGroupHexes", |lua, this, args: Variadic<Value>| {
        if !window::is_zone_map(lua, this.0)? {
            return Ok(MultiValue::new());
        }
        let zone = match window::int_arg(args.first()) as u32 {
            0 => loaded(lua, this.0)?.unwrap_or(0),
            id => id,
        };
        Ok(maybe(Some(crate::map_overlay::hex_group_hexes(lua, zone, window::int_arg(args.get(1)) as u32)?)))
    });
    // FUN_140531c50 / FUN_140531bf0: the loaded zone's explored hexes and those that count (slot `0xa8`), 0 without one.
    type Count = fn((u32, u32)) -> u32;
    let counts: [(&str, Count); 2] = [("GetRevealedHexCount", |c| c.0), ("GetNecessaryHexCount", |c| c.1)];
    for (name, count) in counts {
        m.add_method(name, move |lua, this, _args: Variadic<Value>| {
            if !window::is_zone_map(lua, this.0)? {
                return Ok(MultiValue::new());
            }
            let known = loaded(lua, this.0)?.zip(units(lua)).map(|(zone, u)| u.zone_explored(zone));
            Ok(MultiValue::from_vec(vec![Value::Integer(count(known.unwrap_or_default()).into())]))
        });
    }
    // FUN_1405366b0 / FUN_1405367f0: `(strSprite)`, the fill; FUN_140536a50 / FUN_140536c20: `(nEdge, strSprite)`, the
    // edge from 1 to 6, nothing for another.
    type Side = fn(&mut HexSprites) -> &mut [String; 7];
    let sides: [(&str, &str, Side); 2] = [
        ("SetActiveHexSprite", "SetActiveHexEdgeSprite", |s| &mut s.active),
        ("SetInactiveHexSprite", "SetInactiveHexEdgeSprite", |s| &mut s.inactive),
    ];
    for (fill, edge, side) in sides {
        m.add_method(fill, move |lua, this, args: Variadic<Value>| {
            set(lua, this.0, |m| side(&mut m.hex_sprites)[0] = string_arg(args.first()))
        });
        m.add_method(edge, move |lua, this, args: Variadic<Value>| {
            let edge = window::int_arg(args.first());
            if !(1..=6).contains(&edge) {
                return Ok(());
            }
            set(lua, this.0, |m| side(&mut m.hex_sprites)[edge as usize] = string_arg(args.get(1)))
        });
    }
}

/// A native's result: the table, or nothing at all.
fn maybe(t: Option<mlua::Table>) -> MultiValue {
    t.map(Value::Table).into_iter().collect()
}

/// Changes a zone map's data; nothing for another window.
fn set(lua: &Lua, id: WindowId, f: impl FnOnce(&mut openstar_ui::zone_map::ZoneMapData)) -> mlua::Result<()> {
    if let Some(m) = ui(lua)?.tree.borrow_mut().get_mut(id).and_then(|w| w.zone_map.as_mut()) {
        f(m);
    }
    Ok(())
}
