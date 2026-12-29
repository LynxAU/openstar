//! The slash commands that ask the server something of the players: `/who` and `/played`.
//!
//! ## /who
//!
//! `/who <words>` (`FUN_140409b60`, `LocalizedText` 0x50e7e) sends 0x0959 WhoRequest with a filter per word
//! (`FUN_140647c90`), at most once in 5000 ms (`world + 0x7bd0`). Words end at blanks; one in `"` can have blanks,
//! and a `\` takes the character after it as it is. One that starts with a number other than 0 is a level, or with a
//! `-` in it the levels from the first number to the second, if that is higher. One of the table `0x140b29ff0`
//! (`level`, `race`, `path`, `class`, `zone`, `guild`, `player`, `faction`) says what the next word is a filter of.
//! `or` (0x54ea6) starts another set of filters, and any other word is looked for in everything, with the race, path,
//! class and zone of that name. 0x095A WhoResponse (`FUN_14042e720`) fires `WhoResponse(tResults, eWhoResult,
//! strSearch)`, a table per player whose path and zone have names: `strName`, `nLevel`, `eRaceId`, `eClassId`,
//! `ePlayerPathType`, `eFactionId`, `idWorldZone`, `strRace`, `strClass` (the female ones for gender 1),
//! `strFaction`, `strPath`, `strZone` (the topmost named zone above the player's, else that one) and `strSubZone`
//! (the player's zone, "" when it is the same). `strSearch` is what was asked for.
//!
//! **PROVISIONAL**: how the words of the table are read (`FUN_140647740`): one whose next word is missing or names
//! nothing is looked for itself, as its answer 0x80070057 has `FUN_140647c90` do; a zone is matched by its whole name
//! (`FUN_140647340`), which gives the free text's second zone too, left 0 here; a second request inside the 5000 ms
//! is dropped; the keys come from Carbine's documentation (`UI/LuaDocData/data.xml`) and the stock addon,
//! `eFactionId` and `strFaction` from `spec/protocol/_STRUCTS.md`; an empty `strSubZone` is taken as "".
//!
//! ## /played
//!
//! `/played` (`FUN_14063d010`, text 0x6a9de) sends 0x0693. 0x0694 PlayedTimeResponse (`FUN_140409ff0`) fires
//! `PlayedTime(strCreated, strTotal, strLevel, strSession, strCreationDate, nTotal, nLevel, nSession)`: the texts 0x6aa15 (the
//! player's name and the date), 0x6a9ef and 0x6aa12 (days, hours, minutes, seconds) and 0x6acbd (hours, minutes, seconds).
//! The date is the short one of the client's locale and the time after a blank (`FUN_14034bfc0`: `GetDateFormatW` and
//! `GetTimeFormatW` without a format), in the host's time zone as it is now (`FileTimeToLocalFileTime`).

use std::collections::HashMap;

use openstar_wire::{
    AnyMessage, PlayedTimeRequest, PlayedTimeResponse, WString, WhoFilter, WhoFilterBody, WhoFilterFreeText, WhoFilterId14,
    WhoFilterLevelRange, WhoFilterPath, WhoFilterString, WhoFilterZone, WhoRequest, WhoResponse, WhoResponseEntry,
};

use crate::chat_text::fold;
use crate::player_info::ClassNames;
use crate::ui_event::EventArg;
use crate::unit::{ClientRequest, Units};
use crate::wall_clock::{civil_from_filetime, WallClock};
use crate::weasel::{self, Arg};

/// The commands' names.
pub(crate) const WHO_COMMAND: u32 = 0x50e7e;
pub(crate) const PLAYED_COMMAND: u32 = 0x6a9de;
/// The word between two sets of filters.
const OR: u32 = 0x54ea6;
/// The words that say what the next one is (`0x140b29ff0`): each `LocalizedText` id with the filter's type.
const KEYWORDS: [(u32, u32); 8] = [
    (0x5b86d, KEY_LEVEL),
    (0x5b86c, KEY_RACE),
    (0x5b86b, KEY_PATH),
    (0x5b86a, KEY_CLASS),
    (0x5b869, KEY_ZONE),
    (0x5b868, KEY_GUILD),
    (0x5b867, KEY_PLAYER),
    (0xbbf5f, KEY_FACTION),
];
const KEY_LEVEL: u32 = 0;
const KEY_RACE: u32 = 1;
const KEY_PATH: u32 = 2;
const KEY_CLASS: u32 = 3;
const KEY_ZONE: u32 = 4;
const KEY_GUILD: u32 = 5;
const KEY_PLAYER: u32 = 6;
const KEY_FACTION: u32 = 8;
/// The factions' names (`0x140b6fc80`): the Dominion's and the Exiles' `Faction2.tbl` id with its text.
const FACTIONS: [(u16, u32); 2] = [(166, 0x20dbc), (167, 0x72132)];
/// Between two requests.
const WHO_COOLDOWN_MS: u32 = 5000;
/// The paths' names, `PlayerPathLib.PlayerPathType` 0 to 3.
const PATHS: [u32; 4] = [0x1b150, 0x1b151, 0x1b152, 0x1b153];
/// No path (`WhoFilterFreeText.path_id`).
const NO_PATH: u8 = 4;
/// 0x0694's texts.
const CREATED: u32 = 0x6aa15;
const TOTAL: u32 = 0x6a9ef;
const LEVEL: u32 = 0x6aa12;
const SESSION: u32 = 0x6acbd;
/// 100 ns ticks in a quarter of an hour, which the time zones are whole ones of.
const QUARTER: i64 = 15 * 60 * 10_000_000;

/// The last search.
#[derive(Debug, Default)]
pub(crate) struct WhoSearch {
    /// The chat manager's `+0x108`.
    text: String,
    /// The clock of it.
    asked: Option<u32>,
}

/// The number a text starts with, 0 without one (`FUN_14018e820`).
fn leading_number(s: &str) -> u32 {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    s[..end].parse().unwrap_or(0)
}

/// A level or `from-to`, `None` for a word that starts with no number, or with 0.
fn level_range(word: &str) -> Option<WhoFilterBody> {
    let min_level = Some(leading_number(word)).filter(|&n| n != 0)?;
    let max = word.split_once('-').map_or(0, |(_, to)| leading_number(to)).max(min_level);
    Some(WhoFilterBody::Level(WhoFilterLevelRange { min_level, max_level_exclusive: max.saturating_add(1) }))
}

/// `FUN_14018f570`: the words of a line, cut at blanks outside of `"`, a `\` taking the next character as it is.
pub(crate) fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut word, mut quoted) = (None::<String>, false);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' => word.get_or_insert_default().extend(chars.next()),
            ' ' | '\t' | '\r' | '\n' if !quoted => out.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    out.retain(|w| !w.is_empty());
    out
}

/// What to add to a UTC `FILETIME` for the host's local time, as far as the two clocks tell.
fn local_offset(clock: &dyn WallClock) -> i64 {
    let (now, local) = (clock.utc_now() as i64, clock.local_now());
    let same = |quarters: &i64| {
        civil_from_filetime((now + quarters * QUARTER) as u64)
            .is_some_and(|t| (t.day, t.hour, t.minute) == (local.day, local.hour, local.minute))
    };
    (-56..=56).find(same).unwrap_or(0) * QUARTER
}

impl Units {
    /// `/who` with the rest of its line.
    pub(crate) fn who(&self, text: &str) {
        let now = self.clock();
        {
            let mut who = self.who_search.borrow_mut();
            if who.asked.is_some_and(|at| now.wrapping_sub(at) < WHO_COOLDOWN_MS) {
                return;
            }
            *who = WhoSearch { text: text.to_string(), asked: Some(now) };
        }
        let or = self.chat_text(OR);
        let mut request = WhoRequest::default();
        let words = words(text);
        let mut rest = words.iter().map(String::as_str).peekable();
        while let Some(word) = rest.next() {
            if !or.is_empty() && fold(word) == fold(&or) {
                request.or_split_indices.push(request.filters.len() as u32);
                continue;
            }
            let key = KEYWORDS.iter().find(|(id, _)| self.is_text(*id, word)).map(|(_, key)| *key);
            let filter = key.and_then(|key| self.who_filter(key, rest.peek()?));
            if filter.is_some() {
                rest.next();
            }
            let body = filter.or_else(|| level_range(word)).unwrap_or_else(|| self.who_word(word));
            request.filters.push(WhoFilter { body });
        }
        self.push_request(ClientRequest::Who(request));
    }

    /// Whether `word` is the text `id`, compared without case.
    fn is_text(&self, id: u32, word: &str) -> bool {
        let text = self.chat_text(id);
        !text.is_empty() && fold(&text) == fold(word)
    }

    /// The row of a class or race of that name (`FUN_140647190`, `FUN_140647580`).
    fn row_named(&self, rows: &HashMap<u32, ClassNames>, word: &str) -> Option<u16> {
        let named = |n: &ClassNames| self.is_text(n.name, word) || self.is_text(n.female, word);
        rows.iter().filter(|(_, n)| named(n)).map(|(id, _)| *id as u16).min()
    }

    /// `FUN_1406474c0`.
    fn path_named(&self, word: &str) -> Option<u8> {
        PATHS.iter().position(|&p| self.is_text(p, word)).map(|p| p as u8)
    }

    /// `FUN_140647340`.
    fn zone_named(&self, word: &str) -> Option<u16> {
        let named = self.world_zones.iter().filter(|(_, z)| !z.name.is_empty() && fold(&z.name) == fold(word));
        named.map(|(id, _)| *id as u16).min()
    }

    /// The filter of a keyword and the word after it, `None` when that word names nothing.
    fn who_filter(&self, key: u32, word: &str) -> Option<WhoFilterBody> {
        let id = |id: u16| WhoFilterId14 { id };
        Some(match key {
            KEY_LEVEL => level_range(word)?,
            KEY_RACE => WhoFilterBody::Race(id(self.row_named(&self.race_names, word)?)),
            KEY_PATH => WhoFilterBody::Path(WhoFilterPath { path_id: self.path_named(word)? }),
            KEY_CLASS => WhoFilterBody::Class(id(self.row_named(&self.class_names, word)?)),
            KEY_ZONE => WhoFilterBody::Zone(WhoFilterZone { world_zone_id: self.zone_named(word)? }),
            KEY_GUILD => WhoFilterBody::Guild(WhoFilterString { pattern: word.into() }),
            KEY_PLAYER => WhoFilterBody::Player(WhoFilterString { pattern: word.into() }),
            KEY_FACTION => WhoFilterBody::Faction(id(FACTIONS.iter().find(|(_, text)| self.is_text(*text, word))?.0)),
            _ => return None,
        })
    }

    /// A word looked for in everything.
    fn who_word(&self, word: &str) -> WhoFilterBody {
        WhoFilterBody::FreeText(WhoFilterFreeText {
            text: WString::from(word),
            race_id: self.row_named(&self.race_names, word).unwrap_or(0),
            path_id: self.path_named(word).unwrap_or(NO_PATH),
            class_id: self.row_named(&self.class_names, word).unwrap_or(0),
            world_zone_id: self.zone_named(word).unwrap_or(0),
            world_zone_alt_id: 0,
        })
    }

    /// `/played`.
    pub(crate) fn played(&self) {
        self.push_request(ClientRequest::PlayedTime(PlayedTimeRequest {}));
    }

    /// Applies `msg` if it is 0x095A or 0x0694; returns whether it was.
    pub(crate) fn apply_who(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::WhoResponse(m) => self.who_response(m),
            AnyMessage::PlayedTimeResponse(m) => self.played_time(m),
            _ => return false,
        }
        true
    }

    fn who_response(&self, m: &WhoResponse) {
        let found = m.results.iter().filter_map(|e| self.who_result(e)).collect();
        let search = self.who_search.borrow().text.clone();
        self.fire("WhoResponse", vec![EventArg::List(found), EventArg::Int(m.result.into()), EventArg::Str(search)]);
    }

    fn who_result(&self, e: &WhoResponseEntry) -> Option<EventArg> {
        let path = self.chat_text(*PATHS.get(usize::from(e.path_id))?);
        let zone_id = u32::from(e.world_zone_id);
        let own = self.world_zones.get(&zone_id)?;
        // The last name on the way up.
        let mut top = &own.name;
        let mut row = self.world_zones.get(&own.parent);
        for _ in 0..self.world_zones.len() {
            let Some(r) = row else { break };
            if !r.name.is_empty() {
                top = &r.name;
            }
            row = self.world_zones.get(&r.parent);
        }
        let named = |names: Option<&ClassNames>| {
            EventArg::Str(names.map(|n| self.chat_text(if e.gender == 1 { n.female } else { n.name })).unwrap_or_default())
        };
        let faction = self.quest_data.factions.get(&u32::from(e.faction_id)).map(|f| f.name.clone()).unwrap_or_default();
        let below = if *top == own.name { String::new() } else { own.name.clone() };
        Some(EventArg::Table(vec![
            ("strName", EventArg::Str(e.name.to_string_lossy())),
            ("nLevel", EventArg::Int(e.level.into())),
            ("eRaceId", EventArg::Int(e.race_id.into())),
            ("eClassId", EventArg::Int(e.class_id.into())),
            ("ePlayerPathType", EventArg::Int(e.path_id.into())),
            ("eFactionId", EventArg::Int(e.faction_id.into())),
            ("idWorldZone", EventArg::Int(zone_id.into())),
            ("strRace", named(self.race_names.get(&e.race_id.into()))),
            ("strClass", named(self.class_names.get(&e.class_id.into()))),
            ("strFaction", EventArg::Str(faction)),
            ("strPath", EventArg::Str(path)),
            ("strZone", EventArg::Str(top.clone())),
            ("strSubZone", EventArg::Str(below)),
        ]))
    }

    fn played_time(&self, m: &PlayedTimeResponse) {
        let clock = self.wall_clock.borrow().clone();
        let offset = clock.as_ref().map_or(0, |c| local_offset(&**c));
        let Some(at) = civil_from_filetime(m.creation_filetime.wrapping_add_signed(offset)) else { return };
        let (day, time) = clock.map_or((None, None), |c| (c.format_date(&at), c.format_time(&at)));
        let day = day.unwrap_or_else(|| format!("{}/{}/{}", at.month, at.day, at.year));
        let time = time.unwrap_or_else(|| format!("{}:{:02}:{:02}", at.hour, at.minute, at.second));
        let date = format!("{day} {time}");
        let text = |id: u32, args: &[Arg]| EventArg::Str(weasel::format(&self.chat_text(id), args, None));
        let numbers = |parts: &[u32]| parts.iter().map(|&n| Arg::number(n.into())).collect::<Vec<_>>();
        let days = |s: u32| numbers(&[s / 86_400, s % 86_400 / 3600, s % 3600 / 60, s % 60]);
        let literal = |s: &str| Arg { literal: true, ..Arg::text(s) };
        let s = m.session_seconds;
        let args = vec![
            text(CREATED, &[literal(&self.player_name()), literal(&date)]),
            text(TOTAL, &days(m.total_seconds)),
            text(LEVEL, &days(m.level_seconds)),
            text(SESSION, &numbers(&[s / 3600, s % 3600 / 60, s % 60])),
            EventArg::Str(date),
            EventArg::Int(m.total_seconds.into()),
            EventArg::Int(m.level_seconds.into()),
            EventArg::Int(s.into()),
        ];
        self.fire("PlayedTime", args);
    }
}
