---
opcode: 0x00FB
name: FallReport
direction: C2S
client_functions:
  write: FUN_1400896f0
  size: FUN_14007d000
  sender: FUN_1403a25c0 (per-frame local movement update)
  send: FUN_1403f4900
status: verified
date: 2026-12-26
---

# 0x00FB FallReport (C2S)

Tells the server how hard the unit the player moves came down on, or ran into, something: 0 at a speed it takes unhurt, 1 at that of a fall 45 m longer, and the square of the way between them. It is neither a height nor a time `[code]`. What the server is to make of it, the fall's damage presumably, is its own `[inferred]`. Sent through `FUN_1403f4900`: `0x0244{0x038C{frame}}` with `0x038C` selector `3` `[code]`.

**Where in the flow:** in world, sent by `FUN_1403a25c0` at the end of a frame whose move had such a hit `[code]`.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 32 | f32 | `value` | what the frame's hits come to (below), without a unit: the physics controller's state `+0x90` (controller `+0xb0`); sent only when `value > 0.0` and the controlled unit's kind (`unit + 0x80`) is not `0x17` (a ghost) `[code]`. It can be over 1 `[code]` |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32 bits read with the
32-bit primitive and used as an IEEE float; nested `struct`s are in `_STRUCTS.md`. Offsets in the `unknown_<hex>` names are
the field's offset in the client's in-memory struct, which is how the codec addresses it.

## Behaviour

- `FUN_1403a25c0` queues the frame's commands and flushes them ([0x0637](0x0637-ClientUnitCommands.md) via `FUN_14057a2c0`, while the player has control of a unit, `world + 0x7040`) immediately before sending `0x00FB` (`0x1403a62b8` to `0x1403a62ff`) `[code]`. So the server knows the place it is told of.

## The value

The controller ([key-bindings.md](../rules/key-bindings.md) §6.7) clears it at the start of each frame (`0x1403a4b24`, state `+0x90`) and adds to it in each step of the frame, up to 64 `[code]`.

**A hit** (`FUN_1407ba940`, `0x1407baaba` to `0x1407bab3a`). A step begins by taking from the velocity `v` what points into the shape's contacts, `FUN_1407b89b0`. With `lost = |v - v'|`, the speed that takes, and the two speeds of the parameters `safe` (`+0x40`, controller `+0x120`) and `full` (`+0x44`, `+0x124`):

    if lost > safe and full > safe:  value += ((lost - safe) / (full - safe))^2

**The two speeds** (`0x1403a5464` to `0x1403a5555`), `g` being the unit's gravity, 32 m/s² by its `GravityMultiplier`s, and `h` the height it jumps (`prop[129] / sqrt(g / 32)`):

    safe = sqrt(2 g * 2.6 h)            2.6: console variable 0x140c44980, 1 to 10
    full = sqrt(2 g * (2.6 h + 45))     45 m: console variable 0x140c44a10, 0 to 100

`safe` is then no less than the speed of the unit's gear (`FUN_1405b45e0` with unit `+0x1320`), nor, during an evade dash (`world + 0x78d8`) or a knockdown break (`+0x78ec`), than that one's full speed (`GameFormula` 267 `datafloat01`, 481 `datafloat0`); `full` goes up by as much `[code]`. No unit is hurt by its own run into a wall.

**A slide** (`FUN_1407bb9c0`). While the unit has ground and slides on it (controller `+0xa8` 0, `+0xb4` set; not when it is held near another unit, `+0x138`), controller `+0xbc` gains, over each step of `dt` seconds,

    min(|over| / safe, 1) * friction * 0.01 * dt

with `over` along each axis what the velocity is over the move asked for (at most all of it, never the other way) and `friction` the kinetic friction `+0x114` times the push into the ground, m/s². Over 0.25 it is added to the value and starts anew. On ground that does not slide it is added when over 0.1, and else falls by `0.01 * safe` a second. In the air it stays `[code]`. So some two to four seconds down a steep face cost as much as a hard fall.

**What follows** `[code]`:

- It goes by the speed at which the unit comes down, whatever the height. The drag, a `SlowFallMultiplier`, water on the way and a slope underfoot make it less by themselves; nothing else is asked about them. Falling into deep water touches nothing and tells nothing; coming down hard on its bottom does.
- There is no highest point, no time in the air and nothing to reset: a double jump, a dash or crowd control count by what they do to the velocity (crowd control that holds the unit stops it across, not in its fall). A teleport stops the unit (its commands set the velocity), and what it falls after that counts.
- A mount or vehicle that the player steers reports in the same way, by its own gravity, jump and gear. For what rides over water its surface is ground.
- Neither death nor god mode is asked about, only the ghost.

**Measured** `[capture]`: real-client capture of 2026-12-26, a level 50 Aurin (`g` 25.6, `prop[129]` 2.5: `safe` 19.29 and `full` 51.73 m/s) let go at y -930 over level ground at y -949.716 (world 51, 4155 -640), three times. Its velocity was -26.58, -26.48 and -26.31 m/s in the last frames read, 0.77 to 1.1 m over the ground, and the values sent were 0.058144, 0.057342 and 0.057567. By the formula those are 27.11, 27.06 and 27.08 m/s at the ground, which is where the velocities lead. The value depends a little on the frame rate, as the way of a step does ([key-bindings.md](../rules/key-bindings.md) §6.7): stepped by the same rules this fall gives 0.0566 at the 32 frames a second of the capture, 0.058 at 25 and 0.053 at 144 `[code]`. The slide, the raised speeds and a vehicle's report were not captured.

Measured on the test server, 2026-12-26, with Openstar at some 120 frames a second and a character of the same properties: 0.0534 from the same height, and falls of 10, 12, 16, 20, 25, 30, 40, 45 and 55 m onto level ground gave 0.0009, 0.0076, 0.0353, 0.0719, 0.1330, 0.1991, 0.3444, 0.4136 and 0.5658; 6 and 8 m nothing. That server takes no notice of the message: the same falls cost as much with it as without, and equal values cost anything from 67 to 940 health.

## Evidence

- Registry entry: opcode 251 (`struct_size = 4`, `size = FUN_14007d000`, `write = FUN_1400896f0`), from `FUN_14006c290` at `0x14007119c` `[code]`.

## Second-reading verification

Independent binary re-derivation (`FUN_14006c290` at `0x14007119c`, `FUN_14007d000`, `FUN_1400896f0`, `FUN_1403a25c0`) matched the 32-bit `f32` layout and the `value > 0.0` / `unit + 0x80 != 0x17` send guard field-for-field. The value's place was given as `step + 0x48` there: it is the state's `+0x90` (`0x1403a62b8`). `status: verified` for the layout and the value of a fall, by the capture above; the server's formula from the value to health is its own.

## In Openstar

`openstar_rules::fall` has the value, `client/src/play/fall.rs` the player's. The headless client does not fall and sends none. **PROVISIONAL**: the hits are taken once a frame, the ground's and the walls' apart, where the client takes them in each step.
