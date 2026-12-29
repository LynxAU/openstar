---
opcode: 0x0072
name: PrimalMatrixSave
direction: C2S
client_functions:
  write: FUN_14008be20
  size: FUN_14008bdf0
  sender: FUN_140523a60 (ActionConfirmButton kind 0x29 `SavePrimalMatrix`)
  uses: FUN_1406e6910, FUN_1403360d0
  send: FUN_1403f4900
status: derived
date: 2026-12-29
---

# 0x0072 PrimalMatrixSave (C2S)

Asks the server to buy the ranks given to the nodes of the Primal Matrix window that are not saved yet. Sent through `FUN_1403f4900`: `0x0244{0x038C{frame}}` with `0x038C` selector `3` `[code]`.

**Where in the flow:** in world (Level 50 Primal Matrix, `PrimalMatrix.lua`): the click on the window's save button. Answered by [0x06DF PrimalMatrixStateUpdate](0x06DF-PrimalMatrixStateUpdate.md) `[inferred]`, at whose `PrimalMatrixUpdated` the stock addon takes the window back to the saved ranks (`Revert`) `[lua]`.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 32 | u32 | `count` | number of nodes (`+0x00`) |
| 1 | count x 32 | u32[count] | `node_ids` | raw `count * 4` byte array (`*(+0x08)`, `FUN_1403360d0`) of `PrimalMatrixNode.tbl` row IDs, in the order of the window's nodes |
| 2 | count bytes | u8[count] | `added_ranks` | raw `count`-byte array (`*(+0x10)`, `FUN_1403360d0`): how many ranks each node gets on top of the saved ones |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Behaviour

- `SetActionData` (`FUN_1405239b0`) lists the changes at once (`FUN_1406e6910`): each node whose rank in the window (`+0x44`) is above the saved one (`node + 0x40`), with the difference. Ranks given after that are not in it until the addon calls it again, which `PrimalMatrix.lua` does as the save is offered `[code][lua]`.
- The click (`FUN_140523a60`) does nothing without a change. Else it sends the two lists if they are as long, has the scene behind the graph play an animation (`FUN_1406e6ad0`), fires the window event `PrimalMatrixSaving` on the button and forgets the lists, so that a second click does nothing `[code]`.
- Nothing is checked there: the window lets no rank be given that the essence does not pay for (`FUN_1406e4e00`) `[code]`.

## Confidence and open questions

- Wire layout (`32 + count * 32 + count * 8` bits, `FUN_14008bdf0` / `FUN_14008be20`) and that the ranks are differences, not totals (`FUN_1406e6910`), are `[code]`-proven. The arrays are written as raw bytes, as those of [0x06DF](0x06DF-PrimalMatrixStateUpdate.md) are read.
- Unproven: the server's answer.
