---
opcode: 0x076F
name: GuildRecruitmentSubscribe
direction: C2S
client_functions:
  write: FUN_14007e610
  size: FUN_14007e600
  sender: FUN_1405847a0, FUN_14075dab0 (GuildLib.RecruitmentSubscribe), FUN_14075db20 (GuildLib.RecruitmentUnsubscribe)
status: derived
date: 2026-12-29
---

# 0x076F GuildRecruitmentSubscribe (C2S)

Starts (`subscribe = 1`) or ends (`subscribe = 0`) the player's subscription to the recruiting guilds and circles. Sent through `FUN_1403f4740`: `0x0244{0x038C{frame}}` with `0x038C` selector `11`.

**Where in the flow:** in world: `GuildLib.RecruitmentSubscribe()` (`FUN_14075dab0`) sends `1` and starts a timer of 120 000 ms (`DAT_140c7de70`); while it runs, the native does nothing. When it fires (`FUN_140584770`) the client sends `0` and fires `RecruitmentUnsubscribed`. `GuildLib.RecruitmentUnsubscribe()` (`FUN_14075db20`) sends `0` and leaves the timer running. No stock addon calls either. The answers are 0x0767 (`FUN_1405828f0`, `RecruitmentGuildsList`), 0x076B (`FUN_1405834d0`) and 0x076D (`FUN_140582fa0`, both `RecruitmentGuildsUpdated`), whose readers have no spec yet.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 1 | bool | `subscribe` | `1` to subscribe, `0` to end it (`+0x00`) |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## Confidence and open questions

- Wire layout (`1` bit via `FUN_14007e600` / `FUN_14007e610`, the writer [0x0490](0x0490-GuildInviteRespond.md) has) and the senders are `[code]`-proven.
- What the server answers, and when, is not observed `[unproven]`.
