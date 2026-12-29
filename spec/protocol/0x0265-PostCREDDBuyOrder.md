---
opcode: 0x0265
name: PostCREDDBuyOrder
direction: C2S
client_functions:
  write: FUN_140082c10
  size: FUN_140082c00
  sender: FUN_1405194b0 (ActionConfirmButton CREDDExchangeSubmit)
status: derived
date: 2026-12-29
---

# 0x0265 PostCREDDBuyOrder (C2S)

Posts an order to buy one C.R.E.D.D. on the exchange, or buys one now. Sent through `FUN_1403f4900`: `0x0244{0x038C{frame}}` with `0x038C` selector `3`.

**Where in the flow:** in world, from the confirm button of the C.R.E.D.D. exchange window (`MarketplaceCREDD.lua` `OnCreddTransactionBtn`). Selling is [0x026B](0x026B-PostCREDDSellOrder.md).

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 64 | u64 | `price` | `+0x00`: the price in credits, without the exchange's tax `[code][lua]` |
| 1 | 1 | bool | `immediate` | `+0x08`: buy at once from what is on offer (`bNow`), not an order that waits `[code][lua]` |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Behaviour

- `ActionConfirmButton` type 18 (`CREDDExchangeSubmit`, vtable `0x140b6b390`): `SetActionData(18, bBuy, monPrice, bNow)` is read by
  `FUN_140519840`: `bBuy` as a boolean, `monPrice` a `Game.Money` in credits (`bad argument`: "must be in credits", "must be greater than
  zero"; anything else leaves the price 0), and `bNow`, true unless nil or false `[code]`.
- The click (`FUN_1405194b0`) checks nothing but the game mode (`-gmode` 0), sends the message through `FUN_1403f4900`, and fires the window event
  `CREDDExchangeOrderSubmitted` on the button `[code]`. The stock window then asks for the exchange again
  ([0x0269](0x0269-RequestCREDDExchangeInfo.md)) `[lua]`.

## Confidence and open questions

- The layout (`FUN_140082c10`) and the sender are `[code]`-proven; the names of the fields come from the stock window's arguments `[lua]`.
