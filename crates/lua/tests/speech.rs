//! What units say and the server shows: 0x0753, 0x075C and the speech bubbles, the story panels (0x075A, 0x075B), the
//! countdown (0x0100) and the failure text of a prerequisite (0x0642).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::chat::ChatChannelRow;
use openstar_lua::communicator::CommunicatorData;
use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{
    AnyMessage, CountdownTimer, LocalizedMessage, PrerequisiteFailure, StoryPanelById, StoryPanelDialogHide, StoryPanelText,
    UnitSay, UnitYell,
};
use openstar_lua::prerequisite::PrerequisiteRow;
use openstar_lua::speech::{SpeechTables, StoryPanelRow};
use openstar_lua::{EventArg, SoundRequest, UnitState, Units};

fn text(id: u32) -> Option<String> {
    let s = match id {
        1 => "Hello there",
        2 => "Line one\r\nLine two\n\nLine three",
        3 => "You cannot: %s",
        _ => return None,
    };
    Some(s.to_string())
}

fn units() -> Rc<Units> {
    let channels = [8, 20, 21, 23].map(|id| ChatChannelRow { id, flags: 0x8, name: format!("c{id}"), ..Default::default() });
    let tables = SpeechTables {
        story_panels: HashMap::from([(
            77,
            StoryPanelRow { text_id: 1, sound_event: 0, window_type: 6, duration_ms: 5000, style: 2 },
        )]),
        prerequisite_errors: HashMap::from([(4, "of the type".to_string())]),
    };
    let units = Units::new(Formulas::from_rows([]))
        .with_communicator(CommunicatorData::default().with_text(Arc::new(text)))
        .with_chat_text_opt(Some(Arc::new(text)))
        .with_chat_channels(channels.to_vec())
        .with_prerequisites(HashMap::from([(9, PrerequisiteRow::default()), (10, PrerequisiteRow::default())]))
        .with_prerequisite_failure_texts(HashMap::from([(9, "too small".to_string())]))
        .with_speech_tables(tables);
    units.insert(50, UnitState { name: "Bob".into(), ..Default::default() });
    Rc::new(units)
}

fn message(text_id: u32) -> LocalizedMessage {
    LocalizedMessage { text_id, ..Default::default() }
}

/// The queued events: each name with its plain arguments, a chat line's by its channel, sender and text.
fn events(units: &Units) -> Vec<String> {
    fn show(a: &EventArg) -> String {
        match a {
            EventArg::Int(i) => i.to_string(),
            EventArg::Float(f) => format!("{f:.1}"),
            EventArg::Bool(b) => b.to_string(),
            EventArg::Str(s) => s.clone(),
            EventArg::Unit(u) => format!("unit{u}"),
            EventArg::ChatChannel(kind, _) => format!("channel{kind}"),
            EventArg::List(l) => l.iter().map(show).collect::<Vec<_>>().join("|"),
            EventArg::Table(_) => {
                let segment = match a.get("arMessageSegments") {
                    Some(EventArg::List(l)) => l[0].get("strText").map(show).unwrap_or_default(),
                    _ => String::new(),
                };
                format!("{}: {segment}", a.get("strSender").map(show).unwrap_or_default())
            }
            _ => "?".into(),
        }
    }
    let queued = units.drain_ui_events();
    queued.iter().map(|e| format!("{} {}", e.name, e.args.iter().map(show).collect::<Vec<_>>().join(","))).collect()
}

#[test]
fn a_unit_says_its_line_under_a_bubble() {
    // The bubbles are not drawn, so nothing tells the addons of one: Nameplates would hide the unit's name for it.
    let units = units();
    units.set_clock(1000);
    let say = |unit_id, as_emote, bubble_only| {
        AnyMessage::UnitSay(UnitSay { message: message(1), unit_id, as_emote, bubble_only, bubble_range: 0.0 })
    };
    assert!(units.apply(&say(50, false, false)));
    assert_eq!(events(&units), ["ChatMessage channel20,Bob: Hello there"]);
    assert_eq!(units.text_bubble(50), Some(("Hello there".to_string(), 0.0)));
    assert!(!units.has_text_bubble(50));
    // Eleven characters: 5000 ms and the two fades.
    units.set_clock(6999);
    assert!(units.text_bubble(50).is_some());
    units.set_clock(7000);
    assert_eq!(units.text_bubble(50), None);
    assert_eq!(events(&units), Vec::<String>::new());

    units.apply(&say(50, false, true));
    assert_eq!(events(&units), Vec::<String>::new());
    assert!(units.text_bubble(50).is_some());
    units.apply(&say(50, true, false));
    assert_eq!(events(&units), ["ChatMessage channel8,Bob: Hello there"]);
    // A unit the client does not have says nothing.
    units.apply(&say(51, false, false));
    assert_eq!(events(&units), Vec::<String>::new());
}

#[test]
fn a_yell_from_out_of_sight_has_no_bubble() {
    let units = units();
    let yell = |unit_id| AnyMessage::UnitYell(UnitYell { message: message(1), unit_id, creature_id: 0, bubble_range: 30.0 });
    units.apply(&yell(50));
    assert_eq!(events(&units), ["ChatMessage channel21,Bob: Hello there"]);
    assert_eq!(units.text_bubble(50), Some(("Hello there".to_string(), 30.0)));
    units.apply(&yell(99));
    assert_eq!(events(&units), ["ChatMessage channel21,: Hello there"]);
    assert_eq!(units.text_bubble(99), None);
}

#[test]
fn story_panels_show_their_lines_and_go_to_the_datachron() {
    let units = units();
    let panel = |duration_ms| {
        AnyMessage::StoryPanelText(StoryPanelText {
            message: message(2),
            sound_event_id: 60383,
            window_type: 8,
            duration_ms,
            style: 1,
        })
    };
    units.apply(&panel(2500));
    let shown = events(&units);
    assert_eq!(shown[0], "StoryPanelDialog_Show 8,Line one|Line two|Line three,2.5,1");
    assert!(shown[1].starts_with("ChatMessage channel23,: Line one"));
    assert_eq!(units.drain_context_sounds(), [SoundRequest::Event(60383)]);
    // Without a time only the sound is left.
    units.apply(&panel(0));
    assert_eq!(events(&units), Vec::<String>::new());
    assert_eq!(units.drain_context_sounds().len(), 1);
    // A table's panel, and one there is no row for.
    units.apply(&AnyMessage::StoryPanelById(StoryPanelById { message: message(77) }));
    units.apply(&AnyMessage::StoryPanelById(StoryPanelById { message: message(78) }));
    assert_eq!(events(&units)[0], "StoryPanelDialog_Show 6,Hello there,5.0,2");
    units.apply(&AnyMessage::StoryPanelDialogHide(StoryPanelDialogHide {}));
    assert_eq!(events(&units), ["StoryPanelDialog_Hide "]);
}

#[test]
fn the_countdown_ticks_each_second() {
    let units = units();
    units.set_clock(500);
    let timer = |active| AnyMessage::CountdownTimer(CountdownTimer { active, reason_or_value: 0 });
    units.apply(&timer(true));
    assert_eq!(events(&units), ["CountdownTick 10"]);
    units.set_clock(1499);
    assert_eq!(events(&units), Vec::<String>::new());
    units.set_clock(3600);
    assert_eq!(events(&units), ["CountdownTick 9", "CountdownTick 8", "CountdownTick 7"]);
    units.set_clock(60_000);
    assert_eq!(events(&units).last().unwrap(), "CountdownTick 0");
    units.apply(&timer(true));
    units.apply(&timer(false));
    assert_eq!(events(&units), ["CountdownTick 10"]);
    units.set_clock(70_000);
    assert_eq!(events(&units), Vec::<String>::new());
}

#[test]
fn a_failed_prerequisite_says_why() {
    let units = units();
    let failed = |prerequisite_id, wrapper_text_id| {
        AnyMessage::PrerequisiteFailure(PrerequisiteFailure { prerequisite_id, prerequisite_type_id: 4, wrapper_text_id })
    };
    units.apply(&failed(9, 0));
    units.apply(&failed(9, 3));
    units.apply(&failed(10, 0));
    units.apply(&failed(11, 0));
    assert_eq!(
        events(&units),
        ["PrereqFailureMessage too small", "PrereqFailureMessage You cannot: too small", "PrereqFailureMessage of the type"]
    );
}
