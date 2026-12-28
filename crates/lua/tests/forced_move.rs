//! Which spell effects move the player's own unit (`FUN_1405d6c10`, `spec/rules/forced-movement.md` §1.2, §2.4).

use openstar_lua::openstar_rules::forced_move::{ForcedMove, ForcedMoves, VectorSlide};
use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{AnyMessage, RegisterWorldUnit, SpellEffectInfo, SpellGo, SpellStart, SpellTargetInfo};
use openstar_lua::Units;

const PLAYER: u32 = 1;
const FOE: u32 = 2;
/// A leap by the cast's target, a knockback by its caster, a hit and a field that drags.
const LEAP: u32 = 10;
const KNOCK: u32 = 11;
const HIT: u32 = 12;
const FIELD: u32 = 13;

fn units() -> Units {
    let row = |mode, flags| ForcedMove { mode, distance: [20.0; 2], duration_ms: 500, flags, ..Default::default() };
    let moves = ForcedMoves::default()
        .with_move(LEAP, row(3, 0))
        .with_move(KNOCK, row(4, 1))
        .with_slide(FIELD, VectorSlide { mode: 0, speed: 4.0 });
    let units = Units::new(Formulas::from_rows([])).with_forced_moves(moves);
    for unit_id in [PLAYER, FOE] {
        units.apply(&AnyMessage::RegisterWorldUnit(RegisterWorldUnit { unit_id, ..Default::default() }));
    }
    units.assign_player(PLAYER);
    units
}

/// `caster` casts at `target`, and `effect` lands on `on`; the moves the player makes for it, as the host asks.
fn go(units: &Units, [caster, target, on]: [u32; 3], effect: SpellEffectInfo) -> Vec<(u32, u32, Option<u32>, u32)> {
    units.apply(&AnyMessage::SpellStart(SpellStart {
        casting_id: 5,
        caster_unit_id: caster,
        target_unit_id: target,
        ..Default::default()
    }));
    let targets = vec![SpellTargetInfo { unit_id: on, effects: vec![effect], ..Default::default() }];
    let m = AnyMessage::SpellGo(SpellGo { casting_id: 5, targets, ..Default::default() });
    units.apply(&m);
    units.forced_moves(&m).into_iter().map(|c| (c.effect_id, c.caster, c.anchor, c.delay_ms)).collect()
}

fn effect(spell4_effect_id: u32) -> SpellEffectInfo {
    SpellEffectInfo { spell4_effect_id, delay_ms: 200, ..Default::default() }
}

#[test]
fn a_forced_move_of_the_player_goes_by_the_target_or_the_caster() {
    // At themself there is no other unit to go by.
    assert_eq!(go(&units(), [PLAYER, PLAYER, PLAYER], effect(LEAP)), [(LEAP, PLAYER, None, 200)]);
    assert_eq!(go(&units(), [PLAYER, 0, PLAYER], effect(LEAP)), [(LEAP, PLAYER, None, 200)]);
    assert_eq!(go(&units(), [PLAYER, FOE, PLAYER], effect(LEAP)), [(LEAP, PLAYER, Some(FOE), 200)]);
    // Flag 1: by the caster, whatever the cast is at.
    assert_eq!(go(&units(), [FOE, PLAYER, PLAYER], effect(KNOCK)), [(KNOCK, FOE, Some(FOE), 200)]);
}

#[test]
fn neither_another_unit_nor_another_effect_moves_the_player() {
    assert_eq!(go(&units(), [PLAYER, FOE, FOE], effect(KNOCK)), []);
    assert_eq!(go(&units(), [FOE, FOE, FOE], effect(LEAP)), []);
    assert_eq!(go(&units(), [PLAYER, PLAYER, PLAYER], effect(HIT)), []);
}

#[test]
fn a_field_drags_the_player_from_its_delay_to_its_end() {
    let units = units();
    let field = SpellEffectInfo { duration_ms: 1000, ..effect(FIELD) };
    assert_eq!(go(&units, [FOE, PLAYER, PLAYER], field), []);
    let drags = |at| {
        units.set_clock(at);
        units.vector_slides()
    };
    assert_eq!(drags(100), []);
    assert_eq!(drags(300), [(VectorSlide { mode: 0, speed: 4.0 }, FOE)]);
    assert_eq!(drags(5000), []);
}
