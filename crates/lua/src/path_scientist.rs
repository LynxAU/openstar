//! The Scientist's own missions: the experiments (type 0x16), the field studies (0x14), the specimen surveys (0x17) and
//! the scans (2, 0xe), and the `Game.PathMission` methods for them (`spec/rules/paths.md` §4.3).
//!
//! **An experiment** is four patterns to find in their order. 0x0667 (`FUN_140618ed0`), the answer to the interaction with
//! the console (row 29 `ScientistActivate`), brings the solution, which the experiment manager (`DAT_140c65950`) keeps
//! with the patterns to choose from: the solution's own, filled up to four from the experiment's and shuffled.
//! `AttemptScientistExperimentation` judges a guess here (`FUN_140619220`): only a right one goes to the server (0x066A).
//! Either way `ScientistExperimentationResult` tells of it in a list as long as the solution: a 2 for each pattern in its
//! place (`ScientistExperimentationResult_Correct`), then a 1 for each one elsewhere (`_CorrectPattern`), then a 0 for each
//! that is wrong. After `numAttempts` guesses, right or wrong, no more are taken, and only then does
//! `RefreshScientistExperimentation` (`FUN_1406195b0`) ask the console again, while its interaction lasts and the mission is
//! not complete.
//!
//! **A scan** tells of what came in: `PlayerPathScientistScanData` (`FUN_14056b600`, `FUN_1406eed00`) when a scan mission's
//! progress grows. It has a list of one entry for a Scientist, an empty one for another: the creature's icon, the mission's
//! name and summary (with the player as its `target`), its progress as the server counts it, and how much came in.
//!
//! **PROVISIONAL**: the decompiler left out the values of the entry's last three fields. `nReceived` is what the function is
//! given to tell; that `nNeeded` is `GetNumNeeded`'s and `eType` the mission's type is read off the names, as no stock addon
//! reads them.

use std::collections::HashMap;

use mlua::{Lua, Table, UserDataMethods, Value};
use openstar_wire::{ExperimentationOpen, ExperimentationSolved, SetInteraction};

use crate::activation::rows::SCIENTIST_ACTIVATE;
use crate::path_episode::{mission_state, LuaPathMission, MissionRecord};
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};

/// `pathMissionTypeEnum` of the Scientist's missions.
const SCAN: u32 = 2;
const SCAN_CHECKLIST: u32 = 0xe;
const FIELD_STUDY: u32 = 0x14;
const EXPERIMENTATION: u32 = 0x16;
const SPECIMEN_SURVEY: u32 = 0x17;
const DATACUBE_DISCOVERY: u32 = 0x18;
/// `PathMission.ScientistExperimentationResult_*`.
const CORRECT: i64 = 2;
const CORRECT_PATTERN: i64 = 1;
const WRONG: i64 = 0;
/// `DAT_140c65970 + 0x08` of a Scientist.
const SCIENTIST: u32 = 2;

/// The Scientist's tables, by ID.
#[derive(Debug, Clone, Default)]
pub struct ScientistData {
    /// `PathScientistCreatureInfo.tbl`: `displayIcon` (`+0x08`).
    pub icons: HashMap<u32, String>,
    /// `PathScientistFieldStudy.tbl`: each slot's `localizedTextIdChecklist00..07` (`+0x10`) as text, "" for none, and
    /// `behaviorType00..07` (`+0x50`).
    pub field_studies: HashMap<u32, Vec<(String, u32)>>,
    /// `PathScientistSpecimenSurvey.tbl`: `localizedTextIdObjective00..09` (`+0x04`) as text, "" for none.
    pub surveys: HashMap<u32, Vec<String>>,
    pub experiments: HashMap<u32, ExperimentRow>,
    pub patterns: HashMap<u32, PatternRow>,
}

/// A `PathScientistExperimentation.tbl` row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExperimentRow {
    /// `numAttempts` (`+0x04`).
    pub attempts: u32,
    /// The `PathScientistExperimentationPattern.tbl` rows naming it, in table order.
    pub patterns: Vec<u32>,
}

/// A `PathScientistExperimentationPattern.tbl` row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatternRow {
    /// `localizedTextIdName` (`+0x04`) and `localizedTextIdDescription` (`+0x08`) as text.
    pub name: String,
    pub description: String,
    /// `iconAssetPath` (`+0x18`).
    pub icon: String,
}

/// The experiment at hand (`DAT_140c65950`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Experiment {
    /// The console, 0 before the first.
    unit: u32,
    /// `PathScientistExperimentation.tbl` ID.
    row: u32,
    solution: [u32; 4],
    /// The patterns to choose from (`+0x58`).
    palette: Vec<u32>,
    /// The guesses so far (`+0x68`).
    attempts: u32,
}

/// What a guess is worth: a 2 for each pattern in its place, then a 1 for each that is elsewhere, each counted once, and a 0
/// for each of the rest.
fn judge(guess: &[u32], solution: &[u32]) -> Vec<i64> {
    let right = |i: usize| guess.get(i).is_some_and(|g| solution.get(i) == Some(g));
    let mut left: Vec<u32> = (0..solution.len()).filter(|&i| !right(i)).map(|i| solution[i]).collect();
    let mut results = vec![CORRECT; solution.len() - left.len()];
    for (_, pattern) in guess.iter().enumerate().filter(|&(i, _)| !right(i)) {
        if let Some(at) = left.iter().position(|p| p == pattern) {
            left.swap_remove(at);
            results.push(CORRECT_PATTERN);
        }
    }
    results.resize(solution.len(), WRONG);
    results
}

impl Units {
    /// 0x0667 (`FUN_140618ed0`): with the experiment's interaction (`ScientistActivate`) open and the unit's
    /// experimentation a mission of the player's that is not complete, `InvokeScientistExperimentation(mission)`.
    pub(crate) fn experimentation_open(&self, m: &ExperimentationOpen) {
        if self.player().is_none() || self.interaction().1 != SCIENTIST_ACTIVATE {
            return;
        }
        let row = self.creature_activation(m.unit_id).experimentation;
        let Some(mission) = self.open_experiment(row) else { return };
        let mut palette: Vec<u32> = Vec::new();
        let others = self.path_data.scientist.experiments.get(&row).map_or(&[][..], |e| &e.patterns);
        for &pattern in m.pattern.iter().chain(others) {
            if palette.len() < m.pattern.len() && !palette.contains(&pattern) {
                palette.push(pattern);
            }
        }
        for i in 1..palette.len() {
            palette.swap(i, self.crt_rand() as usize % (i + 1));
        }
        *self.experiment.borrow_mut() = Experiment { unit: m.unit_id, row, solution: m.pattern, palette, attempts: 0 };
        self.fire("InvokeScientistExperimentation", vec![EventArg::PathMission(mission)]);
    }

    /// Whether the experiment at hand takes guesses (`DAT_140c65950 + 0x70`).
    fn experiment_open(&self) -> bool {
        let e = self.experiment.borrow();
        let most = self.path_data.scientist.experiments.get(&e.row).map_or(0, |r| r.attempts);
        e.unit != 0 && e.attempts < most
    }

    /// `FUN_140619220`: judges a guess (module docs); one of another length than the solution is none.
    pub(crate) fn attempt_experiment(&self, guess: &[u32]) {
        let results = {
            if !self.experiment_open() {
                return;
            }
            let mut e = self.experiment.borrow_mut();
            if guess.len() != e.solution.len() {
                return;
            }
            e.attempts += 1;
            if guess == e.solution {
                self.push_request(ClientRequest::ExperimentationSolved(ExperimentationSolved { pattern: e.solution }));
            }
            judge(guess, &e.solution)
        };
        let results = results.into_iter().map(EventArg::Int).collect();
        self.fire("ScientistExperimentationResult", vec![EventArg::List(results)]);
    }

    /// `FUN_1406195b0`: asks the console for another solution once no more guesses are taken (`FUN_1403a71f0`, which sends
    /// 0x07EA again for an interaction without a window of its own).
    pub(crate) fn refresh_experiment(&self) {
        let (unit, kind) = self.interaction();
        if self.experiment_open() || kind != SCIENTIST_ACTIVATE {
            return;
        }
        let row = self.creature_activation(unit).experimentation;
        if self.open_experiment(row).is_some() && self.interaction_holds(unit, kind) {
            let again = SetInteraction { unit_id: unit, interaction_type: SCIENTIST_ACTIVATE as u8 };
            self.push_request(ClientRequest::SetInteraction(again));
        }
    }

    /// `FUN_14056b600`: a scan mission's progress went from `old` to `new`.
    pub(crate) fn scan_advanced(&self, mission: u32, old: MissionRecord, new: MissionRecord) {
        let Some(row) = self.path_data.mission(mission) else { return };
        if !matches!(row.mission_type, SCAN | SCAN_CHECKLIST) || old.progress >= new.progress {
            return;
        }
        if self.paths().is_none_or(|p| p.active != SCIENTIST) || self.player().is_none() {
            self.fire("PlayerPathScientistScanData", vec![EventArg::List(Vec::new())]);
            return;
        }
        let icon = self.path_data.scientist.icons.get(&row.object_id).cloned().unwrap_or_default();
        let (_, needed) = self.mission_counts(mission);
        let entry = EventArg::Table(vec![
            ("strIcon", EventArg::Str(icon)),
            ("strName", EventArg::Str(row.name.clone())),
            ("strSummary", EventArg::Str(self.path_text(&row.summary, true))),
            ("nCompleted", EventArg::Int(new.progress.into())),
            ("nNeeded", EventArg::Int(needed.into())),
            ("nReceived", EventArg::Int((new.progress - old.progress).into())),
            ("eType", EventArg::Int(row.mission_type.into())),
        ]);
        self.fire("PlayerPathScientistScanData", vec![EventArg::List(vec![entry])]);
    }
}

/// The mission `this` names with its `objectId`, once it shows (state 2 or more), when it is of type `kind`.
fn of_type(lua: &Lua, this: &Value, kind: u32) -> Option<(std::rc::Rc<Units>, u32, u32)> {
    let (u, id, s) = mission_state(lua, this)?;
    let object = u.path_data.mission(id).filter(|r| r.mission_type == kind && s >= 2)?.object_id;
    Some((u, id, object))
}

/// `{ idPattern, strName, strDescription, strIcon }` of each pattern with a row.
fn pattern_list(lua: &Lua, u: &Units, patterns: &[u32]) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    for id in patterns {
        let Some(row) = u.path_data.scientist.patterns.get(id) else { continue };
        let t = lua.create_table()?;
        t.set("idPattern", *id)?;
        t.set("strName", row.name.as_str())?;
        t.set("strDescription", row.description.as_str())?;
        t.set("strIcon", row.icon.as_str())?;
        list.raw_push(t)?;
    }
    Ok(list)
}

/// `{ strName, bIsCompleted }` of each slot with a text, by the mission's progress bits (vtable `+0x50`), with what
/// `more` adds to it.
fn checklist<'a>(
    lua: &Lua,
    progress: u32,
    texts: impl Iterator<Item = &'a String>,
    more: impl Fn(&Table, usize) -> mlua::Result<()>,
) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    for (i, text) in texts.enumerate().filter(|(_, text)| !text.is_empty()) {
        let t = lua.create_table()?;
        t.set("strName", text.as_str())?;
        t.set("bIsCompleted", progress >> i & 1 != 0)?;
        more(&t, i)?;
        list.raw_push(t)?;
    }
    Ok(list)
}

pub(crate) fn add_mission_methods<M: UserDataMethods<LuaPathMission>>(m: &mut M) {
    // FUN_14067d4e0: a scan's `displayIcon`, "" for anything else.
    m.add_function("GetScientistIcon", |lua, this: Value| {
        let scan = of_type(lua, &this, SCAN).or_else(|| of_type(lua, &this, SCAN_CHECKLIST));
        Ok(scan.and_then(|(u, _, object)| u.path_data.scientist.icons.get(&object).cloned()).unwrap_or_default())
    });
    // FUN_14067d660, FUN_14067d9a0: a study's and a survey's slots, the study's with their `eBehavior`; nil without a row.
    m.add_function("GetScientistFieldStudy", |lua, this: Value| {
        let Some((u, id, object)) = of_type(lua, &this, FIELD_STUDY) else { return Ok(None) };
        let Some(slots) = u.path_data.scientist.field_studies.get(&object) else { return Ok(None) };
        let progress = u.mission_record(id).map_or(0, |r| r.progress);
        let behavior = |t: &Table, i: usize| t.set("eBehavior", slots[i].1);
        checklist(lua, progress, slots.iter().map(|(text, _)| text), behavior).map(Some)
    });
    m.add_function("GetScientistSpecimenSurvey", |lua, this: Value| {
        let Some((u, id, object)) = of_type(lua, &this, SPECIMEN_SURVEY) else { return Ok(None) };
        let Some(slots) = u.path_data.scientist.surveys.get(&object) else { return Ok(None) };
        let progress = u.mission_record(id).map_or(0, |r| r.progress);
        checklist(lua, progress, slots.iter(), |_, _| Ok(())).map(Some)
    });
    // FUN_14067dd40: the name of the zone the datacubes are in, nil for no such mission.
    m.add_function("GetScientistDatacubeDiscoveryZone", |lua, this: Value| {
        let Some((u, _, object)) = of_type(lua, &this, DATACUBE_DISCOVERY) else { return Ok(None) };
        let zone = u.path_data.datacube_discovery_zone.get(&object);
        Ok(zone.and_then(|z| u.world_zones.get(z)).map(|z| z.name.clone()))
    });
    // FUN_14067de30: `{ nAttempts, arPatterns }`, nil without a row (`FUN_14048d310`).
    m.add_function("GetScientistExperimentationInfo", |lua, this: Value| {
        let Some((u, _, object)) = of_type(lua, &this, EXPERIMENTATION) else { return Ok(None) };
        let Some(row) = u.path_data.scientist.experiments.get(&object) else { return Ok(None) };
        let t = lua.create_table()?;
        t.set("nAttempts", row.attempts)?;
        t.set("arPatterns", pattern_list(lua, &u, &row.patterns)?)?;
        Ok(Some(t))
    });
    // FUN_14067e2d0: the patterns to choose from, whatever the mission; nothing before a console was asked.
    m.add_function("GetScientistExperimentationCurrentPatterns", |lua, _: Value| {
        let Some(u) = units(lua).filter(|u| u.experiment.borrow().unit != 0) else { return Ok(None) };
        let palette = u.experiment.borrow().palette.clone();
        pattern_list(lua, &u, &palette).map(Some)
    });
    // FUN_14067e670: `(nChoices, tCode)`, the guess in the code's `Choice1`, `Choice2`, ...
    m.add_function("AttemptScientistExperimentation", |lua, (this, n, code): (Value, u32, Option<Table>)| {
        let Some((u, _, object)) = of_type(lua, &this, EXPERIMENTATION) else { return Ok(()) };
        let Some(code) = code.filter(|_| u.path_data.scientist.experiments.contains_key(&object)) else { return Ok(()) };
        // More choices than an experiment has are no guess.
        let choices = (1..=n.min(16)).map(|i| code.get::<Option<u32>>(format!("Choice{i}")).map(Option::unwrap_or_default));
        let guess = choices.collect::<mlua::Result<Vec<u32>>>()?;
        crate::ui_event::fire_now(lua, &u, || u.attempt_experiment(&guess));
        Ok(())
    });
    // FUN_14067e830.
    m.add_function("RefreshScientistExperimentation", |lua, this: Value| {
        if let Some((u, ..)) = of_type(lua, &this, EXPERIMENTATION) {
            u.refresh_experiment();
        }
        Ok(())
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guess_counts_each_pattern_once() {
        assert_eq!(judge(&[1, 2, 3, 4], &[1, 2, 3, 4]), [2, 2, 2, 2]);
        assert_eq!(judge(&[4, 3, 2, 1], &[1, 2, 3, 4]), [1, 1, 1, 1]);
        // The solution has one 1, which is in its place; the other 1s are for nothing.
        assert_eq!(judge(&[1, 1, 1, 1], &[1, 2, 3, 4]), [2, 0, 0, 0]);
        assert_eq!(judge(&[2, 2, 5, 1], &[1, 2, 2, 3]), [2, 1, 1, 0]);
        assert_eq!(judge(&[5, 6, 7, 8], &[1, 2, 3, 4]), [0; 4]);
    }
}
