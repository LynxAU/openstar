//! `spec/rules/camera.md` §8: what moves the player's camera besides their hand. The shake of a hit, and the lean into a
//! turn at a run.

use std::f32::consts::TAU;

/// `ModelSequence.tbl` `Cam_Shake_Wound` and `Cam_Shake_Wound_Intense`, of `Art\Camera\Camera_Shake.m3`.
pub const SEQ_WOUND: u16 = 7717;
pub const SEQ_WOUND_INTENSE: u16 = 7718;

/// `GameFormula` row whose first integer is the `Spell4VisualGroup` of an evade dash (`FUN_14039eff0`).
pub const DASH_VISUALS_FORMULA: u32 = 508;

/// How far (metres) the camera moves sideways for a lean of 1 (`0x1405d23e2` on).
pub const LEAN_REACH: f32 = 2.0;
/// Below this square of a speed the unit does not move, for its lean (`0x140c4a548`).
const NO_MOVE: f32 = 1e-10;
/// Times a second the lean's gap to its value halves on the move.
const LEAN_RATE: f32 = 4.0;
/// Times a second it halves without one: the rate the body turns at, slower in the water.
const REST_RATE: f32 = 32.0;
const REST_RATE_SWIMMING: f32 = 8.0;

/// The sequence the camera plays when the player is hit with `strength`, the hit's flash
/// ([`crate::highlight::hit_strength`]; `FUN_14045e9e0`).
pub fn wound_sequence(strength: f32) -> u16 {
    if strength < 1.0 { SEQ_WOUND } else { SEQ_WOUND_INTENSE }
}

/// A unit's lean (`+0x1328`), -1 to 1, `dt` seconds after it was `lean` (the end of `FUN_1405b5070`): `turned` is how far
/// its facing turned in them (radians, left positive), `ahead` and `speed` its move forward and in all, `run` its land
/// speed in gear 4. Running on in a turn it leans to the inside; without a move it straightens.
pub fn lean(lean: f32, dt: f32, turned: f32, ahead: f32, speed: f32, run: f32, swimming: bool) -> f32 {
    // Neither side has a value for a frame of no length, or a unit that cannot run.
    if dt <= 1e-5 || run <= 1e-5 {
        return lean;
    }
    let left = |rate: f32| (-dt * rate).exp2();
    if speed * speed <= NO_MOVE {
        return lean * left(if swimming { REST_RATE_SWIMMING } else { REST_RATE });
    }
    let to = (-(turned / dt) / TAU * ahead / run).clamp(-1.0, 1.0);
    to + (lean - to) * left(LEAN_RATE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn a_full_hit_shakes_the_most() {
        assert_eq!([0.0, 0.4, 0.99, 1.0].map(wound_sequence), [7717, 7717, 7717, 7718]);
    }

    /// The lean after `seconds` of turning at `turn` rad/s with a move of `ahead` m/s.
    fn leaned(turn: f32, ahead: f32, seconds: f32) -> f32 {
        (0..(seconds / DT).round() as u32).fold(0.0, |l, _| lean(l, DT, turn * DT, ahead, ahead.abs(), 8.0, false))
    }

    #[test]
    fn a_run_leans_into_its_turn() {
        // A turn in a second to the left, at the full run: all the way, half of it after a quarter second.
        assert!((leaned(TAU, 8.0, 5.0) + 1.0).abs() < 1e-3);
        assert!((leaned(TAU, 8.0, 0.25) + 0.5).abs() < 1e-3);
        // Half as fast either way is half of it, and to the right it is to the right.
        assert!((leaned(-PI, 8.0, 5.0) - 0.5).abs() < 1e-3);
        assert!((leaned(TAU, 4.0, 5.0) + 0.5).abs() < 1e-3);
        // Backwards the other way; a faster turn no further.
        assert!((leaned(TAU, -4.0, 5.0) - 0.5).abs() < 1e-3);
        assert!((leaned(-4.0 * TAU, 12.0, 5.0) - 1.0).abs() < 1e-3);
        assert_eq!(leaned(0.0, 8.0, 5.0), 0.0);
    }

    #[test]
    fn standing_it_straightens() {
        // Turning on the spot does not lean, and what there was goes within a few hundredths of a second.
        assert!((lean(0.8, 1.0 / 32.0, 1.0, 0.0, 0.0, 8.0, false) - 0.4).abs() < 1e-5);
        assert!((lean(0.8, 1.0 / 8.0, 1.0, 0.0, 0.0, 8.0, true) - 0.4).abs() < 1e-5);
        assert_eq!(lean(0.8, 0.0, 1.0, 8.0, 8.0, 8.0, false), 0.8);
    }
}
