//! `openstar --ui-bench <units> [<frames>] [<Creature2 id>,...]`: what the in-game UI's frame costs with that many
//! units in view, offline and with no window. The stock addons run as in the window client ([`crate::lua_host`]), up to
//! the draw list; only the renderer and the scene are missing (the nameplates hang from the units' own places, not from
//! their models' points).
//!
//! The units are registered by the message a server would send, all in one frame, in rows before a camera that keeps
//! turning, so every nameplate moves each frame. The frames come 60 a second, as the addons' timers go by the clock. It prints the
//! frame that made the units, the worst of the second after it, and the steady frames. `OPENSTAR_FRAME_PROFILE=<frames>` adds
//! the phases, `OPENSTAR_LUA_PROFILE=<frames>` the addons.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openstar_lua::{ScreenPoint, UnitState, WorldView};
use openstar_protocol::commands::{set_position, set_rotation};
use openstar_protocol::wire::{
    AnyMessage, PathInitialization, RegisterUnitCreature, RegisterUnitEntries88, RegisterUnitEntries88Body,
    RegisterUnitEntries88Tag0, RegisterUnitKindBody, RegisterWorldUnit,
};
use openstar_vfs::FileSystem;

use crate::ingame_ui::{GameState, GameTablesLoad};
use crate::lua_host::LuaHost;
use crate::play::OFFLINE_PLAYER;
use crate::{frame_profile, play};

const SCREEN: (f32, f32) = (1920.0, 1080.0);
const FRAME: Duration = Duration::from_micros(16_667);
/// Townsfolk and what lives round them, by the test server's Gallow: friends, neutrals and foes.
const CREATURES: [u32; 8] = [17752, 45056, 20360, 17779, 17643, 61624, 15640, 35429];

/// A camera at the player's head.
struct Camera(glam::Mat4);

impl Camera {
    fn turned(yaw: f32) -> Camera {
        let eye = glam::Vec3::new(0.0, 3.0, 8.0);
        let view = glam::Mat4::from_rotation_y(yaw) * glam::Mat4::from_translation(-eye);
        Camera(glam::Mat4::perspective_rh(1.0, SCREEN.0 / SCREEN.1, 0.1, 1000.0) * view)
    }
}

impl WorldView for Camera {
    fn attachment(&self, _unit: u32, _id: u32) -> Option<[f32; 3]> {
        None
    }
    fn project(&self, at: [f32; 3]) -> ScreenPoint {
        play::screen_point(self.0, SCREEN, at)
    }
}

/// The in-game UI over a store of units.
struct Bench {
    game: GameState,
    lua: LuaHost,
    /// Where the units but the player stand.
    places: Vec<(u32, [f32; 3])>,
    frame_no: u32,
}

impl Bench {
    /// `n` frames, 60 a second, and how long each took.
    fn frames(&mut self, n: u32) -> Vec<Duration> {
        (0..n)
            .map(|_| {
                let took = self.frame();
                std::thread::sleep(FRAME.saturating_sub(took));
                took
            })
            .collect()
    }

    fn frame(&mut self) -> Duration {
        let start = Instant::now();
        frame_profile::frame_start();
        self.game.tick([0.0; 3], Some(0));
        self.game.units.set_unit_positions(self.places.iter().copied());
        let camera = Camera::turned((self.frame_no as f32 * 0.01).sin() * 0.3);
        self.frame_no += 1;
        {
            let _t = frame_profile::span("lua frame");
            {
                let _t = frame_profile::span("  lua: unit events");
                self.lua.fire_unit_events();
            }
            self.lua.frame(SCREEN.0, SCREEN.1, Some(&camera), None);
        }
        self.lua.take_sounds();
        self.game.units.drain_requests();
        self.lua.end_frame();
        start.elapsed()
    }

    /// The `i`th unit, a creature hurt enough for its nameplate to show a health bar.
    fn register(&mut self, i: u32, creature: u32) {
        let at = [(i % 20) as f32 * 1.5 - 15.0, 0.0, -((i / 20) as f32) * 2.0];
        self.places.push((1000 + i, at));
        let body = RegisterUnitCreature { creature_record_id: creature, ..Default::default() };
        let health = RegisterUnitEntries88Body::Tag0(RegisterUnitEntries88Tag0 { value_0: 100 });
        self.game.units.apply(&AnyMessage::RegisterWorldUnit(RegisterWorldUnit {
            unit_id: 1000 + i,
            kind_body_08: RegisterUnitKindBody::NonPlayer(body),
            entries_98: vec![set_position(at, false), set_rotation([0.0; 3], false)],
            entries_88: vec![RegisterUnitEntries88 { stat: 0, body: health }],
            field_d4: self.game.units.creature_faction(creature) as u16,
            ..Default::default()
        }));
    }
}

/// The times of some frames, as a line.
fn summary(what: &str, mut frames: Vec<Duration>) {
    frames.sort_unstable();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let Some(&max) = frames.last() else { return };
    let avg = frames.iter().sum::<Duration>() / frames.len() as u32;
    let (median, p99) = (frames[frames.len() / 2], frames[frames.len() * 99 / 100]);
    println!("{what:<24} avg {:7.2} ms  median {:7.2} ms  p99 {:7.2} ms  max {:7.2} ms", ms(avg), ms(median), ms(p99), ms(max));
}

pub fn run(fs: Arc<FileSystem>, args: &[String]) -> anyhow::Result<()> {
    let number = |i: usize| args.get(i).and_then(|a| a.parse::<u32>().ok());
    let Some(count) = number(0) else { anyhow::bail!("usage: --ui-bench <units> [<frames>] [<Creature2 id>,...]") };
    let frames = number(1).unwrap_or(600);
    let creatures: Vec<u32> = args.get(2).map_or_else(Vec::new, |a| a.split(',').filter_map(|c| c.parse().ok()).collect());
    let creatures = if creatures.is_empty() { CREATURES.to_vec() } else { creatures };

    let game = GameState::new(Some(&fs), GameTablesLoad::new(Some(Arc::clone(&fs))).take());
    game.info.world_id.set(51);
    game.units.set_current_world(51);
    game.info.loaded.set(true);
    let player = UnitState {
        kind: 20,
        name: "Offline Player".into(),
        level: 1,
        scaled_level: 1,
        faction: 167,
        initial_faction: 167,
        ..Default::default()
    };
    game.units.insert(OFFLINE_PLAYER, player);
    game.units.set_player(Some(OFFLINE_PLAYER));
    // PathTracker fails without one (see `main.rs`).
    game.units.apply(&AnyMessage::PathInitialization(PathInitialization {
        active_path: 0,
        path_xp: [0; 4],
        unlocked_paths: 1,
        last_change_days: 0.0,
    }));
    let mut lua = LuaHost::new(Some(Arc::clone(&fs)), |line| log::info!("{line}"));
    lua.enter_world(Rc::clone(&game.units), Rc::clone(&game.info), Rc::clone(&game.items), |line| log::info!("{line}"));

    let mut bench = Bench { game, lua, places: Vec::new(), frame_no: 0 };
    bench.frames(240);
    summary("no units", bench.frames(frames));
    for i in 0..count {
        bench.register(i, creatures[i as usize % creatures.len()]);
    }
    summary("the frame that made them", bench.frames(1));
    summary("the second after", bench.frames(60));
    summary("steady", bench.frames(frames));
    let shown = bench.lua.debug_eval(
        "local n, all = 0, 0 for _, t in pairs(Apollo.GetAddon('Nameplates').arUnit2Nameplate) do all = all + 1 \
         if t.bShow then n = n + 1 end end return n .. ' of ' .. all .. ' nameplates shown'",
    );
    println!("{shown}, {} quads", bench.lua.with_draw_data(|list, _| list.quads.len()));
    Ok(())
}
