//! Small answers of the natives as the real client gave them on 2026-12-29.

use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::openstar_rules::{FormulaRow, Formulas};
use openstar_lua::openstar_wire::{AnyMessage, RegisterUnitCreature, RegisterUnitKindBody, RegisterWorldUnit};
use openstar_lua::prerequisite::{PrerequisiteEntry, PrerequisiteRow};
use openstar_lua::{GameInfo, GameLib, LuaRuntime, LuaUnit, UnitState, Units};

fn runtime(units: Units) -> (LuaRuntime, Rc<Units>) {
    let units = Rc::new(units);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(GameLib::new(Rc::new(GameInfo::default()))).unwrap();
    (rt, units)
}

fn units() -> Units {
    Units::new(Formulas::from_rows([]))
}

fn eval(rt: &LuaRuntime, code: &str) -> String {
    rt.lua().load(code).eval().unwrap()
}

/// Text sorts by the user's language, not by its bytes, where the upper case letters come first.
#[cfg(windows)]
#[test]
fn names_sort_by_the_language() {
    let (rt, _) = runtime(units());
    assert_eq!(
        eval(&rt, "local t = { 'LinkQueryType', 'is', 'GetArticles', 'b', 'A' } table.sort(t) return table.concat(t, ' ')"),
        "A b GetArticles is LinkQueryType"
    );
    // Numbers keep their point.
    assert_eq!(eval(&rt, "return tostring(1.5) .. ' ' .. tostring(tonumber('2.25') * 2)"), "1.5 4.5");
}

/// A timer whose function its owner does not have does nothing, the stock FloatText's among them.
#[test]
fn a_timer_without_its_function_is_no_error() {
    let (rt, _) = runtime(units());
    rt.lua()
        .load("Owner = {} T = ApolloTimer.Create(0.5, true, 'Missing', Owner) function Late() function Owner:Missing() N = (N or 0) + 1 end end")
        .exec()
        .unwrap();
    rt.update(0.6);
    assert_eq!(eval(&rt, "return tostring(N)"), "nil");
    rt.lua().load("Late()").exec().unwrap();
    rt.update(0.6);
    assert_eq!(eval(&rt, "return tostring(N)"), "1");
}

/// The same function registered twice for an event is called twice.
#[test]
fn a_handler_registered_twice_is_called_twice() {
    let (rt, _) = runtime(units());
    rt.lua()
        .load("O = { n = 0 } function O:F() self.n = self.n + 1 end Apollo.RegisterEventHandler('X', 'F', O) Apollo.RegisterEventHandler('X', 'F', O)")
        .exec()
        .unwrap();
    rt.fire_event("X", ()).unwrap();
    assert_eq!(eval(&rt, "return tostring(O.n)"), "2");
}

/// The recalls' spells come with their commands.
#[test]
fn the_recall_commands_have_a_spell() {
    use openstar_lua::openstar_rules::{SpellCast, SpellCasts};
    let spells = SpellCasts::from_spells([(41323, SpellCast::default()), (42408, SpellCast::default())]);
    let row = |spell| FormulaRow { ints: [spell, 0, 0, 0, 0], ..Default::default() };
    let formulas = Formulas::from_rows([(0x321, row(41323)), (0x346, row(42408))]);
    let (rt, units) = runtime(Units::new(formulas).with_spells(spells));
    units.insert(1, UnitState { kind: 20, ..Default::default() });
    units.set_player(Some(1));
    let ids = "local G, r = require 'GameLib', {} for _, id in ipairs({ 19, 20, 21 }) do \
               local s = G.GetGameCommand(id).splAbility r[#r + 1] = s and s:GetId() or 'none' end return table.concat(r, ' ')";
    assert_eq!(eval(&rt, ids), "none 41323 42408");
}

/// An OR passes with one entry that passes, and an AND fails with one that fails, whatever an entry with a condition not
/// built would say.
#[test]
fn a_condition_not_built_leaves_open_only_what_it_decides() {
    let entry = |kind, comparison, value| PrerequisiteEntry { kind, comparison, object: 870, value };
    // 218 is not built; 1 asks the level.
    let check = |flags, level_at_least| {
        let mut row = PrerequisiteRow { flags, ..Default::default() };
        row.entries[0] = entry(218, 1, 0);
        row.entries[1] = entry(1, 4, level_at_least);
        let units = units().with_prerequisites(HashMap::from([(9, row)]));
        units.insert(1, UnitState { kind: 20, level: 10, ..Default::default() });
        units.check_prerequisite(1, 9)
    };
    assert_eq!([check(1, 5), check(1, 50)], [Some(true), None]);
    assert_eq!([check(0, 5), check(0, 50)], [None, Some(false)]);
}

/// A creature is of the race and sex of the display the server picked for it, and of no class.
#[test]
fn a_creature_is_of_its_displays_race_and_sex() {
    let (rt, units) = runtime(
        units()
            .with_creature_names(HashMap::from([(41301, "Agent Pheris".to_string())]))
            .with_display_people(HashMap::from([(30797, (12, 1))])),
    );
    let kind_body_08 =
        RegisterUnitKindBody::NonPlayer(RegisterUnitCreature { creature_record_id: 41301, ..Default::default() });
    let m = RegisterWorldUnit { unit_id: 5, field_118: 30797, kind_body_08, ..Default::default() };
    units.apply(&AnyMessage::RegisterWorldUnit(m));
    rt.lua().globals().set("U", LuaUnit(5)).unwrap();
    assert_eq!(
        eval(&rt, "return table.concat({ U:GetRaceId(), U:GetGender(), U:GetClassId(), '[' .. U:GetTitle() .. ']' }, ' ')"),
        "12 1 23 []"
    );
}
