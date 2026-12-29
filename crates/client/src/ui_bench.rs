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
    /// The stock addons with a level 1 player in Eastern, and nobody else.
    fn new(fs: &Arc<FileSystem>) -> Bench {
        let game = GameState::new(Some(fs), GameTablesLoad::new(Some(Arc::clone(fs))).take());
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
        let mut lua = LuaHost::new(Some(Arc::clone(fs)), |line| log::info!("{line}"));
        lua.enter_world(Rc::clone(&game.units), Rc::clone(&game.info), Rc::clone(&game.items), |line| log::info!("{line}"));

        Bench { game, lua, places: Vec::new(), frame_no: 0 }
    }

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
    // The stock addons alone, and nothing of the made-up session saved.
    crate::user_data::only_a_given_folder();
    let number = |i: usize| args.get(i).and_then(|a| a.parse::<u32>().ok());
    let Some(count) = number(0) else { anyhow::bail!("usage: --ui-bench <units> [<frames>] [<Creature2 id>,...]") };
    let frames = number(1).unwrap_or(600);
    let creatures: Vec<u32> = args.get(2).map_or_else(Vec::new, |a| a.split(',').filter_map(|c| c.parse().ok()).collect());
    let creatures = if creatures.is_empty() { CREATURES.to_vec() } else { creatures };

    let mut bench = Bench::new(&fs);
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

#[cfg(test)]
mod tests {
    use openstar_protocol::wire::*;

    use super::*;

    /// The stock addons take what the server says of hazards, the maps, friends, speech, titles and `/who`, without a Lua
    /// error. Needs game data: `OPENSTAR_DATA_PATH=<Patch> cargo test -p openstar-client -- --ignored stock_addons_take`.
    #[test]
    #[ignore]
    fn stock_addons_take_the_messages_about_the_world_and_friends() {
        let fs = FileSystem::mount(std::env::var("OPENSTAR_DATA_PATH").expect("OPENSTAR_DATA_PATH")).unwrap();
        let mut b = Bench::new(&Arc::new(fs));
        b.frames(120);
        let errors = |b: &Bench| b.lua.addon_errors();
        let before = errors(&b);
        b.game.units.entered_world();
        b.register(0, CREATURES[0]);
        b.frames(10);
        // The server sends the friends at login, before any window opens.
        b.game.units.apply(&FriendshipSnapshot::default().into());
        b.frames(3);
        // Every window that listens is open, as their handlers do little otherwise.
        let open = b.lua.debug_eval(
            "Event_FireGenericEvent('ToggleZoneMap') Event_FireGenericEvent('ToggleSocialWindow') return 'open'",
        );
        assert_eq!(open, r#"String("open")"#);
        b.frames(30);

        let friend = ItemCharacterIdentity { realm_id: 1, character_id: 9 };
        let entry = |hazard_id| HazardStateEntry {
            hazard_id,
            meter_value: 5.0,
            meter_max: 100.0,
            has_minimap_unit: true,
            minimap_unit_id: 1000,
            ..Default::default()
        };
        let said = |text_id| LocalizedMessage { text_id, ..Default::default() };
        let player = WhoResponseEntry {
            name: "Ana Bee".into(),
            level: 9,
            race_id: 1,
            class_id: 1,
            path_id: 2,
            world_zone_id: 16,
            ..Default::default()
        };
        let messages: Vec<AnyMessage> = vec![
            HazardStateUpdate { entries: (1..=20).map(entry).collect() }.into(),
            HazardNotify { hazard_id: 1, action: 0 }.into(),
            HazardNotify { hazard_id: 2, action: 0 }.into(),
            HazardNotify { hazard_id: 1, action: 2 }.into(),
            HazardNotify { hazard_id: 1, action: 1 }.into(),
            MapTrackedUnitUpdate { tracking_slot_id: 117, pos_x: 1.0, pos_y: 2.0, pos_z: 3.0, world_id: 51 }.into(),
            MapTrackedUnitDisable { tracking_slot_id: 117 }.into(),
            ZoneMapUpdateHexGroup { hex_group_id: 2, tooltip_text_id: 41909, color: 1, visible: true }.into(),
            FriendshipAdded {
                entry: CharacterFriendEntry { friendship_uuid: 7, character: friend.clone(), ..Default::default() },
            }
            .into(),
            CharacterInfoReply {
                character: ChatCharacterIdentity { realm_id: 1, character_id: 9 },
                name: "Ana Bee".encode_utf16().collect(),
                has_class_info: true,
                class_id: 1,
                level: 9,
                ..Default::default()
            }
            .into(),
            RealmNameLookupResponse { realm_id: 1, realm_name: "Entity".into() }.into(),
            FriendshipLocationsResponse { friendship_uuids: vec![7], world_zone_ids: vec![16] }.into(),
            UnitSay { message: said(41909), unit_id: 1000, as_emote: false, bubble_only: false, bubble_range: 0.0 }.into(),
            StoryPanelById { message: said(1) }.into(),
            StoryPanelText { message: said(41912), sound_event_id: 0, window_type: 6, duration_ms: 3000, style: 0 }.into(),
            CountdownTimer { active: true, reason_or_value: 0 }.into(),
            CharacterTitleChange { title_id: 1, alt_alert_text: false, revoked: false }.into(),
            PrerequisiteFailure { prerequisite_id: 1, prerequisite_type_id: 1, wrapper_text_id: 0 }.into(),
            PlayedTimeResponse { creation_filetime: 1 << 57, session_seconds: 1, total_seconds: 2, level_seconds: 3 }.into(),
            WhoResponse { results: vec![player], result: 0 }.into(),
        ];
        // A group with someone of the player's realm, which the player leaves: a suggested friend.
        b.game.units.update(OFFLINE_PLAYER, |u| u.character = Some((1, 1)));
        let me = CharacterIdentity { realm_id: 1, character_id: 1 };
        let member = |character_id, name: &str| GroupMember {
            identity: CharacterIdentity { character_id, ..me.clone() },
            info: GroupMemberInfo { name: name.into(), class_id: 1, level: 9, ..Default::default() },
            ..Default::default()
        };
        let members = vec![member(1, "Offline Player"), member(5, "Cy Dee")];
        let group = GroupInfo { group_id: 7, flags: 1, max_size: 5, members, leader: me.clone(), ..Default::default() };
        let parted = [
            GroupJoined { self_identity: me, group }.into(),
            GroupLeft { group_id: 7, reason: 3 }.into(),
        ];
        // The friends list's tab of them, while they come in.
        let tab = b.lua.debug_eval("Apollo.GetAddon('FriendsList'):DrawList(4) return 'drawn'");
        assert_eq!(tab, r#"String("drawn")"#);
        for m in messages.into_iter().chain(parted) {
            assert!(b.game.units.apply(&m), "{m:?}");
            b.frames(3);
            let new: Vec<String> = errors(&b).into_iter().filter(|e| !before.contains(e)).collect();
            assert!(new.is_empty(), "after {m:?}: {new:?}");
        }
        b.frames(120);
        let new: Vec<String> = errors(&b).into_iter().filter(|e| !before.contains(e)).collect();
        assert!(new.is_empty(), "{new:?}");
        // What the windows made of it.
        let shown = b.lua.debug_eval(
            "local hazards, who = Apollo.GetAddon('Hazards'), Apollo.GetAddon('Who') \
             return tostring(hazards.tHazardWnds[1] == nil and hazards.tHazardWnds[2] ~= nil) .. ' ' .. \
                 #who.tSearchResultsPlayers .. ' ' .. require('FriendshipLib').GetList()[1].strCharacterName .. ' ' .. \
                 Apollo.GetAddon('FriendsList').tWndRefs.wndListContainer:GetChildren()[1]:FindChild('Name'):GetText()",
        );
        assert_eq!(shown, r#"String("true 1 Ana Bee Cy Dee")"#);
        // The unit that spoke keeps its nameplate: no bubble is drawn in its place.
        let plate = b.lua.debug_eval("return Apollo.GetAddon('Nameplates').arUnit2Nameplate[1000].bSpeechBubble");
        assert!(matches!(plate.as_str(), "Nil" | "Boolean(false)"), "{plate}");
    }
}
