//! The spell effects that move the player's own unit (`spec/rules/forced-movement.md` §1.2, §2): which of a message's
//! effects do, and which fields drag it now. How it then moves is `openstar_rules::forced_move`'s and the host's.

use openstar_rules::forced_move::{ForcedMove, VectorSlide};
use openstar_wire::{AnyMessage, SpellTargetInfo};

use crate::unit::Units;

/// A forced move of the player, or of the unit they control, that a spell just made.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoveCause {
    pub effect_id: u32,
    pub rule: ForcedMove,
    /// `SpellEffectInfo.delay_ms`: how long from now it begins.
    pub delay_ms: u32,
    pub caster: u32,
    /// The unit the move goes by, `None` when that is the one that moves.
    ///
    /// **PROVISIONAL**: that a cast with no target (0) goes by the unit itself.
    pub anchor: Option<u32>,
}

impl Units {
    /// The forced moves (`Spell4Effects.effectType` 3) `m` makes the player do, once it is applied (`FUN_1405d6c10`: the
    /// effect's target is the player or the unit they control). Whether that unit is the player's to move is the host's
    /// to ask.
    pub fn forced_moves(&self, m: &AnyMessage) -> Vec<MoveCause> {
        let (casting_id, targets): (u32, &[SpellTargetInfo]) = match m {
            AnyMessage::SpellGo(g) => (g.casting_id, &g.targets),
            AnyMessage::SpellTargetAdded(t) => (t.casting_id, std::slice::from_ref(&t.target)),
            _ => return Vec::new(),
        };
        let Some(cast) = self.cast(casting_id) else { return Vec::new() };
        let ours = targets.iter().filter(|t| self.is_ours(t.unit_id));
        ours.flat_map(|t| t.effects.iter())
            .filter_map(|e| {
                let rule = self.forced_moves.forced(e.spell4_effect_id)?;
                let anchor = if rule.by_caster() { cast.caster } else { cast.target };
                Some(MoveCause {
                    effect_id: e.spell4_effect_id,
                    rule,
                    delay_ms: e.delay_ms,
                    caster: cast.caster,
                    anchor: Some(anchor).filter(|&a| a != 0 && !self.is_ours(a)),
                })
            })
            .collect()
    }

    /// The fields (`Spell4Effects.effectType` 142) that drag the player now, each with its caster (`FUN_1405da630`).
    pub fn vector_slides(&self) -> Vec<(VectorSlide, u32)> {
        let clock = self.clock();
        let casts = self.casts.borrow();
        let mut all = Vec::new();
        for cast in casts.values() {
            for e in cast.targets.iter().filter(|t| self.is_ours(t.unit)).flat_map(|t| &t.effects) {
                let age = clock.wrapping_sub(e.started_ms);
                if age >= e.delay_ms && age < e.end_ms {
                    all.extend(self.forced_moves.slide(e.effect_id).map(|s| (s, cast.caster)));
                }
            }
        }
        all
    }

    /// The player, or the unit they control.
    fn is_ours(&self, unit: u32) -> bool {
        Some(unit) == self.player() || Some(unit) == self.controlled_unit()
    }
}
