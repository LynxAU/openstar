//! The public events the player is in (`CPublicEventClientManager`, `DAT_140c65980`, `spec/rules/public-events.md`)
//! and `PublicEvent.GetActiveEvents`.
//!
//! Kept here: the joined events by `PublicEvent.tbl` id, with their team, clock, reward, locations and own stats, from
//! 0x0112 PublicEventJoin (`FUN_1405f2ae0`), until a world change (0x00AD clears the client manager). 0x0113
//! PublicEventLeave and 0x00D6 PublicEventEnd end one with their reason (`event + 0x1d0`): it is no longer active, and
//! stays only so the events' handlers, which run after the message is applied, can still read it. **PROVISIONAL**: the
//! client fires, then resets the event. Of their objectives the state, clock, busy flag, notification mode and
//! locations are kept, from 0x0112, 0x0132, 0x0133, 0x0134 and 0x0131, with the units 0x08BB and 0x08BC bind to them:
//! [`crate::quest_target`] marks units by them.
//!
//! The messages fire what the trackers listen to: `PublicEventStart`, `PublicEventLeave`, `PublicEventEnd`,
//! `PublicEventUpdate`, `PublicEventObjectiveUpdate`, `PublicEventStatsUpdate`, the four location events and the two
//! banner messages. The `Game.PublicEvent` and `Game.PublicEventObjective` objects are in
//! [`crate::public_event_object`].
//!
//! The zone's active events (`CPublicEventDataManager`, `DAT_140c65988 + 0xd0`) come from 0x0700
//! ActivePublicEventState (`FUN_140496b10`): `active` adds the id and fires `PublicEventStart(event)`, else it is
//! removed and `PublicEventCleared(event)` fires (`spec/protocol/0x0700-ActivePublicEventState.md`).
//! `PublicEventsLib.GetActivePublicEventList()` (`FUN_140762360`) is `{ [id] = event }` over them, for ids with a
//! `PublicEvent.tbl` row (`DAT_140c65988 + 0x10`) whose `liveEventIdLifetime` (`+0x24`) is not a `LiveEvent.tbl`
//! row with flag 0x8 (`+0x0c`). **PROVISIONAL**: the two events fire only for ids with a `PublicEvent.tbl` row.
//!
//! The votes (`DAT_140c65980 + 0x30`) are a list in arrival order; the front one is the active vote the UI shows.
//! 0x06F1 PublicEventVoteStart (`FUN_1405f5170`) and 0x06FE PublicEventVoteSync (`FUN_1405f54c0`) append one unless
//! a vote with the same row, context and event is already listed, and only for a `PublicEventVote.tbl` row; each
//! fires `PublicEventInitiateVote` when the list was empty. Start opens it votable at the current clock; Sync takes
//! the tallies (the first per choice), whether the player can still vote and the elapsed time. 0x06FF
//! PublicEventVoteTallied (`FUN_1405f5300`) adds one to a choice's tally of the vote with that event and row, and
//! 0x06FD PublicEventVoteEnd (`FUN_1405f53f0`) removes it; each fires its event (`PublicEventVoteTallied(nChoice)`,
//! `PublicEventVoteEnded(nWinner)`) when that vote was the front one or the list was empty, not for a later vote or
//! a vote not listed. `PublicEvent.GetActiveVote`, `CanVote` and `CastVote` read the front vote.
//!
//! The scoreboard and the stats' tables are in [`crate::public_event_stats`], the bomb carriers in
//! [`crate::server_event`].
//!
//! 0x0138 PublicEventObjectiveRegionUpdate (`FUN_1405f50f0`) adds or takes away a second kind of location of an
//! objective, one with a world socket, which only `GetMapRegions` reads; it fires the events 0x0131 does.

use std::collections::{BTreeMap, BTreeSet};

use mlua::{Lua, Table, Value};
use openstar_wire::{
    ActivePublicEventState, PublicEventAuxValueUpdate, PublicEventCastVote, PublicEventEnd, PublicEventJoin, PublicEventLeave,
    PublicEventLocationUpdate, PublicEventObjectiveEntry, PublicEventObjectiveExtra, PublicEventObjectiveSecondaryUpdate,
    PublicEventObjectiveRegionUpdate, PublicEventObjectiveStartNotify, PublicEventObjectiveStateUpdate, PublicEventSelfStatsUpdate,
    PublicEventSingleStatUpdate, PublicEventTeamChange, PublicEventTimerUpdate, PublicEventUnitDelta,
    PublicEventUnitSnapshot, PublicEventVoteEnd, PublicEventVoteStart, PublicEventVoteSync, PublicEventVoteTallied,
};

use crate::module::ApiModule;
pub use crate::public_event_object::{LuaPublicEvent, LuaPublicEventObjective};
use crate::public_event_object::event_of;
use crate::public_event_stats::{stat_values, CustomStatRow, Scoreboard, StatDisplayRow};
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};

/// A region's `WorldSocket` and `WorldLocation2` ids; the wire's names are older than the reading of `0x14068f700`.
fn region(r: &openstar_wire::PublicEventRegionPair) -> (u32, u32) {
    (r.world_zone_id.into(), r.hex_group_id)
}

/// A joined event.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublicEventState {
    /// `event + 0xb8`: the `PublicEventTeam.tbl` id.
    pub team: u32,
    /// `event + 0x1d0`: the `PublicEventParticipantRemoveReason` from 0x00D6 or 0x0113, once the player is out of it.
    pub result: Option<u32>,
    /// `event + 0x1c`: its clock is stopped (0x0112, 0x0136), which keeps every objective busy.
    pub paused: bool,
    /// `event + 0x20`: the clock when it started.
    pub started: u32,
    /// `event + 0x24`: the clock when its own clock stopped, while it is stopped.
    pub paused_at: u32,
    /// `event + 0x88`: `PublicEventRewardType`.
    pub reward_type: u32,
    /// `event + 0x8c..+0x97`: the Bronze, Silver and Gold thresholds.
    pub thresholds: [u32; 3],
    /// The `WorldLocation2.tbl` ids the server gave the event (0x0112, 0x0131).
    pub locations: BTreeSet<u32>,
    /// And those it gave each objective (the entries, 0x0131).
    pub objective_locations: BTreeMap<u32, BTreeSet<u32>>,
    /// The `WorldSocket` and `WorldLocation2` ids of each objective's regions (the entries, 0x0138), in the order they came.
    pub objective_regions: BTreeMap<u32, Vec<(u32, u32)>>,
    /// `event + 0xec`: the player's own stats by `PublicEventStatType` (0x0137, 0x013B, 0x00D6).
    pub stats: BTreeMap<u32, u32>,
    /// `event + 0xe8`: how many are in the player's team (0x0135).
    pub team_size: u32,
    /// `event + 0x58`: its objectives by `PublicEventObjective.tbl` id, as far as the server told of them.
    pub objectives: BTreeMap<u32, PublicEventObjective>,
    /// `objective + 0xe8` of a virtual item depot (type 28): how many it has of each `VirtualItem.tbl` item.
    pub depots: BTreeMap<u32, BTreeMap<u32, u32>>,
    pub scoreboard: Scoreboard,
}

/// An objective of a joined event.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PublicEventObjective {
    /// `objective + 0x10`: `PublicEventStatus`, 1 active.
    pub status: u32,
    /// `objective + 0x18`: its count, a bit mask for the checklists.
    pub count: u32,
    /// `objective + 0x1c`: how many it takes, 0 for as many as its row says.
    pub required: u32,
    /// `objective + 0x24`: how far it is, from 0 to 1.
    pub ratio: f32,
    /// `objective + 0x38`: the clock when it started.
    pub started: u32,
    /// `objective + 0x28`.
    pub busy: bool,
    /// `objective + 0x14`: `PublicEventObjectiveNotificationMode`.
    pub notification: u32,
    /// The clock when its timer stopped: it went busy, succeeded or failed.
    pub stopped_at: Option<u32>,
    /// `objective + 0xe0`: the team that has a capture point (types 27 and 30), 0 for none.
    pub owner: u32,
}

/// What [`crate::quest_target`] reads of a `PublicEventObjective.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PublicEventObjectiveRow {
    /// `publicEventId` (`+0x04`).
    pub event: u32,
    /// `publicEventObjectiveFlags` (`+0x08`).
    pub flags: u32,
    /// `publicEventObjectiveTypeSpecificFlags` (`+0x0c`).
    pub type_flags: u32,
    /// `publicEventTeamId` (`+0x14`).
    pub team: u32,
    /// `publicEventObjectiveTypeEnum` (`+0x28`).
    pub kind: u32,
    /// `count` (`+0x2c`).
    pub count: u32,
    /// `objectId` (`+0x30`).
    pub object: u32,
    /// `targetGroupIdRewardPane` (`+0x38`).
    pub marked_group: u32,
    /// `liveEventIdCounter` (`+0x40`).
    pub live_event: u32,
    /// `worldLocation2Id` (`+0x10`).
    pub location: u32,
    /// `failureTimeMs` (`+0x34`), 0 for none.
    pub failure_time_ms: u32,
    /// `publicEventObjectiveCategoryEnum` (`+0x3c`).
    pub category: u32,
    /// `displayOrder` (`+0x58`).
    pub display_order: u32,
    /// `publicEventObjectiveIdParent` (`+0x44`), 0 for none.
    pub parent: u32,
    /// `medalPointValue` (`+0x4c`).
    pub medal_points: u32,
}

impl PublicEventObjectiveRow {
    /// `ShowPercent` (`FUN_14068ed90`).
    pub(crate) fn shows_percent(&self) -> bool {
        self.flags & OBJECTIVE_PERCENT != 0
    }

    /// `ShowHealthBar` (`FUN_1405f1a70`).
    pub(crate) fn shows_health_bar(&self) -> bool {
        matches!(self.kind, 1 | 8 | 12 | 15 | 16 | 20) && self.type_flags & OBJECTIVE_HEALTH_BAR != 0
    }
}

/// `PublicEventStatus` 1 and 2 (3 is Failed).
const STATUS_ACTIVE: u32 = 1;
const STATUS_SUCCEEDED: u32 = 2;
/// `publicEventObjectiveFlags`: never shown, and not shown while busy.
const OBJECTIVE_HIDDEN: u32 = 0x200;
const OBJECTIVE_HIDDEN_BUSY: u32 = 0x800;
/// `LiveEvent.flags` 0x8: its counters' objectives raise no updates.
const SILENT_LIVE_EVENT: u32 = 0x8;
/// `publicEventObjectiveFlags` 0x4000 and `publicEventObjectiveTypeSpecificFlags` 0x2.
const OBJECTIVE_PERCENT: u32 = 0x4000;
const OBJECTIVE_HEALTH_BAR: u32 = 0x2;

/// What the public event objects read of the tables.
#[derive(Debug, Clone, Default)]
pub struct PublicEventTables {
    /// `PublicEvent.tbl` `localizedTextIdName` (`row + 0x0c`) as text by id.
    pub names: std::collections::HashMap<u32, String>,
    /// `PublicEvent.tbl` ids, with whether their `liveEventIdLifetime` is a `LiveEvent.tbl` row with flag 0x8
    /// (left out of `GetActivePublicEventList`).
    pub events: std::collections::HashMap<u32, bool>,
    /// `PublicEvent.tbl` `worldLocation2Id` (`row + 0x14`) by id, for the rows that have one.
    pub locations: std::collections::HashMap<u32, u32>,
    /// `PublicEvent.tbl` `worldId` and `worldZoneId` (`row + 0x04`, `+0x08`) by id.
    pub places: std::collections::HashMap<u32, (u32, u32)>,
    /// `PublicEvent.tbl` `publicEventTypeEnum` (`row + 0x18`) by id.
    pub types: std::collections::HashMap<u32, u32>,
    /// `PublicEvent.tbl` `liveEventIdLifetime` (`row + 0x24`) by id, for the rows whose id is a `LiveEvent.tbl` row.
    pub live_events: std::collections::HashMap<u32, u32>,
    /// `PublicEvent.tbl` `minPlayerLevel` (`row + 0x20`) by id.
    pub min_levels: std::collections::HashMap<u32, u32>,
    /// `PublicEvent.tbl` `publicEventFlags` (`row + 0x28`) by id.
    pub flags: std::collections::HashMap<u32, u32>,
    /// `PublicEvent.tbl` `failureTimeMs` (`row + 0x10`) by id, for the timed ones.
    pub failure_times: std::collections::HashMap<u32, u32>,
    /// `PublicEvent.tbl` `localizedTextIdEnd` (`row + 0x2c`) as text by id.
    pub end_texts: std::collections::HashMap<u32, String>,
    /// `PublicEventObjective.tbl` rows by id.
    pub objectives: std::collections::HashMap<u32, PublicEventObjectiveRow>,
    /// Their texts by id.
    pub objective_texts: std::collections::HashMap<u32, ObjectiveText>,
    /// `PublicEvent.tbl` `publicEventIdParent` (`row + 0x1c`) by id, for the rows that have one.
    pub parents: std::collections::HashMap<u32, u32>,
    /// `PublicEventTeam.tbl` `localizedTextIdName` as text by id.
    pub team_names: std::collections::HashMap<u32, String>,
    /// `PublicEventCustomStat.tbl` and `PublicEventStatDisplay.tbl`, in table order.
    pub custom_stats: Vec<CustomStatRow>,
    pub stat_displays: Vec<StatDisplayRow>,
    /// `PublicEventVote.tbl` rows by id.
    pub votes: std::collections::HashMap<u32, VoteRow>,
}

/// The texts of a `PublicEventObjective.tbl` row, "" for none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObjectiveText {
    /// `localizedTextId` (`+0x18`), for the team the objective is for.
    pub description: String,
    /// `localizedTextIdOtherTeam` (`+0x1c`), for another team.
    pub other_description: String,
    /// `localizedTextIdShort` (`+0x20`).
    pub short: String,
    /// `localizedTextIdOtherTeamShort` (`+0x24`).
    pub other_short: String,
    /// `localizedTextIdParticipantAdd` (`+0x50`): the banner on joining.
    pub join: String,
    /// `localizedTextIdStart` (`+0x54`): the banner on starting.
    pub start: String,
}

/// A `PublicEventVote.tbl` row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VoteRow {
    /// `localizedTextIdTitle` (`+0x04`)'s text.
    pub title: String,
    /// `localizedTextIdDescription` (`+0x08`)'s text.
    pub description: String,
    /// `localizedTextIdOption00..04` (`+0x0c`)'s texts: each choice's description; a choice exists when its text
    /// is not empty.
    pub options: [String; 5],
    /// `localizedTextIdLabel00..04` (`+0x20`)'s texts, `None` for id 0 (the client pushes nil).
    pub labels: [Option<String>; 5],
    /// `durationMS` (`+0x34`).
    pub duration_ms: u32,
    /// `assetPathSprite` (`+0x38`).
    pub sprite: String,
}

/// A vote in the client manager's list (`FUN_1405f4b60` builds one, 0x38 bytes).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublicEventVote {
    /// `+0x00`: the `PublicEventVote.tbl` row.
    pub vote: u32,
    /// `+0x08`: the public event id.
    pub event: u32,
    /// `+0x0c`: the vote's context id.
    pub context: u32,
    /// `+0x10`: whether the player can still vote.
    pub can_vote: bool,
    /// `+0x14`: when it started on the client clock (`DAT_140c636a8`).
    pub start: u32,
    /// `+0x18`: the tally per choice.
    pub tallies: BTreeMap<u32, u32>,
}

impl Units {
    /// Sets the `PublicEvent.tbl` / `LiveEvent.tbl` data the public events read.
    pub fn with_public_event_tables(mut self, tables: PublicEventTables) -> Units {
        self.public_event_tables = tables;
        self
    }

    /// The zone's active events (`DAT_140c65988 + 0xd0`).
    pub fn active_public_events(&self) -> std::cell::Ref<'_, std::collections::BTreeSet<u32>> {
        self.active_public_events.borrow()
    }

    /// 0x0700: marks the event active or cleared.
    pub(crate) fn active_public_event_state(&self, m: &ActivePublicEventState) {
        let id = m.public_event_id;
        let bonus = self.bonus_live_events();
        if m.active {
            self.active_public_events.borrow_mut().insert(id);
        } else {
            self.active_public_events.borrow_mut().remove(&id);
        }
        if self.public_event_tables.events.contains_key(&id) {
            let name = if m.active { "PublicEventStart" } else { "PublicEventCleared" };
            self.fire(name, vec![EventArg::PublicEvent(id)]);
        }
        if self.bonus_live_events() != bonus {
            self.fire("BonusEventsChanged", Vec::new());
        }
    }

    /// The events the player joined since entering this world, by `PublicEvent.tbl` id. One with a
    /// [`PublicEventState::result`] is over.
    pub fn public_events(&self) -> std::cell::Ref<'_, BTreeMap<u32, PublicEventState>> {
        self.public_events.borrow()
    }

    /// Whether the player is in event `id` (`event + 0x18`).
    pub(crate) fn in_public_event(&self, id: u32) -> bool {
        self.public_events().get(&id).is_some_and(|e| e.result.is_none())
    }

    /// 0x0112 (`FUN_1405f2ae0`): joins the event, unless the player is in it already; `PublicEventLocationAdded` for each of
    /// its locations (seen before the start in the real client on 2026-12-29), `PublicEventStart`, and
    /// `PublicEventObjectiveJoinedMessage` for an active objective with a banner.
    pub(crate) fn public_event_join(&self, m: &PublicEventJoin) {
        let id = u32::from(m.public_event_id);
        if self.in_public_event(id) {
            return;
        }
        let now = self.clock();
        let state = PublicEventState {
            team: m.joined_team_id.into(),
            paused: m.timer_paused,
            started: now.wrapping_sub(m.elapsed_time_ms),
            paused_at: now,
            reward_type: m.reward_type,
            thresholds: m.reward_thresholds,
            locations: m.location_ids.iter().copied().collect(),
            ..Default::default()
        };
        self.public_events.borrow_mut().insert(id, state);
        for o in &m.objectives {
            self.set_public_event_objective(o);
        }
        for _ in &m.location_ids {
            self.fire("PublicEventLocationAdded", vec![EventArg::PublicEvent(id)]);
        }
        self.fire("PublicEventStart", vec![EventArg::PublicEvent(id)]);
        for o in &m.objectives {
            let objective = u32::from(o.objective_id);
            let banner = self.public_event_tables.objective_texts.get(&objective).is_some_and(|t| !t.join.is_empty());
            if banner && o.state.status == STATUS_ACTIVE {
                self.fire("PublicEventObjectiveJoinedMessage", vec![EventArg::PublicEventObjective(objective)]);
            }
        }
    }

    /// Changes a joined event's objective, by its row's event; whether there is such an event.
    fn with_event_objective(&self, id: u16, change: impl FnOnce(&mut PublicEventObjective)) -> bool {
        let id = u32::from(id);
        let Some(row) = self.public_event_tables.objectives.get(&id) else { return false };
        let mut events = self.public_events.borrow_mut();
        let Some(event) = events.get_mut(&row.event).filter(|e| e.result.is_none()) else { return false };
        change(event.objectives.entry(id).or_default());
        true
    }

    /// `PublicEventObjectiveUpdate`, which `FUN_1405f7c80` holds back for a counter of a `LiveEvent` with flag 0x8.
    fn fire_objective_update(&self, id: u32) {
        let row = self.public_event_tables.objectives.get(&id);
        let live = row.and_then(|r| self.live_event_tables.rows.get(&r.live_event));
        if live.is_none_or(|l| l.flags & SILENT_LIVE_EVENT == 0) {
            self.fire("PublicEventObjectiveUpdate", vec![EventArg::PublicEventObjective(id)]);
        }
    }

    /// An objective as the server gives it (0x0112's entries, 0x0132).
    fn set_public_event_objective(&self, o: &PublicEventObjectiveEntry) -> bool {
        let now = self.clock();
        let started = now.wrapping_sub(o.elapsed_time_ms);
        let known = self.with_event_objective(o.objective_id, |s| {
            let (status, count, required, ratio) =
                (o.state.status, o.state.count, o.state.required_count, o.state.progress_ratio);
            let stopped_at = (o.is_busy || status >= STATUS_SUCCEEDED).then_some(now);
            *s = PublicEventObjective {
                owner: s.owner,
                status,
                count,
                required,
                ratio,
                started,
                busy: o.is_busy,
                notification: o.notification_mode,
                stopped_at,
            };
        });
        let id = u32::from(o.objective_id);
        if let Some(row) = self.public_event_tables.objectives.get(&id).filter(|_| known) {
            if let Some(event) = self.public_events.borrow_mut().get_mut(&row.event) {
                event.objective_locations.insert(id, o.location_ids.iter().copied().collect());
                event.objective_regions.insert(id, o.regions.iter().map(region).collect());
            }
        }
        self.objective_extra(id, &o.state.extra);
        known
    }

    /// What an objective's state says for its type alone: the team that has a capture point (`FUN_1405f24c0`), what is in
    /// a depot of virtual items (`FUN_1405f2510`). PROVISIONAL: the list is all there is.
    fn objective_extra(&self, id: u32, extra: &PublicEventObjectiveExtra) {
        let Some(row) = self.public_event_tables.objectives.get(&id) else { return };
        let mut events = self.public_events.borrow_mut();
        let Some(event) = events.get_mut(&row.event).filter(|e| e.result.is_none()) else { return };
        match extra {
            PublicEventObjectiveExtra::OwningTeamId(team) if matches!(row.kind, 27 | 30) => {
                event.objectives.entry(id).or_default().owner = team.value;
            }
            PublicEventObjectiveExtra::VirtualDepotItems(items) if row.kind == 28 => {
                event.depots.insert(id, items.entries.iter().map(|e| (e.virtual_item_id.into(), e.count)).collect());
            }
            _ => {}
        }
    }

    /// Whether the objective is under way: the player is in its event, and it is active (its vtable `+0x68`, `0x1405f6b40`).
    pub(crate) fn event_objective_active(&self, id: u32) -> bool {
        let event = self.public_event_tables.objectives.get(&id).map_or(0, |r| r.event);
        self.in_public_event(event) && self.event_objective(id).status == STATUS_ACTIVE
    }

    /// 0x0132 (`FUN_1405f3520`): an objective as it is.
    pub(crate) fn public_event_objective(&self, o: &PublicEventObjectiveEntry) {
        if self.set_public_event_objective(o) {
            self.fire_objective_update(o.objective_id.into());
        }
    }

    /// 0x0134 (`FUN_1405f3680`): its state.
    pub(crate) fn public_event_objective_state(&self, m: &PublicEventObjectiveStateUpdate) {
        let now = self.clock();
        let changed = self.with_event_objective(m.objective_id, |s| {
            (s.status, s.count) = (m.state.status, m.state.count);
            (s.required, s.ratio) = (m.state.required_count, m.state.progress_ratio);
            s.stopped_at = (s.busy || s.status >= STATUS_SUCCEEDED).then(|| s.stopped_at.unwrap_or(now));
        });
        if changed {
            self.objective_extra(m.objective_id.into(), &m.state.extra);
            self.fire_objective_update(m.objective_id.into());
        }
    }

    /// 0x0133 (`FUN_1405f37e0`): how urgent it is.
    pub(crate) fn public_event_objective_notification(&self, m: &PublicEventObjectiveSecondaryUpdate) {
        if self.with_event_objective(m.objective_id, |s| s.notification = m.notification_mode) {
            self.fire_objective_update(m.objective_id.into());
        }
    }

    /// 0x06F9 (`FUN_1405f5610`): the objective's start banner, when it has one.
    pub(crate) fn public_event_objective_start(&self, m: &PublicEventObjectiveStartNotify) {
        let id = u32::from(m.objective_id);
        if self.public_event_tables.objective_texts.get(&id).is_some_and(|t| !t.start.is_empty()) {
            self.fire("PublicEventObjectiveStartMessage", vec![EventArg::PublicEventObjective(id)]);
        }
    }

    /// 0x0131 (`FUN_1405f5010`): a location of an event (op 0, 1) or an objective (2, 3) comes or goes.
    pub(crate) fn public_event_location(&self, m: &PublicEventLocationUpdate) {
        let (id, location, added) = (m.target_id, m.world_location_id, m.op.is_multiple_of(2));
        let event = match m.op {
            0 | 1 => id,
            2 | 3 => self.public_event_tables.objectives.get(&id).map_or(0, |r| r.event),
            _ => return,
        };
        let changed = {
            let mut events = self.public_events.borrow_mut();
            let Some(e) = events.get_mut(&event).filter(|e| e.result.is_none()) else { return };
            let set = if m.op < 2 { &mut e.locations } else { e.objective_locations.entry(id).or_default() };
            if added { set.insert(location) } else { set.remove(&location) }
        };
        if changed {
            let (name, arg) = match m.op {
                0 => ("PublicEventLocationAdded", EventArg::PublicEvent(id)),
                1 => ("PublicEventLocationRemoved", EventArg::PublicEvent(id)),
                2 => ("PublicEventObjectiveLocationAdded", EventArg::PublicEventObjective(id)),
                _ => ("PublicEventObjectiveLocationRemoved", EventArg::PublicEventObjective(id)),
            };
            self.fire(name, vec![arg]);
        }
    }

    /// 0x0138 (`FUN_1405f50f0`): a region of an objective comes (op 2) or goes (3).
    pub(crate) fn public_event_region(&self, m: &PublicEventObjectiveRegionUpdate) {
        let (id, region) = (m.objective_id, region(&m.region));
        let Some(event) = self.public_event_tables.objectives.get(&id).map(|r| r.event) else { return };
        let changed = {
            let mut events = self.public_events.borrow_mut();
            let Some(e) = events.get_mut(&event).filter(|e| e.result.is_none()) else { return };
            let list = e.objective_regions.entry(id).or_default();
            let at = list.iter().position(|&r| r == region);
            match (m.op, at) {
                (2, None) => list.push(region),
                (3, Some(at)) => drop(list.remove(at)),
                _ => return,
            }
            m.op == 2
        };
        let name = if changed { "PublicEventObjectiveLocationAdded" } else { "PublicEventObjectiveLocationRemoved" };
        self.fire(name, vec![EventArg::PublicEventObjective(id)]);
    }

    /// Changes the player's stats in an event he is in and fires `PublicEventStatsUpdate`.
    fn with_event_stats(&self, id: u16, change: impl FnOnce(&mut BTreeMap<u32, u32>)) {
        let id = u32::from(id);
        match self.public_events.borrow_mut().get_mut(&id).filter(|e| e.result.is_none()) {
            Some(e) => change(&mut e.stats),
            None => return,
        }
        self.fire("PublicEventStatsUpdate", vec![EventArg::PublicEvent(id)]);
    }

    /// 0x0137 (`FUN_1405f3b60`): the player's stats.
    pub(crate) fn public_event_stats(&self, m: &PublicEventSelfStatsUpdate) {
        self.with_event_stats(m.public_event_id, |stats| *stats = stat_values(&m.stats));
    }

    /// 0x013B (`FUN_1405f3bd0`): one of them.
    pub(crate) fn public_event_stat(&self, m: &PublicEventSingleStatUpdate) {
        self.with_event_stats(m.public_event_id, |stats| _ = stats.insert(m.stat_enum, m.value));
    }

    /// The public event objective `id` as the server told it, all zeros in an event the player never joined.
    pub(crate) fn event_objective(&self, id: u32) -> PublicEventObjective {
        let Some(row) = self.public_event_tables.objectives.get(&id) else { return Default::default() };
        let events = self.public_events();
        events.get(&row.event).and_then(|e| e.objectives.get(&id)).copied().unwrap_or_default()
    }

    /// `PublicEvent:GetElapsedTime` (`FUN_140689da0`) in milliseconds, 0 for an event never joined.
    pub(crate) fn event_elapsed(&self, id: u32) -> u32 {
        let now = self.clock();
        self.public_events().get(&id).map_or(0, |e| if e.paused { e.paused_at } else { now }.wrapping_sub(e.started))
    }

    /// Whether the objective is busy (`FUN_1405f7760`): flagged so, or its event's clock is stopped.
    pub(crate) fn event_objective_busy(&self, id: u32) -> bool {
        let row = self.public_event_tables.objectives.get(&id);
        let events = self.public_events();
        let paused = row.and_then(|r| events.get(&r.event)).is_some_and(|e| e.paused);
        paused || self.event_objective(id).busy
    }

    /// `PublicEventObjective:IsHidden` (`FUN_1405f1af0`).
    pub(crate) fn event_objective_hidden(&self, id: u32) -> bool {
        let flags = self.public_event_tables.objectives.get(&id).map_or(0, |r| r.flags);
        flags & OBJECTIVE_HIDDEN != 0 || flags & OBJECTIVE_HIDDEN_BUSY != 0 && self.event_objective_busy(id)
    }

    /// `PublicEventObjective:GetElapsedTime` (`FUN_14068df30`) in milliseconds: it stands while the objective is busy
    /// and once it is over.
    pub(crate) fn event_objective_elapsed(&self, id: u32) -> u32 {
        let Some(row) = self.public_event_tables.objectives.get(&id) else { return 0 };
        let events = self.public_events();
        let Some(event) = events.get(&row.event) else { return 0 };
        let Some(state) = event.objectives.get(&id) else { return 0 };
        let now = if event.paused { event.paused_at } else { self.clock() };
        state.stopped_at.unwrap_or(now).wrapping_sub(state.started)
    }

    /// 0x0135 (`FUN_1405f3740`): how many are in the player's team.
    pub(crate) fn public_event_team_size(&self, m: &PublicEventAuxValueUpdate) {
        if let Some(e) = self.public_events.borrow_mut().get_mut(&u32::from(m.public_event_id)) {
            e.team_size = m.joined_team_participant_count;
        }
    }

    /// `PublicEventObjective:GetCount` and `GetRequiredCount` (`FUN_14068e110`, `FUN_14068ef30`, `public-events.md` §4.3),
    /// `None` without a row.
    pub fn event_objective_counts(&self, id: u32) -> Option<(u32, u32)> {
        let row = self.public_event_tables.objectives.get(&id)?;
        let state = self.event_objective(id);
        // FUN_1405f76f0: a checklist's count is a mask.
        let checklist = matches!(row.kind, 4 | 18);
        let raw = if checklist { state.count.count_ones() } else { state.count };
        // FUN_1405f7a10, and FUN_1405f7b10 for whether the server's number goes before the row's.
        let needed = if row.live_event != 0 {
            self.live_event_tables.rows.get(&row.live_event).map_or(0, |l| l.max_value)
        } else if state.required != 0 && (!checklist || state.count != 0) {
            state.required
        } else {
            let events = self.public_events();
            let event = events.get(&row.event).filter(|e| row.kind == 19 && e.team == row.team && e.team_size > 0);
            row.count.saturating_mul(event.map_or(1, |e| e.team_size))
        };
        let of_ratio = || (state.ratio * 100.0).floor() as u32;
        let seconds = |ms: u32| (ms as f32 * 0.001).floor() as u32;
        // No row has flag 0x4000 or a health bar and one of the types after these.
        if row.shows_percent() || row.shows_health_bar() || row.kind == 23 {
            let count = if needed == 0 { of_ratio() } else { (raw as f32 * 100.0 / needed as f32).floor() as u32 };
            return Some((count, 100));
        }
        Some(match row.kind {
            13 => (self.clock().wrapping_sub(state.started) / 1000, needed / 1000),
            27 | 32 => (seconds(raw), seconds(needed)),
            30 => (of_ratio(), 0),
            24 | 25 => (raw, 0),
            _ => (raw, needed),
        })
    }

    /// 0x0136 (`FUN_1405f3750`): the event's clock stops or goes on; `PublicEventUpdate`.
    pub(crate) fn public_event_timer(&self, m: &PublicEventTimerUpdate) {
        let (id, now) = (u32::from(m.public_event_id), self.clock());
        match self.public_events.borrow_mut().get_mut(&id).filter(|e| e.result.is_none()) {
            Some(e) => {
                e.paused = m.timer_paused;
                e.started = now.wrapping_sub(m.elapsed_time_ms);
                e.paused_at = now;
            }
            None => return,
        }
        self.fire("PublicEventUpdate", vec![EventArg::PublicEvent(id)]);
    }

    /// 0x013A: the player's team in the event. **PROVISIONAL**: the client also resets the team's own objectives.
    pub(crate) fn public_event_team(&self, m: &PublicEventTeamChange) {
        if let Some(e) = self.public_events.borrow_mut().get_mut(&u32::from(m.public_event_id)) {
            e.team = m.team_id.into();
        }
    }

    /// 0x08BB (`FUN_14047e7e0`, `FUN_14047e920`): the events (0) and objectives (2) the unit is one of.
    pub(crate) fn public_event_unit(&self, m: &PublicEventUnitSnapshot) {
        self.update(m.unit_id, |u| {
            for r in &m.refs {
                match r.ref_type {
                    0 => _ = u.events.insert(r.target_id),
                    2 => _ = u.event_objectives.insert(r.target_id),
                    _ => {}
                }
            }
        });
    }

    /// 0x08BC: one of those comes (0, 2) or goes (1, 3).
    pub(crate) fn public_event_unit_delta(&self, m: &PublicEventUnitDelta) {
        self.update(m.unit_id, |u| {
            _ = match m.op {
                0 => u.events.insert(m.target_id),
                1 => u.events.remove(&m.target_id),
                2 => u.event_objectives.insert(m.target_id),
                3 => u.event_objectives.remove(&m.target_id),
                _ => false,
            };
        });
    }

    /// 0x0113 (`vtable + 0xe0`, `FUN_1405f2e90`): leaves the event; `PublicEventLeave(event, eReason)`. It can come
    /// after the 0x00AD that takes the player out, which has cleared what was joined, so it fires for any event with a
    /// row: the client holds one object per row (`FUN_140498a40`). **PROVISIONAL**: that `FUN_1405f2e90`
    /// fires for an event no longer active is not traced.
    pub(crate) fn public_event_leave(&self, m: &PublicEventLeave) {
        let id = u32::from(m.public_event_id);
        match self.public_events.borrow_mut().get_mut(&id) {
            Some(e) if e.result.is_some() => return,
            Some(e) => e.result = Some(m.reason),
            None if !self.public_event_tables.events.contains_key(&id) => return,
            None => {}
        }
        self.fire("PublicEventLeave", vec![EventArg::PublicEvent(id), EventArg::Int(m.reason.into())]);
    }

    /// The votes, the active one first (`DAT_140c65980 + 0x30`).
    pub fn public_event_votes(&self) -> std::cell::Ref<'_, Vec<PublicEventVote>> {
        self.public_event_votes.borrow()
    }

    /// Appends a vote for 0x06F1 / 0x06FE unless it is listed, for a `PublicEventVote.tbl` row; fires
    /// `PublicEventInitiateVote` when the list was empty.
    fn add_public_event_vote(&self, vote: PublicEventVote) {
        let mut votes = self.public_event_votes.borrow_mut();
        let listed = |v: &PublicEventVote| v.vote == vote.vote && v.context == vote.context && v.event == vote.event;
        if votes.iter().any(listed) || !self.public_event_tables.votes.contains_key(&vote.vote) {
            return;
        }
        let first = votes.is_empty();
        votes.push(vote);
        drop(votes);
        if first {
            self.fire("PublicEventInitiateVote", Vec::new());
        }
    }

    /// 0x06F1 (`FUN_1405f5170`): a new vote, votable, started now.
    pub(crate) fn public_event_vote_start(&self, m: &PublicEventVoteStart) {
        self.add_public_event_vote(PublicEventVote {
            vote: m.vote_id.into(),
            event: m.public_event_id.into(),
            context: m.vote_context_id.into(),
            can_vote: true,
            start: self.clock(),
            tallies: BTreeMap::new(),
        });
    }

    /// 0x06FE (`FUN_1405f54c0`, `FUN_1405f4b60`): a vote under way, with its tallies (the first per choice).
    pub(crate) fn public_event_vote_sync(&self, m: &PublicEventVoteSync) {
        let mut tallies = BTreeMap::new();
        for t in &m.tallies {
            tallies.entry(t.choice_index).or_insert(t.vote_count);
        }
        self.add_public_event_vote(PublicEventVote {
            vote: m.vote_id.into(),
            event: m.public_event_id.into(),
            context: m.vote_context_id.into(),
            can_vote: m.can_vote,
            start: self.clock().wrapping_sub(m.elapsed_time_ms),
            tallies,
        });
    }

    /// The index of the vote with this event and row (0x06FF and 0x06FD match on those two only).
    fn public_event_vote_index(&self, event: u16, vote: u16) -> Option<usize> {
        let votes = self.public_event_votes.borrow();
        votes.iter().position(|v| v.event == u32::from(event) && v.vote == u32::from(vote))
    }

    /// 0x06FF (`FUN_1405f5300`): one more vote for a choice; the event fires for the front vote or an empty list.
    pub(crate) fn public_event_vote_tallied(&self, m: &PublicEventVoteTallied) {
        let index = self.public_event_vote_index(m.public_event_id, m.vote_id);
        if let Some(i) = index {
            let mut votes = self.public_event_votes.borrow_mut();
            *votes[i].tallies.entry(m.choice_index).or_insert(0) += 1;
        }
        if index == Some(0) || self.public_event_votes.borrow().is_empty() {
            self.fire("PublicEventVoteTallied", vec![EventArg::Int(m.choice_index.into())]);
        }
    }

    /// 0x06FD (`FUN_1405f53f0`): the vote ends; the event fires for the front vote or an empty list.
    pub(crate) fn public_event_vote_end(&self, m: &PublicEventVoteEnd) {
        let index = self.public_event_vote_index(m.public_event_id, m.vote_id);
        let was_empty = self.public_event_votes.borrow().is_empty();
        if let Some(i) = index {
            self.public_event_votes.borrow_mut().remove(i);
        }
        if index == Some(0) || was_empty {
            self.fire("PublicEventVoteEnded", vec![EventArg::Int(m.winning_choice.into())]);
        }
    }

    /// `FUN_1405f4d60`: votes for a choice of the front vote, when the choice has a description; the vote is no
    /// longer votable (`+0x10`) and 0x06EE goes out. **PROVISIONAL**: a choice past the fifth reads past the row
    /// in the client; here it has no description, so nothing is sent.
    pub fn cast_public_event_vote(&self, choice: u32) {
        let mut votes = self.public_event_votes.borrow_mut();
        let Some(v) = votes.first_mut() else { return };
        let Some(row) = self.public_event_tables.votes.get(&v.vote) else { return };
        if row.options.get(choice as usize).is_none_or(|t| t.is_empty()) {
            return;
        }
        v.can_vote = false;
        let request = PublicEventCastVote {
            public_event_id: v.event as u16,
            vote_id: v.vote as u16,
            vote_context_id: v.context as u16,
            choice_index: choice,
        };
        drop(votes);
        self.push_request(ClientRequest::PublicEventCastVote(request));
    }

    /// 0x00D6 (`FUN_1405f3b60`, `FUN_1405f30a0`, `FUN_14042d230`): the event is over, with the player's final stats;
    /// `PublicEventEnd(event, eReason, tStats)`, which needs the player's team (`PublicEventTeam.tbl` has no row 0).
    pub(crate) fn public_event_end(&self, m: &PublicEventEnd) {
        let (id, now) = (u32::from(m.public_event_id), self.clock());
        let stats = stat_values(&m.self_stats);
        let team = {
            let mut events = self.public_events.borrow_mut();
            let Some(e) = events.get_mut(&id).filter(|e| e.result.is_none()) else { return };
            e.result = Some(m.result);
            (e.paused, e.paused_at, e.started) = (true, now, now.wrapping_sub(m.elapsed_time_ms));
            e.stats = stats.clone();
            e.team
        };
        // `FUN_1405f3b60`, as for 0x0137.
        self.fire("PublicEventStatsUpdate", vec![EventArg::PublicEvent(id)]);
        if team == 0 {
            return;
        }
        let mut board = Scoreboard::default();
        self.update_scoreboard(&mut board, &m.teams, &m.participants);
        let [teams, participants] = self.scoreboard_fields(id, &board, team, true);
        let objectives = m.objectives.iter().map(|o| {
            let objective = EventArg::PublicEventObjective(o.objective_id.into());
            EventArg::Table(vec![("peoObjective", objective), ("eStatus", EventArg::Int(o.status.into()))])
        });
        let thresholds = m.reward_thresholds.iter().map(|&t| EventArg::Int(t.into()));
        let t = EventArg::Table(vec![
            ("arPersonalStats", self.my_stats_table(id, &stats, "strName")),
            teams,
            participants,
            ("arObjectives", EventArg::List(objectives.collect())),
            ("nElapsedTime", EventArg::Int(m.elapsed_time_ms.into())),
            ("eRewardTier", EventArg::Int(m.reward_tier.into())),
            ("eRewardType", EventArg::Int(m.reward_type.into())),
            ("arRewardThresholds", EventArg::List(thresholds.collect())),
        ]);
        self.fire("PublicEventEnd", vec![EventArg::PublicEvent(id), EventArg::Int(m.result.into()), t]);
    }
}

/// `PublicEventsLib` (`0x140b76100`): `GetActivePublicEventList`.
#[derive(Default)]
pub struct PublicEventsLib;

impl ApiModule for PublicEventsLib {
    fn name(&self) -> &'static str {
        "PublicEventsLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        crate::catalog::set_library_constants(lua, &t, "PublicEventsLib")?;
        t.set(
            "GetActivePublicEventList",
            lua.create_function(|lua, ()| {
                let list = lua.create_table()?;
                let Some(u) = units(lua) else { return Ok(list) };
                for &id in u.active_public_events().iter() {
                    if u.public_event_tables.events.get(&id) == Some(&false) {
                        list.raw_set(id, LuaPublicEvent(id))?;
                    }
                }
                Ok(list)
            })?,
        )?;
        Ok(t)
    }
}

/// `PublicEvent` (preloaded, `FUN_140687d40`). Natives not built here raise the catalogue's errors.
#[derive(Default)]
pub struct PublicEventLib;

impl ApiModule for PublicEventLib {
    fn name(&self) -> &'static str {
        "PublicEvent"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        // `FUN_140688c50`: a list of the manager's active events as `PublicEvent` objects, skipping `LiveEvent` rows
        // flagged 0x8. **PROVISIONAL**: in id order.
        t.set(
            "GetActiveEvents",
            lua.create_function(|lua, ()| {
                let list = lua.create_table()?;
                let Some(u) = units(lua) else { return Ok(list) };
                for (&id, event) in u.public_events().iter() {
                    if event.result.is_none() && u.public_event_tables.events.get(&id) != Some(&true) {
                        list.raw_push(LuaPublicEvent(id))?;
                    }
                }
                Ok(list)
            })?,
        )?;
        // FUN_140688eb0: the front vote as `{ strSprite, fTimeRemaining, strTitle, strDescription, arOptions }`, or
        // nil without one. `fTimeRemaining` is the row's duration less the time since the vote started, an unsigned
        // millisecond count (so past the end it wraps to a large value), in seconds. `arOptions` lists the choices
        // whose description (`Option0n`) has text, each `{ nChoice, strChoiceDescription, strLabel, nTally }`, with
        // the 0-based choice, its label (nil without one) and its tally (0 when none came).
        t.set(
            "GetActiveVote",
            lua.create_function(|lua, ()| {
                let Some(u) = units(lua) else { return Ok(Value::Nil) };
                let votes = u.public_event_votes();
                let Some(v) = votes.first() else { return Ok(Value::Nil) };
                let Some(row) = u.public_event_tables.votes.get(&v.vote) else { return Ok(Value::Nil) };
                let t = lua.create_table()?;
                t.set("strSprite", row.sprite.as_str())?;
                let remaining = row.duration_ms.wrapping_add(v.start).wrapping_sub(u.clock());
                t.set("fTimeRemaining", f64::from(remaining as f32 * 0.001f32))?;
                t.set("strTitle", row.title.as_str())?;
                t.set("strDescription", row.description.as_str())?;
                let options = lua.create_table()?;
                for (i, (description, label)) in row.options.iter().zip(&row.labels).enumerate() {
                    if description.is_empty() {
                        continue;
                    }
                    let choice = i as u32;
                    let o = lua.create_table()?;
                    o.set("nChoice", choice)?;
                    o.set("strChoiceDescription", description.as_str())?;
                    o.set("strLabel", label.as_deref())?;
                    o.set("nTally", v.tallies.get(&choice).copied().unwrap_or(0))?;
                    options.raw_set(options.raw_len() + 1, o)?;
                }
                t.set("arOptions", options)?;
                Ok(Value::Table(t))
            })?,
        )?;
        // 0x140689520: whether the front vote is still votable; false without one.
        t.set(
            "CanVote",
            lua.create_function(|lua, ()| {
                Ok(units(lua).is_some_and(|u| u.public_event_votes().first().is_some_and(|v| v.can_vote)))
            })?,
        )?;
        // FUN_140689480: votes the 0-based choice (a non-number is 0) of the front vote (`FUN_1405f4d60`).
        t.set(
            "CastVote",
            lua.create_function(|lua, choice: Value| {
                let Some(u) = units(lua) else { return Ok(()) };
                let choice = match choice {
                    Value::Integer(i) => i as u32,
                    Value::Number(n) => n as i32 as u32,
                    Value::String(ref s) => {
                        let n = s.to_str().ok().and_then(|s| s.trim().parse::<f64>().ok());
                        n.map_or(0, |n| n as i32 as u32)
                    }
                    _ => 0,
                };
                u.cast_public_event_vote(choice);
                Ok(())
            })?,
        )?;
        // FUN_140687900: whether the value's metatable is `Game.PublicEvent`'s.
        t.set("is", lua.create_function(|_, v: Value| Ok(event_of(&v).is_some()))?)?;
        crate::catalog::set_library_constants(lua, &t, "PublicEvent")?;
        Ok(t)
    }
}
