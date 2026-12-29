//! `ColorPicker` (constructor `FUN_140180be0`, form `FUN_1401819d0`, paint `FUN_140181280`): a field of the shades of one
//! hue, its saturation from left to right and its value from the bottom up, and right of it a bar of the hues from the top
//! down. The mouse held on either picks from it, and each press and move there tells `ColorChanged(crNew)`. The Options
//! screen's telegraph colours are its one stock use.
//!
//! The bar is `HueBarWidth` wide (16 without) at the client rect's right edge, `HueFieldMargin` (5) from the field. A marker
//! 4 high lies on each: `FieldLocationMarkerSprite`, 4 wide, and `HueLocationMarkerSprite`, as wide as the bar.
//!
//! **DELIBERATE DEVIATION**, agreed with the owner on 2026-12-29: here the pick of a hue keeps the shade, and `GetColor` after
//! `SetColor` is the colour given. The client's hue bar forgets the shade: the numbers a pick from the field keeps
//! (`0x1401816fc`, `0x140181714`) and those `SetColor` keeps (`0x140181007`) are not what the pick of a hue takes them for
//! (`0x140181234` to `0x14018125a`), so after a pick from the field the value comes out upside down, and after `SetColor` the
//! shade near white. `SetColor` ends in that same pick (`0x1401810d4`), which writes over the colour it was given
//! (`0x140181269`). That is a defect no script can want: a player who only changes the hue of a telegraph loses its shade.
//!
//! The client draws two textures of 360 texels a side; here each is strips a pixel wide, the field's a hue under a white and
//! a black veil, which comes to the same colours.

use crate::color::Color;
use crate::draw::DrawList;
use crate::form::FormNode;
use crate::geom::Rect;
use crate::render::draw_sprite;
use crate::resources::UiResources;
use crate::tree::{EventArg, Window, WindowId, WindowTree};

pub const CLASS: &str = "ColorPicker";

/// How far a marker reaches to each side of its place.
const MARKER: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// `+0x4a8`.
    Field,
    /// `+0x448`.
    Hue,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ColorPickerData {
    /// What it picked last, opaque, or was given (`+0x400`).
    pub color: Color,
    /// `+0x43c`, degrees.
    hue: f32,
    /// The saturation (`+0x490`) and the value (`+0x494`) of the shade, each of 360.
    kept: (f32, f32),
    /// The field's marker (`+0x488`, `+0x48c`) and the bar's (`+0x438`), pixels from the client rect's corner.
    at: (i32, i32),
    hue_at: i32,
    bar: i32,
    margin: i32,
    markers: [String; 2],
    held: Option<Part>,
}

/// The nearest of the client's 255 steps.
fn step(x: f32) -> f32 {
    (x.clamp(0.0, 1.0) * 255.0 + 0.5).trunc() / 255.0
}

/// `FUN_1401280f0`: a colour of a hue in degrees, a saturation and a value, in whole steps of 255.
fn hsv(hue: f32, saturation: f32, value: f32) -> Color {
    let sector = hue / 60.0;
    let (i, f) = (sector as i32, sector - sector.trunc());
    let p = value * (1.0 - saturation);
    let q = value * (1.0 - saturation * f);
    let t = value * (1.0 - saturation * (1.0 - f));
    let (r, g, b) = match i % 6 {
        0 => (value, t, p),
        1 => (q, value, p),
        2 => (p, value, t),
        3 => (p, q, value),
        4 => (t, p, value),
        5 => (value, p, q),
        _ => (0.0, 0.0, 0.0),
    };
    Color::rgba(step(r), step(g), step(b), 1.0)
}

impl ColorPickerData {
    pub(crate) fn from_form(node: &FormNode) -> Self {
        let number = |name: &str, none| node.attr(name).and_then(|v| v.trim().parse().ok()).unwrap_or(none);
        let marker = |name: &str, none: &str| node.attr(name).unwrap_or(none).to_owned();
        Self {
            color: Color::rgba(0.0, 0.0, 0.0, 1.0),
            hue: 0.0,
            // White, where the field's marker is, as the client's first pick of a hue has it.
            kept: (0.0, 360.0),
            at: (0, 0),
            hue_at: 0,
            bar: number("HueBarWidth", 16),
            margin: number("HueFieldMargin", 5),
            markers: [marker("FieldLocationMarkerSprite", "WhiteCircle"), marker("HueLocationMarkerSprite", "WhiteFill")],
            held: None,
        }
    }

    /// The field and the bar in the client rect.
    fn parts(&self, client: Rect) -> (Rect, Rect) {
        let left = client.right - self.bar as f32;
        (Rect { right: left - self.margin as f32, ..client }, Rect { left, ..client })
    }

    /// `SetColor` (`FUN_140180f20`) on a window with this client rect. It deviates from the client in what it keeps of the shade
    /// (there `0x140181007`), and in not picking the hue at its end (`0x1401810d4`): see the module's documentation.
    pub fn set(&mut self, c: Color, client: Rect) {
        let [r, g, b] = [c.r, c.g, c.b];
        self.color = Color::rgba(step(r), step(g), step(b), step(c.a));
        let (least, most) = (r.min(g).min(b), r.max(g).max(b));
        let range = most - least;
        let (hue, saturation) = if most <= 0.0 || range <= 0.0 {
            (0.0, 0.0)
        } else {
            let sector = if r == most {
                (g - b) / range
            } else if g >= most {
                (b - r) / range + 2.0
            } else {
                (r - g) / range + 4.0
            };
            let degrees = sector * 60.0;
            (if degrees < 0.0 { degrees + 360.0 } else { degrees }, range / most)
        };
        self.kept = (saturation * 360.0, most.clamp(0.0, 1.0) * 360.0);
        self.hue = hue.min(359.0);
        let (field, _) = self.parts(client);
        let height = client.height();
        self.at = ((field.width() * saturation) as i32, height as i32 - (height * most) as i32);
        self.hue_at = (self.hue / 360.0 * height) as i32;
    }

    /// The colour of the hue and the shade, once either is another.
    fn picked(&mut self) {
        self.color = hsv(self.hue, self.kept.0 / 360.0, self.kept.1 / 360.0);
    }

    fn pick_shade(&mut self, x: i32, y: i32, field: Rect) {
        self.at = (x, y);
        self.kept = (x as f32 / field.width() * 360.0, 360.0 - y as f32 / field.height() * 360.0);
        self.picked();
    }

    /// `FUN_1401810e0` makes the colour. It deviates from the client, which takes 360 less the value for the value
    /// (`0x140181234`): see the module's documentation.
    fn pick_hue(&mut self, y: i32, height: f32) {
        self.hue_at = y;
        self.hue = y as f32 / height * 360.0;
        self.picked();
    }
}

impl WindowTree {
    /// `FUN_140181600`: a mouse button pressed on the field or the bar holds it.
    pub(crate) fn color_press(&mut self, id: WindowId) {
        let Some((client, p)) = self.get(id).and_then(|w| Some((w.client, w.color_picker.as_ref()?))) else { return };
        let (field, bar) = p.parts(client);
        let (x, y) = self.mouse();
        let part = if field.contains(x, y) {
            Part::Field
        } else if bar.contains(x, y) {
            Part::Hue
        } else {
            return;
        };
        if let Some(p) = self.get_mut(id).and_then(|w| w.color_picker.as_mut()) {
            p.held = Some(part);
        }
        self.color_drag(id);
    }

    /// `FUN_140181810`: what is held picks where the mouse is, as near as the field or the bar goes.
    pub(crate) fn color_drag(&mut self, id: WindowId) {
        let (x, y) = self.mouse();
        let Some(w) = self.get_mut(id) else { return };
        let client = w.client;
        let Some(p) = w.color_picker.as_mut() else { return };
        let Some(part) = p.held else { return };
        let (x, y) = ((x - client.left) as i32, (y - client.top) as i32);
        let (field, _) = p.parts(client);
        let (width, height) = (field.width() as i32, client.height() as i32);
        match part {
            Part::Field => p.pick_shade(x.min(width).max(0), y.min(height).max(0), field),
            Part::Hue => p.pick_hue(y.min(height - 1).max(0), client.height()),
        }
        let color = p.color;
        self.push_event("ColorChanged", id, vec![EventArg::Color(color)]);
    }

    pub(crate) fn color_release(&mut self, id: WindowId) {
        if let Some(p) = self.get_mut(id).and_then(|w| w.color_picker.as_mut()) {
            p.held = None;
        }
    }
}

pub(crate) fn draw_color_picker(w: &Window, p: &ColorPickerData, res: &UiResources, opacity: f32, t: f32, clip: &Rect, out: &mut DrawList) {
    let (field, bar) = p.parts(w.client);
    let (columns, rows) = (field.width() as i32, field.height() as i32);
    if columns <= 0 || rows <= 0 {
        return;
    }
    let shade = |c: Color, veil: f32| c.with_alpha(veil * opacity).to_array();
    let row = |r: Rect, y: i32| Rect { top: r.top + y as f32, bottom: r.top + (y + 1) as f32, ..r };
    out.fill(field, shade(hsv(p.hue, 1.0, 1.0), 1.0), clip);
    for x in 0..columns {
        let column = Rect { left: field.left + x as f32, right: field.left + (x + 1) as f32, ..field };
        out.fill(column, shade(Color::WHITE, 1.0 - (x as f32 + 0.5) / columns as f32), clip);
    }
    let black = Color::rgba(0.0, 0.0, 0.0, 1.0);
    for y in 0..rows {
        let down = (y as f32 + 0.5) / rows as f32;
        out.fill(row(field, y), shade(black, down), clip);
        out.fill(row(bar, y), shade(hsv(down * 360.0, 1.0, 1.0), 1.0), clip);
    }
    out.raise(1);
    let (x, y) = (field.left + p.at.0 as f32, field.top + p.at.1 as f32);
    let on_field = Rect::new(x - MARKER, y - MARKER, x + MARKER, y + MARKER);
    let y = bar.top + p.hue_at as f32;
    let on_bar = Rect { top: y - MARKER, bottom: y + MARKER, ..bar };
    for (sprite, marker, part) in [(&p.markers[0], on_field, field), (&p.markers[1], on_bar, bar)] {
        draw_sprite(res, sprite, marker, Color::WHITE, opacity, t, None, &clip.intersect(&part), out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::FormDoc;
    use crate::input::MouseButton;
    use crate::tree::Parent;

    fn rgb(c: Color) -> [u8; 3] {
        [c.r, c.g, c.b].map(|x| (x * 255.0).round() as u8)
    }

    #[test]
    fn a_hue_a_saturation_and_a_value_make_a_colour() {
        let of = |h, s, v| rgb(hsv(h, s, v));
        assert_eq!([of(0.0, 1.0, 1.0), of(60.0, 1.0, 1.0), of(240.0, 1.0, 1.0)], [[255, 0, 0], [255, 255, 0], [0, 0, 255]]);
        assert_eq!([of(120.0, 0.5, 1.0), of(200.0, 0.0, 0.5)], [[128, 255, 128], [128, 128, 128]]);
    }

    #[test]
    fn the_mouse_picks_from_the_field_and_the_bar() {
        // A field of 100 by 100 and a bar of 10 with 10 between.
        let doc = FormDoc::parse(
            r#"<Forms><Form Class="ColorPicker" Name="C" RAnchorOffset="120" BAnchorOffset="100" HueBarWidth="10" HueFieldMargin="10"/></Forms>"#,
        )
        .unwrap();
        let (mut tree, res) = (WindowTree::default(), UiResources::empty());
        tree.set_screen_size(400.0, 400.0);
        let _ = tree.create_form(&doc.forms[0], Parent::Default, Some(1), &res);
        tree.layout(&res);
        let picked = |tree: &mut WindowTree| -> Vec<[u8; 3]> {
            let of = |e: crate::UiEvent| match e.args[..] {
                [EventArg::Color(c)] if e.name == "ColorChanged" => Some(rgb(c)),
                _ => None,
            };
            tree.take_events().into_iter().filter_map(of).collect()
        };
        tree.mouse_move(50.0, 0.0);
        tree.mouse_button(MouseButton::Left, true);
        assert_eq!(picked(&mut tree), [[255, 128, 128]]);
        // Held past the edge it stays at it.
        tree.mouse_move(300.0, 50.0);
        assert_eq!(picked(&mut tree), [[128, 0, 0]]);
        tree.mouse_button(MouseButton::Left, false);
        tree.mouse_move(20.0, 20.0);
        assert_eq!(picked(&mut tree), Vec::<[u8; 3]>::new());
        tree.mouse_move(90.0, 25.0);
        tree.mouse_button(MouseButton::Left, true);
        tree.mouse_button(MouseButton::Left, false);
        assert_eq!(picked(&mut tree), [[191, 19, 19]]);
        // Between the two is nothing. The bar's hue keeps the shade, where the client's would have a value of a quarter.
        tree.mouse_move(105.0, 50.0);
        tree.mouse_button(MouseButton::Left, true);
        tree.mouse_button(MouseButton::Left, false);
        assert_eq!(picked(&mut tree), Vec::<[u8; 3]>::new());
        tree.mouse_move(115.0, 25.0);
        tree.mouse_button(MouseButton::Left, true);
        tree.mouse_button(MouseButton::Left, false);
        assert_eq!(picked(&mut tree), [[105, 191, 19]]);
    }

    #[test]
    fn a_colour_set_has_its_place() {
        let doc = FormDoc::parse(r#"<Forms><Form Class="ColorPicker" Name="C"/></Forms>"#).unwrap();
        let mut p = ColorPickerData::from_form(&doc.forms[0]);
        assert_eq!((p.bar, p.margin, p.markers.join(" ")), (16, 5, "WhiteCircle WhiteFill".into()));
        p.set(Color::rgba(0.0, 0.5, 0.25, 1.0), Rect::new(10.0, 10.0, 131.0, 210.0));
        assert_eq!((p.at, p.hue_at), ((100, 100), 83));
        assert_eq!(p.hue, 150.0);
    }

    /// Where the client tells near white of every one of them.
    #[test]
    fn a_colour_set_is_the_colour_told_and_keeps_its_shade() {
        let doc = FormDoc::parse(r#"<Forms><Form Class="ColorPicker" Name="C"/></Forms>"#).unwrap();
        let mut p = ColorPickerData::from_form(&doc.forms[0]);
        let client = Rect::new(0.0, 0.0, 121.0, 360.0);
        let bytes = |c: [u8; 4]| Color::rgba(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, c[3] as f32 / 255.0);
        let given = [
            [255, 0, 0, 255], [255, 0, 1, 255], [18, 52, 86, 255], [200, 100, 50, 128], [0, 0, 0, 255], [255, 255, 255, 255],
            [90, 90, 90, 0], [1, 254, 3, 255],
        ];
        for c in given {
            p.set(bytes(c), client);
            let told = [p.color.r, p.color.g, p.color.b, p.color.a].map(|x| (x * 255.0).round() as u8);
            assert_eq!(told, c);
            // Another hue has the same greatest and least part, and its own hue again the colour, near enough.
            let [r, g, b, _] = c;
            let ends = |c: [u8; 3]| (c.into_iter().max().unwrap(), c.into_iter().min().unwrap());
            for y in [0, 100, 200, 359] {
                p.pick_hue(y, client.height());
                let (most, least) = ends(rgb(p.color));
                let (was_most, was_least) = ends([r, g, b]);
                assert!(most == was_most && least.abs_diff(was_least) <= 1, "{c:?} at {y}: {:?}", rgb(p.color));
            }
        }
        p.set(bytes([200, 100, 50, 255]), client);
        p.pick_hue(20, client.height());
        assert_eq!(rgb(p.color), [200, 100, 50]);
        p.pick_hue(140, client.height());
        assert_eq!(rgb(p.color), [50, 200, 100]);
    }

    #[test]
    fn the_first_hue_picked_is_white() {
        let doc = FormDoc::parse(r#"<Forms><Form Class="ColorPicker" Name="C"/></Forms>"#).unwrap();
        let mut p = ColorPickerData::from_form(&doc.forms[0]);
        p.pick_hue(10, 100.0);
        assert_eq!(rgb(p.color), [255; 3]);
    }
}
