//! The chat manager (`DAT_140c658a0`): its channels, emote commands and posted lines, `ChatSystemLib` (preloaded) and the
//! `Game.ChatChannel` class.
//!
//! ## Channels
//!
//! The manager keeps its channels at `+0x00` (count `+0x08`), sorted by (type, unique id) (`FUN_140401220` looks
//! one up). A channel (0x138 bytes, `FUN_140401690`) holds the member flags at `+0x00` (bit 0 owner, 1 moderator,
//! 2 muted, per 0x01BC ChatChannelJoined), its own flags at `+0x04` (bit 0 the profanity filter), the
//! `ChatChannel.tbl` row at `+0x08` (type = `ID`), the unique id at `+0x10`, and these strings: `+0x18` the
//! `localizedTextIdName` text, `+0x38` / `+0x58` `universalCommand00/01`, `+0x78` `localizedTextIdCommand`,
//! `+0x98` `localizedTextIdAbbreviation` and `+0xb8` / `+0xd8` `localizedTextIdAlternate00/01`; `+0x118` the Lua
//! value `SetData` stores.
//!
//! The manager's setup (`FUN_140404ee0`) builds one channel with unique id 0 for each `ChatChannel.tbl` row with
//! flag 0x8 and without flag 0x80. Joinable channels (flag 0x80) come from 0x01BC (`FUN_1404039f0`, `crate::chat_inbound`),
//! and the guild, society and war party ones with their guild (`FUN_140403e90`, `crate::chat_inbound`).
//!
//! `GetChannels` (`FUN_140730890`) lists them in that order, without those whose row has flag 0x100 (`Support`),
//! as `Game.ChatChannel` handles (`FUN_140433380`) that hold (type, unique id) and look the channel up on each
//! call: a method on a channel that is gone returns nothing.
//!
//! ## Emotes
//!
//! The manager's setup (`FUN_1404050c0`) walks `Emotes.tbl` in row order. For each row it reads the text of
//! `localizedTextIdCommand` (row `+0x40`) with `FUN_14034bdd0`, which never returns null (an id with no text gives
//! the empty string `DAT_140b7b704`), pushes a copy onto the vector at `+0x38` and registers it as a slash command
//! handled by `FUN_140405e90`. It also registers an alternate spelling (`+0x48`) and the row's
//! `universalCommand00/01` strings (`+0x60` / `+0x68`) as commands, which nothing here reads yet.
//!
//! `GetEmotes` (`FUN_1407312b0`) returns the `+0x38` vector as a Lua sequence, so it holds one entry per row,
//! empty strings included: the `ChatLog` addon skips the empty ones itself.
//!
//! ## Posting
//!
//! `PostOnChannel` (`FUN_140730980`) and `ChatChannel:Post` (`FUN_140692df0`) queue `ChatMessage` through the
//! manager's message path ([`Units::fire_chat_line`], see [`post_on_channel`]); the server's lines come through it too
//! (`crate::chat_inbound`). The text goes through the input parse and is cut into segments (`crate::chat_text`).
//!
//! ## Slash commands
//!
//! The client's slash commands live in a case-insensitive map (world `+0x7340`, `+0xe10`; keys compared with
//! `FUN_14018e2c0`) of name to handler, filled by `FUN_1400ec4b0`, which keeps the first registration of a name. The
//! chat manager's setup registers, in this order: each emote row's command text (empty ones included) and its
//! non-empty `universalCommand00/01`, all handled by `FUN_140405e90`; then each channel's commands
//! (`FUN_140407e40`, handler `0x140405e70`, which sends the rest of the line on that channel). A channel's
//! `localizedTextIdCommand` and `localizedTextIdAbbreviation` texts, when not empty, are registered and also put in
//! the manager's own command-to-channel hash (`+0x10`); its `universalCommand00/01` and alternates only when the
//! hash does not have them yet. Lua slash commands (`Apollo.RegisterSlashCommand`) are handlers of the event
//! `SlashCmd_<name>`. `FUN_14063fb40` registers `c` and `cc`, whose handler `FUN_14063fb10` sends the rest of the
//! line as 0x03E0 ServerConsoleCommand (`spec/protocol/0x03E0-ServerConsoleCommand.md`), for the server's console
//! commands (`/c character level 50`). The rest of the client's own commands, what each does and the order they are all
//! registered in are in [`crate::slash`]. A channel the player joins later registers its commands then, after all of them.
//!
//! An emote's command (`FUN_140405e90`) sends 0x037E Emote with the row and a random seed, out of combat and once in
//! 250 ms. Rows with all three `localizedTextIdArg...` texts are made at the target, or at the unit named after the command
//! ("at someone" also when there is no such unit). The client plays the emote on the player's figure at once
//! (`FUN_1404739b0`), which the host does here, and posts the emote's line ([`Units::emote_line`]).
//!
//! - `SplitInput(strText)` (`FUN_140730dc0`) returns `{strCommand, strMessage, channelCommand, bValidCommand}`. For
//!   a line starting with `/` it splits the rest at the first run of whitespace (`FUN_14018fbd0`, delimiters
//!   `" \t\r\n"`); a command in the channel hash gives that channel and `bValidCommand`, any other gives the
//!   `Command` channel and `bValidCommand` only when the command map or a `SlashCmd_<command>` handler has it.
//!   Without `/` the whole line is `strMessage`.
//! - `Command(strText)` (`FUN_140731240` -> `FUN_14011b780`): `/name rest` runs `name`'s handler with `rest`, a line
//!   without `/` runs the command named by text 0x65 (`say`) with the whole line; a name the map does not have
//!   fires `SlashCmd_<name>(name, rest)` there and then. `FUN_14011b780` answers `""`, or text 0x16 when the name is
//!   not in the map and no `SlashCmd_<name>` handler ran (`FUN_1400ea3e0`'s result); `Command` drops the answer,
//!   `Apollo.ParseInput` (`FUN_14011b630`) returns it. An empty line, or a `/` with no command after it, runs
//!   nothing.
//! - `GetCommands` (`FUN_140731510`) lists the map's names, then the Lua slash commands (`FUN_1400ecab0`), sorted
//!   when there is more than one, capital letters first; a name in both is there twice (checked against the real client on
//!   2026-12-29: 323 names, `stuck` twice).
//!
//! ## Sending
//!
//! `ChatChannel:Send(strText)` (`FUN_140691f00` -> `FUN_140401e40`): on `Command` it runs the line as a command; on
//! `Whisper` (6) it splits off the target (`FUN_14040b680`: the first word, and of the second word what comes before
//! `@`, `-` or `.`, joined by a space, are the name; what follows those delimiters the realm) and sends 0x01D4
//! ChatWhisperSend with the rest. On `AccountWhisper` (34) the target is an account friend: with a realm one of their
//! characters (`FUN_1405e21b0`), without one their display name, the line's first word, for which the name and realm of
//! their first character go out; nobody of that name fires `ChatAccountTellFailed(channel, strName)` and sends nothing. On any
//! other channel it sends 0x01C3 ChatSend. Nothing is sent for an empty line.
//! The text goes through the input parse; when that stopped early `ChatResult(channel,
//! ChatChannelResult_TruncatedText)` is queued first. Each line takes the lowest free slot (1 and up) of the pending
//! table (`+0xf8`, `FUN_140405cb0`) as its `message_id`, and the slot keeps the line until the server's reply (0x01C2
//! shows it, 0x01D3 / 0x01D9 drop it; `crate::chat_inbound`) or for 30 s.
//!
//! `JoinChannel(strName[, strPassword[, nOptions]])` (`FUN_140730c30`) sends 0x01BA for a custom channel (type 18,
//! `spec/protocol/0x01BA-ChatChannelJoinRequest.md`).
//!
//! `FUN_1404050c0` also registers an emote's command in lower case (`FUN_1400a7b60`) when that is another name to the map
//! (`FUN_14018e2c0`). For letters of ASCII it never is, so the English client has none, and it is not built.
//!
//! **PROVISIONAL / not built**: `/Follow` and `/autoexec` ([`crate::slash`]); whether the manager's
//! command hash compares names case-insensitively, as the command map does (taken so), and whether a later channel's command or abbreviation
//! replaces an earlier one there (taken so); the random value of an alien range (`FUN_1401ae6xx`), here a fixed
//! xorshift sequence; the
//! chat log file (`+0x58`). `ChatResult` and `ChatMessage` are queued with the other UI events, while a Lua slash
//! command runs inside the call.

use std::collections::{BTreeMap, HashMap};

use mlua::{Lua, MetaMethod, MultiValue, Table, UserData, UserDataMethods, Value};
use openstar_wire::ChatChannelId;

use crate::chat_text::{fold, parse_input, segments, split_first, Parsed, COMMAND_CHANNEL, REALM_DELIMITERS, WHITESPACE};
use crate::module::ApiModule;
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};

/// A `ChatChannel.tbl` row with its texts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatChannelRow {
    /// `ID`: the channel type (`ChatSystemLib.ChatChannel_*`).
    pub id: u32,
    /// `flags`.
    pub flags: u32,
    /// `localizedTextIdName`'s text.
    pub name: String,
    /// `localizedTextIdCommand`'s text.
    pub command: String,
    /// `localizedTextIdAbbreviation`'s text.
    pub abbreviation: String,
    /// `localizedTextIdAlternate00/01`'s texts.
    pub alternates: [String; 2],
    /// `universalCommand00/01` (string columns; `+0x38` / `+0x58` of the channel).
    pub universal: [String; 2],
}

/// Row flag 0x8: the manager's setup builds the channel.
const BUILT_AT_SETUP: u32 = 0x8;
/// Row flag 0x80: a joinable channel, built when the server joins the player to it.
pub(crate) const JOINABLE: u32 = 0x80;
/// Row flag 0x100: left out of `GetChannels`.
pub(crate) const NOT_LISTED: u32 = 0x100;
/// Row flag 0x4: one the player can send on (`FUN_140401cb0`).
const SENDABLE: u32 = 0x4;

/// `ChatChannel_Party`, `_Custom` and `_Instance`.
const PARTY: u32 = 7;
pub(crate) const CUSTOM: u32 = 0x12;
const INSTANCE: u32 = 0x20;
/// The guild, society, war party and community types, whose `CanSend` asks the guild's rank permissions
/// (`FUN_1405845f0`), with the `GuildPermission.tbl` bit: 11 `bMemberChat`, 12 `bCouncilChat`.
const GUILD_TYPES: [(u32, u32); 6] = [(0xf, 11), (0x10, 12), (0x11, 11), (0x1d, 11), (0x1e, 12), (0x2f, 11)];

/// One channel (`FUN_140401690`): the row's texts are copied onto it, and a joinable channel's commands are the row's
/// with its number filled in (`FUN_140407600`).
#[derive(Debug, Clone, PartialEq)]
pub struct Channel {
    /// Index into the rows.
    pub(crate) row: usize,
    /// `+0x10`.
    pub unique_id: u64,
    /// `+0x00`: bit 0 owner, 1 moderator, 2 muted.
    pub member_flags: u32,
    /// `+0x04` bit 0.
    pub profanity: bool,
    /// `+0x18`: the row's name, or a custom channel's own (0x01BC).
    pub name: String,
    /// `+0x78`, `+0x98`: the command and abbreviation.
    pub command: String,
    pub abbreviation: String,
    /// `+0xb8` / `+0xd8`.
    pub alternates: [String; 2],
    /// `+0x38` / `+0x58`.
    pub universal: [String; 2],
    /// `+0xf8`: the chat zone's name, for a zone-scoped channel (row flag 0x400).
    pub zone_name: String,
    /// The members and their flags from 0x01C0 (`FUN_140401b70`).
    pub members: Vec<(String, u32)>,
}

impl Channel {
    pub(crate) fn new(row: usize, r: &ChatChannelRow, unique_id: u64) -> Channel {
        Channel {
            row,
            unique_id,
            member_flags: 0,
            profanity: false,
            name: r.name.clone(),
            command: r.command.clone(),
            abbreviation: r.abbreviation.clone(),
            alternates: r.alternates.clone(),
            universal: r.universal.clone(),
            zone_name: String::new(),
            members: Vec::new(),
        }
    }
}

/// `FUN_140407b90`: a command template with channel number `n`. The template goes through the text formatter with
/// the number as `$1`; when that changes nothing the number is appended (`%u`). Number 0 formats with no argument.
pub(crate) fn numbered(template: &str, n: u32) -> String {
    if template.is_empty() {
        return String::new();
    }
    let plain = crate::weasel::format(template, &[], None);
    if n == 0 {
        return plain;
    }
    let with = crate::weasel::format(template, &[crate::weasel::Arg::number(f64::from(n))], None);
    if with == plain { format!("{plain}{n}") } else { with }
}

/// `FUN_140407600`'s names for number `n`: the command, abbreviation and two alternates (row `+0x24..+0x30`), then the
/// two universal commands (`+0x10` / `+0x18`).
pub(crate) fn numbered_commands(row: &ChatChannelRow, n: u32) -> [String; 6] {
    [&row.command, &row.abbreviation, &row.alternates[0], &row.alternates[1], &row.universal[0], &row.universal[1]]
        .map(|t| numbered(t, n))
}

/// A line sent and not yet answered (`+0xf8`): 0x01C2 shows it, 0x01D3 and 0x01D9 drop it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    /// The client clock it was sent at.
    pub sent_at: u32,
    /// The channel it went to: `(6, 0)` or `(34, 0)` for a whisper (`FUN_140403400`).
    pub kind: u32,
    pub unique_id: u64,
    /// The text and formats sent.
    pub text: Vec<u16>,
    pub formats: Vec<crate::chat_text::Format>,
}

/// An `Emotes.tbl` row for its command and its line in the chat, each text for who made the emote, who it is made at and
/// everyone else.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EmoteRow {
    /// `ID`.
    pub id: u32,
    /// `ChangesStandState`.
    pub stands: bool,
    /// `localizedTextIdNoArgToSelf` and `...ToAll`.
    pub alone: (u32, u32),
    /// `localizedTextIdArgToSelf`, `...ToArg` and `...ToAll`.
    pub at: (u32, u32, u32),
    /// `localizedTextIdSelfToSelf` and `...ToAll`.
    pub at_self: (u32, u32),
    /// `localizedTextIdNotFoundToSelf` and `...ToAll`.
    pub not_found: (u32, u32),
}

impl EmoteRow {
    /// Whether its command looks for a target.
    fn takes_target(&self) -> bool {
        self.at.0 != 0 && self.at.1 != 0 && self.at.2 != 0
    }
}

/// Between two emotes.
const EMOTE_COOLDOWN_MS: u32 = 250;

/// The chat manager's channels.
#[derive(Default)]
pub struct ChatChannels {
    pub(crate) rows: Vec<ChatChannelRow>,
    pub(crate) channels: Vec<Channel>,
    /// Channels that went, which the getters still read until their `ChatLeave` has fired ([`Units::chat_leaves_told`]).
    pub(crate) left: Vec<Channel>,
    /// Each `Emotes.tbl` row's `universalCommand00/01`, in row order.
    emote_universal: Vec<[String; 2]>,
    /// The same rows as their commands use them.
    pub(crate) emote_rows: Vec<EmoteRow>,
    /// When the next emote may go (`DAT_140c8a7b4`).
    next_emote: Option<u32>,
    /// Text 0x65, the command a line without `/` runs (`FUN_14011b780`).
    say_command: String,
    /// `+0xf8`: the pending lines by `message_id` (slot 0 unused).
    pub(crate) pending: Vec<Option<Pending>>,
    /// The state of the alien ranges' seeds.
    seed: u32,
    /// `+0xc8`: the chat zone (`WorldZone.tbl` id) from 0x01DA.
    pub(crate) zone: u32,
    /// `+0xe0`: the last report id given to a received line (`FUN_140405ac0`).
    pub(crate) last_report_id: u32,
    /// `LocalizedText` by id, for the server's system lines (0x01C6 / 0x01CA).
    pub(crate) text: Option<crate::communicator::TextLookup>,
    /// The word filter (`DAT_140c65890`, `crate::word_filter`) received lines go through.
    pub(crate) word_filter: Option<std::sync::Arc<crate::word_filter::WordFilter>>,
    /// `chat.filter` (`FUN_140402f20`), as the console variables hold it: copied when a runtime attaches the units and
    /// whenever a script sets or resets a variable ([`Units::sync_console_variables`]).
    pub(crate) filter_cvar: bool,
}

impl std::fmt::Debug for ChatChannels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatChannels")
            .field("channels", &self.channels)
            .field("pending", &self.pending)
            .field("zone", &self.zone)
            .field("last_report_id", &self.last_report_id)
            .finish_non_exhaustive()
    }
}

impl ChatChannels {
    pub(crate) fn row(&self, c: &Channel) -> &ChatChannelRow {
        &self.rows[c.row]
    }

    /// Takes channel `at` out of the list; what `ChatLeave`'s handlers ask of it they still get.
    pub(crate) fn take_out(&mut self, at: usize) {
        let channel = self.channels.remove(at);
        self.left.push(channel);
    }

    pub(crate) fn find(&self, kind: u32, unique_id: u64) -> Option<usize> {
        self.channels.iter().position(|c| self.rows[c.row].id == kind && c.unique_id == unique_id)
    }

    /// The `ChatChannel.tbl` row of type `kind` (`FUN_1401f20e0`).
    pub(crate) fn row_index(&self, kind: u32) -> Option<usize> {
        self.rows.iter().position(|r| r.id == kind)
    }
}

impl ChatChannels {
    /// The commands of the channels built at setup, or of those `joined` since, and all of them in the manager's hash.
    fn register_channels(&self, out: &mut SlashCommands, joined: bool) {
        for c in &self.channels {
            let row = self.row(c);
            let at_setup = c.unique_id == 0 && row.flags & BUILT_AT_SETUP != 0 && row.flags & JOINABLE == 0;
            if at_setup == joined {
                continue;
            }
            let target = SlashTarget::Channel { kind: row.id, unique_id: c.unique_id };
            for name in [&c.command, &c.abbreviation].into_iter().filter(|n| !n.is_empty()) {
                out.register(name, target);
                out.channels.insert(fold(name), (row.id, c.unique_id));
            }
            for name in c.universal.iter().chain(&c.alternates).filter(|n| !n.is_empty()) {
                if !out.channels.contains_key(&fold(name)) {
                    out.register(name, target);
                    out.channels.insert(fold(name), (row.id, c.unique_id));
                }
            }
        }
    }
}

impl Units {
    /// `ChatChannel.tbl` in row order; builds the channels the manager's setup does (module docs).
    pub fn with_chat_channels(self, rows: Vec<ChatChannelRow>) -> Units {
        {
            let mut cc = self.chat.borrow_mut();
            let mut channels: Vec<Channel> = rows
                .iter()
                .enumerate()
                .filter(|(_, r)| r.flags & BUILT_AT_SETUP != 0 && r.flags & JOINABLE == 0)
                .map(|(row, r)| Channel::new(row, r, 0))
                .collect();
            channels.sort_by_key(|c| (rows[c.row].id, c.unique_id));
            channels.dedup_by_key(|c| (rows[c.row].id, c.unique_id));
            cc.rows = rows;
            cc.channels = channels;
        }
        self
    }

    /// Each `Emotes.tbl` row's `universalCommand00/01`, in row order, registered as slash commands with the row's
    /// command (module docs).
    pub fn with_emote_universal_commands(self, commands: Vec<[String; 2]>) -> Units {
        self.chat.borrow_mut().emote_universal = commands;
        self
    }

    /// Each `Emotes.tbl` row in row order, for what its command sends.
    pub fn with_emote_rows(self, rows: Vec<EmoteRow>) -> Units {
        self.chat.borrow_mut().emote_rows = rows;
        self
    }

    /// Text 0x65 (`say`): the command `ChatSystemLib.Command` runs a line without `/` with.
    pub fn with_say_command(self, command: String) -> Units {
        self.chat.borrow_mut().say_command = command;
        self
    }

    /// `LocalizedText` by id, for the system lines the server names by text id (0x01C6, 0x01CA).
    pub fn with_chat_text_opt(self, text: Option<crate::communicator::TextLookup>) -> Units {
        self.chat.borrow_mut().text = text;
        self
    }

    /// The word filter received lines go through when the profanity filter is on (`crate::word_filter`).
    pub fn with_word_filter(self, filter: crate::word_filter::WordFilter) -> Units {
        self.chat.borrow_mut().word_filter = Some(std::sync::Arc::new(filter));
        self
    }

    /// Whether the word filter's set `set` hits `text` (`DAT_140c65890` method `+8`).
    pub(crate) fn word_filter_hits(&self, set: usize, text: &str) -> bool {
        let filter = self.chat.borrow().word_filter.clone();
        filter.is_some_and(|f| !f.find(set, &text.encode_utf16().collect::<Vec<_>>()).is_empty())
    }

    /// Copies the console variables the units read (`chat.filter`, `cmbtlog.disable*`, `player.moveSpeed`,
    /// `spell.disableAutoTargeting`, `tutorial.visibilityFlags`, `ui.showHintArrowDistance`) out of `cvars`.
    pub fn sync_console_variables(&self, cvars: &crate::cvars::ConsoleVars) {
        self.set_combat_log_filter(crate::combat_log::disable_flags(cvars));
        if let Some(crate::CVar::Number(n)) = cvars.get(crate::cvars::PLAYER_MOVE_SPEED) {
            self.move_speed_setting.set(*n as u32);
        }
        self.auto_targeting_off.set(matches!(cvars.get(crate::cvars::DISABLE_AUTO_TARGETING), Some(crate::CVar::Bool(true))));
        self.tutorial_visibility.set(crate::tutorial::visibility_cvar(cvars));
        if let Some(crate::CVar::Bool(on)) = cvars.get(crate::hint_arrow::SHOW_DISTANCE) {
            self.hint_arrow_distance.set(*on);
        }
        let on = matches!(cvars.get(crate::cvars::CHAT_FILTER), Some(crate::CVar::Bool(true)));
        self.chat.borrow_mut().filter_cvar = on;
    }

    /// `FUN_140401cb0`: whether the player can send on a channel.
    fn can_send(&self, cc: &ChatChannels, c: &Channel) -> bool {
        let row = cc.row(c);
        if row.flags & SENDABLE == 0 {
            return false;
        }
        let groups = self.groups();
        match row.id {
            // An open-world primary group, or an instance group with a stowed one.
            PARTY => match &groups.primary {
                None => false,
                Some(g) => g.flags & crate::group::FLAG_OPEN_WORLD != 0 || groups.secondary.is_some(),
            },
            CUSTOM => c.member_flags & 0xc == 0,
            INSTANCE => groups.primary.as_ref().is_some_and(|g| g.flags & crate::group::FLAG_OPEN_WORLD == 0),
            t => match GUILD_TYPES.iter().find(|&&(kind, _)| kind == t) {
                Some(&(_, bit)) => self.guilds().get(c.unique_id).is_some_and(|g| g.my_rank_has(bit)),
                None => true,
            },
        }
    }
}

/// A `Game.ChatChannel` handle: (type, unique id).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaChatChannel {
    pub kind: u32,
    pub unique_id: u64,
}

fn handle(v: &Value) -> Option<LuaChatChannel> {
    let Value::UserData(ud) = v else { return None };
    ud.borrow::<LuaChatChannel>().ok().map(|h| *h)
}

/// Runs `f` on the channel `this` names; nothing when it is not a channel or the channel is gone.
fn with_channel<R>(
    lua: &Lua,
    this: &Value,
    f: impl FnOnce(&Units, &ChatChannels, &Channel) -> mlua::Result<R>,
) -> mlua::Result<Option<R>> {
    let (Some(h), Some(u)) = (handle(this), units(lua)) else { return Ok(None) };
    let cc = u.chat.borrow();
    let left = || cc.left.iter().find(|c| cc.row(c).id == h.kind && c.unique_id == h.unique_id);
    match cc.find(h.kind, h.unique_id).map(|i| &cc.channels[i]).or_else(left) {
        Some(c) => f(&u, &cc, c).map(Some),
        None => Ok(None),
    }
}

fn with_channel_mut(lua: &Lua, this: &Value, f: impl FnOnce(&mut Channel)) {
    let (Some(h), Some(u)) = (handle(this), units(lua)) else { return };
    let mut cc = u.chat.borrow_mut();
    if let Some(i) = cc.find(h.kind, h.unique_id) {
        f(&mut cc.channels[i]);
    }
}

/// The registry table `SetData` keeps each channel's value in, by unique id string.
const DATA_KEY: &str = "openstar.chat_channel_data";

fn data_table(lua: &Lua) -> mlua::Result<Table> {
    match lua.named_registry_value::<Option<Table>>(DATA_KEY)? {
        Some(t) => Ok(t),
        None => {
            let t = lua.create_table()?;
            lua.set_named_registry_value(DATA_KEY, &t)?;
            Ok(t)
        }
    }
}

/// `GetUniqueId` (`FUN_140691820`): `type + (unique id << 32)`, formatted `%llu`.
fn unique_id_string(kind: u32, unique_id: u64) -> String {
    (u64::from(kind).wrapping_add(unique_id << 32)).to_string()
}

impl UserData for LuaChatChannel {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        // FUN_140691420.
        m.add_meta_function(MetaMethod::Eq, |_, (a, b): (Value, Value)| {
            Ok(matches!((handle(&a), handle(&b)), (Some(a), Some(b)) if a == b))
        });
        m.add_function("GetUniqueId", |lua, this: Value| {
            with_channel(lua, &this, |_, cc, c| Ok(unique_id_string(cc.row(c).id, c.unique_id)))
        });
        // FUN_140691910 / FUN_1406919c0 / FUN_140691a70.
        m.add_function("GetName", |lua, this: Value| with_channel(lua, &this, |_, _, c| Ok(c.name.clone())));
        m.add_function("GetCommand", |lua, this: Value| with_channel(lua, &this, |_, _, c| Ok(c.command.clone())));
        m.add_function("GetAbbreviation", |lua, this: Value| {
            with_channel(lua, &this, |_, _, c| Ok(c.abbreviation.clone()))
        });
        // FUN_140691b20: alternate 0 or 1; nothing for any other index.
        m.add_function("GetAlternate", |lua, (this, i): (Value, i64)| {
            let alt = with_channel(lua, &this, |_, _, c| {
                Ok(usize::try_from(i).ok().and_then(|i| c.alternates.get(i).cloned()))
            })?;
            match alt.flatten() {
                Some(s) => Ok(MultiValue::from_vec(vec![Value::String(lua.create_string(s)?)])),
                None => Ok(MultiValue::new()),
            }
        });
        // FUN_140691c10.
        m.add_function("GetType", |lua, this: Value| with_channel(lua, &this, |_, cc, c| Ok(cc.row(c).id)));
        // FUN_140691c90 .. FUN_140691e80: false for a channel that is gone.
        m.add_function("IsCustom", |lua, this: Value| {
            Ok(with_channel(lua, &this, |_, cc, c| Ok(cc.row(c).id == CUSTOM))?.unwrap_or(false))
        });
        for (name, bit) in [("IsOwner", 0x1u32), ("IsModerator", 0x2)] {
            m.add_function(name, move |lua, this: Value| {
                Ok(with_channel(lua, &this, |_, _, c| Ok(c.member_flags & bit != 0))?.unwrap_or(false))
            });
        }
        // FUN_140691e10 returns one value without pushing any, so Lua gets the last argument: for a channel the client
        // has, the channel itself, muted or not (checked against the real client on 2026-12-29). `GetMembers` has the mute.
        m.add_function("IsMuted", |lua, args: MultiValue| {
            let this = args.front().cloned().unwrap_or(Value::Nil);
            let last = args.back().cloned().unwrap_or(Value::Nil);
            Ok(with_channel(lua, &this, |_, _, _| Ok(last))?.unwrap_or(Value::Boolean(false)))
        });
        m.add_function("CanSend", |lua, this: Value| {
            Ok(with_channel(lua, &this, |u, cc, c| Ok(u.can_send(cc, c)))?.unwrap_or(false))
        });
        // FUN_1406920a0 / FUN_140692130: argument 2's truth.
        m.add_function("SetProfanity", |lua, (this, on): (Value, Value)| {
            let on = !matches!(on, Value::Nil | Value::Boolean(false));
            with_channel_mut(lua, &this, |c| c.profanity = on);
            Ok(())
        });
        m.add_function("GetProfanity", |lua, this: Value| with_channel(lua, &this, |_, _, c| Ok(c.profanity)));
        // FUN_140691f90 / FUN_140692020: any Lua value, kept per channel.
        m.add_function("SetData", |lua, (this, data): (Value, Value)| {
            if let Some(key) = with_channel(lua, &this, |_, cc, c| Ok(unique_id_string(cc.row(c).id, c.unique_id)))? {
                data_table(lua)?.set(key, data)?;
            }
            Ok(())
        });
        m.add_function("GetData", |lua, this: Value| {
            match with_channel(lua, &this, |_, cc, c| Ok(unique_id_string(cc.row(c).id, c.unique_id)))? {
                Some(key) => data_table(lua)?.get::<Value>(key),
                None => Ok(Value::Nil),
            }
        });
        // FUN_140691f00: argument 2 as a string (`luaL_checkstring`), sent on a channel that still exists.
        m.add_function("Send", |lua, (this, text): (Value, Value)| {
            let text = check_string(lua, text, 2, "Send")?;
            if let Some((kind, id)) = with_channel(lua, &this, |_, cc, c| Ok((cc.row(c).id, c.unique_id)))? {
                channel_send(lua, kind, id, &text);
            }
            Ok(())
        });
        // FUN_140692df0: `PostOnChannel`'s arguments 2..5 on this channel.
        m.add_function("Post", |lua, (this, args): (Value, MultiValue)| {
            if let Some((kind, id)) = with_channel(lua, &this, |_, cc, c| Ok((cc.row(c).id, c.unique_id)))? {
                post_args(lua, kind, id, args, "Post")?;
            }
            Ok(())
        });
        add_member_methods(m);
    }
}

/// `CodeEnumUserText.CharacterName`, what `Kick`, `PassOwner`, `SetModerator` and `SetMute` check their name as.
pub(crate) const CHARACTER_NAME: i64 = crate::user_text::CHARACTER_NAME;

/// The channel's members and the requests about them. A request goes out whatever the player may do there.
fn add_member_methods<M: UserDataMethods<LuaChatChannel>>(m: &mut M) {
    // FUN_140692610 / FUN_140692760 -> FUN_1406922f0: the lists at `+0x120` and `+0x128`. PROVISIONAL: no message with a
    // spec fills the banned one, so it is empty.
    m.add_function("GetMembers", |lua, this: Value| {
        let Some(members) = with_channel(lua, &this, |_, _, c| Ok(c.members.clone()))? else { return Ok(None) };
        let out = lua.create_table()?;
        for (name, flags) in members {
            let t = lua.create_table()?;
            t.set("strMemberName", name)?;
            t.set("bIsChannelOwner", flags & 1 != 0)?;
            t.set("bIsModerator", flags & 2 != 0)?;
            t.set("bIsMuted", flags & 4 != 0)?;
            out.raw_push(t)?;
        }
        Ok(Some(out))
    });
    m.add_function("GetBans", |lua, this: Value| with_channel(lua, &this, |_, _, _| lua.create_table()));
    // FUN_140692b40: the row's flag 0x80; false for a channel that is gone.
    m.add_function("CanLeave", |lua, this: Value| {
        Ok(with_channel(lua, &this, |_, cc, c| Ok(cc.row(c).flags & JOINABLE != 0))?.unwrap_or(false))
    });
    type Plain = fn(ChatChannelId) -> ClientRequest;
    // FUN_1406928b0 (0x01D2) / FUN_140692bc0 (0x01BE).
    let plain: [(&str, Plain); 2] = [
        ("RequestMembers", |channel| {
            ClientRequest::ChatChannelRequestMembers(openstar_wire::ChatChannelRequestMembers { channel })
        }),
        ("Leave", |channel| ClientRequest::ChatChannelLeave(openstar_wire::ChatChannelLeave { channel })),
    ];
    for (name, request) in plain {
        m.add_function(name, move |lua, this: Value| {
            if let Some(channel) = channel_id(lua, &this)? {
                push(lua, request(channel));
            }
            Ok(())
        });
    }
    // FUN_140692c40 (0x01BD) / FUN_140692a60 (0x01CF): nothing for a text that is no character name.
    type Named = fn(ChatChannelId, openstar_wire::WString) -> ClientRequest;
    let named: [(&str, Named); 2] = [
        ("Kick", |channel, target_name| {
            ClientRequest::ChatChannelKick(openstar_wire::ChatChannelKick { channel, target_name })
        }),
        ("PassOwner", |channel, target_name| {
            ClientRequest::ChatChannelPassOwner(openstar_wire::ChatChannelPassOwner { channel, target_name })
        }),
    ];
    for (name, request) in named {
        m.add_function(name, move |lua, (this, target): (Value, Value)| {
            if let Some(channel) = channel_id(lua, &this)? {
                let target = check_string(lua, target, 2, name)?;
                if crate::user_text::is_valid_text(lua, &target, CHARACTER_NAME) {
                    push(lua, request(channel, target.as_str().into()));
                }
            }
            Ok(())
        });
    }
    // FUN_1406921c0 (0x01CD) / FUN_140692930 (0x01CE): argument 3 is a number, 0 when left out.
    type Flagged = fn(ChatChannelId, openstar_wire::WString, bool) -> ClientRequest;
    let flagged: [(&str, Flagged); 2] = [
        ("SetModerator", |channel, target_name, moderator| {
            ClientRequest::ChatChannelSetModerator(openstar_wire::ChatChannelSetModerator {
                channel,
                target_name,
                moderator,
            })
        }),
        ("SetMute", |channel, target_name, mute| {
            ClientRequest::ChatChannelSetMute(openstar_wire::ChatChannelSetMute { channel, target_name, mute })
        }),
    ];
    for (name, request) in flagged {
        m.add_function(name, move |lua, (this, target, on): (Value, Value, Value)| {
            if let Some(channel) = channel_id(lua, &this)? {
                let target = check_string(lua, target, 2, name)?;
                let on = match on {
                    Value::Nil => 0,
                    v => check_integer(&v, 3, name)?,
                };
                if crate::user_text::is_valid_text(lua, &target, CHARACTER_NAME) {
                    push(lua, request(channel, target.as_str().into(), on != 0));
                }
            }
            Ok(())
        });
    }
    // FUN_140692d20 (0x01D0).
    m.add_function("SetPassword", |lua, (this, password): (Value, Value)| {
        if let Some(channel) = channel_id(lua, &this)? {
            let password = check_string(lua, password, 2, "SetPassword")?;
            push(
                lua,
                ClientRequest::ChatChannelSetPassword(openstar_wire::ChatChannelSetPassword {
                    channel,
                    password: password.as_str().into(),
                }),
            );
        }
        Ok(())
    });
}

/// The channel `this` names as a message carries it, when the manager has it.
fn channel_id(lua: &Lua, this: &Value) -> mlua::Result<Option<ChatChannelId>> {
    let id = with_channel(lua, this, |_, cc, c| {
        let kind = cc.row(c).id;
        Ok(cc.find(kind, c.unique_id).map(|_| ChatChannelId { r#type: kind as u16, id: c.unique_id }))
    })?;
    Ok(id.flatten())
}

fn push(lua: &Lua, request: ClientRequest) {
    if let Some(u) = units(lua) {
        u.push_request(request);
    }
}

fn channels(lua: &Lua) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    if let Some(u) = units(lua) {
        let cc = u.chat.borrow();
        for c in &cc.channels {
            let row = cc.row(c);
            if row.flags & NOT_LISTED == 0 {
                out.push(LuaChatChannel { kind: row.id, unique_id: c.unique_id })?;
            }
        }
    }
    Ok(out)
}

impl Units {
    /// The emote commands, one per `Emotes.tbl` row in row order (`localizedTextIdCommand`'s text, empty when it
    /// has none).
    pub fn with_emotes(mut self, emotes: Vec<String>) -> Units {
        self.emotes = emotes;
        self
    }
}

fn emotes(lua: &Lua) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    if let Some(u) = units(lua) {
        for e in &u.emotes {
            out.push(e.as_str())?;
        }
    }
    Ok(out)
}

/// `ChatChannel_Say`: the type a message goes to when its own has no channel (`FUN_1404045c0`'s caller falls back to
/// `(4, 0)`).
const SAY: u32 = 4;
/// `ChatChannel_Whisper` and `_AccountWhisper`.
pub(crate) const WHISPER: u32 = 6;
pub(crate) const ACCOUNT_WHISPER: u32 = 34;
/// `ChatSystemLib.ChatChannelResult_TruncatedText`.
const TRUNCATED_TEXT: i64 = 19;
/// A pending line's slot is freed after this long (`FUN_140405cb0`).
const PENDING_MS: u32 = 30_000;

/// What a slash command runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashTarget {
    /// Sends the rest of the line on a channel (`0x140405e70`).
    Channel { kind: u32, unique_id: u64 },
    /// Plays an `Emotes.tbl` row (by row index; `FUN_140405e90`).
    Emote(usize),
    /// One of the client's own ([`crate::slash`]).
    Native(crate::slash::Native),
}

/// The client's slash commands (module docs).
#[derive(Debug, Default)]
pub struct SlashCommands {
    /// The command map, by folded name: the name as registered and its handler.
    pub commands: BTreeMap<String, (String, SlashTarget)>,
    /// The manager's command-to-channel hash, by folded name.
    pub channels: HashMap<String, (u32, u64)>,
}

impl SlashCommands {
    /// `FUN_1400ec4b0`: the first registration of a name is kept.
    fn register(&mut self, name: &str, target: SlashTarget) {
        self.commands.entry(fold(name)).or_insert_with(|| (name.to_string(), target));
    }

    /// The handler of `name`.
    pub fn get(&self, name: &str) -> Option<SlashTarget> {
        self.commands.get(&fold(name)).map(|(_, t)| *t)
    }

    /// The channel the manager's hash names for `name`.
    pub fn channel(&self, name: &str) -> Option<(u32, u64)> {
        self.channels.get(&fold(name)).copied()
    }
}

impl Units {
    /// The command map: the client's own commands ([`crate::slash`]) about those of the emotes and of the channels built at
    /// setup (`FUN_1404050c0`, `FUN_140407e40`), then those of the channels joined since.
    pub fn slash_commands(&self) -> SlashCommands {
        let mut out = SlashCommands::default();
        self.register_natives(&mut out, true);
        {
            let cc = self.chat.borrow();
            for (row, command) in self.emotes.iter().enumerate() {
                out.register(command, SlashTarget::Emote(row));
                for u in cc.emote_universal.get(row).into_iter().flatten().filter(|u| !u.is_empty()) {
                    out.register(u, SlashTarget::Emote(row));
                }
            }
            cc.register_channels(&mut out, false);
        }
        self.register_natives(&mut out, false);
        self.chat.borrow().register_channels(&mut out, true);
        out
    }

    fn register_natives(&self, out: &mut SlashCommands, before_channels: bool) {
        for (name, native) in crate::slash::natives(before_channels) {
            let name = match name {
                crate::slash::Name::Text(id) => self.chat_text(id),
                crate::slash::Name::Literal(name) => name.to_string(),
            };
            if !name.is_empty() {
                out.register(&name, SlashTarget::Native(native));
            }
        }
    }

    /// `FUN_140404390` for a word that is no channel's command: the `ChatChannel.tbl` type with it, letter for letter
    /// (`FUN_14040b320`), a custom channel for none.
    pub(crate) fn channel_type_of(&self, word: &str) -> u32 {
        let cc = self.chat.borrow();
        let is_command = |r: &&ChatChannelRow| {
            let localized = [&r.command, &r.abbreviation].into_iter().chain(&r.alternates);
            localized.chain(&r.universal).any(|t| t == word)
        };
        cc.rows.iter().find(is_command).map_or(CUSTOM, |r| r.id)
    }

    /// `FUN_140405e90`: the command of `Emotes.tbl` row `row` (module docs).
    fn emote(&self, row: usize, rest: &str) {
        let now = self.clock();
        let emote = {
            let cc = self.chat.borrow();
            let due = cc.next_emote.is_none_or(|at| now.wrapping_sub(at) as i32 >= 0);
            cc.emote_rows.get(row).copied().filter(|_| due)
        };
        let calm = self.player().and_then(|p| self.get(p).map(|p| !p.in_combat));
        let (Some(emote), Some(true)) = (emote, calm) else { return };
        let (mut target_unit_id, mut has_target) = (0, false);
        if emote.takes_target() {
            target_unit_id = self.player_target();
            has_target = target_unit_id != 0;
            let name = whisper_target(rest).0;
            if !name.is_empty() {
                has_target = true;
                target_unit_id = self.unit_named(&name).unwrap_or(target_unit_id);
            }
        }
        if let Some(player) = self.player() {
            self.emote_line(player, emote.id, target_unit_id, has_target);
        }
        let seed = self.next_seed() & 0xffff;
        self.push_request(ClientRequest::Emote(openstar_wire::Emote {
            emote_id: emote.id as u16,
            seed,
            target_unit_id,
            has_target,
            unknown_10: false,
        }));
        self.chat.borrow_mut().next_emote = Some(now.wrapping_add(EMOTE_COOLDOWN_MS));
    }

    /// `FUN_140405cb0`: the lowest free pending slot (1 and up), taken for a line sent now on `(kind, unique_id)`.
    /// Slots older than 30 s are free again.
    fn take_pending_slot(&self, kind: u32, unique_id: u64, parsed: &Parsed) -> u16 {
        let now = self.clock();
        let mut cc = self.chat.borrow_mut();
        for s in cc.pending.iter_mut() {
            if s.as_ref().is_some_and(|p| now.wrapping_sub(p.sent_at) >= PENDING_MS) {
                *s = None;
            }
        }
        if cc.pending.is_empty() {
            cc.pending.push(None);
        }
        let slot = match cc.pending.iter().skip(1).position(Option::is_none) {
            Some(i) => i + 1,
            None => {
                cc.pending.push(None);
                cc.pending.len() - 1
            }
        };
        cc.pending[slot] = Some(Pending {
            sent_at: now,
            kind,
            unique_id,
            text: parsed.text.clone(),
            formats: parsed.formats.clone(),
        });
        slot as u16
    }

    /// `FUN_140405e00`: frees slot `message_id` and returns the line it held; 0 and unknown slots hold nothing.
    pub(crate) fn free_pending(&self, message_id: u16) -> Option<Pending> {
        let mut cc = self.chat.borrow_mut();
        cc.pending.get_mut(usize::from(message_id)).filter(|_| message_id != 0).and_then(Option::take)
    }

    /// The alien range seeds. **PROVISIONAL**: the client takes a random number; this is a fixed sequence.
    fn next_seed(&self) -> u32 {
        let mut cc = self.chat.borrow_mut();
        let mut x = cc.seed ^ 0x9e37_79b9;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        cc.seed = x;
        x
    }

    /// `FUN_140402720` on a channel of type `kind`, with the player's nav point for `<n>`.
    fn parse_chat(&self, kind: u32, text: &str) -> Parsed {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let (pos, zone) = self.world_state().nav_point;
        parse_input(kind, &wide, (zone, pos[0], pos[2]), || self.next_seed())
    }

    /// The queued events have fired: the channels that went are gone for the scripts too.
    pub(crate) fn chat_leaves_told(&self) {
        self.chat.borrow_mut().left.clear();
    }

    fn has_channel(&self, kind: u32, unique_id: u64) -> bool {
        self.chat.borrow().find(kind, unique_id).is_some()
    }
}

fn chat_text_out(parsed: &Parsed, message_id: u16) -> openstar_wire::ChatTextOut {
    openstar_wire::ChatTextOut {
        text: openstar_wire::WString(parsed.text.clone()),
        formats: parsed.formats.iter().map(wire_format).collect(),
        message_id,
    }
}

/// A parsed format as the wire carries it (`FUN_140085af0`); each body keeps the bits its field has.
pub(crate) fn wire_format(f: &crate::chat_text::Format) -> openstar_wire::ChatFormat {
    use crate::chat_text as t;
    use openstar_wire::{
        ChatFormatArticleId, ChatFormatBody as B, ChatFormatFlag, ChatFormatItemGuid, ChatFormatItemId,
        ChatFormatNavPoint, ChatFormatQuestId, ChatFormatU32,
    };
    let v = f.value;
    let body = match f.kind {
        t::ALIEN => B::Alien(ChatFormatU32 { value: v as u32 }),
        t::ROLE_PLAY => B::RolePlay(ChatFormatFlag { value: false }),
        t::ITEM_ID => B::ItemId(ChatFormatItemId { item_id: v as u32 & 0x3_ffff }),
        t::QUEST => B::QuestId(ChatFormatQuestId { quest_id: v as u16 & 0x7fff }),
        t::ARCHIVE_ARTICLE => B::ArchiveArticle(ChatFormatArticleId { article_id: v as u16 & 0x3fff }),
        t::ITEM_GUID => B::ItemGuid(ChatFormatItemGuid { item_guid: v }),
        t::NAV_POINT => {
            B::NavPoint(ChatFormatNavPoint { map_zone_id: f.nav.0 as u16 & 0x3fff, x: f.nav.1, z: f.nav.2 })
        }
        _ => B::Unknown11(ChatFormatU32 { value: v as u32 }),
    };
    openstar_wire::ChatFormat { start: f.start, end: f.end, body }
}

/// `FUN_140401e40`: a line sent on a channel (module docs).
pub(crate) fn channel_send(lua: &Lua, kind: u32, unique_id: u64, text: &str) {
    let Some(u) = units(lua) else { return };
    if kind == COMMAND_CHANNEL {
        run_command(lua, text);
        return;
    }
    if text.is_empty() {
        return;
    }
    let truncated = |parsed: &Parsed| {
        if !parsed.complete {
            u.fire("ChatResult", vec![EventArg::ChatChannel(kind, unique_id), EventArg::Int(TRUNCATED_TEXT)]);
        }
    };
    if kind == WHISPER || kind == ACCOUNT_WHISPER {
        let (mut name, mut realm, mut message) = whisper_target(text);
        if kind == ACCOUNT_WHISPER {
            let known = if realm.is_empty() {
                let (first, rest) = split_first(text, WHITESPACE).unwrap_or((text, ""));
                (name, message) = (first.to_string(), rest.to_string());
                u.whispered_account(&name)
            } else {
                u.account_character(&name, &realm).then(|| (name.clone(), realm.clone()))
            };
            match known {
                Some(to) => (name, realm) = to,
                None => {
                    u.fire("ChatAccountTellFailed", vec![EventArg::ChatChannel(kind, unique_id), EventArg::Str(name)]);
                    return;
                }
            }
        }
        let parsed = u.parse_chat(kind, &message);
        truncated(&parsed);
        let message_id = u.take_pending_slot(kind, 0, &parsed);
        u.push_request(ClientRequest::ChatWhisperSend(openstar_wire::ChatWhisperSend {
            target_name: openstar_wire::WString::from(name.as_str()),
            target_realm: openstar_wire::WString::from(realm.as_str()),
            text: chat_text_out(&parsed, message_id),
            is_account_whisper: kind == ACCOUNT_WHISPER,
        }));
        return;
    }
    let parsed = u.parse_chat(kind, text);
    truncated(&parsed);
    let message_id = u.take_pending_slot(kind, unique_id, &parsed);
    u.push_request(ClientRequest::ChatSend(openstar_wire::ChatSend {
        channel: openstar_wire::ChatChannelId { r#type: kind as u16, id: unique_id },
        text: chat_text_out(&parsed, message_id),
    }));
}

/// `FUN_14040b680` (as `FUN_140401e40` calls it): a whisper line's target name, realm and message.
pub fn whisper_target(text: &str) -> (String, String, String) {
    let mut work = text.to_string();
    let mut name = String::new();
    if let Some((first, rest)) = split_first(&work, WHITESPACE) {
        name = first.to_string();
        work = rest.to_string();
    }
    let mut second = String::new();
    if let Some((token, rest)) = split_first(&work, WHITESPACE) {
        second = token.to_string();
        work = rest.to_string();
    }
    let (mut last, mut realm) = (String::new(), String::new());
    if let Some((l, r)) = split_first(&second, REALM_DELIMITERS) {
        last = l.to_string();
        realm = r.to_string();
    }
    if !last.is_empty() {
        name = format!("{name} {last}");
    }
    (name, realm, work)
}

/// The text `FUN_14011b780` answers a command nothing handled with (`FUN_14034bdd0(…, 0x16)`), resolved into
/// `Units::ui_texts` by the loader.
pub const UNKNOWN_COMMAND_TEXT: u32 = 0x16;

/// `FUN_14011b780`: runs a line as a slash command (module docs) and returns what it answers: `""`, or the text
/// [`UNKNOWN_COMMAND_TEXT`] when the command is neither in the map nor handled by a `SlashCmd_<command>` handler.
pub(crate) fn run_command(lua: &Lua, text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let Some(u) = units(lua) else { return String::new() };
    let say = u.chat.borrow().say_command.clone();
    let (command, rest) = match text.strip_prefix('/') {
        Some(line) => match split_first(line, WHITESPACE) {
            Some((c, r)) => (c.to_string(), r.to_string()),
            None => return String::new(),
        },
        None => (say, text.to_string()),
    };
    match u.slash_commands().get(&command) {
        Some(SlashTarget::Channel { kind, unique_id }) => channel_send(lua, kind, unique_id, &rest),
        Some(SlashTarget::Emote(row)) => u.emote(row, &rest),
        Some(SlashTarget::Native(native)) => native.run(lua, &u, &rest),
        None => {
            let unknown = u.ui_texts.get(&UNKNOWN_COMMAND_TEXT).cloned().unwrap_or_default();
            drop(u);
            let args = [command.as_str(), rest.as_str()].map(|s| lua.create_string(s).map(Value::String));
            let ran = match args {
                [Ok(a), Ok(b)] => {
                    let args = MultiValue::from_vec(vec![a, b]);
                    crate::host::host(lua).fire_ran(lua, &format!("SlashCmd_{command}"), &args).1
                }
                _ => false,
            };
            if !ran {
                return unknown;
            }
        }
    }
    String::new()
}

/// `FUN_140730dc0`: `ChatSystemLib.SplitInput`.
fn split_input(lua: &Lua, text: &str) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let (mut command, mut message) = (String::new(), String::new());
    if let Some(line) = text.strip_prefix('/') {
        if let Some((c, m)) = split_first(line, WHITESPACE) {
            command = c.to_string();
            message = m.to_string();
        }
        let u = units(lua);
        let commands = u.as_ref().map(|u| u.slash_commands()).unwrap_or_default();
        match commands.channel(&command) {
            Some((kind, id)) => {
                t.set("channelCommand", EventArg::ChatChannel(kind, id).into_value(lua)?)?;
                t.set("bValidCommand", true)?;
            }
            None => {
                if u.as_ref().is_some_and(|u| u.has_channel(COMMAND_CHANNEL, 0)) {
                    t.set("channelCommand", EventArg::ChatChannel(COMMAND_CHANNEL, 0).into_value(lua)?)?;
                }
                let lua_command = crate::host::host(lua).has_handlers(&format!("SlashCmd_{command}"));
                if commands.get(&command).is_some() || lua_command {
                    t.set("bValidCommand", true)?;
                }
            }
        }
    } else {
        message = text.to_string();
    }
    t.set("strCommand", command)?;
    t.set("strMessage", message)?;
    Ok(t)
}

/// `FUN_140731510`: `ChatSystemLib.GetCommands`.
fn commands(lua: &Lua) -> mlua::Result<Table> {
    let mut names: Vec<String> =
        units(lua).map(|u| u.slash_commands().commands.into_values().map(|(n, _)| n).collect()).unwrap_or_default();
    names.extend(
        crate::host::host(lua)
            .events_with_prefix("SlashCmd_")
            .into_iter()
            .map(|e| e["SlashCmd_".len()..].to_string()),
    );
    names.sort();
    let out = lua.create_table()?;
    for n in names {
        out.raw_push(n)?;
    }
    Ok(out)
}

fn got(v: &Value) -> &'static str {
    if matches!(v, Value::Nil) { "no value" } else { v.type_name() }
}

/// `luaL_checkinteger` (`FUN_140056d60`): a number, or a string that converts to one, truncated.
pub(crate) fn check_integer(v: &Value, arg: usize, name: &str) -> mlua::Result<i64> {
    let n = match v {
        Value::Integer(i) => return Ok(*i),
        Value::Number(n) => Some(*n),
        Value::String(s) => s.to_str().ok().and_then(|s| s.trim().parse::<f64>().ok()),
        _ => None,
    };
    n.map(|n| n as i64).ok_or_else(|| {
        mlua::Error::runtime(format!("bad argument #{arg} to '{name}' (number expected, got {})", got(v)))
    })
}

/// `luaL_checkstring`: a string, or a number as Lua formats it.
pub(crate) fn check_string(lua: &Lua, v: Value, arg: usize, name: &str) -> mlua::Result<String> {
    match v {
        Value::String(s) => Ok(s.to_string_lossy()),
        Value::Integer(_) | Value::Number(_) => {
            Ok(lua.coerce_string(v)?.map(|s| s.to_string_lossy()).unwrap_or_default())
        }
        v => Err(mlua::Error::runtime(format!("bad argument #{arg} to '{name}' (string expected, got {})", got(&v)))),
    }
}

/// A local line's arguments: `PostOnChannel`'s and `ChatChannel:Post`'s from argument 2 on.
struct PostLine {
    text: String,
    sender: String,
    unit: Option<u32>,
    bubble: bool,
}

/// Arguments 2..5 (text, sender, unit, bubble): `strSender` defaults to `""`; `unitSource` counts only for a unit
/// the client knows, and only then is `nShowBubble` read (`luaL_checkinteger`).
fn post_line(lua: &Lua, args: MultiValue, name: &str) -> mlua::Result<PostLine> {
    let mut args = args.into_iter();
    let text = check_string(lua, args.next().unwrap_or(Value::Nil), 2, name)?;
    let sender = match args.next().unwrap_or(Value::Nil) {
        Value::Nil => String::new(),
        v => check_string(lua, v, 3, name)?,
    };
    let u = units(lua);
    let unit = match args.next() {
        Some(Value::UserData(ud)) => ud
            .borrow::<crate::unit::LuaUnit>()
            .ok()
            .map(|x| x.0)
            .filter(|&id| u.as_ref().is_some_and(|u| u.get(id).is_some())),
        _ => None,
    };
    let bubble = match (unit, args.next().unwrap_or(Value::Nil)) {
        (Some(_), Value::Nil) | (None, _) => false,
        (Some(_), v) => check_integer(&v, 5, name)? != 0,
    };
    Ok(PostLine { text, sender, unit, bubble })
}

/// `ChatChannel:Post` (`FUN_140692df0`): arguments 2..5 on the channel `(kind, unique_id)`.
fn post_args(lua: &Lua, kind: u32, unique_id: u64, args: MultiValue, name: &str) -> mlua::Result<()> {
    let line = post_line(lua, args, name)?;
    post(lua, kind, unique_id, &line);
    Ok(())
}

/// A local line on an existing channel ([`Units::fire_chat_line`]): the text through the input parse, `bSelf`,
/// `bGM` and `bCrossFaction` false, no realm, presence or report id, and the unit's premium tier (`unit + 0x1b2`,
/// else 0).
fn post(lua: &Lua, kind: u32, unique_id: u64, line: &PostLine) {
    let Some(u) = units(lua) else { return };
    let parsed = u.parse_chat(kind, &line.text);
    let premium = line.unit.and_then(|id| u.get(id).map(|s| s.premium_tier)).unwrap_or(0);
    u.fire_chat_line(&ChatLine {
        kind,
        unique_id,
        unit: line.unit.unwrap_or(0),
        sender: line.sender.clone(),
        text: parsed.text,
        formats: parsed.formats,
        bubble: line.bubble,
        premium_tier: premium,
        ..ChatLine::default()
    });
}

/// What `FUN_1404045c0` puts in a `ChatMessage` event.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ChatLine {
    pub kind: u32,
    pub unique_id: u64,
    /// The speaker's unit id, 0 for none: `unitSource` when the client knows it.
    pub unit: u32,
    pub sender: String,
    pub realm: String,
    pub presence: u32,
    pub text: Vec<u16>,
    pub formats: Vec<crate::chat_text::Format>,
    pub is_self: bool,
    pub gm: bool,
    pub auto_response: bool,
    pub bubble: bool,
    pub cross_faction: bool,
    /// `nReportId`, left out when 0.
    pub report_id: u32,
    pub premium_tier: u8,
}

impl Units {
    /// Keeps the item of a line's link ([`crate::item::LuaItem::Linked`]). **PROVISIONAL**: an item linked again later is
    /// as it was then in the older lines too, where the client's lines keep their own.
    pub(crate) fn keep_linked_item(&self, r: &openstar_wire::ChatFormatItem) {
        let item = crate::item::ItemInstance::from_link(r);
        self.extras.linked_items.borrow_mut().insert(r.item_guid, (item, r.unknown_10));
    }

    /// An item a line linked, and the id of the character that made it.
    pub(crate) fn linked_item(&self, guid: u64) -> Option<(crate::item::ItemInstance, u64)> {
        self.extras.linked_items.borrow().get(&guid).copied()
    }

    /// The name of the character that made a linked item, one of the player's realm, if the client knows it. The client has
    /// "Unknown" (`0x75017`) for one it does not, which the tooltip leaves out.
    pub(crate) fn linked_maker(&self, guid: u64) -> Option<String> {
        let (_, maker) = self.linked_item(guid).filter(|(_, maker)| *maker != 0)?;
        let (realm, _) = self.get(self.player()?)?.character?;
        self.known_name((realm, maker))
    }

    /// The field a link gives its segment (`FUN_140409330`), if what it stands for is known, and whether it gets a segment
    /// also when it is over no text: an item id, quest, article and nav point always, the other items only when known.
    /// An item with its record is that record's, also one of the player's own: no instance (`FUN_1404112e0`).
    fn link_field(&self, f: &crate::chat_text::Format) -> (Option<(&'static str, EventArg)>, bool) {
        use crate::chat_text as t;
        let id = f.value as u32;
        match f.kind {
            t::ITEM_ID => (Some(("uItem", EventArg::KnownItem(id))), true),
            t::QUEST => (self.quest_known(id).then_some(("uQuest", EventArg::Quest(id))), true),
            t::ARCHIVE_ARTICLE => (self.archive_article_known(id).then_some(("uArchiveArticle", EventArg::ArchiveArticle(id))), true),
            t::NAV_POINT => {
                let (zone, x, z) = f.nav;
                let axis = |v: f32| EventArg::Float(v.into());
                let name = self.map_zones().get(zone).filter(|z| z.flags & 1 == 0).map(|z| z.name.clone());
                let point = EventArg::Table(vec![
                    ("tPosition", EventArg::Table(vec![("x", axis(x)), ("y", axis(0.0)), ("z", axis(z))])),
                    ("nMapZoneId", EventArg::Int(zone.into())),
                    ("strZoneName", name.map_or(EventArg::Nil, EventArg::Str)),
                ]);
                (Some(("tNavPoint", point)), true)
            }
            t::ITEM | t::ITEM_GUID | t::ITEM_KEY => {
                let item = match f.kind {
                    t::ITEM_KEY => self.drop_item(id),
                    t::ITEM => EventArg::ItemLinked(f.value),
                    _ if self.item(f.value).is_some() => EventArg::ItemInstance(f.value),
                    _ => EventArg::Nil,
                };
                let known = item != EventArg::Nil;
                (known.then_some(("uItem", item)), known)
            }
            _ => (None, false),
        }
    }

    /// `FUN_1404045c0`: queues `ChatMessage(channel, tMessage)` when the channel exists and its row has no flag
    /// 0x100. `tMessage` (`FUN_1404045c0`'s key order): `bAutoResponse`, `bGM`, `bSelf`, `strSender`, `strRealmName`
    /// (a null realm narrows to `""`: `ChatLog` calls `strRealmName:len()` on every line), `nPresenceState`,
    /// `arMessageSegments` (`{ bAlien, bRolePlay, bProfanity, strText }` each and what its links stand for,
    /// `FUN_140408850` / `FUN_140409860`),
    /// `unitSource` for a unit the client knows, `bShowChatBubble`, `bCrossFaction`, `nReportId` when not 0, and
    /// `nPremiumTier`. The client also writes the line to the chat log file when one is open, and passes type 0x13
    /// lines to a UI object at `manager + 0xd0`: neither is modelled.
    pub(crate) fn fire_chat_line(&self, line: &ChatLine) {
        let flags = {
            let cc = self.chat.borrow();
            let Some(i) = cc.find(line.kind, line.unique_id) else {
                log::debug!(
                    target: "lua::chat",
                    "line on channel ({}, {}) the manager does not have, dropped: {:?}",
                    line.kind,
                    line.unique_id,
                    line.text
                );
                return;
            };
            cc.row(&cc.channels[i]).flags
        };
        if flags & NOT_LISTED != 0 {
            return;
        }
        let segs = segments(&line.text, &line.formats, |f| self.link_field(f).1)
            .into_iter()
            .map(|s| {
                let mut fields = vec![
                    ("bAlien", EventArg::Bool(s.alien)),
                    ("bRolePlay", EventArg::Bool(s.role_play)),
                    ("bProfanity", EventArg::Bool(s.profanity)),
                    ("strText", EventArg::Str(s.text)),
                ];
                fields.extend(s.links.iter().filter_map(|f| self.link_field(f).0));
                EventArg::Table(fields)
            })
            .collect();
        let mut fields = vec![
            ("bAutoResponse", EventArg::Bool(line.auto_response)),
            ("bGM", EventArg::Bool(line.gm)),
            ("bSelf", EventArg::Bool(line.is_self)),
            ("strSender", EventArg::Str(line.sender.clone())),
            ("strRealmName", EventArg::Str(line.realm.clone())),
            ("nPresenceState", EventArg::Int(line.presence.into())),
            ("arMessageSegments", EventArg::List(segs)),
        ];
        if line.unit != 0 && self.get(line.unit).is_some() {
            fields.push(("unitSource", EventArg::Unit(line.unit)));
        }
        fields.extend([
            ("bShowChatBubble", EventArg::Bool(line.bubble)),
            ("bCrossFaction", EventArg::Bool(line.cross_faction)),
        ]);
        if line.report_id != 0 {
            fields.push(("nReportId", EventArg::Int(line.report_id.into())));
        }
        fields.push(("nPremiumTier", EventArg::Int(line.premium_tier.into())));
        self.fire("ChatMessage", vec![EventArg::ChatChannel(line.kind, line.unique_id), EventArg::Table(fields)]);
    }
}

/// `ChatSystemLib.PostOnChannel(eType, strText[, strSender[, unitSource[, nShowBubble]]])` (`FUN_140730980`): puts a
/// line on the chat manager's channel of type `eType` (unique id 0), or on type 4's when there is none (see
/// [`post`]). **PROVISIONAL**: with no channel of either type the client dereferences null; here nothing happens.
/// The event is queued with the other UI events rather than fired inside the call.
fn post_on_channel(lua: &Lua, args: MultiValue) -> mlua::Result<()> {
    let mut args = args.into_iter();
    let kind = check_integer(&args.next().unwrap_or(Value::Nil), 1, "PostOnChannel")? as u32;
    let line = post_line(lua, args.collect(), "PostOnChannel")?;
    let Some(u) = units(lua) else { return Ok(()) };
    let kind = if u.has_channel(kind, 0) { kind } else { SAY };
    drop(u);
    post(lua, kind, 0, &line);
    Ok(())
}

/// `ChatSystemLib.JoinChannel(strName[, strPassword[, nOptions]])` (`FUN_140730c30`): 0x01BA for the custom channel
/// (type 18) of that name. **PROVISIONAL:** a missing password or options reads as `""` / 0, and the options are
/// passed on as the integer given (the spec has the client forward 0 or 1).
fn join_channel(lua: &Lua, args: MultiValue) -> mlua::Result<()> {
    let mut args = args.into_iter();
    let name = check_string(lua, args.next().unwrap_or(Value::Nil), 1, "JoinChannel")?;
    let password = match args.next().unwrap_or(Value::Nil) {
        Value::Nil => String::new(),
        v => check_string(lua, v, 2, "JoinChannel")?,
    };
    let options = match args.next().unwrap_or(Value::Nil) {
        Value::Nil => 0,
        v => check_integer(&v, 3, "JoinChannel")? as u32,
    };
    if let Some(u) = units(lua) {
        u.push_request(ClientRequest::ChatChannelJoin(openstar_wire::ChatChannelJoinRequest {
            channel_type: CUSTOM as u16,
            channel_name: openstar_wire::WString::from(name.as_str()),
            password: openstar_wire::WString::from(password.as_str()),
            options,
        }));
    }
    Ok(())
}

/// `ChatSystemLib`. Natives not built here raise the catalogue's errors.
#[derive(Default)]
pub struct ChatSystemLib;

impl ApiModule for ChatSystemLib {
    fn name(&self) -> &'static str {
        "ChatSystemLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        crate::catalog::set_library_constants(lua, &t, "ChatSystemLib")?;
        t.set("GetEmotes", lua.create_function(|lua, ()| emotes(lua))?)?;
        t.set(
            "PrepareInfractionReport",
            lua.create_function(|lua, id: Value| Ok(crate::incident_report::prepare_for_chat(lua, id)))?,
        )?;
        t.set("GetChannels", lua.create_function(|lua, ()| channels(lua))?)?;
        t.set("PostOnChannel", lua.create_function(post_on_channel)?)?;
        t.set("JoinChannel", lua.create_function(join_channel)?)?;
        t.set(
            "SplitInput",
            lua.create_function(|lua, text: Value| {
                let text = check_string(lua, text, 1, "SplitInput")?;
                split_input(lua, &text)
            })?,
        )?;
        // FUN_140731240: argument 1 as a string; what the command answers is dropped.
        t.set(
            "Command",
            lua.create_function(|lua, text: Value| {
                let text = check_string(lua, text, 1, "Command")?;
                run_command(lua, &text);
                Ok(())
            })?,
        )?;
        t.set("GetCommands", lua.create_function(|lua, ()| commands(lua))?)?;
        Ok(t)
    }
}
