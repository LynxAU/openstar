//! What the server tells the chat manager (`crate::chat`): received lines, the echo of the player's own, results,
//! system lines, the realm's broadcasts and the joinable channels (`spec/protocol/0x01B5`..`0x01DA`, `0x03E1`, `0x075F`).
//!
//! ## Lines
//!
//! - 0x01C8 ChatMessage (`FUN_140402f20`): a line from a sender the friendship manager lists as ignored (type 1,
//!   looked up by character identity when both halves are set) is dropped, and so is an account whisper (34) from
//!   another player who is not on an account friend's character list (`FUN_1405e2090`). A line that is not the
//!   player's own goes into the report ring first (`FUN_140405ac0`: the counter at `+0xe0` goes up by one and is
//!   the line's `nReportId`; the slot keeps the sender's identity, name and text for `PrepareInfractionReport`).
//!   The chat bubble shows when the channel's row has flag 0x10, the speaker is a unit the client knows and the line
//!   is not an auto-response. Then [`Units::fire_chat_line`].
//! - 0x01C2 ChatMessageAccepted (`FUN_140403400`): the pending line of that `message_id` comes back as a 0x01C8 the
//!   client builds itself: on its own channel (a whisper on 6, or 34 for an account whisper), `is_self` set, no
//!   sender identity, the sender name, realm, unit and premium tier from the message, and the local player's
//!   presence (`world + 0x6b28`). The slot is freed whether or not it held a line.
//! - 0x01D3 ChatResult (`FUN_140403850`) frees the slot and fires `ChatResult(channel, eResult)`; 0x01D9
//!   ChatWhisperFailed frees it and fires `ChatTellFailed(channel, strCharacterTo)` on the Whisper or
//!   AccountWhisper channel.
//! - 0x01CA ChatSystemText and 0x01C6 ChatSystemTextId post a line through `FUN_140003890`: no unit, the sender's
//!   `LocalizedText`, the text as it is (no input parse, no formats); an empty text posts nothing.
//! - 0x03E1 RealmBroadcast and 0x075F RealmFirstAchievementAnnounce post on the Realm channel (25) the same way, with
//!   no sender (`Units::realm_broadcast`, `Units::realm_first`). The client posts nothing on the Command channel
//!   (1) itself: its lines come from the addons (`PostOnChannel`) or from 0x01C8.
//!
//! ## Joinable channels
//!
//! 0x01BC ChatChannelJoined (`FUN_1404039f0`) builds a channel the manager does not have yet, when its row has flag
//! 0x80: a custom channel (18) takes the message's name and member flags, a zone-scoped one (row flag 0x400) the chat
//! zone's name (`+0xf8`, `WorldZone.tbl` row `+0xc8`'s own name), and its commands get a number (`FUN_140407990`,
//! [`numbered`]). `ChatJoin(channel)` fires either way. 0x01BF ChatChannelLeft fires `ChatLeave(channel, bKicked,
//! bBanned)` and drops the channel; 0x01DA ChatZoneChanged sets the chat zone, renames the zone-scoped channels and
//! fires `ChatZoneChange(strZoneName)`; 0x01B7 sets the player's member flags (`ChatFlag(channel)`), 0x01B5 fires
//! `ChatAction(channel, eAction, strActor, strActedOn)`, 0x01BB `ChatJoinResult(strChanName, eResult)` and 0x01C0
//! keeps the member list (`ChatList(channel)`).
//!
//! ## Guild channels
//!
//! A guild brings the channels of its type (`FUN_14057b840` -> `FUN_140403e90`), whose unique id is the guild's: Guild (15) and
//! GuildOfficer (16), Society (17) for a circle, WarParty (29) and WarPartyOfficer (30), Community (47); an arena team
//! has none. They are named after the guild (`FUN_140404090` renames them with it) and numbered as the joinable ones,
//! and each new one fires `ChatJoin` (`0x140404056`). They go with the guild, with `ChatLeave(channel, false, false)`
//! (`0x1404041e0`).
//!
//! Profanity: the word filter ([`crate::word_filter`], `spec/rules/word-filter.md`) marks a line's hits as type-7
//! ranges when `chat.filter` or the channel's own flag is on.
//!
//! The item records of 0x01C2 turn a pending line's item guid links (type 9) into full items (type 8).
//!
//! **PROVISIONAL / not built**: the report ring's size (`+0xd8`) is not known, so no slot is reused; a Society channel's number saved
//! in the preferences (`DAT_140c7b310`) is not read; a joined channel's commands are checked against the command map
//! only, not the Lua slash commands (`FUN_1400ec7d0`); the support window's results on channel 19 are not routed.
//!
//! A guild brings both its channels whatever the player's rank may do, the officers' as "$1n Officer" (`0x9cb88`), and one
//! the manager has already is not announced again (`FUN_140403e90`). The events are queued with the other UI events: a channel that went answers its getters until
//! its `ChatLeave` has fired, as the client fires it before it lets the channel go.

use openstar_wire::{AnyMessage, ChatChannelId, ChatFormatBody, WString};

use crate::chat::{
    numbered_commands, Channel, ChatLine, ACCOUNT_WHISPER, CUSTOM, JOINABLE, NOT_LISTED, WHISPER,
};
use crate::chat_text::Format;
use crate::friendship::TYPE_IGNORE;
use crate::incident_report::ChatReportLine;
use crate::ui_event::EventArg;
use crate::unit::Units;

/// `ChatChannel_System`, and the line of a roll there.
const SYSTEM: u32 = 2;
const ROLL_TEXT: u32 = 0x97079;
/// `ChatChannel_AnimatedEmote`.
const ANIMATED_EMOTE: u32 = 0x1b;
/// `ChatChannel_Realm`, where the realm's broadcasts go.
const REALM: u32 = 25;
/// Row flag 0x10: lines on the channel can show a chat bubble.
const BUBBLE: u32 = 0x10;
/// Row flag 0x400: the channel is named after the chat zone.
const ZONE_SCOPED: u32 = 0x400;
/// `ChatChannel_Society`, whose number may come from the preferences.
const SOCIETY: u32 = 0x11;
/// `LocalizedText` "Unknown", a character without a name.
const UNKNOWN_TEXT: u32 = 0x6c;
/// The highest channel number (`FUN_140407990`).
const MAX_NUMBER: u32 = 99;

/// A wire format as the segment builder reads it.
pub(crate) fn format_of(f: &openstar_wire::ChatFormat) -> Format {
    use ChatFormatBody as B;
    let none = (0, 0.0, 0.0);
    let (value, nav) = match &f.body {
        B::Alien(v) | B::Profanity(v) | B::Unknown11(v) => (u64::from(v.value), none),
        B::ItemId(v) => (u64::from(v.item_id), none),
        B::QuestId(v) => (u64::from(v.quest_id), none),
        B::ArchiveArticle(v) => (u64::from(v.article_id), none),
        B::ItemGuid(v) => (v.item_guid, none),
        B::ItemFull(v) => (v.item_guid, none),
        B::NavPoint(v) => (0, (u32::from(v.map_zone_id), v.x, v.z)),
        B::Unknown0(_) | B::RolePlay(_) | B::Unknown3(_) => (0, none),
    };
    Format { kind: f.body.tag(), start: f.start, end: f.end, value, nav }
}

/// "$1n Officer", the name of a guild's second channel.
const OFFICER_TEXT: u32 = 0x9cb88;

/// The chat channels a guild of `kind` (`GuildLib.GuildType_*`) brings, that of all its members first.
fn guild_channel_types(kind: u32) -> &'static [u32] {
    match kind {
        1 => &[0xf, 0x10],
        2 => &[SOCIETY],
        3 => &[0x1d, 0x1e],
        7 => &[0x2f],
        _ => &[],
    }
}

fn channel_arg(c: &ChatChannelId) -> EventArg {
    EventArg::ChatChannel(u32::from(c.r#type), c.id)
}

impl Units {
    /// The chat messages; `false` for any other message.
    pub(crate) fn apply_chat(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::ChatMessage(m) => self.chat_message(m),
            AnyMessage::ChatMessageAccepted(m) => self.chat_accepted(m),
            AnyMessage::ChatResult(m) => {
                self.free_pending(m.message_id);
                if self.chat_flags(&m.channel).is_some_and(|f| f & NOT_LISTED == 0) {
                    self.fire("ChatResult", vec![channel_arg(&m.channel), EventArg::Int(m.result.into())]);
                }
            }
            AnyMessage::ChatWhisperFailed(m) => {
                self.free_pending(m.message_id);
                let kind = if m.is_account_whisper { ACCOUNT_WHISPER } else { WHISPER };
                if self.chat.borrow().find(kind, 0).is_some() {
                    self.fire(
                        "ChatTellFailed",
                        vec![EventArg::ChatChannel(kind, 0), EventArg::Str(m.target_name.to_string_lossy())],
                    );
                }
            }
            AnyMessage::ChatSystemText(m) => {
                let sender = self.chat_text(m.sender_text_id);
                self.system_line(u32::from(m.channel.r#type), m.channel.id, m.text.0.clone(), sender);
            }
            AnyMessage::ChatSystemTextId(m) => {
                if m.text_id != 0 {
                    let text = self.chat_text(m.text_id).encode_utf16().collect();
                    let sender = self.chat_text(m.sender_text_id);
                    self.system_line(u32::from(m.channel.r#type), m.channel.id, text, sender);
                }
            }
            AnyMessage::UnitEmote(m) if m.silent => return false,
            AnyMessage::UnitEmote(m) => self.emote_line(m.unit_id, m.emote_id.into(), m.target_unit_id, m.has_target),
            AnyMessage::RandomRollResult(m) => self.random_roll_result(m),
            AnyMessage::RealmBroadcast(m) => self.realm_broadcast(m),
            AnyMessage::RealmFirstAchievementAnnounce(m) => self.realm_first(m),
            AnyMessage::ChatChannelJoined(m) => self.chat_joined(m),
            AnyMessage::ChatChannelLeft(m) => self.chat_left(m),
            AnyMessage::ChatZoneChanged(m) => self.chat_zone_changed(u32::from(m.zone_id)),
            AnyMessage::ChatChannelMemberFlags(m) => {
                let found = {
                    let mut cc = self.chat.borrow_mut();
                    let i = cc.find(u32::from(m.channel.r#type), m.channel.id);
                    i.map(|i| cc.channels[i].member_flags = m.member_flags).is_some()
                };
                if found {
                    self.fire("ChatFlag", vec![channel_arg(&m.channel)]);
                }
            }
            AnyMessage::ChatChannelAction(m) => {
                if self.chat_flags(&m.channel).is_some() {
                    self.fire(
                        "ChatAction",
                        vec![
                            channel_arg(&m.channel),
                            EventArg::Int(m.action.into()),
                            EventArg::Str(m.actor_name.to_string_lossy()),
                            EventArg::Str(m.target_name.to_string_lossy()),
                        ],
                    );
                }
            }
            AnyMessage::ChatChannelJoinResult(m) => self.fire(
                "ChatJoinResult",
                vec![EventArg::Str(m.name.to_string_lossy()), EventArg::Int(m.result.into())],
            ),
            AnyMessage::ChatChannelMemberList(m) => {
                let found = {
                    let mut cc = self.chat.borrow_mut();
                    let i = cc.find(u32::from(m.channel.r#type), m.channel.id);
                    i.map(|i| {
                        cc.channels[i].members = m
                            .member_names
                            .iter()
                            .zip(m.member_flags.iter().copied().chain(std::iter::repeat(0)))
                            .map(|(n, f)| (n.to_string_lossy(), f))
                            .collect();
                    })
                    .is_some()
                };
                if found {
                    self.fire("ChatList", vec![channel_arg(&m.channel)]);
                }
            }
            _ => return false,
        }
        true
    }

    /// 0x03E1 RealmBroadcast in the world (`0x1403ec722`): tier 0 fires `RealmBroadcastTierHigh(text)`, tier 1
    /// `RealmBroadcastTierMedium(text)`, then every tier's text goes on the Realm channel (25) with no sender.
    fn realm_broadcast(&self, m: &openstar_wire::RealmBroadcast) {
        let event = match m.tier {
            0 => Some("RealmBroadcastTierHigh"),
            1 => Some("RealmBroadcastTierMedium"),
            _ => None,
        };
        if let Some(event) = event {
            self.fire(event, vec![EventArg::Str(m.text.to_string_lossy())]);
        }
        self.system_line(REALM, 0, m.text.0.clone(), String::new());
    }

    /// 0x075F RealmFirstAchievementAnnounce (`FUN_1403f38b0`): for an `Achievement.tbl` row, text 0x8361e (0x8361f for
    /// a guild) formatted with the achiever's name as a literal (text 0x6c, "Unknown", when it is empty) and the row's
    /// title (`+0x14`) goes on the Realm channel (25) with no sender, then `RealmFirstAchievementAnnounce(
    /// nAchievementId, bGuild, strName, strMessage)` fires. An unknown row does nothing.
    fn realm_first(&self, m: &openstar_wire::RealmFirstAchievementAnnounce) {
        let id = u32::from(m.achievement_id);
        let title_id = {
            let a = self.achievements.borrow();
            let Some(row) = a.rows.get(&id) else { return };
            row.texts[0]
        };
        let title = self.achievements.borrow().texts.get(&title_id).cloned().unwrap_or_else(|| self.chat_text(title_id));
        let mut name = m.achiever_name.to_string_lossy();
        if name.is_empty() {
            name = self.unknown_name();
        }
        let template = self.chat_text(if m.is_guild { 0x8361f } else { 0x8361e });
        let args = [
            crate::weasel::Arg { name: Some(name.clone()), literal: true, ..Default::default() },
            crate::weasel::Arg { name: Some(title), ..Default::default() },
        ];
        let text = crate::weasel::format(&template, &args, None);
        self.system_line(REALM, 0, text.encode_utf16().collect(), String::new());
        self.fire(
            "RealmFirstAchievementAnnounce",
            vec![EventArg::Int(id.into()), EventArg::Bool(m.is_guild), EventArg::Str(name), EventArg::Str(text)],
        );
    }

    /// "Unknown", for a character the client has no name of.
    pub(crate) fn unknown_name(&self) -> String {
        self.chat_text(UNKNOWN_TEXT)
    }

    /// The chat channel of all of a guild's members (`FUN_140580040`), when the manager has it.
    pub(crate) fn guild_channel(&self, guild: u64) -> Option<(u32, u64)> {
        let kind = *guild_channel_types(self.guilds().get(guild)?.kind).first()?;
        self.chat.borrow().find(kind, guild).map(|_| (kind, guild))
    }

    /// `FUN_140403e90` for each channel of guild `guild` (module docs).
    pub(crate) fn join_guild_channels(&self, guild: u64) {
        let Some((kinds, name)) = self.guilds().get(guild).map(|g| (guild_channel_types(g.kind), g.name.clone())) else {
            return;
        };
        for (i, &kind) in kinds.iter().enumerate() {
            // Until the guild is renamed the officers' channel is "<guild> Officer".
            let name =
                if i == 0 { name.clone() } else { String::from_utf16_lossy(&self.guild_text(OFFICER_TEXT, &name)) };
            let mut channel = {
                let cc = self.chat.borrow();
                let Some(row) = cc.row_index(kind).filter(|_| cc.find(kind, guild).is_none()) else { continue };
                Channel { name, ..Channel::new(row, &cc.rows[row], guild) }
            };
            self.number_channel(&mut channel, 0);
            self.add_channel(channel);
            self.fire("ChatJoin", vec![EventArg::ChatChannel(kind, guild)]);
        }
    }

    /// The channels of a guild the player is no longer in go.
    pub(crate) fn leave_guild_channels(&self, guild: u64) {
        let kinds = self.guilds().get(guild).map_or(&[][..], |g| guild_channel_types(g.kind));
        for &kind in kinds {
            let at = self.chat.borrow().find(kind, guild);
            if let Some(at) = at {
                self.chat.borrow_mut().take_out(at);
                self.fire(
                    "ChatLeave",
                    vec![EventArg::ChatChannel(kind, guild), EventArg::Bool(false), EventArg::Bool(false)],
                );
            }
        }
    }

    /// `FUN_140404090`: a guild's new name on its channels.
    pub(crate) fn name_guild_channels(&self, guild: u64, name: &str) {
        let kinds = self.guilds().get(guild).map_or(&[][..], |g| guild_channel_types(g.kind));
        let mut cc = self.chat.borrow_mut();
        for &kind in kinds {
            if let Some(at) = cc.find(kind, guild) {
                cc.channels[at].name = name.to_string();
            }
        }
    }

    /// Puts a channel in its place in the manager's order (`FUN_140407590`).
    fn add_channel(&self, channel: Channel) {
        let mut cc = self.chat.borrow_mut();
        let key = |cc: &crate::chat::ChatChannels, c: &Channel| (cc.row(c).id, c.unique_id);
        let new = key(&cc, &channel);
        let at = cc.channels.iter().position(|c| key(&cc, c) > new).unwrap_or(cc.channels.len());
        cc.channels.insert(at, channel);
    }

    /// The row flags of the channel `c` names, `None` when the manager has no such channel.
    fn chat_flags(&self, c: &ChatChannelId) -> Option<u32> {
        let cc = self.chat.borrow();
        cc.find(u32::from(c.r#type), c.id).map(|i| cc.row(&cc.channels[i]).flags)
    }

    /// `LocalizedText` `id`, empty for 0 or an id with no text (`FUN_14034bdd0`).
    pub(crate) fn chat_text(&self, id: u32) -> String {
        if id == 0 {
            return String::new();
        }
        let lookup = self.chat.borrow().text.clone();
        lookup.and_then(|t| t(id)).unwrap_or_default()
    }

    /// `FUN_140003890` with no unit: a line on `(kind, unique_id)` as it is, no input parse or formats; an empty
    /// text posts nothing.
    pub(crate) fn system_line(&self, kind: u32, unique_id: u64, text: Vec<u16>, sender: String) {
        if text.is_empty() {
            return;
        }
        self.fire_chat_line(&ChatLine {
            kind,
            unique_id,
            sender,
            text,
            ..ChatLine::default()
        });
    }

    /// `FUN_140402f20`'s profanity pass: when the `chat.filter` console variable is on, or the line's channel is one
    /// the manager has with its own profanity flag (`+0x04` bit 0, `ChatChannel:SetProfanity`) set, each hit of the
    /// word filter's chat set becomes a profanity range (type 7) over the word, its value the client clock. The
    /// client also filters every line in the Chinese game mode (`DAT_140c635f0 + 0x1708`); Openstar is the West build.
    fn profanity_ranges(&self, channel: &ChatChannelId, text: &[u16]) -> Vec<crate::chat_text::Format> {
        let cc = self.chat.borrow();
        let Some(filter) = cc.word_filter.clone() else { return Vec::new() };
        // `chat.filter` (`DAT_140c45f50`, per settings layer, default on).
        let cvar = cc.filter_cvar;
        let own = cc.find(u32::from(channel.r#type), channel.id).is_some_and(|i| cc.channels[i].profanity);
        drop(cc);
        if !cvar && !own {
            return Vec::new();
        }
        let clock = u64::from(self.clock());
        filter
            .find(crate::word_filter::CHAT, text)
            .into_iter()
            .map(|(start, len)| crate::chat_text::Format {
                kind: crate::chat_text::PROFANITY,
                start: start as u16,
                end: (start + len) as u16,
                value: clock,
                ..Default::default()
            })
            .collect()
    }

    /// `FUN_140402f20` (module docs).
    fn chat_message(&self, m: &openstar_wire::ChatMessage) {
        let identity = (m.sender.realm_id, m.sender.character_id);
        let kind = u32::from(m.channel.r#type);
        {
            let friends = self.friendships.borrow();
            if identity.0 != 0 && identity.1 != 0 {
                let ignored = friends.friends.iter().find(|f| {
                    (f.character.realm_id, f.character.character_id) == identity
                });
                if ignored.is_some_and(|f| f.kind == TYPE_IGNORE) {
                    return;
                }
            }
            if kind == ACCOUNT_WHISPER && !m.is_self {
                let known = friends.accounts.iter().flat_map(|a| &a.characters).any(|c| {
                    (c.identity.realm_id, c.identity.character_id) == identity
                });
                if !known {
                    return;
                }
            }
        }
        let flags = self.chat_flags(&m.channel);
        let report_id = if m.is_self {
            0
        } else {
            self.report_id(identity, m.sender_name.to_string_lossy(), m.text.text.to_string_lossy())
        };
        let bubble = flags.is_some_and(|f| f & BUBBLE != 0)
            && m.unit_id != 0
            && self.get(m.unit_id).is_some()
            && !m.is_auto_response;
        for f in &m.text.formats {
            if let ChatFormatBody::ItemFull(item) = &f.body {
                self.keep_linked_item(item);
            }
        }
        let mut formats: Vec<_> = m.text.formats.iter().map(format_of).collect();
        formats.extend(self.profanity_ranges(&m.channel, &m.text.text.0));
        self.fire_chat_line(&ChatLine {
            kind,
            unique_id: m.channel.id,
            unit: m.unit_id,
            sender: m.sender_name.to_string_lossy(),
            realm: m.sender_realm.to_string_lossy(),
            presence: m.presence_state.into(),
            text: m.text.text.0.clone(),
            formats,
            is_self: m.is_self,
            gm: m.is_gm,
            auto_response: m.is_auto_response,
            bubble,
            cross_faction: m.text.cross_faction,
            report_id,
            premium_tier: m.premium_tier,
        });
    }

    /// `FUN_140403400` (module docs).
    fn chat_accepted(&self, m: &openstar_wire::ChatMessageAccepted) {
        let Some(p) = self.free_pending(m.message_id) else { return };
        let with_record = |f: &Format| {
            let mut f = crate::chat::wire_format(f);
            if let openstar_wire::ChatFormatBody::ItemGuid(g) = &f.body {
                if let Some(item) = m.items.iter().find(|i| i.item_guid == g.item_guid) {
                    f.body = openstar_wire::ChatFormatBody::ItemFull(item.clone());
                }
            }
            f
        };
        let presence = self.friendships.borrow().personal.presence;
        let echo = openstar_wire::ChatMessage {
            channel: ChatChannelId { r#type: p.kind as u16, id: p.unique_id },
            is_gm: m.is_gm,
            is_self: true,
            is_auto_response: false,
            sender: Default::default(),
            sender_name: m.sender_name.clone(),
            sender_realm: m.sender_realm.clone(),
            presence_state: presence as u8,
            text: openstar_wire::ChatText {
                text: WString(p.text),
                formats: p.formats.iter().map(with_record).collect(),
                cross_faction: false,
                message_id: 0,
            },
            unit_id: m.unit_id,
            premium_tier: m.premium_tier,
        };
        self.chat_message(&echo);
    }

    /// `FUN_140405ac0`: keeps a line to report it by, and gives its id.
    fn report_id(&self, character: (u16, u64), name: String, text: String) -> u32 {
        let id = {
            let mut cc = self.chat.borrow_mut();
            cc.last_report_id = cc.last_report_id.wrapping_add(1);
            cc.last_report_id
        };
        self.add_chat_report_line(id, ChatReportLine { character, name, text });
        id
    }

    /// The end of `FUN_1404739b0`: the line of an emote on the AnimatedEmote channel, with the unit that makes it as `self` and
    /// the one it is made at as `target`, in the words for who the player is of the two. Nothing for a character on the
    /// ignore list, nor for a row that changes how a unit stands while it rides. Another player's line can be reported.
    ///
    /// **PROVISIONAL**: how the player's own and a creature's line goes out (`FUN_140474b80`) is not read; it is taken as the
    /// unit's line without a bubble.
    pub(crate) fn emote_line(&self, unit: u32, emote: u32, target: u32, has_target: bool) {
        let Some(row) = self.chat.borrow().emote_rows.iter().find(|r| r.id == emote).copied() else { return };
        let Some((name, character, rides, premium_tier)) =
            self.get(unit).map(|u| (u.name.clone(), u.character, u.riding.0 != 0, u.premium_tier))
        else {
            return;
        };
        if row.stands && rides || self.friendship_with(unit) == Some(TYPE_IGNORE) {
            return;
        }
        let own = self.player() == Some(unit);
        let pick = |(own_text, all): (u32, u32)| if own { own_text } else { all };
        let known = self.get(target).is_some();
        let text = match () {
            _ if !has_target => pick(row.alone),
            _ if !known => pick(row.not_found),
            _ if target == unit => pick(row.at_self),
            _ if own => row.at.0,
            _ if self.player() == Some(target) => row.at.1,
            _ => row.at.2,
        };
        let mut args = vec![self.unit_text_arg(unit, "self")];
        if has_target && known {
            args.push(self.unit_text_arg(target, "target"));
        }
        let line = self.format_args(&self.chat_text(text), &args);
        if line.is_empty() {
            return;
        }
        let who = character.filter(|&(realm, id)| !own && realm != 0 && id != 0);
        let report_id = who.map_or(0, |who| self.report_id(who, name.clone(), line.clone()));
        let text = line.encode_utf16().collect();
        self.fire_chat_line(&ChatLine {
            kind: ANIMATED_EMOTE,
            unit,
            sender: name,
            text,
            is_self: own,
            report_id,
            premium_tier,
            ..ChatLine::default()
        });
    }

    /// 0x071C (`FUN_14040aa40`): "%s rolls %d (%d-%d) " on the System channel, the name the player's or a member's of their
    /// primary group. **PROVISIONAL**: nothing for anybody else.
    fn random_roll_result(&self, m: &openstar_wire::RandomRollResult) {
        let who = (m.roller.realm_id, m.roller.character_id);
        let own = self.player().and_then(|p| self.get(p).filter(|p| p.character == Some(who)).map(|p| p.name.clone()));
        let Some(name) = own.or_else(|| self.groups().primary_member_name(who)) else { return };
        let line = self.chat_text(ROLL_TEXT).replacen("%s", &name, 1);
        let line = [m.roll_result, m.min_roll, m.max_roll].iter().fold(line, |l, n| l.replacen("%d", &n.to_string(), 1));
        self.system_line(SYSTEM, 0, line.encode_utf16().collect(), String::new());
    }

    /// `FUN_1404039f0` (module docs).
    fn chat_joined(&self, m: &openstar_wire::ChatChannelJoined) {
        let (kind, unique_id) = (u32::from(m.channel.r#type), m.channel.id);
        if self.chat.borrow().find(kind, unique_id).is_none() {
            let mut channel = {
                let cc = self.chat.borrow();
                let Some(row) = cc.row_index(kind) else { return };
                let r = &cc.rows[row];
                if r.flags & JOINABLE == 0 {
                    return;
                }
                let mut c = Channel::new(row, r, unique_id);
                if kind == CUSTOM {
                    c.member_flags = m.member_flags;
                    c.name = m.name.to_string_lossy();
                }
                if r.flags & ZONE_SCOPED != 0 {
                    c.zone_name = self.chat_zone_name(cc.zone);
                }
                c
            };
            self.number_channel(&mut channel, m.unknown_20);
            self.add_channel(channel);
        }
        self.fire("ChatJoin", vec![EventArg::ChatChannel(kind, unique_id)]);
    }

    /// `FUN_140407990`: the channel's number. The one the server asked for, when it fits; then, except for Society
    /// and Custom channels, none; then the lowest of 1..99 that fits ([`numbered_commands`]).
    fn number_channel(&self, channel: &mut Channel, requested: u32) {
        let kind = self.chat.borrow().row(channel).id;
        if requested != 0 && self.try_number(channel, requested) {
            return;
        }
        if kind != SOCIETY && kind != CUSTOM && self.try_number(channel, 0) {
            return;
        }
        for n in 1..=MAX_NUMBER {
            if self.try_number(channel, n) {
                return;
            }
        }
    }

    /// `FUN_140407600`: gives the channel its commands with number `n` unless one of them is a command already.
    fn try_number(&self, channel: &mut Channel, n: u32) -> bool {
        let row = self.chat.borrow().row(channel).clone();
        let names = numbered_commands(&row, n);
        let taken = self.slash_commands();
        if names.iter().filter(|s| !s.is_empty()).any(|s| taken.get(s).is_some()) {
            return false;
        }
        let [command, abbreviation, alt0, alt1, uni0, uni1] = names;
        channel.command = command;
        channel.abbreviation = abbreviation;
        channel.alternates = [alt0, alt1];
        channel.universal = [uni0, uni1];
        true
    }

    /// 0x01BF (`ChatChannelLeft`): only for a joinable channel.
    fn chat_left(&self, m: &openstar_wire::ChatChannelLeft) {
        let (kind, unique_id) = (u32::from(m.channel.r#type), m.channel.id);
        {
            let mut cc = self.chat.borrow_mut();
            let Some(i) = cc.find(kind, unique_id) else { return };
            if cc.row(&cc.channels[i]).flags & JOINABLE == 0 {
                return;
            }
            cc.take_out(i);
        }
        self.fire(
            "ChatLeave",
            vec![EventArg::ChatChannel(kind, unique_id), EventArg::Bool(m.reason == 1), EventArg::Bool(m.reason == 2)],
        );
    }

    /// 0x01DA (`ChatZoneChanged`).
    fn chat_zone_changed(&self, zone: u32) {
        let name = self.chat_zone_name(zone);
        {
            let mut cc = self.chat.borrow_mut();
            cc.zone = zone;
            let zoned: Vec<usize> = (0..cc.channels.len())
                .filter(|&i| cc.row(&cc.channels[i]).flags & ZONE_SCOPED != 0)
                .collect();
            for i in zoned {
                cc.channels[i].zone_name = name.clone();
            }
        }
        self.fire("ChatZoneChange", vec![EventArg::Str(name)]);
    }

    /// `WorldZone.tbl` row `zone`'s own name (`FUN_14024db80`, then its `localizedTextIdName`); `""` for none.
    fn chat_zone_name(&self, zone: u32) -> String {
        self.world_zones.get(&zone).map(|r| r.name.clone()).unwrap_or_default()
    }
}
