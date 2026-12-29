//! The mail system (`world + 0x6bc8`, `spec/protocol/_MAIL.md`): the inbox and `MailSystemLib` (preloaded,
//! `FUN_1406b5f60`) with the `Game.MailSystem` message objects.
//!
//! The inbox (`+0x20`, count `+0x28`) is kept in descending mail id order (`FUN_140629a50`, searched by
//! `FUN_140629af0`). 0x05A3 MailList (`FUN_14062a340` → `FUN_140629c20`) inserts each mail whose id is not there yet
//! and ignores the rest; 0x05A7 MailRemoved takes one out.
//!
//! - `GetInbox` (`FUN_1406b45e0`): the inbox in that order, as message objects (`FUN_1406b5ed0`), which hold the
//!   mail id and look the mail up again on each call.
//! - `IsThereUnreadMail` (`FUN_1406b4c70`): whether any mail lacks flag 0x02.
//! - `is` (`FUN_1406b5d90`): whether a value is a message object.
//! - `Game.MailSystem:GetIdStr` (`FUN_1406b4420`): the held id as `%I64u`, whether or not the mail is still there.
//! - `AtMailbox` (`FUN_1406b4da0` → `FUN_1406b4cf0`): whether the nearest mailbox (`+0x00`) is a known mailbox
//!   unit in range; see [`at_mailbox`].
//! - `GetSendCost` (`FUN_1406b4f70` → `FUN_1403e0630`): the credits a mail costs to send; see [`send_cost`].
//! - `MarkMultipleMessagesAsRead` (`FUN_1406b5a40` → `FUN_14062b0b0`): marks mails read and sends 0x0122; see
//!   [`Units::mark_mails_read`].
//! - `TakeAllAttachmentsFromMultipleMessages` (`FUN_1406b56f0` → `FUN_14062aa70`): sends 0x0125 for the listed
//!   mails; see [`Units::take_all_attachments`].
//! - `DeleteMultipleMessages` (`FUN_1406b53a0` → `FUN_14062ad80`): sends 0x011E for the listed mails; see
//!   [`delete_multiple`] and [`Units::delete_mails`].
//! - `GetItemFromInventoryId` (`FUN_1406b46d0`): the player's item at an inventory id; see [`item_from_inventory_id`].
//!
//! - `GetSubjectCharacterLimit` (`0x1406b4f10`) 49, `GetRealmCharacterLimit` (`0x1406b4eb0`) 50,
//!   `GetNameCharacterLimit` (`0x1406b4e80`) 32, `GetMessageCharacterLimit` (`0x1406b4ee0`) 499 and
//!   `GetAttachmentMaxCount` (`0x1406b4f40`) 10: constants.
//!
//! The message methods (`0x140b700b0`): `GetMessageInfo` (`FUN_1406b43c0`), `GetExpirationTime` (`FUN_1406b44c0`),
//! `GetSenderType` (`FUN_1406b4550`), `TakeAllAttachments` / `MarkAsRead` / `DeleteMessage` (`FUN_1406b4770` /
//! `be0` / `de0`: the lists' functions with the one id, which for a value that is not a message is 0),
//! `TakeAttachment` (`FUN_1406b4ad0`), `ReturnToSender` (`FUN_1406b4810`), `TakeMoney` (`FUN_1406b4b60`), `PayCoD`
//! (`FUN_1406b4ba0`) and `PrepareInfractionReport` (`FUN_1406b4850`).
//!
//! The server's messages fire: 0x05A3 `AvailableMail(arIds, bNew)` and, for a new one, `AlertMailInfo(tInfo)`; 0x05A7
//! `UnavailableMail(arIds)`; 0x05A2 and 0x05A8 `MailResult(eResult)` or, when they change a mail, `RefreshMail(strId)`;
//! 0x0566 `ItemDeprecationAlert({ mailAlert })`. A sender whose name is not known is asked for with 0x0597 as
//! `GetMessageInfo` meets it, and `RefreshMail` fires once the answer is here (`FUN_14062a080`).
//!
//! The nearest mailbox is looked for when it is asked for, among the units the host gave places
//! ([`Units::set_unit_positions`]), instead of each world tick.

use mlua::{Lua, MultiValue, Table, UserData, UserDataMethods, Value};
use openstar_wire::{AnyMessage, MailEntry, MailPayCod, MailReturn, MailTakeAttachment, MailTakeMoney};

use crate::incident_report::{IncidentReport, LuaIncidentReport, SOURCE_MAIL, UNKNOWN_TEXT};
use crate::item::{LuaItem, LOOKUP_LOCATIONS};
use crate::module::ApiModule;
use crate::money::Money;
use crate::reward_rotation::SendLimit;
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};
use crate::weasel::Arg;

/// Mail flag 0x02: read.
const READ: u32 = 0x02;
/// Mail flags 0x04 saved, 0x08 not returnable, 0x20 never expires, 0x40 a gift.
const SAVED: u32 = 0x04;
const NOT_RETURNABLE: u32 = 0x08;
const NO_EXPIRY: u32 = 0x20;
const GIFT: u32 = 0x40;

/// The most attachments a mail shows (`FUN_1406b33f0`).
const MOST_ATTACHMENTS: usize = 10;
/// `FILETIME` ticks in a day (`FUN_1401e82f0`).
const DAY_TICKS: f64 = 864_000_000_000.0;
/// `Money.CodeEnumCurrencyType`s a gift may be in; any other is credits (`FUN_1406b33f0`).
const GIFT_CURRENCIES: std::ops::RangeInclusive<u8> = 1..=14;
/// 0x0597's `lookup_type` for a name alone, as `FUN_1406b33f0` asks.
const LOOKUP_NAME: u8 = 0;
/// `LocalizedText` of a mail's infraction report, over its subject and body (`FUN_1406b4850`).
const REPORT_TEXT: u32 = 0x986c6;

/// `GameLib.CodeEnumGenericError` 64, `Mail_Busy`: what `MailResult` gives when the rate limit drops a request.
pub const MAIL_BUSY: i64 = 0x40;
/// `GameLib.CodeEnumGenericError` 161, `Mail_LevelRequirement`: the player is below the level taking all needs.
pub const MAIL_LEVEL_REQUIREMENT: i64 = 0xa1;
/// `Mail_DoesNotExist` and `Mail_CannotReturn`, `ReturnToSender`'s refusals.
pub const MAIL_DOES_NOT_EXIST: i64 = 0x47;
pub const MAIL_CANNOT_RETURN: i64 = 0x77;
/// `GameFormula.tbl` row whose `dataint0` is the level `FUN_14062aa70` asks for (`FUN_140200220(0x939)`), 3 without
/// the row.
const TAKE_ALL_LEVEL_FORMULA: u32 = 0x939;
const MISSING_TAKE_ALL_LEVEL: u32 = 3;

/// A mail of the inbox.
#[derive(Debug, Clone)]
pub struct Mail {
    entry: MailEntry,
    /// `mail + 0x70`: when it expires, a `FILETIME`; `None` without a wall clock, and then the days are as received.
    deadline: Option<u64>,
}

impl std::ops::Deref for Mail {
    type Target = MailEntry;

    fn deref(&self) -> &MailEntry {
        &self.entry
    }
}

impl Mail {
    /// The days left at `now` (`FUN_1401e83a0`), below 0 once it has expired.
    fn days_left(&self, now: Option<u64>) -> f32 {
        match (self.deadline, now) {
            (Some(deadline), Some(now)) => (deadline.wrapping_sub(now) as i64 as f64 / DAY_TICKS) as f32,
            _ => self.entry.expiry_days,
        }
    }
}

/// The mail system (`world + 0x6bc8`): the nearest mailbox, the request rate limit and the inbox, in descending mail
/// id order.
#[derive(Debug)]
pub struct Inbox {
    /// `+0x00` / `+0x04`: the nearest mailbox unit in range and its edge-to-edge distance, `None` when there is none
    /// (`spec/protocol/_MAIL.md` §2.2), as [`Units::set_nearest_mailbox`] gave it.
    nearest_mailbox: Option<(u32, f32)>,
    /// `+0x08..+0x18`: the rate limit the mail requests pass (see [`mail_limit`]).
    limit: SendLimit,
    /// `+0x20`, count `+0x28`.
    mails: Vec<Mail>,
    /// `+0x30`: the unread mail that came last, 0 for none.
    last_unread: u64,
    /// `+0x38`, count `+0x40`: the mails 0x0566 named before 0x05A3 brought them.
    deprecated: Vec<u64>,
    /// The mails waiting for their sender's name, by the character 0x0597 asked for.
    unnamed: Vec<((u16, u64), Vec<u64>)>,
}

impl Default for Inbox {
    fn default() -> Inbox {
        Inbox { nearest_mailbox: None, limit: mail_limit(0), mails: Vec::new(), last_unread: 0, deprecated: Vec::new(), unnamed: Vec::new() }
    }
}

/// The mail system's rate limit as `CWorld::CWorld` (`FUN_1403e1400`, `0x1403e1c2a..0x1403e1c84`) sets it up at
/// `clock` (`spec/protocol/_MAIL.md` §3.1): the window starts 51000 ms back (`+0x08`), no requests in it (`+0x0c`),
/// a new window after 51000 ms (`+0x10`), at most 51 requests (`+0x14`) per 1000 ms window (`+0x18`). The check in
/// `FUN_14062a5f0` is [`SendLimit::allow`]'s.
pub fn mail_limit(clock: u32) -> SendLimit {
    SendLimit { start: clock.wrapping_sub(51_000), count: 0, reset_ms: 51_000, max: 51, window_ms: 1_000 }
}

impl Inbox {
    /// The mails, newest id first.
    pub fn mails(&self) -> &[Mail] {
        &self.mails
    }

    /// The mail `id` names (`FUN_140629af0`).
    pub fn mail(&self, id: u64) -> Option<&Mail> {
        self.position(id).ok().map(|at| &self.mails[at])
    }

    /// `FUN_14062a230` / `FUN_14079fe80`: a mail something was taken of is read and cannot go back.
    fn taken_from(&mut self, id: u64, take: impl FnOnce(&mut MailEntry)) -> bool {
        let Ok(at) = self.position(id) else { return false };
        let mail = &mut self.mails[at].entry;
        take(mail);
        mail.flags |= READ | NOT_RETURNABLE;
        true
    }

    fn position(&self, id: u64) -> Result<usize, usize> {
        self.mails.binary_search_by(|m| id.cmp(&m.mail_id))
    }
}

impl Units {
    /// The inbox.
    pub fn inbox(&self) -> std::cell::Ref<'_, Inbox> {
        self.mail.borrow()
    }

    /// Sets the nearest mailbox (`world + 0x6bc8`) and its edge-to-edge distance by hand, over the search
    /// ([`Units::nearest_mailbox`]).
    pub fn set_nearest_mailbox(&self, mailbox: Option<(u32, f32)>) {
        self.mail.borrow_mut().nearest_mailbox = mailbox;
    }

    /// The nearest mailbox (`world + 0x6bc8` / `+0x6bcc`): the closest non-hostile kind-12 unit whose edge is within
    /// `GameFormula` 237's range of the player's (`FUN_14062a160`, `FUN_14062b670`).
    pub fn nearest_mailbox(&self) -> Option<(u32, f32)> {
        if let Some(set) = self.mail.borrow().nearest_mailbox {
            return Some(set);
        }
        let player = self.player()?;
        let range = mailbox_range(self);
        let at = self.unit_position(player)?;
        self.positions_near(at, range + MAILBOX_MARGIN)
            .into_iter()
            .filter(|&(id, _)| self.get(id).is_some_and(|u| u.kind == MAILBOX_KIND) && self.disposition(id, player) > 0)
            .filter_map(|(id, _)| Some((id, self.edge_distance(id)?)))
            .filter(|&(_, distance)| distance <= range)
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
    }

    /// The unit id of the nearest mailbox, 0 for none.
    fn mailbox_unit(&self) -> u32 {
        self.nearest_mailbox().map_or(0, |(id, _)| id)
    }

    /// Takes one request of the mail system's rate limit; when it is spent, `MailResult(64)` (`Mail_Busy`) fires.
    pub(crate) fn mail_allowed(&self) -> bool {
        let now = self.clock();
        let allowed = self.mail.borrow_mut().limit.allow(now);
        if !allowed {
            self.fire("MailResult", vec![EventArg::Int(MAIL_BUSY)]);
        }
        allowed
    }

    /// Whether the player has the level to take attachments; else `MailResult(161)` (`Mail_LevelRequirement`) fires.
    fn may_take_attachments(&self) -> bool {
        let level = self.player().and_then(|p| self.get(p).map(|u| u.level)).unwrap_or(0);
        let may = level >= self.formulas().int(TAKE_ALL_LEVEL_FORMULA, 0, MISSING_TAKE_ALL_LEVEL);
        if !may {
            self.fire("MailResult", vec![EventArg::Int(MAIL_LEVEL_REQUIREMENT)]);
        }
        may
    }

    /// `FUN_14062b0b0` (`spec/protocol/0x0122-MailMarkReadRequest.md`): marks the mails `ids` names read.
    ///
    /// The rate limit is passed first; when it drops the request, `MailResult(64)` (`Mail_Busy`) fires and nothing
    /// else happens. The ids are then taken once each, in order, keeping only mails in the inbox that are not read yet
    /// (`mail + 0x4c & 2`). Each kept mail gets the read flag and fires `MailRead` with its id as `%I64u`, and then
    /// one 0x0122 carries their ids. With none kept nothing is sent.
    pub fn mark_mails_read(&self, ids: &[u64]) {
        if !self.mail_allowed() {
            return;
        }
        let mut read = Vec::new();
        {
            let mut inbox = self.mail.borrow_mut();
            for &id in ids {
                if read.contains(&id) {
                    continue;
                }
                if let Ok(at) = inbox.position(id) {
                    let mail = &mut inbox.mails[at].entry;
                    if mail.flags & READ == 0 {
                        mail.flags |= READ;
                        read.push(id);
                    }
                }
            }
        }
        for &id in &read {
            self.fire("MailRead", vec![EventArg::Str(id.to_string())]);
        }
        if !read.is_empty() {
            self.push_request(ClientRequest::MailMarkRead(openstar_wire::MailMarkRead { mail_ids: read }));
        }
    }

    /// `FUN_14062aa70` (`spec/protocol/0x0125-MailTakeAllRequest.md`): takes the attachments and gifts of the mails
    /// `ids` names.
    ///
    /// The rate limit is passed first (`MailResult(64)`, `Mail_Busy`, when it drops the request), then the player's
    /// level must reach `GameFormula` 2361's `dataint0` (`MailResult(161)`, `Mail_LevelRequirement`, else). The ids
    /// are taken once each, keeping those in the inbox, sorted when there is more than one (`FUN_14062b4f0` with
    /// `FUN_14062aa20`, which compares the mails' deadlines at `mail + 0x70`), and one 0x0125 carries them with the
    /// nearest mailbox's unit id (0 for none).
    ///
    /// **PROVISIONAL:** the comparator (`mail2 - mail1`) is read as latest deadline first; without a player the level is
    /// taken as 0; with no mail kept nothing is sent.
    pub fn take_all_attachments(&self, ids: &[u64]) {
        if !self.mail_allowed() {
            return;
        }
        if !self.may_take_attachments() {
            return;
        }
        let mailbox_unit_id = self.mailbox_unit();
        let inbox = self.mail.borrow();
        let mut taken: Vec<u64> = Vec::new();
        for &id in ids {
            if !taken.contains(&id) && inbox.position(id).is_ok() {
                taken.push(id);
            }
        }
        if taken.is_empty() {
            return;
        }
        let now = self.utc_now();
        let expiry = |id: &u64| inbox.mail(*id).map_or(0.0, |m| m.days_left(now));
        if taken.len() > 1 {
            taken.sort_by(|a, b| expiry(b).total_cmp(&expiry(a)));
        }
        drop(inbox);
        self.push_request(ClientRequest::MailTakeAll(openstar_wire::MailTakeAll { mail_ids: taken, mailbox_unit_id }));
    }

    /// `FUN_14062ad80` (`spec/protocol/0x011E-MailDeleteRequest.md`): asks the server to delete the mails `ids` names.
    ///
    /// The rate limit is passed first (`MailResult(64)`, `Mail_Busy`, when it drops the request, and nothing else
    /// happens). The ids are then taken once each, in order, keeping those in the inbox (`FUN_140629af0`), and one
    /// 0x011E carries them; with none kept nothing is sent. The inbox is not changed: 0x05A7 MailRemoved takes the
    /// mails out when the server answers.
    pub fn delete_mails(&self, ids: &[u64]) {
        if !self.mail_allowed() {
            return;
        }
        let inbox = self.mail.borrow();
        let mut kept: Vec<u64> = Vec::new();
        for &id in ids {
            if !kept.contains(&id) && inbox.position(id).is_ok() {
                kept.push(id);
            }
        }
        drop(inbox);
        if !kept.is_empty() {
            self.push_request(ClientRequest::MailDelete(openstar_wire::MailDelete { mail_ids: kept }));
        }
    }

    /// `FUN_14062a8c0` (`spec/protocol/0x0126-MailTakeAttachmentRequest.md`): takes the attachment at `index` (from 0)
    /// behind the rate limit and the level `take_all_attachments` asks for. Neither the mail nor the mailbox is looked
    /// at: the server refuses.
    pub fn take_attachment(&self, mail_id: u64, index: u32) {
        if self.mail_allowed() && self.may_take_attachments() {
            let request = MailTakeAttachment { mail_id, attachment_index: index, mailbox_unit_id: self.mailbox_unit() };
            self.push_request(ClientRequest::MailTakeAttachment(request));
        }
    }

    /// `FUN_14062af50` (`spec/protocol/0x0127-MailTakeMoneyRequest.md`): takes the money of a mail.
    pub fn take_mail_money(&self, mail_id: u64) {
        if self.mail_allowed() {
            let request = MailTakeMoney { mail_id, mailbox_unit_id: self.mailbox_unit() };
            self.push_request(ClientRequest::MailTakeMoney(request));
        }
    }

    /// `FUN_14062b000` (`spec/protocol/0x0123-MailPayCoDRequest.md`): pays what a mail asks for its attachments.
    pub fn pay_mail_cod(&self, mail_id: u64) {
        if self.mail_allowed() {
            let request = MailPayCod { mail_id, mailbox_unit_id: self.mailbox_unit() };
            self.push_request(ClientRequest::MailPayCod(request));
        }
    }

    /// `FUN_14062acc0` (`spec/protocol/0x0124-MailReturnRequest.md`): sends a mail back. One that is gone answers
    /// `MailResult(71)`, one that cannot go back `MailResult(119)`.
    pub fn return_mail(&self, mail_id: u64) {
        if !self.mail_allowed() {
            return;
        }
        let refusal = match self.mail.borrow().mail(mail_id) {
            None => Some(MAIL_DOES_NOT_EXIST),
            Some(m) if m.flags & NOT_RETURNABLE != 0 => Some(MAIL_CANNOT_RETURN),
            Some(_) => None,
        };
        match refusal {
            Some(code) => self.fire("MailResult", vec![EventArg::Int(code)]),
            None => self.push_request(ClientRequest::MailReturn(MailReturn { mail_id })),
        }
    }

    /// 0x05A2, 0x05A3, 0x05A7, 0x05A8 and 0x0566; returns whether `msg` was one of them.
    pub(crate) fn apply_mail(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::MailList(m) => self.mails_arrived(&m.mails, m.is_new),
            // FUN_140629b70, then FUN_1404308e0: the event fires whether or not the mail was there.
            AnyMessage::MailRemoved(m) => {
                {
                    let mut inbox = self.mail.borrow_mut();
                    if let Ok(at) = inbox.position(m.mail_id) {
                        inbox.mails.remove(at);
                        if inbox.last_unread == m.mail_id {
                            inbox.last_unread = 0;
                        }
                    }
                }
                self.fire("UnavailableMail", vec![EventArg::List(vec![EventArg::Str(m.mail_id.to_string())])]);
            }
            // FUN_14062a230: only actions 2 and 3 (the money taken, the cash on delivery paid) change the mail.
            AnyMessage::MailActionResult(m) => {
                if m.result != 0 {
                    self.fire("MailResult", vec![EventArg::Int(m.result.into())]);
                } else if matches!(m.action, 2 | 3) {
                    let taken = self.mail.borrow_mut().taken_from(m.mail_id, |mail| {
                        (mail.gift_amount, mail.cod_amount) = (0, 0);
                    });
                    self.refresh_mail(m.mail_id, taken);
                }
            }
            // FUN_14062a2b0 -> FUN_14079fe80: the attachments after the taken one move up.
            AnyMessage::MailAttachmentTaken(m) => {
                if m.result != 0 {
                    self.fire("MailResult", vec![EventArg::Int(m.result.into())]);
                    return true;
                }
                let taken = self.mail.borrow_mut().taken_from(m.mail_id, |mail| {
                    let at = m.attachment_index as usize;
                    if at < mail.attachments.len() {
                        mail.attachments.remove(at);
                    }
                });
                self.refresh_mail(m.mail_id, taken);
            }
            // FUN_14062a3d0: a mail that is not here yet is told of as it arrives.
            AnyMessage::MailItemDeprecationAlert(m) => {
                for &id in &m.mail_ids {
                    if id != 0 && self.mail.borrow().mail(id).is_some() {
                        self.item_deprecation_alert(id);
                    } else {
                        self.mail.borrow_mut().deprecated.push(id);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// `FUN_14062a340` -> `FUN_140629c20`, `FUN_140430650`: puts the mails with a new id in the inbox. `AvailableMail`
    /// fires with those ids when there are any, and for a new mail `AlertMailInfo` with the unread mail that came last.
    fn mails_arrived(&self, mails: &[MailEntry], is_new: bool) {
        let now = self.utc_now();
        let mut alerts = Vec::new();
        let mut added = Vec::new();
        let last_unread = {
            let mut inbox = self.mail.borrow_mut();
            for mail in mails {
                let Err(at) = inbox.position(mail.mail_id) else { continue };
                // FUN_1401e82f0.
                let deadline = now.map(|now| now.wrapping_add_signed((f64::from(mail.expiry_days) * DAY_TICKS) as i64));
                inbox.mails.insert(at, Mail { entry: mail.clone(), deadline });
                added.push(EventArg::Str(mail.mail_id.to_string()));
                if mail.flags & READ == 0 {
                    inbox.last_unread = mail.mail_id;
                }
                if let Some(i) = inbox.deprecated.iter().position(|&id| id == mail.mail_id) {
                    inbox.deprecated.remove(i);
                    alerts.push(mail.mail_id);
                }
            }
            inbox.last_unread
        };
        for id in alerts {
            self.item_deprecation_alert(id);
        }
        if added.is_empty() {
            return;
        }
        self.fire("AvailableMail", vec![EventArg::List(added), EventArg::Bool(is_new)]);
        if is_new && self.mail.borrow().mail(last_unread).is_some() {
            self.fire("AlertMailInfo", vec![EventArg::MailInfo(last_unread)]);
        }
    }

    /// `FUN_140430aa0`.
    fn item_deprecation_alert(&self, id: u64) {
        self.fire("ItemDeprecationAlert", vec![EventArg::Table(vec![("mailAlert", EventArg::Mail(id))])]);
    }

    /// `FUN_140430a40`, when the mail was there.
    fn refresh_mail(&self, id: u64, known: bool) {
        if known {
            self.fire("RefreshMail", vec![EventArg::Str(id.to_string())]);
        }
    }

    /// The name of a mail's sender (`FUN_1403f82f0` with the callback `FUN_14062a080`): a character the client does not
    /// know is asked for with 0x0597, once, and the mail is remembered for the answer.
    pub(crate) fn sender_name(&self, mail_id: u64, who: &openstar_wire::ChatCharacterIdentity) -> Option<String> {
        let key = (who.realm_id, who.character_id);
        if let Some(name) = self.known_name(key) {
            return Some(name);
        }
        let mut inbox = self.mail.borrow_mut();
        if let Some((_, waiting)) = inbox.unnamed.iter_mut().find(|(k, _)| *k == key) {
            if !waiting.contains(&mail_id) {
                waiting.push(mail_id);
            }
            return None;
        }
        inbox.unnamed.push((key, vec![mail_id]));
        drop(inbox);
        self.push_request(ClientRequest::CharacterInfo(openstar_wire::CharacterInfoRequest {
            kind: LOOKUP_NAME,
            character: who.clone(),
        }));
        None
    }

    /// `FUN_14062a080`: the server answered for a character, by a name or by none; the mails from it are refreshed when
    /// there is one.
    pub(crate) fn mail_sender_named(&self, who: (u16, u64)) {
        let mails = {
            let mut inbox = self.mail.borrow_mut();
            let Some(at) = inbox.unnamed.iter().position(|(k, _)| *k == who) else { return };
            inbox.unnamed.remove(at).1
        };
        if self.known_name(who).is_some() {
            mails.into_iter().for_each(|id| self.refresh_mail(id, true));
        }
    }
}

/// A `Game.MailSystem` object: a mail id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaMail(pub u64);

fn mail_of(v: &Value) -> Option<LuaMail> {
    let Value::UserData(ud) = v else { return None };
    ud.borrow::<LuaMail>().ok().map(|m| *m)
}

/// The id a method's first argument holds, 0 for a value that is not a message.
fn id_of(v: &Value) -> u64 {
    mail_of(v).map_or(0, |m| m.0)
}

impl UserData for LuaMail {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_function("GetIdStr", |_, this: Value| Ok(mail_of(&this).filter(|m| m.0 != 0).map(|m| m.0.to_string())));
        // Nothing for a mail that is gone.
        m.add_function("GetMessageInfo", |lua, this: Value| match message_info(lua, id_of(&this))? {
            Some(info) => Ok(MultiValue::from_vec(vec![Value::Table(info)])),
            None => Ok(MultiValue::new()),
        });
        m.add_function("GetExpirationTime", |lua, this: Value| {
            let days = units(lua).and_then(|u| {
                let now = u.utc_now();
                u.inbox().mail(id_of(&this)).map(|m| m.days_left(now))
            });
            Ok(match days {
                Some(days) => MultiValue::from_vec(vec![Value::Number(days.into())]),
                None => MultiValue::new(),
            })
        });
        // Nil for a mail that is gone.
        m.add_function("GetSenderType", |lua, this: Value| {
            Ok(units(lua).and_then(|u| u.inbox().mail(id_of(&this)).map(|m| m.sender_type as i32)))
        });
        for (name, f) in [
            ("TakeAllAttachments", (|u, id| u.take_all_attachments(&[id])) as fn(&Units, u64)),
            ("MarkAsRead", |u, id| u.mark_mails_read(&[id])),
            ("DeleteMessage", |u, id| u.delete_mails(&[id])),
            ("ReturnToSender", Units::return_mail),
            ("TakeMoney", Units::take_mail_money),
            ("PayCoD", Units::pay_mail_cod),
        ] {
            m.add_function(name, move |lua, this: Value| {
                if let Some(u) = units(lua) {
                    f(&u, id_of(&this));
                }
                Ok(())
            });
        }
        // The attachments count from 1 here and from 0 on the wire; the first without a number.
        m.add_function("TakeAttachment", |lua, (this, index): (Value, Value)| {
            let index = if index.is_nil() { 1 } else { number(lua, &index) as i64 as u32 };
            if let Some(u) = units(lua) {
                u.take_attachment(id_of(&this), index.wrapping_sub(1));
            }
            Ok(())
        });
        // Nothing for a value that is not a message.
        m.add_function("PrepareInfractionReport", |lua, this: Value| match id_of(&this) {
            0 => Ok(MultiValue::new()),
            id => Ok(MultiValue::from_vec(vec![lua.pack(infraction_report(lua, id))?])),
        });
    }
}

/// `FUN_1406b33f0`: a mail as the addons read it, `None` for one that is gone (`spec/protocol/_MAIL.md` §3.3).
///
/// The sender is the character's name, else the creature's, else "Unknown"; the subject and the body are the mail's own
/// or the texts it names. Only a mail whose body is a text has `strBodyAML`: the same string, in a `Doc` when the text took
/// arguments out of the mail's own body ([`crate::mail_text`]). `fDeliveryTime` is always 0.
///
/// **PROVISIONAL:** an attachment's item is its `Item2` row, without what this one was given (its random stats, runes, dyes
/// and schematic), which our item data has no room for.
pub(crate) fn message_info(lua: &Lua, id: u64) -> mlua::Result<Option<Table>> {
    let Some(u) = units(lua) else { return Ok(None) };
    let Some(mail) = u.inbox().mail(id).cloned() else { return Ok(None) };
    let who = &mail.sender;
    let character = (who.realm_id != 0 && who.character_id != 0).then(|| u.sender_name(id, who)).flatten();
    let sender = character
        .or_else(|| u.creature_names.get(&mail.sender_creature_id).filter(|_| mail.sender_creature_id != 0).cloned())
        .unwrap_or_else(|| u.dialog_text(UNKNOWN_TEXT));
    let subject = match mail.subject_text_id {
        0 => mail.subject.to_string_lossy(),
        text => u.dialog_text(text),
    };
    let own = mail.body.to_string_lossy();
    let (body, aml) = match mail.body_text_id {
        0 => (own, None),
        text if own.is_empty() => {
            let body = u.format_text(&u.dialog_text(text), &[]);
            (body.clone(), Some(body))
        }
        text => {
            let body = crate::mail_text::template_body(lua, &u, id, mail.body_template, text, &own);
            let aml = format!("<Doc><P>{body}</P></Doc>");
            (body, Some(aml))
        }
    };
    let t = lua.create_table()?;
    t.set("strId", id.to_string())?;
    t.set("eSenderType", mail.sender_type as i32)?;
    t.set("strSenderName", sender)?;
    t.set("strSubject", subject)?;
    t.set("strBody", body)?;
    t.set("strBodyAML", aml)?;
    t.set("fDeliveryTime", 0)?;
    let currency = if GIFT_CURRENCIES.contains(&mail.gift_currency_type) { mail.gift_currency_type } else { 1 };
    t.set("monGift", Money { amount: mail.gift_amount as i64, ..Money::new(currency.into()) })?;
    t.set("monCod", Money::credits(mail.cod_amount as i64))?;
    t.set("fExpirationTime", f64::from(mail.days_left(u.utc_now())))?;
    t.set("bIsRead", mail.flags & READ != 0)?;
    t.set("bIsSaved", mail.flags & SAVED != 0)?;
    t.set("bIsReturnable", mail.flags & NOT_RETURNABLE == 0)?;
    t.set("bNoExpiry", mail.flags & NO_EXPIRY != 0)?;
    t.set("bIsGift", mail.flags & GIFT != 0)?;
    let items = crate::item::data(lua);
    let attachments = lua.create_table()?;
    for (slot, a) in mail.attachments.iter().take(MOST_ATTACHMENTS).enumerate().filter(|(_, a)| items.items.contains_key(&a.item_id)) {
        let row = lua.create_table()?;
        row.set("itemAttached", LuaItem::Data(a.item_id))?;
        row.set("nStackCount", a.stack_count)?;
        row.set("nServerIndex", slot + 1)?;
        attachments.push(row)?;
    }
    t.set("arAttachments", attachments)?;
    Ok(Some(t))
}

/// `FUN_1406b4850`: the report of a character's mail, its text 0x986c6 over the subject and the body; none for a mail
/// that is gone or that no character sent.
fn infraction_report(lua: &Lua, id: u64) -> Option<LuaIncidentReport> {
    let u = units(lua)?;
    let mail = u.inbox().mail(id).cloned()?;
    let who = (mail.sender.realm_id, mail.sender.character_id);
    if who.0 == 0 || who.1 == 0 {
        return None;
    }
    let literal = |s: &openstar_wire::WString| Arg { literal: true, ..Arg::text(s.to_string_lossy()) };
    let text = crate::weasel::format(&u.dialog_text(REPORT_TEXT), &[literal(&mail.subject), literal(&mail.body)], None);
    let name = u.known_name(who).unwrap_or_default();
    let texts = crate::incident_report::texts(lua);
    let report = IncidentReport::new(&texts, Some(name), Some(text), 0, SOURCE_MAIL, id, who);
    Some(LuaIncidentReport::new(report))
}

fn inbox(lua: &Lua) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    if let Some(u) = units(lua) {
        for mail in u.inbox().mails() {
            out.push(LuaMail(mail.mail_id))?;
        }
    }
    Ok(out)
}

/// `MailSystemLib.MarkMultipleMessagesAsRead(tMailSystems)` (`FUN_1406b5a40`): the ids of the `Game.MailSystem`
/// objects in the table, in `lua_next` order, handed to [`Units::mark_mails_read`].
///
/// **PROVISIONAL:** values that are not message objects are skipped, and an argument that is not a table counts as
/// an empty list (which still passes the rate limit); how `FUN_1406b5a40` treats either is not established.
fn mark_multiple_read(lua: &Lua, list: &Value) -> mlua::Result<()> {
    let ids = listed_mails(list)?;
    if let Some(u) = units(lua) {
        u.mark_mails_read(&ids);
    }
    Ok(())
}

/// The ids of the `Game.MailSystem` objects in a table, in `lua_next` order (values that are not message objects are
/// skipped, and a value that is not a table lists none: see [`mark_multiple_read`]).
fn listed_mails(list: &Value) -> mlua::Result<Vec<u64>> {
    let mut ids = Vec::new();
    if let Value::Table(t) = list {
        for pair in t.pairs::<Value, Value>() {
            let (_, v) = pair?;
            if let Some(m) = mail_of(&v) {
                ids.push(m.0);
            }
        }
    }
    Ok(ids)
}

/// `MailSystemLib.TakeAllAttachmentsFromMultipleMessages(tMailSystems)` (`FUN_1406b56f0`): the listed mails' ids
/// handed to [`Units::take_all_attachments`]. **PROVISIONAL:** the table is read as `MarkMultipleMessagesAsRead`'s is.
fn take_all_multiple(lua: &Lua, list: &Value) -> mlua::Result<()> {
    let ids = listed_mails(list)?;
    if let Some(u) = units(lua) {
        u.take_all_attachments(&ids);
    }
    Ok(())
}

/// `MailSystemLib.DeleteMultipleMessages(arMail)` (`FUN_1406b53a0`): the ids of the `Game.MailSystem` objects in the
/// table's array part (keys 1, 2, ... until nil, `FUN_1400fa090` / `FUN_1400fcba0` / `FUN_1400fb8d0`), handed to
/// [`Units::delete_mails`].
///
/// An element that is not a message object (`FUN_140056ab0(L, -1, "Game.MailSystem")`) or holds mail id 0 aborts the
/// whole call: nothing is sent, no event fires and the rate limit is not consumed. An argument that is not a table,
/// or an empty list, never reaches `FUN_14062ad80` either.
fn delete_multiple(lua: &Lua, list: &Value) -> mlua::Result<()> {
    let Value::Table(t) = list else { return Ok(()) };
    let mut ids = Vec::new();
    for v in t.clone().sequence_values::<Value>() {
        match mail_of(&v?) {
            Some(LuaMail(id)) if id != 0 => ids.push(id),
            _ => return Ok(()),
        }
    }
    if ids.is_empty() {
        return Ok(());
    }
    if let Some(u) = units(lua) {
        u.delete_mails(&ids);
    }
    Ok(())
}

/// `MailSystemLib.GetItemFromInventoryId(nInventoryId)` (`FUN_1406b46d0`): the player's item at an inventory id
/// (`location << 8 | slot`).
///
/// Any non-nil argument is read as an integer (`FUN_140056d60`; what is not a number reads 0), no argument as
/// 0xffffffff. Unless the id is 0xffffffff, or the location is 0 and the slot is 0x1f or more, the item there in the
/// world's containers (`FUN_1403ac780(world + 0xa0, ...)`, locations 0, 1, 2, 10, 5, 8, 9) is pushed as a
/// `Game.ItemData` (`FUN_140415d60`), nil when there is none; otherwise nothing is returned.
///
/// **PROVISIONAL:** with no item `FUN_140415d60` is taken to push nil, as `Item.GetItemFromInventoryLoc` does here.
fn item_from_inventory_id(lua: &Lua, arg: Option<Value>) -> mlua::Result<MultiValue> {
    let id = match arg {
        Some(Value::Nil) | None => u32::MAX,
        Some(v) => number(lua, &v) as i64 as u32,
    };
    let (location, slot) = ((id >> 8) & 0xff, id & 0xff);
    if id == u32::MAX || (location == 0 && slot >= 0x1f) {
        return Ok(MultiValue::new());
    }
    let location = location as u16;
    let item = LOOKUP_LOCATIONS
        .contains(&location)
        .then(|| units(lua).and_then(|u| u.item_at(location, slot)))
        .flatten()
        .map(|i| LuaItem::Instance(i.guid));
    Ok(MultiValue::from_vec(vec![lua.pack(item)?]))
}

/// `unit_kind` 12, a mailbox (`Creature2.CreationTypeEnum` 12, `spec/rules/creature-presentation.md`).
const MAILBOX_KIND: u32 = 12;
/// `GameFormula.tbl` row whose `datafloat0` is the mailbox range (`+0x18`), 50 without the row.
const MAILBOX_RANGE_FORMULA: u32 = 237;
const MISSING_MAILBOX_RANGE: f32 = 50.0;
/// How much farther than the range a mailbox's middle is looked for: room for the two radii.
const MAILBOX_MARGIN: f32 = 20.0;

/// `MailSystemLib.AtMailbox()` (`FUN_1406b4da0` → `FUN_1406b4cf0`): whether the unit at `world + 0x6bc8` exists, is a
/// mailbox (`unit + 0x80 == 12`) and is within `GameFormula` 237's range of the player (`FUN_14062b670`).
///
/// `FUN_14062b670` is the edge-to-edge distance (`_MAIL.md` §2.2). Without a player unit it answers false.
pub fn at_mailbox(units: &Units) -> bool {
    let Some((id, distance)) = units.nearest_mailbox() else { return false };
    if id == 0 || units.player().is_none() || !units.get(id).is_some_and(|u| u.kind == MAILBOX_KIND) {
        return false;
    }
    distance <= mailbox_range(units)
}

fn mailbox_range(units: &Units) -> f32 {
    units.formulas().float(MAILBOX_RANGE_FORMULA, 0, MISSING_MAILBOX_RANGE)
}

/// `GameFormula.tbl` rows `FUN_1403e0370` picks the send cost from: no attachments, and with attachments by delivery
/// speed (1, 2, any other).
const SEND_COST_NO_ATTACHMENTS: u32 = 0x35c;
const SEND_COST_ATTACHMENTS: u32 = 0x35d;
const SEND_COST_ATTACHMENTS_SPEED_1: u32 = 0x35e;
const SEND_COST_ATTACHMENTS_SPEED_2: u32 = 0x35f;
/// `dataint0` (base) and `dataint01` (per item) without the row.
const MISSING_SEND_COST: u32 = 50;
/// At most this many attachments are read from the table; also `GetAttachmentMaxCount` (`0x1406b4f40`, 10.0).
const MAX_ATTACHMENTS: usize = 10;

/// `FUN_1403e0370`: the row a mail's cost comes from.
fn send_cost_row(has_attachments: bool, speed: u32) -> u32 {
    match (has_attachments, speed) {
        (false, _) => SEND_COST_NO_ATTACHMENTS,
        (true, 1) => SEND_COST_ATTACHMENTS_SPEED_1,
        (true, 2) => SEND_COST_ATTACHMENTS_SPEED_2,
        (true, _) => SEND_COST_ATTACHMENTS,
    }
}

/// A table value as `FUN_14005ac80` (`lua_tonumber`) reads it: a number, a string Lua converts to one, else 0.
fn number(lua: &Lua, v: &Value) -> f64 {
    match v {
        Value::Integer(i) => *i as f64,
        Value::Number(n) => *n,
        Value::String(_) => lua.coerce_number(v.clone()).ok().flatten().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// `MailSystemLib.GetSendCost(eDeliverySpeed, arAttachments)` (`FUN_1406b4f70`): a `Game.Money` of credits.
///
/// The attachments are inventory ids (`location << 8 | slot`), read in `lua_next` order; one is kept when its location
/// is not 0 or its slot is below 0x1f, up to 10. Each kept id names the player's item there (`FUN_1403d6540` on the
/// containers at `world + 0xa0`). The cost (`FUN_1403e0630`) is the row's `dataint0` plus its `dataint01` for each
/// item found; the row is picked by whether any id was kept (found or not) and the speed.
///
/// The client then adds, when the row's factor is not 0, the factor times each of two credit amounts on each item
/// (`item + 0x58` when `item + 0x60 == 1`, and `item + 0x70` when `item + 0x78 == 1`), truncated. **PROVISIONAL /
/// left out:** those two amounts are not modelled (`spec/protocol/_ITEM-USE-ACTION-BARS.md` puts the stack count at
/// `item + 0x78`, so which item fields they are is unproven), so those terms are 0 here. The factor would be
/// `datafloat01`: `FUN_1403e0370` copies row `+0x1c` (`datafloat01`) to the cost struct's `+0x10` and `+0x18`
/// (`datafloat0`) to `+0x14`, and `FUN_1403e0630` multiplies by `+0x10` (**PROVISIONAL** reading of that mapping).
pub fn send_cost(lua: &Lua, speed: u32, attachments: &Value) -> mlua::Result<Money> {
    let mut slots: Vec<(u16, u32)> = Vec::new();
    if let Value::Table(t) = attachments {
        for pair in t.pairs::<Value, Value>() {
            if slots.len() == MAX_ATTACHMENTS {
                break;
            }
            let (_, v) = pair?;
            let id = number(lua, &v) as i64 as u32;
            let (location, slot) = ((id >> 8) & 0xff, id & 0xff);
            if location != 0 || slot < 0x1f {
                slots.push((location as u16, slot));
            }
        }
    }
    let row = send_cost_row(!slots.is_empty(), speed);
    let Some(u) = units(lua) else { return Ok(Money::credits(i64::from(MISSING_SEND_COST))) };
    let f = u.formulas();
    let (base, per_item) = (f.int(row, 0, MISSING_SEND_COST), f.int(row, 1, MISSING_SEND_COST));
    let found = slots.iter().filter(|&&(location, slot)| u.item_at(location, slot).is_some()).count() as i64;
    Ok(Money::credits(i64::from(base) + i64::from(per_item) * found))
}

/// `MailSystemLib`. Natives not built here raise the catalogue's errors.
#[derive(Default)]
pub struct MailSystemLib;

impl ApiModule for MailSystemLib {
    fn name(&self) -> &'static str {
        "MailSystemLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        crate::catalog::set_library_constants(lua, &t, "MailSystemLib")?;
        t.set("is", lua.create_function(|_, v: Value| Ok(mail_of(&v).is_some()))?)?;
        t.set("GetInbox", lua.create_function(|lua, ()| inbox(lua))?)?;
        // The limits are constants in the natives.
        for (name, limit) in [
            ("GetSubjectCharacterLimit", 49),
            ("GetRealmCharacterLimit", 50),
            ("GetNameCharacterLimit", 32),
            ("GetMessageCharacterLimit", 499),
            ("GetAttachmentMaxCount", MAX_ATTACHMENTS as i64),
        ] {
            t.set(name, lua.create_function(move |_, ()| Ok(limit))?)?;
        }
        t.set("AtMailbox", lua.create_function(|lua, ()| Ok(units(lua).is_some_and(|u| at_mailbox(&u))))?)?;
        t.set(
            "GetSendCost",
            lua.create_function(|lua, (speed, attachments): (f64, Value)| {
                send_cost(lua, speed as i64 as u32, &attachments)
            })?,
        )?;
        t.set("MarkMultipleMessagesAsRead", lua.create_function(|lua, list: Value| mark_multiple_read(lua, &list))?)?;
        t.set(
            "TakeAllAttachmentsFromMultipleMessages",
            lua.create_function(|lua, list: Value| take_all_multiple(lua, &list))?,
        )?;
        t.set("DeleteMultipleMessages", lua.create_function(|lua, list: Value| delete_multiple(lua, &list))?)?;
        t.set(
            "GetItemFromInventoryId",
            lua.create_function(|lua, arg: Option<Value>| item_from_inventory_id(lua, arg))?,
        )?;
        t.set(
            "IsThereUnreadMail",
            lua.create_function(|lua, ()| {
                Ok(units(lua).is_some_and(|u| u.inbox().mails().iter().any(|m| m.flags & READ == 0)))
            })?,
        )?;
        Ok(t)
    }
}
