//! Asking the server who a character is and what a realm is called, for those the client only has an identity of.
//!
//! - `FUN_1403f8660(world, kind, character, callback)` sends 0x0597 CharacterNameLookupRequest for a character no earlier lookup
//!   waits for; 0x0599 CharacterNameLookupResponse (`FUN_1403f3d30`) goes to whoever waits. The friendship manager asks for
//!   each entry it adds and for one that came on line or went (`FUN_1405e2a30`, [`crate::friendship`]).
//! - `FUN_1403f87b0(world, realm, callback)` sends 0x059C RealmNameLookupRequest for a realm the client has no name of; 0x059D
//!   RealmNameLookupResponse (`FUN_1403f3e60`) goes to whoever waits: a friend entry, an account friend's character
//!   (`FUN_1405e2c10`), and `Unit:RequestRealmName` ([`Units::request_unit_realm_name`]), whose callback `FUN_140661fa0` fires
//!   `PlayerRealmName(unit, strRealmName)`.
//!
//! What is asked for while the world loads is sent once the player is in it (`FUN_1403f8940`, after 0x00F2; here with
//! 0x0061). The names the loot rolls keep (`world + 0x67e8`) are in [`crate::loot`].
//!
//! A character's lookup has a kind, 2 for a friend (and rival), 3 for a rival and 1 for any other entry (`FUN_1405dfe00`,
//! `FUN_1405e0080`), and is not sent again while one of the same kind is out; an answer is for all kinds. A realm's name is kept
//! once it is known and tells whoever asks at once; realm 0 has none, and a realm is not asked for again while an answer is out.

use std::collections::{BTreeMap, BTreeSet};

use openstar_wire::{AnyMessage, CharacterInfoRequest, ChatCharacterIdentity, ItemCharacterIdentity, RealmNameLookupRequest};

use crate::ui_event::EventArg;
use crate::unit::{ClientRequest, Units};

/// The unit kinds of `Unit:RequestRealmName`: a player, and kind 23, which has a player's identity.
const REALM_UNIT_KINDS: [u32; 2] = [0x14, 0x17];

/// What was asked for.
#[derive(Debug, Default)]
pub(crate) struct NameLookups {
    /// The characters an answer is out for, with the lookup's kind.
    characters: BTreeSet<((u16, u64), u8)>,
    /// The names of the realms.
    realms: BTreeMap<u16, String>,
    /// The realms an answer is out for, with the units whose script waits for it.
    realms_asked: BTreeMap<u16, Vec<u32>>,
    /// What waits for the world.
    queued: Vec<ClientRequest>,
}

impl Units {
    /// Sends a lookup, or keeps it until the player is in the world.
    fn send_lookup(&self, request: ClientRequest) {
        if self.in_world.get() {
            self.push_request(request);
        } else {
            self.name_lookups.borrow_mut().queued.push(request);
        }
    }

    /// The player is in the world: `FUN_1403f8940`.
    pub(crate) fn flush_name_lookups(&self) {
        let queued = std::mem::take(&mut self.name_lookups.borrow_mut().queued);
        queued.into_iter().for_each(|r| self.push_request(r));
    }

    /// `FUN_1403f8660`: asks what character `who` is, as `kind` (module docs).
    pub(crate) fn request_character_info(&self, who: &ItemCharacterIdentity, kind: u8) {
        if self.name_lookups.borrow_mut().characters.insert(((who.realm_id, who.character_id), kind)) {
            let character = ChatCharacterIdentity { realm_id: who.realm_id, character_id: who.character_id };
            self.send_lookup(ClientRequest::CharacterInfo(CharacterInfoRequest { kind, character }));
        }
    }

    /// `FUN_1403f87b0`: the name of a realm, asked for when the client has none.
    pub(crate) fn realm_name(&self, realm_id: u16) -> Option<String> {
        self.want_realm_name(realm_id, None)
    }

    fn want_realm_name(&self, realm_id: u16, unit: Option<u32>) -> Option<String> {
        if realm_id == 0 {
            return None;
        }
        let ask = {
            let mut l = self.name_lookups.borrow_mut();
            if let Some(name) = l.realms.get(&realm_id) {
                return Some(name.clone());
            }
            let ask = !l.realms_asked.contains_key(&realm_id);
            l.realms_asked.entry(realm_id).or_default().extend(unit);
            ask
        };
        if ask {
            self.send_lookup(ClientRequest::RealmName(RealmNameLookupRequest { realm_id }));
        }
        None
    }

    /// `Unit:RequestRealmName` (`FUN_140661f00`): `PlayerRealmName(unit, strRealmName)` for a player's unit, once its realm's
    /// name is known.
    pub fn request_unit_realm_name(&self, unit: u32) {
        let realm = self.get(unit).filter(|u| REALM_UNIT_KINDS.contains(&u.kind)).and_then(|u| u.character).map(|c| c.0);
        let Some(realm) = realm else { return };
        if let Some(name) = self.want_realm_name(realm, Some(unit)) {
            self.unit_realm_named(realm, &name, unit);
        }
    }

    /// `FUN_140661fa0`: the unit must still be there, and of the realm.
    fn unit_realm_named(&self, realm: u16, name: &str, unit: u32) {
        let there = self
            .get(unit)
            .is_some_and(|u| REALM_UNIT_KINDS.contains(&u.kind) && u.character.is_some_and(|c| c.0 == realm));
        if there {
            self.fire("PlayerRealmName", vec![EventArg::Unit(unit), EventArg::Str(name.to_string())]);
        }
    }

    /// Applies `msg` if it answers a lookup; returns whether it was one. The loot rolls take the names of 0x0599 too.
    pub(crate) fn apply_name_lookup(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::CharacterInfoReply(m) => {
                let who = (m.character.realm_id, m.character.character_id);
                self.name_lookups.borrow_mut().characters.retain(|(c, _)| *c != who);
                self.friend_info(who, m);
                false
            }
            AnyMessage::RealmNameLookupResponse(m) => {
                let name = m.realm_name.to_string_lossy();
                let waiting = {
                    let mut l = self.name_lookups.borrow_mut();
                    l.realms.insert(m.realm_id, name.clone());
                    l.realms_asked.remove(&m.realm_id).unwrap_or_default()
                };
                self.friend_realm_named(m.realm_id, &name);
                waiting.into_iter().for_each(|unit| self.unit_realm_named(m.realm_id, &name, unit));
                true
            }
            _ => false,
        }
    }
}
