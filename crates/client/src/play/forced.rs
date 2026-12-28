//! The player's forced moves in the window (`spec/rules/forced-movement.md` §3): a spell's leap, blink, launch, push or
//! pull, which the player's own client carries out against the world and tells the server of. The rules are
//! `openstar_rules::forced_move`'s, which of a cast's effects they are `openstar_lua::forced_move`'s, and the way through
//! the world [`crate::forced_move`]'s.

use std::time::{Duration, Instant};

use glam::Vec3;
use openstar_lua::forced_move::MoveCause;
use openstar_lua::openstar_rules::forced_move::{Parties, Place};
use openstar_lua::Units;
use openstar_protocol::commands::{put_batch, way_batch, Turning, WayKey};
use openstar_protocol::wire::EntityCommand;

use super::{in_air, tile_is_in, Motion, WorldSession};
use crate::collision::{Body, Mover, WorldTriangles};
use crate::collision::floor_under;
use crate::forced_move::{at, carry, random, Outcome, FALLS, IN_ARC, NEAR_GROUND, ON_GROUND};

/// A way the unit is on, the keys locked until its end (unit `+0xdf4`).
#[derive(Debug, Clone)]
struct Under {
    way: Vec<WayKey>,
    began: Instant,
    /// The yaw it starts with, and how fast it turns (rad/s).
    yaw: f32,
    spin: f32,
}

/// What spells make the player do.
#[derive(Debug, Default)]
pub(super) struct PlayerForced {
    /// Those whose delay is not over.
    due: Vec<(Instant, MoveCause)>,
    now: Option<Under>,
    /// One just threw the figure: it goes into the jump's motion.
    pub thrown: bool,
    /// What the server is to be told of them.
    told: Vec<Vec<EntityCommand>>,
}

impl PlayerForced {
    /// Whether a way has the unit, and the keys do not.
    pub fn is_under_way(&self) -> bool {
        self.now.is_some()
    }

    pub fn stop(&mut self) {
        *self = PlayerForced::default();
    }

    /// The batches to send, once.
    pub fn take_told(&mut self) -> Vec<Vec<EntityCommand>> {
        std::mem::take(&mut self.told)
    }
}

impl WorldSession {
    /// A spell makes the player move: at once, as the client does inside the message's handler, or once its delay is over.
    pub(super) fn forced_by(&mut self, cause: MoveCause) {
        match cause.delay_ms {
            0 => self.force(&cause),
            ms => self.forced.due.push((Instant::now() + Duration::from_millis(ms.into()), cause)),
        }
    }

    /// Those whose delay is over begin.
    ///
    /// **PROVISIONAL**: also when their cast is over by then.
    pub(super) fn begin_forced(&mut self) {
        let now = Instant::now();
        while let Some(i) = self.forced.due.iter().position(|d| d.0 <= now) {
            let (_, cause) = self.forced.due.remove(i);
            self.force(&cause);
        }
    }

    /// `CSpellEffectForcedMove::OnApply` (`FUN_1405d6c10`): nothing for a unit that is not the player's to move.
    fn force(&mut self, cause: &MoveCause) {
        let from = self.position;
        if self.loading || !self.has_control() || !tile_is_in(&self.areas, &mut self.collision, self.near.ids(), from) {
            return;
        }
        let rule = cause.rule;
        let place = |unit: u32| {
            let radius = self.entities.radius(unit).unwrap_or(crate::telegraph::HIT_RADIUS);
            self.entities.place(unit).map(|p| Place { at: p.0.to_array(), radius })
        };
        let anchor = match cause.anchor.map(place) {
            Some(None) => return log::debug!(target: "move", "forced move {}: its anchor is not here", cause.effect_id),
            anchor => anchor.flatten(),
        };
        let ours = self.steering.or(self.unit);
        let radius = ours.and_then(|u| self.entities.radius(u)).unwrap_or(crate::telegraph::HIT_RADIUS);
        let caster = if ours == Some(cause.caster) { None } else { place(cause.caster).map(|p| p.at) };
        let who = Parties {
            mover: Place { at: from.to_array(), radius },
            facing: [-self.yaw.sin(), 0.0, -self.yaw.cos()],
            velocity: [self.velocity.x, self.body.fall_speed, self.velocity.z],
            anchor,
        };
        let Some(to) = rule.destination(&who, random()).map(Vec3::from) else { return };
        // Nothing is known of what stands there yet.
        if !tile_is_in(&self.areas, &mut self.collision, self.near.ids(), to) {
            return log::debug!(target: "move", "forced move {} to {to:.2}: not loaded", cause.effect_id);
        }
        let world = WorldTriangles { areas: &self.areas, props: &self.collision };
        let (weight, grip) = (self.drive_by.weight(), self.drive_by.grip);
        let mover = Mover { gravity: weight, pull: weight, grip, ..self.mover };
        let outcome = carry(&rule, &mover, from, to, &world);
        log::debug!(target: "move", "forced move {} from {from:.2} to {to:.2}: {outcome:.2?}", cause.effect_id);
        let Some(outcome) = outcome else { return };
        // **PROVISIONAL**: the camera stays as it was, and with it the player faces their old way once they walk on.
        self.yaw = rule.yaw(from.to_array(), to.to_array(), caster).unwrap_or(self.yaw);
        self.dash.stop();
        self.forced.now = None;
        self.slide = None;
        let now = self.started.elapsed().as_millis() as u32;
        let shown = now.wrapping_add(2 * self.interval.as_millis() as u32);
        let told = match outcome {
            Outcome::Put(at) => {
                let stands = floor_under(&world, at + Vec3::Y, 1.0 + NEAR_GROUND).is_some();
                self.put(at);
                self.velocity = Vec3::ZERO;
                // In the air it falls from there, and lands as from the jump or the fall it was in: the batch of a blink
                // has no state (§3.1). **PROVISIONAL**: that it leaves the jump flag alone.
                self.body.grounded = stands;
                if stands {
                    (self.jumping, self.double_jumped) = (false, false);
                }
                put_batch(shown, at.to_array(), [0.0; 3], self.yaw)
            }
            Outcome::Thrown(v) => {
                self.body = Body { position: from, fall_speed: v.y, ..Default::default() };
                self.velocity = v.with_y(0.0);
                (self.jumping, self.double_jumped, self.forced.thrown) = (true, false, true);
                self.air_time = self.air_time.max(0.5);
                put_batch(shown, from.to_array(), v.to_array(), self.yaw)
            }
            Outcome::Way(mut way) => {
                // Off the ground in a jump it stays in it until the way comes to the ground (**PROVISIONAL**, as the
                // bits are).
                if self.jumping {
                    way.iter_mut().filter(|k| k.state == FALLS).for_each(|k| k.state |= IN_ARC);
                }
                self.double_jumped = false;
                let spin = rule.spin();
                let turning = (spin != 0.0).then_some(Turning { duration_ms: rule.duration_ms, speed: spin });
                let keys: Vec<WayKey> = way.iter().map(|k| WayKey { time: now.wrapping_add(k.time), ..*k }).collect();
                let told = way_batch(shown, &keys, rule.keeps_velocity(), self.yaw, turning);
                self.velocity = Vec3::ZERO;
                self.forced.now = Some(Under { way, began: Instant::now(), yaw: self.yaw, spin });
                told
            }
        };
        if !self.offline {
            self.forced.told.push(told);
        }
    }

    /// The frame of a way in place of the walk's; what the figure does on it.
    pub(super) fn carried(&mut self, dt: f32) -> Motion {
        let Some(under) = &self.forced.now else { return Motion::Idle };
        let gone = under.began.elapsed();
        let end = under.way.last().map_or(0, |k| k.time);
        let ms = (gone.as_millis() as u32).min(end);
        let (position, state) = at(&under.way, ms).unwrap_or((self.position, ON_GROUND));
        self.yaw = under.yaw + under.spin * ms as f32 * 1e-3;
        self.position = position;
        self.body = Body { position, grounded: state == ON_GROUND, ..Default::default() };
        (self.move_target, self.move_input) = (Vec3::ZERO, false);
        self.air_time = if state == ON_GROUND { 0.0 } else { self.air_time + dt };
        self.falling = None;
        self.jumping = state & IN_ARC != 0;
        if ms >= end {
            self.forced.now = None;
            // The server is told of where it stands like of any other step.
            self.sent = None;
        }
        self.settle_figure(dt);
        self.state = state | self.wet();
        self.going = 0.0;
        // **PROVISIONAL**: a move along the ground leaves the figure to the spell's own animation.
        let air = (state != ON_GROUND).then_some(self.air_time);
        let motion = if self.steering.is_some() { Motion::Idle } else { in_air(self.motion, self.jumping, air, Motion::Idle) };
        self.gear = super::gear_of(motion);
        motion
    }

    /// The velocity of the fields that drag the player along (`FUN_1403a25c0`, `spec/rules/forced-movement.md` §2.4), on
    /// top of their own.
    pub(super) fn dragged(&self, units: Option<&Units>, dt: f32) -> Vec3 {
        let Some(units) = units else { return Vec3::ZERO };
        let at = self.position.to_array();
        let of = |(slide, caster): (openstar_lua::openstar_rules::forced_move::VectorSlide, u32)| {
            let (origin, yaw) = self.entities.place(caster)?;
            Some(Vec3::from(slide.velocity(at, origin.to_array(), [-yaw.sin(), 0.0, -yaw.cos()], dt)))
        };
        units.vector_slides().into_iter().filter_map(of).sum()
    }
}
