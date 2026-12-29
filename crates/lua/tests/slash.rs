//! The client's own slash commands (`openstar_lua::slash`, `spec/rules/slash-commands.md`): what each sends or says.

use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::chat::{ChatChannelRow, ChatSystemLib, EmoteRow};
use openstar_lua::guild::{GuildPerkRow, GuildPermission, GuildTables};
use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::*;
use openstar_lua::{ClientRequest as R, GameInfo, GameLib, LuaRuntime, UnitState, Units};

/// The commands named by a text, in the order the client registers them, with their English names (checked against the
/// real client on 2026-12-29).
const NAMES: [(u32, &str); 173] = [
    (0x59d75, "friend"), (0x59d76, "unfriend"), (0x59d79, "ignore"), (0x59d7a, "unignore"), (0x59d7b, "rival"),
    (0x59d7c, "unrival"), (0x59d7d, "friendAccept"), (0x59d7e, "friendDecline"), (0x5a788, "friendAcceptOneWay"),
    (0x5a78a, "friendDeclineIgnore"), (0x5b630, "friendNote"), (0x5b67a, "friendBlock"), (0x6c192, "friendAccount"),
    (0x6dbe1, "friendAccountInviteAccept"), (0x6dbe2, "friendAccountInviteDecline"), (0x6c193, "unfriendAccount"),
    (0x6c196, "friendAccountNote"), (0x6c197, "friendAccountDisplayName"), (0x86a42, "afk"), (0x86a45, "dnd"),
    (0x59d77, "neighbor"), (0x59d78, "neighborEvict"), (0x62426, "neighborAccept"), (0x62427, "neighborDecline"),
    (0x627fb, "neighborPermission"), (0x640b7, "housePrivate"), (0x640bd, "housePublic"), (0x34b47, "chjoin"),
    (0x34b4c, "chleave"), (0x34b4d, "chlist"), (0x34b57, "chpassword"), (0x34b6c, "chowner"), (0x34b6b, "chkick"),
    (0x34b74, "chmute"), (0x34b79, "chmoderate"), (0x35404, "chmutechannel"), (0x50e7e, "who"), (0x3ab6a, "gaccept"),
    (0x3ab6b, "gdecline"), (0x3ab51, "gregister"), (0x3ab62, "gdisband"), (0x3ab5c, "ginvite"), (0x3ab6d, "gquit"),
    (0x3ab5d, "gpromote"), (0x3ab5e, "gdemote"), (0x3ab63, "gaddrank"), (0x3ab65, "gremoverank"), (0x3ab5f, "grank"),
    (0x3ab66, "grenamerank"), (0x3ab60, "gkick"), (0x3ab61, "gvote"), (0x3ce45, "gnameplate"), (0x4a4b2, "gbanktab"),
    (0x47f6c, "gbankDeposit"), (0x47f6f, "gbankWithdraw"), (0x47f70, "gbankMove"), (0x49d8c, "gmaster"),
    (0x4d040, "gbanktabname"), (0x4fc75, "grankBank"), (0x4fc77, "grankBankMoney"), (0x6f3f4, "grankBankRepair"),
    (0x504f4, "gmoney"), (0x60af5, "gpurchasePerk"), (0x62126, "gactivatePerk"), (0x68a01, "gmotd"),
    (0x68c62, "gnote"), (0x6fa6e, "gtax"), (0x3ab05, "cregister"), (0x3ab2e, "cdisband"), (0x3ab08, "cinvite"),
    (0x3ab6c, "cquit"), (0x3ab1f, "cpromote"), (0x3ab20, "cdemote"), (0x3ab2f, "caddrank"), (0x3ab33, "cremoverank"),
    (0x3ab22, "crank"), (0x3ab34, "crenamerank"), (0x3ab23, "ckick"), (0x3ab28, "cvote"), (0x3ce46, "cnameplate"),
    (0x49d8d, "cmaster"), (0x68a03, "cmotd"), (0x68c63, "cnote"), (0x44fc6, "wpregister"), (0x44fcd, "wpdisband"),
    (0x44fc7, "wpinvite"), (0x44fd9, "wpquit"), (0x44fc8, "wppromote"), (0x44fc9, "wpdemote"), (0x44fce, "wpaddrank"),
    (0x44fcf, "wpremoverank"), (0x44fca, "wprank"), (0x44fd0, "wprenamerank"), (0x44fcb, "wpkick"),
    (0x44fcc, "wpvote"), (0x44fda, "wpnameplate"), (0x4a4b3, "wpbanktab"), (0x47f7a, "wpbankDeposit"),
    (0x47f7b, "wpbankWithdraw"), (0x47f7c, "wpbankMove"), (0x49d8e, "wpmaster"), (0x4d045, "wpbanktabname"),
    (0x4fc76, "wprankBank"), (0x4fc78, "wprankBankMoney"), (0x504f6, "wpmoney"), (0x68a04, "wpmotd"),
    (0x68c64, "wpnote"), (0x996cc, "comregister"), (0x996cf, "comdisband"), (0x996d6, "cominvite"),
    (0x996da, "comquit"), (0x996db, "comkick"), (0x996dd, "comvote"), (0x996df, "commaster"), (0x996e1, "commotd"),
    (0x996e3, "comnote"), (0xbd1e, "stuck"), (0xbd1f, "loc"), (0xbd20, "Follow"), (0xbd21, "bug"),
    (0x26c49, "ticket"), (0xbd22, "suggest"), (0xbd23, "autoexec"), (0x80b3f, "disband"), (0x26c45, "invite"),
    (0x26c46, "i"), (0x73fce, "join"), (0x26c47, "kick"), (0x26c4a, "accept"), (0x26c4b, "decline"),
    (0x26c48, "leave"), (0x274c8, "promote"), (0x31345, "pchangeToRaid"), (0x54829, "pgoto"),
    (0x560c8, "preadyCheck"), (0x31346, "psetkick"), (0x31347, "psetinvite"), (0x560b6, "psetready"),
    (0x560bb, "psetRoleDps"), (0x560bc, "psetRoleHealer"), (0x560bd, "psetRoleTank"), (0x560c0, "psetRaidAssistant"),
    (0x560c2, "psetMainTank"), (0x560c5, "psetMainAssist"), (0x560c6, "psetRoleLocked"), (0x561b9, "psetCanMark"),
    (0x58bfc, "Assist"), (0x58bfd, "AlternateTarget"), (0x58bff, "ClearAlternateTarget"),
    (0x58c00, "TargetAlternateTarget"), (0x69a0b, "SetStance"), (0x69a0c, "GetStance"), (0x6c98b, "SetSpec"),
    (0x6c98d, "GetSpec"), (0x57b84, "SetMarker"), (0x54db3, "resetinstances"), (0x6a9de, "played"),
    (0x6b2b1, "raidinfo"), (0x5fe97, "votekick"), (0x6bd55, "votesurrender"), (0x813f2, "mentor"), (0xbd26, "error"),
    (0xbd27, "uievent"), (0xbd2a, "time"), (0x4bc03, "pvptoggle"), (0x69562, "duel"), (0x69566, "forfeit"),
    (0x69563, "surrender"), (0x69564, "yield"), (0x6d671, "inspect"), (0x97077, "random"), (0x97078, "roll"),
    (0xa71d0, "ptrcopy"),
];

const REALM: u16 = 7;
const PLAYER: u32 = 1;
const BOB: u32 = 2;
const MOB: u32 = 3;
const GUILD: u64 = 40;
const CIRCLE: u64 = 41;
const WAR_PARTY: u64 = 42;
const COMMUNITY: u64 = 43;

/// The texts a test reads; any other is its id, `T1b9ab`.
fn text(id: u32) -> String {
    let known = [
        (0x40, "Yes"),
        (0x41, "No"),
        (0x20d55, "Confirm"),
        (0x34ba6, "false"),
        (0x4fc7e, "on"),
        (0x4fc7d, "off"),
        (0x65, "say"),
        (0x1b9b0, "/grank [$1n]"),
        (0x60ac6, "buys '$1n'"),
        (900, "You dance."),
        (901, "$(self.name) dances."),
        (902, "You dance for $(target.name)."),
        (903, "$(self.name) dances for you."),
        (904, "$(self.name) dances for $(target.name)."),
        (905, "You dance for yourself."),
        (906, "$(self.name) dances for $r(self)."),
        (907, "You dance for nobody."),
        (908, "$(self.name) dances for nobody."),
        (0x97079, "%s rolls %d (%d-%d) "),
        (0xbd2b, "The time is $1+:$2+:$3+"),
        (0x69a0e, "Current stance is %d."),
        (0x6c99e, "Current character spec index is %d."),
        (0x58cb7, "Could not find player named '"),
    ];
    match NAMES.iter().chain(&known).find(|(i, _)| *i == id) {
        Some((_, name)) => name.to_string(),
        None => format!("T{id:x}"),
    }
}

fn channel(id: u32, flags: u32, command: &str) -> ChatChannelRow {
    ChatChannelRow { id, flags, name: command.into(), command: command.into(), ..Default::default() }
}

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let permission = |id, command: &str, type_flags| GuildPermission { id, command: command.into(), type_flags, ..Default::default() };
    let tables = GuildTables {
        permissions: vec![permission(3, "ranks", 0xe), permission(8, "invite", 0), permission(12, "council", 0xa)],
        perks: vec![GuildPerkRow { id: 3, title: "Bank Tab".into(), ..Default::default() }],
        ..Default::default()
    };
    let units = Rc::new(
        Units::new(Formulas::from_rows([]))
            .with_chat_channels(vec![
                channel(1, 0xc, "command"),
                channel(2, 0x8, "system"),
                channel(3, 0x8, "debug"),
                channel(4, 0xc, "say"),
                channel(15, 4, "g"),
                channel(17, 0x84, "c"),
                channel(18, 0x84, ""),
                channel(29, 4, "wp"),
                channel(30, 4, "wpo"),
                channel(47, 4, "com"),
                channel(9, 0x80, "trade"),
                channel(27, 0x8, "emotes"),
            ])
            .with_say_command("say".into())
            .with_emotes(vec!["dance".into(), "afk".into()])
            .with_emote_rows(vec![
                EmoteRow { id: 34, stands: true, alone: (900, 901), at: (902, 903, 904), at_self: (905, 906), not_found: (907, 908) },
                EmoteRow { id: 35, alone: (900, 901), ..Default::default() },
            ])
            .with_guild_tables(tables)
            .with_chat_text_opt(Some(Arc::new(|id| Some(text(id))))),
    );
    let unit = |id: u32, name: &str, kind| {
        let character = (kind == 20).then_some((REALM, u64::from(id) + 100));
        units.insert(id, UnitState { name: name.into(), kind, character, health: 10, ..Default::default() });
    };
    unit(PLAYER, "Ann Self", 20);
    unit(BOB, "Bob Smith", 20);
    unit(MOB, "Skeech", 0);
    units.set_player(Some(PLAYER));
    let info = Rc::new(GameInfo::default());
    info.realm_id.set(REALM);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(GameLib::new(info)).unwrap();
    rt.register(ChatSystemLib).unwrap();
    rt.eval(
        "t",
        "ChatSystemLib = require 'ChatSystemLib' Log = {} Obj = {} \
         function Obj:OnChat(ch, m) local s = ch:GetType() .. ' ' \
           for _, seg in ipairs(m.arMessageSegments) do s = s .. seg.strText end Log[#Log + 1] = s end \
         Apollo.RegisterEventHandler('ChatMessage', 'OnChat', Obj) \
         for _, name in ipairs({'ChatResult', 'FriendshipResult', 'HousingResult', 'GuildResult', 'ToggleStuckWindow', \
             'ToggleErrorDialog', 'TogglePlayerTicketWindow', 'CombatFloaters_Configure', 'AlternateTargetUnitChanged', \
             'FriendshipAccountPersonalStatusUpdate', 'Group_AcceptInvite', 'Group_DeclineInvite', 'Mine', 'SpecChanged'}) do \
           Obj[name] = function(_, ...) local out = { name } \
             for i = 1, select('#', ...) do local v = select(i, ...) \
               out[#out + 1] = type(v) == 'userdata' and (v.GetType and v.GetCommand and v:GetCommand() or 'unit') or tostring(v) end \
             Log[#Log + 1] = table.concat(out, ' ') end \
           Apollo.RegisterEventHandler(name, name, Obj) end",
    )
    .unwrap();
    units.drain_requests();
    rt.fire_unit_events();
    (rt, units)
}

/// Runs a line and gives what it sent and what came of it in events and chat.
fn run(rt: &LuaRuntime, units: &Units, line: &str) -> (Vec<R>, String) {
    rt.eval("t", &format!("ChatSystemLib.Command({line:?})")).unwrap();
    rt.fire_unit_events();
    let log = rt.eval("t", "local s = table.concat(Log, '; ') Log = {} return s").unwrap()[0].to_string().unwrap();
    (units.drain_requests(), log)
}

/// Each line sends that and says nothing.
fn sends(rt: &LuaRuntime, units: &Units, lines: impl IntoIterator<Item = (&'static str, R)>) {
    for (line, request) in lines {
        assert_eq!(run(rt, units, line), (vec![request], String::new()), "{line}");
    }
}

/// Each line sends nothing and says that.
fn says(rt: &LuaRuntime, units: &Units, lines: &[(&str, &str)]) {
    for (line, log) in lines {
        assert_eq!(run(rt, units, line), (vec![], log.to_string()), "{line}");
    }
}

fn target(rt: &LuaRuntime, units: &Units, unit: u32) {
    units.target_unit(unit);
    rt.fire_unit_events();
    units.drain_requests();
}

fn who(id: u32) -> ItemCharacterIdentity {
    ItemCharacterIdentity { realm_id: REALM, character_id: u64::from(id) + 100 }
}

fn character(id: u32) -> CharacterIdentity {
    CharacterIdentity { realm_id: REALM, character_id: u64::from(id) + 100 }
}

#[test]
fn every_command_of_the_client_is_there() {
    let (rt, units) = runtime();
    let names = rt.eval("t", "return table.concat(ChatSystemLib.GetCommands(), ' ')").unwrap()[0].to_string().unwrap();
    let names: Vec<&str> = names.split(' ').collect();
    let mut want: Vec<&str> = NAMES.iter().map(|(_, name)| *name).collect();
    want.extend(["c", "cc", "cfconfig", "eval", "str", "strq", "command", "system", "debug", "emotes", "say", "dance"]);
    // Capital letters first.
    want.sort();
    assert_eq!(names, want);
    // An emote called like a command registered before it does not take it.
    assert_eq!(run(&rt, &units, "/AFK").0.last(), Some(&presence(1)));
    let valid = "local t = ChatSystemLib.SplitInput('/gInvite Bob') return t.bValidCommand, t.strCommand, t.strMessage";
    assert_eq!(format!("{:?}", rt.eval("t", valid).unwrap()), r#"MultiValue([Boolean(true), String("gInvite"), String("Bob")])"#);
}

/// Group 9 of the player (first in every count), Bob Smith, who is leading it, and Cy.
fn group(units: &Units, flags: u32) {
    let member = |id: u32, name: &str, flags| GroupMember {
        identity: character(id),
        flags,
        info: GroupMemberInfo { name: name.into(), ..Default::default() },
        ..Default::default()
    };
    let members = vec![member(PLAYER, "Ann Self", 0x2000), member(BOB, "Bob Smith", 0x4), member(9, "Cy", 0)];
    let group = GroupInfo { group_id: 9, flags, max_size: 5, members, leader: character(BOB), ..Default::default() };
    units.apply(&AnyMessage::GroupJoined(GroupJoined { self_identity: character(PLAYER), group }));
    units.drain_ui_events();
}

#[test]
fn group_commands() {
    let (rt, units) = runtime();
    let invite = |name: &str, realm: &str| R::GroupInvite(GroupInvite { name: name.into(), realm: realm.into() });
    sends(&rt, &units, [
        ("/invite Bob Smith-Nexus hi", invite("Bob Smith", "Nexus")),
        ("/i Bob", invite("Bob", "")),
        ("/join Bob", R::GroupJoinRequest(GroupJoinRequest { name: "Bob".into(), realm: "".into() })),
    ]);
    // Without a group, a name or a player as the target there is nothing to do.
    let idle = ["/invite", "/join", "/kick Bob Smith", "/promote Bob Smith", "/leave", "/disband", "/pchangeToRaid", "/pgoto"];
    says(&rt, &units, &idle.map(|l| (l, "")));
    says(&rt, &units, &["/preadyCheck go", "/psetready on", "/SetMarker 1", "/votekick Cy", "/accept", "/decline"].map(|l| (l, "")));
    target(&rt, &units, MOB);
    says(&rt, &units, &[("/invite", "")]);
    target(&rt, &units, BOB);
    sends(&rt, &units, [("/invite", invite("Bob Smith", ""))]);

    group(&units, 0x9);
    let flags = |id: u32, flags: u32, changed: u32| {
        R::GroupSetMemberFlags(GroupSetMemberFlags { group_id: 9, target: character(id), flags, changed })
    };
    sends(&rt, &units, [
        ("/kick bob smith", R::GroupKick(GroupKick { group_id: 9, target: character(BOB) })),
        ("/promote Cy", R::GroupPromote(GroupPromote { group_id: 9, target: character(9) })),
        ("/leave", R::GroupLeave(GroupLeave { group_id: 9, disband: false })),
        ("/disband", R::GroupLeave(GroupLeave { group_id: 9, disband: true })),
        ("/pchangetoraid", R::GroupSetFlags(GroupSetFlags { group_id: 9, flags: 0xb })),
        ("/preadyCheck all set?", R::GroupReadyCheckStart(GroupReadyCheckStart { group_id: 9, message: "all set?".into() })),
        ("/psetkick Bob Smith", flags(BOB, 0, 0x4)),
        ("/psetkick Bob Smith on", flags(BOB, 0x4, 0)),
        ("/psetinvite Cy", flags(9, 0, 0)),
        // The second word is part of the name.
        ("/psetRoleTank Bob Smith x", flags(BOB, 0x24, 0x20)),
        ("/psetready 1", flags(PLAYER, 0x6800, 0x4800)),
        ("/psetready", flags(PLAYER, 0x6000, 0x4000)),
        ("/SetMarker 3", R::GroupSetTargetMarker(GroupSetTargetMarker { marker_id: 3, unit_id: BOB })),
        ("/votekick Cy", R::MatchVoteKickInitiate(MatchVoteKickInitiate { target: who(9) })),
        ("/votekick", R::MatchVoteKickInitiate(MatchVoteKickInitiate { target: who(BOB) })),
    ]);
    says(&rt, &units, &[("/kick Ann Self", ""), ("/kick Zed", ""), ("/SetMarker", ""), ("/votekick Ann Self", "2 T634f2")]);
    // The marker a unit has comes off.
    units.apply(&AnyMessage::GroupTargetMarkerSet(GroupTargetMarkerSet { group_id: 9, marker_id: 3, unit_id: BOB }));
    rt.fire_unit_events();
    sends(&rt, &units, [("/SetMarker 3", R::GroupSetTargetMarker(GroupSetTargetMarker { marker_id: 3, unit_id: 0 }))]);
}

fn presence(state: u8) -> R {
    R::FriendshipSetAccountPresenceState(FriendshipSetAccountPresenceState { presence_state: state })
}

#[test]
fn friends_commands() {
    let (rt, units) = runtime();
    let add = |kind, note: &str| {
        R::FriendshipAddByName(FriendshipAddByName {
            character_name: "Bob Smith".into(),
            realm_name: "Nexus".into(),
            friendship_type: kind,
            note: note.into(),
        })
    };
    let remove = |friendship_type| {
        let (character_name, realm_name) = ("Bob Smith".into(), "".into());
        R::FriendshipRemoveByName(FriendshipRemoveByName { character_name, realm_name, friendship_type })
    };
    let lock = |locked| R::FriendshipSetLock(FriendshipSetLock { locked });
    let answer = |accept| R::FriendshipAccountInviteRespond(FriendshipAccountInviteRespond { invite_uuid: 12, accept });
    sends(&rt, &units, [
        ("/friend Bob Smith@Nexus good healer", add(0, "good healer")),
        ("/ignore Bob Smith@Nexus", add(1, "")),
        ("/rival Bob Smith@Nexus", add(3, "")),
        ("/friendAccount Bob Smith@Nexus", add(8, "")),
        ("/unfriend Bob Smith", remove(0)),
        ("/unignore Bob Smith", remove(1)),
        ("/unrival Bob Smith", remove(3)),
        ("/friendNote Bob Smith sells runes", R::FriendshipSetNoteByName(FriendshipSetNoteByName {
            character_name: "Bob Smith".into(),
            realm_name: "".into(),
            note: "sells runes".into(),
        })),
        ("/friendBlock on", lock(true)),
        ("/friendBlock OFF", lock(false)),
        ("/friendBlock", lock(true)),
        ("/friendAccountInviteAccept 12", answer(true)),
        ("/friendAccountInviteDecline 12", answer(false)),
        ("/unfriendAccount 5", R::FriendshipAccountRemove(FriendshipAccountRemove { friend_uuid: 5 })),
    ]);
    says(&rt, &units, &[
        ("/friend", "FriendshipResult  0"),
        ("/unfriend", ""),
        ("/friendNote", ""),
        ("/friendAccept 4", "FriendshipResult nil 7"),
        ("/friendAccountInviteAccept", ""),
        ("/unfriendAccount x", ""),
        ("/friendAccountNote x", ""),
    ]);
    target(&rt, &units, BOB);
    let by_target = FriendshipAddByIdentity { target: who(BOB), friendship_type: 3, note: "".into() };
    sends(&rt, &units, [
        ("/rival", R::FriendshipAddByIdentity(by_target)),
        ("/unignore", R::FriendshipRemove(FriendshipRemoveByIdentity { target: who(BOB), friendship_type: 1 })),
    ]);
}

#[test]
fn away_and_busy() {
    let (rt, units) = runtime();
    let messages = |away: &str, busy: &str| {
        R::FriendshipSetAutoResponseMessages(FriendshipSetAutoResponseMessages { away_message: away.into(), busy_message: busy.into() })
    };
    let (sent, _) = run(&rt, &units, "/afk back soon");
    assert_eq!(sent.last(), Some(&presence(1)));
    assert!(sent.contains(&messages("back soon", "")), "{sent:?}");
    // The other one replaces it, and the same again clears it.
    units.set_clock(1000);
    assert_eq!(run(&rt, &units, "/dnd").0.last(), Some(&presence(2)));
    units.set_clock(2000);
    assert_eq!(run(&rt, &units, "/dnd").1, "FriendshipAccountPersonalStatusUpdate");
}

#[test]
fn neighbors_commands() {
    let (rt, units) = runtime();
    let named = || (CharacterIdentity::default(), WString::from("Bob Smith"));
    let ((c1, n1), (c2, n2), (c3, n3)) = (named(), named(), named());
    let answer = |accept| R::AnswerNeighborInvite(AnswerNeighborInvite { accept });
    let privacy = |privacy_level| R::SetResidencePrivacy(SetResidencePrivacy { privacy_level });
    sends(&rt, &units, [
        ("/neighbor Bob Smith", R::InviteHousingNeighbor(InviteHousingNeighbor { character: c1, name: n1 })),
        ("/neighborEvict Bob Smith", R::EvictHousingNeighbor(EvictHousingNeighbor { character: c2, name: n2 })),
        ("/neighborPermission Bob Smith 2", R::SetNeighborPermission(SetNeighborPermission { character: c3, name: n3, permission: 2 })),
        ("/neighborAccept", answer(true)),
        ("/neighborDecline", answer(false)),
        ("/housePrivate", privacy(3)),
        ("/housePublic", privacy(0)),
    ]);
    says(&rt, &units, &[("/neighbor", "HousingResult  3"), ("/neighborPermission Bob Smith", "")]);
    target(&rt, &units, BOB);
    let evict = EvictHousingNeighbor { character: character(BOB), name: "".into() };
    sends(&rt, &units, [("/neighborEvict", R::EvictHousingNeighbor(evict))]);
}

#[test]
fn channel_commands() {
    let (rt, units) = runtime();
    let join = |channel_type, name: &str, password: &str| {
        let (channel_name, password) = (name.into(), password.into());
        R::ChatChannelJoin(ChatChannelJoinRequest { channel_type, channel_name, password, options: 0 })
    };
    let id = || ChatChannelId { r#type: 4, id: 0 };
    let bob = || WString::from("Bob Smith");
    let mute = |target_name, mute| R::ChatChannelSetMute(ChatChannelSetMute { channel: id(), target_name, mute });
    let moderator = |moderator| R::ChatChannelSetModerator(ChatChannelSetModerator { channel: id(), target_name: bob(), moderator });
    let password = |p: &str| R::ChatChannelSetPassword(ChatChannelSetPassword { channel: id(), password: p.into() });
    sends(&rt, &units, [
        ("/chjoin pals", join(18, "pals", "")),
        ("/chjoin pals secret", join(18, "pals", "secret")),
        // A type the player is not on; and the command of a channel that is there.
        ("/chjoin trade", join(9, "trade", "")),
        ("/chjoin Trade", join(18, "Trade", "")),
        ("/chjoin say", join(18, "say", "")),
        ("/chleave say", R::ChatChannelLeave(ChatChannelLeave { channel: id() })),
        ("/chlist say", R::ChatChannelRequestMembers(ChatChannelRequestMembers { channel: id() })),
        ("/chpassword say", password("")),
        ("/chpassword say x", password("x")),
        ("/chowner say Bob Smith", R::ChatChannelPassOwner(ChatChannelPassOwner { channel: id(), target_name: bob() })),
        ("/chkick say Bob Smith", R::ChatChannelKick(ChatChannelKick { channel: id(), target_name: bob() })),
        ("/chmute say Bob Smith", mute(bob(), true)),
        ("/chmute say Bob Smith false", mute(bob(), false)),
        ("/chmoderate say Bob Smith 0", moderator(false)),
        ("/chmoderate say Bob Smith 1", moderator(true)),
        ("/chmutechannel say", mute("".into(), true)),
        ("/chmutechannel say 0", mute("".into(), false)),
    ]);
    says(&rt, &units, &[
        ("/chjoin", "ChatResult command 1"),
        ("/chleave", "ChatResult command 1"),
        ("/chlist nope", "ChatResult command 1"),
        ("/chkick nope Bob Smith", "ChatResult command 1"),
        ("/chkick say", "ChatResult command 20"),
        ("/chmute say B0b", "ChatResult command 20"),
    ]);
}

fn guilds(rt: &LuaRuntime, units: &Units) {
    let mut ranks: [GuildRankData; 10] = Default::default();
    ranks[1] = GuildRankData { permissions: 1 << 8, bank_tab_permissions: 0b01_1010 << 6, ..Default::default() };
    let info = |guild_id, guild_type, flags| GuildInfo {
        guild_id,
        name: format!("G{guild_id}").as_str().into(),
        guild_type,
        flags,
        ranks: ranks.clone(),
        bank_tab_count: 2,
        ..Default::default()
    };
    let guilds = vec![info(GUILD, 1, 6), info(CIRCLE, 2, 0), info(WAR_PARTY, 3, 0), info(COMMUNITY, 7, 0)];
    let self_members = vec![GuildMemberEntry { identity: who(PLAYER), rank_index: 1, ..Default::default() }; 4];
    units.apply(&AnyMessage::GuildSnapshot(GuildSnapshot { guilds, self_members, ..Default::default() }));
    rt.fire_unit_events();
    units.drain_requests();
    rt.eval("t", "Log = {}").unwrap();
}

fn guild(guild_id: u64) -> GuildIdentity {
    GuildIdentity { realm_id: REALM, guild_id }
}

fn operation(guild_id: u64, op: u8, arg_u32: u32, arg_u64: u64, arg_str: &str) -> R {
    R::GuildOperation(GuildOperation { guild: guild(guild_id), arg_u32, arg_u64, arg_str: arg_str.into(), op })
}

#[test]
fn guild_commands() {
    let (rt, units) = runtime();
    says(&rt, &units, &[("/ginvite Bob", "2 T1bdc8"), ("/wpquit", "2 T44fd1"), ("/comquit", "2 T99713"), ("/cquit c1", "2 T3aba6")]);
    let created = |guild_type, name: &str, ranks: [u32; 3]| {
        let [master, council, member] = ranks.map(text);
        R::GuildCreate(GuildCreate {
            registrar_unit_id: 0,
            charter: GuildCharterData {
                guild_type,
                name: name.into(),
                master_rank_name: master.as_str().into(),
                council_rank_name: council.as_str().into(),
                member_rank_name: member.as_str().into(),
                ..Default::default()
            },
        })
    };
    sends(&rt, &units, [
        ("/gaccept", R::GuildInviteRespond(GuildInviteRespond { accepted: true })),
        ("/gdecline", R::GuildInviteRespond(GuildInviteRespond { accepted: false })),
        ("/gregister 1 Night  Watch", created(1, "Night Watch", [0x244ad, 0x38595, 0x38596])),
        ("/cregister Knitting Club", created(2, "Knitting Club", [0x3abbf, 0x3abc0, 0x3abc1])),
        ("/wpregister 1 Raiders", created(3, "Raiders", [0x44b50, 0x44b51, 0x44b52])),
    ]);
    says(&rt, &units, &[("/gregister Watch", "2 T1b9aa"), ("/cregister", "2 T3aa23"), ("/comregister Us", "")]);

    guilds(&rt, &units);
    let g = |op, a, b, s: &str| operation(GUILD, op, a, b, s);
    sends(&rt, &units, [
        ("/gdisband confirm", g(1, 0, 0, "")),
        ("/ginvite Bob Smith", g(8, 0, 0, "Bob Smith")),
        ("/gquit", g(10, 0, 0, "")),
        ("/gpromote Bob", g(6, 0, 0, "Bob")),
        ("/gdemote Bob", g(7, 0, 0, "Bob")),
        ("/gkick Bob", g(9, 0, 0, "Bob")),
        ("/gmaster Bob", g(0x15, 0, 1, "Bob")),
        ("/gaddrank 3 \"Old Guard\"", g(2, 2, 0, "Old Guard")),
        ("/grenamerank 3 New", g(0xf, 2, 0, "New")),
        ("/gremoverank 3", g(3, 2, 0, "")),
        ("/grank 2 council", g(4, 1, 1 << 8 | 1 << 12, "")),
        ("/grank 2 Invite", g(4, 1, 0, "")),
        ("/gvote yes", g(5, 0, 1, "")),
        ("/gvote NO", g(5, 0, 0, "")),
        ("/gvote Bob Smith", g(5, 0, 0, "Bob Smith")),
        ("/gnameplate", g(0x10, 0, 0, "")),
        ("/grankBank 2 1 7 on off on", g(0x17, 1, 0b01_1010 << 6 | 0b10_1111, "")),
        ("/grankBankMoney 2 5000000000", g(0x18, 1, 5_000_000_000, "")),
        ("/grankBankRepair 2 70", g(0x1e, 1, 70, "")),
        ("/gpurchasePerk 3 confirm", g(0x19, 0, 3, "")),
        ("/gactivatePerk 3 confirm", R::GuildActivatePerk(GuildActivatePerk {
            guild: guild(GUILD),
            reserved_10: 0,
            perk_id: 3,
            reserved_20: "".into(),
            operation: 0x1a,
        })),
        ("/gmotd Raid at 8", g(0x1b, 0, 0, "Raid at 8")),
        ("/gmotd", g(0x1b, 0, 0, "")),
        ("/gnote alt", g(0x1c, 0, 0, "alt")),
        ("/gtax on", g(0x1d, 0, 7, "")),
        ("/gtax off", g(0x1d, 0, 6, "")),
        ("/gmoney -50", R::GuildBankTransferMoney(GuildBankTransferMoney { guild: guild(GUILD), money_delta: -50i64 as u64 })),
        ("/gbanktab 2", R::GuildBankOpenTab(GuildBankOpenTab { guild: guild(GUILD), tab_location: 101 })),
        ("/wpbanktab 2", R::GuildBankOpenTab(GuildBankOpenTab { guild: guild(WAR_PARTY), tab_location: 201 })),
        ("/gbanktabname 1 Mats", R::GuildRenameBankTab(GuildRenameBankTab {
            guild: guild(GUILD),
            reserved_10: 0,
            tab_location: 100,
            new_name: "Mats".into(),
            operation: 0x16,
        })),
        ("/wpkick Bob", operation(WAR_PARTY, 9, 0, 0, "Bob")),
        ("/wpmotd", operation(WAR_PARTY, 0x1b, 0, 0, "")),
        ("/cominvite Bob", operation(COMMUNITY, 8, 0, 0, "Bob")),
        ("/comdisband Confirm", operation(COMMUNITY, 1, 0, 0, "")),
        ("/comvote no", operation(COMMUNITY, 5, 0, 0, "")),
        ("/commaster Bob", operation(COMMUNITY, 0x15, 0, 1, "Bob")),
    ]);
    // How they are used.
    says(&rt, &units, &[
        ("/gdisband", "2 T1d8de"),
        ("/ginvite", "2 T1b9ab"),
        ("/gaddrank 3", "2 T1d8df"),
        ("/gremoverank", "2 T1d8e0"),
        ("/grank 2", "2 /grank [ranks | invite | council]"),
        ("/grank 2 nonsense", "2 /grank [ranks | invite | council]"),
        ("/grank 11 invite", "2 /grank [ranks | invite | council]"),
        ("/crank c1", "2 /grank [ranks | invite]"),
        ("/gvote", "2 T1b9b2"),
        ("/gvote maybe", "2 T1b9b2"),
        ("/grankBank 2 1 8 on on on", "2 T4fc79"),
        ("/grankBank 2 3 1 on on on", "2 T4fc79"),
        ("/grankBank 2 1 1 on on maybe", "2 T4fc79"),
        ("/gmoney", "2 T504f5"),
        ("/gtax", "2 T6fa70"),
        ("/gpurchasePerk 3", "2 buys 'Bank Tab'"),
        ("/gpurchasePerk", "2 buys ''"),
        ("/gbankDeposit 1 0 1", "2 T47f74"),
        ("/wpinvite", "2 T44fd3"),
        ("/wpaddrank", "2 T44fe0"),
        ("/comdisband", "2 T996d0"),
        ("/comdisband yes", "2 T996d0"),
        ("/comnote", "2 T996e6"),
        ("/comvote", "2 T996de"),
    ]);
}

#[test]
fn circle_commands() {
    let (rt, units) = runtime();
    guilds(&rt, &units);
    let command = rt.eval("t", "for _, c in ipairs(ChatSystemLib.GetChannels()) do if c:GetType() == 17 then return c:GetCommand() end end");
    assert_eq!(command.unwrap()[0].to_string().unwrap(), "c1");
    let c = |op, a, b, s: &str| operation(CIRCLE, op, a, b, s);
    sends(&rt, &units, [
        ("/cinvite c1 Bob Smith", c(8, 0, 0, "Bob Smith")),
        ("/cmaster C1 Bob", c(0x15, 0, 1, "Bob")),
        ("/cquit c1", c(10, 0, 0, "")),
        ("/cdisband c1 confirm", c(1, 0, 0, "")),
        ("/caddrank c1 3 Old", c(2, 2, 0, "Old")),
        ("/cremoverank c1 3", c(3, 2, 0, "")),
        ("/crank c1 2 invite", c(4, 1, 0, "")),
        ("/cvote c1 yes", c(5, 0, 1, "")),
        ("/cvote c1 Bob Smith", c(5, 0, 0, "Bob Smith")),
        ("/cmotd c1 Tea at 5", c(0x1b, 0, 0, "Tea at 5")),
        ("/cmotd c1", c(0x1b, 0, 0, "")),
        // The client's own slip.
        ("/cnote c1 knits", c(0x1c, 0, 0, "c1 knits")),
    ]);
    says(&rt, &units, &[
        ("/cinvite c1", "2 T3aa5b"),
        ("/cinvite c2 Bob", "2 T3aba6"),
        ("/cquit", "2 T3ab71"),
        ("/cdisband c1", "2 T3aae1"),
        ("/cvote c1", "2 T3aae0"),
        ("/cmotd", "2 T68a0a"),
        ("/cnote c9 x", "2 T3aba6"),
        ("/crank c9 2 invite", "2 T3aba6"),
    ]);
}

#[test]
fn rolls() {
    let (rt, units) = runtime();
    let roll = |min_roll, max_roll| R::RandomRoll(RandomRollRequest { min_roll, max_roll, ..Default::default() });
    sends(&rt, &units, [
        ("/roll", roll(1, 100)),
        ("/random 20", roll(1, 20)),
        ("/roll 5 9", roll(5, 9)),
        ("/roll 0 1000000", roll(0, 1_000_000)),
    ]);
    // What comes of it, for the player and the members of their group.
    let rolled = |id| {
        units.apply(&AnyMessage::RandomRollResult(RandomRollResult { roller: who(id), min_roll: 1, max_roll: 20, roll_result: 7 }));
        run(&rt, &units, "/unfriend").1
    };
    assert_eq!([rolled(PLAYER), rolled(9)], ["2 Ann Self rolls 7 (1-20) ", ""]);
    group(&units, 1);
    assert_eq!(rolled(9), "2 Cy rolls 7 (1-20) ");
    let none = ["/roll 0", "/roll 9 5", "/roll 1000001", "/roll 1 2 3", "/roll -5", "/roll x", "/roll 99999999999"];
    says(&rt, &units, &none.map(|l| (l, "")));
}

#[test]
fn assist_says_why_not() {
    let (rt, units) = runtime();
    says(&rt, &units, &[("/assist", "2 T58cb6"), ("/assist Zed", "2 Could not find player named 'Zed'.")]);
    // No factions here, so nobody is a friend but one of the same party.
    target(&rt, &units, MOB);
    says(&rt, &units, &[("/assist", "2 T58db7"), ("/assist \"Bob Smith\"", "2 T58db7")]);
    for id in [PLAYER, BOB] {
        units.update(id, |u| (u.group_id, u.faction) = (5, 1));
    }
    says(&rt, &units, &[("/assist \"bob smith\"", "2 T58cb8")]);
    units.update(BOB, |u| u.target = PLAYER);
    let (sent, _) = run(&rt, &units, "/assist \"Bob Smith\"");
    assert_eq!(sent, [R::Target(TargetUnitChanged { target_unit_id: PLAYER })]);
    // The key goes by the target.
    let key = |of| {
        target(&rt, &units, of);
        units.assist();
        run(&rt, &units, "/unfriend Bob").1
    };
    assert_eq!([key(0), key(MOB), key(BOB)], ["2 T58db7", "2 T58db7", ""]);
    assert_eq!(units.player_target(), PLAYER);
}

#[test]
fn the_rest() {
    let (rt, units) = runtime();
    units.set_player_position([1.0, -2.005, 300.5]);
    units.set_player_yaw(std::f32::consts::FRAC_PI_2);
    says(&rt, &units, &[
        ("/stuck", "ToggleStuckWindow"),
        ("/bug", "ToggleErrorDialog"),
        ("/error", "ToggleErrorDialog"),
        ("/ticket", "TogglePlayerTicketWindow"),
        ("/cfconfig", "CombatFloaters_Configure"),
        ("/uievent Mine", "Mine"),
        ("/loc", "2 1.00 -2.01 300.50 90.00"),
        ("/time", "2 The time is 0:0:0"),
        ("/GetSpec", "2 Current character spec index is 1."),
        ("/GetStance", "2 Current stance is 0."),
        ("/SetSpec 9", "SpecChanged 9 1"),
        ("/forfeit", ""),
        ("/inspect", ""),
        ("/inspect Zed", ""),
        ("/votesurrender", ""),
        ("/follow", ""),
        ("/eval Log[#Log + 1] = 'ran'", "ran"),
        ("/str hello $(target.name)", "3 hello "),
        ("/strq 5 x", ""),
    ]);
    assert_eq!(units.take_clipboard().as_deref(), Some("1.00 -2.01 300.50 90.00\r\n"));
    assert_eq!(units.take_clipboard(), None);
    let (_, failed) = run(&rt, &units, "/eval nil()");
    assert!(failed.starts_with("3 nil(): "), "{failed}");
    let inspect = |target_unit_id| R::InspectUnit(InspectUnitRequest { target_unit_id });
    sends(&rt, &units, [
        ("/suggest more hats", R::SubmitSuggestion(SubmitSuggestion { suggestion: "more hats".into() })),
        ("/duel", R::DuelInitiate(DuelInitiate {})),
        ("/inspect bob smith", inspect(BOB)),
        ("/ptrcopy", R::PtrCharacterCopy(InitiatePTRCharacterCopyInWorld {})),
        ("/pvptoggle", R::TogglePvpFlags(TogglePvpFlags { enable_pvp: true })),
        ("/raidinfo", R::RaidInfoRequest(RaidInfoRequest {})),
        ("/resetinstances", R::ResetInstancesSlashRequest(ResetInstancesSlashRequest {})),
        ("/played", R::PlayedTime(PlayedTimeRequest {})),
    ]);
    target(&rt, &units, MOB);
    sends(&rt, &units, [("/inspect", inspect(MOB))]);
    says(&rt, &units, &[("/str a $(target.name), $(self.name)", "3 a Skeech, Ann Self")]);
    // The alternate target, and back to it.
    says(&rt, &units, &[("/AlternateTarget", "AlternateTargetUnitChanged unit"), ("/AlternateTarget", "")]);
    target(&rt, &units, BOB);
    assert_eq!(run(&rt, &units, "/TargetAlternateTarget").0, [R::Target(TargetUnitChanged { target_unit_id: MOB })]);
    says(&rt, &units, &[("/ClearAlternateTarget", "AlternateTargetUnitChanged nil")]);
}

#[test]
fn emotes() {
    let (rt, units) = runtime();
    let emote = |line: &str, now| {
        units.set_clock(now);
        let (sent, log) = run(&rt, &units, line);
        match sent.as_slice() {
            [R::Emote(m)] => (Some((m.emote_id, m.target_unit_id, m.has_target)), log),
            [] => (None, log),
            other => panic!("{line}: {other:?}"),
        }
    };
    let says = |s: &str| format!("27 {s}");
    assert_eq!(emote("/dance", 0), (Some((34, 0, false)), says("You dance.")));
    // Once in 250 ms.
    assert_eq!(emote("/dance", 249), (None, String::new()));
    assert_eq!(emote("/dance Bob Smith", 250), (Some((34, BOB, true)), says("You dance for Bob Smith.")));
    assert_eq!(emote("/dance Zed", 500), (Some((34, 0, true)), says("You dance for nobody.")));
    target(&rt, &units, PLAYER);
    assert_eq!(emote("/dance", 750), (Some((34, PLAYER, true)), says("You dance for yourself.")));
    units.update(PLAYER, |u| u.in_combat = true);
    assert_eq!(emote("/dance", 1000), (None, String::new()));

    let seen = |unit_id, target_unit_id, has_target, silent| {
        units.apply(&AnyMessage::UnitEmote(UnitEmote { emote_id: 34, seed: 1, unit_id, target_unit_id, has_target, silent }));
        run(&rt, &units, "/unfriend Bob").1
    };
    assert_eq!(seen(BOB, 0, false, false), says("Bob Smith dances."));
    assert_eq!(seen(BOB, PLAYER, true, false), says("Bob Smith dances for you."));
    assert_eq!(seen(BOB, MOB, true, false), says("Bob Smith dances for Skeech."));
    assert_eq!(seen(MOB, 77, true, false), says("Skeech dances for nobody."));
    assert_eq!(seen(BOB, 0, false, true), "");
    // One that changes how a unit stands does nothing to a rider.
    units.update(BOB, |u| u.riding = (99, 0, 0));
    assert_eq!(seen(BOB, 0, false, false), "");
}
