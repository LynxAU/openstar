//! The sequences of the camera's own model, `Art\Camera\Camera_Shake.m3`, laid over the view (`spec/rules/camera.md`
//! §8): the shake of a hit on the player (`FUN_14045e9e0`), and the `VisualEffect` rows of type 2 (`FUN_1405767d0`), the
//! dash's wider view among them. [`crate::world_camera`] applies the pose they give.
//!
//! The model has one camera, whose bone they move and whose field of view they change. They play on channels like a
//! unit's (`FUN_1402f80c0`), and all that play share the bone: with a stand on channel 0 that never ends, one alone moves
//! the camera half as far as its tracks say (`FUN_1402f02e0`, `spell-animation.md` §4).

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::{Mat4, Quat, Vec3};
use openstar_lua::openstar_rules::spell_visual::CameraPlay;
use openstar_vfs::m3::{Animation, Bone, Camera, Model};
use openstar_vfs::FileSystem;

use crate::backdrop::{prop_pose, sample_scalar};
use crate::cast_anim::EffectCommand;
use crate::scene::EventDelay;

const MODEL: &str = "ClientData://Art/Camera/Camera_Shake.m3";
/// The model's camera the view takes (`0x1405d0f84`).
const CAMERA: u16 = 2;
/// The stand, on channel 0 from the start (`FUN_14062b8a0`).
const SEQ_STAND: u16 = 150;
/// The channel of the player's wounds, and those a visual effect takes the first free one of (`0x14071b5f4`).
///
/// **PROVISIONAL**: with none free, the client has the effect of the highest priority on channel 4; here none more plays.
const WOUND_CHANNEL: u32 = 5;
const EFFECT_CHANNELS: [u32; 7] = [1, 2, 3, 6, 7, 8, 9];
/// How long a channel that is cleared takes to fade out (`FUN_1402f80c0`).
const CLEAR_BLEND_MS: f32 = 150.0;
/// How many of the sequences on a bone count (`FUN_1402f02e0`).
const MOST_SHARES: usize = 4;

/// What the sequences do to the view, in the camera's own axes: x right, y up, z back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shake {
    pub offset: Vec3,
    pub turn: Quat,
    /// The camera's vertical field of view (degrees), for a `camera.fovY` of 50.
    pub fov_y_deg: f32,
}

impl Default for Shake {
    fn default() -> Self {
        Shake { offset: Vec3::ZERO, turn: Quat::IDENTITY, fov_y_deg: 50.0 }
    }
}

/// The model, as far as it is needed.
struct Rig {
    bones: Arc<Vec<Bone>>,
    camera: Camera,
    sequences: Vec<Animation>,
}

impl Rig {
    fn load(fs: &FileSystem) -> anyhow::Result<Rig> {
        let model = Model::parse(&fs.read(MODEL)?)?;
        let camera = model.camera(CAMERA).cloned();
        Ok(Rig {
            camera: camera.ok_or_else(|| anyhow::anyhow!("no camera {CAMERA}"))?,
            bones: model.bones,
            sequences: model.animations,
        })
    }

    fn sequence(&self, id: u16) -> Option<Animation> {
        self.sequences.iter().find(|a| a.sequence_id == id).copied()
    }

    /// The camera at `t_ms` on the model's timeline.
    fn pose(&self, t_ms: f32) -> Shake {
        let bone = prop_pose(&self.bones, t_ms).get(self.camera.bone).copied().unwrap_or(Mat4::IDENTITY);
        let (_, turn, offset) = bone.to_scale_rotation_translation();
        let fov = sample_scalar(&self.camera.fov, t_ms).map_or(Shake::default().fov_y_deg, f32::to_degrees);
        Shake { offset, turn, fov_y_deg: fov }
    }
}

/// One sequence on a channel, or its clearing (`None`).
#[derive(Debug, Clone, Copy)]
struct Layer {
    sequence: Option<Animation>,
    age_ms: f32,
    blend_ms: f32,
}

impl Layer {
    /// How far it has faded in.
    fn weight(&self) -> f32 {
        if self.age_ms >= self.blend_ms { 1.0 } else { self.age_ms / self.blend_ms }
    }

    /// Whether its sequence has come to its end, where it stays.
    fn ended(&self) -> bool {
        self.sequence.is_some_and(|s| !s.loops() && self.age_ms >= s.duration_ms() as f32)
    }

    /// Its time on the model's timeline.
    fn time(&self, s: &Animation) -> f32 {
        let length = s.duration_ms() as f32;
        let at = if s.loops() && length > 0.0 { self.age_ms % length } else { self.age_ms.min(length) };
        s.start_ms as f32 + at
    }
}

/// A visual effect on the camera.
struct Effect {
    cast: u32,
    play: CameraPlay,
    /// Time left until it starts, and once it has, until it ends; not for one its cast ends.
    wait_ms: f32,
    left_ms: Option<f32>,
    /// The channel it plays on.
    channel: Option<u32>,
}

/// The camera's model and what plays on it.
pub struct CameraShake {
    rig: Option<Rig>,
    channels: BTreeMap<u32, Vec<Layer>>,
    effects: Vec<Effect>,
}

impl CameraShake {
    pub fn new(fs: &FileSystem) -> CameraShake {
        CameraShake::of(Rig::load(fs).map_err(|e| log::warn!("{MODEL}: {e:#}")).ok())
    }

    fn of(rig: Option<Rig>) -> CameraShake {
        let mut shake = CameraShake { rig, channels: BTreeMap::new(), effects: Vec::new() };
        shake.play(0, SEQ_STAND);
        shake
    }

    /// Forget every effect (a world change).
    pub fn clear(&mut self) {
        self.effects.clear();
        self.channels.retain(|&channel, _| channel == 0);
    }

    /// The player was hit: `sequence` is the wound's ([`openstar_rules::camera::wound_sequence`]). One still playing goes
    /// on.
    ///
    /// [`openstar_rules::camera::wound_sequence`]: openstar_lua::openstar_rules::camera::wound_sequence
    pub fn wound(&mut self, sequence: u16) {
        self.play(WOUND_CHANNEL, sequence);
    }

    /// Take what the casts did to the camera; `event_ms` is when a caster's animation event falls, ms.
    pub fn apply(&mut self, commands: &[EffectCommand], event_ms: impl Fn(&EventDelay, u16) -> Option<f32>) {
        for command in commands {
            match command {
                EffectCommand::Shake { cast, play, event, seed } => {
                    let event_ms = event.as_ref().and_then(|e| event_ms(e, *seed)).unwrap_or(0.0);
                    let wait_ms = play.delay_ms as f32 + event_ms;
                    self.effects.push(Effect { cast: *cast, play: *play, wait_ms, left_ms: None, channel: None });
                }
                EffectCommand::Stop { cast } => self.end(|e| e.cast == *cast && e.play.duration_ms.is_none()),
                EffectCommand::End { cast } | EffectCommand::Cut { cast } => self.end(|e| e.cast == *cast),
                EffectCommand::Play { .. } | EffectCommand::Place { .. } => {}
            }
        }
    }

    fn end(&mut self, ends: impl Fn(&Effect) -> bool) {
        let channels: Vec<u32> = self.effects.iter().filter(|e| ends(e)).filter_map(|e| e.channel).collect();
        self.effects.retain(|e| !ends(e));
        channels.into_iter().for_each(|c| self.stop(c));
    }

    /// `dt` seconds on: the view's shake now.
    pub fn tick(&mut self, dt: f32) -> Shake {
        let dt_ms = dt.max(0.0) * 1000.0;
        for layer in self.channels.values_mut().flatten() {
            layer.age_ms += dt_ms;
        }
        // An effect ends on the frame after its time, one with none after the frame it started on (`FUN_14071a070`).
        for e in &mut self.effects {
            match &mut e.left_ms {
                Some(left) => *left -= dt_ms,
                None => e.wait_ms -= dt_ms,
            }
        }
        self.end(|e| e.left_ms.is_some_and(|left| left <= 0.0));
        for i in 0..self.effects.len() {
            let e = &self.effects[i];
            if e.channel.is_some() || e.wait_ms > 0.0 {
                continue;
            }
            let (sequence, duration) = (e.play.sequence, e.play.duration_ms);
            let free = EFFECT_CHANNELS.into_iter().find(|&c| self.is_free(c));
            log::debug!("camera sequence {sequence} on channel {free:?} for {duration:?} ms");
            if let Some(channel) = free {
                self.play(channel, sequence);
            }
            // With no channel it is gone at its end all the same.
            let e = &mut self.effects[i];
            (e.channel, e.left_ms) = (free.or(Some(u32::MAX)), duration.map(|ms| ms as f32));
        }
        for layers in self.channels.values_mut() {
            // What one fully in covers is gone, and a channel that has cleared (`FUN_1402f1f50`).
            if let Some(i) = layers.iter().rposition(|l| l.weight() >= 1.0) {
                layers.drain(..i);
                if layers.len() == 1 && layers[0].sequence.is_none() {
                    layers.clear();
                }
            }
        }
        self.pose()
    }

    /// Whether nothing plays on `channel`, or it is being cleared (`FUN_140640ee0`).
    fn is_free(&self, channel: u32) -> bool {
        self.channels.get(&channel).and_then(|l| l.last()).is_none_or(|l| l.sequence.is_none())
    }

    /// Play `sequence` on `channel`, if the model has it and it does not play there already (`FUN_1402f80c0`).
    fn play(&mut self, channel: u32, sequence: u16) {
        let Some(sequence) = self.rig.as_ref().and_then(|r| r.sequence(sequence)) else { return };
        let layers = self.channels.entry(channel).or_default();
        let playing = layers.last().filter(|l| !l.ended()).and_then(|l| l.sequence);
        if playing.is_none_or(|p| p.sequence_id != sequence.sequence_id) {
            layers.push(Layer { sequence: Some(sequence), age_ms: 0.0, blend_ms: sequence.blend_ms.into() });
        }
    }

    /// Clear `channel`.
    fn stop(&mut self, channel: u32) {
        if let Some(layers) = self.channels.get_mut(&channel).filter(|l| l.last().is_some_and(|l| l.sequence.is_some())) {
            layers.push(Layer { sequence: None, age_ms: 0.0, blend_ms: CLEAR_BLEND_MS });
        }
    }

    /// The camera as the sequences leave it. They all have the same priority, so each has as much of it as its share of
    /// its channel, over the sum of them.
    fn pose(&self) -> Shake {
        let Some(rig) = &self.rig else { return Shake::default() };
        let mut shares: Vec<(f32, f32)> = Vec::new();
        for layers in self.channels.values() {
            let mut left = 1.0;
            for layer in layers.iter().rev() {
                let share = layer.weight() * left;
                left -= share;
                if let Some(s) = layer.sequence.filter(|_| share > 1e-5) {
                    shares.push((share, layer.time(&s)));
                }
            }
        }
        shares.sort_by(|a, b| b.0.total_cmp(&a.0));
        shares.truncate(MOST_SHARES);
        // From the weakest up, each takes its part of what it and those under it have.
        let mut sum = 0.0;
        let mut all = Shake::default();
        for (share, at) in shares.into_iter().rev() {
            sum += share;
            let (pose, takes) = (rig.pose(at), share / sum);
            all = Shake {
                offset: all.offset.lerp(pose.offset, takes),
                turn: all.turn.slerp(pose.turn, takes),
                fov_y_deg: all.fov_y_deg + (pose.fov_y_deg - all.fov_y_deg) * takes,
            };
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WOUND: u16 = 7717;

    /// A model with a stand, a wound that throws the camera 0.1 m up after 50 ms and is over at 200, a dash that widens
    /// the view by 10° after 100 ms, and a loop that keeps it 0.2 m to the right.
    fn shake() -> CameraShake {
        let bone = |parent, translation| Bone {
            id: 0xFFFF, name_hash: 0, parent, flags: 0, render_state: 0, scale: Vec::new(), scale_divisor: Vec::new(),
            translation, rotation: Vec::new(), bind: Mat4::IDENTITY.to_cols_array(),
            inverse_bind: Mat4::IDENTITY.to_cols_array(), bind_position: [0.0; 3],
        };
        let at = |t, x, y| (t, [x, y, 0.0]);
        let track = vec![
            at(0, 0.0, 0.0), at(1000, 0.0, 0.0), at(1050, 0.0, 0.1), at(1200, 0.0, 0.0), at(2999, 0.0, 0.0),
            at(3000, 0.2, 0.0), at(3400, 0.2, 0.0),
        ];
        let rad = |deg: f32| deg.to_radians();
        let camera = Camera {
            id: CAMERA, bone: 1, aspect: 1.0,
            fov: vec![(0, rad(50.0)), (2000, rad(50.0)), (2100, rad(60.0)), (2300, rad(50.0))],
            orthographic: false, ortho_size: 0.1, near: 0.1, far: 1.0,
        };
        let sequence = |sequence_id, flags, blend_ms, start_ms, end_ms| Animation {
            sequence_id, flags, blend_ms, start_ms, end_ms, ..Default::default()
        };
        let sequences = vec![
            sequence(SEQ_STAND, 0, 600, 0, 33), sequence(WOUND, 0, 0, 1000, 1200), sequence(5437, 0, 0, 2000, 2300),
            sequence(1545, 1, 150, 3000, 3400),
        ];
        let bones = Arc::new(vec![bone(None, Vec::new()), bone(Some(0), track)]);
        let mut shake = CameraShake::of(Some(Rig { bones, camera, sequences }));
        shake.tick(1.0);
        shake
    }

    fn effect(sequence: u16, duration_ms: Option<u32>) -> EffectCommand {
        let play = CameraPlay { unit: 1, sequence, delay_ms: 0, event: 0, duration_ms, range: [0.0; 2] };
        EffectCommand::Shake { cast: 7, play, event: None, seed: 0 }
    }

    #[test]
    fn a_wound_shares_the_camera_with_the_stand() {
        let mut s = shake();
        assert!(s.tick(0.0).offset == Vec3::ZERO);
        s.wound(WOUND);
        assert!((s.tick(0.05).offset.y - 0.05).abs() < 1e-5, "half of the 0.1 m");
        // Hit again meanwhile it goes on; hit after it is over it starts again.
        s.wound(WOUND);
        assert!((s.tick(0.075).offset.y - 0.025).abs() < 1e-5);
        assert_eq!(s.tick(0.1).offset, Vec3::ZERO);
        s.wound(WOUND);
        assert!((s.tick(0.05).offset.y - 0.05).abs() < 1e-5);
        // One the model has not does nothing.
        s.wound(1);
        assert!(s.tick(0.0).offset.y > 0.04);
    }

    #[test]
    fn an_effect_with_no_time_fades_from_its_first_frame() {
        let mut s = shake();
        s.apply(&[effect(5437, Some(0))], |_, _| None);
        assert!((s.tick(0.0).fov_y_deg - 50.0).abs() < 1e-3);
        // Half of the fade out: half a share beside the stand's whole one, of 7.5° at that time.
        s.tick(0.0);
        let half = s.tick(0.075).fov_y_deg;
        assert!((half - 52.5).abs() < 1e-3, "{half}");
        assert!((s.tick(0.1).fov_y_deg - 50.0).abs() < 1e-3);
        assert!(s.effects.is_empty() && s.is_free(1));
    }

    #[test]
    fn a_cast_keeps_its_loop_until_it_ends() {
        let mut s = shake();
        s.apply(&[effect(1545, None)], |_, _| None);
        s.tick(0.0);
        assert!((s.tick(5.0).offset.x - 0.1).abs() < 1e-5);
        // Two of them, on channels of their own, have two thirds.
        s.apply(&[effect(1545, Some(1000))], |_, _| None);
        s.tick(0.0);
        assert!((s.tick(0.5).offset.x - 0.4 / 3.0).abs() < 1e-5);
        s.tick(0.6);
        assert!((s.tick(0.2).offset.x - 0.1).abs() < 1e-5);
        s.apply(&[EffectCommand::Stop { cast: 7 }], |_, _| None);
        assert_eq!(s.tick(0.2).offset, Vec3::ZERO);
    }
}
