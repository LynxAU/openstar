//! The colours added to the units' models as [`crate::scene`] draws them (`spec/rules/unit-highlight.md` §4): the
//! flash of a unit that damage reaches, and the pulse of one that can be used. The state and the colours are
//! [`openstar_rules::highlight`]'s; here the server's damage drives them.
//!
//! `OPENSTAR_WORLD_FLASH=<strength> [other]` holds a flash of that strength (0 to 1) on the player, in the player's
//! own colour or, with `other`, the other units', to capture it.
//!
//! [`openstar_rules::highlight`]: openstar_lua::openstar_rules::highlight

use std::collections::HashMap;

use glam::Vec3;
use openstar_lua::openstar_rules::highlight::{hit_strength, Highlight};
use openstar_lua::openstar_rules::{CombatUnit, Formulas};
use openstar_lua::{Landed, Units};

/// Whether `unit` pulses (`unit + 0x35c0`, `FUN_1404792b0`): the activation row that stands for it has its flag at
/// `+0x08`, as the spell, path and collect rows have.
fn usable(units: Option<&Units>, unit: u32) -> bool {
    units.is_some_and(|u| u.primary_activation(unit).flag(0x08))
}

/// What is added to each unit's model.
#[derive(Default)]
pub struct Highlights {
    units: HashMap<u32, Highlight>,
    /// `OPENSTAR_WORLD_FLASH`: the player's held flash, and whether it takes the other units' colour.
    held: Option<(f32, bool)>,
}

impl Highlights {
    pub fn new() -> Highlights {
        let held = std::env::var("OPENSTAR_WORLD_FLASH").ok().and_then(|s| {
            let mut words = s.split_whitespace();
            let strength = words.next().and_then(|w| w.parse::<f32>().ok());
            let other = words.next() == Some("other");
            if strength.is_none() {
                log::warn!("OPENSTAR_WORLD_FLASH={s}: expected <strength> [other]");
            }
            strength.map(|v| (v.clamp(0.0, 1.0), other))
        });
        Highlights { units: HashMap::new(), held }
    }

    /// Flash the units that damage reached (`FUN_14045e9e0`, called with the effect's delay over by `FUN_1405642c0`): the
    /// player's own unit whoever hits it, another one only when the player does. Returns how strong those on the player's
    /// own unit were, which shake the camera ([`crate::camera_shake`]).
    ///
    /// **PROVISIONAL**, not done: with it the client lays effect 0xFC over one in stealth.
    pub fn on_landed(&mut self, landed: &[Landed], units: &Units) -> Vec<f32> {
        let mut own = Vec::new();
        let Some(player) = units.player() else { return own };
        for hit in landed.iter().filter(|h| h.target == player || h.caster == player) {
            let Some(max) = units.get(hit.target).map(|u| u.max_health()) else { continue };
            let strength = hit_strength(units.formulas(), hit.raw_damage, max);
            self.units.entry(hit.target).or_default().hit(strength);
            if hit.target == player {
                own.push(strength);
            }
        }
        own
    }

    /// `dt` seconds on, `drawn` being the other units there are to draw.
    pub fn tick(&mut self, dt: f32, units: Option<&Units>, drawn: impl Iterator<Item = u32>) {
        for h in self.units.values_mut() {
            h.usable = false;
        }
        for unit in drawn {
            if usable(units, unit) {
                self.units.entry(unit).or_default().usable = true;
            }
        }
        let fallback = Formulas::default();
        let formulas = units.map_or(&fallback, |u| u.formulas());
        self.units.retain(|_, h| {
            h.advance(formulas, dt);
            h.flash > 0.0 || h.usable
        });
    }

    /// What is added to the player's figure, `player` being their unit.
    pub fn player(&self, player: Option<u32>) -> Vec3 {
        let mut h = player.and_then(|p| self.units.get(&p)).copied().unwrap_or_default();
        let mut own = true;
        if let Some((strength, other)) = self.held {
            (h.flash, own) = (strength, !other);
        }
        h.added(own).into()
    }

    /// What is added to another unit's model.
    pub fn other(&self, unit: u32) -> Vec3 {
        self.units.get(&unit).map_or(Vec3::ZERO, |h| h.added(false).into())
    }

    /// Forget every unit (a world change).
    pub fn clear(&mut self) {
        self.units.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openstar_lua::openstar_rules::unit::prop;
    use openstar_lua::openstar_rules::UnitProperties;
    use openstar_lua::UnitState;

    fn hit(caster: u32, target: u32, raw_damage: u32) -> Landed {
        Landed { caster, target, raw_damage }
    }

    fn units() -> Units {
        let units = Units::new(Formulas::default());
        let mut props = UnitProperties::zeroed();
        props.set(prop::BASE_HEALTH, 1000.0);
        for id in [1, 2] {
            units.insert(id, UnitState::with_props(props.clone()));
        }
        units.set_player(Some(1));
        units
    }

    #[test]
    fn damage_flashes_the_unit_it_reaches() {
        let units = units();
        let mut h = Highlights::default();
        assert_eq!(h.on_landed(&[hit(9, 1, 500), hit(1, 2, 500)], &units), [1.0], "the player's own");
        assert_eq!(h.player(Some(1)), Vec3::splat(0.5));
        assert_eq!(h.other(2), Vec3::new(1.0, 0.0, 0.0));
        // It fades away.
        h.tick(0.15, Some(&units), [2].into_iter());
        assert!((h.other(2).x - 0.5).abs() < 1e-5, "{}", h.other(2));
        h.tick(0.2, Some(&units), [2].into_iter());
        assert_eq!((h.player(Some(1)), h.other(2)), (Vec3::ZERO, Vec3::ZERO));
        assert!(h.units.is_empty());
    }

    #[test]
    fn others_fights_and_unknown_units_do_not_flash() {
        let units = units();
        let mut h = Highlights::default();
        h.on_landed(&[hit(9, 2, 500), hit(1, 7, 500)], &units);
        assert!(h.units.is_empty());
        h.on_landed(&[hit(1, 2, 0)], &units);
        assert!(h.other(2).x > 0.3, "no less than the row's third percentage: {}", h.other(2));
    }

    #[test]
    fn a_held_flash_stays_on_the_player() {
        let mut h = Highlights { held: Some((1.0, true)), ..Default::default() };
        h.tick(5.0, None, std::iter::empty());
        assert_eq!(h.player(None), Vec3::new(1.0, 0.0, 0.0));
        h.held = Some((1.0, false));
        assert_eq!(h.player(None), Vec3::splat(0.5));
    }
}
