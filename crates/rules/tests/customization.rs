//! The looks of `spec/rules/character-customization.md` over the client's own tables, when `WS_TBL_DIR` points at
//! extracted `.tbl` files; skipped otherwise.

use openstar_rules::customization::change::{Change, Cost};
use openstar_rules::customization::{Availability, Customizations, CustomizationTables, Figure};
use openstar_tables::format::Tbl;

fn tables() -> Option<(Customizations, Availability)> {
    let Some(dir) = std::env::var_os("WS_TBL_DIR").filter(|d| !d.is_empty()) else {
        eprintln!("WS_TBL_DIR unset: skipping client-table test");
        return None;
    };
    let open = |name: &str| Tbl::open(std::path::Path::new(&dir).join(format!("{name}.tbl"))).unwrap();
    let tables = Customizations::from_tables(&CustomizationTables {
        customization: &open("CharacterCustomization"),
        label: &open("CharacterCustomizationLabel"),
        selection: &open("CharacterCustomizationSelection"),
        parameter: &open("CustomizationParameter"),
        parameter_map: &open("CustomizationParameterMap"),
        preset: &open("CharacterCreationPreset"),
    })
    .unwrap();
    let available = Availability::from_table(&open("CharacterCreation"), &tables, |_| 0).unwrap();
    Some((tables, available))
}

/// What the unmodified client's create screen sent for an Exile human woman (a capture of 2026-11-16): the seven labels
/// of her race, sex and faction.
#[test]
fn a_captured_creation_has_the_figures_labels() {
    let Some((t, _)) = tables() else { return };
    let sent = [(2, 7), (4, 4), (7, 2), (16, 6), (22, 8), (24, 2), (25, 20)];
    let figure = Figure::with_looks(&t, 1, 1, 167, sent);
    assert_eq!(figure.chosen(), sent);
    let shown: Vec<(u32, u32)> = figure.visuals(&t).iter().map(|v| (v.slot, v.display)).filter(|v| v.1 != 0).collect();
    assert_eq!(shown, [(24, 1424), (25, 8583), (26, 313), (27, 6617), (28, 1498), (70, 7280)]);
}

/// Every preset is a code its own figure takes whole and gives back.
#[test]
fn the_presets_are_taken_and_given_back() {
    let Some((t, available)) = tables() else { return };
    let mut count = 0;
    for (race, sex) in t.figures() {
        for faction in [166, 167].into_iter().filter(|&f| t.race_slider(race, f).is_some()) {
            let mut figure = Figure::new(&t, race, sex, faction);
            let codes: Vec<String> = figure.preset_slider_codes(&t).into_iter().map(String::from).collect();
            assert_eq!(codes.len(), 2, "race {race} sex {sex} faction {faction}");
            // Any class the race can be.
            let class = (0..0x17).find(|&c| {
                figure.clone().set_by_slider_codes(&t, &codes[0], Some(c), &available).is_ok_and(|r| r.applied())
            });
            for code in &codes {
                assert!(figure.set_by_slider_codes(&t, code, class, &available).unwrap().applied(), "{code}");
                let mut again = Figure::new(&t, race, sex, faction);
                again.set_by_slider_codes(&t, &figure.slider_codes(), class, &available).unwrap();
                assert_eq!(again, figure, "{code}");
                assert!(figure.visuals(&t).iter().filter(|v| v.display != 0).count() >= 5, "{code}");
                count += 1;
            }
        }
    }
    assert_eq!(count, 30);
}

/// The figure a unit's displays tell of, for random looks of every race and sex. The client's way (`FUN_1400314d0`) goes by
/// counting rows, so where values share a display it can take another; what comes of it is counted here.
#[test]
fn a_figure_is_found_again_from_its_displays() {
    let Some((t, available)) = tables() else { return };
    let mut seed = 7u32;
    let (mut same_values, mut same_looks, mut all) = (0, 0, 0);
    for (race, sex) in t.figures() {
        for faction in [166, 167].into_iter().filter(|&f| t.race_slider(race, f).is_some()) {
            for _ in 0..40 {
                let mut figure = Figure::new(&t, race, sex, faction);
                figure.randomize(&t, |n| {
                    seed = seed.wrapping_mul(214_013).wrapping_add(2_531_011);
                    (seed >> 16) as usize % n
                });
                let shown = figure.visuals(&t);
                let displays: Vec<u32> = shown.iter().map(|v| v.display).filter(|&d| d != 0).collect();
                let back = Figure::from_displays(&t, race, sex, faction, &displays);
                all += 1;
                same_values += u32::from(back.chosen() == figure.chosen());
                if back.visuals(&t) == shown {
                    same_looks += 1;
                } else {
                    println!("race {race} sex {sex} of {faction}: {:?} for {:?}", back.chosen(), figure.chosen());
                }
            }
        }
    }
    println!("of {all}, {same_values} with the same values and {same_looks} with the same looks");
    assert!(same_looks * 10 >= all * 9);
    let mut c = Change::new(&t, Figure::new(&t, 1, 1, 167), 3, |_| None);
    let races: Vec<u32> = c.bodies(&t, &available).iter().filter(|b| b.sex == 0).map(|b| b.race).collect();
    assert!(races.contains(&1) && races.iter().all(|r| [1, 3, 4, 16].contains(r)), "{races:?}");
    assert_eq!(c.race_slider(&t), Some(27));
    assert!(c.set_look(&t, &available, 2, 2));
    assert_eq!(c.costs(&t, |_| None, 150_000), [Cost::Label { label: 2, cost: 150_000 }]);
    assert!(c.set_body(&t, &available, 1, 0));
    assert_eq!(c.tokens(&t, 0, 10), 300);
}
