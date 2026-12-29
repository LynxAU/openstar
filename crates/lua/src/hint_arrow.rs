//! The hint arrows (the effect manager `DAT_140c65920`): the arrow beside the player that points the way to a quest's
//! next place or the nav point, and the one that shows the player is there. The quest's is made by
//! `Quest:ShowHintArrow` and the Interact key ([`Units::show_quest_hint_arrow`]), the nav point's by
//! `GameLib.ShowNavPointHintArrow`.
//!
//! **The explorer's arrow** (`FUN_140486dc0`) plays its model's stand (150) once, which is how long it lasts, and is put in
//! front of the controlled unit every frame (`FUN_140486340`): 1.2 m above where the unit stands and a metre toward the
//! place, its +Z toward it. While `ui.showHintArrowDistance` is on (it is by default) each frame fires
//! `HintArrowDistanceUpdate` with how far the place's edge is, and the arrow's end the same with -1.
//!
//! **The destination's arrow** (`FUN_140486f10`) is put where the controlled unit stands and plays its stand there once.
//!
//! **Each frame** (`FUN_140487270`) the arrow's owner is asked first. A quest's (`FUN_140553da0` for an objective,
//! `FUN_140553fd0` for its turn-in): an objective that is done or no longer open, or a quest that is not Achieved any
//! more, ends it; a place that is another now gets an arrow of its own; and a player who arrived gets the destination's
//! arrow in its place, which asks nothing. An arrow that is ended before its time plays its death (165).
//!
//! **A unit's** (`FUN_14047ea60`, [`Units::show_unit_hint_arrow`]) points to the unit as the explorer's does: with that model
//! from more than 8 m away, else with the destination's. Each unit has one of its own (`unit + 0x3798`), which another for
//! the same unit replaces and the unit's death or end takes away. **PROVISIONAL**: the arrow is always the first model for
//! a unit `FUN_14047ee80` says something of, which was not read, nor what each asks its owner per frame
//! (`FUN_14047ebd0`, `FUN_14047ee40`): here they follow the unit until they have played.
//!
//! The nav point's (`FUN_1403aa1e0`) ends with the nav point and gives way to the destination's the same way.
//!
//! **The places' arrows** ([`PlaceArrow`]) are those of a path mission (`FUN_14056f370`), its slot (`FUN_140571400`), a
//! scavenger clue (`FUN_14077d240`), a public event (`FUN_1405f4290`) and its objective (vtable `+0x1f8`, `0x1405f1b60`).
//! An arrow has a kind and an id (`+0x38`, `+0x3c`) and takes the place of the one with the same alone, so there can be
//! several: 0 and the mission's for a mission and its slots, 0 and the hunt's row for a clue, 4 and the event's. One asked
//! for without a place leaves the one before be. A mission of the node engine's has the explorer's arrow even where it leads,
//! and placing a node ends every arrow of kind 0 (`FUN_14056fbe0`). An objective's (`FUN_1405f2130`) stays while the
//! objective has no place. An event with one of its units (`FUN_1405f48b0`) nearer than its places, or with no place, shows
//! the unit's own arrow in place of its last.
//!
//! **PROVISIONAL**:
//! - what a mission's, a slot's, a clue's and an event's arrow asks each frame (`FUN_14056f850`, `FUN_140571790`,
//!   `FUN_14077d440`, `FUN_1405f4a80`) and how an objective's begins (`0x1405f1b60`) are not read: they are taken to go as
//!   the quests';
//! - a node's arrow has one of five colours (`FUN_14077cf00`, not read) and is always blue here;
//! - which of an event's units is nearest is measured as its places are, less their radius, from the player;
//! - an objective leads also to what its vtable `+0x138` lists, which is not done.
//!
//! A challenge's ([`crate::challenge`]) is not shown: its place is not known here.

use crate::ui_event::EventArg;
use crate::unit::Units;
use crate::world_state::NavArrow;

/// The console variable of the distance shown under the arrow.
pub const SHOW_DISTANCE: &str = "ui.showHintArrowDistance";
/// How far above the unit's feet the explorer's arrow is (`0x140b7a4e0`), and how far toward the place.
pub const ARROW_HEIGHT: f32 = 1.2;

/// The kinds of the paths' and the public events' arrows.
const MISSION_ARROW: u32 = 0;
const EVENT_ARROW: u32 = 4;

/// What an arrow is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArrowOf {
    Quest,
    NavPoint,
}

/// What the arrow to a mission's or event's place is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlaceOf {
    Mission(u32),
    /// A mission's slot, from 0: a study's or survey's entry, a mayor's or a sheriff's.
    Slot(u32, u32),
    /// The clue of a hunt, from 0.
    Clue(u32, u32),
    Event(u32),
    Objective(u32),
}

/// That arrow, with the `WorldLocation2` row it leads to.
#[derive(Debug, Clone, Copy)]
struct PlaceArrow {
    key: u64,
    /// Its kind and id (module docs).
    tag: (u32, u32),
    of: PlaceOf,
    location: u32,
    model: NavArrow,
}
/// How far from the player (squared, on the ground) a unit's arrow changes its model.
const UNIT_ARROW_NEAR: f32 = 64.0;

/// The arrows' numbers.
#[derive(Debug, Clone, Default)]
pub struct HintArrows {
    last: u64,
    quest: u64,
    nav_point: u64,
    places: Vec<PlaceArrow>,
    /// Each unit's: the unit, its number and its model.
    units: Vec<(u32, u64, NavArrow)>,
    /// The ones the host was told of last.
    told: Vec<u64>,
}

/// An arrow to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HintArrowView {
    /// Another one for each arrow made.
    pub key: u64,
    pub model: NavArrow,
    /// Where it points to.
    pub target: [f32; 3],
}

impl Units {
    /// Numbers a new arrow.
    pub(crate) fn arrow_made(&self, of: ArrowOf) {
        let mut a = self.hint_arrows.borrow_mut();
        a.last += 1;
        let key = a.last;
        match of {
            ArrowOf::Quest => a.quest = key,
            ArrowOf::NavPoint => a.nav_point = key,
        }
    }

    /// The arrow `key` played to its end.
    pub fn hint_arrow_ended(&self, key: u64) {
        let (quest, nav_point) = {
            let mut a = self.hint_arrows.borrow_mut();
            a.places.retain(|p| p.key != key);
            a.units.retain(|u| u.1 != key);
            (a.quest, a.nav_point)
        };
        if key == quest {
            self.quest_log.borrow_mut().hint_arrow = None;
        }
        if key == nav_point {
            self.world.borrow_mut().nav_arrow = None;
        }
    }

    /// Moves the arrows on by a frame (module docs) and says which to draw; one that is left out has ended.
    pub fn hint_arrow_views(&self) -> Vec<HintArrowView> {
        self.move_quest_arrow();
        self.move_nav_arrow();
        self.move_place_arrows();
        let mut views = Vec::new();
        let (quest_key, nav_key, places) = {
            let a = self.hint_arrows.borrow();
            (a.quest, a.nav_point, a.places.clone())
        };
        let arrow = self.quest_log.borrow().hint_arrow;
        if let Some((a, place)) = arrow.and_then(|a| Some((a, self.path_data.world_locations.get(&a.location)?))) {
            let view = HintArrowView { key: quest_key, model: a.model, target: place.position };
            views.push((view, place.radius));
        }
        for a in places {
            if let Some(place) = self.path_data.world_locations.get(&a.location) {
                views.push((HintArrowView { key: a.key, model: a.model, target: place.position }, place.radius));
            }
        }
        let world = self.world_state();
        if let Some(model) = world.nav_arrow {
            views.push((HintArrowView { key: nav_key, model, target: world.nav_point.0 }, 0.0));
        }
        let alive = |unit: u32| self.get(unit).filter(|u| !u.dead).and_then(|_| self.unit_position(unit));
        self.hint_arrows.borrow_mut().units.retain(|&(unit, key, model)| {
            let at = alive(unit);
            views.extend(at.map(|target| (HintArrowView { key, model, target }, 0.0)));
            at.is_some()
        });
        let keys: Vec<u64> = views.iter().map(|(v, _)| v.key).collect();
        let told = std::mem::replace(&mut self.hint_arrows.borrow_mut().told, keys.clone());
        if told.iter().any(|k| !keys.contains(k)) {
            self.fire("HintArrowDistanceUpdate", vec![EventArg::Float(-1.0)]);
        }
        if self.hint_arrow_distance.get() {
            let [px, py, pz] = self.player_position.get();
            for (v, radius) in views.iter().filter(|(v, _)| v.model != NavArrow::Destination) {
                let [dx, dy, dz] = [v.target[0] - px, v.target[1] - py - ARROW_HEIGHT, v.target[2] - pz];
                let left = ((dx * dx + dy * dy + dz * dz).sqrt() - radius).max(0.0);
                self.fire("HintArrowDistanceUpdate", vec![EventArg::Float(left.into())]);
            }
        }
        views.into_iter().map(|(v, _)| v).collect()
    }

    /// `Unit:ShowHintArrow` (`FUN_14047ea60`, module docs); nothing without a player.
    pub(crate) fn show_unit_hint_arrow(&self, unit: u32) {
        let Some(at) = self.player().and_then(|_| self.unit_position(unit)) else { return };
        let here = self.player_position.get();
        let far = (at[0] - here[0]).powi(2) + (at[2] - here[2]).powi(2) > UNIT_ARROW_NEAR;
        let mut a = self.hint_arrows.borrow_mut();
        a.last += 1;
        let key = a.last;
        a.units.retain(|u| u.0 != unit);
        a.units.push((unit, key, if far { NavArrow::Explorer } else { NavArrow::NearUnit }));
    }

    pub(crate) fn clear_unit_hint_arrows(&self) {
        self.hint_arrows.borrow_mut().units.clear();
    }

    /// `FUN_140553da0`, `FUN_140553fd0`.
    fn move_quest_arrow(&self) {
        let Some(arrow) = self.quest_log.borrow().hint_arrow.filter(|a| a.model == NavArrow::Explorer) else { return };
        let location = match arrow.objective {
            _ if !self.quest_active(arrow.quest) => 0,
            Some(idx) => self.quest_objective_location(arrow.quest, idx).unwrap_or(0),
            None if self.quest_state(arrow.quest) == 2 => self.quest_location(arrow.quest),
            None => 0,
        };
        let next = if location == 0 {
            None
        } else if location != arrow.location {
            Some(crate::quest_log::QuestArrow { location, ..arrow })
        } else if self.player_at_location(location) {
            Some(crate::quest_log::QuestArrow { model: NavArrow::Destination, ..arrow })
        } else {
            return;
        };
        self.quest_log.borrow_mut().hint_arrow = next;
        self.arrow_made(ArrowOf::Quest);
    }

    /// Shows the way to `of`'s place, in place of the arrow with the same kind and id; whether there is one.
    pub(crate) fn show_place_arrow(&self, of: PlaceOf) -> bool {
        if let PlaceOf::Event(event) = of {
            if let Some(unit) = self.controlled_unit().and_then(|_| self.nearer_event_unit(event)) {
                let tag = self.arrow_tag(of);
                self.hint_arrows.borrow_mut().places.retain(|p| p.tag != tag);
                self.show_unit_hint_arrow(unit);
                return true;
            }
        }
        let location = self.controlled_unit().map_or(0, |_| self.place_of(of));
        if location == 0 {
            return false;
        }
        let there = self.player_at_location(location) && !self.of_node_mission(of);
        self.make_place_arrow(of, location, if there { NavArrow::Destination } else { NavArrow::Explorer });
        true
    }

    /// `FUN_1405f4290`: the event's unit nearest to the player, if it has none of its places nearer.
    fn nearer_event_unit(&self, event: u32) -> Option<u32> {
        let from = self.player_position.get();
        let far = |at: [f32; 3]| (0..3).map(|i| (at[i] - from[i]).powi(2)).sum::<f32>();
        let units = self.marked_units(event, false).into_iter().filter(|&u| self.get(u).is_some_and(|u| !u.dead));
        let near = units.filter_map(|u| Some((u, far(self.unit_position(u)?)))).min_by(|a, b| a.1.total_cmp(&b.1));
        let place = self.path_data.world_locations.get(&self.place_of(PlaceOf::Event(event)));
        near.filter(|&(_, d)| place.is_none_or(|p| d < far(p.position) - p.radius * p.radius)).map(|(u, _)| u)
    }

    fn make_place_arrow(&self, of: PlaceOf, location: u32, model: NavArrow) {
        let tag = self.arrow_tag(of);
        let mut a = self.hint_arrows.borrow_mut();
        a.last += 1;
        let arrow = PlaceArrow { key: a.last, tag, of, location, model };
        a.places.retain(|p| p.tag != tag);
        a.places.push(arrow);
    }

    fn arrow_tag(&self, of: PlaceOf) -> (u32, u32) {
        /// An objective keeps its arrow itself (`objective + 0x90`); this is a kind the client does not have.
        const OBJECTIVE: u32 = u32::MAX;
        match of {
            PlaceOf::Mission(mission) | PlaceOf::Slot(mission, _) => (MISSION_ARROW, mission),
            PlaceOf::Clue(mission, _) => (MISSION_ARROW, self.path_data.mission(mission).map_or(0, |r| r.object_id)),
            PlaceOf::Event(event) => (EVENT_ARROW, event),
            PlaceOf::Objective(objective) => (OBJECTIVE, objective),
        }
    }

    fn of_node_mission(&self, of: PlaceOf) -> bool {
        let PlaceOf::Mission(mission) = of else { return false };
        self.path_data.mission(mission).is_some_and(|r| crate::path_episode::is_node_mission(r.mission_type))
    }

    /// Ends the arrows of the path missions (`FUN_14056fbe0`).
    pub(crate) fn end_mission_arrows(&self) {
        self.hint_arrows.borrow_mut().places.retain(|p| p.tag.0 != MISSION_ARROW);
    }

    fn move_place_arrows(&self) {
        let arrows = self.hint_arrows.borrow().places.clone();
        for arrow in arrows.into_iter().filter(|a| a.model == NavArrow::Explorer) {
            let location = self.place_of(arrow.of);
            if location == 0 {
                if !matches!(arrow.of, PlaceOf::Objective(_)) {
                    self.hint_arrows.borrow_mut().places.retain(|p| p.key != arrow.key);
                }
            } else if location != arrow.location {
                self.make_place_arrow(arrow.of, location, NavArrow::Explorer);
            } else if self.player_at_location(location) && !self.of_node_mission(arrow.of) {
                self.make_place_arrow(arrow.of, location, NavArrow::Destination);
            }
        }
    }

    /// The `WorldLocation2` row nearest to the player of those `of` is at, 0 for none.
    fn place_of(&self, of: PlaceOf) -> u32 {
        let world = self.current_world();
        match of {
            PlaceOf::Mission(mission) => self.mission_place(mission, world).map_or(0, |(location, _)| location),
            PlaceOf::Slot(mission, slot) => self.mission_slot_place(mission, slot, world),
            PlaceOf::Clue(mission, clue) => self.clue_place(mission, clue),
            // For an event the player is not in too, which has its row's.
            PlaceOf::Event(event) => self.nearest_location(world, &self.event_locations(world, event)),
            PlaceOf::Objective(id) => self.nearest_location(world, &self.objective_locations(world, id)),
        }
    }

    fn move_nav_arrow(&self) {
        let world = self.world_state();
        if world.nav_arrow.is_none() {
            return;
        }
        if !world.nav_point_set {
            self.world.borrow_mut().nav_arrow = None;
        } else if world.nav_arrow == Some(NavArrow::Explorer) && self.at_nav_point() {
            self.world.borrow_mut().nav_arrow = Some(NavArrow::Destination);
            self.arrow_made(ArrowOf::NavPoint);
        }
    }
}
