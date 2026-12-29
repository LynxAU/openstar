//! The `Game.Guild` object (`FUN_140433470`, methods registered by `FUN_140695c20`) over the guild list
//! (`crate::guild`).
//!
//! It holds a guild id and looks the guild up on each call (`FUN_1405845f0`): once the guild has gone a getter returns
//! nil (`IsNameplate`, `IsArenaTeam` and `IsUnitMember` false) and a request does nothing, before its arguments are
//! looked at. Ranks, bank tabs and slots count from 1.
//!
//! Most requests are 0x04B1 GuildOperation with an op of their own (`spec/protocol/0x04B1-GuildOperation.md`). The
//! server's answers change the list; nothing is changed here first.
//!
//! - `RequestMembers`, `RequestEventLogList` and `ListBossTokens` ask once: when the data is there they fire its event
//!   (`GuildRoster`, `GuildEventLogChange`, `WarPartyBossTokensUpdated`) instead.
//! - `Vote` and `Nominate` read their argument at index 1, which is the guild itself, so they always raise the argument
//!   error (`FUN_140697270`, `FUN_140697300`).
//! - `SetFlags` and `ModifyRank` send exactly the bits their table names: what it leaves out is cleared.
//! - `GetEventLogs` gives each event's `eType`, `fCreationTime` (days from now, negative) and by type `achEarned`,
//!   `tGuildPerk`, or `strMemberName` with `nOldRank` / `nNewRank`.
//!
//! A rank's permissions are bits by the `GuildPermission.tbl` `ID`, but for bit 0, which is set for a rank that is not in
//! use (`GetRanks` gives it turned round as `bValid`, the first name of the list `FUN_140695c20` makes).
//!
//! **PROVISIONAL**: which of an event's arguments is the old rank and which the new (the second and the third);
//! `ModifyRank` never sets bit 0, whatever `bValid` says (`FUN_14057eb50` is not read).
//!
//! The recruitment getters give an unset guild's values, as no message with a spec fills them ([`add_recruitment`]). No
//! stock addon calls them.

use mlua::{Lua, Table, UserData, UserDataMethods, Value};
use openstar_wire::{
    GuildActivatePerk, GuildBankTransferMoney, GuildIdentity, GuildModifyStandard, GuildOperation, GuildRenameBankTab,
    GuildSetStandard, GuildStandard, GuildStandardPartGroup, ItemLocation, WarPartyListBossTokensRequest,
    WarPartyUseBossToken,
};

use crate::chat::{check_integer, check_string, LuaChatChannel};
use crate::guild::{flags_arg, Guild, GuildPerkRow, GUILD_FLAG_NAMES};
use crate::guild_bank::{Picked, TabRights, NO_TAB};
use crate::item::LuaItem;
use crate::money::{currency_type, money_of, Money};
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, LuaUnit, Units};

/// A `Game.Guild` object: a guild id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaGuild(pub u64);

pub(crate) fn guild_of(v: &Value) -> Option<LuaGuild> {
    let Value::UserData(ud) = v else { return None };
    ud.borrow::<LuaGuild>().ok().map(|g| *g)
}

/// The guild `this` names, if it is still in the list.
fn with_guild<R>(lua: &Lua, this: &Value, f: impl FnOnce(&Guild) -> R) -> Option<R> {
    let id = guild_of(this)?.0;
    let u = units(lua)?;
    let guilds = u.guilds();
    guilds.readable(id).map(f)
}

/// What a request on a guild of the list works with.
pub(crate) struct Call {
    units: std::rc::Rc<Units>,
    /// The realm (`DAT_140c635f0 + 0x1680`) and guild id its messages carry.
    guild: GuildIdentity,
    kind: u32,
}

impl Call {
    /// The call on `this`, `None` when it is no guild of the list.
    fn on(lua: &Lua, this: &Value) -> Option<Call> {
        let kind = with_guild(lua, this, |g| g.kind)?;
        let guild = GuildIdentity { realm_id: realm_id(lua), guild_id: guild_of(this)?.0 };
        Some(Call { units: units(lua)?, guild, kind })
    }

    /// The call on the player's first guild `pick` takes.
    pub(crate) fn find(lua: &Lua, units: &std::rc::Rc<Units>, pick: impl Fn(&Guild) -> bool) -> Option<Call> {
        let found = units.guilds().list().iter().find(|g| pick(g)).map(|g| (g.id, g.kind));
        let (id, kind) = found?;
        Some(Call { units: units.clone(), guild: GuildIdentity { realm_id: realm_id(lua), guild_id: id }, kind })
    }

    /// Reads the guild.
    pub(crate) fn read<R>(&self, f: impl FnOnce(&Guild) -> R) -> Option<R> {
        self.units.guilds().get(self.guild.guild_id).map(f)
    }

    /// `FUN_14057fc00`: 0x04B2.
    pub(crate) fn activate_perk(self, perk: u32) {
        self.units.push_request(ClientRequest::GuildActivatePerk(GuildActivatePerk {
            guild: self.guild,
            reserved_10: 0,
            perk_id: perk.into(),
            reserved_20: "".into(),
            operation: op::ACTIVATE_PERK,
        }));
    }

    /// `FUN_14057f920`: 0x04B3.
    pub(crate) fn rename_bank_tab(self, location: u32, name: &str) {
        self.units.push_request(ClientRequest::GuildRenameBankTab(GuildRenameBankTab {
            guild: self.guild,
            reserved_10: 0,
            tab_location: location.into(),
            new_name: name.into(),
            operation: op::RENAME_BANK_TAB,
        }));
    }

    /// `FUN_14057ee50`.
    pub(crate) fn open_bank_tab(self, location: u32) {
        self.units.open_bank_tab(self.guild, location);
    }

    /// `FUN_14057fb20`: 0x04A8 with the credits taken out (a deposit is negative), when they are no more than the trade
    /// limit or there is none (`FUN_1403b5040`); whether sent.
    pub(crate) fn transfer_money(self, taken: i64) -> bool {
        let limited = self.units.reward_property_int(crate::reward_property::MONEY_TRADE_LIMIT, 0) != 0;
        let may = !limited || taken.unsigned_abs() <= self.units.wallet().trade_limit;
        if may {
            self.units.push_request(ClientRequest::GuildBankTransferMoney(GuildBankTransferMoney {
                guild: self.guild,
                money_delta: taken as u64,
            }));
        }
        may
    }

    /// `FUN_14057f0b0`: the item at one location to another; [`Units::transfer`] refuses an empty one.
    pub(crate) fn move_bank_item(self, from: ItemLocation, count: u32, to: ItemLocation) {
        let at = |i: &crate::item::ItemInstance| (i.location, i.slot) == (from.location, from.slot);
        let banked = self.read(|g| g.bank.items.values().find(|i| at(i)).map(|i| i.guid)).flatten();
        let item = banked.or_else(|| self.units.item_at(from.location, from.slot).map(|i| i.guid));
        self.units.transfer(self.guild, item.unwrap_or(0), count, to, false);
    }

    /// The location of the bank tab `tab` counts from 1.
    pub(crate) fn tab_location(&self, tab: i64) -> u32 {
        let base = if self.kind == TYPE_GUILD { 100 } else { 200 };
        (base + tab - 1) as u32
    }

    /// 0x04B1.
    pub(crate) fn operation(&self, op: u8, arg_u32: u32, arg_u64: u64, text: &str) {
        self.units.push_request(ClientRequest::GuildOperation(GuildOperation {
            guild: self.guild.clone(),
            arg_u32,
            arg_u64,
            arg_str: text.into(),
            op,
        }));
    }
}

/// The realm the guild messages carry; see [`crate::GameInfo::realm_id`].
fn realm_id(lua: &Lua) -> u16 {
    crate::gamelib::game_info(lua).map_or(0, |i| i.realm_id.get())
}

pub(crate) const TYPE_GUILD: u32 = 1;
pub(crate) const TYPE_WAR_PARTY: u32 = 3;
/// The arena team types, by size.
const ARENA_TYPES: std::ops::RangeInclusive<u32> = 4..=6;

/// The ops of 0x04B1 (`spec/protocol/0x04B1-GuildOperation.md`).
pub(crate) mod op {
    pub const DISBAND: u8 = 0x01;
    pub const ADD_RANK: u8 = 0x02;
    pub const REMOVE_RANK: u8 = 0x03;
    pub const MODIFY_RANK: u8 = 0x04;
    pub const VOTE: u8 = 0x05;
    pub const PROMOTE: u8 = 0x06;
    pub const DEMOTE: u8 = 0x07;
    pub const INVITE: u8 = 0x08;
    pub const KICK: u8 = 0x09;
    pub const LEAVE: u8 = 0x0a;
    pub const REQUEST_MEMBERS: u8 = 0x0b;
    pub const RENAME_RANK: u8 = 0x0f;
    pub const SET_AS_NAMEPLATE: u8 = 0x10;
    pub const PROMOTE_MASTER: u8 = 0x15;
    pub const RENAME_BANK_TAB: u8 = 0x16;
    pub const SET_BANK_TAB_PERMISSIONS: u8 = 0x17;
    pub const SET_RANK_MONEY_LIMIT: u8 = 0x18;
    pub const PURCHASE_PERK: u8 = 0x19;
    pub const ACTIVATE_PERK: u8 = 0x1a;
    pub const SET_MESSAGE_OF_THE_DAY: u8 = 0x1b;
    pub const SET_MEMBER_NOTE_SELF: u8 = 0x1c;
    pub const SET_FLAGS: u8 = 0x1d;
    pub const SET_RANK_REPAIR_LIMIT: u8 = 0x1e;
    pub const REQUEST_LOGS: u8 = 0x1f;
    pub const REQUEST_EVENT_LOG: u8 = 0x20;
    pub const SET_INFO_MESSAGE: u8 = 0x21;
    pub const RENAME: u8 = 0x22;
    pub const SET_RECRUITMENT_DESCRIPTION: u8 = 0x23;
    pub const SET_RECRUITMENT_DEMAND: u8 = 0x24;
    pub const SET_CLASSIFICATION: u8 = 0x25;
    pub const SET_RECRUITMENT_MIN_LEVEL: u8 = 0x26;
    pub const SET_MY_RECRUITMENT: u8 = 0x27;
}

/// The requests with nothing but the guild.
const PLAIN_OPS: [(&str, u8); 3] =
    [("Disband", op::DISBAND), ("Leave", op::LEAVE), ("SetAsNameplate", op::SET_AS_NAMEPLATE)];

/// The requests with a text (`luaL_checkstring`), and the 64-bit argument that goes with it.
const TEXT_OPS: [(&str, u8, u64); 10] = [
    ("Kick", op::KICK, 0),
    ("Invite", op::INVITE, 0),
    ("Promote", op::PROMOTE, 0),
    ("PromoteMaster", op::PROMOTE_MASTER, 1),
    ("Demote", op::DEMOTE, 0),
    ("SetMessageOfTheDay", op::SET_MESSAGE_OF_THE_DAY, 0),
    ("SetInfoMessage", op::SET_INFO_MESSAGE, 0),
    ("SetMemberNoteSelf", op::SET_MEMBER_NOTE_SELF, 0),
    ("Rename", op::RENAME, 0),
    ("SetRecruitmentDescription", op::SET_RECRUITMENT_DESCRIPTION, 0),
];

/// The logs `FUN_14057f020` asks for: the kind of event, and which tab's.
const MONEY_LOGS: u64 = 1000;
const REPAIR_LOGS: u64 = 2000;
const TAB_LOGS: u64 = 100_000;
/// The limit of a rank without one.
const NO_LIMIT: u64 = i64::MAX as u64;
/// `GameFormula.tbl` row whose `dataint0` is a bank tab's slots, 64 without the row.
const TAB_SLOTS_FORMULA: (u32, u32) = (0x284, 0x40);

/// A rank argument (`luaL_checkinteger`): counted from 1, 0 stays 0.
fn rank_arg(v: &Value, name: &str) -> mlua::Result<u32> {
    let rank = check_integer(v, 2, name)? as i32;
    Ok(if rank > 0 { rank - 1 } else { rank } as u32)
}

/// Lua's truth of a table field.
fn truthy(t: &Table, key: &str) -> mlua::Result<bool> {
    Ok(!matches!(t.get::<Value>(key)?, Value::Nil | Value::Boolean(false)))
}

/// The bits of the names in `t` that are true, by the bit each has.
fn mask_of<'a>(t: &Value, names: impl Iterator<Item = (&'a str, u32)>) -> mlua::Result<u32> {
    let Value::Table(t) = t else { return Ok(0) };
    let mut mask = 0;
    for (name, bit) in names {
        if truthy(t, name)? {
            mask |= 1u32.checked_shl(bit).unwrap_or(0);
        }
    }
    Ok(mask)
}

/// `FUN_14069d600`: a layer of a standard as `GuildLib.Create` reads one.
fn part_table(lua: &Lua, p: &GuildStandardPartGroup) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("idPart", p.part_id)?;
    t.set("idColor1", p.dye_ramp_1)?;
    t.set("idColor2", p.dye_ramp_2)?;
    t.set("idColor3", p.dye_ramp_3)?;
    Ok(t)
}

/// `FUN_14069d3d0`.
fn standard_table(lua: &Lua, s: &GuildStandard) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("tBackgroundIcon", part_table(lua, &s.background_icon)?)?;
    t.set("tForegroundIcon", part_table(lua, &s.foreground_icon)?)?;
    t.set("tScanLines", part_table(lua, &s.scan_lines)?)?;
    Ok(t)
}

/// `FUN_140580280`: a perk as `GetPerks`, `GetPerk` and `GetEventLogs` give it; empty without a row, and for any
/// organization but a guild.
fn perk_table(lua: &Lua, guild: &Guild, row: Option<&GuildPerkRow>, clock: u32) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let Some(row) = row.filter(|_| guild.kind == TYPE_GUILD) else { return Ok(t) };
    t.set("idPerk", row.id)?;
    t.set("strTitle", row.title.as_str())?;
    let u = units(lua);
    let description = u.as_ref().map_or_else(|| row.description.clone(), |u| u.format_text(&row.description, &[]));
    t.set("strDescription", description)?;
    t.set("strSprite", row.sprite.as_str())?;
    t.set("nPurchaseInfluenceCost", row.purchase_cost)?;
    t.set("nActivateInfluenceCost", row.activate_cost)?;
    if u.is_some_and(|u| u.spells().get(row.activation).is_some()) {
        t.set("splActivation", crate::buff::LuaSpell(row.activation))?;
    }
    t.set("arRequiredIds", lua.create_sequence_from(row.required)?)?;
    t.set("achRequired", crate::Achievement::of(lua, row.achievement))?;
    t.set("bIsUnlocked", guild.unlocked_perks.checked_shr(row.id).unwrap_or(0) & 1 != 0)?;
    if let Some(end) = guild.active_perks.get(&row.id) {
        t.set("fDurationInDays", end.days_from(clock))?;
    }
    Ok(t)
}

impl UserData for LuaGuild {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        // FUN_1406959c0: the two objects' guild ids.
        m.add_meta_function("__eq", |_, (a, b): (Value, Value)| {
            Ok(matches!((guild_of(&a), guild_of(&b)), (Some(a), Some(b)) if a == b))
        });
        add_getters(m);
        add_requests(m);
        add_bank_methods(m);
        add_recruitment(m);
    }
}

fn add_getters<M: UserDataMethods<LuaGuild>>(m: &mut M) {
    // FUN_1406968d0, FUN_140698650, FUN_1406986d0, FUN_1406984d0 (from 1), FUN_140698a80, FUN_140698b00, FUN_140699030,
    // FUN_14069abd0, FUN_14069d070, FUN_1406998a0: numbers, read as signed.
    type Number = fn(&Guild) -> u32;
    let numbers: [(&str, Number); 10] = [
        ("GetType", |g| g.kind),
        ("GetMemberCount", |g| g.member_count),
        ("GetOnlineMemberCount", |g| g.online_member_count),
        ("GetMyRank", |g| g.my_rank.wrapping_add(1)),
        ("GetInfluence", |g| g.influence),
        ("GetBonusInfluenceRemaining", |g| g.bonus_influence),
        ("GetWarCoins", |g| g.war_coins),
        ("GetQueueState", |g| g.queue_state),
        ("GetGuildClassification", |g| g.classification),
        ("GetBankTabCount", |g| g.bank.tabs.len() as u32),
    ];
    for (name, get) in numbers {
        m.add_function(name, move |lua, this: Value| Ok(with_guild(lua, &this, |g| get(g) as i32)));
    }
    // FUN_140696950, FUN_14069b690, FUN_14069b840.
    type Text = fn(&Guild) -> &str;
    let texts: [(&str, Text); 3] = [
        ("GetName", |g| &g.name),
        ("GetMessageOfTheDay", |g| &g.message_of_the_day),
        ("GetInfoMessage", |g| &g.info_message),
    ];
    for (name, get) in texts {
        m.add_function(name, move |lua, this: Value| Ok(with_guild(lua, &this, |g| get(g).to_string())));
    }
    // FUN_140698590 / FUN_140699dd0: false for a guild that has gone.
    m.add_function("IsNameplate", |lua, this: Value| {
        Ok(with_guild(lua, &this, |g| g.is_nameplate).unwrap_or(false))
    });
    m.add_function("IsArenaTeam", |lua, this: Value| {
        Ok(with_guild(lua, &this, |g| ARENA_TYPES.contains(&g.kind)).unwrap_or(false))
    });
    // FUN_14069d350.
    m.add_function("GetMyRecruitmentAvailability", |lua, this: Value| {
        Ok(with_guild(lua, &this, |g| g.my_recruitment))
    });
    // FUN_14069b980: the days from now, negative for the past.
    m.add_function("GetCreationDate", |lua, this: Value| {
        let clock = units(lua).map_or(0, |u| u.clock());
        Ok(with_guild(lua, &this, |g| g.created.days_from(clock)))
    });
    m.add_function("GetRanks", |lua, this: Value| ranks(lua, &this));
    // FUN_140698310.
    m.add_function("GetFlags", |lua, this: Value| {
        with_guild(lua, &this, |g| g.flags).map(|flags| flags_arg(flags).into_value(lua)).transpose()
    });
    // FUN_140698750.
    m.add_function("GetStandard", |lua, this: Value| {
        with_guild(lua, &this, |g| g.standard.clone()).map(|s| standard_table(lua, &s)).transpose()
    });
    // FUN_140698440 -> FUN_140580040: the channel of the guild's members; nil for an arena team.
    m.add_function("GetChannel", |lua, this: Value| {
        let channel = guild_of(&this).zip(units(lua)).and_then(|(g, u)| u.guild_channel(g.0));
        Ok(channel.map(|(kind, unique_id)| LuaChatChannel { kind, unique_id }))
    });
    // FUN_14069aae0: false for anything but a unit, or one the client does not know.
    m.add_function("IsUnitMember", |lua, (this, unit): (Value, Value)| {
        let unit = match &unit {
            Value::UserData(ud) => ud.borrow::<LuaUnit>().ok().map(|u| u.0),
            _ => None,
        };
        let member = with_guild(lua, &this, |g| g.id).zip(units(lua)).zip(unit).is_some_and(|((id, u), unit)| {
            u.get(unit).is_some_and(|s| s.guilds.contains(&id))
        });
        Ok(member)
    });
    // FUN_14069ac50 / FUN_14069ae80: nil but for a War Party or an arena team.
    let rated = |g: &Guild| g.kind == TYPE_WAR_PARTY || ARENA_TYPES.contains(&g.kind);
    m.add_function("GetPvpRatings", move |lua, this: Value| {
        let Some((r, rating)) = with_guild(lua, &this, |g| rated(g).then_some((g.pvp, g.pvp_rating))).flatten() else {
            return Ok(None);
        };
        let t = pvp_table(lua, &r)?;
        t.set("nRating", rating as i32)?;
        Ok(Some(t))
    });
    m.add_function("GetMyPvpRatings", move |lua, this: Value| {
        let mine = with_guild(lua, &this, |g| rated(g).then_some((g.my_pvp, g.participation))).flatten();
        let Some((r, participation)) = mine else { return Ok(None) };
        let t = pvp_table(lua, &r)?;
        t.set("fParticipation", participation)?;
        Ok(Some(t))
    });
    // FUN_14069b140: every row's, in row order.
    m.add_function("GetPerks", |lua, this: Value| {
        let Some((id, u)) = guild_of(&this).zip(units(lua)) else { return Ok(None) };
        let guilds = u.guilds();
        let Some(g) = guilds.readable(id.0) else { return Ok(None) };
        let out = lua.create_table()?;
        for row in &guilds.tables().perks {
            out.raw_push(perk_table(lua, g, Some(row), u.clock())?)?;
        }
        Ok(Some(out))
    });
    // FUN_14069b3b0: nil for perk 0.
    m.add_function("GetPerk", |lua, (this, perk): (Value, Value)| {
        let Some((id, u)) = guild_of(&this).zip(units(lua)) else { return Ok(None) };
        let guilds = u.guilds();
        let Some(g) = guilds.readable(id.0) else { return Ok(None) };
        let perk = check_integer(&perk, 2, "GetPerk")? as u32;
        if perk == 0 {
            return Ok(None);
        }
        let row = guilds.tables().perks.iter().find(|r| r.id == perk);
        perk_table(lua, g, row, u.clock()).map(Some)
    });
    m.add_function("GetEventLogs", |lua, this: Value| event_logs(lua, &this));
    // FUN_140699ae0.
    m.add_function("GetBossTokens", |lua, this: Value| {
        let Some(tokens) = with_guild(lua, &this, |g| g.boss_tokens.clone()) else { return Ok(None) };
        let out = lua.create_table()?;
        for (item, count) in tokens.into_iter().filter(|&(item, count)| item != 0 && count != 0) {
            let t = lua.create_table()?;
            t.set("nItemId", item)?;
            t.set("nCount", count)?;
            out.raw_push(t)?;
        }
        Ok(Some(out))
    });
}

fn pvp_table(lua: &Lua, r: &crate::guild::PvpRecord) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("nWins", r.wins as i32)?;
    t.set("nLosses", r.losses as i32)?;
    t.set("nDraws", r.draws as i32)?;
    Ok(t)
}

fn add_requests<M: UserDataMethods<LuaGuild>>(m: &mut M) {
    for (name, op) in PLAIN_OPS {
        m.add_function(name, move |lua, this: Value| {
            if let Some(c) = Call::on(lua, &this) {
                c.operation(op, 0, 0, "");
            }
            Ok(())
        });
    }
    for (name, op, arg) in TEXT_OPS {
        m.add_function(name, move |lua, (this, text): (Value, Value)| {
            if let Some(c) = Call::on(lua, &this) {
                c.operation(op, 0, arg, &check_string(lua, text, 2, name)?);
            }
            Ok(())
        });
    }
    // FUN_140696e80 / FUN_140697150.
    for (name, op) in [("AddRank", op::ADD_RANK), ("RenameRank", op::RENAME_RANK)] {
        m.add_function(name, move |lua, (this, rank, text): (Value, Value, Value)| {
            if let Some(c) = Call::on(lua, &this) {
                let rank = rank_arg(&rank, name)?;
                c.operation(op, rank, 0, &check_string(lua, text, 3, name)?);
            }
            Ok(())
        });
    }
    // FUN_140697200.
    m.add_function("RemoveRank", |lua, (this, rank): (Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            c.operation(op::REMOVE_RANK, rank_arg(&rank, "RemoveRank")?, 0, "");
        }
        Ok(())
    });
    // FUN_140696f30: the permissions by their `luaVariable`s.
    m.add_function("ModifyRank", |lua, (this, rank, permissions): (Value, Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            let rank = rank_arg(&rank, "ModifyRank")?;
            let rows: Vec<(String, u32)> =
                c.units.guilds().tables().permissions.iter().map(|p| (p.lua_variable.clone(), p.id)).collect();
            let mask = mask_of(&permissions, rows.iter().map(|(n, id)| (n.as_str(), *id)))?;
            c.operation(op::MODIFY_RANK, rank, mask.into(), "");
        }
        Ok(())
    });
    // FUN_14069c540.
    m.add_function("SetFlags", |lua, (this, flags): (Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            let names = GUILD_FLAG_NAMES.into_iter().zip(0..);
            c.operation(op::SET_FLAGS, 0, mask_of(&flags, names)?.into(), "");
        }
        Ok(())
    });
    // FUN_140697270 / FUN_140697300 (module docs).
    m.add_function("Vote", |lua, this: Value| match Call::on(lua, &this) {
        Some(_) => check_integer(&this, 1, "Vote").map(|_| ()),
        None => Ok(()),
    });
    m.add_function("Nominate", |lua, this: Value| match Call::on(lua, &this) {
        Some(_) => check_string(lua, this, 1, "Nominate").map(|_| ()),
        None => Ok(()),
    });
    // FUN_140698610 -> FUN_14057e830.
    m.add_function("RequestMembers", |lua, this: Value| {
        if let Some(c) = Call::on(lua, &this) {
            if with_guild(lua, &this, |g| g.roster_loaded) == Some(true) {
                c.units.roster_event(c.guild.guild_id);
            } else {
                c.operation(op::REQUEST_MEMBERS, 0, 0, "");
            }
        }
        Ok(())
    });
    // FUN_14069ba10 -> FUN_14057efa0.
    m.add_function("RequestEventLogList", |lua, this: Value| {
        if let Some(c) = Call::on(lua, &this) {
            if with_guild(lua, &this, |g| !g.event_log.is_empty()) == Some(true) {
                c.units.fire("GuildEventLogChange", vec![EventArg::Guild(c.guild.guild_id)]);
            } else {
                c.operation(op::REQUEST_EVENT_LOG, 0, 0, "");
            }
        }
        Ok(())
    });
    // FUN_140699aa0 -> FUN_14057ef20.
    m.add_function("ListBossTokens", |lua, this: Value| {
        if let Some(c) = Call::on(lua, &this).filter(|c| c.kind == TYPE_WAR_PARTY) {
            if with_guild(lua, &this, |g| !g.boss_tokens.is_empty()) == Some(true) {
                c.units.fire("WarPartyBossTokensUpdated", vec![EventArg::Guild(c.guild.guild_id)]);
            } else {
                let guild = c.guild.clone();
                c.units.push_request(ClientRequest::WarPartyListBossTokens(WarPartyListBossTokensRequest { guild }));
            }
        }
        Ok(())
    });
    // FUN_140699d40: a token the guild has.
    m.add_function("UseBossToken", |lua, (this, item): (Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            let item = check_integer(&item, 2, "UseBossToken")? as u32;
            if with_guild(lua, &this, |g| g.boss_tokens.iter().any(|t| t.0 == item)) == Some(true) {
                use_boss_token(lua, &c, item);
            }
        }
        Ok(())
    });
    // FUN_140696a00 (0x04A6) / FUN_140698880 (0x04CF): only with a table.
    m.add_function("Modify", |lua, (this, standard): (Value, Value)| {
        if let (Some(c), Value::Table(t)) = (Call::on(lua, &this), standard) {
            let standard = crate::guild::standard(&t, &c.units.guilds().tables().standard_parts)?;
            c.units.push_request(ClientRequest::GuildModifyStandard(GuildModifyStandard { guild: c.guild, standard }));
        }
        Ok(())
    });
    m.add_function("SetStandard", |lua, (this, standard): (Value, Value)| {
        if let (Some(c), Value::Table(t)) = (Call::on(lua, &this), standard) {
            let standard = crate::guild::standard(&t, &c.units.guilds().tables().standard_parts)?;
            c.units.push_request(ClientRequest::GuildSetStandard(GuildSetStandard { guild: c.guild, standard }));
        }
        Ok(())
    });
    // FUN_14069b520 (0x04B1) / FUN_14069b590 (0x04B2): nothing for perk 0.
    m.add_function("PurchasePerk", |lua, (this, perk): (Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            let perk = check_integer(&perk, 2, "PurchasePerk")? as u32;
            if perk != 0 {
                c.operation(op::PURCHASE_PERK, 0, perk.into(), "");
            }
        }
        Ok(())
    });
    m.add_function("ActivatePerk", |lua, (this, perk): (Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            let perk = check_integer(&perk, 2, "ActivatePerk")? as u32;
            if perk != 0 {
                c.activate_perk(perk);
            }
        }
        Ok(())
    });
    // FUN_14069cf90, FUN_14069d0f0.
    for (name, op) in
        [("SetGuildClassification", op::SET_CLASSIFICATION), ("SetRecruitmentMinLevel", op::SET_RECRUITMENT_MIN_LEVEL)]
    {
        m.add_function(name, move |lua, (this, value): (Value, Value)| {
            if let Some(c) = Call::on(lua, &this) {
                c.operation(op, 0, u64::from(check_integer(&value, 2, name)? as u32), "");
            }
            Ok(())
        });
    }
    // FUN_14069d250: argument 2's truth.
    m.add_function("SetMyRecruitmentAvailability", |lua, (this, on): (Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            c.operation(op::SET_MY_RECRUITMENT, 0, u64::from(!matches!(on, Value::Nil | Value::Boolean(false))), "");
        }
        Ok(())
    });
    // FUN_14069ca50 -> FUN_14057fe00: `(argument 3's truth << 32) | argument 2`, and argument 4.
    m.add_function("SetRecruitmentDemand", |lua, (this, kind, on, value): (Value, Value, Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            let kind = check_integer(&kind, 2, "SetRecruitmentDemand")? as u32;
            let on = !matches!(on, Value::Nil | Value::Boolean(false));
            let value = check_integer(&value, 4, "SetRecruitmentDemand")? as u32;
            c.operation(op::SET_RECRUITMENT_DEMAND, value, u64::from(on) << 32 | u64::from(kind), "");
        }
        Ok(())
    });
}

fn add_bank_methods<M: UserDataMethods<LuaGuild>>(m: &mut M) {
    // FUN_140698b80, FUN_140698c80, FUN_140698d80, FUN_140698e80.
    type Amount = fn(&Guild) -> i64;
    let amounts: [(&str, Amount); 3] = [
        ("GetMoney", |g| g.bank_money as i64),
        ("GetBankMoneyWithdrawnToday", |g| g.withdrawn_today as i64),
        ("GetBankMoneyRepairToday", |g| g.repairs_today as i64),
    ];
    for (name, amount) in amounts {
        m.add_function(name, move |lua, this: Value| Ok(with_guild(lua, &this, |g| Money::credits(amount(g)))));
    }
    // FUN_140698e80: nil when less than nothing is left, as for a rank without a limit (-1).
    m.add_function("GetBankMoneyRepairRemaining", |lua, this: Value| {
        let left = with_guild(lua, &this, Guild::repair_allowance_left);
        Ok(left.filter(|&left| left >= 0).map(Money::credits))
    });
    // FUN_14069c6d0 / FUN_14069c760 (`crate::vendor`).
    let payer = |lua: &Lua, this: &Value| with_guild(lua, this, |g| (g.id, g.repair_allowance_left()));
    m.add_function("RepairItemVendor", move |lua, (this, location): (Value, Option<f64>)| {
        if let Some(guild) = payer(lua, &this) {
            crate::vendor::repair(lua, Some(location.unwrap_or(0.0) as i64 as i32), Some(guild));
        }
        Ok(())
    });
    m.add_function("RepairAllItemsVendor", move |lua, this: Value| {
        if let Some(guild) = payer(lua, &this) {
            crate::vendor::repair(lua, None, Some(guild));
        }
        Ok(())
    });
    // FUN_14069a980 / FUN_14069aa30 -> FUN_14057fb20: credits only, and no more than the trade limit when there is one
    // (`FUN_1403b5040`). A deposit is negative.
    for (name, sign) in [("DepositMoney", -1i64), ("WithdrawMoney", 1)] {
        m.add_function(name, move |lua, (this, money): (Value, Value)| {
            let Some(c) = Call::on(lua, &this) else { return Ok(()) };
            let Some(money) = money_of(&money).filter(|m| m.money_type == currency_type::CREDITS) else {
                return Ok(());
            };
            c.transfer_money(money.amount.wrapping_mul(sign));
            Ok(())
        });
    }
    // FUN_1406993a0 / FUN_140699420.
    m.add_function("OpenBankTab", |lua, (this, tab): (Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            let location = c.tab_location(check_integer(&tab, 2, "OpenBankTab")?);
            c.open_bank_tab(location);
        }
        Ok(())
    });
    m.add_function("CloseBankTab", |lua, this: Value| {
        if let Some(c) = Call::on(lua, &this) {
            c.units.with_guild_mut(c.guild.guild_id, |g| g.bank.open = NO_TAB);
        }
        Ok(())
    });
    // FUN_140699470: `{ nIndex, itemInSlot }` for each slot with an item; nil for a tab the guild does not have.
    m.add_function("GetBankTab", |lua, (this, tab): (Value, Value)| {
        if with_guild(lua, &this, |_| ()).is_none() {
            return Ok(None);
        }
        let tab = check_integer(&tab, 2, "GetBankTab")?;
        let Some(items) =
            with_guild(lua, &this, |g| g.bank_tab(tab).map(|_| g.bank_tab_items(tab))).flatten()
        else {
            return Ok(None);
        };
        let out = lua.create_table()?;
        for item in items {
            let t = lua.create_table()?;
            t.set("nIndex", item.slot + 1)?;
            t.set("itemInSlot", LuaItem::Instance(item.guid))?;
            out.raw_push(t)?;
        }
        Ok(Some(out))
    });
    // FUN_140699770: nil for a tab the guild does not have or without a name.
    m.add_function("GetBankTabName", |lua, (this, tab): (Value, Value)| {
        if with_guild(lua, &this, |_| ()).is_none() {
            return Ok(None);
        }
        let tab = check_integer(&tab, 2, "GetBankTabName")?;
        Ok(with_guild(lua, &this, |g| g.bank_tab(tab).and_then(|t| t.name.clone())).flatten())
    });
    // FUN_140698f50: 0 for a tab the guild does not have.
    m.add_function("GetBankTabItemWithdrawnToday", |lua, (this, tab): (Value, Value)| {
        if with_guild(lua, &this, |_| ()).is_none() {
            return Ok(None);
        }
        let tab = check_integer(&tab, 2, "GetBankTabItemWithdrawnToday")?;
        Ok(with_guild(lua, &this, |g| g.bank_tab(tab).map_or(0, |t| t.withdrawn_today)))
    });
    // FUN_140699920: a guild's or War Party's tab; 0 for any other type.
    m.add_function("GetBankTabSlots", |lua, this: Value| {
        let slots = |kind| match kind {
            TYPE_GUILD | TYPE_WAR_PARTY => {
                units(lua).map_or(TAB_SLOTS_FORMULA.1, |u| u.formulas().int(TAB_SLOTS_FORMULA.0, 0, TAB_SLOTS_FORMULA.1))
            }
            _ => 0,
        };
        Ok(with_guild(lua, &this, |g| g.kind).map(slots))
    });
    // FUN_1406999c0 -> FUN_14057f920.
    m.add_function("RenameBankTab", |lua, (this, tab, name): (Value, Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            let location = c.tab_location(check_integer(&tab, 2, "RenameBankTab")?);
            if location != NO_TAB {
                let new_name = check_string(lua, name, 3, "RenameBankTab")?;
                c.rename_bank_tab(location, &new_name);
            }
        }
        Ok(())
    });
    // FUN_1406990b0 -> FUN_14057f6a0: the drag's type, nil for no item or an organization without a bank.
    m.add_function("BeginBankItemTransfer", |lua, (this, item, count): (Value, Value, Value)| {
        let Some(c) = Call::on(lua, &this) else { return Ok(None) };
        let Some(item) = crate::item::instance_of(lua, &item) else { return Ok(None) };
        let count = match count {
            Value::Nil => 0,
            v => check_integer(&v, 3, "BeginBankItemTransfer")?.max(0) as u32,
        };
        let drag = match c.kind {
            TYPE_GUILD => crate::bag_window::GUILD_BANK_ITEM,
            TYPE_WAR_PARTY => crate::bag_window::WAR_PARTY_BANK_ITEM,
            _ => return Ok(None),
        };
        let picked = Picked { item: item.guid, at: (item.location, item.slot), count };
        c.units.with_guild_mut(c.guild.guild_id, |g| g.bank.picked = Some(picked));
        Ok(Some(drag))
    });
    // FUN_140699230.
    m.add_function("EndBankItemTransfer", |lua, (this, tab, slot): (Value, Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            let location = c.tab_location(check_integer(&tab, 2, "EndBankItemTransfer")?) as u16;
            let slot = check_integer(&slot, 3, "EndBankItemTransfer")?.wrapping_sub(1) as u32;
            c.units.end_bank_transfer(c.guild, ItemLocation { location, slot });
        }
        Ok(())
    });
    // FUN_1406992d0: the server finds the slot.
    m.add_function("MoveBankItemToInventory", |lua, (this, item): (Value, Value)| {
        if let (Some(c), Some(item)) = (Call::on(lua, &this), crate::item::instance_of(lua, &item)) {
            c.units.transfer(c.guild, item.guid, 0, ItemLocation { location: 1, slot: 0 }, true);
        }
        Ok(())
    });
    // FUN_14069c4a0 / FUN_14069c4f0 / FUN_14069c420 (the tab from 1, at most 21) -> FUN_14057f020.
    for (name, logs) in [("RequestMoneyLogs", MONEY_LOGS), ("RequestRepairLogs", REPAIR_LOGS)] {
        m.add_function(name, move |lua, this: Value| {
            if let Some(c) = Call::on(lua, &this) {
                c.operation(op::REQUEST_LOGS, 0, logs, "");
            }
            Ok(())
        });
    }
    m.add_function("RequestBankLogs", |lua, (this, tab): (Value, Value)| {
        if let Some(c) = Call::on(lua, &this) {
            let tab = (check_integer(&tab, 2, "RequestBankLogs")? - 1).clamp(0, 20) as u64;
            c.operation(op::REQUEST_LOGS, 0, TAB_LOGS + tab * 1000, "");
        }
        Ok(())
    });
    // FUN_14069a780, FUN_14069a880: argument 3 a `Game.Money`, 0 for anything else; `...ToAll`: no limit.
    for (name, all, op) in [
        ("SetRankBankMoneyLimit", "SetRankBankMoneyLimitToAll", op::SET_RANK_MONEY_LIMIT),
        ("SetRankBankRepairLimit", "SetRankBankRepairLimitToAll", op::SET_RANK_REPAIR_LIMIT),
    ] {
        m.add_function(name, move |lua, (this, rank, money): (Value, Value, Value)| {
            if let Some(c) = Call::on(lua, &this) {
                let rank = check_integer(&rank, 2, name)?.wrapping_sub(1) as u32;
                c.operation(op, rank, money_of(&money).map_or(0, |m| m.amount as u64), "");
            }
            Ok(())
        });
        m.add_function(all, move |lua, (this, rank): (Value, Value)| {
            if let Some(c) = Call::on(lua, &this) {
                c.operation(op, check_integer(&rank, 2, all)?.wrapping_sub(1) as u32, NO_LIMIT, "");
            }
            Ok(())
        });
    }
    m.add_function(
        "SetBankTabPermissions",
        |lua, (this, rank, _tab, rights): (Value, Value, Value, Value)| set_tab_permissions(lua, &this, &rank, rights),
    );
}

/// `Guild:SetBankTabPermissions(nRank, nTab, tPermissions)` (`FUN_140699e60`): the rank's word with the rights of each tab
/// `tPermissions` has by number (`{ bVisible, bDeposit, bAuthenticator, idWithdrawLimit }`, a flag only for the boolean
/// true, the limit from 1). `nTab` is not read.
fn set_tab_permissions(lua: &Lua, this: &Value, rank: &Value, rights: Value) -> mlua::Result<()> {
    let Some(c) = Call::on(lua, this) else { return Ok(()) };
    let rank = check_integer(rank, 2, "SetBankTabPermissions")? - 1;
    let word = usize::try_from(rank)
        .ok()
        .and_then(|r| with_guild(lua, this, |g| g.ranks.get(r).map(|r| r.bank_tab_permissions)).flatten());
    let Some(mut word) = word else { return Ok(()) };
    if let Value::Table(t) = rights {
        for pair in t.pairs::<Value, Value>() {
            let (tab, rights) = pair?;
            let Ok(tab) = check_integer(&tab, 1, "SetBankTabPermissions") else { continue };
            let mut new = TabRights::default();
            if let Value::Table(r) = rights {
                let flag = |key: &str| Ok::<_, mlua::Error>(matches!(r.get::<Value>(key)?, Value::Boolean(true)));
                new.visible = flag("bVisible")?;
                new.deposit = flag("bDeposit")?;
                new.authenticator = flag("bAuthenticator")?;
                if let Value::Integer(_) | Value::Number(_) = r.get::<Value>("idWithdrawLimit")? {
                    new.withdraw_limit = r.get::<f64>("idWithdrawLimit")? as i32 as u32;
                    new.withdraw_limit = new.withdraw_limit.wrapping_sub(1);
                }
            }
            word = new.put(word, (tab as u32).wrapping_sub(1));
        }
    }
    c.operation(op::SET_BANK_TAB_PERMISSIONS, rank as u32, word, "");
    Ok(())
}

/// `FUN_140399d40`: the player summons the boss of token `item`, with 0x094F for their first War Party, whatever guild was
/// asked (`FUN_1403991b0`), when they could cast its spell on themselves.
///
/// **PROVISIONAL**: the stand-up queue the client puts the cast in while the player gets up (`player + 0x1cc`) is not
/// modelled.
fn use_boss_token(lua: &Lua, c: &Call, item: u32) {
    let token = crate::item::data(lua).items.get(&item).map_or(0, |d| d.warplot_boss_token);
    let spell = c.units.guilds().tables().boss_tokens.get(&token).copied();
    let party = c.units.guilds().war_party().map(|g| g.id);
    let (Some(player), Some(spell), Some(guild_id)) = (c.units.player(), spell, party) else { return };
    if c.units.spells().get(spell).is_none() {
        return;
    }
    let settings = c.units.action_bar.borrow().settings;
    if c.units.may_cast(spell, settings).is_none() {
        return;
    }
    let client_cast_id = c.units.next_cast_id.get().wrapping_add(1);
    c.units.next_cast_id.set(client_cast_id);
    c.units.begin_own_cast(client_cast_id, spell, player);
    let guild = GuildIdentity { realm_id: c.guild.realm_id, guild_id };
    c.units.push_request(ClientRequest::WarPartyUseBossToken(WarPartyUseBossToken { guild, item_id: item, client_cast_id }));
}

/// `Guild:GetRanks` (`FUN_1406973d0`): the ten ranks, numbered from 1, each with whether it is in use (`bValid`), its
/// name, its permissions under the rows' `luaVariable`s, its daily bank limits (with `bBank*LimitAll` for no limit) and its
/// rights to each tab the bank has (`arBankTab`, as `SetBankTabPermissions` takes them).
fn ranks(lua: &Lua, this: &Value) -> mlua::Result<Option<Table>> {
    let Some((u, id)) = units(lua).zip(guild_of(this)) else { return Ok(None) };
    let guilds = u.guilds();
    let Some(guild) = guilds.readable(id.0) else { return Ok(None) };
    let out = lua.create_table()?;
    for rank in &guild.ranks {
        let t = lua.create_table()?;
        t.set("bValid", rank.permissions & 1 == 0)?;
        t.set("strName", rank.name.to_string_lossy())?;
        for p in &guilds.tables().permissions {
            t.set(p.lua_variable.as_str(), rank.permissions.checked_shr(p.id).unwrap_or(0) & 1 != 0)?;
        }
        t.set("monBankWithdrawLimit", Money::credits(rank.bank_money_limit as i64))?;
        if rank.bank_money_limit == NO_LIMIT {
            t.set("bBankWithdrawLimitAll", true)?;
        }
        t.set("monBankRepairLimit", Money::credits(rank.bank_repair_limit as i64))?;
        if rank.bank_repair_limit == NO_LIMIT {
            t.set("bBankRepairLimitAll", true)?;
        }
        let tabs = lua.create_table()?;
        for tab in 0..guild.bank.tabs.len() as u32 {
            let rights = TabRights::of(rank.bank_tab_permissions, tab);
            let r = lua.create_table()?;
            r.set("bVisible", rights.visible)?;
            r.set("bDeposit", rights.deposit)?;
            r.set("bAuthenticator", rights.authenticator)?;
            r.set("idWithdrawLimit", rights.withdraw_limit + 1)?;
            tabs.raw_push(r)?;
        }
        t.set("arBankTab", tabs)?;
        out.raw_push(t)?;
    }
    Ok(Some(out))
}

/// A day in a `FILETIME`'s 100 ns.
const TICKS_PER_DAY: f64 = 864e9;

/// `GuildLib.CodeEnumGuildEventType`.
mod event {
    pub const ACHIEVEMENT: u32 = 0;
    pub const PERK_UNLOCK: u32 = 1;
    pub const PERK_ACTIVATE: u32 = 2;
    pub const MEMBER_ADDED: u32 = 3;
    pub const MEMBER_REMOVED: u32 = 4;
    pub const MEMBER_RANK_CHANGED: u32 = 5;
}

/// `Guild:GetEventLogs` (`FUN_14069ba90`): the event log by event id (module docs).
fn event_logs(lua: &Lua, this: &Value) -> mlua::Result<Option<Table>> {
    let Some((u, id)) = units(lua).zip(guild_of(this)) else { return Ok(None) };
    let guilds = u.guilds();
    let Some(guild) = guilds.readable(id.0) else { return Ok(None) };
    let out = lua.create_table()?;
    for e in guild.event_log.values() {
        let subject = e.args[0];
        let hidden = |id: u32| u.achievements.borrow().rows.get(&id).is_none_or(|r| r.flags & 2 != 0);
        if e.kind == event::ACHIEVEMENT && hidden(subject as u32) {
            continue;
        }
        let t = lua.create_table()?;
        t.set("eType", e.kind)?;
        let days = e.when.days_from(u.clock());
        t.set("fCreationTime", days)?;
        if let Some(clock) = &*u.wall_clock.borrow() {
            // GetTimeFormatW of the event's UTC time: its hour, not its date.
            let at = clock.utc_now().saturating_add_signed((f64::from(days) * TICKS_PER_DAY) as i64);
            t.set("strCreationDate", crate::wall_clock::civil_from_filetime(at).and_then(|t| clock.format_time(&t)))?;
        }
        match e.kind {
            event::ACHIEVEMENT => t.set("achEarned", crate::Achievement::of(lua, subject as u32))?,
            event::PERK_UNLOCK | event::PERK_ACTIVATE => {
                let row = guilds.tables().perks.iter().find(|r| r.id == subject as u32);
                t.set("tGuildPerk", perk_table(lua, guild, row, u.clock())?)?;
            }
            event::MEMBER_ADDED | event::MEMBER_REMOVED | event::MEMBER_RANK_CHANGED => {
                let who = openstar_wire::CharacterIdentity { realm_id: guild.me.0, character_id: subject };
                t.set("strMemberName", u.character_name(&who).unwrap_or_else(|| u.unknown_name()))?;
                if e.kind == event::MEMBER_RANK_CHANGED {
                    t.set("nOldRank", e.args[1] as i32)?;
                    t.set("nNewRank", e.args[2] as i32)?;
                }
            }
            _ => {}
        }
        out.raw_push(t)?;
    }
    Ok(Some(out))
}

/// `GetRecruitmentDescription` (`FUN_14069c9a0`), `GetRecruitmentMinLevel` (`FUN_14069d1d0`) and `GetRecruitmentDemands`
/// (`FUN_14069cb10`): what a guild that has set nothing gives (a circle, checked against the real client on
/// 2026-12-29). **PROVISIONAL**: no message with a spec carries them, so they are always that. A new guild's (type 1) were
/// other numbers there, a minimum level (`guild + 0x36c`) of 282 once and demands of 24, 63, 135 and 144 another time, which
/// looks like memory nothing had set: what sets the record was not read.
fn add_recruitment<M: UserDataMethods<LuaGuild>>(m: &mut M) {
    m.add_function("GetRecruitmentDescription", |lua, this: Value| Ok(with_guild(lua, &this, |_| "")));
    m.add_function("GetRecruitmentMinLevel", |lua, this: Value| Ok(with_guild(lua, &this, |_| 0)));
    m.add_function("GetRecruitmentDemands", |lua, this: Value| {
        if with_guild(lua, &this, |_| ()).is_none() {
            return Ok(None);
        }
        let t = lua.create_table()?;
        for class in ["Engineer", "Esper", "Medic", "Spellslinger", "Stalker", "Warrior"] {
            t.set(format!("e{class}Assault"), 0)?;
            t.set(format!("e{class}Support"), 0)?;
        }
        Ok(Some(t))
    });
}
