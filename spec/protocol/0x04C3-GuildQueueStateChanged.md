---
opcode: 0x04C3
name: GuildQueueStateChanged
direction: S2C
client_functions:
  read: FUN_140092920
  handler: FUN_14057c970 (via FUN_1405845f0, world dispatcher case 0x1403f00a1)
status: derived
date: 2026-11-18
---

# 0x04C3 GuildQueueStateChanged (S2C)

Updates a Warparty or Arena Team's matchmaking `queue_state` (`guild + 0x230`, `Game.Guild:GetQueueState`), and, when that changes it, fires `GuildQueueStateChanged(guild, eOldState, eNewState)` and then posts battle-queue chat lines (`0x6a6f5..0x6a6fc`, below).

**Where in the flow:** in world (Warparty / Arena Team): server broadcast as the team queues, locks its Warplot build map, enters battle, or leaves the queue.

## Fields in wire order

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | struct | GuildIdentity | `guild` | target `(realm_id, guild_id)` (`+0x00..+0x0f`, matched by `FUN_1405845f0`) |
| 1 | 3 | bits | `queue_state` | `GuildLib.GuildQueueState_*` (`+0x10` -> `guild + 0x230`) |

Types: `bits` = unsigned value of that many bits, LSB first in the stream; `bool` = 1 bit; `f32` = 32-bit IEEE 754 float; `s32` = 32-bit signed integer; `wstring` = length-prefixed UTF-16LE string (`FUN_140336040` / `FUN_140336a40`); nested `struct`s are defined in [_STRUCTS.md](_STRUCTS.md).

## The chat lines

After the event `FUN_14057c970` writes one line to the system channel (type 2), its `$1n` the guild's name, and for a War Party (type 3) a second one to the channel of all its members (`FUN_140580040`):

| new state | system channel | the War Party's channel |
|---|---|---|
| 3 | `0x6a6f5` "$1n is queuing for battle. Join now!" | `0x6a6f9` "The build map for $1n is locked and players will be removed from it shortly." |
| 4 | `0x6a6f7` "$1n is queued for battle. Join now!" | `0x6a6f9` |
| 5, 6 | `0x6a6fb` "$1n is entering battle." | `0x6a6fa` "The build map for $1n is locked and players have been removed from it." |
| any other | `0x6a6fc` "$1n is no longer queued for battle." | none |

## Confidence and open questions

- Wire layout (`GuildIdentity` + `3`-bit `queue_state` via `FUN_140092920`), the texts, and the event's `"Zii"` (guild, old state, new state) in `FUN_14057c970` are `[code][table]`-proven.
