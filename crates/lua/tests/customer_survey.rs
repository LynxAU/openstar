//! `CustomerSurveyLib` and `Game.CustomerSurvey` over the pending surveys 0x033E queues (`FUN_1404b40b0`).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{AnyMessage, CustomerSurveyRequest};
use openstar_lua::customer_survey::SurveyRow;
use openstar_lua::dialog::DialogData;
use openstar_lua::quest_log::{QuestData, QuestText};
use openstar_lua::{ClientRequest, CustomerSurveyLib, CustomerSurveyTypeLib, LuaRuntime, Units};

fn rows() -> HashMap<u32, SurveyRow> {
    HashMap::from([(9, SurveyRow { kind: 3, ..SurveyRow::default() })])
}

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let units = Rc::new(Units::new(Formulas::from_rows([])).with_customer_surveys(rows()));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(CustomerSurveyLib).unwrap();
    rt.register(CustomerSurveyTypeLib).unwrap();
    rt.eval("t", "CustomerSurveyLib = require 'CustomerSurveyLib' CustomerSurvey = require 'CustomerSurveyTypeLib'")
        .unwrap();
    (rt, units)
}

fn request(units: &Units, survey_id: u16, object_id: u32) {
    assert!(units.apply(&AnyMessage::CustomerSurveyRequest(CustomerSurveyRequest { survey_id, object_id })));
}

fn eval(rt: &LuaRuntime, code: &str) -> String {
    format!("{:?}", rt.eval("t", code).unwrap())
}

#[test]
fn requests_queue_once_and_fire_the_count() {
    let (rt, units) = runtime();
    rt.eval("t", "Counts = {} Obj = {} function Obj:On(n) Counts[#Counts + 1] = n end \
                  Apollo.RegisterEventHandler('NewCustomerSurveyRequest', 'On', Obj)")
        .unwrap();
    assert_eq!(eval(&rt, "return CustomerSurveyLib.GetPendingCount(), #CustomerSurveyLib.GetPending()"),
        "MultiValue([Integer(0), Integer(0)])");

    request(&units, 9, 1234);
    request(&units, 2, 55);
    request(&units, 9, 1234); // already queued
    rt.fire_unit_events();
    // The event fires for the repeat too.
    assert_eq!(eval(&rt, "return table.concat(Counts, ' ')"), r#"MultiValue([String("1 2 2")])"#);
    assert_eq!(eval(&rt, "return CustomerSurveyLib.GetPendingCount()"), "MultiValue([Integer(2)])");

    let s = eval(&rt, "local s = CustomerSurveyLib.GetPending(1) \
        return s:GetSurveyId(), s:GetObjectId(), s:GetSurveyType(), CustomerSurvey.isCustomerSurvey(s)");
    assert_eq!(s, "MultiValue([Integer(9), Integer(1234), Integer(3), Boolean(true)])");
    // Survey 2 has no CustomerSurvey.tbl row: no type.
    assert_eq!(eval(&rt, "return select('#', CustomerSurveyLib.GetPending(2):GetSurveyType())"), "MultiValue([Integer(0)])");
    assert_eq!(eval(&rt, "return select('#', CustomerSurveyLib.GetPending(3))"), "MultiValue([Integer(0)])");
    assert_eq!(eval(&rt, "local t = CustomerSurveyLib.GetPending(0) return #t, t[2]:GetSurveyId()"),
        "MultiValue([Integer(2), Integer(2)])");
}

#[test]
fn the_oldest_is_dropped_at_fifty() {
    let (rt, units) = runtime();
    for i in 0..51 {
        request(&units, 1, i);
    }
    assert_eq!(eval(&rt, "return CustomerSurveyLib.GetPendingCount(), CustomerSurveyLib.GetPending(1):GetObjectId()"),
        "MultiValue([Integer(50), Integer(1)])");
}

#[test]
fn surveys_compare_by_both_ids() {
    let (rt, units) = runtime();
    request(&units, 9, 1);
    request(&units, 9, 2);
    assert_eq!(
        eval(&rt, "local a, b = CustomerSurveyLib.GetPending(1), CustomerSurveyLib.GetPending(2) \
            return a == CustomerSurveyLib.GetPending(1), a == b, CustomerSurvey.isCustomerSurvey({}), \
            select('#', CustomerSurvey.GetSurveyId({}))"),
        "MultiValue([Boolean(true), Boolean(false), Boolean(false), Integer(0)])"
    );
}

#[test]
fn a_survey_is_read_answered_and_sent() {
    let texts = |id: u32| {
        let text = match id {
            10 => "Was it fun?",
            12 => "Was it long?",
            0x7448d => "Quest: $1n",
            0x74493 => "Level: $1c",
            0x74492 => "Survey",
            _ => return None,
        };
        Some(text.to_owned())
    };
    let row = |kind, questions| SurveyRow { kind, title: 0, questions };
    let rows = HashMap::from([(1, row(1, [10, 11, 12])), (7, row(0, [10, 0, 0])), (11, row(0, [0; 3]))]);
    let mut quests = QuestData::default();
    quests.texts.insert(3000, QuestText { title: "The Long Way".into(), ..QuestText::default() });
    let units = Rc::new(
        Units::new(Formulas::from_rows([]))
            .with_customer_surveys(rows)
            .with_dialog_data(DialogData { text: Some(Arc::new(texts)), ..DialogData::default() })
            .with_quest_data(quests),
    );
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(CustomerSurveyLib).unwrap();
    rt.eval("t", "L = require 'CustomerSurveyLib'").unwrap();
    for (survey, object) in [(1, 3000), (7, 25), (11, 0), (2, 0)] {
        request(&units, survey, object);
    }
    rt.eval("t", "Q, Up, Any, None = unpack(L.GetPending())").unwrap();
    assert_eq!(eval(&rt, "return Q:GetTitle(), Up:GetTitle(), Any:GetTitle(), select('#', None:GetTitle())"),
        r#"MultiValue([String("Quest: The Long Way"), String("Level: 25"), String("Survey"), Integer(0)])"#);
    // The second question has no text.
    assert_eq!(eval(&rt, "local q = Q:GetQuestions() return #q, q[2], Q:GetQuestions(1), select('#', Q:GetQuestions(4))"),
        r#"MultiValue([Integer(2), String("Was it long?"), String("Was it fun?"), Integer(0)])"#);

    rt.eval("t", "Q:SetResults({ 4, '5', 'x' }) Q:SetResults(4, 2) Q:SetComment('Nice')").unwrap();
    assert_eq!(eval(&rt, "return table.concat(Q:GetResults(), ' '), Q:GetResults(2), select('#', Q:GetResults(5)), Q:GetComment()"),
        r#"MultiValue([String("4 5 0 2"), Integer(5), Integer(0), String("Nice")])"#);
    // The answers are the object's: another of the same entry has none.
    assert_eq!(eval(&rt, "return L.GetPending(1):GetComment(), L.GetPending(1):GetResults(1)"),
        r#"MultiValue([String(""), Integer(0)])"#);

    // Whether it is still pending is not asked.
    assert_eq!(eval(&rt, "return Q:SendResult(), Q:SendResult(), L.GetPendingCount()"),
        "MultiValue([Boolean(true), Boolean(true), Integer(3)])");
    match units.drain_requests().as_slice() {
        [ClientRequest::CustomerSurveySendResult(m), ClientRequest::CustomerSurveySendResult(_)] => {
            assert_eq!((m.survey_type, m.survey_id, m.ratings), (1, 3000, [4, 5, 0, 2]));
            assert_eq!(m.comment.to_string_lossy(), "Nice");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(eval(&rt, "return Up:Cancel(), L.GetPendingCount(), L.GetPending(1) == Any"),
        "MultiValue([Boolean(true), Integer(2), Boolean(true)])");
    assert!(units.drain_requests().is_empty());
}
