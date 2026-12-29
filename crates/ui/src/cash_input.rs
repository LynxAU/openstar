//! `CashInput`, the box an amount of money is typed in (the mail's and the marketplace's prices).
//!
//! It is drawn as a `CashWindow` is, from the same [`CashData`](crate::tree::CashData), and has the focus as an edit box
//! does. What the player changes raises `AmountChanged`, which the stock forms bind; a script's `SetAmount` does not, as
//! the stock handlers call after one what the event would.
//!
//! **PROVISIONAL**: the class (its natives at `0x140c5e920`) is not read. Here a digit is written behind the amount in its
//! smallest coin and Backspace takes one away, Delete all of them, so `10000` is one gold; whether the client has a place
//! for each coin is not known, nor is anything drawn for the focus.

use crate::input::Key;
use crate::tree::{Window, WindowId, WindowTree};

impl Window {
    /// Whether the window is a `CashInput` the player may type in (`AllowEditing`).
    pub fn is_cash_input(&self) -> bool {
        self.cash.as_ref().is_some_and(|c| c.editable)
    }

    /// Whether typing goes to the window while it has the focus.
    pub(crate) fn takes_text(&self) -> bool {
        self.edit.is_some() || self.is_cash_input()
    }
}

impl WindowTree {
    /// Gives the amount `id` holds to `f`, holds what comes to its limit and tells of a change.
    fn change_cash(&mut self, id: WindowId, f: impl FnOnce(u64) -> u64) {
        let Some(slot) = self.get_mut(id).and_then(|w| w.cash.as_mut()).map(|c| &mut c.slots[0]) else { return };
        let amount = f(slot.amount).min(slot.limit);
        if std::mem::replace(&mut slot.amount, amount) != amount {
            self.push_event("AmountChanged", id, Vec::new());
        }
    }

    /// Typed text for the focused `CashInput` `id`: its digits. An amount as large as a signed number goes no further.
    pub(crate) fn cash_text(&mut self, id: WindowId, s: &str) {
        for digit in s.chars().filter_map(|c| c.to_digit(10)) {
            self.change_cash(id, |amount| {
                let more = amount.checked_mul(10).and_then(|a| a.checked_add(digit.into()));
                more.filter(|&a| a <= i64::MAX as u64).unwrap_or(amount)
            });
        }
    }

    /// A key for the focused `CashInput` `id`, which takes them all but Tab.
    pub(crate) fn cash_key(&mut self, id: WindowId, key: Key) -> bool {
        match key {
            Key::Backspace => self.change_cash(id, |amount| amount / 10),
            Key::Delete => self.change_cash(id, |_| 0),
            Key::Enter | Key::Escape => self.set_focus(None),
            Key::Tab => return false,
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::form::FormDoc;
    use crate::input::Key;
    use crate::resources::UiResources;
    use crate::tree::{Parent, WindowTree};

    #[test]
    fn digits_write_the_amount() {
        let xml = r#"<Forms><Form Class="Window" Name="F" RAnchorOffset="100" BAnchorOffset="40">
            <Control Class="CashInput" Name="C" RAnchorOffset="100" BAnchorOffset="20" AllowEditing="1"/>
            <Control Class="CashWindow" Name="W" TAnchorOffset="20" RAnchorOffset="100" BAnchorOffset="40"/>
        </Form></Forms>"#;
        let doc = FormDoc::parse(xml).unwrap();
        let mut tree = WindowTree::default();
        let form = tree.create_form(&doc.forms[0], Parent::Default, None, &UiResources::empty());
        let (input, window) = (tree.find_child(form, "C").unwrap(), tree.find_child(form, "W").unwrap());
        let amount = |t: &WindowTree| t.get(input).unwrap().cash.as_ref().unwrap().slots[0].amount;
        let changes = |t: &mut WindowTree| t.take_events().iter().filter(|e| e.name == "AmountChanged").count();

        tree.set_focus(Some(window));
        assert!(!tree.edit_focused());
        tree.set_focus(Some(input));
        assert!(tree.edit_focused());
        tree.text_input("12a5");
        assert_eq!((amount(&tree), changes(&mut tree)), (125, 3));
        tree.key_down(Key::Backspace);
        assert_eq!((amount(&tree), changes(&mut tree)), (12, 1));

        // Up to the limit, and not past what a number holds.
        tree.get_mut(input).unwrap().cash.as_mut().unwrap().slots[0].limit = 100;
        tree.text_input("9");
        assert_eq!((amount(&tree), changes(&mut tree)), (100, 1));
        tree.get_mut(input).unwrap().cash.as_mut().unwrap().slots[0].limit = u64::MAX;
        tree.text_input(&"9".repeat(40));
        assert!(amount(&tree) <= i64::MAX as u64);
        tree.key_down(Key::Delete);
        assert_eq!(amount(&tree), 0);
        tree.key_down(Key::Escape);
        assert_eq!(tree.focus(), None);
    }
}
