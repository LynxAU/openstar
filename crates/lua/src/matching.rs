//! The client's match state (`CMatchingManager`, `DAT_140c65b98`, `spec/rules/group-finder.md` §1.1) and the
//! `MatchingGameLib` getters that read it.
//!
//! Kept here: the current match's `MatchingGameMap` row (`+0x108`), its `MatchType` (`+0x10c`, 16 for none), the
//! role-check match type and flag (`+0x110`, `+0xa4`), and the in-instance and finished flags (`+0x150`, `+0x154`),
//! from 0x05C6 MatchJoined, 0x05BF MatchEntered, 0x05C0 MatchExited, 0x05BE MatchFinished, 0x05DC MatchLeft and
//! 0x05E3 QueueState; and the queue entries (`+0x40`, a map by `MatchType` whose header is `+0x48`) that 0x05E3's
//! queued bits create and remove and 0x05DF QueueJoined fills, with `MatchingJoinQueue` / `MatchingLeaveQueue`, and
//! `MatchMakingLib.IsQueuedForMatching` / `IsQueuedAsGroupForMatching` over them; and the pending game (`+0xa8..+0xb8`
//! and its ready timer `+0xc0`) from 0x05CA MatchReady, 0x05C4 MatchReadyInProgress, 0x05CC PendingMemberUpdate,
//! 0x05BC MatchReadyCancel, 0x05C6 and 0x05E1 QueueResult, with `MatchingGameLib.IsPendingGame`.
//!
//! `MatchingGameLib.IsInPvpGame` reads the current match's game type, and `MatchMakingLib.GetQueuedEntries` lists
//! the queue entries as `Game.MatchMakingEntry` objects.
//!
//! The surrender vote: the vote-running flag (`+0x148`) from 0x0621 MatchVoteSurrenderBegin and 0x061F
//! MatchVoteSurrenderEnd, the cooldown 0x0623 MatchVoteSurrenderResult caches (`+0x128..+0x130`), and
//! `MatchingGameLib.InitiateVoteToSurrender`, which sends 0x05D3; `MatchingGameLib.LeaveGame` sends 0x05DA. The
//! player's own penalties (`+0x60..+0x9c`) come from 0x05D9 MatchingPenaltyUpdate, and
//! `MatchMakingLib.GetPenalizedPartyMembers` reads them with the group members' (`group`, 0x0436).
//!
//! The current match's entry (`GetQueueEntry` / `GetSelectedEntry`, `FUN_14076a080`), `GetPendingInfo`, the group
//! queue checks (`CanQueueAsGroup`, `CanLeaveQueueAsGroup`), `GetEligibleRoles`, the role check's answers (0x05B2),
//! `LeaveAllQueues` (0x05B4), `TransferIntoMatch` (0x0606), the queue results' texts (`GetMatchQueueResultString`,
//! `FUN_1405c42c0`), the replacement search (`+0x14c`, 0x05F2 / 0x0604, requests 0x05D5 / 0x0602), the vote kick
//! (`+0x138` / `+0x140`, 0x0614 and its ends 0x060D / 0x0612 / 0x061A, requests 0x05D1 / 0x0617), the surrender
//! ballot (0x0624) and the Warplot plugs (`+0x1a0`, 0x0958) are kept here too.
//!
//! The personal PvP ratings (`+0x20`) and `GetPvpRatingByType` are in [`crate::pvp_rating`].
//!
//! `MatchMakingLib.Queue` / `QueueAsGroup` (`FUN_14076c830`) send 0x05F8 / 0x05F9 for random entries and 0x05EF /
//! 0x05F3 for maps and game types, after the checks of `FUN_1405c48e0` and `DoesGroupMeetRequirements`
//! (`FUN_1405c2fd0`), with the options masked by the per-`MatchType` capability table `DAT_140b51560`
//! ([`behavior_flags`], [`option_mask`]).
//!
//! The role check begins with 0x05F1 RoleCheckStarted, and 0x0600 tells what a member chose; 0x0628 brings a queue's
//! average wait, 0x05B8 the eligibility flags (`+0xa0`), 0x05B0 the word at `+0x1b0`. The ready window's buttons answer
//! with 0x05C8 ([`Units::respond_to_pending_game`]).
//!
//! The PvP state of the current match (phase, teams, lives, kill feed) is in [`crate::pvp_match`], the methods of
//! `Game.MatchMakingEntry` in [`crate::match_entry`].
//!
//! The messages' lines go to the system chat channel ([`Units::system_text`]), as `FUN_140003890` posts them.
//!
//! Not yet: arena teams, the flag at `world + 0x558` the chat lines set, and 0x05DF's unit check against `GameFormula`
//! 0x346 (`FUN_14039cce0`).

use std::collections::BTreeMap;

use mlua::{Lua, Table, Value};
use openstar_wire::{
    ItemCharacterIdentity, LeaveAllQueues, LeaveGame, LookForMatchReplacements, MatchCastVoteKick,
    MatchCastVoteSurrender, MatchEntered, MatchJoined, MatchReady, MatchReadyInProgress, MatchReadyResponse,
    MatchRoleCheckMemberNotice, MatchVoteKickBegin, MatchVoteKickInitiate, MatchVoteKickResult, MatchVoteSurrenderInitiate,
    MatchVoteSurrenderResult, MatchingAverageWaitTimeUpdate, MatchingEligibilityUpdate, MatchingPenaltyUpdate,
    MatchingRoleCheckResponse, PendingMemberUpdate, QueueForMatch, QueueJoined, QueuePartyForMatch, QueueRandomMatch,
    QueueRandomPartyMatch, QueueResult, QueueState, RoleCheckStarted, StopLookingForMatchReplacements, TransferIntoMatch,
    WarplotBattleStateUpdate,
};

use crate::content_finder::{entry_of, is_pvp_type, MatchEntry, MatchingGameMapRow, MatchingGameTypeRow};
use crate::pvp_match::PvpMatch;
use crate::ui_event::EventArg;
use crate::ui_throttle::Throttled;
use crate::weasel::Arg;

use crate::module::ApiModule;
use crate::unit::{units, ClientRequest, Units};

/// `MatchType` 16: no match.
pub const NO_MATCH_TYPE: u32 = 16;

/// `LocalizedText` 0x6c, the name `GetPenalizedPartyMembers` gives a member the name cache lacks.
const UNKNOWN_NAME_TEXT: u32 = 0x6c;

/// What `MatchMakingLib.GetPenalizedPartyMembers` reports ([`Units::penalized_party_members`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PenalizedParty {
    /// `bSelfPenalized`.
    pub self_penalized: bool,
    /// `arPenalized`.
    pub names: Vec<String>,
    /// The longest penalty in ms (`fPenaltyDuration` is this * 0.001).
    pub max_ms: u32,
}

/// `GameFormula.tbl` row whose `dataint0` is the ready timer in ms (`FUN_140200220(0x26a)`).
const READY_FORMULA: u32 = 618;

/// `GameFormula.tbl` row the PvP season values come from (`FUN_140200220(0x4ba)`).
const PVP_SEASON_FORMULA: u32 = 0x4ba;

/// The `MatchType`s a surrender (or disband) vote may be started in: 1 Dungeon, 2 Adventure, 4 Warplot and 8
/// (the mask 0x116 `FUN_1405c1480` and `FUN_1407694b0` test).
const SURRENDER_TYPES: u32 = 0x116;

/// `behavior_flags` (`+0x0c`) of the per-`MatchType` capability rows at `DAT_140b51560` (spec/rules/group-finder.md
/// §2.1, read from the binary's `.rdata`; 16-byte rows `{matchType, category, option_mask, behavior_flags}`): 0x001
/// `TransferIntoMatch`, 0x002 `LookForReplacements`, 0x100 queueing again from a finished match (`FUN_1405c2fd0`),
/// 0x200 the queue checks of `mgr + 0x1b0` ([`Matching::unknown_1b0`]). A type of 16 or more reads the row before
/// the table (`DAT_140b51550`: `{0x10, 0, 0, 0}`), so [`behavior_flags`] gives 0 for it.
const BEHAVIOR_FLAGS: [u32; 16] =
    [0x030, 0x50b, 0x00b, 0x00c, 0x074, 0x030, 0x028, 0x030, 0x101, 0x001, 0x209, 0x001, 0x209, 0x00b, 0x10b, 0x101];

/// `option_mask` (`+0x08`) of the same rows: the queue options (0x20 / 0x40 mercenary or not, 0x80 do not find
/// others, 0x100 veteran) a queue request of the type may carry (`FUN_14076c830`). 0 past the table.
const OPTION_MASK: [u32; 16] =
    [0x005, 0x115, 0x115, 0x004, 0x066, 0x005, 0x004, 0x005, 0x185, 0x185, 0x184, 0x184, 0x184, 0x115, 0x115, 0x185];

/// `behavior_flags` bit 0x001: `TransferIntoMatch` sends 0x0606.
const BEHAVIOR_TRANSFER: u32 = 0x001;
/// `behavior_flags` bit 0x002: the match may look for replacements.
const BEHAVIOR_REPLACEMENTS: u32 = 0x002;
/// `behavior_flags` bit 0x100: a group may queue again from a finished match of the type (`FUN_1405c2fd0`).
const BEHAVIOR_REQUEUE: u32 = 0x100;
/// `behavior_flags` bit 0x200: queueing needs `mgr + 0x1b0` (solo) or a full group (`FUN_1405c47e0`, `FUN_1405c4690`,
/// `FUN_1405c2fd0`).
const BEHAVIOR_NEEDS_1B0: u32 = 0x200;

/// A `MatchType`'s `behavior_flags`, 0 past the table.
pub fn behavior_flags(match_type: u32) -> u32 {
    BEHAVIOR_FLAGS.get(match_type as usize).copied().unwrap_or(0)
}

/// A `MatchType`'s `option_mask`, 0 past the table.
pub fn option_mask(match_type: u32) -> u32 {
    OPTION_MASK.get(match_type as usize).copied().unwrap_or(0)
}

/// The class's role mask (`FUN_14076b770`, `FUN_1405c36e0`; bit 0 Tank, 1 Healer, 2 DPS): Warrior, Engineer and
/// Stalker (1, 2, 5) 0x5; Esper, Medic and Spellslinger (3, 4, 7) 0x6; any other (0x17 with no player) none.
pub fn class_role_mask(class_id: u32) -> u32 {
    match class_id {
        1 | 2 | 5 => 5,
        3 | 4 | 7 => 6,
        _ => 0,
    }
}

/// Every text id [`Matching::queue_result_text`] can give, for the loader to resolve into `Units::ui_texts`.
pub const QUEUE_RESULT_TEXTS: &[u32] = &[
    0x57ba0, 0x57ba6, 0x57ba7, 0x57ba8, 0x57bae, 0x57baf, 0x4b85d, 0x57bb3, 0x57bb4, 0x57ba9, 0x57bbc, 0x57bbd, 0x4b889,
    0x57bbf, 0x634f2, 0x634f3, 0x6781b, 0x6bf3b, 0x79245, 0x6bd51, 0x79248, 0x6bf2c, 0x7924d, 0x6c575, 0x6d22c, 0x7924e,
    0x73ae7, 0x73ae8, 0x9830e, 0x9830c, 0x98357, 0x98356, 0x99056, 0x99057, 0x9ad5c, 0xb9ad7, 0xba67a, 0xbb33b, 0xbb713,
];

/// One Warplot plug record (`mgr + 0x1a0`, 16 bytes, from 0x0958's `WarplotPlugStateEntry`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WarplotPlug {
    /// `+0x04`.
    pub current_health: u32,
    /// `+0x08`: 0 leaves the record out of `GetWarplotBattleState`.
    pub max_health: u32,
    /// `+0x0c`.
    pub upgrade_tier: u32,
}

/// The `MatchQueueResult` codes of 0x0623 that carry the surrender cooldown (`FUN_1405c1fc0`).
const SURRENDER_COOLDOWN_RESULTS: [u32; 2] = [30, 31];
/// Their lines in a PvP match, and in any other.
const SURRENDER_COOLDOWN_TEXTS: [[u32; 2]; 2] = [[0x6bd4f, 0x6bd50], [0x79243, 0x79244]];

/// The `MatchQueueResult` codes of 0x0616 that carry a vote kick's cooldown, and their lines (`FUN_1405c1ab0`).
const KICK_COOLDOWN_TEXTS: [(u32, u32); 2] = [(20, 0x634f9), (24, 0x66d3a)];

/// The names of a role mask 1 to 7 (bit 0 Tank, 1 Healer, 2 DPS) in 0x0600's line (`FUN_1405c0f00`).
const ROLE_TEXTS: [u32; 7] = [0x72a62, 0x72a63, 0x72a65, 0x72a64, 0x72a66, 0x72a68, 0x72a67];

/// The system chat channel (`FUN_140003890`'s 2).
const SYSTEM_CHANNEL: u32 = 2;

/// The surrender cooldown 0x0623 caches (`mgr + 0x128..+0x130`, `match + 0x20..+0x28` from `mgr + 0x108`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SurrenderCooldown {
    /// `+0x128`: the `MatchQueueResult` it came with (30 or 31).
    pub result: u32,
    /// `+0x12c`: the client clock when it was stored.
    pub start: u32,
    /// `+0x130`: its length in ms.
    pub ms: u32,
}

impl SurrenderCooldown {
    /// The ms left at `clock`, when it still runs (`tick - +0x24 < +0x28`, unsigned).
    pub fn remaining(&self, clock: u32) -> Option<u32> {
        let elapsed = clock.wrapping_sub(self.start);
        (elapsed < self.ms).then(|| self.ms - elapsed)
    }
}

/// The pending game (`+0xa8..+0xb8`).
#[derive(Debug, Clone, PartialEq)]
pub struct PendingGame {
    /// `+0xa8`: its `MatchType`, 16 for none.
    pub match_type: u32,
    /// `+0xac` / `+0xb0`: allies still to accept and accepted.
    pub waiting_allies: u32,
    pub accepted_allies: u32,
    /// `+0xb4` / `+0xb8`: enemies still to accept and accepted.
    pub waiting_enemies: u32,
    pub accepted_enemies: u32,
}

impl Default for PendingGame {
    fn default() -> PendingGame {
        PendingGame {
            match_type: NO_MATCH_TYPE,
            waiting_allies: 0,
            accepted_allies: 0,
            waiting_enemies: 0,
            accepted_enemies: 0,
        }
    }
}

/// `QueueEntry::options` bit 2: queued as a group (`FUN_1405bed30`).
pub const QUEUED_AS_GROUP: u32 = 4;

/// One queue entry (`mgr + 0x40`, by `MatchType`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueueEntry {
    /// `+0x28`: the queued `MatchingGameMap.tbl` rows.
    pub game_map_ids: Vec<u32>,
    /// `+0x38`: the `MatchingGameType.tbl` row.
    pub game_type_id: u32,
    /// `+0x3c`: this is the current match's entry, not a queue.
    pub current: bool,
    /// `+0x40`: the option mask; [`QUEUED_AS_GROUP`].
    pub options: u32,
    /// `+0x44`: the client clock when the queue began.
    pub queued_at: u32,
    /// `+0x48`: the average wait in ms.
    pub average_wait_ms: u32,
    /// `+0x4c`: the queued roles (bit 0 Tank, 1 Healer, 2 DPS).
    pub roles: u32,
}

/// The match manager's fields that are kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Matching {
    /// `+0x108`: the current match's `MatchingGameMap.tbl` row, 0 for none.
    pub game_map_id: u32,
    /// `+0x10c`: the current match's `MatchType`.
    pub match_type: u32,
    /// `+0x110`: the role check's `MatchType`.
    pub role_check_type: u32,
    /// `+0xa4`.
    pub role_check_active: bool,
    /// `+0x150`.
    pub in_instance: bool,
    /// `+0x154`.
    pub finished: bool,
    /// `+0x40`: the queue entries by `MatchType`.
    pub queues: BTreeMap<u32, QueueEntry>,
    /// `+0xa8..+0xb8`.
    pub pending: PendingGame,
    /// `+0xc0`: the ready timer, `(start, ms)` on the client clock while it runs (`+0xd0` set).
    pub ready_timer: Option<(u32, u32)>,
    /// `+0x148`: a surrender vote runs.
    pub vote_surrender_active: bool,
    /// `+0x128..+0x130`.
    pub surrender_cooldown: SurrenderCooldown,
    /// `+0x60..+0x9c`: the player's penalty per `MatchType` in ms, as 0x05D9 sent it (no client countdown).
    pub penalties_ms: [u32; 16],
    /// `+0x138` / `+0x140`: the vote kick's target (realm, character id); a vote runs while both are non-zero.
    pub vote_kick_target: (u16, u64),
    /// `+0x14c`: the match looks for replacements.
    pub looking_for_replacements: bool,
    /// `+0x1a0` / `+0x1a8`: the Warplot plugs by plug index.
    pub warplot_plugs: BTreeMap<u8, WarplotPlug>,
    /// `+0x20`: the personal PvP ratings by season, then by `MatchMakingLib.RatingType` (`crate::pvp_rating`).
    pub pvp_ratings: BTreeMap<u32, BTreeMap<u32, crate::pvp_rating::PvpRating>>,
    /// `+0x1b0`: set by 0x05B0 (`0x1403f12bf`, spec/protocol/0x05B0). With it clear, a `MatchType` whose
    /// `behavior_flags` has 0x200 (10 and 12) cannot be queued solo (7) and needs a group of its game type's
    /// `teamSize` (51). What the flag means is not known.
    pub unknown_1b0: bool,
    /// `+0xa0`: the eligibility flags of 0x05B8, which `MatchingMapPrerequisite.tbl` would test (no rows in 16042).
    pub eligibility_flags: u32,
    /// The PvP state of the match.
    pub pvp: PvpMatch,
}

impl Default for Matching {
    fn default() -> Matching {
        Matching {
            game_map_id: 0,
            match_type: NO_MATCH_TYPE,
            role_check_type: NO_MATCH_TYPE,
            role_check_active: false,
            in_instance: false,
            finished: false,
            queues: BTreeMap::new(),
            pending: PendingGame::default(),
            ready_timer: None,
            vote_surrender_active: false,
            surrender_cooldown: SurrenderCooldown::default(),
            penalties_ms: [0; 16],
            vote_kick_target: (0, 0),
            looking_for_replacements: false,
            warplot_plugs: BTreeMap::new(),
            pvp_ratings: BTreeMap::new(),
            unknown_1b0: false,
            eligibility_flags: 0,
            pvp: PvpMatch::default(),
        }
    }
}

impl Matching {
    /// `FUN_1405c1850`: forgets the match: its map, type and role check type, the instance, finished and replacement
    /// flags, the votes and their cooldowns. The role check, the queues and the pending game stay, and so does the PvP
    /// state, which nothing shows without a match.
    fn leave(&mut self) {
        let d = Matching::default();
        self.game_map_id = d.game_map_id;
        self.match_type = d.match_type;
        self.role_check_type = d.role_check_type;
        self.in_instance = d.in_instance;
        self.finished = d.finished;
        self.vote_surrender_active = d.vote_surrender_active;
        self.surrender_cooldown = d.surrender_cooldown;
        self.vote_kick_target = d.vote_kick_target;
        self.looking_for_replacements = d.looking_for_replacements;
    }

    /// `FUN_1405c4260` and its inline copies: ends the role check and the pending game (`+0xa4..+0xb8`) and stops
    /// the ready timer.
    fn cancel_pending(&mut self) {
        self.role_check_active = false;
        self.pending = PendingGame::default();
        self.ready_timer = None;
    }

    /// `0x14076a870`: the ready timer runs or someone is still to accept.
    pub fn is_pending_game(&self) -> bool {
        self.ready_timer.is_some() || self.pending.waiting_allies != 0 || self.pending.waiting_enemies != 0
    }

    /// `FUN_1405bfa40`: an entry that is not the current match's.
    pub fn is_queued(&self) -> bool {
        self.queues.values().any(|e| !e.current)
    }

    /// `FUN_1405bfac0`: such an entry queued as a group.
    pub fn is_queued_as_group(&self) -> bool {
        self.queues.values().any(|e| !e.current && e.options & QUEUED_AS_GROUP != 0)
    }

    /// `FUN_1405bed30(mgr, type)`: the type's entry exists and was queued as a group.
    pub fn is_type_queued_as_group(&self, match_type: u32) -> bool {
        self.queues.get(&match_type).is_some_and(|e| e.options & QUEUED_AS_GROUP != 0)
    }

    /// No current match or it finished (`+0x10c` 16 or `+0x154`), the test the queue natives make before the
    /// group-leader check (`FUN_14076c830`).
    pub fn match_over(&self) -> bool {
        self.match_type == NO_MATCH_TYPE || self.finished
    }

    /// [`match_over`](Self::match_over) with no pending game (`+0xd0`, `+0xac`, `+0xb4`): free to queue
    /// (`FUN_14076c830`, `FUN_1405c48e0`); else `MatchQueueResult.InGame`.
    pub fn free_to_queue(&self) -> bool {
        self.match_over()
            && self.ready_timer.is_none()
            && self.pending.waiting_allies == 0
            && self.pending.waiting_enemies == 0
    }

    /// `FUN_1405bfb30(mgr, type)`: the type has an entry that is not the current match's.
    pub fn is_type_queued(&self, match_type: u32) -> bool {
        self.queues.get(&match_type).is_some_and(|e| !e.current)
    }

    /// `0x14076a980`: a vote kick runs (`+0x138` and `+0x140` both non-zero).
    pub fn is_vote_kick_active(&self) -> bool {
        self.vote_kick_target.0 != 0 && self.vote_kick_target.1 != 0
    }

    /// `0x1407694b0`: no surrender vote runs and the current match's type is one a vote may be started in (mask
    /// 0x116, types up to 8).
    pub fn can_vote_surrender(&self) -> bool {
        !self.vote_surrender_active && self.match_type <= 8 && SURRENDER_TYPES >> self.match_type & 1 != 0
    }

    /// `FUN_1405c42c0(result)`: the `LocalizedText` id of a `MatchQueueResult`, 0 for a code with none. 11 and 12
    /// (and 38's second text) depend on whether the `MatchType` 16 entry was queued as a group (`FUN_1405bed30(mgr,
    /// 16)`), 29, 32, 33 and 35 on whether the current match (`+0x10c`) is PvP (0 or 3..7). For 12 the client also
    /// posts a system chat line when grouped; that is not done here.
    pub fn queue_result_text(&self, result: i64) -> u32 {
        let grouped = self.is_type_queued_as_group(NO_MATCH_TYPE);
        let pvp = self.match_type == 0 || self.match_type.wrapping_sub(3) < 5;
        let by_kind = |pvp_text, pve_text| if pvp { pvp_text } else { pve_text };
        match result {
            0 => 0x57ba0,
            1 => 0x57ba6,
            2 => 0x57ba7,
            3 => 0x57ba8,
            4 => 0x57bae,
            5 => 0x57baf,
            6 => 0x4b85d,
            7 => 0x57bb3,
            8 => 0x57bb4,
            9 | 14 => 0x57ba9,
            10 => 0x57bbc,
            11 | 12 => {
                if grouped {
                    0x4b889
                } else {
                    0x57bbd
                }
            }
            15 => 0x57bbf,
            18 => 0x634f2,
            19 => 0x634f3,
            25 => 0x6781b,
            29 => by_kind(0x6bf3b, 0x79245),
            32 => by_kind(0x6bd51, 0x79248),
            33 => by_kind(0x6bf2c, 0x7924d),
            34 => 0x6c575,
            35 => by_kind(0x6d22c, 0x7924e),
            38 => 0x73ae7 + u32::from(grouped),
            40 => 0x9830e,
            41 => 0x9830c,
            42 => 0x98357,
            43 => 0x98356,
            44 => 0x99056,
            45 => 0x99057,
            46 => 0x9ad5c,
            47 => 0xb9ad7,
            48 => 0xba67a,
            49 => 0xbb33b,
            51 => 0xbb713,
            _ => 0,
        }
    }
}

impl Units {
    /// The match state.
    pub fn matching(&self) -> std::cell::Ref<'_, Matching> {
        self.matching.borrow()
    }

    /// `MatchingGameLib.IsInPvpGame` (`FUN_14076a8c0`): the current match's `MatchingGameMap` row (`+0x108`,
    /// `FUN_140215240`) has a `MatchingGameType` row (`FUN_140214e00`) whose `MatchType` is PvP (0 or 3..7).
    pub fn is_in_pvp_game(&self) -> bool {
        let id = self.matching.borrow().game_map_id;
        let data = &self.content_finder;
        let Some(map) = data.maps.iter().find(|m| m.id == id) else { return false };
        data.types.get(&map.game_type_id).is_some_and(|t| is_pvp_type(t.match_type))
    }

    /// `FUN_1403a1230`: whether the attribute points may be changed: the controlled unit, if any, out of combat, and the
    /// current match's game type, if any, without flag 0x10.
    pub(crate) fn may_change_attributes(&self) -> bool {
        if self.controlled_unit().and_then(|c| self.get(c).map(|c| c.in_combat)).unwrap_or(false) {
            return false;
        }
        let id = self.matching.borrow().game_map_id;
        let data = &self.content_finder;
        let map = data.maps.iter().find(|m| id != 0 && m.id == id);
        map.and_then(|m| data.types.get(&m.game_type_id)).is_none_or(|t| t.flags & 0x10 == 0)
    }

    /// `MatchMakingLib.GetQueuedEntries([eMatchType])` (`FUN_14076c380`): empty unless queued
    /// ([`Matching::is_queued`]). Else for that `MatchType`, or every one from 0 to 15 when it is missing or 16, its
    /// queue entry unless it is the current match's: first, when it has a `MatchingGameType` row id (`+0x38`), an
    /// entry for that game type (`FUN_14073a490`), then one per queued `MatchingGameMap` row (`FUN_14073a540(L, row,
    /// 0)`). A row the tables lack gives `None`, which the client still stores at its index (`FUN_1400fb470`), so
    /// the list has a hole there.
    pub fn queued_entries(&self, only: Option<u32>) -> Vec<Option<MatchEntry>> {
        let s = self.matching.borrow();
        let mut out = Vec::new();
        if !s.is_queued() {
            return out;
        }
        let data = &self.content_finder;
        let types: Vec<u32> = match only {
            Some(t) if t != NO_MATCH_TYPE => vec![t],
            _ => (0..NO_MATCH_TYPE).collect(),
        };
        for t in types {
            let Some(e) = s.queues.get(&t).filter(|e| !e.current) else { continue };
            if e.game_type_id != 0 {
                out.push(data.types.get(&e.game_type_id).map(|g| MatchEntry {
                    match_type: g.match_type,
                    veteran: 0,
                    max_prime_level: 0,
                    map: None,
                    game_type: Some(g.clone()),
                }));
            }
            for id in &e.game_map_ids {
                let map = data.maps.iter().find(|m| m.id == *id);
                out.push(map.and_then(|m| MatchEntry::from_map(m, &data.types, 0)));
            }
        }
        out
    }

    /// 0x05C6 (`FUN_1405c4140`): the match's map; clears the role check and pending game, `MatchJoined`.
    pub(crate) fn match_joined(&self, m: &MatchJoined) {
        {
            let mut s = self.matching.borrow_mut();
            s.game_map_id = m.game_map_id.into();
            s.cancel_pending();
        }
        self.fire("MatchJoined", Vec::new());
    }

    /// 0x05BF (inline at `0x1403ef8fc`): the map, and the player is in the instance; `MatchEntered`.
    pub(crate) fn match_entered(&self, m: &MatchEntered) {
        {
            let mut s = self.matching.borrow_mut();
            s.game_map_id = m.game_map_id;
            s.in_instance = true;
        }
        self.fire("MatchEntered", Vec::new());
    }

    /// 0x05C0 (inline at `0x1403ef94c`): out of the instance, still in the match; `MatchExited`.
    pub(crate) fn match_exited(&self) {
        self.matching.borrow_mut().in_instance = false;
        self.fire("MatchExited", Vec::new());
    }

    /// 0x05BE (inline at `0x1403ef928`): `MatchFinished`.
    pub(crate) fn match_finished(&self) {
        self.matching.borrow_mut().finished = true;
        self.fire("MatchFinished", Vec::new());
    }

    /// 0x05DC (`FUN_1405c1850`): `MatchLeft`.
    pub(crate) fn match_left(&self) {
        self.matching.borrow_mut().leave();
        self.fire("MatchLeft", Vec::new());
    }

    /// 0x05E3 (`FUN_1405c3e40`, `FUN_1405c0760`): each of the 16 queued bits creates (clock at `+0x44`) or keeps the
    /// entry, marking it current when it is `current_match_type`, or removes it; then the update code's resets (1, 6:
    /// end the role check; 0, 10..15: leave the match, `MatchLeft`, and end the role check), `MatchingRoleCheckCanceled`
    /// when a role check ended, and `MatchingLeaveQueue` with the removed types; then a change away from the current
    /// match leaves it; then the match and role-check types.
    pub(crate) fn queue_state(&self, m: &QueueState) {
        let mut events: Vec<(&'static str, Vec<EventArg>)> = Vec::new();
        let now = self.clock();
        {
            let mut s = self.matching.borrow_mut();
            let current = u32::from(m.current_match_type);
            let mut left = Vec::new();
            for (slot, &queued) in (0u32..).zip(m.queued.iter()) {
                if queued == 0 {
                    if s.queues.remove(&slot).is_some() {
                        left.push(EventArg::Int(slot.into()));
                    }
                } else {
                    let e = s.queues.entry(slot).or_insert_with(|| QueueEntry { queued_at: now, ..Default::default() });
                    e.current = current == slot;
                }
            }
            update_code_resets(&mut s, m.update_code, &mut events);
            if !left.is_empty() {
                events.push(("MatchingLeaveQueue", vec![EventArg::List(left)]));
            }
            if s.match_type != NO_MATCH_TYPE && current != s.match_type {
                s.leave();
                events.push(("MatchLeft", Vec::new()));
            }
            s.match_type = current;
            s.role_check_type = m.role_check_type.into();
        }
        for (name, args) in events {
            self.fire(name, args);
        }
    }

    /// 0x05E1 (`FUN_1405c3d30`): the update code's resets (`FUN_1405c0760` with no queued bits), then result 15
    /// (`RemovedByServer`) fires `MatchLeft`, 22 (`NotConfirmingRole`) ends the role check, and 23
    /// (`NotWaitingToAccept`) ends the pending game.
    pub(crate) fn queue_result(&self, m: &QueueResult) {
        let mut events: Vec<(&'static str, Vec<EventArg>)> = Vec::new();
        {
            let mut s = self.matching.borrow_mut();
            update_code_resets(&mut s, m.update_code, &mut events);
            match m.result {
                RESULT_REMOVED => events.push(("MatchLeft", Vec::new())),
                22 => {
                    s.role_check_active = false;
                    events.push(("MatchingRoleCheckCanceled", Vec::new()));
                }
                23 => {
                    s.cancel_pending();
                    events.push(("MatchingCancelPendingGame", Vec::new()));
                }
                _ => {}
            }
        }
        for (name, args) in events {
            self.fire(name, args);
        }
        // `FUN_1405c42c0`'s line, once the state is changed (`spec/protocol/0x05E1`).
        self.queue_result_line(m.result.into());
    }

    /// The system chat line of a `MatchQueueResult` ([`Matching::queue_result_text`]).
    fn queue_result_line(&self, result: i64) {
        let text = self.matching.borrow().queue_result_text(result);
        self.system_text(text, &[]);
    }

    /// The text of `LocalizedText` `id`, formatted with `args`, as a line on the system chat channel (`FUN_140003890`);
    /// nothing for a text the client lacks.
    pub(crate) fn system_text(&self, id: u32, args: &[Arg]) {
        let text = self.chat_text(id);
        let text = if args.is_empty() { text } else { crate::weasel::format(&text, args, None) };
        self.system_line(SYSTEM_CHANNEL, 0, text.encode_utf16().collect(), String::new());
    }

    /// Whether the current match's type is a PvP one, which picks between two texts (`FUN_1405c42c0`).
    fn match_is_pvp(&self) -> bool {
        is_pvp_type(self.matching.borrow().match_type)
    }

    /// 0x05F1 (`FUN_1405c0e90`): a role check runs (`+0xa4`); its line (0x4b85c), then
    /// `MatchingRoleCheckStarted(bRolesRequired)`.
    pub(crate) fn role_check_started(&self, m: &RoleCheckStarted) {
        self.matching.borrow_mut().role_check_active = true;
        self.system_text(0x4b85c, &[]);
        self.fire("MatchingRoleCheckStarted", vec![EventArg::Bool(m.roles_required)]);
    }

    /// 0x0600 (`FUN_1405c0f00`): the line telling which roles a member of the primary group chose (0x4b788) or that it
    /// chose none (0x4b787). No event.
    pub(crate) fn role_check_notice(&self, m: &MatchRoleCheckMemberNotice) {
        let who = (m.member.realm_id, m.member.character_id);
        let Some(name) = self.groups().primary_member_name(who) else { return };
        let name = Arg { literal: true, ..Arg::text(name) };
        match ROLE_TEXTS.get(((m.role_mask & 7) as usize).wrapping_sub(1)) {
            Some(&roles) => self.system_text(0x4b788, &[name, Arg::text(self.chat_text(roles))]),
            None => self.system_text(0x4b787, &[name]),
        }
    }

    /// 0x0628 (`FUN_1405c0e00`): the average wait of the type's queue (`entry + 0x48`), for a type below 16;
    /// `MatchingAverageWaitTimeUpdated`. **PROVISIONAL**: the event is taken to fire with no entry too.
    pub(crate) fn average_wait_update(&self, m: &MatchingAverageWaitTimeUpdate) {
        if u32::from(m.match_type) >= NO_MATCH_TYPE {
            return;
        }
        if let Some(e) = self.matching.borrow_mut().queues.get_mut(&m.match_type.into()) {
            e.average_wait_ms = m.wait_time_ms;
        }
        self.fire("MatchingAverageWaitTimeUpdated", Vec::new());
    }

    /// 0x05B8 (`FUN_1405c41c0`): the eligibility flags (`+0xa0`); the throttled `MatchingEligibilityChanged`. The copy on
    /// the player's group member is not kept, as no map asks for a flag.
    pub(crate) fn eligibility_update(&self, m: &MatchingEligibilityUpdate) {
        self.matching.borrow_mut().eligibility_flags = m.eligibility_flags;
        self.request_event(Throttled::MatchingEligibilityChanged);
    }

    /// Whether the click of the `MatchingGameRespondToPending` confirm button does anything (`FUN_14051c7d0`): while the
    /// ready timer runs (`+0xd0`) or somebody has not accepted yet (`+0xac`, `+0xb4`).
    pub(crate) fn has_pending_game(&self) -> bool {
        let s = self.matching.borrow();
        s.ready_timer.is_some() || s.pending.waiting_allies != 0 || s.pending.waiting_enemies != 0
    }

    /// The ready window's answer (`FUN_1405c3500`): while the ready timer runs, stops it and sends 0x05C8. A refusal ends
    /// the pending game with `MatchingCancelPendingGame`; after an acceptance it stays while an ally is still to accept,
    /// else it ends silently. Whether it was sent.
    pub fn respond_to_pending_game(&self, accept: bool) -> bool {
        {
            let mut s = self.matching.borrow_mut();
            if s.ready_timer.take().is_none() {
                return false;
            }
            if !accept || s.pending.waiting_allies == 0 {
                s.cancel_pending();
            }
        }
        self.push_request(ClientRequest::MatchReadyResponse(MatchReadyResponse { accept }));
        if !accept {
            self.fire("MatchingCancelPendingGame", Vec::new());
        }
        true
    }

    /// 0x05CA (`FUN_1405c39f0`): (re)starts the ready timer (`GameFormula` 618, 0 ms without the row), the pending
    /// game's type and waiting counts, accepted counts zeroed; `MatchingGameReady(false)`.
    pub(crate) fn match_ready(&self, m: &MatchReady) {
        let ms = self.formulas().int(READY_FORMULA, 0, 0);
        {
            let mut s = self.matching.borrow_mut();
            s.ready_timer = Some((self.clock(), ms));
            s.pending = PendingGame {
                match_type: m.match_type.into(),
                waiting_allies: m.allies_pending,
                accepted_allies: 0,
                waiting_enemies: m.enemies_pending,
                accepted_enemies: 0,
            };
        }
        self.fire("MatchingGameReady", vec![EventArg::Bool(false)]);
    }

    /// 0x05C4 (`FUN_1405c3af0`): as 0x05CA (30000 ms without the row) with ally counts only; outside the instance
    /// `MatchingGameReady(true)`, inside it `MatchingGamePendingUpdate(no ally waiting)`.
    pub(crate) fn match_ready_in_progress(&self, m: &MatchReadyInProgress) {
        let ms = self.formulas().int(READY_FORMULA, 0, 30_000);
        let in_instance = {
            let mut s = self.matching.borrow_mut();
            s.ready_timer = Some((self.clock(), ms));
            s.pending = PendingGame {
                match_type: m.match_type.into(),
                waiting_allies: m.allies_pending,
                accepted_allies: m.allies_accepted,
                waiting_enemies: 0,
                accepted_enemies: 0,
            };
            s.in_instance
        };
        if in_instance {
            self.fire("MatchingGamePendingUpdate", vec![EventArg::Bool(m.allies_pending == 0)]);
        } else {
            self.fire("MatchingGameReady", vec![EventArg::Bool(true)]);
        }
    }

    /// 0x05CC (`FUN_1405c3c00`): one more ally or enemy accepted; `MatchingGamePendingUpdate(no one waiting)`.
    pub(crate) fn pending_member_update(&self, m: &PendingMemberUpdate) {
        let all = {
            let mut s = self.matching.borrow_mut();
            let p = &mut s.pending;
            let (waiting, accepted) = if m.is_ally {
                (&mut p.waiting_allies, &mut p.accepted_allies)
            } else {
                (&mut p.waiting_enemies, &mut p.accepted_enemies)
            };
            *accepted = accepted.wrapping_add(1);
            *waiting = waiting.saturating_sub(1);
            p.waiting_allies == 0 && p.waiting_enemies == 0
        };
        self.fire("MatchingGamePendingUpdate", vec![EventArg::Bool(all)]);
    }

    /// 0x05BC (`FUN_1405c3c90`): ends the pending game; `MatchingCancelPendingGame`, and its line (0x57e59).
    pub(crate) fn match_ready_cancel(&self) {
        self.matching.borrow_mut().cancel_pending();
        self.fire("MatchingCancelPendingGame", Vec::new());
        self.system_text(0x57e59, &[]);
    }

    /// The ready timer's end (`FUN_1405c4260`): ends the pending game; `MatchingCancelPendingGame`.
    pub(crate) fn expire_pending_game(&self) {
        let clock = self.clock();
        let expired = {
            let mut s = self.matching.borrow_mut();
            let done = s.ready_timer.is_some_and(|(start, ms)| clock.wrapping_sub(start) >= ms);
            if done {
                s.cancel_pending();
            }
            done
        };
        if expired {
            self.fire("MatchingCancelPendingGame", Vec::new());
        }
    }

    /// 0x0621 (`FUN_1405c21d0`): a surrender vote runs (`+0x148`); `MatchVoteSurrenderBegin`, and its line (0x6be7b, or
    /// 0x79241 for a PvE match).
    pub(crate) fn vote_surrender_begin(&self) {
        self.matching.borrow_mut().vote_surrender_active = true;
        self.fire("MatchVoteSurrenderBegin", Vec::new());
        self.system_text(if self.match_is_pvp() { 0x6be7b } else { 0x79241 }, &[]);
    }

    /// 0x061F (`FUN_1405c2310`): the vote failed (`+0x148` cleared); `MatchVoteSurrenderEnd`, and its line (0x6bd48, or
    /// 0x79242 for a PvE match).
    pub(crate) fn vote_surrender_end(&self) {
        self.matching.borrow_mut().vote_surrender_active = false;
        self.fire("MatchVoteSurrenderEnd", Vec::new());
        self.system_text(if self.match_is_pvp() { 0x6bd48 } else { 0x79242 }, &[]);
    }

    /// 0x0623 (`FUN_1405c1fc0`).
    pub(crate) fn vote_surrender_result(&self, m: &MatchVoteSurrenderResult) {
        self.surrender_result(m.result_code.into(), m.cooldown_ms);
    }

    /// `FUN_1405c1fc0(match, {result, ms})`, for 0x0623 and for `InitiateVoteToSurrender` during the cooldown:
    /// results 30 and 31 store the cooldown (`+0x20` result, `+0x24` client clock, `+0x28` ms) and format `ms`
    /// into the line ([`SURRENDER_COOLDOWN_TEXTS`]); the others take their line from `FUN_1405c42c0`. The line goes to
    /// the system chat channel (2) through `FUN_140003890`; no Apollo event is fired.
    fn surrender_result(&self, result: u32, ms: u32) {
        let Some(i) = SURRENDER_COOLDOWN_RESULTS.iter().position(|&r| r == result) else {
            return self.queue_result_line(result.into());
        };
        self.matching.borrow_mut().surrender_cooldown = SurrenderCooldown { result, start: self.clock(), ms };
        let texts = SURRENDER_COOLDOWN_TEXTS[usize::from(!self.match_is_pvp())];
        self.system_text(texts[i], &[Arg::number(ms.into())]);
    }

    /// `MatchingGameLib.InitiateVoteToSurrender` (`FUN_14076a7a0` -> `FUN_1405c1480(mgr + 0x108)`): only with no
    /// vote running (`+0x148`) and a current match whose type is 1, 2, 4 or 8 (`+0x10c`, mask 0x116). While the
    /// cooldown runs it replays the cached result with the ms left (`FUN_1405c1fc0`), else it sends 0x05D3.
    pub fn initiate_vote_to_surrender(&self) {
        let clock = self.clock();
        let (allowed, cooldown) = {
            let s = self.matching.borrow();
            let allowed = !s.vote_surrender_active && s.match_type < 32 && SURRENDER_TYPES >> s.match_type & 1 != 0;
            (allowed, s.surrender_cooldown)
        };
        if !allowed {
            return;
        }
        match cooldown.remaining(clock) {
            Some(left) => self.surrender_result(cooldown.result, left),
            None => self.push_request(ClientRequest::MatchVoteSurrenderInitiate(MatchVoteSurrenderInitiate {})),
        }
    }

    /// `MatchingGameLib.LeaveGame` (`FUN_14076a9f0`): sends 0x05DA unless there is no current match (`+0x10c` 16).
    pub fn leave_game(&self) {
        if self.matching.borrow().match_type != NO_MATCH_TYPE {
            self.push_request(ClientRequest::LeaveGame(LeaveGame {}));
        }
    }

    /// The current match's `MatchingGameMap` row (`FUN_140215240(+0x108)`) and its `MatchingGameType` row
    /// (`FUN_140214e00(map + 0x10)`), when both exist.
    pub(crate) fn current_match_rows(&self) -> Option<(&MatchingGameMapRow, &MatchingGameTypeRow)> {
        let id = self.matching.borrow().game_map_id;
        let data = &self.content_finder;
        let map = data.maps.iter().find(|m| m.id == id)?;
        Some((map, data.types.get(&map.game_type_id)?))
    }

    /// `FUN_14076a080` (`GetQueueEntry` / `GetSelectedEntry`): the current match's map as a `Game.MatchMakingEntry`
    /// (`FUN_14073a540(L, row, 0)`); none without the map row, or without its game type row (the object pushes nil).
    pub fn selected_entry(&self) -> Option<MatchEntry> {
        let id = self.matching.borrow().game_map_id;
        let data = &self.content_finder;
        let map = data.maps.iter().find(|m| m.id == id)?;
        MatchEntry::from_map(map, &data.types, 0)
    }

    /// `MatchingGameLib.GetPendingInfo` (`FUN_1407697f0`): `(eMatchType, accepted allies, total allies, accepted
    /// enemies, total enemies)`, the totals being waiting plus accepted (spec/protocol/0x05CA).
    pub fn pending_info(&self) -> (u32, u32, u32, u32, u32) {
        let p = self.matching.borrow().pending.clone();
        (
            p.match_type,
            p.accepted_allies,
            p.waiting_allies.wrapping_add(p.accepted_allies),
            p.accepted_enemies,
            p.waiting_enemies.wrapping_add(p.accepted_enemies),
        )
    }

    /// The player's class role mask ([`class_role_mask`] of `player + 0xdc`, class 0x17 with no player).
    pub fn eligible_role_mask(&self) -> u32 {
        class_role_mask(self.player().and_then(|p| self.get(p).map(|u| u.class_id)).unwrap_or(0x17))
    }

    /// `MatchMakingLib.CanQueueAsGroup` (`0x14076b6e0`): no current match (`+0x10c` 16) or it finished (`+0x154`),
    /// and the player leads the primary group.
    pub fn can_queue_as_group(&self) -> bool {
        let free = {
            let s = self.matching.borrow();
            s.match_type == NO_MATCH_TYPE || s.finished
        };
        free && self.groups().player_is_leader()
    }

    /// `MatchMakingLib.CanLeaveQueueAsGroup(eMatchType)` (`FUN_14076b5c0`): the player leads the primary group, the
    /// type's entry was queued as a group (`FUN_1405bed30`), the ready timer does not run (`+0xd0`) and no ally or
    /// enemy is still to accept (`+0xac`, `+0xb4`).
    pub fn can_leave_queue_as_group(&self, match_type: i64) -> bool {
        if !self.groups().player_is_leader() {
            return false;
        }
        let s = self.matching.borrow();
        u32::try_from(match_type).is_ok_and(|t| s.is_type_queued_as_group(t))
            && s.ready_timer.is_none()
            && s.pending.waiting_allies == 0
            && s.pending.waiting_enemies == 0
    }

    /// `MatchMakingLib.LeaveAllQueues` (`FUN_14076c730`): 0x05B4 when queued ([`Matching::is_queued`]).
    pub fn leave_all_queues(&self) {
        if self.matching.borrow().is_queued() {
            self.push_request(ClientRequest::LeaveAllQueues(LeaveAllQueues {}));
        }
    }

    /// `MatchingGameLib.TransferIntoMatch` (`FUN_14076ac30`): 0x0606 when the current match's game type has a
    /// `MatchType` whose `behavior_flags` has 0x001.
    pub fn transfer_into_match(&self) {
        let allowed = self.current_match_rows().is_some_and(|(_, t)| behavior_flags(t.match_type) & BEHAVIOR_TRANSFER != 0);
        if allowed {
            self.push_request(ClientRequest::TransferIntoMatch(TransferIntoMatch {}));
        }
    }

    /// `MatchingGameLib.CanLookForReplacements` (`FUN_1405c1510(mgr + 0x108)`): no search runs (`+0x14c`), the
    /// primary group is not an open-world one (flag 0x1 clear) and the player leads it (`FUN_140605490`, read as
    /// leadership per spec/protocol/0x05D5), the current `MatchType`'s `behavior_flags` has 0x002, and the current
    /// match's game type has a `teamSize` above the group's member count (`group + 0x60`).
    ///
    /// **PROVISIONAL**: `FUN_1405c1510` and `FUN_140605490` were read only as summarised in this crate's notes; the
    /// order of the tests is not kept (they have no side effects).
    pub fn can_look_for_replacements(&self) -> bool {
        let match_type = {
            let s = self.matching.borrow();
            if s.looking_for_replacements {
                return false;
            }
            s.match_type
        };
        let members = {
            let groups = self.groups();
            let Some(g) = groups.primary.as_ref().filter(|g| g.flags & crate::group::FLAG_OPEN_WORLD == 0) else {
                return false;
            };
            if !groups.player_is_leader() {
                return false;
            }
            g.members.len() as u64
        };
        behavior_flags(match_type) & BEHAVIOR_REPLACEMENTS != 0
            && self.current_match_rows().is_some_and(|(_, t)| u64::from(t.team_size) > members)
    }

    /// `MatchingGameLib.LookForReplacements(tRoles)` (`FUN_14076aa30`): 0x05D5 with `roles` when
    /// [`Units::can_look_for_replacements`].
    pub fn look_for_replacements(&self, roles: u32) {
        if self.can_look_for_replacements() {
            self.push_request(ClientRequest::LookForMatchReplacements(LookForMatchReplacements { roles }));
        }
    }

    /// `MatchingGameLib.StopLookingForReplacements` (`FUN_14076abb0`): 0x0602 while a search runs (`+0x14c`) and
    /// the player leads the primary group.
    pub fn stop_looking_for_replacements(&self) {
        if self.matching.borrow().looking_for_replacements && self.groups().player_is_leader() {
            self.push_request(ClientRequest::StopLookingForMatchReplacements(StopLookingForMatchReplacements {}));
        }
    }

    /// 0x05F2 (`FUN_1405c2440`): a replacement search runs (`+0x14c`); `MatchLookingForReplacements`, and its line
    /// (0x4b85b).
    pub(crate) fn looking_for_replacements(&self) {
        self.matching.borrow_mut().looking_for_replacements = true;
        self.fire("MatchLookingForReplacements", Vec::new());
        self.system_text(0x4b85b, &[]);
    }

    /// 0x0604 (`FUN_1405c24a0`): the search and the role check end (`+0x14c`, `+0xa4`);
    /// `MatchStoppedLookingForReplacements`, and the line of having left the queue (as `MatchQueueResult.Left`).
    pub(crate) fn stopped_looking_for_replacements(&self) {
        {
            let mut s = self.matching.borrow_mut();
            s.looking_for_replacements = false;
            s.role_check_active = false;
        }
        self.fire("MatchStoppedLookingForReplacements", Vec::new());
        self.queue_result_line(RESULT_LEFT);
    }

    /// `MatchingGameLib.CanVoteKick` (`0x140769450`): no vote kick runs and the primary group has flag 0x8.
    pub fn can_vote_kick(&self) -> bool {
        let active = self.matching.borrow().is_vote_kick_active();
        !active && self.groups().primary.as_ref().is_some_and(|g| g.flags & 8 != 0)
    }

    /// `MatchingGameLib.InitiateVoteToKick(nMemberIdx)` (`FUN_14076a6e0` -> `FUN_1405c13d0`): with
    /// [`Units::can_vote_kick`], the primary group's member at the 1-based index (as `GroupLib.GetGroupMember`
    /// orders them; 0 or out of range does nothing), then 0x05D1 for it unless it is the player's own character
    /// (`player + 0x1a0` / `+0x1a8`).
    ///
    /// For the player's own character the client posts system text 0x634f2 instead. **PROVISIONAL**: with no player unit
    /// the target is taken as not the player.
    pub fn initiate_vote_to_kick(&self, idx: i64) {
        if !self.can_vote_kick() {
            return;
        }
        let Some(target) = self.groups().primary_member(idx).map(|m| m.identity) else { return };
        if self.player_character() == Some(target) {
            self.system_text(0x634f2, &[]);
            return;
        }
        let target = ItemCharacterIdentity { realm_id: target.0, character_id: target.1 };
        self.push_request(ClientRequest::MatchVoteKickInitiate(MatchVoteKickInitiate { target }));
    }

    /// `MatchingGameLib.CastVoteKick(bYes)` (`FUN_140769500`): while a vote kick runs, 0x0617 with its target, then
    /// the target is cleared.
    pub fn cast_vote_kick(&self, yes: bool) {
        let target = {
            let mut s = self.matching.borrow_mut();
            if !s.is_vote_kick_active() {
                return;
            }
            std::mem::take(&mut s.vote_kick_target)
        };
        let target = ItemCharacterIdentity { realm_id: target.0, character_id: target.1 };
        self.push_request(ClientRequest::MatchCastVoteKick(MatchCastVoteKick { target, vote_yes: yes }));
    }

    /// `MatchingGameLib.CastVoteSurrender(bYes)` (`FUN_1407695b0`): while a surrender vote runs (`+0x148`), 0x0624,
    /// then the flag is cleared.
    pub fn cast_vote_surrender(&self, yes: bool) {
        if std::mem::take(&mut self.matching.borrow_mut().vote_surrender_active) {
            self.push_request(ClientRequest::MatchCastVoteSurrender(MatchCastVoteSurrender { vote_yes: yes }));
        }
    }

    /// 0x0614 (`FUN_1405c1cb0`): with a player unit that did not start it, the target becomes the vote kick's (`+0x138` /
    /// `+0x140`) and `MatchVoteKickBegin(tPlayerInfo)` fires. Then, for everyone, the line naming the target (0x6034e)
    /// when it is in the primary group. The argument is `GroupLib.GetGroupMember`'s table of the target (format `y`,
    /// `FUN_1404210f0`), nothing for one that is not in the group.
    pub(crate) fn vote_kick_begin(&self, m: &MatchVoteKickBegin) {
        let target = (m.target.realm_id, m.target.character_id);
        let member = self.groups().primary_member_name(target);
        let initiator = (m.initiator.realm_id, m.initiator.character_id);
        if self.player_character().is_some_and(|me| me != initiator) {
            self.matching.borrow_mut().vote_kick_target = target;
            self.fire("MatchVoteKickBegin", vec![EventArg::GroupMember(target)]);
        }
        if let Some(name) = member {
            self.system_text(0x6034e, &[Arg { literal: true, ..Arg::text(name) }]);
        }
    }

    /// 0x060D / 0x0612 / 0x061A (`FUN_1405c1ea0` / `FUN_1405c1f00` / `FUN_1405c1f60`): the vote kick ends (`+0x138` /
    /// `+0x140` cleared); `MatchVoteKickEnd`, and the message's `line` (0x60350 / 0x6034f / 0x60351).
    pub(crate) fn vote_kick_end(&self, line: u32) {
        self.matching.borrow_mut().vote_kick_target = (0, 0);
        self.fire("MatchVoteKickEnd", Vec::new());
        self.system_text(line, &[]);
    }

    /// 0x0616 (`FUN_1405c1ab0`): the line of a refused vote kick, the cooldown in it for the two codes that have one.
    pub(crate) fn vote_kick_result(&self, m: &MatchVoteKickResult) {
        let code = u32::from(m.result_code);
        match KICK_COOLDOWN_TEXTS.iter().find(|(c, _)| *c == code) {
            Some(&(_, text)) => self.system_text(text, &[Arg::number(m.cooldown_ms.into())]),
            None => self.queue_result_line(code.into()),
        }
    }

    /// `MatchingGameLib.ConfirmRole(tRoles)` (`FUN_140769620` -> `FUN_1405c36e0`): 0x05B2 with the role check's
    /// type (`+0x110`), `roles` within the player's [`Units::eligible_role_mask`], accepted.
    ///
    /// **PROVISIONAL**: `FUN_1405c36e0`'s body was not read here; spec/protocol/0x05B2 says it also needs a role check
    /// to run (`+0xa4`), but the same spec says so of `DeclineRoleCheck`, which sends without that test
    /// (`FUN_1407697a0`), so no test is made.
    pub fn confirm_role(&self, roles: u32) {
        let role_check_type = self.matching.borrow().role_check_type as u8;
        let roles = roles & self.eligible_role_mask();
        let m = MatchingRoleCheckResponse { role_check_type, roles, accept: true };
        self.push_request(ClientRequest::MatchingRoleCheckResponse(m));
    }

    /// `MatchingGameLib.DeclineRoleCheck` (`FUN_1407697a0`): 0x05B2 with the role check's type, no roles, declined;
    /// sent with no test.
    pub fn decline_role_check(&self) {
        let role_check_type = self.matching.borrow().role_check_type as u8;
        let m = MatchingRoleCheckResponse { role_check_type, roles: 0, accept: false };
        self.push_request(ClientRequest::MatchingRoleCheckResponse(m));
    }

    /// 0x0958 (inline at `0x1403f01a7` -> `FUN_1405c16d0`): each plug record at its index; `WarplotBattleStateChanged`.
    ///
    /// **PROVISIONAL**: `FUN_1405c16d0` was not read; the records are kept by plug index as the spec describes
    /// (records a message leaves out stay) and the header counters (`+0x190..+0x198`) are not kept. The event is one of
    /// the UI manager's throttled ones (`FUN_14042ff30`).
    pub(crate) fn warplot_battle_state(&self, m: &WarplotBattleStateUpdate) {
        {
            let mut s = self.matching.borrow_mut();
            for p in &m.plugs {
                let plug = WarplotPlug {
                    current_health: p.current_health,
                    max_health: p.max_health,
                    upgrade_tier: p.upgrade_tier.into(),
                };
                s.warplot_plugs.insert(p.plug_index, plug);
            }
        }
        self.request_event(Throttled::WarplotBattleStateChanged);
    }

    /// 0x05D9 (`FUN_1405c0ad0`): the player's penalties, copied as sent (`+0x60..+0x9c`); `MatchingPenaltyUpdated`.
    pub(crate) fn matching_penalty_update(&self, m: &MatchingPenaltyUpdate) {
        self.matching.borrow_mut().penalties_ms = m.penalty_durations_ms;
        self.fire("MatchingPenaltyUpdated", Vec::new());
    }

    /// `MatchMakingLib.GetPenalizedPartyMembers(eMatchType)` (`FUN_14076bd30`) for a type below 16: whether the
    /// player is penalized (`+0x60 + type * 4`), the penalized names (the player's, `world + 0x88`, first, then
    /// the members' of the open-world group: the primary when its flags have 0x1, else the secondary when its
    /// have), and the longest penalty in ms. A member's penalty is `member + 0x134 + type * 4` (0x0436). The
    /// client names members through the name cache (`FUN_1403f82f0(world, 10, member + 0x10)`), else text 0x6c;
    /// PROVISIONAL: that cache is not kept, so the member's name from the group messages stands in for it, and
    /// text 0x6c for an empty one.
    pub fn penalized_party_members(&self, kind: usize, player_name: &str) -> Option<PenalizedParty> {
        if kind >= 16 {
            return None;
        }
        let own = self.matching.borrow().penalties_ms[kind];
        let mut out = PenalizedParty { self_penalized: own != 0, names: Vec::new(), max_ms: own };
        if own != 0 {
            out.names.push(player_name.to_owned());
        }
        let groups = self.groups();
        let open = |g: &&crate::group::Group| g.flags & crate::group::FLAG_OPEN_WORLD != 0;
        let group = groups.primary.as_ref().filter(open).or_else(|| groups.secondary.as_ref().filter(open));
        for m in group.into_iter().flat_map(|g| &g.members) {
            let ms = m.penalties_ms[kind];
            if ms == 0 {
                continue;
            }
            out.max_ms = out.max_ms.max(ms);
            out.names.push(if m.name.is_empty() {
                self.ui_texts.get(&UNKNOWN_NAME_TEXT).cloned().unwrap_or_default()
            } else {
                m.name.clone()
            });
        }
        Some(out)
    }

    /// 0x05DF (`FUN_1405c0b80`): creates or refreshes the entry for `match_type`; unless it is the current match's,
    /// ends the role check, marks a group queue and fires `MatchingJoinQueue(eMatchType)`.
    pub(crate) fn queue_joined(&self, m: &QueueJoined) {
        let now = self.clock();
        let key = u32::from(m.match_type);
        {
            let mut s = self.matching.borrow_mut();
            let e = s.queues.entry(key).or_insert_with(|| QueueEntry { queued_at: now, ..Default::default() });
            e.game_map_ids = m.game_map_ids.clone();
            e.game_type_id = m.unknown_14.into();
            e.options = m.options;
            e.queued_at = now.wrapping_sub(m.queued_ms_ago);
            e.average_wait_ms = m.unknown_24;
            e.roles = m.unknown_28;
            if e.current {
                return;
            }
            if m.as_group {
                e.options |= QUEUED_AS_GROUP;
            }
            s.role_check_active = false;
        }
        // "You're now queued for matchmaking. ..." (checked against the real client on 2026-12-29).
        self.system_text(0x4b85a, &[]);
        self.fire("MatchingJoinQueue", vec![EventArg::Int(key.into())]);
    }
}

/// `GameLib.CodeEnumGenericError.Matching_NoRoleSelected` (`FUN_1403cc530`): what `Queue` / `QueueAsGroup` raise with
/// `MatchQueueResult.Role` (6).
const QUEUE_ROLE_ERROR: u32 = 0x57;

/// `tQueueOptions` as `FUN_1405bf1d0` reads it (every field 0 when missing or of another type).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueueOptions {
    /// `+0x00`: `arRoles` as a mask, bit `n` for each value `n` below 3.
    pub roles: u32,
    /// `+0x04`: `nPrimeLevel` (a number).
    pub prime_level: u32,
    /// `+0x08`: `bAsMercenary` (a boolean).
    pub mercenary: bool,
    /// `+0x0c`: not `bFindOthers` (when it is a boolean).
    pub dont_find_others: bool,
    /// `+0x10`: `bVeteran` (a boolean).
    pub veteran: bool,
}

/// `MatchQueueResult.RemovedByServer`.
const RESULT_REMOVED: u8 = 15;
/// `MatchQueueResult.Left`.
const RESULT_LEFT: i64 = 11;
/// `MatchQueueResult.Success`.
const SUCCESS: u32 = 0;
/// `MatchQueueResult.InGame`.
const IN_GAME: u32 = 1;
/// `MatchQueueResult.Level`.
const LEVEL: u32 = 2;
/// `MatchQueueResult.GroupSize`.
const GROUP_SIZE: u32 = 3;
/// `MatchQueueResult.TypeMismatch`.
const TYPE_MISMATCH: u32 = 4;
/// `MatchQueueResult.OfflineGroupMember`.
const OFFLINE_MEMBER: u32 = 5;
/// `MatchQueueResult.Role`.
pub const ROLE: u32 = 6;
/// `MatchQueueResult.NotInGroup`.
const NOT_IN_GROUP: u32 = 7;
/// `MatchQueueResult.InvalidGame`.
pub const INVALID_GAME: u32 = 9;
/// `MatchQueueResult.InvalidTeamMember`.
const INVALID_TEAM_MEMBER: u32 = 10;
/// `MatchQueueResult.UnableToQueue`.
const UNABLE_TO_QUEUE: u32 = 14;
/// `MatchQueueResult.DungeonPrerequisite`.
const DUNGEON_PREREQUISITE: u32 = 38;
/// `MatchQueueResult.InvalidRequeueType`.
const INVALID_REQUEUE_TYPE: u32 = 47;
/// `MatchQueueResult.CannotQueueCrossFaction`.
const CROSS_FACTION: u32 = 50;
/// `MatchQueueResult.RequiresFullGroup`.
const REQUIRES_FULL_GROUP: u32 = 51;

/// `matchingGameTypeEnumFlags` 0x80: the game type takes cross-faction groups (`FUN_1405c2fd0`).
const TYPE_CROSS_FACTION: u32 = 0x80;
/// Group member flag 0x8: disconnected.
const MEMBER_OFFLINE: u32 = 0x8;

/// The queue options `FUN_14076c830` sends for `match_type`: 0x20 as a mercenary else 0x40, 0x100 veteran, 0x80 not
/// finding others, within the type's [`option_mask`].
pub fn queue_option_bits(match_type: u32, mercenary: bool, veteran: bool, dont_find_others: bool) -> u32 {
    let bits = if mercenary { 0x20 } else { 0x40 };
    let bits = bits | if veteran { 0x100 } else { 0 } | if dont_find_others { 0x80 } else { 0 };
    bits & option_mask(match_type)
}

/// `FUN_14076d340`, the order `FUN_14076d3a0` sorts the entries in: `MatchType`, then the veteran flag, then whether
/// the entry has a map, then whether it has a game type (each without before with).
fn entry_order(a: &MatchEntry, b: &MatchEntry) -> std::cmp::Ordering {
    let key = |e: &MatchEntry| (e.match_type as i32, e.veteran != 0, e.map.is_some(), e.game_type.is_some());
    key(a).cmp(&key(b))
}

impl Units {
    /// `MatchMakingLib.Queue` / `QueueAsGroup` (`FUN_14076c830(L, asGroup)`) over the entries argument 1 held (in
    /// its order, the non-entries skipped) and the options of argument 2; the `MatchQueueResult`.
    ///
    /// With two entries or more they are sorted ([`entry_order`]). Then, in two passes over them:
    /// 1. Each random entry (no map, no game type) of a `MatchType` no earlier random entry had: its veteran flag
    ///    replaces `bVeteran` for everything after it; solo, a match not over or a pending game gives `InGame` (1),
    ///    a queued type `UnableToQueue` (14), Dungeon or Adventure (1, 2) with no roles `Role` (6), else 0x05F8; as
    ///    a group, not leading the primary group (or a match not over) gives `NotInGroup` (7), then as solo, sending
    ///    0x05F9.
    /// 2. The other entries of the `MatchType`s pass 1 did not take, in runs of one `MatchType`: Arena, Warplot and
    ///    OpenArena (3, 4, 6) keep the last game type's id, the others collect their maps' ids (no duplicates);
    ///    each run is validated ([`validate_queue`](Self::validate_queue)) and sent as 0x05EF / 0x05F3, the prime
    ///    level being `nPrimeLevel` at most the maps' lowest highest prime level ([`queue_prime_cap`]).
    ///
    /// The result is the last request's failure (each failure is kept, later successes do not clear it), or the
    /// last run's own failure; with nothing sent and the last outcome 0, `UnableToQueue`.
    ///
    /// Quirk kept from the binary: the last outcome starts as `bVeteran` (`EBX` at `0x14076c908`), so when no entry
    /// leads to a request and `bVeteran` is true the result is 0 although nothing was sent.
    ///
    /// Entries the comparator holds equal keep their order: `FUN_14001fec0` takes the lower index first
    /// (`0x14001ffa8`), as a stable sort does.
    pub fn queue_for_match(&self, mut entries: Vec<MatchEntry>, opts: QueueOptions, as_group: bool) -> u32 {
        if entries.len() > 1 {
            entries.sort_by(entry_order);
        }
        let mut veteran = opts.veteran;
        let mut last = u32::from(opts.veteran);
        let mut failure = SUCCESS;
        let mut sent = false;
        let record = |r: u32, last: &mut u32, failure: &mut u32, sent: &mut bool| {
            *last = r;
            if r == SUCCESS {
                *sent = true;
            } else {
                *failure = r;
            }
        };
        let mut random_types = std::collections::BTreeSet::new();
        for e in &entries {
            if random_types.contains(&e.match_type) || e.map.is_some() || e.game_type.is_some() {
                continue;
            }
            veteran = e.veteran != 0;
            let r = self.queue_random(e.match_type, &opts, veteran, as_group);
            record(r, &mut last, &mut failure, &mut sent);
            random_types.insert(e.match_type);
        }

        let mut run_type = NO_MATCH_TYPE;
        let mut game_id = 0;
        let mut maps: Vec<u32> = Vec::new();
        for e in &entries {
            if random_types.contains(&e.match_type) || (e.map.is_none() && e.game_type.is_none()) {
                continue;
            }
            if run_type != NO_MATCH_TYPE && run_type != e.match_type {
                let r = self.queue_run(game_id, &maps, &opts, veteran, as_group);
                record(r, &mut last, &mut failure, &mut sent);
                game_id = 0;
                maps.clear();
                run_type = NO_MATCH_TYPE;
            }
            if matches!(e.match_type, 3 | 4 | 6) {
                if let Some(t) = &e.game_type {
                    game_id = t.id;
                    run_type = e.match_type;
                }
            } else if let Some(m) = &e.map {
                run_type = e.match_type;
                if !maps.contains(&m.id) {
                    maps.push(m.id);
                }
            }
        }
        if run_type == NO_MATCH_TYPE {
            return if !sent && last == SUCCESS { UNABLE_TO_QUEUE } else { failure };
        }
        match self.queue_run(game_id, &maps, &opts, veteran, as_group) {
            SUCCESS => failure,
            r => r,
        }
    }

    /// One random entry of pass 1 (`0x14076c980..0x14076cbe9`).
    fn queue_random(&self, match_type: u32, opts: &QueueOptions, veteran: bool, as_group: bool) -> u32 {
        {
            let s = self.matching.borrow();
            if as_group && !(s.match_over() && self.groups().player_is_leader()) {
                return NOT_IN_GROUP;
            }
            if !s.free_to_queue() {
                return IN_GAME;
            }
            if s.is_type_queued(match_type) {
                return UNABLE_TO_QUEUE;
            }
        }
        let options = queue_option_bits(match_type, opts.mercenary, veteran, opts.dont_find_others);
        if match_type.wrapping_sub(1) < 2 && opts.roles == 0 {
            return ROLE;
        }
        let (match_type, roles) = (match_type as u8, opts.roles);
        self.push_request(if as_group {
            ClientRequest::QueueRandomPartyMatch(QueueRandomPartyMatch { match_type, options, roles })
        } else {
            ClientRequest::QueueRandomMatch(QueueRandomMatch { match_type, options, roles })
        });
        SUCCESS
    }

    /// One run of pass 2: a game type id or a list of maps, validated and sent (`0x14076ccc8..0x14076cf45` and the
    /// last run at `0x14076cfd2`). The `MatchType` sent is the one validation takes from the game type rows.
    fn queue_run(&self, game_id: u32, maps: &[u32], opts: &QueueOptions, veteran: bool, as_group: bool) -> u32 {
        if as_group && !(self.matching.borrow().match_over() && self.groups().player_is_leader()) {
            return NOT_IN_GROUP;
        }
        let mut match_type = NO_MATCH_TYPE;
        let r = self.validate_queue(&mut match_type, game_id, maps, as_group);
        if r != SUCCESS {
            return r;
        }
        let options = queue_option_bits(match_type, opts.mercenary, veteran, opts.dont_find_others);
        let prime_level = self.queue_prime_cap(maps).min(opts.prime_level);
        if match_type.wrapping_sub(1) < 2 && opts.roles == 0 {
            return ROLE;
        }
        let (match_type, game_map_ids, unknown_14, roles) =
            (match_type as u8, maps.to_vec(), game_id as u16, opts.roles);
        self.push_request(if as_group {
            ClientRequest::QueuePartyForMatch(QueuePartyForMatch {
                match_type,
                game_map_ids,
                unknown_14,
                options,
                roles,
                unknown_last: prime_level,
            })
        } else {
            ClientRequest::QueueForMatch(QueueForMatch {
                match_type,
                game_map_ids,
                unknown_14,
                options,
                roles,
                unknown_last: prime_level,
            })
        });
        SUCCESS
    }

    /// `FUN_1405c3360`: the lowest, over the maps, of each map's world's highest prime level
    /// ([`Units::max_prime_level`], whose per-scaling-type maxima are `DAT_140c7e6a4`, filled by `FUN_1406454b0`)
    /// when its game type is a prime-level one (`MatchType` 10..12), else 0; 0 without maps (or a missing row).
    pub fn queue_prime_cap(&self, maps: &[u32]) -> u32 {
        let data = &self.content_finder;
        maps.iter()
            .map(|id| {
                let Some(m) = data.maps.iter().find(|m| m.id == *id) else { return 0 };
                match data.types.get(&m.game_type_id) {
                    Some(t) if (10..=12).contains(&t.match_type) => self.max_prime_level(m.world_id),
                    _ => 0,
                }
            })
            .min()
            .unwrap_or(0)
    }

    /// `FUN_1405c48e0(mgr, &type, gameId, maps, asGroup)`: the game type ([`check_queue_game`]) when there is one,
    /// then each map ([`check_queue_map`]), each setting `match_type` when it is still 16; then a match not over or
    /// a pending game gives `InGame`, an entry of the type already queued `UnableToQueue`.
    ///
    /// [`check_queue_game`]: Self::check_queue_game
    /// [`check_queue_map`]: Self::check_queue_map
    pub fn validate_queue(&self, match_type: &mut u32, game_id: u32, maps: &[u32], as_group: bool) -> u32 {
        if game_id != 0 {
            let r = self.check_queue_game(game_id, as_group, match_type);
            if r != SUCCESS {
                return r;
            }
        }
        for &id in maps {
            let r = self.check_queue_map(id, as_group, match_type);
            if r != SUCCESS {
                return r;
            }
        }
        let s = self.matching.borrow();
        if !s.free_to_queue() {
            IN_GAME
        } else if s.is_type_queued(*match_type) {
            UNABLE_TO_QUEUE
        } else {
            SUCCESS
        }
    }

    /// The solo tests of `FUN_1405c47e0` / `FUN_1405c4690` on a game type: the player's level (`unit + 0x38`, 0
    /// with no player) outside its range is `Level`.
    fn solo_level_fails(&self, row: &MatchingGameTypeRow) -> bool {
        let level = self.player_level();
        level > row.max_level || level < row.min_level
    }

    /// The last solo test: behaviour 0x200 without `mgr + 0x1b0` is `NotInGroup`.
    fn solo_needs_1b0(&self, match_type: u32) -> bool {
        behavior_flags(match_type) & BEHAVIOR_NEEDS_1B0 != 0 && !self.matching.borrow().unknown_1b0
    }

    /// `FUN_1405c47e0(mgr, gameTypeId, asGroup, &type)`: one `MatchingGameType` row (+0x18 entries).
    fn check_queue_game(&self, id: u32, as_group: bool, match_type: &mut u32) -> u32 {
        let Some(row) = self.content_finder.types.get(&id).filter(|t| t.flags & 1 != 0) else { return INVALID_GAME };
        if *match_type == NO_MATCH_TYPE {
            *match_type = row.match_type;
        }
        if !as_group {
            if self.solo_level_fails(row) {
                return LEVEL;
            }
            if self.solo_needs_1b0(*match_type) {
                return NOT_IN_GROUP;
            }
        } else {
            let r = self.group_meets_requirements(*match_type, Some(row), None);
            if r != SUCCESS {
                return r;
            }
        }
        if *match_type == 3 && !as_group {
            return NOT_IN_GROUP;
        }
        if *match_type != row.match_type {
            TYPE_MISMATCH
        } else {
            SUCCESS
        }
    }

    /// `FUN_1405c4690(mgr, mapId, asGroup, &type)`: one `MatchingGameMap` row and its game type. Solo, after the
    /// level, the map's prerequisite (`FUN_1405beda0`, else `DungeonPrerequisite`) and the manager's hold-back
    /// (`FUN_1405c3960`, else 44 `PrivilegeRestricted`; `MatchingMapPrerequisite.tbl` has no rows in 16042, so it
    /// holds nothing back) come before the 0x200 test.
    fn check_queue_map(&self, id: u32, as_group: bool, match_type: &mut u32) -> u32 {
        let data = &self.content_finder;
        let Some(map) = data.maps.iter().find(|m| m.id == id) else { return INVALID_GAME };
        let Some(row) = data.types.get(&map.game_type_id).filter(|t| t.flags & 1 != 0) else { return INVALID_GAME };
        if *match_type == NO_MATCH_TYPE {
            *match_type = row.match_type;
        }
        if !as_group {
            if self.solo_level_fails(row) {
                return LEVEL;
            }
            if !self.map_prerequisite_ok(map) {
                return DUNGEON_PREREQUISITE;
            }
            if self.solo_needs_1b0(*match_type) {
                return NOT_IN_GROUP;
            }
        } else {
            let r = self.group_meets_requirements(*match_type, Some(row), Some(map));
            if r != SUCCESS {
                return r;
            }
        }
        if *match_type == 3 && !as_group {
            return NOT_IN_GROUP;
        }
        if *match_type != row.match_type {
            TYPE_MISMATCH
        } else {
            SUCCESS
        }
    }

    /// `FUN_1405c2fd0(mgr, type, gameType, map)` (`DoesGroupMeetRequirements`): the primary group may queue for
    /// the type. No group `NotInGroup`; a game type of another type `TypeMismatch`; a cross-faction group (flag
    /// 0x100) for a game type without `matchingGameTypeEnumFlags` 0x80, or for any Adventure (2),
    /// `CannotQueueCrossFaction`; fewer than two members `GroupSize`, unless a Shiphand (8) queued from a finished
    /// match; behaviour 0x200 without `mgr + 0x1b0` and not exactly `teamSize` members `RequiresFullGroup`; more
    /// members than `teamSize` `GroupSize` (an Arena, 3, needs exactly `teamSize`, then the arena team); the map's
    /// prerequisite `DungeonPrerequisite`; then per member in [`crate::group`]'s order, a missing one
    /// `InvalidTeamMember`, a disconnected one (flag 0x8) `OfflineGroupMember`, one outside the level range `Level`;
    /// finally, from a finished match, a type without behaviour 0x100 `InvalidRequeueType`.
    ///
    /// **PROVISIONAL**:
    /// - An Arena group of the right size needs its arena team (`FUN_1405846c0` by team size, `+0x2fc`, and each
    ///   member in it, `FUN_14057ff90`); arena teams are not kept, so it gets `InvalidTeamMember`.
    /// - The members' level is the group record's (`member + 0x78`); the client prefers the member's live unit's
    ///   (`FUN_1403d9500` by identity), which is not looked up.
    /// - `FUN_1405beda0`'s arguments are lost in the decompilation; it is read as the player's prerequisite for the
    ///   map, as in `FUN_1405c4690`. The per-member hold-back mask (`FUN_1405c2e10(mgr + 0x1b8, map)` against
    ///   `member + 0x98`, `GroupMemberPrivilegeRestricted`) comes from `MatchingMapPrerequisite.tbl`, which has no
    ///   rows, so it is never tested.
    pub fn group_meets_requirements(
        &self,
        match_type: u32,
        row: Option<&MatchingGameTypeRow>,
        map: Option<&MatchingGameMapRow>,
    ) -> u32 {
        let groups = self.groups();
        let Some(g) = groups.primary.as_ref() else { return NOT_IN_GROUP };
        if row.is_some_and(|r| r.match_type != match_type) {
            return TYPE_MISMATCH;
        }
        if map.is_some() && row.is_none() {
            return INVALID_GAME;
        }
        let cross = g.flags & crate::group::FLAG_CROSS_FACTION != 0;
        if cross && (row.is_some_and(|r| r.flags & TYPE_CROSS_FACTION == 0) || match_type == 2) {
            return CROSS_FACTION;
        }
        let count = g.members.len() as u32;
        let (current, finished, unknown_1b0) = {
            let s = self.matching.borrow();
            (s.match_type, s.finished, s.unknown_1b0)
        };
        if count < 2 && !(match_type == 8 && current != NO_MATCH_TYPE && finished) {
            return GROUP_SIZE;
        }
        let flags = behavior_flags(match_type);
        if flags & BEHAVIOR_NEEDS_1B0 != 0 && !unknown_1b0 && row.is_some_and(|r| count != r.team_size) {
            return REQUIRES_FULL_GROUP;
        }
        if let Some(r) = row {
            if match_type == 3 {
                return if count == r.team_size { INVALID_TEAM_MEMBER } else { GROUP_SIZE };
            }
            if count > r.team_size {
                return GROUP_SIZE;
            }
        }
        if map.is_some_and(|m| !self.map_prerequisite_ok(m)) {
            return DUNGEON_PREREQUISITE;
        }
        for i in 0..i64::from(count) {
            let Some((_, m, _)) = crate::group::member_at(g, groups.me, i) else { return INVALID_TEAM_MEMBER };
            if m.flags & MEMBER_OFFLINE != 0 {
                return OFFLINE_MEMBER;
            }
            if row.is_some_and(|r| m.level > r.max_level || m.level < r.min_level) {
                return LEVEL;
            }
        }
        if current != NO_MATCH_TYPE && finished && flags & BEHAVIOR_REQUEUE == 0 {
            return INVALID_REQUEUE_TYPE;
        }
        SUCCESS
    }
}

/// `FUN_1405bf1d0`: `tQueueOptions`, `None` when argument 2 is not a table (`MatchQueueResult.InvalidGame`).
/// `bAsMercenary`, `bVeteran` and `bFindOthers` count only as booleans, `nPrimeLevel` only as a number (truncated),
/// `arRoles` only as a table (its values below 3).
fn queue_options(v: &Value) -> mlua::Result<Option<QueueOptions>> {
    let Value::Table(t) = v else { return Ok(None) };
    let flag = |k: &str| -> mlua::Result<Option<bool>> {
        Ok(match t.get::<Value>(k)? {
            Value::Boolean(b) => Some(b),
            _ => None,
        })
    };
    let prime_level = match t.get::<Value>("nPrimeLevel")? {
        Value::Integer(i) => i as i32 as u32,
        Value::Number(n) => n as i32 as u32,
        _ => 0,
    };
    Ok(Some(QueueOptions {
        roles: role_mask(&t.get::<Value>("arRoles")?)?,
        prime_level,
        mercenary: flag("bAsMercenary")?.unwrap_or(false),
        dont_find_others: flag("bFindOthers")?.is_some_and(|b| !b),
        veteran: flag("bVeteran")?.unwrap_or(false),
    }))
}

/// `FUN_14073a630`: the `Game.MatchMakingEntry` userdata of argument 1's array part, in order, others skipped.
fn queue_entries(v: &Value) -> mlua::Result<Vec<MatchEntry>> {
    let Value::Table(t) = v else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for value in t.clone().sequence_values::<Value>() {
        out.extend(entry_of(&value?));
    }
    Ok(out)
}

/// `FUN_14076c770` / `FUN_14076c7d0`: `FUN_14076c830(L, asGroup)`, raising generic error 0x57
/// ([`QUEUE_ROLE_ERROR`], `FUN_1403cc530`) on `Role`; the result as a number.
///
/// **PROVISIONAL**: outside a world (no unit store) nothing can be checked or sent; the result is `InvalidGame`.
fn queue_native(lua: &Lua, entries: Value, options: Value, as_group: bool) -> mlua::Result<u32> {
    let list = queue_entries(&entries)?;
    let opts = queue_options(&options)?;
    let (Some(u), false, Some(opts)) = (units(lua), list.is_empty(), opts) else { return Ok(INVALID_GAME) };
    let result = u.queue_for_match(list, opts, as_group);
    if result == ROLE {
        u.generic_error(QUEUE_ROLE_ERROR);
    }
    Ok(result)
}

/// `FUN_1405c0760`'s update-code resets: 1 and 6 end the role check; 0 and 10..15 leave the match (`MatchLeft`)
/// and end the role check; `MatchingRoleCheckCanceled` when one was active.
fn update_code_resets(s: &mut Matching, code: u8, events: &mut Vec<(&'static str, Vec<EventArg>)>) {
    let role_check_ended = match code {
        2..=5 | 7..=9 => false,
        1 | 6 => std::mem::take(&mut s.role_check_active),
        _ => {
            if s.match_type != NO_MATCH_TYPE {
                s.leave();
                events.push(("MatchLeft", Vec::new()));
            }
            std::mem::take(&mut s.role_check_active)
        }
    };
    if role_check_ended {
        events.push(("MatchingRoleCheckCanceled", Vec::new()));
    }
}

/// `MatchingGameLib` (preloaded, `FUN_140768e00`). Natives not built here raise the catalogue's errors.
#[derive(Default)]
pub struct MatchingGameLib;

fn with_matching<R>(lua: &Lua, f: impl FnOnce(&Matching) -> R) -> R {
    match units(lua) {
        Some(u) => f(&u.matching()),
        None => f(&Matching::default()),
    }
}

impl ApiModule for MatchingGameLib {
    fn name(&self) -> &'static str {
        "MatchingGameLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        // `FUN_14076a080`: the current match's entry (`FUN_14073a540`), nil without a `MatchingGameMap` row.
        t.set("GetQueueEntry", lua.create_function(|lua, ()| Ok(units(lua).and_then(|u| u.selected_entry())))?)?;
        // `FUN_140769a00`: the PvP match state table, nil without a row.
        t.set("GetPvpMatchState", lua.create_function(|lua, ()| crate::pvp_match::match_state(lua))?)?;
        // 0x14076a800 / 0x14076a7c0: `+0x150` / `+0x154` (false outside a world).
        t.set("IsInGameInstance", lua.create_function(|lua, ()| Ok(with_matching(lua, |s| s.in_instance)))?)?;
        t.set("IsFinished", lua.create_function(|lua, ()| Ok(with_matching(lua, |s| s.finished)))?)?;
        // 0x14076a870: the ready timer runs or someone is still to accept.
        t.set("IsPendingGame", lua.create_function(|lua, ()| Ok(with_matching(lua, Matching::is_pending_game)))?)?;
        // 0x14076a950: `+0xa4`.
        t.set("IsRoleCheckActive", lua.create_function(|lua, ()| Ok(with_matching(lua, |s| s.role_check_active)))?)?;
        // FUN_14076a8c0: the current match is a PvP game; false outside a world.
        t.set("IsInPvpGame", lua.create_function(|lua, ()| Ok(units(lua).is_some_and(|u| u.is_in_pvp_game())))?)?;
        // 0x14076a9c0: `+0x148`.
        t.set(
            "IsVoteSurrenderActive",
            lua.create_function(|lua, ()| Ok(with_matching(lua, |s| s.vote_surrender_active)))?,
        )?;
        // FUN_14076a9f0: 0x05DA with a current match; returns nothing.
        t.set(
            "LeaveGame",
            lua.create_function(|lua, ()| {
                if let Some(u) = units(lua) {
                    u.leave_game();
                }
                Ok(())
            })?,
        )?;
        // FUN_14076a7a0 -> FUN_1405c1480: 0x05D3, or the cooldown's chat line; returns nothing.
        t.set(
            "InitiateVoteToSurrender",
            lua.create_function(|lua, ()| {
                if let Some(u) = units(lua) {
                    u.initiate_vote_to_surrender();
                }
                Ok(())
            })?,
        )?;
        // 0x14076a840 / 0x14076a980: `+0x14c` / the vote kick's target is set.
        t.set(
            "IsLookingForReplacements",
            lua.create_function(|lua, ()| Ok(with_matching(lua, |s| s.looking_for_replacements)))?,
        )?;
        t.set(
            "IsVoteKickActive",
            lua.create_function(|lua, ()| Ok(with_matching(lua, Matching::is_vote_kick_active)))?,
        )?;
        // 0x1407694b0.
        t.set(
            "CanVoteSurrender",
            lua.create_function(|lua, ()| Ok(with_matching(lua, Matching::can_vote_surrender)))?,
        )?;
        // 0x140769450 / FUN_140769400 (-> FUN_1405c1510); false outside a world.
        t.set("CanVoteKick", lua.create_function(|lua, ()| Ok(units(lua).is_some_and(|u| u.can_vote_kick())))?)?;
        t.set(
            "CanLookForReplacements",
            lua.create_function(|lua, ()| Ok(units(lua).is_some_and(|u| u.can_look_for_replacements())))?,
        )?;
        // FUN_1407697f0: `{eMatchType, nAcceptedAllies, nTotalAllies, nAcceptedEnemies, nTotalEnemies}`. The client
        // passes the last four keys in registers the decompilation lost; `nAcceptedAllies`, `nTotalAllies` and
        // `nTotalEnemies` are named by spec/protocol/0x05C4 / 0x05CA. **PROVISIONAL**: `nAcceptedEnemies` is named by
        // symmetry.
        t.set(
            "GetPendingInfo",
            lua.create_function(|lua, ()| {
                let (kind, accepted_allies, allies, accepted_enemies, enemies) =
                    units(lua).map_or((NO_MATCH_TYPE, 0, 0, 0, 0), |u| u.pending_info());
                let t = lua.create_table()?;
                t.set("eMatchType", kind)?;
                t.set("nAcceptedAllies", accepted_allies)?;
                t.set("nTotalAllies", allies)?;
                t.set("nAcceptedEnemies", accepted_enemies)?;
                t.set("nTotalEnemies", enemies)?;
                Ok(t)
            })?,
        )?;
        // FUN_14076a0e0: `{nPlugIndex, nMaxHealth, nCurrentHealth, nUpgradeTier}` per plug record with a non-zero
        // maximum health, in record order.
        t.set(
            "GetWarplotBattleState",
            lua.create_function(|lua, ()| {
                let list = lua.create_table()?;
                let plugs: Vec<(u8, WarplotPlug)> =
                    with_matching(lua, |s| s.warplot_plugs.iter().map(|(&i, &p)| (i, p)).collect());
                for (index, p) in plugs.into_iter().filter(|(_, p)| p.max_health != 0) {
                    let r = lua.create_table()?;
                    r.set("nPlugIndex", index)?;
                    r.set("nMaxHealth", p.max_health)?;
                    r.set("nCurrentHealth", p.current_health)?;
                    r.set("nUpgradeTier", p.upgrade_tier)?;
                    list.raw_push(r)?;
                }
                Ok(list)
            })?,
        )?;
        // FUN_14076a6e0: the optional member index (0 when missing or nil); returns nothing.
        t.set(
            "InitiateVoteToKick",
            lua.create_function(|lua, idx: Option<f64>| {
                if let Some(u) = units(lua) {
                    u.initiate_vote_to_kick(idx.map_or(0, |i| i as i64));
                }
                Ok(())
            })?,
        )?;
        // FUN_140769500 / FUN_1407695b0: `bYes` is anything but nil and false; return nothing.
        t.set(
            "CastVoteKick",
            lua.create_function(|lua, yes: Value| {
                if let Some(u) = units(lua) {
                    u.cast_vote_kick(truthy(&yes));
                }
                Ok(())
            })?,
        )?;
        t.set(
            "CastVoteSurrender",
            lua.create_function(|lua, yes: Value| {
                if let Some(u) = units(lua) {
                    u.cast_vote_surrender(truthy(&yes));
                }
                Ok(())
            })?,
        )?;
        // FUN_14076aa30: the role mask from the table's values below 3 (none without a table); returns nothing.
        t.set(
            "LookForReplacements",
            lua.create_function(|lua, roles: Value| {
                let mask = role_mask(&roles)?;
                if let Some(u) = units(lua) {
                    u.look_for_replacements(mask);
                }
                Ok(())
            })?,
        )?;
        t.set(
            "StopLookingForReplacements",
            lua.create_function(|lua, ()| {
                if let Some(u) = units(lua) {
                    u.stop_looking_for_replacements();
                }
                Ok(())
            })?,
        )?;
        // FUN_140769620: only with a table argument. **PROVISIONAL**: the decompilation loses how the loop builds the
        // mask; it is read as `LookForReplacements`' (values below 3).
        t.set(
            "ConfirmRole",
            lua.create_function(|lua, roles: Value| {
                if let (Value::Table(_), Some(u)) = (&roles, units(lua)) {
                    u.confirm_role(role_mask(&roles)?);
                }
                Ok(())
            })?,
        )?;
        t.set(
            "DeclineRoleCheck",
            lua.create_function(|lua, ()| {
                if let Some(u) = units(lua) {
                    u.decline_role_check();
                }
                Ok(())
            })?,
        )?;
        t.set(
            "TransferIntoMatch",
            lua.create_function(|lua, ()| {
                if let Some(u) = units(lua) {
                    u.transfer_into_match();
                }
                Ok(())
            })?,
        )?;
        crate::catalog::set_library_constants(lua, &t, "MatchingGameLib")?;
        Ok(t)
    }
}

/// Anything but nil and false.
fn truthy(v: &Value) -> bool {
    !matches!(v, Value::Nil | Value::Boolean(false))
}

/// The role mask `FUN_14076aa30` builds from a table: bit `n` for each value `n` below 3 (`FUN_1400fc8e0` reads the
/// value as an integer; a value that is not a number is skipped). 0 for anything but a table.
fn role_mask(v: &Value) -> mlua::Result<u32> {
    let Value::Table(t) = v else { return Ok(0) };
    let mut mask = 0;
    for pair in t.clone().pairs::<Value, Value>() {
        let (_, value) = pair?;
        let n = match value {
            Value::Integer(i) => i,
            Value::Number(n) => n as i64,
            _ => continue,
        };
        if (0..3).contains(&n) {
            mask |= 1 << n;
        }
    }
    Ok(mask)
}

/// A number argument as `FUN_14076b5c0` reads it: a number, or a string that converts to one, truncated to an int;
/// anything else is 0.
fn int_arg(v: &Value) -> i64 {
    match v {
        Value::Integer(i) => *i as i32 as i64,
        Value::Number(n) => *n as i32 as i64,
        Value::String(s) => s.to_str().ok().and_then(|s| s.trim().parse::<f64>().ok()).map_or(0, |n| n as i32 as i64),
        _ => 0,
    }
}

/// `MatchMakingLib` (preloaded, `FUN_14076acb0`). Natives not built here raise the catalogue's errors.
#[derive(Default)]
pub struct MatchMakingLib;

impl ApiModule for MatchMakingLib {
    fn name(&self) -> &'static str {
        "MatchMakingLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        // 0x14076c300 / 0x14076c340: `FUN_1405bfa40` / `FUN_1405bfac0` on the manager.
        t.set("IsQueuedForMatching", lua.create_function(|lua, ()| Ok(with_matching(lua, Matching::is_queued)))?)?;
        // FUN_14076c380: the queued entries, optionally of one `MatchType` (`luaL_checkinteger` when the argument is
        // given and not nil).
        t.set(
            "GetQueuedEntries",
            lua.create_function(|lua, only: Option<f64>| {
                let t = lua.create_table()?;
                if let Some(u) = units(lua) {
                    let only = only.map(|n| n as i64 as u32);
                    for (i, e) in u.queued_entries(only).into_iter().enumerate() {
                        t.raw_set(i + 1, e)?;
                    }
                }
                Ok(t)
            })?,
        )?;
        t.set(
            "IsQueuedAsGroupForMatching",
            lua.create_function(|lua, ()| Ok(with_matching(lua, Matching::is_queued_as_group)))?,
        )?;
        // 0x14076c1e0: the PvP season slot `n` (argument 1, 3 when it is missing or nil) of five the client caches
        // from `GameFormula.tbl` row 0x4ba on first use: `dataint0` for slots 0-3 (all four read `+0x04`) and
        // `dataint01` for slot 4 (`+0x08`), 0 without the row; nil for a slot past 4 (or negative).
        t.set(
            "GetPvpSeason",
            lua.create_function(|lua, slot: Option<f64>| {
                let slot = slot.map_or(3, |s| s as i64);
                let Ok(slot @ 0..=4) = usize::try_from(slot) else { return Ok(None) };
                let column = if slot == 4 { 1 } else { 0 };
                Ok(Some(units(lua).map_or(0, |u| u.formulas().int(PVP_SEASON_FORMULA, column, 0))))
            })?,
        )?;
        // FUN_14076b940: a list of `Game.MatchMakingEntry`s, nil for a `MatchType` past 15. Arguments 2 and 3
        // (veteran, every level) are true unless nil or false.
        t.set(
            "GetMatchMakingEntries",
            lua.create_function(|lua, (kind, veteran, all): (Option<f64>, Value, Value)| {
                let kind = kind.map_or(0, |k| k as i64);
                if kind > 15 {
                    return Ok(None);
                }
                let truthy = |v: &Value| !matches!(v, Value::Nil | Value::Boolean(false));
                let list = lua.create_table()?;
                if let (Ok(kind), Some(u)) = (u32::try_from(kind), units(lua)) {
                    for e in u.match_making_entries(kind, truthy(&veteran), truthy(&all)) {
                        list.raw_push(lua.create_userdata(e)?)?;
                    }
                }
                Ok(Some(list))
            })?,
        )?;
        // FUN_14076bd30: `{ bSelfPenalized, arPenalized, fPenaltyDuration }` for `eMatchType` (argument 1,
        // `luaL_checkinteger`). `bSelfPenalized` is set only when the player is penalized. PROVISIONAL: a type
        // past 15 (or negative) gives nothing, as does a call outside a world.
        t.set(
            "GetPenalizedPartyMembers",
            lua.create_function(|lua, kind: i64| {
                let Some(u) = units(lua) else { return Ok(Value::Nil) };
                let Ok(kind) = usize::try_from(kind) else { return Ok(Value::Nil) };
                let name =
                    crate::gamelib::game_info(lua).map(|i| i.character_name.borrow().clone()).unwrap_or_default();
                let Some(p) = u.penalized_party_members(kind, &name) else { return Ok(Value::Nil) };
                let t = lua.create_table()?;
                if p.self_penalized {
                    t.set("bSelfPenalized", true)?;
                }
                // Left out with nobody in it (checked against the real client on 2026-12-29).
                if !p.names.is_empty() {
                    t.set("arPenalized", lua.create_sequence_from(p.names)?)?;
                }
                t.set("fPenaltyDuration", f64::from(p.max_ms as f32 * 0.001))?;
                Ok(Value::Table(t))
            })?,
        )?;
        // FUN_14076a080, shared with `MatchingGameLib.GetQueueEntry`.
        t.set("GetSelectedEntry", lua.create_function(|lua, ()| Ok(units(lua).and_then(|u| u.selected_entry())))?)?;
        // 0x14076b6e0 / FUN_14076b5c0; false outside a world.
        t.set(
            "CanQueueAsGroup",
            lua.create_function(|lua, ()| Ok(units(lua).is_some_and(|u| u.can_queue_as_group())))?,
        )?;
        t.set(
            "CanLeaveQueueAsGroup",
            lua.create_function(|lua, kind: Value| {
                Ok(units(lua).is_some_and(|u| u.can_leave_queue_as_group(int_arg(&kind))))
            })?,
        )?;
        // FUN_14076b770: the role indices (0 Tank, 1 Healer, 2 DPS) of the player's class mask, as a list.
        t.set(
            "GetEligibleRoles",
            lua.create_function(|lua, ()| {
                let mask = units(lua).map_or(0, |u| u.eligible_role_mask());
                lua.create_sequence_from((0..3u32).filter(|i| mask >> i & 1 != 0))
            })?,
        )?;
        // FUN_14076c730: 0x05B4 when queued; returns nothing.
        t.set(
            "LeaveAllQueues",
            lua.create_function(|lua, ()| {
                if let Some(u) = units(lua) {
                    u.leave_all_queues();
                }
                Ok(())
            })?,
        )?;
        // FUN_14076d2c0: the result's text (`FUN_1405c42c0`). The native looks a text up only for a non-zero result
        // and reads `FUN_14034bdd0()` after it, so result 0 gives text 0. **PROVISIONAL**: text 0 (and a text the
        // loader did not resolve) is taken as the empty string; the client pushes nil when the converted text has no
        // buffer, which is not known to happen for an empty one.
        t.set(
            "GetMatchQueueResultString",
            lua.create_function(|lua, result: i64| {
                let Some(u) = units(lua) else { return Ok(String::new()) };
                let id = if result == 0 { 0 } else { u.matching().queue_result_text(result) };
                Ok(u.ui_texts.get(&id).cloned().unwrap_or_default())
            })?,
        )?;
        // FUN_14076c770 / FUN_14076c7d0: the `MatchQueueResult` of queueing the entries of argument 1 with the
        // options of argument 2, solo or as the group.
        t.set("Queue", lua.create_function(|lua, (e, o): (Value, Value)| queue_native(lua, e, o, false))?)?;
        t.set("QueueAsGroup", lua.create_function(|lua, (e, o): (Value, Value)| queue_native(lua, e, o, true))?)?;
        crate::pvp_rating::add_pvp_rating_natives(lua, &t)?;
        crate::catalog::set_library_constants(lua, &t, "MatchMakingLib")?;
        Ok(t)
    }
}
