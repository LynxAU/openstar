//! The stock addons of the character's progress (contracts, achievements, tech tree, challenges, the Galactic Archive) and
//! of crafting over the game data, their windows opened with what a server would have sent.

use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::{ClientRequest, UnitState};
use openstar_protocol::wire::{
    AchievementList, AchievementRecord, AnyMessage, ChallengeEntry, ChallengeStateList, CraftingCurrentCraft,
    CraftingFinish, GalacticArchiveArticleUpdate, ItemAdd, ItemLocation, ItemRecord, PathInitialization,
    PlayerCounterUpdate, ProfessionsLoad, QuestInit, QuestState, RewardProperties, RewardPropertyEntry,
    RewardTrackEntry, RewardTracksSnapshot, TradeskillRecord,
};
use openstar_vfs::FileSystem;

use super::LuaHost;
use crate::ingame_ui::{GameState, GameTablesLoad};
use crate::play::OFFLINE_PLAYER;

/// The in-game screen for an Exile ([`world_as`]).
pub(super) fn world() -> (GameState, LuaHost) {
    world_as(167)
}

/// The in-game screen for a level 50 player of `faction` with a period's contracts, every achievement and article, two
/// professions, three challenges and the first reward tracks.
fn world_as(faction: u32) -> (GameState, LuaHost) {
    let fs = FileSystem::mount(std::env::var("OPENSTAR_DATA_PATH").expect("OPENSTAR_DATA_PATH")).unwrap();
    let fs = Arc::new(fs);
    let game = GameState::new(Some(&fs), GameTablesLoad::new(Some(Arc::clone(&fs))).take());
    game.info.world_id.set(51);
    game.units.set_current_world(51);
    game.info.loaded.set(true);
    let (name, level) = ("Offline Player".to_string(), 50);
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
        AnyMessage::ProfessionsLoad(ProfessionsLoad {
            tradeskills: vec![skill(1), skill(16)],
            schematic_ids: vec![GRID],
            ..Default::default()
        }),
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

pub(super) fn frames(game: &mut GameState, host: &mut LuaHost, n: u32) {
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
    let quest: u16 = run(&host, "return tostring(require('ContractsLib').GetPeriodicContracts()[2][2]:GetId())").parse().unwrap();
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

/// The ids of the unlocks of each path level that has any, as the real client gave them for a Dominion Scientist.
const SCIENTIST_UNLOCKS: &str = "268435853 1073741916 536871005 536871006 1073741919,268435551 1073741920 1073741921 \
    1073741922 1073741923,536871011,268435555,67109172 1073741924 1073741925 1073741926 536871015 1073741928,268435560 \
    1073741929 1073741930 536871019 1073741932 1073741933,268435565 1073741934 1073741935 536871024 1073741937 \
    1073741938,268435570 1073741939 536871028,67109232 1073741941 1073741942,536871030 1073741943,536871031,268435575";

/// What the real client answered over the same tables on 2026-12-29, for a level 50 Dominion Scientist in world 22. Needs
/// game data, as the tests above: `-- --ignored progress_natives_answer`.
#[test]
#[ignore]
fn progress_natives_answer_as_the_real_client_did() {
    let (game, host) = world_as(166);
    let world = 22;
    game.info.world_id.set(world);
    game.units.set_current_world(world);
    game.units.update(OFFLINE_PLAYER, |u| u.path = 2);
    let paths = PathInitialization { active_path: 2, path_xp: [0; 4], unlocked_paths: 4, last_change_days: 0.0 };
    game.units.apply(&AnyMessage::PathInitialization(paths));

    let unlocks = "local s = {} for i = 1, 30 do local l = {}
            for _, u in ipairs(GameLib.GetUnlocksForLevel(i, GameLib.LevelUpUnlockSystem.Path, true)) do
                assert(u.strDescription ~= '' and u.strHeader ~= '' and u.strIcon ~= '', u.nId)
                l[#l + 1] = u.nId
            end
            if #l > 0 then s[#s + 1] = table.concat(l, ',') end
        end return table.concat(s, ' ')";
    assert_eq!(run(&host, unlocks), SCIENTIST_UNLOCKS);
    let texts = "local s = {} for _, u in ipairs(GameLib.GetUnlocksForLevel(10, 1, true)) do
            s[#s + 1] = u.strHeader .. '/' .. u.strDescription .. '/' .. u.strIcon end return table.concat(s, ' ')";
    assert!(run(&host, texts).starts_with("New Item!/Book Stack (Medium)/Icon_ItemMisc_Generic_tech_book New Ability!/"));

    let modifiers = |args: &str| {
        let code = format!(
            "local s = {{}} for _, m in ipairs(require('AccountItemLib').GetStaticRewardPropertyForTier({args}).tModifiers) do
                s[#s + 1] = m.eOwnerType .. ':' .. m.nOwnerId .. '=' .. m.nValue end return table.concat(s, ' ')"
        );
        run(&host, &code)
    };
    assert_eq!(modifiers("1, 16"), "6:49=30 5:23=150 5:43=10");
    assert_eq!(modifiers("0, 16, nil, true"), "6:46=3");
    assert_eq!(modifiers("1, 27"), "6:120=0.5");

    // Map zones 33 and 35 display no world: the one the player is in has path missions in Auroria, not in Whitevale.
    let missions = "local function n(i) return GameLib.GetZoneCompletion(i).tPathValues.nGoal end
        return n(6) .. ' ' .. n(33) .. ' ' .. n(35)";
    assert_eq!(run(&host, missions), "20 20 0");

    // Tutorial 306, "C.R.E.D.D.", is not among them.
    let tutorials = "local s, t = '', GameLib.GetAllTutorials() for _, t in ipairs(t) do
            if t.id > 304 and t.id < 309 then s = s .. t.id .. ' ' .. t.title .. ', ' end end return s .. #t";
    assert_eq!(run(&host, tutorials), "305 Welcome to Nursery Trading Post, 307 Account Inventory, 308 Adventure Medals, 207");

    let zone = "local e = require('QuestLib').GetAllEpisodes(true, true) local s = {}
        for _, e in ipairs(e) do s[e:GetId()] = e:GetZoneId() .. ' ' .. e:GetZoneName() end return s[303] .. ', ' .. s[454]";
    assert_eq!(run(&host, zone), "483 Deradune, 137 Whitevale");
}

/// The errors of the addons, but for natives not built.
fn errors(host: &LuaHost) -> Vec<String> {
    let all: Vec<String> = host.runtime.as_ref().unwrap().addons().into_iter().flat_map(|a| a.errors).collect();
    all.into_iter().filter(|e| !e.contains("is not implemented")).collect()
}

/// Runs `code` and gives the string it returns.
pub(super) fn run(host: &LuaHost, code: &str) -> String {
    let rt = host.runtime.as_ref().unwrap();
    rt.lua().load(code).eval::<Option<String>>().unwrap_or_else(|e| panic!("{code}: {e}")).unwrap_or_default()
}

/// Novice's Training Brand (Weaponsmith, a circuit board of one socket) and an additive of the Technologist's, with what the
/// brand takes and a power core.
const BRAND: u32 = 5599;
const BRAND_MATERIALS: [u32; 2] = [81821, 81866];
const CORE: u32 = 82659;
/// A Technologist's coordinate schematic of the first tier, not learned with it.
const GRID: u32 = 272;
const WEAK_AETHER: u32 = 18010;
/// A creature any profession crafts at.
const STATION_CREATURE: u32 = 20655;
const STATION: u32 = 900;

/// Needs game data, as the test above: `-- --ignored stock_crafting_addons`.
#[test]
#[ignore]
fn stock_crafting_addons_send_what_the_player_crafts() {
    let (mut game, mut host) = world();
    game.units.insert(STATION, UnitState { creature_id: STATION_CREATURE, ..Default::default() });
    game.units.set_unit_positions([(STATION, [0.0, 0.0, -2.0])].into_iter());
    let give = |guid: u64, item_id: u32, stack_count: u32| {
        let location = ItemLocation { location: 1, slot: guid as u32 };
        let item = ItemRecord { item_guid: guid, item_id, location, stack_count, durability: 1.0, ..Default::default() };
        game.units.apply(&AnyMessage::ItemAdd(ItemAdd { item, reason: 49 }));
    };
    for (i, item) in BRAND_MATERIALS.into_iter().chain([CORE]).enumerate() {
        give(i as u64, item, 20);
    }
    let materials = run(
        &host,
        &format!(
            "local s = '' for _, m in ipairs(require('CraftingLib').GetSchematicInfo({GRID}).arMaterials) do
                s = s .. m.itemMaterial:GetItemId() .. ' ' end return s"
        ),
    );
    for (i, item) in materials.split_whitespace().enumerate() {
        give(10 + i as u64, item.parse().unwrap(), 20);
    }
    let money = PlayerCounterUpdate { r#type: 0, value: 1_000_000, ..Default::default() };
    game.units.apply(&AnyMessage::PlayerCounterUpdate(money));
    game.units.activations_changed();
    frames(&mut game, &mut host, 120);
    let before = errors(&host);
    assert_eq!(run(&host, "return tostring(require('CraftingLib').IsAtCraftingStation())"), "true");
    game.units.drain_requests();
    let sent = |game: &GameState| -> Vec<ClientRequest> { game.units.drain_requests() };

    // The board is started, the server draws the group of its socket, and it is made with a core and a property.
    run(&host, &format!("Event_FireGenericEvent('GenericEvent_StartCircuitCraft', {BRAND})"));
    run(&host, "local a = Apollo.GetAddon('Crafting') a:OnStartCraftBtn(a.wndMain:FindChild('PreviewStartCraftBtn'))");
    let requests = sent(&game);
    let started = |r: &ClientRequest| matches!(r, ClientRequest::CraftingCraftItem(m) if m.schematic_id == BRAND && m.station_unit_id == STATION);
    assert!(requests.iter().any(started), "{requests:?}");
    let craft = |schematic: u32| CraftingCurrentCraft {
        schematic_id: schematic as u16,
        schematic_count: 1,
        radius_multiplier: 1.0,
        discovery_multiplier: 1.0,
        ..Default::default()
    };
    let drawn = CraftingCurrentCraft { packed_groups: 1 | 2 << 8, ..craft(BRAND) };
    game.units.apply(&AnyMessage::CraftingCurrentCraft(drawn));
    frames(&mut game, &mut host, 10);
    let choose = format!(
        "local a = Apollo.GetAddon('Crafting')
        a:PowerCoreSelected(require('CraftingLib').GetAvailablePowerCores({BRAND})[1])
        a:SetProperty(a.wndMain:FindChild('SocketContainer'):GetChildren()[1], {{ eProperty = 29, eCraftingGroup = 2 }}, 1)
        a:OnSocketChargeUp(a.wndMain:FindChild('CircuitPickerSmallRight'))
        local r = require('CraftingLib').GetCurrentCraft(a.tSocketInfo).tResult
        return r.nFailChance .. ' ' .. r.nFailCap .. ' ' .. tostring(r.bIsValidCraft) .. ' ' .. tostring(r.nBudget > 0)"
    );
    // The worked example of `spec/rules/tradeskills.md` §5.4.
    assert_eq!(run(&host, &choose), "29 30 true true");
    run(&host, "Apollo.GetAddon('Crafting'):OnCraftBtnClicked()");
    let requests = sent(&game);
    let made = requests.iter().find_map(|r| match r {
        ClientRequest::CraftingCompleteCircuit(m) => Some(m.clone()),
        _ => None,
    });
    let made = made.unwrap_or_else(|| panic!("{requests:?}"));
    assert_eq!((made.power_core_item_id, made.packed_socket_properties), (CORE, 1 << 56 | 30));
    assert_eq!(made.charge_deltas, [1, 0, 0, 0, 0]);
    let finish = |schematic: u32, item: u32| CraftingFinish {
        passed: true,
        crafted_schematic_id: schematic as u16,
        crafted_item_id: item,
        hot_cold: 3,
        earned_xp: 10,
        ..Default::default()
    };
    game.units.apply(&AnyMessage::CraftingFinish(finish(BRAND, 81281)));
    frames(&mut game, &mut host, 30);
    run(&host, "Apollo.GetAddon('Crafting'):OnCloseBtn()");

    // The grid is started, an additive moves the marker, and it is made.
    run(&host, &format!("Event_FireGenericEvent('GenericEvent_StartCraftingGrid', {GRID})"));
    frames(&mut game, &mut host, 10);
    let start = "local a = Apollo.GetAddon('CraftingGrid') a:OnPreviewStartCraftBtn(a.wndMain:FindChild('PreviewStartCraftBtn'))";
    run(&host, start);
    let requests = sent(&game);
    let started = |r: &ClientRequest| matches!(r, ClientRequest::CraftingCraftItemCatalyst(m) if m.schematic_id == GRID);
    assert!(requests.iter().any(started), "{requests:?}");
    game.units.apply(&AnyMessage::CraftingCurrentCraft(craft(GRID)));
    frames(&mut game, &mut host, 10);
    run(&host, &format!("require('CraftingLib').AddAdditive(require('Item').GetDataFromId({WEAK_AETHER}))"));
    let requests = sent(&game);
    let added = |r: &ClientRequest| matches!(r, ClientRequest::CraftingAdditive(m) if m.additive_item_id == WEAK_AETHER);
    assert!(requests.iter().any(added), "{requests:?}");
    let moved = CraftingCurrentCraft { additive_count: 1, vector_x: 0.1, vector_y: 1.1, ..craft(GRID) };
    game.units.apply(&AnyMessage::CraftingCurrentCraft(moved));
    frames(&mut game, &mut host, 10);
    run(&host, "Apollo.GetAddon('CraftingGrid'):OnCraftBtn()");
    let requests = sent(&game);
    assert!(requests.iter().any(|r| matches!(r, ClientRequest::CraftingComplete(m) if m.schematic_id == GRID)), "{requests:?}");
    game.units.apply(&AnyMessage::CraftingFinish(finish(GRID, 500)));
    frames(&mut game, &mut host, 30);
    let after = errors(&host);
    assert_eq!(after, before, "{after:#?}");
}
