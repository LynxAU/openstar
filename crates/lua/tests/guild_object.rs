//! The `Game.Guild` object (`crate::guild_object`), the messages that change one guild (`crate::guild`,
//! `crate::guild_roster`, `crate::guild_bank`) with their events, and the chat channels a guild brings.

use std::rc::Rc;
use std::sync::Arc;

use openstar_lua::chat::ChatChannelRow;
use openstar_lua::guild::{GuildPermission, GuildPerkRow, GuildTables};
use openstar_lua::openstar_rules::{Formulas, SpellCast, SpellCasts};
use openstar_lua::openstar_wire::*;
use openstar_lua::{
    AchievementRow, ChatSystemLib, ClientRequest, GameInfo, GameLib, GuildLib, ItemData, ItemDef, ItemLib, LuaRuntime, MoneyLib, UnitLib,
    Units,
};

const REALM: u16 = 3;
const GUILD: u64 = 40;
const PARTY: u64 = 41;
/// The spell a boss token casts.
const SUMMON: u32 = 40743;
const ME: ItemCharacterIdentity = ItemCharacterIdentity { realm_id: REALM, character_id: 7 };

fn ident(guild_id: u64) -> GuildIdentity {
    GuildIdentity { realm_id: REALM, guild_id }
}

fn chat_row(id: u32, flags: u32, name: &str, command: &str) -> ChatChannelRow {
    ChatChannelRow { id, flags, name: name.into(), command: command.into(), ..Default::default() }
}

fn runtime() -> (LuaRuntime, Rc<Units>) {
    let perk = |id, required: [u32; 3], achievement| GuildPerkRow {
        id,
        title: format!("Perk {id}"),
        purchase_cost: 100 * id,
        required,
        achievement,
        activation: if id == 36 { SUMMON } else { 99 },
        ..Default::default()
    };
    let permission =
        |id, name: &str| GuildPermission { id, lua_variable: name.into(), ..Default::default() };
    let tables = GuildTables {
        permissions: vec![permission(3, "bChangeRankPermissions"), permission(8, "bInvite"), permission(11, "bMemberChat")],
        standard_parts: [4, 9].into_iter().collect(),
        perks: vec![perk(3, [36, 0, 0], 0), perk(36, [0; 3], 70)],
        boss_tokens: [(2, SUMMON)].into(),
        ..Default::default()
    };
    let texts: openstar_lua::communicator::TextLookup = Arc::new(|id| {
        let text = match id {
            0x6c => "Unknown",
            0x9cb88 => "$1n Officer",
            0x6a6f7 => "$1n is queued.",
            0x6a6f9 => "$1n locks soon.",
            0x6a6fc => "$1n left the queue.",
            _ => return None,
        };
        Some(text.to_string())
    });
    let spells = SpellCasts::from_spells([(SUMMON, SpellCast::default())]);
    let units = Rc::new(
        Units::new(Formulas::from_rows([]))
            .with_spells(spells)
            .with_guild_tables(tables)
            .with_chat_channels(vec![
                chat_row(2, 8, "System", "system"),
                chat_row(4, 0x1d, "Say", "say"),
                chat_row(15, 4, "Guild", "guild"),
                chat_row(16, 4, "Guild Officer", "gofficer"),
                chat_row(29, 4, "Warparty", "warparty"),
                chat_row(30, 4, "Warparty Officer", "wpofficer"),
            ])
            .with_chat_text_opt(Some(texts))
            .with_achievements([(70, AchievementRow::default()), (71, AchievementRow { flags: 2, ..Default::default() })]),
    );
    let info = Rc::new(GameInfo::default());
    info.realm_id.set(REALM);
    let mut rt = LuaRuntime::new().unwrap();
    rt.attach_units(Rc::clone(&units));
    rt.register(GameLib::new(info)).unwrap();
    rt.register(GuildLib).unwrap();
    rt.register(ChatSystemLib).unwrap();
    rt.register(UnitLib).unwrap();
    rt.register(ItemLib).unwrap();
    rt.register(MoneyLib).unwrap();
    rt.eval(
        "t",
        "GuildLib = require 'GuildLib' ChatSystemLib = require 'ChatSystemLib' Money = require 'Money' Log = {} Obj = {} \
         function Show(v) \
             if type(v) == 'table' then \
                 local keys, out = {}, {} for k in pairs(v) do keys[#keys + 1] = k end \
                 table.sort(keys, function(a, b) return tostring(a) < tostring(b) end) \
                 for _, k in ipairs(keys) do out[#out + 1] = tostring(k) .. '=' .. Show(v[k]) end \
                 return '{' .. table.concat(out, ',') .. '}' \
             elseif type(v) == 'userdata' then \
                 if v.GetAmount then return v:GetAmount() .. 'c' end \
                 if v.GetItemId then return 'item' .. v:GetItemId() .. 'x' .. v:GetStackCount() end \
                 return v.GetName and v:GetName() or 'userdata' \
             end return tostring(v) end \
         function Watch(...) for _, name in ipairs({...}) do \
             Obj[name] = function(_, ...) \
                 local out = { name } for i = 1, select('#', ...) do out[#out + 1] = Show((select(i, ...))) end \
                 Log[#Log + 1] = table.concat(out, ' ') end \
             Apollo.RegisterEventHandler(name, name, Obj) end end \
         function Take() local s = table.concat(Log, '; ') Log = {} return s end",
    )
    .unwrap();
    (rt, units)
}

fn text(rt: &LuaRuntime, code: &str) -> String {
    match rt.eval("t", code).unwrap().into_iter().next() {
        Some(mlua::Value::String(s)) => s.to_string_lossy(),
        v => panic!("{code}: {v:?}"),
    }
}

/// The events since the last call that `Watch` listens to.
fn log(rt: &LuaRuntime) -> String {
    rt.fire_unit_events();
    text(rt, "return Take()")
}

fn member(id: u64, name: &str, rank: u32) -> GuildMemberEntry {
    GuildMemberEntry {
        identity: ItemCharacterIdentity { realm_id: REALM, character_id: id },
        name: name.into(),
        rank_index: rank,
        level: 50,
        last_online_days: if id == ME.character_id { 0.0 } else { -2.0 },
        community_reserved_plot_index: u32::MAX,
        ..Default::default()
    }
}

/// A guild (`G`) with two bank tabs and a War Party (`W`), the player of the second rank in both.
fn join(rt: &LuaRuntime, units: &Units) {
    let mut ranks: [GuildRankData; 10] = Default::default();
    ranks[0] = GuildRankData { name: "Boss".into(), permissions: u32::MAX - 1, bank_money_limit: i64::MAX as u64, ..Default::default() };
    ranks[1] = GuildRankData {
        name: "Hand".into(),
        permissions: 1 << 11,
        bank_tab_permissions: 0b01_1010 << 6,
        ..Default::default()
    };
    // A rank that is not in use has bit 0.
    ranks[2].permissions = 1;
    let info = |guild_id, name: &str, guild_type| GuildInfo {
        guild_id,
        name: name.into(),
        guild_type,
        ranks: ranks.clone(),
        member_count: 2,
        influence: 900,
        war_coins: 5,
        bank_tab_count: 2,
        creation_offset_days: -30.0,
        pvp_stats: GuildPvpStats { wins: 6, losses: 3, draws: 1, rating: 1500, ..Default::default() },
        ..Default::default()
    };
    let me = GuildMemberEntry { pvp_wins: 3, pvp_losses: 2, ..member(7, "Me", 1) };
    units.apply(&AnyMessage::GuildSnapshot(GuildSnapshot {
        nameplate_index: 0,
        guilds: vec![info(GUILD, "Keepers", 1), info(PARTY, "Raiders", 3)],
        self_members: vec![me.clone(), me],
        withdraw_limits: Vec::new(),
    }));
    rt.eval("t", "W, G = unpack(GuildLib.GetGuilds())").unwrap();
    rt.fire_unit_events();
    units.drain_requests();
    rt.eval("t", "Take()").unwrap();
}

fn operation(op: u8, arg_u32: u32, arg_u64: u64, arg_str: &str) -> ClientRequest {
    ClientRequest::GuildOperation(GuildOperation {
        guild: ident(GUILD),
        arg_u32,
        arg_u64,
        arg_str: arg_str.into(),
        op,
    })
}

#[test]
fn operations_name_the_guild_and_count_ranks_from_0() {
    let (rt, units) = runtime();
    join(&rt, &units);
    for (code, want) in [
        ("G:Disband()", operation(1, 0, 0, "")),
        ("G:AddRank(3, 'New')", operation(2, 2, 0, "New")),
        ("G:RemoveRank(3)", operation(3, 2, 0, "")),
        ("G:ModifyRank(2, { bInvite = true, bChangeRankPermissions = false, bOther = true })", operation(4, 1, 1 << 8, "")),
        ("G:RenameRank(1, 'Top')", operation(0xf, 0, 0, "Top")),
        ("G:Promote('Ann')", operation(6, 0, 0, "Ann")),
        ("G:Demote('Ann')", operation(7, 0, 0, "Ann")),
        ("G:Invite('Bo')", operation(8, 0, 0, "Bo")),
        ("G:Kick('Bo')", operation(9, 0, 0, "Bo")),
        ("G:Leave()", operation(0xa, 0, 0, "")),
        ("G:PromoteMaster('Ann')", operation(0x15, 0, 1, "Ann")),
        ("G:SetAsNameplate()", operation(0x10, 0, 0, "")),
        ("G:SetMessageOfTheDay('Hi')", operation(0x1b, 0, 0, "Hi")),
        ("G:SetInfoMessage('Info')", operation(0x21, 0, 0, "Info")),
        ("G:SetMemberNoteSelf('alt')", operation(0x1c, 0, 0, "alt")),
        ("G:Rename('Kept')", operation(0x22, 0, 0, "Kept")),
        ("G:SetFlags({ bTax = true, bRecruiting = false, bRename = 1 })", operation(0x1d, 0, 0b1001, "")),
        ("G:PurchasePerk(36)", operation(0x19, 0, 36, "")),
        ("G:SetRankBankMoneyLimit(2, Money.new())", operation(0x18, 1, 0, "")),
        ("G:SetRankBankMoneyLimitToAll(2)", operation(0x18, 1, i64::MAX as u64, "")),
        ("G:SetRankBankRepairLimitToAll(2)", operation(0x1e, 1, i64::MAX as u64, "")),
        ("G:RequestMoneyLogs()", operation(0x1f, 0, 1000, "")),
        ("G:RequestRepairLogs()", operation(0x1f, 0, 2000, "")),
        ("G:RequestBankLogs(2)", operation(0x1f, 0, 101_000, "")),
        ("G:SetRecruitmentDemand(4, true, 9)", operation(0x24, 9, 1 << 32 | 4, "")),
        ("G:SetMyRecruitmentAvailability(true)", operation(0x27, 0, 1, "")),
    ] {
        rt.eval("t", code).unwrap();
        assert_eq!(units.drain_requests(), [want], "{code}");
    }
    rt.eval("t", "G:PurchasePerk(0) G:ActivatePerk(0) G:Modify(nil)").unwrap();
    assert_eq!(units.drain_requests(), []);
    // The client reads the argument of these two where the guild is.
    for code in ["G:Vote(1)", "G:Nominate('Ann')"] {
        assert!(rt.eval("t", code).unwrap_err().to_string().contains("bad argument #1"), "{code}");
    }
    // A guild that has gone does nothing, whatever the arguments.
    units.apply(&AnyMessage::GuildLeft(GuildLeft { guild: ident(GUILD) }));
    rt.eval("t", "G:Kick() G:AddRank() G:RequestMembers() G:OpenBankTab() assert(G:GetBankTab(1) == nil)").unwrap();
    assert_eq!(units.drain_requests(), []);
}

/// The client fires an event before it takes the next message, so the handlers of a disbanding's 0x04C9 still read the guild
/// its 0x0495 then takes away, as the stock `GuildAlerts` does. What comes after finds none.
#[test]
fn a_guild_that_goes_is_read_by_the_events_before_it() {
    let (rt, units) = runtime();
    join(&rt, &units);
    rt.eval(
        "t",
        "function Obj:OnResult(guild) Kept = guild Log[#Log + 1] = guild:GetName() .. ' ' .. guild:GetRanks()[1].strName end \
         function Obj:OnChange() Log[#Log + 1] = tostring(Kept and Kept:GetName()) .. #GuildLib.GetGuilds() end \
         Apollo.RegisterEventHandler('GuildResult', 'OnResult', Obj) Apollo.RegisterEventHandler('GuildChange', 'OnChange', Obj)",
    )
    .unwrap();
    units.apply(&AnyMessage::GuildResult(GuildResult { guild: ident(GUILD), result_code: 35, ..Default::default() }));
    units.apply(&AnyMessage::GuildLeft(GuildLeft { guild: ident(GUILD) }));
    assert_eq!(log(&rt), "Keepers Boss; nil1");
}

#[test]
fn getters_read_the_guild() {
    let (rt, units) = runtime();
    join(&rt, &units);
    assert_eq!(
        text(
            &rt,
            "return table.concat({ G:GetInfluence(), G:GetWarCoins(), G:GetBankTabCount(), G:GetBankTabSlots(), \
             G:GetCreationDate(), tostring(G:IsArenaTeam()), tostring(G:GetPvpRatings()), tostring(G:GetMyPvpRatings()), \
             Show(G:GetFlags()) }, ' ')"
        ),
        "900 5 2 64 -30 false nil nil {bMercenary=false,bRecruiting=false,bRename=false,bTax=false}"
    );
    assert_eq!(text(&rt, "return Show(W:GetPvpRatings())"), "{nDraws=1,nLosses=3,nRating=1500,nWins=6}");
    assert_eq!(text(&rt, "return Show(W:GetMyPvpRatings())"), "{fParticipation=0.5,nDraws=0,nLosses=2,nWins=3}");
    let rank = "local r = G:GetRanks() \
        return Show(r[2].arBankTab[2]) .. #r[2].arBankTab .. Show(r[1].bBankWithdrawLimitAll) \
        .. Show(r[2].bBankWithdrawLimitAll) .. Show(r[2].bValid) .. Show(r[3].bValid)";
    assert_eq!(text(&rt, rank), "{bAuthenticator=false,bDeposit=true,bVisible=true,idWithdrawLimit=3}2trueniltruefalse");
    let perks = "local p = G:GetPerk(36) \
        return Show(G:GetPerks()[1]) .. p.achRequired:GetId() .. p.splActivation:GetId() .. Show(G:GetPerk(9)) .. Show(W:GetPerk(3))";
    assert_eq!(
        text(&rt, perks),
        "{arRequiredIds={1=36,2=0,3=0},bIsUnlocked=false,idPerk=3,nActivateInfluenceCost=0,nPurchaseInfluenceCost=300,\
         strDescription=,strSprite=,strTitle=Perk 3}7040743{}{}"
    );
    rt.eval("t", "assert(G:GetPerk(0) == nil)").unwrap();
}

#[test]
fn one_guilds_messages_fire_their_events() {
    let (rt, units) = runtime();
    join(&rt, &units);
    rt.eval(
        "t",
        "Watch('GuildName', 'GuildFlags', 'GuildInfoMessage', 'GuildMessageOfTheDay', 'GuildStandard', 'GuildPvp', \
         'GuildPerkUnlocked', 'GuildPerkActivated', 'GuildPerkDeactivated', 'GuildNameplateChange', 'GuildResult', \
         'GuildInfluenceAndMoney', 'GuildWarCoinsChanged', 'WarPartyMatchResults', 'CommunityRenameResult')",
    )
    .unwrap();
    let guild = ident(GUILD);
    let layer = |part_id| GuildStandardPartGroup { part_id, dye_ramp_1: 1, dye_ramp_2: 2, dye_ramp_3: 3 };
    let standard = GuildStandard { background_icon: layer(4), foreground_icon: layer(9), scan_lines: layer(4) };
    for (m, want) in [
        (AnyMessage::GuildRenamed(GuildRenamed { guild: guild.clone(), new_name: "Kept".into() }), "GuildName Kept"),
        (AnyMessage::GuildFlagsUpdate(GuildFlagsUpdate { guild: guild.clone(), flags: 1 }), "GuildFlags Kept"),
        (
            AnyMessage::GuildInfoMessageUpdate(GuildInfoMessageUpdate { guild: guild.clone(), info_message: "I".into() }),
            "GuildInfoMessage Kept",
        ),
        (
            AnyMessage::GuildMessageOfTheDayUpdate(GuildMessageOfTheDayUpdate {
                guild: guild.clone(),
                message_of_the_day: "M".into(),
            }),
            "GuildMessageOfTheDay Kept",
        ),
        (AnyMessage::GuildStandardChanged(GuildStandardChanged { guild: guild.clone(), standard }), "GuildStandard Kept"),
        (AnyMessage::GuildPerkUnlocked(GuildPerkUnlocked { guild: guild.clone(), perk_id: 36 }), "GuildPerkUnlocked Kept 36"),
        (
            AnyMessage::GuildPerkActivated(GuildPerkActivated { guild: guild.clone(), perk_id: 36, remaining_days: 1.5 }),
            "GuildPerkActivated Kept 36",
        ),
        (
            AnyMessage::GuildCurrencyAndInfluenceUpdate(GuildCurrencyAndInfluenceUpdate {
                guild: guild.clone(),
                influence: 800,
                bonus_influence_remaining: 30,
                bank_money: 70,
                war_coins: 9,
            }),
            "GuildInfluenceAndMoney Kept 800 70c 30; GuildWarCoinsChanged Kept 4",
        ),
        (AnyMessage::GuildNameplateChange(GuildNameplateChange { guild: ident(PARTY) }), "GuildNameplateChange Raiders"),
        (AnyMessage::GuildNameplateChange(GuildNameplateChange { guild: ident(PARTY) }), ""),
        (
            AnyMessage::GuildPvpStatsUpdate(GuildPvpStatsUpdate {
                guild: ident(PARTY),
                wins: 1,
                losses: 2,
                draws: 3,
                rating: 4,
            }),
            "GuildPvp Raiders",
        ),
        (
            AnyMessage::GuildResult(GuildResult {
                guild: GuildIdentity::default(),
                rank_or_arg: 2,
                target_name: "Ann".into(),
                result_code: 9,
            }),
            "GuildResult nil Ann 2 9",
        ),
        (
            AnyMessage::WarPartyMatchResults(WarPartyMatchResults {
                team_results: [
                    WarPartyTeamMatchResult { rating: 1, repair_cost: 2, destroyed_plugs: 3, war_coins_earned: 4 },
                    WarPartyTeamMatchResult::default(),
                ],
            }),
            "WarPartyMatchResults {1={nDestroyedPlugs=3,nRating=1,nRepairCost=2,nWarCoinsEarned=4},\
             2={nDestroyedPlugs=0,nRating=0,nRepairCost=0,nWarCoinsEarned=0}}",
        ),
        (
            AnyMessage::CommunityRenameResult(CommunityRenameResult { community: guild.clone(), result_code: 14 }),
            "CommunityRenameResult 14",
        ),
        (AnyMessage::CommunityRenameResult(CommunityRenameResult { community: guild.clone(), result_code: 2 }), ""),
    ] {
        assert!(units.apply(&m), "{}", m.name());
        assert_eq!(log(&rt), want);
    }
    assert_eq!(
        text(
            &rt,
            "local p = G:GetPerk(36) return table.concat({ G:GetMessageOfTheDay(), G:GetInfoMessage(), \
             tostring(G:GetFlags().bTax), tostring(p.bIsUnlocked), p.fDurationInDays, \
             Show(G:GetStandard().tForegroundIcon), Show(W:GetPvpRatings()) }, ' ')"
        ),
        "M I true true 1.5 {idColor1=1,idColor2=2,idColor3=3,idPart=9} {nDraws=3,nLosses=2,nRating=4,nWins=1}"
    );
    // Half a day of the perk's time passes.
    units.set_clock(43_200_000);
    assert_eq!(text(&rt, "return tostring(G:GetPerk(36).fDurationInDays)"), "1");
    units.apply(&AnyMessage::GuildPerkDeactivated(GuildPerkDeactivated { guild: guild.clone(), perk_id: 36 }));
    assert_eq!(log(&rt), "GuildPerkDeactivated Kept 36");
    rt.eval("t", "assert(G:GetPerk(36).fDurationInDays == nil)").unwrap();
    // Nothing for a guild the player is not in.
    units.apply(&AnyMessage::GuildFlagsUpdate(GuildFlagsUpdate { guild: ident(99), flags: 1 }));
    assert_eq!(log(&rt), "");
    rt.eval("t", "G:Modify(G:GetStandard())").unwrap();
    assert!(matches!(&units.drain_requests()[..], [ClientRequest::GuildModifyStandard(m)] if m.standard.foreground_icon == layer(9)));
}

#[test]
fn the_roster_is_asked_for_once() {
    let (rt, units) = runtime();
    join(&rt, &units);
    rt.eval("t", "Watch('GuildMemberChange') Obj.R = function(_, g, r) Roster = r Log[#Log + 1] = g:GetName() .. #r end \
        Apollo.RegisterEventHandler('GuildRoster', 'R', Obj) G:RequestMembers()")
        .unwrap();
    assert_eq!(units.drain_requests(), [operation(0xb, 0, 0, "")]);
    let batch = |members, is_final_batch| {
        AnyMessage::GuildRosterBatch(GuildRosterBatch { guild: ident(GUILD), members, is_final_batch })
    };
    units.apply(&batch(vec![member(7, "Me", 1)], false));
    assert_eq!(log(&rt), "");
    units.apply(&batch(vec![member(9, "Cat", 0), member(8, "Ann", 0)], true));
    assert_eq!(log(&rt), "Keepers3");
    // By character id; the days go on.
    units.set_clock(86_400_000);
    let online = "local s = '' for _, m in ipairs(Roster) do s = s .. m.strName .. m.fLastOnline .. ' ' end return s";
    rt.eval("t", "G:RequestMembers()").unwrap();
    assert_eq!(log(&rt), "Keepers3");
    assert_eq!(text(&rt, online), "Me0 Ann3 Cat3 ");
    let mut future = member(9, "Cat", 0);
    future.last_online_days = 5.0;
    units.apply(&batch(vec![future], true));
    assert_eq!(log(&rt), "Keepers3");
    rt.eval("t", "local t = Roster[3].fLastOnline assert(t > 0 and t < 0.001)").unwrap();
    let removed = |id, member_count| {
        AnyMessage::GuildMemberRemoved(GuildMemberRemoved {
            guild: ident(GUILD),
            member: member(id, "", 0).identity,
            member_count,
            online_member_count: 3,
        })
    };
    units.apply(&removed(9, 2));
    assert_eq!(log(&rt), "GuildMemberChange Keepers");
    assert_eq!(
        text(&rt, "return Show(Roster[2])"),
        "{ePathType=0,eClass=0,fLastOnline=3,nCommunityReservedPlotIndex=-1,nLevel=50,nPvPDraws=0,nPvPLosses=0,\
         nPvPWins=0,nRank=1,strClass=,strName=Ann,strNote=}"
            .replace("{ePathType=0,eClass=0,", "{eClass=0,ePathType=0,")
    );
    rt.eval("t", "G:RequestMembers()").unwrap();
    assert_eq!(units.drain_requests(), []);
    assert_eq!(log(&rt), "Keepers2");

    // The player's own entry changes their rank.
    units.apply(&AnyMessage::GuildMemberUpdated(GuildMemberUpdated {
        guild: ident(GUILD),
        member: member(7, "Me", 0),
        member_count: 5,
        online_member_count: 4,
    }));
    assert!(log(&rt).starts_with("GuildMemberChange Keepers {"));
    units.apply(&removed(8, 4));
    assert_eq!(log(&rt), "GuildMemberChange Keepers");
    rt.eval("t", "G:RequestMembers() assert(G:GetMyRank() == 1 and G:GetMemberCount() == 4)").unwrap();
    assert_eq!(log(&rt), "Keepers1");

    // The guild sent again: its roster has to be asked for again.
    units.drain_requests();
    join(&rt, &units);
    rt.eval("t", "G:RequestMembers()").unwrap();
    assert_eq!(units.drain_requests(), [operation(0xb, 0, 0, "")]);
}

#[test]
fn a_queue_state_is_told_once() {
    let (rt, units) = runtime();
    join(&rt, &units);
    rt.eval(
        "t",
        "Watch('GuildQueueStateChanged') Obj.C = function(_, c, t) \
             Log[#Log + 1] = c:GetType() .. ' ' .. t.arMessageSegments[1].strText end \
         Apollo.RegisterEventHandler('ChatMessage', 'C', Obj)",
    )
    .unwrap();
    let state = |guild_id, queue_state| {
        AnyMessage::GuildQueueStateChanged(GuildQueueStateChanged { guild: ident(guild_id), queue_state })
    };
    units.apply(&state(PARTY, 4));
    units.apply(&state(PARTY, 4));
    assert_eq!(log(&rt), "GuildQueueStateChanged Raiders 0 4; 2 Raiders is queued.; 29 Raiders locks soon.");
    units.apply(&state(PARTY, 0));
    units.apply(&state(GUILD, 4));
    assert_eq!(
        log(&rt),
        "GuildQueueStateChanged Raiders 4 0; 2 Raiders left the queue.; GuildQueueStateChanged Keepers 0 4; \
         2 Keepers is queued."
    );
}

#[test]
fn a_recruitment_subscription_ends_by_itself() {
    let (rt, units) = runtime();
    rt.eval("t", "Watch('RecruitmentUnsubscribed') GuildLib.RecruitmentSubscribe() GuildLib.RecruitmentSubscribe()").unwrap();
    let ask = |subscribe| ClientRequest::GuildRecruitmentSubscribe(GuildRecruitmentSubscribe { subscribe });
    assert_eq!(units.drain_requests(), [ask(true)]);
    rt.eval("t", "GuildLib.RecruitmentUnsubscribe()").unwrap();
    units.set_clock(119_999);
    assert_eq!(units.drain_requests(), [ask(false)]);
    units.set_clock(120_000);
    assert_eq!(units.drain_requests(), [ask(false)]);
    assert_eq!(log(&rt), "RecruitmentUnsubscribed");
    rt.eval("t", "GuildLib.RecruitmentSubscribe()").unwrap();
    assert_eq!(units.drain_requests(), [ask(true)]);
}

fn args(values: [u64; 4]) -> [u8; 32] {
    let mut out = [0; 32];
    for (i, v) in values.iter().enumerate() {
        out[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
    }
    out
}

fn entry(event_id: u64, event_type: u32, values: [u64; 4]) -> GuildEventLogEntry {
    GuildEventLogEntry { event_id, event_type, args_raw: args(values), elapsed_days: -2.0 }
}

fn name_reply(result: u8, character_id: u64, name: &str) -> AnyMessage {
    AnyMessage::CharacterNameReply(CharacterNameReply {
        result,
        character: ChatCharacterIdentity { realm_id: REALM, character_id },
        name: name.encode_utf16().collect(),
        ..Default::default()
    })
}

#[test]
fn the_event_log_shows_names_once_they_come() {
    let (rt, units) = runtime();
    join(&rt, &units);
    units.entered_world();
    rt.eval("t", "Watch('GuildEventLogChange') G:RequestEventLogList()").unwrap();
    assert_eq!(units.drain_requests(), [operation(0x20, 0, 0, "")]);
    let list = vec![
        entry(5, 5, [8, 2, 1, 0]),
        entry(1, 0, [70, 0, 0, 0]),
        entry(2, 0, [71, 0, 0, 0]),
        entry(3, 1, [36, 0, 0, 0]),
        entry(4, 6, [0; 4]),
    ];
    units.apply(&AnyMessage::GuildEventLogList(GuildEventLogList {
        guild: ident(GUILD),
        is_bank_log: false,
        entries: list,
    }));
    assert!(matches!(&units.drain_requests()[..], [ClientRequest::CharacterInfo(m)] if m.character.character_id == 8));
    assert_eq!(log(&rt), "GuildEventLogChange Keepers");
    let shown = "local s = '' for _, e in ipairs(G:GetEventLogs()) do s = s .. e.eType .. e.fCreationTime \
        .. (e.achEarned and 'a' or '') .. (e.tGuildPerk and e.tGuildPerk.strTitle or '') \
        .. (e.strMemberName and (e.strMemberName .. e.nOldRank .. e.nNewRank) or '') .. ';' end return s";
    assert_eq!(text(&rt, shown), "0-2a;1-2Perk 36;6-2;5-2Unknown21;");
    units.apply(&name_reply(0, 8, "Ann"));
    assert_eq!(log(&rt), "GuildEventLogChange Keepers");
    assert!(text(&rt, shown).ends_with("5-2Ann21;"));
    // The log is there now.
    rt.eval("t", "G:RequestEventLogList()").unwrap();
    assert_eq!(units.drain_requests(), []);
    assert_eq!(log(&rt), "GuildEventLogChange Keepers");
    let gone = GuildEventLogRemoved { guild: ident(GUILD), event_id: 5 };
    units.apply(&AnyMessage::GuildEventLogRemoved(gone));
    assert!(!text(&rt, shown).contains("Ann"));
}

fn item(guid: u64, item_id: u32, location: u16, slot: u32, stack_count: u32) -> ItemRecord {
    ItemRecord {
        item_guid: guid,
        item_id,
        location: ItemLocation { location, slot },
        stack_count,
        ..Default::default()
    }
}

#[test]
fn the_bank_opens_tabs_and_moves_items() {
    let (rt, units) = runtime();
    join(&rt, &units);
    rt.eval("t", "Watch('GuildBankTab', 'GuildBankItem', 'GuildBankTabCount', 'GuildBankTabRename', 'GuildResult')").unwrap();
    rt.eval("t", "G:OpenBankTab(2)").unwrap();
    let open = |guild_id, tab_location| {
        ClientRequest::GuildBankOpenTab(GuildBankOpenTab { guild: ident(guild_id), tab_location })
    };
    assert_eq!(units.drain_requests(), [open(GUILD, 101)]);
    rt.eval("t", "W:OpenBankTab(1)").unwrap();
    assert_eq!(units.drain_requests(), [open(PARTY, 200)]);
    let snapshot = |tab_location, items| {
        AnyMessage::GuildBankTabSnapshot(GuildBankTabSnapshot { guild: ident(GUILD), tab_location, items })
    };
    units.apply(&snapshot(101, vec![item(91, 500, 101, 6, 3), item(90, 400, 101, 0, 1)]));
    assert_eq!(log(&rt), "GuildBankTab Keepers 2");
    let shown = "local s = '' for _, e in ipairs(G:GetBankTab(2)) do s = s .. e.nIndex .. ':' .. Show(e.itemInSlot) .. ' ' end return s";
    assert_eq!(text(&rt, shown), "1:item400x1 7:item500x3 ");
    rt.eval("t", "G:OpenBankTab(2) assert(#G:GetBankTab(1) == 0 and G:GetBankTab(3) == nil)").unwrap();
    assert_eq!(units.drain_requests(), []);
    assert_eq!(log(&rt), "GuildBankTab Keepers 2");
    units.apply(&snapshot(105, Vec::new()));
    assert_eq!(log(&rt), "GuildResult Keepers  0 64");

    // Two items of the bank, one onto the other; then to the bag, where the server finds the slot.
    let code = "assert(G:BeginBankItemTransfer(G:GetBankTab(2)[2].itemInSlot, 2) == 'DDGuildBankItem') \
        G:EndBankItemTransfer(2, 1) G:MoveBankItemToInventory(G:GetBankTab(2)[1].itemInSlot) G:EndBankItemTransfer(2, 1)";
    rt.eval("t", code).unwrap();
    let at = |location, slot| ItemLocation { location, slot };
    let transfer = |bank, inventory, bank_item_id, to, from, auto_place| {
        ClientRequest::GuildBankTransferItem(GuildBankTransferItem {
            guild: ident(GUILD),
            bank_item_guid: bank,
            inventory_item_guid: inventory,
            bank_item_id,
            dest_location: to,
            source_location: from,
            auto_place,
            stack_count: 0,
        })
    };
    assert_eq!(
        units.drain_requests(),
        [
            ClientRequest::GuildBankMoveItem(GuildBankMoveItem {
                guild: ident(GUILD),
                source_item_guid: 91,
                dest_item_guid: 90,
                source_location: at(101, 6),
                dest_location: at(101, 0),
                stack_count: 2,
            }),
            transfer(90, 0, 400, at(1, 0), at(101, 0), true),
        ]
    );
    assert_eq!(log(&rt), "GuildResult Keepers  0 69");
    // An item that has moved since it was picked, and one of the guild's into the War Party's bank.
    rt.eval("t", "G:BeginBankItemTransfer(G:GetBankTab(2)[1].itemInSlot)").unwrap();
    units.apply(&AnyMessage::GuildBankItemAdded(GuildBankItemAdded { guild: ident(GUILD), item: item(90, 400, 101, 1, 1) }));
    rt.eval("t", "G:EndBankItemTransfer(2, 3) W:BeginBankItemTransfer(G:GetBankTab(2)[1].itemInSlot) W:EndBankItemTransfer(1, 1)")
        .unwrap();
    assert_eq!(units.drain_requests(), []);
    assert_eq!(
        log(&rt),
        "GuildBankItem Keepers 2 2 item400x1 false; GuildResult Keepers  0 69; GuildResult Raiders  0 68"
    );

    // An item of the bag onto a slot with an item.
    units.apply(&AnyMessage::ItemAdd(ItemAdd { item: item(5, 600, 1, 3, 1), ..Default::default() }));
    rt.eval("t", "G:BeginBankItemTransfer(require('Item').GetItemFromInventoryLoc(259))").unwrap();
    rt.eval("t", "G:EndBankItemTransfer(2, 7)").unwrap();
    assert_eq!(units.drain_requests(), [transfer(91, 5, 500, at(101, 6), at(1, 3), false)]);
    rt.fire_unit_events();
    rt.eval("t", "Take()").unwrap();

    units.apply(&AnyMessage::GuildBankItemAdded(GuildBankItemAdded { guild: ident(GUILD), item: item(92, 700, 100, 1, 2) }));
    units.apply(&AnyMessage::GuildBankItemStackUpdate(GuildBankItemStackUpdate {
        guild: ident(GUILD),
        item_guid: 92,
        stack_count: 9,
    }));
    assert_eq!(log(&rt), "GuildBankItem Keepers 1 2 item700x9 false; GuildBankItem Keepers 1 2 item700x9 false");
    units.apply(&AnyMessage::GuildBankItemRemoved(GuildBankItemRemoved { guild: ident(GUILD), item_guid: 92 }));
    assert_eq!(log(&rt), "GuildBankItem Keepers 1 2 item700x9 true");

    units.apply(&AnyMessage::GuildBankTabCountUpdate(GuildBankTabCountUpdate { guild: ident(GUILD), tab_count: 3 }));
    units.apply(&AnyMessage::GuildBankTabCountUpdate(GuildBankTabCountUpdate { guild: ident(GUILD), tab_count: 3 }));
    let mut tab_names: [WString; 10] = Default::default();
    tab_names[2] = "Ore".into();
    rt.eval("t", "assert(G:GetBankTabName(3) == nil)").unwrap();
    units.apply(&AnyMessage::GuildBankTabNamesUpdate(GuildBankTabNamesUpdate { guild: ident(GUILD), tab_names }));
    assert_eq!(log(&rt), "GuildBankTabCount Keepers; GuildBankTabRename Keepers");
    rt.eval("t", "assert(G:GetBankTabCount() == 3 and G:GetBankTabName(3) == 'Ore') G:RenameBankTab(3, 'Wood')").unwrap();
    assert!(matches!(&units.drain_requests()[..], [ClientRequest::GuildRenameBankTab(m)] if m.tab_location == 102));
}

#[test]
fn bank_rights_money_and_logs() {
    let (rt, units) = runtime();
    join(&rt, &units);
    units.entered_world();
    rt.eval("t", "Watch('GuildBankLog')").unwrap();
    // The second rank's word has the second tab's rights; the first tab's are added.
    rt.eval("t", "G:SetBankTabPermissions(2, 1, { { bVisible = true, bDeposit = 1, idWithdrawLimit = 8 } })").unwrap();
    assert_eq!(units.drain_requests(), [operation(0x17, 1, 0b01_1010 << 6 | 0b00_1111, "")]);

    rt.eval("t", "local m = Money.new() m:SetAmount(50) G:DepositMoney(m) G:WithdrawMoney(m) G:DepositMoney(5)").unwrap();
    let money = |delta: i64| {
        ClientRequest::GuildBankTransferMoney(GuildBankTransferMoney { guild: ident(GUILD), money_delta: delta as u64 })
    };
    assert_eq!(units.drain_requests(), [money(-50), money(50)]);

    // The event waits for both names; the server does not know one of them.
    units.apply(&AnyMessage::GuildEventLogList(GuildEventLogList {
        guild: ident(GUILD),
        is_bank_log: true,
        entries: vec![entry(1, 1000, [8, 0, 25, 0]), entry(2, 101_001, [9, 500, 4, 0])],
    }));
    assert_eq!(units.drain_requests().len(), 2);
    units.apply(&name_reply(0, 8, "Ann"));
    assert_eq!(log(&rt), "");
    units.apply(&name_reply(1, 9, ""));
    assert_eq!(
        log(&rt),
        "GuildBankLog Keepers {1={fOccuredAgoDays=2,strName=Ann,uMoneyDeposit=25c},\
         2={fOccuredAgoDays=2,nStack=4,nTab=2,strName=Unknown,uItemWithdraw=item500x0}}"
    );
    assert_eq!(units.drain_requests(), []);
}

#[test]
fn boss_tokens_and_unit_members() {
    let (mut rt, units) = runtime();
    join(&rt, &units);
    rt.eval("t", "Watch('WarPartyBossTokensUpdated', 'UnitMemberOfGuildChange') G:ListBossTokens() W:ListBossTokens()").unwrap();
    let request = WarPartyListBossTokensRequest { guild: ident(PARTY) };
    assert_eq!(units.drain_requests(), [ClientRequest::WarPartyListBossTokens(request)]);
    units.apply(&AnyMessage::WarPartyBossTokensUpdate(WarPartyBossTokensUpdate {
        guild: ident(PARTY),
        tokens: vec![WarPartyBossTokenEntry { item_id: 8, count: 2 }, WarPartyBossTokenEntry { item_id: 9, count: 0 }],
    }));
    rt.eval("t", "W:ListBossTokens()").unwrap();
    assert_eq!(log(&rt), "WarPartyBossTokensUpdated Raiders; WarPartyBossTokensUpdated Raiders");
    assert_eq!(text(&rt, "return Show(W:GetBossTokens())"), "{1={nCount=2,nItemId=8}}");

    // A token the party has casts its spell.
    rt.attach_items(Rc::new(ItemData {
        items: [8, 10].map(|id| (id, ItemDef { id, warplot_boss_token: 2, ..Default::default() })).into(),
        ..Default::default()
    }));
    units.set_player(Some(20));
    units.apply(&AnyMessage::RegisterWorldUnit(RegisterWorldUnit { unit_id: 20, ..Default::default() }));
    units.drain_requests();
    rt.eval("t", "W:UseBossToken(10) W:UseBossToken(8)").unwrap();
    let token = WarPartyUseBossToken { guild: ident(PARTY), item_id: 8, client_cast_id: 1 };
    assert_eq!(units.drain_requests(), [ClientRequest::WarPartyUseBossToken(token)]);

    units.apply(&AnyMessage::RegisterWorldUnit(RegisterWorldUnit { unit_id: 20, ..Default::default() }));
    let members = |guild_id| {
        AnyMessage::UnitGuildMembershipsUpdate(UnitGuildMembershipsUpdate {
            unit_id: 20,
            guilds: vec![GuildIdEntry { guild_id }],
        })
    };
    rt.eval("t", "Obj.U = function(_, u) Log[#Log + 1] = tostring(G:IsUnitMember(u)) .. tostring(W:IsUnitMember(u)) end \
        Apollo.RegisterEventHandler('UnitMemberOfGuildChange', 'U', Obj) assert(G:IsUnitMember(nil) == false)")
        .unwrap();
    units.apply(&members(GUILD));
    assert!(log(&rt).ends_with("truefalse"));
    units.apply(&members(PARTY));
    assert!(log(&rt).ends_with("falsetrue"));
}

#[test]
fn a_guild_brings_its_chat_channels() {
    let (rt, units) = runtime();
    rt.eval("t", "Watch('ChatJoin', 'ChatLeave', 'GuildChange')").unwrap();
    join(&rt, &units);
    let channels = "local s = '' for _, c in ipairs(ChatSystemLib.GetChannels()) do \
        s = s .. c:GetType() .. c:GetName() .. tostring(c:CanSend()) .. ' ' end return s";
    // The second rank may speak to the members (bit 11), not to the officers.
    assert_eq!(
        text(&rt, channels),
        "2Systemfalse 4Saytrue 15Keeperstrue 16Keepers Officerfalse 29Raiderstrue 30Raiders Officerfalse "
    );
    assert_eq!(text(&rt, "return G:GetChannel():GetCommand() .. W:GetChannel():GetCommand()"), "guildwarparty");
    rt.eval("t", "G:GetChannel():Send('hi')").unwrap();
    assert!(matches!(&units.drain_requests()[..], [ClientRequest::ChatSend(m)] if (m.channel.r#type, m.channel.id) == (15, GUILD)));
    units.apply(&AnyMessage::GuildRenamed(GuildRenamed { guild: ident(GUILD), new_name: "Kept".into() }));
    assert_eq!(text(&rt, "return G:GetChannel():GetName()"), "Kept");
    units.apply(&AnyMessage::GuildLeft(GuildLeft { guild: ident(GUILD) }));
    assert_eq!(log(&rt).matches("ChatLeave").count(), 2);
    assert_eq!(text(&rt, channels), "2Systemfalse 4Saytrue 29Raiderstrue 30Raiders Officerfalse ");
}
