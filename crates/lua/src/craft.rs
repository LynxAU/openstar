//! The requests of `CraftingLib`, the circuit board's sums and the talents' bonuses (`spec/rules/tradeskills.md` §3.3, §5).
//!
//! **The bonuses.** 0x084C ProfessionModifiers replaces them all. An entry counts for a question when each of its filters
//! is 0 or what was asked; what counts is added, multiplied or replaces an id by its slot ([`Units::craft_bonus`],
//! [`Units::craft_factor`], [`Units::craft_replacement`]).
//!
//! **A craft** starts with `CraftItem(schematic[, itemCatalyst][, nCount])` ([`craft_item`]) in one of three ways:
//! - an auto-craft schematic (`flags` 0x8) or one of Runecrafting is a cast of the crafting spell (`GameFormula` 417) with
//!   0x0852, and is the current craft at once;
//! - a coordinate profession (`Tradeskill.flags` 0x8) sends 0x0851 with its catalyst;
//! - any other sends 0x0852 without a cast.
//!
//! The server answers the last two with 0x0854, the current craft. `AddAdditive` ([`add_additive`], 0x084A) moves the
//! marker of a coordinate craft, and `CompleteCraft` ([`complete_craft`]) casts the spell with 0x0850, or 0x084F and the
//! choices for a circuit board. 0x0853 ends it ([`crate::tradeskill`]). A crafting cast that stops early
//! (0x07F9, 0x07FA) ends it too, with `CraftingInterrupted` ([`Units::craft_cast_stopped`]), and the resume prompt's Abandon
//! button sends 0x084D ([`Units::abandon_craft`]).
//!
//! **PROVISIONAL**, where the functions were not read past what the spec says of them:
//! - `FUN_1405a1970`: that a craft needs the profession unless its schematic is a one-use one of tier 0, and that a refusal
//!   says nothing but `CraftingInterrupted`;
//! - `FUN_14059b7c0`: that an additive too dear, of too high a tier or with a catalyst that does not fit is dropped in
//!   silence;
//! - the material type a cost bonus asks for is the row's own material's, not its replacement's;
//! - a crafting cast refused by the server (0x07FC) is taken as one that stopped early.
//!
//! What the circuit board's sums leave open is told at [`openstar_rules::circuit`] and [`Circuit`].

use mlua::{Lua, MultiValue, Table, Value};
use openstar_rules::circuit::{
    self, CircuitBonuses, CircuitResult, CircuitSettings, Socket, SOCKETS, SOCKET_GROUP, SOCKET_PROPERTY,
};
use openstar_rules::item::budget_points;
use openstar_wire::{
    CraftingAbandon, CraftingAdditive, CraftingComplete, CraftingCompleteCircuit, CraftingCraftItem,
    CraftingCraftItemCatalyst,
};

use crate::action_bar::ActionBarSettings;
use crate::crafting::{
    craft_at_once_max, schematic_arg, station_for, to_u32, TRADESKILL_CIRCUIT, TRADESKILL_COORDINATE,
    TRADESKILL_RUNECRAFTING,
};
use crate::item::{ItemData, ItemDef};
use crate::money::Money;
use crate::tradeskill::{CurrentCraft, SchematicRow, TradeskillDef, SCHEMATIC_AUTO_CRAFT, SCHEMATIC_ONE_USE};
use crate::unit::{units, ClientRequest, Units};

/// `GameFormula` 417 `dataint0`: the spell every craft is cast with.
const CRAFTING_SPELL: (u32, u32) = (417, 70386);
/// `GameFormula` 1257 `datafloat01`: what part of its output's price a rune costs.
const FEE_FORMULA: u32 = 1257;
/// The generic error of one additive too many (`Craft_TooManyAdditives`).
const ERROR_TOO_MANY_ADDITIVES: u32 = 0x55;
/// `Tradeskill.flags` 0x1.
const TRADESKILL_HOBBY: u32 = 1;
/// Credits.
const CREDITS: i32 = 1;
/// The catalysts for a whole craft and for one additive, by `tradeskillCatalystEnum`.
const GLOBAL_CATALYSTS: [u32; 5] = [11, 12, 13, 15, 16];
const TRIAL_CATALYSTS: [u32; 10] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 14];
/// How many additives a trial catalyst can be used with.
const MAX_TRIALS: u32 = 5;
/// The inventory alone, which is where catalysts are taken from.
const HELD: u32 = 2;
/// The account's entitlements that make overcharging safer: the signature player's, and the loyalty reward's steps.
const ENTITLEMENT_SIGNATURE: u32 = 22;
const ENTITLEMENT_OVERCHARGE: u32 = 39;

/// The slots of the bonuses read here (`TradeskillBonus.tradeskillBonusEnum`).
pub(crate) mod bonus {
    pub const FAIL_CHANCE: u32 = 1;
    pub const FAIL_CAP: u32 = 2;
    pub const CHARGE_CAP: u32 = 3;
    pub const MATERIAL_COST: u32 = 6;
    pub const MATERIAL_ITEM: u32 = 7;
    pub const MISMATCH: u32 = 8;
    pub const CHARGE_STEP: u32 = 9;
    pub const OUTPUT_COUNT: u32 = 10;
    pub const ADDITIVE_COST: u32 = 14;
    pub const TARGET_RADIUS: u32 = 17;
    pub const DISCOVERY_WIDTH: u32 = 20;
    pub const SPLIT_STEP: u32 = 21;
    pub const CIRCUIT_FEE: u32 = 22;
    pub const MAX_ADDITIVES: u32 = 26;
    pub const HOBBY_TIER: u32 = 27;
}

/// The axis an additive's vector mostly follows, for the bonuses by direction (`FUN_1405e6230`): 0 for none, then +X, +Y,
/// -X and -Y.
fn axis((x, y): (f32, f32)) -> u32 {
    match () {
        _ if x == 0.0 && y == 0.0 => 0,
        _ if x.abs() >= y.abs() => if x > 0.0 { 1 } else { 3 },
        _ => if y > 0.0 { 2 } else { 4 },
    }
}

impl Units {
    fn matching_bonuses(&self, slot: u32, asked: [u32; 3]) -> Vec<openstar_wire::TradeskillBonusEntry> {
        let fits = |e: &openstar_wire::TradeskillBonusEntry| {
            let filters = [e.filter1, e.filter2, e.filter3];
            e.slot == slot && filters.iter().zip(asked).all(|(&f, a)| f == 0 || f == a)
        };
        self.professions.borrow().bonuses.iter().filter(|e| fits(e)).cloned().collect()
    }

    /// The sum of the bonuses in an additive slot (`FUN_1405e6140`, `FUN_1405e6300`), 0 without one.
    pub(crate) fn craft_bonus(&self, slot: u32, asked: [u32; 3]) -> f32 {
        self.matching_bonuses(slot, asked).iter().map(|e| e.value).sum()
    }

    /// The product of the bonuses in a multiplicative slot, 1 without one.
    pub(crate) fn craft_factor(&self, slot: u32, asked: [u32; 3]) -> f32 {
        self.matching_bonuses(slot, asked).iter().map(|e| e.value).product()
    }

    /// The id a replacing slot gives (`FUN_14079e710`), 0 without one.
    fn craft_replacement(&self, slot: u32, asked: [u32; 3]) -> u32 {
        self.matching_bonuses(slot, asked).last().map_or(0, |e| e.int_value)
    }

    /// What the bonuses for `row`'s output are asked with: its tradeskill and its output's `item2TypeId`.
    pub(crate) fn output_key(&self, items: &ItemData, row: &SchematicRow) -> [u32; 3] {
        [row.tradeskill, items.items.get(&row.output).map_or(0, |i| i.item_type), 0]
    }

    /// What a craft of `row` takes, as (item, count), with the talents' replacements and savings (`FUN_1405e5b90`): a
    /// material that comes to nothing is left out.
    pub(crate) fn schematic_materials(&self, items: &ItemData, row: &SchematicRow) -> Vec<(u32, u32)> {
        let [tradeskill, output, _] = self.output_key(items, row);
        let taken = row.materials.iter().zip(&row.costs).filter(|&(&item, &cost)| item != 0 && cost != 0);
        taken
            .filter_map(|(&item, &cost)| {
                let kind = items.items.get(&item)?.item_type;
                let saved = self.craft_bonus(bonus::MATERIAL_COST, [tradeskill, output, kind]) as u32;
                let replaced = self.craft_replacement(bonus::MATERIAL_ITEM, [tradeskill, output, item]);
                let used = if replaced != 0 { replaced } else { item };
                Some((used, cost.saturating_sub(saved))).filter(|&(item, cost)| cost != 0 && items.items.contains_key(&item))
            })
            .collect()
    }

    /// How many additives a craft of `row` takes (`FUN_14059e9a0`): the first of the schematic's, its tier's and the
    /// tradeskill's number that is not 0, for a tier within the entry, and the talents'.
    pub(crate) fn max_additives(&self, items: &ItemData, row: &SchematicRow, def: &TradeskillDef) -> u32 {
        let base = def.tier(row.tier).map_or(0, |tier| {
            [row.max_additives, tier.max_additives, def.max_additives].into_iter().find(|&n| n != 0).unwrap_or(0)
        });
        base + self.craft_bonus(bonus::MAX_ADDITIVES, self.output_key(items, row)) as u32
    }

    /// The highest tier of additive a craft of `row` takes: the schematic's, or for a hobby 1 and the talents'.
    pub(crate) fn additive_tier(&self, row: &SchematicRow, def: &TradeskillDef) -> u32 {
        if def.flags & TRADESKILL_HOBBY != 0 {
            1 + self.craft_bonus(bonus::HOBBY_TIER, [0; 3]) as u32
        } else {
            row.tier
        }
    }

    /// The radius a schematic's target has in the current craft (`FUN_14059e9a0`).
    pub(crate) fn target_radius(&self, items: &ItemData, row: &SchematicRow) -> f32 {
        let talents = self.craft_factor(bonus::TARGET_RADIUS, self.output_key(items, row));
        row.radius * talents * self.current_craft().radius_multiplier
    }

    fn crafting_spell(&self) -> u32 {
        self.formulas().int(CRAFTING_SPELL.0, 0, CRAFTING_SPELL.1)
    }

    /// The local check and cast of the crafting spell (`FUN_140399630`, `FUN_140399780`): the cast's id, `None` when the
    /// player cannot cast it, which says so itself.
    fn cast_crafting(&self, settings: ActionBarSettings) -> Option<u32> {
        let spell = self.crafting_spell();
        self.may_cast(spell, settings)?;
        let id = self.next_client_cast();
        self.begin_own_cast(id, spell, 0);
        Some(id)
    }

    /// A cast of the player's stopped early: one of the crafting spell ends the current craft with `CraftingInterrupted`.
    pub(crate) fn craft_cast_stopped(&self, spell4_id: u32) {
        if spell4_id == self.crafting_spell() {
            self.professions.borrow_mut().craft = CurrentCraft::default();
            self.fire("CraftingInterrupted", Vec::new());
        }
    }

    /// `FUN_14051ba60`: 0x084D for the current craft, which stays until the server ends it. Whether it was sent.
    pub(crate) fn abandon_craft(&self) -> bool {
        if !self.tradeskill_tables().schematics.contains_key(&self.current_craft().schematic) {
            return false;
        }
        self.push_request(ClientRequest::CraftingAbandon(CraftingAbandon {}));
        true
    }

    /// Whether catalyst item `id` fits a schematic (`FUN_1405be550`): of its tier and tradeskill (or of none), with one of
    /// the effects `kinds`.
    fn catalyst_fits(&self, items: &ItemData, id: u32, row: &SchematicRow, kinds: &[u32]) -> bool {
        let catalyst = items.items.get(&id).and_then(|i| self.tradeskill_tables().catalysts.get(&i.tradeskill_catalyst));
        catalyst.is_some_and(|c| {
            c.tier == row.tier
                && (c.tradeskill == 0 || c.tradeskill == row.tradeskill)
                && c.kinds.iter().any(|k| kinds.contains(k))
        })
    }

    /// `FUN_1405a1970` (module docs): whether the craft was asked for.
    fn craft_item(
        &self,
        items: &ItemData,
        id: u32,
        catalyst: Option<u32>,
        count: u32,
        settings: ActionBarSettings,
    ) -> bool {
        if self.current_craft().schematic != 0 || id == 0 {
            return false;
        }
        let tables = self.tradeskill_tables();
        let Some(row) = tables.schematics.get(&id).copied() else { return false };
        let Some(station_unit_id) = self.station_unit(station_for(&row)) else { return false };
        if !items.items.contains_key(&row.output) {
            return false;
        }
        let profession = self.profession(row.tradeskill);
        let one_use = row.flags & SCHEMATIC_ONE_USE != 0;
        if !(one_use && row.tier == 0) && !profession.as_ref().is_some_and(|p| row.tier <= p.tier) {
            return false;
        }
        // A one-use schematic is the first of its own materials.
        if !one_use && !profession.as_ref().is_some_and(|p| p.known.contains(&id)) {
            return false;
        }
        let root = if row.parent != 0 { row.parent } else { id };
        if count > craft_at_once_max(self, profession.as_ref(), root) {
            return false;
        }
        let owned = |&(item, cost): &(u32, u32)| {
            u64::from(self.crafting_material_count(item)) >= u64::from(cost) * u64::from(count)
        };
        if !self.schematic_materials(items, &row).iter().all(owned) {
            return false;
        }
        if row.flags & SCHEMATIC_AUTO_CRAFT != 0 || row.tradeskill == TRADESKILL_RUNECRAFTING {
            self.disembark();
            let Some(cast_token) = self.cast_crafting(settings) else { return false };
            self.professions.borrow_mut().craft = CurrentCraft { schematic: id, count, ..CurrentCraft::default() };
            let m = CraftingCraftItem { cast_token, station_unit_id, schematic_id: id, count };
            self.push_request(ClientRequest::CraftingCraftItem(m));
            return true;
        }
        let coordinate = tables.tradeskills.get(&row.tradeskill).is_some_and(|t| t.flags & TRADESKILL_COORDINATE != 0);
        if !coordinate {
            let m = CraftingCraftItem { cast_token: 0, station_unit_id, schematic_id: id, count };
            self.push_request(ClientRequest::CraftingCraftItem(m));
            return true;
        }
        if let Some(c) = catalyst {
            if !self.catalyst_fits(items, c, &row, &GLOBAL_CATALYSTS) || self.item_count(HELD, c) < count {
                return false;
            }
        }
        self.push_request(ClientRequest::CraftingCraftItemCatalyst(CraftingCraftItemCatalyst {
            cast_token: 0,
            station_unit_id,
            schematic_id: id,
            count,
            catalyst_item_id: catalyst.unwrap_or(0),
        }));
        true
    }

    /// `FUN_14059b7c0` (module docs): asks for additive item `id` in the current craft, with an optional catalyst for it.
    fn add_additive(&self, items: &ItemData, id: u32, catalyst: Option<u32>) {
        let tables = self.tradeskill_tables();
        let Some(item) = items.items.get(&id) else { return };
        let Some(additive) = tables.additives.get(&item.tradeskill_additive) else { return };
        let craft = self.current_craft();
        let Some(row) = tables.schematics.get(&craft.schematic) else { return };
        let Some(def) = tables.tradeskills.get(&row.tradeskill).filter(|t| t.flags & TRADESKILL_COORDINATE != 0) else {
            return;
        };
        let Some(station_unit_id) = self.station_unit(station_for(row)) else { return };
        if additive.tradeskill != row.tradeskill {
            return;
        }
        if craft.additive_count >= self.max_additives(items, row, def) {
            return self.generic_error(ERROR_TOO_MANY_ADDITIVES);
        }
        let factor = self.craft_factor(bonus::ADDITIVE_COST, [row.tradeskill, 0, axis(additive.vector)]);
        let price = (buy_price(self, item) as f32 * factor) as u64;
        if self.wallet().currency(CREDITS) < price || additive.tier > self.additive_tier(row, def) {
            return;
        }
        let fits = |c: u32| craft.additive_count + 1 < MAX_TRIALS && self.catalyst_fits(items, c, row, &TRIAL_CATALYSTS);
        if !catalyst.is_none_or(fits) {
            return;
        }
        self.push_request(ClientRequest::CraftingAdditive(CraftingAdditive {
            station_unit_id,
            additive_item_id: id,
            catalyst_item_id: catalyst.unwrap_or(0),
        }));
    }

    /// `FUN_14059bb60`: finishes the current craft, a circuit board's (`FUN_1405a1ee0`) with the choices `made`. Whether it
    /// was asked for.
    fn complete_craft(&self, made: &Choices, settings: ActionBarSettings) -> bool {
        let tables = self.tradeskill_tables();
        let schematic_id = self.current_craft().schematic;
        let Some(row) = tables.schematics.get(&schematic_id) else { return false };
        let Some(def) = tables.tradeskills.get(&row.tradeskill) else { return false };
        if def.flags & (TRADESKILL_CIRCUIT | TRADESKILL_COORDINATE) == 0 {
            return false;
        }
        let Some(station_unit_id) = self.station_unit(station_for(row)) else { return false };
        let Some(cast_token) = self.cast_crafting(settings) else { return false };
        self.push_request(if def.flags & TRADESKILL_CIRCUIT != 0 {
            ClientRequest::CraftingCompleteCircuit(CraftingCompleteCircuit {
                cast_token,
                station_unit_id,
                schematic_id,
                packed_socket_properties: made.packed_properties(),
                power_core_item_id: made.core.unwrap_or(0),
                ap_sp_split_delta: made.split_delta,
                charge_deltas: made.charge_deltas.iter().map(|&d| d as u32).collect(),
            })
        } else {
            ClientRequest::CraftingComplete(CraftingComplete { cast_token, station_unit_id, schematic_id })
        });
        true
    }
}

/// What one of `item` costs in the levels block's first price (`+0x30`, `FUN_14040d160`).
fn buy_price(u: &Units, item: &ItemDef) -> u64 {
    item.buy_prices(u.formulas())[0].amount.max(0) as u64
}

/// The player's choices for a circuit board (`FUN_14059d660` over `tSocketInfo`): all 0 and none without a table.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Choices {
    /// Whether there was a table: then it says what is in the sockets, not the server.
    given: bool,
    /// `nApSpSplitDelta`.
    split_delta: i32,
    /// `itemPowerCore`'s `Item2` id.
    pub(crate) core: Option<u32>,
    /// `arStats[i].nChargeDelta`.
    charge_deltas: [i32; SOCKETS],
    /// `arStats[i].eProperty`.
    properties: [Option<u32>; SOCKETS],
}

impl Choices {
    pub(crate) fn read(lua: &Lua, v: Option<&Value>) -> mlua::Result<Choices> {
        let Some(Value::Table(t)) = v else { return Ok(Choices::default()) };
        let int = |v: Value| to_u32(&v) as i32;
        let mut out = Choices { given: true, split_delta: int(t.get("nApSpSplitDelta")?), ..Choices::default() };
        out.core = crate::item::data_id(lua, &t.get::<Value>("itemPowerCore")?);
        let Value::Table(stats) = t.get::<Value>("arStats")? else { return Ok(out) };
        for i in 0..SOCKETS {
            if let Value::Table(s) = stats.get::<Value>(i + 1)? {
                out.charge_deltas[i] = int(s.get("nChargeDelta")?);
                out.properties[i] = match s.get::<Value>("eProperty")? {
                    Value::Nil => None,
                    v => Some(to_u32(&v)),
                };
            }
        }
        Ok(out)
    }

    /// 0x084F's properties: a byte for each socket, the property and one, 0 for none, and byte 7 is 1.
    fn packed_properties(&self) -> u64 {
        let bytes = self.properties.iter().map(|p| p.map_or(0, |p| u64::from(p.wrapping_add(1) & 0xff)));
        bytes.enumerate().fold(1 << 56, |all, (i, b)| all | b << (8 * i))
    }
}

/// A circuit board: its schematic's output, the choices and what they come to.
///
/// Checked against the real client on 2026-12-29 with boards of one and two sockets: the output is made at the power core's
/// `powerLevel`, its own without one, and its price at that level gives the fee; choices that leave a socket without a
/// property that may be in it come to nothing at all, with no fee and no preview; a craft is valid when no charge and no
/// split is past its limit (a split goes from 0 up) and the chance to fail is not above the cap. **PROVISIONAL**: the same
/// for a Master Craftsman's, which was not seen.
pub(crate) struct Circuit {
    settings: CircuitSettings,
    result: CircuitResult,
    sockets: [Socket; SOCKETS],
    valid: bool,
    /// Whether every socket has a property, or the server says what is in them.
    pub(crate) complete: bool,
    /// The fee in copper; `None` at a Master Craftsman's, which has none.
    fee: Option<i64>,
}

/// The output's budget points at `level` (`FUN_14040f660` times its slot's modifier).
fn power(u: &Units, items: &ItemData, output: &ItemDef, level: u32) -> f32 {
    let slot = items.types.get(&output.item_type).map_or(0, |t| t.item_slot);
    budget_points(u.formulas(), level, false, false) * items.slot_weights.get(&slot).map_or(1.0, |w| w.armor)
}

/// Whether schematic `row` is made at a Master Craftsman's (`bIsUniversal`).
fn universal(row: &SchematicRow) -> bool {
    row.tier == 0 && row.flags & SCHEMATIC_ONE_USE != 0
}

/// The fee of a circuit board made at `level` (`FUN_14059f9c0`, `FUN_1405a0660`).
fn circuit_fee(u: &Units, items: &ItemData, row: &SchematicRow, output: &ItemDef, level: u32) -> Option<i64> {
    let factor = u.craft_factor(bonus::CIRCUIT_FEE, u.output_key(items, row));
    let made = ItemDef { power_level: level, ..output.clone() };
    (!universal(row)).then(|| circuit::fee(u.formulas(), buy_price(u, &made), factor))
}

impl Circuit {
    pub(crate) fn of(u: &Units, items: &ItemData, craft: &CurrentCraft, made: &Choices) -> Option<Circuit> {
        let row = u.tradeskill_tables().schematics.get(&craft.schematic)?;
        let output = items.items.get(&row.output)?;
        let core = made.core.and_then(|c| items.items.get(&c));
        let level = core.map_or(output.power_level, |c| c.power_level);
        let key = u.output_key(items, row);
        let bonuses = CircuitBonuses {
            fail_chance: u.craft_bonus(bonus::FAIL_CHANCE, key),
            fail_cap: u.craft_bonus(bonus::FAIL_CAP, key),
            charge_cap: u.craft_bonus(bonus::CHARGE_CAP, key) as u32,
            mismatch: u.craft_bonus(bonus::MISMATCH, key),
            charge_step: u.craft_bonus(bonus::CHARGE_STEP, key) as u32,
            split_step: u.craft_bonus(bonus::SPLIT_STEP, key) as u32,
        };
        let f = u.formulas();
        let signature = u.entitlement_count(ENTITLEMENT_SIGNATURE) != 0;
        let perks = u.entitlement_count(ENTITLEMENT_OVERCHARGE);
        let settings = circuit::settings(f, bonuses, universal(row), output.support_power, signature, perks);
        let (kinds, data) = items.stats.get(&output.stat).copied().unwrap_or_default();
        let weights = items.budgets.get(&output.budget).copied().unwrap_or_default();
        let properties = &u.rune_tables().properties;
        let (mut valid, mut complete) = (true, true);
        let sockets: [Socket; SOCKETS] = std::array::from_fn(|i| {
            let mut s = Socket { kind: kinds[i], weight: weights[i], charge_delta: made.charge_deltas[i], ..Socket::default() };
            match s.kind {
                SOCKET_PROPERTY => s.property = Some(data[i]),
                SOCKET_GROUP => {
                    s.group = craft.socket_group(i);
                    s.property = if made.given { made.properties[i] } else { craft.socket_property(i) };
                    // `UnitProperty2.flags` 0x204: a property an item may have and a circuit board may take.
                    let row = properties.iter().find(|p| Some(p.id) == s.property && p.flags & 0x204 == 0x204);
                    s.property_groups = row.map_or(0, |p| p.group_mask);
                    let fits = row.is_some_and(|p| p.slot_flags == 0 || p.slot_flags & output.slot_flags != 0);
                    valid &= fits;
                    if made.given && !fits {
                        (s.property, complete) = (None, false);
                    }
                }
                _ => return s,
            }
            valid &= s.charge_delta.unsigned_abs() <= settings.charge_max_delta;
            s
        });
        valid &= (0..=settings.split_max_delta as i32).contains(&made.split_delta);
        if !complete {
            let result = CircuitResult { fail_chance: 1.0, unbuffed_fail_chance: 1.0, ..CircuitResult::default() };
            return Some(Circuit { settings, result, sockets, valid: false, complete, fee: None });
        }
        let result = circuit::craft(f, &settings, &sockets, power(u, items, output, level), core.map(|c| c.quality));
        valid &= result.fail_chance <= settings.fail_cap;
        let fee = circuit_fee(u, items, row, output, level);
        Some(Circuit { settings, result, sockets, valid, complete, fee })
    }

    /// `arStats`, `tSettings` and `tResult` of `GetCurrentCraft(tSocketInfo)` (`FUN_1405a0660`).
    pub(crate) fn fill(&self, lua: &Lua, items: &ItemData, t: &Table) -> mlua::Result<()> {
        let stats = lua.create_table()?;
        for (s, r) in self.sockets.iter().zip(&self.result.sockets).filter(|(s, _)| s.kind != 0) {
            let st = lua.create_table()?;
            st.set("eCraftingGroup", s.group)?;
            st.set("fBudget", r.budget)?;
            if let Some(property) = s.property {
                st.set("eProperty", property)?;
                st.set("nUsedBudget", r.used)?;
                st.set("nCraftingBudget", r.crafting)?;
                // The part it counts for, with the penalty of another group.
                let per_point = items.stat_properties.get(&property).map_or(0.0, |p| p.value_per_point);
                st.set("fValue", r.crafting * per_point)?;
            }
            stats.raw_push(st)?;
        }
        t.set("arStats", stats)?;
        let s = &self.settings;
        let settings = lua.create_table()?;
        settings.set("fApSpSplitCap", s.split_cap)?;
        settings.set("fApSpSplitIncrement", s.split_increment)?;
        settings.set("nApSpSplitMaxDelta", s.split_max_delta)?;
        settings.set("nChargeIncrement", s.charge_increment)?;
        settings.set("nChargeCap", s.charge_cap)?;
        settings.set("nChargeMaxDelta", s.charge_max_delta)?;
        settings.set("fMismatchPenalty", s.mismatch_penalty)?;
        t.set("tSettings", settings)?;
        let result = lua.create_table()?;
        result.set("nBudget", self.result.budget)?;
        result.set("fCraftedBudget", self.result.crafted_budget)?;
        for (key, chance) in [
            ("nFailCap", s.fail_cap),
            ("nUnbuffedFailCap", s.unbuffed_fail_cap),
            ("nFailChance", self.result.fail_chance),
            ("nUnbuffedFailChance", self.result.unbuffed_fail_chance),
            ("nFailChanceBuff", s.fail_chance_buff),
        ] {
            result.set(key, circuit::percent(chance))?;
        }
        result.set("bIsValidCraft", self.valid)?;
        result.set("monCraftingCost", self.fee.filter(|&fee| fee > 0).map(Money::credits))?;
        t.set("tResult", result)
    }
}

/// `FUN_14059f9c0`: a circuit board schematic's sockets, the best power core it takes and its fee with that one.
/// **PROVISIONAL**: the shares are the `ItemBudget` row's, and the highest fee is that of the best core.
pub(crate) fn circuit_info(lua: &Lua, u: &Units, items: &ItemData, t: &Table, row: &SchematicRow) -> mlua::Result<()> {
    let Some(output) = items.items.get(&row.output) else { return Ok(()) };
    let (kinds, data) = items.stats.get(&output.stat).copied().unwrap_or_default();
    let weights = items.budgets.get(&output.budget).copied().unwrap_or_default();
    let stats = lua.create_table()?;
    for i in (0..SOCKETS).filter(|&i| kinds[i] != 0) {
        let st = lua.create_table()?;
        st.set("eItemStatType", kinds[i])?;
        st.set("nRatio", weights[i])?;
        match kinds[i] {
            SOCKET_PROPERTY => st.set("eProperty", data[i])?,
            SOCKET_GROUP => {
                let groups = (0..7).map(|bit| 1u32 << bit).filter(|bit| data[i] & bit != 0);
                st.set("arCraftingGroups", lua.create_sequence_from(groups)?)?;
            }
            _ => {}
        }
        stats.raw_push(st)?;
    }
    t.set("arStats", stats)?;
    // The level the made item asks for (108 schematics checked against the real client on 2026-12-29).
    t.set("nPowerCoreMaximumLevel", output.required_level)?;
    let fee = circuit_fee(u, items, row, output, output.required_item_level);
    t.set("monMaxCraftingCost", fee.filter(|&fee| fee > 0).map(Money::credits))
}

/// What a rune of `row` costs to make (`FUN_14059ff20`, `FUN_1405a1790`), `None` when its output is no rune or costs
/// nothing. **PROVISIONAL**: the factor is `GameFormula` 1257's `datafloat01`, 1 (the spec of 0x0854 has `datafloat0`).
pub(crate) fn rune_fee(u: &Units, items: &ItemData, row: &SchematicRow, count: u32) -> Option<Money> {
    let output = items.items.get(&row.output).filter(|i| i.family == openstar_rules::item::FAMILY_RUNE)?;
    let fee = (buy_price(u, output) as f32 * u.formulas().float(FEE_FORMULA, 1, 1.0)) as i64 * i64::from(count);
    (fee > 0).then(|| Money::credits(fee))
}

fn settings_of(lua: &Lua) -> ActionBarSettings {
    ActionBarSettings::read(&crate::host::host(lua).cvars)
}

/// `CraftingLib.CraftItem(schematic, ...)` (`FUN_14059bb20`), no results: a coordinate profession takes a catalyst before
/// the count. `CraftingInterrupted` when the craft cannot start.
pub(crate) fn craft_item(lua: &Lua, args: MultiValue) -> mlua::Result<()> {
    let id = schematic_arg(lua, args.front())?;
    let Some(u) = units(lua) else { return Ok(()) };
    let tables = u.tradeskill_tables();
    let def = tables.schematics.get(&id).and_then(|s| tables.tradeskills.get(&s.tradeskill));
    let coordinate = def.is_some_and(|d| d.flags & TRADESKILL_COORDINATE != 0);
    let catalyst = args.get(1).filter(|_| coordinate).and_then(|v| crate::item::data_id(lua, v));
    let count = args.get(if coordinate { 2 } else { 1 }).map_or(1, to_u32).max(1);
    if !u.craft_item(&crate::item::data(lua), id, catalyst, count, settings_of(lua)) {
        u.fire("CraftingInterrupted", Vec::new());
    }
    Ok(())
}

/// `CraftingLib.AddAdditive(itemAdditive[, itemCatalyst])` (`FUN_14059b7c0`), no results.
pub(crate) fn add_additive(lua: &Lua, args: MultiValue) -> mlua::Result<()> {
    let item = |i: usize| args.get(i).and_then(|v| crate::item::data_id(lua, v));
    if let (Some(u), Some(additive)) = (units(lua), item(0)) {
        u.add_additive(&crate::item::data(lua), additive, item(1));
    }
    Ok(())
}

/// `CraftingLib.CompleteCraft([tSocketInfo])` (`FUN_14059bb60`): whether the request was sent.
pub(crate) fn complete_craft(lua: &Lua, args: MultiValue) -> mlua::Result<bool> {
    let made = Choices::read(lua, args.front())?;
    Ok(units(lua).is_some_and(|u| u.complete_craft(&made, settings_of(lua))))
}
