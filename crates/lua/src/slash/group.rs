//! The group's commands of `FUN_14063ae00`, on the primary group (`crate::group`).

use std::rc::Rc;

use mlua::Lua;

use super::{clamped_number, Named};
use crate::unit::Units;
use crate::who::words;

/// `/invite`, `/i` (`FUN_14063bbe0`) and `/join` (`FUN_14063bdc0`): the character named, else the player who is the target.
fn named_or_target(u: &Units, rest: &str, ask: fn(&Units, &str, &str)) {
    let to = Named::new(rest);
    if to.name.is_empty() {
        let target = u.get(u.player_target()).filter(|t| t.kind == openstar_rules::unit::kind::PLAYER);
        let name = target.map(|t| t.name.clone());
        if let Some(name) = name {
            ask(u, &name, &to.realm);
        }
    } else {
        ask(u, &to.name, &to.realm);
    }
}

pub(super) fn invite(_: &Lua, u: &Rc<Units>, rest: &str) {
    named_or_target(u, rest, Units::group_invite);
}

pub(super) fn join(_: &Lua, u: &Rc<Units>, rest: &str) {
    named_or_target(u, rest, Units::group_join);
}

/// `FUN_14063ce90`.
pub(super) fn kick(_: &Lua, u: &Rc<Units>, rest: &str) {
    u.group_kick(u.group_member_named(&Named::new(rest).name));
}

/// `FUN_14063bfa0`.
pub(super) fn promote(_: &Lua, u: &Rc<Units>, rest: &str) {
    u.group_promote(u.group_member_named(&Named::new(rest).name));
}

/// `/pset...`: a flag of the member named, set with anything after the name and cleared without.
pub(super) fn set_flag<const MASK: u32>(_: &Lua, u: &Rc<Units>, rest: &str) {
    let who = Named::new(rest);
    u.set_group_member_flag(u.group_member_named(&who.name), !who.rest.is_empty(), MASK);
}

/// `/psetready` (`FUN_14063c240`): ready with any word, not without.
pub(super) fn set_ready(_: &Lua, u: &Rc<Units>, rest: &str) {
    u.group_set_ready(!words(rest).is_empty());
}

/// `/SetMarker` (`FUN_14063cc10`): the marker of that number on the target.
pub(super) fn set_marker(_: &Lua, u: &Rc<Units>, rest: &str) {
    let marker = words(rest).first().map_or(0, |w| clamped_number(w));
    if marker != 0 {
        u.set_target_marker(marker as u32, u.player_target());
    }
}

/// `/votekick` (`FUN_14063d070`): the member named, else the one who is the target.
pub(super) fn vote_kick(_: &Lua, u: &Rc<Units>, rest: &str) {
    let name = Named::new(rest).name;
    let member = if name.is_empty() {
        let target = u.target_character().filter(|&(realm, id)| realm != 0 && id != 0);
        target.and_then(|who| u.groups().primary_index(who)).map_or(0, |n| n + 1)
    } else {
        u.group_member_named(&name)
    };
    if member != 0 {
        u.initiate_vote_to_kick(member);
    }
}
