//! The suggested friends of the friendship manager (`world + 0x6aa8`, [`crate::friendship`]): players the player did
//! something with, for the friends list's last tab.
//!
//! `FUN_1405e2530(mgr, character, name, .., class, path, level)` adds one, oldest first, with an `nId` of the counter all the
//! manager's lists share, and fires `FriendshipSuggestedAdd(nId)`; one suggested already takes the new name, class, path and
//! level and fires `FriendshipSuggestedUpdate(nId)`. A character with an entry of any type is not suggested, nor one without a
//! realm or an id. Past `GameFormula` 0x345's `dataint0` of them (50) the oldest goes, with `FriendshipSuggestedRemove(nId)`.
//! Who calls it:
//! - `FUN_1406027e0` (0x0450 GroupMemberRemoved), for the member that left the primary group, and `FUN_140602ae0` (0x042D
//!   GroupLeft), for every other member of the primary group the player leaves, if they are of the player's realm
//!   (`DAT_140c635f0 + 0x1680`); before `Group_Remove` and `Group_Left` fire;
//! - `FUN_1403a6fa0` (0x0196 P2PTradeResult), for the other trader once a trade went through (result 11). **Not called yet**:
//!   trades between players are not built; [`Units::suggest_unit`] is for them.
//!
//! `FUN_1405e28c0` drops a suggestion with `FriendshipSuggestedRemove(nId)`: for a character an entry of any type is added for
//! (`FUN_1405dfe00`, 0x03B5) and one whose entry becomes a friend, a friend and rival or an ignored one (`FUN_1405e0080`,
//! 0x03CB). They last as long as the manager; nothing saves them.
//!
//! **PROVISIONAL**: the keys of a suggestion's table (`FUN_1405dbaa0`, not read) are those the stock FriendsList and
//! ContextMenuPlayer read, named as a friend's are.

use openstar_wire::ItemCharacterIdentity;

use crate::friendship::{Friendships, TYPE_FRIEND, TYPE_FRIEND_RIVAL, TYPE_IGNORE};
use crate::ui_event::EventArg;
use crate::unit::Units;

/// The `GameFormula` row of how many there can be, and the number without it.
const MAX_FORMULA: u32 = 0x345;
const MAX: u32 = 50;

/// A suggested friend (`0xe0` bytes).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Suggestion {
    /// `+0x00`: the client's id (`nId`).
    pub id: u32,
    /// `+0xb0`.
    pub character: ItemCharacterIdentity,
    /// `+0x04`.
    pub name: String,
    /// `+0xc0`, `+0xc4`, `+0xc8`.
    pub class_id: u32,
    pub path_id: u32,
    pub level: u32,
}

impl Suggestion {
    /// `FUN_1405dbaa0`'s table.
    pub fn fields(&self) -> Vec<(&'static str, EventArg)> {
        vec![
            ("nId", EventArg::Int(self.id.into())),
            ("strCharacterName", EventArg::Str(self.name.clone())),
            ("nClassId", EventArg::Int(self.class_id.into())),
            ("nPathId", EventArg::Int(self.path_id.into())),
            ("nLevel", EventArg::Int(self.level.into())),
        ]
    }
}

impl Friendships {
    /// `FUN_1405e29a0`: the suggestion with that `nId`.
    pub fn suggestion(&self, id: u32) -> Option<&Suggestion> {
        self.suggested.iter().find(|s| s.id == id)
    }
}

impl Units {
    /// `FUN_1405e2530`: suggests a character; `s.id` is of no account.
    pub(crate) fn suggest_friend(&self, s: Suggestion) {
        if s.character.realm_id == 0 || s.character.character_id == 0 {
            return;
        }
        let max = self.formulas().int(MAX_FORMULA, 0, MAX) as usize;
        let mut f = self.friendships.borrow_mut();
        if f.friends.iter().any(|e| e.character == s.character) {
            return;
        }
        let known = f.suggested.iter_mut().find(|k| k.character == s.character).map(|k| {
            *k = Suggestion { id: k.id, ..s.clone() };
            k.id
        });
        match known {
            Some(id) => self.fire("FriendshipSuggestedUpdate", vec![EventArg::Int(id.into())]),
            None => {
                let id = f.next_id();
                f.suggested.push(Suggestion { id, ..s });
                self.fire("FriendshipSuggestedAdd", vec![EventArg::Int(id.into())]);
            }
        }
        if f.suggested.len() > max {
            let oldest = f.suggested.remove(0);
            self.fire("FriendshipSuggestedRemove", vec![EventArg::Int(oldest.id.into())]);
        }
    }

    /// Suggests a player's unit, as a trade that went through does (`FUN_1403a6fa0`).
    pub fn suggest_unit(&self, unit: u32) {
        let Some(u) = self.get(unit) else { return };
        let Some((realm_id, character_id)) = u.character else { return };
        let (character, name) = (ItemCharacterIdentity { realm_id, character_id }, u.name.clone());
        let (class_id, path_id, level) = (u.class_id, u.path, u.level);
        self.suggest_friend(Suggestion { id: 0, character, name, class_id, path_id, level });
    }

    /// `FUN_1405e28c0`: the character is suggested no more.
    pub(crate) fn unsuggest(&self, f: &mut Friendships, who: &ItemCharacterIdentity) {
        if let Some(at) = f.suggested.iter().position(|s| s.character == *who) {
            let s = f.suggested.remove(at);
            self.fire("FriendshipSuggestedRemove", vec![EventArg::Int(s.id.into())]);
        }
    }
}

/// Whether an entry that takes this type ends its character's suggestion (`FUN_1405e0080`).
pub(crate) fn ends_suggestion(kind: u32) -> bool {
    matches!(kind, TYPE_FRIEND | TYPE_FRIEND_RIVAL | TYPE_IGNORE)
}
