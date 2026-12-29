//! The friends' commands (`FUN_1405ddf70`) and the housing neighbors' (`FUN_1404b49a0`).

use std::rc::Rc;

use mlua::Lua;
use openstar_wire::{
    AnswerNeighborInvite, CharacterIdentity, EvictHousingNeighbor, FriendshipAccountInviteRespond, FriendshipAccountRemove,
    FriendshipRemoveByIdentity, FriendshipRemoveByName, FriendshipSetLock, InviteHousingNeighbor, ItemCharacterIdentity,
    SetNeighborPermission, SetResidencePrivacy, WString,
};

use super::{nothing, number, text, Command, Named};
use crate::friendship::{add_by_identity, add_by_name, set_note_by_name};
use crate::unit::{ClientRequest, Units};

/// `FriendshipLib.CharacterFriendshipType_*`.
const FRIEND: u32 = 0;
const IGNORE: u32 = 1;
const RIVAL: u32 = 3;
const ACCOUNT: u32 = 8;
/// `FriendshipResult` for nobody named and no target.
const FRIEND_NOT_FOUND: i64 = 0;
/// `HousingResult` for the same.
const NEIGHBOR_NOT_FOUND: i64 = 3;
/// `character_flags` bit 1: friend invites are refused (`FriendshipLib.IsLocked`).
const LOCKED: u32 = 2;

pub(super) const FRIENDS: [Command; 20] = [
    text(0x59d75, add::<FRIEND>),       // friend, 0x1405e32e0
    text(0x59d76, remove::<FRIEND>),    // unfriend, 0x1405e32f0
    text(0x59d79, add::<IGNORE>),       // ignore, 0x1405e3300
    text(0x59d7a, remove::<IGNORE>),    // unignore, 0x1405e3310
    text(0x59d7b, add::<RIVAL>),        // rival, 0x1405e3320
    text(0x59d7c, remove::<RIVAL>),     // unrival, 0x1405e3330
    text(0x59d7d, answer_invite::<0>),  // friendAccept, FUN_1405e3340
    text(0x59d7e, answer_invite::<2>),  // friendDecline, FUN_1405e3640
    text(0x5a788, answer_invite::<1>),  // friendAcceptOneWay, FUN_1405e34c0
    text(0x5a78a, answer_invite::<3>),  // friendDeclineIgnore, FUN_1405e37c0
    text(0x5b630, note),                // friendNote
    text(0x5b67a, block),               // friendBlock
    text(0x6c192, add::<ACCOUNT>),      // friendAccount, 0x1405e3a60
    text(0x6dbe1, answer_account_invite::<true>), // friendAccountInviteAccept, FUN_1405e3a70
    text(0x6dbe2, answer_account_invite::<false>), // friendAccountInviteDecline, FUN_1405e3c10
    text(0x6c193, remove_account),      // unfriendAccount
    text(0x6c196, nothing),             // friendAccountNote
    text(0x6c197, nothing),             // friendAccountDisplayName
    text(0x86a42, |lua, u, rest| u.toggle_presence(lua, false, rest)), // afk, FUN_1405e3f40
    text(0x86a45, |lua, u, rest| u.toggle_presence(lua, true, rest)), // dnd, FUN_1405e3fa0
];

pub(super) const NEIGHBORS: [Command; 7] = [
    // neighbor, FUN_1404b9db0
    text(0x59d77, |_, u, rest| {
        neighbor(u, rest, |character, name| {
            ClientRequest::InviteHousingNeighbor(InviteHousingNeighbor { character, name })
        })
    }),
    // neighborEvict, FUN_1404b9f10
    text(0x59d78, |_, u, rest| {
        neighbor(u, rest, |character, name| ClientRequest::EvictHousingNeighbor(EvictHousingNeighbor { character, name }))
    }),
    text(0x62426, answer_neighbor::<true>),  // neighborAccept, FUN_1404ba070
    text(0x62427, answer_neighbor::<false>), // neighborDecline, FUN_1404ba0a0
    text(0x627fb, neighbor_permission),      // neighborPermission
    text(0x640b7, set_privacy::<3>),         // housePrivate, FUN_1404ba1a0
    text(0x640bd, set_privacy::<0>),         // housePublic, FUN_1404ba1d0
];

/// `FUN_1405e3030`: the character named, with the rest of the line as the note, else the target.
fn add<const KIND: u32>(lua: &Lua, u: &Rc<Units>, rest: &str) {
    let who = Named::new(rest);
    if !who.name.is_empty() {
        add_by_name(lua, u, KIND, &who.name, &who.realm, &who.rest);
        return;
    }
    match u.target_character() {
        Some((realm_id, character_id)) => {
            add_by_identity(lua, u, ItemCharacterIdentity { realm_id, character_id }, KIND, "")
        }
        None => u.fire_nameless("FriendshipResult", FRIEND_NOT_FOUND),
    }
}

/// `FUN_1405e3190`: the character named (0x03C2), else the target (0x03C1).
fn remove<const KIND: u32>(_: &Lua, u: &Rc<Units>, rest: &str) {
    let who = Named::new(rest);
    let friendship_type = KIND as u8;
    if !who.name.is_empty() {
        u.push_request(ClientRequest::FriendshipRemoveByName(FriendshipRemoveByName {
            character_name: who.name.as_str().into(),
            realm_name: who.realm.as_str().into(),
            friendship_type,
        }));
    } else if let Some((realm_id, character_id)) = u.target_character() {
        let target = ItemCharacterIdentity { realm_id, character_id };
        u.push_request(ClientRequest::FriendshipRemove(FriendshipRemoveByIdentity { target, friendship_type }));
    }
}

/// The invite of that `nId` (`FriendshipLib.GetInviteList`), answered with a `FriendshipLib.FriendshipResponse_*`.
fn answer_invite<const RESPONSE: u32>(_: &Lua, u: &Rc<Units>, rest: &str) {
    u.answer_friend_invite(number(rest) as u32, RESPONSE);
}

/// `FUN_1405e3940`.
fn note(lua: &Lua, u: &Rc<Units>, rest: &str) {
    let who = Named::new(rest);
    if !who.name.is_empty() {
        set_note_by_name(lua, u, &who.name, &who.realm, &who.rest);
    }
}

/// `FUN_1405e39e0`: "on" or "off", else the other of what is set.
fn block(_: &Lua, u: &Rc<Units>, rest: &str) {
    let locked = u.on_or_off(rest).unwrap_or(u.character_flags() & LOCKED == 0);
    u.push_request(ClientRequest::FriendshipSetLock(FriendshipSetLock { locked }));
}

/// The number goes out as the invite's id on the server, where `FriendshipLib.AccountInviteRespond` looks one up.
fn answer_account_invite<const ACCEPT: bool>(_: &Lua, u: &Rc<Units>, rest: &str) {
    let id = number(rest);
    if id != 0 {
        let m = FriendshipAccountInviteRespond { invite_uuid: i64::from(id) as u64, accept: ACCEPT };
        u.push_request(ClientRequest::FriendshipAccountInviteRespond(m));
    }
}

/// `FUN_1405e3db0`: as [`answer_account_invite`] an id of the server's.
fn remove_account(_: &Lua, u: &Rc<Units>, rest: &str) {
    let id = number(rest);
    if id != 0 {
        let m = FriendshipAccountRemove { friend_uuid: i64::from(id) as u64 };
        u.push_request(ClientRequest::FriendshipAccountRemove(m));
    }
}

/// The character named, else the target. The realm of a name is not sent.
fn neighbor(u: &Units, rest: &str, request: fn(CharacterIdentity, WString) -> ClientRequest) {
    let name = Named::new(rest).name;
    if !name.is_empty() {
        u.push_request(request(CharacterIdentity::default(), name.as_str().into()));
        return;
    }
    match u.target_character() {
        Some((realm_id, character_id)) => {
            u.push_request(request(CharacterIdentity { realm_id, character_id }, WString::default()))
        }
        None => u.fire_nameless("HousingResult", NEIGHBOR_NOT_FOUND),
    }
}

fn answer_neighbor<const ACCEPT: bool>(_: &Lua, u: &Rc<Units>, _: &str) {
    u.push_request(ClientRequest::AnswerNeighborInvite(AnswerNeighborInvite { accept: ACCEPT }));
}

/// `FUN_1404ba0d0`: a name and a number, which goes out as it is.
fn neighbor_permission(_: &Lua, u: &Rc<Units>, rest: &str) {
    let who = Named::new(rest);
    if !who.name.is_empty() && !who.rest.is_empty() {
        u.push_request(ClientRequest::SetNeighborPermission(SetNeighborPermission {
            character: CharacterIdentity::default(),
            name: who.name.as_str().into(),
            permission: number(&who.rest) as u32,
        }));
    }
}

fn set_privacy<const LEVEL: u32>(_: &Lua, u: &Rc<Units>, _: &str) {
    u.push_request(ClientRequest::SetResidencePrivacy(SetResidencePrivacy { privacy_level: LEVEL }));
}
