//! What a group's members tell of themselves ([`crate::group`] keeps the groups): their flags, places in the raid frames,
//! positions and mentoring, the group's list of marks, and the raid lockouts.
//!
//! - 0x0437 GroupMemberFlagsChanged (`FUN_140602d20`): `Group_MemberFlagsChanged(nMemberIdx, bIsFromPromotion,
//!   tChangedFlags)` for the primary group when a flag changed.
//! - 0x0469 GroupMemberPositions (`FUN_140426bc0`): `Group_UpdatePosition(arMembers)`.
//! - 0x0441 GroupMentorChanged (`FUN_140603a60`) and 0x0427's pairs, through `FUN_140604c70`:
//!   `Group_MentorRelationship(unitMentor, unitMentee)` and `Group_Mentor(tMemberList, bCurrentlyMentoring,
//!   bUpdateOnly)`; 0x043A GroupMentorLeftArea (`FUN_1403cc420`): `Group_MentorLeftAOI(nSeconds, bClearUI)`.
//! - 0x0431 GroupTargetMarkerList and 0x0438 GroupMemberOrder.
//! - 0x071A RaidInfoResponse (`FUN_1406042b0`), the answer to `/raidinfo`: `RaidInfoResponse(arRaidInfo)`.

use mlua::{Lua, Value};
use openstar_wire::{
    GroupMemberFlagsChanged, GroupMemberOrder, GroupMemberPositions, GroupMentorChanged, GroupMentorLeftArea,
    GroupTargetMarkerList, RaidInfoResponse,
};

use crate::group::{identity, Identity, MEMBER_FLAG_NAMES};
use crate::ui_event::EventArg;
use crate::unit::{units, Units};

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
    /// **PROVISIONAL**: the client takes a member's zone from its unit (`unit + 0x17e8`) when it knows it, here always
    /// the message's. It also leaves a member out by `FUN_14043edc0(player's zone, member's zone)`, which was not read;
    /// here none is.
    pub(crate) fn group_member_positions(&self, m: &GroupMemberPositions) {
        let rows = {
            let groups = self.groups();
            if groups.primary.as_ref().is_none_or(|g| g.id != m.group_id) {
                return;
            }
            let entries = m.members.iter().zip(&m.positions).zip(m.zone_ids.iter().zip(&m.combat_flags));
            let row = |((who, at), (&zone, &combat)): ((_, &openstar_wire::GroupWorldPosition), _)| {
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

    /// 0x0438 (`FUN_140602ed0`): the members' places (`member + 0x0c`). **PROVISIONAL**: `Group_MemberOrderChanged` is not
    /// fired, as what its table holds is not known; no stock addon handles it.
    pub(crate) fn group_member_order(&self, m: &GroupMemberOrder) {
        let mut groups = self.groups.borrow_mut();
        let Some((g, _)) = groups.by_id(m.group_id) else { return };
        for (who, &order) in m.members.iter().zip(&m.orders) {
            if let Ok(i) = g.find((who.realm_id, who.character_id)) {
                g.members[i].order = order;
            }
        }
    }

    /// 0x0441 (`FUN_140603a60`): the pair is linked ([`link_mentor`](Self::link_mentor)) or, with `stop`, let go; then
    /// `Group_Mentor`, for the mentoring window if it is open.
    ///
    /// **PROVISIONAL**: the handler was not read (`spec/protocol/0x0441`). Letting go is the reverse of the linking and
    /// raises the same event, which the XP bar redraws by; the update of the mentoring window is taken from the event's
    /// third argument in the stock GroupDisplay. The handler's chat line is not posted.
    pub(crate) fn group_mentor_changed(&self, m: &GroupMentorChanged) {
        let mentor = (m.member.realm_id, m.member.character_id);
        let mentee = (m.mentee.realm_id, m.mentee.character_id);
        if self.groups().primary.as_ref().is_none_or(|g| g.id != m.group_id) {
            return;
        }
        if !m.stop {
            self.link_mentor(mentor, mentee);
        } else {
            let old = {
                let mut groups = self.groups.borrow_mut();
                let Some(g) = groups.primary.as_mut() else { return };
                let Ok(i) = g.find(mentor) else { return };
                let Some(old) = g.members[i].mentee.take() else { return };
                if let Ok(j) = g.find(old) {
                    g.members[j].mentors.retain(|w| *w != mentor);
                }
                old
            };
            self.mentor_relationship(mentor, old);
        }
        self.group_mentor(true);
    }

    /// `FUN_140604c70`: `mentor` mentors `mentee`, both of the primary group. Not for a mentee of a higher level, nor for
    /// one that mentors someone itself. The mentor leaves whom it mentored before; one that is mentored itself is let go
    /// by its own mentors. `Group_MentorRelationship` with both units.
    ///
    /// **PROVISIONAL**: what `FUN_140604f10` does when one of the mentors let go is the player is not known.
    pub(crate) fn link_mentor(&self, mentor: Identity, mentee: Identity) {
        {
            let mut groups = self.groups.borrow_mut();
            let Some(g) = groups.primary.as_mut() else { return };
            let (Ok(a), Ok(b)) = (g.find(mentor), g.find(mentee)) else { return };
            if g.members[b].level > g.members[a].level || g.members[b].mentee.is_some() {
                return;
            }
            match g.members[a].mentee {
                None => {
                    for w in std::mem::take(&mut g.members[a].mentors) {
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
        self.mentor_relationship(mentor, mentee);
    }

    fn mentor_relationship(&self, mentor: Identity, mentee: Identity) {
        let unit = |who| self.unit_of_character(who).map_or(EventArg::Nil, EventArg::Unit);
        self.fire("Group_MentorRelationship", vec![unit(mentor), unit(mentee)]);
    }

    /// `FUN_1404274c0` without its last argument: `Group_Mentor` with the list `GroupLib.GetMentoringList` gives, unless
    /// there is no one to mentor.
    fn group_mentor(&self, update_only: bool) {
        if self.mentoring_candidates().is_empty() {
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
    /// strWorldName, strDateExpireUTC, fDaysFromNow}`; no `strWorldName` for a world without a name.
    ///
    /// **PROVISIONAL**: the date is the client's local time in the format of `FUN_14034bfc0`, which was not read; here it
    /// is what a `Time` value prints ([`crate::wall_clock::LuaTime`]).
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
