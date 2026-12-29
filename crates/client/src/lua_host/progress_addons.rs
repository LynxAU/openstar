//! The stock addons of the character's progress (contracts, achievements, tech tree, challenges, the Galactic Archive)
//! over the game data, their windows opened with what a server would have sent.

use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::UnitState;
use openstar_protocol::wire::{
    AchievementList, AchievementRecord, AnyMessage, ChallengeEntry, ChallengeStateList, GalacticArchiveArticleUpdate,
    PathInitialization, ProfessionsLoad, QuestInit, QuestState, RewardProperties, RewardPropertyEntry,
    RewardTrackEntry, RewardTracksSnapshot, TradeskillRecord,
};
use openstar_vfs::FileSystem;

use super::LuaHost;
use crate::ingame_ui::{GameState, GameTablesLoad};
use crate::play::OFFLINE_PLAYER;

/// The in-game screen for a level 50 Exile with a period's contracts, every achievement and article, two professions,
/// three challenges and the first reward tracks.
fn world() -> (GameState, LuaHost) {
    let fs = FileSystem::mount(std::env::var("OPENSTAR_DATA_PATH").expect("OPENSTAR_DATA_PATH")).unwrap();
    let fs = Arc::new(fs);
    let game = GameState::new(Some(&fs), GameTablesLoad::new(Some(Arc::clone(&fs))).take());
    game.info.world_id.set(51);
    game.units.set_current_world(51);
    game.info.loaded.set(true);
    let (name, level, faction) = ("Offline Player".to_string(), 50, 167);
    let player = UnitState {
        kind: 20,
        name,
        level,
        scaled_level: level,
        faction,
        initial_faction: faction,
        ..Default::default()
    };
    game.units.insert(OFFLINE_PLAYER, player);
    game.units.set_player(Some(OFFLINE_PLAYER));
    let paths = PathInitialization { active_path: 0, path_xp: [0; 4], unlocked_paths: 1, last_change_days: 0.0 };
    let property = RewardPropertyEntry { property_id: 37, value_type: 1, value: 3, ..Default::default() };
    // The PvP and PvE contracts' tracks and a zone's, with a reward for each milestone.
    let track = |(reward_track_id, reward_ids)| RewardTrackEntry {
        reward_track_id,
        progress_points: 1500,
        is_active: true,
        reward_ids,
        ..Default::default()
    };
    let tracks = [(4, vec![154, 150, 151]), (5, vec![22, 17, 27, 28, 29]), (36, vec![536, 538, 539, 537])];
    let skill = |tradeskill_id| TradeskillRecord { tradeskill_id, flags: 1, xp: 2000, ..Default::default() };
    let challenge = |challenge_id, challenge_type| ChallengeEntry {
        challenge_id,
        challenge_type,
        in_start_area: true,
        is_activated: true,
        current_tier: 1,
        display_tier: 1,
        total_count: 10,
        current_count: 3,
        ..Default::default()
    };
    let achievement = |achievement_id: u16| AchievementRecord {
        achievement_id,
        value_a: 0b1011,
        value_b: 2,
        value_c: if achievement_id % 3 == 0 { 131_000_000_000_000_000 } else { 0 },
    };
    for m in [
        AnyMessage::PathInitialization(paths),
        AnyMessage::RewardProperties(RewardProperties { entries: vec![property] }),
        AnyMessage::QuestInit(QuestInit { periodic_reset_time: 131_000_000_000_000_000, ..Default::default() }),
        AnyMessage::RewardTracksSnapshot(RewardTracksSnapshot { tracks: tracks.map(track).into() }),
        AnyMessage::ProfessionsLoad(ProfessionsLoad { tradeskills: vec![skill(1), skill(16)], ..Default::default() }),
        AnyMessage::ChallengeStateList(ChallengeStateList {
            entries: vec![challenge(1, 0), challenge(20, 1), challenge(300, 2)],
        }),
        AnyMessage::AchievementList(AchievementList { achievements: (1..8400).map(achievement).collect() }),
    ] {
        assert!(game.units.apply(&m), "{}", m.name());
    }
    for article_id in 1..260 {
        let m = GalacticArchiveArticleUpdate { article_id, unlock_mask: 0x8000_00ff, viewed_mask: 0 };
        game.units.apply(&AnyMessage::GalacticArchiveArticleUpdate(m));
    }
    let mut host = LuaHost::new(Some(fs), |line| println!("{line}"));
    host.enter_world(Rc::clone(&game.units), Rc::clone(&game.info), Rc::clone(&game.items), |line| println!("{line}"));
    (game, host)
}

fn frames(game: &mut GameState, host: &mut LuaHost, n: u32) {
    for _ in 0..n {
        game.tick([0.0; 3], Some(0));
        host.fire_unit_events();
        host.frame(1920.0, 1080.0, None, None);
        host.take_sounds();
        host.end_frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Needs game data: `OPENSTAR_DATA_PATH=<Patch> cargo test -p openstar-client -- --ignored stock_progress_addons
/// --nocapture`.
#[test]
#[ignore]
fn stock_progress_addons_show_what_the_server_sent() {
    let (mut game, mut host) = world();
    frames(&mut game, &mut host, 120);
    let run = |host: &LuaHost, code: &str| -> String {
        let rt = host.runtime.as_ref().unwrap();
        rt.lua().load(code).eval::<Option<String>>().unwrap_or_else(|e| panic!("{code}: {e}")).unwrap_or_default()
    };
    let errors = |host: &LuaHost| -> Vec<String> {
        let all: Vec<String> = host.runtime.as_ref().unwrap().addons().into_iter().flat_map(|a| a.errors).collect();
        all.into_iter().filter(|e| !e.contains("is not implemented")).collect()
    };
    let before = errors(&host);
    println!("loaded with {} errors: {before:#?}", before.len());

    if let Ok(path) = std::env::var("PROGRESS_SCRIPT") {
        for (i, chunk) in std::fs::read_to_string(path).unwrap().split("--%%").enumerate() {
            println!("== {i}: {}", host.debug_eval(chunk).replace("\\n", "\n"));
            frames(&mut game, &mut host, 20);
        }
    }

    // Three contracts of the second quality and one of the third for each type.
    let cards = "local a, s = Apollo.GetAddon('Contracts'), ''
        for _, w in pairs(a.tWndRefs.wndContractContainer:GetChildren()) do
            local n = 0
            for _, c in pairs(w:FindChild('AvailableContracts:ContractContainer'):GetChildren()) do
                a:DrawContractOverview(w, c:GetData())
                n = n + 1
            end
            s = s .. n .. ' '
        end
        return s";
    run(&host, "Apollo.GetAddon('Contracts'):OpenContracts()");
    assert_eq!(run(&host, cards), "4 4 ");
    // One is taken: it moves to the active ones and to the tracker.
    let quest: u16 = run(&host, "return tostring(require('ContractsLib').GetPeriodicContracts()[2][1]:GetId())").parse().unwrap();
    game.units.apply(&AnyMessage::QuestState(QuestState { quest_id: quest, state: 1, dynamic_objective_id: 0 }));
    frames(&mut game, &mut host, 10);
    let active = "return tostring(#require('ContractsLib').GetActiveContracts()[2])";
    assert_eq!(run(&host, active), "1");

    // Every checklist and one in ten of the other achievements, each article, the challenges and a tech tree.
    run(&host, "Event_FireGenericEvent('ToggleAchievementWindow')");
    let achievements = "local a = Apollo.GetAddon('Achievements')
        for i, ach in ipairs(require('AchievementsLib').GetAchievements()) do
            if ach:IsChecklist() then
                a:BuildChecklistAchievement(ach)
            elseif i % 10 == 0 then
                a:OnZoomToAchievementIfValid(ach)
            end
        end";
    run(&host, achievements);
    run(&host, "Event_FireGenericEvent('InterfaceMenu_ToggleLoreWindow')");
    let archive = "local a = Apollo.GetAddon('GalacticArchive')
        for _, article in ipairs(require('GalacticArchiveArticle').GetArticles()) do a:DisplayArticle(article) end";
    run(&host, archive);
    run(&host, "Event_FireGenericEvent('ToggleChallengesWindow')");
    let tree = "Event_FireGenericEvent('GenericEvent_OpenToSpecificTechTree',
        require('AchievementsLib').GetTradeskillAchievements(1)[1])";
    run(&host, tree);
    frames(&mut game, &mut host, 30);
    let after = errors(&host);
    assert_eq!(after, before, "{after:#?}");
}
