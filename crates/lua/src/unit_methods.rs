//! The `Unit` methods no other module has. A handle on a unit the client does not know answers as each method says.
//!
//! **PROVISIONAL / not built**, each for a function that was not read:
//! - `IsOccluded` (`FUN_140653660`) asks the unit's model, as the nameplates' windows do ([`crate::world_window`]): no
//!   occlusion is worked out here, so it is always false.
//! - `GetDifficulty` (`FUN_140654f40`) is the unit's cluster's difficulty ([`crate::cluster`], its `+0x08`), 0 without a
//!   cluster; `FUN_140625e00`, which works it out, was not read.

use mlua::{Lua, Table, UserDataMethods, Value};
use openstar_rules::creature::effective_level;
use openstar_rules::unit::prop::RESOURCE_MAX;
use openstar_rules::CombatUnit;
use openstar_wire::{GroupInvite, GroupSetTargetMarker, WString};

use crate::incident_report::{IncidentReport, SOURCE_IN_WORLD};
use crate::item::{data, LuaItem, INVENTORY_LOCATION};
use crate::quest_log::number_arg;
use crate::unit::{units, ClientRequest, LuaUnit, Units, UI_FLAG_HIDE_LEVEL, UI_FLAG_HIDE_VITALS};

const KIND_VEHICLE: u32 = 3;
const KIND_HARVEST: u32 = 5;
const KIND_MOUNT: u32 = 7;
const KIND_INSTANCE_PORTAL: u32 = 14;
const KIND_PLAYER: u32 = 20;
const KIND_GHOST: u32 = 23;

/// Text 0x3f6b, "Level %d", of `GetLevelString`.
pub const LEVEL_TEXT: u32 = 0x3f6b;
/// `Creature2.flags` (`unit + 0x24`) 0x2000: killing it gives no experience.
const FLAG_NO_XP: u32 = 0x2000;
/// `Creature2.uiFlags` bits that, all set, make `GetMouseOverType` "Simple".
const UI_FLAGS_SIMPLE: u32 = 0xf;
/// `UnitProperty2.flags`: shown (0x20), and shown for a player (0x40).
const PROPERTY_SHOWN: u32 = 0x60;
/// `CharacterFriendshipType` 1: ignored.
const FRIENDSHIP_IGNORED: u32 = 1;
/// The class object's answer (vtable `+0x08`) for a unit without one.
const NO_MECHANIC: u32 = 7;
/// `Tradeskill.flags`: made at a circuit board (0x4) or on a grid (0x8), what a station of every tradeskill serves.
const TRADESKILL_AT_STATION: u32 = 0xc;
/// The location of the bank's items (`world + 0xd0`).
const BANK_LOCATION: u16 = 2;
/// `unit + 0x24`: the unit's level says nothing of how hard it is.
const FLAG_FIXED_CON: u32 = 0x8;
/// `GameFormula` rows of `FUN_1404cd230`: the difference to a unit with that flag, for a player and for others, and the
/// least and the most there is.
const CON_FIXED_PLAYER: u32 = 0x2cd;
const CON_FIXED: u32 = 0x2cf;
const CON_LEAST: u32 = 0x30c;
const CON_MOST: u32 = 0x30d;
/// What `unit + 0x1b8` is called (`0x140c3ac50`).
const STAND_STATES: [&str; 14] = [
    "Stand", "Sit", "LyingDown", "State0", "State1", "State2", "Looting", "Emote", "StillPose", "DeathPose",
    "Burrowed", "State3", "Chair", "Mannequin",
];
/// `Unit:GetNameplateColor`'s colours (`0x140c46a00..0x140c47190`), as red, green, blue, alpha.
const COLOR_HOSTILE: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const COLOR_NEUTRAL: [f32; 4] = [1.0, 1.0, 0.0, 1.0];
const COLOR_FRIENDLY: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const COLOR_PARTY: [f32; 4] = [0.5, 0.8, 1.0, 1.0];
const COLOR_TAPPED: [f32; 4] = [0.66, 0.66, 0.66, 1.0];
const COLOR_DEAD: [f32; 4] = [0.33, 0.33, 0.33, 1.0];
/// `Unit:GetConColor`'s colours (`FUN_140654900`) by `LevelDifferentialAttribute.tbl` id, from 1; the plain grey, green, blue
/// and red among them are filled in by `FUN_1401a3470`.
const CON_COLORS: [[f32; 4]; 9] = [
    [0.5, 0.5, 0.5, 1.0],
    [0.0, 1.0, 0.0, 1.0],
    [0.003, 0.98, 0.0, 1.0],
    [0.0, 0.0, 1.0, 1.0],
    [1.0, 1.0, 1.0, 1.0],
    [1.0, 1.0, 0.0, 1.0],
    [1.0, 0.5, 0.0, 1.0],
    [1.0, 0.0, 0.0, 1.0],
    [1.0, 0.0, 1.0, 1.0],
];
/// `Unit.CodeEnumDisposition`.
const HOSTILE: u32 = 0;
const NEUTRAL: u32 = 1;
const FRIENDLY: u32 = 2;

/// Runs `f` for a unit the client knows; `none` otherwise.
fn known<R>(lua: &Lua, unit: u32, none: R, f: impl FnOnce(&Units) -> R) -> R {
    match units(lua).filter(|u| u.get(unit).is_some()) {
        Some(u) => f(&u),
        None => none,
    }
}

/// The same, raising "invalid unit" for a unit that is gone.
fn valid<R>(lua: &Lua, unit: u32, f: impl FnOnce(&Units) -> R) -> mlua::Result<R> {
    known(lua, unit, None, |u| Some(f(u))).ok_or_else(|| mlua::Error::runtime("invalid unit"))
}

fn is_local_player(u: &Units, unit: u32) -> bool {
    u.player() == Some(unit)
}

impl Units {
    /// `FUN_1406020b0`: asks the server to put `marker` on `unit` (0: on nothing), or to take it off a unit that has it;
    /// false when the player may not.
    pub fn set_target_marker(&self, marker: u32, unit: u32) -> bool {
        let may = self.can_mark_targets();
        if may {
            let unit = if self.target_marker(unit) == Some(marker) { 0 } else { unit };
            self.push_request(ClientRequest::GroupSetTargetMarker(GroupSetTargetMarker { marker_id: marker, unit_id: unit }));
        }
        may
    }

    /// The mount or vehicle `unit` rides (`FUN_140661a30`), `None` for a taxi or on foot.
    fn ridden(&self, unit: u32) -> Option<u32> {
        let ride = self.get(unit)?.riding.0;
        self.get(ride).filter(|r| matches!(r.kind, KIND_VEHICLE | KIND_MOUNT)).map(|_| ride)
    }

    /// `FUN_140660da0`: the player `unit` is on the local player's ignore list.
    fn ignores_unit(&self, unit: u32) -> bool {
        self.friendship_with(unit) == Some(FRIENDSHIP_IGNORED)
    }

    /// `FUN_140661130`: `unit` is a character of an account friend.
    fn is_account_friends(&self, unit: u32) -> bool {
        let Some(who) = self.get(unit).and_then(|u| u.character) else { return false };
        let friends = self.friendships.borrow();
        let mut characters = friends.accounts.iter().flat_map(|f| &f.characters);
        characters.any(|c| (c.identity.realm_id, c.identity.character_id) == who)
    }

    /// `FUN_1406578c0`: `unit` is a harvest node whose `TradeskillHarvestingInfo` prerequisite `player` meets.
    /// **PROVISIONAL**: a prerequisite this client cannot check counts as met.
    fn can_be_harvested_by(&self, unit: u32, player: u32) -> bool {
        let Some(u) = self.get(unit).filter(|u| u.kind == KIND_HARVEST) else { return false };
        let creature = self.activation_tables.creatures.get(&u.creature_id);
        let Some(node) = creature.and_then(|c| c.harvest) else { return false };
        node.prerequisite == 0 || self.check_prerequisite(player, node.prerequisite) != Some(false)
    }

    /// `FUN_140657470`: an instance portal whose `InstancePortal` row is of type 0 or 2. **PROVISIONAL**: the unit's own
    /// `+0x2334`, which makes any portal visible, is not known.
    fn portal_visible(&self, unit: u32) -> bool {
        self.get(unit).is_some_and(|u| u.kind == KIND_INSTANCE_PORTAL)
            && self.creature_row(unit).and_then(|c| c.portal_type).is_some_and(|t| t & !2 == 0)
    }

    /// `unit + 0x24`: the creature's `Creature2.flags` until a 0x0889 gives others.
    fn unit_flags(&self, unit: u32) -> u32 {
        self.get(unit).and_then(|u| u.flags).unwrap_or_else(|| self.creature_row(unit).map_or(0, |c| c.flags))
    }

    /// `FUN_1404cd230`: by how many levels `other` is above `unit`, its rank counted in, within the most there is; 0 between
    /// players.
    fn con_value(&self, unit: u32, other: u32) -> i32 {
        let (Some(a), Some(b)) = (self.get(unit), self.get(other)) else { return 0 };
        let players = [a.kind, b.kind].map(|k| matches!(k, KIND_PLAYER | KIND_GHOST));
        if players == [true, true] {
            return 0;
        }
        let row = |id, default: i32| self.formulas().int(id, 0, default as u32) as i32;
        let fixed = row(if players.contains(&true) { CON_FIXED_PLAYER } else { CON_FIXED }, 0);
        match [unit, other].map(|u| self.unit_flags(u) & FLAG_FIXED_CON != 0) {
            [true, true] => return 0,
            [true, false] => return -fixed,
            [false, true] => return fixed,
            [false, false] => {}
        }
        let rank = self.creatures.as_ref().and_then(|c| c.rank(b.creature_id)).unwrap_or(0);
        let level = |s: &crate::unit::UnitState| effective_level(s.level, s.scaled_level) as i32;
        let above = level(&b) - level(&a) + rank as i32;
        let (least, most) = (row(CON_LEAST, -7), row(CON_MOST, 7));
        if above < least { least } else { above.min(most) }
    }

    /// The class object's vtable `+0x40` (`FUN_1405e7710`): how much of class resource `resource` the player has, from 0 to
    /// 1; 0 past the resources and for one that has no most.
    fn resource_fraction(&self, resource: i32) -> f32 {
        let Some(player) = self.local_player() else { return 0.0 };
        let Some((&max, &has)) = usize::try_from(resource).ok().and_then(|i| RESOURCE_MAX.get(i).zip(player.resources.get(i))) else {
            return 0.0;
        };
        let most = player.prop(max);
        if most != 0.0 { has / most } else { 0.0 }
    }

    /// `FUN_140654900`: the colour of `unit`'s level to the player's, a clear black for a con there is none of; `None`
    /// without a player or for a unit that hides its level.
    fn con_color(&self, unit: u32) -> Option<[f32; 4]> {
        let u = self.get(unit).filter(|u| u.ui_flags & UI_FLAG_HIDE_LEVEL == 0)?;
        let player = self.local_player()?;
        let con = self.level_differential(player.effective_level(), u.effective_level()) as usize;
        Some(con.checked_sub(1).and_then(|i| CON_COLORS.get(i)).copied().unwrap_or_default())
    }

    /// `FUN_14045bac0`. Each colour is one of an array by the preset in use (`DAT_140c63750`); these are the first ones.
    fn nameplate_color(&self, unit: u32) -> [f32; 4] {
        let Some(u) = self.get(unit) else { return COLOR_NEUTRAL };
        if u.kind == 0 {
            if u.dead {
                return COLOR_DEAD;
            }
            if self.is_tagged_by_me(unit) {
                return COLOR_HOSTILE;
            }
            let hard = self.creatures.as_ref().is_some_and(|c| c.is_hard_kill(u.creature_id, self.formulas()));
            if hard && self.is_tagged(unit) {
                return COLOR_TAPPED;
            }
        }
        let Some(player) = self.player() else { return COLOR_NEUTRAL };
        match self.disposition(player, unit) {
            HOSTILE => COLOR_HOSTILE,
            NEUTRAL if u.target == player => COLOR_HOSTILE,
            FRIENDLY if u.character.is_some_and(|who| self.groups().has_member(who)) => COLOR_PARTY,
            FRIENDLY => COLOR_FRIENDLY,
            _ => COLOR_NEUTRAL,
        }
    }
}

/// The tradeskills a crafting station serves (`FUN_14065f3b0`), `{ eTradeskillId, strName }` each: its own, or with
/// `tradeSkillIdStation` -1 every one made at a station; nothing for a unit that is none.
fn station_tradeskills(lua: &Lua, u: &Units, unit: u32) -> mlua::Result<Option<Table>> {
    let station = u.creature_row(unit).map_or(0, |c| c.station);
    let tables = u.tradeskill_tables();
    let mut ids: Vec<u32> = match station {
        0 => return Ok(None),
        -1 => tables.tradeskills.iter().filter(|(_, t)| t.flags & TRADESKILL_AT_STATION != 0).map(|(&id, _)| id).collect(),
        one if one > 0 && tables.tradeskills.contains_key(&(one as u32)) => vec![one as u32],
        one if one > 0 => return Ok(None),
        _ => Vec::new(),
    };
    ids.sort_unstable();
    let list = lua.create_table()?;
    for id in ids {
        let t = lua.create_table()?;
        t.set("eTradeskillId", id)?;
        t.set("strName", tables.tradeskills[&id].name.as_str())?;
        list.raw_push(t)?;
    }
    Ok(Some(list))
}

/// `Unit:GetUnitProperties` (`FUN_140651940`): each shown property as `GetUnitProperty` gives it, under its name;
/// nil for a unit that is no player.
fn unit_properties(lua: &Lua, u: &Units, unit: u32) -> mlua::Result<Option<Table>> {
    if !u.get(unit).is_some_and(|s| matches!(s.kind, KIND_PLAYER | KIND_GHOST)) {
        return Ok(None);
    }
    let out = lua.create_table()?;
    for (&id, row) in &u.property_rows {
        if row.enum_name.is_empty() || row.flags & PROPERTY_SHOWN == 0 {
            continue;
        }
        if let Some(t) = crate::unit_property::property_table(lua, u, unit, id)? {
            out.set(row.enum_name.as_str(), t)?;
        }
    }
    Ok(Some(out))
}

/// The player's own items at `location`, by slot.
fn items_at(u: &Units, location: u16) -> Vec<crate::item::ItemInstance> {
    u.items().into_iter().filter(|i| i.location == location).collect()
}

fn add_identity<M: UserDataMethods<LuaUnit>>(m: &mut M) {
    // FUN_140649da0: an empty table, whatever the unit; nothing for one that is gone.
    m.add_method("GetInfo", |lua, this, ()| known(lua, this.0, Ok(None), |_| lua.create_table().map(Some)));
    // FUN_14064a100: the unit's `UnitRace` row's (`unit + 0xd0`), nil without one. PROVISIONAL: the creature's
    // `unitRaceId`; whether a player has one was not read.
    m.add_method("GetUnitRaceId", |lua, this, ()| {
        Ok(known(lua, this.0, None, |u| {
            u.activation_tables.unit_races.get(&u.get(this.0)?.creature_id).copied()
        }))
    });
    // FUN_14064a440: the class object's (vtable `+0x08`), 7 for a unit without one. PROVISIONAL: taken to be the
    // `Class.mechanic` the object is chosen by, which it is for all but a Stalker's (0), whose object's was not read.
    m.add_method("GetSpellMechanicId", |lua, this, ()| {
        Ok(known(lua, this.0, None, |u| Some(u.player_mechanic().filter(|_| is_local_player(u, this.0)).unwrap_or(NO_MECHANIC))))
    });
    // FUN_1406529d0: `unit + 0x168`.
    m.add_method("HasTitle", |lua, this, ()| Ok(known(lua, this.0, false, |u| u.get(this.0).is_some_and(|s| s.title != 0))));
    // FUN_1406532b0: nil where `GetLevel` is. PROVISIONAL: the level in the text is taken to be the one it gives.
    m.add_method("GetLevelString", |lua, this, ()| {
        Ok(known(lua, this.0, None, |u| {
            let s = u.get(this.0).filter(|s| s.ui_flags & UI_FLAG_HIDE_LEVEL == 0)?;
            let level = effective_level(s.level, s.scaled_level).to_string();
            Some(u.ui_texts.get(&LEVEL_TEXT)?.replacen("%d", &level, 1))
        }))
    });
    // FUN_140653790: the ghost the player controls.
    m.add_method("IsMyGhost", |lua, this, ()| {
        Ok(known(lua, this.0, false, |u| {
            u.get(this.0).is_some_and(|s| s.kind == KIND_GHOST) && u.controlled_unit() == Some(this.0)
        }))
    });
    // FUN_140654200 / FUN_1406542a0: a transmat terminal's `BindPoint`, against the player's (`world + 0x1694`), and
    // its name, "" for none.
    m.add_method("IsCurrentBindPoint", |lua, this, ()| {
        Ok(known(lua, this.0, false, |u| {
            let point = u.creature_row(this.0).map_or(0, |c| c.bind_point);
            point != 0 && point == u.bind_point.get()
        }))
    });
    m.add_method("GetBindPointString", |lua, this, ()| {
        Ok(known(lua, this.0, String::new(), |u| {
            let point = u.creature_row(this.0).map_or(0, |c| c.bind_point);
            u.bind_points.get(&point).cloned().unwrap_or_default()
        }))
    });
    // FUN_1406566e0: by the creature record's `uiFlags`; "Normal" without one.
    m.add_method("GetMouseOverType", |lua, this, ()| {
        valid(lua, this.0, |u| {
            let creature = u.get(this.0).map_or(0, |s| s.creature_id);
            let flags = u.creatures.as_ref().filter(|_| creature != 0).and_then(|c| c.ui_flags(creature)).unwrap_or(0);
            if flags & UI_FLAGS_SIMPLE == UI_FLAGS_SIMPLE { "Simple" } else { "Normal" }
        })
    });
    // FUN_140656b30: its difficulty's (`unit + 0x100`), 0 without a record.
    m.add_method("GetClusterContributionValue", |lua, this, ()| {
        valid(lua, this.0, |u| f64::from(u.creature_row(this.0).map_or(0.0, |c| c.cluster_contribution)))
    });
    m.add_method("GetEliteness", |lua, this, ()| {
        valid(lua, this.0, |u| {
            let creature = u.get(this.0).map_or(0, |s| s.creature_id);
            u.creatures.as_ref().map_or(0, |c| c.eliteness(creature))
        })
    });
    // FUN_140654b50: nil unless both are known.
    m.add_method("GetConValue", |lua, this, other: Value| {
        let other = other.as_userdata().and_then(|u| u.borrow::<LuaUnit>().ok()).map(|o| o.0);
        Ok(known(lua, this.0, None, |u| other.filter(|&o| u.get(o).is_some()).map(|o| u.con_value(this.0, o))))
    });
    // FUN_140654900.
    m.add_method("GetConColor", |lua, this, ()| {
        let color = known(lua, this.0, None, |u| u.con_color(this.0));
        color.map(|c| crate::ccolor::new_color(lua, c)).transpose()
    });
    // FUN_140656630.
    m.add_method("GetNameplateColor", |lua, this, ()| {
        valid(lua, this.0, |u| crate::color::ApolloColor { name: None, rgba: u.nameplate_color(this.0) })
    });
    // FUN_140656560: nothing for a unit that is gone.
    m.add_method("GetStandState", |lua, this, ()| {
        Ok(known(lua, this.0, None, |u| {
            let posture = u.get(this.0)?.posture as usize;
            Some(STAND_STATES.get(posture).copied().unwrap_or("Unknown"))
        }))
    });
    // FUN_140657470.
    m.add_method("IsVisibleInstancePortal", |lua, this, ()| valid(lua, this.0, |u| u.portal_visible(this.0)));
    // FUN_140661520: false for a unit that is gone.
    m.add_method("CanGrantXp", |lua, this, ()| {
        Ok(known(lua, this.0, false, |u| u.unit_flags(this.0) & FLAG_NO_XP == 0))
    });
    // FUN_140660b10: a settler depot whose hub lives through its public event objectives (flag 0x1).
    m.add_method("IsPublicEventHub", |lua, this, ()| {
        Ok(known(lua, this.0, false, |u| {
            let creature = u.get(this.0).map_or(0, |s| s.creature_id);
            let hub = u.player().and_then(|_| u.settler_depot_hub(creature));
            hub.and_then(|h| u.path_data().settler_hubs.get(&h)).is_some_and(|h| h.flags & 1 != 0)
        }))
    });
    m.add_method("GetCraftingStationTradeskills", |lua, this, ()| {
        known(lua, this.0, Ok(None), |u| station_tradeskills(lua, u, this.0))
    });
}

fn add_vitals<M: UserDataMethods<LuaUnit>>(m: &mut M) {
    // FUN_14064fd10: gated as the other vitals.
    m.add_method("GetHealingAbsorptionMax", |lua, this, ()| {
        Ok(known(lua, this.0, None, |u| {
            let s = u.get(this.0).filter(|s| s.shows_vitals())?;
            Some(f64::from(s.healing_absorption_max() as i32))
        }))
    });
    // FUN_140649b30: a player with less breath than it can have.
    m.add_method("ShouldShowBreathBar", |lua, this, ()| {
        Ok(known(lua, this.0, false, |u| {
            u.get(this.0).is_some_and(|s| s.kind == KIND_PLAYER && s.breath.is_some_and(|b| b < s.max_breath()))
        }))
    });
    // FUN_140649bc0: every path of it answers false.
    m.add_method("ShouldShowCraftingBar", |_, _, ()| Ok(false));
    // FUN_140654050: `unit + 0x1604`.
    m.add_method("IsShieldOverloaded", |lua, this, ()| Ok(units(lua).is_some_and(|u| u.shield_overloaded(this.0))));
    // FUN_140653d70: seconds; nil for a unit that is gone, 0 for a state past 27.
    m.add_method("GetCCStateTotalTime", |lua, this, state: Value| {
        Ok(known(lua, this.0, None, |u| {
            let state = u8::try_from(number_arg(&state)).unwrap_or(u8::MAX);
            Some(f64::from(u.cc_total_time_ms(this.0, state) as f32) * 0.001)
        }))
    });
    // FUN_140661a30 / FUN_140661980: the health of the mount or vehicle it rides, 0 for none.
    m.add_method("GetMountHealth", |lua, this, ()| {
        Ok(known(lua, this.0, 0, |u| u.ridden(this.0).and_then(|r| u.get(r).map(|s| s.health)).unwrap_or(0)))
    });
    m.add_method("GetMountMaxHealth", |lua, this, ()| {
        Ok(known(lua, this.0, 0, |u| u.ridden(this.0).and_then(|r| u.get(r).map(|s| s.max_health())).unwrap_or(0)))
    });
    // FUN_140661ae0: true but for a ride that hides its vitals, for a unit that is gone and on foot too.
    m.add_method("ShouldDisplayMountHealth", |lua, this, ()| {
        Ok(known(lua, this.0, true, |u| {
            let ride = u.ridden(this.0).and_then(|r| u.get(r));
            ride.is_none_or(|r| r.ui_flags & UI_FLAG_HIDE_VITALS == 0)
        }))
    });
    // FUN_140650020 / FUN_140650190: the class object's vtable `+0x50` and `+0x58`, which give no text for any class
    // (`0x140001ba0`), so "" for the player and nil for any other unit. PROVISIONAL: a Stalker's object is the base of the
    // others, which all have those of it.
    for name in ["GetResourceIcon", "GetResourceTooltip"] {
        m.add_method(name, |lua, this, _: Value| {
            Ok(known(lua, this.0, None, |u| is_local_player(u, this.0).then_some("")))
        });
    }
    // FUN_14064fed0: of the resource named, none without a number; 0 for any unit but the player.
    m.add_method("GetSpellMechanicPercentage", |lua, this, resource: Value| {
        let resource = crate::costume::int_arg(lua, resource, -1, "GetSpellMechanicPercentage")?;
        Ok(known(lua, this.0, None, |u| {
            Some(if is_local_player(u, this.0) { f64::from(u.resource_fraction(resource)) } else { 0.0 })
        }))
    });
    // FUN_140660980: what `Vital.tbl` calls the class resource a vital is, nil for a vital that is none. PROVISIONAL:
    // the text of the row the class's `vitalEnumResource` column names; only a unit with a class has one.
    m.add_method("GetResourceName", |lua, this, vital: Value| {
        Ok(known(lua, this.0, None, |u| {
            let slot = crate::unit_lib::vital_resource(number_arg(&vital))?;
            let class = u.get(this.0)?.class_id;
            let vital = *u.class_resources.get(&class)?.get(slot)?;
            u.vital_names().get(&vital).cloned()
        }))
    });
    m.add_method("GetUnitProperties", |lua, this, ()| known(lua, this.0, Ok(None), |u| unit_properties(lua, u, this.0)));
}

fn add_places<M: UserDataMethods<LuaUnit>>(m: &mut M) {
    // FUN_140652350: `unit + 0x12c0`, in radians.
    m.add_method("GetHeading", |lua, this, ()| Ok(known(lua, this.0, None, |u| Some(f64::from(u.unit_yaw(this.0))))));
    // FUN_140652020: the way it faces (`unit + 0x1140`), a unit vector on the ground from its heading.
    m.add_method("GetFacing", |lua, this, ()| {
        let yaw = known(lua, this.0, None, |u| Some(u.unit_yaw(this.0)));
        yaw.map(|yaw| place(lua, [-yaw.sin(), 0.0, -yaw.cos()])).transpose()
    });
    // FUN_1406523c0: `{ bFound, tLocation }` of a model's attachment point, the unit's own place when it has none. The
    // points are the renderer's: one that is asked for is placed from the next frame on ([`Units::place_points`]) and not
    // found until then, where the client finds it at once.
    m.add_method("GetAttachmentPosition", |lua, this, point: Value| {
        let point = u16::try_from(number_arg(&point)).ok();
        let found = known(lua, this.0, None, |u| {
            let at = point.and_then(|p| u.unit_point(this.0, p));
            Some((at.is_some(), at.or_else(|| u.unit_position(this.0)).unwrap_or_default()))
        });
        let Some((found, at)) = found else { return Ok(None) };
        let t = lua.create_table()?;
        t.set("bFound", found)?;
        t.set("tLocation", place(lua, at)?)?;
        Ok(Some(t))
    });
    m.add_method("IsOccluded", |_, _, ()| Ok(false));
    // FUN_140658e50: `unit + 0x1828` ([`crate::speech`]).
    m.add_method("HasTextBubble", |lua, this, ()| Ok(units(lua).is_some_and(|u| u.has_text_bubble(this.0))));
    // FUN_140661f00: the name of its realm, with `PlayerRealmName` once it is known ([`crate::name_lookup`]).
    m.add_method("RequestRealmName", |lua, this, ()| {
        if let Some(u) = units(lua) {
            u.request_unit_realm_name(this.0);
        }
        Ok(())
    });
    // FUN_140660a90: the arrow over a unit (`FUN_14047ea60`, [`crate::hint_arrow`]), but not over one that is PvP
    // flagged while the player is too, unless the player is not its enemy (`FUN_14045a950`: 0 is Hostile).
    m.add_method("ShowHintArrow", |lua, this, ()| {
        known(lua, this.0, (), |u| {
            let Some(player) = u.player() else { return };
            let hides = u.is_pvp_flagged(this.0) && u.is_pvp_flagged(player) && u.disposition(player, this.0) == 0;
            if !hides {
                u.show_unit_hint_arrow(this.0);
            }
        });
        Ok(())
    });
}

pub(crate) fn place(lua: &Lua, at: [f32; 3]) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    for (k, v) in ["x", "y", "z"].into_iter().zip(at) {
        t.set(k, v)?;
    }
    Ok(t)
}

fn add_social<M: UserDataMethods<LuaUnit>>(m: &mut M) {
    m.add_method("IsIgnored", |lua, this, ()| Ok(units(lua).is_some_and(|u| u.ignores_unit(this.0))));
    m.add_method("IsAccountFriend", |lua, this, ()| Ok(units(lua).is_some_and(|u| u.is_account_friends(this.0))));
    // FUN_140660130: 0x0416 with the unit's name and no realm; nothing for a unit without a name.
    m.add_method("InviteToGroup", |lua, this, ()| {
        known(lua, this.0, (), |u| {
            let name = u.get(this.0).map(|s| s.name.clone()).unwrap_or_default();
            if !name.is_empty() {
                let invite = GroupInvite { name: WString::from(name.as_str()), realm: WString::from("") };
                u.push_request(ClientRequest::GroupInvite(invite));
            }
        });
        Ok(())
    });
    // FUN_140661db0: a report of a player in the world, for the reason given (`Unit.CodeEnum...`: up to 3), else 1; nil
    // for any other unit or reason.
    m.add_method("PrepareInfractionReport", |lua, this, reason: Value| {
        let reason = if reason.is_nil() { 1 } else { number_arg(&reason) };
        let report = known(lua, this.0, None, |u| {
            let s = u.get(this.0).filter(|s| s.kind == KIND_PLAYER && reason <= 3)?;
            let who = s.character.unwrap_or_default();
            let (name, id) = (Some(s.name.clone()), u64::from(this.0));
            Some(IncidentReport::new(&u.ui_texts, name, None, reason, SOURCE_IN_WORLD, id, who))
        });
        Ok(crate::incident_report::push(lua, report))
    });
    // FUN_140661620: whether the player may.
    m.add_method("SetTargetMarker", |lua, this, marker: Value| {
        Ok(known(lua, this.0, false, |u| u.set_target_marker(number_arg(&marker), this.0)))
    });
    // FUN_140661770: takes off the marker the unit has; whether the player may, even when it has none.
    m.add_method("ClearTargetMarker", |lua, this, ()| {
        Ok(known(lua, this.0, false, |u| match u.target_marker(this.0) {
            Some(marker) => u.set_target_marker(marker, 0),
            None => u.can_mark_targets(),
        }))
    });
}

fn add_items<M: UserDataMethods<LuaUnit>>(m: &mut M) {
    // FUN_14065cf80: the inventory slots with an item in; 0 for any unit but the local player.
    m.add_method("GetInventorySlotsInUseCount", |lua, this, ()| {
        Ok(known(lua, this.0, 0, |u| if is_local_player(u, this.0) { items_at(u, INVENTORY_LOCATION).len() } else { 0 }))
    });
    // FUN_14065d040: always a table.
    m.add_method("GetBankItems", |lua, this, ()| {
        let out = lua.create_table()?;
        let items = known(lua, this.0, Vec::new(), |u| {
            if is_local_player(u, this.0) { items_at(u, BANK_LOCATION) } else { Vec::new() }
        });
        for i in items {
            let e = lua.create_table()?;
            e.set("nBagSlot", i.slot)?;
            e.set("itemInSlot", LuaItem::Instance(i.guid))?;
            out.raw_push(e)?;
        }
        Ok(out)
    });
    // FUN_14065fdc0: the inventory's tradeable commodities.
    m.add_method("GetCommodityItems", |lua, this, ()| {
        let (out, d) = (lua.create_table()?, data(lua));
        let items = known(lua, this.0, Vec::new(), |u| {
            if !is_local_player(u, this.0) {
                return Vec::new();
            }
            let mut items = items_at(u, INVENTORY_LOCATION);
            items.retain(|i| {
                d.items.get(&i.item_id).is_some_and(|def| u.is_tradeable(def, i) && crate::marketplace::commodity(def))
            });
            items
        });
        for i in items {
            out.raw_push(LuaItem::Instance(i.guid))?;
        }
        Ok(out)
    });
    // 0x140001ba0: nothing.
    m.add_method("GetRechargeableItems", |_, _, ()| Ok(()));
    // FUN_1406578c0: "invalid unit" for either.
    m.add_method("CanBeHarvestedBy", |lua, this, player: Value| {
        let player = player.as_userdata().and_then(|u| u.borrow::<LuaUnit>().ok()).map_or(0, |p| p.0);
        valid(lua, this.0, |_| ())?;
        valid(lua, player, |u| u.can_be_harvested_by(this.0, player))
    });
    // FUN_140659b00: the loot channel told of `count` of an item, as though the player had looted it; a count of 0 is
    // an error.
    m.add_method("FloatLootText", |lua, this, (item, count): (Value, Value)| {
        valid(lua, this.0, |_| ())?;
        let count = number_arg(&count);
        if count == 0 {
            return Err(mlua::Error::runtime("FloatLootText received invalid count value 0"));
        }
        if let (Some(u), Some(item)) = (units(lua), crate::item::item_id_of(lua, &item)) {
            u.tell_material_gained(item, count);
        }
        Ok(())
    });
}

pub(crate) fn add_methods<M: UserDataMethods<LuaUnit>>(m: &mut M) {
    add_identity(m);
    add_vitals(m);
    add_places(m);
    add_social(m);
    add_items(m);
    crate::slot_locks::add_methods(m);
    crate::inspect::add_methods(m);
}
