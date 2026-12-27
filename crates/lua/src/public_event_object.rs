//! The `Game.PublicEvent` and `Game.PublicEventObjective` objects, over the joined events of
//! [`crate::public_event`] (`spec/rules/public-events.md`). What the trackers, the maps, the medal bar, the banners and
//! the stats window call is built; the rest raise the catalogue's errors.

use std::collections::BTreeSet;

use mlua::{Lua, MultiValue, Table, UserData, UserDataMethods, Value};

use crate::public_event::{stats_table, PublicEventObjectiveRow};
use crate::unit::{units, Units};

/// A `Game.PublicEvent` object: a `PublicEvent.tbl` id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaPublicEvent(pub u32);

pub(crate) fn event_of(v: &Value) -> Option<LuaPublicEvent> {
    let Value::UserData(ud) = v else { return None };
    ud.borrow::<LuaPublicEvent>().ok().map(|e| *e)
}

/// `FUN_1405f82a0`: Warplot, the battlegrounds (`2..=6`) and Arena (`10`).
fn is_pvp_event_type(event_type: u32) -> bool {
    matches!(event_type, 2..=6 | 10)
}

/// `publicEventFlags`: the medal bar on Normal and on Veteran difficulty, the event listed first, and no standard
/// tracker entry.
const EVENT_MEDALS_NORMAL: u32 = 0x1000;
const EVENT_MEDALS_VETERAN: u32 = 0x2000;
const EVENT_PRIORITY: u32 = 0x4000;
const EVENT_CUSTOM_TRACKER: u32 = 0x8000;
/// `publicEventObjectiveFlags`: on the minimap, and on its edge.
const OBJECTIVE_ON_MINIMAP: u32 = 0x400;
const OBJECTIVE_ON_MINIMAP_EDGE: u32 = 0x10000;
/// `MedalPoints` of `PublicEventStatType`.
const STAT_MEDAL_POINTS: u32 = 13;

impl Units {
    fn event_flags(&self, id: u32) -> u32 {
        self.public_event_tables.flags.get(&id).copied().unwrap_or(0)
    }

    /// The `WorldLocation2` ids of an event (`vtable + 0x158`): its row's and, for one the player joined, the
    /// server's; those of this world and phase.
    fn event_locations(&self, world: u32, id: u32) -> Vec<u32> {
        let mut locations: BTreeSet<u32> = self.public_event_tables.locations.get(&id).copied().into_iter().collect();
        if let Some(e) = self.public_events().get(&id) {
            locations.extend(&e.locations);
        }
        locations.into_iter().filter(|&l| self.location_in_world(world, l)).collect()
    }

    /// An objective's: the server's and its row's (`FUN_1405f1830`), of this world and phase.
    fn objective_locations(&self, world: u32, id: u32) -> Vec<u32> {
        let Some(row) = self.public_event_tables.objectives.get(&id) else { return Vec::new() };
        let mut locations: BTreeSet<u32> = [row.location].into_iter().filter(|&l| l != 0).collect();
        if let Some(e) = self.public_events().get(&row.event) {
            locations.extend(e.objective_locations.get(&id).into_iter().flatten());
        }
        locations.into_iter().filter(|&l| self.location_in_world(world, l)).collect()
    }

    /// The objective's text for the player's team or, for another team, the other one (`FUN_14068d5b0`,
    /// `FUN_14068d8a0`). **PROVISIONAL**: the state strings of a `State` objective and `bShowCount` are left out.
    fn objective_text(&self, id: u32, short: bool) -> String {
        let row = self.public_event_tables.objectives.get(&id);
        let text = self.public_event_tables.objective_texts.get(&id);
        let (Some(row), Some(text)) = (row, text) else { return String::new() };
        let team = self.public_events().get(&row.event).map_or(0, |e| e.team);
        match (team == row.team, short) {
            (true, false) => &text.description,
            (true, true) => &text.short,
            (false, false) => &text.other_description,
            (false, true) => &text.other_short,
        }
        .clone()
    }
}

fn current_world(lua: &Lua) -> u32 {
    crate::gamelib::game_info(lua).map_or(0, |i| i.world_id.get())
}

/// `{ Vector3, ... }` of the locations. **PROVISIONAL**: what `GetLocations` (`FUN_14068a1a0`, `FUN_14068f2f0`) pushes
/// is taken from the addons, which hand each entry to the minimap as a position.
fn position_list(lua: &Lua, u: &Units, locations: Vec<u32>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let new_vector3: mlua::Function = lua.globals().get::<Table>("Vector3")?.get("New")?;
    for l in locations {
        if let Some(loc) = u.path_data().world_locations.get(&l) {
            let [x, y, z] = loc.position;
            t.raw_push(new_vector3.call::<Value>((x, y, z))?)?;
        }
    }
    Ok(t)
}

/// The event `this` names, with the units; `None` for anything else or without a player.
fn with_player(lua: &Lua, this: &Value) -> Option<(u32, std::rc::Rc<Units>)> {
    let (event, u) = (event_of(this)?, units(lua)?);
    u.player()?;
    Some((event.0, u))
}

impl UserData for LuaPublicEvent {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        // 0x140687820. **PROVISIONAL**: equal when both name the same event.
        m.add_meta_function("__eq", |_, (a, b): (Value, Value)| {
            Ok(matches!((event_of(&a), event_of(&b)), (Some(a), Some(b)) if a == b))
        });
        // 0x140689920: the row's id.
        m.add_function("GetId", |_, this: Value| Ok(event_of(&this).map(|e| e.0)));
        // 0x1406896f0: the row's name. **PROVISIONAL**: nil without a row.
        m.add_function("GetName", |lua, this: Value| {
            let (Some(e), Some(u)) = (event_of(&this), units(lua)) else { return Ok(None) };
            Ok(u.public_event_tables.names.get(&e.0).cloned())
        });
        // FUN_140689a50: a table of the event's visible objectives (vtable `+0x1e8` false), from the event the client
        // manager holds (`FUN_140498a40(DAT_140c65980, id)`); empty without a player, for anything but an event, or
        // for an event the player never joined. **PROVISIONAL**: in id order.
        m.add_function("GetObjectives", |lua, this: Value| {
            let t = lua.create_table()?;
            let Some((id, u)) = with_player(lua, &this) else { return Ok(t) };
            let joined = u.public_events().get(&id).map(|e| e.objectives.keys().copied().collect::<Vec<_>>());
            for objective in joined.into_iter().flatten().filter(|&o| !u.event_objective_hidden(o)) {
                t.raw_push(LuaPublicEventObjective(objective))?;
            }
            Ok(t)
        });
        // FUN_140689c70: the event's objective of that id, hidden or not; nil when the server told of none.
        m.add_function("GetObjective", |lua, (this, objective): (Value, Value)| {
            let Some((id, u)) = with_player(lua, &this) else { return Ok(None) };
            let objective = crate::costume::int_arg(lua, objective, 0, "GetObjective")? as u32;
            let known = u.public_events().get(&id).is_some_and(|e| e.objectives.contains_key(&objective));
            Ok(known.then_some(LuaPublicEventObjective(objective)))
        });
        // FUN_1406899b0: false without a player or for an event not in the client manager (`FUN_140498a40`), else
        // its vtable `+0x68` (`0x14038c790`), which reads `event + 0x18`: 0x0112's handler (`FUN_1405f2ae0`) sets
        // it to 1 and 0x00D6 (`FUN_1405f30a0`) to 0; a left event reads false too.
        m.add_function("IsActive", |lua, this: Value| {
            Ok(with_player(lua, &this).is_some_and(|(id, u)| u.in_public_event(id)))
        });
        // FUN_14068a500: `{ { tHexes = { Vector2, ... }, tIndicator = Vector3 }, ... }` over the event's locations
        // (see `path_episode::push_map_regions`), keeping those in this world that share the player's phases (the
        // same test as `Units::location_in_world`). Empty without a player.
        m.add_function("GetMapRegions", |lua, this: Value| {
            let t = lua.create_table()?;
            let Some((id, u)) = with_player(lua, &this) else { return Ok(t) };
            let locations = u.event_locations(current_world(lua), id);
            crate::path_episode::push_map_regions(lua, &u, &t, locations)?;
            Ok(t)
        });
        // FUN_14068a1a0: where the event is.
        m.add_function("GetLocations", |lua, this: Value| {
            let Some((id, u)) = with_player(lua, &this) else { return lua.create_table() };
            position_list(lua, &u, u.event_locations(current_world(lua), id))
        });
        // FUN_14068b750: the row's `publicEventTypeEnum` (the manager's event, vtable `+0x28` `0x1405f6df0`), nil
        // without a player or a row. The manager holds an event per row (`FUN_140498a40`), so one the player has
        // not joined has its type too.
        m.add_function("GetEventType", |lua, this: Value| {
            Ok(with_player(lua, &this).and_then(|(id, u)| u.public_event_tables.types.get(&id).copied()))
        });
        // FUN_14068b140: false without a player or for an event not active (vtable `+0x68`, see `IsActive`), else
        // whether its type is a PvP one (vtable `+0x98`, `FUN_1405f82a0`).
        m.add_function("HasLiveStats", |lua, this: Value| {
            Ok(with_player(lua, &this).is_some_and(|(id, u)| {
                u.in_public_event(id) && u.public_event_tables.types.get(&id).is_some_and(|&t| is_pvp_event_type(t))
            }))
        });
        // FUN_140689da0, FUN_140689e60: both in milliseconds; the total is `failureTimeMs`, 0 for an untimed event.
        m.add_function("GetElapsedTime", |lua, this: Value| {
            Ok(with_player(lua, &this).map_or(0, |(id, u)| u.event_elapsed(id)))
        });
        m.add_function("GetTotalTime", |lua, this: Value| {
            let total = |(id, u): (u32, std::rc::Rc<Units>)| u.public_event_tables.failure_times.get(&id).copied();
            Ok(with_player(lua, &this).and_then(total).unwrap_or(0))
        });
        // FUN_14068bf30, FUN_14068c220.
        m.add_function("IsPriorityDisplay", |lua, this: Value| {
            Ok(with_player(lua, &this).is_some_and(|(id, u)| u.event_flags(id) & EVENT_PRIORITY != 0))
        });
        m.add_function("ShouldUseCustomTracker", |lua, this: Value| {
            Ok(with_player(lua, &this).is_some_and(|(id, u)| u.event_flags(id) & EVENT_CUSTOM_TRACKER != 0))
        });
        // FUN_14068be30: the row's flag for the world's difficulty (0x00F1; none before it).
        m.add_function("ShouldShowMedalsUI", |lua, this: Value| {
            Ok(with_player(lua, &this).is_some_and(|(id, u)| {
                let flag = match u.world.borrow().difficulty {
                    0 => EVENT_MEDALS_NORMAL,
                    1 => EVENT_MEDALS_VETERAN,
                    _ => 0,
                };
                u.event_flags(id) & flag != 0
            }))
        });
        // 0x14050d090 pushes false, whatever the event.
        m.add_function("ShouldShowOnMiniMapEdge", |_, _: MultiValue| Ok(false));
        // FUN_14068b8d0, and FUN_14068b990 -> FUN_1405f82d0: tier 1 to 3, any other 0.
        m.add_function("GetRewardType", |lua, this: Value| {
            let reward = |(id, u): (u32, std::rc::Rc<Units>)| u.public_events().get(&id).map(|e| e.reward_type);
            Ok(with_player(lua, &this).and_then(reward).unwrap_or(0))
        });
        m.add_function("GetRewardThreshold", |lua, (this, tier): (Value, Value)| {
            let Some((id, u)) = with_player(lua, &this) else { return Ok(0) };
            let tier = crate::costume::int_arg(lua, tier, 0, "GetRewardThreshold")? as u32;
            let events = u.public_events();
            let threshold = events.get(&id).and_then(|e| e.thresholds.get(tier.wrapping_sub(1) as usize));
            Ok(threshold.copied().unwrap_or(0))
        });
        // FUN_14068bd60: the player's own stat of that `PublicEventStatType`.
        m.add_function("GetStat", |lua, (this, stat): (Value, Value)| {
            let Some((id, u)) = with_player(lua, &this) else { return Ok(0) };
            let stat = crate::costume::int_arg(lua, stat, STAT_MEDAL_POINTS as i32, "GetStat")? as u32;
            let events = u.public_events();
            Ok(events.get(&id).and_then(|e| e.stats.get(&stat)).copied().unwrap_or(0))
        });
        // FUN_14068b1f0: the player's stats as a table; nil for an event never joined.
        m.add_function("GetMyStats", |lua, this: Value| {
            let Some((id, u)) = with_player(lua, &this) else { return Ok(Value::Nil) };
            let Some(stats) = u.public_events().get(&id).map(|e| e.stats.clone()) else { return Ok(Value::Nil) };
            let name = u.player().and_then(|p| u.get(p)).map_or(String::new(), |p| p.name.clone());
            stats_table(&stats, name).into_value(lua)
        });
        // 0x14068bff0: `localizedTextIdEnd`'s text.
        m.add_function("GetEndMessage", |lua, this: Value| {
            let (Some(e), Some(u)) = (event_of(&this), units(lua)) else { return Ok(None) };
            Ok(Some(u.public_event_tables.end_texts.get(&e.0).cloned().unwrap_or_default()))
        });
        for &(name, addr) in PUBLIC_EVENT_NOT_BUILT {
            m.add_function(name, move |_, _: MultiValue| -> mlua::Result<()> {
                Err(mlua::Error::runtime(format!("PublicEvent:{name} is not implemented (client FUN_{addr:x})")))
            });
        }
    }
}

/// The `Game.PublicEvent` methods not built here.
const PUBLIC_EVENT_NOT_BUILT: &[(&str, u64)] = &[
    ("RequestScoreboard", 0x140689580),
    ("GetJoinedTeam", 0x140689f20),
    ("GetTeamCount", 0x140689fd0),
    ("GetMapZone", 0x14068a090),
    ("ShowHintArrow", 0x14068ad40),
    ("GetTrackedUnits", 0x14068adb0),
    ("GetLiveStats", 0x14068afb0),
    ("GetStatsToDisplay", 0x14068b410),
    ("GetTrackedSpawns", 0x14068b570),
    ("GetParentEvent", 0x14068b800),
    ("GetLiveEvent", 0x14068ba90),
    ("PrepareInfractionReport", 0x14068bb80),
];

/// A `Game.PublicEventObjective` object: a `PublicEventObjective.tbl` id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaPublicEventObjective(pub u32);

fn objective_of(v: &Value) -> Option<LuaPublicEventObjective> {
    let Value::UserData(ud) = v else { return None };
    ud.borrow::<LuaPublicEventObjective>().ok().map(|o| *o)
}

/// What `read` gives of the objective `this` and its row, nil for anything else.
fn of_objective<R>(lua: &Lua, this: &Value, read: impl FnOnce(&Units, u32, &PublicEventObjectiveRow) -> R) -> Option<R> {
    let (id, u) = (objective_of(this)?.0, units(lua)?);
    let row = u.public_event_tables.objectives.get(&id)?;
    Some(read(&u, id, row))
}

/// Registers a method that reads one value of the objective.
fn getter<M, R>(m: &mut M, name: &'static str, read: fn(&Units, u32, &PublicEventObjectiveRow) -> R)
where
    M: UserDataMethods<LuaPublicEventObjective>,
    R: mlua::IntoLua + 'static,
{
    m.add_function(name, move |lua, this: Value| match of_objective(lua, &this, read) {
        Some(value) => value.into_lua(lua),
        None => Ok(Value::Nil),
    });
}

impl UserData for LuaPublicEventObjective {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        // 0x140687ac0. **PROVISIONAL**: equal when both name the same objective.
        m.add_meta_function("__eq", |_, (a, b): (Value, Value)| {
            Ok(matches!((objective_of(&a), objective_of(&b)), (Some(a), Some(b)) if a == b))
        });
        // The rest by the row and the state the server told; **PROVISIONAL**: nil without a row.
        // 0x14068db80, 0x1406900a0, 0x140690160.
        getter(m, "GetObjectiveId", |_, id, _| id);
        getter(m, "GetObjectiveType", |_, _, r| r.kind);
        getter(m, "GetEvent", |_, _, r| LuaPublicEvent(r.event));
        getter(m, "GetCount", |u, id, _| u.event_objective_counts(id).map(|c| c.0));
        getter(m, "GetRequiredCount", |u, id, _| u.event_objective_counts(id).map(|c| c.1));
        getter(m, "ShowPercent", |_, _, r| r.shows_percent());
        getter(m, "ShowHealthBar", |_, _, r| r.shows_health_bar());
        // 0x14068dd50, 0x14068de40, 0x140690250, 0x140690730.
        getter(m, "GetStatus", |u, id, _| u.event_objective(id).status);
        getter(m, "GetNotificationMode", |u, id, _| u.event_objective(id).notification);
        getter(m, "IsBusy", |u, id, _| u.event_objective_busy(id));
        getter(m, "IsHidden", |u, id, _| u.event_objective_hidden(id));
        // 0x1406907f0, 0x140691380, 0x14068f140.
        getter(m, "GetCategory", |_, _, r| r.category);
        getter(m, "GetDisplayOrder", |_, _, r| r.display_order);
        getter(m, "GetTeam", |_, _, r| r.team);
        // 0x14068df30, 0x14068e020: milliseconds; the total is `failureTimeMs`.
        getter(m, "GetElapsedTime", |u, id, _| u.event_objective_elapsed(id));
        getter(m, "GetTotalTime", |_, _, r| r.failure_time_ms);
        // 0x14068d5b0, 0x14068d8a0.
        getter(m, "GetDescription", |u, id, _| u.objective_text(id, false));
        getter(m, "GetShortDescription", |u, id, _| u.objective_text(id, true));
        // 0x140690f20, 0x140691150: the banners' texts.
        getter(m, "GetJoinMessage", |u, id, _| {
            u.public_event_tables.objective_texts.get(&id).map(|t| t.join.clone())
        });
        getter(m, "GetStartMessage", |u, id, _| {
            u.public_event_tables.objective_texts.get(&id).map(|t| t.start.clone())
        });
        // 0x140690330, 0x140690410.
        getter(m, "ShouldShowOnMinimap", |_, _, r| r.flags & OBJECTIVE_ON_MINIMAP != 0);
        getter(m, "ShouldShowOnMinimapEdge", |_, _, r| r.flags & OBJECTIVE_ON_MINIMAP_EDGE != 0);
        // 0x14068dc10. **PROVISIONAL**: where an objective's spell comes from is not read; none is given, so the
        // tracker shows no shortcut.
        m.add_function("GetSpell", |_, _: MultiValue| Ok(Value::Nil));
        // 0x14068f2f0.
        m.add_function("GetLocations", |lua, this: Value| {
            let (Some(o), Some(u)) = (objective_of(&this), units(lua)) else { return lua.create_table() };
            position_list(lua, &u, u.objective_locations(current_world(lua), o.0))
        });
        // 0x14068f700: the event's regions with the zone each lies in (`nWorldZoneId`). **PROVISIONAL**: the hex
        // groups 0x0138 gives are not kept.
        m.add_function("GetMapRegions", |lua, this: Value| {
            let t = lua.create_table()?;
            let (Some(o), Some(u)) = (objective_of(&this), units(lua)) else { return Ok(t) };
            for l in u.objective_locations(current_world(lua), o.0) {
                let Some(loc) = u.path_data().world_locations.get(&l) else { continue };
                if let Some(region) = crate::path_episode::map_region(lua, loc, "tHexes")? {
                    region.set("nWorldZoneId", loc.zone)?;
                    t.raw_push(region)?;
                }
            }
            Ok(t)
        });
        for &(name, addr) in OBJECTIVE_NOT_BUILT {
            m.add_function(name, move |_, _: MultiValue| -> mlua::Result<()> {
                Err(mlua::Error::runtime(format!("PublicEventObjective:{name} is not implemented (client FUN_{addr:x})")))
            });
        }
    }
}

/// The `Game.PublicEventObjective` methods not built here.
const OBJECTIVE_NOT_BUILT: &[(&str, u64)] = &[
    ("GetOwningTeam", 0x14068f200),
    ("ShowHintArrow", 0x14068fff0),
    ("GetTrackedUnits", 0x140690500),
    ("ShouldShowRequiredCount", 0x1406908b0),
    ("GetParentObjective", 0x140690990),
    ("GetLiveEventName", 0x140690aa0),
    ("GetLiveEventSummary", 0x140690c20),
    ("GetMedalPoints", 0x140690e80),
    ("GetContestedAreaOwningTeam", 0x14068e420),
    ("GetContestedAreaRatio", 0x14068e520),
    ("GetVirtualDepotItems", 0x14068e6c0),
    ("GetWarplotLocation", 0x14068e970),
];
