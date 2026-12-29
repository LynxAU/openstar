//! The chat manager's own commands (`FUN_1404050c0`): joining channels and looking after them.

use std::rc::Rc;

use mlua::Lua;
use openstar_wire::{
    ChatChannelId, ChatChannelJoinRequest, ChatChannelKick, ChatChannelLeave, ChatChannelPassOwner,
    ChatChannelRequestMembers, ChatChannelSetModerator, ChatChannelSetMute, ChatChannelSetPassword,
};

use super::{text, Command, Named};
use crate::chat::{CHARACTER_NAME, CUSTOM};
use crate::chat_text::COMMAND_CHANNEL;
use crate::ui_event::EventArg;
use crate::unit::{ClientRequest, Units};
use crate::who::words;

pub(super) const COMMANDS: [Command; 10] = [
    text(0x34b47, join),                                     // chjoin
    text(0x34b4c, leave),                                    // chleave
    text(0x34b4d, list),                                     // chlist
    text(0x34b57, set_password),                             // chpassword
    text(0x34b6c, pass_owner),                               // chowner
    text(0x34b6b, kick),                                     // chkick
    text(0x34b74, mute),                                     // chmute
    text(0x34b79, moderate),                                 // chmoderate
    text(0x35404, mute_channel),                             // chmutechannel
    text(crate::who::WHO_COMMAND, |_, u, rest| u.who(rest)), // who, FUN_140409b60
];

/// `ChatSystemLib.ChatChannelResult_*` for a channel that is not there, and a name that is none.
const NO_CHANNEL: i64 = 1;
const BAD_NAME: i64 = 0x14;
/// "false".
const FALSE: u32 = 0x34ba6;

fn refuse(u: &Units, result: i64) {
    u.fire("ChatResult", vec![EventArg::ChatChannel(COMMAND_CHANNEL, 0), EventArg::Int(result)]);
}

/// `FUN_140404300`: the channel a command sends on, or a `ChatResult`.
fn channel(u: &Units, command: &str) -> Option<ChatChannelId> {
    let found = u.slash_commands().channel(command);
    if found.is_none() {
        refuse(u, NO_CHANNEL);
    }
    found.map(|(kind, id)| ChatChannelId { r#type: kind as u16, id })
}

/// The channel of the line's first word and the character's name after it (`FUN_1403e1170` type 0).
fn channel_and_name(lua: &Lua, u: &Units, rest: &str) -> Option<(ChatChannelId, Named)> {
    let who = Named::after_word(rest);
    let channel = channel(u, &who.first)?;
    if !crate::user_text::is_valid_text(lua, &who.name, CHARACTER_NAME) {
        refuse(u, BAD_NAME);
        return None;
    }
    Some((channel, who))
}

/// `FUN_140407530`: on, but for "false" and "0".
fn switch(u: &Units, word: &str) -> bool {
    !u.is_word(word, FALSE) && word != "0"
}

/// `FUN_140406040`: a custom channel by its name, with a password; a name alone may be the command of one of the
/// `ChatChannel.tbl` types ([`Units::channel_type_of`]) the player is not on.
fn join(_: &Lua, u: &Rc<Units>, rest: &str) {
    let words = words(rest);
    let Some(name) = words.first() else { return refuse(u, NO_CHANNEL) };
    let kind = if words.len() == 1 && u.slash_commands().channel(name).is_none() { u.channel_type_of(name) } else { CUSTOM };
    u.push_request(ClientRequest::ChatChannelJoin(ChatChannelJoinRequest {
        channel_type: kind as u16,
        channel_name: name.as_str().into(),
        password: words.get(1).map_or("", String::as_str).into(),
        options: 0,
    }));
}

/// `FUN_140406390`.
fn leave(_: &Lua, u: &Rc<Units>, rest: &str) {
    if let Some(channel) = channel(u, words(rest).first().map_or("", String::as_str)) {
        u.push_request(ClientRequest::ChatChannelLeave(ChatChannelLeave { channel }));
    }
}

/// `FUN_1404065f0`.
fn list(_: &Lua, u: &Rc<Units>, rest: &str) {
    if let Some(channel) = channel(u, words(rest).first().map_or("", String::as_str)) {
        u.push_request(ClientRequest::ChatChannelRequestMembers(ChatChannelRequestMembers { channel }));
    }
}

/// `FUN_140406850`: no password without a second word.
fn set_password(_: &Lua, u: &Rc<Units>, rest: &str) {
    let words = words(rest);
    if let Some(channel) = channel(u, words.first().map_or("", String::as_str)) {
        let password = words.get(1).map_or("", String::as_str).into();
        u.push_request(ClientRequest::ChatChannelSetPassword(ChatChannelSetPassword { channel, password }));
    }
}

/// `FUN_140406ca0`.
fn pass_owner(lua: &Lua, u: &Rc<Units>, rest: &str) {
    if let Some((channel, who)) = channel_and_name(lua, u, rest) {
        let target_name = who.name.as_str().into();
        u.push_request(ClientRequest::ChatChannelPassOwner(ChatChannelPassOwner { channel, target_name }));
    }
}

/// `FUN_140406ad0`.
fn kick(lua: &Lua, u: &Rc<Units>, rest: &str) {
    if let Some((channel, who)) = channel_and_name(lua, u, rest) {
        let target_name = who.name.as_str().into();
        u.push_request(ClientRequest::ChatChannelKick(ChatChannelKick { channel, target_name }));
    }
}

/// `FUN_140407090`.
fn mute(lua: &Lua, u: &Rc<Units>, rest: &str) {
    if let Some((channel, who)) = channel_and_name(lua, u, rest) {
        let (target_name, mute) = (who.name.as_str().into(), switch(u, &who.rest));
        u.push_request(ClientRequest::ChatChannelSetMute(ChatChannelSetMute { channel, target_name, mute }));
    }
}

/// `FUN_140406e70`.
fn moderate(lua: &Lua, u: &Rc<Units>, rest: &str) {
    if let Some((channel, who)) = channel_and_name(lua, u, rest) {
        let (target_name, moderator) = (who.name.as_str().into(), switch(u, &who.rest));
        u.push_request(ClientRequest::ChatChannelSetModerator(ChatChannelSetModerator { channel, target_name, moderator }));
    }
}

/// `FUN_1404072b0`: 0x01CE with nobody's name, for everyone.
fn mute_channel(_: &Lua, u: &Rc<Units>, rest: &str) {
    let words = words(rest);
    if let Some(channel) = channel(u, words.first().map_or("", String::as_str)) {
        let mute = words.get(1).is_none_or(|w| switch(u, w));
        u.push_request(ClientRequest::ChatChannelSetMute(ChatChannelSetMute { channel, target_name: "".into(), mute }));
    }
}
