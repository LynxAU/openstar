//! The customer survey manager (`DAT_140c659e0`), `CustomerSurveyLib` (preloaded, `FUN_14073d980`) and
//! `CustomerSurveyTypeLib` (preloaded, `FUN_14073c7d0`), the `Game.CustomerSurvey` object the `CustomerSurvey`
//! addon reads (`spec/protocol/0x033E-CustomerSurveyRequest.md`).
//!
//! The manager keeps a vector (`+0x08..+0x10`) of 8-byte entries `{ +0x00 survey id, +0x04 object id }`. 0x033E
//! (`FUN_1404b40b0`) appends its entry unless an equal one is queued, first erasing the oldest when 50 are, and then
//! fires `NewCustomerSurveyRequest(count)` whether or not it appended.
//!
//! `GetPendingCount` (`FUN_14073dc80`) is the count. `GetPending(n)` (`FUN_14073db00`) is the `n`th entry (1-based)
//! as a `Game.CustomerSurvey`, nothing when `n` is past the end, and a table of all of them when `n` is absent or
//! not positive. Each object (`FUN_14073c950`) is a copy of the entry followed by 0x410 zeroed bytes, the answers
//! `SetResults` / `SetComment` fill, so it outlives the entry.
//!
//! `CustomerSurveyTypeLib` returns the `Game.CustomerSurvey` metatable, whose `__index` is itself (13 functions at
//! `0x140c5f030`). Built here: `isCustomerSurvey` (`FUN_14073c9f0`), `GetSurveyId` (`FUN_14073d150`, `+0x00`),
//! `GetObjectId` (`FUN_14073d0e0`, `+0x04`), `GetSurveyType` (`FUN_14073d1c0`, the survey's `CustomerSurvey.tbl`
//! `customerSurveyTypeEnum`), `GetTitle` (`FUN_14073cb30`, [`title`]), `GetQuestions` (`FUN_14073cee0`: the row's texts
//! that say something, or the `n`th), `GetResults` / `SetResults` (`FUN_14073d240` / `FUN_14073d480`: the four answers,
//! or the `n`th), `GetComment` / `SetComment` (`FUN_14073d3c0` / `FUN_14073d640`: up to 1023 bytes), `SendResult`
//! (`FUN_14073d730` -> `FUN_1404b41c0`: 0x033F, [`Units::send_survey`]), `Cancel` (`FUN_14073d7a0`: takes the entry out of
//! the queue and tells nobody) and `__eq` (`FUN_14073d890`). Each getter returns nothing when its argument is not a
//! survey, and those that read the row nothing for an id without one.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use mlua::{Lua, MetaMethod, MultiValue, Table, UserData, UserDataMethods, Value};
use openstar_wire::{AnyMessage, CustomerSurveySendResult};

use crate::module::ApiModule;
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};
use crate::weasel::Arg;

/// The most entries the manager keeps (`FUN_1404b40b0`).
pub const MAX_PENDING: usize = 50;

/// The answers of a survey object (`+0x08`), and the most bytes of its comment (`+0x18`).
const ANSWERS: usize = 4;
const COMMENT_BYTES: usize = 0x3ff;

/// `CustomerSurveyLib.CodeEnumSurveyType`.
const TYPE_QUEST: u32 = 1;
const TYPE_PATH_MISSION: u32 = 2;
const TYPE_CHALLENGE: u32 = 3;
/// `CustomerSurveyLib.CodeEnumCustomerSurvey.LevelUp` and `LogOff`, which have titles of their own.
const SURVEY_LEVEL_UP: u32 = 7;
const SURVEY_LOG_OFF: u32 = 9;

/// A pending survey: the manager's entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomerSurvey {
    /// `+0x00`: the `CustomerSurvey.tbl` `ID`.
    pub survey_id: u32,
    /// `+0x04`: the surveyed object's id.
    pub object_id: u32,
}

/// A `CustomerSurvey.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SurveyRow {
    /// `customerSurveyTypeEnum` (`+0x04`).
    pub kind: u32,
    /// `localizedTextIdOverrideTitle` (`+0x08`).
    pub title: u32,
    /// `localizedTextIdQuestion00..02`.
    pub questions: [u32; 3],
}

/// A `Game.CustomerSurvey` (`FUN_14073c950`): a copy of the entry with the player's answers.
#[derive(Debug, Clone)]
pub struct LuaCustomerSurvey {
    entry: CustomerSurvey,
    /// `+0x08`.
    results: Cell<[i32; ANSWERS]>,
    /// `+0x18`.
    comment: RefCell<Vec<u8>>,
}

impl From<CustomerSurvey> for LuaCustomerSurvey {
    fn from(entry: CustomerSurvey) -> LuaCustomerSurvey {
        LuaCustomerSurvey { entry, results: Cell::default(), comment: RefCell::default() }
    }
}

/// The survey manager's state.
#[derive(Debug, Clone, Default)]
pub struct SurveyState {
    /// `CustomerSurvey.tbl` by `ID`.
    pub rows: HashMap<u32, SurveyRow>,
    /// `+0x08`: the pending surveys, oldest first.
    pub pending: Vec<CustomerSurvey>,
}

/// The survey manager, kept in [`Units`].
pub type SurveyCell = RefCell<SurveyState>;

impl Units {
    /// The same store with these `CustomerSurvey.tbl` rows, by `ID`.
    pub fn with_customer_surveys(self, rows: HashMap<u32, SurveyRow>) -> Units {
        self.surveys.borrow_mut().rows = rows;
        self
    }

    fn survey_row(&self, id: u32) -> Option<SurveyRow> {
        self.surveys.borrow().rows.get(&id).copied()
    }

    /// Takes a survey out of the queue; returns whether it was there.
    fn drop_survey(&self, entry: CustomerSurvey) -> bool {
        let pending = &mut self.surveys.borrow_mut().pending;
        let at = pending.iter().position(|p| *p == entry);
        at.map(|at| pending.remove(at)).is_some()
    }

    /// `FUN_1404b41c0` (`spec/protocol/0x033F-CustomerSurveySendResult.md`): sends a survey's answers and takes it out of
    /// the queue. **PROVISIONAL**: a survey that is not queued sends nothing and is the failure `SendResult` answers
    /// false for; an answer is cut to its byte.
    fn send_survey(&self, survey: &LuaCustomerSurvey) -> bool {
        if !self.drop_survey(survey.entry) {
            return false;
        }
        self.push_request(ClientRequest::CustomerSurveySendResult(CustomerSurveySendResult {
            survey_type: survey.entry.survey_id as u16,
            survey_id: survey.entry.object_id,
            ratings: survey.results.get().map(|r| r as u8),
            comment: String::from_utf8_lossy(&survey.comment.borrow()).as_ref().into(),
        }));
        true
    }

    /// Applies `msg` if it is 0x033E; returns whether it was.
    pub(crate) fn apply_customer_survey(&self, msg: &AnyMessage) -> bool {
        let AnyMessage::CustomerSurveyRequest(m) = msg else { return self.apply_achievement(msg) };
        let entry = CustomerSurvey { survey_id: u32::from(m.survey_id), object_id: m.object_id };
        let count = {
            let mut s = self.surveys.borrow_mut();
            if !s.pending.contains(&entry) {
                if s.pending.len() >= MAX_PENDING {
                    s.pending.remove(0);
                }
                s.pending.push(entry);
            }
            s.pending.len()
        };
        self.fire("NewCustomerSurveyRequest", vec![EventArg::Int(count as i64)]);
        true
    }
}

impl UserData for LuaCustomerSurvey {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        for &(name, f) in METHODS {
            m.add_function(name, move |lua, args: MultiValue| f(lua, args));
        }
        m.add_meta_function(MetaMethod::Eq, |_, (a, b): (Value, Value)| Ok(equal(&a, &b)));
    }
}

/// Runs `f` on the survey a value is.
fn with_survey<R>(v: Option<&Value>, f: impl FnOnce(&LuaCustomerSurvey) -> R) -> Option<R> {
    let Value::UserData(ud) = v? else { return None };
    ud.borrow::<LuaCustomerSurvey>().ok().map(|s| f(&s))
}

fn survey_of(v: &Value) -> Option<CustomerSurvey> {
    with_survey(Some(v), |s| s.entry)
}

fn first(args: &MultiValue) -> Option<CustomerSurvey> {
    args.iter().next().and_then(survey_of)
}

/// The second argument as an index from 1, `None` when it is absent, nil or 0.
fn index(lua: &Lua, args: &MultiValue) -> Option<usize> {
    args.get(1).map(|v| crate::costume::to_integer(lua, v) as u32 as usize).filter(|&n| n != 0)
}

/// `Game.CustomerSurvey:GetTitle` (`FUN_14073cb30`): the row's title, else the one of its id or type, over what was
/// surveyed: the level, the quest, the path mission or the challenge the object id names.
fn title(lua: &Lua, args: &MultiValue) -> Option<String> {
    let (survey, u) = (first(args)?, units(lua)?);
    let row = u.survey_row(survey.survey_id)?;
    let text = match (row.title, survey.survey_id, row.kind) {
        (0, SURVEY_LEVEL_UP, _) => 0x74493,
        (0, SURVEY_LOG_OFF, _) => 0x74494,
        (0, _, TYPE_QUEST) => 0x7448d,
        (0, _, TYPE_PATH_MISSION) => 0x74491,
        (0, _, TYPE_CHALLENGE) => 0x7448e,
        (0, ..) => 0x74492,
        (own, ..) => own,
    };
    let id = survey.object_id;
    let arg = match (survey.survey_id, row.kind) {
        (SURVEY_LEVEL_UP, _) => Some(Arg::number(id.into())),
        (_, TYPE_QUEST) => u.quest_data.texts.get(&id).map(|t| Arg::text(t.title.as_str())),
        (_, TYPE_PATH_MISSION) => u.path_data().mission(id).map(|m| Arg::text(m.name.as_str())),
        (_, TYPE_CHALLENGE) => u.challenge_tables.defs.get(&id).map(|d| Arg::text(d.name.as_str())),
        _ => None,
    };
    Some(crate::weasel::format(&u.dialog_text(text), arg.as_slice(), None))
}

/// `Game.CustomerSurvey:SetResults` (`FUN_14073d480`): the answers from a table, in `lua_next` order, or the one of an
/// index. A table with more than four in its array part sets none.
fn set_results(lua: &Lua, args: &MultiValue) -> mlua::Result<()> {
    let number = |v: &Value| crate::costume::to_integer(lua, v) as i32;
    let mut values = Vec::new();
    match args.get(1) {
        Some(Value::Table(t)) => {
            if t.raw_len() > ANSWERS {
                return Ok(());
            }
            for pair in t.pairs::<Value, Value>() {
                values.push(number(&pair?.1));
            }
        }
        _ => {
            if let Some(n) = index(lua, args).filter(|&n| n <= ANSWERS) {
                let value = args.get(2).map_or(0, number);
                with_survey(args.get(0), |s| {
                    let mut results = s.results.get();
                    results[n - 1] = value;
                    s.results.set(results);
                });
            }
            return Ok(());
        }
    }
    with_survey(args.get(0), |s| {
        let mut results = s.results.get();
        results.iter_mut().zip(values).for_each(|(slot, value)| *slot = value);
        s.results.set(results);
    });
    Ok(())
}

/// `FUN_14073d890`: two nils are equal, a nil and a survey are not, two surveys are when both ids match.
fn equal(a: &Value, b: &Value) -> bool {
    match (survey_of(a), survey_of(b)) {
        (Some(a), Some(b)) => a == b,
        (None, None) => a.is_nil() && b.is_nil(),
        _ => false,
    }
}

type Method = fn(&Lua, MultiValue) -> mlua::Result<MultiValue>;

fn one(lua: &Lua, v: Option<impl mlua::IntoLua>) -> mlua::Result<MultiValue> {
    match v {
        Some(v) => Ok(MultiValue::from_iter([v.into_lua(lua)?])),
        None => Ok(MultiValue::new()),
    }
}

/// The `Game.CustomerSurvey` functions built here.
const METHODS: &[(&str, Method)] = &[
    ("isCustomerSurvey", |lua, args| one(lua, Some(first(&args).is_some()))),
    ("GetSurveyId", |lua, args| one(lua, first(&args).map(|s| s.survey_id))),
    ("GetObjectId", |lua, args| one(lua, first(&args).map(|s| s.object_id))),
    ("GetSurveyType", |lua, args| {
        one(lua, first(&args).and_then(|s| units(lua)?.survey_row(s.survey_id)).map(|r| r.kind))
    }),
    ("GetTitle", |lua, args| one(lua, title(lua, &args))),
    ("GetQuestions", |lua, args| {
        let Some((u, row)) = first(&args).zip(units(lua)).and_then(|(s, u)| u.survey_row(s.survey_id).map(|r| (u, r)))
        else {
            return Ok(MultiValue::new());
        };
        match index(lua, &args) {
            None => {
                let texts = row.questions.map(|id| u.dialog_text(id));
                one(lua, Some(lua.create_sequence_from(texts.into_iter().filter(|t| !t.is_empty()))?))
            }
            Some(n) => one(lua, row.questions.get(n - 1).map(|&id| u.dialog_text(id))),
        }
    }),
    ("GetResults", |lua, args| {
        let Some(results) = with_survey(args.get(0), |s| s.results.get()) else { return Ok(MultiValue::new()) };
        match index(lua, &args) {
            None => one(lua, Some(lua.create_sequence_from(results)?)),
            Some(n) => one(lua, results.get(n - 1).copied()),
        }
    }),
    ("GetComment", |lua, args| {
        let comment = with_survey(args.get(0), |s| s.comment.borrow().clone());
        one(lua, comment.map(|c| lua.create_string(c)).transpose()?)
    }),
    ("SetResults", |lua, args| set_results(lua, &args).map(|()| MultiValue::new())),
    ("SetComment", |lua, args| {
        let text = args.get(1).cloned().map(|v| lua.coerce_string(v)).transpose()?.flatten();
        let mut bytes = text.map(|t| t.as_bytes().to_vec()).unwrap_or_default();
        bytes.truncate(COMMENT_BYTES);
        // It is read back as a C string.
        bytes.truncate(bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len()));
        with_survey(args.get(0), |s| s.comment.replace(bytes));
        Ok(MultiValue::new())
    }),
    ("SendResult", |lua, args| {
        let sent = units(lua).and_then(|u| with_survey(args.get(0), |s| u.send_survey(s)));
        one(lua, Some(sent.unwrap_or(false)))
    }),
    // True for any survey, queued or not.
    ("Cancel", |lua, args| {
        let survey = first(&args);
        if let (Some(s), Some(u)) = (survey, units(lua)) {
            u.drop_survey(s);
        }
        one(lua, Some(survey.is_some()))
    }),
];

fn pending(lua: &Lua) -> Vec<LuaCustomerSurvey> {
    let pending = units(lua).map(|u| u.surveys.borrow().pending.clone()).unwrap_or_default();
    pending.into_iter().map(LuaCustomerSurvey::from).collect()
}

/// `CustomerSurveyLib.GetPending` (`FUN_14073db00`).
fn get_pending(lua: &Lua, n: Option<i64>) -> mlua::Result<MultiValue> {
    let list = pending(lua);
    match n.filter(|&n| n > 0) {
        None => one(lua, Some(lua.create_sequence_from(list)?)),
        Some(n) => one(lua, usize::try_from(n - 1).ok().and_then(|i| list.get(i).cloned())),
    }
}

/// `CustomerSurveyLib`. Its constants come from the catalogue.
#[derive(Default)]
pub struct CustomerSurveyLib;

impl ApiModule for CustomerSurveyLib {
    fn name(&self) -> &'static str {
        "CustomerSurveyLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        crate::catalog::set_library_constants(lua, &t, "CustomerSurveyLib")?;
        t.set("GetPending", lua.create_function(|lua, n: Option<i64>| get_pending(lua, n))?)?;
        t.set("GetPendingCount", lua.create_function(|lua, ()| Ok(pending(lua).len()))?)?;
        Ok(t)
    }
}

/// `CustomerSurveyTypeLib`: the `Game.CustomerSurvey` functions as a table.
#[derive(Default)]
pub struct CustomerSurveyTypeLib;

impl ApiModule for CustomerSurveyTypeLib {
    fn name(&self) -> &'static str {
        "CustomerSurveyTypeLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        for &(name, f) in METHODS {
            t.set(name, lua.create_function(move |lua, args: MultiValue| f(lua, args))?)?;
        }
        t.set("__eq", lua.create_function(|_, (a, b): (Value, Value)| Ok(equal(&a, &b)))?)?;
        t.set("__index", t.clone())?;
        Ok(t)
    }
}
