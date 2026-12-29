---
title: Breaking Out of a Stun (the tapped key, its count and its events)
status: derived
date: 2026-12-28
client_functions:
  - FUN_1403a81e0
  - FUN_1403a8360
  - FUN_1403a84d0
  - FUN_140195960
  - FUN_140195d70
  - FUN_140200220
tables:
  - GameFormula.tbl
  - InputAction.tbl
---

# Breaking Out of a Stun (`WildStar64.exe` Build 16042)

A stunned player taps the key the server names to be free sooner. The client counts the taps, shows them
(`CrowdControlGameplay.lua`) and tells the server the keys; what the taps are worth is the server's.
`crates/lua/src/stun_breakout.rs` does the same.

## 1. The state, `world + 0x6388` `[code]`

| Offset | Type | Meaning |
|---|---|---|
| `+0x6388` | u32 | the key's bit from [0x00C4](../protocol/0x00C4-StunBreakoutDirection.md): 1 forward, 2 backward, 4 left, 8 right; 0 for no breakout |
| `+0x638c` | u32 | the stun's length in ms |
| `+0x6390` | u32 | the steps in it |
| `+0x6394` | u32 | the taps it takes without a miss |
| `+0x6398`, `+0x639c` | u32 | the misses and the taps so far |
| `+0x63a0` | u32 | the taps it takes now |
| `+0x63a4` | u8 | keys let go since the last step |
| `+0x63a5`, `+0x63a6` | u8 | keys held at the last step and the one before |
| `+0x63a8` | u32 | the clock (`DAT_140c636a8`) of the last step |
| `+0x63b0` | timer | the next step (`+0x63c0` is null while none is due) |

`+0x75f4..+0x7600` hold whether each of the four keys is down, set by the input actions 200 to 203.

## 2. The start, `FUN_1403a81e0(_, ms)` `[code]`

Nothing without a direction. `GameFormula` row `0x454` gives the length of a step, `dataint0` (250 ms; 100 without the
row), and the part of the stun the taps are counted over, `datafloat0` (0.65; 0.8 without the row) `[table]`:

- steps = `ms / step`; taps = `(ms - trunc((1 - part) * ms)) / step`; the taps needed start as the taps.
- The first step is due a step from now. `ActivateCCStateStun(eDirection)` (`"i"`) fires.

## 3. A step, `FUN_1403a84d0` `[code]`

Nothing without a direction or once the taps needed are reached; no step follows then.

1. The held mask is read anew from the four keys.
2. It is a **tap** when a key was held or let go and no key but the named one was. Any other step is a **miss**: with
   as many misses as steps it stops here, for good; else needed = `trunc(taps / (steps / (steps - misses)))`, and it
   stops at 0 too.
3. `StunVGPressed(bPushed)` (`"b"`), then `UpdateCCStateStun(taps / needed)` (`"f"`).
4. [0x00C3](../protocol/0x00C3-StunBreakoutInput.md) `{ released, held }` when the held mask changed or a key was let
   go, and the released mask is cleared.
5. With taps still needed, the next step is due in `2 * step - now + last step`, so a late step is made up for.

## 4. The end, `FUN_1403a8360` `[code]`

While a step is due: `UpdateCCStateStun(min(1, (taps + 1) / needed))`. Then the state is cleared, the timer stopped and
`RemoveCCStateStun()` fires.

What calls the start and the end was not read `[unproven]`. `GameLib.GetCCStateStunTimeRemaining` (`FUN_1403a8420`), which
the addon shows beside the bar, reads the player's first entry of crowd-control state 0.
