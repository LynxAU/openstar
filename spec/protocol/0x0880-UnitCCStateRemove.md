---
opcode: 0x0880
name: UnitCCStateRemove
direction: S2C
client_functions:
  read: FUN_140097fe0
  handler: world dispatcher case 0x1403ed83d (FUN_14045d9c0(unit, msg, cc_state))
status: derived
date: 2026-11-19
---

# 0x0880 UnitCCStateRemove (S2C)

Removes a crowd-control state (or one causing effect instance) from a unit and fires `RemoveCCState(eState, unit)` (`"iU"`) `[code][lua]`.

**Where in the flow:** in world: a crowd-control state ends on a unit `[code]`.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 32 | u32 | `unit_id` | target unit ID (`+0x00`, resolved via `FUN_1403d90d0`); unknown IDs are ignored `[code]` |
| 1 | 5 | bits | `cc_state` | `CCStates.tbl` row ID (`+0x04`, `0..27` accepted; see [0x087F](0x087F-UnitCCStateSet.md)) `[code][table]` |
| 2 | 32 | u32 | `casting_id` | `0` = any cast; non-zero removes only state entries belonging to that cast (`+0x08`) `[code]` |
| 3 | 32 | u32 | `effect_instance_id` | `0` = clear every cause of `cc_state`; non-zero removes only that `effect+0x64` instance (`+0x0c`) `[code]` |
| 4 | 1 | bool | `unknown_10` | when `1`, skips entries whose active `CCStateSet` (`effectType == 4`) `SpellEffect` has `(effect+0x154) & 0x04` (`Spell4Effects.dataBits02 & 0x04`) set (`+0x10`; server-side trigger `[unproven]`) `[code][table][unproven]` |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; nested `struct`s are in `_STRUCTS.md`. Offsets in the `unknown_<hex>` names are the field's offset in the client's in-memory struct.

## Behaviour

- Each record removed takes the visual effects it holds (`record + 0x30..0x40`, started by `FUN_14045d440`, see [0x087F](0x087F-UnitCCStateSet.md)) with it; those of the state's other causes play on. How each effect ends depends on whether the unit rolls out of a knockdown or waits after it (`unit + 0x1070 & 0x38000`) `[code]`:
  - **not so:** the handle's vtable `+0x20`. A sequence with a loop goes on to its death, after its birth if that still plays, and one without plays to its end (`FUN_14071aa90`). An effect model that lasts until its cause ends (`VisualEffect.flags & 4`, or a duration of -1) plays its death, or is released when it has none; one with a time of its own plays on (`FUN_14071c1e0`).
  - **so:** the handle's `+0x28(0, 1)`. A sequence is taken off its channel at once, with no death (`FUN_14071ab20`), so that the figure rolls and does not get up. An effect model that lasts and has a birth and a death plays the death; any other is released on the spot, its particles with it (`FUN_14071c2e0`).
- The effects of a state do not come back: a sequence that starts on a unit whose model is not there yet fails (`FUN_14071a400` tests `unit + 0x16e8`) and nothing starts it again, while an effect model needs no model of the unit's to be made (`FUN_14071c0b0`). A unit in a state when it comes into view so shows the effect models and not the animation, in the client too `[code]`.

## Evidence

- Registry entry: opcode 2176 (`struct_size = 20`, `read = FUN_140097fe0`), from `FUN_14006c290` `[code]`.

## Second-reading verification

Independent binary re-derivation (`FUN_14006c290`, `FUN_140097fe0`, world dispatcher case `0x1403ed83d`, `FUN_14045d9c0`, `CCStates.tbl`) matched all five fields (`unit_id`, `5b cc_state`, `casting_id`, `effect_instance_id`, `1b unknown_10`) and removal logic field-for-field. Kept `status: derived` because server-side conditions setting `unknown_10` remain `[unproven]`.
