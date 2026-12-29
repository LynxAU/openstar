//! `CashInput`, the box an amount of money is typed in (the guild bank's, the mail's, the trade's and the
//! marketplace's).
//!
//! It is a row of the "Denomination" form of `UI\Controls\CashInput.xml`, one for each denomination of its currency,
//! largest first: an edit box `Input` with the count (`"%d"`) and an `Icon` with the coin (the class's strings,
//! `0x1406de010`..`0x1406dedb4`). The host that knows the currencies (`openstar-lua`) loads the form and names the
//! denominations; here are the row and the typing. What the player changes raises `AmountChanged(monNew, monOld)` on
//! the `CashInput`, its amounts as integers for the host to make money of; a script's `SetAmount` does not, as the stock
//! handlers call after one what the event would.
//!
//! `SkipZeroes` and `AllowEditing`, which every stock form sets, are not among the class's strings: every denomination is
//! always shown and typed in.
//!
//! **PROVISIONAL**: the class's own methods are not read, so these are not confirmed:
//! - the place of the row: along the window's `DT_*` side, as a `CashWindow`'s coins, each form at its own top and size,
//!   but as wide as its count needs (a form has room for two digits, and the stock limits allow four of platinum);
//! - a count held to the most its denomination takes (`FUN_140503600`), the amount to the limit, and the `Alert` window,
//!   whose use is not known, hidden;
//! - Tab goes to the next smaller denomination, and focusing the `CashInput` itself focuses the largest;
//! - the parts are left out of `FindChild`, as `Icon` and `Container` are names the stock forms use too.

use crate::form::FormNode;
use crate::input::Key;
use crate::render::cash_count_width;
use crate::resources::UiResources;
use crate::tree::{EventArg, Parent, Window, WindowId, WindowTree};

/// A denomination a `CashInput` shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CashDenomination {
    /// What one of it is worth.
    pub rate: u64,
    /// The most of it that can be typed.
    pub cap: u64,
    pub sprite: String,
}

/// A denomination with its copy of the "Denomination" form.
#[derive(Debug, Clone)]
pub struct CashPart {
    pub denomination: CashDenomination,
    pub form: WindowId,
    /// The form's `Input` edit box.
    pub input: WindowId,
    /// The form's size.
    size: (f32, f32),
    /// What the form leaves of its width for the count.
    text_width: f32,
}

impl Window {
    pub fn is_cash_input(&self) -> bool {
        self.class == "CashInput"
    }
}

impl WindowTree {
    /// The `CashInput` whose count the edit box `id` holds.
    pub(crate) fn cash_owner(&self, id: WindowId) -> Option<WindowId> {
        self.get(id)?.edit.as_ref()?.cash_owner.filter(|o| self.contains(*o))
    }

    /// Makes the row of the `CashInput` `id` from the "Denomination" form, unless it has those `denominations` (largest
    /// first) already. Returns the destroyed windows ([`WindowTree::destroy`]).
    pub fn set_cash_denominations(
        &mut self,
        id: WindowId,
        node: &FormNode,
        denominations: &[CashDenomination],
        res: &UiResources,
    ) -> Vec<WindowId> {
        let Some(cash) = self.get_mut(id).and_then(|w| w.cash.as_mut()) else { return Vec::new() };
        if cash.parts.iter().map(|p| &p.denomination).eq(denominations) {
            return Vec::new();
        }
        let old = std::mem::take(&mut cash.parts);
        let gone = old.iter().flat_map(|p| self.destroy(p.form)).collect();
        let mut parts = Vec::new();
        for d in denominations {
            let form = self.create_form(node, Parent::Window(id), None, res);
            let Some(input) = self.find_child(form, "Input") else {
                self.destroy(form);
                break;
            };
            if let Some(icon) = self.find_child(form, "Icon").and_then(|i| self.get_mut(i)) {
                icon.sprite = d.sprite.clone();
            }
            if let Some(alert) = self.find_child(form, "Alert").and_then(|a| self.get_mut(a)) {
                alert.shown = false;
            }
            let size = self.get(form).map_or((0.0, 0.0), |w| {
                let o = w.anchor_offsets;
                (o[2] - o[0], o[3] - o[1])
            });
            let mut text_width = size.0;
            if let Some(w) = self.get_mut(input) {
                text_width += w.anchor_offsets[2] - w.anchor_offsets[0];
                if let Some(e) = w.edit.as_mut() {
                    e.cash_owner = Some(id);
                }
            }
            parts.push(CashPart { denomination: d.clone(), form, input, size, text_width });
        }
        if let Some(cash) = self.get_mut(id).and_then(|w| w.cash.as_mut()) {
            cash.parts = parts;
        }
        gone
    }

    /// Shows the amount of the `CashInput` `id` in its row and puts the row in its place.
    pub fn show_cash_input(&mut self, id: WindowId, res: &mut UiResources) {
        self.write_cash_counts(id, true);
        let Some(w) = self.get(id) else { return };
        let Some(cash) = &w.cash else { return };
        let mut widths = Vec::new();
        for part in &cash.parts {
            let Some(input) = self.get(part.input) else { return };
            let count = input.text.parse().unwrap_or(0);
            let more = cash_count_width(res, count, &input.font) - part.text_width;
            widths.push(part.size.0 + more.max(0.0));
        }
        let total: f32 = widths.iter().sum();
        let (point, mut x) = match w.flags {
            f if f.right => (1.0, -total),
            f if f.center => (0.5, (-total / 2.0).round()),
            _ => (0.0, 0.0),
        };
        let forms: Vec<(WindowId, f32)> = cash.parts.iter().map(|p| (p.form, p.size.1)).collect();
        for ((form, height), width) in forms.into_iter().zip(widths) {
            let Some(w) = self.get(form) else { continue };
            let (points, offsets) = ([point, 0.0, point, 0.0], [x, 0.0, x + width, height]);
            if (w.anchor_points, w.anchor_offsets) != (points, offsets) {
                if let Some(w) = self.get_mut(form) {
                    (w.anchor_points, w.anchor_offsets) = (points, offsets);
                }
            }
            x += width;
        }
    }

    /// Writes the counts of the amount of `id` into its edit boxes; with `keep_empty` not over the one the player has
    /// just emptied.
    fn write_cash_counts(&mut self, id: WindowId, keep_empty: bool) {
        let Some(cash) = self.get(id).and_then(|w| w.cash.as_ref()) else { return };
        let mut rest = cash.slots[0].amount;
        let mut texts = Vec::new();
        for part in &cash.parts {
            let rate = part.denomination.rate.max(1);
            texts.push((part.input, rest / rate));
            rest %= rate;
        }
        for (input, count) in texts {
            let emptied = keep_empty && count == 0 && self.focus() == Some(input);
            let Some(w) = self.get(input) else { continue };
            let text = count.to_string();
            if w.text == text || (emptied && w.text.is_empty()) {
                continue;
            }
            let Some(w) = self.get_mut(input) else { continue };
            let old = w.text.chars().count();
            if let Some(e) = w.edit.as_mut() {
                // The caret keeps its place from the end, where the smaller digits are.
                e.cursor = text.len().saturating_sub(old.saturating_sub(e.cursor));
                e.anchor = e.cursor;
            }
            w.text = text;
        }
    }

    /// The player changed the text of one of `id`'s edit boxes.
    pub(crate) fn cash_typed(&mut self, id: WindowId) {
        let Some(cash) = self.get(id).and_then(|w| w.cash.as_ref()) else { return };
        let (old, limit) = (cash.slots[0].amount, cash.slots[0].limit);
        let mut amount = 0u64;
        for part in &cash.parts {
            let text = self.get(part.input).map_or("", |w| w.text.as_str());
            let typed = text.chars().filter_map(|c| c.to_digit(10));
            let count = typed.fold(0u64, |n, d| n.saturating_mul(10).saturating_add(d.into()));
            let count = count.min(part.denomination.cap);
            amount = amount.saturating_add(count.saturating_mul(part.denomination.rate));
        }
        let amount = amount.min(limit).min(i64::MAX as u64);
        if let Some(cash) = self.get_mut(id).and_then(|w| w.cash.as_mut()) {
            cash.slots[0].amount = amount;
        }
        self.write_cash_counts(id, true);
        if amount != old {
            self.push_event("AmountChanged", id, vec![EventArg::Int(amount as i64), EventArg::Int(old as i64)]);
        }
    }

    /// Where the focus goes for `id`: a `CashInput`'s is its largest denomination's.
    pub(crate) fn cash_focus(&self, id: WindowId) -> WindowId {
        let first = self.get(id).and_then(|w| w.cash.as_ref()?.parts.first());
        first.map_or(id, |p| p.input)
    }

    /// The edit box `input` lost the focus: an emptied one shows its count again.
    pub(crate) fn cash_left(&mut self, input: WindowId) {
        if let Some(owner) = self.cash_owner(input) {
            self.write_cash_counts(owner, false);
        }
    }

    /// A key for the edit box `input` that is not as in another edit box: Tab goes to the next denomination.
    pub(crate) fn cash_key(&mut self, input: WindowId, key: Key) -> bool {
        let Some(owner) = self.cash_owner(input).filter(|_| key == Key::Tab) else { return false };
        let parts = self.get(owner).and_then(|w| w.cash.as_ref()).map_or(&[][..], |c| &c.parts);
        let next = parts.iter().skip_while(|p| p.input != input).nth(1).map(|p| p.input);
        if next.is_some() {
            self.set_focus(next);
            self.select_all();
        }
        next.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::FormDoc;

    const FORMS: &str = r#"<Forms>
        <Form Class="Window" Name="F" RAnchorOffset="300" BAnchorOffset="40">
            <Control Class="CashInput" Name="C" RAnchorOffset="200" BAnchorOffset="30" DT_RIGHT="1"/>
            <Control Class="Window" Name="Icon"/>
        </Form>
        <Form Class="Window" Name="Denomination" LAnchorPoint="1" LAnchorOffset="-1431" RAnchorPoint="1" RAnchorOffset="-1385"
              BAnchorOffset="26" SwallowMouseClicks="1">
            <Control Class="Window" Name="Icon" IgnoreMouse="1"/>
            <Control Class="Window" Name="Alert" IgnoreMouse="1" Visible="1"/>
            <Control Class="EditBox" Name="Input" Text="88" LAnchorOffset="6" RAnchorPoint="1" RAnchorOffset="-21"
                     BAnchorPoint="1" DT_RIGHT="1"/>
        </Form></Forms>"#;

    fn cash(tree: &WindowTree, id: WindowId) -> &crate::tree::CashData {
        tree.get(id).unwrap().cash.as_ref().unwrap()
    }

    fn counts(tree: &WindowTree, id: WindowId) -> Vec<&str> {
        cash(tree, id).parts.iter().map(|p| tree.get(p.input).unwrap().text.as_str()).collect()
    }

    fn changes(tree: &mut WindowTree) -> Vec<(i64, i64)> {
        let events = tree.take_events();
        assert!(events.iter().all(|e| !e.name.starts_with("EditBox")));
        let args = events.into_iter().filter(|e| e.name == "AmountChanged").map(|e| e.args);
        args.map(|a| match a[..] {
            [EventArg::Int(new), EventArg::Int(old)] => (new, old),
            _ => panic!("{a:?}"),
        })
        .collect()
    }

    fn credits() -> Vec<CashDenomination> {
        [(1_000_000, 9999), (10_000, 99), (100, 99), (1, 99)]
            .map(|(rate, cap)| CashDenomination { rate, cap, sprite: format!("coin{rate}") })
            .to_vec()
    }

    #[test]
    fn a_box_for_each_denomination() {
        let doc = FormDoc::parse(FORMS).unwrap();
        let mut res = UiResources::empty();
        let mut tree = WindowTree::default();
        let form = tree.create_form(&doc.forms[0], Parent::Default, None, &res);
        let id = tree.find_child(form, "C").unwrap();
        assert!(tree.set_cash_denominations(id, &doc.forms[1], &credits(), &res).is_empty());
        tree.get_mut(id).unwrap().cash.as_mut().unwrap().slots[0].amount = 2_030_405;
        tree.show_cash_input(id, &mut res);
        assert_eq!(counts(&tree, id), ["2", "3", "4", "5"]);
        let parts = cash(&tree, id).parts.clone();
        // Side by side, the last at the right edge.
        let last = tree.get(parts[3].form).unwrap();
        assert_eq!((last.anchor_points, last.anchor_offsets[2]), ([1.0, 0.0, 1.0, 0.0], 0.0));
        assert_eq!(tree.get(parts[2].form).unwrap().anchor_offsets[2], last.anchor_offsets[0]);
        // Its parts are not found by their names.
        let icon = tree.find_child(form, "Icon").unwrap();
        assert_eq!(tree.get(icon).unwrap().parent(), Some(form));
        assert_eq!(tree.find_window(form, "Input"), None);

        // The largest has the focus first, and Tab goes on.
        tree.set_focus(Some(id));
        assert_eq!(tree.focus(), Some(parts[0].input));
        assert!(tree.edit_focused());
        assert!(changes(&mut tree).is_empty());
        tree.text_input("1x0");
        assert_eq!(changes(&mut tree), [(210_030_405, 2_030_405)]);
        tree.key_down(Key::Tab);
        tree.text_input("7");
        assert_eq!((counts(&tree, id), cash(&tree, id).slots[0].amount), (vec!["210", "7", "4", "5"], 210_070_405));
        // No more than the denomination takes.
        tree.text_input("77");
        assert_eq!(counts(&tree, id)[1], "99");
        // An emptied box is nothing, and shows it when it is left.
        tree.take_events();
        tree.key_down(Key::Backspace);
        tree.key_down(Key::Backspace);
        assert_eq!(changes(&mut tree), [(210_090_405, 210_990_405), (210_000_405, 210_090_405)]);
        assert_eq!(counts(&tree, id)[1], "");
        tree.key_down(Key::Escape);
        assert_eq!((counts(&tree, id)[1], tree.focus()), ("0", None));
        // A zero gives way to what is typed behind it.
        tree.set_focus(Some(parts[1].input));
        tree.text_input("12");
        assert_eq!(counts(&tree, id)[1], "12");

        // Up to the limit.
        tree.get_mut(id).unwrap().cash.as_mut().unwrap().slots[0].limit = 5_000_000;
        tree.text_input("3");
        assert_eq!(counts(&tree, id), ["5", "0", "0", "0"]);

        // Another currency makes the row again.
        let one = [CashDenomination { rate: 1, cap: 500, sprite: String::new() }];
        assert!(!tree.set_cash_denominations(id, &doc.forms[1], &one, &res).is_empty());
        assert_eq!((cash(&tree, id).parts.len(), tree.focus()), (1, None));
    }
}
