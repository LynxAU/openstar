//! `IconButton` (`Apollo.IconButton`, a Button of its own paint, `FUN_1406ce340`): an icon with how many of it there are, as
//! the costs of a housing plot's upgrade and a path level's rewards show.
//!
//! Over its background art it draws the icon in the client rect less the form's margins (`LeftMargin` .. `BottomMargin`, 4
//! each without), then along the bottom the count left in stock, `(%d)`, on the left and, for more than one of an item,
//! the count on the right.
//!
//! The art is not the form's `Base`: it is `IconicButtonBase` in every state unless the form has `Under` or `Over`
//! elements, which no stock one has, with a glow over it by state (`FUN_1406cebc0`).
//!
//! **PROVISIONAL**: the text's colour is white (`DAT_140c67350`, set as the client starts), and its line as high as the
//! font's.

use crate::color::Color;
use crate::draw::DrawList;
use crate::font::TextStyle;
use crate::form::FormNode;
use crate::geom::Rect;
use crate::render::{draw_sprite, draw_text};
use crate::resources::UiResources;
use crate::sprite::ButtonState;
use crate::tree::{TextFlags, Window};

pub const CLASS: &str = "IconButton";
const BASE: &str = "IconicButtonBase";

#[derive(Debug, Clone, PartialEq, Default)]
pub struct IconButtonData {
    /// `+0x860`.
    pub icon: String,
    /// How many of an item there are (`+0x8c0`), 0 for anything else.
    pub items: u64,
    /// `SetStockCnt` (`+0x8c8`).
    pub stock: i32,
    /// `+0x890` .. `+0x89c`: left, top, right, bottom.
    margins: [f32; 4],
}

impl IconButtonData {
    pub(crate) fn from_form(node: &FormNode) -> Self {
        let margin = |name: &str| node.attr(name).and_then(|v| v.trim().parse::<i32>().ok()).map_or(4.0, |n| n as f32);
        Self { margins: ["LeftMargin", "TopMargin", "RightMargin", "BottomMargin"].map(margin), ..Self::default() }
    }
}

/// The glow over the art in each state (`+0x740`).
fn glow(state: ButtonState) -> Option<&'static str> {
    match state {
        ButtonState::Normal => None,
        ButtonState::Pressed => Some("IconicButtonInnerGlow1"),
        ButtonState::Flyby => Some("IconicButtonEdgeGlow"),
        ButtonState::PressedFlyby => Some("IconicButtonInnerGlow2"),
        ButtonState::Disabled => Some("IconicButtonInnerGlow3"),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_icon_button(
    w: &Window,
    b: &IconButtonData,
    state: ButtonState,
    res: &mut UiResources,
    opacity: f32,
    t: f32,
    clip: &Rect,
    out: &mut DrawList,
) {
    let art = |res: &UiResources, sprite: &str, rect: Rect, out: &mut DrawList| {
        draw_sprite(res, sprite, rect, Color::WHITE, opacity, t, None, clip, out);
    };
    art(res, BASE, w.client, out);
    out.raise(1);
    let [left, top, right, bottom] = b.margins;
    if !b.icon.is_empty() {
        art(res, &b.icon, w.client.inset(left, top, right, bottom), out);
    }
    let style = TextStyle { font: res.fonts.table.resolve(&w.font), color: Color::WHITE };
    let mut line = w.client.inset(-2.0, -2.0, -2.0, -2.0);
    line.top = line.bottom - res.fonts.line_metrics(&style.font).2.ceil() - 4.0;
    let mut write = |text: String, right: bool, out: &mut DrawList| {
        draw_text(res, &[(&text, &style)], line, TextFlags { right, ..TextFlags::default() }, opacity, clip, out);
    };
    if b.stock != 0 {
        write(format!("({})", b.stock), false, out);
    }
    if b.items > 1 {
        write(b.items.to_string(), true, out);
    }
    if let Some(glow) = glow(state) {
        out.raise(1);
        art(res, glow, w.client, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::FormDoc;
    use crate::tree::{Parent, WindowTree};

    #[test]
    fn the_form_gives_the_margins() {
        let doc = FormDoc::parse(r#"<Forms><Form Class="IconButton" Name="I" LeftMargin="0" RightMargin="7"/></Forms>"#).unwrap();
        let mut tree = WindowTree::default();
        let id = tree.create_form(&doc.forms[0], Parent::Default, None, &UiResources::empty());
        let w = tree.get(id).unwrap();
        assert!(w.button.is_some());
        assert_eq!(w.icon_button.as_ref().unwrap().margins, [0.0, 4.0, 7.0, 4.0]);
    }
}
