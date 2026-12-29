//! What spells do to a unit that the UI hears of: another name (`UnitNameChanged`), an overloaded shield
//! (`ShieldsOverloaded`, `Unit:IsShieldOverloaded`) and a death in pieces (`UnitGibbed`).
//!
//! **Effects a unit wears** (`spec/rules/spell-effects.md` §2.2): while an effect of type 82 (`ChangeDisplayName`,
//! `FUN_1405d9db0`: the text `dataBits00`) or 99 (`MimicDisplayName`, `FUN_1405d9f80`: the name of the cast's target on
//! its caster) is on a unit its name is another, and it has its own back when the effect goes. `FUN_14045b030` sets the
//! name and fires `UnitNameChanged(unit, strName)` for a unit that had one. An effect of type 64 (`ShieldOverload`,
//! `FUN_1405da570`) sets `unit + 0x1604` and fires `ShieldsOverloaded(unit, bOverloaded)`, as its end does. An effect
//! works from its delay on.
//!
//! **Gibs** (`FUN_1405d79f0`, `spec/rules/creature-presentation.md` §5.2): a critical hit that kills, for more than
//! `GameFormula` 0x1e7 `datafloat0` of the unit's health, tears it apart when `FinishingMoveDeathVisual.tbl` has a row for
//! its size, what it is made of and the damage. The nameplates hide a unit's plate at once for `UnitGibbed(unit)`.
//!
//! **PROVISIONAL**: of two names worn at once the one that came last shows; the row's `movementStateFlags` are not
//! looked at (every row has all four); the pieces are not drawn; the size is the unit's hit radius as the host said
//! last, which is the same product, and a unit without one counts as 1 m.

use std::collections::BTreeMap;

use openstar_rules::death::is_mortal;
use openstar_rules::CombatUnit;
use openstar_wire::DamageDescription;

use crate::ui_event::EventArg;
use crate::unit::Units;

/// `Creature2.uiFlags` 0x1000: not torn apart.
const UI_FLAG_NO_GIB: u32 = 0x1000;
/// `GameFormula` 0x1e7 `datafloat0`: the part of the health a hit must take.
const GIB_FORMULA: u32 = 0x1e7;
const GIB_PART: f32 = 0.05;
/// `DamageDescription.combat_result` 1: critical.
const CRITICAL: u8 = 1;
const KIND_NON_PLAYER: u32 = 0;
const KIND_PLAYER: u32 = 20;

/// A `FinishingMoveDeathVisual.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GibRow {
    /// `damageTypeFlags`, a bit per damage type.
    pub damage_types: u32,
    /// `creature2MinSize` and `creature2MaxSize`.
    pub size: (u32, u32),
    /// `creatureMaterialEnum`.
    pub material: u32,
}

/// What a worn effect does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WornEffect {
    /// Type 64.
    ShieldOverload,
    /// Type 82, with the text.
    Name(String),
    /// Type 99.
    MimicName,
}

/// An effect on a unit, and from when it works.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Worn {
    unit: u32,
    effect: u32,
    instance: u32,
    /// Whose name a mimic takes.
    target: u32,
    from: u32,
}

/// What the worn effects did.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct WornState {
    /// Those on units, in the order they came.
    worn: Vec<Worn>,
    /// The names the renamed units had.
    names: BTreeMap<u32, String>,
    /// The units whose shield is overloaded (`unit + 0x1604`).
    overloaded: Vec<u32>,
}

impl Units {
    /// Whether the unit's shield is overloaded (`unit + 0x1604`).
    pub fn shield_overloaded(&self, unit: u32) -> bool {
        self.extras.worn.borrow().overloaded.contains(&unit)
    }

    /// After a message about casts: which effects of [`WornEffect`]s the units have now.
    pub(crate) fn note_worn_effects(&self) {
        let table = &self.extras.tables.worn_effects;
        if table.is_empty() {
            return;
        }
        let mut now: Vec<Worn> = Vec::new();
        for cast in self.casts.borrow().values() {
            for t in &cast.targets {
                for e in t.effects.iter().filter(|e| table.contains_key(&e.effect_id)) {
                    let from = e.started_ms.wrapping_add(e.delay_ms);
                    now.push(Worn { unit: t.unit, effect: e.effect_id, instance: e.instance_id, target: cast.target, from });
                }
            }
        }
        {
            let mut state = self.extras.worn.borrow_mut();
            if now.is_empty() && state.worn.is_empty() {
                return;
            }
            state.worn.retain(|w| now.contains(w));
            now.retain(|w| !state.worn.contains(w));
            now.sort_by_key(|w| w.from);
            state.worn.extend(now);
        }
        self.show_worn_effects();
    }

    /// Makes the names and shields what the effects that work now have them be.
    pub(crate) fn show_worn_effects(&self) {
        let clock = self.clock();
        let (names, overloaded) = {
            let state = self.extras.worn.borrow();
            if state.worn.is_empty() && state.names.is_empty() && state.overloaded.is_empty() {
                return;
            }
            let (mut names, mut overloaded) = (BTreeMap::new(), Vec::new());
            for w in state.worn.iter().filter(|w| clock.wrapping_sub(w.from) as i32 >= 0) {
                match &self.extras.tables.worn_effects[&w.effect] {
                    WornEffect::ShieldOverload if !overloaded.contains(&w.unit) => overloaded.push(w.unit),
                    WornEffect::ShieldOverload => {}
                    WornEffect::Name(name) => {
                        names.insert(w.unit, name.clone());
                    }
                    WornEffect::MimicName => {
                        let name = state.names.get(&w.target).cloned().or_else(|| Some(self.get(w.target)?.name.clone()));
                        names.extend(name.map(|n| (w.unit, n)));
                    }
                }
            }
            (names, overloaded)
        };
        let before = std::mem::replace(&mut self.extras.worn.borrow_mut().overloaded, overloaded.clone());
        before.iter().filter(|u| !overloaded.contains(u)).for_each(|&u| self.tell_overload(u, false));
        overloaded.iter().filter(|u| !before.contains(u)).for_each(|&u| self.tell_overload(u, true));

        let own = std::mem::take(&mut self.extras.worn.borrow_mut().names);
        let mut kept = BTreeMap::new();
        for (&unit, name) in &names {
            let Some(had) = self.get(unit).map(|u| u.name.clone()) else { continue };
            kept.insert(unit, own.get(&unit).cloned().unwrap_or(had));
            self.rename(unit, name);
        }
        for (unit, name) in own.iter().filter(|(unit, _)| !names.contains_key(unit)) {
            self.rename(*unit, name);
        }
        self.extras.worn.borrow_mut().names = kept;
    }

    fn tell_overload(&self, unit: u32, on: bool) {
        if self.get(unit).is_some() {
            self.fire("ShieldsOverloaded", vec![EventArg::Unit(unit), EventArg::Bool(on)]);
        }
    }

    /// `FUN_14045b030`: another name for a unit; the same one tells nobody, nor does a unit's first.
    pub(crate) fn rename(&self, unit: u32, name: &str) {
        let mut had = String::new();
        let known = self.update(unit, |u| had = std::mem::replace(&mut u.name, name.to_owned()));
        if known && had != name && !had.is_empty() {
            self.fire("UnitNameChanged", vec![EventArg::Unit(unit), EventArg::Str(name.to_owned())]);
        }
    }

    /// Damage that came from `caster` to `target`: `UnitGibbed` when it tears the target apart (module docs).
    pub(crate) fn note_gib(&self, caster: u32, target: u32, damage: &DamageDescription) {
        if !damage.killed_target || damage.combat_result != CRITICAL {
            return;
        }
        let gibbed = {
            let (Some(by), Some(unit)) = (self.get(caster), self.get(target)) else { return };
            let alike = by.kind == unit.kind && matches!(unit.kind, KIND_NON_PLAYER | KIND_PLAYER);
            let part = damage.adjusted_damage as f32 / unit.max_health() as f32;
            let size = self.hit_radii.borrow().get(&target).map_or(1, |r| *r as u32);
            let tables = &self.extras.tables;
            let material = tables.creature_materials.get(&unit.creature_id).copied().unwrap_or(0);
            unit.ui_flags & UI_FLAG_NO_GIB == 0
                && is_mortal(unit.kind)
                && !alike
                && self.formulas().float(GIB_FORMULA, 0, GIB_PART) < part
                && tables.gibs.iter().any(|g| {
                    (g.size.0..=g.size.1).contains(&size)
                        && g.damage_types >> damage.damage_type.min(31) & 1 != 0
                        && g.material == material
                })
        };
        if gibbed {
            self.fire("UnitGibbed", vec![EventArg::Unit(target)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cast::{Cast, CastEffect, CastTarget};
    use crate::ui_event::UiEvent;
    use crate::unit::UnitState;
    use crate::unit_extras::UnitExtraTables;
    use openstar_rules::unit::prop;
    use openstar_rules::{Formulas, UnitProperties};
    use std::collections::HashMap;

    const FOE: u32 = 9;
    const ME: u32 = 7;

    fn store() -> Units {
        let worn = [
            (1, WornEffect::Name("Freed Scientist".into())),
            (2, WornEffect::ShieldOverload),
            (3, WornEffect::MimicName),
        ];
        let u = Units::new(Formulas::from_rows([])).with_unit_extras(UnitExtraTables {
            worn_effects: HashMap::from(worn),
            gibs: vec![GibRow { damage_types: 1, size: (1, 10), material: 3 }],
            creature_materials: HashMap::from([(50, 3)]),
            ..Default::default()
        });
        let mut props = UnitProperties::zeroed();
        props.set(prop::BASE_HEALTH, 1000.0);
        let foe = UnitState { kind: 0, creature_id: 50, name: "Scientist".into(), props, ..UnitState::default() };
        u.insert(FOE, foe);
        u.insert(ME, UnitState { kind: 20, name: "Deadeye".into(), ..UnitState::default() });
        u.set_player(Some(ME));
        u.drain_ui_events();
        u
    }

    fn cast(u: &Units, unit: u32, effect_id: u32, delay_ms: u32) {
        let effect = CastEffect { effect_id, instance_id: 5, delay_ms, duration_ms: 0, started_ms: u.clock(), end_ms: 0 };
        let target = CastTarget {
            unit, effects: vec![effect], flags: 0, stacks: 0, hit_kind: 0, effect_end_ms: 0, started_ms: 0, buff: None,
        };
        let cast = Cast { targets: vec![target], target: FOE, ..u.new_cast() };
        u.casts.borrow_mut().insert(1, cast);
        u.note_worn_effects();
    }

    fn renamed(unit: u32, name: &str) -> UiEvent {
        UiEvent::new("UnitNameChanged", vec![EventArg::Unit(unit), EventArg::Str(name.into())])
    }

    #[test]
    fn a_name_lasts_as_long_as_its_effect() {
        let u = store();
        cast(&u, FOE, 1, 0);
        assert_eq!(u.drain_ui_events(), [renamed(FOE, "Freed Scientist")]);
        assert_eq!(u.get(FOE).unwrap().name, "Freed Scientist");
        u.note_worn_effects();
        assert!(u.drain_ui_events().is_empty());
        u.casts.borrow_mut().clear();
        u.note_worn_effects();
        assert_eq!(u.drain_ui_events(), [renamed(FOE, "Scientist")]);
    }

    #[test]
    fn a_name_waits_for_its_delay_and_a_mimic_takes_the_targets() {
        let u = store();
        cast(&u, ME, 3, 200);
        assert!(u.drain_ui_events().is_empty());
        u.set_clock(200);
        assert_eq!(u.drain_ui_events(), [renamed(ME, "Scientist")]);
    }

    #[test]
    fn an_overload_is_told_as_it_comes_and_goes() {
        let u = store();
        let told = |on| UiEvent::new("ShieldsOverloaded", vec![EventArg::Unit(FOE), EventArg::Bool(on)]);
        cast(&u, FOE, 2, 0);
        assert_eq!(u.drain_ui_events(), [told(true)]);
        assert!(u.shield_overloaded(FOE));
        u.casts.borrow_mut().clear();
        u.note_worn_effects();
        assert_eq!(u.drain_ui_events(), [told(false)]);
        assert!(!u.shield_overloaded(FOE));
    }

    #[test]
    fn only_a_critical_killing_blow_of_some_weight_gibs() {
        let u = store();
        let blow = DamageDescription { killed_target: true, combat_result: 1, adjusted_damage: 51, ..Default::default() };
        let gibs = |caster, damage: &DamageDescription| {
            u.note_gib(caster, FOE, damage);
            !u.drain_ui_events().is_empty()
        };
        assert!(gibs(ME, &blow));
        assert!(!gibs(FOE, &blow), "a creature does not tear another apart");
        assert!(!gibs(ME, &DamageDescription { adjusted_damage: 50, ..blow.clone() }));
        assert!(!gibs(ME, &DamageDescription { combat_result: 2, ..blow.clone() }));
        assert!(!gibs(ME, &DamageDescription { killed_target: false, ..blow.clone() }));
        assert!(!gibs(ME, &DamageDescription { damage_type: 1, ..blow.clone() }), "no row for tech damage here");
        u.update(FOE, |f| f.ui_flags = UI_FLAG_NO_GIB);
        assert!(!gibs(ME, &blow));
    }
}
