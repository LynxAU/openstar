//! Unit clusters from 0x0262 and `Unit:GetClusterUnits`.

use std::rc::Rc;

use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{
    AnyMessage, RegisterUnitCreature, RegisterUnitKindBody, RegisterUnitVariant108, RegisterUnitVariant108Tag1,
    RegisterWorldUnit, UnitDestroy,
};
use openstar_lua::{LuaRuntime, LuaUnit, Units};

fn register(units: &Units, id: u32, cluster: Option<u32>) {
    let variant_108 = match cluster {
        Some(c) => RegisterUnitVariant108::Tag1(RegisterUnitVariant108Tag1 { value_0: c, value_1: 0 }),
        None => RegisterUnitVariant108::default(),
    };
    let kind = RegisterUnitKindBody::NonPlayer(RegisterUnitCreature::default());
    let m = RegisterWorldUnit { unit_id: id, kind_body_08: kind, variant_108, ..Default::default() };
    assert!(units.apply(&AnyMessage::RegisterWorldUnit(m)));
}

fn cluster_of(rt: &LuaRuntime, id: u32) -> Option<Vec<i64>> {
    let g = rt.lua().globals();
    for k in 1..=5 {
        g.set(format!("U{k}"), LuaUnit(k)).unwrap();
    }
    g.set("U", LuaUnit(id)).unwrap();
    let code = "local t = U:GetClusterUnits() if not t then return 'nil' end local ids = {} \
                for _, u in ipairs(t) do for k = 1, 5 do if u == _G['U' .. k] then ids[#ids + 1] = k end end end \
                return table.concat(ids, ',')";
    let v: String = rt.lua().load(code).eval().unwrap();
    (v != "nil").then(|| v.split(',').filter(|s| !s.is_empty()).map(|s| s.parse().unwrap()).collect())
}

#[test]
fn units_registered_together_see_each_other() {
    let units = Rc::new(Units::new(Formulas::from_rows([])));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    register(&units, 1, Some(7));
    register(&units, 2, Some(7));
    register(&units, 3, Some(7));
    register(&units, 4, Some(8));
    register(&units, 5, None);
    assert_eq!(cluster_of(&rt, 1), Some(vec![2, 3]));
    assert_eq!(cluster_of(&rt, 3), Some(vec![1, 2]));
    assert_eq!(cluster_of(&rt, 4), Some(vec![]));
    assert_eq!(cluster_of(&rt, 5), Some(vec![]));
    assert_eq!(cluster_of(&rt, 0x99), None);
    // The whole cluster, itself too; an empty table without one.
    let info = "local i = U2:GetClusterInformation() local none = U5:GetClusterInformation() \
                return i.nCount == 3 and #i.tUnits == 3 and i.tUnits[2] == U2 and next(none) == nil";
    assert!(rt.lua().load(info).eval::<bool>().unwrap());
    // Leaving: destroyed, or registered again elsewhere.
    units.apply(&AnyMessage::UnitDestroy(UnitDestroy { unit_id: 2, ..Default::default() }));
    register(&units, 3, Some(8));
    assert_eq!(cluster_of(&rt, 1), Some(vec![]));
    assert_eq!(cluster_of(&rt, 4), Some(vec![3]));
}

#[test]
fn a_cluster_is_as_hard_as_its_units_together() {
    use openstar_lua::unit_extras::{CreatureRow, UnitExtraTables};
    let row = |cluster_contribution| CreatureRow { cluster_contribution, ..Default::default() };
    let creatures = [(10, row(0.5)), (11, row(0.8)), (12, row(9.0))].into();
    let units = Units::new(Formulas::from_rows([])).with_unit_extras(UnitExtraTables { creatures, ..Default::default() });
    let units = Rc::new(units);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    let add = |id, creature_record_id| {
        let variant_108 = RegisterUnitVariant108::Tag1(RegisterUnitVariant108Tag1 { value_0: 7, value_1: 0 });
        let kind = RegisterUnitKindBody::NonPlayer(RegisterUnitCreature { creature_record_id, ..Default::default() });
        let m = RegisterWorldUnit { unit_id: id, kind_body_08: kind, variant_108, ..Default::default() };
        units.apply(&AnyMessage::RegisterWorldUnit(m));
        rt.lua().globals().set("U", LuaUnit(1)).unwrap();
        rt.lua().load("assert(U:GetClusterInformation().eDifficulty == U:GetDifficulty()) return U:GetDifficulty()").eval::<u32>()
    };
    // 0.5, 1.3, 2.1, 11.1, 20.1, ...
    let steps: Vec<u32> = [10, 11, 11, 12, 12, 12, 12, 12].iter().zip(1..).map(|(&c, id)| add(id, c).unwrap()).collect();
    assert_eq!(steps, [0, 1, 3, 5, 6, 6, 6, 7]);
}
