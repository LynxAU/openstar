---
opcode: 0x059D
name: RealmNameLookupResponse
direction: S2C
client_functions:
  read: FUN_14007a6c0
  handler: FUN_1403f3e60
status: derived
date: 2026-12-28
---

# 0x059D RealmNameLookupResponse (S2C)

The name of a realm, in answer to [0x059C RealmNameLookupRequest](0x059C-RealmNameLookupRequest.md); it goes to whoever waits for it.

**Where in the flow:** in world.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 14 | bits | `realm_id` | the realm asked for (`+0x00`) `[inferred]` |
| 1 | str | wstring | `realm_name` | its name (`+0x08`) `[inferred]` |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`).

## Behaviour

- For `Unit:RequestRealmName` the callback `FUN_140661fa0(realm, name, unit)` fires `PlayerRealmName(unit, strRealmName)` (`"US"`) when the client still has the unit, a player or a player's kind-23 unit of that realm `[code]`. A friend entry keeps the name at `+0x4e` (`FUN_1405e2c10`) `[code]`.

## Confidence and open questions

- The layout is that of the shared reader `FUN_14007a6c0` (as in [0x0672](0x0672-PathMessage0672.md)); which field is which follows from the callback's arguments, as the handler `FUN_1403f3e60` is not read.
