//! The periodic quest pools (`DAT_140c65930`, `spec/rules/quests.md` §1.3.4 and §1.3.5): which daily, weekly and
//! contract quests are offered this period, and the accept checks that read it (`FUN_140552550` bits 14 and 15).
//!
//! The roll is the client's (`FUN_1404895e0`): seeded by the stamp 0x035F and 0x0362 carry, so it needs nothing
//! else from the server. The sets of accepted and completed quests of each group are read off the quest log here
//! instead of being moved about on every state change; only the completed ones are remembered.
//!
//! **PROVISIONAL:** the quests of a group are rolled in `Quest2` ID order, taken to be its table order.

use std::collections::{BTreeMap, BTreeSet};

use openstar_wire::{ContractGoodQualityChanged, QuestPeriodicReset};

use crate::ui_event::EventArg;
use crate::unit::Units;

/// The reward property that limits the active contracts of a type (`FUN_14048a2b0`).
const CONTRACT_LIMIT_PROPERTY: u32 = 37;
/// `contractQualityEnum` 1: only the one 0x0252 names can be taken, and completing it leaves it available.
const QUALITY_GOOD: u32 = 1;
/// The qualities the contract board lists from their groups, in this order.
const LISTED_QUALITIES: [u32; 2] = [2, 3];
/// `contractQualityEnum` 4: one at a time, and it does not count against the type's limit.
const QUALITY_SINGLE: u32 = 4;
/// The contract types the client keeps a slot for.
const CONTRACT_TYPES: u32 = 3;
/// `Quest2.flags` 0x80000: a contract.
const QUEST_CONTRACT: u32 = 0x8_0000;

/// A `PeriodicQuestGroup.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PeriodicGroupRow {
    pub id: u32,
    /// `periodicQuestSetId`.
    pub set: u32,
    /// `periodicQuestsOffered`: how many of its quests are offered at once.
    pub offered: u32,
    /// `maxPeriodicQuestsAllowed`: how many may be accepted or completed together.
    pub max_allowed: u32,
    /// `weight`: its chance in its set.
    pub weight: u32,
    /// `contractTypeEnum`, 0 for none.
    pub contract_type: u32,
    /// `contractQualityEnum`, 0 for none.
    pub quality: u32,
}

/// A `PeriodicQuestSet.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PeriodicSetRow {
    /// `periodicQuestSetCategoryId`.
    pub category: u32,
    /// `periodicGroupsOffered`.
    pub offered: u32,
    /// `weight`: its chance in its category.
    pub weight: u32,
}

/// The periodic quest tables.
#[derive(Debug, Clone, Default)]
pub struct PeriodicData {
    /// `PeriodicQuestGroup.tbl` in table order.
    pub groups: Vec<PeriodicGroupRow>,
    /// `PeriodicQuestSet.tbl` by ID.
    pub sets: BTreeMap<u32, PeriodicSetRow>,
    /// `PeriodicQuestSetCategory.tbl`'s `periodicSetsOffered` by ID.
    pub categories: BTreeMap<u32, u32>,
}

impl PeriodicData {
    /// The groups whose set and category exist, in table order.
    fn offerable(&self) -> impl Iterator<Item = &PeriodicGroupRow> {
        self.groups
            .iter()
            .filter(|g| self.sets.get(&g.set).is_some_and(|s| self.categories.contains_key(&s.category)))
    }

    fn group(&self, id: u32) -> Option<&PeriodicGroupRow> {
        self.offerable().find(|g| g.id == id)
    }
}

/// The pools of the current period.
#[derive(Debug, Clone, Default)]
pub struct PeriodicPools {
    /// `DAT_140c65938`: the period's stamp, the roll's seed.
    pub stamp: u64,
    /// The rolled quests and the group each was rolled in (`mgr + 0x108`).
    pub offered: BTreeMap<u32, u32>,
    /// The periodic quests completed in this period.
    pub done: BTreeSet<u32>,
    /// The good contract of each type from 0x0252 (`mgr + 0x120`).
    pub good: [u32; 3],
}

/// The first output of MT19937 seeded with `seed`: all the roll takes from each seeding.
fn mt19937_first(seed: u32) -> u32 {
    let mut x = seed;
    let mut second = 0;
    for i in 1..=397u32 {
        x = 1_812_433_253u32.wrapping_mul(x ^ (x >> 30)).wrapping_add(i);
        if i == 1 {
            second = x;
        }
    }
    let y = (seed & 0x8000_0000) | (second & 0x7fff_ffff);
    let mut y = x ^ (y >> 1) ^ if y & 1 != 0 { 0x9908_b0df } else { 0 };
    y ^= y >> 11;
    y ^= (y << 7) & 0x9d2c_5680;
    y ^= (y << 15) & 0xefc6_0000;
    y ^ (y >> 18)
}

/// `FUN_14048a580` (and its two copies): `offered` of the weighted `entries` of the container `id`, all of them when
/// it offers at least as many as there are. An entry without weight is never there.
fn draw<T: Copy>(id: u32, stamp: u64, offered: u32, entries: &[(T, u32)]) -> Vec<T> {
    let mut left: Vec<(T, u32)> = entries.iter().copied().filter(|e| e.1 != 0).collect();
    if offered as usize >= left.len() {
        return left.into_iter().map(|e| e.0).collect();
    }
    let mut out = Vec::with_capacity(offered as usize);
    for k in (1..=offered).rev() {
        let total: u64 = left.iter().map(|e| u64::from(e.1)).sum();
        let r = if total < 2 {
            0
        } else {
            let seed = id.wrapping_add(k).wrapping_add(stamp as u32);
            (f64::from(mt19937_first(seed)) / 4_294_967_296.0 * total as f64) as u64
        };
        let mut sum = 0;
        let Some(at) = left.iter().position(|e| {
            sum += u64::from(e.1);
            sum > r
        }) else {
            break;
        };
        out.push(left.remove(at).0);
    }
    out
}

/// `FUN_1404895e0`: the quests offered for `stamp`, with the group of each. `quests` are the periodic quests as
/// (quest, group, weight) in table order.
pub fn roll(data: &PeriodicData, quests: &[(u32, u32, u32)], stamp: u64) -> BTreeMap<u32, u32> {
    // Each category's sets in the order the group table first names them, and each set's groups.
    let mut categories: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
    let mut sets: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
    for g in data.offerable() {
        let Some(set) = data.sets.get(&g.set) else { continue };
        let in_category = categories.entry(set.category).or_default();
        if !in_category.iter().any(|&(id, _)| id == g.set) {
            in_category.push((g.set, set.weight));
        }
        sets.entry(g.set).or_default().push((g.id, g.weight));
    }
    let mut out = BTreeMap::new();
    for (&category, entries) in &categories {
        let offered = data.categories.get(&category).copied().unwrap_or(0);
        for set in draw(category, stamp, offered, entries) {
            let (Some(row), Some(groups)) = (data.sets.get(&set), sets.get(&set)) else { continue };
            for group in draw(set, stamp, row.offered, groups) {
                let Some(row) = data.group(group) else { continue };
                let members: Vec<(u32, u32)> =
                    quests.iter().filter(|q| q.1 == group).map(|q| (q.0, q.2)).collect();
                for quest in draw(group, stamp, row.offered, &members) {
                    out.insert(quest, group);
                }
            }
        }
    }
    out
}

impl Units {
    /// `FUN_140489aa0`: rolls the pools for the stored stamp. A quest completed in a group before the roll and rolled
    /// again stays completed unless `periods` has the bit of its repeat period.
    pub(crate) fn roll_periodic_quests(&self, periods: u8) {
        let mut quests: Vec<(u32, u32, u32)> = self
            .quest_data
            .quests
            .iter()
            .filter(|(_, r)| r.repeat_period != 0)
            .map(|(&id, r)| (id, r.periodic_group, r.periodic_weight))
            .collect();
        quests.sort_unstable();
        let mut log = self.quest_log.borrow_mut();
        let pools = &mut log.periodic;
        let new = roll(&self.quest_data.periodic, &quests, pools.stamp);
        let old = std::mem::replace(&mut pools.offered, new);
        let PeriodicPools { offered, done, .. } = pools;
        done.retain(|q| {
            let reset = self.quest_data.quests.get(q).is_some_and(|r| {
                (1..=4).contains(&r.repeat_period) && periods & (1 << (r.repeat_period - 1)) != 0
            });
            old.contains_key(q) && offered.contains_key(q) && !reset
        });
    }

    /// Keeps the completed periodic quests with a quest's new state (`FUN_1405fbdc0`): Completed adds it unless its
    /// group is of good contracts, Accepted and Achieved leave it, every other state takes it away.
    pub(crate) fn periodic_state_changed(&self, quest: u32, state: u32) {
        let Some(row) = self.quest_data.quests.get(&quest).filter(|r| r.repeat_period != 0) else { return };
        let mut log = self.quest_log.borrow_mut();
        let pools = &mut log.periodic;
        match state {
            1 | 2 => {}
            3 => {
                let good = self.quest_data.periodic.group(row.periodic_group).is_some_and(|g| g.quality == QUALITY_GOOD);
                if !good {
                    pools.done.insert(quest);
                }
            }
            _ => {
                pools.done.remove(&quest);
            }
        }
    }

    /// The group's accepted quests (not completed), and its completed ones.
    fn periodic_taken(&self, group: u32) -> (u32, u32) {
        let log = self.quest_log.borrow();
        let pools = &log.periodic;
        let (mut accepted, mut completed) = (0, 0);
        for (&quest, _) in pools.offered.iter().filter(|e| *e.1 == group) {
            if pools.done.contains(&quest) {
                completed += 1;
            } else if matches!(self.quest_state(quest), 1 | 2) {
                accepted += 1;
            }
        }
        (accepted, completed)
    }

    /// `FUN_140552e30` for a periodic quest: it was rolled, its group has room and it is neither accepted nor
    /// completed there.
    pub(crate) fn periodic_available(&self, quest: u32) -> bool {
        let group = self.quest_log.borrow().periodic.offered.get(&quest).copied();
        let Some(row) = group.and_then(|g| self.quest_data.periodic.group(g)) else { return false };
        if self.quest_log.borrow().periodic.done.contains(&quest) || matches!(self.quest_state(quest), 1 | 2) {
            return false;
        }
        let (accepted, completed) = self.periodic_taken(row.id);
        accepted + completed < row.max_allowed
    }

    /// `FUN_14048a2b0`: whether a contract may be taken.
    pub(crate) fn contract_allowed(&self, quest: u32) -> bool {
        let (group, good) = {
            let log = self.quest_log.borrow();
            (log.periodic.offered.get(&quest).copied(), log.periodic.good)
        };
        let data = &self.quest_data.periodic;
        let Some(row) = group.and_then(|g| data.group(g)).copied() else { return false };
        let kind = row.contract_type;
        if kind == 0 || row.quality == 0 || !self.periodic_available(quest) {
            return false;
        }
        if row.quality == QUALITY_SINGLE {
            return self.periodic_taken(row.id).0 == 0;
        }
        if row.quality == QUALITY_GOOD && good.get(kind as usize) != Some(&quest) {
            return false;
        }
        let mut count = self
            .quest_log
            .borrow()
            .active
            .keys()
            .filter_map(|q| self.quest_data.quests.get(q))
            .filter(|r| r.flags & QUEST_CONTRACT != 0)
            .filter(|r| data.group(r.periodic_group).is_some_and(|g| g.contract_type == kind))
            .count() as u32;
        let limit = self.reward_property_int(CONTRACT_LIMIT_PROPERTY, 0);
        if count >= limit && kind < CONTRACT_TYPES {
            // The table holds one group per type and quality, the last row's.
            let single = data.offerable().filter(|g| g.contract_type == kind && g.quality == QUALITY_SINGLE).last();
            if let Some(single) = single {
                count = count.wrapping_sub(self.periodic_taken(single.id).0);
            }
        }
        count < limit
    }

    /// 0x0362 (`FUN_140611e30`): a new stamp rolls the pools anew and fires `QuestPeriodicReset` with a boolean for
    /// each of the four periods; the stored stamp again does nothing.
    pub(crate) fn quest_periodic_reset(&self, m: &QuestPeriodicReset) {
        {
            let mut log = self.quest_log.borrow_mut();
            if log.periodic.stamp == m.periodic_reset_time {
                return;
            }
            log.periodic.stamp = m.periodic_reset_time;
        }
        self.roll_periodic_quests(m.periods);
        let args = (0..4).map(|bit| EventArg::Bool(m.periods & (1 << bit) != 0)).collect();
        self.fire("QuestPeriodicReset", args);
    }

    /// The periodic group of a contract, by its own column whether it was rolled or not (`FUN_140489580`).
    pub(crate) fn contract_group(&self, quest: u32) -> Option<PeriodicGroupRow> {
        self.quest_data.periodic.group(self.quest_data.quests.get(&quest)?.periodic_group).copied()
    }

    /// Whether the quest is in its group's completed set (`+0x48`).
    pub(crate) fn periodic_done(&self, quest: u32) -> bool {
        self.quest_log.borrow().periodic.done.contains(&quest)
    }

    /// The contracts of `kind` the board lists (`FUN_140762620`), whatever the player has done with them: the good one
    /// 0x0252 named for the type, rolled or not and 0 without one (as in the real client on 2026-12-29), then for the
    /// qualities 2 and 3 the draw of their group, in the order drawn (`FUN_14048ae40` draws it again). Quality 4 is never
    /// listed.
    pub fn periodic_contracts(&self, kind: u32) -> Vec<u32> {
        let (stamp, good) = {
            let log = self.quest_log.borrow();
            (log.periodic.stamp, log.periodic.good.get(kind as usize).copied().unwrap_or(0))
        };
        let data = &self.quest_data;
        let mut out = Vec::new();
        for quality in LISTED_QUALITIES {
            // The table holds one group per type and quality, the last row's.
            let group = data.periodic.offerable().filter(|g| g.contract_type == kind && g.quality == quality).last();
            let Some(group) = group else { continue };
            let mut members: Vec<(u32, u32)> = data
                .quests
                .iter()
                .filter(|(_, r)| r.repeat_period != 0 && r.periodic_group == group.id)
                .map(|(&id, r)| (id, r.periodic_weight))
                .collect();
            members.sort_unstable();
            out.extend(draw(group.id, stamp, group.offered, &members));
        }
        out.retain(|&q| self.quest_known(q));
        out.insert(0, good);
        out
    }

    /// 0x0252 (`FUN_14048a460`): the good contract of each type, then `ContractGoodQualityChanged(contractPvp,
    /// contractPve)` (`"BB"`). **PROVISIONAL**: nil for a type without one.
    pub(crate) fn contract_good_quality_changed(&self, m: &ContractGoodQualityChanged) {
        self.quest_log.borrow_mut().periodic.good = [m.none_contract_id, m.pvp_contract_id, m.pve_contract_id];
        let contract = |id: u32| if self.quest_known(id) { EventArg::Contract(id) } else { EventArg::Nil };
        self.fire("ContractGoodQualityChanged", vec![contract(m.pvp_contract_id), contract(m.pve_contract_id)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_generator_is_mt19937() {
        // The first outputs of the reference implementation.
        assert_eq!(mt19937_first(5489), 3_499_211_612);
        assert_eq!(mt19937_first(0), 2_357_136_044);
        assert_eq!(mt19937_first(1), 1_791_095_845);
    }

    #[test]
    fn a_draw_takes_all_it_offers_or_fewer_without_repeats() {
        let entries = [(1, 10), (2, 0), (3, 30), (4, 60)];
        assert_eq!(draw(7, 100, 3, &entries), [1, 3, 4]);
        for stamp in 0..50 {
            let mut got = draw(7, stamp, 2, &entries);
            assert_eq!(got, draw(7, stamp, 2, &entries));
            got.sort_unstable();
            got.dedup();
            assert_eq!(got.len(), 2);
            assert!(!got.contains(&2));
        }
        assert!(draw(7, 100, 0, &entries).is_empty());
    }

    #[test]
    fn a_draw_takes_the_entry_its_number_falls_in() {
        // Seed 1 + 1 + 5487 = 5489: the first output is 3499211612, 0.8147 of the range.
        assert_eq!(draw(1, 5487, 1, &[('a', 80), ('b', 20)]), ['b']);
        assert_eq!(draw(1, 5487, 1, &[('a', 82), ('b', 18)]), ['a']);
    }

    #[test]
    fn the_roll_goes_from_category_to_quest() {
        let group = |id, set| PeriodicGroupRow { id, set, offered: 1, max_allowed: 1, weight: 1, ..Default::default() };
        let data = PeriodicData {
            // Group 30's set is missing, so it offers nothing.
            groups: vec![group(10, 1), group(20, 1), group(30, 9)],
            sets: BTreeMap::from([(1, PeriodicSetRow { category: 2, offered: 2, weight: 1 })]),
            categories: BTreeMap::from([(2, 1)]),
        };
        let quests = [(101, 10, 1), (102, 10, 1), (201, 20, 1), (202, 20, 0), (301, 30, 1)];
        let got = roll(&data, &quests, 42);
        // One of group 10's two, and group 20's only weighted one.
        assert_eq!(got.len(), 2);
        assert_eq!(got.get(&201), Some(&20));
        assert_eq!(got.keys().filter(|&&q| q == 101 || q == 102).count(), 1);
    }
}
