//! The queue, reward and eligibility methods of `Game.MatchMakingEntry` (`openstar_lua::match_entry`).

use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::content_finder::{
    ContentFinderData, MatchWorldRow, MatchingGameMapRow, MatchingGameTypeRow, MatchingRandomRewardRow,
};
use openstar_lua::match_entry::RandomReward;
use openstar_lua::openstar_rules::{FormulaRow, Formulas};
use openstar_lua::openstar_wire::{
    AnyMessage, CharacterIdentity, GroupInfo, GroupJoined, GroupMember, GroupMemberInfo, LeaveQueue, LeaveQueueAsGroup,
    MatchFinished, MatchJoined, MatchReady, MatchingAverageWaitTimeUpdate, MatchingRatedPvpState, QueueJoined,
    QueueState, RewardRotationEntry, RewardRotationGrant, RewardRotationGrantsSnapshot, RewardRotationsUpdate,
};
use openstar_lua::reward_rotation::{ContentLinks, EssenceRow, ModifierRow, RewardRotationTables};
use openstar_lua::{ClientRequest, LuaRuntime, MatchMakingEntryLib, MatchMakingLib, MatchingGameLib, UnitState, Units};

const PLAYER: u32 = 0x10;

/// Two Dungeons (maps 70 and 71 of game type 1, team of 5), a Battleground (72, type 3), an Arena of 3 (type 4), a
/// Warplot (type 5) and a PrimeLevelDungeon (75, type 6).
fn data() -> ContentFinderData {
    let game_type = |id, match_type, team_size| MatchingGameTypeRow {
        id,
        match_type,
        team_size,
        flags: 1,
        min_level: 10,
        max_level: 50,
        ..Default::default()
    };
    let map = |id, game_type_id, world_id| MatchingGameMapRow {
        id,
        game_type_id,
        world_id,
        flags: 1,
        name: format!("Map{id}"),
        ..Default::default()
    };
    let types = [game_type(1, 1, 5), game_type(3, 0, 10), game_type(4, 3, 3), game_type(5, 4, 30), game_type(6, 10, 5)];
    ContentFinderData {
        maps: vec![map(70, 1, 2000), map(71, 1, 2001), map(72, 3, 2002), map(75, 6, 2003), map(76, 4, 2001)],
        types: types.into_iter().map(|t| (t.id, t)).collect(),
        worlds: HashMap::from([
            (2000, MatchWorldRow { reward_rotation_content_id: 12, ..Default::default() }),
            (2001, MatchWorldRow::default()),
        ]),
        random_rewards: vec![MatchingRandomRewardRow {
            match_type: 1,
            item: 9000,
            count: 1,
            currency: 1,
            amount: 250_000,
            xp: 125_000,
            item_scaled: 0,
            count_scaled: 0,
            currency_scaled: 1,
            amount_scaled: 125_000,
            xp_scaled: 62_500,
            difficulty: 0,
        }],
        ..Default::default()
    }
}

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let mut cap = FormulaRow::default();
    cap.ints[0] = 50;
    let essence = EssenceRow { currency: 7, min_level: 0, difficulty_flags: 3 };
    let multiplier = |value| ModifierRow { property: 38, data: 0, value, min_level: 0, difficulty_flags: 3 };
    let tables = RewardRotationTables {
        contents: HashMap::from([(12, 1), (46, 1)]),
        essences: HashMap::from([(5, essence)]),
        modifiers: HashMap::from([(6, multiplier(2.0)), (7, multiplier(3.0))]),
        links: HashMap::from([(46, ContentLinks { normal_match_types: vec![1], ..Default::default() })]),
        ..Default::default()
    };
    let units = Rc::new(
        Units::new(Formulas::from_rows([(0x91, cap)])).with_content_finder(data()).with_reward_rotation_tables(tables),
    );
    units.insert(PLAYER, UnitState { level: 20, class_id: 1, character: Some((1, 1)), ..UnitState::default() });
    units.set_player(Some(PLAYER));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(MatchingGameLib).unwrap();
    rt.register(MatchMakingLib).unwrap();
    rt.register(MatchMakingEntryLib).unwrap();
    // `R` the random Dungeon entry, `D` and `E` maps 70 and 71, `B` the Battleground, `A` the Arena, `W` the Warplot and
    // `P` the PrimeLevelDungeon.
    rt.eval(
        "t",
        "require 'MatchingGameLib' require 'MatchMakingLib' require 'MatchMakingEntry' \
         local e = MatchMakingLib.GetMatchMakingEntries \
         R, D, E = e(1)[1], e(1)[2], e(1)[3] B, A, W, P = e(0)[1], e(3)[1], e(4)[1], e(10)[1]",
    )
    .unwrap();
    (rt, units)
}

fn eval(rt: &LuaRuntime, code: &str) -> String {
    rt.eval("t", code).unwrap().iter().map(|v| format!("{v:?}")).collect::<Vec<_>>().join(" ")
}

fn queued(units: &Units, match_type: u8, maps: &[u32], game_type: u16, options: u32, as_group: bool) {
    let m = QueueJoined {
        match_type,
        game_map_ids: maps.to_vec(),
        unknown_14: game_type,
        options,
        as_group,
        queued_ms_ago: 4000,
        unknown_24: 90_000,
        unknown_28: 5,
        ..Default::default()
    };
    units.apply(&AnyMessage::QueueJoined(m));
}

fn unqueue(units: &Units) {
    let m = QueueState { update_code: 2, current_match_type: 16, role_check_type: 16, ..Default::default() };
    units.apply(&AnyMessage::QueueState(m));
}

/// A group of the player (1) and the members up to `count`, led by `leader`.
fn join(units: &Units, count: u64, leader: u64) {
    let who = |character_id| CharacterIdentity { realm_id: 1, character_id };
    let info = GroupMemberInfo { level: 20, ..Default::default() };
    let member = |id| GroupMember { identity: who(id), info: info.clone(), ..Default::default() };
    let group = GroupInfo {
        group_id: 9,
        max_size: 5,
        members: (1..=count).map(member).collect(),
        leader: who(leader),
        ..Default::default()
    };
    units.apply(&AnyMessage::GroupJoined(GroupJoined { self_identity: who(1), group }));
}

const QUEUED: &str = "local s = '' for _, m in ipairs({R, D, E, B, A, W}) do \
     s = s .. (m:IsQueued() and 1 or 0) .. (m:IsQueuedAsGroup() and 'g' or '') .. ' ' end return s";

#[test]
fn is_queued_goes_by_what_the_entry_stands_for() {
    let (rt, units) = runtime();
    assert_eq!(eval(&rt, "return R:IsRandom(), D:GetInfo().strName, E:GetInfo().strName"),
        r#"Boolean(true) String("Map70") String("Map71")"#);
    assert_eq!(eval(&rt, QUEUED), r#"String("0 0 0 0 0 0 ")"#);
    // Map 70 alone, as a group.
    queued(&units, 1, &[70], 0, 0x40, true);
    assert_eq!(eval(&rt, QUEUED), r#"String("0 1g 0 0 0 0 ")"#);
    // A random queue (option bit 0) of the entry's difficulty (0x100).
    queued(&units, 1, &[], 0, 0x1, false);
    assert_eq!(eval(&rt, QUEUED), r#"String("1 0 0 0 0 0 ")"#);
    queued(&units, 1, &[], 0, 0x101, false);
    assert_eq!(eval(&rt, QUEUED), r#"String("0 0 0 0 0 0 ")"#);
    // An Arena goes by its game type.
    queued(&units, 3, &[], 4, 0, true);
    queued(&units, 0, &[72], 0, 0, false);
    assert_eq!(eval(&rt, QUEUED), r#"String("0 0 0 1 1g 0 ")"#);
    // So does one queued by a map of that type.
    queued(&units, 3, &[72], 0, 0, false);
    assert_eq!(eval(&rt, QUEUED), r#"String("0 0 0 1 0 0 ")"#);
    queued(&units, 3, &[76], 0, 0, false);
    assert_eq!(eval(&rt, QUEUED), r#"String("0 0 0 1 1 0 ")"#);
    // The current match's entry is no queue.
    let mut m = QueueState { update_code: 2, current_match_type: 3, role_check_type: 16, ..Default::default() };
    m.queued[3] = 1;
    units.apply(&AnyMessage::QueueState(m));
    assert_eq!(eval(&rt, QUEUED), r#"String("0 0 0 0 0 0 ")"#);
}

#[test]
fn times_and_roles_of_a_queue() {
    let (rt, units) = runtime();
    units.set_clock(10_000);
    const TIMES: &str = "return string.format('%.3f %.1f', D:GetTimeInQueue(), D:GetAverageWaitTime()), table.concat(D:GetQueuedRoles(), ',')";
    // With no queue the start reads -1: the whole clock and one more.
    assert_eq!(eval(&rt, TIMES), r#"String("10.001 0.0") String("")"#);
    queued(&units, 1, &[70], 0, 0, false);
    units.set_clock(12_000);
    assert_eq!(eval(&rt, TIMES), r#"String("6.000 90.0") String("0,2")"#);
    // 0x0628 brings a new average.
    let wait = |match_type| MatchingAverageWaitTimeUpdate { match_type, wait_time_ms: 30_000 };
    units.apply(&AnyMessage::MatchingAverageWaitTimeUpdate(wait(1)));
    units.apply(&AnyMessage::MatchingAverageWaitTimeUpdate(wait(16)));
    assert_eq!(eval(&rt, "return string.format('%.1f', D:GetAverageWaitTime())"), r#"String("30.0")"#);
    let fired: Vec<_> = units.drain_ui_events().into_iter().map(|e| e.name).collect();
    assert_eq!(fired, ["MatchingJoinQueue", "MatchingAverageWaitTimeUpdated"]);
}

#[test]
fn leaving_one_queue() {
    let (rt, units) = runtime();
    const LEAVE: &str = "D:LeaveQueue() D:LeaveQueueAsGroup()";
    eval(&rt, LEAVE);
    assert!(units.drain_requests().is_empty());
    queued(&units, 1, &[70], 0, 0, false);
    eval(&rt, LEAVE);
    assert_eq!(units.drain_requests(), [ClientRequest::LeaveQueue(LeaveQueue { match_type: 1 })]);
    // A group's queue is the leader's to leave.
    queued(&units, 1, &[70], 0, 0, true);
    join(&units, 3, 2);
    eval(&rt, LEAVE);
    assert!(units.drain_requests().is_empty());
    join(&units, 3, 1);
    eval(&rt, LEAVE);
    assert_eq!(units.drain_requests(), [ClientRequest::LeaveQueueAsGroup(LeaveQueueAsGroup { match_type: 1 })]);
    // Not while a game waits for its players.
    units.apply(&AnyMessage::MatchReady(MatchReady { match_type: 1, allies_pending: 5, enemies_pending: 0 }));
    eval(&rt, LEAVE);
    assert!(units.drain_requests().is_empty());
}

#[test]
fn may_the_entry_be_queued() {
    let (rt, units) = runtime();
    const CAN: &str = "local s = '' for _, m in ipairs({R, D, A, P}) do s = s .. m:CanQueue() .. '/' .. \
         m:CanQueueAsGroup() .. '/' .. (m:DoesGroupMeetRequirements() and 1 or 0) .. ' ' end return s";
    // An Arena needs a group (7), and so does the PrimeLevelDungeon until 0x05B0 lets it be queued.
    assert_eq!(eval(&rt, CAN), r#"String("0/7/0 0/7/0 7/7/0 7/7/0 ")"#);
    units.apply(&AnyMessage::MatchingRatedPvpState(MatchingRatedPvpState { enabled: true }));
    assert_eq!(eval(&rt, "return P:CanQueue()"), "Integer(0)");
    units.apply(&AnyMessage::MatchingRatedPvpState(MatchingRatedPvpState { enabled: false }));
    // A group of 3: not the leader (7); then the PrimeLevelDungeon wants all 5 (51), an Arena its team (10).
    join(&units, 3, 2);
    assert_eq!(eval(&rt, "return D:CanQueueAsGroup(), D:DoesGroupMeetRequirements()"), "Integer(7) Boolean(true)");
    join(&units, 3, 1);
    assert_eq!(eval(&rt, CAN), r#"String("0/0/1 0/0/1 7/10/0 7/51/0 ")"#);
    // Below the level range (2), in a queue (14), in a match (1).
    units.update(PLAYER, |u| u.level = 5);
    assert_eq!(eval(&rt, "return D:CanQueue()"), "Integer(2)");
    units.update(PLAYER, |u| u.level = 20);
    queued(&units, 1, &[70], 0, 0, false);
    assert_eq!(eval(&rt, "return D:CanQueue()"), "Integer(14)");
    unqueue(&units);
    let m = QueueState { update_code: 2, current_match_type: 1, role_check_type: 16, ..Default::default() };
    units.apply(&AnyMessage::QueueState(m));
    units.apply(&AnyMessage::MatchJoined(MatchJoined { game_map_id: 70 }));
    assert_eq!(eval(&rt, "return D:CanQueue(), D:CanQueueAsGroup(), D:IsCurrentGame(), E:IsCurrentGame()"),
        "Integer(1) Integer(7) Boolean(true) Boolean(false)");
    units.apply(&AnyMessage::MatchFinished(MatchFinished {}));
    assert_eq!(eval(&rt, "return D:CanQueueAsGroup()"), "Integer(0)");
}

#[test]
fn hash_tells_entries_apart() {
    let (rt, _units) = runtime();
    assert_eq!(eval(&rt, "return R:GetMatchHash(), D:GetMatchHash(), W:GetMatchHash(), R.GetMatchHash(5)"),
        format!("Integer({}) Integer({}) Integer({}) Integer(-1)", 1 << 24, 1 << 24 | 1 << 12 | 70, 4 << 24 | 5 << 12));
}

#[test]
fn a_random_reward_grows_with_the_level() {
    let row = data().random_rewards[0];
    let full = RandomReward { item: Some((9000, 1)), money: Some((1, 250_000)), xp: Some(125_000) };
    assert_eq!(row.at_level(50, 50), full);
    assert_eq!(row.at_level(20, 50), RandomReward { item: None, money: Some((1, 50_000)), xp: Some(25_000) });
    let (rt, units) = runtime();
    const REWARD: &str = "local r = R:GetReward() \
         return r.itemReward, r.nItemCount, r.monReward:GetAmount(), r.monReward:GetMoneyType(), r.nXpEarned";
    assert_eq!(eval(&rt, REWARD), "Nil Nil Integer(50000) Integer(1) Integer(25000)");
    units.update(PLAYER, |u| u.level = 50);
    assert_eq!(eval(&rt, REWARD), "Nil Integer(1) Integer(250000) Integer(1) Integer(125000)");
    // Only a random entry has one.
    assert_eq!(eval(&rt, "return D:GetReward(), A:GetReward()"), "Nil Nil");
}

#[test]
fn rotation_rewards_by_world_or_type() {
    let (rt, units) = runtime();
    // Map 71's world and a game type have no content; map 70's and the random entry's have, still without a rotation.
    assert_eq!(eval(&rt, "return E:GetRotationRewards(), A:GetRotationRewards(), D.GetRotationRewards(1)"),
        "Nil Nil Integer(-1)");
    const REWARDS: &str = "local s = '' for _, m in ipairs({D, R}) do local r = m:GetRotationRewards() \
         s = s .. tostring(r.bRewardsLocked) .. #r.arRewards .. (r.arRewards[1] and '=' .. r.arRewards[1].nRewardType or '') \
         .. ' ' end return s";
    assert_eq!(eval(&rt, REWARDS), r#"String("false0 false0 ")"#);
    let entry = |entry_id, content_id| RewardRotationEntry {
        entry_id,
        content_id,
        days_remaining: 1.0,
        reward_kind: 2,
        reward_id: 5,
    };
    let entries = vec![entry(1, 12), entry(2, 46)];
    units.apply(&AnyMessage::RewardRotationsUpdate(RewardRotationsUpdate { entries }));
    assert_eq!(eval(&rt, REWARDS), r#"String("false1=2 false1=2 ")"#);
    // What the player was granted for a content settles its rewards: an essence with the multipliers not used up.
    let grant = |reward_kind, reward_id, granted_flags| RewardRotationGrant {
        content_type: 1,
        content_id: 12,
        reward_id,
        reward_kind,
        granted_flags,
    };
    let grants = vec![grant(2, 5, 1), grant(3, 6, 0), grant(3, 7, 1)];
    units.apply(&AnyMessage::RewardRotationGrantsSnapshot(RewardRotationGrantsSnapshot { grants }));
    assert_eq!(eval(&rt, REWARDS), r#"String("true1=2 false1=2 ")"#);
    assert_eq!(
        eval(&rt, "local r = D:GetRotationRewards().arRewards[1] \
                   return r.bAlreadyGranted, string.format('%.1f', r.nMultiplier), r.nSecondsRemaining, r.bGranted"),
        r#"Boolean(false) String("2.0") Nil Nil"#
    );
}

#[test]
fn pvp_rating_by_kind_of_game() {
    let (rt, _units) = runtime();
    // No record is known: the default rating for each kind, in the table of `GetPvpRatingByType`.
    assert_eq!(eval(&rt, "return A:GetPvpRating().nRating, D:GetPvpRating().nWins, A:IsMatchTeamQueued()"),
        "Integer(0) Integer(0) Boolean(false)");
}
