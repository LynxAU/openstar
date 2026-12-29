//! The stats of the public events ([`crate::public_event`]): the live scoreboard, the tables the stats windows read, and
//! which columns they show (`spec/rules/public-events.md` §4.5).
//!
//! `PublicEvent:RequestScoreboard(bOn)` (`FUN_140689580`) turns the scoreboard on or off with 0x06FA when that changes
//! what was asked last (`event + 0x1d8`). While it is on the server sends 0x0130 PublicEventLiveStatsUpdate
//! (`FUN_1405f3870`), whose teams (`event + 0x1b0`, by team) and participants (`+0x1c0`, by character) take the place of
//! what was known of them, and `PublicEventLiveStatsUpdate(peEvent)` fires.
//!
//! `PublicEvent:GetLiveStats` (`FUN_14068afb0` -> `FUN_1405f0430`) is `{ arTeamStats, arParticipantStats }`, each with the
//! stats of [`STAT_FIELDS`] and `arCustomStats` ([`Units::custom_stats`]): a team's with `strTeamName` and `bIsMyTeam`, a
//! participant's with `unitParticipant`, `strName`, `strTeamName`, `eClass` and `ePlayerPath` (`FUN_1405f0f90`), left out
//! for a team without a `PublicEventTeam.tbl` row. 0x00D6's lists have the same, and a report on each participant
//! (`rptParticipant`), as no scoreboard is left then for `PrepareInfractionReport` to make one from.
//!
//! **PROVISIONAL**:
//! - which of the two lists has `rptParticipant` (`FUN_1405f0f90` makes it when `FUN_1405f8760`, not read, asks for it) is
//!   told by `PublicEventStats.lua`, which prepares a report itself when there is none;
//! - a participant who is not here is known by the name their unit had when the server last told of them, not by the client's
//!   cache of characters' names (`world + 0x67e8`, `FUN_1405f1540`).

use std::collections::BTreeMap;

use mlua::{Lua, Value};
use openstar_wire::{
    PublicEventLiveStatsUpdate, PublicEventParticipantStats, PublicEventRequestScoreboard,
    PublicEventStatSet, PublicEventTeamStats,
};

use crate::incident_report::{IncidentReport, LuaIncidentReport};
use crate::ui_event::EventArg;
use crate::unit::{ClientRequest, Units};

/// The fields a stat table has for `PublicEventStatType` 0 to 13 and 100 to 103, in the order of the mask's bits.
pub(crate) const STAT_FIELDS: [(u32, &str); 18] = [
    (0, "nDamage"),
    (1, "nHits"),
    (2, "nHaters"),
    (3, "nKills"),
    (4, "nDeaths"),
    (5, "nHealed"),
    (6, "nContributions"),
    (7, "nDamageReceived"),
    (8, "nHealingReceived"),
    (9, "nAssists"),
    (10, "nSaves"),
    (11, "nOverhealed"),
    (12, "nOverhealingReceived"),
    (13, "nMedalPoints"),
    (100, "nMaxMultiKills"),
    (101, "nLongestImpulse"),
    (102, "nLongestLife"),
    (103, "nKillStreak"),
];
/// The first `PublicEventStatType` of the custom stats.
const CUSTOM_STAT: u32 = 200;
/// `IncidentReportLib.CodeEnumReportPlayerSource` 7 and the reason a report starts with.
const SOURCE_PUBLIC_EVENT: u32 = 7;
const REASON_DEFAULT: u32 = 3;

/// A `PublicEventCustomStat.tbl` row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomStatRow {
    /// `publicEventTypeEnum` (`+0x04`) and `publicEventId` (`+0x08`), 0 for every event of the type.
    pub event_type: u32,
    pub event: u32,
    /// `statIndex` (`+0x0c`).
    pub index: u32,
    /// `localizedTextIdStatName` (`+0x10`) as text.
    pub name: String,
    /// `iconPath` (`+0x18`).
    pub icon: String,
}

/// A `PublicEventStatDisplay.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatDisplayRow {
    /// `publicEventTypeEnum` (`+0x04`) and `publicEventId` (`+0x08`), 0 for every event of the type.
    pub event_type: u32,
    pub event: u32,
    /// `flags` (`+0x0c`): a bit for each of [`STAT_FIELDS`].
    pub flags: u32,
}

/// Someone on the scoreboard (`event + 0x1c0`, 0xe0 bytes).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Participant {
    pub team: u32,
    pub unit: u32,
    pub character: (u16, u64),
    pub name: String,
    pub class: u32,
    pub path: u32,
    pub stats: BTreeMap<u32, u32>,
}

/// The live scoreboard of an event.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scoreboard {
    /// `event + 0x1d8`: it was asked for.
    pub asked: bool,
    /// `event + 0x1b0`: each team's stats, in the order they came.
    pub teams: Vec<(u32, BTreeMap<u32, u32>)>,
    /// `event + 0x1c0`, in that order too: `PrepareInfractionReport` names one by its place.
    pub participants: Vec<Participant>,
}

/// The stats of a `PublicEventStatSet` by `PublicEventStatType` (`FUN_1405f8c40`): the values are in the order of the
/// mask's bits, [`STAT_FIELDS`]' and then the six custom ones.
pub(crate) fn stat_values(set: &PublicEventStatSet) -> BTreeMap<u32, u32> {
    let kind = |bit: u32| STAT_FIELDS.get(bit as usize).map_or(CUSTOM_STAT + bit - STAT_FIELDS.len() as u32, |f| f.0);
    let bits = (0..24).filter(|bit| set.stat_bitmask >> bit & 1 != 0);
    bits.zip(&set.values).map(|(bit, &value)| (kind(bit), value)).collect()
}

impl Units {
    /// The custom stats of event `id` by index (`FUN_1405f6f90`): its own rows, or else its type's. Rows without one of index 0
    /// are passed over, and there are six at most.
    fn custom_stat_rows(&self, id: u32) -> Vec<&CustomStatRow> {
        let kind = self.public_event_tables.types.get(&id);
        let rows = |of: &dyn Fn(&CustomStatRow) -> bool| {
            let mut rows: Vec<_> = self.public_event_tables.custom_stats.iter().filter(|r| of(r) && r.index < 6).collect();
            rows.sort_by_key(|r| r.index);
            Some(rows).filter(|rows| rows.first().is_some_and(|r| r.index == 0))
        };
        rows(&|r| r.event == id).or_else(|| rows(&|r| r.event == 0 && Some(&r.event_type) == kind)).unwrap_or_default()
    }

    /// `arCustomStats`: `{ strName, strIcon, nValue }` of each custom stat of the event, one without a name too (every
    /// event of type 0 has one such; checked against the real client on 2026-12-29).
    fn custom_stats(&self, id: u32, stats: &BTreeMap<u32, u32>) -> EventArg {
        let rows = self.custom_stat_rows(id);
        let table = |r: &CustomStatRow| {
            EventArg::Table(vec![
                ("strName", EventArg::Str(r.name.clone())),
                ("strIcon", EventArg::Str(r.icon.clone())),
                ("nValue", EventArg::Int(stats.get(&(CUSTOM_STAT + r.index)).map_or(0, |&v| v.into()))),
            ])
        };
        EventArg::List(rows.into_iter().map(table).collect())
    }

    /// Event `id`'s stats as the addons read them, with `more` fields.
    pub(crate) fn stats_table(&self, id: u32, stats: &BTreeMap<u32, u32>, more: Vec<(&'static str, EventArg)>) -> EventArg {
        let field = |&(kind, name): &(u32, &'static str)| (name, EventArg::Int(stats.get(&kind).map_or(0, |&v| v.into())));
        let mut fields: Vec<_> = STAT_FIELDS.iter().map(field).collect();
        fields.push(("arCustomStats", self.custom_stats(id, stats)));
        fields.extend(more);
        EventArg::Table(fields)
    }

    /// The player's own, with their name as `name_key` (`strPlayerName` for `GetMyStats`, `strName` in `PublicEventEnd`) and
    /// their team's.
    pub(crate) fn my_stats_table(&self, id: u32, stats: &BTreeMap<u32, u32>, name_key: &'static str) -> EventArg {
        let name = self.player().and_then(|p| self.get(p)).map_or(String::new(), |p| p.name.clone());
        let team = self.public_events().get(&id).and_then(|e| self.team_name(e.team)).unwrap_or(EventArg::Nil);
        self.stats_table(id, stats, vec![(name_key, EventArg::Str(name)), ("strTeamName", team)])
    }

    /// `arTeamStats`' or `arParticipantStats`' part for a team: its name, `None` without a row.
    fn team_name(&self, team: u32) -> Option<EventArg> {
        self.public_event_tables.team_names.get(&team).map(|n| EventArg::Str(n.clone()))
    }

    /// `{ arTeamStats, arParticipantStats }` of the event's scoreboard, with a report on each participant when `reported`.
    pub(crate) fn scoreboard_fields(&self, id: u32, board: &Scoreboard, mine: u32, reported: bool) -> [(&'static str, EventArg); 2] {
        let teams = board.teams.iter().filter_map(|(team, stats)| {
            let more = vec![("strTeamName", self.team_name(*team)?), ("bIsMyTeam", EventArg::Bool(*team == mine))];
            Some(self.stats_table(id, stats, more))
        });
        let participants = board.participants.iter().filter_map(|p| {
            let mut more = vec![
                ("strName", EventArg::Str(p.name.clone())),
                ("strTeamName", self.team_name(p.team)?),
                ("unitParticipant", self.unit_arg(p.unit)),
                ("eClass", EventArg::Int(p.class.into())),
                ("ePlayerPath", EventArg::Int(p.path.into())),
            ];
            if reported {
                more.push(("rptParticipant", EventArg::IncidentReport(Box::new(self.participant_report(p, REASON_DEFAULT)))));
            }
            Some(self.stats_table(id, &p.stats, more))
        });
        let (teams, participants) = (teams.collect(), participants.collect());
        [("arTeamStats", EventArg::List(teams)), ("arParticipantStats", EventArg::List(participants))]
    }

    /// Puts what a message tells in place of what the board has of the same teams and characters.
    pub(crate) fn update_scoreboard(
        &self,
        board: &mut Scoreboard,
        teams: &[PublicEventTeamStats],
        participants: &[PublicEventParticipantStats],
    ) {
        for t in teams {
            let (team, stats) = (u32::from(t.team_id), stat_values(&t.stats));
            match board.teams.iter_mut().find(|(id, _)| *id == team) {
                Some(known) => known.1 = stats,
                None => board.teams.push((team, stats)),
            }
        }
        for p in participants {
            let character = (p.identity.realm_id, p.identity.character_id);
            let known = board.participants.iter().position(|k| k.character == character);
            let name = self.get(p.unit_id).map(|u| u.name.clone());
            let name = name.or_else(|| Some(board.participants[known?].name.clone())).unwrap_or_default();
            let participant = Participant {
                team: p.team_id.into(),
                unit: p.unit_id,
                character,
                name,
                class: p.class_id,
                path: p.path_or_faction_id,
                stats: stat_values(&p.stats),
            };
            match known {
                Some(i) => board.participants[i] = participant,
                None => board.participants.push(participant),
            }
        }
    }

    /// 0x0130 (module docs).
    pub(crate) fn public_event_live_stats(&self, m: &PublicEventLiveStatsUpdate) {
        let id = u32::from(m.public_event_id);
        if !self.in_public_event(id) {
            return;
        }
        let mut board = self.public_events().get(&id).map(|e| e.scoreboard.clone()).unwrap_or_default();
        self.update_scoreboard(&mut board, &m.teams, &m.participants);
        if let Some(e) = self.public_events.borrow_mut().get_mut(&id) {
            e.scoreboard = board;
        }
        self.fire("PublicEventLiveStatsUpdate", vec![EventArg::PublicEvent(id)]);
    }

    /// `PublicEvent:RequestScoreboard`.
    pub(crate) fn request_scoreboard(&self, id: u32, on: bool) {
        let changed = self.public_events.borrow_mut().get_mut(&id).is_some_and(|e| {
            std::mem::replace(&mut e.scoreboard.asked, on) != on
        });
        if changed {
            let request = PublicEventRequestScoreboard { public_event_id: id as u16, enable: on };
            self.push_request(ClientRequest::PublicEventRequestScoreboard(request));
        }
    }

    fn participant_report(&self, p: &Participant, reason: u32) -> IncidentReport {
        let name = Some(p.name.clone()).filter(|n| !n.is_empty());
        IncidentReport::new(&self.ui_texts, name, None, reason, SOURCE_PUBLIC_EVENT, p.unit.into(), p.character)
    }

    /// `PublicEvent:GetStatsToDisplay` (`FUN_1405f13f0`): the names of the stats whose columns the event shows, by its own row,
    /// or else the last of its type.
    pub(crate) fn stats_to_display(&self, id: u32) -> Vec<&'static str> {
        let rows = &self.public_event_tables.stat_displays;
        let kind = self.public_event_tables.types.get(&id);
        let of_type = || rows.iter().rfind(|r| r.event == 0 && Some(&r.event_type) == kind);
        let flags = rows.iter().find(|r| r.event == id).or_else(of_type).map_or(0, |r| r.flags);
        STAT_FIELDS.iter().enumerate().filter(|(bit, _)| flags >> bit & 1 != 0).map(|(_, f)| f.1).collect()
    }
}

/// `PublicEvent:PrepareInfractionReport(nParticipant[, eReason])` (`FUN_14068bb80`): a report on the scoreboard's
/// participant of that place, from 1; nil for none.
pub(crate) fn prepare_report(lua: &Lua, u: &Units, id: u32, place: Value, reason: Value) -> mlua::Result<Option<LuaIncidentReport>> {
    let place = crate::costume::int_arg(lua, place, 0, "PrepareInfractionReport")?;
    let reason = crate::costume::int_arg(lua, reason, REASON_DEFAULT as i32, "PrepareInfractionReport")? as u32;
    let events = u.public_events();
    let board = events.get(&id).map(|e| &e.scoreboard);
    let participant = board.and_then(|b| b.participants.get(usize::try_from(place - 1).ok()?));
    Ok(crate::incident_report::push(lua, participant.map(|p| u.participant_report(p, reason))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_come_in_the_order_of_the_bits() {
        let set = PublicEventStatSet { stat_bitmask: 1 | 1 << 13 | 1 << 14 | 1 << 19, values: vec![5, 6, 7, 8] };
        assert_eq!(stat_values(&set), [(0, 5), (13, 6), (100, 7), (201, 8)].into());
    }
}
