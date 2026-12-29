//! The slash commands that ask the server something of the players: `/who` and `/played`.
//!
//! ## /who
//!
//! `/who <words>` (`FUN_140409b60`, `LocalizedText` 0x50e7e) sends 0x0959 WhoRequest with a filter per word
//! (`FUN_140647c90`), at most once in 5000 ms (`world + 0x7bd0`): a number or `from-to` is a level range, `or` (0x54ea6)
//! starts another set of filters, and any other word is looked for in everything, with the race, path, class and zone of that
//! name. 0x095A WhoResponse (`FUN_14042e720`) fires `WhoResponse(tResults, eWhoResult, strSearch)`, a table per player whose
//! path and zone have names: `strName`, `nLevel`, `eRaceId`, `eClassId`, `ePlayerPathType`, `eFactionId`, `idWorldZone`,
//! `strRace`, `strClass` (the female ones for gender 1), `strFaction`, `strPath`, `strZone` (the topmost named zone above the
//! player's, else that one) and `strSubZone` (the player's zone, "" when it is the same). `strSearch` is what was asked for.
//!
//! **PROVISIONAL**: the words that make the next one a filter of its own (`level`, `race`, ..: the table `0x140b29ff0` of
//! texts) and quoted words are not read, so `class warrior` looks for both words; a zone is matched by its whole name; a
//! second request inside the 5000 ms is dropped; the keys come from Carbine's documentation (`UI/LuaDocData/data.xml`) and
//! the stock addon, `eFactionId` and `strFaction` from `spec/protocol/_STRUCTS.md`; an empty `strSubZone` is taken as "".
//!
//! ## /played
//!
//! `/played` (`FUN_14063d010`, text 0x6a9de) sends 0x0693. 0x0694 PlayedTimeResponse (`FUN_140409ff0`) fires
//! `PlayedTime(strCreated, strTotal, strLevel, strSession, strCreationDate, nTotal, nLevel, nSession)`: the texts 0x6aa15 (the
//! player's name and the date), 0x6a9ef and 0x6aa12 (days, hours, minutes, seconds) and 0x6acbd (hours, minutes, seconds).
//! **PROVISIONAL**: the date is written as `Time`'s `tostring` has it, in the host's time zone as it is now
//! (`FileTimeToLocalFileTime`; the formatter `FUN_14034bfc0` is not read).

use openstar_wire::{
    AnyMessage, PlayedTimeRequest, PlayedTimeResponse, WString, WhoFilter, WhoFilterBody, WhoFilterFreeText,
    WhoFilterLevelRange, WhoRequest, WhoResponse, WhoResponseEntry,
};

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

/// A level or `from-to`.
fn level_range(word: &str) -> Option<WhoFilterBody> {
    let (from, to) = word.split_once('-').unwrap_or((word, word));
    let (min_level, max): (u32, u32) = (from.parse().ok()?, to.parse().ok()?);
    Some(WhoFilterBody::Level(WhoFilterLevelRange { min_level, max_level_exclusive: max.saturating_add(1) }))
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
        for word in text.split_whitespace() {
            if !or.is_empty() && word.eq_ignore_ascii_case(&or) {
                request.or_split_indices.push(request.filters.len() as u32);
            } else {
                let body = level_range(word).unwrap_or_else(|| self.who_word(word));
                request.filters.push(WhoFilter { body });
            }
        }
        self.push_request(ClientRequest::Who(request));
    }

    /// A word looked for in everything.
    fn who_word(&self, word: &str) -> WhoFilterBody {
        let same = |id: u32| {
            let text = self.chat_text(id);
            !text.is_empty() && text.to_lowercase() == word.to_lowercase()
        };
        let row = |rows: &std::collections::HashMap<u32, ClassNames>| {
            rows.iter().filter(|(_, n)| same(n.name) || same(n.female)).map(|(id, _)| *id).min().unwrap_or(0) as u16
        };
        let zone = self.world_zones.iter().filter(|(_, z)| !z.name.is_empty() && z.name.eq_ignore_ascii_case(word));
        WhoFilterBody::FreeText(WhoFilterFreeText {
            text: WString::from(word),
            race_id: row(&self.race_names),
            path_id: PATHS.iter().position(|&p| same(p)).map_or(NO_PATH, |p| p as u8),
            class_id: row(&self.class_names),
            world_zone_id: zone.map(|(id, _)| *id).min().unwrap_or(0) as u16,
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
        let time = clock.and_then(|c| c.format_time(&at));
        let time = time.unwrap_or_else(|| format!("{}:{:02}:{:02}", at.hour, at.minute, at.second));
        let date = format!("{}/{}/{} {time}", at.month, at.day, at.year);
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
