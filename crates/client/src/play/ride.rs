//! Riding (`spec/rules/vehicles.md`): what the player and the other riders sit on, how they hang from it and what they
//! play there, and the vehicle the player steers, which the walk then moves in place of the figure (`FUN_1403a25c0` moves
//! the controlled unit, world `+0x6490`).
//!
//! **PROVISIONAL**, not done: the collision box of any vehicle but a hoverboard, the air domain of the flying
//! ones and the glider's, the leaning into a turn (`unit + 0x1328`), and the water's
//! ripples under a board (`UnitVehicle.waterSurfaceEffectId*`).

use super::*;
use crate::collision::{Triangle, TriangleSource};
use openstar_lua::openstar_rules::locomotion::Motion as Legs;
use openstar_lua::openstar_rules::vehicle::{
    player_box, vehicle_box, Drive, UnitVehicle, SEQ_BOARD_DISMOUNT, SEQ_BOARD_MOUNT, SEQ_BOARD_STAND_STOP, SEQ_MOUNT_DISMOUNT,
};
use openstar_lua::openstar_rules::{CombatUnit, Vehicles};
use openstar_lua::vehicle::KIND_MOUNT;

/// Where a rider sits.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Ride {
    pub vehicle: u32,
    row: UnitVehicle,
    posture: u32,
    /// The attachment point it hangs from, `None` at the vehicle's own place.
    pub point: Option<u16>,
}

impl Ride {
    /// What `rider` rides, once the vehicle is there to be ridden (`FUN_140459330`).
    pub fn of(units: &Units, rider: u32, entities: &Entities, scene: &Scene) -> Option<Ride> {
        let (vehicle, seat_type, seat) = units.get(rider)?.riding;
        if vehicle == 0 {
            return None;
        }
        entities.place(vehicle)?;
        // Without its `UnitVehicle` row a vehicle has no seats: its rider stands where it is.
        let row = units.unit_vehicle(vehicle).cloned().unwrap_or_default();
        let mount = units.get(vehicle)?.kind == KIND_MOUNT;
        let pilot = scene.unit_has_point(vehicle, openstar_lua::openstar_rules::vehicle::ATTACH_PILOT);
        let point = row.attachment(mount, seat_type, seat, pilot);
        Some(Ride { vehicle, posture: row.posture(seat_type, seat), row, point })
    }

    /// What the rider loops and the one-shot before it, for the vehicle's motion `now` and the one-shot that brought it on
    /// (`FUN_14046cdc0`). On a hoverboard its legs do what the board does, as its posture has it; on anything else it
    /// sits. `stopped`: the vehicle came to a stand this frame.
    pub fn legs(&self, vehicles: &Vehicles, now: Legs, one_shot: Option<(u16, bool)>, stopped: bool) -> RiderLegs {
        if !self.row.is_hoverboard() {
            let start = one_shot.filter(|_| matches!(now, Legs::Move { gear: 3.., .. }));
            let one_shot = start.and_then(|_| self.row.rider_start(self.posture)).map(|id| (id, false));
            return RiderLegs { loops: vec![self.row.rider_sequence(self.posture, now)], one_shot };
        }
        let mapped = |id| vehicles.sequence(id, self.posture);
        let stop = (stopped && one_shot.is_none()).then_some((SEQ_BOARD_STAND_STOP, false));
        RiderLegs {
            loops: now.sequences().into_iter().map(mapped).collect(),
            one_shot: one_shot.map(|(id, again)| (mapped(id), again)).or(stop),
        }
    }

    /// The one-shot of getting on, and of getting off.
    pub fn on(&self) -> Option<u16> {
        self.row.is_hoverboard().then_some(SEQ_BOARD_MOUNT)
    }

    pub fn off(&self) -> u16 {
        if self.row.is_hoverboard() { SEQ_BOARD_DISMOUNT } else { SEQ_MOUNT_DISMOUNT }
    }
}

/// A rider's sequences.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct RiderLegs {
    pub loops: Vec<u16>,
    pub one_shot: Option<(u16, bool)>,
}

impl WorldSession {
    /// Whether the player's keys move anything: the server gave control of a unit that is there (world `+0x7040`).
    pub(super) fn has_control(&self) -> bool {
        self.offline || self.control.is_some_and(|c| Some(c) == self.unit || self.entities.place(c).is_some())
    }

    /// The vehicle the player steers.
    pub(super) fn steered(&self) -> Option<u32> {
        self.control.filter(|&c| Some(c) != self.unit && self.entities.place(c).is_some())
    }

    /// How the unit the player moves goes this frame, and what the player rides. Getting control of a vehicle stands the
    /// mover where that is.
    pub(super) fn mount_up(&mut self, units: Option<&Units>) {
        let steered = self.steered();
        if steered != self.steering {
            if let Some(old) = self.steering.take() {
                self.entities.steer(old, None);
            }
            if let Some((at, _)) = steered.and_then(|v| self.entities.place(v)) {
                self.stand_at(at);
            }
            self.steering = steered;
        }
        let (Some(units), Some(player)) = (units, self.unit) else { return };
        let read = |unit: u32| move |id: u32| units.get(unit).map_or(1.0, |u| u.prop(id));
        self.drive_by = match steered {
            None if units.get(player).is_none() => Drive::ON_FOOT,
            None => Drive::new(locomotion::PLAYER_LAND_SPEEDS, None, false, read(player), None),
            Some(v) => {
                let speeds = self.entities.land_speeds(v);
                let mount = units.get(v).is_some_and(|u| u.kind == KIND_MOUNT);
                let drive = Drive::new(speeds, units.unit_vehicle(v), mount, read(v), Some(&read(player)));
                Drive { water: self.entities.water_speeds(v), ..drive }
            }
        };
        let board = steered.and_then(|v| units.unit_vehicle(v)).is_some_and(UnitVehicle::is_hoverboard);
        let on_foot = steered.is_none() || board;
        let (half, height) = if on_foot { player_box(units.formulas()) } else { vehicle_box(units.formulas()) };
        self.mover = Mover::new(half, height);
        if steered.is_none() && self.stealths.hides(player) {
            let factor = locomotion::stealth_factor(units.formulas(), true);
            self.drive_by.run *= factor;
            self.drive_by.water.1 *= factor;
        }
    }

    /// Put the mover at `at`, standing.
    pub(super) fn stand_at(&mut self, at: Vec3) {
        self.position = at;
        self.body = Body { position: at, grounded: true, ..Default::default() };
        (self.velocity, self.slide, self.jumping, self.double_jumped) = (Vec3::ZERO, None, false, false);
        self.swimming.on = false;
        (self.sent, self.snap_next) = (None, true);
    }

    /// Hand the steered vehicle to where the walk took it, or go along with one that somebody else moves.
    pub(super) fn go_along(&mut self, units: Option<&Units>) {
        if let Some(vehicle) = self.steering {
            let steer = entities::Steered {
                position: self.position,
                yaw: self.yaw,
                state: self.state,
                mode: self.swimming.mode(),
                moving_to: self.move_target,
            };
            self.entities.steer(vehicle, Some(steer));
        } else if let Some((at, _)) = units
            .and_then(|u| u.get(self.unit?).map(|p| p.riding.0))
            .and_then(|vehicle| self.entities.place(vehicle))
        {
            self.position = at;
            self.body.position = at;
        }
    }

}

/// The world with the surface of the water as ground, for what rides over it (`FUN_14047bf60`, the controller's
/// `+0x130`).
///
/// **PROVISIONAL**: a level sheet at the water's height under the mover, which counts from above only.
pub(super) struct OverWater<'a> {
    pub world: WorldTriangles<'a>,
    pub level: Option<f32>,
}

impl TriangleSource for OverWater<'_> {
    fn triangles_in_box(&self, min: Vec3, max: Vec3, out: &mut Vec<Triangle>) {
        self.world.triangles_in_box(min, max, out);
        let Some(y) = self.level.filter(|y| (min.y..=max.y).contains(y)) else { return };
        // One triangle well past the box, facing up: what is under the water goes through it. Two would have their common
        // edge under the middle of what asks, in the way of every step it takes.
        let (centre, reach) = ((min + max) * 0.5, (max - min).max_element() * 4.0 + 8.0);
        let corner = |x: f32, z: f32| Vec3::new(centre.x + x * reach, y, centre.z + z * reach);
        out.push([corner(-1.0, -1.0), corner(0.0, 1.0), corner(1.0, -1.0)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> Ride {
        let row = UnitVehicle { kind: 4, flags: 0x80c40, seats: [vec![4], vec![], vec![]] };
        Ride { vehicle: 9, row, posture: 4, point: Some(66) }
    }

    /// The rows of `ModelSequenceBySeatPosture.tbl` the ride needs, for the hoverboard's posture.
    fn postures() -> Vehicles {
        let mut v = Vehicles::default();
        for (id, own) in [(150, 5401), (152, 7553), (153, 7553), (159, 7547), (166, 7550), (167, 7549), (1589, 7554)] {
            v.add_postures(id, [0, 0, 0, 0, own, 0, 0]);
        }
        v
    }

    #[test]
    fn a_hoverboards_rider_stands_runs_and_jumps_as_the_board_does() {
        let (ride, v) = (board(), postures());
        let run = Legs::Move { gear: 4, strafe: None };
        let legs = ride.legs(&v, run, Some((1589, false)), false);
        assert_eq!(legs, RiderLegs { loops: vec![7553], one_shot: Some((7554, false)) });
        assert_eq!(ride.legs(&v, Legs::Jump, Some((166, false)), false).one_shot, Some((7550, false)));
        assert_eq!(ride.legs(&v, Legs::Jump, None, false).loops, [7549, 5401]);
        // It lands in its own way, and comes to a stand from a run in another.
        assert_eq!(ride.legs(&v, Legs::Idle, Some((159, false)), true).one_shot, Some((7547, false)));
        let stop = ride.legs(&v, Legs::Idle, None, true);
        assert_eq!(stop, RiderLegs { loops: vec![5401], one_shot: Some((SEQ_BOARD_STAND_STOP, false)) });
        assert_eq!((ride.on(), ride.off()), (Some(5414), 5415));
    }

    #[test]
    fn the_rider_of_a_mount_sits_and_rides() {
        let ride = Ride { row: UnitVehicle::default(), posture: 0, ..board() };
        let run = Legs::Move { gear: 4, strafe: None };
        let legs = ride.legs(&Vehicles::default(), run, Some((1589, false)), false);
        assert_eq!(legs, RiderLegs { loops: vec![1582], one_shot: Some((1608, false)) });
        let still = ride.legs(&Vehicles::default(), Legs::Idle, None, true);
        assert_eq!(still, RiderLegs { loops: vec![1579], one_shot: None });
        assert_eq!((ride.on(), ride.off()), (None, 1611));
    }

    #[test]
    fn a_board_comes_up_out_of_shallow_water() {
        let (areas, props) = (HashMap::new(), CollisionWorld::default());
        let world = OverWater { world: WorldTriangles { areas: &areas, props: &props }, level: Some(1.0) };
        let mover = Mover::new(PLAYER_HALF_WIDTH, PLAYER_HEIGHT);
        let mut body = Body { position: Vec3::new(3.0, 1.0 - 0.8 * mover.radius.y, 7.0), ..Default::default() };
        for _ in 0..30 {
            mover.advance(&mut body, Vec3::X * 0.4, 1.0 / 60.0, &world);
        }
        assert!(body.grounded && (body.position.y - 1.0).abs() < 0.03, "{body:?}");
    }

    /// A lake bed under the water, falling away as a shore does.
    struct Shore {
        level: f32,
        at: Vec3,
        depth: f32,
        slope: f32,
    }

    impl TriangleSource for Shore {
        fn triangles_in_box(&self, min: Vec3, max: Vec3, out: &mut Vec<Triangle>) {
            let bed = |x: f32, z: f32| Vec3::new(x, self.level - self.depth - (x - self.at.x) * self.slope, z);
            let (areas, props) = (HashMap::new(), CollisionWorld::default());
            let world = WorldTriangles { areas: &areas, props: &props };
            OverWater { world, level: Some(self.level) }.triangles_in_box(min, max, out);
            // Cells of 2 m, as the terrain has them.
            let cells = |a: f32, b: f32| (a / 2.0).floor() as i32..=(b / 2.0).floor() as i32;
            for i in cells(min.x, max.x) {
                for j in cells(min.z, max.z) {
                    let (x, z) = (i as f32 * 2.0, j as f32 * 2.0);
                    let [a, b, c, d] = [bed(x, z), bed(x, z + 2.0), bed(x + 2.0, z + 2.0), bed(x + 2.0, z)];
                    out.extend([[a, b, c], [a, c, d]]);
                }
            }
        }
    }

    /// Not one step of it may be lost, at any frame rate: two triangles of water met under the middle of the board, and
    /// their common edge stood in its way (seen live 2026-12-26). Far from the origin, where a place is rounded to half a
    /// millimetre.
    #[test]
    fn a_board_called_in_shallow_water_sets_off_without_a_hitch() {
        // The client's box for it, of the shipped table. The board is called in water up to 1 m deep.
        let mover = Mover::new(PLAYER_HALF_WIDTH, PLAYER_HEIGHT);
        for depth in [0.05, 0.15, 0.5, 1.0] {
            for (dt, to) in [(1.0 / 120.0, Vec3::X), (1.0 / 60.0, Vec3::X), (1.0 / 35.0, Vec3::new(0.6, 0.0, 0.8))] {
                let at = Vec3::new(4181.0127, -952.5347 - depth, -639.93524);
                let shore = Shore { level: -952.5347, at, depth, slope: 0.15 };
                let mut body = Body { position: at, grounded: true, ..Default::default() };
                for _ in 0..(1.0 / dt) as u32 {
                    mover.advance(&mut body, Vec3::ZERO, dt, &shore);
                }
                let mut speed = 0.0f32;
                while speed < 19.0 {
                    speed += 40.0 * dt;
                    let before = body.position;
                    mover.advance(&mut body, to * speed * dt, dt, &shore);
                    let went = (body.position - before).dot(to);
                    assert!(went > speed * dt * 0.8, "{depth} deep, {dt} s: {went} at {speed} m/s");
                    assert!((body.position.y - shore.level).abs() < 0.02 && body.grounded, "{depth} deep: {body:?}");
                }
            }
        }
    }

    #[test]
    fn a_board_lands_on_the_water_and_a_walker_sinks() {
        let (areas, props) = (HashMap::new(), CollisionWorld::default());
        let fall = |level| {
            let world = OverWater { world: WorldTriangles { areas: &areas, props: &props }, level };
            let mut body = Body { position: Vec3::new(3.0, 5.0, 7.0), ..Default::default() };
            let mover = Mover::new(PLAYER_HALF_WIDTH, PLAYER_HEIGHT);
            for _ in 0..120 {
                mover.advance(&mut body, Vec3::X * 0.4, 1.0 / 60.0, &world);
            }
            body
        };
        let body = fall(Some(1.0));
        assert!(body.grounded && (body.position.y - 1.0).abs() < 0.02, "{body:?}");
        assert!(body.position.x > 45.0, "{body:?}");
        assert!(!fall(None).grounded);
    }
}
