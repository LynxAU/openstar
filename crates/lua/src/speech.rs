//! What units say and what the server shows on the screen: speech bubbles, the story panels, the countdown and the failure
//! text of a prerequisite.
//!
//! ## Speech
//!
//! - 0x0753 UnitSay (`FUN_140641bd0`), for a unit the client has: with `as_emote` the text goes on the Emote channel (8) in the
//!   unit's name; else the unit gets a bubble, and with `bubble_only` clear the text goes on NPCSay (20) too (`FUN_1403e0020`).
//! - 0x075C UnitYell (`FUN_140641d80`): the same on NPCYell (21) with a bubble; a unit the client does not have yells in the
//!   name of `creature_id`, without one.
//! - Both speak the voice of the text (`FUN_140472ed0`: the message's `text_id`, else its `text_line_id`).
//!
//! ## Bubbles
//!
//! A unit keeps its bubbles in a list (`unit + 0x1828`). `FUN_140475ef0(unit, text, immediate, range)` empties it first when
//! `immediate` is set, puts the bubble at its end and fires `UnitTextBubbleCreate(unit, strText, bImmediate, fRange)`
//! (`"USbf"`). The last argument is how far the bubble is seen from (0 or less: the setting `DAT_140c47550`, 50 m), as
//! Carbine's documentation has it, and not a time: `FUN_1404762c0`, the unit's frame update, times the first bubble of the list
//! by its text alone. It holds for 5000 ms at 20 characters and fewer up to 6000 ms at 120 and more, fades in and out for
//! 500 ms each, and then the next one starts; with the list empty `UnitTextBubblesDestroyed(unit)` fires.
//!
//! `Unit:AddTextBubble` (`FUN_140658ec0`) leaves the range to the setting: a document replaces the bubbles there are
//! (`FUN_1404760f0`, whose event has an empty text), a string goes to the end of the list. How long a document's bubble holds
//! goes by the document (`FUN_140474d20`, not read); here it is that of an empty text.
//!
//! The client draws the bubbles itself; no stock window does. `FUN_140474bc0` makes a bubble a document of its own, one line of
//! the text in the font of `world + 0x7b60` and a colour of the settings (`DAT_140c47680`), and the unit's model calls
//! `FUN_140476a20` each frame it shows its attachment point 25 (`TEXT`). That function, which has the frame, the size and the
//! place, is not read, so the bubbles are **not drawn yet**. The stock Nameplates hides a unit's nameplate for as long as its
//! bubble is up, and PathExplorerContent its range finder, so until they are drawn ([`BUBBLES_DRAWN`]) a bubble is kept and
//! timed ([`Units::text_bubble`]) but neither event fires and `HasTextBubble` is false: an NPC that talks keeps its name.
//! `unit.npcTextBubbleEnabled` and `unit.playerTextBubbleEnabled` are not asked, as where the client does is not read either.
//!
//! ## Story panels
//!
//! 0x075B StoryPanelText (`FUN_140642240`) and 0x075A StoryPanelById (`FUN_140642060`, the text, sound, window, time and style
//! of a `StoryPanel.tbl` row) format their message; an empty one shows nothing and makes no sound. With a time,
//! `StoryPanelDialog_Show(eWindowType, tLines, fSeconds, eStyle)` fires with the text's lines (`FUN_14042a360`: cut at `\r\n`,
//! `\r` and `\n`, empty ones left out) and the text goes on the Datachron channel (23); the sound plays either way. 0x0759
//! fires `StoryPanelDialog_Hide` (`spec/rules/encounter-alerts.md`).
//!
//! ## Countdown
//!
//! 0x0100 CountdownTimer (`FUN_1403c0fd0`) starts a countdown of `GameFormula` 183's `dataint0` (10000 ms) or ends the one
//! running. `CountdownTick(strMessage)` fires at the start (`FUN_1406077d0`) and each second after (`FUN_1406078a0`) until
//! nothing is left, the last time at the end. A tick is the text `+0x04`, or at the end `+0x08`; the constructor leaves both 0,
//! and without a text it is the number `FUN_140607990` prints (`"%d"`, `DAT_140b24364`). **PROVISIONAL**: that nothing sets the
//! two texts later (the message's handler is not read), and that the number is the seconds left.
//!
//! ## Prerequisites
//!
//! 0x0642 PrerequisiteFailure (`FUN_14049c1a0`) fires `PrereqFailureMessage(strMessage)` with the row's
//! `localizedTextIdFailure`, else the `PrerequisiteType.tbl` row's `localizedTextIdError`, put into the text `wrapper_text_id`
//! when the message has one (`FUN_14018efa0`: its `%s`); nothing without the `Prerequisite.tbl` row. An item used whose own
//! prerequisite fails fires it too (`FUN_1403998e0`, [`crate::bag_window`]).

use std::collections::{HashMap, VecDeque};

use openstar_wire::{AnyMessage, CountdownTimer, LocalizedMessage, PrerequisiteFailure, UnitSay, UnitYell};

use crate::chat::ChatLine;
use crate::sound::{SoundRequest, Speaker};
use crate::ui_event::EventArg;
use crate::unit::Units;

/// `ChatSystemLib.ChatChannel_*`.
const EMOTE: u32 = 8;
const NPC_SAY: u32 = 20;
const NPC_YELL: u32 = 21;
const DATACHRON: u32 = 23;
/// How long a bubble holds: from this many characters and ms to that many.
const HOLD: [(f32, f32); 2] = [(20.0, 5000.0), (120.0, 6000.0)];
/// A bubble's fade in, and its fade out.
const FADE_MS: u32 = 500;
/// The `GameFormula` row of the countdown's length, and the length without it.
const COUNTDOWN_FORMULA: u32 = 183;
const COUNTDOWN_MS: u32 = 10_000;
/// Between two ticks of the countdown.
const TICK_MS: u32 = 1000;

/// A `StoryPanel.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StoryPanelRow {
    /// `localizedTextIdBody` (`+0x04`).
    pub text_id: u32,
    /// `soundEventId` (`+0x08`).
    pub sound_event: u32,
    /// `windowTypeId` (`+0x0c`).
    pub window_type: u32,
    /// `durationMS` (`+0x10`).
    pub duration_ms: u32,
    /// `storyPanelStyleEnum` (`+0x18`).
    pub style: u32,
}

/// The tables behind this, by `ID`.
#[derive(Debug, Clone, Default)]
pub struct SpeechTables {
    pub story_panels: HashMap<u32, StoryPanelRow>,
    /// `PrerequisiteType.localizedTextIdError`, as text.
    pub prerequisite_errors: HashMap<u32, String>,
}

/// Whether the speech bubbles are drawn, and so told of (module docs).
const BUBBLES_DRAWN: bool = false;

/// A speech bubble.
#[derive(Debug, Clone, PartialEq)]
struct Bubble {
    /// `+0x00`: the clock it started at.
    started: u32,
    /// `+0x04`: how far it is seen from, 0 for the setting's.
    range: f32,
    /// Its text (the client's document at `+0x20`), whose length is at `+0x08`.
    text: String,
}

impl Bubble {
    /// How long it is up.
    fn lasts(&self) -> u32 {
        let [(few, short), (many, long)] = HOLD;
        let t = ((self.text.encode_utf16().count() as f32 - few) / (many - few)).clamp(0.0, 1.0);
        (short + (long - short) * t) as u32 + 2 * FADE_MS
    }
}

/// The countdown (`world + 0x7078`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Countdown {
    /// `+0x58`: ms left.
    left: u32,
    /// The clock of the next tick.
    next: u32,
}

/// What of this runs on.
#[derive(Debug, Default)]
pub(crate) struct Speech {
    tables: SpeechTables,
    /// The units' bubbles, the first one showing.
    bubbles: HashMap<u32, VecDeque<Bubble>>,
    countdown: Option<Countdown>,
}

/// `FUN_14042a360`: the lines of a story panel's text.
fn lines(text: &str) -> Vec<EventArg> {
    text.split(['\r', '\n']).filter(|l| !l.is_empty()).map(|l| EventArg::Str(l.to_string())).collect()
}

impl Units {
    /// Sets the tables.
    pub fn with_speech_tables(self, tables: SpeechTables) -> Units {
        self.speech.borrow_mut().tables = tables;
        self
    }

    /// Applies `msg` if it is one of the messages above; returns whether it was.
    pub(crate) fn apply_speech(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::UnitSay(m) => self.unit_say(m),
            AnyMessage::UnitYell(m) => self.unit_yell(m),
            AnyMessage::StoryPanelText(m) => {
                let row = StoryPanelRow {
                    text_id: m.message.text_id,
                    sound_event: m.sound_event_id,
                    window_type: m.window_type,
                    duration_ms: m.duration_ms,
                    style: m.style,
                };
                self.story_panel(&row, &m.message);
            }
            AnyMessage::StoryPanelById(m) => {
                let row = self.speech.borrow().tables.story_panels.get(&m.message.text_id).copied();
                if let Some(row) = row {
                    self.story_panel(&row, &m.message);
                }
            }
            AnyMessage::StoryPanelDialogHide(_) => self.fire("StoryPanelDialog_Hide", Vec::new()),
            AnyMessage::CountdownTimer(m) => self.countdown(m),
            AnyMessage::PrerequisiteFailure(m) => self.prerequisite_failed(m),
            _ => return false,
        }
        true
    }

    fn unit_say(&self, m: &UnitSay) {
        let Some(name) = self.get(m.unit_id).map(|u| u.name.clone()) else { return };
        let text = self.localized_text(m.message.text_id, &m.message.args);
        if m.as_emote {
            self.unit_line(EMOTE, m.unit_id, name, &text);
        } else {
            if !m.bubble_only {
                self.unit_line(NPC_SAY, m.unit_id, name, &text);
            }
            self.add_text_bubble(m.unit_id, &text, true, m.bubble_range);
        }
        self.speak(Speaker::Unit(m.unit_id), self.message_voice(&m.message));
    }

    fn unit_yell(&self, m: &UnitYell) {
        let text = self.localized_text(m.message.text_id, &m.message.args);
        let voice = self.message_voice(&m.message);
        match self.get(m.unit_id).map(|u| u.name.clone()) {
            Some(name) => {
                self.unit_line(NPC_YELL, m.unit_id, name, &text);
                self.add_text_bubble(m.unit_id, &text, true, m.bubble_range);
                self.speak(Speaker::Unit(m.unit_id), voice);
            }
            None => {
                let name = self.creature_names.get(&m.creature_id).cloned().unwrap_or_default();
                self.unit_line(NPC_YELL, 0, name, &text);
                self.speak(Speaker::Communicator { spam: false }, voice);
            }
        }
    }

    /// The voice of a message's text.
    fn message_voice(&self, m: &LocalizedMessage) -> u32 {
        match self.text_vo(m.text_id) {
            0 => self.text_vo(m.text_line_id),
            voice => voice,
        }
    }

    /// `FUN_140003890` with a unit: its line on a channel. An empty one is not posted.
    fn unit_line(&self, kind: u32, unit: u32, sender: String, text: &str) {
        if !text.is_empty() {
            self.fire_chat_line(&ChatLine { kind, unit, sender, text: text.encode_utf16().collect(), ..ChatLine::default() });
        }
    }

    /// `FUN_140475ef0`.
    pub(crate) fn add_text_bubble(&self, unit: u32, text: &str, immediate: bool, range: f32) {
        {
            let mut speech = self.speech.borrow_mut();
            let list = speech.bubbles.entry(unit).or_default();
            if immediate {
                list.clear();
            }
            list.push_back(Bubble { started: self.clock(), range, text: text.to_string() });
        }
        if !BUBBLES_DRAWN {
            return;
        }
        self.fire(
            "UnitTextBubbleCreate",
            vec![self.unit_arg(unit), EventArg::Str(text.to_string()), EventArg::Bool(immediate), EventArg::Float(range.into())],
        );
    }

    /// Whether a speech bubble is up over the unit (`unit + 0x1828`, `Unit:HasTextBubble`): false while none are drawn.
    pub fn has_text_bubble(&self, unit: u32) -> bool {
        BUBBLES_DRAWN && self.speech.borrow().bubbles.contains_key(&unit)
    }

    /// The text of the bubble a unit is under, with how far it is seen from (0: the setting's 50 m).
    pub fn text_bubble(&self, unit: u32) -> Option<(String, f32)> {
        self.speech.borrow().bubbles.get(&unit)?.front().map(|b| (b.text.clone(), b.range))
    }

    /// The clock's step for the bubbles (`FUN_1404762c0`) and the countdown.
    pub(crate) fn speech_tick(&self) {
        let now = self.clock();
        let mut gone = Vec::new();
        self.speech.borrow_mut().bubbles.retain(|&unit, list| {
            if self.get(unit).is_none() {
                return false;
            }
            if list.front().is_some_and(|b| now.wrapping_sub(b.started) >= b.lasts()) {
                list.pop_front();
                if let Some(next) = list.front_mut() {
                    next.started = now;
                }
            }
            if list.is_empty() {
                gone.push(unit);
            }
            !list.is_empty()
        });
        if !BUBBLES_DRAWN {
            gone.clear();
        }
        gone.sort_unstable();
        for unit in gone {
            self.fire("UnitTextBubblesDestroyed", vec![EventArg::Unit(unit)]);
        }
        self.countdown_tick(now);
    }

    fn story_panel(&self, row: &StoryPanelRow, m: &LocalizedMessage) {
        let text = self.localized_text(row.text_id, &m.args);
        if text.is_empty() {
            return;
        }
        if row.duration_ms != 0 {
            self.fire(
                "StoryPanelDialog_Show",
                vec![
                    EventArg::Int(row.window_type.into()),
                    EventArg::List(lines(&text)),
                    EventArg::Float(f64::from(row.duration_ms as f32 * 0.001)),
                    EventArg::Int(row.style.into()),
                ],
            );
            self.system_line(DATACHRON, 0, text.encode_utf16().collect(), String::new());
        }
        if row.sound_event != 0 {
            self.context_sounds.borrow_mut().push(SoundRequest::Event(row.sound_event));
        }
    }

    fn countdown(&self, m: &CountdownTimer) {
        self.speech.borrow_mut().countdown = None;
        if m.active {
            let left = self.formulas().int(COUNTDOWN_FORMULA, 0, COUNTDOWN_MS);
            self.speech.borrow_mut().countdown = Some(Countdown { left, next: self.clock().wrapping_add(TICK_MS) });
            self.fire_countdown(left);
        }
    }

    /// `FUN_1406078a0` for each second that is over.
    fn countdown_tick(&self, now: u32) {
        loop {
            let left = {
                let mut speech = self.speech.borrow_mut();
                let Some(c) = speech.countdown.as_mut().filter(|c| now.wrapping_sub(c.next) as i32 >= 0) else { return };
                c.left = c.left.saturating_sub(TICK_MS);
                c.next = c.next.wrapping_add(TICK_MS);
                let left = c.left;
                if left == 0 {
                    speech.countdown = None;
                }
                left
            };
            self.fire_countdown(left);
        }
    }

    fn fire_countdown(&self, left: u32) {
        self.fire("CountdownTick", vec![EventArg::Str((left / TICK_MS).to_string())]);
    }

    fn prerequisite_failed(&self, m: &PrerequisiteFailure) {
        if !self.prerequisites.contains_key(&m.prerequisite_id) {
            return;
        }
        let mut text = self.prerequisite_failure_text(m.prerequisite_id).to_string();
        if text.is_empty() {
            let kind = u32::from(m.prerequisite_type_id);
            text = self.speech.borrow().tables.prerequisite_errors.get(&kind).cloned().unwrap_or_default();
        }
        let wrapper = self.chat_text(m.wrapper_text_id);
        if !wrapper.is_empty() {
            text = wrapper.replacen("%s", &text, 1);
        }
        self.fire("PrereqFailureMessage", vec![EventArg::Str(text)]);
    }
}
