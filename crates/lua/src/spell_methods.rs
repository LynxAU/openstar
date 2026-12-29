//! The `Game.Spell` methods no other module has. Each resolves its spell (`FUN_1403acd90`) and answers nil for one the
//! tables lack, or as it says.

use mlua::{Lua, Table, UserDataMethods, Value};
use openstar_rules::SpellCast;

use crate::buff::LuaSpell;
use crate::item::{data, LuaItem};
use crate::money::Money;
use crate::unit::{units, Units};
use crate::unit_extras::SpellRow;

/// The keys of `GetPrerequisites`' flags, from bit 0 of `Spell4Prerequisites.flags`.
const PREREQUISITE_KEYS: [&str; 12] = [
    "bTargetAvoided",
    "bTargetBlocked",
    "bTargetGlancing",
    "bTargetFierce",
    "bNOTUSED",
    "bCasterAvoided",
    "bCasterBlocked",
    "bCasterGlancing",
    "bCasterFierce",
    "bNOTUSED1",
    "bCasterSpellSuccess",
    "bLastCasterSpellSuccess",
];

fn secs(ms: u32) -> f64 {
    ms as f32 as f64 * 0.001
}

/// Runs `f` on a spell the tables have; `None` otherwise.
fn known<R>(lua: &Lua, spell: u32, f: impl FnOnce(&Units, &SpellCast, &SpellRow) -> R) -> Option<R> {
    let u = units(lua)?;
    let s = u.spells.get(spell)?;
    let row = u.extras.tables.spells.get(&spell).cloned().unwrap_or_default();
    Some(f(&u, s, &row))
}

/// `GetReagents` (`FUN_1405ebd60`): `{ nRequired, eType, [itemReagent] }` for each `Spell4Reagent` row that takes any.
/// The decompilation loses the first two names; they are the ones Carbine's own notes on the native give
/// (`UI/LuaDocData/data.xml`).
fn reagents(lua: &Lua, row: &SpellRow) -> mlua::Result<Table> {
    let (out, d) = (lua.create_table()?, data(lua));
    for &(count, kind, object) in row.reagents.iter().filter(|r| r.0 != 0) {
        let t = lua.create_table()?;
        t.set("nRequired", count)?;
        t.set("eType", kind)?;
        if d.items.contains_key(&object) {
            t.set("itemReagent", LuaItem::Data(object))?;
        }
        out.raw_push(t)?;
    }
    Ok(out)
}

/// `GetPrerequisites` (`FUN_1405ec320`): the spell that has to come before it, and what it must have done; an empty
/// table for a spell without one.
fn prerequisites(lua: &Lua, u: &Units, row: &SpellRow) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let Some(base) = u.spells.spell4_for(row.prerequisite_base, 1).filter(|_| row.prerequisite_base != 0) else {
        return Ok(t);
    };
    t.set("splBase", LuaSpell(base))?;
    for (bit, key) in PREREQUISITE_KEYS.into_iter().enumerate() {
        t.set(key, row.prerequisite_flags >> bit & 1 != 0)?;
    }
    Ok(t)
}

/// `GetProxyChannelData` (`FUN_1405eda10`): for each of its effects that cast another spell (type 26), that spell's
/// channel, as `GetChannelData` gives it. The client asks for the first effect's spell each time.
fn proxy_channels(lua: &Lua, u: &Units, row: &SpellRow) -> mlua::Result<Table> {
    let out = lua.create_table()?;
    let (count, spell) = row.proxies;
    let Some((delay, max, pulse)) = u.spells.get(spell).and_then(SpellCast::channel_record) else { return Ok(out) };
    for _ in 0..count {
        let t = lua.create_table()?;
        t.set("fMaxTime", secs(max))?;
        t.set("fInitialDelay", secs(delay))?;
        t.set("fPulseTime", secs(pulse))?;
        out.raw_push(t)?;
    }
    Ok(out)
}

impl Units {
    /// The ability the player has of a spell's base, if any (`world + 0xa90`).
    fn own_ability(&self, spell: u32) -> Option<u32> {
        let base = self.spells.get(spell)?.base_id;
        self.ability_index(base).map(|_| base)
    }
}

/// `Spell:GetAOETargetInfo` (`FUN_1405ecf20`): what the spell's `Spell4AoeTargetConstraints` row picks its targets by; the
/// selection alone for a spell without one, nil for an unknown spell. **PROVISIONAL**: `idTarget`, `bCanAffectDead`,
/// `bClusterOnly` and `bMustBeInCombat`, which the client's record has from elsewhere (`FUN_1405698c0`, not read), are 0
/// and false, as all the spells checked against the real client on 2026-12-29 have them; that a spell without a row
/// selects by 0 is what it gives too.
fn aoe_info(lua: &Lua, u: &Units, spell: u32) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    let Some(a) = u.tooltip_data.spells.get(&spell).map(|s| s.aoe).filter(|a| a.id != 0) else {
        t.set("eSelectionType", 0)?;
        return Ok(t);
    };
    t.set("eSelectionType", a.selection)?;
    t.set("fMinimumRange", a.min_range)?;
    t.set("fMaximumRange", a.max_range)?;
    t.set("fAngle", a.angle)?;
    t.set("nTargetCount", a.target_count)?;
    t.set("idTarget", 0)?;
    for key in ["bCanAffectDead", "bClusterOnly", "bMustBeInCombat"] {
        t.set(key, false)?;
    }
    Ok(t)
}

pub(crate) fn add_methods<M: UserDataMethods<LuaSpell>>(m: &mut M) {
    // FUN_1405ea8a0: the length of the global cooldown it starts, in seconds; 0 without a player, a `SpellCoolDown` row
    // or for an unknown spell. PROVISIONAL: the player's cooldown modifiers (`FUN_14046a760`) are none, as elsewhere.
    m.add_method("GetGCDTime", |lua, this, ()| {
        let ms = known(lua, this.0, |u, s, _| {
            u.player().and_then(|_| u.spells.cooldown_row_ms(s.global_cooldown_id))
        });
        Ok(ms.flatten().map_or(0.0, secs))
    });
    // FUN_1405eac30: the text of the action bar's tooltip.
    m.add_method("GetFlavor", |lua, this, ()| {
        Ok(known(lua, this.0, |u, s, _| u.spell_text_formatted(s.description_text_id)))
    });
    // FUN_1405eb290: what the trainer asks of the player's class for it (`SpellLevel.costMultiplier`, truncated, in
    // credits); nil without a player or a row.
    m.add_method("GetPrice", |lua, this, ()| {
        let price = known(lua, this.0, |u, _, _| {
            let class = u.player().and_then(|p| u.get(p)).map(|p| p.class_id)?;
            u.extras.tables.spell_prices.get(&(class, this.0)).copied()
        });
        Ok(price.flatten().map(|p| Money::credits(i64::from(p))))
    });
    // FUN_1405eb4e0 / FUN_1405eb5f0: the mark on the player's ability (`+0x48`). PROVISIONAL: only `SetNewFlag` makes one
    // here; whether an ability comes with it was not read.
    m.add_method("IsNew", |lua, this, ()| {
        let new = known(lua, this.0, |u, _, _| {
            u.own_ability(this.0).is_some_and(|base| u.extras.new_abilities.borrow().contains(&base))
        });
        Ok(new.unwrap_or(false))
    });
    m.add_method("SetNewFlag", |lua, this, new: Value| {
        known(lua, this.0, |u, _, _| {
            let Some(base) = u.own_ability(this.0) else { return };
            let mut marked = u.extras.new_abilities.borrow_mut();
            if new == Value::Boolean(true) {
                marked.insert(base);
            } else {
                marked.remove(&base);
            }
        });
        Ok(())
    });
    // FUN_1405ebab0: `{ eVital, nValue, eEval }` of the target's requirement, as `GetCasterInnateRequirements` gives the
    // caster's; an empty table for a value that is not positive.
    m.add_method("GetTargetInnateRequirements", |lua, this, ()| {
        let of = known(lua, this.0, |_, _, r| r.target_innate);
        let Some((vital, value, eval)) = of else { return Ok(None) };
        let out = lua.create_table()?;
        if value as i32 > 0 {
            let t = lua.create_table()?;
            t.set("eVital", vital)?;
            t.set("nValue", value)?;
            t.set("eEval", eval)?;
            out.raw_push(t)?;
        }
        Ok(Some(out))
    });
    m.add_method("GetReagents", |lua, this, ()| known(lua, this.0, |_, _, r| reagents(lua, r)).transpose());
    // FUN_1405ec270.
    m.add_method("GetTargetAngle", |lua, this, ()| Ok(known(lua, this.0, |_, _, r| f64::from(r.target_angle))));
    m.add_method("GetPrerequisites", |lua, this, ()| known(lua, this.0, |u, _, r| prerequisites(lua, u, r)).transpose());
    // FUN_1405ece10: the zone's name, nil for a spell cast anywhere.
    m.add_method("GetRequiredWorldZone", |lua, this, ()| {
        let zone = known(lua, this.0, |u, _, r| u.world_zones.get(&r.world_zone).map(|z| z.name.clone()));
        Ok(zone.flatten())
    });
    m.add_method("GetAOETargetInfo", |lua, this, ()| known(lua, this.0, |u, _, _| aoe_info(lua, u, this.0)).transpose());
    // Nothing for an unknown spell.
    m.add_method("GetProxyChannelData", |lua, this, ()| known(lua, this.0, |u, _, r| proxy_channels(lua, u, r)).transpose());
}
