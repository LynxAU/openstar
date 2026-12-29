//! The character customization of `Apollo.CostumeWindow` (method table `0x140c59430`), for the stock
//! `CharacterCustomization` addon: a [`Change`] of the figure a window shows, whose looks, sliders and race the window then
//! shows ([`openstar_ui::CostumeData::customize`]). `spec/rules/character-customization.md` §7.
//!
//! The client reads a figure's values when `SetCostume` is called (`FUN_1404f69b0`); here the first native that needs
//! them does, so the many windows that never do cost nothing. Without data ([`LuaRuntime::attach_customization`]), and
//! in a window that shows no figure, the natives answer as the client's do for a window without a costume.
//!
//! **PROVISIONAL**: the bodies of `SetLook`, `GetLooks`, `GetLookIndexes`, `SetBone`, `GetBones`, `GetSliderCodes`,
//! `SetBySliderCodes` and `GetPresetSliderCodes` were not read, only the functions they share with the stage's actors
//! ([`crate::stage`]), whose answers they give here. Not built, as nothing says what they answer: `GetBoneValue`,
//! `ResetBone`, `GetCostForCustomizationSelection` and `GetCostForBoneChanges`, which no stock addon calls.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use mlua::{Lua, Table, UserDataMethods, Value};
use openstar_rules::customization::change::{Change, Cost, BONES_COST_FORMULA, TOKEN_COST_FORMULA};
use openstar_rules::customization::{Customizations, Figure};
use openstar_ui::{CostumeLook, CostumeSource, WindowId};

use crate::costume_window::{int, number, with, Args};
use crate::housing::PLAYER_UNIT_KIND;
use crate::money::Money;
use crate::stage::{bones_table, code_report, looks_table, StageHost};
use crate::unit::{units, ClientRequest, UnitState};
use crate::window::{read, ui, wnd_arg, Wnd};
use crate::LuaRuntime;

/// `CodeEnumAccountCurrency.ServiceToken`.
const SERVICE_TOKENS: i32 = 9;
/// `LocalizedText` "Face Customization", what the moved sliders are called in the list of costs (`0x1404fdb50`).
const BONES_TEXT: u32 = 0x9d553;
/// `ItemSlot.tbl` 24 `BodySkin`, which every figure the server dresses has a display in.
const BODY_SKIN: u32 = 24;

/// The data and, by window, the customization of the model of a `CostumeData::generation`.
struct Customizing {
    host: Rc<dyn StageHost>,
    changes: RefCell<HashMap<WindowId, (u32, Change)>>,
}

impl LuaRuntime {
    /// Attach the customization tables and faces the costume windows' natives read.
    pub fn attach_customization(&mut self, host: Rc<dyn StageHost>) {
        self.lua().set_app_data(Rc::new(Customizing { host, changes: RefCell::default() }));
    }
}

/// The data the costume windows read, if any is attached.
pub(crate) fn host(lua: &Lua) -> Option<Rc<dyn StageHost>> {
    lua.app_data_ref::<Rc<Customizing>>().map(|c| Rc::clone(&c.host))
}

/// The figure a window shows, as its customization begins with it, and its class.
fn begin(lua: &Lua, host: &dyn StageHost, look: &CostumeLook) -> Option<Change> {
    let tables = host.customizations();
    let unit: Option<UnitState> = match look.source {
        CostumeSource::Unit(id) => units(lua)?.get(id).filter(|u| u.kind == PLAYER_UNIT_KIND).map(|u| u.clone()),
        _ => None,
    };
    let (race, sex) = match (look.source, &unit) {
        (CostumeSource::Figure { race, sex }, _) => (race.into(), sex.into()),
        (_, Some(u)) => (u.race, u.sex),
        _ => return None,
    };
    // The race's own when the unit's faction has none of the race.
    let faction = unit.as_ref().map(|u| u.faction).filter(|&f| tables.race_slider(race, f).is_some());
    let faction = faction.filter(|&f| f != 0).unwrap_or_else(|| tables.faction_of(race));
    let worn = |slot: u32| match look.items.get(&(slot as u16)) {
        Some(item) => item.map_or(0, |i| i.display),
        None => unit.as_ref().and_then(|u| u.displays.get(&slot)).copied().unwrap_or(0),
    };
    let mut figure = match worn(BODY_SKIN) {
        0 => Figure::new(&tables, race, sex, faction),
        _ => Figure::from_displays(&tables, race, sex, faction, worn),
    };
    if let Some(u) = unit.as_ref().filter(|u| u.face_bones.iter().any(|&b| b != 0.0)) {
        let limits = host.face_limits(&figure);
        let sliders = tables.sliders_from_wire(race, sex, &u.face_bones, |id| limits.get(&id).copied());
        for (i, (_, value)) in sliders.into_iter().enumerate() {
            figure.set_bone(i, value);
        }
    }
    Some(Change::new(figure, unit.map_or(crate::unit_identity::NO_CLASS, |u| u.class_id)))
}

/// Runs `f` on the customization of window `id`; `None` for a window that shows no figure.
fn with_change<R>(
    lua: &Lua, id: WindowId, f: impl FnOnce(&mut Change, &dyn StageHost, &Customizations) -> mlua::Result<R>,
) -> mlua::Result<Option<R>> {
    let Some(c) = lua.app_data_ref::<Rc<Customizing>>().map(|c| Rc::clone(&c)) else { return Ok(None) };
    let Some((look, generation)) = read(lua, id, |w| w.costume.as_ref().map(|c| (c.look.clone(), c.generation)))?.flatten()
    else {
        return Ok(None);
    };
    let known = c.changes.borrow().get(&id).is_some_and(|(of, _)| *of == generation);
    if !known {
        let Some(change) = begin(lua, &*c.host, &look) else { return Ok(None) };
        let ui = ui(lua)?;
        let tree = ui.tree.borrow();
        let mut changes = c.changes.borrow_mut();
        changes.retain(|&id, _| tree.get(id).is_some());
        changes.insert(id, (generation, change));
    }
    let tables = c.host.customizations();
    let mut changes = c.changes.borrow_mut();
    let (_, change) = changes.get_mut(&id).expect("inserted above");
    f(change, &*c.host, &tables).map(Some)
}

/// [`with_change`] for a native that changes the figure: the window then shows it (`FUN_14002f5d0`, `FUN_14002fe90`,
/// `FUN_140030080`). `f` tells whether anything changed.
fn change(
    lua: &Lua, id: WindowId, f: impl FnOnce(&mut Change, &dyn StageHost, &Customizations) -> bool,
) -> mlua::Result<Option<bool>> {
    let done = with_change(lua, id, |c, host, tables| {
        let before = c.figure().visuals(tables);
        if !f(c, host, tables) {
            return Ok(None);
        }
        // A slot the figure it was could fill and this one cannot is emptied.
        let mut displays: BTreeMap<u16, u32> = before.iter().map(|v| (v.slot as u16, 0)).collect();
        displays.extend(c.figure().visuals(tables).iter().map(|v| (v.slot as u16, v.display)));
        let sliders = c.figure().sliders().iter().filter(|s| s.1 != 0.0).map(|&(id, v)| (id, v.to_bits())).collect();
        Ok(Some(((c.figure().race() as u8, c.figure().sex() as u8), sliders, displays)))
    })?;
    let Some(done) = done else { return Ok(None) };
    let changed = done.is_some();
    if let Some((body, sliders, displays)) = done {
        with(lua, id, |c| c.customize(body, sliders, displays))?;
    }
    Ok(Some(changed))
}

/// Window `to` was given what window `from` shows (`SetCostumeFromCostumeWindow`): the customization goes with it.
pub(crate) fn copy(lua: &Lua, from: WindowId, to: WindowId) -> mlua::Result<()> {
    let Some(c) = lua.app_data_ref::<Rc<Customizing>>().map(|c| Rc::clone(&c)) else { return Ok(()) };
    let generation = |id| Ok::<_, mlua::Error>(read(lua, id, |w| w.costume.as_ref().map(|c| c.generation))?.flatten());
    let (Some(was), Some(is)) = (generation(from)?, generation(to)?) else { return Ok(()) };
    let mut changes = c.changes.borrow_mut();
    let copied = changes.get(&from).filter(|(of, _)| *of == was).map(|(_, change)| change.clone());
    if let Some(change) = copied {
        changes.insert(to, (is, change));
    }
    Ok(())
}

/// What the change costs in credits: the entries of `GetItemizedCustomizationCost`.
fn costs(lua: &Lua, c: &Change, host: &dyn StageHost, tables: &Customizations) -> Vec<Cost> {
    let bones = units(lua).map_or(0, |u| u.formulas().int(BONES_COST_FORMULA, 0, 0));
    let limits = host.face_limits(c.figure());
    c.costs(tables, |id| limits.get(&id).copied(), bones.into())
}

/// `GetTotalCustomizationCost` (`0x1404fd910`): `monCost` in credits and `monTokenCost` in Service Tokens. One of
/// nothing is no credits.
fn total_cost(lua: &Lua, id: WindowId) -> mlua::Result<Table> {
    let total = with_change(lua, id, |c, host, tables| {
        let credits: u64 = costs(lua, c, host, tables).into_iter().map(Cost::amount).sum();
        let looks = units(lua).map_or(0, |u| u.formulas().int(TOKEN_COST_FORMULA, 0, 0));
        Ok((credits, c.tokens(tables, credits, looks.into())))
    })?;
    let (credits, tokens) = total.unwrap_or_default();
    let t = lua.create_table()?;
    t.set("monCost", Money::credits(credits as i64))?;
    let tokens = if tokens == 0 { Money::credits(0) } else { Money::account(SERVICE_TOKENS, tokens as i64) };
    t.set("monTokenCost", tokens)?;
    Ok(t)
}

/// The `CommitCustomizationChanges` confirm button's click (`FUN_140520280` -> `FUN_1404fd1c0`): 0x0144 for what window
/// `id` shows. Whether it was sent. **PROVISIONAL**: only a change is sent; what else the client checks was not read.
pub(crate) fn commit(lua: &Lua, id: WindowId, tokens: bool) -> mlua::Result<bool> {
    let request = with_change(lua, id, |c, host, tables| {
        let f = c.figure();
        let limits = host.face_limits(f);
        let bones = tables.bone_changes(f.race(), f.sex(), f.sliders(), |id| limits.get(&id).copied());
        let (custom_labels, custom_values) = f.chosen().into_iter().unzip();
        Ok(c.is_dirty().then(|| openstar_wire::CommitCharacterCustomization {
            race_id: f.race() as u8 & 0x1f,
            gender: f.sex() as u8 & 3,
            custom_labels,
            custom_values,
            bones: tables.wire_bones(f.race(), f.sex(), &bones),
            use_service_tokens: tokens,
        }))
    })?;
    let (Some(u), Some(request)) = (units(lua), request.flatten()) else { return Ok(false) };
    u.push_request(ClientRequest::CommitCustomization(request));
    Ok(true)
}

pub(crate) fn add_methods<M: UserDataMethods<Wnd>>(m: &mut M) {
    // 0x1404fac10. PROVISIONAL: 0 in a window without a figure, what `+0x1c10` begins with being not read.
    m.add_method("GetRaceSliderId", |lua, this, ()| {
        Ok(with_change(lua, this.0, |c, _, tables| Ok(c.race_slider(tables).unwrap_or(0)))?.unwrap_or(0))
    });
    // 0x1404fac70.
    m.add_method("IsDirty", |lua, this, ()| {
        Ok(with_change(lua, this.0, |c, _, _| Ok(c.is_dirty()))?.unwrap_or(false))
    });
    // 0x1404fbbe0. The client gives a number and a text (the entitlement's name) more in each race and two numbers more in the
    // whole: their keys were not read, and no stock script asks for them.
    m.add_method("GetAvailableRaces", |lua, this, ()| {
        with_change(lua, this.0, |c, host, tables| {
            let bodies = c.bodies(tables, &host.availability());
            let list = lua.create_table()?;
            for b in &bodies {
                let t = lua.create_table()?;
                t.set("idRace", b.race)?;
                t.set("idGender", b.sex)?;
                t.set("bAvailable", b.available)?;
                t.set("idEntitlementRequired", b.entitlement)?;
                t.set("bCurrent", b.current)?;
                list.push(t)?;
            }
            let out = lua.create_table()?;
            out.set("arRaces", list)?;
            out.set("bChanged", c.has_other_body(&bodies))?;
            Ok(out)
        })
    });
    // 0x1404fd050. It answers with the last of its arguments, which it leaves on the stack.
    m.add_method("SetRaceAndGender", |lua, this, args: Args| {
        let (race, sex) = (int(lua, &args, 0) as u32, int(lua, &args, 1) as u32);
        let done = change(lua, this.0, |c, host, tables| c.set_body(tables, &host.availability(), race, sex))?;
        Ok(done.and(args.last().cloned()))
    });
    // 0x1404fc390.
    m.add_method("GetAppearanceValues", |lua, this, args: Args| {
        let Ok(slider) = u32::try_from(int(lua, &args, 0)) else { return Ok(None) };
        with_change(lua, this.0, |c, _, tables| {
            let v = c.values(tables, slider);
            let t = lua.create_table()?;
            t.set("idSlider", slider)?;
            t.set("nCurrentValue", v.current)?;
            t.set("nOriginalValue", v.original)?;
            t.set("bChanged", v.changed)?;
            t.set("arValues", v.values)?;
            Ok(t)
        })
    });
    // 0x1404fc930.
    m.add_method("GetBonesInfo", |lua, this, ()| {
        with_change(lua, this.0, |c, host, tables| {
            let sliders = c.sliders(tables);
            let list = lua.create_table()?;
            for s in &sliders {
                let t = lua.create_table()?;
                t.set("idSlider", s.slider_id)?;
                t.set("strName", host.text(s.name))?;
                t.set("nCurrentValue", s.current)?;
                t.set("nOriginalValue", s.original)?;
                t.set("bChanged", s.changed)?;
                list.push(t)?;
            }
            let out = lua.create_table()?;
            out.set("bBonesChanged", sliders.iter().any(|s| s.changed))?;
            out.set("arBones", list)?;
            Ok(out)
        })
    });
    m.add_method("GetTotalCustomizationCost", |lua, this, ()| total_cost(lua, this.0));
    // 0x1404fdb50.
    m.add_method("GetItemizedCustomizationCost", |lua, this, ()| {
        with_change(lua, this.0, |c, host, tables| {
            let list = lua.create_table()?;
            for cost in costs(lua, c, host, tables) {
                let (slider, name) = match cost {
                    Cost::Label { label, .. } => (i64::from(label), tables.label_name(label)),
                    Cost::Bones { .. } => (-1, BONES_TEXT),
                };
                let t = lua.create_table()?;
                t.set("idSlider", slider)?;
                t.set("nCost", cost.amount())?;
                t.set("strName", host.text(name))?;
                list.push(t)?;
            }
            let out = lua.create_table()?;
            out.set("nCount", list.raw_len())?;
            out.set("arCosts", list)?;
            Ok(out)
        })
    });
    // 0x1404fad60, 0x1404faf40 (which answers with the window, left on the stack) and 0x1404fab20.
    m.add_method("ResetLook", |lua, this, args: Args| {
        let slider = int(lua, &args, 0) as u32;
        change(lua, this.0, |c, _, tables| c.reset_look(tables, slider))
    });
    m.add_method("ResetAllLooks", |lua, this, ()| {
        let done = change(lua, this.0, |c, _, tables| {
            c.reset_looks(tables);
            true
        })?;
        Ok(done.map(|_| Wnd(this.0)))
    });
    m.add_method("ResetAllBones", |lua, this, ()| {
        change(lua, this.0, |c, _, _| {
            c.reset_bones();
            true
        })?;
        Ok(())
    });

    // 0x1404fb070, 0x1404fb1d0, 0x1404fb250, 0x1404fa930 and 0x1404face0.
    m.add_method("SetLook", |lua, this, args: Args| {
        let (slider, value) = (int(lua, &args, 0) as u32, int(lua, &args, 1) as u32);
        change(lua, this.0, |c, host, tables| c.set_look(tables, &host.availability(), slider, value))
    });
    m.add_method("GetLooks", |lua, this, ()| {
        let looks = with_change(lua, this.0, |c, host, tables| {
            c.figure().looks(tables).map(|looks| looks_table(lua, host, looks)).transpose()
        })?;
        Ok(looks.flatten())
    });
    m.add_method("GetLookIndexes", |lua, this, ()| {
        Ok(with_change(lua, this.0, |c, _, tables| Ok(c.figure().look_indexes(tables)))?.flatten())
    });
    m.add_method("SetBone", |lua, this, args: Args| {
        let slider = args.first().filter(|v| !v.is_nil()).map_or(-1, |_| int(lua, &args, 0));
        let value = number(lua, &args, 1);
        change(lua, this.0, |c, _, _| usize::try_from(slider).is_ok_and(|s| c.set_bone(s, value)))?;
        Ok(())
    });
    m.add_method("GetBones", |lua, this, ()| {
        with_change(lua, this.0, |c, host, tables| bones_table(lua, host, c.figure().bones(tables)))
    });
    // 0x1404fb2d0, 0x1404fb3d0 and 0x1404fbab0.
    m.add_method("GetSliderCodes", |lua, this, ()| {
        with_change(lua, this.0, |c, _, _| Ok(c.figure().slider_codes()))
    });
    m.add_method("SetBySliderCodes", |lua, this, args: Args| {
        let code = crate::window::string_arg(args.first());
        let class = args.get(1).filter(|v| !v.is_nil()).map(|_| int(lua, &args, 1) as u32);
        let mut report = None;
        change(lua, this.0, |c, host, tables| {
            let read = c.set_by_slider_codes(tables, &code, class, &host.availability());
            report = Some(read);
            read.is_ok_and(|r| r.applied())
        })?;
        Ok(report.map(|r| code_report(lua, r)).transpose()?.flatten())
    });
    m.add_method("GetPresetSliderCodes", |lua, this, ()| {
        with_change(lua, this.0, |c, _, tables| lua.create_sequence_from(c.figure().preset_slider_codes(tables)))
    });
}

/// The window and payment of a `CommitCustomizationChanges` button (`SetActionData(eType, wndCostume, bTokens)`).
pub(crate) fn commit_args(window: &Value, tokens: &Value) -> Option<(WindowId, bool)> {
    Some((wnd_arg(window)?, !matches!(tokens, Value::Nil | Value::Boolean(false))))
}

#[cfg(test)]
mod tests {
    use openstar_rules::formula::{FormulaRow, Formulas};
    use openstar_ui::{CostumeData, CostumeFace, UiFiles, UiResources, WindowTree};

    use super::*;
    use crate::unit::Units;

    const PLAYER: u32 = 0x10;

    struct Files;

    impl UiFiles for Files {
        fn read(&self, _: &str) -> Option<Vec<u8>> {
            let form = r#"<Forms><Form Class="Window" Name="Main">
                <Control Class="CostumeWindow" Name="Costume"/><Control Class="CostumeWindow" Name="Other"/>
                <Control Class="ActionConfirmButton" Name="Buy"/></Form></Forms>"#;
            Some(form.into())
        }
        fn list(&self, _: &str) -> Vec<String> {
            Vec::new()
        }
    }

    /// A costume window `C` with a Dominion human woman of class 3 in skin 6, and another, `O`.
    fn setup() -> (LuaRuntime, Rc<RefCell<WindowTree>>, Rc<Units>) {
        let costs = [(BONES_COST_FORMULA, 150), (TOKEN_COST_FORMULA, 10)];
        let costs = costs.map(|(id, cost)| (id, FormulaRow { ints: [cost, 0, 0, 0, 0], ..FormulaRow::default() }));
        let units = Rc::new(Units::new(Formulas::from_rows(costs)));
        let player = UnitState {
            kind: PLAYER_UNIT_KIND, race: 1, sex: 1, class_id: 3, faction: 166,
            displays: BTreeMap::from([(24, 101), (25, 200)]), ..UnitState::default()
        };
        units.insert(PLAYER, player);
        units.set_player(Some(PLAYER));
        let mut rt = LuaRuntime::new().unwrap();
        let tree = Rc::new(RefCell::new(WindowTree::new(&["DefaultStratum"])));
        rt.attach_ui(Rc::clone(&tree), Rc::new(RefCell::new(UiResources::empty())), Rc::new(Files));
        rt.attach_units(Rc::clone(&units));
        rt.attach_customization(Rc::new(crate::stage::tests::customized_models()));
        rt.register(crate::GameLib::new(Rc::default())).unwrap();
        rt.exec("Test", "t.lua", br#"
            W = Apollo.LoadForm(XmlDoc.CreateFromFile("t.xml"), "Main", nil, {})
            C, O, B = W:FindChild("Costume"), W:FindChild("Other"), W:FindChild("Buy")
        "#).unwrap();
        (rt, tree, units)
    }

    fn costume(tree: &RefCell<WindowTree>, name: &str) -> CostumeData {
        let tree = tree.borrow();
        let id = tree.find_child(tree.roots()[0], name).unwrap();
        tree.get(id).unwrap().costume.clone().unwrap()
    }

    #[test]
    fn a_window_without_a_figure_has_nothing_to_change() {
        let (rt, ..) = setup();
        rt.exec("Test", "t.lua", b"
            assert(C:GetRaceSliderId() == 0 and C:IsDirty() == false and C:GetLooks() == nil and C:GetBonesInfo() == nil)
            assert(C:GetAvailableRaces() == nil and C:GetAppearanceValues(2) == nil and C:SetLook(2, 1) == nil)
            assert(C:GetItemizedCustomizationCost() == nil and C:GetTotalCustomizationCost().monCost:GetAmount() == 0)
            C:SetCostumeToCreatureId(7) assert(C:GetLooks() == nil)").unwrap();
    }

    #[test]
    fn a_unit_is_changed_in_the_window_alone() {
        let (rt, tree, units) = setup();
        let run = |code: &str| rt.exec("Test", "t.lua", code.as_bytes()).unwrap_or_else(|e| panic!("{code}: {e}"));
        run("GameLib = require 'GameLib' C:SetCostume(GameLib.GetPlayerUnit())
             v = C:GetAppearanceValues(2)
             assert(C:GetRaceSliderId() == 27 and v.nCurrentValue == 6 and v.nOriginalValue == 6 and #v.arValues == 2)
             assert(C:GetAppearanceValues(-1) == nil and not C:IsDirty())");
        assert_eq!(costume(&tree, "Costume").look.body, None, "asking changes nothing");
        run("assert(C:SetLook(2, 1) == true and C:SetLook(2, 1) == false) C:SetBone(1, 0.5) C:SetBone(9, 1)
             v = C:GetAppearanceValues(2) assert(v.nCurrentValue == 1 and v.nOriginalValue == 6 and v.bChanged)
             b = C:GetBonesInfo() assert(b.bBonesChanged and #b.arBones == 2 and b.arBones[2].idSlider == 1)
             assert(b.arBones[2].nCurrentValue == 0.5 and b.arBones[2].strName == 'text 2009' and not b.arBones[1].bChanged)
             c = C:GetItemizedCustomizationCost() assert(c.nCount == 1 and c.arCosts[1].strName == 'text 1002')
             assert(O:SetCostumeFromCostumeWindow(C) and O:SetLook(2, 6) and C:GetAppearanceValues(2).nCurrentValue == 1)");
        let look = costume(&tree, "Costume").look;
        assert_eq!((look.source, look.body), (CostumeSource::Unit(PLAYER), Some((1, 1))));
        assert_eq!(look.items[&24].unwrap().display, 100);
        assert_eq!(look.face, CostumeFace::Sliders(vec![(9, 0.5f32.to_bits())]));
        assert_eq!(costume(&tree, "Other").look.items[&24].unwrap().display, 101);
        run("B:SetActionData(31, C, true)");
        let id = tree.borrow().find_child(tree.borrow().roots()[0], "Buy").unwrap();
        crate::confirm::clicked(rt.lua(), id).unwrap();
        let sent = units.drain_requests();
        let [ClientRequest::CommitCustomization(m)] = &sent[..] else { panic!("{sent:?}") };
        assert_eq!((m.race_id, m.gender, m.use_service_tokens, m.bones.len()), (1, 1, true, 2));
        assert_eq!((&m.custom_labels[..], &m.custom_values[..]), (&[2, 21][..], &[1, 1][..]));
        run("assert(C:ResetLook(2) == true) C:ResetAllBones() assert(not C:IsDirty())
             r = C:GetAvailableRaces() assert(#r.arRaces == 2 and r.arRaces[2].bCurrent and r.arRaces[1].idGender == 0 and not r.bChanged)
             assert(C:SetRaceAndGender(1, 0) == 0 and C:GetAvailableRaces().bChanged)
             assert(C:GetTotalCustomizationCost().monTokenCost:GetAmount() == 300 and C:GetItemizedCustomizationCost().nCount == 0)
             assert(C:ResetAllLooks() == C and not C:IsDirty() and C:GetSliderCodes() == O:GetSliderCodes() == false)
             C:SetCostume(GameLib.GetPlayerUnit()) assert(C:GetAppearanceValues(2).nCurrentValue == 6)");
        // What the server says of the unit is what the next window begins with.
        use openstar_wire::{AnyMessage, RegisterUnitEntriesB8, UnitIdListUpdate, UnitItemVisuals, UnitModelUpdate, Visual16};
        let skin = RegisterUnitEntriesB8 { value_0: 24, value_1: 100, ..Default::default() };
        assert!(units.apply(&AnyMessage::UnitItemVisuals(UnitItemVisuals { unit_id: PLAYER, visuals: vec![skin] })));
        assert!(units.apply(&AnyMessage::UnitIdListUpdate(UnitIdListUpdate { unit_id: PLAYER, bones: vec![0.5] })));
        assert_eq!(units.get(PLAYER).unwrap().face_bones, [0.5]);
        run("C:SetCostume(GameLib.GetPlayerUnit()) v = C:GetAppearanceValues(2) assert(v.nCurrentValue == 1 and v.nOriginalValue == 1)");
        let visuals = vec![Visual16 { unknown_0: 24, unknown_4: 101, ..Default::default() }];
        let model = UnitModelUpdate { unit_id: PLAYER, race_id: 1, gender: 0, visuals, ..Default::default() };
        assert!(units.apply(&AnyMessage::UnitModelUpdate(model)));
        let u = units.get(PLAYER).unwrap().clone();
        assert_eq!((u.race, u.sex, u.displays), (1, 0, BTreeMap::from([(24, 101)])));
        // Nothing changed, nothing sent.
        crate::confirm::clicked(rt.lua(), id).unwrap();
        assert!(units.drain_requests().is_empty());
    }
}
