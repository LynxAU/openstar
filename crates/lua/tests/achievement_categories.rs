//! `AchievementsLib.GetAchievementCategoryTree` over `AchievementCategory.tbl` and the achievement manager's entries.

use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::achievement::{AchievementDetails, ChecklistRow};
use openstar_lua::crafting::CraftingTables;
use openstar_lua::dialog::DialogData;
use openstar_lua::item::{ItemData, ItemDef};
use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{AchievementList, AchievementRecord, AchievementUpdate, AnyMessage};
use openstar_lua::openstar_wire::{ProfessionUpdate, TradeskillRecord};
use openstar_lua::quest_log::{QuestData, QuestText};
use openstar_lua::tradeskill::{AchievementRewardRow, BonusRow, SchematicRow, TradeskillDef, TradeskillTables};
use openstar_lua::ui_event::EventArg;
use openstar_lua::zone::ZoneRow;
use openstar_lua::{AchievementCategoryRow, AchievementRow, AchievementsLib, LuaRuntime, Units};

fn category(id: u32, name: &str, parent: u32) -> AchievementCategoryRow {
    AchievementCategoryRow { id, name: name.into(), parent }
}

fn row(category: u32, flags: u32, perc_to_show: f32) -> AchievementRow {
    AchievementRow { category, flags, perc_to_show, ..Default::default() }
}

#[test]
fn the_tree_lists_the_categories_with_achievements_of_the_kind() {
    let rows = HashMap::from([
        // Shown from the start, under General > Zones > Algoroc.
        (1, row(12, 0, 0.0)),
        // Hidden until the server sends it, under General > Quests.
        (2, row(11, 0, 50.0)),
        // A guild achievement under Guild.
        (3, row(20, 4, 0.0)),
        // Flag 2: never listed.
        (4, row(21, 2, 0.0)),
        // Under root 5: left out.
        (5, row(5, 0, 0.0)),
    ]);
    let categories = vec![
        // A child before its parent: the parent's node is made first, then the child appended.
        category(12, "Algoroc", 10),
        category(1, "General", 0),
        category(10, "Zones", 1),
        category(11, "Quests", 1),
        category(20, "Guild", 0),
        category(21, "Secret", 20),
        category(5, "Hidden", 0),
    ];
    let units = Rc::new(Units::new(Formulas::from_rows([])).with_achievements(rows).with_achievement_categories(categories));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(AchievementsLib).unwrap();
    rt.eval("t", "A = require 'AchievementsLib'").unwrap();
    let ask = |e: &str| format!("{:?}", rt.eval("t", &format!("return {e}")).unwrap());

    rt.eval("t", "T = A.GetAchievementCategoryTree(false)").unwrap();
    assert_eq!(
        ask("#T, T[1].nCategoryId, T[1].strCategoryName, #T[1].tGroups, T[1].tGroups[1].nGroupId, T[1].tGroups[1].strGroupName"),
        r#"MultiValue([Integer(1), Integer(1), String("General"), Integer(1), Integer(10), String("Zones")])"#
    );
    assert_eq!(
        ask("#T[1].tGroups[1].tSubGroups, T[1].tGroups[1].tSubGroups[1].nSubGroupId, T[1].tGroups[1].tSubGroups[1].strSubGroupName"),
        r#"MultiValue([Integer(1), Integer(12), String("Algoroc")])"#
    );

    // Once the server sends achievement 2, Quests is listed after Zones.
    units.apply(&AnyMessage::AchievementList(AchievementList {
        achievements: vec![AchievementRecord { achievement_id: 2, ..Default::default() }],
        ..Default::default()
    }));
    assert_eq!(
        ask("#A.GetAchievementCategoryTree()[1].tGroups, A.GetAchievementCategoryTree()[1].tGroups[2].nGroupId"),
        "MultiValue([Integer(2), Integer(11)])"
    );

    // Guild: only Guild, without the flag-2 Secret group.
    rt.eval("t", "G = A.GetAchievementCategoryTree(true)").unwrap();
    assert_eq!(ask("#G, G[1].nCategoryId, #G[1].tGroups"), "MultiValue([Integer(1), Integer(20), Integer(0)])");
}

#[test]
fn recent_completions_come_newest_first_as_achievement_objects() {
    let tier = |category, parent_tier, texts: [u32; 3]| AchievementRow {
        category,
        point_enum: 2,
        perc_to_show: 50.0,
        parent_tier,
        texts,
        type_id: 7,
        ..Default::default()
    };
    // In table order: 2 names 1 as its parent tier first, so it is 1's child tier.
    let rows = vec![
        (1, tier(10, 0, [100, 101, 102])),
        (2, tier(10, 1, [200, 0, 0])),
        (3, tier(10, 1, [0, 0, 0])),
        (4, AchievementRow { category: 10, flags: 4, ..Default::default() }),
        (5, AchievementRow { category: 5, ..Default::default() }),
    ];
    let texts = HashMap::from([(100, "Tier One".to_string()), (101, "Do it".into()), (102, "0/1".into()), (200, "Tier Two".into())]);
    let units = Rc::new(
        Units::new(Formulas::from_rows([]))
            .with_achievements(rows)
            .with_achievement_texts(texts)
            .with_achievement_categories(vec![category(10, "General", 0), category(5, "Tradeskills", 0)]),
    );
    let done = |id: u16, time: u64| AchievementRecord { achievement_id: id, value_c: time, ..Default::default() };
    units.apply(&AnyMessage::AchievementList(AchievementList {
        achievements: vec![done(1, 100), done(2, 300), done(3, 0), done(4, 200), done(5, 400)],
        ..Default::default()
    }));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(AchievementsLib).unwrap();
    rt.eval("t", "A = require 'AchievementsLib'").unwrap();
    let ask = |e: &str| format!("{:?}", rt.eval("t", &format!("return {e}")).unwrap());

    // 5 is under root 5 and never listed, 3 is not complete, 4 is the guild's.
    rt.eval("t", "R = A.GetRecentCompletedAchievements()").unwrap();
    assert_eq!(ask("#R, R[1]:GetId(), R[2]:GetId()"), "MultiValue([Integer(2), Integer(2), Integer(1)])");
    assert_eq!(ask("#A.GetRecentCompletedAchievements(1)"), "MultiValue([Integer(1)])");
    assert_eq!(ask("A.GetRecentCompletedAchievements(5, true)[1]:GetId()"), "MultiValue([Integer(4)])");

    let one = "R[2]";
    assert_eq!(
        ask(&format!("{one}:GetName(), {one}:GetDescription(), {one}:GetProgressText(), {one}:GetPoints(), {one}:IsComplete()")),
        r#"MultiValue([String("Tier One"), String("Do it"), String("0/1"), Integer(25), Boolean(true)])"#
    );
    assert_eq!(
        ask(&format!("{one}:GetChildTier():GetId(), {one}:GetParentTier(), R[1]:GetParentTier() == {one}, {one}:IsChecklist()")),
        "MultiValue([Integer(2), Nil, Boolean(true), Boolean(true)])"
    );
    assert_eq!(ask(&format!("{one}:IsGuildAchievement(), {one}:IsCurrencyShown(), {one}:GetCategoryId()")), "MultiValue([Boolean(false), Boolean(false), Integer(10)])");
}

#[test]
fn achievements_for_a_category_and_under_it() {
    let rows = vec![
        (3, row(12, 0, 0.0)),
        (1, row(11, 0, 0.0)),
        (2, row(12, 4, 0.0)),
        (4, row(12, 2, 0.0)),
    ];
    let units = Rc::new(Units::new(Formulas::from_rows([])).with_achievements(rows).with_achievement_categories(vec![
        category(1, "General", 0),
        category(11, "Quests", 1),
        category(12, "Algoroc", 11),
    ]));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(AchievementsLib).unwrap();
    rt.eval("t", "A = require 'AchievementsLib'").unwrap();
    let ids = |args: &str| {
        let v = rt
            .eval("t", &format!("local r = {{}} for _, a in ipairs(A.GetAchievementsForCategory({args})) do r[#r+1] = a:GetId() end return table.concat(r, ',')"))
            .unwrap();
        format!("{v:?}")
    };
    assert_eq!(ids("12"), r#"MultiValue([String("3")])"#);
    assert_eq!(ids("11, false"), r#"MultiValue([String("1")])"#);
    assert_eq!(ids("11, true"), r#"MultiValue([String("1,3")])"#);
    assert_eq!(ids("1, true, true"), r#"MultiValue([String("2")])"#);
}

#[test]
fn guild_points_and_category_parents() {
    let units = Rc::new(
        Units::new(Formulas::from_rows([]))
            .with_achievement_categories(vec![category(1, "General", 0), category(10, "Zones", 1)]),
    );
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(AchievementsLib).unwrap();
    let ask = |e: &str| format!("{:?}", rt.eval("t", &format!("A = require 'AchievementsLib' return {e}")).unwrap());
    // A category's parent (0 at the top), nil without a row.
    assert_eq!(
        ask("A.GetCategoryParent(10), A.GetCategoryParent(1), A.GetCategoryParent(99), A.GetCategoryParent()"),
        "MultiValue([Integer(1), Integer(0), Nil, Nil])"
    );
    assert_eq!(ask("A.GetGuildAchievementPoints()"), "MultiValue([Integer(0)])");
}

#[test]
fn the_category_of_a_matching_game() {
    use openstar_lua::content_finder::{ContentFinderData, MatchEntry, MatchingGameMapRow, MatchingGameTypeRow};
    let map = |id, game_type_id, achievement_category| MatchingGameMapRow {
        id,
        game_type_id,
        achievement_category,
        ..Default::default()
    };
    let dungeon = MatchingGameTypeRow { id: 7, match_type: 1, ..Default::default() };
    let mut data = ContentFinderData { maps: vec![map(1, 7, 0), map(2, 7, 999), map(3, 7, 71), map(4, 7, 72)], ..Default::default() };
    data.types.insert(7, dungeon.clone());
    let units = Rc::new(
        Units::new(Formulas::from_rows([])).with_content_finder(data).with_achievement_categories(vec![
            category(0x41, "Dungeons", 0),
            category(0x16b, "Other", 0),
            category(71, "Stormtalon", 0x41),
            category(72, "Kel Voreth", 0x41),
        ]),
    );
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(AchievementsLib).unwrap();
    let entry = |match_type, map: Option<MatchingGameMapRow>, game_type: Option<MatchingGameTypeRow>| MatchEntry {
        match_type,
        veteran: 0,
        max_prime_level: 0,
        map,
        game_type,
    };
    let g = rt.lua().globals();
    g.set("Random", entry(1, None, None)).unwrap();
    g.set("RandomOther", entry(3, None, None)).unwrap();
    g.set("Map", entry(1, Some(map(4, 7, 72)), Some(dungeon.clone()))).unwrap();
    g.set("NoCategory", entry(1, Some(map(1, 7, 0)), Some(dungeon.clone()))).unwrap();
    g.set("Missing", entry(1, Some(map(2, 7, 999)), Some(dungeon.clone()))).unwrap();
    g.set("TypeOnly", entry(1, None, Some(dungeon))).unwrap();
    let ask = |e: &str| {
        format!(
            "{:?}",
            rt.eval(
                "t",
                &format!(
                    "A = require 'AchievementsLib' local t = A.GetCategoryForMatchingGame({e}) \
                     if type(t) ~= 'table' then return tostring(t) end \
                     return tostring(t.nCategoryId) .. '/' .. tostring(t.strCategoryName)"
                )
            )
            .unwrap()
        )
    };
    // A random queue goes by its MatchType; one the switch does not name falls back to 363.
    assert_eq!(ask("Random"), r#"MultiValue([String("65/Dungeons")])"#);
    assert_eq!(ask("RandomOther"), r#"MultiValue([String("363/Other")])"#);
    // A map's own category; an empty table for none; nil for an id without a row.
    assert_eq!(ask("Map"), r#"MultiValue([String("72/Kel Voreth")])"#);
    assert_eq!(ask("NoCategory"), r#"MultiValue([String("nil/nil")])"#);
    assert_eq!(ask("Missing"), r#"MultiValue([String("nil")])"#);
    // A game type without a map: the first map of that type whose category has a row.
    assert_eq!(ask("TypeOnly"), r#"MultiValue([String("71/Stormtalon")])"#);
    // Not an entry.
    assert_eq!(ask("{}"), r#"MultiValue([String("nil")])"#);
}

/// Type 6 (kind 1) checks quests off, 35 (kind 0) counts crafted items, 44 (kind 5) learned schematics.
fn detailed() -> (LuaRuntime, Rc<Units>) {
    let row = |type_id, category, value| AchievementRow {
        type_id,
        category,
        value,
        texts: [1, 2, 3],
        point_enum: 1,
        perc_to_show: 50.0,
        ..Default::default()
    };
    let rows = HashMap::from([
        (10, AchievementRow { zone: 7, character_title: 40, group: 1, sub_group: 2, ..row(6, 30, 0) }),
        (11, AchievementRow { object_id: 500, zone: 8, ..row(35, 51, 3) }),
        (12, row(44, 51, 0)),
        // The next tier of 11, the standing 8 with a faction, and a crafting achievement with a checklist.
        (14, AchievementRow { parent_tier: 11, ..row(35, 51, 9) }),
        (15, AchievementRow { object_id: 260, object_alt: 8, ..row(0x2a, 30, 1) }),
        (16, row(0x4c, 51, 4)),
        // Flag 2: tells nothing but that it was granted.
        (13, AchievementRow { flags: 2, ..row(35, 30, 1) }),
    ]);
    let details = AchievementDetails {
        checklists: HashMap::from([
            // Out of order, one quest without a row and one bit past the mask.
            (10, vec![check(2, 902), check(0, 900), check(1, 999), check(32, 900)]),
            // Schematic 72 has no row.
            (12, vec![check(0, 70), check(1, 71), check(2, 72)]),
            (16, vec![check(0, 501)]),
        ]),
        groups: HashMap::from([(1, "Weaponsmith".into())]),
        sub_groups: HashMap::from([(2, "Novice".into())]),
        ..Default::default()
    };
    let mut tradeskill = TradeskillTables::default();
    let schematic = |tradeskill, tier, output| SchematicRow { tradeskill, tier, output, ..Default::default() };
    tradeskill.schematics.insert(70, schematic(1, 1, 500));
    tradeskill.schematics.insert(71, schematic(1, 2, 501));
    // Of another tradeskill, and without a tier.
    tradeskill.schematics.insert(73, schematic(2, 1, 500));
    tradeskill.schematics.insert(74, schematic(1, 0, 500));
    tradeskill.schematic_names.insert(70, "Blade".into());
    tradeskill.tradeskills.insert(1, TradeskillDef { achievement_category: 50, ..Default::default() });
    let mut schematics = [0; 8];
    schematics[..3].copy_from_slice(&[70, 99, 71]);
    let reward = AchievementRewardRow { faction: 0, faction_amount: 0, talent_points: 2, schematics };
    tradeskill.rewards_of_achievement.insert(11, reward);
    tradeskill.bonuses_of_achievement.insert(11, vec![5]);
    tradeskill.bonuses.insert(5, BonusRow { icon: "Icon".into(), name: "Thrift".into(), tooltip: "Tip".into() });
    let quest = |title: &str| QuestText { title: title.into(), ..Default::default() };
    let quests = QuestData { texts: [(900, quest("First")), (902, quest("Third"))].into(), ..Default::default() };
    let categories = vec![category(30, "Quests", 0), category(5, "Tradeskills", 0), category(50, "Smith", 5), category(51, "Novice", 50)];
    let zones = [(7, "Algoroc", 0), (8, "Galeras", 0), (9, "Gallow", 7)]
        .map(|(id, name, parent)| (id, ZoneRow { name: name.into(), parent, ..Default::default() }));
    let text = |id| Some(if id == 0x83ee { "Granted: $1n" } else { "" }.to_string());
    let units = Units::new(Formulas::from_rows([]))
        .with_achievements(rows)
        .with_achievement_texts(HashMap::from([(1, "Title".into()), (2, "Done".into()), (3, "Do".into())]))
        .with_achievement_categories(categories)
        .with_achievement_details(details)
        .with_crafting_tables(CraftingTables { tradeskill, ..Default::default() })
        .with_quest_data(quests)
        .with_world_zones(zones.into())
        .with_dialog_data(DialogData { text: Some(std::sync::Arc::new(text)), ..Default::default() });
    let units = Rc::new(units);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    let item = |id| ItemDef { id, ..Default::default() };
    rt.attach_items(Rc::new(ItemData { items: [(500, item(500)), (501, item(501))].into(), ..Default::default() }));
    rt.register(AchievementsLib).unwrap();
    // Bit 1 of 10 is no entry, whatever the mask says.
    let records = [
        record(10, 0b111, 0, 0), record(11, 2, 0, 0), record(12, 0b10, 0, 0), record(14, 0, 0, 0), record(15, 1, 0, 0),
        record(16, 0, 0, 0),
    ];
    units.apply(&AnyMessage::AchievementList(AchievementList { achievements: records.into() }));
    rt.eval("t", "A = require 'AchievementsLib' B = {} for _, a in ipairs(A.GetAchievements()) do B[a:GetId()] = a end \
        for _, a in ipairs(A.GetTradeskillAchievements(1)) do B[a:GetId()] = a end").unwrap();
    (rt, units)
}

fn check(bit: u32, object: u32) -> ChecklistRow {
    ChecklistRow { bit, object, ..Default::default() }
}

fn record(achievement_id: u16, value_a: u32, value_b: u32, value_c: u64) -> AchievementRecord {
    AchievementRecord { achievement_id, value_a, value_b, value_c }
}

fn ask(rt: &LuaRuntime, e: &str) -> String {
    let v = rt.eval("t", &format!("return {e}")).unwrap();
    v.iter().map(|v| v.to_string().unwrap()).collect::<Vec<_>>().join("|")
}

#[test]
fn an_achievement_tells_its_category_zone_counts_and_rewards() {
    let (rt, units) = detailed();
    assert_eq!(ask(&rt, "B[10]:GetCategory(), B[10]:GetGroup(), B[10]:GetSubGroup(), B[10]:GetSubGroupId()"), "Quests|Weaponsmith|Novice|2");
    assert_eq!(ask(&rt, "B[10]:GetWorldZoneId(), B[11]:GetGroup(), B[10].GetCategory(nil), B[10].GetSubGroupId(nil)"), "7|||0");
    // Two entries have a quest, both checked; the crafted items are counted.
    assert_eq!(ask(&rt, "B[10]:GetNumCompleted(), B[10]:GetNumNeeded()"), "2|2");
    assert_eq!(ask(&rt, "B[11]:GetNumCompleted(), B[11]:GetNumNeeded()"), "2|3");
    assert_eq!(ask(&rt, "B[12]:GetNumCompleted(), B[12]:GetNumNeeded()"), "1|2");
    // A tier at 0 is as far as the one before it.
    assert_eq!(ask(&rt, "B[14]:GetNumCompleted(), B[14]:GetNumNeeded()"), "2|9");
    // A standing goes by the reputation: 8000 for level 8.
    assert_eq!(ask(&rt, "B[15]:GetNumCompleted(), B[15]:GetNumNeeded()"), "0|8000");
    assert_eq!(ask(&rt, "B[10]:GetRewards().strTitle ~= nil, next(B[11]:GetRewards())"), "true|nil");
    assert_eq!(ask(&rt, "B[10]:GetDateCompleted()"), "");
    // 2015-03-14 00:00 UTC, and 13:05:09 that day.
    for (time, date) in [(0, "3/14/2015 12:00:00 AM"), (47_109, "3/14/2015 1:05:09 PM")] {
        let time = 130_707_648_000_000_000 + time * 10_000_000;
        units.apply(&AnyMessage::AchievementList(AchievementList { achievements: vec![record(10, 0, 0, time)] }));
        assert_eq!(ask(&rt, "B[10]:GetDateCompleted()"), date);
    }
}

#[test]
fn a_checklist_names_what_each_bit_asks_for() {
    let (rt, _units) = detailed();
    let list = |id: u32| {
        let code = format!(
            "local s = {{}} for _, c in ipairs(B[{id}]:GetChecklistItems()) do s[#s + 1] = c.strChecklistEntry .. '/' .. \
             tostring(c.bIsComplete) .. '/' .. tostring(c.idSchematic) end return table.concat(s, ' ')"
        );
        rt.eval("t", &code).unwrap()[0].to_string().unwrap()
    };
    assert_eq!(list(10), "First/true/nil Third/true/nil");
    // A schematic goes by its own name.
    assert_eq!(list(12), "Blade/false/70 /true/71");
    assert_eq!(ask(&rt, "B[11]:GetChecklistItems()"), "nil");
}

#[test]
fn a_tradeskill_achievement_tells_its_schematics_and_bonuses() {
    let (rt, units) = detailed();
    assert_eq!(ask(&rt, "B[10]:GetTradeskillRewards(), #B[10]:GetTradeskillSchematicsRequired()"), "nil|0");
    rt.eval("t", "R = B[11]:GetTradeskillRewards()").unwrap();
    // Schematic 99 has no row.
    assert_eq!(ask(&rt, "R.nTalentPoints, R.idFaction, #R.arSchematics, R.arSchematics[2].idSchematic"), "2|nil|2|71");
    assert_eq!(ask(&rt, "R.arSchematics[1].itemCrafted ~= nil, #R.arBonuses, R.arBonuses[1].strName"), "true|1|Thrift");
    // The schematics are those of a profession the player has.
    assert_eq!(ask(&rt, "#B[11]:GetTradeskillSchematicsRequired()"), "0");
    let record = TradeskillRecord { tradeskill_id: 1, ..Default::default() };
    units.apply(&AnyMessage::ProfessionUpdate(ProfessionUpdate { record }));
    assert_eq!(ask(&rt, "#B[11]:GetTradeskillSchematicsRequired(), B[11]:GetTradeskillSchematicsRequired()[1]"), "1|70");
    assert_eq!(ask(&rt, "#B[16]:GetTradeskillSchematicsRequired(), B[16]:GetTradeskillSchematicsRequired()[1]"), "1|71");
}

#[test]
fn the_library_lists_by_kind_tradeskill_and_zone() {
    let (rt, _units) = detailed();
    // Under the tradeskill root an achievement is only its tradeskill's.
    assert_eq!(ask(&rt, "#A.GetAchievements(), #A.GetAchievements(true), #A.GetTradeskillAchievements(1)"), "2|0|4");
    assert_eq!(ask(&rt, "select('#', A.GetTradeskillAchievements(2))"), "0");
    // Every row's zone counts, a tradeskill's too; zone 9 lies in zone 7.
    assert_eq!(ask(&rt, "#A.GetAchievementZones(), A.GetAchievementZones()[1].nId, A.GetAchievementZones()[1].strName"), "2|7|Algoroc");
    assert_eq!(ask(&rt, "#A.GetCategoriesForZone(8), A.GetCategoriesForZone(7)[1].strCategoryName"), "0|Quests");
    assert_eq!(ask(&rt, "#A.GetCategoriesForZone(9), A.GetCategoriesForZone(9)[1].nCategoryId"), "1|30");
}

#[test]
fn updates_tell_progress_completion_and_revocation() {
    let (rt, units) = detailed();
    let update = |flag, records: Vec<AchievementRecord>| {
        units.drain_ui_events();
        units.apply(&AnyMessage::AchievementUpdate(AchievementUpdate { flag, achievements: records }));
        units.drain_ui_events().into_iter().map(|e| (e.name, e.args)).collect::<Vec<_>>()
    };
    let ach = EventArg::Achievement;
    let count = |needed| EventArg::AchievementCount { id: 11, needed };
    assert_eq!(
        update(false, vec![record(11, 1, 0, 0)]),
        [
            ("TradeskillAchievementUpdate", vec![ach(11), count(false), count(true)]),
            ("ProfessionAchievementUpdated", vec![ach(11)]),
        ]
    );
    assert_eq!(ask(&rt, "B[11]:GetNumCompleted(), B[11]:GetNumNeeded()"), "1|3");
    // A tradeskill's checklist tells no counts.
    assert_eq!(update(false, vec![record(12, 1, 0, 0)]), [("ProfessionAchievementUpdated", vec![ach(12)])]);
    let done = update(false, vec![record(10, 7, 0, 9), record(11, 3, 0, 9)]);
    let names: Vec<_> = done.iter().map(|e| e.0).filter(|n| !n.contains("Tutorial")).collect();
    assert_eq!(
        names,
        [
            "AlertAchievement", "AchievementGranted", "AchievementUpdated", "AlertAchievement",
            "TradeskillAchievementComplete", "AchievementGranted", "ProfessionAchievementUpdated",
        ]
    );
    assert_eq!(done[0].1, [EventArg::AchievementGranted(10)]);
    // A hidden one is only granted; a revoked one only updated; an unknown one ends the message.
    assert_eq!(update(false, vec![record(13, 1, 0, 9)]), [("AchievementGranted", vec![ach(13)])]);
    assert_eq!(update(true, vec![record(10, 0, 0, 0)]), [("AchievementUpdated", vec![ach(10)])]);
    assert_eq!(update(false, vec![record(99, 0, 0, 0), record(10, 0, 0, 0)]), []);
}

#[test]
fn a_granted_achievement_is_told_by_its_title() {
    let (rt, units) = detailed();
    let handler = "O = {} function O:On(s) Seen = s end Apollo.RegisterEventHandler('AlertAchievement', 'On', O)";
    rt.eval("t", handler).unwrap();
    let achievements = vec![record(10, 7, 0, 9)];
    units.apply(&AnyMessage::AchievementUpdate(AchievementUpdate { flag: false, achievements }));
    rt.fire_unit_events();
    assert_eq!(ask(&rt, "Seen"), "Granted: Title");
}
