---
opcode: 0x026B
name: PostCREDDSellOrder
direction: C2S
client_functions:
  write: FUN_14009fb50
  size: FUN_14009fb40
  sender: FUN_1405194b0 (ActionConfirmButton CREDDExchangeSubmit)
status: derived
date: 2026-12-29
---

# 0x026B PostCREDDSellOrder (C2S)

Posts an order to sell one C.R.E.D.D. on the exchange, or sells one now. Sent through `FUN_1403f4900`: `0x0244{0x038C{frame}}` with `0x038C` selector `3`.

**Where in the flow:** in world, from the confirm button of the C.R.E.D.D. exchange window (`MarketplaceCREDD.lua` `OnCreddTransactionBtn`). Buying is [0x0265](0x0265-PostCREDDBuyOrder.md).

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 14 | bits | `unknown_0` | `+0x00`, written by `FUN_140085170` with the next field; the only sender leaves 0 `[code][unproven]` |
| 1 | 64 | u64 | `unknown_8` | `+0x08`; the only sender leaves 0 `[code][unproven]` |
| 2 | 64 | u64 | `price` | `+0x10`: the price in credits `[code][lua]` |
| 3 | 1 | bool | `immediate` | `+0x18`: sell at once to the best order (`bNow`), not an order that waits `[code][lua]` |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Behaviour

- `ActionConfirmButton` type 18 (`CREDDExchangeSubmit`, vtable `0x140b6b390`): `SetActionData(18, bBuy, monPrice, bNow)` is read by
  `FUN_140519840`: `bBuy` as a boolean, `monPrice` a `Game.Money` in credits (`bad argument`: "must be in credits", "must be greater than
  zero"; anything else leaves the price 0), and `bNow`, true unless nil or false `[code]`.
- The click (`FUN_1405194b0`) checks nothing but the game mode (`-gmode` 0), sends the message through `FUN_1403f4900`, and fires the window event
  `CREDDExchangeOrderSubmitted` on the button `[code]`. The stock window then asks for the exchange again
  ([0x0269](0x0269-RequestCREDDExchangeInfo.md)) `[lua]`.

## Confidence and open questions

- The layout (`FUN_14009fb50`, `FUN_140085170`) and the sender are `[code]`-proven; the names of the price and the flag come from the stock window's arguments `[lua]`.
- What the leading `(14, 64)` pair means is not known: [0x0267](0x0267-CancelCREDDOrder.md) starts with the same one, also sent as 0.
