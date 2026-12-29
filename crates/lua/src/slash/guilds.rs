//! The commands of the guilds, circles, War Parties and communities (`FUN_140581620`).
//!
//! `/g...`, `/wp...` and `/com...` are about the first guild of their kind in the player's list, `/c...` about the circle
//! whose chat command is their first word (`FUN_1405846f0`). What a command cannot do it answers with how it is used, or
//! that the player is in no such guild.

use std::rc::Rc;

use mlua::Lua;
use openstar_wire::{GuildInviteRespond, GuildStandard, ItemLocation};

use super::{long_number, nothing, number, text, Command, Named};
use crate::chat_text::{split_first, WHITESPACE};
use crate::guild_bank::TabRights;
use crate::guild_object::{op, Call, TYPE_GUILD as GUILD, TYPE_WAR_PARTY as WAR_PARTY};
use crate::unit::{ClientRequest, Units};
use crate::weasel::Arg;
use crate::who::words;

const CIRCLE: u32 = 2;
const COMMUNITY: u32 = 7;
/// The chat channel of all the members, by the kind of guild (`guild + 0x2f8`).
const MEMBER_CHANNELS: [(u32, u32); 4] = [(GUILD, 0xf), (CIRCLE, 0x11), (WAR_PARTY, 0x1d), (COMMUNITY, 0x2f)];
/// "You are not in that circle."
const NOT_IN_CIRCLE: u32 = 0x3aba6;
/// "Confirm", "Yes" and "No".
const CONFIRM: u32 = 0x20d55;
const YES: u32 = 0x40;
const NO: u32 = 0x41;
/// Permission rows past this are none of a rank's 32 bits.
const LAST_PERMISSION: usize = 0x1f;
/// The item location of the player's bags.
const BAGS: u16 = 1;

pub(super) const COMMANDS: [Command; 79] = [
    text(0x3ab6a, answer::<true>),                                                              // gaccept
    text(0x3ab6b, answer::<false>),                                                             // gdecline
    text(0x3ab51, |_, u, r| register(u, r, GUILD, 1, 0x1b9aa, [0x244ad, 0x38595, 0x38596])),    // gregister
    text(0x3ab62, |l, u, r| disband(l, u, r, GUILD, 0x1d8de)),                                  // gdisband
    text(0x3ab5c, |l, u, r| named(l, u, r, GUILD, op::INVITE, 0, 0x1b9ab)),                     // ginvite
    text(0x3ab6d, |l, u, _| plain(l, u, GUILD, op::LEAVE)),                                     // gquit
    text(0x3ab5d, |l, u, r| named(l, u, r, GUILD, op::PROMOTE, 0, 0x1b9ac)),                    // gpromote
    text(0x3ab5e, |l, u, r| named(l, u, r, GUILD, op::DEMOTE, 0, 0x1b9ad)),                     // gdemote
    text(0x3ab63, |l, u, r| name_rank(l, u, r, GUILD, op::ADD_RANK, 0x1d8df)),                  // gaddrank
    text(0x3ab65, |l, u, r| remove_rank(l, u, r, GUILD, 0x1d8e0)),                              // gremoverank
    text(0x3ab5f, |l, u, r| permission(l, u, r, GUILD, 0x1b9b0)),                               // grank
    text(0x3ab66, |l, u, r| name_rank(l, u, r, GUILD, op::RENAME_RANK, 0x1d8df)),               // grenamerank
    text(0x3ab60, |l, u, r| named(l, u, r, GUILD, op::KICK, 0, 0x1b9b1)),                       // gkick
    text(0x3ab61, |l, u, r| vote(l, u, r, GUILD, 0x1b9b2)),                                     // gvote
    text(0x3ce45, |l, u, _| plain(l, u, GUILD, op::SET_AS_NAMEPLATE)),                          // gnameplate
    text(0x4a4b2, |l, u, r| open_tab(l, u, r, GUILD)),                                          // gbanktab
    text(0x47f6c, |l, u, r| deposit(l, u, r, GUILD, 0x47f74)),                                  // gbankDeposit
    text(0x47f6f, |l, u, r| withdraw(l, u, r, GUILD, 0x47f75)),                                 // gbankWithdraw
    text(0x47f70, |l, u, r| move_item(l, u, r, GUILD, 0x47f78)),                                // gbankMove
    text(0x49d8c, |l, u, r| named(l, u, r, GUILD, op::PROMOTE_MASTER, 1, 0x49d90)),             // gmaster
    text(0x4d040, |l, u, r| name_tab(l, u, r, GUILD, 0x4d03f)),                                 // gbanktabname
    text(0x4fc75, |l, u, r| tab_rights(l, u, r, GUILD, 0x4fc79)),                               // grankBank
    text(0x4fc77, |l, u, r| rank_limit(l, u, r, GUILD, op::SET_RANK_MONEY_LIMIT, 0x4fc7b)),     // grankBankMoney
    text(0x6f3f4, |l, u, r| rank_limit(l, u, r, GUILD, op::SET_RANK_REPAIR_LIMIT, 0x6f3f8)),    // grankBankRepair
    text(0x504f4, |l, u, r| money(l, u, r, GUILD, 0x504f5)),                                    // gmoney
    text(0x60af5, |l, u, r| perk(l, u, r, false, 0x60ac6)),                                     // gpurchasePerk
    text(0x62126, |l, u, r| perk(l, u, r, true, 0x62124)),                                      // gactivatePerk
    text(0x68a01, |l, u, r| message(l, u, r, GUILD, op::SET_MESSAGE_OF_THE_DAY)),               // gmotd
    text(0x68c62, |l, u, r| message(l, u, r, GUILD, op::SET_MEMBER_NOTE_SELF)),                 // gnote
    text(0x6fa6e, tax),                                                                         // gtax
    text(0x3ab05, |_, u, r| register(u, r, CIRCLE, 0, 0x3aa23, [0x3abbf, 0x3abc0, 0x3abc1])),   // cregister
    text(0x3ab2e, circle_disband),                                                              // cdisband
    text(0x3ab08, |l, u, r| circle_named(l, u, r, op::INVITE, 0, 0x3aa5b)),                     // cinvite
    text(0x3ab6c, |l, u, r| circle_plain(l, u, r, op::LEAVE, 0x3ab71)),                         // cquit
    text(0x3ab1f, |l, u, r| circle_named(l, u, r, op::PROMOTE, 0, 0x3aa5c)),                    // cpromote
    text(0x3ab20, |l, u, r| circle_named(l, u, r, op::DEMOTE, 0, 0x3aa62)),                     // cdemote
    text(0x3ab2f, |l, u, r| circle_name_rank(l, u, r, op::ADD_RANK, 0x3aaf8)),                  // caddrank
    text(0x3ab33, circle_remove_rank),                                                          // cremoverank
    text(0x3ab22, circle_permission),                                                           // crank
    text(0x3ab34, |l, u, r| circle_name_rank(l, u, r, op::RENAME_RANK, 0x3ab03)),               // crenamerank
    text(0x3ab23, |l, u, r| circle_named(l, u, r, op::KICK, 0, 0x3aa66)),                       // ckick
    text(0x3ab28, circle_vote),                                                                 // cvote
    text(0x3ce46, |l, u, r| circle_plain(l, u, r, op::SET_AS_NAMEPLATE, 0x3ce47)),              // cnameplate
    text(0x49d8d, |l, u, r| circle_named(l, u, r, op::PROMOTE_MASTER, 1, 0x49d91)),             // cmaster
    text(0x68a03, circle_message),                                                              // cmotd
    text(0x68c63, circle_note),                                                                 // cnote
    text(0x44fc6, |_, u, r| register(u, r, WAR_PARTY, 1, 0x44fd2, [0x44b50, 0x44b51, 0x44b52])), // wpregister
    text(0x44fcd, |l, u, r| disband(l, u, r, WAR_PARTY, 0x44fdd)),                              // wpdisband
    text(0x44fc7, |l, u, r| named(l, u, r, WAR_PARTY, op::INVITE, 0, 0x44fd3)),                 // wpinvite
    text(0x44fd9, |l, u, _| plain(l, u, WAR_PARTY, op::LEAVE)),                                 // wpquit
    text(0x44fc8, |l, u, r| named(l, u, r, WAR_PARTY, op::PROMOTE, 0, 0x44fd4)),                // wppromote
    text(0x44fc9, |l, u, r| named(l, u, r, WAR_PARTY, op::DEMOTE, 0, 0x44fd5)),                 // wpdemote
    text(0x44fce, |l, u, r| name_rank(l, u, r, WAR_PARTY, op::ADD_RANK, 0x44fe0)),              // wpaddrank
    text(0x44fcf, |l, u, r| remove_rank(l, u, r, WAR_PARTY, 0x44fe1)),                          // wpremoverank
    text(0x44fca, |l, u, r| permission(l, u, r, WAR_PARTY, 0x44fd6)),                           // wprank
    text(0x44fd0, |l, u, r| name_rank(l, u, r, WAR_PARTY, op::RENAME_RANK, 0x44fe0)),           // wprenamerank
    text(0x44fcb, |l, u, r| named(l, u, r, WAR_PARTY, op::KICK, 0, 0x44fd7)),                   // wpkick
    text(0x44fcc, |l, u, r| vote(l, u, r, WAR_PARTY, 0x44fd8)),                                 // wpvote
    text(0x44fda, |l, u, _| plain(l, u, WAR_PARTY, op::SET_AS_NAMEPLATE)),                      // wpnameplate
    text(0x4a4b3, |l, u, r| open_tab(l, u, r, WAR_PARTY)),                                      // wpbanktab
    text(0x47f7a, |l, u, r| deposit(l, u, r, WAR_PARTY, 0x47f7d)),                              // wpbankDeposit
    text(0x47f7b, |l, u, r| withdraw(l, u, r, WAR_PARTY, 0x47f7e)),                             // wpbankWithdraw
    text(0x47f7c, |l, u, r| move_item(l, u, r, WAR_PARTY, 0x47f7f)),                            // wpbankMove
    text(0x49d8e, |l, u, r| named(l, u, r, WAR_PARTY, op::PROMOTE_MASTER, 1, 0x49d92)),         // wpmaster
    text(0x4d045, |l, u, r| name_tab(l, u, r, WAR_PARTY, 0x4d044)),                             // wpbanktabname
    text(0x4fc76, |l, u, r| tab_rights(l, u, r, WAR_PARTY, 0x4fc7a)),                           // wprankBank
    text(0x4fc78, |l, u, r| rank_limit(l, u, r, WAR_PARTY, op::SET_RANK_MONEY_LIMIT, 0x4fc7c)), // wprankBankMoney
    text(0x504f6, |l, u, r| money(l, u, r, WAR_PARTY, 0x504f7)),                                // wpmoney
    text(0x68a04, |l, u, r| message(l, u, r, WAR_PARTY, op::SET_MESSAGE_OF_THE_DAY)),           // wpmotd
    text(0x68c64, |l, u, r| message(l, u, r, WAR_PARTY, op::SET_MEMBER_NOTE_SELF)),             // wpnote
    text(0x996cc, nothing),                                                                     // comregister
    text(0x996cf, community_disband),                                                           // comdisband
    text(0x996d6, |l, u, r| community_named(l, u, r, op::INVITE, 0, 0x996d7)),                  // cominvite
    text(0x996da, |l, u, _| plain(l, u, COMMUNITY, op::LEAVE)),                                 // comquit
    text(0x996db, |l, u, r| community_named(l, u, r, op::KICK, 0, 0x996dc)),                    // comkick
    text(0x996dd, community_vote),                                                              // comvote
    text(0x996df, |l, u, r| community_named(l, u, r, op::PROMOTE_MASTER, 1, 0x996e0)),          // commaster
    text(0x996e1, |l, u, r| community_named(l, u, r, op::SET_MESSAGE_OF_THE_DAY, 0, 0x996e2)),  // commotd
    text(0x996e3, |l, u, r| community_named(l, u, r, op::SET_MEMBER_NOTE_SELF, 0, 0x996e6)),    // comnote
];

/// The player's first guild of `kind`, else a line that they are in none.
fn of_kind(lua: &Lua, u: &Rc<Units>, kind: u32) -> Option<Call> {
    let call = Call::find(lua, u, |g| g.kind == kind);
    if call.is_none() {
        let none = match kind {
            GUILD => 0x1bdc8,
            WAR_PARTY => 0x44fd1,
            _ => 0x99713,
        };
        u.system_text(none, &[]);
    }
    call
}

/// `FUN_1405846f0`: the guild whose members' channel (`FUN_140580040`) a command sends on, else "You are not in that
/// circle.".
fn of_channel(lua: &Lua, u: &Rc<Units>, command: &str) -> Option<Call> {
    let channel = u.slash_commands().channel(command);
    let call = channel.and_then(|(channel, id)| {
        Call::find(lua, u, |g| g.id == id && MEMBER_CHANNELS.contains(&(g.kind, channel)))
    });
    if call.is_none() {
        u.system_text(NOT_IN_CIRCLE, &[]);
    }
    call
}

/// A rank or a slot counted from 1.
fn counted(word: &str) -> u32 {
    number(word).wrapping_sub(1) as u32
}

/// 0x0490 (`FUN_140584ba0`, `FUN_140584bd0`), with or without an invite.
fn answer<const ACCEPT: bool>(_: &Lua, u: &Rc<Units>, _: &str) {
    u.push_request(ClientRequest::GuildInviteRespond(GuildInviteRespond { accepted: ACCEPT }));
}

/// `FUN_140584c00`, `FUN_140588dc0`, `FUN_14058b920`: a guild called by the words after the first `skip` (an emblem's number
/// that is not used), with its ranks' names.
fn register(u: &Rc<Units>, rest: &str, kind: u32, skip: usize, usage: u32, ranks: [u32; 3]) {
    let words = words(rest);
    if words.len() <= skip {
        return u.system_text(usage, &[]);
    }
    let ranks = ranks.map(|id| u.chat_text(id));
    u.create_guild(kind, &words[skip..].join(" "), ranks, GuildStandard::default(), false);
}

/// `FUN_14057e730`, once the line's first word is "confirm".
fn disband(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    if words(rest).first().is_some_and(|w| u.is_word(w, CONFIRM)) {
        guild.operation(op::DISBAND, 0, 0, "");
    } else {
        u.system_text(usage, &[]);
    }
}

/// An operation on whoever the whole line names.
fn named(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, op: u8, arg: u64, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    if rest.is_empty() {
        u.system_text(usage, &[]);
    } else {
        guild.operation(op, 0, arg, rest);
    }
}

fn plain(lua: &Lua, u: &Rc<Units>, kind: u32, op: u8) {
    if let Some(guild) = of_kind(lua, u, kind) {
        guild.operation(op, 0, 0, "");
    }
}

/// An operation with the line as its text, empty or not.
fn message(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, op: u8) {
    if let Some(guild) = of_kind(lua, u, kind) {
        guild.operation(op, 0, 0, rest);
    }
}

/// `FUN_14057ea50` / `FUN_14057ebd0`: a rank and its name.
fn name_rank(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, op: u8, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    match words(rest).as_slice() {
        [rank, name, ..] => guild.operation(op, counted(rank), 0, name),
        _ => u.system_text(usage, &[]),
    }
}

/// `FUN_14057ead0`.
fn remove_rank(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    match words(rest).first() {
        Some(rank) => guild.operation(op::REMOVE_RANK, counted(rank), 0, ""),
        None => u.system_text(usage, &[]),
    }
}

/// `FUN_140585970`, `FUN_14058c690`: turns one permission of a rank over.
fn permission(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    let done = matches!(words(rest).as_slice(), [rank, name, ..] if turn_permission(u, &guild, rank, name));
    if !done {
        permission_usage(u, kind, usage);
    }
}

/// `FUN_14057eb50` with the rank's permissions but for the one of that `GuildPermission.tbl` `localizedTextIdCommand`.
fn turn_permission(u: &Units, guild: &Call, rank: &str, name: &str) -> bool {
    let name = crate::chat_text::fold(name);
    // The client reads past the table for a name that is none, with fewer than 32 rows; here that is no permission.
    let bit = {
        let guilds = u.guilds();
        let rows = guilds.tables().permissions.iter().take(LAST_PERMISSION + 1);
        rows.into_iter().find(|p| crate::chat_text::fold(&p.command) == name).map(|p| p.id & 0x3f)
    };
    let rank = counted(rank);
    let own = guild.read(|g| g.rank_permissions.get(rank as usize).copied()).flatten();
    let (Some(bit), Some(own)) = (bit, own) else { return false };
    guild.operation(op::MODIFY_RANK, rank, u64::from(own) ^ 1 << bit, "");
    true
}

/// How `/grank` is used, with the permissions a guild of that kind has (`guildTypeEnumFlags`) in row order.
fn permission_usage(u: &Units, kind: u32, usage: u32) {
    let names: Vec<String> = {
        let guilds = u.guilds();
        let rows = guilds.tables().permissions.iter();
        rows.filter(|p| p.type_flags == 0 || p.type_flags >> kind & 1 != 0).map(|p| p.command.clone()).collect()
    };
    u.system_text(usage, &[Arg { literal: true, ..Arg::text(names.join(" | ")) }]);
}

/// `FUN_140586350`: yes or no (`FUN_14057ed50`), or the whole line as the name of a candidate (`FUN_14057ecd0`) when it is
/// two words.
fn cast_vote(u: &Units, guild: &Call, words: &[String], line: &str, usage: u32) {
    match words {
        [word] if u.is_word(word, YES) => guild.operation(op::VOTE, 0, 1, ""),
        [word] if u.is_word(word, NO) => guild.operation(op::VOTE, 0, 0, ""),
        [_, _] => guild.operation(op::VOTE, 0, 0, line),
        _ => u.system_text(usage, &[]),
    }
}

fn vote(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, usage: u32) {
    if let Some(guild) = of_kind(lua, u, kind) {
        cast_vote(u, &guild, &words(rest), rest, usage);
    }
}

/// `FUN_1405866f0`: opens a tab of the bank, or asks for it.
fn open_tab(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32) {
    if let Some(guild) = of_kind(lua, u, kind) {
        let location = guild.tab_location(number(rest).into());
        guild.open_bank_tab(location);
    }
}

/// A tab and a slot of the bank, each counted from 1.
fn in_bank(guild: &Call, tab: &str, slot: &str) -> ItemLocation {
    ItemLocation { location: guild.tab_location(number(tab).into()) as u16, slot: counted(slot) }
}

fn in_bags(slot: &str) -> ItemLocation {
    ItemLocation { location: BAGS, slot: counted(slot) }
}

/// `FUN_1405867a0`: bag slot, count (0 for all), tab, tab slot.
fn deposit(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    match words(rest).as_slice() {
        [bag, count, tab, slot, ..] => {
            let to = in_bank(&guild, tab, slot);
            guild.move_bank_item(in_bags(bag), number(count) as u32, to);
        }
        _ => u.system_text(usage, &[]),
    }
}

/// `FUN_140586ae0`: tab, tab slot, count, bag slot.
fn withdraw(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    match words(rest).as_slice() {
        [tab, slot, count, bag, ..] => {
            let from = in_bank(&guild, tab, slot);
            guild.move_bank_item(from, number(count) as u32, in_bags(bag));
        }
        _ => u.system_text(usage, &[]),
    }
}

/// `FUN_140586e20`: tab, tab slot, count, tab, tab slot.
fn move_item(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    match words(rest).as_slice() {
        [tab, slot, count, to_tab, to_slot, ..] => {
            let (from, to) = (in_bank(&guild, tab, slot), in_bank(&guild, to_tab, to_slot));
            guild.move_bank_item(from, number(count) as u32, to);
        }
        _ => u.system_text(usage, &[]),
    }
}

/// `FUN_140587210`.
fn name_tab(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    match words(rest).as_slice() {
        [tab, name, ..] => {
            let location = guild.tab_location(number(tab).into());
            guild.rename_bank_tab(location, name);
        }
        _ => u.system_text(usage, &[]),
    }
}

/// `FUN_140587500`: a rank's rights to a tab, by rank, tab, withdraw limit (0 to 7), and "on" or "off" for seeing it, putting
/// into it and the 2-step verification.
fn tab_rights(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    let set = || {
        let words = words(rest);
        let [rank, tab, limit, visible, deposit, authenticator, ..] = words.as_slice() else { return None };
        let (rank, tab, limit) = (counted(rank), counted(tab), number(limit) as u32);
        let rights = TabRights {
            withdraw_limit: limit,
            visible: u.on_or_off(visible)?,
            deposit: u.on_or_off(deposit)?,
            authenticator: u.on_or_off(authenticator)?,
        };
        let word = guild.read(|g| {
            let has = limit < 8 && (tab as usize) < g.bank.tabs.len();
            g.ranks.get(rank as usize).filter(|_| has).map(|r| r.bank_tab_permissions)
        });
        guild.operation(op::SET_BANK_TAB_PERMISSIONS, rank, rights.put(word??, tab), "");
        Some(())
    };
    if set().is_none() {
        u.system_text(usage, &[]);
    }
}

/// `FUN_14057fa20` / `FUN_14057faa0`: what a rank may take from the bank a day.
fn rank_limit(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, op: u8, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    match words(rest).as_slice() {
        [rank, money, ..] => guild.operation(op, counted(rank), long_number(money) as u64, ""),
        _ => u.system_text(usage, &[]),
    }
}

/// "The amount being transferred exceeds your daily trade limit."
const OVER_TRADE_LIMIT: u32 = 0xb5256;

/// `FUN_140587f10`: the credits to take out of the bank, less than 0 to put them in. **PROVISIONAL**: which of the two is
/// which goes by `Guild:DepositMoney`; the usage only says "+/-".
fn money(lua: &Lua, u: &Rc<Units>, rest: &str, kind: u32, usage: u32) {
    let Some(guild) = of_kind(lua, u, kind) else { return };
    match words(rest).first() {
        Some(money) if guild.transfer_money(long_number(money)) => {}
        Some(_) => u.system_text(OVER_TRADE_LIMIT, &[]),
        None => u.system_text(usage, &[]),
    }
}

/// `FUN_140588210` (op 0x19) and `FUN_1405885b0` (0x04B2): a perk by its id, once "confirm" follows.
fn perk(lua: &Lua, u: &Rc<Units>, rest: &str, activate: bool, usage: u32) {
    let Some(guild) = of_kind(lua, u, GUILD) else { return };
    let words = words(rest);
    let id = words.first().map_or(0, |w| number(w) as u32);
    if words.get(1).is_some_and(|w| u.is_word(w, CONFIRM)) {
        if activate {
            guild.activate_perk(id);
        } else {
            guild.operation(op::PURCHASE_PERK, 0, id.into(), "");
        }
        return;
    }
    // The perk is named only when nothing else is on the line.
    let title = {
        let guilds = u.guilds();
        let row = guilds.tables().perks.iter().find(|p| words.len() == 1 && p.id == id);
        row.map(|p| p.title.clone()).unwrap_or_default()
    };
    u.system_text(usage, &[Arg { literal: true, ..Arg::text(title) }]);
}

/// `FUN_140588cc0`: `GuildFlag` bit 0, on or off.
fn tax(lua: &Lua, u: &Rc<Units>, rest: &str) {
    let Some(guild) = of_kind(lua, u, GUILD) else { return };
    let flags = guild.read(|g| g.flags).unwrap_or(0);
    match u.on_or_off(rest) {
        Some(on) => guild.operation(op::SET_FLAGS, 0, u64::from(if on { flags | 1 } else { flags & !1 }), ""),
        None => u.system_text(0x6fa70, &[]),
    }
}

/// `FUN_1405890e0`.
fn circle_disband(lua: &Lua, u: &Rc<Units>, rest: &str) {
    const USAGE: u32 = 0x3aae1;
    let words = words(rest);
    let Some(circle) = words.first() else { return u.system_text(USAGE, &[]) };
    let Some(circle) = of_channel(lua, u, circle) else { return };
    if words.get(1).is_some_and(|w| u.is_word(w, CONFIRM)) {
        circle.operation(op::DISBAND, 0, 0, "");
    } else {
        u.system_text(USAGE, &[]);
    }
}

/// `FUN_140589380` and its like: a circle and a character. The character's realm is not sent.
fn circle_named(lua: &Lua, u: &Rc<Units>, rest: &str, op: u8, arg: u64, usage: u32) {
    let who = Named::after_word(rest);
    if who.name.is_empty() {
        return u.system_text(usage, &[]);
    }
    if let Some(circle) = of_channel(lua, u, &who.first) {
        circle.operation(op, 0, arg, &who.name);
    }
}

/// `FUN_140589520`, `FUN_14058ac50`.
fn circle_plain(lua: &Lua, u: &Rc<Units>, rest: &str, op: u8, usage: u32) {
    let words = words(rest);
    let Some(circle) = words.first() else { return u.system_text(usage, &[]) };
    if let Some(circle) = of_channel(lua, u, circle) {
        circle.operation(op, 0, 0, "");
    }
}

/// `FUN_140589aa0`, `FUN_14058a570`.
fn circle_name_rank(lua: &Lua, u: &Rc<Units>, rest: &str, op: u8, usage: u32) {
    let words = words(rest);
    let [circle, rank, name, ..] = words.as_slice() else { return u.system_text(usage, &[]) };
    if let Some(circle) = of_channel(lua, u, circle) {
        circle.operation(op, counted(rank), 0, name);
    }
}

/// `FUN_140589d00`.
fn circle_remove_rank(lua: &Lua, u: &Rc<Units>, rest: &str) {
    let words = words(rest);
    let [circle, rank, ..] = words.as_slice() else { return u.system_text(0x3aaf9, &[]) };
    if let Some(circle) = of_channel(lua, u, circle) {
        circle.operation(op::REMOVE_RANK, counted(rank), 0, "");
    }
}

/// `FUN_140589f60`; the usage is `/grank`'s, with a circle's permissions.
fn circle_permission(lua: &Lua, u: &Rc<Units>, rest: &str) {
    const USAGE: u32 = 0x1b9b0;
    let words = words(rest);
    let [circle, rank, name, ..] = words.as_slice() else { return permission_usage(u, CIRCLE, USAGE) };
    let Some(circle) = of_channel(lua, u, circle) else { return };
    if !turn_permission(u, &circle, rank, name) {
        permission_usage(u, CIRCLE, USAGE);
    }
}

/// `FUN_14058a970`.
fn circle_vote(lua: &Lua, u: &Rc<Units>, rest: &str) {
    const USAGE: u32 = 0x3aae0;
    let words = words(rest);
    let [circle, vote @ ..] = words.as_slice() else { return u.system_text(USAGE, &[]) };
    if vote.is_empty() {
        return u.system_text(USAGE, &[]);
    }
    if let Some(circle) = of_channel(lua, u, circle) {
        cast_vote(u, &circle, vote, &vote.join(" "), USAGE);
    }
}

/// `FUN_14058b030`: what follows the circle.
fn circle_message(lua: &Lua, u: &Rc<Units>, rest: &str) {
    let Some((circle, message)) = split_first(rest, WHITESPACE) else { return u.system_text(0x68a0a, &[]) };
    if let Some(circle) = of_channel(lua, u, circle) {
        circle.operation(op::SET_MESSAGE_OF_THE_DAY, 0, 0, message);
    }
}

/// `FUN_14058b4e0`: the client sends the whole line as the note, the circle's command with it (`0x14058b8b0` reads the
/// handler's own argument).
fn circle_note(lua: &Lua, u: &Rc<Units>, rest: &str) {
    let Some((circle, _)) = split_first(rest, WHITESPACE) else { return u.system_text(0x68c65, &[]) };
    if let Some(circle) = of_channel(lua, u, circle) {
        circle.operation(op::SET_MEMBER_NOTE_SELF, 0, 0, rest);
    }
}

/// `FUN_14058efc0`: a community, once the whole line is "confirm".
fn community_disband(lua: &Lua, u: &Rc<Units>, rest: &str) {
    const USAGE: u32 = 0x996d0;
    if rest.is_empty() {
        return u.system_text(USAGE, &[]);
    }
    let Some(community) = of_kind(lua, u, COMMUNITY) else { return };
    if u.is_word(rest, CONFIRM) {
        community.operation(op::DISBAND, 0, 0, "");
    } else {
        u.system_text(USAGE, &[]);
    }
}

/// `FUN_14058f0c0` and its like: as [`named`], but an empty line is answered first.
fn community_named(lua: &Lua, u: &Rc<Units>, rest: &str, op: u8, arg: u64, usage: u32) {
    if rest.is_empty() {
        return u.system_text(usage, &[]);
    }
    if let Some(community) = of_kind(lua, u, COMMUNITY) {
        community.operation(op, 0, arg, rest);
    }
}

/// `FUN_14058f260`.
fn community_vote(lua: &Lua, u: &Rc<Units>, rest: &str) {
    const USAGE: u32 = 0x996de;
    let words = words(rest);
    if words.is_empty() {
        return u.system_text(USAGE, &[]);
    }
    if let Some(community) = of_kind(lua, u, COMMUNITY) {
        cast_vote(u, &community, &words, rest, USAGE);
    }
}
