//! What a group's members tell of themselves ([`crate::group`] keeps the groups): their flags, places in the raid frames,
//! positions and mentoring, the group's list of marks, and the raid lockouts.
//!
//! - 0x0437 GroupMemberFlagsChanged (`FUN_140602d20`): `Group_MemberFlagsChanged(nMemberIdx, bIsFromPromotion,
//!   tChangedFlags)` for the primary group when a flag changed.
//! - 0x0469 GroupMemberPositions (`FUN_140426bc0`): `Group_UpdatePosition(arMembers)`.
//! - 0x0441 GroupMentorChanged (`FUN_140603a60`) and 0x0427's pairs, through `FUN_140604c70`:
//!   `Group_MentorRelationship(unitMentor, unitMentee)` and `Group_Mentor(tMemberList, bCurrentlyMentoring,
//!   bUpdateOnly)`; 0x043A GroupMentorLeftArea (`FUN_1403cc420`): `Group_MentorLeftAOI(nSeconds, bClearUI)`.
//! - 0x0431 GroupTargetMarkerList, and 0x0438 GroupMemberOrder (`FUN_140602ed0`): `Group_MemberOrderChanged(tMembers)`.
//! - 0x071A RaidInfoResponse (`FUN_1406042b0`), the answer to `/raidinfo`: `RaidInfoResponse(arRaidInfo)`.

use mlua::{Lua, Value};
use openstar_wire::{
    GroupMemberFlagsChanged, GroupMemberOrder, GroupMemberPositions, GroupMentorChanged, GroupMentorLeftArea,
    GroupTargetMarkerList, RaidInfoResponse,
};

use crate::group::{identity, Identity, MEMBER_FLAG_NAMES};
use crate::ui_event::EventArg;
use crate::unit::{units, Units};
use crate::weasel::Arg;

/// `GroupLib.ActionResult`s `FUN_140604f10` refuses the mentoring window with.
const ACTION_NOT_IN_GROUP: u32 = 13;
const ACTION_MENTORING_INVALID_MENTOR: u32 = 16;
const ACTION_MENTORING_IN_COMBAT: u32 = 25;
const ACTION_MENTORING_LOWEST_LEVEL: u32 = 26;

/// `ChatSystemLib.ChatChannel_Party`.
const PARTY_CHANNEL: u32 = 7;
/// 0x0441's lines: "$1n stopped mentoring $2n.", "$1n is now mentoring $2n." and "$n is no longer mentoring any group
/// members."
const MENTORING_LEFT_TEXT: u32 = 0x8ed1c;
const MENTORING_BEGINS_TEXT: u32 = 0x5be12;
const MENTORING_ENDS_TEXT: u32 = 0x5be10;

/// One member of 0x0469, ready for its row of `Group_UpdatePosition`.
#[derive(Debug, Clone, PartialEq)]
pub struct MemberPosition {
    /// `nIndex`: the member's place as `GroupLib.GetGroupMember` counts them.
    pub index: i64,
    /// `idWorld`.
    pub world: u32,
    /// The `WorldZone.tbl` id the map is looked up by.
    pub zone: u32,
    /// `tWorldLoc`.
    pub position: [f32; 3],
    /// Bit 0 `bInCombatPvp`, bit 1 `bInCombatPve`.
    pub combat: u32,
}

impl Units {
    /// 0x0437 (`FUN_140602d20`): the member's whole flag word (`member + 0x08`); for the primary group, when it changed,
    /// `Group_MemberFlagsChanged` with a truth value per flag, whether it flipped (`FUN_1400fafe0`).
    pub(crate) fn group_member_flags_changed(&self, m: &GroupMemberFlagsChanged) {
        let who = identity(&m.member);
        let changed = {
            let mut groups = self.groups.borrow_mut();
            let Some((g, primary)) = groups.by_id(m.group_id) else { return };
            let Ok(i) = g.find(who) else { return };
            let changed = std::mem::replace(&mut g.members[i].flags, m.flags) ^ m.flags;
            if primary { changed } else { 0 }
        };
        if changed == 0 {
            return;
        }
        let flipped = MEMBER_FLAG_NAMES.iter().enumerate();
        let flipped = flipped.map(|(bit, name)| (*name, EventArg::Bool(changed >> bit & 1 != 0))).collect();
        let index = self.groups().primary_index(who).map_or(0, |n| n + 1);
        self.fire(
            "Group_MemberFlagsChanged",
            vec![EventArg::Int(index), EventArg::Bool(m.from_promotion), EventArg::Table(flipped)],
        );
    }

    /// 0x0469 (`FUN_140426bc0`), for the primary group alone: a row per member the group has. A member the map cannot
    /// show is left out when the event fires ([`positions_table`]).
    ///
    /// So is one whose zone does not go with the player's ([`zones_go_together`](Self::zones_go_together)).
    ///
    /// **PROVISIONAL**: the client takes a member's zone from its unit (`unit + 0x17e8`) when it knows it, here always
    /// the message's.
    pub(crate) fn group_member_positions(&self, m: &GroupMemberPositions) {
        let rows = {
            let groups = self.groups();
            if groups.primary.as_ref().is_none_or(|g| g.id != m.group_id) {
                return;
            }
            let current = self.zone_state().current;
            let entries = m.members.iter().zip(&m.positions).zip(m.zone_ids.iter().zip(&m.combat_flags));
            let row = |((who, at), (&zone, &combat)): ((_, &openstar_wire::GroupWorldPosition), _)| {
                self.zones_go_together(current, zone).then_some(())?;
                Some(MemberPosition {
                    index: groups.primary_index(identity(who))? + 1,
                    world: m.world_id.into(),
                    zone,
                    position: [at.x, at.y, at.z],
                    combat,
                })
            };
            entries.filter_map(row).collect()
        };
        self.fire("Group_UpdatePosition", vec![EventArg::GroupPositions(rows)]);
    }

    /// 0x0431 (`FUN_140607310`): each mark as 0x045B sets one.
    pub(crate) fn group_target_marker_list(&self, m: &GroupTargetMarkerList) {
        for mark in &m.marks {
            self.set_group_mark(Some(m.group_id), mark.marker_id, mark.unit_id);
        }
    }

    /// `FUN_14043edc0`: whether two `WorldZone.tbl` zones are the same or lie in one stretch of the zone tree whose rows
    /// all have, or all lack, `flags` 0x8: the topmost zone reached from either by parents of the same kind is the same.
    fn zones_go_together(&self, a: u32, b: u32) -> bool {
        a == b || self.zone_stretch(a).is_some_and(|top| self.zone_stretch(b) == Some(top))
    }

    /// The top of the stretch `zone` lies in, none for an unknown zone.
    fn zone_stretch(&self, zone: u32) -> Option<u32> {
        let mut top = (zone, self.world_zones.get(&zone)?);
        // No chain is that long; a loop in the table would be.
        for _ in 0..32 {
            let parent = top.1.parent;
            match self.world_zones.get(&parent) {
                Some(row) if (row.flags ^ top.1.flags) & 0x8 == 0 => top = (parent, row),
                _ => break,
            }
        }
        Some(top.0)
    }

    /// 0x0438 (`FUN_140602ed0`): the members' places (`member + 0x0c`); for the primary group `Group_MemberOrderChanged`
    /// with the members' indices as `GetGroupMember` counts them, in the message's order (0 for one not in the group).
    pub(crate) fn group_member_order(&self, m: &GroupMemberOrder) {
        let who = |i: &openstar_wire::ItemCharacterIdentity| (i.realm_id, i.character_id);
        let primary = {
            let mut groups = self.groups.borrow_mut();
            let Some((g, primary)) = groups.by_id(m.group_id) else { return };
            for (member, &order) in m.members.iter().zip(&m.orders) {
                if let Ok(i) = g.find(who(member)) {
                    g.members[i].order = order;
                }
            }
            primary
        };
        if primary {
            let index = |i| EventArg::Int(self.groups().primary_index(who(i)).map_or(0, |n| n + 1));
            self.fire("Group_MemberOrderChanged", vec![EventArg::List(m.members.iter().map(index).collect())]);
        }
    }

    /// 0x0441 (`FUN_140603a60`), for the primary group. A new pair is linked ([`link_mentor`](Self::link_mentor)) and told
    /// on the party channel, after the line of leaving the last mentee if there was one; the pair there is already changes
    /// nothing. With `stop` the mentor lets its mentee go, with a line and no event. Then the open mentoring window is
    /// brought up to date.
    ///
    /// **PROVISIONAL**: the last step is `FUN_140605020(mgr, 1)`, not read; it is taken to be `Group_Mentor` for a window
    /// that is open (`bUpdateOnly`), without telling why there is nothing to show.
    pub(crate) fn group_mentor_changed(&self, m: &GroupMentorChanged) {
        let mentor = (m.member.realm_id, m.member.character_id);
        let mentee = (m.mentee.realm_id, m.mentee.character_id);
        let (old, mentor_name, mentee_name) = {
            let groups = self.groups();
            let Some(g) = groups.primary.as_ref().filter(|g| g.id == m.group_id) else { return };
            // The client takes the mentor to be there.
            let Some(member) = g.member(mentor) else { return };
            (member.mentee, member.name.clone(), g.member(mentee).map(|x| x.name.clone()))
        };
        if m.stop {
            {
                let mut groups = self.groups.borrow_mut();
                let Some(g) = groups.primary.as_mut() else { return };
                if let Some(i) = old.and_then(|old| g.find(old).ok()) {
                    g.members[i].mentors.retain(|w| *w != mentor);
                }
                if let Ok(i) = g.find(mentor) {
                    g.members[i].mentee = None;
                }
            }
            self.party_text(MENTORING_ENDS_TEXT, &[mentor_name]);
        } else if old != Some(mentee) {
            if let Some(old) = old.and_then(|old| self.groups().primary_member_name(old)) {
                self.party_text(MENTORING_LEFT_TEXT, &[mentor_name.clone(), old]);
            }
            self.link_mentor(mentor, mentee);
            if let Some(name) = mentee_name {
                self.party_text(MENTORING_BEGINS_TEXT, &[mentor_name, name]);
            }
        }
        if self.mentoring_refused().is_none() {
            self.group_mentor(true, false);
        }
    }

    /// A line on the party channel with these names in it.
    fn party_text(&self, id: u32, names: &[String]) {
        let args: Vec<Arg> = names.iter().map(|n| Arg { literal: true, ..Arg::text(n.as_str()) }).collect();
        let text = crate::weasel::format(&self.chat_text(id), &args, None);
        self.system_line(PARTY_CHANNEL, 0, text.encode_utf16().collect(), String::new());
    }

    /// Why the player may not mentor now (`FUN_140604f10`), a `GroupLib.ActionResult`.
    fn mentoring_refused(&self) -> Option<u32> {
        let groups = self.groups();
        let Some(g) = groups.primary.as_ref() else { return Some(ACTION_NOT_IN_GROUP) };
        let instanced = self.map_zones().world_type(self.current_world()).is_some_and(|t| t != 0);
        if instanced || g.flags & crate::group::FLAG_OPEN_WORLD == 0 {
            return Some(crate::group::ACTION_MENTORING_NOT_ALLOWED);
        }
        let Some((in_combat, level)) = self.player().and_then(|p| self.get(p).map(|u| (u.in_combat, u.level))) else {
            return Some(ACTION_MENTORING_INVALID_MENTOR);
        };
        if in_combat {
            return Some(ACTION_MENTORING_IN_COMBAT);
        }
        // `group + 0x38`: the lowest level in the group.
        let lowest = g.members.iter().map(|m| m.level).min() == Some(level);
        lowest.then_some(ACTION_MENTORING_LOWEST_LEVEL)
    }

    /// `FUN_140604f10(mgr, bUpdateOnly, force)`: `Group_Mentor`, or `Group_Operation_Result` with why not.
    pub(crate) fn offer_mentoring(&self, update_only: bool, force: bool) {
        match (self.mentoring_refused(), self.groups().me) {
            (None, _) => self.group_mentor(update_only, force),
            (Some(result), Some(me)) => self.group_operation_result(me, result),
            (Some(_), None) => {}
        }
    }

    /// `FUN_140604c70`: `mentor` mentors `mentee`, both of the primary group. Not for a mentee of a higher level, nor for
    /// one that mentors someone itself. The mentor leaves whom it mentored before; one that is mentored itself is let go
    /// by its own mentors, and the player, when one of these, is offered another mentee ([`offer_mentoring`]). Then
    /// `Group_MentorRelationship` with both units.
    ///
    /// [`offer_mentoring`]: Self::offer_mentoring
    pub(crate) fn link_mentor(&self, mentor: Identity, mentee: Identity) {
        let mut let_go = Vec::new();
        {
            let mut groups = self.groups.borrow_mut();
            let Some(g) = groups.primary.as_mut() else { return };
            let (Ok(a), Ok(b)) = (g.find(mentor), g.find(mentee)) else { return };
            if g.members[b].level > g.members[a].level || g.members[b].mentee.is_some() {
                return;
            }
            match g.members[a].mentee {
                None => {
                    let_go = std::mem::take(&mut g.members[a].mentors);
                    for &w in &let_go {
                        if let Ok(i) = g.find(w) {
                            g.members[i].mentee = None;
                        }
                    }
                }
                Some(old) => {
                    if let Ok(i) = g.find(old) {
                        g.members[i].mentors.retain(|w| *w != mentor);
                    }
                }
            }
            g.members[a].mentee = Some(mentee);
            g.members[b].mentors.push(mentor);
        }
        let me = self.groups().me;
        if let_go.iter().any(|w| Some(*w) == me) {
            self.offer_mentoring(false, false);
        }
        self.mentor_relationship(mentor, mentee);
    }

    fn mentor_relationship(&self, mentor: Identity, mentee: Identity) {
        let unit = |who| self.unit_of_character(who).map_or(EventArg::Nil, EventArg::Unit);
        self.fire("Group_MentorRelationship", vec![unit(mentor), unit(mentee)]);
    }

    /// `FUN_1404274c0`: `Group_Mentor` with the list `GroupLib.GetMentoringList` gives; with no one to mentor only if
    /// `force`.
    fn group_mentor(&self, update_only: bool, force: bool) {
        if self.mentoring_candidates().is_empty() && !force {
            return;
        }
        let mentoring = {
            let groups = self.groups();
            let own = groups.me.and_then(|me| groups.primary.as_ref()?.member(me));
            own.is_some_and(|m| m.mentee.is_some())
        };
        let args = vec![EventArg::MentoringList, EventArg::Bool(mentoring), EventArg::Bool(update_only)];
        self.fire("Group_Mentor", args);
    }

    /// 0x043A (`FUN_1403cc420`): with the player's unit in a group (`unit + 0x18a0`), `Group_MentorLeftAOI` with the whole
    /// seconds left and whether the dialog closes.
    pub(crate) fn group_mentor_left_area(&self, m: &GroupMentorLeftArea) {
        let grouped = self.player().and_then(|p| self.get(p).map(|u| u.group_id != 0));
        if grouped == Some(true) {
            let seconds = EventArg::Int((m.time_ms / 1000).into());
            self.fire("Group_MentorLeftAOI", vec![seconds, EventArg::Bool(m.clear)]);
        }
    }

    /// 0x071A (`FUN_1406042b0`): `RaidInfoResponse` with a row per lockout, `{strSavedInstanceId, nWorldId, nPrimeLevel,
    /// strWorldName, strDateExpireUTC, fDaysFromNow}`; no `strWorldName` for a world without a name. The date is in local
    /// time, whatever its key says (`FileTimeToLocalFileTime`), as a `Time` value prints it ([`crate::wall_clock::LuaTime`]).
    pub(crate) fn raid_info(&self, m: &RaidInfoResponse) {
        let row = |l: &openstar_wire::RaidLockoutEntry| {
            let world = u32::from(l.world_id);
            let name = self.content_finder.worlds.get(&world).map(|w| self.chat_text(w.name_text));
            let mut row = vec![
                ("strSavedInstanceId", EventArg::Str(l.saved_instance_id.to_string())),
                ("nWorldId", EventArg::Int(world.into())),
                ("nPrimeLevel", EventArg::Int((l.prime_level as i32).into())),
                ("fDaysFromNow", EventArg::Float(l.days_from_now.into())),
            ];
            row.extend(name.filter(|n| !n.is_empty()).map(|n| ("strWorldName", EventArg::Str(n))));
            row.extend(self.date_time_text(l.expire_filetime).map(|d| ("strDateExpireUTC", EventArg::Str(d))));
            EventArg::Table(row)
        };
        self.fire("RaidInfoResponse", vec![EventArg::List(m.lockouts.iter().map(row).collect())]);
    }
}

/// `Group_UpdatePosition`'s list (`FUN_140426bc0`): `{nIndex, idWorld, bInCombatPvp, bInCombatPve, bInCombat, tZoneMap,
/// tWorldLoc}` per member whose place has a map (`FUN_140448be0`) of a shown continent (`FUN_14052ed60`), as
/// `GameLib.GetZoneMap` finds it.
pub(crate) fn positions_table(lua: &Lua, rows: &[MemberPosition]) -> mlua::Result<Value> {
    let list = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(Value::Table(list)) };
    let vector: mlua::Function = lua.globals().get::<mlua::Table>("Vector3")?.get("New")?;
    for r in rows {
        let Some(map) = crate::map_zone::zone_map_at(lua, &u, r.world, r.zone, r.position)? else { continue };
        let t = lua.create_table()?;
        t.set("nIndex", r.index)?;
        t.set("idWorld", r.world)?;
        t.set("bInCombatPvp", r.combat & 1 != 0)?;
        t.set("bInCombatPve", r.combat & 2 != 0)?;
        t.set("bInCombat", r.combat & 3 != 0)?;
        t.set("tZoneMap", map)?;
        t.set("tWorldLoc", vector.call::<Value>((r.position[0], r.position[1], r.position[2]))?)?;
        list.raw_push(t)?;
    }
    Ok(Value::Table(list))
}
