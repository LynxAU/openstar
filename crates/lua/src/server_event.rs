//! The events the server names itself: 0x0359 ServerLuaEvent (`FUN_1406128b0`) and the bomb events of a public event.
//!
//! 0x0359 names a `LuaEvent.tbl` row and carries up to five typed arguments
//! (`spec/protocol/0x0359-ServerLuaEvent.md`). The client puts a format together from the arguments' types (`i` a number,
//! `s` a string, `U` a unit, `b` a boolean, `o` an item, `Q` a quest) and fires the row's `eventName` with them when that
//! is the row's `parameters`. All that the adventures' windows and the like wait for comes this way: `NWADV_*`,
//! `AdvLevianBay*`, `AdvMalgrave*`, `WhitevaleAdv*`, `Protogames_*`, the clue tracker's three, `StoryPanelDialogShow`, ...
//!
//! 0x06F5 and 0x06F6 have no row: `PublicEventBombDropped` (`"ib"`, `0x1403ef5f6`) and `PublicEventBombStatus` (`"iUi"`,
//! `0x1403ef22a`), which `Sabotage.lua` shows the bombs' carriers by.
//!
//! **PROVISIONAL**: a unit, item or quest the client does not know is a nil argument, and a message with more than five
//! arguments is judged by its first five.

use openstar_wire::{LuaEventValue, PublicEventBombDropped, PublicEventBombStatus, ServerLuaEvent};

use crate::ui_event::EventArg;
use crate::unit::Units;

/// How many arguments `FUN_1406128b0` passes on.
const MOST_ARGUMENTS: usize = 5;

/// A `LuaEvent.tbl` row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaEventRow {
    /// `eventName` (`+0x08`).
    pub name: &'static str,
    /// `parameters` (`+0x10`): a format letter for each argument.
    pub parameters: &'static str,
}

/// `LuaEvent.tbl` by id.
pub type LuaEvents = std::collections::HashMap<u32, LuaEventRow>;

impl LuaEventRow {
    /// A row of the table's texts. They are kept for good, as the events' names are: the table is read once.
    pub fn new(name: String, parameters: String) -> LuaEventRow {
        LuaEventRow { name: name.leak(), parameters: parameters.leak() }
    }
}

/// The format letter of an argument (the jump table at `0x140612c94`).
fn letter(value: &LuaEventValue) -> char {
    match value {
        LuaEventValue::Int(_) => 'i',
        LuaEventValue::String(_) => 's',
        LuaEventValue::Unit(_) => 'U',
        LuaEventValue::Bool(_) => 'b',
        LuaEventValue::Object(_) => 'o',
        LuaEventValue::Quest(_) => 'Q',
    }
}

impl Units {
    /// The same store with these `LuaEvent.tbl` rows.
    pub fn with_lua_events(mut self, events: LuaEvents) -> Units {
        self.lua_events = events;
        self
    }

    /// 0x0359 (module docs).
    pub(crate) fn server_lua_event(&self, m: &ServerLuaEvent) {
        let Some(row) = self.lua_events.get(&u32::from(m.lua_event_id)) else {
            log::warn!("0x0359: no LuaEvent.tbl row {}", m.lua_event_id);
            return;
        };
        let given = || m.params.iter().take(MOST_ARGUMENTS).map(|p| &p.value);
        let format: String = given().map(letter).collect();
        if format != row.parameters {
            log::warn!("0x0359: {} takes \"{}\", not \"{format}\"", row.name, row.parameters);
            return;
        }
        let args = given().map(|v| match v {
            LuaEventValue::Int(v) => EventArg::Int(i64::from(v.value as i32)),
            LuaEventValue::String(v) => EventArg::Str(crate::communicator::ascii(&v.value)),
            LuaEventValue::Unit(v) => self.unit_arg(v.unit_id),
            LuaEventValue::Bool(v) => EventArg::Bool(v.value),
            LuaEventValue::Object(v) if v.object_id != 0 => EventArg::Item(v.object_id),
            LuaEventValue::Quest(v) if self.quest_known(v.quest_id.into()) => EventArg::Quest(v.quest_id.into()),
            LuaEventValue::Object(_) | LuaEventValue::Quest(_) => EventArg::Nil,
        });
        self.fire(row.name, args.collect());
    }

    /// 0x06F5: `PublicEventBombDropped(idCarrier, bFlag)`.
    pub(crate) fn public_event_bomb_dropped(&self, m: &PublicEventBombDropped) {
        let args = vec![EventArg::Int(m.carrier_unit_id.into()), EventArg::Bool(m.flag)];
        self.fire("PublicEventBombDropped", args);
    }

    /// 0x06F6: `PublicEventBombStatus(nTimeInMs, unitCarrier, idTeam)`.
    pub(crate) fn public_event_bomb_status(&self, m: &PublicEventBombStatus) {
        let args = vec![
            EventArg::Int(i64::from(m.time_ms as i32)),
            self.unit_arg(m.carrier_unit_id),
            EventArg::Int(m.team_id.into()),
        ];
        self.fire("PublicEventBombStatus", args);
    }
}
