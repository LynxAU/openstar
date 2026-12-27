//! `spec/rules/camera.md` §8: what moves the player's camera besides their hand: the shake of a hit.

/// `ModelSequence.tbl` `Cam_Shake_Wound` and `Cam_Shake_Wound_Intense`, of `Art\Camera\Camera_Shake.m3`.
pub const SEQ_WOUND: u16 = 7717;
pub const SEQ_WOUND_INTENSE: u16 = 7718;

/// `GameFormula` row whose first integer is the `Spell4VisualGroup` of an evade dash (`FUN_14039eff0`).
pub const DASH_VISUALS_FORMULA: u32 = 508;

/// The sequence the camera plays when the player is hit with `strength`, the hit's flash
/// ([`crate::highlight::hit_strength`]; `FUN_14045e9e0`).
pub fn wound_sequence(strength: f32) -> u16 {
    if strength < 1.0 { SEQ_WOUND } else { SEQ_WOUND_INTENSE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_hit_shakes_the_most() {
        assert_eq!([0.0, 0.4, 0.99, 1.0].map(wound_sequence), [7717, 7717, 7717, 7718]);
    }
}
