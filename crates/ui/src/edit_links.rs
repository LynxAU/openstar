//! The links in an edit box's text (`EditBox:AddLink`, box `+0x4c8`): a stretch of the text that stands for something, as
//! an item in the chat's input, and goes as a whole.
//!
//! - `FUN_14010ed20` puts one in: its text goes in as typed text does (`FUN_14010ea70`) and the link lies over it.
//! - `FUN_14010ee40` keeps the caret out of them, after each edit and each move of it by the keys: a caret inside a link
//!   selects the whole of it, and a selection that starts or ends in one takes the whole of it in. An end right before a
//!   link counts as in it, so that Backspace on the character before a link takes the link too.
//! - `FUN_14010ef50` drops the links that lie whole in what an edit takes out; those behind it move with the text.

use crate::tree::{EditData, EventArg, WindowId, WindowTree};

/// A link over the characters `start..end` of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditLink {
    pub start: usize,
    pub end: usize,
    /// The host's own number for what the link stands for.
    pub id: u32,
}

impl EditData {
    /// `FUN_14010ee40`.
    pub(crate) fn keep_out_of_links(&mut self) {
        let around = |at: usize| self.links.iter().find(|l| l.start <= at && at < l.end).copied();
        let (from, to) = (self.cursor.min(self.anchor), self.cursor.max(self.anchor));
        if from == to {
            if let Some(l) = around(from).filter(|l| l.start != from) {
                (self.anchor, self.cursor) = (l.start, l.end);
            }
            return;
        }
        let (first, last) = (around(from).map_or(from, |l| l.start), around(to).map_or(to, |l| l.end));
        (self.anchor, self.cursor) = if self.cursor == to { (first, last) } else { (last, first) };
    }

    /// `FUN_14010ef50`: drops the links that lie whole in `from..to`.
    pub fn remove_links(&mut self, from: usize, to: usize) {
        self.links.retain(|l| from > l.start || to < l.end);
    }

    /// The characters `from..to` have become `len` others.
    pub(crate) fn links_after_edit(&mut self, from: usize, to: usize, len: usize) {
        self.remove_links(from, to);
        let moved = |at: usize| (at + len).saturating_sub(to - from);
        for l in self.links.iter_mut().filter(|l| l.end > from) {
            (l.start, l.end) = (moved(l.start), moved(l.end));
        }
    }
}

impl WindowTree {
    /// Puts `s` in the edit box `id` in place of what is selected (`FUN_14010ea70`), up to the text's greatest length, and
    /// tells of the change. Returns how many characters went in.
    pub fn insert_text(&mut self, id: WindowId, s: &str) -> usize {
        let Some(w) = self.get_mut(id) else { return 0 };
        let Some(e) = w.edit.as_mut() else { return 0 };
        let mut chars: Vec<char> = w.text.chars().collect();
        let (from, to) = (e.cursor.min(e.anchor).min(chars.len()), e.cursor.max(e.anchor).min(chars.len()));
        let room = e.max_len.map_or(usize::MAX, |m| m.saturating_sub(chars.len() - (to - from)));
        let new: Vec<char> = s.chars().filter(|c| !c.is_control() || (*c == '\n' && e.multi_line)).take(room).collect();
        let len = new.len();
        chars.splice(from..to, new);
        e.links_after_edit(from, to, len);
        e.cursor = from + len;
        e.anchor = e.cursor;
        e.keep_out_of_links();
        e.reveal_caret = true;
        e.recalled = None;
        let text: String = chars.into_iter().collect();
        if text != w.text {
            w.text = text.clone();
            self.edit_event("EditBoxChanged", id, vec![EventArg::Str(text)]);
        }
        len
    }

    /// `AddLink`: `text` at the character `at` of the edit box `id`, with the link `link` over it. False when the text did
    /// not go in whole; the client then lays the link over what is before it.
    pub fn add_edit_link(&mut self, id: WindowId, at: usize, text: &str, link: u32) -> bool {
        let Some(w) = self.get_mut(id) else { return false };
        let n = w.text.chars().count();
        let Some(e) = w.edit.as_mut().filter(|_| !text.is_empty()) else { return false };
        (e.cursor, e.anchor) = (at.min(n), at.min(n));
        e.keep_out_of_links();
        let len = self.insert_text(id, text);
        let whole = len == text.chars().count();
        if let Some(e) = self.get_mut(id).and_then(|w| w.edit.as_mut()).filter(|_| whole) {
            e.links.push(EditLink { start: e.cursor.saturating_sub(len), end: e.cursor, id: link });
        }
        whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::FormDoc;
    use crate::input::Key;
    use crate::resources::UiResources;
    use crate::tree::Parent;

    fn input() -> (WindowTree, WindowId) {
        let doc = FormDoc::parse(r#"<Forms><Form Class="EditBox" Name="E" RAnchorOffset="100" BAnchorOffset="20" MaxTextLength="30"/></Forms>"#).unwrap();
        let mut tree = WindowTree::default();
        let id = tree.create_form(&doc.forms[0], Parent::Default, None, &UiResources::empty());
        tree.set_focus(Some(id));
        (tree, id)
    }

    /// The text, the selection's anchor and caret, and the links.
    fn state(tree: &WindowTree, id: WindowId) -> (String, (usize, usize), Vec<(usize, usize, u32)>) {
        let w = tree.get(id).unwrap();
        let e = w.edit.as_ref().unwrap();
        (w.text.clone(), (e.anchor, e.cursor), e.links.iter().map(|l| (l.start, l.end, l.id)).collect())
    }

    #[test]
    fn a_link_moves_with_the_text() {
        let (mut tree, id) = input();
        tree.text_input("see ");
        assert!(tree.add_edit_link(id, 4, "[Sword]", 1));
        assert_eq!(state(&tree, id), ("see [Sword]".into(), (11, 11), vec![(4, 11, 1)]));
        assert_eq!(tree.take_events().iter().filter(|e| e.name == "EditBoxChanged").count(), 2);
        tree.text_input(" and ");
        tree.add_edit_link(id, 99, "[Axe]", 2);
        tree.key_down(Key::Home);
        tree.text_input("I ");
        assert_eq!(state(&tree, id), ("I see [Sword] and [Axe]".into(), (2, 2), vec![(6, 13, 1), (18, 23, 2)]));
        // No room for the whole of it: no link.
        assert!(!tree.add_edit_link(id, 99, "[Something]", 3));
        assert_eq!(state(&tree, id).2.len(), 2);
    }

    #[test]
    fn a_link_goes_as_a_whole() {
        let (mut tree, id) = input();
        tree.add_edit_link(id, 0, "[Sword]", 1);
        tree.text_input("!");
        // The caret passes over it.
        tree.key_down(Key::Left);
        assert_eq!(state(&tree, id).1, (7, 7));
        tree.key_down(Key::Left);
        assert_eq!(state(&tree, id).1, (0, 7));
        tree.key_down(Key::Left);
        assert_eq!(state(&tree, id).1, (0, 0));
        tree.key_down(Key::Right);
        assert_eq!(state(&tree, id).1, (0, 7));
        tree.key_down(Key::Right);
        assert_eq!(state(&tree, id).1, (7, 7));
        tree.key_down(Key::Backspace);
        assert_eq!(state(&tree, id), ("!".into(), (0, 0), vec![]));
        // One put into another takes its place.
        tree.add_edit_link(id, 0, "[Sword]", 1);
        tree.add_edit_link(id, 3, "[Axe]", 2);
        assert_eq!(state(&tree, id), ("[Axe]!".into(), (5, 5), vec![(0, 5, 2)]));
    }
}
