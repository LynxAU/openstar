//! The character customization of `Apollo.CostumeWindow` (method table `0x140c59430`), for the stock
//! `CharacterCustomization` addon: a [`Change`] of the figure a window shows, whose looks, sliders and race the window then
//! shows ([`openstar_ui::CostumeData::customize`]). `spec/rules/character-customization.md` §7.
//!
//! The client reads a figure's values when `SetCostume` is called (`FUN_1404f69b0`); here the first native that needs
//! them does, so the many windows that never do cost nothing. Without data ([`LuaRuntime::attach_customization`]), and
//! in a window that shows no figure, the natives answer as the client's do for a window without a costume.
//!
//! **PROVISIONAL**: a figure is customized for a player's unit alone. The client does it for any unit; the displays and the
//! class of the others are not kept here, and no stock script asks. The bodies of `GetLooks`, `GetLookIndexes`, `SetBone`,
//! `GetBones`, `GetSliderCodes` and `GetPresetSliderCodes` were not read, only the functions they share with the stage's
//! actors ([`crate::stage`]), whose answers they give here.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use mlua::{Lua, UserDataMethods, Value};
use openstar_rules::customization::change::{Change, Cost, BONES_COST_FORMULA, TOKEN_COST_FORMULA};
use openstar_rules::customization::{Customizations, Figure};
use openstar_ui::{CostumeLook, CostumeSource, WindowId};

use crate::costume_window::{int, number, with, Args};
use crate::housing::PLAYER_UNIT_KIND;
use crate::money::Money;
use crate::stage::{bones_table, code_report, looks_table, FaceLimits, StageHost};
use crate::unit::{units, ClientRequest, UnitState};
use crate::window::{read, ui, wnd_arg, Wnd};
use crate::LuaRuntime;

/// `CodeEnumAccountCurrency.ServiceToken`.
const SERVICE_TOKENS: i32 = 9;
/// `LocalizedText` "Face Customization", what the moved sliders are called in the list of costs (`0x1404fdb50`).
const BONES_TEXT: u32 = 0x9d553;
/// `ItemSlot.tbl` 25 `BodyFace`.
const BODY_FACE: u32 = 25;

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

/// The `ItemDisplay` a window's model shows in `slot`, 0 for none.
fn shown(look: &CostumeLook, unit: Option<&UnitState>, slot: u32) -> u32 {
    match look.items.get(&(slot as u16)) {
        Some(item) => item.map_or(0, |i| i.display),
        None => unit.and_then(|u| u.displays.get(&slot)).copied().unwrap_or(0),
    }
}

/// The player's unit a window shows.
fn unit_of(lua: &Lua, look: &CostumeLook) -> Option<UnitState> {
    let CostumeSource::Unit(id) = look.source else { return None };
    units(lua)?.get(id).filter(|u| u.kind == PLAYER_UNIT_KIND).map(|u| u.clone())
}

/// The figure a window shows, as its customization begins with it, and its class (`FUN_1404f69b0`).
fn begin(lua: &Lua, host: &dyn StageHost, look: &CostumeLook) -> Option<Change> {
    let tables = host.customizations();
    let unit = unit_of(lua, look);
    let (race, sex, faction) = match (look.source, &unit) {
        // PROVISIONAL: the race's own faction. `FUN_1404f7040` and what else shows a figure of no unit were not read.
        (CostumeSource::Figure { race, sex }, _) => (race.into(), sex.into(), tables.faction_of(race.into())),
        (_, Some(u)) => (u.race, u.sex, u.faction),
        _ => return None,
    };
    let slots = unit.iter().flat_map(|u| u.displays.keys().copied()).chain(look.items.keys().map(|&s| s.into()));
    let displays: BTreeMap<u32, u32> = slots.map(|slot| (slot, shown(look, unit.as_ref(), slot))).collect();
    let displays: Vec<u32> = displays.into_values().filter(|&d| d != 0).collect();
    let mut figure = Figure::from_displays(&tables, race, sex, faction, &displays);
    let limits = host.face_limits(shown(look, unit.as_ref(), BODY_FACE));
    let limits = |id: u32| limits.get(&id).copied();
    if let Some(u) = unit.as_ref().filter(|u| !u.face_bones.is_empty()) {
        for (i, (_, value)) in tables.sliders_from_wire(race, sex, &u.face_bones, limits).into_iter().enumerate() {
            figure.set_bone(i, value);
        }
    }
    let class = unit.map_or(crate::unit_identity::NO_CLASS, |u| u.class_id);
    Some(Change::new(&tables, figure, class, limits))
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

/// What window `id` shows its figure as; `None` for one without.
pub(crate) fn figure(lua: &Lua, id: WindowId) -> mlua::Result<Option<Figure>> {
    with_change(lua, id, |c, _, _| Ok(c.figure().clone()))
}

/// Customize the player window `id` was just given as `other` is ([`Change::take`]).
pub(crate) fn take(lua: &Lua, id: WindowId, other: &Figure) -> mlua::Result<()> {
    change(lua, id, |c, host, tables| {
        c.take(tables, &host.availability(), other);
        true
    })?;
    Ok(())
}

/// How far the face window `id` shows lets its bones be changed.
fn limits(lua: &Lua, id: WindowId, host: &dyn StageHost) -> mlua::Result<Rc<FaceLimits>> {
    let look = read(lua, id, |w| w.costume.as_ref().map(|c| c.look.clone()))?.flatten().unwrap_or_default();
    Ok(host.face_limits(shown(&look, unit_of(lua, &look).as_ref(), BODY_FACE)))
}

/// What a `GameFormula.tbl` row's `dataint0` is.
fn formula(lua: &Lua, id: u32) -> u64 {
    units(lua).map_or(0, |u| u.formulas().int(id, 0, 0)).into()
}

/// What the change costs in credits: the entries of `GetItemizedCustomizationCost`.
fn costs(lua: &Lua, c: &Change, tables: &Customizations, limits: &FaceLimits) -> Vec<Cost> {
    c.costs(tables, |id| limits.get(&id).copied(), formula(lua, BONES_COST_FORMULA))
}

/// What the change of window `id` costs in credits, and in Service Tokens (`FUN_1404fd530`). One of nothing is no credits.
fn total_cost(lua: &Lua, id: WindowId) -> mlua::Result<[Money; 2]> {
    let total = with_change(lua, id, |c, host, tables| {
        let credits: u64 = costs(lua, c, tables, &*limits(lua, id, host)?).into_iter().map(Cost::amount).sum();
        Ok((credits, c.tokens(tables, credits, formula(lua, TOKEN_COST_FORMULA))))
    })?;
    let (credits, tokens) = total.unwrap_or_default();
    let tokens = if tokens == 0 { Money::credits(0) } else { Money::account(SERVICE_TOKENS, tokens as i64) };
    Ok([Money::credits(credits as i64), tokens])
}

/// The `CommitCustomizationChanges` confirm button's click (`FUN_140520280` -> `FUN_1404fd1c0`): 0x0144 for what window
/// `id` shows, changed or not, when the player has its price. Whether it was sent.
pub(crate) fn commit(lua: &Lua, id: WindowId, tokens: bool) -> mlua::Result<bool> {
    let Some(u) = units(lua) else { return Ok(false) };
    if !total_cost(lua, id)?[usize::from(tokens)].can_afford(&u.wallet()) {
        return Ok(false);
    }
    let request = with_change(lua, id, |c, host, tables| {
        let f = c.figure();
        let limits = limits(lua, id, host)?;
        let bones = tables.bone_changes(f.race(), f.sex(), f.sliders(), |id| limits.get(&id).copied());
        let (custom_labels, custom_values) = f.chosen().into_iter().unzip();
        Ok(openstar_wire::CommitCharacterCustomization {
            race_id: f.race() as u8 & 0x1f,
            gender: f.sex() as u8 & 3,
            custom_labels,
            custom_values,
            bones: tables.wire_bones(f.race(), f.sex(), &bones),
            use_service_tokens: tokens,
        })
    })?;
    let Some(request) = request else { return Ok(false) };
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
    // 0x1404fbbe0. The client's table has `nValueIdx` too, whose value was not read; no stock script asks for it.
    m.add_method("GetAvailableRaces", |lua, this, ()| {
        with_change(lua, this.0, |c, host, tables| {
            let bodies = c.bodies(tables, &host.availability());
            let list = lua.create_table()?;
            for b in &bodies {
                let t = lua.create_table()?;
                t.set("idRace", b.race)?;
                t.set("idGender", b.sex)?;
                t.set("idSlider", b.slider)?;
                t.set("bAvailable", b.available)?;
                t.set("idEntitlementRequired", b.entitlement)?;
                let units = units(lua);
                if let Some(row) = units.as_ref().and_then(|u| u.account_item_tables.entitlements.get(&b.entitlement)) {
                    t.set("strRequiredEntitlementDesc", row.description.as_str())?;
                }
                t.set("bCurrent", b.current)?;
                list.push(t)?;
            }
            let out = lua.create_table()?;
            out.set("idSlider", bodies.first().map_or(0, |b| b.slider))?;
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
    // 0x1404fd910.
    m.add_method("GetTotalCustomizationCost", |lua, this, ()| {
        let [credits, tokens] = total_cost(lua, this.0)?;
        let t = lua.create_table()?;
        t.set("monCost", credits)?;
        t.set("monTokenCost", tokens)?;
        Ok(t)
    });
    // 0x1404fe250 and 0x1404fe380: the prices alone, whatever the window shows.
    m.add_method("GetCostForCustomizationSelection", |lua, _, args: Args| {
        let (slider, value) = (int(lua, &args, 0) as u32, int(lua, &args, 1) as u32);
        Ok(Money::credits(host(lua).map_or(0, |h| h.customizations().cost(slider, value)) as i64))
    });
    m.add_method("GetCostForBoneChanges", |lua, _, ()| Ok(Money::credits(formula(lua, BONES_COST_FORMULA) as i64)));
    // 0x1404fdb50.
    m.add_method("GetItemizedCustomizationCost", |lua, this, ()| {
        with_change(lua, this.0, |c, host, tables| {
            let list = lua.create_table()?;
            for cost in costs(lua, c, tables, &*limits(lua, this.0, host)?) {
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
        change(lua, this.0, |c, host, tables| c.reset_look(tables, &host.availability(), slider))
    });
    m.add_method("ResetAllLooks", |lua, this, ()| {
        let done = change(lua, this.0, |c, host, tables| {
            c.reset_looks(tables, &host.availability());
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

    // 0x1404fa860 and 0x1404faa40.
    m.add_method("GetBoneValue", |lua, this, args: Args| {
        let slider = usize::try_from(int(lua, &args, 0));
        with_change(lua, this.0, |c, _, _| Ok(slider.map_or(0.0, |s| c.bone(s))))
    });
    m.add_method("ResetBone", |lua, this, args: Args| {
        let slider = args.first().filter(|v| !v.is_nil()).and_then(|_| usize::try_from(int(lua, &args, 0)).ok());
        change(lua, this.0, |c, _, _| slider.is_some_and(|s| c.reset_bone(s)))?;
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
    // 0x1404fb2d0, 0x1404fb3d0, which takes no class as the stage's does, and 0x1404fbab0.
    m.add_method("GetSliderCodes", |lua, this, ()| {
        with_change(lua, this.0, |c, _, _| Ok(c.figure().slider_codes()))
    });
    m.add_method("SetBySliderCodes", |lua, this, args: Args| {
        let code = crate::window::string_arg(args.first());
        let mut report = None;
        change(lua, this.0, |c, host, tables| {
            let read = c.set_by_slider_codes(tables, &code, &host.availability());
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
             assert(C:GetBoneValue(1) == 0.5 and C:GetBoneValue(7) == 0 and C:GetCostForBoneChanges():GetAmount() == 150)
             assert(C:GetCostForCustomizationSelection(27, 1):GetAmount() == 300 and C:GetCostForCustomizationSelection(2, 6):GetAmount() == 0)
             C:RemoveItem(3) assert(O:SetCostumeFromCostumeWindow(C) and O:GetAppearanceValues(2).nCurrentValue == 1)
             assert(O:GetAppearanceValues(2).nOriginalValue == 6 and O:SetLook(2, 6) and C:GetAppearanceValues(2).nCurrentValue == 1)
             assert(O:SetCostumeFromCostumeWindow(W) == false and O:SetCostumeFromCostumeWindow() == false)");
        let look = costume(&tree, "Costume").look;
        assert_eq!((look.source, look.body), (CostumeSource::Unit(PLAYER), Some((1, 1))));
        assert_eq!(look.items[&24].unwrap().display, 100);
        assert_eq!(look.face, CostumeFace::Sliders(vec![(9, 0.5f32.to_bits())]));
        // The other window shows the player anew: customized as the first, but not in what that one wears.
        let other = costume(&tree, "Other");
        assert_eq!((other.look.items[&24].unwrap().display, other.look.items.contains_key(&3), other.sheathed), (101, false, true));
        run("B:SetActionData(31, C, true)");
        let id = tree.borrow().find_child(tree.borrow().roots()[0], "Buy").unwrap();
        crate::confirm::clicked(rt.lua(), id).unwrap();
        let sent = units.drain_requests();
        let [ClientRequest::CommitCustomization(m)] = &sent[..] else { panic!("{sent:?}") };
        assert_eq!((m.race_id, m.gender, m.use_service_tokens, m.bones.len()), (1, 1, true, 2));
        assert_eq!((&m.custom_labels[..], &m.custom_values[..]), (&[2, 21][..], &[1, 1][..]));
        run("C:SetBone(0, 1) C:ResetBone(0) assert(C:GetBoneValue(0) == 0 and C:GetBoneValue(1) == 0.5) C:ResetBone(9)
             assert(C:ResetLook(2) == true) C:ResetAllBones() assert(not C:IsDirty())
             r = C:GetAvailableRaces() assert(#r.arRaces == 2 and r.arRaces[2].bCurrent and r.arRaces[1].idGender == 0 and not r.bChanged)
             assert(r.idSlider == 27 and r.arRaces[1].idSlider == 27 and r.arRaces[1].idEntitlementRequired == 0)
             assert(r.arRaces[1].strRequiredEntitlementDesc == nil)
             assert(C:SetRaceAndGender(1, 0) == 0 and C:GetAvailableRaces().bChanged)
             assert(C:GetTotalCustomizationCost().monTokenCost:GetAmount() == 300 and C:GetItemizedCustomizationCost().nCount == 0)
             assert(C:ResetAllLooks() == C and not C:IsDirty())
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
        // What nothing was changed of is sent too, for nothing; what the player has not the price of is not.
        crate::confirm::clicked(rt.lua(), id).unwrap();
        assert_eq!(units.drain_requests().len(), 1);
        run("C:SetCostume(GameLib.GetPlayerUnit()) assert(C:SetRaceAndGender(1, 1) and C:GetAvailableRaces().bChanged)");
        crate::confirm::clicked(rt.lua(), id).unwrap();
        assert!(units.drain_requests().is_empty());
    }
}
