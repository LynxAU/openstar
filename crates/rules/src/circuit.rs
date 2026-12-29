//! Circuit board crafting: what a craft's stats use of its budget and how likely that is to fail
//! (`spec/rules/tradeskills.md` §5.4).
//!
//! The output item's `ItemStat.tbl` row gives up to five sockets. Type 1 holds a property of its own, type 4 one the player
//! picks from the crafting group the server drew. Each socket takes its `ItemBudget.tbl` share of the item's budget,
//! more or less by its charge, and counts for more against the budget when its property is not of the socket's group.
//! Past the budget the craft may fail, and past the cap it cannot be made.

use crate::Formulas;

/// The five sockets of a circuit board (`ItemStat.tbl`).
pub const SOCKETS: usize = 5;
/// `ItemStat.itemStatTypeEnum`: a property of the item's own, and one the player picks (`CodeEnumItemStatType`).
pub const SOCKET_PROPERTY: u32 = 1;
pub const SOCKET_GROUP: u32 = 4;

const CHARGE: u32 = 1229;
const FAILURE: u32 = 1246;
const CORE_QUALITY: u32 = 1247;
const UNIVERSAL_GRACE: u32 = 1253;
const FEE: u32 = 1257;
const SIGNATURE: u32 = 1316;
const UNIVERSAL: u32 = 1324;
/// The crafting group whose bit takes any property (`FUN_14059c210`).
const ANY_GROUP: u32 = 0x40;

/// The profession's talent bonuses a circuit board reads (`FUN_1405a3e60`), by their slot.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CircuitBonuses {
    /// 1: percent off the chance to fail.
    pub fail_chance: f32,
    /// 2: percent on the cap.
    pub fail_cap: f32,
    /// 3: steps on the charge cap.
    pub charge_cap: u32,
    /// 8: percent off the mismatch penalty.
    pub mismatch: f32,
    /// 9: how often the charge step is halved.
    pub charge_step: u32,
    /// 21: how often the assault and support slider's step is halved.
    pub split_step: u32,
}

/// What the player and the server may set (`tSettings`), and how the chance to fail is worked out.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CircuitSettings {
    pub charge_increment: u32,
    pub charge_cap: u32,
    pub charge_max_delta: u32,
    pub split_cap: f32,
    pub split_increment: f32,
    pub split_max_delta: u32,
    pub mismatch_penalty: f32,
    /// How much of the chance to fail the talents take away.
    pub fail_chance_buff: f32,
    /// How much the account's perks take off the chance and the cap (`FUN_1405e6480`).
    pub overcharge_bonus: f32,
    /// The cap on the chance to fail, before and after the talents.
    pub unbuffed_fail_cap: f32,
    pub fail_cap: f32,
    /// A schematic made at a Master Craftsman's.
    pub universal: bool,
}

/// One socket of the craft.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Socket {
    /// `ItemStat.itemStatTypeEnum`, 0 for no socket.
    pub kind: u32,
    /// `ItemBudget.budget00..04`.
    pub weight: f32,
    /// The property in it, the item's own or the picked one.
    pub property: Option<u32>,
    /// The picked property's `itemCraftingGroupFlagBitMask`.
    pub property_groups: u32,
    /// The group the server drew, a bit of `CodeEnumItemCraftingGroupFlag`; 0 for none.
    pub group: u32,
    /// The charge, in steps.
    pub charge_delta: i32,
}

/// What a socket makes of its budget (`arStats`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SocketResult {
    /// Its share of the item's budget.
    pub budget: f32,
    /// What its property gets, by the charge.
    pub used: f32,
    /// What that counts for against the budget.
    pub crafting: f32,
}

/// What the craft comes to (`tResult`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CircuitResult {
    pub sockets: [SocketResult; SOCKETS],
    pub budget: f32,
    pub crafted_budget: f32,
    /// The chance to fail before and after the talents.
    pub unbuffed_fail_chance: f32,
    pub fail_chance: f32,
}

/// `FUN_1405a3e60`, and for a schematic made at a Master Craftsman's `FUN_140591490`, which has the talents in
/// `GameFormula` 1324 instead. `support_power` is the output's `supportPowerPercentage`; `signature` and `perks` the
/// account's entitlement 22 and count of 39.
///
/// **PROVISIONAL**: the slider moves only for a split between, not at, all assault and all support (the function behind it,
/// `FUN_1405917b0`, was not read: `spec/rules/tradeskills.md` calls -0.5 adjustable, and armour has -1).
pub fn settings(
    f: &Formulas,
    bonuses: CircuitBonuses,
    universal: bool,
    support_power: f32,
    signature: bool,
    perks: u32,
) -> CircuitSettings {
    let b = if universal {
        CircuitBonuses {
            charge_step: f.int(UNIVERSAL, 0, 2),
            fail_chance: f.int(UNIVERSAL, 1, 75) as f32,
            split_step: f.int(UNIVERSAL, 2, 3),
            charge_cap: f.int(UNIVERSAL, 3, 4),
            ..CircuitBonuses::default()
        }
    } else {
        bonuses
    };
    let charge_increment = f.int(CHARGE, 0, 32).checked_shr(b.charge_step).unwrap_or(0).max(1);
    let charge_cap = (f.int(CHARGE, 1, 128) + f.int(CHARGE, 2, 32) * b.charge_cap).min(f.int(CHARGE, 3, 512));
    let mut s = CircuitSettings {
        charge_increment,
        charge_cap,
        charge_max_delta: charge_cap / charge_increment,
        mismatch_penalty: (f.float(FAILURE, 0, 0.25) - b.mismatch * 0.01).max(f.float(FAILURE, 3, 0.05)),
        fail_chance_buff: b.fail_chance * 0.01,
        universal,
        ..CircuitSettings::default()
    };
    let split = support_power.abs();
    if split > 0.0 && split < 1.0 {
        s.split_cap = split;
        s.split_max_delta = 1 << b.split_step.min(31);
        s.split_increment = 2.0 * split / s.split_max_delta as f32;
    }
    if !universal {
        let signature = if signature { f.float(SIGNATURE, 0, 0.15) } else { 0.0 };
        s.overcharge_bonus = (perks as f32 * 0.01 + signature).clamp(0.0, 1.0);
        let cap = (f.float(FAILURE, 1, 0.3) + b.fail_cap * 0.01).min(f.float(FAILURE, 2, 0.8));
        s.unbuffed_fail_cap = cap * (1.0 - s.overcharge_bonus);
        s.fail_cap = s.unbuffed_fail_cap * (1.0 - s.fail_chance_buff);
    }
    s
}

/// `FUN_140591e40`: how much more of its budget a socket gets for a charge of `delta` steps.
pub fn charge_factor(f: &Formulas, s: &CircuitSettings, delta: i32) -> f32 {
    let cap = f64::from(s.charge_cap);
    let charge = (f64::from(delta) * f64::from(s.charge_increment)).clamp(-cap, cap) as f32;
    let whole = f.int(CHARGE, 1, 128) as f32 * f.float(CHARGE, 0, 4.0);
    (1.0 + charge / whole).max(1.0 / whole)
}

impl Socket {
    /// Whether the picked property is not of the socket's group (`FUN_140591cd0`).
    pub fn mismatched(&self) -> bool {
        self.kind == SOCKET_GROUP
            && self.property.is_some()
            && self.group != 0
            && self.group & ANY_GROUP == 0
            && self.property_groups & self.group == 0
    }
}

/// `FUN_140592020` and `FUN_140592140`: what the sockets come to for an item of `power` budget points, with a power core of
/// `core_quality`. Without a core the craft is sure to fail, but at a Master Craftsman's, which takes none (checked against
/// the real client on 2026-12-29).
///
/// **PROVISIONAL**: that the item's budget is the sum of the sockets' shares (`FUN_1405918a0` was not read; the shares of
/// the crafted items add up to 1).
pub fn craft(
    f: &Formulas,
    s: &CircuitSettings,
    sockets: &[Socket; SOCKETS],
    power: f32,
    core_quality: Option<u32>,
) -> CircuitResult {
    let mut out = CircuitResult::default();
    for (socket, r) in sockets.iter().zip(&mut out.sockets).filter(|(s, _)| s.kind != 0) {
        r.budget = socket.weight * power;
        if socket.property.is_some() {
            r.used = r.budget * charge_factor(f, s, socket.charge_delta);
            r.crafting = r.used * if socket.mismatched() { 1.0 + s.mismatch_penalty } else { 1.0 };
        }
        out.budget += r.budget;
        out.crafted_budget += r.crafting;
    }
    if core_quality.is_none() && !s.universal {
        (out.unbuffed_fail_chance, out.fail_chance) = (1.0, 1.0);
        return out;
    }
    let over = out.crafted_budget / out.budget;
    let free = out.crafted_budget <= out.budget || (s.universal && over < f.float(UNIVERSAL_GRACE, 0, 1.1));
    if !free {
        let first = f.int(CORE_QUALITY, 0, 3);
        let steps = (core_quality.unwrap_or(0) + 1).saturating_sub(first) as f32;
        let core = 1.0 - f.float(CORE_QUALITY, 0, 0.05) * steps;
        let chance = (over - 1.0) * f.float(FAILURE, 4, 5.0) * core * (1.0 - s.overcharge_bonus);
        out.unbuffed_fail_chance = chance.clamp(0.0, 1.0);
        out.fail_chance = (out.unbuffed_fail_chance * (1.0 - s.fail_chance_buff)).clamp(0.0, 1.0);
    }
    out
}

/// The copper a craft costs (`FUN_1405a0660`): a part of what the crafted item sells for at a vendor, times the talents'.
pub fn fee(f: &Formulas, buy_price: u64, factor: f32) -> i64 {
    (buy_price as f32 * f.float(FEE, 0, 0.125) * factor) as i64
}

/// A chance as the UI shows it: whole percent, truncated (`0x1405a14b0`).
pub fn percent(chance: f32) -> i32 {
    (chance * 100.0) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> [Socket; SOCKETS] {
        let mut s = [Socket::default(); SOCKETS];
        s[0] = Socket {
            kind: SOCKET_GROUP,
            weight: 1.0,
            property: Some(4),
            property_groups: 0b010,
            group: 0b010,
            charge_delta: 0,
        };
        s
    }

    /// The defaults are the rows of build 16042.
    fn normal(f: &Formulas) -> CircuitSettings {
        settings(f, CircuitBonuses::default(), false, -0.5, false, 0)
    }

    #[test]
    fn a_step_of_charge_past_the_budget_risks_29_percent_with_a_green_core() {
        // The worked example of the spec: 1 + 32 / 512 of the budget, a core of quality 3.
        let f = Formulas::from_rows([]);
        let s = normal(&f);
        let mut b = board();
        assert_eq!(craft(&f, &s, &b, 40.0, Some(3)).fail_chance, 0.0);
        assert_eq!(craft(&f, &s, &b, 40.0, None).fail_chance, 1.0, "no core");
        b[0].charge_delta = 1;
        let r = craft(&f, &s, &b, 40.0, Some(3));
        assert_eq!((r.budget, r.crafted_budget, percent(r.fail_chance)), (40.0, 42.5, 29));
        assert!(r.fail_chance <= s.fail_cap);
        b[0].charge_delta = 2;
        let r = craft(&f, &s, &b, 40.0, Some(3));
        assert_eq!(percent(r.fail_chance), 59);
        assert!(r.fail_chance > s.fail_cap);
    }

    #[test]
    fn a_property_of_another_group_costs_a_quarter_more() {
        let f = Formulas::from_rows([]);
        let s = normal(&f);
        let mut b = board();
        b[0].group = 0b100;
        let r = craft(&f, &s, &b, 40.0, Some(2));
        assert_eq!((r.sockets[0].used, r.sockets[0].crafting), (40.0, 50.0));
        // The group for any property, and a talent of 10 percent.
        b[0].group = ANY_GROUP;
        assert_eq!(craft(&f, &s, &b, 40.0, Some(2)).crafted_budget, 40.0);
        let bonuses = CircuitBonuses { mismatch: 10.0, ..Default::default() };
        assert!((settings(&f, bonuses, false, 0.0, false, 0).mismatch_penalty - 0.15).abs() < 1e-6);
    }

    #[test]
    fn the_talents_refine_the_sliders() {
        let f = Formulas::from_rows([]);
        let s = normal(&f);
        assert_eq!((s.charge_increment, s.charge_cap, s.charge_max_delta), (32, 128, 4));
        assert_eq!((s.split_cap, s.split_max_delta, s.split_increment), (0.5, 1, 1.0));
        let bonuses = CircuitBonuses { charge_step: 1, charge_cap: 2, split_step: 2, fail_cap: 12.5, fail_chance: 5.0, ..Default::default() };
        let s = settings(&f, bonuses, false, -1.0, true, 5);
        assert_eq!((s.charge_increment, s.charge_cap, s.charge_max_delta), (16, 192, 12));
        assert_eq!(s.split_max_delta, 0, "armour is all assault");
        assert!((s.overcharge_bonus - 0.2).abs() < 1e-6);
        assert!((s.unbuffed_fail_cap - 0.34).abs() < 1e-6);
        assert!((s.fail_cap - 0.323).abs() < 1e-6);
        // Past the cap a charge does no more, and a socket keeps a sliver of its budget.
        assert_eq!(charge_factor(&f, &s, 100), 1.0 + 192.0 / 512.0);
        assert_eq!(charge_factor(&f, &s, -12), 1.0 - 192.0 / 512.0);
    }

    #[test]
    fn a_master_craftsmans_board_has_a_tenth_to_spare_and_no_risk() {
        let f = Formulas::from_rows([]);
        let s = settings(&f, CircuitBonuses { fail_cap: 50.0, ..Default::default() }, true, -0.5, true, 10);
        assert_eq!((s.charge_increment, s.charge_cap, s.charge_max_delta, s.split_max_delta), (8, 256, 32, 8));
        assert_eq!((s.fail_cap, s.overcharge_bonus, s.fail_chance_buff), (0.0, 0.0, 0.75));
        let mut b = board();
        b[0].charge_delta = 6;
        assert_eq!(craft(&f, &s, &b, 40.0, None).fail_chance, 0.0, "48 / 512 over");
        b[0].charge_delta = 7;
        assert!(craft(&f, &s, &b, 40.0, None).fail_chance > 0.0);
    }

    #[test]
    fn the_fee_is_an_eighth_of_the_price() {
        let f = Formulas::from_rows([]);
        assert_eq!((fee(&f, 1001, 1.0), fee(&f, 1000, 0.5)), (125, 62));
    }
}
