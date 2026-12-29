//! The client's own slash commands: what each does with the rest of its line (`spec/rules/slash-commands.md`).
//!
//! `FUN_14053b4a0` sets the world up and fills the command map (`crate::chat`) in this order, the first command of a name
//! staying: `cfconfig` (`FUN_140538fd0`), the friends' and the neighbors' ([`social`]: `FUN_1405ddf70`, `FUN_1404b49a0`), the
//! emotes, the channels built at setup and the chat manager's own ([`channels`]: `FUN_1404050c0`), the guilds' ([`guilds`]:
//! `FUN_140581620`), `c` and `cc` (`FUN_14063fb40`), and the rest, the group's among them ([`group`], [`world`]:
//! `FUN_14063ae00`). A channel the player joins later adds its commands then.
//!
//! A handler gets the rest of the line. Most take it apart with `FUN_14040b680` ([`Named`]) or into words
//! ([`crate::who::words`]), and answer with a line on the System channel. Where a `GroupLib`, `FriendshipLib`, ... native
//! does the same, both go through one function.
//!
//! **Not built**: `/Follow` (a call on the player's controller, `DAT_140c89da0` vtable `+0x40`) and `/autoexec` (it runs the
//! lines of any file the player names, or of one beside the game, as commands: `spec/rules/slash-commands.md` §8.1). They are
//! in the map, as the client has them, and only log. `/friendAccountNote`, `/friendAccountDisplayName` and `/comregister` do
//! nothing in the client either (`FUN_140001b70`).

use std::rc::Rc;

use mlua::Lua;

use crate::chat::whisper_target;
use crate::chat_text::{split_first, WHITESPACE};
use crate::ui_event::EventArg;
use crate::unit::Units;

mod channels;
mod group;
mod guilds;
mod social;
mod world;

/// Runs a command with the rest of its line.
type Run = fn(&Lua, &Rc<Units>, &str);

/// What a command is called.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Name {
    /// The `LocalizedText` of that id.
    Text(u32),
    Literal(&'static str),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Command {
    pub(crate) name: Name,
    run: Run,
}

const fn text(id: u32, run: Run) -> Command {
    Command { name: Name::Text(id), run }
}

const fn literal(name: &'static str, run: Run) -> Command {
    Command { name: Name::Literal(name), run }
}

/// The commands registered before the emotes and channels, in order.
const BEFORE_CHANNELS: usize = 3;
static FAMILIES: [&[Command]; 7] = [
    &[literal("cfconfig", |_, u, _| u.fire("CombatFloaters_Configure", Vec::new()))],
    &social::FRIENDS,
    &social::NEIGHBORS,
    &channels::COMMANDS,
    &guilds::COMMANDS,
    &[literal("c", world::server_console), literal("cc", world::server_console)],
    &world::COMMANDS,
];

/// A native command, by its place in [`FAMILIES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Native {
    family: usize,
    index: usize,
}

impl Native {
    pub(crate) fn run(self, lua: &Lua, units: &Rc<Units>, rest: &str) {
        (FAMILIES[self.family][self.index].run)(lua, units, rest);
    }
}

/// The commands in the order they are registered, of those before the emotes and channels or of those after.
pub(crate) fn natives(before_channels: bool) -> impl Iterator<Item = (Name, Native)> {
    let families = if before_channels { 0..BEFORE_CHANNELS } else { BEFORE_CHANNELS..FAMILIES.len() };
    families.flat_map(|family| {
        FAMILIES[family].iter().enumerate().map(move |(index, c)| (c.name, Native { family, index }))
    })
}

/// A command the client has and this one cannot do.
fn not_built(_: &Lua, _: &Rc<Units>, rest: &str) {
    log::info!(target: "lua", "this slash command is not built ({rest:?})");
}

/// `FUN_140001b70`: a command that does nothing.
fn nothing(_: &Lua, _: &Rc<Units>, _: &str) {}

/// `FUN_14040b680`: a line that starts with a character's name. The name is the first word, and with it the second up to a
/// `@`, `-` or `.`, after which comes the realm.
struct Named {
    /// The word before the name, for a line that has one (the function's third argument).
    first: String,
    name: String,
    realm: String,
    rest: String,
}

impl Named {
    fn new(line: &str) -> Named {
        let (name, realm, rest) = whisper_target(line);
        // A line of blanks has no word to split off and keeps them.
        let rest = if name.is_empty() { String::new() } else { rest };
        Named { first: String::new(), name, realm, rest }
    }

    fn after_word(line: &str) -> Named {
        let (first, rest) = split_first(line, WHITESPACE).unwrap_or_default();
        Named { first: first.to_string(), ..Named::new(rest) }
    }
}

/// `FUN_14018e820`: the number a word starts with, 0 without one.
fn number(word: &str) -> i32 {
    long_number(word) as i32
}

/// `FUN_14018e8f0`, the same in 64 bits.
fn long_number(word: &str) -> i64 {
    let word = word.trim_start();
    let (negative, digits) = match word.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, word.strip_prefix('+').unwrap_or(word)),
    };
    let digits = digits.chars().map_while(|c| c.to_digit(10));
    let n = digits.fold(0i64, |n, d| n.wrapping_mul(10).wrapping_add(d.into()));
    if negative { n.wrapping_neg() } else { n }
}

/// `FUN_1407df510` (`_wtoi`): as [`number`], but one that does not fit is the nearest that does.
fn clamped_number(word: &str) -> i32 {
    let digits = word.trim_start().trim_start_matches(['-', '+']).chars().take_while(char::is_ascii_digit).count();
    let n = if digits > 18 { if word.trim_start().starts_with('-') { i64::MIN } else { i64::MAX } } else { long_number(word) };
    n.clamp(i32::MIN.into(), i32::MAX.into()) as i32
}

/// "on" and "off" (`FUN_14063b7e0`).
const ON: u32 = 0x4fc7e;
const OFF: u32 = 0x4fc7d;

impl Units {
    /// Whether a word is the text `id` (`FUN_14018e2c0`).
    fn is_word(&self, word: &str, id: u32) -> bool {
        crate::chat_text::fold(word) == crate::chat_text::fold(&self.chat_text(id))
    }

    /// `FUN_14063b7e0`: "on" or "off", `None` for anything else.
    fn on_or_off(&self, word: &str) -> Option<bool> {
        if self.is_word(word, ON) {
            return Some(true);
        }
        self.is_word(word, OFF).then_some(false)
    }

    /// The character of the player's target (`unit + 0x1a0`), 0 for a target that has none; `None` without a target.
    fn target_character(&self) -> Option<(u16, u64)> {
        let target = self.player_target();
        self.get(target).map(|t| t.character.unwrap_or_default())
    }

    /// A `strName, eResult` event with an empty name.
    fn fire_nameless(&self, event: &'static str, result: i64) {
        self.fire(event, vec![EventArg::Str(String::new()), EventArg::Int(result)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for (word, n) in [("12", 12), (" -3x", -3), ("+7", 7), ("x", 0), ("", 0), ("1a", 1)] {
            assert_eq!(number(word), n, "{word:?}");
            assert_eq!(clamped_number(word), n, "{word:?}");
        }
        assert_eq!(long_number("-5000000000"), -5_000_000_000);
        assert_eq!(clamped_number("99999999999999999999"), i32::MAX);
        assert_eq!(clamped_number("5000000000"), i32::MAX);
    }

    #[test]
    fn names() {
        let n = Named::new("Bob Smith-Realm the rest");
        assert_eq!([n.first, n.name, n.realm, n.rest], ["", "Bob Smith", "Realm", "the rest"]);
        let n = Named::after_word("c1 Bob Smith on");
        assert_eq!([n.first, n.name, n.realm, n.rest], ["c1", "Bob Smith", "", "on"]);
        let n = Named::new("  ");
        assert_eq!([n.name, n.rest], ["", ""]);
    }
}
