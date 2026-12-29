//! The shortcut bars' visibility from 0x016C / 0x016B and `IsActionBarSetVisible`.

use std::collections::HashMap;
use std::rc::Rc;

use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{ActionBarShortcutBar, ActionBarShortcutDynamic, AnyMessage};
use openstar_lua::{LuaRuntime, Units};

#[test]
fn bars_show_and_hide() {
    let mut row = [(0, 0); 12];
    row[..3].copy_from_slice(&[(3, 8), (6, 5), (6, 7)]);
    let sets = HashMap::from([(12, row)]);
    let units = Rc::new(Units::new(Formulas::from_rows([])).with_shortcut_sets(sets));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    openstar_lua::ingame::install_ingame_globals(rt.lua()).unwrap();
    rt.eval("t", "N = {} H = { On = function(_, bar, shown, count) N[#N + 1] = bar .. tostring(shown) .. count end } Apollo.RegisterEventHandler('ShowActionBarShortcut', 'On', H)").unwrap();
    let ask = |rt: &LuaRuntime, e: &str| format!("{:?}", rt.eval("t", &format!("return {e}")).unwrap());
    assert_eq!(ask(&rt, "IsActionBarSetVisible(), IsActionBarSetVisible(4), IsActionBarSetVisible(9)"), "MultiValue([Boolean(false), Boolean(false), Boolean(false)])");
    units.apply(&AnyMessage::ActionBarShortcutBar(ActionBarShortcutBar { bar_index: 7, shortcut_set_id: 12, unit_id: 0 }));
    units.apply(&AnyMessage::ActionBarShortcutDynamic(ActionBarShortcutDynamic {
        bar_index: 4,
        unit_id: 0,
        object_ids: vec![5, 6],
        shortcut_types: vec![6, 6],
    }));
    assert_eq!(ask(&rt, "IsActionBarSetVisible(), IsActionBarSetVisible(4)"), "MultiValue([Boolean(true), Boolean(true)])");
    // A set without a row hides its bar and says nothing.
    units.apply(&AnyMessage::ActionBarShortcutBar(ActionBarShortcutBar { bar_index: 6, shortcut_set_id: 13, unit_id: 0 }));
    assert_eq!(ask(&rt, "IsActionBarSetVisible(6)"), "MultiValue([Boolean(false)])");
    // A zero object id hides the bar.
    units.apply(&AnyMessage::ActionBarShortcutDynamic(ActionBarShortcutDynamic {
        bar_index: 4,
        unit_id: 0,
        object_ids: vec![5, 0],
        shortcut_types: vec![6, 6],
    }));
    units.apply(&AnyMessage::ActionBarShortcutBar(ActionBarShortcutBar { bar_index: 7, shortcut_set_id: 0, unit_id: 0 }));
    assert_eq!(ask(&rt, "IsActionBarSetVisible(), IsActionBarSetVisible(4)"), "MultiValue([Boolean(false), Boolean(false)])");
    rt.fire_unit_events();
    assert_eq!(ask(&rt, "table.concat(N, ' ')"), "MultiValue([String(\"7true3 4true2 7false0\")])");
}
