//! The customization of a costume window (window `+0x920` for the [`Figure`], and what it was at `+0x1c50`, `+0x1c30`,
//! `+0x1c70`, `+0x1c88` and `+0x1c8c`): a figure being changed, how it differs from what it was, and what the change
//! costs. `spec/rules/character-customization.md` §7.

use super::{Availability, BoneLimits, CodeError, CodeReport, Customizations, Figure};

/// `Race.tbl` 13, the Chua, who have one sex.
const CHUA: u32 = 13;
/// The labels of a face (`0x140b0fb48`), whose change puts the sliders to 0 and is paid for in place of theirs
/// (`FUN_1404ff150`).
const FACE_LABELS: [u32; 3] = [1, 21, 22];
/// `GameFormula.tbl` 1175 `dataint0`: what moved sliders cost together, in credits (`FUN_1404fd530`).
pub const BONES_COST_FORMULA: u32 = 0x497;
/// `GameFormula.tbl` 1176 `dataint0`: what a change of looks costs in Service Tokens, however large.
pub const TOKEN_COST_FORMULA: u32 = 0x498;

/// Whether two values are more than 84 steps of an `f32` apart, the client's test for a slider that moved.
fn differs(now: f32, was: f32) -> bool {
    let (mut now, was) = (now.to_bits() as i32, was.to_bits() as i32);
    if now ^ was < 0 {
        now = i32::MIN.wrapping_sub(now);
    }
    now.wrapping_sub(was).wrapping_abs() > 0x54
}

/// What the sliders of `f` change of a face with these `limits`, as on the wire (`FUN_140030010`).
fn on_the_wire(tables: &Customizations, f: &Figure, limits: impl Fn(u32) -> Option<BoneLimits>) -> Vec<f32> {
    tables.wire_bones(f.race, f.sex, &tables.bone_changes(f.race, f.sex, &f.bones, limits))
}

/// What `GetAppearanceValues` says of a label.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LabelValues {
    /// The values chosen now and at first, 0 for none. The first is 0 for a figure of another race or sex too.
    pub current: u32,
    pub original: u32,
    pub changed: bool,
    pub values: Vec<u32>,
}

/// A slider as `GetBonesInfo` lists it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SliderInfo {
    pub slider_id: usize,
    /// `strName`, as its `localizedTextId`.
    pub name: u32,
    pub current: f32,
    pub original: f32,
    pub changed: bool,
}

/// An entry of `GetItemizedCustomizationCost`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cost {
    /// A label with another value.
    Label { label: u32, cost: u64 },
    /// The sliders, together.
    Bones { cost: u64 },
}

impl Cost {
    pub fn amount(self) -> u64 {
        match self {
            Cost::Label { cost, .. } | Cost::Bones { cost } => cost,
        }
    }
}

/// A race and sex `GetAvailableRaces` offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Body {
    pub race: u32,
    pub sex: u32,
    pub available: bool,
    /// The entitlement the race asks of the class, 0 for none.
    pub entitlement: u32,
    /// The label that picks the race.
    pub slider: u32,
    pub current: bool,
}

/// A figure being changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    figure: Figure,
    original: Figure,
    /// The changes to the bones it had at first, as on the wire (`+0x1c70`).
    original_bones: Vec<f32>,
    /// `Class.tbl` id (`+0x1c20`).
    class: u32,
}

impl Change {
    /// What a figure of `class` is before anything is changed (`FUN_1404f69b0`), on a face with these `limits`.
    pub fn new(
        tables: &Customizations, figure: Figure, class: u32, limits: impl Fn(u32) -> Option<BoneLimits>,
    ) -> Change {
        Change { original: figure.clone(), original_bones: on_the_wire(tables, &figure, limits), figure, class }
    }

    pub fn figure(&self) -> &Figure {
        &self.figure
    }

    /// Whether it is of the race and sex it was.
    fn same_body(&self) -> bool {
        (self.figure.race, self.figure.sex) == (self.original.race, self.original.sex)
    }

    /// The slider that picks the figure's race (`+0x1c10`).
    pub fn race_slider(&self, tables: &Customizations) -> Option<u32> {
        tables.race_slider(self.figure.race, self.figure.faction)
    }

    /// `SetLook` (`FUN_14002ec40`): [`Figure::set_look`], and for a race slider another race.
    pub fn set_look(&mut self, tables: &Customizations, available: &Availability, slider: u32, value: u32) -> bool {
        if tables.race_sliders.contains(&slider) {
            return self.set_race(tables, available, value);
        }
        self.figure.set_look(tables, slider, value)
    }

    /// The figure becomes one of `race` with its first looks and sliders, also when it is of the race already
    /// (`FUN_14002eaf0`). False, and nothing, for a race the class cannot be of or the faction has no slider for.
    fn set_race(&mut self, tables: &Customizations, available: &Availability, race: u32) -> bool {
        let faction = self.figure.faction;
        if !available.of(race, self.class).0 || tables.race_slider(race, faction).is_none() {
            return false;
        }
        // The Chua's one sex goes with them, whatever it is set to after.
        let sex = if self.figure.race == CHUA { 0 } else { self.figure.sex };
        self.figure = Figure::new(tables, race, sex, faction);
        true
    }

    /// The figure becomes one of `sex` with its first looks and sliders (`FUN_14002ebd0`).
    fn set_sex(&mut self, tables: &Customizations, sex: u32) -> bool {
        if sex > 1 {
            return false;
        }
        let race = self.figure.race;
        self.figure = Figure::new(tables, race, if race == CHUA { 0 } else { sex }, self.figure.faction);
        true
    }

    /// `SetRaceAndGender` (`FUN_1404fd050`): another race, then another sex. Whether both were taken; it does nothing for
    /// what the figure is already.
    pub fn set_body(&mut self, tables: &Customizations, available: &Availability, race: u32, sex: u32) -> bool {
        let sex = if race == CHUA { 0 } else { sex };
        (race, sex) != (self.figure.race, self.figure.sex)
            && self.set_race(tables, available, race)
            && self.set_sex(tables, sex)
    }

    /// `SetCostumeFromCostumeWindow` (`0x1404f9970`), on a window that was just given the player: take what `other` shows.
    ///
    /// The client gives a slider's `CustomizationParameter.tbl` id where its place belongs, so the sliders end up on others.
    pub fn take(&mut self, tables: &Customizations, available: &Availability, other: &Figure) {
        if (other.race, other.sex) != (self.figure.race, self.figure.sex) && self.set_race(tables, available, other.race) {
            self.set_sex(tables, other.sex);
        }
        for (label, value) in other.chosen() {
            self.figure.set_look(tables, label, value);
        }
        for &(id, value) in &other.bones {
            self.figure.set_bone(id as usize, value);
        }
    }

    pub fn set_bone(&mut self, slider: usize, value: f32) -> bool {
        self.figure.set_bone(slider, value)
    }

    /// `SetBySliderCodes` (`0x1404fb3d0`): [`Figure::set_by_slider_codes`] for the figure's own class.
    pub fn set_by_slider_codes(
        &mut self, tables: &Customizations, code: &str, available: &Availability,
    ) -> Result<CodeReport, CodeError> {
        self.figure.set_by_slider_codes(tables, code, Some(self.class), available)
    }

    /// `ResetLook(sliderId)` (`FUN_1404fad60`): the label's first value back. A race slider brings the race, the sex and all
    /// the looks back and leaves the sliders at 0.
    pub fn reset_look(&mut self, tables: &Customizations, available: &Availability, slider: u32) -> bool {
        if tables.race_sliders.contains(&slider) {
            self.reset_body(tables, available);
            self.take_first_looks(tables);
            return true;
        }
        let was = self.original.chosen.get(&slider).copied().unwrap_or(0);
        self.figure.set_look(tables, slider, was)
    }

    /// `ResetAllLooks` (`FUN_1404faf40`): the race and the sex, when they are others, and every look back.
    pub fn reset_looks(&mut self, tables: &Customizations, available: &Availability) {
        if !self.same_body() {
            self.reset_body(tables, available);
        }
        self.take_first_looks(tables);
    }

    fn reset_body(&mut self, tables: &Customizations, available: &Availability) {
        let (race, sex) = (self.original.race, self.original.sex);
        self.set_race(tables, available, race);
        self.set_sex(tables, sex);
    }

    /// `FUN_1404fee90`.
    fn take_first_looks(&mut self, tables: &Customizations) {
        for (label, value) in self.original.chosen() {
            self.figure.set_look(tables, label, value);
        }
    }

    /// `GetBoneValue(sliderId)` (`0x1404fa860`): 0 for a slider there is not.
    pub fn bone(&self, slider: usize) -> f32 {
        self.figure.bones.get(slider).map_or(0.0, |b| b.1)
    }

    /// `ResetBone(sliderId)` (`0x1404faa40`): a slider's first value back.
    pub fn reset_bone(&mut self, slider: usize) -> bool {
        self.original.bones.get(slider).is_some_and(|&(_, value)| self.figure.set_bone(slider, value))
    }

    /// `ResetAllBones` (`FUN_1404fab20`): by the sliders' places, whatever the figure is now.
    pub fn reset_bones(&mut self) {
        for i in 0..self.original.bones.len() {
            self.reset_bone(i);
        }
    }

    /// Whether a face was chosen that is not the first one (`FUN_1404ff150`).
    fn has_other_face(&self) -> bool {
        self.changed_labels().any(|(label, _)| FACE_LABELS.contains(&label))
    }

    /// The labels with another value than they had, or that the figure did not have, with their value now.
    fn changed_labels(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        let chosen = self.figure.chosen.iter().map(|(&label, &value)| (label, value));
        chosen.filter(|(label, value)| self.original.chosen.get(label) != Some(value))
    }

    /// `IsDirty` (`FUN_1404fef30`).
    pub fn is_dirty(&self) -> bool {
        let moved = |&(id, now): &(u32, f32)| {
            self.original.bones.iter().find(|b| b.0 == id).is_some_and(|&(_, was)| differs(now, was))
        };
        !self.same_body() || self.changed_labels().next().is_some() || self.figure.bones.iter().any(moved)
    }

    /// `GetAppearanceValues(sliderId)` (`FUN_1404fc390`). A label the figure does not have has no values.
    pub fn values(&self, tables: &Customizations, slider: u32) -> LabelValues {
        let (race, sex, faction) = (self.figure.race, self.figure.sex, self.figure.faction);
        let current = self.figure.chosen.get(&slider).copied().unwrap_or(0);
        let original = self.original.chosen.get(&slider).copied().filter(|_| self.same_body()).unwrap_or(0);
        let values = tables.offered(race, sex, faction).remove(&slider).unwrap_or_default().into_iter().collect();
        LabelValues { current, original, changed: self.same_body() && current != original, values }
    }

    /// `GetBonesInfo` (`FUN_1404fc930`). A slider's first value is 0 with another face, and it never counts as changed on
    /// another race or sex.
    pub fn sliders(&self, tables: &Customizations) -> Vec<SliderInfo> {
        let has_first = self.same_body() && !self.has_other_face();
        let info = |b: super::BoneOption| {
            let original = self.original.bones.get(b.slider_id).filter(|_| has_first).map_or(0.0, |b| b.1);
            let changed = self.same_body() && differs(b.value, original);
            SliderInfo { slider_id: b.slider_id, name: b.name, current: b.value, original, changed }
        };
        self.figure.bones(tables).into_iter().map(info).collect()
    }

    /// `GetItemizedCustomizationCost` (`FUN_1404fdb50`): nothing for another race or sex, which has a price of its own
    /// ([`Change::tokens`]); else each label with another value, and the sliders once, for `bones`, when they move a bone
    /// within the `limits` of the face and the face is the first one.
    pub fn costs(
        &self, tables: &Customizations, limits: impl Fn(u32) -> Option<BoneLimits>, bones: u64,
    ) -> Vec<Cost> {
        if !self.same_body() {
            return Vec::new();
        }
        let labels = self.changed_labels().map(|(label, value)| Cost::Label { label, cost: tables.cost(label, value) });
        let mut out: Vec<Cost> = labels.collect();
        if !self.has_other_face() {
            let now = on_the_wire(tables, &self.figure, limits);
            if now.iter().zip(&self.original_bones).any(|(&now, &was)| differs(now, was)) {
                out.push(Cost::Bones { cost: bones });
            }
        }
        out
    }

    /// `monTokenCost` of `GetTotalCustomizationCost` (`FUN_1404fd530`): the price of the race for another race or sex, else
    /// `looks` when the change costs any `credits`.
    pub fn tokens(&self, tables: &Customizations, credits: u64, looks: u64) -> u64 {
        match self.race_slider(tables) {
            _ if self.same_body() => if credits != 0 { looks } else { 0 },
            Some(slider) => tables.cost(slider, self.figure.race),
            None => 0,
        }
    }

    /// `GetAvailableRaces` (`FUN_1404fbbe0`): by race, the male first, those the class can be of or could with an
    /// entitlement.
    pub fn bodies(&self, tables: &Customizations, available: &Availability) -> Vec<Body> {
        let now = (self.figure.race, self.figure.sex);
        let mut out = Vec::new();
        for race in 0..super::RACES {
            let (can, entitlement) = available.of(race, self.class);
            let Some(slider) = tables.race_slider(race, self.figure.faction).filter(|_| can || entitlement != 0) else {
                continue;
            };
            let sexes = if race == CHUA { 1 } else { 2 };
            out.extend((0..sexes).map(|sex| Body {
                race, sex, available: can, entitlement, slider, current: now == (race, sex),
            }));
        }
        out
    }

    /// `bChanged` of `GetAvailableRaces`. The client looks for the figure among those listed.
    pub fn has_other_body(&self, bodies: &[Body]) -> bool {
        !self.same_body() && bodies.iter().any(|b| b.current)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{available, tables};
    use super::super::Part;
    use super::*;

    const EXILES: u32 = 167;

    fn limits(_: u32) -> Option<BoneLimits> {
        Some(BoneLimits { position: [[-0.5; 3], [0.5; 3]], rotation: [[0.25; 3], [-0.5; 3]], scale: [[0.6; 3], [1.4; 3]] })
    }

    #[test]
    fn a_slider_moved_when_it_is_more_than_84_steps_off() {
        let step = |v: f32, n: u32| f32::from_bits(v.to_bits() + n);
        assert!(!differs(step(0.5, 84), 0.5) && differs(step(0.5, 85), 0.5) && differs(0.5, step(0.5, 85)));
        assert!(!differs(-0.0, 0.0) && !differs(0.0, -0.0) && differs(-0.5, 0.5));
        assert!(!differs(f32::from_bits(0x8000_0002), f32::from_bits(2)));
    }

    #[test]
    fn changes_are_told_priced_and_taken_back() {
        let t = tables();
        let mut c = Change::new(&t, Figure::with_looks(&t, 1, 1, EXILES, [(2, 6)]), 3, limits);
        let (none, can) = (Availability::default(), available(&t));
        assert!(!c.is_dirty() && c.costs(&t, limits, 150).is_empty());
        assert!(c.set_look(&t, &none, 2, 1));
        let v = c.values(&t, 2);
        assert_eq!((v.current, v.original, v.changed), (1, 6, true));
        assert!(v.values.contains(&1) && v.values.contains(&6));
        assert_eq!(c.values(&t, 99), LabelValues::default());
        assert_eq!(c.costs(&t, limits, 150), [Cost::Label { label: 2, cost: 1500 }]);
        assert_eq!((c.tokens(&t, 1500, 10), c.tokens(&t, 0, 10)), (10, 0));
        // The sliders are one price, however many moved, and none where the face has no limits.
        assert!(c.set_bone(1, 0.5) && c.set_bone(2, -0.5));
        assert_eq!(c.costs(&t, limits, 150).last(), Some(&Cost::Bones { cost: 150 }));
        assert_eq!(c.costs(&t, |_| None, 150).len(), 1);
        let s = c.sliders(&t);
        assert_eq!((s[1].current, s[1].original, s[1].changed), (0.5, 0.0, true));
        assert!(c.is_dirty() && c.reset_look(&t, &none, 2) && c.is_dirty());
        c.reset_bones();
        assert!(!c.is_dirty());
        // Another race or sex: a price of its own, and nothing itemized.
        assert!(!c.set_body(&t, &none, 1, 0), "the class cannot be of the race");
        assert!(!c.set_body(&t, &can, 1, 1), "it is that already");
        assert!(c.set_body(&t, &can, 1, 0));
        assert!(c.is_dirty() && c.costs(&t, limits, 150).is_empty());
        assert_eq!(c.tokens(&t, 0, 10), 300);
        let bodies = c.bodies(&t, &can);
        assert_eq!(bodies.iter().map(|b| (b.race, b.sex, b.available, b.current)).collect::<Vec<_>>(),
            [(1, 0, true, true), (1, 1, true, false)]);
        assert!(c.has_other_body(&bodies));
        assert!(c.reset_look(&t, &can, 27));
        assert_eq!(c, Change::new(&t, Figure::with_looks(&t, 1, 1, EXILES, [(2, 6)]), 3, limits));
    }

    /// Another face has its sliders start at 0, and is paid for in their place.
    #[test]
    fn another_face_takes_the_sliders_place() {
        let t = tables();
        let mut first = Figure::new(&t, 1, 1, EXILES);
        first.set_bone(1, 0.25);
        let mut c = Change::new(&t, first, 3, limits);
        assert_eq!(c.sliders(&t)[1].original, 0.25);
        assert!(c.set_look(&t, &Availability::default(), 2, 6) && c.set_look(&t, &Availability::default(), 22, 3));
        assert_eq!(c.sliders(&t)[1].original, 0.0);
        c.set_bone(1, 0.5);
        assert!(c.costs(&t, limits, 150).iter().all(|cost| matches!(cost, Cost::Label { .. })));
    }

    #[test]
    fn a_figure_is_found_again_from_what_shows() {
        let t = tables();
        let figure = Figure::with_looks(&t, 1, 1, EXILES, [(2, 6), (22, 3)]);
        let shown: Vec<u32> = figure.visuals(&t).iter().map(|v| v.display).collect();
        assert_eq!(Figure::from_displays(&t, 1, 1, EXILES, &shown), figure);
        // Displays that go with no looks leave the first ones, and so does another faction's face.
        assert_eq!(Figure::from_displays(&t, 1, 1, EXILES, &[9999, 202]), Figure::new(&t, 1, 1, EXILES));
        // The most of the rows decide: the skin's one for 1 against the hair's and the face's for 6.
        assert_eq!(Figure::from_displays(&t, 1, 1, EXILES, &[100, 201, 302]).chosen()[0], (2, 6));
        // And the sliders from the bones' changes.
        let mut moved = figure.clone();
        moved.set_bone(1, 0.75);
        moved.set_bone(3, -0.5);
        let bones = t.wire_bones(1, 1, &t.bone_changes(1, 1, moved.sliders(), limits));
        let back = t.sliders_from_wire(1, 1, &bones, limits);
        assert_eq!(back.len(), moved.sliders().len());
        for (a, b) in back.iter().zip(moved.sliders()) {
            assert!(a.0 == b.0 && (a.1 - b.1).abs() < 1e-4, "{a:?} {b:?}");
        }
    }

    /// A slider comes back by its first part alone, towards the limit on the change's side.
    #[test]
    fn a_slider_is_read_back_by_the_side_of_its_change() {
        let l = limits(0).unwrap();
        let back = |part, change| l.slider(part, change);
        assert!((back(Part::Scale(0), 0.2) - 0.5).abs() < 1e-6 && (back(Part::Scale(0), -0.2) + 0.5).abs() < 1e-6);
        // This turn's lower limit is above none and its upper one below.
        assert_eq!([back(Part::Rotation(1), 0.125), back(Part::Rotation(1), -0.25)], [-0.5, 0.5]);
        assert_eq!([back(Part::Position(2), 0.25), back(Part::Position(2), 0.0)], [0.5, 0.0]);
        let flat = BoneLimits { scale: [[1.0; 3]; 2], ..l };
        assert_eq!([flat.slider(Part::Scale(0), 0.3), flat.slider(Part::Scale(0), -0.3)], [0.0, 0.0]);
    }

    #[test]
    fn a_race_begins_anew_and_a_slider_goes_back_by_itself() {
        let t = tables();
        let can = available(&t);
        let mut first = Figure::with_looks(&t, 1, 1, EXILES, [(2, 6)]);
        first.set_bone(1, 0.25);
        let mut c = Change::new(&t, first.clone(), 3, limits);
        c.set_bone(1, 0.5);
        assert_eq!([c.bone(1), c.bone(99)], [0.5, 0.0]);
        assert!(c.reset_bone(1) && !c.reset_bone(99) && !c.is_dirty());
        // By its slider the race it is already starts over too, and taking it back leaves the sliders at 0.
        assert!(c.set_look(&t, &can, 27, 1));
        assert_eq!(c.figure(), &Figure::new(&t, 1, 1, EXILES));
        assert!(c.reset_look(&t, &can, 27));
        assert_eq!((c.figure().chosen(), c.bone(1)), (first.chosen(), 0.0));
        assert!(!c.set_look(&t, &can, 27, 9), "no such race");
        // Another window's: its looks, and its sliders by their ids for their places (12, 13, 15 and 19 of four).
        let mut other = Change::new(&t, Figure::new(&t, 1, 1, EXILES), 3, limits);
        other.take(&t, &can, &first);
        assert_eq!((other.figure().chosen(), other.bone(1)), (first.chosen(), 0.0));
    }
}
