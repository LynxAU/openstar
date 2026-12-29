//! The stock group and matchmaking addons over the messages a server sends, with the game's own data and no window:
//! `OPENSTAR_DATA_PATH=<Patch> OPENSTAR_USER_DIR=<an empty folder> cargo test -p openstar-client -- --ignored group_addons
//! --nocapture`.
//!
//! MatchMaker, MatchTracker, PvPKillBoard, PublicEventStats, GroupDisplay, the raid frames, InstanceSettings and the maps run as in
//! the window client. The tests walk them through a group, a queue, an Arena and the dialogs, and want no Lua error of any.

use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::{ClientRequest, UnitState};
use openstar_protocol::wire as w;
use openstar_protocol::wire::AnyMessage;
use openstar_vfs::FileSystem;

use crate::ingame_ui::{GameState, GameTablesLoad};
use crate::lua_host::LuaHost;
use crate::play::OFFLINE_PLAYER;

const SCREEN: (f32, f32) = (1920.0, 1080.0);
const ADDONS: [&str; 14] = [
    "MatchMaker", "MatchTracker", "PvPKillBoard", "PublicEventStats", "GroupDisplay", "RaidFrameBase",
    "RaidFrameLeaderOptions", "RaidFrameMasterLoot", "RaidFrameReady", "InstanceSettings", "XPBar", "MiniMap", "ZoneMap",
    "Death",
];
/// A Dungeon (Stormtalon's Lair) and an Arena of `MatchingGameMap.tbl`.
const DUNGEON: u32 = 10;
const ARENA: u32 = 61;

struct Ui {
    game: GameState,
    lua: LuaHost,
}

impl Ui {
    /// The in-game UI of an Exile Esper of level 50 named Cat, character 3 of realm 1.
    fn new() -> Ui {
        let path = std::env::var("OPENSTAR_DATA_PATH").expect("OPENSTAR_DATA_PATH");
        assert!(std::env::var_os("OPENSTAR_USER_DIR").is_some(), "OPENSTAR_USER_DIR: an empty folder, for the stock addons alone");
        let fs = Arc::new(FileSystem::mount(path).unwrap());
        let game = GameState::new(Some(&fs), GameTablesLoad::new(Some(Arc::clone(&fs))).take());
        game.info.world_id.set(51);
        game.units.set_current_world(51);
        game.info.loaded.set(true);
        let player = UnitState {
            kind: 20,
            name: "Cat".into(),
            level: 50,
            faction: 167,
            initial_faction: 167,
            race: 1,
            class_id: 3,
            character: Some((1, 3)),
            ..Default::default()
        };
        game.units.insert(OFFLINE_PLAYER, player);
        game.units.set_player(Some(OFFLINE_PLAYER));
        game.units.apply(&AnyMessage::PathInitialization(w::PathInitialization {
            active_path: 0,
            path_xp: [0; 4],
            unlocked_paths: 1,
            last_change_days: 0.0,
        }));
        let mut lua = LuaHost::new(Some(fs), |_| {});
        lua.enter_world(Rc::clone(&game.units), Rc::clone(&game.info), Rc::clone(&game.items), |_| {});
        // The names the client lacks are asked for in the world alone.
        game.units.entered_world();
        let mut ui = Ui { game, lua };
        // `MM` is the MatchMaker's own table: `Apollo.GetAddon` gives the first its folder registers, ConfirmRole's.
        ui.eval(
            "local load = Apollo.LoadForm Apollo.LoadForm = function(xml, name, parent, handler) \
             if name == 'MatchMakerForm' or name == 'VoteKick' then MM = handler end return load(xml, name, parent, handler) end",
        );
        ui.frames(60);
        ui.check("loading");
        ui
    }

    /// `n` frames; the addons' timers go by the clock.
    fn frames(&mut self, n: u32) {
        for _ in 0..n {
            self.game.tick([0.0; 3], Some(0));
            self.lua.fire_unit_events();
            self.lua.frame(SCREEN.0, SCREEN.1, None, None);
            self.lua.take_sounds();
            self.lua.end_frame();
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
    }

    fn eval(&self, code: &str) -> String {
        self.lua.debug_eval(code)
    }

    /// Clicks the window of that name that shows.
    fn click(&mut self, name: &str) {
        let tree = Rc::clone(&self.lua.tree);
        let mut tree = tree.borrow_mut();
        let shown = tree.all_windows().into_iter().filter(|&id| tree.is_visible(id));
        let rect = shown.filter_map(|id| tree.get(id)).find(|w| w.name == name).map(|w| w.rect);
        let rect = rect.unwrap_or_else(|| panic!("no window {name} shows"));
        tree.mouse_move((rect.left + rect.right) * 0.5, (rect.top + rect.bottom) * 0.5);
        for down in [true, false] {
            tree.mouse_button(openstar_lua::openstar_ui::MouseButton::Left, down);
        }
    }

    /// The addons ran `what` without an error.
    fn check(&self, what: &str) {
        for addon in ADDONS {
            let errors = self.eval(&format!(
                "local i = Apollo.GetAddonInfo('{addon}') return i and table.concat(i.arErrors or {{}}, '; ') or 'not there'"
            ));
            assert_eq!(errors, r#"String("")"#, "{addon} after {what}");
        }
    }

    /// Applies `messages`, runs the UI for a moment and looks for errors.
    fn tell(&mut self, what: &str, messages: impl IntoIterator<Item = AnyMessage>) {
        for m in messages {
            assert!(self.game.units.apply(&m), "{what}: not handled: {m:?}");
        }
        self.frames(5);
        self.check(what);
    }

    fn run(&mut self, what: &str, code: &str) -> String {
        let out = self.eval(code);
        assert!(!out.starts_with("error"), "{what}: {out}");
        self.frames(5);
        self.check(what);
        out
    }

    /// The text of a window below the one `window` names, `nil` when it is not there or not shown.
    fn text(&self, window: &str, child: &str) -> String {
        self.eval(&format!(
            "local w = {window} if not w or not w:IsValid() or not w:IsShown() then return 'hidden' end \
             return w:FindChild('{child}'):GetText()"
        ))
    }
}

fn who(character_id: u64) -> w::CharacterIdentity {
    w::CharacterIdentity { realm_id: 1, character_id }
}

fn item_who(character_id: u64) -> w::ItemCharacterIdentity {
    w::ItemCharacterIdentity { realm_id: 1, character_id }
}

/// A group of Ann (1), Bob (2) and the player, led by the player.
fn group(id: u64, flags: u32) -> AnyMessage {
    let member = |(id, name): (u64, &str)| w::GroupMember {
        identity: who(id),
        info: w::GroupMemberInfo {
            name: name.into(),
            faction_id: 167,
            race_id: 1,
            class_id: 3,
            level: 50,
            ..Default::default()
        },
        ..Default::default()
    };
    let members = [(1, "Ann"), (2, "Bob"), (3, "Cat")].map(member).into();
    let group = w::GroupInfo { group_id: id, flags, max_size: 40, members, leader: who(3), ..Default::default() };
    AnyMessage::GroupJoined(w::GroupJoined { self_identity: who(3), group })
}

fn stats(id: u64, health: f32) -> AnyMessage {
    AnyMessage::GroupMemberStats(w::GroupMemberStats {
        group_id: 7,
        member: who(id),
        level: 50,
        health: w::F16::from_f32(health),
        health_max: w::F16::from_f32(1000.0),
        shield_max: w::F16::from_f32(100.0),
        phases_occupied: 1,
        phases_visible: 1,
        ..Default::default()
    })
}

fn flags(id: u64, flags: u32) -> AnyMessage {
    let m = w::GroupMemberFlagsChanged { group_id: 7, member: who(id), flags, ..Default::default() };
    AnyMessage::GroupMemberFlagsChanged(m)
}

/// 0x05E3 with the current match's type and the queued ones.
fn queue_state(current: u8, queued: &[usize]) -> AnyMessage {
    let mut m = w::QueueState { update_code: 2, current_match_type: current, role_check_type: 1, ..Default::default() };
    queued.iter().for_each(|&t| m.queued[t] = 1);
    AnyMessage::QueueState(m)
}

#[test]
#[ignore]
fn group_addons_follow_a_group() {
    let mut ui = Ui::new();
    ui.tell("joining a group", [group(7, 1), stats(1, 500.0), stats(2, 0.0)]);
    ui.frames(30);
    assert_eq!(
        ui.eval("local m = GroupLib.GetGroupMember(2) return m.strCharacterName, m.nHealth, m.nHealthMax, m.strClassName"),
        r#"String("Ann"), Integer(500), Integer(1000), String("Esper")"#
    );
    ui.tell("member flags", [flags(1, 0x2006), flags(2, 0x8), flags(3, 0x4), flags(1, 0x700)]);
    let position = |x| w::GroupWorldPosition { x, y: -900.0, z: -2500.0 };
    let positions = AnyMessage::GroupMemberPositions(w::GroupMemberPositions {
        group_id: 7,
        world_id: 51,
        members: vec![who(1), who(2)],
        positions: vec![position(4100.0), position(4200.0)],
        zone_ids: vec![0; 2],
        combat_flags: vec![1, 0],
    });
    ui.tell("member positions", [positions]);
    let placed = "local a = Apollo.GetAddon('MiniMap') local n = 0 for _, m in pairs(a.tGroupMembers) do \
         if m.tZoneMap and m.tWorldLoc then n = n + 1 end end return n";
    assert_eq!(ui.eval(placed), "Integer(2)");
    // The player mentors Ann, once both have a unit.
    let ann = UnitState { kind: 20, name: "Ann".into(), level: 50, character: Some((1, 1)), ..Default::default() };
    ui.game.units.insert(0x1001, ann);
    let mentor = |stop| {
        let m = w::GroupMentorChanged { group_id: 7, member: item_who(3), mentee: item_who(1), stop, ..Default::default() };
        AnyMessage::GroupMentorChanged(m)
    };
    ui.tell("mentoring", [mentor(false)]);
    assert_eq!(ui.eval("local m = GroupLib.GetGroupMember(1) return m.bIsMentoring, m.nMenteeIdx"), "Boolean(true), Integer(2)");
    ui.game.units.update(OFFLINE_PLAYER, |u| u.group_id = 7);
    let left = |time_ms, clear| AnyMessage::GroupMentorLeftArea(w::GroupMentorLeftArea { time_ms, clear });
    ui.tell("leaving the mentor's area", [left(60_000, false)]);
    assert_eq!(ui.eval("return Apollo.GetAddon('GroupDisplay').wndMentorAOI:IsShown()"), "Boolean(true)");
    ui.tell("coming back", [left(0, true), mentor(true)]);
    assert_eq!(ui.eval("return Apollo.GetAddon('GroupDisplay').wndMentorAOI:IsShown()"), "Boolean(false)");
    // As a raid, with a ready check.
    let raid = w::GroupFlagsChanged { group_id: 7, flags: 3, ..Default::default() };
    ui.tell("a raid", [AnyMessage::GroupFlagsChanged(raid)]);
    let check = w::GroupReadyCheckStarted { group_id: 7, initiator: who(1), message: "Ready?".into() };
    ui.tell("a ready check", [AnyMessage::GroupReadyCheckStarted(check), flags(1, 0x4800), flags(3, 0x4024), flags(2, 0x4040)]);
    ui.frames(90);
    ui.check("the raid frames' updates");
    let lockout = w::RaidLockoutEntry {
        saved_instance_id: 9,
        world_id: 1462,
        expire_filetime: 130_964_616_000_000_000,
        days_from_now: 2.5,
        prime_level: 0,
    };
    ui.tell(
        "raid lockouts",
        [vec![], vec![lockout]].map(|lockouts| AnyMessage::RaidInfoResponse(w::RaidInfoResponse { lockouts })),
    );
    let gone = w::GroupLeft { group_id: 7, reason: 3 };
    ui.tell("leaving the group", [AnyMessage::GroupLeft(gone)]);
}

#[test]
#[ignore]
fn group_addons_queue_and_answer_the_ready_check() {
    let mut ui = Ui::new();
    ui.run("opening the group finder", "Event_FireGenericEvent('ToggleGroupFinder')");
    // Every tab builds its list, the entries' rewards and whether they can be queued.
    let tabs = "local n = 0 for _, k in ipairs({'PvETab', 'PvPTab'}) do \
         for _, c in ipairs(MM.tWndRefs.wndMain:FindChild(k):GetChildren()) do MM:BuildMatchList(c, c) n = n + 1 end end return n";
    assert_eq!(ui.run("the tabs", tabs), "Integer(8)");
    let entries = "local n = 0 for t = 0, 15 do for _, v in ipairs({false, true}) do \
         for _, m in ipairs(MatchMakingLib.GetMatchMakingEntries(t, v, true)) do n = n + 1 \
         m:CanQueue() m:CanQueueAsGroup() m:DoesGroupMeetRequirements() m:IsQueued() m:GetReward() m:GetRotationRewards() \
         m:GetMatchHash() m:GetQueuedRoles() m:GetPvpRating() end end end return n";
    assert_ne!(ui.run("the entries' methods", entries), "Integer(0)");
    let reward = "local r = MatchMakingLib.GetMatchMakingEntries(1)[1]:GetReward() \
         return r.itemReward:GetName(), r.nItemCount, r.monReward:GetAmount(), r.nXpEarned";
    assert_eq!(
        ui.run("the random reward", reward),
        r#"String("Lesser Dungeon Delver's Cache"), Integer(1), Integer(250000), Integer(125000)"#
    );

    let joined = |match_type, maps: Vec<u32>| w::QueueJoined {
        match_type,
        game_map_ids: maps,
        queued_ms_ago: 3000,
        unknown_24: 600_000,
        unknown_28: 6,
        ..Default::default()
    };
    let wait = w::MatchingAverageWaitTimeUpdate { match_type: 1, wait_time_ms: 300_000 };
    ui.tell(
        "queueing",
        [queue_state(16, &[1]), AnyMessage::QueueJoined(joined(1, vec![DUNGEON])), AnyMessage::MatchingAverageWaitTimeUpdate(wait)],
    );
    ui.frames(70);
    ui.check("the queue's timer");
    assert_eq!(ui.eval("local m = MatchMakingLib.GetQueuedEntries()[1] return m:IsQueued(), math.floor(m:GetAverageWaitTime() + 0.5)"),
        "Boolean(true), Integer(300)");
    ui.tell("the role check", [queue_state(16, &[1]), AnyMessage::RoleCheckStarted(w::RoleCheckStarted { roles_required: true })]);
    ui.tell("the eligibility", [AnyMessage::MatchingEligibilityUpdate(w::MatchingEligibilityUpdate { eligibility_flags: 1 })]);

    // The ready window, and a click on Yes and on No.
    let ready = || AnyMessage::MatchReady(w::MatchReady { match_type: 1, allies_pending: 5, enemies_pending: 0 });
    for (button, accept) in [("NoButton", false), ("YesButton", true)] {
        ui.tell("a game is ready", [ready()]);
        ui.game.units.drain_requests();
        ui.click(button);
        ui.frames(5);
        ui.check("the answer");
        let sent = ui.game.units.drain_requests();
        assert!(sent.contains(&ClientRequest::MatchReadyResponse(w::MatchReadyResponse { accept })), "{button}: {sent:?}");
        assert_eq!(ui.eval("return MM.tWndRefs.wndJoinGame"), "Nil", "{button} closes the window");
    }
    ui.run("leaving the queue", "MM:OnLeaveQueueBtn()");
    // Not while the accepted game waits for the others.
    ui.tell("someone declines", [AnyMessage::MatchReadyCancel(w::MatchReadyCancel {})]);
    let leave = "local m = MatchMakingLib.GetQueuedEntries(1)[1] m:LeaveQueue()";
    ui.run("leaving one queue", leave);
    let sent = ui.game.units.drain_requests();
    assert!(sent.contains(&ClientRequest::LeaveQueue(w::LeaveQueue { match_type: 1 })), "{sent:?}");
    ui.tell("out of the queue", [queue_state(16, &[])]);
}

#[test]
#[ignore]
fn group_addons_play_an_arena() {
    let mut ui = Ui::new();
    let player = |character_id, class_id| w::PvpKillParticipant {
        body: w::PvpKillParticipantBody::Player(w::PvpKillPlayer { character: item_who(character_id), class_id }),
    };
    let kill = |killer, victim, victim_team, death_reason| {
        AnyMessage::PvpKillNotification(w::PvpKillNotification { killer, victim, victim_team, death_reason })
    };
    let state = |state, elapsed_ms| AnyMessage::PvpMatchStateUpdate(w::PvpMatchStateUpdate { state, elapsed_ms });
    let lives = |a, b| {
        let m = w::PvpDeathmatchPoolUpdate { team1_lives_remaining: a, team2_lives_remaining: b };
        AnyMessage::PvpDeathmatchPoolUpdate(m)
    };
    ui.tell(
        "entering an Arena",
        [
            group(7, 8),
            queue_state(6, &[6]),
            AnyMessage::MatchJoined(w::MatchJoined { game_map_id: ARENA as u16 }),
            AnyMessage::MatchEntered(w::MatchEntered { game_map_id: ARENA }),
            AnyMessage::PvpMatchStateInit(w::PvpMatchStateInit { my_team: 0, state: 1, elapsed_ms: 5000 }),
            AnyMessage::PvpMatchTeamInfo(w::PvpMatchTeamInfo {
                team_names: ["Alphas".into(), "Betas".into()],
                team_ratings: [1500, 1480],
            }),
        ],
    );
    let tracker = "Apollo.GetAddon('MatchTracker').tWndRefs.wndMatchTracker";
    assert!(ui.text(tracker, "TimerLabel").starts_with(r#"String("0:2"#), "half a minute's preparation, 5 s in");
    ui.tell("the fight", [state(2, 0), lives(4, 3)]);
    assert_eq!(ui.text(tracker, "MyTeam"), r#"String("4")"#);
    assert_eq!(ui.text(tracker, "OtherTeam"), r#"String("3")"#);
    // Two lives for each of a team.
    let team = "local s = MatchingGameLib.GetPvpMatchState() return s.nMaxLives == 2 * MatchingGameLib.GetQueueEntry():GetInfo().nTeamSize";
    assert_eq!(ui.eval(team), "Boolean(true)");
    let turret = w::PvpKillParticipant { body: w::PvpKillParticipantBody::Environment(Default::default()) };
    ui.tell("kills", [kill(player(3, 3), player(1, 1), 1, 0), kill(turret, player(3, 3), 0, 2)]);
    // Ann's name is not known: the server is asked.
    let asked = ui.game.units.drain_requests();
    assert!(asked.iter().any(|r| matches!(r, ClientRequest::CharacterInfo(m) if m.kind == 10)), "{asked:?}");
    let character = w::ChatCharacterIdentity { realm_id: 1, character_id: 1 };
    let name = "Ann".encode_utf16().collect();
    ui.tell("a name", [AnyMessage::CharacterNameReply(w::CharacterNameReply { result: 0, character, name, faction_id: 0 })]);
    let board = "local n = '' for _, c in ipairs(Apollo.GetAddon('PvPKillBoard').tWndRefs.wndContainer:GetChildren()) do \
         n = n .. c:FindChild('KillerNameLabel'):GetText() .. '>' .. c:FindChild('VictimNamelabel'):GetText() .. ' ' end return n";
    assert_eq!(ui.eval(board), r#"String(" Cat>Ann  Unknown>Cat ")"#);
    let alert = w::MatchingPvpInactivityAlert { remaining_time_ms: 30_000 };
    let vote = w::MatchVoteKickBegin { initiator: item_who(1), target: item_who(2) };
    ui.tell("an alert and a vote", [AnyMessage::MatchingPvpInactivityAlert(alert), AnyMessage::MatchVoteKickBegin(vote)]);
    assert_eq!(ui.text("MM.tWndRefs.wndVoteKick", "Title"), r#"String("Vote to kick: Bob")"#);
    let finished = w::PvpMatchFinished { winner: 0, end_reason: 0, team1_rating_delta: 12, team2_rating_delta: -12 };
    ui.tell(
        "the end",
        [
            AnyMessage::MatchVoteKickFailed(w::MatchVoteKickFailed {}),
            AnyMessage::PvpMatchFinished(finished),
            AnyMessage::MatchFinished(w::MatchFinished {}),
        ],
    );
    ui.frames(70);
    ui.check("the finished match");
    ui.tell(
        "leaving",
        [AnyMessage::MatchExited(w::MatchExited {}), AnyMessage::MatchLeft(w::MatchLeft::default()), queue_state(16, &[])],
    );
}

/// The stock map puts the nemesis regions of a zone on itself: Wilderrun's (map zone 26), which are those of the Exiles'
/// campaign there for an Exile and of the Dominion's for a Dominion player.
#[test]
#[ignore]
fn group_addons_show_the_nemesis_regions_of_a_zone() {
    let mut ui = Ui::new();
    let regions = |ui: &mut Ui| {
        ui.run(
            "the nemesis regions",
            "Z.idCurrentZone = 26 Z.wndZoneMap:SetZone(26) Z:ReloadNemesisRegions() Z:ReloadLevelBands() Z:OnZoomChange() \
             local s = '' for _, r in ipairs(Z.wndZoneMap:GetAllNemesisRegionInfo()) do \
             s = s .. r.id .. ':' .. r.hexGroupId .. ':' .. #Z.wndZoneMap:GetHexGroupHexes(26, r.hexGroupId) .. ':' .. \
             r.strFactionName .. ' ' end return s, #Z.wndZoneMap:GetLevelBandRegionInfo(26)",
        )
    };
    // How many of the map's hexes show the regions' colours.
    let lit = |ui: &Ui| {
        let tree = ui.lua.tree.borrow();
        let maps = tree.shown_zone_maps();
        let picture = maps.iter().find_map(|&id| tree.get(id)?.zone_map.as_ref()?.picture.clone()).expect("no zone map shows").0;
        let kind = ui.eval("return Z.eObjectTypeNemesisRegion");
        picture.cells.iter().filter(|c| kind == format!("Integer({})", c[1])).count()
    };
    ui.run("opening the map", "Z = Apollo.GetAddon('ZoneMap') Event_FireGenericEvent('ToggleZoneMap')");
    assert_eq!(regions(&mut ui), r#"String("10:907:297:Wilderrun Expedition 12:908:56:Wilderrun Expedition "), Integer(0)"#);
    // The addon starts with them off.
    assert_eq!(lit(&ui), 0);
    ui.run("showing them", "Z:SetTypeVisibility(Z.eObjectTypeNemesisRegion, true)");
    assert_eq!(lit(&ui), 297 + 56);
    let tooltip = ui.run("their tooltip", "Z.tTooltipCache = {} return Z:GetNemesisRegionTooltip(10)");
    assert!(tooltip.contains("Wilderrun Expedition") && tooltip.contains("Kill Osun in this region."), "{tooltip}");
    ui.game.units.update(OFFLINE_PLAYER, |u| (u.faction, u.initial_faction) = (166, 166));
    assert_eq!(regions(&mut ui), r#"String("11:907:297:The Wilderrun Campaign 13:908:56:The Wilderrun Campaign "), Integer(0)"#);
}

#[test]
#[ignore]
fn group_addons_open_and_close_the_portal_dialogs() {
    let mut ui = Ui::new();
    let restricted = || AnyMessage::ShowInstanceRestrictedDialog(w::ShowInstanceRestrictedDialog { portal_unit_id: 5 });
    ui.tell("a portal its leader has to set", [restricted()]);
    ui.tell("closing it", [AnyMessage::HideInstanceGameModeDialog(w::HideInstanceGameModeDialog { portal_unit_id: 5 })]);
}
