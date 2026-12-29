---
opcode: 0x059C
name: RealmNameLookupRequest
direction: C2S
client_functions:
  write: FUN_14007a610
  size: FUN_14007a600
  sender: FUN_1403f87b0, FUN_1403f8940
status: derived
date: 2026-12-28
---

# 0x059C RealmNameLookupRequest (C2S)

Asks for the name of a realm the client has none for: a friend's (`FUN_1405e2c10` waits for it) or a player's (`Unit:RequestRealmName`, `FUN_140661f00`). Answered by [0x059D RealmNameLookupResponse](0x059D-RealmNameLookupResponse.md). Sent through `FUN_1403f4740`: `0x0244{0x038C{frame}}` with `0x038C` selector `11`.

**Where in the flow:** in world: at once (`FUN_1403f87b0`), or with the names asked for during the world load after `0x00F2` (`FUN_1403f8940`).

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 14 | bits | `realm_id` | the realm asked for (`+0x00`; `FUN_140661f00` passes `unit + 0x1a0`, the character identity's realm) `[code]` |

Types: `bits` = unsigned value of that many bits, LSB first in the stream.

## Confidence and open questions

- The width is the shared 14-bit writer's; the field is what the two callers pass `[code]`. That the sender uses `FUN_1403f4740`, as the character lookup sent beside it does, is `[inferred]`: `FUN_1403f87b0` itself is not read.
