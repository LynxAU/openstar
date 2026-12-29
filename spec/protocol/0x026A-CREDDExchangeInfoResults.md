---
opcode: 0x026A
name: CREDDExchangeInfoResults
direction: S2C
client_functions:
  read: FUN_14009ff80
  handler: FUN_14042b9a0
status: derived
date: 2026-12-29
---

# 0x026A CREDDExchangeInfoResults (S2C)

The C.R.E.D.D. exchange's prices and the player's own orders, firing `CREDDExchangeInfoResults(tStats, arOrders)`.

**Where in the flow:** in world: the answer to [0x0269 RequestCREDDExchangeInfo](0x0269-RequestCREDDExchangeInfo.md) (`MarketplaceCREDD.lua`, `MarketplaceListings.lua`).

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 32 | u32 | `buy_order_count` | `+0x00`: `tStats.nBuyOrderCount` `[code]` |
| 1 | 24 bytes | u8[24] | `top_buy_prices_raw` | `+0x08..+0x1f` (`FUN_140337160`): `u64[3]` prices in credits, `tStats.arBuyOrderPrices[1..3].monPrice`, for the counts `{1, 10, 50}` (`0x140afc8c0`, `nCount`) `[code]` |
| 2 | 32 | u32 | `sell_order_count` | `+0x20`: `tStats.nSellOrderCount` (the key is dropped by the decompiler and taken from [0x024C](0x024C-CommodityInfoResults.md)) `[code]` |
| 3 | 24 bytes | u8[24] | `top_sell_prices_raw` | `+0x28..+0x3f`: `tStats.arSellOrderPrices`, as the buying ones `[code]` |
| 4 | 32 | u32 | `order_count` | `+0x40` `[code]` |
| 5 | order_count x struct | CREDDExchangeOrderRecord[order_count] | `orders` | `*(+0x48)`, 0x28 bytes each (`FUN_14009ff00`): each becomes a `Game.CREDDExchangeOrder` over its own copy (`FUN_1404341e0`) `[code]` |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Behaviour

- `FUN_14042b9a0` does nothing unless the game mode is 0 (`-gmode`), which the West build always is `[code]`.

## Confidence and open questions

- The layout (`FUN_14009ff80`, `FUN_14009ff00`) and the handler's tables are `[code]`-proven.
