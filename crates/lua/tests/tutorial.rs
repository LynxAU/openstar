//! `GameLib.GetTutorialLayouts` (`FUN_1406fd3b0`) over `TutorialLayout.tbl`, the pending tutorials and the viewed
//! set (`FUN_1406fd2b0`, `FUN_1406fd350`), the tutorial lists and pages (`FUN_140438080`, `FUN_1406fbfe0`) and the
//! visibility flags (`FUN_1406fd6d0`, `FUN_1406fd980`, `FUN_1406fd9e0`, `FUN_1406fd940`).

use std::rc::Rc;

use openstar_lua::openstar_rules::{FormulaRow, Formulas};
use openstar_lua::openstar_wire::{
    AnyMessage, RegisterUnitKind20, RegisterUnitKindBody, RegisterWorldUnit, TutorialPopup,
};
use openstar_lua::tutorial::{Tutorial, TutorialAnchor, TutorialLayout, TutorialPage};
use openstar_lua::{GameInfo, GameLib, LuaRuntime, SoundRequest, UnitState, Units};

fn runtime(layouts: Vec<TutorialLayout>) -> LuaRuntime {
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::new(Units::new(Formulas::from_rows([])).with_tutorial_layouts(layouts)));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    rt
}

fn eval(rt: &LuaRuntime, code: &str) -> Vec<String> {
    rt.eval("t", code).unwrap().iter().map(|v| format!("{v:?}")).collect()
}

#[test]
fn layouts_in_row_order() {
    let rt = runtime(vec![
        TutorialLayout { id: 3, form: "TutorialPrompt_Small".into(), flags: 0 },
        TutorialLayout { id: 1, form: "TutorialPrompt_Relative".into(), flags: 3 },
    ]);
    assert_eq!(
        eval(
            &rt,
            "require 'GameLib' local t = GameLib.GetTutorialLayouts() \
             return #t, t[1].nId, t[1].strForm, t[1].bIsRelative, t[2].nId, t[2].strForm, t[2].bIsRelative"
        ),
        [
            "Integer(2)",
            "Integer(3)",
            "String(\"TutorialPrompt_Small\")",
            "Boolean(false)",
            "Integer(1)",
            "String(\"TutorialPrompt_Relative\")",
            "Boolean(true)",
        ]
    );
}

#[test]
fn nothing_without_rows() {
    let rt = runtime(Vec::new());
    assert_eq!(eval(&rt, "require 'GameLib' return GameLib.GetTutorialLayouts()"), ["Nil"]);
}

#[test]
fn pending_tutorials() {
    let mut rt = LuaRuntime::new().unwrap();
    let units = Rc::new(Units::new(Formulas::from_rows([])));
    rt.attach_units(Rc::clone(&units));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    // Nothing before the character's first popup.
    assert_eq!(eval(&rt, "require 'GameLib' return GameLib.GetPendingTutorials()"), ["Nil"]);
    units.set_pending_tutorials(Some([40, 7].into_iter().collect()));
    assert_eq!(
        eval(&rt, "local t = GameLib.GetPendingTutorials() return #t, t[1].nTutorialId, t[2].nTutorialId"),
        ["Integer(2)", "Integer(7)", "Integer(40)"]
    );
}

#[test]
fn marking_a_tutorial_viewed() {
    let mut rt = LuaRuntime::new().unwrap();
    let units = Rc::new(Units::new(Formulas::from_rows([])));
    rt.attach_units(Rc::clone(&units));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    let viewed = |rt: &LuaRuntime| eval(rt, "require 'GameLib' return GameLib.IsTutorialViewed(7)");
    assert_eq!(viewed(&rt), ["Boolean(false)"]);
    // Nothing happens without a player.
    eval(&rt, "GameLib.MarkTutorialViewed(7, true)");
    assert_eq!(viewed(&rt), ["Boolean(false)"]);
    let m = RegisterWorldUnit {
        unit_id: 3,
        kind_body_08: RegisterUnitKindBody::PlayerCandidate(RegisterUnitKind20::default()),
        ..Default::default()
    };
    assert!(units.apply(&AnyMessage::RegisterWorldUnit(m)));
    units.set_player(Some(3));
    units.set_pending_tutorials(Some([7, 40].into_iter().collect()));
    eval(&rt, "GameLib.MarkTutorialViewed(7, true)");
    assert_eq!(viewed(&rt), ["Boolean(true)"]);
    // Viewing it also takes it off the pending list.
    assert_eq!(
        eval(&rt, "local t = GameLib.GetPendingTutorials() return #t, t[1].nTutorialId"),
        ["Integer(1)", "Integer(40)"]
    );
    eval(&rt, "GameLib.MarkTutorialViewed(7, false)");
    assert_eq!(viewed(&rt), ["Boolean(false)"]);
    // Id 0 is never viewed.
    eval(&rt, "GameLib.MarkTutorialViewed(0, true)");
    assert_eq!(eval(&rt, "return GameLib.IsTutorialViewed(0)"), ["Boolean(false)"]);
}

fn page(page: u32, title: &str) -> TutorialPage {
    TutorialPage {
        page,
        layout: 3,
        title: Some(title.into()),
        bodies: [Some(format!("{title} body")), None, Some("last".into())],
        sprites: ["Sprite1".into(), String::new(), String::new()],
        sound: if page == 1 { 77 } else { 0 },
    }
}

fn tutorial_units() -> Rc<Units> {
    let tutorials = [
        (5, Tutorial { flags: 4, category: 2, pages: vec![page(0, "Moving"), page(1, "Jumping")], ..Default::default() }),
        // Hidden from the lists by flags & 8.
        (6, Tutorial { flags: 8, category: 2, pages: vec![page(0, "Hidden")], ..Default::default() }),
        // No pages: left out, and GetTutorial gives nil.
        (7, Tutorial { flags: 0, category: 2, ..Default::default() }),
        (9, Tutorial { flags: 0, category: 4, pages: vec![page(0, "Combat"), page(1, "Blocking")], ..Default::default() }),
    ];
    let layouts = vec![TutorialLayout { id: 3, form: "TutorialPrompt_Small".into(), flags: 0 }];
    let units = Units::new(Formulas::from_rows([])).with_tutorial_layouts(layouts);
    Rc::new(units.with_tutorials(tutorials.into_iter().collect()))
}

#[test]
fn tutorial_lists() {
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(tutorial_units());
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    assert_eq!(
        eval(
            &rt,
            "require 'GameLib' local t = GameLib.GetAllTutorials() \
             return #t, t[1].id, t[1].title, t[1].tutorialCategoryEnum, t[1].viewed, t[2].id, t[2].title"
        ),
        [
            "Integer(2)",
            "Integer(5)",
            "String(\"Moving\")",
            "Integer(2)",
            "Boolean(false)",
            "Integer(9)",
            "String(\"Combat\")"
        ]
    );
    assert_eq!(
        eval(&rt, "local t = GameLib.GetTutorialsForCategory(4) return #t, t[1].id"),
        ["Integer(1)", "Integer(9)"]
    );
    assert_eq!(eval(&rt, "return #GameLib.GetTutorialsForCategory(3)"), ["Integer(0)"]);
    assert_eq!(
        eval(
            &rt,
            "return GameLib.IsTutorialNoPageAlert(5), GameLib.IsTutorialNoPageAlert(9), \
             GameLib.IsTutorialNoPageAlert(1)"
        ),
        ["Boolean(true)", "Boolean(false)", "Nil"]
    );
}

#[test]
fn tutorial_pages() {
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(tutorial_units());
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    assert_eq!(
        eval(
            &rt,
            "require 'GameLib' local t = GameLib.GetTutorial(5) \
             return t.nTutorialId, t.eTutorialCategory, t.bIsViewed, #t, t[2].strTitle, t[1].nLayoutId, \
             t[1].strLayoutForm, #t[1].tSprites, t[1].tSprites[1], #t[1].tBody, t[1].tBody[1], t[1].tBody[2], t[1].tBody[3]"
        ),
        [
            "Integer(5)",
            "Integer(2)",
            "Boolean(false)",
            "Integer(2)",
            "String(\"Jumping\")",
            "Integer(3)",
            "String(\"TutorialPrompt_Small\")",
            "Integer(3)",
            "String(\"Sprite1\")",
            "Integer(3)",
            "String(\"Moving body\")",
            "String(\"\")",
            "String(\"last\")"
        ]
    );
    assert_eq!(eval(&rt, "return GameLib.GetTutorial(7), GameLib.GetTutorial(1)"), ["Nil", "Nil"]);
}

/// `FUN_1403b77d0`: a new item that can be salvaged, and one that begins a quest.
#[test]
fn new_items_raise_tutorials() {
    use openstar_lua::openstar_wire::{ItemAdd, ItemLocation, ItemRecord};
    use openstar_lua::{ItemData, ItemDef};
    let popup = || Tutorial { pages: vec![page(0, "New")], ..Default::default() };
    let tutorials = [(56, popup()), (343, popup()), (116, popup())];
    let rows = [(0x40a, FormulaRow { ints: [7, 0, 0, 0, 0], ..Default::default() })];
    let layouts = vec![TutorialLayout { id: 3, form: "TutorialPrompt_Small".into(), flags: 0 }];
    let units = Units::new(Formulas::from_rows(rows)).with_tutorial_layouts(layouts);
    let units = Rc::new(units.with_tutorials(tutorials.into_iter().collect()));
    let level = |level| units.insert(1, UnitState { kind: 20, level, ..Default::default() });
    level(6);
    units.set_player(Some(1));
    let item = |id, item_type, kind_flags| (id, ItemDef { id, item_type, kind_flags, power_level: 5, ..Default::default() });
    let items = ItemData {
        items: [item(80, 9, 0), item(81, 220, 0x100)].into(),
        salvage: [(9, vec![1])].into(),
        ..Default::default()
    };
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.attach_items(Rc::new(items));
    let add = |item_id, flags| {
        let location = ItemLocation { location: 1, slot: item_id };
        let item = ItemRecord { item_guid: item_id.into(), item_id, location, stack_count: 1, flags, ..Default::default() };
        units.drain_ui_events();
        units.apply(&AnyMessage::ItemAdd(ItemAdd { item, reason: 21 }));
        let told = units.drain_ui_events().into_iter().filter(|e| e.name == "ShowTutorial");
        told.map(|e| format!("{:?}", e.args[0])).collect::<Vec<_>>()
    };
    // Not below the level for salvaging, nor one that may not be.
    assert!(add(80, 0).is_empty());
    level(7);
    assert!(add(80, 0x10).is_empty());
    assert_eq!(add(80, 0), ["Int(56)"]);
    assert!(add(80, 0).is_empty(), "it waits to be seen");
    assert_eq!(add(81, 0), ["Int(343)", "Int(116)"]);
}

#[test]
fn visibility_flags_and_reset() {
    let mut rt = LuaRuntime::new().unwrap();
    let units = tutorial_units();
    rt.attach_units(Rc::clone(&units));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    // Every category starts visible.
    assert_eq!(
        eval(
            &rt,
            "require 'GameLib' local t = GameLib.GetTutorialVisibilityFlags() \
             return #t, t[1], t[31], GameLib.IsTutorialCategoryVisible(4)"
        ),
        ["Integer(31)", "Boolean(true)", "Boolean(true)", "Boolean(true)"]
    );
    eval(&rt, "GameLib.ToggleTutorialVisibilityFlags(4)");
    assert_eq!(
        eval(
            &rt,
            "return GameLib.IsTutorialCategoryVisible(4), GameLib.GetTutorialVisibilityFlags()[5], \
             GameLib.IsTutorialCategoryVisible(36), GameLib.IsTutorialCategoryVisible(3)"
        ),
        ["Boolean(false)", "Boolean(false)", "Boolean(false)", "Boolean(true)"]
    );
    units.set_pending_tutorials(Some([5].into_iter().collect()));
    eval(&rt, "GameLib.ResetTutorials()");
    assert_eq!(
        eval(&rt, "return GameLib.IsTutorialCategoryVisible(4), #GameLib.GetPendingTutorials()"),
        ["Boolean(true)", "Integer(0)"]
    );
}

#[test]
fn tutorial_sounds() {
    let mut rt = LuaRuntime::new().unwrap();
    let units = tutorial_units();
    rt.attach_units(Rc::clone(&units));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    // Pages are 1-based; the second page of each tutorial has a sound.
    assert_eq!(
        eval(
            &rt,
            "require 'GameLib' return GameLib.HasTutorialSound(9), GameLib.HasTutorialSound(9, 2), \
             GameLib.HasTutorialSound(9, 3), GameLib.HasTutorialSound(1, 2)"
        ),
        ["Boolean(false)", "Boolean(true)", "Boolean(false)", "Nil"]
    );
    eval(&rt, "GameLib.PlayTutorialSound(9, 1)");
    assert_eq!(units.tutorial_sound(), None);
    assert!(units.drain_context_sounds().is_empty());
    eval(&rt, "GameLib.PlayTutorialSound(9, 2)");
    assert_eq!(units.tutorial_sound(), Some(77));
    eval(&rt, "GameLib.StopTutorialSound()");
    assert_eq!(units.tutorial_sound(), None);
    assert_eq!(units.drain_context_sounds(), [SoundRequest::Tutorial(Some(77)), SoundRequest::Tutorial(None)]);
    // A hidden category plays nothing.
    eval(&rt, "GameLib.ToggleTutorialVisibilityFlags(4) GameLib.PlayTutorialSound(9, 2)");
    assert_eq!(units.tutorial_sound(), None);
}

#[test]
fn disabling_a_tutorials_category() {
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(tutorial_units());
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    // Tutorial 9 is category 4; 0 and an unknown tutorial change nothing; disabling twice keeps the bit clear.
    eval(&rt, "require 'GameLib' GameLib.DisableTutorialType(0) GameLib.DisableTutorialType(40)");
    assert_eq!(eval(&rt, "return GameLib.IsTutorialCategoryVisible(4)"), ["Boolean(true)"]);
    eval(&rt, "GameLib.DisableTutorialType(9) GameLib.DisableTutorialType(9)");
    assert_eq!(
        eval(&rt, "return GameLib.IsTutorialCategoryVisible(4), GameLib.IsTutorialCategoryVisible(2)"),
        ["Boolean(false)", "Boolean(true)"]
    );
}

/// `GameLib.GetTutorialAnchorInfo` (`FUN_1406fdcd0`): the `TutorialAnchor.tbl` row, offsets signed, nothing without
/// a row.
#[test]
fn tutorial_anchor_info() {
    let anchors = [
        (2, TutorialAnchor { orientation: 4, h_offset: -15, v_offset: 30, flags: 1 }),
        (5, TutorialAnchor { orientation: 8, h_offset: 0, v_offset: 0, flags: 2 }),
    ];
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::new(Units::new(Formulas::from_rows([])).with_tutorial_anchors(anchors.into())));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    assert_eq!(
        eval(
            &rt,
            "require 'GameLib' local a = GameLib.GetTutorialAnchorInfo(2) \
             return a.eTutorialAnchorOrientation, a.nHorizOffset, a.nVertOffset, a.bOrientToBottom, \
             GameLib.GetTutorialAnchorInfo(5).bOrientToBottom"
        ),
        ["Integer(4)", "Integer(-15)", "Integer(30)", "Boolean(true)", "Boolean(false)"]
    );
    assert!(rt.eval("t", "return GameLib.GetTutorialAnchorInfo(3)").unwrap().is_empty());
}

/// Units whose player is character 77 of level 3, with a tutorial for each thing that decides whether one shows.
fn shown_units() -> Rc<Units> {
    let popup = |f: &dyn Fn(&mut Tutorial)| {
        let mut t = Tutorial { flags: 4, category: 1, popup: Some("Look here".into()), anchor: 13, ..Default::default() };
        f(&mut t);
        t
    };
    let tutorials = [
        (1, popup(&|_| {})),
        (2, popup(&|t| (t.flags, t.popup, t.anchor, t.pages) = (1, None, 18, vec![page(0, "Page")]))),
        (3, popup(&|t| (t.flags, t.category) = (6, 4))),
        (4, popup(&|t| t.category = 4)),
        (5, popup(&|t| t.min_level = 4)),
    ];
    let layouts = vec![TutorialLayout { id: 3, form: "TutorialPrompt_Small".into(), flags: 0 }];
    let units = Units::new(Formulas::from_rows([])).with_tutorial_layouts(layouts);
    let units = units.with_tutorials(tutorials.into_iter().collect());
    units.insert(1, UnitState { kind: 20, level: 3, character: Some((1, 77)), ..Default::default() });
    units.set_player(Some(1));
    units.drain_ui_events();
    Rc::new(units)
}

fn popup(units: &Units, id: u32) -> Option<String> {
    assert!(units.apply(&AnyMessage::TutorialPopup(TutorialPopup { tutorial_page_id: id })));
    let events = units.drain_ui_events();
    assert!(events.len() < 2);
    events.first().map(|e| format!("{}{:?}", e.name, e.args))
}

/// What the manager's constructor (`FUN_140436fb0`) takes of the tables: the tutorials with pages but for the one
/// `GameFormula` 1336 names, and those of `flags & 4` with an anchor.
#[test]
fn the_manager_leaves_out_one_tutorial_and_those_with_nothing_to_show() {
    let popup_text = Some("Look here".to_string());
    let of = |flags, anchor, pages| Tutorial { flags, anchor, pages, popup: popup_text.clone(), ..Default::default() };
    let tutorials = [
        (306, of(3, 18, vec![page(0, "C.R.E.D.D.")])),
        (307, of(3, 18, vec![page(0, "Account Inventory")])),
        (308, of(0, 18, vec![TutorialPage { layout: 9, ..page(0, "No such layout") }])),
        (290, of(0, 13, Vec::new())),
        (62, of(4, 9, Vec::new())),
        (61, Tutorial { popup: None, ..of(4, 9, Vec::new()) }),
        (63, of(4, 18, Vec::new())),
        (64, of(4, 73, Vec::new())),
        (415, of(4, 0, Vec::new())),
    ];
    let formula = FormulaRow { ints: [306, 0, 0, 0, 0], ..Default::default() };
    let layouts = vec![TutorialLayout { id: 3, form: "TutorialPrompt_Small".into(), flags: 0 }];
    let units = Units::new(Formulas::from_rows([(1336, formula)])).with_tutorial_layouts(layouts);
    let units = units.with_tutorials(tutorials.into_iter().collect());
    units.insert(1, UnitState { kind: 20, level: 3, character: Some((1, 77)), ..Default::default() });
    units.set_player(Some(1));
    units.drain_ui_events();
    let shown: Vec<u32> =
        [306, 307, 308, 290, 62, 61, 63, 64, 415].into_iter().filter(|&id| popup(&units, id).is_some()).collect();
    assert_eq!(shown, [307, 62]);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::new(units));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    let code = "require 'GameLib' local t = GameLib.GetAllTutorials() return #t, t[1].id, GameLib.GetTutorial(306)";
    assert_eq!(eval(&rt, code), ["Integer(1)", "Integer(307)", "Nil"]);
}

#[test]
fn a_popup_shows_once() {
    let units = shown_units();
    assert_eq!(popup(&units, 1).unwrap(), r#"ShowTutorial[Int(1), Bool(false), Str("Look here"), Int(13), Bool(false)]"#);
    assert_eq!(popup(&units, 1), None, "it is pending");
    assert_eq!(units.pending_tutorials(), Some([1].into_iter().collect()));
    // One that shows at once is the addon's to mark.
    let instant = "ShowTutorial[Int(2), Bool(true), Str(\"\"), Int(18), Bool(false)]";
    assert_eq!(popup(&units, 2).as_deref(), Some(instant));
    assert_eq!(popup(&units, 2).as_deref(), Some(instant));
    assert_eq!(units.pending_tutorials(), Some([1].into_iter().collect()));
    assert_eq!((popup(&units, 5), popup(&units, 99)), (None, None), "the level, and no such tutorial");
}

#[test]
fn a_viewed_or_hidden_tutorial_does_not_show() {
    let units = shown_units();
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    eval(&rt, "require 'GameLib' GameLib.MarkTutorialViewed(1, true) GameLib.ToggleTutorialVisibilityFlags(4)");
    assert_eq!(popup(&units, 1), None);
    assert_eq!(popup(&units, 4), None);
    assert!(popup(&units, 3).is_some(), "one that is forced asks no category");
    eval(&rt, "GameLib.ResetTutorials()");
    assert!(popup(&units, 1).is_some() && popup(&units, 4).is_some());
}

#[test]
fn event_show_tutorial_hands_its_context_on() {
    let units = shown_units();
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    openstar_lua::ingame::install_ingame_globals(rt.lua()).unwrap();
    let watch = "Got = {} Obj = { On = function(_, ...) Got[#Got + 1] = select('#', ...) .. ':' .. table.concat({...}, ',', 6) end } \
        Apollo.RegisterEventHandler('ShowTutorial', 'On', Obj)";
    eval(&rt, watch);
    let got = eval(&rt, "Event_ShowTutorial(1) Event_ShowTutorial(4, true, 'wnd', 5, 6) Event_ShowTutorial(99) return #Got, Got[1], Got[2]");
    assert_eq!(got, ["Integer(2)", "String(\"5:\")", "String(\"9:wnd,5,6,1\")"]);
}

#[test]
fn the_sets_go_through_the_file() {
    let units = shown_units();
    assert!(!units.take_tutorials_changed());
    popup(&units, 1);
    assert!(units.take_tutorials_changed() && !units.take_tutorials_changed());
    let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ViewedTutorials>\n    <Tutorial ID=\"2\"/>\n</ViewedTutorials>\n\n\
        <PendingTutorials>\n    <Character ID=\"77\">\n        <Tutorial ID=\"1\"/>\n        <Tutorial ID=\"3\"/>\n    </Character>\n\
        \u{20}   <Character ID=\"281474976711203\">\n        <Tutorial ID=\"63\"/>\n    </Character>\n</PendingTutorials>\n";
    units.load_tutorials_xml(xml);
    assert_eq!(units.pending_tutorials(), Some([1, 3].into_iter().collect()));
    assert_eq!(popup(&units, 2), None);
    assert_eq!(units.tutorials_xml(), xml);
}

#[test]
fn a_tutorial_its_handler_marks_viewed_fires_once() {
    // Two raised before any handler ran, as the unlock of two challenges at once leaves them: `TutorialPrompts` marks
    // the first viewed, so the second is not shown.
    let units = shown_units();
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    eval(
        &rt,
        "require 'GameLib' Shown = 0 Prompts = {} \
         function Prompts:OnShowTutorial(id) Shown = Shown + 1 GameLib.MarkTutorialViewed(id, true) end \
         Apollo.RegisterEventHandler('ShowTutorial', 'OnShowTutorial', Prompts)",
    );
    for _ in 0..2 {
        units.apply(&AnyMessage::TutorialPopup(TutorialPopup { tutorial_page_id: 2 }));
    }
    rt.fire_unit_events();
    assert_eq!(eval(&rt, "return Shown"), ["Integer(1)"]);
}
