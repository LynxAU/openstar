//! The queue, reward and eligibility methods of `Game.MatchMakingEntry` (the object is [`crate::content_finder`]'s
//! [`MatchEntry`]), over the match manager's queues ([`crate::matching`]).
//!
//! An entry is a queue's by its `MatchType` alone in `GetTimeInQueue`, `GetAverageWaitTime`, `GetQueuedRoles`,
//! `IsQueuedAsGroup`, `LeaveQueue` and `LeaveQueueAsGroup`; these take type 16 for a value that is no entry. `IsQueued`
//! also wants the map, the game type or the random queue the entry stands for.
//!
//! `GetReward` (`FUN_14073b390`) gives a random entry's `MatchingRandomReward.tbl` row, scaled by the player's level below
//! the level cap; `GetRotationRewards` (`FUN_14073c340`) what the reward rotation holds for the entry
//! ([`crate::reward_rotation`]).

use mlua::{Lua, Table, UserDataMethods, Value};
use openstar_wire::{LeaveQueue, LeaveQueueAsGroup};

use crate::content_finder::{entry_of, MatchEntry, MatchingRandomRewardRow};
use crate::matching::{INVALID_GAME, NO_MATCH_TYPE};
use crate::money::Money;
use crate::unit::{units, ClientRequest, Units};

/// `QueueEntry::options` bit 0: a random queue (`FUN_14073bc90`).
const OPTION_RANDOM: u32 = 0x1;
/// `QueueEntry::options` 0x100: a veteran one.
const OPTION_VETERAN: u32 = 0x100;

/// The `MatchType`s whose random reward goes by the entry's veteran flag (`FUN_14073b390`'s mask): Dungeon, Adventure,
/// Shiphand and 13 to 15. Any other's is the row of difficulty 0.
const REWARD_BY_DIFFICULTY: u32 = 0xe106;

/// `GameFormula.tbl` row whose `dataint0` is the level cap (`FUN_140200220(0x91)`), and the cap without it.
const LEVEL_CAP_FORMULA: (u32, u32) = (0x91, 50);

/// Currency types end here (`FUN_14073b390` compares with 0xf).
const CURRENCY_TYPES: u32 = 0xf;

/// `MatchQueueResult.NotInGroup`.
const NOT_IN_GROUP: u32 = 7;

/// What `GetReward` puts in its table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RandomReward {
    /// `itemReward` (an `Item2` id) and `nItemCount`.
    pub item: Option<(u32, u32)>,
    /// `monReward`: currency type and amount.
    pub money: Option<(u32, i64)>,
    /// `nXpEarned`.
    pub xp: Option<u32>,
}

impl MatchingRandomRewardRow {
    /// The reward at `level` with the level cap `cap`: the row's own values from the cap on, below it the level-scale
    /// columns with the money and the experience times `level / cap`, rounded down.
    pub fn at_level(&self, level: u32, cap: u32) -> RandomReward {
        let scaled = level < cap;
        let share = level as f32 / cap as f32;
        let part = |v: u32| if scaled { (v as f32 * share).floor() as i64 } else { i64::from(v) };
        let (item, count, currency, amount, xp) = if scaled {
            (self.item_scaled, self.count_scaled, self.currency_scaled, self.amount_scaled, self.xp_scaled)
        } else {
            (self.item, self.count, self.currency, self.amount, self.xp)
        };
        let amount = part(amount);
        RandomReward {
            item: (item != 0 && count != 0).then_some((item, count)),
            money: (amount != 0 && currency < CURRENCY_TYPES).then_some((currency, amount)),
            xp: (xp != 0).then(|| part(xp) as u32),
        }
    }
}

impl Units {
    /// The entry's `MatchType`, 16 for no entry.
    fn entry_type(entry: Option<&MatchEntry>) -> u32 {
        entry.map_or(NO_MATCH_TYPE, |e| e.match_type)
    }

    /// `GetTimeInQueue` (`FUN_14073b8f0`): the ms since the type's queue began, 0 for a start ahead of the clock. With
    /// no queue the start reads -1, so the client gives its whole clock and one more.
    pub fn entry_queue_ms(&self, entry: Option<&MatchEntry>) -> u32 {
        let start = self.matching().queues.get(&Self::entry_type(entry)).map_or(u32::MAX, |q| q.queued_at);
        let elapsed = self.clock().wrapping_sub(start);
        if (start.wrapping_sub(self.clock()) as i32) < 1 { elapsed } else { 0 }
    }

    /// `GetAverageWaitTime` (`FUN_14073a9c0`): the type's average wait in ms, 0 with no queue.
    pub fn entry_average_wait_ms(&self, entry: Option<&MatchEntry>) -> u32 {
        self.matching().queues.get(&Self::entry_type(entry)).map_or(0, |q| q.average_wait_ms)
    }

    /// `IsQueued` (`FUN_14073bc90`). Never for the current match's type (but Battleground, 0, is not left out by that
    /// test). A random entry needs its type's queue to be a random one (option bit 0) of its difficulty (option 0x100
    /// against the veteran flag); an entry of an Arena, Warplot or OpenArena (3, 4, 6) its game type queued, any other
    /// its map.
    ///
    /// **PROVISIONAL**: `FUN_1405bfb90` (type, game type id) and `FUN_1405bfc70` (type, map id) were not read. They are
    /// taken to look for the id in the type's entry (`+0x38`, `+0x28`), and not to count the current match's, as the
    /// check of a random entry does (`FUN_1405bfb30`).
    pub fn is_entry_queued(&self, entry: &MatchEntry) -> bool {
        let s = self.matching();
        let kind = entry.match_type;
        if kind != 0 && kind == s.match_type {
            return false;
        }
        let Some(queue) = s.queues.get(&kind).filter(|q| !q.current) else { return false };
        match (&entry.map, &entry.game_type) {
            (None, None) => {
                queue.options & OPTION_RANDOM != 0
                    && u32::from(queue.options & OPTION_VETERAN != 0) == entry.veteran
            }
            (_, game_type) if matches!(kind, 3 | 4 | 6) => {
                game_type.as_ref().is_some_and(|t| t.id == queue.game_type_id)
            }
            (map, _) => map.as_ref().is_some_and(|m| queue.game_map_ids.contains(&m.id)),
        }
    }

    /// `IsQueuedAsGroup` (`FUN_14073be50`): the type's queue is a group's, and [`is_entry_queued`](Self::is_entry_queued).
    pub fn is_entry_queued_as_group(&self, entry: &MatchEntry) -> bool {
        let as_group = self.matching().is_type_queued_as_group(entry.match_type);
        as_group && self.is_entry_queued(entry)
    }

    /// `LeaveQueue` (`FUN_14073bf80` -> `FUN_1405c35d0`): 0x05B5 for the entry's type when it is queued (not as the
    /// current match) and not as a group, and no game is pending.
    pub fn leave_entry_queue(&self, entry: Option<&MatchEntry>) {
        let kind = Self::entry_type(entry);
        let leave = {
            let s = self.matching();
            s.is_type_queued(kind) && !s.is_type_queued_as_group(kind) && !s.is_pending_game()
        };
        if leave {
            self.push_request(ClientRequest::LeaveQueue(LeaveQueue { match_type: kind as u8 }));
        }
    }

    /// `LeaveQueueAsGroup` (`FUN_14073c040` -> `FUN_1405c3660`): 0x05B6 for the entry's type when it was queued as a
    /// group, no game is pending and the player leads the group (`spec/protocol/0x05B6`).
    pub fn leave_entry_queue_as_group(&self, entry: Option<&MatchEntry>) {
        let kind = Self::entry_type(entry);
        let leave = {
            let s = self.matching();
            s.is_type_queued_as_group(kind) && !s.is_pending_game()
        };
        if leave && self.groups().player_is_leader() {
            self.push_request(ClientRequest::LeaveQueueAsGroup(LeaveQueueAsGroup { match_type: kind as u8 }));
        }
    }

    /// `CanQueue` (`FUN_14073c570`) and `CanQueueAsGroup` (`FUN_14073c670`): the `MatchQueueResult` of the checks a
    /// queue request makes ([`validate_queue`](Self::validate_queue)) for the entry's game type and map, the
    /// `MatchType` being theirs. As a group, `NotInGroup` without leading the primary group or in a match not over.
    pub fn can_queue_entry(&self, entry: &MatchEntry, as_group: bool) -> u32 {
        if as_group && !self.can_queue_as_group() {
            return NOT_IN_GROUP;
        }
        let game_type = entry.game_type.as_ref().map_or(0, |t| t.id);
        let maps: Vec<u32> = entry.map.iter().map(|m| m.id).collect();
        self.validate_queue(&mut { NO_MATCH_TYPE }, game_type, &maps, as_group)
    }

    /// `GetReward`'s row and scaling (`FUN_14073b390`): for a random entry alone.
    ///
    /// **PROVISIONAL**: `FUN_1405c2d40(type, difficulty)` was not read; it is taken to give the row whose
    /// `matchTypeEnum` and `worldDifficultyEnum` are those (the table has at most one).
    pub fn random_reward(&self, entry: &MatchEntry) -> Option<RandomReward> {
        if !entry.is_random() {
            return None;
        }
        let by_difficulty = entry.match_type < 16 && REWARD_BY_DIFFICULTY >> entry.match_type & 1 != 0;
        let difficulty = u32::from(by_difficulty && entry.veteran != 0);
        let row = self
            .content_finder
            .random_rewards
            .iter()
            .find(|r| r.match_type == entry.match_type && r.difficulty == difficulty)?;
        let cap = self.formulas().int(LEVEL_CAP_FORMULA.0, 0, LEVEL_CAP_FORMULA.1);
        Some(row.at_level(self.player_level(), cap))
    }

    /// `GetRotationRewards`' `RewardRotationContent.tbl` id (`FUN_14073c340`): the map's world's
    /// `rewardRotationContentId`; for a random entry its type's in `MatchTypeRewardRotationContent.tbl`, by the
    /// veteran flag; none for an entry of a game type alone, or an id of 0.
    fn rotation_content(&self, entry: &MatchEntry) -> Option<u32> {
        let id = match (&entry.map, &entry.game_type) {
            (Some(m), _) => self.content_finder.worlds.get(&m.world_id)?.reward_rotation_content_id,
            (None, Some(_)) => return None,
            (None, None) => self.match_type_rotation_content(entry.match_type, entry.veteran != 0)?,
        };
        (id != 0).then_some(id)
    }

    /// `GetPvpRating`'s rating type (`FUN_14073b2b0`, `MatchMakingLib.RatingType`): Arenas by their team size (2, 3, 5),
    /// 4 for a Warplot, 3 for a RatedBattleground, and 5, a type with no rating, for anything else.
    fn entry_rating_type(entry: Option<&MatchEntry>) -> i64 {
        let Some(t) = entry.and_then(|e| e.game_type.as_ref()) else { return 5 };
        match (t.match_type, t.team_size) {
            (3, 2) => 0,
            (3, 3) => 1,
            (3, 5) => 2,
            (4, _) => 4,
            (5, _) => 3,
            _ => 5,
        }
    }
}

/// `GetMatchHash` (`FUN_14073c0b0`): `(veteran << 7 | type) << 24 | game type id << 12 | map id` as a signed number, -1
/// for no entry.
pub fn match_hash(entry: Option<&MatchEntry>) -> i32 {
    let Some(e) = entry else { return -1 };
    let game_type = e.game_type.as_ref().map_or(0, |t| t.id);
    let map = e.map.as_ref().map_or(0, |m| m.id);
    ((u32::from(e.veteran != 0) << 7 | e.match_type) << 24 | game_type << 12 | map) as i32
}

/// Ms as the seconds the client gives (`(float)ms * 0.001`).
fn seconds(ms: u32) -> f64 {
    f64::from(ms as f32 * 0.001)
}

/// `GetReward`'s table: `itemReward` (left out for an item the client does not know) with `nItemCount`, `monReward` and
/// `nXpEarned`.
fn reward_table(lua: &Lua, r: &RandomReward) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    if let Some((item, count)) = r.item {
        if crate::item::data(lua).items.contains_key(&item) {
            t.set("itemReward", crate::item::LuaItem::Data(item))?;
        }
        t.set("nItemCount", count)?;
    }
    if let Some((money_type, amount)) = r.money {
        t.set("monReward", Money { amount, money_type: money_type as i32, ..Money::default() })?;
    }
    if let Some(xp) = r.xp {
        t.set("nXpEarned", xp)?;
    }
    Ok(t)
}

/// `GetRotationRewards` (`FUN_14073c340`): -1 for no entry, nil without a rotation content id, else a table.
///
/// **PROVISIONAL**: `FUN_140639060`, which fills the table, was not read. `arRewards` and `bRewardsLocked` are the keys
/// the stock MatchMaker reads: the first is taken to be the list `GameLib.GetRewardRotation` gives for the content (the
/// addon shows both the same way), left out with no rotation; the second, which marks the rewards of the match the
/// player is in as settled, is always false here, as nothing known sets it.
fn rotation_rewards(lua: &Lua, entry: Option<&MatchEntry>) -> mlua::Result<Value> {
    let Some(entry) = entry else { return Ok(Value::Number(-1.0)) };
    let Some(u) = units(lua) else { return Ok(Value::Nil) };
    let Some(content) = u.rotation_content(entry) else { return Ok(Value::Nil) };
    let t = lua.create_table()?;
    if let Some(rewards) = crate::reward_rotation::content_rewards(lua, &u, content, entry.veteran != 0)? {
        t.set("arRewards", rewards)?;
    }
    t.set("bRewardsLocked", false)?;
    Ok(Value::Table(t))
}

/// Adds the methods to the object. Each takes any value for its entry, as the client's `FUN_140056ab0` does.
pub(crate) fn add_methods<M: UserDataMethods<MatchEntry>>(m: &mut M) {
    // FUN_14073a930: `FUN_1405c2fd0` finds nothing against it; false for no entry.
    m.add_function("DoesGroupMeetRequirements", |lua, this: Value| {
        Ok(entry_of(&this).zip(units(lua)).is_some_and(|(e, u)| {
            u.group_meets_requirements(e.match_type, e.game_type.as_ref(), e.map.as_ref()) == 0
        }))
    });
    m.add_function("GetAverageWaitTime", |lua, this: Value| {
        Ok(units(lua).map_or(0.0, |u| seconds(u.entry_average_wait_ms(entry_of(&this).as_ref()))))
    });
    m.add_function("GetTimeInQueue", |lua, this: Value| {
        Ok(units(lua).map_or(0.0, |u| seconds(u.entry_queue_ms(entry_of(&this).as_ref()))))
    });
    // FUN_14073b2b0: the table of `MatchMakingLib.GetPvpRatingByType`.
    m.add_function("GetPvpRating", |lua, this: Value| {
        crate::pvp_rating::rating_table(lua, Units::entry_rating_type(entry_of(&this).as_ref()))
    });
    m.add_function("GetReward", |lua, this: Value| {
        let reward = entry_of(&this).zip(units(lua)).and_then(|(e, u)| u.random_reward(&e));
        reward.map(|r| reward_table(lua, &r)).transpose()
    });
    // FUN_14073b9c0: the entry's map is the current match's (`mgr + 0x108`); false without a map.
    m.add_function("IsCurrentGame", |lua, this: Value| {
        let map = entry_of(&this).and_then(|e| e.map);
        Ok(map.zip(units(lua)).is_some_and(|(m, u)| m.id == u.matching().game_map_id))
    });
    // FUN_14073ba40: `guild + 0x230` of the player's guild of the entry's kind (an arena team by its size, a war party).
    // **PROVISIONAL**: that word is not kept here, so no team is queued.
    m.add_function("IsMatchTeamQueued", |_, _: Value| Ok(false));
    m.add_function("IsQueued", |lua, this: Value| {
        Ok(entry_of(&this).zip(units(lua)).is_some_and(|(e, u)| u.is_entry_queued(&e)))
    });
    m.add_function("IsQueuedAsGroup", |lua, this: Value| {
        Ok(entry_of(&this).zip(units(lua)).is_some_and(|(e, u)| u.is_entry_queued_as_group(&e)))
    });
    m.add_function("LeaveQueue", |lua, this: Value| {
        if let Some(u) = units(lua) {
            u.leave_entry_queue(entry_of(&this).as_ref());
        }
        Ok(())
    });
    m.add_function("LeaveQueueAsGroup", |lua, this: Value| {
        if let Some(u) = units(lua) {
            u.leave_entry_queue_as_group(entry_of(&this).as_ref());
        }
        Ok(())
    });
    m.add_function("GetMatchHash", |_, this: Value| Ok(match_hash(entry_of(&this).as_ref())));
    // FUN_14073c150: the role indices of the queue's mask, an empty list with no queue.
    m.add_function("GetQueuedRoles", |lua, this: Value| {
        let kind = Units::entry_type(entry_of(&this).as_ref());
        let roles = units(lua).and_then(|u| u.matching().queues.get(&kind).map(|q| q.roles)).unwrap_or(0);
        lua.create_sequence_from((0..3).filter(|r| roles >> r & 1 != 0))
    });
    m.add_function("GetRotationRewards", |lua, this: Value| rotation_rewards(lua, entry_of(&this).as_ref()));
    // FUN_14073c570 / FUN_14073c670: 9 `InvalidGame` for no entry.
    for (name, as_group) in [("CanQueue", false), ("CanQueueAsGroup", true)] {
        m.add_function(name, move |lua, this: Value| {
            Ok(entry_of(&this).zip(units(lua)).map_or(INVALID_GAME, |(e, u)| u.can_queue_entry(&e, as_group)))
        });
    }
}
