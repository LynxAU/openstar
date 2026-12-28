//! The moves a spell makes the player's own unit do (`spec/rules/forced-movement.md` §2, §3.1 to §3.3): where a
//! `ForcedMove` effect (`Spell4Effects.effectType` 3, `FUN_1405d6c10`) sends it and how, and the fields that drag it along
//! (`VectorSlide`, type 142, `FUN_1405da630`). What the way there meets is the host's to find.

use std::collections::HashMap;

use openstar_tables::format::Tbl;

use crate::{column, Error};

const EFFECT_FORCED_MOVE: u32 = 3;
const EFFECT_VECTOR_SLIDE: u32 = 142;

/// `dataBits05`: the anchor is the caster, not the cast's primary target.
const ANCHOR_IS_CASTER: u32 = 0x01;
/// Goes on to the anchor's middle, whatever the two units' radii.
const IGNORE_RADII: u32 = 0x02;
const FACE_CASTER: u32 = 0x04;
const FACE_TRAVEL: u32 = 0x08;
const FORCE_ARC: u32 = 0x10;
const KEEP_VELOCITY: u32 = 0x20;

/// The gravity of a move with no arc of its own, and of a launch (`DAT_140c44ad0`), m/s².
pub const GRAVITY: f32 = 32.0;
/// The least height the sweep to the destination goes over what is in the way (`0x1405d6de1`), m.
pub const MIN_CLEARANCE: f32 = 2.0;

type V3 = [f32; 3];

fn add(a: V3, b: V3, times: f32) -> V3 {
    [0, 1, 2].map(|i| a[i] + b[i] * times)
}

fn sub(a: V3, b: V3) -> V3 {
    add(a, b, -1.0)
}

fn length(v: V3) -> f32 {
    v.iter().map(|c| c * c).sum::<f32>().sqrt()
}

/// `None` for what is too short to point anywhere (`0x140c3c7a8`, squared).
fn direction(v: V3) -> Option<V3> {
    let len = length(v);
    (len * len >= 1e-6).then(|| v.map(|c| c / len))
}

/// How a move is carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Execution {
    /// At once (`FUN_14039fb30`).
    Blink,
    /// Along a way worked out beforehand, the keys locked until its end (`FUN_14039fff0`).
    Path,
    /// Thrown, to fly and land as from a jump (`FUN_1403a0670`).
    Ballistic,
}

/// Where a move goes by its mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Course {
    Ahead,
    Back,
    Anywhere,
    AlongVelocity,
    ToAnchor,
}

/// The `Spell4Effects` row of a forced move.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ForcedMove {
    /// `dataBits00`, 0..15.
    pub mode: u32,
    /// `dataBits01`, `02`: how far, drawn between the two, m.
    pub distance: [f32; 2],
    /// `dataBits03`.
    pub duration_ms: u32,
    /// `dataBits04`, m/s², for a row with no `height`.
    pub gravity: f32,
    /// `dataBits05`.
    pub flags: u32,
    /// `dataBits06`, m.
    pub height: f32,
    /// `dataBits07`, degrees, to the left.
    pub yaw_offset: f32,
    /// `dataBits08`: whole turns the unit makes on the way.
    pub turns: f32,
}

/// A unit as a move takes it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub at: V3,
    pub radius: f32,
}

/// The units a move is between.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Parties {
    pub mover: Place,
    /// Which way the mover faces, and how fast it goes.
    pub facing: V3,
    pub velocity: V3,
    /// What the move goes by ([`ForcedMove::by_caster`]), `None` when that is the mover itself.
    pub anchor: Option<Place>,
}

impl ForcedMove {
    /// Whether the move goes by the spell's caster and not by its primary target.
    pub fn by_caster(&self) -> bool {
        self.flags & ANCHOR_IS_CASTER != 0
    }

    /// `SetVelocityDefaults` and `SetMoveDefaults` are sent in place of zeros.
    pub fn keeps_velocity(&self) -> bool {
        self.flags & KEEP_VELOCITY != 0
    }

    pub fn execution(&self) -> Execution {
        match self.mode {
            0..=2 | 7 | 8 => Execution::Blink,
            3..=6 | 9 | 10 => Execution::Path,
            _ => Execution::Ballistic,
        }
    }

    fn course(&self) -> Course {
        match self.mode {
            0 | 3 | 11 => Course::Ahead,
            1 | 4 | 12 => Course::Back,
            2 | 5 | 13 => Course::Anywhere,
            6 | 7 | 14 => Course::AlongVelocity,
            _ => Course::ToAnchor,
        }
    }

    pub fn seconds(&self) -> f32 {
        self.duration_ms as f32 * 1e-3
    }

    /// The gravity its arc is flown under (`0x1405d6dad`), 0 with none.
    fn arc_gravity(&self) -> f32 {
        let t = self.seconds();
        if self.height != 0.0 && t > 0.0 { 8.0 * self.height / (t * t) } else { self.gravity }
    }

    pub fn arcs(&self) -> bool {
        self.arc_gravity() != 0.0 || self.height != 0.0 || self.mode == 10 || self.flags & FORCE_ARC != 0
    }

    /// What pulls the unit down along a [`Path`](Execution::Path): its arc's, or the world's without one.
    pub fn path_gravity(&self) -> f32 {
        if self.arcs() { self.arc_gravity() } else { GRAVITY }
    }

    /// How far over its straight way the sweep for the destination goes.
    pub fn clearance(&self) -> f32 {
        let t = self.seconds();
        let height = if self.height != 0.0 { self.height } else { self.gravity * t * t / 8.0 };
        height.max(MIN_CLEARANCE)
    }

    /// Where it goes with nothing in the way (`0x1405d7720`), by two random numbers in 0..1. `None` for one that has no
    /// way to go: along the velocity of a unit that stands, or for a mode there is none of (`0x1405d6ec7`).
    ///
    /// **PROVISIONAL**: a unit nearer to its anchor than their radii stays where it is, one at the very place of an anchor
    /// it is pushed off goes back from its facing, and one sent to an anchor that is itself goes nowhere.
    pub fn destination(&self, who: &Parties, random: [f32; 2]) -> Option<V3> {
        if self.mode > 15 {
            return None;
        }
        let from = who.mover.at;
        let far = self.distance[0] + (self.distance[1] - self.distance[0]) * random[0];
        let ahead = || {
            let (sin, cos) = self.yaw_offset.to_radians().sin_cos();
            let [x, y, z] = who.facing;
            [x * cos + z * sin, y, z * cos - x * sin]
        };
        let radii = |a: Place| if self.flags & IGNORE_RADII != 0 { 0.0 } else { a.radius + who.mover.radius };
        let toward = |a: Place, travel: f32| {
            direction(sub(a.at, from)).map_or(from, |way| add(from, way, travel.max(0.0)))
        };
        Some(match (self.course(), who.anchor) {
            (Course::Ahead, None) => add(from, ahead(), far),
            (Course::Ahead, Some(a)) => {
                let off = length(sub(a.at, from));
                toward(a, if off > far { far } else { off - radii(a) })
            }
            (Course::Back, None) => add(from, ahead(), -far),
            (Course::Back, Some(a)) => add(from, direction(sub(a.at, from)).unwrap_or(who.facing), -far),
            (Course::Anywhere, _) => {
                let (sin, cos) = (random[1] * std::f32::consts::TAU).sin_cos();
                add(from, [sin, 0.0, cos], far)
            }
            (Course::AlongVelocity, _) => add(from, direction(who.velocity)?, far),
            (Course::ToAnchor, a) => {
                let a = a?;
                let short = if self.flags & IGNORE_RADII != 0 { 0.0 } else { radii(a) + far };
                toward(a, length(sub(a.at, from)) - short)
            }
        })
    }

    /// The yaw the unit has from its start on, `None` for the one it had.
    pub fn yaw(&self, from: V3, to: V3, caster: Option<V3>) -> Option<f32> {
        let way = if self.flags & FACE_CASTER != 0 {
            direction(sub(caster?, from))?
        } else if self.flags & FACE_TRAVEL != 0 {
            let way = direction(sub(to, from))?;
            if self.course() == Course::Back { way.map(|c| -c) } else { way }
        } else {
            return None;
        };
        (way[0] != 0.0 || way[2] != 0.0).then(|| (-way[0]).atan2(-way[2]))
    }

    /// How fast it turns on the way, rad/s.
    pub fn spin(&self) -> f32 {
        let t = self.seconds();
        if t > 0.0 { self.turns * std::f32::consts::TAU / t } else { 0.0 }
    }

    /// The velocity a [`Ballistic`](Execution::Ballistic) move throws the unit with (`0x1403a06b4`): with an arc the time
    /// is that of a jump of its height under the world's gravity, whatever `dataBits03` says. `None` with neither.
    pub fn launch(&self, from: V3, to: V3) -> Option<V3> {
        let t = if self.arcs() { self.clearance().sqrt() * 0.5 } else { self.seconds() };
        let [x, y, z] = sub(to, from).map(|c| c / t);
        (t > 0.0).then(|| [x, if self.arcs() { y + GRAVITY * 0.5 * t } else { y }, z])
    }
}

/// The `Spell4Effects` row of a field that drags units along while it is on them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VectorSlide {
    /// `dataBits00`: 0 goes by where the field's origin is, 1 one way for all.
    pub mode: u32,
    /// `dataBits01`, m/s: toward the origin, away from it when negative (`Spell4` 86817).
    pub speed: f32,
}

impl VectorSlide {
    /// The velocity it adds to a unit at `at`, not past the origin in the `dt` seconds of a frame. `facing` is the origin's.
    ///
    /// **PROVISIONAL**: that the one way of mode 1 is the caster's facing, that the origin is the caster whatever
    /// `dataBits02` says, and that the drag is level.
    pub fn velocity(&self, at: V3, origin: V3, facing: V3, dt: f32) -> V3 {
        let level = |v: V3| [v[0], 0.0, v[2]];
        let off = level(sub(origin, at));
        let (way, speed) = match self.mode {
            0 if dt > 0.0 => (direction(off), self.speed.min(length(off) / dt)),
            0 => (None, 0.0),
            _ => (direction(level(facing)), self.speed),
        };
        way.map_or([0.0; 3], |w| w.map(|c| c * speed))
    }
}

/// The effects that move a unit, by `Spell4Effects` id.
#[derive(Debug, Clone, Default)]
pub struct ForcedMoves {
    moves: HashMap<u32, ForcedMove>,
    slides: HashMap<u32, VectorSlide>,
}

impl ForcedMoves {
    /// From `Spell4Effects.tbl`.
    pub fn from_tbl(t: &Tbl) -> Result<ForcedMoves, Error> {
        let (id, kind) = (column(t, "ID")?, column(t, "effectType")?);
        const BITS: [&str; 9] = ["dataBits00", "dataBits01", "dataBits02", "dataBits03", "dataBits04", "dataBits05",
            "dataBits06", "dataBits07", "dataBits08"];
        let mut bits = [0; 9];
        for (c, name) in bits.iter_mut().zip(BITS) {
            *c = column(t, name)?;
        }
        let mut all = ForcedMoves::default();
        for r in 0..t.row_count {
            let int = |i: usize| t.u32(r, bits[i]);
            let float = |i: usize| f32::from_bits(int(i));
            match t.u32(r, kind) {
                EFFECT_FORCED_MOVE => {
                    let row = ForcedMove {
                        mode: int(0),
                        distance: [float(1), float(2)],
                        duration_ms: int(3),
                        gravity: float(4),
                        flags: int(5),
                        height: float(6),
                        yaw_offset: float(7),
                        turns: float(8),
                    };
                    all.moves.insert(t.u32(r, id), row);
                }
                EFFECT_VECTOR_SLIDE => {
                    all.slides.insert(t.u32(r, id), VectorSlide { mode: int(0), speed: float(1) });
                }
                _ => {}
            }
        }
        Ok(all)
    }

    /// For tests and tools.
    pub fn with_move(mut self, effect: u32, row: ForcedMove) -> ForcedMoves {
        self.moves.insert(effect, row);
        self
    }

    pub fn with_slide(mut self, effect: u32, row: VectorSlide) -> ForcedMoves {
        self.slides.insert(effect, row);
        self
    }

    pub fn forced(&self, effect: u32) -> Option<ForcedMove> {
        self.moves.get(&effect).copied()
    }

    pub fn slide(&self, effect: u32) -> Option<VectorSlide> {
        self.slides.get(&effect).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spell_visual::tests::tbl;

    /// Medic Urgency (41551), Warrior Leap (48279), Engineer Urgent Withdrawal (34522), Medic Extricate (42241).
    const URGENCY: ForcedMove = ForcedMove { mode: 0, distance: [20.0; 2], ..ZERO };
    const LEAP: ForcedMove = ForcedMove { mode: 3, distance: [20.0; 2], duration_ms: 500, height: 4.0, ..ZERO };
    const WITHDRAWAL: ForcedMove = ForcedMove { mode: 12, distance: [8.0; 2], duration_ms: 500, height: 2.5, ..ZERO };
    const EXTRICATE: ForcedMove = ForcedMove { mode: 9, duration_ms: 250, height: 3.0, flags: 3, ..ZERO };
    const ZERO: ForcedMove = ForcedMove {
        mode: 0, distance: [0.0; 2], duration_ms: 0, gravity: 0.0, flags: 0, height: 0.0, yaw_offset: 0.0, turns: 0.0,
    };

    /// At (1, 2, 3), facing -z, half a metre round.
    fn alone() -> Parties {
        Parties { mover: Place { at: [1.0, 2.0, 3.0], radius: 0.5 }, facing: [0.0, 0.0, -1.0], ..Default::default() }
    }

    fn by(at: V3) -> Parties {
        Parties { anchor: Some(Place { at, radius: 1.0 }), ..alone() }
    }

    fn near(a: Option<V3>, b: V3) -> bool {
        a.is_some_and(|a| length(sub(a, b)) < 1e-3)
    }

    #[test]
    fn a_move_of_ones_own_goes_by_the_facing() {
        assert!(near(URGENCY.destination(&alone(), [0.5; 2]), [1.0, 2.0, -17.0]));
        assert!(near(WITHDRAWAL.destination(&alone(), [0.5; 2]), [1.0, 2.0, 11.0]));
        // 90 degrees to the left of -z is -x.
        let left = ForcedMove { yaw_offset: 90.0, ..URGENCY };
        assert!(near(left.destination(&alone(), [0.5; 2]), [-19.0, 2.0, 3.0]));
        let far = ForcedMove { distance: [10.0, 20.0], ..URGENCY };
        assert!(near(far.destination(&alone(), [0.25, 0.0]), [1.0, 2.0, -9.5]));
    }

    #[test]
    fn a_move_to_a_unit_stops_at_its_edge() {
        // 10 m off: short of it by both radii, all the way with the flag, and no further than the move reaches.
        let who = by([11.0, 2.0, 3.0]);
        assert!(near(URGENCY.destination(&who, [0.0; 2]), [9.5, 2.0, 3.0]));
        assert!(near(ForcedMove { flags: 2, ..URGENCY }.destination(&who, [0.0; 2]), [11.0, 2.0, 3.0]));
        assert!(near(ForcedMove { distance: [4.0; 2], ..URGENCY }.destination(&who, [0.0; 2]), [5.0, 2.0, 3.0]));
        assert!(near(EXTRICATE.destination(&who, [0.0; 2]), [11.0, 2.0, 3.0]));
        assert!(near(ForcedMove { mode: 8, distance: [2.0; 2], ..ZERO }.destination(&who, [0.0; 2]), [7.5, 2.0, 3.0]));
        // Pushed off it, and with nothing to go to.
        assert!(near(WITHDRAWAL.destination(&who, [0.0; 2]), [-7.0, 2.0, 3.0]));
        assert_eq!(EXTRICATE.destination(&alone(), [0.0; 2]), None);
        // Nearer than the radii: it stays.
        assert!(near(URGENCY.destination(&by([2.0, 2.0, 3.0]), [0.0; 2]), [1.0, 2.0, 3.0]));
    }

    #[test]
    fn a_standing_unit_has_no_velocity_to_go_along() {
        let along = ForcedMove { mode: 6, distance: [5.0; 2], ..ZERO };
        assert_eq!(along.destination(&alone(), [0.0; 2]), None);
        let runs = Parties { velocity: [3.0, 0.0, 4.0], ..alone() };
        assert!(near(along.destination(&runs, [0.0; 2]), [4.0, 2.0, 7.0]));
        assert_eq!(ForcedMove { mode: 16, ..URGENCY }.destination(&runs, [0.0; 2]), None);
    }

    #[test]
    fn the_modes_say_how() {
        let of = |mode| ForcedMove { mode, ..ZERO }.execution();
        use Execution::*;
        let all = [Blink, Blink, Blink, Path, Path, Path, Path, Blink, Blink, Path, Path];
        assert_eq!([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map(of), all);
        assert_eq!([11, 12, 13, 14, 15].map(of), [Ballistic; 5]);
    }

    #[test]
    fn an_arc_has_its_gravity_from_its_height() {
        assert_eq!((LEAP.path_gravity(), LEAP.clearance(), LEAP.arcs()), (128.0, 4.0, true));
        assert_eq!((URGENCY.path_gravity(), URGENCY.clearance(), URGENCY.arcs()), (32.0, 2.0, false));
        // Mammodin's push (10816): 400 m/s² over half a second, 12.5 m.
        let push = ForcedMove { mode: 4, duration_ms: 500, gravity: 400.0, ..ZERO };
        assert_eq!((push.path_gravity(), push.clearance(), push.arcs()), (400.0, 12.5, true));
        assert!(ForcedMove { flags: 0x10, ..ZERO }.arcs() && ForcedMove { mode: 10, ..ZERO }.arcs());
    }

    #[test]
    fn a_launch_flies_as_long_as_a_jump_of_its_height() {
        let v = WITHDRAWAL.launch([0.0; 3], [0.0, 0.0, 8.0]).unwrap();
        // 0.7906 s and 12.65 m/s up (§3.3).
        assert!((v[1] - 12.649).abs() < 1e-2 && (v[2] - 8.0 / 0.790_57).abs() < 1e-2, "{v:?}");
        // Stalker Clone (38973): flat, 3 m in a quarter second.
        let clone = ForcedMove { mode: 12, duration_ms: 250, ..ZERO };
        assert_eq!(clone.launch([0.0; 3], [3.0, 0.0, 0.0]), Some([12.0, 0.0, 0.0]));
        assert_eq!(ForcedMove { duration_ms: 0, ..clone }.launch([0.0; 3], [3.0, 0.0, 0.0]), None);
    }

    #[test]
    fn it_faces_its_way_or_its_caster() {
        let yaw = |mode, flags, caster| ForcedMove { mode, flags, ..ZERO }.yaw([0.0; 3], [0.0, 0.0, -5.0], caster);
        let close = |a: Option<f32>, b: f32| a.is_some_and(|a| (a - b).abs() < 1e-4);
        assert_eq!(yaw(3, 0, None), None);
        assert!(close(yaw(3, 8, None), 0.0));
        // Pushed back it still faces what pushed it.
        assert!(close(yaw(4, 8, None).map(f32::abs), std::f32::consts::PI));
        assert!(close(yaw(3, 0xc, Some([-3.0, 0.0, 0.0])), std::f32::consts::FRAC_PI_2));
    }

    #[test]
    fn a_vortex_draws_in_and_stops_at_its_middle() {
        let hole = VectorSlide { mode: 0, speed: 4.0 };
        let of = |v: VectorSlide, origin| v.velocity([0.0; 3], origin, [0.0, 0.0, -1.0], 0.1);
        assert_eq!(of(hole, [10.0, 5.0, 0.0]), [4.0, 0.0, 0.0]);
        assert_eq!(of(hole, [0.2, 0.0, 0.0]), [2.0, 0.0, 0.0]);
        assert_eq!(of(hole, [0.0; 3]), [0.0; 3]);
        assert_eq!(of(VectorSlide { speed: -8.0, ..hole }, [0.2, 0.0, 0.0]), [-8.0, 0.0, 0.0]);
        assert_eq!(of(VectorSlide { mode: 1, ..hole }, [10.0, 0.0, 0.0]), [0.0, 0.0, -4.0]);
    }

    #[test]
    fn the_rows_are_read_by_their_type() {
        let names = ["ID", "effectType", "dataBits00", "dataBits01", "dataBits02", "dataBits03", "dataBits04", "dataBits05",
            "dataBits06", "dataBits07", "dataBits08"];
        let f = f32::to_bits;
        let t = tbl("Spell4Effects", &names, &[
            &[1, 3, 3, f(20.0), f(20.0), 500, 0, 0, f(4.0), 0, 0],
            &[2, 142, 0, f(4.0), 1, 0, 0, 0, 0, 0, 0],
            &[3, 8, 3, f(20.0), f(20.0), 500, 0, 0, 0, 0, 0],
        ]);
        let all = ForcedMoves::from_tbl(&t).unwrap();
        assert_eq!((all.forced(1), all.forced(2), all.forced(3)), (Some(LEAP), None, None));
        assert_eq!((all.slide(1), all.slide(2)), (None, Some(VectorSlide { mode: 0, speed: 4.0 })));
    }
}
