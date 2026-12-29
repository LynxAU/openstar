//! The local player's guilds, circles, war parties, arena teams and communities (`DAT_140c7de18`, count
//! `DAT_140c7de20`), `GuildLib.GetGuilds` and the `Game.Guild` object (`spec/protocol/0x0497-GuildSnapshot.md`).
//!
//! The list is kept in descending `guild_id` order: every lookup is a binary search on the id (`FUN_1405845f0`), and
//! an id not found is inserted where the search ended (`FUN_1405848f0`).
//!
//! - 0x0497 GuildSnapshot (`FUN_140583ca0`): adds or updates each listed guild (the one at `nameplate_index` is the
//!   nameplate's), removes the ones it does not list (`FUN_140584b00`), fires `GuildChange`, then
//!   `GuildMessageOfTheDay(guild)` for each guild it added whose message of the day is not empty.
//! - 0x0493 GuildJoined (`FUN_140584190`): adds or updates the guild, `GuildChange`, then `GuildMessageOfTheDay`
//!   when its message of the day is not empty.
//! - 0x0495 GuildLeft (`FUN_140584b00`): removes the guild by `guild_id` (the realm is not compared), then
//!   `GuildChange`.
//! - 0x0491 GuildInviteNotify (`FUN_140583a20`): keeps the invite as the pending one (inviter name `DAT_140c7de38`,
//!   guild name `DAT_140c7de40`, guild id `DAT_140c7de48`) and fires `GuildInvite(strGuildName, strInvitorName,
//!   eGuildType, tFlags)` (`spec/protocol/0x0491-GuildInviteNotify.md`). Only the static setup `FUN_140581260`
//!   clears it: accepting or declining leaves it until the next invite. `PrepareInfractionReportInvite`
//!   (`FUN_14075d640`) reports it.
//!
//! A `Game.Guild` (`FUN_140433470`) holds a guild id; its getters look the guild up each call and return nothing
//! once it has gone. Methods are registered by `FUN_140695c20`, which also registers `GuildTypeLib`.
//!
//! `GuildLib` also has `CanCreate` / `CanInvite` (one native, `FUN_14075c2a0`), `Accept` / `Decline` (0x0490),
//! `GetCreateCost`, `GetAlternateCreateCost`, `GetMinimumLevel`, `GetPermissions` (`GuildPermission.tbl`),
//! `GetBannerBackgroundIcons` / `GetBannerForegroundIcons` / `GetBannerScanLines` (`GuildStandardPart.tbl`),
//! `GetHolomarkModifyCost`, `GetGuildInfluenceLimit`, `GetGuildInfluenceDailyBonus` and `GetBankWithdrawLimits`
//! (`GameFormula.tbl`) and `Create` (0x0481); see the functions below.
//!
//! Each guild keeps its ranks' permission masks and, from the own member entry the list messages carry (0x0497's
//! `self_members`, 0x0493's `self_member`; `FUN_140580d70` copies `rank_index` to `+0x304`), the player's rank and
//! reserved community plot, for the community natives in `HousingLib`.
//!
//! The messages about one guild each change it and fire one event with it, when it is in the list: its name (0x04AF
//! `GuildName`), flags (0x048B `GuildFlags`), texts (0x04A5 `GuildMessageOfTheDay`, 0x048F `GuildInfoMessage`),
//! holomark (0x04D0 `GuildStandard`), influence, credits and War Coins (0x048D), PvP record (0x04C1 `GuildPvp`), ranks
//! (0x04C5 `GuildRankChange`), perks (0x04BD, 0x04B6, 0x04BA) and boss tokens (0x0951). The roster and the event log
//! are in `crate::guild_roster`, the bank in `crate::guild_bank`, the `Game.Guild` object in `crate::guild_object`, the
//! chat channels a guild brings in `crate::chat_inbound`.
//!
//! A guild the list already has takes what the message says (`FUN_14057b840`) and keeps its bank, its event log and its
//! roster, which is asked for again (`+0x2fc`).
//!
//! 0x04C3 (`FUN_14057c970`), when it changes the queue state, fires `GuildQueueStateChanged(guild, eOld, eNew)` and
//! writes a line to the system channel, for a War Party another one to its own channel ([`queue_texts`]).
//!
//! `RecruitmentSubscribe` / `RecruitmentUnsubscribe` send 0x076F; a subscription ends by itself after 120 s, with
//! `RecruitmentUnsubscribed`.
//!
//! **Not built:** the recruitment data (`+0x360..+0x378`) but for the classification, as the readers of the messages that
//! carry it (0x0767, 0x076B, 0x076D) are not read.

use std::collections::BTreeMap;

use mlua::{Lua, Table, Value};
use openstar_wire::{
    AnyMessage, GuildBankWithdrawLimits, GuildCharterData, GuildCreate, GuildInfo, GuildInviteRespond, GuildMemberEntry,
    GuildRankData, GuildRecruitmentSubscribe, GuildStandard, GuildStandardPartGroup,
};

use crate::activation::rows;
pub use crate::guild_object::LuaGuild;
use crate::guild_object::guild_of;
use crate::module::ApiModule;
use crate::money::Money;
use crate::ui_event::EventArg;
use crate::ui_throttle::Throttled;
use crate::unit::{units, ClientRequest, Units};

/// A moment the server gave as days from when its message came (`FUN_1401e82f0` makes it a `FILETIME`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DayStamp {
    days: f32,
    /// The client clock the message came at.
    at: u32,
}

impl DayStamp {
    pub(crate) fn new(days: f32, clock: u32) -> DayStamp {
        DayStamp { days, at: clock }
    }

    /// `FUN_1401e83a0`: the days from now until it, negative once it has passed.
    pub fn days_from(&self, clock: u32) -> f32 {
        self.days - clock.wrapping_sub(self.at) as f32 / 86_400_000.0
    }
}

/// A `GuildPvpStats` record, or the player's part in one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PvpRecord {
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
}

impl PvpRecord {
    fn games(&self) -> u32 {
        self.wins.wrapping_add(self.losses).wrapping_add(self.draws)
    }
}

/// One guild (`CGuild`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Guild {
    /// `+0x00`.
    pub id: u64,
    /// `+0x08`.
    pub name: String,
    /// `+0x10`: `GuildLib.GuildType_*`.
    pub kind: u32,
    /// `+0x14`.
    pub flags: u32,
    /// `+0x1a8`: the holomark.
    pub standard: GuildStandard,
    /// `+0x1d8`.
    pub member_count: u32,
    /// `+0x1e0`.
    pub online_member_count: u32,
    /// `+0x1e8` / `+0x1ec`.
    pub influence: u32,
    pub bonus_influence: u32,
    /// `+0x1f8`.
    pub war_coins: u32,
    /// `+0x1fc..+0x204`: the team's PvP record, and `+0x208` its rating.
    pub pvp: PvpRecord,
    pub pvp_rating: u32,
    /// `+0x210`: a bit per unlocked `GuildPerk.tbl` id, 0 to 127.
    pub unlocked_perks: u128,
    /// `+0x240`: the active perks and when they end.
    pub active_perks: BTreeMap<u32, DayStamp>,
    /// `+0x220`.
    pub message_of_the_day: String,
    /// `+0x228`.
    pub info_message: String,
    /// `+0x230`: `GuildLib.GuildQueueState_*`.
    pub queue_state: u32,
    /// `+0x238`.
    pub created: DayStamp,
    /// `+0x300`: shown on the player's nameplate.
    pub is_nameplate: bool,
    /// The ranks' `GuildPermission.tbl` masks (`+0x20 + rank * 0x28`).
    pub rank_permissions: [u32; 10],
    /// `+0x304`: the player's 0-based rank, the own member entry's `rank_index` (`FUN_140580d70`).
    pub my_rank: u32,
    /// The own roster entry's `community_reserved_plot_index` (`member + 0x50`), `u32::MAX` for none.
    pub my_reserved_plot: u32,
    /// `+0x308..+0x310`: the player's part in the PvP record.
    pub my_pvp: PvpRecord,
    /// `+0x314`: the share of the team's PvP games the player was in, as of their last member entry.
    pub participation: f32,
    /// `+0x318` / `+0x320`: the player's character, from the own member entry.
    pub me: (u16, u64),
    /// `+0x37c`: the player can be contacted for recruitment (member flag 2).
    pub my_recruitment: bool,
    /// `+0x18 + rank * 0x28`: the ten ranks (`GuildRankData`); one with no name is not in use.
    pub ranks: Vec<GuildRankData>,
    /// `+0x1f0`: the bank's credits.
    pub bank_money: u64,
    /// `+0x260` / `+0x268`: the credits the player took from the bank and spent of it on repairs today.
    pub withdrawn_today: u64,
    pub repairs_today: u64,
    /// `+0x270..+0x2c0`: the bank's tabs and items.
    pub bank: crate::guild_bank::GuildBank,
    /// `+0x288` / `+0x290`: the War Party's boss tokens, (`Item2.tbl` id, count).
    pub boss_tokens: Vec<(u32, u32)>,
    /// `+0x328`: the members by realm and character id, and `+0x2fc` whether they all came.
    pub roster: Vec<crate::guild_roster::RosterMember>,
    pub roster_loaded: bool,
    /// `+0x338`: the event log by event id.
    pub event_log: BTreeMap<u64, crate::guild_roster::GuildEvent>,
    /// `+0x368`: `GuildLib.GuildClassification`.
    pub classification: u32,
}

impl Guild {
    /// Whether the player's rank has permission bit `bit` (`FUN_1407378a0`): false past the tenth rank.
    pub fn my_rank_has(&self, bit: u32) -> bool {
        self.rank_permissions.get(self.my_rank as usize).is_some_and(|p| p & (1 << bit) != 0)
    }

    fn set_ranks(&mut self, ranks: &[GuildRankData; 10]) {
        self.rank_permissions = std::array::from_fn(|i| ranks[i].permissions);
        self.ranks = ranks.to_vec();
    }

    fn set_withdrawn(&mut self, limits: &GuildBankWithdrawLimits) {
        self.withdrawn_today = limits.money_withdrawn_today;
        self.repairs_today = limits.repair_money_used_today;
        self.bank.set_withdrawn(&limits.tab_items_withdrawn_today);
    }

    /// `FUN_140580d70` for the player's own entry.
    pub(crate) fn set_me(&mut self, m: &GuildMemberEntry) {
        self.my_rank = m.rank_index;
        self.my_reserved_plot = m.community_reserved_plot_index;
        self.my_pvp = PvpRecord { wins: m.pvp_wins, losses: m.pvp_losses, draws: m.pvp_draws };
        self.my_recruitment = m.member_flags & 2 != 0;
        self.participation = match self.pvp.games() {
            0 => 0.0,
            n => self.my_pvp.games() as f32 / n as f32,
        };
    }

    /// `FUN_14069c760`: what is left today of the player's rank's repair allowance.
    pub fn repair_allowance_left(&self) -> i64 {
        let limit = self.ranks.get(self.my_rank as usize).map_or(0, |r| r.bank_repair_limit);
        limit.wrapping_sub(self.repairs_today) as i64
    }

    /// `FUN_14057b840`.
    fn set_info(
        &mut self,
        info: &GuildInfo,
        me: Option<&GuildMemberEntry>,
        limits: Option<&GuildBankWithdrawLimits>,
        is_nameplate: bool,
        clock: u32,
    ) {
        self.id = info.guild_id;
        self.name = info.name.to_string_lossy();
        self.kind = u32::from(info.guild_type);
        self.flags = info.flags;
        self.set_ranks(&info.ranks);
        self.standard = info.standard.clone();
        self.member_count = info.member_count;
        self.online_member_count = info.online_member_count;
        self.influence = info.influence;
        self.bonus_influence = info.bonus_influence_remaining;
        self.bank_money = info.bank_money;
        self.war_coins = info.war_coins;
        self.bank.set_tab_count(info.bank_tab_count);
        self.bank.set_tab_names(&info.bank_tab_names);
        self.unlocked_perks = u128::from_le_bytes(info.unlocked_perks_bitmap);
        self.active_perks =
            info.active_perks.iter().map(|p| (p.perk_id.into(), DayStamp::new(p.remaining_days, clock))).collect();
        self.message_of_the_day = info.message_of_the_day.to_string_lossy();
        self.info_message = info.info_message.to_string_lossy();
        self.queue_state = info.queue_state.into();
        let s = &info.pvp_stats;
        self.pvp = PvpRecord { wins: s.wins, losses: s.losses, draws: s.draws };
        self.pvp_rating = s.rating;
        self.created = DayStamp::new(info.creation_offset_days, clock);
        self.is_nameplate = is_nameplate;
        match me {
            Some(m) => {
                self.me = (m.identity.realm_id, m.identity.character_id);
                self.set_member(m, clock);
            }
            None => (self.my_rank, self.my_reserved_plot) = (0, u32::MAX),
        }
        self.set_withdrawn(limits.unwrap_or(&GuildBankWithdrawLimits::default()));
        self.roster_loaded = false;
    }
}

/// `LocalizedText` ids of the lines about a queue state (`FUN_14057c970`): the system channel's, and what a War Party's
/// own channel gets.
fn queue_texts(state: u32) -> (u32, Option<u32>) {
    match state {
        3 => (0x6a6f5, Some(0x6a6f9)),
        4 => (0x6a6f7, Some(0x6a6f9)),
        5 | 6 => (0x6a6fb, Some(0x6a6fa)),
        _ => (0x6a6fc, None),
    }
}

/// A `GuildPermission.tbl` row, as `GuildLib.GetPermissions` reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GuildPermission {
    /// `ID`: the bit of a rank's permission mask it is.
    pub id: u32,
    /// `luaVariable` (`+0x10`).
    pub lua_variable: String,
    /// `localizedTextIdName` (`+0x04`) as text, "" without one.
    pub name: String,
    /// `localizedTextIdDescription` (`+0x08`) as text, "" without one.
    pub description: String,
    /// `guildTypeEnumFlags` (`+0x1c`): bit `GuildType_*` set for each type it applies to, 0 for all.
    pub type_flags: u32,
    /// `displayIndex` (`+0x20`).
    pub display_index: u32,
    /// `localizedTextIdCommand` (`+0x18`) as text: what `/grank` and its kind call it.
    pub command: String,
}

/// The guild tables the natives read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GuildTables {
    /// `GuildPermission.tbl` in row order.
    pub permissions: Vec<GuildPermission>,
    /// `GuildStandardPart.tbl`'s `ID`s (`FUN_140202860`).
    pub standard_parts: std::collections::HashSet<u32>,
    /// `GuildStandardPart.tbl` in row order, for the banner icon lists.
    pub standard_part_rows: Vec<GuildStandardPartRow>,
    /// `GuildPerk.tbl` in row order.
    pub perks: Vec<GuildPerkRow>,
    /// `HousingWarplotBossToken.tbl` `spell4IdSummon` by `ID` (`FUN_1402085e0`).
    pub boss_tokens: std::collections::HashMap<u32, u32>,
}

/// A `GuildPerk.tbl` row, as `Guild:GetPerks` gives it (`FUN_140580280`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GuildPerkRow {
    /// `ID`.
    pub id: u32,
    /// `localizedTextIdTitle` / `localizedTextIdDescription` as text.
    pub title: String,
    pub description: String,
    /// `luaSprite`.
    pub sprite: String,
    /// `purchaseInfluenceCost` / `activateInfluenceCost`.
    pub purchase_cost: u32,
    pub activate_cost: u32,
    /// `spell4IdActivate`, 0 for none.
    pub activation: u32,
    /// `guildPerkIdRequired00..02`, 0 for none.
    pub required: [u32; 3],
    /// `achievementIdRequired`, 0 for none.
    pub achievement: u32,
}

/// A `GuildStandardPart.tbl` row, as `FUN_14075c660` reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GuildStandardPartRow {
    /// `ID` (`+0x00`).
    pub id: u32,
    /// `guildStandardPartTypeEnum` (`+0x04`).
    pub part_type: u32,
    /// `localizedTextIdName` (`+0x08`) as text.
    pub name: String,
    /// `itemDisplayIdStandard` (`+0x0c`): what it paints on the banner.
    pub display: u32,
}

/// The pending guild invite 0x0491 keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuildInvite {
    /// `DAT_140c7de38`: the message's string at `+0x00`, the inviter's name.
    pub inviter_name: String,
    /// `DAT_140c7de40`: the string at `+0x08`, the guild's name.
    pub guild_name: String,
    /// `DAT_140c7de48`: the inviting guild's id, 0 for none.
    pub guild_id: u64,
}

/// The names `FUN_1400fafe0` gives a guild's flag bits 0..3 (`PTR_u_bTax_140c39558`, 4 UTF-16 names).
pub const GUILD_FLAG_NAMES: [&str; 4] = ["bTax", "bRecruiting", "bMercenary", "bRename"];

/// `FUN_1400fafe0(t, flags, names, 4)`: each name set to whether its bit is set.
pub(crate) fn flags_arg(flags: u32) -> EventArg {
    let bit = |b: usize| EventArg::Bool(flags >> b & 1 != 0);
    EventArg::Table(GUILD_FLAG_NAMES.iter().enumerate().map(|(b, &n)| (n, bit(b))).collect())
}

/// The guild list, in descending id order.
#[derive(Debug, Clone, Default)]
pub struct Guilds {
    list: Vec<Guild>,
    tables: GuildTables,
    invite: GuildInvite,
    /// The guild the event being fired is about, when it has left the list since ([`crate::ui_event::fire`]).
    gone: Option<std::sync::Arc<Guild>>,
    /// `DAT_140c7de70`: when the recruitment subscription ends (client clock), `None` without one.
    recruitment_ends: Option<u32>,
}

impl Guilds {
    /// The guilds in the client's order.
    pub fn list(&self) -> &[Guild] {
        &self.list
    }

    /// The pending invite, `None` until 0x0491 sets one (`DAT_140c7de48` not 0).
    pub fn invite(&self) -> Option<&GuildInvite> {
        (self.invite.guild_id != 0).then_some(&self.invite)
    }

    /// `FUN_1405845f0`.
    pub fn get(&self, id: u64) -> Option<&Guild> {
        self.search(id).ok().map(|i| &self.list[i])
    }

    /// The first War Party.
    pub fn war_party(&self) -> Option<&Guild> {
        self.list.iter().find(|g| g.kind == TYPE_WAR_PARTY)
    }

    fn search(&self, id: u64) -> Result<usize, usize> {
        self.list.binary_search_by(|g| id.cmp(&g.id))
    }

    pub(crate) fn get_mut(&mut self, id: u64) -> Option<&mut Guild> {
        self.search(id).ok().map(|i| &mut self.list[i])
    }

    /// The guild tables.
    pub(crate) fn tables(&self) -> &GuildTables {
        &self.tables
    }

    /// `FUN_1405848f0`: the guild `id`, put in the list if it is not there, and whether it is new.
    fn entry(&mut self, id: u64) -> (&mut Guild, bool) {
        let (at, new) = match self.search(id) {
            Ok(i) => (i, false),
            Err(i) => {
                self.list.insert(i, Guild { id, ..Guild::default() });
                (i, true)
            }
        };
        (&mut self.list[at], new)
    }

    /// `FUN_140584b00`.
    fn remove(&mut self, id: u64) -> Option<Guild> {
        self.search(id).ok().map(|i| self.list.remove(i))
    }

    /// Puts a guild that has left the list where [`Guilds::readable`] finds it, and gives what was there.
    pub(crate) fn swap_gone(&mut self, guild: Option<std::sync::Arc<Guild>>) -> Option<std::sync::Arc<Guild>> {
        std::mem::replace(&mut self.gone, guild)
    }

    /// The guild a `Game.Guild` reads: of the list, or the one that went after the event being fired.
    pub(crate) fn readable(&self, id: u64) -> Option<&Guild> {
        self.get(id).or_else(|| self.gone.as_deref().filter(|g| g.id == id))
    }
}

impl Units {
    /// The guild list.
    pub fn guilds(&self) -> std::cell::Ref<'_, Guilds> {
        self.guilds.borrow()
    }

    /// The guild tables (`GuildPermission.tbl`, `GuildStandardPart.tbl`).
    pub fn with_guild_tables(self, tables: GuildTables) -> Units {
        self.guilds.borrow_mut().tables = tables;
        self
    }

    fn motd_events(&self, ids: &[u64]) {
        for &id in ids {
            let has_motd = self.guilds.borrow().get(id).is_some_and(|g| !g.message_of_the_day.is_empty());
            if has_motd {
                self.fire("GuildMessageOfTheDay", vec![EventArg::Guild(id)]);
            }
        }
    }

    /// Changes a guild of the list, if it is in it, and fires `event(guild)`.
    pub(crate) fn guild_updated(&self, id: u64, event: &'static str, f: impl FnOnce(&mut Guild)) {
        if self.with_guild_mut(id, f).is_some() {
            self.fire(event, vec![EventArg::Guild(id)]);
        }
    }

    /// Runs `f` on a guild of the list.
    pub(crate) fn with_guild_mut<R>(&self, id: u64, f: impl FnOnce(&mut Guild) -> R) -> Option<R> {
        self.guilds.borrow_mut().get_mut(id).map(f)
    }

    /// 0x0495 and what 0x0497 does not list (`FUN_140584b00`): the guild and its chat channels go.
    fn remove_guild(&self, id: u64) {
        self.leave_guild_channels(id);
        let Some(gone) = self.guilds.borrow_mut().remove(id).map(std::sync::Arc::new) else { return };
        // The client's handlers of what came before have run by now: disbanding, 0x04C9 comes with 0x0495, and the stock
        // `GuildAlerts` asks the guild of the first for its ranks.
        let about = |e: &&mut crate::ui_event::UiEvent| e.args.contains(&EventArg::Guild(id));
        for event in self.ui_events.borrow_mut().iter_mut().filter(about) {
            event.guild.get_or_insert_with(|| gone.clone());
        }
    }

    /// Adds or updates a guild (`FUN_1405848f0` -> `FUN_14057b840`) and joins its chat channels; whether it is new.
    fn put_guild(
        &self,
        info: &GuildInfo,
        me: Option<&GuildMemberEntry>,
        limits: Option<&GuildBankWithdrawLimits>,
        is_nameplate: bool,
    ) -> bool {
        let new = {
            let mut guilds = self.guilds.borrow_mut();
            let (guild, new) = guilds.entry(info.guild_id);
            guild.set_info(info, me, limits, is_nameplate, self.clock());
            new
        };
        self.join_guild_channels(info.guild_id);
        new
    }

    /// Applies the guild messages; returns whether `msg` was one.
    pub(crate) fn apply_guild(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::GuildSnapshot(m) => {
                let mut added = Vec::new();
                let stale: Vec<u64> = self
                    .guilds()
                    .list()
                    .iter()
                    .map(|x| x.id)
                    .filter(|id| !m.guilds.iter().any(|i| i.guild_id == *id))
                    .collect();
                for (i, info) in m.guilds.iter().enumerate() {
                    let nameplate = u32::try_from(i).is_ok_and(|i| i == m.nameplate_index);
                    if self.put_guild(info, m.self_members.get(i), m.withdraw_limits.get(i), nameplate) {
                        added.push(info.guild_id);
                    }
                }
                for id in stale {
                    self.remove_guild(id);
                }
                self.fire("GuildChange", vec![]);
                // FUN_140583ca0 walks the added ids in ascending order.
                added.sort_unstable();
                self.motd_events(&added);
            }
            AnyMessage::GuildJoined(m) => {
                self.put_guild(&m.info, Some(&m.self_member), Some(&m.withdraw_limits), m.is_nameplate);
                self.fire("GuildChange", vec![]);
                self.motd_events(&[m.info.guild_id]);
            }
            AnyMessage::GuildLeft(m) => {
                self.remove_guild(m.guild.guild_id);
                self.fire("GuildChange", vec![]);
            }
            // FUN_140582560: the guild is nil when the list does not have it.
            AnyMessage::GuildResult(openstar_wire::GuildResult { guild, rank_or_arg, target_name, result_code })
            | AnyMessage::GuildBankResult(openstar_wire::GuildBankResult {
                guild,
                rank_or_arg,
                target_name,
                result_code,
            }) => {
                self.guild_result(guild.guild_id, target_name.to_string_lossy(), *rank_or_arg, (*result_code).into());
            }
            // FUN_14057d880, FUN_14057c830: the player's bank use today, and the ranks.
            AnyMessage::GuildBankWithdrawUpdate(m) => {
                self.guild_updated(m.guild.guild_id, "GuildBankWithdraw", |g| g.set_withdrawn(&m.withdraw_limits));
            }
            AnyMessage::GuildRanksUpdate(m) => {
                self.guild_updated(m.guild.guild_id, "GuildRankChange", |g| g.set_ranks(&m.ranks));
            }
            // FUN_14057c6e0: the chat channels take the name too.
            AnyMessage::GuildRenamed(m) => {
                let name = m.new_name.to_string_lossy();
                self.name_guild_channels(m.guild.guild_id, &name);
                self.guild_updated(m.guild.guild_id, "GuildName", |g| g.name = name);
            }
            // FUN_1405825e0, FUN_14057d9f0, FUN_14057dae0, FUN_140590a90, FUN_1405828a0.
            AnyMessage::GuildFlagsUpdate(m) => {
                self.guild_updated(m.guild.guild_id, "GuildFlags", |g| g.flags = m.flags);
            }
            AnyMessage::GuildMessageOfTheDayUpdate(m) => {
                self.guild_updated(m.guild.guild_id, "GuildMessageOfTheDay", |g| {
                    g.message_of_the_day = m.message_of_the_day.to_string_lossy();
                });
            }
            AnyMessage::GuildInfoMessageUpdate(m) => {
                self.guild_updated(m.guild.guild_id, "GuildInfoMessage", |g| {
                    g.info_message = m.info_message.to_string_lossy();
                });
            }
            AnyMessage::GuildStandardChanged(m) => {
                self.guild_updated(m.guild.guild_id, "GuildStandard", |g| g.standard = m.standard.clone());
            }
            AnyMessage::GuildClassificationUpdate(m) => {
                self.guild_updated(m.guild.guild_id, "GuildClassification", |g| {
                    g.classification = m.classification.into();
                });
            }
            AnyMessage::GuildCurrencyAndInfluenceUpdate(m) => self.guild_funds(m),
            // FUN_1405826b0.
            AnyMessage::GuildPvpStatsUpdate(m) => {
                self.guild_updated(m.guild.guild_id, "GuildPvp", |g| {
                    g.pvp = PvpRecord { wins: m.wins, losses: m.losses, draws: m.draws };
                    g.pvp_rating = m.rating;
                });
            }
            AnyMessage::GuildQueueStateChanged(m) => {
                self.queue_state_changed(m.guild.guild_id, m.queue_state.into());
            }
            // Inline at 0x1403f045b: the player's own entry only, and no event.
            AnyMessage::GuildRecruitmentAvailabilityUpdate(m) => {
                self.with_guild_mut(m.guild.guild_id, |g| {
                    if g.me == (m.member.realm_id, m.member.character_id) {
                        g.my_recruitment = m.member_flags & 2 != 0;
                    }
                });
            }
            // FUN_14057d900, FUN_14057d970, FUN_140582720.
            AnyMessage::GuildPerkUnlocked(m) => self.perk_changed(m.guild.guild_id, m.perk_id, "GuildPerkUnlocked", |g, id| {
                g.unlocked_perks |= 1u128.checked_shl(id).unwrap_or(0);
            }),
            AnyMessage::GuildPerkActivated(m) => {
                let end = DayStamp::new(m.remaining_days, self.clock());
                self.perk_changed(m.guild.guild_id, m.perk_id, "GuildPerkActivated", |g, id| {
                    g.active_perks.insert(id, end);
                });
            }
            AnyMessage::GuildPerkDeactivated(m) => {
                self.perk_changed(m.guild.guild_id, m.perk_id, "GuildPerkDeactivated", |g, id| {
                    g.active_perks.remove(&id);
                });
            }
            // FUN_14057d0f0.
            AnyMessage::WarPartyBossTokensUpdate(m) => {
                self.guild_updated(m.guild.guild_id, "WarPartyBossTokensUpdated", |g| {
                    g.boss_tokens = m.tokens.iter().map(|t| (t.item_id, t.count)).collect();
                });
            }
            // FUN_1405842c0: the event for the guild that is newly the nameplate's.
            AnyMessage::GuildNameplateChange(m) => {
                let mut newly = Vec::new();
                for g in &mut self.guilds.borrow_mut().list {
                    let was = std::mem::replace(&mut g.is_nameplate, g.id == m.guild.guild_id);
                    if g.is_nameplate && !was {
                        newly.push(g.id);
                    }
                }
                for id in newly {
                    self.fire("GuildNameplateChange", vec![EventArg::Guild(id)]);
                }
            }
            // FUN_14042ff50.
            AnyMessage::WarPartyMatchResults(m) => {
                let team = |t: &openstar_wire::WarPartyTeamMatchResult| {
                    EventArg::Table(vec![
                        ("nRating", EventArg::Int((t.rating as i32).into())),
                        ("nRepairCost", EventArg::Int((t.repair_cost as i32).into())),
                        ("nDestroyedPlugs", EventArg::Int((t.destroyed_plugs as i32).into())),
                        ("nWarCoinsEarned", EventArg::Int((t.war_coins_earned as i32).into())),
                    ])
                };
                self.fire("WarPartyMatchResults", vec![EventArg::List(m.team_results.iter().map(team).collect())]);
            }
            // FUN_1404bbfc0: any other result fires nothing.
            AnyMessage::CommunityRenameResult(m) => {
                if COMMUNITY_RENAME_RESULTS.contains(&m.result_code) {
                    self.fire("CommunityRenameResult", vec![EventArg::Int(m.result_code.into())]);
                }
            }
            // FUN_140583a20: the event passes the string at +0x08 (the guild's name) before the one at +0x00.
            AnyMessage::GuildInviteNotify(m) => {
                let (inviter, guild) = (m.inviter_name.to_string_lossy(), m.guild_name.to_string_lossy());
                self.guilds.borrow_mut().invite =
                    GuildInvite { inviter_name: inviter.clone(), guild_name: guild.clone(), guild_id: m.guild_id };
                let args = vec![
                    EventArg::Str(guild),
                    EventArg::Str(inviter),
                    EventArg::Int(i64::from(m.guild_type)),
                    flags_arg(m.guild_flags),
                ];
                self.fire("GuildInvite", args);
            }
            other => return self.apply_guild_roster(other),
        }
        true
    }

    /// `GuildResult(guild, strName, nRank, eResult)` (`"ZSii"`), the guild nil when the list does not have it.
    pub(crate) fn guild_result(&self, id: u64, name: String, rank: u32, result: i64) {
        let guild = if self.guilds().get(id).is_some() { EventArg::Guild(id) } else { EventArg::Nil };
        self.fire(
            "GuildResult",
            vec![guild, EventArg::Str(name), EventArg::Int((rank as i32).into()), EventArg::Int(result)],
        );
    }

    /// 0x04C3 (`FUN_14057c970`).
    fn queue_state_changed(&self, id: u64, state: u32) {
        let changed = self.with_guild_mut(id, |g| {
            (std::mem::replace(&mut g.queue_state, state), g.name.clone(), g.kind == TYPE_WAR_PARTY)
        });
        let Some((old, name, war_party)) = changed.filter(|c| c.0 != state) else { return };
        let states = [old, state].map(|s| EventArg::Int(s.into()));
        self.fire("GuildQueueStateChanged", std::iter::once(EventArg::Guild(id)).chain(states).collect());
        let (system, own) = queue_texts(state);
        self.system_line(SYSTEM_CHANNEL, 0, self.guild_text(system, &name), String::new());
        if let Some((text, (kind, channel))) = own.filter(|_| war_party).zip(self.guild_channel(id)) {
            self.system_line(kind, channel, self.guild_text(text, &name), String::new());
        }
    }

    /// `LocalizedText` `id` with a guild's name for its `$1n`.
    pub(crate) fn guild_text(&self, id: u32, name: &str) -> Vec<u16> {
        let name = crate::weasel::Arg { name: Some(name.to_owned()), literal: true, ..Default::default() };
        crate::weasel::format(&self.chat_text(id), &[name], None).encode_utf16().collect()
    }

    /// Changes a guild's perk `perk` and fires `event(guild, idPerk)`.
    fn perk_changed(&self, id: u64, perk: u16, event: &'static str, f: impl FnOnce(&mut Guild, u32)) {
        if self.with_guild_mut(id, |g| f(g, perk.into())).is_some() {
            self.fire(event, vec![EventArg::Guild(id), EventArg::Int(perk.into())]);
        }
    }

    /// 0x048D (`FUN_14057cce0`): `GuildInfluenceAndMoney(guild, nInfluence, monCash, nBonus)` with the new amounts, then,
    /// when the War Coins changed, `PlayerCurrencyChanged` and `GuildWarCoinsChanged(guild, nDifference)`.
    fn guild_funds(&self, m: &openstar_wire::GuildCurrencyAndInfluenceUpdate) {
        let id = m.guild.guild_id;
        let gained = self.with_guild_mut(id, |g| {
            g.influence = m.influence;
            g.bonus_influence = m.bonus_influence_remaining;
            g.bank_money = m.bank_money;
            m.war_coins.wrapping_sub(std::mem::replace(&mut g.war_coins, m.war_coins)) as i32
        });
        let Some(gained) = gained else { return };
        self.fire(
            "GuildInfluenceAndMoney",
            vec![
                EventArg::Guild(id),
                EventArg::Int((m.influence as i32).into()),
                EventArg::Money(Money::credits(m.bank_money as i64)),
                EventArg::Int((m.bonus_influence_remaining as i32).into()),
            ],
        );
        if gained != 0 {
            self.request_event(Throttled::PlayerCurrencyChanged);
            self.fire("GuildWarCoinsChanged", vec![EventArg::Guild(id), EventArg::Int(gained.into())]);
        }
    }
}

/// `ChatSystemLib.ChatChannel_System`.
const SYSTEM_CHANNEL: u32 = 2;

/// How long a recruitment subscription lasts (`FUN_1405847a0`).
const RECRUITMENT_MS: u32 = 120_000;

impl Units {
    /// 0x076F.
    fn subscribe_recruitment(&self, subscribe: bool) {
        self.push_request(ClientRequest::GuildRecruitmentSubscribe(GuildRecruitmentSubscribe { subscribe }));
    }

    /// `FUN_140584770`: the subscription has run its time.
    pub(crate) fn expire_recruitment(&self) {
        let now = self.clock();
        let over = self.guilds.borrow_mut().recruitment_ends.take_if(|at| now.wrapping_sub(*at) as i32 >= 0);
        if over.is_some() {
            self.subscribe_recruitment(false);
            self.fire("RecruitmentUnsubscribed", vec![]);
        }
    }
}

/// `GuildLib.RecruitmentSubscribe` (`FUN_14075dab0`): nothing while a subscription runs, which `RecruitmentUnsubscribe`
/// does not end here.
fn recruitment_subscribe(lua: &Lua) {
    let Some(u) = units(lua) else { return };
    if u.guilds().recruitment_ends.is_none() {
        u.guilds.borrow_mut().recruitment_ends = Some(u.clock().wrapping_add(RECRUITMENT_MS));
        u.subscribe_recruitment(true);
    }
}

/// The results 0x024D fires `CommunityRenameResult` for (`FUN_1404bbfc0`).
const COMMUNITY_RENAME_RESULTS: [u8; 6] = [0, 1, 0xe, 0x2f, 0x38, 0x41];

/// `GuildLib.GetGuilds` (`FUN_14075c0d0`): a `Game.Guild` per guild, in the list's order.
fn get_guilds(lua: &Lua) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    if let Some(u) = units(lua) {
        for g in u.guilds().list() {
            out.push(LuaGuild(g.id))?;
        }
    }
    Ok(out)
}

/// `RewardProperty.tbl` row 21, which `GuildLib.CanCreate` reads.
const GUILD_CREATE: u32 = 21;

/// `GuildLib.GuildType_Guild` / `GuildType_WarParty` / `GuildType_Community`.
const TYPE_GUILD: u32 = 1;
const TYPE_WAR_PARTY: u32 = 3;
const TYPE_COMMUNITY: u32 = 7;
/// `GameFormula.tbl` rows whose `dataint0` is the minimum level to create a guild (`0x414`) or a war party
/// (`0x368`), 0 without the row (`FUN_14075d4f0`).
const GUILD_LEVEL_FORMULA: u32 = 0x414;
const WAR_PARTY_LEVEL_FORMULA: u32 = 0x368;
/// `GameFormula.tbl` row whose `dataint01` is a community's alternate creation cost (`FUN_14075d3f0`), 100 without
/// the row, in account currency 9.
const COMMUNITY_ALT_COST_FORMULA: u32 = 0x487;
const MISSING_ALT_COST: u32 = 100;
const ALT_COST_ACCOUNT_CURRENCY: i32 = 9;
/// `GameFormula.tbl` rows whose `dataint0` is the creation cost in copper (`FUN_14075d2a0`): a guild's
/// (`0x2fc`) and a community's (`0x487`), 1 000 000 without the row.
const GUILD_COST_FORMULA: u32 = 0x2fc;
const COMMUNITY_COST_FORMULA: u32 = 0x487;
const MISSING_COST: u32 = 1_000_000;

/// The `LocalizedText` ids `GuildLib.Create` (`FUN_14075bd20`) names the three initial ranks with when the caller
/// gives none, by guild type; types outside these are refused.
pub const CREATE_RANK_TEXTS: [(u32, [u32; 3]); 6] = [
    (1, [0x244ad, 0x38595, 0x38596]),
    (2, [0x3abbf, 0x3abc0, 0x3abc1]),
    (3, [0x44b50, 0x44b51, 0x44b52]),
    (4, [0x4d4b4, 0x4d968, 0x4d4b5]),
    (5, [0x4d4b4, 0x4d968, 0x4d4b5]),
    (6, [0x4d4b4, 0x4d968, 0x4d4b5]),
];

/// `FUN_14075c2a0`, both `CanCreate` and `CanInvite`: whether the integer reward property `GuildCreate` (21) for
/// object 0 plus the one for the guild type (`FUN_1403abfe0`) is non-zero.
fn can_create(lua: &Lua, kind: Option<f64>) -> bool {
    let kind = kind.map_or(0, |k| k as i64 as u32);
    units(lua).is_some_and(|u| {
        u.reward_property_int(GUILD_CREATE, 0).wrapping_add(u.reward_property_int(GUILD_CREATE, kind)) != 0
    })
}

/// `GuildLib.GetPermissions(eGuildType)` (`FUN_14075c980`): the `GuildPermission.tbl` rows that apply to the type
/// (`guildTypeEnumFlags` 0 or with bit `eGuildType` set), by `displayIndex` 0 to 31 and then row order, as
/// `{ strLuaVariable, strName, strDescription }` numbered from 1. The bit is taken modulo 32, as the client's shift
/// does.
fn get_permissions(lua: &Lua, kind: u32) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(out) };
    let guilds = u.guilds();
    let mut n = 0;
    for index in 0..32 {
        for p in guilds.tables.permissions.iter().filter(|p| p.display_index == index) {
            if p.type_flags != 0 && (p.type_flags >> (kind & 0x1f)) & 1 == 0 {
                continue;
            }
            let e = lua.create_table()?;
            e.set("strLuaVariable", p.lua_variable.as_str())?;
            e.set("strName", p.name.as_str())?;
            e.set("strDescription", p.description.as_str())?;
            n += 1;
            out.set(n, e)?;
        }
    }
    Ok(out)
}

/// `GuildLib.GetCreateCost(eGuildType)` (`FUN_14075d2a0`): a `Game.Money` of credits for a guild or a community,
/// nil for any other type.
fn create_cost(lua: &Lua, kind: u32) -> Option<Money> {
    let row = match kind {
        TYPE_GUILD => GUILD_COST_FORMULA,
        TYPE_COMMUNITY => COMMUNITY_COST_FORMULA,
        _ => return None,
    };
    let amount = units(lua).map_or(MISSING_COST, |u| u.formulas().int(row, 0, MISSING_COST));
    Some(Money::credits(i64::from(amount as i32)))
}

/// `GuildLib.GetMinimumLevel(eGuildType)` (`FUN_14075d4f0`): the level a guild or a war party needs, nil for any
/// other type.
fn minimum_level(lua: &Lua, kind: u32) -> Option<u32> {
    let row = match kind {
        TYPE_GUILD => GUILD_LEVEL_FORMULA,
        TYPE_WAR_PARTY => WAR_PARTY_LEVEL_FORMULA,
        _ => return None,
    };
    Some(units(lua).map_or(0, |u| u.formulas().int(row, 0, 0)))
}

/// `GuildLib.GetAlternateCreateCost(eGuildType)` (`FUN_14075d3f0`): for a community, a `Game.Money` of account
/// currency 9 (the userdata `{ amount, 15, 0, 9 }`: money type 15, the group currency, as `Money:account` builds
/// it); nil for any other type or an amount of 0.
fn alternate_create_cost(lua: &Lua, kind: u32) -> Option<Money> {
    if kind != TYPE_COMMUNITY {
        return None;
    }
    let amount =
        units(lua).map_or(MISSING_ALT_COST, |u| u.formulas().int(COMMUNITY_ALT_COST_FORMULA, 1, MISSING_ALT_COST));
    (amount != 0).then(|| Money::account(ALT_COST_ACCOUNT_CURRENCY, i64::from(amount as i32)))
}

/// A number field of a standard part table as `FUN_14069dd00` reads it: `None` when absent, a number or numeric
/// string as an integer, 0 for anything else. **PROVISIONAL:** that a field of another type reads as 0 rather
/// than as absent (`FUN_1400fb720` is not traced).
fn part_field(t: &Table, key: &str) -> mlua::Result<Option<u32>> {
    Ok(match t.get::<Value>(key)? {
        Value::Nil => None,
        Value::Integer(i) => Some(i as i32 as u32),
        Value::Number(n) => Some(n as i32 as u32),
        Value::String(s) => {
            Some(s.to_str().ok().and_then(|s| s.trim().parse::<f64>().ok()).map_or(0, |n| n as i32 as u32))
        }
        _ => Some(0),
    })
}

/// `FUN_14069dd00`: one layer of a standard (`{ idPart, idColor1, idColor2, idColor3 }`). Zero unless `idPart` names
/// a `GuildStandardPart.tbl` row (`FUN_140202860`); the colours are read only then. The writer keeps 14 bits of
/// each.
pub(crate) fn standard_part(t: Option<&Table>, parts: &std::collections::HashSet<u32>) -> mlua::Result<GuildStandardPartGroup> {
    let mut g = GuildStandardPartGroup::default();
    let Some(t) = t else { return Ok(g) };
    let Some(part) = part_field(t, "idPart")? else { return Ok(g) };
    if !parts.contains(&part) {
        return Ok(g);
    }
    let bits = |v: u32| (v & 0x3fff) as u16;
    g.part_id = bits(part);
    g.dye_ramp_1 = bits(part_field(t, "idColor1")?.unwrap_or(0));
    g.dye_ramp_2 = bits(part_field(t, "idColor2")?.unwrap_or(0));
    g.dye_ramp_3 = bits(part_field(t, "idColor3")?.unwrap_or(0));
    Ok(g)
}

/// `FUN_14069d750`: a standard from `{ tBackgroundIcon, tForegroundIcon, tScanLines }`.
pub(crate) fn standard(t: &Table, parts: &std::collections::HashSet<u32>) -> mlua::Result<GuildStandard> {
    let layer = |key: &str| -> mlua::Result<GuildStandardPartGroup> {
        match t.get::<Value>(key)? {
            Value::Table(l) => standard_part(Some(&l), parts),
            _ => standard_part(None, parts),
        }
    };
    Ok(GuildStandard {
        background_icon: layer("tBackgroundIcon")?,
        foreground_icon: layer("tForegroundIcon")?,
        scan_lines: layer("tScanLines")?,
    })
}

/// `GuildLib.Create(strName, eGuildType[, strMaster[, strCouncil[, strMember[, bAlternate | tStandard]]]])`
/// (`FUN_14075bd20`). Only types 1 to 6 are taken (a community is bought with [`purchase_community`]). A missing rank name is the
/// type's text ([`CREATE_RANK_TEXTS`]). The sixth argument is the alternate-cost flag when a boolean and the
/// standard when a table. `FUN_140584490` then fires `GuildResult(nil, strName, 0, 3)` for an empty name, else
/// sends 0x0481. Its registrar is the player's interaction unit (`world + 0x6640`) when the interaction
/// (`world + 0x6644`) is `0x46` for a guild or `0x47` for a war party, else 0.
fn create(lua: &Lua, args: mlua::MultiValue) -> mlua::Result<()> {
    let args: Vec<Value> = args.into_iter().collect();
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Nil);
    let name: mlua::LuaString = mlua::FromLua::from_lua(arg(0), lua)?;
    let name = name.to_string_lossy();
    let kind: f64 = mlua::FromLua::from_lua(arg(1), lua)?;
    let kind = kind as i64 as i32;
    let Some(&(_, texts)) = CREATE_RANK_TEXTS.iter().find(|(t, _)| i64::from(*t) == i64::from(kind)) else {
        return Ok(());
    };
    let Some(u) = units(lua) else { return Ok(()) };
    let mut ranks = [String::new(), String::new(), String::new()];
    for (i, rank) in ranks.iter_mut().enumerate() {
        *rank = match arg(2 + i) {
            Value::Nil => u.ui_texts.get(&texts[i]).cloned().unwrap_or_default(),
            v => <mlua::LuaString as mlua::FromLua>::from_lua(v, lua)?.to_string_lossy(),
        };
    }
    let (alternate, standard) = match arg(5) {
        Value::Boolean(b) => (b, GuildStandard::default()),
        Value::Table(t) => (false, standard(&t, &u.guilds().tables.standard_parts)?),
        _ => (false, GuildStandard::default()),
    };
    u.create_guild(kind as u32, &name, ranks, standard, alternate);
    Ok(())
}

/// The `PurchaseCommunity` confirm button's click (`FUN_140524160` -> `FUN_140584490`): 0x0481 for a community, with no
/// answer to the button. Its ranks are named by three texts, the first of them the circle's; **PROVISIONAL**: the
/// decompilation loses the ids of the other two, taken to be the circle's as well.
pub(crate) fn purchase_community(lua: &Lua, name: &str, alternate: bool) {
    const TYPE_CIRCLE: u32 = 2;
    let Some(u) = units(lua) else { return };
    let texts = CREATE_RANK_TEXTS.iter().find(|(kind, _)| *kind == TYPE_CIRCLE).map_or([0; 3], |(_, texts)| *texts);
    let ranks = texts.map(|id| u.ui_texts.get(&id).cloned().unwrap_or_default());
    u.create_guild(TYPE_COMMUNITY, name, ranks, GuildStandard::default(), alternate);
}

impl Units {
    /// `FUN_140584490`, and `FUN_140584360` for the slash commands: 0x0481 with the ranks' names (master, council, member),
    /// or `GuildResult(nil, strName, 0, 3)` for an empty name.
    pub(crate) fn create_guild(&self, kind: u32, name: &str, ranks: [String; 3], standard: GuildStandard, alternate: bool) {
        if name.is_empty() {
            let args = vec![EventArg::Nil, EventArg::Str(String::new()), EventArg::Int(0), EventArg::Int(RESULT_INVALID_NAME)];
            self.fire("GuildResult", args);
            return;
        }
        let registrar_unit_id = match (kind, self.interaction()) {
            (TYPE_GUILD, (unit, rows::GUILD_REGISTRAR)) | (TYPE_WAR_PARTY, (unit, rows::WAR_PARTY_REGISTRAR)) => unit,
            _ => 0,
        };
        let [master, council, member] = ranks;
        self.push_request(ClientRequest::GuildCreate(GuildCreate {
            registrar_unit_id,
            charter: GuildCharterData {
                guild_type: kind as u8,
                name: name.into(),
                master_rank_name: master.as_str().into(),
                council_rank_name: council.as_str().into(),
                member_rank_name: member.as_str().into(),
                standard,
                use_alternate_cost: alternate,
            },
        }));
    }
}

/// `GuildLib.GuildResult_*` 3, which `FUN_140584490` raises for an empty name.
const RESULT_INVALID_NAME: i64 = 3;

/// `GuildLib` (preloaded).
pub struct GuildLib;

impl ApiModule for GuildLib {
    fn name(&self) -> &'static str {
        "GuildLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        crate::catalog::set_library_constants(lua, &t, "GuildLib")?;
        t.set("GetGuilds", lua.create_function(|lua, ()| get_guilds(lua))?)?;
        // `0x14075c270`: whether `DAT_140c7de28` (a 32-bit compare) is not 0. 0x0491 does not set it (its guild id
        // goes to `DAT_140c7de48`); **PROVISIONAL**: what sets it is not traced, so it stays false.
        t.set("IsLoading", lua.create_function(|_, ()| Ok(false))?)?;
        // FUN_14075c2a0 is registered as both `CanCreate` and `CanInvite` (the catalogue's function table).
        t.set("CanCreate", lua.create_function(|lua, kind: Option<f64>| Ok(can_create(lua, kind)))?)?;
        t.set("CanInvite", lua.create_function(|lua, kind: Option<f64>| Ok(can_create(lua, kind)))?)?;
        // FUN_14075bcc0 / FUN_14075bcf0: 0x0490 accepting or declining the pending invite. The client sends it
        // whether or not one is pending.
        t.set(
            "Accept",
            lua.create_function(|lua, ()| {
                if let Some(u) = units(lua) {
                    u.push_request(ClientRequest::GuildInviteRespond(GuildInviteRespond { accepted: true }));
                }
                Ok(())
            })?,
        )?;
        t.set(
            "Decline",
            lua.create_function(|lua, ()| {
                if let Some(u) = units(lua) {
                    u.push_request(ClientRequest::GuildInviteRespond(GuildInviteRespond { accepted: false }));
                }
                Ok(())
            })?,
        )?;
        t.set("GetCreateCost", lua.create_function(|lua, kind: f64| Ok(create_cost(lua, kind as i64 as u32)))?)?;
        t.set("GetMinimumLevel", lua.create_function(|lua, kind: f64| Ok(minimum_level(lua, kind as i64 as u32)))?)?;
        t.set(
            "GetAlternateCreateCost",
            lua.create_function(|lua, kind: f64| Ok(alternate_create_cost(lua, kind as i64 as u32)))?,
        )?;
        t.set("GetPermissions", lua.create_function(|lua, kind: f64| get_permissions(lua, kind as i64 as u32))?)?;
        t.set("Create", lua.create_function(create)?)?;
        // 0x14075c960 / 0x14075c970 -> FUN_14075c660(L, 3 / 4).
        t.set("GetBannerBackgroundIcons", lua.create_function(|lua, ()| banner_parts(lua, 3))?)?;
        t.set("GetBannerForegroundIcons", lua.create_function(|lua, ()| banner_parts(lua, 4))?)?;
        // 0x14075c950 -> FUN_14075c660(L, 5).
        t.set("GetBannerScanLines", lua.create_function(|lua, ()| banner_parts(lua, 5))?)?;
        // FUN_14075d250 / FUN_14075d5a0 / FUN_14075d5f0: a `GameFormula.tbl` row's `dataint0`, 0 without the row.
        t.set(
            "GetHolomarkModifyCost",
            lua.create_function(|lua, ()| Ok(formula_int(lua, HOLOMARK_MODIFY_COST_FORMULA)))?,
        )?;
        t.set("GetGuildInfluenceLimit", lua.create_function(|lua, ()| Ok(formula_int(lua, INFLUENCE_LIMIT_FORMULA)))?)?;
        t.set(
            "GetGuildInfluenceDailyBonus",
            lua.create_function(|lua, ()| Ok(formula_int(lua, INFLUENCE_DAILY_BONUS_FORMULA)))?,
        )?;
        t.set("GetDyes", lua.create_function(|lua, ()| dyes(lua))?)?;
        t.set(
            "RecruitmentSubscribe",
            lua.create_function(|lua, ()| {
                recruitment_subscribe(lua);
                Ok(())
            })?,
        )?;
        // FUN_14075db20.
        t.set(
            "RecruitmentUnsubscribe",
            lua.create_function(|lua, ()| {
                if let Some(u) = units(lua) {
                    u.subscribe_recruitment(false);
                }
                Ok(())
            })?,
        )?;
        t.set("GetBankWithdrawLimits", lua.create_function(|lua, ()| bank_withdraw_limits(lua))?)?;
        t.set(
            "PrepareInfractionReportInvite",
            lua.create_function(|lua, ()| Ok(crate::incident_report::prepare_for_guild_invite(lua)))?,
        )?;
        Ok(t)
    }
}

/// `GameFormula.tbl` row of `GuildLib.GetHolomarkModifyCost` (`FUN_14075d250`, `FUN_140200220(0x3b1)`).
pub const HOLOMARK_MODIFY_COST_FORMULA: u32 = 0x3b1;
/// `GameFormula.tbl` row of `GuildLib.GetGuildInfluenceLimit` (`FUN_14075d5a0`, `FUN_140200220(0x2e8)`).
pub const INFLUENCE_LIMIT_FORMULA: u32 = 0x2e8;
/// `GameFormula.tbl` row of `GuildLib.GetGuildInfluenceDailyBonus` (`FUN_14075d5f0`, `FUN_140200220(0x3fc)`).
pub const INFLUENCE_DAILY_BONUS_FORMULA: u32 = 0x3fc;
/// The `GameFormula.tbl` rows of the guild bank's withdraw limits 2..7 (`FUN_1405814b0`: 0x2f5..0x2fa).
pub const BANK_WITHDRAW_LIMIT_FORMULAS: std::ops::RangeInclusive<u32> = 0x2f5..=0x2fa;

/// A `GameFormula.tbl` row's `dataint0`, 0 without the row (as `FUN_140200220`'s callers read a missing one).
fn formula_int(lua: &Lua, id: u32) -> i64 {
    units(lua).map_or(0, |u| u.formulas().int(id, 0, 0) as i64)
}

/// `FUN_14075cfe0`: the guild bank's withdraw limits as a sequence of 8 (`DAT_140c7de30`, which the guild system's
/// start `FUN_1405814b0` fills): 0, the `dataint0` of `GameFormula.tbl` rows 0x2f5..0x2fa, then -1 (no limit).
fn bank_withdraw_limits(lua: &Lua) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_push(0)?;
    for id in BANK_WITHDRAW_LIMIT_FORMULAS {
        t.raw_push(formula_int(lua, id))?;
    }
    t.raw_push(-1)?;
    Ok(t)
}

/// `GuildLib.GetDyes` (`FUN_14075c370`): `{ idDye, strName }` for each `DyeColorRamp.tbl` row with `flags` bit 0, by `ID`
/// (the client's row order).
fn dyes(lua: &Lua) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(list) };
    let mut rows: Vec<_> = u.costume_tables.ramps.iter().filter(|(_, r)| r.flags & 1 != 0).collect();
    rows.sort_by_key(|(&id, _)| id);
    for (&id, r) in rows {
        let e = lua.create_table()?;
        e.set("idDye", id)?;
        e.set("strName", r.name.as_str())?;
        list.raw_push(e)?;
    }
    Ok(list)
}

/// `FUN_14075c660`: `{ idBannerPart, strName }` for each `GuildStandardPart.tbl` row of `part_type`, in row order.
fn banner_parts(lua: &Lua, part_type: u32) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(list) };
    for r in u.guilds().tables.standard_part_rows.iter().filter(|r| r.part_type == part_type) {
        let e = lua.create_table()?;
        e.set("idBannerPart", r.id)?;
        e.set("strName", r.name.as_str())?;
        list.raw_push(e)?;
    }
    Ok(list)
}

/// `GuildTypeLib` (`FUN_140695c20`): `is(value)`, whether `value` is a `Game.Guild` (`FUN_140695a60`).
pub struct GuildTypeLib;

impl ApiModule for GuildTypeLib {
    fn name(&self) -> &'static str {
        "GuildTypeLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        t.set("is", lua.create_function(|_, v: Value| Ok(guild_of(&v).is_some()))?)?;
        Ok(t)
    }
}
