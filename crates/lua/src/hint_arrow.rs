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
//! A path mission's (`FUN_14056f370`), its slot's (`FUN_140571400`), a scavenger clue's (`FUN_14077d240`) and a public event's
//! or objective's (their vtables `+0x188`, `+0x1f8`; `FUN_1405f2130`) is one more, [`PlaceArrow`], at the nearest place of
//! what it is for.
//!
//! The nav point's (`FUN_1403aa1e0`) ends with the nav point and gives way to the destination's the same way.
//!
//! **PROVISIONAL**: the functions of the missions' and events' arrows are not read: they are taken to go as the quests',
//! one at a time among them, and to a `WorldLocation2` place, not to an objective's units or hex groups. A challenge's ([`crate::challenge`]) is not shown: its place is not known here.

use crate::ui_event::EventArg;
use crate::unit::Units;
use crate::world_state::NavArrow;

/// The console variable of the distance shown under the arrow.
pub const SHOW_DISTANCE: &str = "ui.showHintArrowDistance";
/// How far above the unit's feet the explorer's arrow is (`0x140b7a4e0`), and how far toward the place.
pub const ARROW_HEIGHT: f32 = 1.2;

/// What an arrow is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArrowOf {
    Quest,
    NavPoint,
    Place,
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
    of: PlaceOf,
    location: u32,
    model: NavArrow,
}

/// The arrows' numbers.
#[derive(Debug, Clone, Default)]
pub struct HintArrows {
    last: u64,
    quest: u64,
    nav_point: u64,
    place: u64,
    place_arrow: Option<PlaceArrow>,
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
            ArrowOf::Place => a.place = key,
        }
    }

    /// The arrow `key` played to its end.
    pub fn hint_arrow_ended(&self, key: u64) {
        let (quest, nav_point) = {
            let mut a = self.hint_arrows.borrow_mut();
            if key == a.place {
                a.place_arrow = None;
            }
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
        self.move_place_arrow();
        let mut views = Vec::new();
        let (quest_key, nav_key, place) = {
            let a = self.hint_arrows.borrow();
            (a.quest, a.nav_point, a.place_arrow.map(|p| (a.place, p)))
        };
        let arrow = self.quest_log.borrow().hint_arrow;
        if let Some((a, place)) = arrow.and_then(|a| Some((a, self.path_data.world_locations.get(&a.location)?))) {
            let view = HintArrowView { key: quest_key, model: a.model, target: place.position };
            views.push((view, place.radius));
        }
        let place = place.and_then(|(key, a)| Some((key, a, self.path_data.world_locations.get(&a.location)?)));
        if let Some((key, a, place)) = place {
            views.push((HintArrowView { key, model: a.model, target: place.position }, place.radius));
        }
        let world = self.world_state();
        if let Some(model) = world.nav_arrow {
            views.push((HintArrowView { key: nav_key, model, target: world.nav_point.0 }, 0.0));
        }
        let keys: Vec<u64> = views.iter().map(|(v, _)| v.key).collect();
        let told = std::mem::replace(&mut self.hint_arrows.borrow_mut().told, keys.clone());
        if told.iter().any(|k| !keys.contains(k)) {
            self.fire("HintArrowDistanceUpdate", vec![EventArg::Float(-1.0)]);
        }
        if self.hint_arrow_distance.get() {
            let [px, py, pz] = self.player_position.get();
            for (v, radius) in views.iter().filter(|(v, _)| v.model == NavArrow::Explorer) {
                let [dx, dy, dz] = [v.target[0] - px, v.target[1] - py - ARROW_HEIGHT, v.target[2] - pz];
                let left = ((dx * dx + dy * dy + dz * dz).sqrt() - radius).max(0.0);
                self.fire("HintArrowDistanceUpdate", vec![EventArg::Float(left.into())]);
            }
        }
        views.into_iter().map(|(v, _)| v).collect()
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

    /// Shows the way to `of`'s place in place of the arrow before it; whether there is one.
    pub(crate) fn show_place_arrow(&self, of: PlaceOf) -> bool {
        self.hint_arrows.borrow_mut().place_arrow = None;
        let location = self.controlled_unit().map_or(0, |_| self.place_of(of));
        self.set_place_arrow(of, location)
    }

    fn set_place_arrow(&self, of: PlaceOf, location: u32) -> bool {
        if location == 0 {
            self.hint_arrows.borrow_mut().place_arrow = None;
            return false;
        }
        let model = if self.player_at_location(location) { NavArrow::Destination } else { NavArrow::Explorer };
        self.hint_arrows.borrow_mut().place_arrow = Some(PlaceArrow { of, location, model });
        self.arrow_made(ArrowOf::Place);
        true
    }

    fn move_place_arrow(&self) {
        let arrow = self.hint_arrows.borrow().place_arrow.filter(|a| a.model == NavArrow::Explorer);
        let Some(arrow) = arrow else { return };
        let location = self.place_of(arrow.of);
        if location != arrow.location || self.player_at_location(location) {
            self.set_place_arrow(arrow.of, location);
        }
    }

    /// The `WorldLocation2` row nearest to the player of those `of` is at, 0 for none.
    fn place_of(&self, of: PlaceOf) -> u32 {
        let world = self.current_world();
        let place = match of {
            PlaceOf::Mission(mission) => self.mission_place(mission, world),
            PlaceOf::Slot(mission, slot) => return self.mission_slot_place(mission, slot, world),
            PlaceOf::Clue(mission, clue) => return self.clue_place(mission, clue, world),
            PlaceOf::Event(event) if self.in_public_event(event) => self.nearest_place(self.event_locations(world, event)),
            PlaceOf::Objective(id) if self.event_objective_active(id) => {
                self.nearest_place(self.objective_locations(world, id))
            }
            PlaceOf::Event(_) | PlaceOf::Objective(_) => None,
        };
        place.map_or(0, |(location, _)| location)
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
