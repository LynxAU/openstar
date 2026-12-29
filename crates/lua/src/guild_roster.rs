//! A guild's roster and event log (`crate::guild`), and the character names the logs wait for.
//!
//! - 0x04A0 GuildRosterBatch (`FUN_14057c650`) adds members or updates those the roster has; the last batch marks it
//!   loaded (`+0x2fc`) and fires `GuildRoster(guild, arRoster)` (`FUN_140427560`). `Guild:RequestMembers`
//!   (`FUN_14057e830`) asks for it with 0x04B1 op 0x0b.
//! - 0x04A3 GuildMemberUpdated (`FUN_14057cc70`): the member, the counts, then `GuildMemberChange(guild, tMember)`.
//!   0x04A2 GuildMemberRemoved (`FUN_140582630`): the member goes, the counts, then `GuildMemberChange(guild)`.
//! - 0x0489 GuildEventLogList (`FUN_14057dbd0`) replaces the event log and fires `GuildEventLogChange(guild)`, or
//!   carries bank log lines (`crate::guild_bank`). 0x0487 (`FUN_14057e3c0`) adds an event, 0x048A (`FUN_140582790`)
//!   drops one; both fire `GuildEventLogChange` too.
//! - 0x04D4 UnitGuildMembershipsUpdate (`FUN_140584240`) replaces the guild ids of a unit (`unit + 0xa0`), which
//!   `Guild:IsUnitMember` searches, and fires `UnitMemberOfGuildChange(unit)`.
//!
//! A log names characters by id. Names the client does not have (`world + 0x67e8`, `crate::loot`) are asked for with
//! 0x0597 (`FUN_1403f82f0`): the event log shows "Unknown" until they come and is announced again then, a bank log's
//! event waits for all of them.
//!
//! The roster is kept by realm and character id (`FUN_140580d70`). A member's `fLastOnline` is 0 while they are online,
//! else the days since they were.
//!
//! **PROVISIONAL**: a name the server does not know counts as answered, and there is no end to the wait (the client's
//! ends after 60 s, `FUN_14057acf0`; what `FUN_14057add0` and `FUN_14057ae00` then do is not read).

use std::collections::HashSet;

use openstar_wire::{AnyMessage, CharacterIdentity, CharacterInfoRequest, ChatCharacterIdentity, GuildEventLogEntry};
use openstar_wire::GuildMemberEntry;

use crate::guild::{DayStamp, Guild};
use crate::guild_bank::BankLog;
use crate::ui_event::EventArg;
use crate::unit::{ClientRequest, Units};

/// A character: realm and character id.
pub(crate) type CharacterKey = (u16, u64);

/// The kind the guild logs look names up with (`FUN_14057acf0`, `FUN_1403f82f0(world, 8, ...)`).
const LOOKUP_KIND: u8 = 8;
/// `fLastOnline` of a member whose last time online is not in the past.
const JUST_NOW: f32 = 1e-6;

/// `GuildLib.CodeEnumGuildEventType` of the events about a member, whose names are asked for.
const MEMBER_EVENTS: std::ops::RangeInclusive<u32> = 3..=5;

/// A member of a roster (0x58 bytes).
#[derive(Debug, Clone, PartialEq)]
pub struct RosterMember {
    pub entry: GuildMemberEntry,
    /// `+0x30`: when they were last online, `None` while they are.
    last_online: Option<DayStamp>,
}

impl RosterMember {
    fn new(m: &GuildMemberEntry, clock: u32) -> RosterMember {
        let days = m.last_online_days;
        RosterMember { entry: m.clone(), last_online: (days != 0.0).then(|| DayStamp::new(days, clock)) }
    }

    /// `fLastOnline` (`FUN_1405808c0`).
    fn days_offline(&self, clock: u32) -> f32 {
        match self.last_online.map(|t| t.days_from(clock)) {
            None => 0.0,
            Some(days) if days >= 0.0 => JUST_NOW,
            Some(days) => -days,
        }
    }

    fn key(&self) -> CharacterKey {
        (self.entry.identity.realm_id, self.entry.identity.character_id)
    }
}

/// One entry of a guild's event log (`GuildEventLogEntry`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GuildEvent {
    /// `GuildLib.CodeEnumGuildEventType`.
    pub kind: u32,
    /// The entry's four 64-bit arguments (`+0x38..+0x57`).
    pub args: [u64; 4],
    /// When it happened (`+0x60`).
    pub when: DayStamp,
}

/// The four 64-bit arguments of a log entry.
pub(crate) fn entry_args(e: &GuildEventLogEntry) -> [u64; 4] {
    std::array::from_fn(|i| {
        let mut b = [0; 8];
        b.copy_from_slice(&e.args_raw[i * 8..i * 8 + 8]);
        u64::from_le_bytes(b)
    })
}

/// The lookups the guild logs wait for.
#[derive(Debug, Default)]
pub struct GuildNames {
    /// Asked for with 0x0597 and not answered.
    asked: HashSet<CharacterKey>,
    /// Answered without a name.
    unknown: HashSet<CharacterKey>,
    /// Guilds whose event log has names asked for.
    events: Vec<u64>,
    /// Bank logs with names asked for.
    pub(crate) bank_logs: Vec<BankLog>,
}

impl GuildEvent {
    fn new(e: &GuildEventLogEntry, clock: u32) -> GuildEvent {
        GuildEvent { kind: e.event_type, args: entry_args(e), when: DayStamp::new(e.elapsed_days, clock) }
    }
}

impl Units {
    /// `FUN_1403f82f0`: a character's name, or why there is none: asked for (with 0x0597, once until it is answered), or
    /// not known to the server (`Ok(None)`).
    pub(crate) fn wanted_name(&self, who: CharacterKey) -> Result<Option<String>, ()> {
        let name = self.character_name(&CharacterIdentity { realm_id: who.0, character_id: who.1 });
        let mut names = self.guild_names.borrow_mut();
        if name.is_some() || names.unknown.contains(&who) {
            return Ok(name);
        }
        if names.asked.insert(who) {
            drop(names);
            self.push_request(ClientRequest::CharacterInfo(CharacterInfoRequest {
                kind: LOOKUP_KIND,
                character: ChatCharacterIdentity { realm_id: who.0, character_id: who.1 },
            }));
        }
        Err(())
    }

    /// 0x0598 or 0x0599 answered a lookup: the logs that waited for it go on.
    pub(crate) fn name_answered(&self, who: CharacterKey) {
        let known = self.character_name(&CharacterIdentity { realm_id: who.0, character_id: who.1 }).is_some();
        let (events, logs) = {
            let mut names = self.guild_names.borrow_mut();
            if !names.asked.remove(&who) {
                return;
            }
            if !known {
                names.unknown.insert(who);
            }
            (std::mem::take(&mut names.events), std::mem::take(&mut names.bank_logs))
        };
        for id in events {
            self.ask_event_names(id);
            if !self.guild_names.borrow().events.contains(&id) {
                self.fire("GuildEventLogChange", vec![EventArg::Guild(id)]);
            }
        }
        for log in logs {
            self.bank_log(log);
        }
    }

    /// Asks for the names the event log of guild `id` lacks.
    fn ask_event_names(&self, id: u64) {
        let wanted: Vec<CharacterKey> = {
            let guilds = self.guilds();
            let Some(g) = guilds.get(id) else { return };
            g.event_log.values().filter(|e| MEMBER_EVENTS.contains(&e.kind)).map(|e| (g.me.0, e.args[0])).collect()
        };
        let mut waiting = false;
        for who in wanted {
            waiting |= self.wanted_name(who).is_err();
        }
        let events = &mut self.guild_names.borrow_mut().events;
        if waiting && !events.contains(&id) {
            events.push(id);
        }
    }

    /// The roster and event log messages, and 0x04D4; returns whether `msg` was one.
    pub(crate) fn apply_guild_roster(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::GuildRosterBatch(m) => {
                let (id, clock) = (m.guild.guild_id, self.clock());
                let known = self.with_guild_mut(id, |g| {
                    for e in &m.members {
                        g.set_member(e, clock);
                    }
                    g.roster_loaded |= m.is_final_batch;
                });
                if known.is_some() && m.is_final_batch {
                    self.roster_event(id);
                }
            }
            AnyMessage::GuildMemberUpdated(m) => {
                let (id, clock) = (m.guild.guild_id, self.clock());
                let known = self.with_guild_mut(id, |g| {
                    g.set_member(&m.member, clock);
                    g.member_count = m.member_count.into();
                    g.online_member_count = m.online_member_count.into();
                });
                if known.is_some() {
                    let member = EventArg::Table(self.member_fields(&RosterMember::new(&m.member, clock)));
                    self.fire("GuildMemberChange", vec![EventArg::Guild(id), member]);
                }
            }
            AnyMessage::GuildMemberRemoved(m) => {
                self.guild_updated(m.guild.guild_id, "GuildMemberChange", |g| {
                    g.roster.retain(|e| e.entry.identity != m.member);
                    g.member_count = m.member_count.into();
                    g.online_member_count = m.online_member_count.into();
                });
            }
            AnyMessage::GuildEventLogList(m) if m.is_bank_log => {
                if self.guilds().get(m.guild.guild_id).is_some() {
                    self.bank_log(BankLog { guild: m.guild.guild_id, entries: m.entries.clone() });
                }
            }
            AnyMessage::GuildEventLogList(m) => {
                let clock = self.clock();
                self.log_changed(m.guild.guild_id, |g| {
                    g.event_log = m.entries.iter().map(|e| (e.event_id, GuildEvent::new(e, clock))).collect();
                });
            }
            AnyMessage::GuildEventLogAdded(m) => {
                let event = GuildEvent::new(&m.entry, self.clock());
                self.log_changed(m.guild.guild_id, |g| {
                    g.event_log.insert(m.entry.event_id, event);
                });
            }
            AnyMessage::GuildEventLogRemoved(m) => {
                self.log_changed(m.guild.guild_id, |g| {
                    g.event_log.remove(&m.event_id);
                });
            }
            AnyMessage::UnitGuildMembershipsUpdate(m) => {
                if self.update(m.unit_id, |u| u.guilds = m.guilds.iter().map(|g| g.guild_id).collect()) {
                    self.fire("UnitMemberOfGuildChange", vec![EventArg::Unit(m.unit_id)]);
                }
            }
            other => return self.apply_guild_bank(other),
        }
        true
    }

    /// Changes a guild's event log, asks for the names it lacks and fires `GuildEventLogChange(guild)`.
    fn log_changed(&self, id: u64, f: impl FnOnce(&mut Guild)) {
        if self.with_guild_mut(id, f).is_some() {
            self.ask_event_names(id);
            self.fire("GuildEventLogChange", vec![EventArg::Guild(id)]);
        }
    }

    /// `FUN_140427560`: `GuildRoster(guild, arRoster)`.
    pub(crate) fn roster_event(&self, id: u64) {
        let roster: Vec<EventArg> = {
            let guilds = self.guilds();
            let Some(g) = guilds.get(id) else { return };
            g.roster.iter().map(|m| EventArg::Table(self.member_fields(m))).collect()
        };
        self.fire("GuildRoster", vec![EventArg::Guild(id), EventArg::List(roster)]);
    }

    /// `FUN_1405808c0`: one member as the events give it. The client reads the losses for `nPvPDraws` too.
    fn member_fields(&self, member: &RosterMember) -> Vec<(&'static str, EventArg)> {
        let m = &member.entry;
        let int = |v: u32| EventArg::Int((v as i32).into());
        let class = self.class_name(m.class_id, m.gender.into()).unwrap_or_default();
        vec![
            ("strName", EventArg::Str(m.name.to_string_lossy())),
            ("nRank", int(m.rank_index.wrapping_add(1))),
            ("eClass", int(m.class_id)),
            ("strClass", EventArg::Str(class)),
            ("ePathType", int(m.path_id)),
            ("nLevel", int(m.level)),
            ("fLastOnline", EventArg::Float(member.days_offline(self.clock()).into())),
            ("nPvPWins", int(m.pvp_wins)),
            ("nPvPLosses", int(m.pvp_losses)),
            ("nPvPDraws", int(m.pvp_losses)),
            ("strNote", EventArg::Str(m.note.to_string_lossy())),
            ("nCommunityReservedPlotIndex", int(m.community_reserved_plot_index)),
        ]
    }
}

impl Guild {
    /// `FUN_140580d70`: a member of the roster, in place of the entry it has; the player's own fields too for theirs.
    pub(crate) fn set_member(&mut self, m: &GuildMemberEntry, clock: u32) {
        let member = RosterMember::new(m, clock);
        match self.roster.binary_search_by_key(&member.key(), RosterMember::key) {
            Ok(at) => self.roster[at] = member,
            Err(at) => self.roster.insert(at, member),
        }
        if self.me == (m.identity.realm_id, m.identity.character_id) {
            self.set_me(m);
        }
    }
}
