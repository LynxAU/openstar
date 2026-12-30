//! What a group's members tell of themselves (`openstar_lua::group_events`): flags (0x0437), vitals (0x0466), positions
//! (0x0469), mentoring (0x0427, 0x0441, 0x043A), marks (0x0431), places (0x0438) and the raid lockouts (0x071A).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::chat::ChatChannelRow;
use openstar_lua::content_finder::{ContentFinderData, MatchWorldRow};
use openstar_lua::map_zone::{hex_corner, MapZoneRow, MapZones};
use openstar_lua::openstar_rules::Formulas;
use openstar_lua::openstar_wire::{
    AnyMessage, CharacterIdentity, GroupInfo, GroupJoined, GroupLeft, GroupMarkEntry, GroupMember,
    GroupMemberFlagsChanged, GroupMemberInfo, GroupMemberOrder, GroupMemberPositions, GroupMemberStats,
    GroupMentorChanged, GroupMentorLeftArea, GroupReadyCheckStarted, GroupTargetMarkerList, GroupWorldPosition,
    ItemCharacterIdentity, RaidInfoRequest, RaidInfoResponse, RaidLockoutEntry, WString, F16,
};
use openstar_lua::player_info::ClassNames;
use openstar_lua::zone::ZoneRow;
use openstar_lua::{ChatSystemLib, ClientRequest, GroupLib, LuaRuntime, UnitState, Units};

const WORLD: u32 = 870;

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let zone = MapZoneRow {
        id: 1,
        name: "Glade".into(),
        continent: 1,
        hex_min: (100, 100),
        hex_lim: (120, 120),
        world_zone: 100,
        worlds: vec![WORLD],
        ..MapZoneRow::default()
    };
    let zones = MapZones::new(vec![zone], HashMap::from([(1, 0)]), HashMap::from([(WORLD, 0)]));
    let texts: openstar_lua::communicator::TextLookup = Arc::new(|id| match id {
        500 => Some("Datascape".to_string()),
        0x6b2b1 => Some("raidinfo".to_string()),
        0x8ed1c => Some("$1n stopped mentoring $2n.".to_string()),
        0x5be12 => Some("$1n is now mentoring $2n.".to_string()),
        0x5be10 => Some("$n is no longer mentoring any group members.".to_string()),
        _ => None,
    });
    let world = MatchWorldRow { name_text: 500, ..Default::default() };
    let data = ContentFinderData { worlds: HashMap::from([(1333, world)]), ..Default::default() };
    let units = Rc::new(
        Units::new(Formulas::from_rows([]))
            .with_map_zones(zones)
            .with_world_zones(HashMap::from(
                // The Glade (100) and the Hollow in it (101); 102 is in the Glade too, but of the other kind.
                [(100, 0, 0), (101, 100, 0), (102, 100, 0x8), (200, 0, 0)].map(|(id, parent, flags)| {
                    (id, ZoneRow { name: if id == 100 { "Glade".into() } else { String::new() }, parent, flags, ..ZoneRow::default() })
                }),
            ))
            .with_chat_channels(vec![ChatChannelRow { id: 7, flags: 0x8, name: "Party".into(), ..Default::default() }])
            .with_chat_text_opt(Some(texts))
            .with_ui_texts(HashMap::from([(1, "Human".to_string()), (2, "Esper".to_string())]))
            .with_race_names(HashMap::from([(1, ClassNames { name: 1, female: 1 })]))
            .with_class_names(HashMap::from([(3, ClassNames { name: 2, female: 2 })]))
            .with_content_finder(data),
    );
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(GroupLib).unwrap();
    rt.register(ChatSystemLib).unwrap();
    rt.eval(
        "t",
        "require 'GroupLib' require 'ChatSystemLib' require 'Vector3' Log = {} Obj = {} \
         local function show(v) if type(v) ~= 'table' then return type(v) == 'userdata' and v:GetName() or tostring(v) end \
           local s = {} for k, x in pairs(v) do if x == true then s[#s + 1] = k end end table.sort(s) \
           return '{' .. table.concat(s, ',') .. '}' end \
         for _, e in ipairs({'Group_MemberFlagsChanged', 'Group_MentorRelationship', 'Group_MentorLeftAOI', \
         'Group_SetMark', 'Group_ReadyCheck', 'Group_Operation_Result'}) do \
           Obj['On' .. e] = function(_, ...) local a = {e} \
             for i = 1, select('#', ...) do a[#a + 1] = show((select(i, ...))) end \
             Log[#Log + 1] = table.concat(a, ':') end \
           Apollo.RegisterEventHandler(e, 'On' .. e, Obj) end \
         function Obj:OnMentor(list, bMentoring, bUpdate) local s = {} \
           for i, m in ipairs(list) do s[i] = m.unitMentee:GetName() .. m.tMemberInfo.nLevel end \
           Log[#Log + 1] = 'Group_Mentor:' .. table.concat(s, ',') .. ':' .. tostring(bMentoring) .. ':' .. tostring(bUpdate) end \
         Apollo.RegisterEventHandler('Group_Mentor', 'OnMentor', Obj) \
         function Obj:OnOrder(t) Log[#Log + 1] = 'Order:' .. table.concat(t, ',') end \
         Apollo.RegisterEventHandler('Group_MemberOrderChanged', 'OnOrder', Obj) \
         function Obj:OnChat(channel, t) local s = '' \
           for _, seg in ipairs(t.arMessageSegments) do s = s .. seg.strText end Log[#Log + 1] = '[' .. s .. ']' end \
         Apollo.RegisterEventHandler('ChatMessage', 'OnChat', Obj) \
         function Obj:OnMoved(t) Moved = t end Apollo.RegisterEventHandler('Group_UpdatePosition', 'OnMoved', Obj) \
         function Obj:OnRaids(t) Raids = t end Apollo.RegisterEventHandler('RaidInfoResponse', 'OnRaids', Obj)",
    )
    .unwrap();
    (rt, units)
}

fn eval(rt: &LuaRuntime, code: &str) -> String {
    rt.eval("t", code).unwrap().iter().map(|v| format!("{v:?}")).collect::<Vec<_>>().join(" ")
}

fn log(rt: &LuaRuntime) -> String {
    rt.fire_unit_events();
    rt.eval("t", "local s = table.concat(Log, ' ') Log = {} return s").unwrap()[0].to_string().unwrap()
}

fn who(character_id: u64) -> CharacterIdentity {
    CharacterIdentity { realm_id: 1, character_id }
}

fn item_who(character_id: u64) -> ItemCharacterIdentity {
    ItemCharacterIdentity { realm_id: 1, character_id }
}

/// Group 7: Ann (1, level 30), Bob (2, 10), the player Cat (3, 20) and Dan (4, 5), who mentors `dans` when not 0.
fn join(units: &Units, flags: u32, dans: u64) {
    let member = |(id, name, level, mentee): (u64, &str, u8, u64)| {
        let mut info = GroupMemberInfo { name: WString::from(name), level, race_id: 1, class_id: 3, ..Default::default() };
        if mentee != 0 {
            info.mentor = who(mentee);
        }
        GroupMember { identity: who(id), info, ..Default::default() }
    };
    let members = [(1, "Ann", 30, 0), (2, "Bob", 10, 0), (3, "Cat", 20, 0), (4, "Dan", 5, dans)].map(member).into();
    let group = GroupInfo { group_id: 7, flags, max_size: 5, members, leader: who(1), ..Default::default() };
    units.apply(&AnyMessage::GroupJoined(GroupJoined { self_identity: who(3), group }));
}

fn unit(units: &Units, id: u32, character: u64, name: &str, level: u32) {
    let u = UnitState { character: Some((1, character)), name: name.into(), level, kind: 20, ..UnitState::default() };
    units.insert(id, u);
}

#[test]
fn flags_that_flip_are_named() {
    let (rt, units) = runtime();
    let flags = |id, flags, from_promotion| {
        let m = GroupMemberFlagsChanged { group_id: 7, member: who(id), flags, from_promotion, ..Default::default() };
        units.apply(&AnyMessage::GroupMemberFlagsChanged(m));
    };
    flags(1, 0x4, false);
    join(&units, 1, 0);
    // The player (Cat) counts first: Ann is 2, Cat 1, Dan 4.
    flags(1, 0x6, true);
    flags(3, 0x20, false);
    flags(3, 0x20, false);
    flags(3, 0x800, false);
    flags(4, 0x8, false);
    flags(9, 0x8, false);
    assert_eq!(
        log(&rt),
        "Group_MemberFlagsChanged:2:true:{bCanInvite,bCanKick} Group_MemberFlagsChanged:1:false:{bTank} \
         Group_MemberFlagsChanged:1:false:{bReady,bTank} Group_MemberFlagsChanged:4:false:{bDisconnected}"
    );
    assert_eq!(
        eval(&rt, "return GroupLib.GetGroupMember(1).bReady, GroupLib.GetGroupMember(1).bTank, GroupLib.GetGroupMember(4).bIsOnline"),
        "Boolean(true) Boolean(false) Boolean(false)"
    );
    // The ready check counts its initiator the same way.
    let check = GroupReadyCheckStarted { group_id: 7, initiator: who(1), message: WString::from("go") };
    units.apply(&AnyMessage::GroupReadyCheckStarted(check));
    assert_eq!(log(&rt), "Group_ReadyCheck:2:go");
    // The stowed group's flags change in silence.
    let group = GroupInfo { group_id: 8, max_size: 5, members: vec![], leader: who(1), ..Default::default() };
    units.apply(&AnyMessage::GroupJoined(GroupJoined { self_identity: who(3), group }));
    flags(4, 0, false);
    assert_eq!(log(&rt), "");
    units.apply(&AnyMessage::GroupLeft(GroupLeft { group_id: 8, reason: 3 }));
    assert_eq!(eval(&rt, "return GroupLib.GetGroupMember(4).bIsOnline"), "Boolean(true)");
}

const VITALS: &str = "local m = GroupLib.GetGroupMember(3) return m.strCharacterName, m.nLevel, m.nEffectiveLevel, \
     m.nHealth, m.nHealthMax, m.nShield, m.nMana, m.strRaceName, m.strClassName";

#[test]
fn a_member_shows_its_unit_else_what_the_server_said() {
    let (rt, units) = runtime();
    join(&units, 1, 0);
    let names = r#"String("Human") String("Esper")"#;
    assert_eq!(eval(&rt, VITALS), format!(r#"String("Bob") Integer(10) Integer(0) Integer(0) Integer(0) Integer(0) Integer(0) {names}"#));
    // Half floats: 1000, 2000, 512 and 1.5.
    let m = GroupMemberStats {
        group_id: 7,
        member: who(2),
        level: 11,
        effective_level: 6,
        health: F16(0x63d0),
        health_max: F16(0x67d0),
        shield: F16(0x6000),
        mana: F16(0x3e00),
        ..Default::default()
    };
    units.apply(&AnyMessage::GroupMemberStats(m));
    assert_eq!(eval(&rt, VITALS), format!(r#"String("Bob") Integer(11) Integer(6) Integer(1000) Integer(2000) Integer(512) Integer(1) {names}"#));
    unit(&units, 0x22, 2, "Bob", 12);
    units.update(0x22, |u| u.health = 77);
    assert_eq!(eval(&rt, VITALS), format!(r#"String("Bob") Integer(12) Integer(0) Integer(77) Integer(0) Integer(0) Integer(0) {names}"#));
}

#[test]
fn positions_name_the_map_they_are_on() {
    let (rt, units) = runtime();
    join(&units, 1, 0);
    units.set_player_zone(101);
    let (x, z) = hex_corner(110, 110);
    let on = GroupWorldPosition { x: x + 5.0, y: 3.0, z: z + 5.0 };
    let off = GroupWorldPosition { x: 9000.0, y: 0.0, z: 9000.0 };
    let m = |group_id, world_id| GroupMemberPositions {
        group_id,
        world_id,
        members: vec![who(3), who(1), who(9), who(4)],
        positions: vec![on.clone(), on.clone(), on.clone(), off.clone()],
        zone_ids: vec![100; 4],
        combat_flags: vec![0, 1, 0, 2],
    };
    units.apply(&AnyMessage::GroupMemberPositions(m(8, WORLD as u16)));
    rt.fire_unit_events();
    assert_eq!(eval(&rt, "return Moved"), "Nil");
    units.apply(&AnyMessage::GroupMemberPositions(m(7, WORLD as u16)));
    rt.fire_unit_events();
    const MOVED: &str = "local s = '' for _, m in ipairs(Moved) do s = s .. m.nIndex .. m.tZoneMap.strName .. m.idWorld .. \
         tostring(m.bInCombatPvp) .. tostring(m.bInCombatPve) .. tostring(m.bInCombat) .. m.tWorldLoc.y .. ' ' end return s";
    let moved = rt.eval("t", MOVED).unwrap()[0].to_string().unwrap();
    assert!(moved.starts_with("1Glade870falsefalsefalse3 2Glade870truefalsetrue3 "), "{moved}");
    // Neither does a zone that does not go with the player's: another one, or one of the other kind.
    for (zone, shown) in [(101, 2), (102, 0), (200, 0), (999, 0), (100, 2)] {
        let mut m = m(7, WORLD as u16);
        m.zone_ids = vec![zone; 4];
        units.apply(&AnyMessage::GroupMemberPositions(m));
        rt.fire_unit_events();
        assert_eq!(eval(&rt, "return #Moved >= 2 and 2 or #Moved"), format!("Integer({shown})"), "zone {zone}");
    }
    // A world without a map lists no one.
    units.apply(&AnyMessage::GroupMemberPositions(m(7, 5)));
    rt.fire_unit_events();
    assert_eq!(eval(&rt, "return #Moved"), "Integer(0)");
}

const MENTORS: &str = "local s = '' for i = 1, GroupLib.GetMemberCount() do local m = GroupLib.GetGroupMember(i) \
     s = s .. m.strCharacterName .. (m.bIsMentoring and '>' .. m.nMenteeIdx or '') .. \
     (m.bIsMentored and '<' .. table.concat(m.tMentoredBy, ',') or '') .. ' ' end return s";

#[test]
fn mentoring_pairs_come_and_go() {
    let (rt, units) = runtime();
    for (id, character, name, level) in [(0x21, 1, "Ann", 30), (0x22, 2, "Bob", 10), (0x23, 3, "Cat", 20)] {
        unit(&units, id, character, name, level);
    }
    units.set_player(Some(0x23));
    // Dan's mentee is of a higher level: the pair the server names is not linked.
    join(&units, 1, 2);
    assert_eq!(log(&rt), "");
    let mentor = |member, mentee, stop| {
        let m = GroupMentorChanged { group_id: 7, member: item_who(member), mentee: item_who(mentee), stop, ..Default::default() };
        units.apply(&AnyMessage::GroupMentorChanged(m));
    };
    // Ann mentors the player, who then mentors Bob: Ann is let go.
    mentor(1, 3, false);
    assert_eq!(
        log(&rt),
        "Group_MentorRelationship:Ann:Cat [Ann is now mentoring Cat.] Group_Mentor:Bob10:false:true"
    );
    // The same pair again changes nothing.
    mentor(1, 3, false);
    assert_eq!(log(&rt), "Group_Mentor:Bob10:false:true");
    assert_eq!(eval(&rt, MENTORS), r#"String("Cat<2 Ann>1 Bob Dan>3 ")"#);
    mentor(3, 2, false);
    assert_eq!(
        log(&rt),
        "Group_MentorRelationship:Cat:Bob [Cat is now mentoring Bob.] Group_Mentor:Bob10:true:true"
    );
    assert_eq!(eval(&rt, MENTORS), r#"String("Cat>3 Ann Bob<1 Dan>3 ")"#);
    // No one may mentor a mentor, or someone above them.
    mentor(1, 3, false);
    mentor(2, 1, false);
    assert_eq!(eval(&rt, MENTORS), r#"String("Cat>3 Ann Bob<1 Dan>3 ")"#);
    log(&rt);
    mentor(3, 2, true);
    // The end has a line and no event of its own.
    assert_eq!(log(&rt), "[Cat is no longer mentoring any group members.] Group_Mentor:Bob10:false:true");
    assert_eq!(eval(&rt, MENTORS), r#"String("Cat Ann Bob Dan>3 ")"#);
    // Leaving the area only concerns a player whose unit is in a group.
    let left = |time_ms, clear| {
        units.apply(&AnyMessage::GroupMentorLeftArea(GroupMentorLeftArea { time_ms, clear }));
    };
    left(59_900, false);
    assert_eq!(log(&rt), "");
    units.update(0x23, |u| u.group_id = 7);
    left(59_900, false);
    left(0, true);
    assert_eq!(log(&rt), "Group_MentorLeftAOI:59:false Group_MentorLeftAOI:0:true");
}

#[test]
fn a_player_let_go_by_its_mentee_is_offered_another() {
    for in_combat in [false, true] {
        let (rt, units) = runtime();
        for (id, character, name, level) in [(0x22, 2, "Bob", 10), (0x23, 3, "Cat", 20), (0x24, 4, "Dan", 5)] {
            unit(&units, id, character, name, level);
        }
        units.set_player(Some(0x23));
        join(&units, 1, 0);
        let mentor = |member, mentee| {
            let (member, mentee) = (item_who(member), item_who(mentee));
            let m = GroupMentorChanged { group_id: 7, member, mentee, ..Default::default() };
            units.apply(&AnyMessage::GroupMentorChanged(m));
        };
        mentor(3, 2);
        units.update(0x23, |u| u.in_combat = in_combat);
        log(&rt);
        // Bob, whom the player mentors, mentors Dan: the window opens for the player, or it is told why not.
        mentor(2, 4);
        let expected = if in_combat {
            "Group_Operation_Result:Cat:25 Group_MentorRelationship:Bob:Dan [Bob is now mentoring Dan.]"
        } else {
            "Group_Mentor:Dan5:false:false Group_MentorRelationship:Bob:Dan [Bob is now mentoring Dan.] \
             Group_Mentor:Dan5:false:true"
        };
        assert_eq!(log(&rt), expected);
    }
}

#[test]
fn a_pair_that_mentors_already_is_linked_on_joining() {
    let (rt, units) = runtime();
    let member = |id, level, mentee: u64| {
        let mentor = if mentee != 0 { who(mentee) } else { CharacterIdentity::default() };
        GroupMember { identity: who(id), info: GroupMemberInfo { level, mentor, ..Default::default() }, ..Default::default() }
    };
    let members = vec![member(1, 30, 3), member(3, 20, 0)];
    let group = GroupInfo { group_id: 7, max_size: 5, members, leader: who(1), ..Default::default() };
    units.apply(&AnyMessage::GroupJoined(GroupJoined { self_identity: who(3), group }));
    // Neither unit is known.
    assert_eq!(log(&rt), "Group_MentorRelationship:nil:nil");
    assert_eq!(eval(&rt, "local m = GroupLib.GetGroupMember(1) return m.bIsMentored, m.tMentoredBy[1]"), "Boolean(true) Integer(2)");
}

#[test]
fn marks_and_places_of_the_group() {
    let (rt, units) = runtime();
    unit(&units, 0x22, 2, "Bob", 10);
    join(&units, 1, 0);
    let mark = |marker_id, unit_id| GroupMarkEntry { marker_id, unit_id };
    let list = GroupTargetMarkerList { group_id: 7, marks: vec![mark(3, 0x22), mark(4, 0x99)] };
    units.apply(&AnyMessage::GroupTargetMarkerList(list));
    assert_eq!(log(&rt), "Group_SetMark:3:Bob");
    assert_eq!(eval(&rt, "return GroupLib.GetGroupMember(3).nMarkerId, GroupLib.GetGroupMember(2).nMarkerId"), "Integer(3) Integer(0)");
    let order = GroupMemberOrder { group_id: 7, members: vec![item_who(4), item_who(3)], orders: vec![2, 6], ..Default::default() };
    units.apply(&AnyMessage::GroupMemberOrder(order));
    assert_eq!(log(&rt), "Order:4,1");
    assert_eq!(eval(&rt, "return GroupLib.GetGroupMember(4).nOrder, GroupLib.GetGroupMember(1).nOrder"), "Integer(3) Integer(7)");
}

#[test]
fn raid_lockouts_answer_the_slash_command() {
    let (rt, units) = runtime();
    eval(&rt, "ChatSystemLib.Command('/RaidInfo')");
    assert_eq!(units.drain_requests(), [ClientRequest::RaidInfoRequest(RaidInfoRequest {})]);
    let lockout = |world_id, prime_level| RaidLockoutEntry {
        saved_instance_id: 12_345_678_901_234_567_890,
        world_id,
        // 2016-01-05 10:00:00 UTC.
        expire_filetime: 130_964_616_000_000_000,
        days_from_now: 2.5,
        prime_level,
    };
    units.apply(&AnyMessage::RaidInfoResponse(RaidInfoResponse { lockouts: vec![lockout(1333, 3), lockout(9, 0)] }));
    rt.fire_unit_events();
    assert_eq!(
        eval(&rt, "local a, b = Raids[1], Raids[2] return a.strSavedInstanceId, a.nWorldId, a.nPrimeLevel, a.strWorldName, \
                   a.strDateExpireUTC, a.fDaysFromNow, b.strWorldName, #Raids"),
        r#"String("12345678901234567890") Integer(1333) Integer(3) String("Datascape") String("1/5/2016 10:00:00") Number(2.5) Nil Integer(2)"#
    );
}
