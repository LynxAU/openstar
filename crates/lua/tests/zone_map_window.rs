//! The `ZoneMapWindow` class: `CreateOverlayType` (`FUN_140531cb0`), the display mode (`FUN_140531000`,
//! `FUN_140530dd0`, `FUN_140530ec0`, `FUN_140530f60`), `SetZone` (`FUN_14052ea60`), `GetWorldLocAtPoint`
//! (`FUN_140531360`), `GetHexAtPoint` (`FUN_140531050`), `CenterOnPlayer` (`FUN_14052ed40`),
//! `GetContinentZoneInfo` (`FUN_14052feb0`), what it draws, and the hex groups, nemesis regions and level bands.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::openstar_ui::{MouseButton, UiFiles, UiResources, WindowTree};
use openstar_lua::map_zone::{hex_corner, hexes_within, MapContinentRow, MapZonePoi, MapZoneRow, MapZones};
use openstar_lua::challenge::{ChallengeDef, ChallengeTables, LuaChallenge};
use openstar_lua::path_episode::{PathData, WorldLocation};
use openstar_lua::public_event::{LuaPublicEvent, PublicEventTables};
use openstar_lua::map_overlay::{HexGroupRow, LevelBandRow, MapOverlayTables, NemesisRegionRow};
use openstar_lua::openstar_rules::{Factions, Formulas};
use openstar_lua::zone::ZoneRow;
use openstar_lua::quest_log::{QuestData, RewardFaction};
use openstar_lua::openstar_ui::zone_map::{MapPicture, ZoneMapData};
use openstar_lua::openstar_wire::{AnyMessage, MapZoneExploreBitmap, ZoneMapUpdateHexGroup};
use openstar_lua::{GameInfo, GameLib, LuaRuntime, UnitState, Units};

struct Files(HashMap<String, String>);

impl UiFiles for Files {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.iter().find(|(k, _)| k.eq_ignore_ascii_case(path)).map(|(_, v)| v.as_bytes().to_vec())
    }
    fn list(&self, _dir: &str) -> Vec<String> {
        Vec::new()
    }
}

const FORMS: &str = r#"<Forms>
  <Form Class="Window" Name="Main" RAnchorOffset="300" BAnchorOffset="300">
    <Control Class="ZoneMapWindow" Name="Map" RAnchorOffset="200" BAnchorOffset="200"/>
    <Control Class="ZoneMapWindow" Name="Other" RAnchorOffset="200" BAnchorOffset="200"/>
  </Form>
</Forms>"#;

fn runtime() -> LuaRuntime {
    runtime_at([0.0; 3])
}

/// A runtime whose player stands at `pos`.
fn runtime_at(pos: [f32; 3]) -> LuaRuntime {
    let mut rt = LuaRuntime::new().unwrap();
    let zone = |id: u32, continent: u32, parent: u32, name: &str| MapZoneRow {
        id,
        continent,
        parent,
        name: name.to_owned(),
        hex_min: (0, 0),
        hex_lim: (9, 9),
        ..Default::default()
    };
    let zones = MapZones::new(
        vec![
            MapZoneRow { id: 12, hex_min: (0, 0), hex_lim: (9, 9), ..Default::default() },
            zone(21, 1, 20, "Child"),
            zone(20, 1, 0, "Top"),
            zone(30, 2, 0, "Hidden"),
            zone(40, 3, 0, "Unlisted"),
        ],
        HashMap::from([(1, 4), (2, 5), (3, 0)]),
        HashMap::new(),
    );
    let units = Units::new(Formulas::from_rows([])).with_map_zones(zones);
    units.set_player_position(pos);
    rt.attach_units(Rc::new(units));
    let tree = Rc::new(RefCell::new(WindowTree::new(&["Top", "DefaultStratum"])));
    let res = Rc::new(RefCell::new(UiResources::empty()));
    let files = Files(HashMap::from([("UI/Test/Test.xml".to_owned(), FORMS.to_owned())]));
    rt.attach_ui(tree, res, Rc::new(files));
    rt.exec(
        "Test",
        "t.lua",
        br#"
        local xml = XmlDoc.CreateFromFile("UI/Test/Test.xml")
        W = Apollo.LoadForm(xml, "Main", nil, {})
        "#,
    )
    .unwrap();
    rt
}

fn eval(rt: &LuaRuntime, code: &str) -> String {
    format!("{:?}", rt.eval("t", code).unwrap())
}

#[test]
fn overlay_types_count_up_from_five_per_map() {
    let rt = runtime();
    let r = rt
        .eval(
            "t",
            "local m, o = W:FindChild('Map'), W:FindChild('Other') \
             return m:CreateOverlayType(), m:CreateOverlayType(), o:CreateOverlayType(), W:CreateOverlayType()",
        )
        .unwrap();
    assert_eq!(format!("{r:?}"), "MultiValue([Integer(6), Integer(7), Integer(6), Integer(5)])");
}

#[test]
fn the_display_mode_starts_scaled_and_stays_within_its_limits() {
    let rt = runtime();
    assert_eq!(eval(&rt, "return W:FindChild('Map'):GetDisplayMode(), W:GetDisplayMode()"),
        "MultiValue([Integer(3), Integer(3)])");
    assert_eq!(
        eval(&rt, "local m = W:FindChild('Map') local r = {} \
            m:SetDisplayMode(9) r[1] = m:GetDisplayMode() \
            m:SetDisplayMode(0) r[2] = m:GetDisplayMode() \
            m:SetMinDisplayMode(2) m:SetMaxDisplayMode(4) r[3] = m:GetDisplayMode() \
            m:SetDisplayMode('1') r[4] = m:GetDisplayMode() \
            m:SetDisplayMode(5) r[5] = m:GetDisplayMode() \
            return table.concat(r, ' ')"),
        r#"MultiValue([String("5 1 1 2 4")])"#
    );
}

#[test]
fn world_loc_is_the_world_corner_until_a_zone_loads() {
    let rt = runtime();
    assert_eq!(
        eval(&rt, "local p = W:FindChild('Map'):GetWorldLocAtPoint(10, 20) return p.x, p.y, p.z, W:GetWorldLocAtPoint(1, 1)"),
        "MultiValue([Integer(-32768), Integer(0), Integer(-32768), Nil])"
    );
    // An unknown zone loads nothing.
    assert_eq!(eval(&rt, "local m = W:FindChild('Map') m:SetZone(99) return m:GetWorldLocAtPoint(0, 0).x"),
        "MultiValue([Integer(-32768)])");
}

#[test]
fn world_loc_projects_through_a_loaded_zone_in_the_scaled_mode() {
    let rt = runtime();
    // Zone 12 covers hexes (0, 0) - (9, 9): 496 x 581.97 world units from (-32800, -32795.71), so the map is
    // 1745 x 2048 pixels, letterboxed in the 200 x 200 window from 14 on, at 581.97 / 2048 * 10.24 = 2.9098 world
    // units per pixel: (100, 100) is 86 and 100 pixels in.
    assert_eq!(
        eval(&rt, "local m = W:FindChild('Map') m:SetZone(12) local p = m:GetWorldLocAtPoint(100, 100) \
            return string.format('%.2f %d %.2f', p.x, p.y, p.z)"),
        r#"MultiValue([String("-32549.75 0 -32504.73")])"#
    );

    // (60, 60) is at (-32666.15, -32621.12): in hex (2, 3), whose corner is (-32704, -32629.43).
    assert_eq!(
        eval(&rt, "local m = W:FindChild('Map') local h = m:GetHexAtPoint(60, 60) return h.x, h.y, W:GetHexAtPoint(1, 1)"),
        "MultiValue([Integer(2), Integer(3), Nil])"
    );

    // The Continent and World modes have no projection yet, and answer the world's corner.
    assert_eq!(
        eval(&rt, "local m = W:FindChild('Map') m:SetDisplayMode(4) local x = m:GetWorldLocAtPoint(9, 9).x \
            m:SetDisplayMode(5) return x, m:GetWorldLocAtPoint(9, 9).z"),
        "MultiValue([Integer(-32768), Integer(-32768)])"
    );
}

#[test]
fn the_panning_modes_project_from_the_pan() {
    // The 1745 x 2048 map does not fit the 200 x 200 client, so the drawn rect is the client; a pixel is
    // 581.97 / 2048 = 0.2842 world units in Panning and half that in SuperPanning. The pan starts at 0.
    let rt = runtime();
    assert_eq!(
        eval(&rt, "local m = W:FindChild('Map') m:SetZone(12) m:SetDisplayMode(2) local p = m:GetWorldLocAtPoint(100, 100) \
            m:SetDisplayMode(1) local q = m:GetWorldLocAtPoint(100, 100) \
            return string.format('%.2f %.2f %.2f %.2f', p.x, p.z, q.x, q.z)"),
        r#"MultiValue([String("-32771.58 -32767.29 -32785.79 -32781.50")])"#
    );
}

#[test]
fn center_on_player_pans_the_player_to_the_middle() {
    // The zone's minimum hex corner is (-32800, -32795.71); the player stands 300 and 400 units in, and lands
    // within the pixel the client rounds to.
    let rt = runtime_at([-32500.0, 0.0, -32395.71]);
    assert_eq!(
        eval(&rt, "local m = W:FindChild('Map') m:SetZone(12) m:SetDisplayMode(2) m:CenterOnPlayer() \
            local p = m:GetWorldLocAtPoint(100, 100) \
            m:SetDisplayMode(3) m:CenterOnPlayer() local s = m:GetWorldLocAtPoint(100, 100) \
            return string.format('%.1f %.1f %.2f', p.x, p.z, s.x)"),
        r#"MultiValue([String("-32499.9 -32395.6 -32549.75")])"#
    );
    // At the zone's corner the pan would be negative, and is held at 0.
    let rt = runtime_at([-32800.0, 0.0, -32795.71]);
    assert_eq!(
        eval(&rt, "local m = W:FindChild('Map') m:SetZone(12) m:SetDisplayMode(2) m:CenterOnPlayer() \
            local p = m:GetWorldLocAtPoint(100, 100) return string.format('%.2f %.2f', p.x, p.z)"),
        r#"MultiValue([String("-32771.58 -32767.29")])"#
    );
}

#[test]
fn continent_zone_info_lists_a_listed_continents_zones() {
    let rt = runtime();
    let r = eval(
        &rt,
        "local m = W:FindChild('Map') \
         local t = m:GetContinentZoneInfo(1) \
         local s = #t \
         for _, z in ipairs(t) do s = s .. ' ' .. z.id .. ':' .. z.strName .. ':' .. z.parentZoneId .. ':' .. z.continentId end \
         return s, #m:GetContinentZoneInfo(2), #m:GetContinentZoneInfo(3), #m:GetContinentZoneInfo(9), \
           #m:GetContinentZoneInfo(), select('#', W:GetContinentZoneInfo(1))",
    );
    assert_eq!(
        r,
        "MultiValue([String(\"2 20:Top:0:1 21:Child:20:1\"), Integer(0), Integer(0), Integer(0), Integer(0), Integer(0)])"
    );
}

/// A runtime over one 4 x 4 hex zone of a continent with a map, whose hex (0, 0) lies outside it, with a point of
/// interest in the middle of each of its hexes (1, 1) and (3, 3). The player stands on hex (1, 1) of its world.
struct Drawn {
    rt: LuaRuntime,
    units: Rc<Units>,
    tree: Rc<RefCell<WindowTree>>,
}

fn middle((x, y): (i32, i32)) -> (f32, f32) {
    let (west, north) = hex_corner(x, y);
    (west + 32.0, north + 27.712_812)
}

impl Drawn {
    fn new() -> Self {
        let point = |hex, name: &str| MapZonePoi { position: middle(hex), name: name.into(), sprite: "Icon".into() };
        let row = MapZoneRow {
            id: 7,
            continent: 6,
            name: "Wilds".into(),
            folder: "Wilds".into(),
            hex_min: (0, 0),
            hex_lim: (3, 3),
            worlds: [426].into_iter().collect(),
            hexes: HashMap::from([((0, 0), 1)]),
            points: vec![point((1, 1), "Near"), point((3, 3), "Far")],
            ..Default::default()
        };
        // The continent's other end.
        let east = MapZoneRow { id: 10, continent: 6, name: "East".into(), hex_min: (8, 0), hex_lim: (15, 7), worlds: vec![426], ..Default::default() };
        let child = |id, flags| MapZoneRow { id, continent: 6, parent: 7, flags, ..Default::default() };
        let mut zones = MapZones::new(vec![row, child(8, 2), child(9, 0), east], HashMap::from([(6, 4)]), HashMap::new());
        zones.continent_rows = vec![MapContinentRow {
            id: 6,
            name: "Alizar".into(),
            image: "East".into(),
            image_size: (1000, 500),
            image_offset: (100, 0),
            hex_lim: (15, 7),
            flags: 4,
            ..Default::default()
        }];
        let region = |id, hex_group, faction| NemesisRegionRow { id, hex_group, description: format!("Kill {id}"), faction };
        let group = |map_zone, hexes: &[(i32, i32)]| HexGroupRow { map_zone, hexes: hexes.to_vec() };
        let overlays = MapOverlayTables {
            hex_groups: HashMap::from([(1, group(7, &[(2, 1), (1, 1), (0, 0), (1, 1)])), (2, group(10, &[(9, 1)]))]),
            nemesis_regions: vec![region(5, 1, 30), region(4, 1, 20), region(3, 2, 30), region(2, 1, 99)],
            level_bands: vec![LevelBandRow { id: 8, hex_group: 1 }],
            ..Default::default()
        };
        // The player's faction, 10, is at war with 20 and knows nothing of 30.
        let factions = Factions::from_rows([(10, 0), (20, 0), (30, 0)], [(10, 20, 0)]);
        let named = RewardFaction { name: "Marauders".into(), ..Default::default() };
        let quests = QuestData { factions: HashMap::from([(30, named)]), ..Default::default() };
        let units = Units::new(Formulas::from_rows([])).with_map_zones(zones).with_map_overlays(overlays);
        // An event and a challenge in the east, an event of the type without a zone and a challenge without a place.
        let (x, z) = middle((9, 1));
        let mut paths = PathData::default();
        paths.world_locations.insert(70, WorldLocation { position: [x, 0.0, z], world: 426, ..Default::default() });
        // The same place in this world and in another.
        let (px, pz) = middle((1, 1));
        for (id, world) in [(60, 426), (61, 51)] {
            paths.world_locations.insert(id, WorldLocation { position: [px, 0.0, pz], world, ..Default::default() });
        }
        let events = PublicEventTables {
            places: [(50, (426, 0)), (51, (426, 0))].into(),
            locations: [(50, 70), (51, 70)].into(),
            types: [(50, 1), (51, 0x10)].into(),
            ..Default::default()
        };
        let challenge = |indicator| ChallengeDef { indicator, ..Default::default() };
        let challenges = ChallengeTables { defs: [(60, challenge(70)), (61, challenge(0))].into() };
        let units = units.with_factions(factions).with_quest_data(quests).with_path_data(paths);
        let units = Rc::new(units.with_public_event_tables(events).with_challenge_tables(challenges));
        let (x, z) = middle((1, 1));
        units.set_player_position([x, 0.0, z]);
        units.set_player_yaw(0.5);
        units.set_player(Some(1));
        Self::over(units, 426, 7)
    }

    /// A map of `zone` in the world `world`.
    fn over(units: Rc<Units>, world: u32, zone: u32) -> Self {
        let mut rt = LuaRuntime::new().unwrap();
        rt.attach_units(Rc::clone(&units));
        let info = Rc::new(GameInfo::default());
        info.world_id.set(world);
        rt.register(GameLib::new(info)).unwrap();
        let tree = Rc::new(RefCell::new(WindowTree::new(&["Top", "DefaultStratum"])));
        let files = Files(HashMap::from([("UI/Test/Test.xml".to_owned(), FORMS.to_owned())]));
        rt.attach_ui(Rc::clone(&tree), Rc::new(RefCell::new(UiResources::empty())), Rc::new(files));
        rt.exec("Test", "t.lua", br#"
            W = Apollo.LoadForm(XmlDoc.CreateFromFile("UI/Test/Test.xml"), "Main", nil, {})
            M = W:FindChild("Map")
        "#).unwrap();
        rt.eval("t", &format!("M:SetZone({zone})")).unwrap();
        Self { rt, units, tree }
    }

    /// What the map draws after a frame.
    fn frame(&self) -> ZoneMapData {
        self.rt.update(0.01);
        let t = self.tree.borrow();
        let id = t.shown_zone_maps().into_iter().find(|&id| t.get(id).is_some_and(|w| w.name == "Map")).unwrap();
        t.get(id).unwrap().zone_map.clone().unwrap()
    }

    /// Explores the zone's hexes with these numbers, counted along the rows.
    fn explore(&self, hexes: &[usize]) {
        let mut bits = vec![0; 2];
        for h in hexes {
            bits[h / 8] |= 1 << (h % 8);
        }
        let m = MapZoneExploreBitmap { map_zone_id: 7, explored_hex_bitmap: bits };
        self.units.apply(&AnyMessage::MapZoneExploreBitmap(m));
    }
}

#[test]
fn the_picture_holds_the_art_and_each_hexs_state() {
    let d = Drawn::new();
    let states = |p: &MapPicture| p.cells.iter().map(|c| c[0]).collect::<Vec<_>>();
    let (first, dst, src) = d.frame().picture.unwrap();
    assert_eq!(&*first.art, "UI/Maps/Wilds/UI_CRB_Revealed.tex");
    assert_eq!(first.bounds, [0, 0, 4, 4]);
    assert_eq!(states(&first), [0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]);
    // 208 x 249.42 world units: 1708 x 2048 map pixels, the width's margin split evenly.
    assert_eq!([src.left, src.top, src.right, src.bottom], [170.0, 0.0, 1878.0, 2048.0]);
    assert_eq!((dst.top, dst.bottom), (0.0, 200.0));
    // The art's corner lies the margin west of the zone's.
    let (west, north) = hex_corner(0, 0);
    assert!((first.origin[0] - (west - 170.0 * first.scale)).abs() < 0.01 && first.origin[1] == north);
    // The same picture stays until the server sends the explored hexes.
    assert!(std::sync::Arc::ptr_eq(&first, &d.frame().picture.unwrap().0));
    d.explore(&[5]);
    assert_eq!(states(&d.frame().picture.unwrap().0), [0, 1, 1, 1, 1, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]);
}

#[test]
fn the_panning_modes_draw_the_part_from_the_pan_on() {
    let d = Drawn::new();
    // The first frame follows the player, which only the panning modes would show.
    d.frame();
    let mut src = Vec::new();
    for mode in [2, 1] {
        d.rt.eval("t", &format!("M:SetDisplayMode({mode})")).unwrap();
        let (_, _, s) = d.frame().picture.unwrap();
        src.push([s.left, s.top, s.right, s.bottom]);
    }
    assert_eq!(src, [[170.0, 0.0, 370.0, 200.0], [170.0, 0.0, 270.0, 100.0]]);
}

#[test]
fn a_press_or_the_wheel_over_the_continent_enters_the_zone_under_the_mouse() {
    let d = Drawn::new();
    let code = "W:FindChild('Other'):Show(false) Log = {} local o = {} \
        function o:Zone(strContinent, id) Log[#Log + 1] = strContinent .. ' ' .. id end \
        function o:Mode(eMode) Log[#Log + 1] = 'mode ' .. eMode end \
        Apollo.RegisterEventHandler('ZoneMapWindowChange', 'Zone', o) \
        Apollo.RegisterEventHandler('ZoneMapWindowModeChange', 'Mode', o) M:SetDisplayMode(4)";
    d.rt.eval("t", code).unwrap();
    d.frame();
    let at = |x: f32, act: &dyn Fn(&mut WindowTree)| -> String {
        d.tree.borrow_mut().mouse_move(x, 70.0);
        act(&mut d.tree.borrow_mut());
        d.rt.dispatch_ui_events();
        d.frame();
        let code = "local s = table.concat(Log, ', ') .. ' in ' .. M:GetZoneInfo().id Log = {} return s";
        d.rt.lua().load(code).eval().unwrap()
    };
    let press = |t: &mut WindowTree| {
        t.mouse_button(MouseButton::Left, true);
        t.mouse_button(MouseButton::Left, false);
    };
    let turn = |notches: f32| move |t: &mut WindowTree| _ = t.mouse_wheel(notches, 0);
    // The continent's 16 hex columns lie on the pixels 20 to 180 and its 8 rows on 50 to 146; the first zone has
    // the first four of both.
    assert_eq!(at(137.0, &press), "Alizar 10, mode 3 in 10");
    // The wheel does not tell of the zone.
    assert_eq!(at(30.0, &turn(-1.0)), "mode 4 in 10");
    assert_eq!(at(30.0, &turn(1.0)), "mode 3 in 7");
    // A press on the loaded zone only changes the mode; one between the zones does nothing.
    assert_eq!(at(30.0, &turn(-1.0)), "mode 4 in 7");
    assert_eq!(at(80.0, &press), " in 7");
    assert_eq!(at(30.0, &press), "mode 3 in 7");
}

#[test]
fn the_hex_under_a_point_names_the_continents_zone_there() {
    let d = Drawn::new();
    let hex = |x: i32| {
        eval(&d.rt, &format!("local h = M:GetHexAtPoint({x}, 70) return h.x, h.strZone, h.idZone, h.nLabelX, h.nLabelY"))
    };
    assert_eq!(hex(100), "MultiValue([Integer(2), Nil, Nil, Nil, Nil])");
    d.rt.eval("t", "M:SetDisplayMode(4)").unwrap();
    // The label stands in the middle of hex (12, 4): 608 and 249.4 world units in, at 4.9 to the pixel from (20, 50).
    assert_eq!(hex(137), r#"MultiValue([Integer(11), String("East"), Integer(10), Integer(144), Integer(101)])"#);
    // Between the zones only the hex.
    assert_eq!(hex(80), "MultiValue([Integer(5), Nil, Nil, Nil, Nil])");
}

#[test]
fn hex_groups_list_the_hexes_of_their_zone() {
    let d = Drawn::new();
    d.rt.eval("t", "function Hexes(...) local s = '' for _, h in ipairs(M:GetHexGroupHexes(...)) do \
        s = s .. h.x .. ',' .. h.y .. ' ' end return s end").unwrap();
    // By row, then column, each once; zone 0 is the loaded one.
    assert_eq!(
        eval(&d.rt, "return Hexes(7, 1), Hexes(0, 1), Hexes(10, 1), Hexes(10, 2), Hexes(7, 9), select('#', W:GetHexGroupHexes(7, 1))"),
        r#"MultiValue([String("0,0 1,1 2,1 "), String("0,0 1,1 2,1 "), String(""), String("9,1 "), String(""), Integer(0)])"#
    );
}

#[test]
fn nemesis_regions_are_those_the_players_faction_is_not_hostile_to() {
    let d = Drawn::new();
    let all = "local t = M:GetAllNemesisRegionInfo() if not t then return nil end return #t, t[1].id, t[1].hexGroupId, \
        t[1].strDescription, t[1].strFactionName, t[2].id, t[2].strFactionName";
    // Nothing before the player has a faction.
    assert_eq!(eval(&d.rt, &format!("{all}, M:GetNemesisRegionInfo(5)")), "MultiValue([Nil])");
    d.units.insert(1, UnitState { faction: 10, initial_faction: 10, ..Default::default() });
    // 4 is at war with the player, 3 in another zone, and 2's faction has no row.
    assert_eq!(
        eval(&d.rt, all),
        r#"MultiValue([Integer(2), Integer(5), Integer(1), String("Kill 5"), String("Marauders"), Integer(2), Nil])"#
    );
    assert_eq!(
        eval(&d.rt, "return M:GetNemesisRegionInfo(3).strDescription, M:GetNemesisRegionInfo(4), M:GetNemesisRegionInfo(77), \
            M:GetNemesisRegionInfo(), pcall(M.GetNemesisRegionInfo, M, {}), W:FindChild('Other'):GetNemesisRegionInfo(5)"),
        r#"MultiValue([String("Kill 3"), Nil, Nil, Nil, Boolean(false)])"#
    );
}

#[test]
fn a_nemesis_region_lights_its_hexes_as_the_stock_map_puts_it_there() {
    let d = Drawn::new();
    d.units.insert(1, UnitState { faction: 10, initial_faction: 10, ..Default::default() });
    d.rt.eval("t", "T = M:CreateOverlayType({r = 1, g = 1, b = 1, a = 1}, {r = 1, g = 1, b = 1, a = 0.4}, '', '') \
        for _, r in pairs(M:GetAllNemesisRegionInfo()) do M:AddRegion(T, 0, M:GetHexGroupHexes(7, r.hexGroupId), r.id) end \
        M:HighlightRegionsByType(T)").unwrap();
    let picture = d.frame().picture.unwrap().0;
    let lit: Vec<_> = (0..16).filter(|&i| picture.cells[i][1] == 6).collect();
    // Hex (0, 0) lies outside the zone.
    assert_eq!((lit, picture.overlay[6].fill.a), (vec![5, 6], 0.4));
    let (x, y) = d.frame().arrow.unwrap().0;
    assert_eq!(
        eval(&d.rt, &format!("local t = M:GetRegionsAt({x}, {y}) return #t, M:GetNemesisRegionInfo(t[1].userData).strDescription")),
        r#"MultiValue([Integer(2), String("Kill 5")])"#
    );
}

#[test]
fn level_bands_and_the_hexes_looks_and_counts_answer_the_scripts() {
    let d = Drawn::new();
    assert_eq!(
        eval(&d.rt, "local t = M:GetLevelBandRegionInfo(7) return #t, t[1].id, t[1].hexGroupId, #M:GetLevelBandRegionInfo(10), \
            #M:GetLevelBandRegionInfo(), select('#', W:GetLevelBandRegionInfo(7))"),
        "MultiValue([Integer(1), Integer(8), Integer(1), Integer(0), Integer(0), Integer(0)])"
    );
    let counts = "return M:GetRevealedHexCount(), M:GetNecessaryHexCount(), W:FindChild('Other'):GetNecessaryHexCount(), \
        select('#', W:GetRevealedHexCount())";
    assert_eq!(eval(&d.rt, counts), "MultiValue([Integer(0), Integer(0), Integer(0), Integer(0)])");
    d.explore(&[5, 6]);
    assert_eq!(eval(&d.rt, counts), "MultiValue([Integer(2), Integer(15), Integer(0), Integer(0)])");
    d.rt.eval("t", "M:ShowLevelBandLabels(true) M:SetActiveHexSprite('Fill') M:SetInactiveHexSprite('') \
        for i = 0, 7 do M:SetActiveHexEdgeSprite(i, 'Edge' .. i) M:SetInactiveHexEdgeSprite(i, 'Lit' .. i) end").unwrap();
    let m = d.frame();
    assert!(m.show_level_bands);
    assert_eq!(m.hex_sprites.active, ["Fill", "Edge1", "Edge2", "Edge3", "Edge4", "Edge5", "Edge6"]);
    assert_eq!(m.hex_sprites.inactive, ["", "Lit1", "Lit2", "Lit3", "Lit4", "Lit5", "Lit6"]);
}

#[test]
fn lines_join_their_places_until_they_are_removed() {
    let d = Drawn::new();
    let (from, to) = (middle((1, 1)), middle((2, 2)));
    // The second end stands 100 units higher, which the length counts.
    d.rt.eval("t", &format!(
        "A = M:AddLine({{x = {}, y = 0, z = {}}}, {{x = {}, y = 100, z = {}}}, 3, {{r = 1, g = 0, b = 0, a = 1}}, 'From', 'To') \
         B = M:AddLine({{x = 0, y = 0, z = 0}}, {{x = 1, y = 0, z = 0}})",
        from.0, from.1, to.0, to.1
    )).unwrap();
    assert_eq!(
        eval(&d.rt, "local i = M:GetLineInfo(A.id) return B.id > A.id, i.id == A.id, i.fWidth, i.crLine.r, i.crLine.g, i.locTo.y, \
            Vector3.Is(i.locFrom), select('#', M:AddLine('no', {})), select('#', M:GetLineInfo(0)), select('#', W:AddLine({}, {}))"),
        "MultiValue([Boolean(true), Boolean(true), Integer(3), Integer(1), Integer(0), Integer(100), Boolean(true), \
         Integer(0), Integer(0), Integer(0)])"
    );
    let lines = d.frame().lines;
    let (l, arrow) = (&lines[0], d.frame().arrow.unwrap().0);
    assert_eq!((lines.len(), l.width, l.ends.clone(), lines[1].width), (2, 3.0, ["From".into(), "To".into()], 0.0));
    // The player stands at its first end; a pixel is 249.4 / 200 world units.
    assert!((l.from.0 - arrow.0 as f32).abs() <= 1.0 && (l.from.1 - arrow.1 as f32).abs() <= 1.0, "{l:?} {arrow:?}");
    let way = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2) + 100.0f32.powi(2)).sqrt();
    assert!((l.length - way * 200.0 / 249.4153).abs() < 0.01, "{l:?}");
    // Under a point: by the sprite at either end, of which none is loaded here, or by the way between them.
    let mid = (((l.from.0 + l.to.0) * 0.5) as i32, ((l.from.1 + l.to.1) * 0.5) as i32);
    let at = |x: i32, y: i32, what: &str| eval(&d.rt, &format!("local t = M:GetLinesAt({{x = {x}, y = {y}}}, {what}) return #t, t[1] and t[1].id == A.id"));
    assert_eq!(at(mid.0, mid.1, "false, false, true"), "MultiValue([Integer(1), Boolean(true)])");
    assert_eq!(at(mid.0, mid.1, "true, true"), "MultiValue([Integer(0), Nil])");
    assert_eq!(at(mid.0 + 12, mid.1, "true, true, true"), "MultiValue([Integer(0), Nil])");
    assert_eq!(
        eval(&d.rt, "local t = M:GetAllLines() return #t, t[1].id == A.id, t[2].id == B.id, (pcall(M.GetLinesAt, M, 1))"),
        "MultiValue([Integer(2), Boolean(true), Boolean(true), Boolean(false)])"
    );
    // They belong to the zone they were put on.
    d.rt.eval("t", "M:SetLineColor(A.id, {r = 0, g = 1, b = 0, a = 1}) M:SetLineColor(B.id, nil) M:RemoveLine(B.id) M:SetZone(10)").unwrap();
    assert!(d.frame().lines.is_empty());
    d.rt.eval("t", "M:SetZone(7)").unwrap();
    let lines = d.frame().lines;
    assert_eq!((lines.len(), lines[0].color.g), (1, 1.0));
    d.rt.eval("t", "M:RemoveAllLines()").unwrap();
    assert!(d.frame().lines.is_empty());
}

#[test]
fn the_map_tells_its_zones_continents_and_what_it_shows() {
    let d = Drawn::new();
    assert_eq!(
        eval(&d.rt, "local z, c = M:GetAllZoneInfo(), M:GetContinents() return #z, z[1].id, z[2].id, #c, c[1], \
            M:GetCurrentContinentIndex(), W:FindChild('Other'):GetCurrentContinentIndex(), select('#', W:GetAllZoneInfo())"),
        "MultiValue([Integer(2), Integer(7), Integer(10), Integer(1), Integer(6), Integer(6), Integer(0), Integer(0)])"
    );
    // The art is there once the renderer has drawn it, and a change of the hexes keeps it.
    let ready = || eval(&d.rt, "return M:IsZoneReady(), W:IsZoneReady()");
    let no = "MultiValue([Boolean(false), Boolean(false)])";
    assert_eq!(ready(), no);
    d.frame().picture.unwrap().0.ready.set();
    d.explore(&[5]);
    d.frame();
    assert_eq!(ready(), "MultiValue([Boolean(true), Boolean(false)])");
    d.rt.eval("t", "M:SetZone(10)").unwrap();
    assert_eq!(ready(), no);
    d.rt.eval("t", "M:SetZone(7) A = M:IsShowLabelsOn() M:ShowLabels(true) M:SetLabelBackerSprite('Box') M:ShowPlayer(false)").unwrap();
    assert_eq!(eval(&d.rt, "return A, M:IsShowLabelsOn(), M:IsShowPlayerOn(), W:IsShowLabelsOn()"),
        "MultiValue([Boolean(false), Boolean(true), Boolean(false)])");
    let m = d.frame();
    assert_eq!((m.label_backer.as_str(), m.arrow), ("Box", None));
    d.rt.eval("t", "M:ShowPlayer(true)").unwrap();
    assert!(d.frame().arrow.is_some());
}

#[test]
fn a_hex_groups_region_goes_on_its_own_zone() {
    let d = Drawn::new();
    d.rt.exec("Test", "g.lua", b"Apollo.RegisterEventHandler('ZoneMapUpdateHexGroup', 'On', {On = function(_, g) G = g end})").unwrap();
    let m = ZoneMapUpdateHexGroup { hex_group_id: 2, visible: true, ..Default::default() };
    d.units.apply(&AnyMessage::ZoneMapUpdateHexGroup(m));
    d.rt.fire_unit_events();
    // The group is zone 10's, the map shows 7. Entries that name no hex are left out.
    let at = place((9, 1));
    d.rt.eval("t", &format!("T = M:CreateOverlayType() M:AddRegion(T, 0, {{{{x = 9, y = 1}}, 'no', {{x = '1', y = 1}}}}, G, {at}) \
        M:HighlightRegionsByType(T)")).unwrap();
    let lit = |d: &Drawn| d.frame().picture.unwrap().0.cells.iter().filter(|c| c[1] == 6).count();
    assert_eq!((lit(&d), d.frame().marks.len()), (0, 0));
    d.rt.eval("t", "M:SetZone(10)").unwrap();
    assert_eq!((lit(&d), d.frame().marks.len()), (1, 1));
}

#[test]
fn neighbouring_regions_of_one_thing_grow_together() {
    let d = Drawn::new();
    d.rt.eval("t", "T = M:CreateOverlayType(nil, nil, 'Pin', 'Pin') U = M:CreateOverlayType()").unwrap();
    // Puts a region on a hex, its marker in the middle of it, and tells whether that gave `same`.
    let add = |kind: &str, (x, y): (i32, i32), data: &str| {
        let at = place((x, y));
        d.rt.lua().load(format!("return M:AddRegion({kind}, 0, {{{{x = {x}, y = {y}}}}}, {data}, {at})")).eval::<i32>().unwrap()
    };
    let count = || d.frame().marks.len();
    let first = add("T", (1, 1), "'q'");
    // Beside it: down the column, and in an even column the two hexes at an odd one's height and below.
    for hex in [(1, 2), (2, 1), (2, 3)] {
        assert_eq!(add("T", hex, "'q'"), first, "{hex:?}");
    }
    assert_eq!(count(), 1);
    // Another type, another thing, and one with a hex between.
    assert_ne!(add("U", (1, 1), "'q'"), first);
    assert_ne!(add("T", (1, 1), "'p'"), first);
    d.rt.eval("t", "M:RemoveAllRegions()").unwrap();
    let (a, b) = (add("T", (1, 0), "'q'"), add("T", (3, 0), "'q'"));
    assert_ne!(a, b);
    // (2, 0) touches both; (0, 2) none of them.
    assert_eq!(add("T", (2, 0), "'q'"), a);
    assert_eq!(count(), 1);
    assert_ne!(add("T", (0, 2), "'q'"), a);
    assert_eq!(count(), 2);
    // The marker stands at the indicator nearest to the hex half way between the bounds, (1, 0) to (4, 1): (2, 0).
    let at = d.frame().marks[0].at;
    d.rt.eval("t", &format!("M:RemoveAllRegions() M:AddRegion(T, 0, {{{{x = 2, y = 0}}}}, 'q', {})", place((2, 0)))).unwrap();
    assert_eq!(d.frame().marks[0].at, at);
}

/// Where the real client has the numbers of three quests on Deradune's map, of the places `GetMapRegions` gives for them:
/// `(quest, WorldZone, places with their radius, the shown ones)`, checked against it on 2026-12-29.
#[test]
fn a_quests_places_have_the_markers_the_real_client_shows() {
    let quests: [(u32, u32, &[(f32, f32, f32)], &[usize]); 3] = [
        (
            3160,
            490,
            &[
                (-5721.893, -97.17149, 10.0),
                (-5679.859, 60.0153, 10.0),
                (-5706.5366, 58.62815, 1.0),
                (-5795.8994, 15.723755, 10.0),
                (-5735.2744, 11.073806, 1.0),
                (-5716.656, 109.14212, 1.0),
            ],
            &[0, 2],
        ),
        (5606, 490, &[(-5737.2295, 118.75937, 90.0), (-5734.4756, -36.39383, 75.0)], &[0]),
        // In the catacombs, a map zone of their own.
        (5501, 1286, &[(-5515.403, -1700.5034, 1.0)], &[]),
    ];
    let zone = |id, parent, world_zone, hex_min, hex_lim| MapZoneRow {
        id,
        continent: 8,
        parent,
        world_zone,
        hex_min,
        hex_lim,
        worlds: vec![22],
        ..Default::default()
    };
    let rows = vec![zone(15, 0, 483, (548, 553), (605, 603)), zone(374, 15, 1286, (566, 559), (571, 562))];
    let below = |parent| ZoneRow { parent, ..Default::default() };
    let world_zones = HashMap::from([(483, below(0)), (490, below(483)), (1286, below(483))]);
    let units = Units::new(Formulas::from_rows([])).with_world_zones(world_zones);
    let units = Rc::new(units.with_map_zones(MapZones::new(rows, HashMap::from([(8, 4)]), HashMap::new())));
    let d = Drawn::over(units, 22, 15);
    for (quest, world_zone, places, shown) in quests {
        d.rt.eval("t", "M:RemoveAllRegions()").unwrap();
        for &(x, z, radius) in places {
            let hexes: Vec<String> =
                hexes_within([x, 0.0, z], radius).into_iter().map(|(x, y)| format!("{{x = {x}, y = {y}}}")).collect();
            d.rt.eval("t", &format!("M:AddRegion(6, {world_zone}, {{{}}}, {quest}, {{x = {x}, y = 0, z = {z}}})", hexes.join(", ")))
                .unwrap();
        }
        let got: Vec<_> = d.frame().marks.iter().map(|m| (m.at.0.round(), m.at.1.round())).collect();
        // The pixels of the places themselves, by objects put there.
        let want: Vec<_> = shown
            .iter()
            .map(|&i| {
                let (x, z, _) = places[i];
                d.rt.eval("t", &format!("M:RemoveAllRegions() M:RemoveAllObjects() M:AddObject(6, {{x = {x}, y = 0, z = {z}}}, '', {{}})")).unwrap();
                let at = d.frame().marks[0].at;
                (at.0.round(), at.1.round())
            })
            .collect();
        d.rt.eval("t", "M:RemoveAllObjects()").unwrap();
        assert_eq!(got, want, "{quest}");
    }
}

/// Olyssia in the stock map's window of 1000 by 562 pixels: the real client has (700, 400) at z 1170.77, as measured on
/// 2026-12-29.
#[test]
fn a_continents_places_count_from_its_corner() {
    let row = MapContinentRow {
        id: 8,
        image: "Western".into(),
        image_size: (1000, 1000),
        image_offset: (0, 100),
        hex_min: (500, 460),
        hex_lim: (788, 659),
        flags: 4,
        ..Default::default()
    };
    let zone = MapZoneRow { id: 15, continent: 8, hex_min: (548, 553), hex_lim: (605, 603), worlds: vec![22], ..Default::default() };
    let mut zones = MapZones::new(vec![zone], HashMap::from([(8, 4)]), HashMap::new());
    zones.continent_rows = vec![row];
    let d = Drawn::over(Rc::new(Units::new(Formulas::from_rows([])).with_map_zones(zones)), 22, 15);
    let code = "M:Move(0, 0, 1000, 562) M:SetDisplayMode(4) local p = M:GetWorldLocAtPoint(700, 400) \
        return string.format('%.1f %.1f', p.x, p.z)";
    assert_eq!(eval(&d.rt, code), r#"MultiValue([String("3068.8 1170.8")])"#);
}

#[test]
fn over_a_continent_only_the_loaded_zones_objects_are_found() {
    let d = Drawn::new();
    // An object of the loaded zone 7 and one of zone 10, by its event, at the same place.
    d.rt.lua().globals().set("East", LuaPublicEvent(50)).unwrap();
    let at = place((9, 1));
    d.rt.eval("t", &format!(
        "for _, d in ipairs({{'here', East}}) do M:AddObject(6, {at}, tostring(d), {{}}, {{bFixedSizeLarge = true}}, false, d) end \
         M:SetDisplayMode(4)"
    )).unwrap();
    let marks = d.frame().marks;
    assert_eq!(marks.len(), 2);
    let (x, y) = marks[0].at;
    let found = |zone: u32| {
        eval(&d.rt, &format!("M:SetZone({zone}) local t = M:GetObjectsAt({}, {}) return #t, t[1].strName == 'here'", x as i32, y as i32))
    };
    assert_eq!(found(7), "MultiValue([Integer(1), Boolean(true)])");
    assert_eq!(found(10), "MultiValue([Integer(1), Boolean(false)])");
    // Its regions too, and nothing at all without a zone.
    d.rt.eval("t", "M:SetZone(7) M:AddRegion(6, 0, {{x = 9, y = 1}}, East)").unwrap();
    let region = |zone: &str| {
        eval(&d.rt, &format!("M:SetZone({zone}) local t = M:GetRegionsAt({}, {}) return t and #t, M:GetObjectsAt(0, 0) == nil", x as i32, y as i32))
    };
    assert_eq!(region("7"), "MultiValue([Integer(0), Boolean(false)])");
    assert_eq!(region("10"), "MultiValue([Integer(1), Boolean(false)])");
    assert_eq!(region("99"), "MultiValue([Nil, Boolean(true)])");
}

#[test]
fn a_mode_set_by_a_script_starts_or_keeps_the_pan_on_the_map() {
    // The player stands in the far corner of zone 12, so both panning modes pan as far as they go.
    let rt = runtime_at([-32310.0, 0.0, -32220.0]);
    let z = "string.format('%.0f', m:GetWorldLocAtPoint(0, 0).z)";
    assert_eq!(
        eval(&rt, &format!(
            "local m = W:FindChild('Map') m:SetZone(12) m:SetDisplayMode(2) m:CenterOnPlayer() local panning = {z} \
             m:SetDisplayMode(1) m:CenterOnPlayer() m:SetDisplayMode(2) local held = {z} == panning \
             m:SetDisplayMode(3) m:SetDisplayMode(2) return held, {z}, panning ~= {z}"
        )),
        r#"MultiValue([Boolean(true), String("-32796"), Boolean(true)])"#
    );
}

#[test]
fn an_events_and_a_challenges_region_go_where_those_are() {
    let d = Drawn::new();
    let g = d.rt.lua().globals();
    for (name, event) in [("East", 50), ("Nowhere", 51)] {
        g.set(name, LuaPublicEvent(event)).unwrap();
    }
    for (name, challenge) in [("Race", 60), ("Lost", 61)] {
        g.set(name, LuaChallenge(challenge)).unwrap();
    }
    d.rt.eval("t", "T = M:CreateOverlayType()").unwrap();
    // How many hexes of a region put on while the map shows zone 7 are lit on zone 10, where the hex lies.
    let lit = |data: &str| {
        d.rt.eval("t", &format!(
            "M:RemoveAllRegions() M:SetZone(7) M:AddRegion(T, 0, {{{{x = 9, y = 1}}}}, {data}) M:HighlightRegionsByType(T) M:SetZone(10)"
        )).unwrap();
        d.frame().picture.unwrap().0.cells.iter().filter(|c| c[1] == 6).count()
    };
    assert_eq!(["East", "Race", "Nowhere", "Lost", "'other'"].map(lit), [1, 1, 0, 0, 0]);
    // An object goes by an event, but not by a challenge.
    let marks = |data: &str| {
        let at = place((9, 1));
        d.rt.eval("t", &format!("M:RemoveAllObjects() M:SetZone(7) M:AddObject(T, {at}, '', {{strIcon = 'In'}}, {{}}, false, {data}) M:SetZone(10)")).unwrap();
        d.frame().marks.len()
    };
    assert_eq!(["East", "Race", "Nowhere", "'other'"].map(marks), [1, 0, 0, 0]);
}

#[test]
fn points_of_interest_show_on_explored_hexes() {
    let d = Drawn::new();
    assert!(d.frame().points.is_empty());
    d.explore(&[5]);
    let points = d.frame().points;
    assert_eq!(points.iter().map(|p| (&*p.sprite, &*p.label)).collect::<Vec<_>>(), [("Icon", "Near")]);
    // The player stands on the same place.
    assert_eq!(d.frame().arrow, Some((points[0].at, -0.5)));
}

#[test]
fn the_player_shows_on_zones_without_a_parent_and_on_the_one_they_are_in() {
    let d = Drawn::new();
    d.rt.exec("Test", "e.lua", br#"
        E = {}
        Apollo.RegisterEventHandler("ZoneMapPlayerIndicatorUpdated", "On", {On = function(_, b) E[#E + 1] = tostring(b) end})
    "#).unwrap();
    let on = "return M:IsShowPlayerOn(), table.concat(E, ' ')";
    // Wherever the player stands.
    d.units.set_player_position([0.0; 3]);
    assert!(d.frame().arrow.is_some());
    assert_eq!(eval(&d.rt, on), r#"MultiValue([Boolean(true), String("")])"#);
    d.rt.eval("t", "M:SetZone(9)").unwrap();
    assert_eq!(eval(&d.rt, on), r#"MultiValue([Boolean(false), String("false")])"#);
    assert_eq!(d.frame().arrow, None);
    d.rt.eval("t", "M:SetZone(7) M:SetDisplayMode(2)").unwrap();
    assert_eq!(eval(&d.rt, on), r#"MultiValue([Boolean(true), String("false true")])"#);
    // Not without a player.
    d.units.set_player(None);
    d.rt.eval("t", "M:SetDisplayMode(3)").unwrap();
    assert_eq!(eval(&d.rt, on), r#"MultiValue([Boolean(false), String("false true false")])"#);
}

#[test]
fn the_continent_mode_draws_the_continents_art() {
    let d = Drawn::new();
    d.rt.eval("t", "M:SetDisplayMode(4)").unwrap();
    let m = d.frame();
    assert!(m.picture.is_none());
    let (art, dst, src) = m.continent.unwrap();
    assert_eq!(&*art, "UI/Maps/East/UI_CRB_Revealed_0.tex");
    // Twice as wide as high, letterboxed in the 200 x 200 window.
    assert_eq!([dst.left, dst.top, dst.right, dst.bottom], [0.0, 50.0, 200.0, 150.0]);
    assert_eq!((src.width(), src.height()), (1000.0, 500.0));
    // Its hexes cover the art from 100 to 900, or the window from 20 to 180: 784 world units over 160 pixels. The player
    // is 80 and 110.9 units from their corner.
    assert_eq!(m.arrow, Some(((20 + 16, 50 + 23), -0.5)));
    assert_eq!(
        eval(&d.rt, "local p = M:GetWorldLocAtPoint(20, 100) return string.format('%.1f', p.x)"),
        r#"MultiValue([String("-32800.0")])"#
    );
}

#[test]
fn the_panning_modes_follow_the_player() {
    let d = Drawn::new();
    d.rt.eval("t", "M:SetDisplayMode(1)").unwrap();
    d.frame();
    let at = || eval(&d.rt, "local p = M:GetWorldLocAtPoint(100, 100) return string.format('%.0f %.0f', p.x, p.z)");
    let first = at();
    let (x, z) = middle((2, 2));
    d.units.set_player_position([x, 0.0, z]);
    // Only as the next frame sees it.
    assert_eq!(at(), first);
    d.frame();
    assert_ne!(at(), first);
    let there = at();
    let arrow = d.frame().arrow.unwrap().0;
    assert!((arrow.0 - 100).abs() <= 1 && (arrow.1 - 100).abs() <= 1, "{arrow:?}");
    // A player who stands still leaves the map where a script puts it.
    d.frame();
    assert_eq!(at(), there);
}

#[test]
fn the_points_and_ghost_mode_follow_their_setters() {
    let d = Drawn::new();
    d.explore(&[5]);
    for (code, shown) in [("M:TogglePOIs(false)", 0), ("M:TogglePOIs(true)", 1), ("M:TogglePOIs()", 0)] {
        d.rt.eval("t", code).unwrap();
        assert_eq!(d.frame().points.len(), shown, "{code}");
    }
    assert_eq!(
        eval(&d.rt, "local a = M:IsShowingGhostWindow() M:SetGhostWindow(true) return a, M:IsShowingGhostWindow()"),
        "MultiValue([Boolean(false), Boolean(true)])"
    );
}

/// The marks a frame draws: where, the sprite, half their side and whether they are at the edge.
fn marks(d: &Drawn) -> Vec<((i32, i32), String, Option<f32>, bool)> {
    let m = d.frame().marks;
    m.into_iter().map(|m| ((m.at.0.round() as i32, m.at.1.round() as i32), m.sprite, m.half, m.turn.is_some())).collect()
}

/// A script's place table for the middle of a hex.
fn place(hex: (i32, i32)) -> String {
    let (x, z) = middle(hex);
    format!("{{x = {x}, y = 0, z = {z}}}")
}

#[test]
fn objects_show_by_type_and_user_data() {
    let d = Drawn::new();
    let (near, far) = (place((1, 1)), place((2, 2)));
    d.rt.eval("t", &format!(
        "T = M:CreateOverlayType() U = M:CreateOverlayType() \
         A = M:AddObject(T, {near}, 'Near', {{strIcon = 'Pin'}}, {{bFixedSizeSmall = true}}, false, 'a') \
         B = M:AddObject(U, {far}, 'Far', {{strIcon = 'Dot'}}, {{bFixedSizeLarge = true, bAboveOverlay = true}}, true, 'b')"
    )).unwrap();
    let only = |d: &Drawn| marks(d).into_iter().map(|m| (m.1, m.2)).collect::<Vec<_>>();
    // It lies on the player, and the second is hidden.
    let first = &marks(&d)[0];
    let arrow = d.frame().arrow.unwrap().0;
    assert!((first.0 .0 - arrow.0).abs() <= 1 && (first.0 .1 - arrow.1).abs() <= 1, "{first:?} {arrow:?}");
    assert_eq!(only(&d), [("Pin".to_owned(), Some(8.0))]);
    d.rt.eval("t", "M:ShowObjectsByType(U)").unwrap();
    assert_eq!(only(&d).len(), 2);
    let at = format!("M:GetObjectsAt({}, {})", first.0 .0, first.0 .1);
    assert_eq!(
        eval(&d.rt, &format!("local t = {at} return #t, t[1].eType == T, t[1].strName, t[1].userData, #M:GetObjectsAt(0, 0)")),
        r#"MultiValue([Integer(1), Boolean(true), String("Near"), String("a"), Integer(0)])"#
    );
    assert_eq!(
        eval(&d.rt, &format!("local o = {at}[1] return o.loc.x == o.ptMap.x, o.loc.z == o.ptMap.z, type(o.strIcon)")),
        r#"MultiValue([Boolean(true), Boolean(true), String("string")])"#
    );
    d.rt.eval("t", "M:SetObjectsVisibility({U})").unwrap();
    assert_eq!(only(&d), [("Dot".to_owned(), Some(16.0))]);
    d.rt.eval("t", "M:SetObjectsVisibility({T}, {'b'}, {'a'})").unwrap();
    assert_eq!(only(&d), [("Dot".to_owned(), Some(16.0))]);
    // The same thing under another type stays.
    d.rt.eval("t", "M:RemoveObjectsByUserData(T, 'b') M:RemoveObject(A)").unwrap();
    assert_eq!(only(&d).len(), 1);
    d.rt.eval("t", "M:RemoveObjectsByUserData(U, 'b')").unwrap();
    assert!(only(&d).is_empty());
    // A location of another world is on none of this one's maps.
    for (location, shown) in [(60, 1), (61, 0)] {
        d.rt.eval("t", &format!("L = M:AddObjectByWorldLocId(T, {location}, 'Portal', {{strIcon = 'Pin'}})")).unwrap();
        assert_eq!(only(&d).len(), shown, "{location}");
        d.rt.eval("t", "M:RemoveObject(L)").unwrap();
    }
    // Another zone's objects are not on this map.
    d.rt.eval("t", &format!("M:SetZone(9) M:AddObject(T, {near}, '', {{strIcon = 'Pin'}}) M:SetZone(7)")).unwrap();
    assert!(only(&d).is_empty());
}

#[test]
fn objects_off_the_map_stay_at_its_edge_or_away() {
    let d = Drawn::new();
    let (x, z) = middle((1, 1));
    let add = |options: &str, z: f32| {
        d.rt.eval("t", &format!(
            "M:RemoveAllObjects() M:AddObject(6, {{x = {x}, y = 0, z = {z}}}, '', {{strIcon = 'In', strIconEdge = 'Edge'}}, {options})"
        )).unwrap();
        d.frame().marks
    };
    // The 1708 x 2048 zone is drawn 200 high: 9000 units north is far past its upper edge, almost straight up.
    let m = add("{bFixedSizeLarge = true}", z - 9000.0);
    assert_eq!((m[0].sprite.as_str(), m[0].at.1, m[0].half), ("Edge", 20.0, None));
    assert!(m[0].turn.unwrap().abs() < 0.02, "{m:?}");
    let m = add("{}", z + 9000.0);
    assert_eq!(m[0].at.1, 180.0);
    assert!((m[0].turn.unwrap().abs() - std::f32::consts::PI).abs() < 0.02);
    assert!(add("{bNeverShowOnEdge = true}", z - 9000.0).is_empty());
    assert_eq!(add("{bOnlyShowOnEdge = true}", z - 9000.0).len(), 1);
    assert!(add("{bOnlyShowOnEdge = true}", z).is_empty());
    assert_eq!(add("{}", z)[0].sprite, "In");
}

#[test]
fn units_carry_their_marks_with_them() {
    let d = Drawn::new();
    d.units.insert(5, Default::default());
    let rt_unit = |hex| {
        let (x, z) = middle(hex);
        d.units.set_unit_positions([(5, [x, 0.0, z])].into_iter());
        marks(&d)
    };
    rt_unit((1, 1));
    d.rt.lua().globals().set("V", d.rt.unit(5).unwrap()).unwrap();
    d.rt.eval("t", "M:AddUnit(V, 6, {strIcon = 'Second'}, {}, true) M:AddUnit(V, 6, {strIcon = 'Vendor'}, {}) \
        M:AddUnit(V, 6, {strIcon = 'Bank'}, {})").unwrap();
    // Only the first mark that is not hidden.
    let (a, b) = (rt_unit((1, 1)), rt_unit((2, 2)));
    assert_eq!((a.len(), &*a[0].1), (1, "Vendor"));
    assert!(b[0].0 .0 > a[0].0 .0 && b[0].0 .1 > a[0].0 .1);
    d.rt.eval("t", "M:RemoveUnit(V)").unwrap();
    assert!(rt_unit((1, 1)).is_empty());
}

#[test]
fn regions_mark_their_place_and_light_their_hexes() {
    let d = Drawn::new();
    let at = place((2, 1));
    d.rt.eval("t", &format!(
        "local c = {{r = 1, g = 0, b = 0, a = 1}} \
         T = M:CreateOverlayType(c, {{r = 0, g = 1, b = 0, a = 0.5}}, 'Plain', 'Lit') \
         R = M:AddRegion(T, 0, {{{{x = 0, y = 0}}, {{x = 1, y = 0}}, {{x = 2, y = 1}}}}, 'q', {at}, '3') \
         N = select('#', M:AddRegion(T, 0, {{}}, 'none', {at}))"
    )).unwrap();
    let over = |d: &Drawn| d.frame().picture.unwrap().0.cells.iter().map(|c| c[1]).collect::<Vec<_>>();
    let none = MapPicture::NO_OVERLAY;
    let m = d.frame().marks;
    assert_eq!((m.len(), m[0].sprite.as_str(), m[0].text.as_str(), m[0].half), (1, "Plain", "3", Some(16.0)));
    assert!(over(&d).iter().all(|&c| c == none));
    d.rt.eval("t", "M:HighlightRegionsByUserData('q')").unwrap();
    assert_eq!(marks(&d)[0].1, "Lit");
    // Not the hex outside the zone.
    let lit = over(&d);
    assert_eq!((lit[0], lit[1], lit[6], lit.iter().filter(|&&c| c == 6).count()), (none, 6, 6, 2));
    let picture = d.frame().picture.unwrap().0;
    assert_eq!((picture.overlay.len(), picture.overlay[6].edge.r, picture.overlay[6].fill.a), (7, 1.0, 0.5));
    let (px, py) = marks(&d)[0].0;
    assert_eq!(
        eval(&d.rt, &format!("local t = M:GetRegionsAt({px}, {py}) return #t, t[1].userData, #M:GetRegionsAt({px}, 199)")),
        r#"MultiValue([Integer(1), String("q"), Integer(0)])"#
    );
    d.rt.eval("t", "M:HideRegionsByType(T)").unwrap();
    assert!(marks(&d).is_empty() && over(&d).iter().all(|&c| c == none));
    d.rt.eval("t", "M:ShowRegionsByType(T) M:SetOverlayTypeInfo(T, nil, nil, 'New', 'New')").unwrap();
    assert_eq!(marks(&d)[0].1, "New");
    d.rt.eval("t", "M:RemoveRegionByUserData(T, 'q')").unwrap();
    assert!(marks(&d).is_empty());
    // A marker past the map's edge does not show, whatever is there of its hexes.
    let (x, z) = middle((2, 1));
    d.rt.eval("t", &format!("M:AddRegion(T, 0, {{{{x = 1, y = 0}}}}, 'far', {{x = {x}, y = 0, z = {}}}) M:HighlightRegionsByType(T)", z - 9000.0)).unwrap();
    assert!(marks(&d).is_empty());
    assert_eq!(over(&d).iter().filter(|&&c| c == 6).count(), 1);
}

#[test]
fn the_map_answers_what_its_zones_are() {
    let d = Drawn::new();
    assert_eq!(
        eval(&d.rt, "local z, c, s = M:GetZoneInfo(), M:GetContinentInfo(6), M:GetAllSubZoneInfo(7) \
            return z.strName, c.strName, c.bCanDisplay, next(M:GetContinentInfo(5)), #s, s[1].id, M:CanZoomZone()"),
        "MultiValue([String(\"Wilds\"), String(\"Alizar\"), Boolean(true), Nil, Integer(1), Integer(9), Boolean(true)])"
    );
    // A negative id is the loaded zone's; an unknown zone, and the subzones of one that is a subzone, give nothing.
    assert_eq!(
        eval(&d.rt, "return M:GetZoneInfo(-1).id, select('#', M:GetZoneInfo(99)), select('#', M:GetAllSubZoneInfo(9)), \
            select('#', M:GetAllSubZoneInfo(99)), W:FindChild('Other'):CanZoomZone()"),
        "MultiValue([Integer(7), Integer(0), Integer(0), Integer(0), Boolean(false)])"
    );
}

#[test]
fn the_script_sets_how_labels_and_the_arrow_look() {
    let d = Drawn::new();
    d.rt.eval("t", "M:ShowLabels(true) M:SetLabelTextColor({r = 1, g = 0.5, b = 0, a = 1}) M:SetPlayerArrowSprite('Arrow')")
        .unwrap();
    let m = d.frame();
    assert!(m.show_labels);
    assert_eq!((m.label_color.r, m.label_color.g, m.label_color.b), (1.0, 0.5, 0.0));
    assert_eq!(m.arrow_sprite, "Arrow");
}
