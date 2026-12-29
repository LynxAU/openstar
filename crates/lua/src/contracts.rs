//! `ContractsLib` (preloaded), the contract board's natives, and the `Game.Contract` object.
//!
//! A contract is a `Quest2` row with `flags` 0x80000 in a periodic group (`PeriodicQuestGroup.tbl`) with a
//! `contractTypeEnum` (`Pvp` 1, `Pve` 2) and a `contractQualityEnum` (`Good` 1 .. `Legendary` 4); which are offered is
//! the roll of [`crate::periodic`] (`spec/rules/quests.md` §1.3.4, §1.3.5).
//!
//! - `GetMaxActiveContracts` (`FUN_140762f10`) is the integer reward property 37 (`0x25`, object 0) in the world's
//!   reward property tree (`world + 0x1c00`, [0x092C](../../../spec/protocol/0x092C-RewardProperties.md)); 0 when it
//!   is absent or not an integer (value type 1).
//! - `GetActiveContracts` (`FUN_140762ac0`) and `GetPeriodicContracts` (`FUN_140762620`) return
//!   `{ [1] = {...}, [2] = {...} }`, one list per `ContractType`, of `Game.Contract` objects: the active quests that are
//!   contracts, and the rolled ones, a `Good` one only when 0x0252 names it for its type. **PROVISIONAL**: both lists
//!   are ordered by group and quest ID; the two functions were not read past what the specs say of them.
//! - `IsAtContractBoard` (`FUN_140762ed0`) is the station map's entry `0x55` ([`Units::at_station`]).
//!
//! [`LuaContract`]'s methods are at `0x1406a3050`..`0x1406a3ba0`. `Accept` and `Complete` first want a contract board in
//! range (the floater 0x9ef9e says so), then `Accept` the quest's own accept check, as a dialog does.
//! `ContractGoodQualityChanged` (0x0252) is fired by [`crate::periodic`], `ContractStateChanged` and
//! `ContractObjectiveUpdated` by [`crate::quest_log`].

use mlua::{Lua, Table, UserData, UserDataMethods, Value};
use openstar_wire::QuestComplete;

use crate::module::ApiModule;
use crate::periodic::PeriodicGroupRow;
use crate::unit::{units, ClientRequest, Units};

/// `ContractsLib`. Natives not built here raise the catalogue's errors.
#[derive(Default)]
pub struct ContractsLib;

/// `FUN_140762f10`'s `RewardProperty`.
const MAX_ACTIVE_CONTRACTS: u32 = 0x25;
/// The station map's key for a contract board (`FUN_140762ed0`), its activation row.
const STATION_CONTRACT_BOARD: u32 = 0x55;
/// "You must be near a Protostar Contract Dispenser to accept or turn in contracts."
const TEXT_NOT_AT_BOARD: u32 = 0x9ef9e;
/// `FUN_1406a3340`: the `GameFormula` row with the reward track points of each quality, `dataint0..03`.
const TRACK_VALUE_FORMULA: u32 = 0x4a9;
/// Its fallbacks.
const TRACK_VALUES: [u32; 4] = [20, 100, 200, 500];

impl Units {
    /// The contracts of `kind` (`ContractType`) in the quest log.
    pub fn active_contracts(&self, kind: u32) -> Vec<u32> {
        let quests: Vec<u32> = self.quest_log().active.keys().copied().collect();
        self.contracts_of(quests, kind)
    }

    /// The contracts of `kind` offered this period, whatever the player has done with them.
    pub fn periodic_contracts(&self, kind: u32) -> Vec<u32> {
        let offered = self.offered_contracts();
        self.contracts_of(offered, kind)
    }

    /// Those of `quests` that are contracts of `kind`, by group and quest.
    fn contracts_of(&self, quests: Vec<u32>, kind: u32) -> Vec<u32> {
        let mut out: Vec<(u32, u32)> = quests
            .into_iter()
            .filter(|&q| self.is_contract(q))
            .filter_map(|q| Some((self.contract_group(q).filter(|g| g.contract_type == kind)?.id, q)))
            .collect();
        out.sort_unstable();
        out.into_iter().map(|(_, q)| q).collect()
    }

    /// The reward track points a contract of `quality` gives (`FUN_1406a3340`), 0 for a quality past `Legendary`.
    fn contract_track_value(&self, quality: u32) -> u32 {
        let i = quality.wrapping_sub(1) as usize;
        TRACK_VALUES.get(i).map_or(0, |&v| self.formulas().int(TRACK_VALUE_FORMULA, i, v))
    }

    /// `FUN_1406a3760`: asks for the contract, or says in a floater why not. Whether it asked.
    fn accept_contract(&self, quest: u32) -> bool {
        if !self.at_station(STATION_CONTRACT_BOARD) {
            self.show_floater_text(TEXT_NOT_AT_BOARD);
            return false;
        }
        let code = self.quest_accept_check(quest, !0);
        if code != 0 {
            self.show_quest_refusal(code);
            return false;
        }
        self.request_quest(quest);
        true
    }

    /// `FUN_1406a3ba0`: turns the contract in with the choice `reward` (0 for none); the server checks the rest.
    fn complete_contract(&self, quest: u32, reward: u32) -> bool {
        if !self.at_station(STATION_CONTRACT_BOARD) {
            self.show_floater_text(TEXT_NOT_AT_BOARD);
            return false;
        }
        let m = QuestComplete { quest_id: quest as u16, reward_id: reward as u16, by_communicator: false };
        self.push_request(ClientRequest::QuestComplete(m));
        true
    }
}

/// A `Game.Contract`, over its `Quest2` id (`+0x08` of the client's object).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaContract(pub u32);

impl LuaContract {
    /// The contract a Lua value holds.
    fn of(v: &Value) -> Option<LuaContract> {
        v.as_userdata().and_then(|u| u.borrow::<LuaContract>().ok()).map(|c| *c)
    }

    /// The store and the `Quest2` id of the value's contract; `None` for any other value.
    fn with_units(lua: &Lua, v: &Value) -> Option<(std::rc::Rc<Units>, u32)> {
        Some((units(lua)?, LuaContract::of(v)?.0))
    }

    fn group(lua: &Lua, v: &Value) -> Option<PeriodicGroupRow> {
        let (u, quest) = LuaContract::with_units(lua, v)?;
        u.contract_group(quest)
    }
}

impl UserData for LuaContract {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        // The stock Contracts addon finds a contract's card with `==`. PROVISIONAL: as the other classes' `__eq`.
        m.add_meta_method("__eq", |_, a, b: Value| Ok(LuaContract::of(&b).is_some_and(|b| b.0 == a.0)));
        // FUN_1406a3050: 0 for anything but a contract; the ones below give nil for it.
        m.add_function("GetId", |_, this: Value| Ok(LuaContract::of(&this).map_or(0, |c| c.0)));
        // FUN_1406a30d0.
        m.add_function("GetQuest", |lua, this: Value| {
            let quest = LuaContract::with_units(lua, &this).filter(|(u, q)| u.quest_known(*q));
            Ok(quest.map(|(_, q)| crate::quest::LuaQuest(q)))
        });
        // FUN_1406a3140 / FUN_1406a31e0: the group's `contractQualityEnum` and `contractTypeEnum`.
        m.add_function("GetQuality", |lua, this: Value| Ok(LuaContract::group(lua, &this).map(|g| g.quality)));
        m.add_function("GetType", |lua, this: Value| Ok(LuaContract::group(lua, &this).map(|g| g.contract_type)));
        // FUN_1406a3280: the `RewardTrackType` its points go to: 0 for PvP, 1 for PvE, else 5.
        m.add_function("GetRewardTrackType", |lua, this: Value| {
            Ok(LuaContract::group(lua, &this).map(|g| match g.contract_type {
                1 => 0,
                2 => 1,
                _ => 5,
            }))
        });
        // FUN_1406a3340: nil without a type and a quality.
        m.add_function("GetRewardTrackValue", |lua, this: Value| {
            let group = LuaContract::group(lua, &this).filter(|g| g.contract_type != 0 && g.quality != 0);
            Ok(group.and_then(|g| Some(units(lua)?.contract_track_value(g.quality))))
        });
        // FUN_1406a34e0 -> FUN_14048a2b0.
        m.add_function("IsAvailable", |lua, this: Value| {
            Ok(LuaContract::with_units(lua, &this).map(|(u, q)| u.contract_allowed(q)))
        });
        // FUN_1406a3550 / FUN_1406a35e0: the quest's state.
        m.add_function("IsAccepted", |lua, this: Value| {
            Ok(LuaContract::with_units(lua, &this).map(|(u, q)| u.quest_state(q) == 1))
        });
        m.add_function("IsAchieved", |lua, this: Value| {
            Ok(LuaContract::with_units(lua, &this).map(|(u, q)| u.quest_state(q) == 2))
        });
        // FUN_1406a3670: whether its group's completed set (`+0x48`) holds it.
        m.add_function("IsCompleted", |lua, this: Value| {
            let c = LuaContract::with_units(lua, &this).filter(|(u, q)| u.contract_group(*q).is_some());
            Ok(c.map(|(u, q)| u.periodic_done(q)))
        });
        // FUN_1406a3760 / FUN_1406a3ba0: true once the request is sent, else nil.
        m.add_function("Accept", |lua, this: Value| {
            let c = LuaContract::with_units(lua, &this).filter(|(u, q)| u.quest_known(*q));
            Ok(c.filter(|(u, q)| u.accept_contract(*q)).map(|_| true))
        });
        m.add_function("Complete", |lua, (this, reward): (Value, Value)| {
            let c = LuaContract::with_units(lua, &this).filter(|(u, q)| u.quest_known(*q));
            let reward = crate::quest_log::number_arg(&reward);
            Ok(c.filter(|(u, q)| u.complete_contract(*q, reward)).map(|_| true))
        });
    }
}

/// `{ [1] = {...}, [2] = {...} }`: the contracts `list` gives for each `ContractType`.
fn per_type_lists(lua: &Lua, list: impl Fn(&Units, u32) -> Vec<u32>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let units = units(lua);
    for kind in 1..=2 {
        let contracts = units.as_ref().map(|u| list(u, kind)).unwrap_or_default();
        t.set(kind, lua.create_sequence_from(contracts.into_iter().map(LuaContract))?)?;
    }
    Ok(t)
}

impl ApiModule for ContractsLib {
    fn name(&self) -> &'static str {
        "ContractsLib"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        crate::catalog::set_library_constants(lua, &t, "ContractsLib")?;
        t.set(
            "GetMaxActiveContracts",
            lua.create_function(|lua, _: mlua::MultiValue| {
                Ok(units(lua).map_or(0, |u| u.reward_property_int(MAX_ACTIVE_CONTRACTS, 0)))
            })?,
        )?;
        t.set(
            "GetActiveContracts",
            lua.create_function(|lua, _: mlua::MultiValue| per_type_lists(lua, Units::active_contracts))?,
        )?;
        t.set(
            "GetPeriodicContracts",
            lua.create_function(|lua, _: mlua::MultiValue| per_type_lists(lua, Units::periodic_contracts))?,
        )?;
        t.set(
            "IsAtContractBoard",
            lua.create_function(|lua, _: mlua::MultiValue| {
                Ok(units(lua).is_some_and(|u| u.at_station(STATION_CONTRACT_BOARD)))
            })?,
        )?;
        Ok(t)
    }
}
