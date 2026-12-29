//! Who the friends are (0x0597, 0x0599) and what their realms are called (0x059C, 0x059D), and the updates of the friend
//! lists that tell the UI of one friend.

use std::rc::Rc;

use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{
    AccountFriendCharacter, AccountFriendEntry, AnyMessage, CharacterFriendEntry, CharacterInfoReply, CharacterNameReply, ChatCharacterIdentity,
    FriendshipAccountCharacterLevelUpdate, FriendshipAccountCharacterOffline, FriendshipAccountFriendsSnapshot,
    FriendshipAccountPresenceUpdate, FriendshipAdded, FriendshipLocationsResponse, FriendshipNoteUpdated,
    FriendshipOnlineStatusUpdate, FriendshipResult, ItemCharacterIdentity, MailEntry, MailList, RealmNameLookupResponse,
};
use openstar_lua::chat::ChatChannelRow;
use openstar_lua::zone::ZoneRow;
use openstar_lua::{ChatSystemLib, ClientRequest, EventArg, FriendshipLib, LuaRuntime, MailSystemLib, UnitState, Units};

const BOB: ItemCharacterIdentity = ItemCharacterIdentity { realm_id: 3, character_id: 10 };

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let zone = ZoneRow { name: "Gallow".into(), ..Default::default() };
    let units = Rc::new(Units::new(Formulas::from_rows([])).with_world_zones([(2, zone)].into()));
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(FriendshipLib).unwrap();
    rt.eval("t", "FriendshipLib = require 'FriendshipLib'").unwrap();
    (rt, units)
}

/// The queued events' names with their integers and strings.
fn events(units: &Units) -> Vec<String> {
    let show = |a: &EventArg| match a {
        EventArg::Int(i) => i.to_string(),
        EventArg::Str(s) => s.clone(),
        EventArg::Unit(u) => format!("unit{u}"),
        other => format!("{other:?}"),
    };
    units.drain_ui_events().iter().map(|e| format!("{} {}", e.name, e.args.iter().map(show).collect::<Vec<_>>().join(","))).collect()
}

fn add_bob(units: &Units) {
    let entry = CharacterFriendEntry { friendship_uuid: 77, character: BOB, note: "pal".into(), friendship_type: 0 };
    units.apply(&AnyMessage::FriendshipAdded(FriendshipAdded { entry }));
}

fn info(offline: bool, days: f32) -> AnyMessage {
    AnyMessage::CharacterInfoReply(CharacterInfoReply {
        result: 0,
        character: ChatCharacterIdentity { realm_id: 3, character_id: 10 },
        name: "Bob".encode_utf16().collect(),
        faction_id: 166,
        has_class_info: true,
        path_id: 1,
        class_id: 5,
        level: 20,
        is_offline: offline,
        last_online_days: days,
    })
}

#[test]
fn a_friend_is_looked_up_once_the_player_is_in_the_world() {
    let (rt, units) = runtime();
    add_bob(&units);
    assert!(units.drain_requests().is_empty());
    units.entered_world();
    let sent = units.drain_requests();
    assert!(
        matches!(&sent[..], [ClientRequest::CharacterInfo(c), ClientRequest::RealmName(r)]
            if (c.kind, c.character.character_id, r.realm_id) == (2, 10, 3)),
        "{sent:?}"
    );
    units.drain_ui_events();
    units.apply(&info(false, 0.0));
    units.apply(&AnyMessage::RealmNameLookupResponse(RealmNameLookupResponse { realm_id: 3, realm_name: "Entity".into() }));
    assert_eq!(events(&units), ["FriendshipUpdate 1", "FriendshipUpdate 1"]);
    let bob = rt
        .eval("t", "local f = FriendshipLib.GetById(1) return f.strCharacterName, f.strRealmName, f.nLevel, f.nPathId, f.fLastOnline")
        .unwrap();
    assert_eq!(format!("{bob:?}"), r#"MultiValue([String("Bob"), String("Entity"), Integer(20), Integer(1), Integer(0)])"#);
    // The realm is known now, and the character is asked for again when it goes.
    units.apply(&AnyMessage::FriendshipOnlineStatusUpdate(FriendshipOnlineStatusUpdate { character: BOB, last_online_days: 0.5 }));
    assert!(matches!(units.drain_requests()[..], [ClientRequest::CharacterInfo(_)]));
    units.apply(&info(true, -0.5));
    assert_eq!(events(&units), ["FriendshipUpdate 1", "FriendshipUpdateOnline 1"]);
    let away = rt.eval("t", "return FriendshipLib.GetById(1).fLastOnline").unwrap();
    assert_eq!(format!("{away:?}"), "MultiValue([Number(0.5)])");
}

/// A mail's sender and a friend are one character: a name is asked for once, and what the friend list shows besides.
#[test]
fn a_character_is_asked_for_once_whoever_wants_the_name() {
    let mail = |mail_id| MailEntry { mail_id, sender: ChatCharacterIdentity { realm_id: 3, character_id: 10 }, ..Default::default() };
    let name = "return MailSystemLib.GetInbox()[1]:GetMessageInfo().strSenderName";
    let setup = || {
        let (mut rt, units) = runtime();
        rt.register(MailSystemLib).unwrap();
        rt.eval("t", "MailSystemLib = require 'MailSystemLib'").unwrap();
        units.entered_world();
        units.apply(&AnyMessage::MailList(MailList { is_new: false, mails: vec![mail(5)] }));
        (rt, units)
    };
    let kinds = |units: &Units| -> Vec<u8> {
        let sent = units.drain_requests();
        sent.iter().filter_map(|r| if let ClientRequest::CharacterInfo(c) = r { Some(c.kind) } else { None }).collect()
    };
    // The name alone does not tell the friend's level.
    let (rt, units) = setup();
    rt.eval("t", name).unwrap();
    rt.eval("t", name).unwrap();
    add_bob(&units);
    assert_eq!(kinds(&units), [0, 2]);
    let reply = CharacterNameReply {
        character: ChatCharacterIdentity { realm_id: 3, character_id: 10 },
        name: "Bob".encode_utf16().collect(),
        ..Default::default()
    };
    events(&units);
    units.apply(&AnyMessage::CharacterNameReply(reply));
    assert_eq!(events(&units), ["RefreshMail 5"]);
    units.apply(&info(false, 0.0));
    assert_eq!(events(&units), ["FriendshipUpdate 1"]);
    // The friend's answer has the name too.
    let (rt, units) = setup();
    add_bob(&units);
    rt.eval("t", name).unwrap();
    assert_eq!(kinds(&units), [2]);
    events(&units);
    units.apply(&info(false, 0.0));
    assert_eq!(events(&units), ["RefreshMail 5", "FriendshipUpdate 1"]);
    assert_eq!(format!("{:?}", rt.eval("t", name).unwrap()), r#"MultiValue([String("Bob")])"#);
    assert!(kinds(&units).is_empty());
}

#[test]
fn a_friends_zone_note_and_result() {
    let (rt, units) = runtime();
    units.entered_world();
    add_bob(&units);
    units.apply(&info(false, 0.0));
    events(&units);
    let zones = FriendshipLocationsResponse { friendship_uuids: vec![77, 5], world_zone_ids: vec![2, 2] };
    units.apply(&AnyMessage::FriendshipLocationsResponse(zones));
    let queued = units.drain_ui_events();
    let [EventArg::List(list)] = &queued[0].args[..] else { panic!("{queued:?}") };
    assert_eq!((queued[0].name, list.len()), ("FriendshipLocation", 1));
    assert_eq!(list[0].get("nId"), Some(&EventArg::Int(1)));
    assert_eq!(list[0].get("strWorldZone"), Some(&EventArg::Str("Gallow".into())));
    let zone = rt.eval("t", "return FriendshipLib.GetById(1).strWorldZone").unwrap();
    assert_eq!(format!("{zone:?}"), r#"MultiValue([String("Gallow")])"#);

    units.apply(&AnyMessage::FriendshipNoteUpdated(FriendshipNoteUpdated { friendship_uuid: 77, note: "new".into() }));
    units.apply(&AnyMessage::FriendshipResult(FriendshipResult { player_name: "Bob".into(), result: 4 }));
    assert_eq!(events(&units), ["FriendshipUpdate 1", "FriendshipResult Bob,4"]);
}

#[test]
fn an_account_friends_characters_level_and_go() {
    let (rt, units) = runtime();
    units.entered_world();
    let character = AccountFriendCharacter { character_name: "Ana".into(), identity: BOB, level: 5, ..Default::default() };
    let friend = AccountFriendEntry { account_key: 9, friend_uuid: 90, characters: vec![character], ..Default::default() };
    units.apply(&AnyMessage::FriendshipAccountFriendsSnapshot(FriendshipAccountFriendsSnapshot { friends: vec![friend] }));
    assert!(matches!(units.drain_requests()[..], [ClientRequest::RealmName(_)]));
    events(&units);
    let level = |level| {
        AnyMessage::FriendshipAccountCharacterLevelUpdate(FriendshipAccountCharacterLevelUpdate {
            account_key: 9,
            character: BOB,
            level,
        })
    };
    units.apply(&level(6));
    // The same level again tells nothing.
    units.apply(&level(6));
    assert_eq!(events(&units), ["FriendshipAccountCharacterLevelUpdate 1"]);
    let shown = rt.eval("t", "return FriendshipLib.GetAccountById(1).arCharacters[1].nLevel").unwrap();
    assert_eq!(format!("{shown:?}"), "MultiValue([Integer(6)])");
    units.apply(&AnyMessage::FriendshipAccountPresenceUpdate(FriendshipAccountPresenceUpdate { account_key: 9, presence_state: 2 }));
    units.apply(&AnyMessage::FriendshipAccountPresenceUpdate(FriendshipAccountPresenceUpdate { account_key: 0, presence_state: 1 }));
    units.apply(&AnyMessage::FriendshipAccountCharacterOffline(FriendshipAccountCharacterOffline { account_key: 9, character: BOB }));
    assert_eq!(
        events(&units),
        ["FriendshipAccountDataUpdate 1", "FriendshipAccountPersonalStatusUpdate ", "FriendshipAccountDataUpdate 1"]
    );
}

#[test]
fn a_units_realm_is_told_when_it_is_known() {
    let (_rt, units) = runtime();
    units.entered_world();
    units.insert(50, UnitState { kind: 0x14, character: Some((3, 10)), ..Default::default() });
    units.insert(51, UnitState { character: Some((3, 11)), ..Default::default() });
    events(&units);
    units.request_unit_realm_name(50);
    // Not a player.
    units.request_unit_realm_name(51);
    assert_eq!(units.drain_requests().len(), 1);
    let answer = AnyMessage::RealmNameLookupResponse(RealmNameLookupResponse { realm_id: 3, realm_name: "Entity".into() });
    units.apply(&answer);
    assert_eq!(events(&units), ["PlayerRealmName unit50,Entity"]);
    units.request_unit_realm_name(50);
    assert_eq!(events(&units), ["PlayerRealmName unit50,Entity"]);
    assert!(units.drain_requests().is_empty());
}

#[test]
fn an_account_whisper_goes_to_a_friends_character() {
    let units = Units::new(Formulas::from_rows([])).with_chat_channels(vec![ChatChannelRow {
        id: 34,
        flags: 0xc,
        name: "Account".into(),
        command: "aw".into(),
        ..Default::default()
    }]);
    let units = Rc::new(units);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(ChatSystemLib).unwrap();
    rt.eval("t", "C = require 'ChatSystemLib'").unwrap();
    units.entered_world();
    let character = AccountFriendCharacter { character_name: "Ana Bee".into(), identity: BOB, ..Default::default() };
    let online = AccountFriendEntry { account_key: 9, display_name: "Pal".into(), characters: vec![character], ..Default::default() };
    let offline = AccountFriendEntry { account_key: 8, display_name: "Gone".into(), last_online_days: 2.0, ..Default::default() };
    units.apply(&AnyMessage::FriendshipAccountFriendsSnapshot(FriendshipAccountFriendsSnapshot { friends: vec![online, offline] }));
    units.apply(&AnyMessage::RealmNameLookupResponse(RealmNameLookupResponse { realm_id: 3, realm_name: "Entity".into() }));
    units.drain_requests();
    events(&units);
    let sent = |line: &str| {
        rt.eval("t", &format!("C.Command('/aw {line}')")).unwrap();
        match units.drain_requests().as_slice() {
            [] => None,
            [ClientRequest::ChatWhisperSend(m)] => {
                assert!(m.is_account_whisper);
                Some([&m.target_name, &m.target_realm, &m.text.text].map(|s| s.to_string_lossy()).join("|"))
            }
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(sent("pal hi there").as_deref(), Some("Ana Bee|Entity|hi there"));
    assert_eq!(sent("Gone hello").as_deref(), Some("Gone||hello"));
    assert_eq!(sent("Ana Bee@Entity hello").as_deref(), Some("Ana Bee|Entity|hello"));
    events(&units);
    assert_eq!(sent("Nobody hello"), None);
    assert_eq!(sent("Ana Bee@Elsewhere hello"), None);
    let failed = units.drain_ui_events();
    let names: Vec<_> = failed.iter().map(|e| (e.name, e.args[1].clone())).collect();
    let name = |s: &str| ("ChatAccountTellFailed", EventArg::Str(s.into()));
    assert_eq!(names, [name("Nobody"), name("Ana Bee")]);
}
