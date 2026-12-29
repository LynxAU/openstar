//! Asking the server who a character is and what a realm is called, for those the client only has an identity of, and the
//! names it gave (`world + 0x67e8`).
//!
//! - `FUN_1403f82f0(world, kind, character, callback)` gives a character's name, and with a callback asks for one the client
//!   lacks with 0x0597 CharacterNameLookupRequest ([`Units::name_or_ask`]), unless a lookup of the character is out
//!   (`+0x6808`). The guild logs ask as kind 8 ([`crate::guild_roster`]), a mail's sender as 0 ([`crate::mail`]) and the PvP
//!   kill feed as 10 ([`crate::pvp_match`]); the loot rolls ask for none ([`Units::character_name`]). 0x0598
//!   CharacterNameLookupRecord (`FUN_1403f3b50`) and 0x0599 keep the name unless there is one (`FUN_1403f8590`) and tell
//!   those who wait. A character without a name is asked for again by the next who wants it.
//! - `FUN_1403f8660(world, kind, character, callback)` sends 0x0597 for all there is to know of a character, kept apart
//!   (`+0x6810`); 0x0599 CharacterNameLookupResponse (`FUN_1403f3d30`) goes to whoever waits. The friendship manager asks
//!   for each entry it adds and for one that came on line or went (`FUN_1405e2a30`, [`crate::friendship`]).
//! - `FUN_1403f87b0(world, realm, callback)` sends 0x059C RealmNameLookupRequest for a realm the client has no name of; 0x059D
//!   RealmNameLookupResponse (`FUN_1403f3e60`) goes to whoever waits: a friend entry, an account friend's character
//!   (`FUN_1405e2c10`), and `Unit:RequestRealmName` ([`Units::request_unit_realm_name`]), whose callback `FUN_140661fa0` fires
//!   `PlayerRealmName(unit, strRealmName)`.
//!
//! What is asked for while the world loads is sent once the player is in it (`FUN_1403f8940`, after 0x00F2; here with
//! 0x0061).
//!
//! A friend's lookup has a kind, 2 for a friend (and rival), 3 for a rival and 1 for any other entry (`FUN_1405dfe00`,
//! `FUN_1405e0080`), and is not sent again while one of the same kind is out; 0x0599 is for all kinds, 0x0598 for the kinds
//! 0, 1, 5 and 8 (the mask 0x123). A realm's name is kept once it is known and tells whoever asks at once; realm 0 has none,
//! and a realm is not asked for again while an answer is out.
//!
//! **PROVISIONAL**: that a name is not asked for while a friend's lookup of the character is out, which gives the name too.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use openstar_wire::{
    AnyMessage, CharacterIdentity, CharacterInfoReply, CharacterInfoRequest, ChatCharacterIdentity, ItemCharacterIdentity,
    RealmNameLookupRequest,
};

use crate::ui_event::EventArg;
use crate::unit::{ClientRequest, Units};

/// A character: realm and character id.
pub(crate) type CharacterKey = (u16, u64);

/// The kinds 0x0598 answers (`FUN_1403f3b50`: below 9 and in the mask 0x123).
const NAME_ONLY_KINDS: [u8; 4] = [0, 1, 5, 8];

/// The unit kinds of `Unit:RequestRealmName`: a player, and kind 23, which has a player's identity.
const REALM_UNIT_KINDS: [u32; 2] = [0x14, 0x17];

/// What was asked for.
#[derive(Debug, Default)]
pub(crate) struct NameLookups {
    /// `world + 0x67e8`: the characters' names the server gave.
    names: HashMap<CharacterKey, String>,
    /// `+0x6808`: the characters whose name was asked for.
    names_asked: BTreeSet<CharacterKey>,
    /// `+0x6810`: the characters an answer is out for, with the lookup's kind.
    characters: BTreeSet<(CharacterKey, u8)>,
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

    /// The name of a character, if the client has it (`FUN_1403f82f0` with no callback, so it asks for none).
    pub(crate) fn character_name(&self, who: &CharacterIdentity) -> Option<String> {
        self.known_name((who.realm_id, who.character_id))
    }

    /// The name of a character by realm and id: of the unit in sight, else as the server last gave it.
    pub(crate) fn known_name(&self, who: CharacterKey) -> Option<String> {
        let seen = self.unit_of_character(who).and_then(|id| self.get(id).map(|u| u.name.clone()));
        seen.filter(|n| !n.is_empty()).or_else(|| self.name_given(who))
    }

    /// The name the server gave a character.
    pub(crate) fn name_given(&self, who: CharacterKey) -> Option<String> {
        self.name_lookups.borrow().names.get(&who).cloned()
    }

    /// `FUN_1403f82f0` with a callback: the name of a character, asked for as `kind` when the client has none and no lookup
    /// of the character is out. The answer goes to [`Units::name_answered`].
    pub(crate) fn name_or_ask(&self, who: CharacterKey, kind: u8) -> Option<String> {
        let name = self.known_name(who);
        if name.is_none() {
            let ask = {
                let mut l = self.name_lookups.borrow_mut();
                l.names_asked.insert(who) && !l.characters.iter().any(|(c, _)| *c == who)
            };
            if ask {
                let character = ChatCharacterIdentity { realm_id: who.0, character_id: who.1 };
                self.send_lookup(ClientRequest::CharacterInfo(CharacterInfoRequest { kind, character }));
            }
        }
        name
    }

    /// `FUN_1403f3b50`: a lookup's answer, with a name or without. The name is kept, and the guild logs, the mails and the
    /// kill that wait for it go on.
    fn name_answered(&self, result: u8, who: CharacterKey, name: &[u16]) {
        // The field is 32 units long with a terminator.
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        let name = (result == 0).then(|| String::from_utf16_lossy(&name[..end]));
        {
            let mut l = self.name_lookups.borrow_mut();
            l.names_asked.remove(&who);
            if let Some(name) = name.as_ref().filter(|_| who.0 != 0 && who.1 != 0) {
                l.names.entry(who).or_insert_with(|| name.clone());
            }
        }
        self.guild_name_answered(who);
        self.mail_sender_named(who);
        self.pvp_kill_name(who, name);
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

    /// Applies `msg` if it answers a lookup; returns whether it was one.
    pub(crate) fn apply_name_lookup(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::CharacterNameReply(m) => {
                let who = (m.character.realm_id, m.character.character_id);
                let answered = {
                    let mut l = self.name_lookups.borrow_mut();
                    let before = l.characters.len();
                    l.characters.retain(|(c, kind)| *c != who || !NAME_ONLY_KINDS.contains(kind));
                    l.characters.len() != before
                };
                self.name_answered(m.result, who, &m.name);
                if answered {
                    let (character, name) = (m.character.clone(), m.name.clone());
                    self.friend_info(who, &CharacterInfoReply { result: m.result, character, name, ..Default::default() });
                }
                true
            }
            AnyMessage::CharacterInfoReply(m) => {
                let who = (m.character.realm_id, m.character.character_id);
                self.name_lookups.borrow_mut().characters.retain(|(c, _)| *c != who);
                self.name_answered(m.result, who, &m.name);
                self.friend_info(who, m);
                true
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
