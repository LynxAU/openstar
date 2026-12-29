//! What `FUN_14063ae00` registers, and `c` and `cc`.

use std::rc::Rc;

use mlua::{Lua, MultiValue};
use openstar_wire::{
    DuelForfeit, DuelInitiate, InitiatePTRCharacterCopyInWorld, InspectUnitRequest, RaidInfoRequest, RandomRollRequest,
    ResetInstancesSlashRequest, ServerConsoleCommand, SubmitSuggestion,
};

use super::{clamped_number, group, literal, not_built, text, Command};
use crate::duel::DUELING;
use crate::unit::{ClientRequest, Units};
use crate::weasel::Arg;
use crate::who::words;

pub(super) const COMMANDS: [Command; 60] = [
    text(0xbd1e, |_, u, _| u.fire("ToggleStuckWindow", Vec::new())),         // stuck
    text(0xbd1f, location),                                                  // loc
    text(0xbd20, not_built),                                                 // Follow, 0x14063b980
    text(0xbd21, |_, u, _| u.fire("ToggleErrorDialog", Vec::new())),         // bug
    text(0x26c49, |_, u, _| u.fire("TogglePlayerTicketWindow", Vec::new())), // ticket
    text(0xbd22, suggest),                                                   // suggest
    text(0xbd23, not_built),                                                 // autoexec, FUN_14063ba20
    text(0x80b3f, |_, u, _| u.group_leave(true)),                            // disband
    text(0x26c45, group::invite),                                            // invite
    text(0x26c46, group::invite),                                            // i
    text(0x73fce, group::join),                                              // join
    text(0x26c47, group::kick),                                              // kick
    text(0x26c4a, |_, u, _| { crate::group::answer_invite(u, true, 0); }),  // accept
    text(0x26c4b, |_, u, _| { crate::group::answer_invite(u, false, 0); }), // decline
    text(0x26c48, |_, u, _| u.group_leave(false)),                           // leave
    text(0x274c8, group::promote),                                           // promote
    text(0x31345, |_, u, _| u.group_convert_to_raid()),                      // pchangeToRaid
    text(0x54829, |_, u, _| u.goto_group_instance()),                        // pgoto
    text(0x560c8, |lua, u, rest| { u.group_ready_check(lua, rest); }),      // preadyCheck
    text(0x31346, group::set_flag::<0x4>),                                   // psetkick
    text(0x31347, group::set_flag::<0x2>),                                   // psetinvite
    text(0x560b6, group::set_ready),                                         // psetready
    text(0x560bb, group::set_flag::<0x80>),                                  // psetRoleDps
    text(0x560bc, group::set_flag::<0x40>),                                  // psetRoleHealer
    text(0x560bd, group::set_flag::<0x20>),                                  // psetRoleTank
    text(0x560c0, group::set_flag::<0x400>),                                 // psetRaidAssistant
    text(0x560c2, group::set_flag::<0x100>),                                 // psetMainTank
    text(0x560c5, group::set_flag::<0x200>),                                 // psetMainAssist
    text(0x560c6, group::set_flag::<0x1000>),                                // psetRoleLocked
    text(0x561b9, group::set_flag::<0x2000>),                                // psetCanMark
    text(0x58bfc, |_, u, rest| u.assist_named(words(rest).first().map(String::as_str))), // Assist
    text(0x58bfd, |_, u, _| u.set_alternate_target(u.player_target())),      // AlternateTarget
    text(0x58bff, |_, u, _| u.set_alternate_target(0)),                      // ClearAlternateTarget
    text(0x58c00, |_, u, _| { u.target_unit(u.alternate_target.get()); }),  // TargetAlternateTarget
    text(0x69a0b, set_stance),                                               // SetStance
    text(0x69a0c, |_, u, _| tell_number(u, 0x69a0e, u.innate_stance())),     // GetStance
    text(0x6c98b, set_spec),                                                 // SetSpec
    text(0x6c98d, |_, u, _| tell_number(u, 0x6c99e, u32::from(u.spec()) + 1)), // GetSpec
    text(0x57b84, group::set_marker),                                        // SetMarker
    // resetinstances, FUN_14063cfe0
    text(0x54db3, |_, u, _| {
        u.push_request(ClientRequest::ResetInstancesSlashRequest(ResetInstancesSlashRequest {}))
    }),
    text(crate::who::PLAYED_COMMAND, |_, u, _| u.played()),                  // played
    text(0x6b2b1, |_, u, _| u.push_request(ClientRequest::RaidInfoRequest(RaidInfoRequest {}))), // raidinfo
    text(0x5fe97, group::vote_kick),                                         // votekick
    text(0x6bd55, |_, u, _| u.initiate_vote_to_surrender()),                 // votesurrender
    text(0x813f2, mentor),                                                   // mentor
    text(0xbd26, |_, u, _| u.fire("ToggleErrorDialog", Vec::new())),         // error
    text(0xbd27, |lua, _, rest| { crate::host::host(lua).fire(lua, rest, &MultiValue::new()); }), // uievent
    text(0xbd2a, time),                                                      // time
    text(0x4bc03, |_, u, _| u.toggle_pvp_flags()),                           // pvptoggle
    text(0x69562, |_, u, _| u.push_request(ClientRequest::DuelInitiate(DuelInitiate {}))), // duel
    text(0x69566, forfeit),                                                  // forfeit
    text(0x69563, forfeit),                                                  // surrender
    text(0x69564, forfeit),                                                  // yield
    text(0x6d671, inspect),                                                  // inspect
    text(0x97077, roll),                                                     // random
    text(0x97078, roll),                                                     // roll
    // ptrcopy, FUN_14063f540
    text(0xa71d0, |_, u, _| u.push_request(ClientRequest::PtrCharacterCopy(InitiatePTRCharacterCopyInWorld {}))),
    literal("eval", eval),
    literal("str", format_text),
    literal("strq", format_quest_text),
];

/// `ChatChannel_System` and `_Debug`.
const SYSTEM: u32 = 2;
const DEBUG: u32 = 3;
/// The highest a roll goes.
const ROLL_MAX: i32 = 1_000_000;

fn tell(u: &Units, channel: u32, line: &str) {
    u.system_line(channel, 0, line.encode_utf16().collect(), String::new());
}

/// A text with a "%d" in it.
fn tell_number(u: &Units, id: u32, n: u32) {
    tell(u, SYSTEM, &u.chat_text(id).replacen("%d", &n.to_string(), 1));
}

/// `FUN_14063fb10` (`spec/protocol/0x03E0-ServerConsoleCommand.md`).
pub(super) fn server_console(_: &Lua, u: &Rc<Units>, rest: &str) {
    u.push_request(ClientRequest::ServerConsoleCommand(ServerConsoleCommand { command: rest.into() }));
}

/// `FUN_14063b890`: where the player is and their heading in degrees, as a line and on the clipboard with a line's end
/// (`FUN_14063ad00`). **PROVISIONAL**: the client also wants `unit + 0xd50` set, which is not known here.
fn location(_: &Lua, u: &Rc<Units>, _: &str) {
    let Some(player) = u.controlled_unit() else { return };
    let Some([x, y, z]) = u.unit_position(player) else { return };
    let line = format!("{x:.2} {y:.2} {z:.2} {:.2}", u.unit_yaw(player).to_degrees());
    tell(u, SYSTEM, &line);
    u.set_clipboard(format!("{line}\r\n"));
}

/// `FUN_14063b9f0`.
fn suggest(_: &Lua, u: &Rc<Units>, rest: &str) {
    u.push_request(ClientRequest::SubmitSuggestion(SubmitSuggestion { suggestion: rest.into() }));
}

/// `FUN_14063e440`: the class innate's tier, from 1; nothing after it is the first.
fn set_stance(_: &Lua, u: &Rc<Units>, rest: &str) {
    let stance = i64::from(clamped_number(rest));
    u.set_innate_index(if stance == 0 { 0 } else { stance - 1 });
}

/// `FUN_14063e510`: the action set, from 1; nothing after it is the first.
fn set_spec(_: &Lua, u: &Rc<Units>, rest: &str) {
    let spec = clamped_number(rest);
    u.request_spec((if spec == 0 { 0 } else { spec.wrapping_sub(1) }) as u8);
}

/// `FUN_14063d2a0`: the mentoring window, out of combat.
fn mentor(_: &Lua, u: &Rc<Units>, _: &str) {
    let calm = u.player().and_then(|p| u.get(p).map(|p| !p.in_combat));
    if calm == Some(true) {
        u.offer_mentoring(false, true);
    }
}

/// `FUN_14063e640`: "The time is $1+:$2+:$3+", in the world.
fn time(_: &Lua, u: &Rc<Units>, _: &str) {
    let seconds = u.time_of_day().unwrap_or(0.0) as i32;
    let parts = [seconds / 3600, seconds / 60 % 60, seconds % 60];
    u.system_text(0xbd2b, &parts.map(|n| Arg::number(n.into())));
}

/// `FUN_14063e610`.
fn forfeit(_: &Lua, u: &Rc<Units>, _: &str) {
    if u.duel().state == DUELING {
        u.push_request(ClientRequest::DuelForfeit(DuelForfeit {}));
    }
}

/// `FUN_14063f2b0`: the unit of that name, else the target.
fn inspect(_: &Lua, u: &Rc<Units>, rest: &str) {
    let unit = if rest.is_empty() { Some(u.player_target()) } else { u.unit_named(rest) };
    if let Some(target_unit_id) = unit.filter(|&id| u.get(id).is_some()) {
        u.push_request(ClientRequest::InspectUnit(InspectUnitRequest { target_unit_id }));
    }
}

/// `FUN_14063f320`: 1 to 100, 1 to a number, or one number to another; nothing for more than two, or a range that is none.
fn roll(_: &Lua, u: &Rc<Units>, rest: &str) {
    let words = words(rest);
    let (min, max) = match words.as_slice() {
        [] => (1, 100),
        [max] => (1, clamped_number(max)),
        [min, max] => (clamped_number(min), clamped_number(max)),
        _ => return,
    };
    // Compared without a sign.
    if min as u32 <= max as u32 && max as u32 <= ROLL_MAX as u32 {
        let (min_roll, max_roll) = (min as u32, max as u32);
        u.push_request(ClientRequest::RandomRoll(RandomRollRequest { min_roll, max_roll, ..Default::default() }));
    }
}

/// `FUN_14063f210` (`FUN_1400f2000`): runs the line as Lua; what goes wrong is a line on the Debug channel.
fn eval(lua: &Lua, u: &Rc<Units>, rest: &str) {
    if let Err(e) = lua.load(rest).set_name(rest).exec() {
        tell(u, DEBUG, &format!("{rest}: {e}"));
    }
}

/// `FUN_14063e8a0`: a text with the player as `self` and the target as `target`, on the Debug channel.
fn format_text(lua: &Lua, u: &Rc<Units>, rest: &str) {
    if !rest.is_empty() {
        let keyed = |arg: Option<Arg>, key: &str| {
            let mut arg = arg.unwrap_or_default();
            arg.keys.push(key.into());
            arg
        };
        let target = u.player_target();
        let target = if Some(target) == u.player() { u.player_arg() } else { u.other_unit_arg(target) };
        let args = [keyed(u.player_arg(), "self"), keyed(target, "target")];
        tell(u, DEBUG, &crate::spell_tokens::format(lua, rest, &args));
    }
}

/// `FUN_14063ebd0`: a quest's number and a text, as that quest's own are formatted with creature 1 as `self`, on the Debug
/// channel.
fn format_quest_text(lua: &Lua, u: &Rc<Units>, rest: &str) {
    let blank = |c: char| matches!(c, '\n' | ' ' | '\t');
    let Some((quest, text)) = rest.split_once(blank) else { return };
    let quest = clamped_number(quest) as u32;
    let text = text.trim_start_matches(blank);
    if !text.is_empty() && u.quest_known(quest) {
        tell(u, DEBUG, &crate::quest::debug_text(lua, u, quest, text));
    }
}
