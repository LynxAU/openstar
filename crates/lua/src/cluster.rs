//! Unit clusters: units the server registers together (0x0262 `variant_108` tag 1), and `Unit:GetClusterUnits`.
//!
//! - Joining (`FUN_14045ad90`, from the 0x0262 handler `FUN_140456960` at `0x140457ea9`): the unit first leaves
//!   its cluster, then, for a non-zero cluster id, takes the key `(faction << 32) | cluster id` (`unit + 0x138`),
//!   the faction being its faction object's id (`unit + 0x118`, vtable `+0x18`; 0 without one). The world's map
//!   (`world + 0x6ee8`) gains the key's cluster when it has none, and the cluster the unit's id at the end of its
//!   list (`FUN_1403de8c0`); an id already in it fails, which leaves the unit with no cluster (key 0).
//! - Leaving (`FUN_1403dea10`): the id comes off its cluster's list; an emptied cluster is dropped. Also when the
//!   unit goes away (`FUN_14045ad90` from `0x1403d9e7d`).
//! - `GetClusterUnits` (`FUN_140652dd0`): a table of the cluster's other units, in list order, skipping ids not
//!   known (`FUN_140649870`); empty without a cluster, nil for a missing unit.
//!
//! - `GetClusterInformation` (`FUN_140652f30`): `{ eDifficulty, nCount, nIconCount, tUnits }` of the cluster, an empty table
//!   without one, nil for a missing unit. The decompilation loses the first three names, which are Carbine's own
//!   (`UI/LuaDocData/data.xml`). PROVISIONAL: `nCount` is taken to be the length of the list. **Not built**
//!   and left out: `nIconCount`, for which the cluster (its key, `+0x08` and the list) has no field of its own.
//! - `eDifficulty` and `GetDifficulty` (`FUN_140654f40`) are the cluster's `+0x08`, which `FUN_140625e00` works out each time
//!   a unit joins or leaves (`FUN_1403de8c0`, `FUN_1403dea10`): [`Units::cluster_difficulty`].
//!
//! PROVISIONAL: the faction in the key is the unit's at registration; whether 0x0262 sets `unit + 0x118` before
//! `0x140457ea9` for `faction_id` (`+0xd4`) as it does for `initial_faction_id` is not confirmed.

use mlua::{UserDataMethods, Value};

use crate::unit::{push_unit, units, LuaUnit, Units};

/// The sums above which a cluster is of the next difficulty (`FUN_140625e00`).
const DIFFICULTY_STEPS: [f32; 7] = [0.6, 1.3, 1.75, 2.5, 10.0, 20.0, 40.0];

impl Units {
    /// `FUN_14045ad90(unit, cluster_id)`: leaves the unit's cluster, then joins `cluster_id`'s for its faction.
    pub(crate) fn set_cluster(&self, id: u32, cluster_id: u32) {
        self.leave_cluster(id);
        let Some(faction) = self.get(id).map(|u| u.faction) else { return };
        if cluster_id == 0 {
            return;
        }
        let key = u64::from(faction) << 32 | u64::from(cluster_id);
        let joined = {
            let mut clusters = self.clusters.borrow_mut();
            let list = clusters.entry(key).or_default();
            if list.contains(&id) {
                false
            } else {
                list.push(id);
                true
            }
        };
        self.update(id, |u| u.cluster = if joined { key } else { 0 });
    }

    /// `FUN_1403dea10`: takes the unit off its cluster's list.
    pub(crate) fn leave_cluster(&self, id: u32) {
        let Some(key) = self.get(id).map(|u| u.cluster).filter(|&k| k != 0) else { return };
        let mut clusters = self.clusters.borrow_mut();
        if let Some(list) = clusters.get_mut(&key) {
            list.retain(|&u| u != id);
            if list.is_empty() {
                clusters.remove(&key);
            }
        }
        drop(clusters);
        self.update(id, |u| u.cluster = 0);
    }

    /// The other units of `id`'s cluster, in list order.
    pub fn cluster_units(&self, id: u32) -> Vec<u32> {
        let mut list = self.cluster_list(id).unwrap_or_default();
        list.retain(|&u| u != id);
        list
    }

    /// `FUN_140625e00`: 0 to 7 by the sum of what the cluster's units contribute (`Creature2Difficulty`, what
    /// `GetClusterContributionValue` gives); 0 without a cluster.
    pub(crate) fn cluster_difficulty(&self, id: u32) -> u32 {
        let row = |&u: &u32| self.creature_row(u).map_or(0.0, |c| c.cluster_contribution);
        let sum: f32 = self.cluster_list(id).unwrap_or_default().iter().map(row).sum();
        DIFFICULTY_STEPS.iter().filter(|&&step| sum > step).count() as u32
    }

    /// Every unit of `id`'s cluster, in list order, `None` without one (`FUN_1403dec00`).
    fn cluster_list(&self, id: u32) -> Option<Vec<u32>> {
        let key = self.get(id).map(|u| u.cluster).filter(|&k| k != 0)?;
        self.clusters.borrow().get(&key).cloned()
    }
}

pub(crate) fn add_cluster_methods<M: UserDataMethods<LuaUnit>>(m: &mut M) {
    m.add_method("GetClusterUnits", |lua, this, ()| {
        let Some(u) = units(lua).filter(|u| u.get(this.0).is_some()) else { return Ok(Value::Nil) };
        let t = lua.create_table()?;
        for id in u.cluster_units(this.0) {
            let v = push_unit(lua, &u, id)?;
            if !v.is_nil() {
                t.push(v)?;
            }
        }
        Ok(Value::Table(t))
    });
    m.add_method("GetDifficulty", |lua, this, ()| {
        Ok(units(lua).filter(|u| u.get(this.0).is_some()).map(|u| u.cluster_difficulty(this.0)))
    });
    m.add_method("GetClusterInformation", |lua, this, ()| {
        let Some(u) = units(lua).filter(|u| u.get(this.0).is_some()) else { return Ok(None) };
        let t = lua.create_table()?;
        if let Some(list) = u.cluster_list(this.0) {
            t.set("eDifficulty", u.cluster_difficulty(this.0))?;
            t.set("nCount", list.len())?;
            let units = lua.create_table()?;
            for (i, id) in (1..).zip(list) {
                units.raw_set(i, push_unit(lua, &u, id)?)?;
            }
            t.set("tUnits", units)?;
        }
        Ok(Some(t))
    });
}
