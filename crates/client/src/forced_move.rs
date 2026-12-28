//! The way a spell's forced move takes the player's unit through the world (`spec/rules/forced-movement.md` §3): the
//! destination swept against what is there ([`Mover::reach`]) and, for a move that takes time, the way to it worked out
//! beforehand as the client does. The rules of where it goes are `openstar_rules::forced_move`'s; the window client
//! ([`crate::play`]), the headless one and `--nav-walk` all move by this.

use glam::Vec3;
use openstar_lua::openstar_rules::forced_move::{Execution, ForcedMove, GRAVITY};
use openstar_protocol::commands::WayKey;

use crate::collision::{floor_under, Body, Mover, TriangleSource};
use crate::play::{air_velocity, AIR_DRAG};

/// The state flags of a way's keys: on the ground, and in the air of an arc (§3.2, §5.1).
///
/// **PROVISIONAL**: which bits the client writes in the middle of an arc.
pub const ON_GROUND: u32 = 0x100;
pub const IN_ARC: u32 = 0x40;
/// Off the ground otherwise.
pub const FALLS: u32 = 0x4;

/// The steps a way is worked out in, seconds. **PROVISIONAL**, as is [`STRAIGHT`].
const STEP: f32 = 1.0 / 60.0;
/// And no longer than this (m): a fast one would cut the corners of the ground.
const LONG: f32 = 0.5;
/// A key is left out where the way without it passes this near to it (m).
const STRAIGHT: f32 = 0.01;
/// Ground this far under the feet still counts as stood on (m).
pub const NEAR_GROUND: f32 = 0.2;

/// What a forced move comes to, once the world has had its say.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// It is there at once.
    Put(Vec3),
    /// It goes along these, their times from the start of the move.
    Way(Vec<WayKey>),
    /// It flies off with this velocity, and the walk's own rules have it from there.
    Thrown(Vec3),
}

/// Carry out `rule` from `from` toward `to` ([`ForcedMove::destination`]); `None` when there is no way at all, and the
/// unit stays as it is (`FUN_14039fb30`: a sweep that gets nowhere).
///
/// A thrown unit is not swept: `FUN_1403a0670` takes the destination as it is, and the flight finds what is in its way.
pub fn carry(rule: &ForcedMove, mover: &Mover, from: Vec3, to: Vec3, world: &impl TriangleSource) -> Option<Outcome> {
    match rule.execution() {
        Execution::Blink => mover.reach(from, to, rule.clearance(), world).map(Outcome::Put),
        Execution::Path => {
            let to = mover.reach(from, to, rule.clearance(), world)?;
            Some(Outcome::Way(way(rule, mover, from, to, world)))
        }
        Execution::Ballistic => rule.launch(from.to_array(), to.to_array()).map(|v| Outcome::Thrown(v.into())),
    }
}

/// The way from `from` to `to`, a step at a time through the world (`FUN_1407bbf40`): each step goes by the velocity that
/// would bring it there in what is left of the time, with the rise an arc under its gravity needs for that. With no arc it
/// goes over the ground, by the same sweep as found the end, and falls where that drops away.
///
/// **PROVISIONAL**: how it goes without an arc. The client works it out under the world's gravity.
fn way(rule: &ForcedMove, mover: &Mover, from: Vec3, to: Vec3, world: &impl TriangleSource) -> Vec<WayKey> {
    let whole = rule.seconds();
    let steps = (whole / STEP).max(from.distance(to) / LONG).ceil().clamp(1.0, rule.duration_ms.max(1) as f32) as u32;
    // The keys are in whole milliseconds, and so are the steps.
    let time = |i: u32| rule.duration_ms * i / steps;
    let state = |at: Vec3, ends: bool| {
        let stands = floor_under(world, at + Vec3::Y, 1.0 + NEAR_GROUND).is_some();
        match (stands, rule.arcs()) {
            (true, false) => ON_GROUND,
            (true, true) if ends => ON_GROUND,
            (false, false) => FALLS,
            _ => IN_ARC,
        }
    };
    let mut body = Body { position: from, ..Default::default() };
    let mut keys = vec![WayKey { time: 0, position: from.to_array(), state: state(from, true) }];
    let mut falls = 0.0;
    for i in 0..steps {
        let (dt, left) = ((time(i + 1) - time(i)) as f32 * 1e-3, (rule.duration_ms - time(i)) as f32 * 1e-3);
        // With no time at all it is there in the one step.
        let part = if left > 0.0 { dt / left } else { 1.0 };
        let step = (to - body.position) * part;
        if rule.arcs() {
            let rise = rule.path_gravity() * 0.5 * (left * dt - dt * dt);
            let mut velocity = Vec3::ZERO;
            mover.swim(&mut body, &mut velocity, step + Vec3::Y * rise, world);
        } else {
            falls += GRAVITY * dt;
            let next = body.position + step.with_y(-falls * dt);
            body.position = mover.reach(body.position, next, rule.clearance(), world).unwrap_or(body.position);
        }
        let state = state(body.position, i + 1 == steps);
        if state == ON_GROUND {
            falls = 0.0;
        }
        keys.push(WayKey { time: time(i + 1), position: body.position.to_array(), state });
    }
    thin(keys)
}

/// The flight of a unit thrown from `from` with `velocity` until it lands, for whoever has no walk of its own to go on
/// with: the headless client and `--nav-walk`. The walk's rules in the air with no key held; ten seconds at most.
pub fn flight(mover: &Mover, from: Vec3, velocity: Vec3, world: &impl TriangleSource) -> Vec<WayKey> {
    let mut body = Body { position: from, fall_speed: velocity.y, ..Default::default() };
    let mut across = velocity.with_y(0.0);
    let mut keys = vec![WayKey { time: 0, position: from.to_array(), state: IN_ARC }];
    for i in 1..=600 {
        across = air_velocity(across, Vec3::ZERO, AIR_DRAG, STEP);
        body.fall_speed -= AIR_DRAG * body.fall_speed * STEP;
        let before = body.position;
        mover.advance(&mut body, across * STEP, STEP, world);
        let moved = (body.position - before) / STEP;
        across = across.clamp(-moved.abs(), moved.abs()).with_y(0.0);
        let lands = body.grounded || body.sliding;
        let state = if lands { ON_GROUND } else { IN_ARC };
        keys.push(WayKey { time: (i as f32 * STEP * 1000.0) as u32, position: body.position.to_array(), state });
        if lands {
            break;
        }
    }
    thin(keys)
}

/// Leave out the keys that lie on the line of their neighbours, in place and time, and change no state
/// (`FUN_1407bce70`).
fn thin(keys: Vec<WayKey>) -> Vec<WayKey> {
    let mut kept: Vec<WayKey> = keys.first().copied().into_iter().collect();
    let mut last = 0;
    for next in 2..keys.len() {
        let straight = (last + 1..next).all(|i| {
            let on = Vec3::from(between(&keys[last], &keys[next], keys[i].time));
            on.distance(keys[i].position.into()) <= STRAIGHT && keys[i].state == keys[last].state
        });
        if !straight {
            last = next - 1;
            kept.push(keys[last]);
        }
    }
    kept.extend(keys.last().filter(|_| keys.len() > 1));
    kept
}

fn between(a: &WayKey, b: &WayKey, time: u32) -> [f32; 3] {
    let span = b.time.saturating_sub(a.time);
    let part = if span == 0 { 1.0 } else { time.saturating_sub(a.time) as f32 / span as f32 };
    Vec3::from(a.position).lerp(b.position.into(), part.min(1.0)).to_array()
}

/// Where a unit is `ms` into its way and its state there; the last key's from the end on.
pub fn at(way: &[WayKey], ms: u32) -> Option<(Vec3, u32)> {
    let next = way.iter().position(|k| k.time > ms);
    match next {
        None => way.last().map(|k| (k.position.into(), k.state)),
        Some(0) => way.first().map(|k| (k.position.into(), k.state)),
        Some(i) => Some((between(&way[i - 1], &way[i], ms).into(), way[i - 1].state)),
    }
}

/// Two random numbers in 0..1 for [`ForcedMove::destination`].
pub fn random() -> [f32; 2] {
    use std::hash::{BuildHasher, RandomState};
    let bits = RandomState::new().hash_one(0u8);
    [bits as u32, (bits >> 32) as u32].map(|b| b as f32 / u32::MAX as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::Triangle;
    use openstar_lua::openstar_rules::forced_move::Parties;

    /// Spell4 41551 Urgency, 48279 Leap, 42678 Pounce and 34522 Urgent Withdrawal.
    const URGENCY: ForcedMove = row(0, 20.0, 0, 0.0);
    const LEAP: ForcedMove = row(3, 20.0, 500, 4.0);
    const POUNCE: ForcedMove = row(3, 25.0, 250, 0.0);
    const WITHDRAWAL: ForcedMove = row(12, 8.0, 500, 2.5);

    const fn row(mode: u32, far: f32, duration_ms: u32, height: f32) -> ForcedMove {
        ForcedMove { mode, distance: [far; 2], duration_ms, gravity: 0.0, flags: 0, height, yaw_offset: 0.0, turns: 0.0 }
    }

    struct Tris(Vec<Triangle>);

    impl TriangleSource for Tris {
        fn triangles_in_box(&self, _: Vec3, _: Vec3, out: &mut Vec<Triangle>) {
            out.extend(&self.0);
        }
    }

    /// Ground through these points of x and height, wide across z.
    fn ground(profile: &[(f32, f32)]) -> Tris {
        let quads = profile.windows(2).flat_map(|w| {
            let (a, b) = (Vec3::new(w[0].0, w[0].1, -50.0), Vec3::new(w[1].0, w[1].1, -50.0));
            let (c, d) = (Vec3::new(w[1].0, w[1].1, 50.0), Vec3::new(w[0].0, w[0].1, 50.0));
            [[a, c, b], [a, d, c]]
        });
        Tris(quads.collect())
    }

    /// A player on a server's gravity, as the walk has it.
    fn mover() -> Mover {
        Mover { gravity: 25.6, pull: 25.6, grip: 1.25, ..Mover::new(0.8, 2.6) }
    }

    /// Cast `rule` at the origin, facing along +x.
    fn cast(rule: ForcedMove, world: &Tris) -> Option<Outcome> {
        let who = Parties { facing: [1.0, 0.0, 0.0], ..Default::default() };
        let to = rule.destination(&who, [0.5; 2]).unwrap();
        carry(&rule, &mover(), Vec3::ZERO, to.into(), world)
    }

    fn ends(o: Option<Outcome>) -> Vec3 {
        match o {
            Some(Outcome::Put(p)) => p,
            Some(Outcome::Way(way)) => way.last().unwrap().position.into(),
            _ => panic!("{o:?}"),
        }
    }

    const ALL: [ForcedMove; 3] = [URGENCY, LEAP, POUNCE];

    #[test]
    fn over_open_ground_it_gets_all_the_way() {
        for rule in ALL {
            let at = ends(cast(rule, &ground(&[(-50.0, 0.0), (50.0, 0.0)])));
            assert!((at.x - rule.distance[0]).abs() < 0.05 && at.y.abs() < 0.03 && at.z.abs() < 1e-3, "{rule:?}: {at}");
        }
    }

    #[test]
    fn a_wall_stops_it() {
        // One 10 m high, and its middle nearer than its half width leaves room for.
        let world = ground(&[(-50.0, 0.0), (10.0, 0.0), (10.0, 10.0), (50.0, 10.0)]);
        for rule in ALL {
            let at = ends(cast(rule, &world));
            assert!((at.x - 9.2).abs() < 0.05 && at.y.abs() < 0.03, "{rule:?}: {at}");
        }
        // Already against it there is nowhere to go.
        let world = ground(&[(-50.0, 0.0), (0.8, 0.0), (0.8, 10.0), (50.0, 10.0)]);
        let at = cast(URGENCY, &world).map_or(Vec3::ZERO, |o| ends(Some(o)));
        assert!(at.length() < 0.05, "{at}");
    }

    #[test]
    fn it_goes_over_what_is_lower_than_its_clearance() {
        // 1.5 m is under the 2 m of any move; 3 m only under the leap's 4.
        for (high, over) in [(1.5, [true; 2]), (3.0, [false, true])] {
            let world = ground(&[(-50.0, 0.0), (8.0, 0.0), (8.0, high), (9.0, high), (9.0, 0.0), (50.0, 0.0)]);
            for (rule, over) in [URGENCY, LEAP].into_iter().zip(over) {
                let at = ends(cast(rule, &world));
                assert!((at.x - if over { 20.0 } else { 7.2 }).abs() < 0.05 && at.y.abs() < 0.03, "{high} {rule:?}: {at}");
            }
        }
    }

    #[test]
    fn it_follows_a_slope_up() {
        for degrees in [10.0f32, 25.0, 40.0, 50.0] {
            let k = degrees.to_radians().tan();
            let world = ground(&[(-50.0, 0.0), (3.0, 0.0), (80.0, 77.0 * k)]);
            for rule in ALL {
                let at = ends(cast(rule, &world));
                let over = at.y - (at.x - 3.0).max(0.0) * k;
                assert!((at.x - rule.distance[0]).abs() < 0.3, "{degrees} {rule:?}: {at}");
                assert!((-0.02..0.8).contains(&over), "{degrees} {rule:?}: {at}, {over} over the ground");
            }
        }
    }

    #[test]
    fn it_stops_at_ground_too_steep_to_stand_on() {
        for degrees in [60.0f32, 75.0] {
            let k = degrees.to_radians().tan();
            let world = ground(&[(-50.0, 0.0), (8.0, 0.0), (28.0, 20.0 * k), (60.0, 20.0 * k)]);
            for rule in ALL {
                let at = ends(cast(rule, &world));
                assert!(at.x > 6.0 && at.x < 8.0 && at.y.abs() < 0.05, "{degrees} {rule:?}: {at}");
            }
        }
    }

    #[test]
    fn it_is_never_under_the_ground_on_its_way() {
        // A hill to go over, a dip and a wall behind.
        let hill = [(-50.0, 0.0), (3.0, 0.0), (8.0, 3.0), (10.0, 3.2), (13.0, 1.0), (16.0, -1.0), (22.0, 0.5), (22.0, 9.0), (60.0, 9.0)];
        let world = ground(&hill);
        for rule in [LEAP, POUNCE] {
            let Some(Outcome::Way(way)) = cast(rule, &world) else { panic!() };
            for ms in 0..=rule.duration_ms {
                let (p, _) = at(&way, ms).unwrap();
                let floor = floor_under(&world, p + Vec3::Y * 1.3, 50.0);
                assert!(floor.is_some_and(|y| p.y > y - 0.05), "{rule:?} at {ms} ms: {p}, {floor:?}");
            }
            let end = ends(Some(Outcome::Way(way)));
            assert!((end.x - rule.distance[0].min(21.2)).abs() < 0.3, "{rule:?}: {end}");
        }
    }

    #[test]
    fn a_leap_rises_to_its_height_and_lands() {
        let Some(Outcome::Way(way)) = cast(LEAP, &ground(&[(-50.0, 0.0), (50.0, 0.0)])) else { panic!() };
        assert_eq!((way[0].time, way.last().unwrap().time), (0, 500));
        let (top, state) = at(&way, 250).unwrap();
        assert!((top.y - 4.0).abs() < 0.05 && (top.x - 10.0).abs() < 0.05 && state == IN_ARC, "{top} {state:x}");
        assert_eq!((way[0].state, way.last().unwrap().state), (ON_GROUND, ON_GROUND));
        // A straight way needs but its ends.
        assert!(way.len() <= 41, "{way:?}");
        let Some(Outcome::Way(way)) = cast(POUNCE, &ground(&[(-50.0, 0.0), (50.0, 0.0)])) else { panic!() };
        assert_eq!(way.len(), 2, "{way:?}");
    }

    #[test]
    fn a_thrown_unit_is_not_swept() {
        let world = ground(&[(-50.0, 0.0), (50.0, 0.0)]);
        let Some(Outcome::Thrown(v)) = cast(WITHDRAWAL, &world) else { panic!() };
        assert!((v.x + 10.12).abs() < 0.01 && (v.y - 12.65).abs() < 0.01, "{v}");
    }

    #[test]
    fn a_ceiling_does_not_let_it_through() {
        // A roof 3 m up, whose underside is met from below.
        let mut world = ground(&[(-50.0, 0.0), (50.0, 0.0)]);
        let roof = ground(&[(-50.0, 3.0), (50.0, 3.0)]);
        world.0.extend(roof.0.into_iter().map(|[a, b, c]| [a, c, b]));
        for rule in ALL {
            let at = ends(cast(rule, &world));
            assert!((at.x - rule.distance[0]).abs() < 0.05 && at.y.abs() < 0.03, "{rule:?}: {at}");
        }
    }

    #[test]
    fn random_numbers_are_in_their_range() {
        assert!((0..100).flat_map(|_| random()).all(|r| (0.0..=1.0).contains(&r)));
    }
}
