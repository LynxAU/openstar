//! `ICCommLib` and `Game.ICComm` (`crate::iccomm`): 0x0546 to 0x054E.

use std::rc::Rc;

use openstar_lua::iccomm::{ICCommLib, ICCommTypeLib};
use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::*;
use openstar_lua::{ClientRequest, LuaRuntime, Units};

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let units = Rc::new(Units::new(Formulas::from_rows([])));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(ICCommLib).unwrap();
    rt.register(ICCommTypeLib).unwrap();
    rt.eval(
        "t",
        "ICCommLib = require 'ICCommLib' ICComm = require 'ICComm' Log = {} Obj = {} \
         for _, name in ipairs({ 'Join', 'Got', 'Sent', 'Slow' }) do \
             Obj[name] = function(_, c, a, b) \
                 Log[#Log + 1] = name .. ' ' .. c:GetName() .. ' ' .. tostring(a) .. ' ' .. tostring(b) end end \
         function Open(name) local c = ICCommLib.JoinChannel(name, ICCommLib.CodeEnumICCommChannelType.Global) \
             c:SetJoinResultFunction('Join', Obj) c:SetReceivedMessageFunction('Got', Obj) \
             c:SetSendMessageResultFunction('Sent', Obj) c:SetThrottledFunction('Slow', Obj) return c end",
    )
    .unwrap();
    (rt, units)
}

fn log(rt: &LuaRuntime) -> String {
    rt.fire_unit_events();
    match &rt.eval("t", "local s = table.concat(Log, '; ') Log = {} return s").unwrap()[0] {
        mlua::Value::String(s) => s.to_string_lossy(),
        v => panic!("{v:?}"),
    }
}

fn ascii(text: &str) -> AsciiString {
    AsciiString { body: AsciiStringBody::Short(AsciiStringShort { chars: text.into() }) }
}

#[test]
fn a_channel_joins_sends_and_receives() {
    let (rt, units) = runtime();
    rt.eval("t", "assert(ICCommLib.JoinChannel('abcd', 1) == nil) C = Open('Addon') assert(ICComm.is(C) and not ICComm.is({}))")
        .unwrap();
    assert_eq!(
        units.drain_requests(),
        [ClientRequest::ICCommJoin(ICCommJoinChannelRequest {
            channel_type: 1,
            guild_id: 0,
            channel_name: "Addon".into()
        })]
    );
    rt.eval("t", "assert(C:GetType() == 1 and not C:IsReady() and C:SendMessage('x') == 0)").unwrap();
    units.apply(&AnyMessage::ICCommChannelJoined(ICCommChannelJoined {
        channel_type: 1,
        channel_id: 77,
        channel_name: "Addon".into(),
    }));
    assert_eq!(log(&rt), "Join Addon 5 nil");
    rt.eval("t", "assert(C:IsReady() and C:SendMessage('hello') == 1 and C:SendPrivateMessage('Ann Bo', 'psst') == 2)").unwrap();
    let send = |message_id, text, to: &str| {
        ClientRequest::ICCommSend(ICCommSendMessage {
            channel_id: 77,
            message_id,
            message_text: ascii(text),
            recipient_name: to.into(),
        })
    };
    assert_eq!(units.drain_requests(), [send(1, "hello", ""), send(2, "psst", "Ann Bo")]);
    units.apply(&AnyMessage::ICCommSendMessageResult(ICCommSendMessageResult {
        channel_id: 77,
        message_id: 2,
        message_result: 1,
    }));
    units.apply(&AnyMessage::ICCommChannelMessage(ICCommChannelMessage {
        channel_id: 77,
        message_text: ascii("hey"),
        sender_name: "Ann Bo".into(),
    }));
    // The client calls the message function for this one too.
    units.apply(&AnyMessage::ICCommThrottledNotify(ICCommThrottledNotify {
        channel_id: 77,
        throttle_or_message_id: 9,
        sender_name: "Ann Bo".into(),
    }));
    assert_eq!(log(&rt), "Sent Addon 1 2; Got Addon hey Ann Bo; Got Addon Ann Bo 9");
    units.apply(&AnyMessage::ICCommChannelLeft(ICCommChannelLeft { channel_id: 77 }));
    assert_eq!(log(&rt), "Join Addon 6 nil");
    rt.eval("t", "assert(not C:IsReady())").unwrap();
}

#[test]
fn a_channel_nobody_holds_is_left() {
    let (rt, units) = runtime();
    rt.eval("t", "C = Open('Addon') D = Open('Addon') assert(C == D)").unwrap();
    assert_eq!(units.drain_requests().len(), 1);
    let joined = ICCommChannelJoined { channel_type: 1, channel_id: 77, channel_name: "Addon".into() };
    units.apply(&AnyMessage::ICCommChannelJoined(joined));
    assert_eq!(log(&rt), "Join Addon 5 nil; Join Addon 5 nil");
    rt.eval("t", "C = nil collectgarbage() collectgarbage()").unwrap();
    assert_eq!(units.drain_requests(), []);
    rt.eval("t", "D = nil collectgarbage() collectgarbage()").unwrap();
    let leave = |channel_id| ClientRequest::ICCommLeave(ICCommLeaveChannel { channel_id });
    assert_eq!(units.drain_requests(), [leave(77)]);
    // Another guild's channel of the same name is the channel, asked for again.
    let guild = "C = ICCommLib.JoinChannel('Addon', 3) return ICCommLib.JoinChannel('Addon', 3)";
    rt.eval("t", guild).unwrap();
    assert_eq!(units.drain_requests().len(), 1);
    // And so is one a message names that the client does not have.
    units.apply(&AnyMessage::ICCommChannelMessage(ICCommChannelMessage { channel_id: 5, ..Default::default() }));
    assert_eq!(units.drain_requests(), [leave(5)]);
}
