//! The stock CharacterCustomization and GuildRegistration addons with the game's own data and no window:
//! `OPENSTAR_DATA_PATH=<Patch> OPENSTAR_USER_DIR=<an empty folder> cargo test -p openstar-client -- --ignored
//! customization_addon --nocapture`.

use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::openstar_rules::customization::Figure;
use openstar_lua::openstar_ui::{CostumeData, CostumeSource, WindowId};
use openstar_lua::{ClientRequest, UnitState};
use openstar_protocol::wire as w;
use openstar_protocol::wire::AnyMessage;
use openstar_vfs::FileSystem;

use crate::costume::customized;
use crate::ingame_ui::{GameState, GameTablesLoad};
use crate::lua_host::LuaHost;
use crate::play::OFFLINE_PLAYER;
use crate::preview::Look;

struct Ui {
    game: GameState,
    lua: LuaHost,
    fs: Arc<FileSystem>,
    /// What the player looks like.
    figure: Figure,
}

impl Ui {
    /// The in-game UI of an Exile human Esper woman with 5 platinum, some looks and a moved slider.
    fn new() -> Ui {
        let path = std::env::var("OPENSTAR_DATA_PATH").expect("OPENSTAR_DATA_PATH");
        assert!(std::env::var_os("OPENSTAR_USER_DIR").is_some(), "OPENSTAR_USER_DIR: an empty folder, for the stock addons alone");
        let fs = Arc::new(FileSystem::mount(path).unwrap());
        let game = GameState::new(Some(&fs), GameTablesLoad::new(Some(Arc::clone(&fs))).take());
        game.info.world_id.set(51);
        game.units.set_current_world(51);
        game.info.loaded.set(true);
        let tables = customized::customizations(&fs).unwrap();
        let looks = [(2, 7), (4, 4), (7, 2), (16, 6), (22, 8), (24, 2), (25, 20)];
        let mut figure = Figure::with_looks(&tables, 1, 1, 167, looks);
        figure.set_bone(0, 0.5);
        let player = UnitState {
            kind: 20,
            name: "Cat".into(),
            level: 50,
            faction: 167,
            initial_faction: 167,
            race: 1,
            sex: 1,
            class_id: 3,
            character: Some((1, 3)),
            displays: figure.visuals(&tables).into_iter().map(|v| (v.slot, v.display)).collect(),
            face_bones: customized::creation_bones(&fs, &tables, &figure),
            ..Default::default()
        };
        game.units.insert(OFFLINE_PLAYER, player);
        game.units.set_player(Some(OFFLINE_PLAYER));
        assert!(game.units.apply(&AnyMessage::PlayerCounterUpdate(w::PlayerCounterUpdate { value: 5_000_000, ..Default::default() })));
        let mut lua = LuaHost::new(Some(Arc::clone(&fs)), |_| {});
        lua.enter_world(Rc::clone(&game.units), Rc::clone(&game.info), Rc::clone(&game.items), |_| {});
        game.units.entered_world();
        let mut ui = Ui { game, lua, fs, figure };
        ui.frames(60);
        ui.check("loading");
        ui
    }

    fn frames(&mut self, n: u32) {
        for _ in 0..n {
            self.game.tick([0.0; 3], Some(0));
            self.lua.fire_unit_events();
            self.lua.frame(1920.0, 1080.0, None, None);
            self.lua.take_sounds();
            self.lua.end_frame();
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
    }

    fn check(&self, what: &str) {
        for addon in ["CharacterCustomization", "GuildRegistration"] {
            let code = format!(
                "local i = Apollo.GetAddonInfo('{addon}') return i and table.concat(i.arErrors or {{}}, '; ') or 'not there'"
            );
            assert_eq!(self.lua.debug_eval(&code), r#"String("")"#, "{addon} after {what}");
        }
    }

    /// Runs `code`, whose asserts are the test's, and a few frames.
    fn run(&mut self, what: &str, code: &str) -> String {
        let out = self.lua.debug_eval(code);
        assert!(!out.starts_with("error"), "{what}: {out}");
        self.frames(3);
        self.check(what);
        out
    }

    /// The costume of the window that shows with this name.
    fn costume(&self, name: &str) -> CostumeData {
        let tree = self.lua.tree.borrow();
        let named = |&id: &WindowId| tree.is_visible(id) && tree.get(id).is_some_and(|w| w.name == name);
        let id = tree.all_windows().into_iter().find(named).unwrap_or_else(|| panic!("no window {name} shows"));
        tree.get(id).unwrap().costume.clone().unwrap()
    }
}

/// `ShowDye` opens the customization window; its lists fill; a change is shown, priced, taken back and bought.
#[test]
#[ignore]
fn customization_addon_opens_changes_and_buys() {
    let mut ui = Ui::new();
    ui.run("ShowDye", "Event_FireGenericEvent('ShowDye')");
    let said = ui.run("the lists", "
        A = Apollo.GetAddon('CharacterCustomization')
        assert(A.wndMain and A.wndMain:IsValid() and A.wndMain:IsShown(), 'not open')
        P = A.wndPreview
        function header(idSlider)
            for _, wnd in pairs(A.wndMain:FindChild('LeftContainer:CategoryScrollContainer'):GetChildren()) do
                if wnd:GetData() == idSlider then return wnd end
            end
        end
        function open(idSlider)
            local btn = header(idSlider):FindChild('CategorySelectBtn')
            btn:SetCheck(true)
            if idSlider == 27 then A:OnRaceCategoryCheck(btn, btn)
            elseif idSlider == -1 then A:OnBoneCategoryCheck(btn, btn)
            else A:OnCategoryCheck(btn, btn) end
            return header(idSlider):FindChild('GroupContents'):GetChildren()
        end
        assert(P:GetRaceSliderId() == 27 and not P:IsDirty())
        local names = {}
        for _, wnd in pairs(A.wndMain:FindChild('LeftContainer:CategoryScrollContainer'):GetChildren()) do
            table.insert(names, wnd:FindChild('CategorySelectBtn'):GetText())
        end
        return table.concat(names, ', ')");
    println!("categories: {said}");
    // The looks are those the displays tell of, and the slider that of the bones.
    let said = ui.run("the values", "
        local v, said = nil, {}
        for id, want in pairs({[2] = 7, [4] = 4, [22] = 8, [24] = 2}) do
            v = P:GetAppearanceValues(id)
            assert(v.idSlider == id and v.nCurrentValue == want and v.nOriginalValue == want and not v.bChanged and #v.arValues > 1, id)
        end
        local b = P:GetBonesInfo()
        assert(not b.bBonesChanged and math.abs(b.arBones[1].nCurrentValue - 0.5) < 0.001 and b.arBones[1].idSlider == 0)
        for _, bone in pairs(b.arBones) do table.insert(said, bone.strName) end
        local c = P:GetTotalCustomizationCost()
        assert(c.monCost:GetAmount() == 0 and c.monTokenCost:GetAmount() == 0 and #P:GetItemizedCustomizationCost().arCosts == 0)
        return #open(27) .. ' bodies, ' .. #open(-1) .. ' sliders, ' .. #open(2) .. ' skins; ' .. table.concat(said, ', ')");
    println!("{said}");
    // A skin and a slider.
    ui.run("a change", "
        local tOptions = open(2)
        assert(#tOptions == #P:GetAppearanceValues(2).arValues)
        local btn = tOptions[1]:FindChild('OptionBtn')
        A:OnOptionCheck(btn, btn)
        P:SetBone(1, -0.75)
        A:UpdateCost() A:UpdateHelper()
        local c, list = P:GetTotalCustomizationCost(), P:GetItemizedCustomizationCost()
        assert(P:IsDirty() and list.nCount == 2 and list.arCosts[1].idSlider == 2 and list.arCosts[1].nCost == 150000, 'the skin')
        assert(list.arCosts[2].idSlider == -1 and list.arCosts[2].nCost == 150000 and list.arCosts[2].strName == 'Face Customization', 'the sliders')
        assert(c.monCost:GetAmount() == 300000 and c.monTokenCost:GetAmount() == 10 and c.monTokenCost:GetAccountCurrencyType() == 9, 'the total')
        assert(P:GetBonesInfo().bBonesChanged and P:GetAppearanceValues(2).bChanged)
        assert(#A.wndMain:FindChild('PreviewChangesFlyout:CostPreviewContainer'):GetChildren() == 2, 'the list of costs')");
    let (costume, tables) = (ui.costume("Costume"), customized::customizations(&ui.fs).unwrap());
    assert_eq!((costume.look.source, costume.look.body), (CostumeSource::Unit(OFFLINE_PLAYER), Some((1, 1))));
    let mut changed = ui.figure.clone();
    let first = changed.looks(&tables).unwrap().into_iter().find(|l| l.slider_id == 2).unwrap().values[0];
    changed.set_look(&tables, 2, first);
    let skin = changed.visuals(&tables).into_iter().find(|v| v.slot == 24).unwrap().display;
    assert_eq!(costume.look.items[&24].map(|i| i.display), Some(skin));
    // An option's own window shows the look it is for.
    ui.run("an option", "local w = open(2)[2]:FindChild('CostumeWindow') assert(w:GetAppearanceValues(2).nCurrentValue == P:GetAppearanceValues(2).arValues[2])");
    // Bought in credits: 0x0144 with every label and the bones.
    ui.run("the purchase", "
        A:OnBuyBtn()
        assert(#A.wndMain:FindChild('ConfirmationOverlay:PurchaseConfirmation:LineItemContainer'):GetChildren() == 2)");
    ui.game.units.drain_requests();
    let button = {
        let tree = ui.lua.tree.borrow();
        let find = |id: &WindowId| tree.is_visible(*id) && tree.get(*id).is_some_and(|w| w.name == "ConfirmPurchaseBtn");
        let id = tree.all_windows().into_iter().find(find).expect("the confirm button");
        tree.get(id).unwrap().rect
    };
    {
        let tree = Rc::clone(&ui.lua.tree);
        let mut tree = tree.borrow_mut();
        tree.mouse_move((button.left + button.right) * 0.5, (button.top + button.bottom) * 0.5);
        for down in [true, false] {
            tree.mouse_button(openstar_lua::openstar_ui::MouseButton::Left, down);
        }
    }
    ui.frames(3);
    ui.check("the click");
    let sent: Vec<ClientRequest> = ui.game.units.drain_requests();
    let commit = sent.iter().find_map(|r| match r {
        ClientRequest::CommitCustomization(m) => Some(m),
        _ => None,
    });
    let commit = commit.unwrap_or_else(|| panic!("nothing bought: {sent:?}"));
    changed.set_bone(1, -0.75);
    let (labels, values): (Vec<u32>, Vec<u32>) = changed.chosen().into_iter().unzip();
    assert_eq!((commit.race_id, commit.gender, commit.use_service_tokens), (1, 1, false));
    assert_eq!((&commit.custom_labels, &commit.custom_values), (&labels, &values));
    let bones = customized::creation_bones(&ui.fs, &tables, &changed);
    assert!(commit.bones.len() == bones.len() && commit.bones.iter().zip(&bones).all(|(a, b)| (a - b).abs() < 1e-4));
    // The window closed on the button's event, and opens again.
    ui.run("closing", "assert(not A.wndMain, 'still open')");
    ui.run("ShowDye again", "Event_FireGenericEvent('ShowDye')");
    ui.run("another race", "
        P = A.wndPreview
        local btn = nil
        for _, wnd in pairs(open(27)) do
            local t = wnd:GetData()
            if t.idRace == 1 and t.idGender == 0 then btn = wnd:FindChild('RaceOptionBtn') end
        end
        A:OnRaceOptionCheck(btn, btn)
        local c = P:GetTotalCustomizationCost()
        assert(P:GetAvailableRaces().bChanged and c.monCost:GetAmount() == 0 and c.monTokenCost:GetAmount() == 300, 'the race')
        assert(#P:GetItemizedCustomizationCost().arCosts == 0)");
    assert_eq!(ui.costume("Costume").look.body, Some((1, 0)));
    ui.run("undo", "
        A:UndoAll()
        assert(not P:IsDirty() and not P:GetAvailableRaces().bChanged and P:GetAppearanceValues(2).nCurrentValue == 7)
        assert(math.abs(P:GetBonesInfo().arBones[1].nCurrentValue - 0.5) < 0.001)
        local code = P:GetSliderCodes()
        assert(A:UpdateCodeDisplay(code) == false and A:UpdateCodeDisplay('nonsense') == true)
        -- A code keeps the slider in 32767 steps, which is a change.
        assert(P:IsDirty())
        A:UndoAll() A:OnCancel()");
    ui.run("cancelling", "assert(not A.wndMain, 'still open')");
}

/// The guild registrar's holomark: the banner with the standard's three layers, each in its item type's slot.
#[test]
#[ignore]
fn customization_addon_shows_the_holomark() {
    let mut ui = Ui::new();
    ui.run("the registrar", "Event_FireGenericEvent('GuildRegistrarOpen')");
    let costume = ui.lua.tree.borrow().all_windows().into_iter().find_map(|id| {
        ui.lua.tree.borrow().get(id).filter(|w| w.name == "HolomarkCostume").and_then(|w| w.costume.clone())
    });
    let costume = costume.expect("the holomark's window");
    assert_eq!((costume.look.source, costume.camera), (CostumeSource::GuildStandard, 5));
    let layers: Vec<(u16, u32)> = costume.look.items.iter().map(|(&slot, i)| (slot, i.unwrap().display)).collect();
    assert_eq!(layers, [(52, 2961), (54, 2634), (55, 2635)]);
    let Some(Look::Banner(visuals)) = crate::preview::figure(&costume.look) else { panic!("a banner") };
    let banner = crate::costume::guild_banner(&ui.fs, &visuals).unwrap();
    let atlas = banner.banner.unwrap();
    assert_eq!((atlas.width, atlas.height), (1024, 1024));
    // The icons cover the middle of the banner's region, and its corner stays clear.
    let alpha = |x: usize, y: usize| atlas.color[0][(y * 1024 + x) * 4 + 3];
    assert_eq!([alpha(352, 512), alpha(5, 5)], [255, 0]);
    assert!(banner.body.cameras.iter().any(|c| c.id == 5));
}
