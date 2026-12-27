//! What the player falls on and runs into, told to the server (0x00FB): the rules are `openstar_rules::fall`'s.
//!
//! **PROVISIONAL**: the client takes what each contact of each of its steps takes off the speed; ours the ground's and the
//! walls' once a frame. What rides over water is hurt by it as by ground, as the client's controller has it.

use glam::Vec3;
use openstar_lua::openstar_rules::fall::{Limits, Scrape, Slide};
use openstar_protocol::wire::FallReport;

/// What this frame's hits come to, and the slide so far.
#[derive(Debug, Default)]
pub(super) struct PlayerFall {
    limits: Option<Limits>,
    scrape: Scrape,
    value: f32,
}

impl PlayerFall {
    /// A new frame, for a unit with `limits`.
    pub fn begin(&mut self, limits: Limits) {
        (self.limits, self.value) = (Some(limits), 0.0);
    }

    /// Something takes `lost` m/s off its speed at once.
    pub fn hit(&mut self, lost: f32) {
        let Some(limits) = self.limits else { return };
        let value = limits.hit(lost);
        if value > 0.0 {
            log::debug!(target: "move", "hit at {lost:.2} m/s, {:.2} to {:.2}: {value:.4}", limits.safe, limits.full);
        }
        self.value += value;
    }

    /// `dt` seconds of a slide at `velocity` with the keys asking for `wanted`, held back by `friction` m/s².
    pub fn slide(&mut self, velocity: Vec3, wanted: Vec3, friction: f32, dt: f32) {
        let slide = Slide { velocity: velocity.to_array(), wanted: wanted.to_array(), friction };
        self.scrape(Some(slide), dt);
    }

    /// `dt` seconds on ground that holds it.
    pub fn stand(&mut self, dt: f32) {
        self.scrape(None, dt);
    }

    fn scrape(&mut self, slide: Option<Slide>, dt: f32) {
        let Some(limits) = self.limits else { return };
        let value = self.scrape.step(slide, &limits, dt);
        if value > 0.0 {
            log::debug!(target: "move", "slid: {value:.4}");
        }
        self.value += value;
    }

    /// Whether the server is to be told this frame.
    pub fn is_due(&self) -> bool {
        self.value > 0.0
    }

    /// What to tell it, once.
    pub fn report(&mut self) -> Option<FallReport> {
        let value = std::mem::take(&mut self.value);
        (value > 0.0).then_some(FallReport { value })
    }
}
