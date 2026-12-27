//! The numbers of damage and healing on their way to a unit (`spec/rules/spell-effects.md` §3.2).
//!
//! A damage or heal effect that comes with its target (0x07F4, 0x0818) shows only once its spell reaches the unit: the
//! client works out how long that takes (`FUN_1405d77a0`) and holds the unit's flash, the floating number and the
//! combat-log entry for it on one timer each (`FUN_1405642c0`, `FUN_140563930`, `FUN_140563a00`). The unit's health does
//! not wait: it is a message of its own. What a 0x07F8 tick and a reflected 0x07F6 bring shows at once.
//!
//! The wait is the server's own (`SpellEffectInfo.delay_ms`) and what the host adds, which knows where the units stand and
//! how the caster is animated ([`Units::time_hits`]): the missile's way for an effect whose row says so
//! ([`Hit::by_missile`]), the `Hit` event of the caster's animation for any other. A host that does not say it times them
//! ([`Units::host_times_hits`]) has the server's delay only.

use openstar_wire::DamageDescription;

use crate::unit::Units;

/// One effect's damage or healing on its way to a unit.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub casting_id: u32,
    pub spell4_id: u32,
    pub effect_id: u32,
    pub caster: u32,
    pub target: u32,
    /// `SpellEffectInfo.delay_ms`.
    pub delay_ms: u32,
    /// `Spell4Effects.flags & 1`: it waits for the spell's missile, not for the caster's animation.
    pub by_missile: bool,
    pub(crate) effect_type: u32,
    pub(crate) periodic: bool,
    /// Whether its number is shown, which the handlers settle as the message comes (`0x1405d7c0c`, `0x1405d843e`).
    pub(crate) involved: bool,
    pub(crate) damage: DamageDescription,
}

impl Hit {
    /// A hit of cast `casting_id` with no numbers, for the hosts' tests.
    pub fn on_its_way(casting_id: u32, spell4_id: u32, (caster, target): (u32, u32), by_missile: bool) -> Hit {
        Hit {
            casting_id, spell4_id, effect_id: 0, caster, target, delay_ms: 0, by_missile, effect_type: 8, periodic: false,
            involved: false, damage: DamageDescription::default(),
        }
    }
}

/// Damage that reached a unit, for its flash (`FUN_14045e9e0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landed {
    pub caster: u32,
    pub target: u32,
    /// `DamageDescription.raw_damage`: what the flash's strength goes by.
    pub raw_damage: u32,
}

#[derive(Debug, Default)]
pub(crate) struct Hits {
    host_times: bool,
    /// Those the host has not timed yet.
    fresh: Vec<Hit>,
    /// The others, with the clock each lands at.
    waiting: Vec<(u32, Hit)>,
    landed: Vec<Landed>,
}

impl Hits {
    pub(crate) fn clear(&mut self) {
        *self = Hits { host_times: self.host_times, ..Hits::default() };
    }
}

impl Units {
    /// The host says how long each hit takes ([`Units::time_hits`]) and shows the flashes ([`Units::drain_landed`]).
    pub fn host_times_hits(&self) {
        self.hits.borrow_mut().host_times = true;
    }

    /// Times the hits of the message just applied: each lands `wait_ms` after its own delay, at once when both are 0.
    pub fn time_hits(&self, mut wait_ms: impl FnMut(&Hit) -> u32) {
        let fresh = std::mem::take(&mut self.hits.borrow_mut().fresh);
        for hit in fresh {
            let ms = wait_ms(&hit);
            self.schedule_hit(hit, ms);
        }
    }

    /// The damage that reached a unit since the last call.
    pub fn drain_landed(&self) -> Vec<Landed> {
        std::mem::take(&mut self.hits.borrow_mut().landed)
    }

    /// `hit` came with its target.
    pub(crate) fn hit_comes(&self, hit: Hit) {
        if self.hits.borrow().host_times {
            self.hits.borrow_mut().fresh.push(hit);
        } else {
            self.schedule_hit(hit, 0);
        }
    }

    fn schedule_hit(&self, hit: Hit, wait_ms: u32) {
        let ms = hit.delay_ms.saturating_add(wait_ms);
        if ms == 0 {
            self.hit_lands(&hit);
        } else {
            log::debug!("spell {} effect {}: {ms} ms on its way to {}", hit.spell4_id, hit.effect_id, hit.target);
            self.hits.borrow_mut().waiting.push((self.clock().wrapping_add(ms), hit));
        }
    }

    /// The hits whose time has come, the earliest first.
    pub(crate) fn land_hits(&self) {
        let now = self.clock();
        let late = |due: u32| now.wrapping_sub(due) as i32;
        let (mut due, waiting): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.hits.borrow_mut().waiting).into_iter().partition(|(at, _)| late(*at) >= 0);
        self.hits.borrow_mut().waiting = waiting;
        due.sort_by_key(|(at, _)| std::cmp::Reverse(late(*at)));
        for (_, hit) in due {
            self.hit_lands(&hit);
        }
    }

    /// The flash, the number and the combat-log entry, in the order `FUN_1405d79f0` starts their timers.
    pub(crate) fn hit_lands(&self, h: &Hit) {
        if self.hits.borrow().host_times && matches!(h.effect_type, 8 | 12 | 33 | 138) {
            let landed = Landed { caster: h.caster, target: h.target, raw_damage: h.damage.raw_damage };
            self.hits.borrow_mut().landed.push(landed);
        }
        if h.involved {
            self.damage_or_healing(h.spell4_id, h.effect_type, h.caster, h.target, &h.damage);
        }
        self.log_effect(h.spell4_id, h.effect_type, h.caster, h.target, &h.damage, h.periodic);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unit::UnitState;
    use openstar_rules::{EffectTiming, EffectTimings, Formulas};
    use openstar_wire::generated::messages::{SpellEffectDamageList, SpellGo, SpellStart};
    use openstar_wire::{AnyMessage, SpellEffectBody, SpellEffectInfo, SpellTargetInfo};

    const MELEE: u32 = 1;
    const MISSILE: u32 = 2;

    fn units() -> Units {
        let row = |flags| EffectTiming { effect_type: 8, flags, ..Default::default() };
        let timings = EffectTimings::from_effects([(MELEE, row(0)), (MISSILE, row(1))]);
        let units = Units::new(Formulas::default()).with_effect_timings(timings);
        for id in [1, 2, 3] {
            units.insert(id, UnitState::default());
        }
        // A player (`unit + 0x80`), whose entries the combat log shows.
        units.update(1, |u| u.kind = 20);
        units.set_player(Some(1));
        units.apply(&AnyMessage::SpellStart(SpellStart { casting_id: 5, spell4_id: 9, caster_unit_id: 1, ..Default::default() }));
        units.drain_ui_events();
        units
    }

    fn damage(raw_damage: u32) -> DamageDescription {
        DamageDescription { raw_damage, adjusted_damage: raw_damage, combat_result: 2, ..Default::default() }
    }

    fn target(unit_id: u32, spell4_effect_id: u32, delay_ms: u32, raw: u32) -> SpellTargetInfo {
        let body = SpellEffectBody::Damage(damage(raw));
        let effects = vec![SpellEffectInfo { spell4_effect_id, delay_ms, body, ..Default::default() }];
        SpellTargetInfo { unit_id, effects, ..Default::default() }
    }

    fn go(targets: Vec<SpellTargetInfo>) -> AnyMessage {
        AnyMessage::SpellGo(SpellGo { casting_id: 5, targets, ..Default::default() })
    }

    /// The amounts of the numbers shown since the last call.
    fn numbers(units: &Units) -> Vec<i64> {
        let events = units.drain_ui_events();
        let shown = events.iter().filter(|e| e.name == "DamageOrHealingDone");
        shown.map(|e| match e.args[3] { crate::ui_event::EventArg::Int(n) => n, _ => -1 }).collect()
    }

    #[test]
    fn a_number_waits_for_its_hit() {
        let units = units();
        units.host_times_hits();
        units.set_clock(1000);
        units.apply(&go(vec![target(2, MISSILE, 0, 20), target(3, MISSILE, 0, 30), target(3, MELEE, 40, 40)]));
        assert!(numbers(&units).is_empty(), "nothing is shown until the host has timed them");
        units.time_hits(|h| match (h.by_missile, h.target) {
            (true, 2) => 300,
            (true, _) => 250,
            (false, _) => 0,
        });
        assert!(numbers(&units).is_empty());
        units.set_clock(1039);
        assert!(numbers(&units).is_empty(), "the effect's own delay");
        units.set_clock(1040);
        assert_eq!(numbers(&units), [40]);
        assert_eq!(units.drain_landed(), [Landed { caster: 1, target: 3, raw_damage: 40 }]);
        units.set_clock(1249);
        assert!(numbers(&units).is_empty() && units.drain_landed().is_empty());
        // Both are due by a slow frame: the earlier comes first.
        units.set_clock(1400);
        assert_eq!(numbers(&units), [30, 20]);
        assert_eq!(units.drain_landed().iter().map(|l| l.target).collect::<Vec<_>>(), [3, 2]);
        units.set_clock(2000);
        assert!(numbers(&units).is_empty());
    }

    #[test]
    fn the_combat_log_waits_with_the_number_and_a_world_change_drops_both() {
        let units = units();
        units.host_times_hits();
        units.apply(&go(vec![target(2, MELEE, 0, 20)]));
        units.time_hits(|_| 100);
        let names = |units: &Units| units.drain_ui_events().iter().map(|e| e.name).collect::<Vec<_>>();
        assert!(!names(&units).contains(&"CombatLogDamage"));
        units.set_clock(100);
        let shown = names(&units);
        let at = |name| shown.iter().position(|n| *n == name);
        assert!(at("DamageOrHealingDone").is_some() && at("DamageOrHealingDone") < at("CombatLogDamage"), "{shown:?}");

        units.apply(&go(vec![target(2, MELEE, 0, 20)]));
        units.time_hits(|_| 100);
        units.clear();
        units.drain_ui_events();
        units.set_clock(500);
        assert!(numbers(&units).is_empty() && units.drain_landed().is_empty());
    }

    #[test]
    fn a_tick_shows_at_once() {
        let units = units();
        units.host_times_hits();
        units.apply(&go(vec![target(2, MELEE, 0, 20)]));
        units.time_hits(|_| 100);
        let damages = vec![damage(7), damage(8)];
        units.apply(&AnyMessage::SpellEffectDamageList(SpellEffectDamageList {
            casting_id: 5, spell4_effect_id: MELEE, target_unit_id: 2, damages, ..Default::default()
        }));
        assert_eq!(numbers(&units), [7, 8]);
        assert_eq!(units.drain_landed().len(), 2);
    }

    #[test]
    fn a_host_that_times_nothing_has_the_servers_delay() {
        let units = units();
        units.apply(&go(vec![target(2, MISSILE, 0, 20), target(3, MISSILE, 50, 30)]));
        assert_eq!(numbers(&units), [20]);
        units.set_clock(50);
        assert_eq!(numbers(&units), [30]);
        assert!(units.drain_landed().is_empty(), "nobody draws the flashes");
    }
}
