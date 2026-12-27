//! What the player's client tells the server of a fall (0x00FB, `spec/protocol/0x00FB-FallReport.md`): how hard what the unit
//! met took its speed off it. The physics controller adds it up over a frame (`FUN_1407ba940`, `FUN_1407bb9c0`, state
//! `+0x90`), and `FUN_1403a25c0` sends what is there after the step.
//!
//! It is not a height: a slow fall, water on the way down or a slope under the feet all make it less, and a wall met fast
//! enough counts as the ground does.

/// How many of its own jumps a unit may fall and not be hurt (the console variable at `0x140c44980`, 1 to 10).
const SAFE_JUMPS: f32 = 2.6;
/// How much farther than that a fall has the value 1, m (the console variable at `0x140c44a10`, 0 to 100).
const FULL_FALL: f32 = 45.0;
/// How much a slide adds, a second and for each m/s² of the friction that holds it back.
const SCRAPE: f32 = 0.01;
/// A slide is told of each time it has come to more than this, and at its end when it came to more than the second.
const SCRAPE_TOLD: f32 = 0.25;
const SCRAPE_LEAST: f32 = 0.1;

/// How high a unit of `JumpHeight` (`UnitProperty2` 129) `height` jumps under `gravity` (m/s²), m (`0x1403a4685`).
pub fn jump_rise(height: f32, gravity: f32) -> f32 {
    height.max(1e-3) / (gravity / 32.0).sqrt()
}

/// The speeds between which a hit counts (m/s): from the first, and as 1 at the second (parameters `+0x40` and `+0x44`,
/// `0x1403a5464` to `0x1403a5555`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub safe: f32,
    pub full: f32,
}

impl Limits {
    /// For a unit that jumps `rise` high ([`jump_rise`]) under `gravity`. What it does by itself is always safe: the speed
    /// of the gear it is in, `gear_speed`, and the full speed of the dash under way.
    pub fn new(rise: f32, gravity: f32, gear_speed: f32, dash: Option<f32>) -> Limits {
        let fallen = |height: f32| (2.0 * gravity * height).sqrt();
        let mut limits = Limits { safe: fallen(rise * SAFE_JUMPS), full: fallen(rise * SAFE_JUMPS + FULL_FALL) };
        for own in [Some(gear_speed), dash].into_iter().flatten() {
            let more = (own - limits.safe).max(0.0);
            limits = Limits { safe: limits.safe + more, full: limits.full + more };
        }
        limits
    }

    /// What it counts when something takes `lost` m/s off the unit's speed at once: the square of how far that is from the
    /// one speed to the other, past 1 as well.
    pub fn hit(&self, lost: f32) -> f32 {
        if lost <= self.safe || self.full <= self.safe { 0.0 } else { ((lost - self.safe) / (self.full - self.safe)).powi(2) }
    }
}

/// A slide down ground too steep to hold the unit, for a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slide {
    pub velocity: [f32; 3],
    /// The move that is asked for: going that fast that way is not sliding.
    pub wanted: [f32; 3],
    /// The friction of the ground, m/s².
    pub friction: f32,
}

/// What a slide has come to (controller `+0xbc`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Scrape(f32);

impl Scrape {
    /// `dt` seconds on the ground, sliding or not, and what they count (`FUN_1407bb9c0`). In the air it stays as it is.
    pub fn step(&mut self, slide: Option<Slide>, limits: &Limits, dt: f32) -> f32 {
        if let Some(Slide { velocity, wanted, friction }) = slide {
            // Along each axis what the speed is over the move's, no more than all of it and never the other way.
            let over: [f32; 3] = std::array::from_fn(|i| {
                let (v, over) = (velocity[i], velocity[i] - wanted[i]);
                if v < 0.0 { over.clamp(v, 0.0) } else { over.clamp(0.0, v) }
            });
            let speed = over.iter().map(|o| o * o).sum::<f32>().sqrt();
            self.0 += (speed / limits.safe).min(1.0) * friction * SCRAPE * dt;
            if self.0 > SCRAPE_TOLD { std::mem::take(&mut self.0) } else { 0.0 }
        } else if self.0 > SCRAPE_LEAST {
            std::mem::take(&mut self.0)
        } else {
            self.0 = (self.0 - limits.safe * SCRAPE * dt).max(0.0);
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test characters' gravity and `JumpHeight`.
    const G: f32 = 25.6;
    const JUMP: f32 = 2.5;

    fn limits() -> Limits {
        Limits::new(jump_rise(JUMP, G), G, 0.0, None)
    }

    #[test]
    fn a_fall_counts_from_two_and_a_half_jumps_on() {
        let l = limits();
        // 7.27 m and 52.27 m of a fall with nothing to slow it.
        assert!((l.safe - 19.29).abs() < 0.01 && (l.full - 51.73).abs() < 0.01, "{l:?}");
        assert_eq!([0.0, 19.2].map(|v| l.hit(v)), [0.0; 2]);
        assert!((l.hit(l.full) - 1.0).abs() < 1e-5 && l.hit(60.0) > 1.0);
        assert!((l.hit(0.5 * (l.safe + l.full)) - 0.25).abs() < 1e-5);
    }

    /// The real client's three falls of 2026-12-26 from y -931.46 onto ground at y -949.716, stepped as its controller does at
    /// the 32 frames a second it ran at: more of them move it a little less far for its speed, 0.053 at 144.
    #[test]
    fn the_real_clients_falls_come_out() {
        for (from, told) in [(-931.471, 0.058144), (-931.483, 0.057342), (-931.46, 0.057567)] {
            let (mut y, mut v, dt) = (from, 0.0f32, 1.0 / 32.0);
            // The velocity it had as its shape came to the ground, the step taking the one 0.05 s on (`FUN_1407bb5f0`).
            let v = loop {
                let a = -G - 0.25 * v;
                let step = (v + 0.05 * a) * dt;
                if y + step <= -949.716 {
                    break v + a * dt * ((-949.716 - y) / step);
                }
                (y, v) = (y + step, v + a * dt);
            };
            let value = limits().hit(-v);
            assert!((value - told).abs() < 0.002, "{value}, not {told}, at {v}");
        }
    }

    #[test]
    fn what_a_unit_does_by_itself_is_safe() {
        let l = limits();
        assert_eq!(Limits::new(jump_rise(JUMP, G), G, 12.0, Some(18.0)), l);
        // A mount that runs at 25 m/s into a wall, and a dash at 30: both speeds move up together.
        let mount = Limits::new(jump_rise(JUMP, G), G, 25.0, Some(18.0));
        assert_eq!(mount.hit(25.0), 0.0);
        assert!((mount.safe - 25.0).abs() < 1e-5 && (mount.full - mount.safe - (l.full - l.safe)).abs() < 1e-4);
        assert!((Limits::new(jump_rise(JUMP, G), G, 25.0, Some(30.0)).safe - 30.0).abs() < 1e-5);
    }

    #[test]
    fn a_long_slide_counts_and_a_short_one_does_not() {
        let l = limits();
        let slide = |v: f32| Slide { velocity: [v, -v, 0.0], wanted: [0.0; 3], friction: 20.0 };
        // As fast as a safe fall, 0.2 a second: told once it is over 0.25.
        let (mut s, mut told) = (Scrape::default(), Vec::new());
        for i in 1..=300 {
            let value = s.step(Some(slide(30.0)), &l, 0.01);
            if value > 0.0 {
                told.push((i, value));
            }
        }
        assert!(matches!(told[..], [(125 | 126, a), (250..=252, _)] if (0.25..0.253).contains(&a)), "{told:?}");
        // The end tells what is left when there is more than a tenth, and loses less than that.
        let mut s = Scrape::default();
        s.step(Some(slide(30.0)), &l, 0.6);
        assert!((s.step(None, &l, 0.01) - 0.12).abs() < 1e-4 && s == Scrape::default());
        s.step(Some(slide(30.0)), &l, 0.4);
        assert_eq!((s.step(None, &l, 0.1), s.step(None, &l, 1.0)), (0.0, 0.0));
        assert_eq!(s, Scrape::default());
    }

    #[test]
    fn a_slide_the_move_asks_for_is_none() {
        let l = limits();
        let mut s = Scrape::default();
        let along = Slide { velocity: [8.0, 0.0, -3.0], wanted: [12.0, 0.0, -3.0], friction: 20.0 };
        assert_eq!(s.step(Some(along), &l, 1.0), 0.0);
        assert_eq!(s, Scrape::default());
        // Against the move all of it counts, not more.
        let mut against = Scrape::default();
        against.step(Some(Slide { wanted: [-12.0, 0.0, 3.0], ..along }), &l, 0.5);
        let speed = 8f32.hypot(3.0);
        assert!((against.0 - speed / l.safe * 0.1).abs() < 1e-5, "{against:?}");
    }
}
