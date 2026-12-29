//! The PvP side of the current match (the match object at `mgr + 0x108`, [`crate::matching`]): its phase and clock, the
//! teams, the lives left and the kill feed, with `MatchingGameLib.GetPvpMatchState`.
//!
//! - 0x05E8 PvpMatchStateInit and 0x05EA PvpMatchStateUpdate (`FUN_1405c18d0`): the phase (`+0x0c`, `PVPGameState`) and
//!   when it began (`+0x14`), the first with the player's team (`+0x10`); `PVPMatchStateUpdated(eState, fTimeRemaining)`.
//! - 0x05E9 PvpMatchFinished (`FUN_1405c1a30`): the teams' rating changes when the teams are known, the phase Finished
//!   from now; `PVPMatchFinished(eWinner, eReason, nDeltaTeam1, nDeltaTeam2)`.
//! - 0x05EE PvpMatchTeamInfo (`FUN_1405c1950`): the two teams' names and ratings (`+0x60`, 0x28 bytes each);
//!   `PVPMatchTeamInfoUpdated`.
//! - 0x05E5 PvpDeathmatchPoolUpdate: the lives each team has left (`+0x50`, `+0x54`); `PVPDeathmatchPoolUpdated`.
//! - 0x05E6 MatchingPvpInactivityAlert: the event of that name with the ms left.
//! - 0x05E7 PvpKillNotification (`FUN_1405c50a0`): appended to the kill feed (`+0x78`, count `+0x80`), which
//!   `FUN_1405c26a0` empties from its front: `PvpKillNotification(strVictimName, eReason, strKillerName, eKillerClass,
//!   eVictimTeam)`, a class of 23 for a killer that is no player. An entry waits, and all behind it, until the names of
//!   the players in it are known: the client asks the server for a name it lacks (0x0597, kind 10).

use std::collections::VecDeque;

use mlua::{Lua, Value};
use openstar_wire::{
    CharacterInfoRequest, ChatCharacterIdentity, MatchingPvpInactivityAlert, PvpDeathmatchPoolUpdate, PvpKillNotification,
    PvpKillParticipantBody, PvpMatchFinished, PvpMatchStateInit, PvpMatchStateUpdate, PvpMatchTeamInfo,
};

use crate::content_finder::is_pvp_type;
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};

/// `MatchingGameLib.PVPGameState`.
pub mod game_state {
    pub const PREPARATION: u32 = 1;
    pub const IN_PROGRESS: u32 = 2;
    pub const FINISHED: u32 = 3;
}

/// `GameFormula.tbl` row whose `dataint0` is how long a finished match stays open, in ms (300000;
/// `spec/protocol/0x05E8`).
const FINISHED_FORMULA: u32 = 656;

/// The class of a killer that is no player (`FUN_1405c26a0`).
const NO_CLASS: u32 = 0x17;

/// `LocalizedText` "Unknown".
const UNKNOWN_NAME_TEXT: u32 = 0x6c;

/// The requester context of the kill feed's name lookups (`FUN_1405c2530` passes 10).
const LOOKUP_KILL_FEED: u8 = 10;

/// One team (0x28 bytes from `+0x60`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpTeam {
    /// `+0x00`.
    pub name: String,
    /// `+0x20`.
    pub rating: u32,
    /// `+0x24`: what the match changed it by.
    pub delta: i32,
}

/// One kill waiting for its names.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Kill {
    message: PvpKillNotification,
    /// The players whose name was asked for, and `Some("")` once the server had none.
    asked: Vec<((u16, u64), Option<String>)>,
}

/// The PvP state of the current match.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PvpMatch {
    /// `+0x0c`: `MatchingGameLib.PVPGameState`.
    pub state: u32,
    /// `+0x10`: the player's `MatchingGameLib.Team`.
    pub my_team: u32,
    /// `+0x14`: the client clock when the phase began.
    pub since: u32,
    /// `+0x50` / `+0x54`: the lives left.
    pub lives: [u32; 2],
    /// `+0x60`: the teams, none until 0x05EE.
    pub teams: Option<[PvpTeam; 2]>,
    /// `+0x78`.
    pub(crate) kills: VecDeque<Kill>,
}

impl Units {
    /// `FUN_1405c15d0`: the ms the current phase has left. A preparation lasts the game type's `preparationTimeMS`, the
    /// match its `matchTimeMS`, a finished match `GameFormula` 656; 0 once past, without a length, and in any other phase.
    pub fn pvp_phase_ms_left(&self) -> u32 {
        let (state, since) = {
            let s = self.matching();
            (s.pvp.state, s.pvp.since)
        };
        let length = match (state, self.current_match_rows()) {
            (game_state::PREPARATION, Some((_, t))) => t.preparation_ms,
            (game_state::IN_PROGRESS, Some((_, t))) => t.match_ms,
            (game_state::FINISHED, Some(_)) => self.formulas().int(FINISHED_FORMULA, 0, 0),
            _ => 0,
        };
        length.saturating_sub(self.clock().wrapping_sub(since))
    }

    /// `FUN_1405c18d0`, for 0x05EA and the second part of 0x05E8.
    pub(crate) fn pvp_match_state(&self, m: &PvpMatchStateUpdate) {
        {
            let mut s = self.matching.borrow_mut();
            s.pvp.state = m.state.into();
            s.pvp.since = self.clock().wrapping_sub(m.elapsed_ms);
        }
        let left = f64::from(self.pvp_phase_ms_left() as f32 * 0.001);
        self.fire("PVPMatchStateUpdated", vec![EventArg::Int(m.state.into()), EventArg::Float(left)]);
    }

    /// 0x05E8 (inline at `0x1403ef9df`).
    pub(crate) fn pvp_match_state_init(&self, m: &PvpMatchStateInit) {
        self.matching.borrow_mut().pvp.my_team = m.my_team.into();
        self.pvp_match_state(&PvpMatchStateUpdate { state: m.state, elapsed_ms: m.elapsed_ms });
    }

    /// 0x05E9 (`FUN_1405c1a30`).
    pub(crate) fn pvp_match_finished(&self, m: &PvpMatchFinished) {
        let deltas = [m.team1_rating_delta, m.team2_rating_delta];
        {
            let mut s = self.matching.borrow_mut();
            for (team, delta) in s.pvp.teams.iter_mut().flatten().zip(deltas) {
                team.delta = delta;
            }
            s.pvp.state = game_state::FINISHED;
            s.pvp.since = self.clock();
        }
        let args = [m.winner.into(), m.end_reason.into(), i64::from(deltas[0]), i64::from(deltas[1])];
        self.fire("PVPMatchFinished", args.map(EventArg::Int).into());
    }

    /// 0x05EE (`FUN_1405c1950`).
    pub(crate) fn pvp_match_team_info(&self, m: &PvpMatchTeamInfo) {
        let team = |i: usize| PvpTeam { name: m.team_names[i].to_string_lossy(), rating: m.team_ratings[i], delta: 0 };
        self.matching.borrow_mut().pvp.teams = Some([team(0), team(1)]);
        self.fire("PVPMatchTeamInfoUpdated", Vec::new());
    }

    /// 0x05E5 (inline at `0x1403efa1f`): the lives each team has left; `PVPDeathmatchPoolUpdated` with both.
    pub(crate) fn deathmatch_pool_update(&self, m: &PvpDeathmatchPoolUpdate) {
        let lives = [m.team1_lives_remaining, m.team2_lives_remaining];
        self.matching.borrow_mut().pvp.lives = lives;
        self.fire("PVPDeathmatchPoolUpdated", lives.map(|n| EventArg::Int((n as i32).into())).into());
    }

    /// 0x05E6 (inline at `0x1403ef8ac`).
    pub(crate) fn pvp_inactivity_alert(&self, m: &MatchingPvpInactivityAlert) {
        self.fire("MatchingPvpInactivityAlert", vec![EventArg::Int((m.remaining_time_ms as i32).into())]);
    }

    /// 0x05E7 (`FUN_1405c50a0`).
    pub(crate) fn pvp_kill(&self, m: &PvpKillNotification) {
        self.matching.borrow_mut().pvp.kills.push_back(Kill { message: m.clone(), asked: Vec::new() });
        self.show_pvp_kills();
    }

    /// The server answered a name lookup, with a name or without: the kill that waited for it goes on.
    pub(crate) fn pvp_kill_name(&self, who: (u16, u64), name: Option<String>) {
        {
            let mut s = self.matching.borrow_mut();
            let asked = s.pvp.kills.iter_mut().flat_map(|k| &mut k.asked);
            for (_, answer) in asked.filter(|(id, _)| *id == who) {
                *answer = Some(name.clone().unwrap_or_default());
            }
        }
        self.show_pvp_kills();
    }

    /// `FUN_1405c26a0`: shows the kills from the front whose names are known.
    fn show_pvp_kills(&self) {
        loop {
            let Some(mut kill) = self.matching.borrow().pvp.kills.front().cloned() else { return };
            let before = kill.asked.len();
            // The victim is only looked at once the killer's name is known.
            let killer = self.participant_name(&kill.message.killer.body.clone(), &mut kill);
            let victim = killer.as_ref().and_then(|_| {
                let body = kill.message.victim.body.clone();
                self.participant_name(&body, &mut kill)
            });
            let (Some(killer), Some(victim)) = (killer, victim) else {
                if kill.asked.len() != before {
                    if let Some(front) = self.matching.borrow_mut().pvp.kills.front_mut() {
                        *front = kill;
                    }
                }
                return;
            };
            self.matching.borrow_mut().pvp.kills.pop_front();
            let class = match &kill.message.killer.body {
                PvpKillParticipantBody::Player(p) => p.class_id.into(),
                _ => NO_CLASS,
            };
            self.fire(
                "PvpKillNotification",
                vec![
                    EventArg::Str(victim),
                    EventArg::Int(kill.message.death_reason.into()),
                    EventArg::Str(killer),
                    EventArg::Int(class.into()),
                    EventArg::Int(kill.message.victim_team.into()),
                ],
            );
        }
    }

    /// `FUN_1405c2530`: who took part in a kill, none while the server is asked for a player's name. A creature is the
    /// unit's name, or its `Creature2.tbl` row's for a unit the client does not know. One without a name, as the
    /// environment, is a fixed text.
    ///
    /// **PROVISIONAL**: that text's id is lost in the decompilation (`0x1405c266f`); 0x6c, "Unknown", is what the client
    /// calls the nameless elsewhere.
    fn participant_name(&self, body: &PvpKillParticipantBody, kill: &mut Kill) -> Option<String> {
        let name = self.known_participant(body, kill)?;
        Some(if name.is_empty() { self.chat_text(UNKNOWN_NAME_TEXT) } else { name })
    }

    fn known_participant(&self, body: &PvpKillParticipantBody, kill: &mut Kill) -> Option<String> {
        match body {
            PvpKillParticipantBody::Player(p) => {
                let who = (p.character.realm_id, p.character.character_id);
                if let Some(name) = self.character_name(who) {
                    return Some(name);
                }
                if let Some((_, answer)) = kill.asked.iter().find(|(id, _)| *id == who) {
                    return answer.clone();
                }
                kill.asked.push((who, None));
                self.push_request(ClientRequest::CharacterInfoRequest(CharacterInfoRequest {
                    kind: LOOKUP_KILL_FEED,
                    character: ChatCharacterIdentity { realm_id: who.0, character_id: who.1 },
                }));
                None
            }
            PvpKillParticipantBody::Creature(c) => {
                let seen = self.get(c.unit_id).map(|u| u.name.clone()).filter(|n| !n.is_empty());
                Some(seen.or_else(|| self.creature_names.get(&c.creature_id).cloned()).unwrap_or_default())
            }
            PvpKillParticipantBody::Environment(_) => Some(String::new()),
        }
    }
}

/// `MatchingGameLib.Rules.DeathmatchPool`.
const RULES_DEATHMATCH_POOL: u32 = 2;
/// `MatchType` Arena.
const ARENA: u32 = 3;

/// `MatchingGameLib.GetPvpMatchState` (`FUN_140769a00`): nil unless the current match's game type is a PvP one, else
/// `{eState, fTimeRemaining, eMyTeam, eRules}`, with the rules DeathmatchPool also `tLivesRemaining` (by
/// `MatchingGameLib.Team`, 0 and 1) and `nMaxLives` (the game type's `matchingRulesData01`), and in a rated Arena `tTeams`,
/// `{nRating, nDelta, strName}` at 0 and 1 once 0x05EE named the teams. (The stock PublicEventStats looks for `arTeams`,
/// which the client never gives, so it never shows them.)
///
/// **PROVISIONAL**: the decompilation loses the names `eMyTeam`, `nDelta` and `strName`; the first is the stock addons',
/// the others are those of `spec/protocol/0x05EE` and of PublicEventStats.
pub(crate) fn match_state(lua: &Lua) -> mlua::Result<Value> {
    let Some(u) = units(lua) else { return Ok(Value::Nil) };
    let Some((_, game_type)) = u.current_match_rows().filter(|(_, t)| is_pvp_type(t.match_type)) else {
        return Ok(Value::Nil);
    };
    let left = u.pvp_phase_ms_left();
    let s = u.matching();
    let t = lua.create_table()?;
    t.set("eState", s.pvp.state)?;
    t.set("eMyTeam", s.pvp.my_team)?;
    t.set("eRules", game_type.rules)?;
    t.set("fTimeRemaining", f64::from(left as f32 * 0.001))?;
    if game_type.rules == RULES_DEATHMATCH_POOL {
        let lives = lua.create_table()?;
        for (team, n) in s.pvp.lives.iter().enumerate() {
            lives.set(team, *n)?;
        }
        t.set("tLivesRemaining", lives)?;
        t.set("nMaxLives", game_type.rules_data_1)?;
    }
    if game_type.match_type == ARENA {
        let list = lua.create_table()?;
        for (i, team) in s.pvp.teams.iter().flatten().enumerate() {
            let row = lua.create_table()?;
            row.set("nRating", team.rating)?;
            row.set("nDelta", team.delta)?;
            row.set("strName", team.name.as_str())?;
            list.set(i, row)?;
        }
        t.set("tTeams", list)?;
    }
    Ok(Value::Table(t))
}
