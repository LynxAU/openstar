//! The addons' own channels between clients (`spec/protocol/0x0546-ICCommJoinChannelRequest.md`..`0x054E`): `ICCommLib`
//! and the `Game.ICComm` object (`FUN_1406a4500`). No stock addon uses them.
//!
//! - `ICCommLib.JoinChannel(strName, eType[, guild])` (`FUN_140764050` -> `FUN_140631010`) gives a `Game.ICComm`, nothing
//!   for a name of less than five characters. A guild channel (type 3) names its guild. A channel is its type and name: a
//!   second object shares it and asks for nothing, unless it names another guild, which the channel then has. A channel
//!   nobody here holds, or with a new guild, is asked for with 0x0546; the server's answer (0x0548, which gives the channel its id, or 0x0547) makes it ready and
//!   calls the object's join function `(iccomm, eResult)`, 0x054A (left) with result 6.
//! - `SendMessage(strMessage)` (`FUN_1406a47d0`) and `SendPrivateMessage(strTarget, strMessage)` (`FUN_1406a48d0`) answer
//!   the message's number (0x054B), 0 for a text that is no valid one (user text type 27) or a channel that is not ready.
//!   0x054C calls the send function `(iccomm, eResult, idMessage)`.
//! - 0x054E calls the message function `(iccomm, strMessage, strSender)`. 0x054D (throttled) calls the message function
//!   too, with `(iccomm, strSender, nValue)`: what `SetThrottledFunction` keeps is never read (`FUN_140630f30`).
//! - 0x0549 leaves a channel when the last object on it is collected (`FUN_140630340`), or when one of these messages
//!   names a channel the client does not have.
//!
//! The functions are called as the document callbacks are: a method of the table given with the name, or a global function
//! without one.
//!
//! **PROVISIONAL**: a missing `eType` is `Global`; a message goes out at once, without the queue the client sends them
//! through (`FUN_140630580`), which a rate limit for each type empties (`FUN_1407a00f0`, not read).
//! `GetUploadCapacityByType` and `GetDownloadCapacityByType` are not built: they give what is left of those limits
//! (`FUN_1406304a0`, `FUN_140630510`), whose sizes the manager's constructor sets (`DAT_140c65c18`, not read).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use mlua::{IntoLua, Lua, MultiValue, Table, UserData, UserDataMethods, Value};
use openstar_wire::{
    AnyMessage, AsciiString, AsciiStringBody, AsciiStringLong, AsciiStringShort, ICCommJoinChannelRequest,
    ICCommLeaveChannel, ICCommSendMessage,
};

use crate::chat::{check_integer, check_string};
use crate::host::AddonId;
use crate::module::ApiModule;
use crate::unit::{units, ClientRequest, Units};

/// `ICCommLib.CodeEnumICCommChannelType.Global` / `Guild`.
const TYPE_GLOBAL: u32 = 1;
const TYPE_GUILD: u32 = 3;
/// `ICCommLib.CodeEnumICCommJoinResult.Join` / `Left`.
const RESULT_JOIN: u32 = 5;
const RESULT_LEFT: u32 = 6;
/// The least characters of a channel's name.
const MIN_NAME: usize = 5;
/// The user text type a message is checked as (`FUN_1403e1170(text, 0x1b)`).
const MESSAGE_TEXT: i64 = 0x1b;
/// The longest text the short form of an `AsciiString` holds.
const SHORT_TEXT: usize = 0x7f;

/// A channel, shared by the objects on it (`iccomm + 0x68`).
#[derive(Debug, Clone, Default)]
struct Channel {
    /// What its objects and calls name it by here.
    key: u32,
    /// `+0x10`.
    name: String,
    /// `+0x28`: `CodeEnumICCommChannelType`.
    kind: u32,
    guild: u64,
    /// `+0x2c`.
    ready: bool,
    /// `+0x18`: the server's id, 0 until it joined.
    id: u64,
    /// How many objects are on it.
    objects: u32,
}

/// The functions an object keeps, by what calls them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    /// `+0x08`.
    Joined = 0,
    /// `+0x20`.
    Received = 1,
    /// `+0x38`.
    Sent = 2,
    /// `+0x50`: never called.
    Throttled = 3,
}

/// An argument of a call.
#[derive(Debug, Clone)]
enum Arg {
    Number(u32),
    Text(Vec<u8>),
}

/// A call to `event`'s function of each object on a channel, made when the host fires the queued events.
#[derive(Debug)]
struct Call {
    channel: u32,
    event: Event,
    args: Vec<Arg>,
}

/// The channels in use and the calls waiting.
#[derive(Debug, Default)]
pub struct IcComms {
    channels: Vec<Channel>,
    calls: Vec<Call>,
    /// The last channel's key and the last message's number.
    last_key: u32,
    last_message: u32,
}

/// A function by name, on a table or global, and the addon that set it.
#[derive(Debug, Clone)]
struct Callback {
    function: String,
    target: Option<Table>,
    addon: Option<AddonId>,
}

/// What the `Game.ICComm`s of one `JoinChannel` share.
#[derive(Debug)]
struct Object {
    channel: u32,
    units: Weak<Units>,
    callbacks: RefCell<[Option<Callback>; 4]>,
}

/// `FUN_140630340`: the last object on a channel leaves it.
impl Drop for Object {
    fn drop(&mut self) {
        if let Some(u) = self.units.upgrade() {
            u.iccomm_let_go(self.channel);
        }
    }
}

/// The objects in use, for the calls.
#[derive(Debug, Default)]
struct Objects(RefCell<Vec<Weak<Object>>>);

/// A `Game.ICComm`.
#[derive(Debug, Clone)]
struct LuaICComm(Rc<Object>);

fn ascii(bytes: &[u8]) -> AsciiString {
    let chars = bytes.to_vec();
    AsciiString {
        body: if chars.len() > SHORT_TEXT {
            AsciiStringBody::Long(AsciiStringLong { chars })
        } else {
            AsciiStringBody::Short(AsciiStringShort { chars })
        },
    }
}

fn bytes(s: &AsciiString) -> Vec<u8> {
    match &s.body {
        AsciiStringBody::Short(b) => b.chars.clone(),
        AsciiStringBody::Long(b) => b.chars.clone(),
    }
}

impl Units {
    /// Runs `f` on the first channel `find` takes.
    fn iccomm_channel<R>(&self, find: impl Fn(&Channel) -> bool, f: impl FnOnce(&mut Channel) -> R) -> Option<R> {
        self.iccomm.borrow_mut().channels.iter_mut().find(|c| find(c)).map(f)
    }

    /// An object on channel `key` is gone.
    fn iccomm_let_go(&self, key: u32) {
        let gone = {
            let mut comms = self.iccomm.borrow_mut();
            let Some(at) = comms.channels.iter().position(|c| c.key == key) else { return };
            comms.channels[at].objects -= 1;
            (comms.channels[at].objects == 0).then(|| comms.channels.remove(at))
        };
        if let Some(c) = gone.filter(|c| c.id != 0) {
            self.push_request(ClientRequest::ICCommLeave(ICCommLeaveChannel { channel_id: c.id }));
        }
    }

    /// Queues a call for the objects on channel `key`.
    fn iccomm_call(&self, channel: Option<u32>, event: Event, args: Vec<Arg>) {
        if let Some(channel) = channel {
            self.iccomm.borrow_mut().calls.push(Call { channel, event, args });
        }
    }

    /// The channel with the server's id `id`; the client leaves one it does not have.
    fn iccomm_joined(&self, id: u64) -> Option<u32> {
        let key = self.iccomm_channel(|c| c.id == id && id != 0, |c| c.key);
        if key.is_none() {
            self.push_request(ClientRequest::ICCommLeave(ICCommLeaveChannel { channel_id: id }));
        }
        key
    }

    /// 0x0547 to 0x054E; returns whether `msg` was one.
    pub(crate) fn apply_iccomm(&self, msg: &AnyMessage) -> bool {
        let named = |kind: u8, name: String| move |c: &Channel| c.kind == u32::from(kind) && c.name == name;
        match msg {
            AnyMessage::ICCommJoinResult(m) => {
                let result = u32::from(m.join_result);
                let channel = self.iccomm_channel(named(m.channel_type, m.channel_name.to_string_lossy()), |c| {
                    c.ready = result == RESULT_JOIN;
                    c.key
                });
                self.iccomm_call(channel, Event::Joined, vec![Arg::Number(result)]);
            }
            AnyMessage::ICCommChannelJoined(m) => {
                let channel = self.iccomm_channel(named(m.channel_type, m.channel_name.to_string_lossy()), |c| {
                    c.id = m.channel_id;
                    c.ready = true;
                    c.key
                });
                self.iccomm_call(channel, Event::Joined, vec![Arg::Number(RESULT_JOIN)]);
            }
            // FUN_140630b70 leaves nothing for a channel it does not have.
            AnyMessage::ICCommChannelLeft(m) => {
                let channel = self.iccomm_channel(|c| c.id == m.channel_id, |c| {
                    c.ready = false;
                    c.key
                });
                self.iccomm_call(channel, Event::Joined, vec![Arg::Number(RESULT_LEFT)]);
            }
            AnyMessage::ICCommSendMessageResult(m) => {
                let args = vec![Arg::Number(m.message_result.into()), Arg::Number(m.message_id)];
                self.iccomm_call(self.iccomm_joined(m.channel_id), Event::Sent, args);
            }
            AnyMessage::ICCommThrottledNotify(m) => {
                let sender = m.sender_name.to_string_lossy().into_bytes();
                let args = vec![Arg::Text(sender), Arg::Number(m.throttle_or_message_id)];
                self.iccomm_call(self.iccomm_joined(m.channel_id), Event::Received, args);
            }
            AnyMessage::ICCommChannelMessage(m) => {
                let sender = m.sender_name.to_string_lossy().into_bytes();
                let args = vec![Arg::Text(bytes(&m.message_text)), Arg::Text(sender)];
                self.iccomm_call(self.iccomm_joined(m.channel_id), Event::Received, args);
            }
            _ => return false,
        }
        true
    }
}

/// Makes the calls that wait.
pub(crate) fn run_calls(lua: &Lua) {
    let Some(calls) = units(lua).map(|u| std::mem::take(&mut u.iccomm.borrow_mut().calls)) else { return };
    for call in calls {
        let objects: Vec<Rc<Object>> = lua.app_data_ref::<Objects>().map_or_else(Vec::new, |o| {
            o.0.borrow().iter().filter_map(Weak::upgrade).filter(|o| o.channel == call.channel).collect()
        });
        for object in objects {
            let Some(f) = object.callbacks.borrow()[call.event as usize].clone() else { continue };
            let args = std::iter::once(LuaICComm(object).into_lua(lua)).chain(call.args.iter().map(|a| match a {
                Arg::Number(n) => (*n as i32).into_lua(lua),
                Arg::Text(t) => lua.create_string(t).map(Value::String),
            }));
            match args.collect::<mlua::Result<MultiValue>>() {
                Ok(args) => {
                    crate::host::host(lua).invoke(lua, f.addon, &f.function, f.target.as_ref(), &f.function, &args);
                }
                Err(e) => log::warn!("{}: could not build the call's arguments: {e}", f.function),
            }
        }
    }
}

/// `FUN_140764050`.
fn join_channel(lua: &Lua, (name, kind, guild): (Value, Value, Value)) -> mlua::Result<Option<LuaICComm>> {
    let name = check_string(lua, name, 1, "JoinChannel")?;
    let Some(u) = units(lua).filter(|_| name.encode_utf16().count() >= MIN_NAME) else { return Ok(None) };
    let kind = match kind {
        Value::Nil => TYPE_GLOBAL,
        v => check_integer(&v, 2, "JoinChannel")? as u32,
    };
    let guild = if kind == TYPE_GUILD { crate::guild_object::guild_of(&guild).map_or(0, |g| g.0) } else { 0 };
    let known = u.iccomm_channel(
        |c| c.kind == kind && c.name == name,
        |c| {
            c.objects += 1;
            (c.key, std::mem::replace(&mut c.guild, guild) == guild)
        },
    );
    if !known.is_some_and(|(_, same_guild)| same_guild) {
        u.push_request(ClientRequest::ICCommJoin(ICCommJoinChannelRequest {
            channel_type: kind as u8 & 7,
            guild_id: guild,
            channel_name: name.as_str().into(),
        }));
    }
    let channel = known.map(|(key, _)| key).unwrap_or_else(|| {
        let mut comms = u.iccomm.borrow_mut();
        comms.last_key += 1;
        let key = comms.last_key;
        comms.channels.push(Channel { key, name, kind, guild, objects: 1, ..Channel::default() });
        key
    });
    let object = Rc::new(Object { channel, units: Rc::downgrade(&u), callbacks: RefCell::default() });
    if lua.app_data_ref::<Objects>().is_none() {
        lua.set_app_data(Objects::default());
    }
    if let Some(objects) = lua.app_data_ref::<Objects>() {
        let mut objects = objects.0.borrow_mut();
        objects.retain(|o| o.strong_count() > 0);
        objects.push(Rc::downgrade(&object));
    }
    Ok(Some(LuaICComm(object)))
}

impl LuaICComm {
    /// What `f` reads of the channel, nothing without one.
    fn channel<R: Default>(&self, f: impl FnOnce(&Channel) -> R) -> R {
        let key = self.0.channel;
        self.0.units.upgrade().and_then(|u| u.iccomm_channel(|c| c.key == key, |c| f(c))).unwrap_or_default()
    }

    /// `FUN_140631240`: the message's number, 0 when it is not sent.
    fn send(&self, lua: &Lua, recipient: &str, text: Value, arg: usize, name: &str) -> mlua::Result<u32> {
        let message = match &text {
            Value::String(s) => s.as_bytes().to_vec(),
            _ => Vec::new(),
        };
        let text = check_string(lua, text, arg, name)?;
        let message = if message.is_empty() { text.clone().into_bytes() } else { message };
        let (ready, channel_id) = self.channel(|c| (c.ready, c.id));
        let Some(u) = units(lua).filter(|_| ready) else { return Ok(0) };
        if !crate::user_text::is_valid_text(lua, &text, MESSAGE_TEXT) {
            return Ok(0);
        }
        let message_id = {
            let mut comms = u.iccomm.borrow_mut();
            comms.last_message = comms.last_message.wrapping_add(1).max(1);
            comms.last_message
        };
        u.push_request(ClientRequest::ICCommSend(ICCommSendMessage {
            channel_id,
            message_id,
            message_text: ascii(&message),
            recipient_name: recipient.into(),
        }));
        Ok(message_id)
    }
}

impl UserData for LuaICComm {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        // FUN_1406a3df0. PROVISIONAL: objects on one channel are equal.
        m.add_meta_function("__eq", |_, (a, b): (Value, Value)| {
            let channel = |v: &Value| match v {
                Value::UserData(ud) => ud.borrow::<LuaICComm>().ok().map(|c| c.0.channel),
                _ => None,
            };
            Ok(matches!((channel(&a), channel(&b)), (Some(a), Some(b)) if a == b))
        });
        // FUN_1406a4690, FUN_1406a4710, FUN_1406a4770.
        m.add_method("GetName", |_, c, ()| Ok(c.channel(|c| c.name.clone())));
        m.add_method("GetType", |_, c, ()| Ok(c.channel(|c| c.kind)));
        m.add_method("IsReady", |_, c, ()| Ok(c.channel(|c| c.ready)));
        m.add_method("SendMessage", |lua, c, text: Value| c.send(lua, "", text, 2, "SendMessage"));
        m.add_method("SendPrivateMessage", |lua, c, (target, text): (Value, Value)| {
            let target = check_string(lua, target, 2, "SendPrivateMessage")?;
            c.send(lua, &target, text, 3, "SendPrivateMessage")
        });
        // FUN_1406a4a00, FUN_1406a4ab0, FUN_1406a4b60, FUN_1406a4c10 -> FUN_1406a4280.
        for (name, event) in [
            ("SetJoinResultFunction", Event::Joined),
            ("SetReceivedMessageFunction", Event::Received),
            ("SetSendMessageResultFunction", Event::Sent),
            ("SetThrottledFunction", Event::Throttled),
        ] {
            m.add_method(name, move |lua, c, (function, target): (Value, Value)| {
                let function = check_string(lua, function, 2, name)?;
                let target = match target {
                    Value::Table(t) => Some(t),
                    _ => None,
                };
                let addon = crate::host::host(lua).current_addon();
                c.0.callbacks.borrow_mut()[event as usize] = Some(Callback { function, target, addon });
                Ok(())
            });
        }
    }
}

/// `ICCommLib` (preloaded). Natives not built here raise the catalogue's errors.
pub struct ICCommLib;

impl ApiModule for ICCommLib {
    fn name(&self) -> &'static str {
        "ICCommLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        crate::catalog::set_library_constants(lua, &t, "ICCommLib")?;
        t.set("JoinChannel", lua.create_function(join_channel)?)?;
        Ok(t)
    }
}

/// `ICComm` (preloaded, `FUN_1406a4500`): `is(value)`, whether `value` is a `Game.ICComm` (`FUN_1406a3ea0`).
pub struct ICCommTypeLib;

impl ApiModule for ICCommTypeLib {
    fn name(&self) -> &'static str {
        "ICComm"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        let is = |_: &Lua, v: Value| Ok(matches!(&v, Value::UserData(ud) if ud.is::<LuaICComm>()));
        t.set("is", lua.create_function(is)?)?;
        Ok(t)
    }
}
