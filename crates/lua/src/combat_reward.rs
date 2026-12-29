//! What a fight is praised for: `CombatMomentum` and `CombatLogString` from the 0x0919 PlayerCounterUpdate types 23 to
//! 28 (`FUN_1403c7ac0`), with `UnitEvaded` (0x0897, `FUN_1403db920`) and the Elder Points cap of 0x00EE
//! (`FUN_1403c9180`).
//!
//! Every type raises tutorial 0x84 and asks for the message's `CombatReward.tbl` row, without which nothing follows.
//! - 23 (Impulse) and 25 (KillChain) log `CombatLogKillStreak` and show the row's own `localizedTextIdCombatFloater`
//!   (`FUN_1403c76d0`).
//! - 26 (Evade), 27 (Interrupt) and 28 (CCBreak) take the texts of the last row whose `combatRewardTypeEnum` is 4, 5
//!   and 6, whatever row the message names.
//!
//! The texts are formatted with the count as their first argument (`combatbuff`): "$1n Interrupt".
//!
//! - 24 (KillingPerformance) logs the text of the last row of type 7. Its floater is looked up through a map that has 26 to
//!   28 alone (`FUN_1403d2710` puts a 0 in for any other), which reads from before the texts (`0x140dc2260`), so there is
//!   none.
//!
//! **PROVISIONAL**: 23 and 25 go through the notification queue (`FUN_1404cfa80`, `DAT_140c65a28`) as
//! `PlayerNotificationType` 3 (priority 99, 5 s), at once only while it is empty; the queue is not built, here they always
//! show at once. What is at `0x140dc2260` was not seen. The rows' `visualEffectIdVisual00` / `01` are not played.

use openstar_wire::{PlayerCounterUpdate, UnitEvaded};

use crate::ui_event::EventArg;
use crate::unit::Units;
use crate::weasel::Arg;

/// `CombatFloater.CodeEnumCombatMomentum`.
const IMPULSE: u8 = 23;
const KILLING_PERFORMANCE: u8 = 24;
const KILL_CHAIN: u8 = 25;
const CC_BREAK: u8 = 28;
/// The tutorial every type raises.
const TUTORIAL_MOMENTUM: u32 = 0x84;
/// The one 0x0897 `kind` the client shows, and its text ("OUT OF RANGE").
const EVADE_OUT_OF_RANGE: u32 = 4;
pub const EVADED_TEXT: u32 = 0x5f95d;

/// A `CombatReward.tbl` row, its texts as text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CombatRewardRow {
    /// `ID`.
    pub id: u32,
    /// `combatRewardTypeEnum` (`+0x04`).
    pub kind: u32,
    /// `localizedTextIdCombatFloater` (`+0x08`), empty for none.
    pub floater: String,
    /// `localizedTextIdCombatLogMessage` (`+0x0c`), empty for none.
    pub log: String,
}

impl Units {
    /// 0x0919 types 23 to 28 (module docs).
    pub(crate) fn combat_reward(&self, m: &PlayerCounterUpdate) {
        self.show_tutorial(TUTORIAL_MOMENTUM);
        let rows = &self.extras.tables.combat_rewards;
        let Some(own) = rows.iter().find(|r| r.id == m.unknown_10) else { return };
        let count = m.value as u32 as i32;
        let text = |t: &str| {
            let arg = Arg { keys: vec!["combatbuff".into()], literal: true, ..Arg::text(count.to_string()) };
            crate::weasel::format(t, &[arg], None)
        };
        let (floater, log) = match m.r#type {
            IMPULSE | KILL_CHAIN => {
                self.log_kill_streak(m.r#type, count);
                (own.floater.as_str(), "")
            }
            KILLING_PERFORMANCE => ("", rows.iter().rfind(|r| r.kind == 7).map_or("", |r| r.log.as_str())),
            t => {
                let row = rows.iter().rfind(|r| r.kind == u32::from(t) - 22);
                row.map_or(("", ""), |r| (r.floater.as_str(), r.log.as_str()))
            }
        };
        if !floater.is_empty() {
            let args = vec![EventArg::Int(m.r#type.into()), EventArg::Int(count.into()), EventArg::Str(text(floater))];
            self.fire("CombatMomentum", args);
        }
        if !log.is_empty() {
            self.fire("CombatLogString", vec![EventArg::Str(text(log))]);
        }
    }

    /// Whether 0x0919 `kind` is one of them.
    pub(crate) fn is_combat_reward(kind: u8) -> bool {
        (IMPULSE..=CC_BREAK).contains(&kind)
    }

    /// 0x0897: `UnitEvaded(unitSource, unitTarget, eReason, strMessage)`, the target being the local player.
    pub(crate) fn unit_evaded(&self, m: &UnitEvaded) {
        if self.get(m.unit_id).is_none() || m.kind != EVADE_OUT_OF_RANGE {
            return;
        }
        let Some(player) = self.player() else { return };
        let text = self.ui_texts.get(&EVADED_TEXT).cloned().unwrap_or_default();
        let args = vec![EventArg::Unit(m.unit_id), self.unit_arg(player), EventArg::Int(m.kind.into()), EventArg::Str(text)];
        self.fire("UnitEvaded", args);
    }

    /// 0x00EE (`FUN_1403c9180`): `ElderPointsLimitReached()` and the combat log's record of it.
    pub(crate) fn elder_points_limit_reached(&self) {
        self.fire("ElderPointsLimitReached", Vec::new());
        self.log_elder_points_limit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_event::UiEvent;
    use crate::unit::UnitState;
    use crate::unit_extras::UnitExtraTables;
    use openstar_rules::Formulas;
    use openstar_wire::{AnyMessage, ElderPointsLimitReached};

    const ME: u32 = 7;

    fn store() -> Units {
        let row = |id, kind, floater: &str, log: &str| CombatRewardRow { id, kind, floater: floater.into(), log: log.into() };
        let u = Units::new(Formulas::from_rows([])).with_unit_extras(UnitExtraTables {
            combat_rewards: vec![
                row(4, 2, "Double Kill", "You have earned a Double Kill!"),
                row(16, 4, "$1n Evade", "$1n Evade"),
                row(18, 5, "$1n Interrupt", "$1n Interrupt"),
                row(19, 7, "Performance", "$1n Performance"),
            ],
            ..Default::default()
        });
        u.insert(ME, UnitState { kind: 20, ..UnitState::default() });
        u.set_player(Some(ME));
        u.drain_ui_events();
        u
    }

    fn told(u: &Units, kind: u8, value: u64, row: u32) -> Vec<UiEvent> {
        u.apply(&AnyMessage::PlayerCounterUpdate(PlayerCounterUpdate { r#type: kind, value, unknown_10: row, unknown_14: 0 }));
        u.drain_ui_events()
    }

    #[test]
    fn an_interrupt_floats_and_is_logged() {
        let text = EventArg::Str("3 Interrupt".into());
        assert_eq!(told(&store(), 27, 3, 18), [
            UiEvent::new("CombatMomentum", vec![EventArg::Int(27), EventArg::Int(3), text.clone()]),
            UiEvent::new("CombatLogString", vec![text]),
        ]);
    }

    #[test]
    fn a_kill_chain_logs_its_streak() {
        let e = told(&store(), 25, 2, 4);
        assert_eq!(e.iter().map(|e| e.name).collect::<Vec<_>>(), ["CombatLogKillStreak", "CombatMomentum"]);
        assert_eq!(e[0].args[0].get("eStatType"), Some(&EventArg::Int(25)));
        assert_eq!(e[0].args[0].get("nStreakAmount"), Some(&EventArg::Int(2)));
        assert_eq!(e[1].args[2], EventArg::Str("Double Kill".into()));
    }

    #[test]
    fn a_killing_performance_is_logged_alone() {
        let text = EventArg::Str("6 Performance".into());
        assert_eq!(told(&store(), 24, 6, 19), [UiEvent::new("CombatLogString", vec![text])]);
    }

    #[test]
    fn a_row_the_table_lacks_shows_nothing() {
        assert!(told(&store(), 27, 3, 99).is_empty());
    }

    #[test]
    fn only_an_evade_out_of_range_is_told() {
        let u = store();
        u.insert(9, UnitState::default());
        u.apply(&AnyMessage::UnitEvaded(UnitEvaded { unit_id: 9, kind: 3 }));
        assert!(u.drain_ui_events().is_empty());
        u.apply(&AnyMessage::UnitEvaded(UnitEvaded { unit_id: 9, kind: 4 }));
        let e = u.drain_ui_events();
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].args[..3], [EventArg::Unit(9), EventArg::Unit(ME), EventArg::Int(4)]);
    }

    #[test]
    fn the_elder_point_cap_is_told_twice() {
        let u = store();
        u.apply(&AnyMessage::ElderPointsLimitReached(ElderPointsLimitReached {}));
        let e = u.drain_ui_events();
        assert_eq!(e.iter().map(|e| e.name).collect::<Vec<_>>(), [
            "ElderPointsLimitReached",
            "CombatLogElderPointsLimitReached"
        ]);
        assert_eq!(e[1].args[0].get("unitCaster"), Some(&EventArg::Unit(ME)));
    }
}
