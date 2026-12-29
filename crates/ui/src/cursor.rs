//! The mouse's cursors: the table that names them and which one a window asks for.
//!
//! `UI\Assets\Docs\General\ApolloCursors.xml` has an `<ApolloCursor Name Filename HotspotX HotspotY/>` for each: a
//! texture under `UI\Cursors\`, 32 pixels square, and the pixel of it that points. Its names are what the window
//! templates, the drags ([`crate::drag::DragResult::cursor`]) and the activation table (`spec/rules/interaction.md` §1)
//! use. The file has two roots, the cursors and the `<ApolloCrosshairs>`, which are not read.
//!
//! Over a window ([`WindowTree::cursor`]) it is, first to last:
//! - of a window being sized, the cursor for the edges that move; of a drag, the one for what the window under it answered;
//! - over a sizing handle that a press would take ([`crate::window_move`]), the template's `Resize*Cursor` for it
//!   (`FUN_1400d1710`);
//! - the `DefaultCursor` of the window's template, else [`DEFAULT`].
//!
//! No form or template names a cursor for a text field, a button or a link, and the table has none for the first two
//! (`text.tex` and `hand.tex` are there, but nothing names them).
//!
//! **PROVISIONAL**: the order above; that a window without a template has [`DEFAULT`]; that a template without a
//! cursor for a handle has the `DefaultResize*` one. `DragDropTrash`, `DragDropTrade`, `Link`, `PendingSpell` and
//! `PendingSpellInvalid` are in the table, and what shows them is not traced.

use std::collections::HashMap;
use std::sync::Arc;

use crate::draw::{DrawList, Quad, TexRef};
use crate::geom::Rect;
use crate::resources::UiResources;
use crate::template::TemplateCursors;
use crate::tree::WindowTree;

/// The cursor over the UI and outside the world: the pointing hand.
pub const DEFAULT: &str = "Default";
/// The cursor over the world, with nothing under it: the blue arrow. **PROVISIONAL**: by its name and its place in the
/// table, before the ones for units.
pub const DEFAULT_GAME: &str = "DefaultGame";

/// An `<ApolloCursor>`.
#[derive(Debug, Clone, PartialEq)]
pub struct CursorDef {
    pub name: String,
    /// Archive path of the texture, as a sprite frame's.
    pub texture: Arc<str>,
    pub hotspot: (u16, u16),
}

/// The `<ApolloCursors>`, by name whatever its case.
#[derive(Debug, Clone, Default)]
pub struct CursorTable {
    map: HashMap<String, CursorDef>,
}

impl CursorTable {
    /// Add a file's cursors; returns how many it has.
    pub fn load_xml(&mut self, xml: &str) -> Result<usize, roxmltree::Error> {
        // The one element, as a document has no second root.
        const END: &str = "</ApolloCursors>";
        let start = xml.find("<ApolloCursors").unwrap_or(0);
        let end = xml.find(END).map_or(xml.len(), |i| i + END.len());
        let doc = roxmltree::Document::parse(xml.get(start..end).unwrap_or(xml))?;
        let mut n = 0;
        for node in doc.descendants().filter(|n| n.has_tag_name("ApolloCursor")) {
            let (Some(name), Some(file)) = (node.attribute("Name"), node.attribute("Filename")) else { continue };
            let at = |a: &str| node.attribute(a).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
            let texture = crate::sprite::texture_path(file).into();
            let def = CursorDef { name: name.to_owned(), texture, hotspot: (at("HotspotX"), at("HotspotY")) };
            self.map.insert(name.to_ascii_lowercase(), def);
            n += 1;
        }
        Ok(n)
    }

    pub fn get(&self, name: &str) -> Option<&CursorDef> {
        self.map.get(&name.to_ascii_lowercase())
    }

    pub fn iter(&self) -> impl Iterator<Item = &CursorDef> {
        self.map.values()
    }
}

/// The cursor for sizing the left, top, right and bottom `edges` that move; `None` when the window moves whole.
fn resize_cursor(cursors: Option<&TemplateCursors>, edges: [bool; 4]) -> Option<String> {
    let of = |pick: fn(&TemplateCursors) -> &Option<String>, default: &str| {
        Some(cursors.and_then(|c| pick(c).clone()).unwrap_or_else(|| default.to_owned()))
    };
    match edges {
        [true, true, true, true] | [false, false, false, false] => None,
        [_, false, _, false] => of(|c| &c.ew, "DefaultResizeEW"),
        [false, _, false, _] => of(|c| &c.ns, "DefaultResizeNS"),
        [true, true, ..] | [_, _, true, true] => of(|c| &c.nwse, "DefaultResizeNWSE"),
        _ => of(|c| &c.nesw, "DefaultResizeNESW"),
    }
}

impl WindowTree {
    /// The name of the cursor the UI asks for, `None` while the mouse is over no window and drags nothing.
    pub fn cursor(&self, res: &UiResources) -> Option<String> {
        let template = |id| self.get(id).and_then(|w| res.templates.get(&w.template)).map(|t| &t.cursors);
        if let Some(cursor) = self.moving.and_then(|m| resize_cursor(template(m.id), m.edges)) {
            return Some(cursor);
        }
        if let Some(d) = self.drag() {
            return Some(d.result.cursor().to_owned());
        }
        let over = self.moving_window().or(self.hover())?;
        // A button's own press sizes nothing, nor does one on a disabled window (`WindowTree::mouse_button`).
        let sizes = self.enabled_in_tree(over) && self.get(over).is_some_and(|w| w.button.is_none());
        let handle = self.press_moves(over).filter(|_| sizes && self.moving.is_none());
        handle
            .and_then(|(id, edges)| resize_cursor(template(id), edges))
            .or_else(|| template(over).and_then(|c| c.default.clone()))
            .or_else(|| Some(DEFAULT.to_owned()))
    }
}

/// Draw a cursor's texture, `size` pixels large, over all else with its hot spot at `at`, on a screen of `screen` pixels:
/// the system draws it in pixels, whatever scale the list has.
pub fn draw(list: &mut DrawList, cursor: &CursorDef, size: (u32, u32), at: (f32, f32), screen: (f32, f32)) {
    let (w, h, s) = (size.0 as f32, size.1 as f32, list.scale());
    let (x, y) = (at.0.floor() - f32::from(cursor.hotspot.0), at.1.floor() - f32::from(cursor.hotspot.1));
    let quad = Quad {
        dst: Rect::new(x / s, y / s, (x + w) / s, (y + h) / s),
        src: Rect::new(0.0, 0.0, w, h),
        tile: None,
        tex: TexRef::Texture(Arc::clone(&cursor.texture)),
        color: [1.0; 4],
    };
    list.push_clipped(quad, &Rect::new(0.0, 0.0, screen.0 / s, screen.1 / s));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drag::DragResult;
    use crate::tree::{Parent, Window, WindowId};
    use crate::MouseButton;

    const XML: &str = r#"<?xml version="1.0" ?>
<ApolloCursors>
	<ApolloCursor Name="Default" Filename="UI\Cursors\point.dds" HotspotX="0" HotspotY="0"/>
	<ApolloCursor Name="DefaultResizeNS" Filename="UI\Cursors\resizeNS.dds" HotspotX="5" HotspotY="10"/>
</ApolloCursors>
<ApolloCrosshairs>
	<ApolloCrosshair Name="Default" Filename="UI\Cursors\UI_Cursor_ReticleCircle.tga" HotspotX="0" HotspotY="0"/>
</ApolloCrosshairs>"#;

    #[test]
    fn the_table_is_read_past_its_second_root() {
        let mut t = CursorTable::default();
        assert_eq!(t.load_xml(XML).unwrap(), 2);
        let ns = t.get("defaultresizens").unwrap();
        assert_eq!((ns.name.as_str(), &*ns.texture, ns.hotspot), ("DefaultResizeNS", "UI/Cursors/resizeNS.tex", (5, 10)));
        assert_eq!(&*t.get("Default").unwrap().texture, "UI/Cursors/point.tex");
        assert!(t.get("Text").is_none());
        assert!(CursorTable::default().load_xml("<ApolloCursors>").is_err());
    }

    fn setup(change: impl FnOnce(&mut Window)) -> (WindowTree, UiResources, WindowId) {
        let mut res = UiResources::empty();
        res.templates
            .load_xml(r#"<T><WindowTemplate Name="Metal" DefaultCursor="Mine" ResizeNSCursor="MineNS"/></T>"#)
            .unwrap();
        let mut tree = WindowTree::default();
        tree.set_screen_size(800.0, 600.0);
        let mut w = Window::new("Window", "W");
        w.anchor_offsets = [100.0, 100.0, 400.0, 300.0];
        w.events = vec![("MouseButtonDown".into(), "OnDown".into())];
        w.sizable = true;
        change(&mut w);
        let id = tree.insert(w, Parent::Default);
        tree.layout(&res);
        (tree, res, id)
    }

    fn at(tree: &mut WindowTree, res: &UiResources, x: f32, y: f32) -> Option<String> {
        tree.mouse_move(x, y);
        tree.cursor(res)
    }

    #[test]
    fn a_window_has_its_templates_cursor_and_the_world_none() {
        let (mut tree, res, _) = setup(|w| w.template = "Metal".into());
        assert_eq!(at(&mut tree, &res, 200.0, 200.0).as_deref(), Some("Mine"));
        assert_eq!(at(&mut tree, &res, 50.0, 50.0), None);
        let (mut tree, res, _) = setup(|_| {});
        assert_eq!(at(&mut tree, &res, 200.0, 200.0).as_deref(), Some(DEFAULT));
    }

    #[test]
    fn a_sizing_handle_has_the_cursor_of_the_edges_it_moves() {
        let (mut tree, res, _) = setup(|w| w.template = "Metal".into());
        let handles = [
            ((101.0, 101.0), "DefaultResizeNWSE"),
            ((250.0, 101.0), "MineNS"),
            ((399.0, 101.0), "DefaultResizeNESW"),
            ((399.0, 200.0), "DefaultResizeEW"),
            ((399.0, 299.0), "DefaultResizeNWSE"),
            ((250.0, 299.0), "MineNS"),
            ((101.0, 299.0), "DefaultResizeNESW"),
            ((101.0, 200.0), "DefaultResizeEW"),
        ];
        for ((x, y), cursor) in handles {
            assert_eq!(at(&mut tree, &res, x, y).as_deref(), Some(cursor), "at {x}, {y}");
        }
        // It stays while the window is sized, wherever the mouse goes.
        tree.mouse_move(399.0, 200.0);
        tree.mouse_button(MouseButton::Left, true);
        assert_eq!(at(&mut tree, &res, 600.0, 500.0).as_deref(), Some("DefaultResizeEW"));
        tree.mouse_button(MouseButton::Left, false);
        assert_eq!(at(&mut tree, &res, 700.0, 500.0), None);
    }

    #[test]
    fn a_window_that_cannot_be_sized_there_has_no_resize_cursor() {
        let cursor = |change: fn(&mut Window)| {
            let (mut tree, res, _) = setup(change);
            at(&mut tree, &res, 101.0, 101.0)
        };
        assert_eq!(cursor(|w| w.sizable = false).as_deref(), Some(DEFAULT));
        assert_eq!(cursor(|w| w.enabled = false).as_deref(), Some(DEFAULT));
        assert_eq!(cursor(|w| w.sizing_handles = !1).as_deref(), Some(DEFAULT));
        assert_eq!(cursor(|w| w.button = Some(Default::default())).as_deref(), Some(DEFAULT));
        // One that moves whole.
        assert_eq!(cursor(|w| (w.sizable, w.moveable) = (false, true)).as_deref(), Some(DEFAULT));
    }

    #[test]
    fn a_drag_shows_what_is_answered_to_it_over_the_world_too() {
        let (mut tree, res, id) = setup(|_| {});
        tree.begin_drag(id, "DDBagItem", "", 0, "", false);
        assert_eq!(at(&mut tree, &res, 50.0, 50.0).as_deref(), Some("DragDropInvalid"));
        tree.set_drag_target(Some(id), DragResult::Accept);
        assert_eq!(tree.cursor(&res).as_deref(), Some("DragDropValid"));
        tree.set_drag_target(Some(id), DragResult::Ignore);
        assert_eq!(tree.cursor(&res).as_deref(), Some("DragDropIgnore"));
    }

    #[test]
    fn a_cursor_is_drawn_with_its_hot_spot_at_the_mouse() {
        let mut t = CursorTable::default();
        t.load_xml(XML).unwrap();
        let mut list = DrawList::default();
        draw(&mut list, t.get("DefaultResizeNS").unwrap(), (32, 32), (100.6, 50.0), (800.0, 600.0));
        assert_eq!(list.quads[0].dst, Rect::new(95.0, 40.0, 127.0, 72.0));
        // Cut at the screen's edge, not moved.
        draw(&mut list, t.get("Default").unwrap(), (32, 32), (790.0, 590.0), (800.0, 600.0));
        assert_eq!((list.quads[1].dst.right, list.quads[1].src.right), (800.0, 10.0));
    }
}
