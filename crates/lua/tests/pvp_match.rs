//! The PvP state of a match (0x05E5..0x05EA, 0x05EE), `MatchingGameLib.GetPvpMatchState`, the kill feed (0x05E7) with its
//! name lookups, and the matching messages that only tell the chat or raise an event.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::chat::ChatChannelRow;
use openstar_lua::content_finder::{ContentFinderData, MatchingGameMapRow, MatchingGameTypeRow};
use openstar_lua::openstar_rules::{FormulaRow, Formulas};
use openstar_lua::openstar_wire::{
    AnyMessage, CharacterIdentity, CharacterInfoReply, CharacterInfoRequest, ChatCharacterIdentity, GroupInfo,
    GroupJoined, GroupMember, GroupMemberInfo, HideInstanceGameModeDialog, ItemCharacterIdentity, MatchJoined, MatchLeft,
    MatchReady, MatchReadyResponse, MatchRoleCheckMemberNotice, MatchStoppedLookingForReplacements, MatchVoteKickBegin,
    MatchVoteKickFailed,
    MatchVoteKickResult, MatchVoteSurrenderBegin, MatchVoteSurrenderResult, MatchingEligibilityUpdate,
    MatchingPvpInactivityAlert, PvpDeathmatchPoolUpdate, PvpKillCreature, PvpKillEnvironment, PvpKillNotification,
    PvpKillParticipant, PvpKillParticipantBody, PvpKillPlayer, PvpMatchFinished, PvpMatchStateInit, PvpMatchStateUpdate,
    PvpMatchTeamInfo, QueueResult, RoleCheckStarted, ShowInstanceRestrictedDialog, WString,
};
use openstar_lua::{ClientRequest, LuaRuntime, MatchingGameLib, UnitState, Units};

const PLAYER: u32 = 0x10;

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let arena = MatchingGameTypeRow {
        id: 4,
        match_type: 3,
        flags: 1,
        team_size: 3,
        preparation_ms: 30_000,
        match_ms: 1_800_000,
        rules: 2,
        rules_data_1: 7,
        ..Default::default()
    };
    // A battleground without a pool of lives, and a dungeon.
    let other = |id, match_type| MatchingGameTypeRow { id, match_type, flags: 1, ..Default::default() };
    let map = |id, game_type_id| MatchingGameMapRow { id, game_type_id, ..Default::default() };
    let data = ContentFinderData {
        maps: vec![map(73, 4), map(74, 5), map(75, 6)],
        types: HashMap::from([(4, arena), (5, other(5, 0)), (6, other(6, 1))]),
        ..Default::default()
    };
    let formula = |n| {
        let mut row = FormulaRow::default();
        row.ints[0] = n;
        row
    };
    let texts: openstar_lua::communicator::TextLookup = Arc::new(|id| {
        let text = match id {
            0x6c => "Unknown",
            0x4b85c => "Role check started...",
            0x4b787 => "$1n has not selected a role.",
            0x4b788 => "$1n has selected: $2n",
            0x72a66 => "Tank, DPS",
            0x6034e => "Vote to kick $1n initiated.",
            0x6034f => "Vote kick failed.",
            0x634f9 => "You must wait $1t until you can initiate another vote kick.",
            0x66d3a => "You must wait $1t before you can kick that player.",
            0x57bbd => "You have left the queue.",
            0x79244 => "You must wait $1t before you can vote disband.",
            0x79241 => "Vote to disband initiated.",
            0x57ba6 => "You are already in a game.",
            _ => return None,
        };
        Some(text.to_string())
    });
    let system = ChatChannelRow { id: 2, flags: 0x8, name: "System".into(), ..Default::default() };
    let units = Rc::new(
        Units::new(Formulas::from_rows([(656, formula(300_000)), (618, formula(60_000))]))
            .with_content_finder(data)
            .with_chat_channels(vec![system])
            .with_chat_text_opt(Some(texts))
            .with_creature_names(HashMap::from([(900, "Turret".to_string())])),
    );
    units.insert(PLAYER, UnitState { character: Some((1, 1)), name: "Me".into(), ..UnitState::default() });
    units.set_player(Some(PLAYER));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(MatchingGameLib).unwrap();
    rt.eval(
        "t",
        "require 'MatchingGameLib' Log = {} Obj = {} \
         for _, e in ipairs({'PVPMatchStateUpdated', 'PVPMatchFinished', 'PVPMatchTeamInfoUpdated', \
         'PVPDeathmatchPoolUpdated', 'MatchingPvpInactivityAlert', 'PvpKillNotification', 'MatchingRoleCheckStarted', \
         'MatchVoteKickBegin', 'MatchVoteKickEnd', 'MatchingEligibilityChanged', 'ShowInstanceRestrictedDialog', \
         'HideInstanceGameModeDialog', 'MatchingCancelPendingGame'}) do \
           Obj['On' .. e] = function(_, ...) local a = {e} \
             for i = 1, select('#', ...) do local v = select(i, ...) \
               a[#a + 1] = tostring(type(v) == 'table' and v.strCharacterName or type(v) == 'number' and string.format('%.0f', v) or v) end \
             Log[#Log + 1] = table.concat(a, ':') end \
           Apollo.RegisterEventHandler(e, 'On' .. e, Obj) end \
         function Obj:OnChat(channel, t) local s = '' \
           for _, seg in ipairs(t.arMessageSegments) do s = s .. seg.strText end Log[#Log + 1] = '[' .. s .. ']' end \
         Apollo.RegisterEventHandler('ChatMessage', 'OnChat', Obj)",
    )
    .unwrap();
    (rt, units)
}

fn eval(rt: &LuaRuntime, code: &str) -> String {
    rt.eval("t", code).unwrap().iter().map(|v| format!("{v:?}")).collect::<Vec<_>>().join(" ")
}

fn log(rt: &LuaRuntime) -> String {
    rt.fire_unit_events();
    rt.eval("t", "local s = table.concat(Log, ' ') Log = {} return s").unwrap()[0].to_string().unwrap()
}

const STATE: &str = "local s = MatchingGameLib.GetPvpMatchState() if not s then return nil end \
     local lives = s.tLivesRemaining or {} \
     return s.eState, s.eMyTeam, s.eRules, string.format('%.1f', s.fTimeRemaining), lives[MatchingGameLib.Team.Team1], \
     lives[MatchingGameLib.Team.Team2], s.nMaxLives, s.tTeams and (s.tTeams[0] and 'named' or 'none')";

#[test]
fn an_arena_from_its_preparation_to_its_end() {
    let (rt, units) = runtime();
    units.set_clock(100_000);
    assert_eq!(eval(&rt, STATE), "Nil");
    units.apply(&AnyMessage::MatchJoined(MatchJoined { game_map_id: 73 }));
    units.apply(&AnyMessage::PvpMatchStateInit(PvpMatchStateInit { my_team: 1, state: 1, elapsed_ms: 10_000 }));
    assert_eq!(log(&rt), "PVPMatchStateUpdated:1:20");
    units.set_clock(105_000);
    assert_eq!(eval(&rt, STATE), "Integer(1) Integer(1) Integer(2) String(\"15.0\") Integer(0) Integer(0) Integer(7) String(\"none\")");
    // A phase that outlasts its length has nothing left.
    units.set_clock(200_000);
    assert_eq!(eval(&rt, "return MatchingGameLib.GetPvpMatchState().fTimeRemaining"), "Integer(0)");
    units.apply(&AnyMessage::PvpMatchStateUpdate(PvpMatchStateUpdate { state: 2, elapsed_ms: 0 }));
    let lives = PvpDeathmatchPoolUpdate { team1_lives_remaining: 6, team2_lives_remaining: 5 };
    units.apply(&AnyMessage::PvpDeathmatchPoolUpdate(lives));
    let names = ["Alphas", ""].map(WString::from);
    units.apply(&AnyMessage::PvpMatchTeamInfo(PvpMatchTeamInfo { team_names: names, team_ratings: [1500, 1400] }));
    units.apply(&AnyMessage::MatchingPvpInactivityAlert(MatchingPvpInactivityAlert { remaining_time_ms: 30_000 }));
    assert_eq!(
        log(&rt),
        "PVPMatchStateUpdated:2:1800 PVPDeathmatchPoolUpdated:6:5 PVPMatchTeamInfoUpdated MatchingPvpInactivityAlert:30000"
    );
    assert_eq!(
        eval(&rt, STATE),
        r#"Integer(2) Integer(1) Integer(2) String("1800.0") Integer(6) Integer(5) Integer(7) String("named")"#
    );
    let finished = PvpMatchFinished { winner: 1, end_reason: 0, team1_rating_delta: -12, team2_rating_delta: 12 };
    units.apply(&AnyMessage::PvpMatchFinished(finished));
    assert_eq!(log(&rt), "PVPMatchFinished:1:0:-12:12");
    const TEAMS: &str = "local s = '' for i = 0, 1 do local t = MatchingGameLib.GetPvpMatchState().tTeams[i] \
         s = s .. i .. t.strName .. t.nRating .. '/' .. t.nDelta .. ' ' end \
         return s, math.floor(MatchingGameLib.GetPvpMatchState().fTimeRemaining + 0.5)";
    assert_eq!(eval(&rt, TEAMS), r#"String("0Alphas1500/-12 11400/12 ") Integer(300)"#);
    units.apply(&AnyMessage::MatchLeft(MatchLeft::default()));
    assert_eq!(eval(&rt, STATE), "Nil");
    // The state outlives the match it came with, until the next one's; only a pool of lives and an Arena add to it.
    units.apply(&AnyMessage::MatchJoined(MatchJoined { game_map_id: 74 }));
    assert_eq!(eval(&rt, STATE), "Integer(3) Integer(1) Integer(0) String(\"300.0\") Nil Nil Nil Nil");
    // A dungeon has none.
    units.apply(&AnyMessage::MatchJoined(MatchJoined { game_map_id: 75 }));
    assert_eq!(eval(&rt, STATE), "Nil");
}

fn player(id: u64, class_id: u8) -> PvpKillParticipant {
    let character = ItemCharacterIdentity { realm_id: 1, character_id: id };
    PvpKillParticipant { body: PvpKillParticipantBody::Player(PvpKillPlayer { character, class_id }) }
}

fn kill(killer: PvpKillParticipant, victim: PvpKillParticipant, death_reason: u8) -> AnyMessage {
    AnyMessage::PvpKillNotification(PvpKillNotification { killer, victim, victim_team: 1, death_reason })
}

fn answer(units: &Units, result: u8, id: u64, name: &str) {
    let character = ChatCharacterIdentity { realm_id: 1, character_id: id };
    let name = name.encode_utf16().collect();
    units.apply(&AnyMessage::CharacterInfoReply(CharacterInfoReply { result, character, name, ..Default::default() }));
}

#[test]
fn kills_wait_for_their_names_in_order() {
    let (rt, units) = runtime();
    units.entered_world();
    let ask = |id| {
        let character = ChatCharacterIdentity { realm_id: 1, character_id: id };
        ClientRequest::CharacterInfo(CharacterInfoRequest { kind: 10, character })
    };
    // The player killed someone out of sight, then a turret did.
    units.apply(&kill(player(1, 5), player(2, 1), 0));
    let turret = PvpKillCreature { unit_id: 0x99, creature_id: 900 };
    let turret = PvpKillParticipant { body: PvpKillParticipantBody::Creature(turret) };
    units.apply(&kill(turret, player(1, 5), 1));
    assert_eq!(units.drain_requests(), [ask(2)]);
    assert_eq!(log(&rt), "");
    answer(&units, 0, 2, "Ann");
    assert_eq!(log(&rt), "PvpKillNotification:Ann:0:Me:5:1 PvpKillNotification:Me:1:Turret:23:1");
    // The name is kept; a fall has no killer.
    let fall = PvpKillParticipant { body: PvpKillParticipantBody::Environment(PvpKillEnvironment { unknown_0: false }) };
    units.apply(&kill(fall, player(2, 1), 2));
    assert_eq!(log(&rt), "PvpKillNotification:Ann:2:Unknown:23:1");
    assert!(units.drain_requests().is_empty());
    // A name the server does not have holds nothing up.
    units.apply(&kill(player(3, 1), player(4, 1), 0));
    answer(&units, 1, 3, "");
    assert_eq!(units.drain_requests(), [ask(3), ask(4)]);
    answer(&units, 0, 4, "Bo");
    assert_eq!(log(&rt), "PvpKillNotification:Bo:0:Unknown:1:1");
}

fn who(character_id: u64) -> ItemCharacterIdentity {
    ItemCharacterIdentity { realm_id: 1, character_id }
}

fn join(units: &Units) {
    let id = |character_id| CharacterIdentity { realm_id: 1, character_id };
    let member = |(n, name): (u64, &str)| GroupMember {
        identity: id(n),
        info: GroupMemberInfo { name: WString::from(name), ..Default::default() },
        ..Default::default()
    };
    let members = [(1, "Me"), (2, "Ann"), (3, "Bo")].map(member).into();
    let group = GroupInfo { group_id: 9, flags: 8, max_size: 5, members, leader: id(1), ..Default::default() };
    units.apply(&AnyMessage::GroupJoined(GroupJoined { self_identity: id(1), group }));
}

#[test]
fn the_role_check_and_the_votes_tell_the_chat() {
    let (rt, units) = runtime();
    join(&units);
    units.apply(&AnyMessage::RoleCheckStarted(RoleCheckStarted { roles_required: true }));
    assert_eq!(log(&rt), "[Role check started...] MatchingRoleCheckStarted:true");
    assert_eq!(eval(&rt, "return MatchingGameLib.IsRoleCheckActive()"), "Boolean(true)");
    for (id, role_mask) in [(2, 5), (3, 0), (7, 1)] {
        units.apply(&AnyMessage::MatchRoleCheckMemberNotice(MatchRoleCheckMemberNotice { member: who(id), role_mask }));
    }
    assert_eq!(log(&rt), "[Ann has selected: Tank, DPS] [Bo has not selected a role.]");
    // The one who starts a vote kick is told, but not asked.
    let begin = |a, b| AnyMessage::MatchVoteKickBegin(MatchVoteKickBegin { initiator: who(a), target: who(b) });
    units.apply(&begin(1, 3));
    assert_eq!(log(&rt), "[Vote to kick Bo initiated.]");
    units.apply(&begin(2, 3));
    assert_eq!(log(&rt), "MatchVoteKickBegin:Bo [Vote to kick Bo initiated.]");
    units.apply(&AnyMessage::MatchVoteKickFailed(MatchVoteKickFailed {}));
    assert_eq!(log(&rt), "MatchVoteKickEnd [Vote kick failed.]");
    let result = |result_code, cooldown_ms| MatchVoteKickResult { result_code, cooldown_ms };
    units.apply(&AnyMessage::MatchVoteKickResult(result(20, 90_000)));
    units.apply(&AnyMessage::MatchVoteKickResult(result(24, 5000)));
    units.apply(&AnyMessage::MatchVoteKickResult(result(1, 0)));
    units.apply(&AnyMessage::MatchVoteSurrenderBegin(MatchVoteSurrenderBegin {}));
    let refused = MatchVoteSurrenderResult { result_code: 31, cooldown_ms: 90_000 };
    units.apply(&AnyMessage::MatchVoteSurrenderResult(refused));
    let said = log(&rt);
    assert!(said.starts_with("[You must wait 01:30 until you can initiate another vote kick.] \
        [You must wait 00:05 before you can kick that player.] [You are already in a game.]"), "{said}");
    assert!(said.ends_with("[Vote to disband initiated.] [You must wait 01:30 before you can vote disband.]"), "{said}");
    units.apply(&AnyMessage::QueueResult(QueueResult { result: 1, update_code: 2 }));
    assert_eq!(log(&rt), "[You are already in a game.]");
    units.apply(&AnyMessage::MatchStoppedLookingForReplacements(MatchStoppedLookingForReplacements {}));
    assert_eq!(log(&rt), "[You have left the queue.]");
}

#[test]
fn answering_the_ready_check() {
    let (rt, units) = runtime();
    let ready = |allies_pending| {
        units.apply(&AnyMessage::MatchReady(MatchReady { match_type: 1, allies_pending, enemies_pending: 0 }));
    };
    let respond = |rt: &LuaRuntime, accept: bool| {
        rt.eval("t", &format!("openstar_test_respond({accept})")).map(|_| ()).unwrap();
    };
    // The button's click, without a window.
    let u = Rc::clone(&units);
    let f = rt.lua().create_function(move |_, accept: bool| Ok(u.respond_to_pending_game(accept))).unwrap();
    rt.lua().globals().set("openstar_test_respond", f).unwrap();
    respond(&rt, true);
    assert!(units.drain_requests().is_empty(), "no game is pending");
    ready(5);
    respond(&rt, true);
    assert_eq!(units.drain_requests(), [ClientRequest::MatchReadyResponse(MatchReadyResponse { accept: true })]);
    // It waits for the others, and answers once.
    assert_eq!(eval(&rt, "return MatchingGameLib.IsPendingGame()"), "Boolean(true)");
    respond(&rt, false);
    assert!(units.drain_requests().is_empty());
    ready(5);
    respond(&rt, false);
    assert_eq!(units.drain_requests(), [ClientRequest::MatchReadyResponse(MatchReadyResponse { accept: false })]);
    assert_eq!(log(&rt), "MatchingCancelPendingGame");
    assert_eq!(eval(&rt, "return MatchingGameLib.IsPendingGame()"), "Boolean(false)");
}

#[test]
fn eligibility_is_throttled_and_the_portal_dialogs_open_and_close() {
    let (rt, units) = runtime();
    units.set_clock(5000);
    for eligibility_flags in [1, 2, 3] {
        units.apply(&AnyMessage::MatchingEligibilityUpdate(MatchingEligibilityUpdate { eligibility_flags }));
    }
    assert_eq!(log(&rt), "MatchingEligibilityChanged");
    units.set_clock(6000);
    assert_eq!(log(&rt), "MatchingEligibilityChanged");
    assert_eq!(units.matching().eligibility_flags, 3);
    let portal_unit_id = 7;
    units.apply(&AnyMessage::ShowInstanceRestrictedDialog(ShowInstanceRestrictedDialog { portal_unit_id }));
    units.apply(&AnyMessage::HideInstanceGameModeDialog(HideInstanceGameModeDialog { portal_unit_id }));
    assert_eq!(log(&rt), "ShowInstanceRestrictedDialog HideInstanceGameModeDialog:false");
}
