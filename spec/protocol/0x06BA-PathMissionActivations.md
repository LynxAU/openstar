---
opcode: 0x06BA
name: PathMissionActivations
direction: S2C
client_functions:
  read: FUN_14008d6b0
  sub_read: FUN_14008d600
  dispatcher: 0x1403ecd53
  handler: FUN_14056ed20
  uses: FUN_14056dce0, FUN_14056f210, FUN_14042d9b0
status: derived
date: 2026-11-18
---

# 0x06BA PathMissionActivations (S2C)

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | 32 | u32 | `count` | Number of mission activation records (`+0x00`) `[code]` |
| 1 | count x struct | PathMissionUnlockEntry[count] | `entries` | 115-bit records beginning with the 80-bit [0x06BB](0x06BB-PathMissionUpdate.md) mission state (`+0x08`, `FUN_14008d600`; see [PathMissionUnlockEntry](_STRUCTS.md#pathmissionunlockentry)) `[code]` |

The client checks that each mission belongs to the selected episode
(`0x14056ee6f–0x14056ee8e`), then inserts a new mission through `FUN_14056dce0` `[code]`. That helper
returns null for an existing live entry (`0x14056dd34–0x14056dd50`),
so use [0x06BB](0x06BB-PathMissionUpdate.md) for updates `[code]`. Send
[0x06BF](0x06BF-PathCurrentEpisode.md) first if the matching episode
is not yet selected `[code]`. A completed record takes the completion branch at
`0x14056ef0f` and skips the announcement selection below `[code]`.

With a zero batch key, `FUN_14056f210` reads the selector. Selector
6 chooses the mission's `localizedTextIdCommunicator` (+0x40);
selector 1 chooses `localizedTextIdUnlock` (+0x44). These column
names come from the final `PathMission.tbl` schema and the loads
at 0x14056f23b and 0x14056f252.
Other values skip that helper's announcement path. The outer handler
can still emit `PlayerPathMissionUnlocked` at `0x14056f01a`
and follows it with a mission update notification at `0x14056f032`.

With a nonzero key, the client groups mission IDs by that key
(`0x14056ef26–0x14056efc1`) and dispatches the grouped Add event
`PlayerPathAdd` via `FUN_14042d9b0` at `0x14056f088` `[code]`. This proves
that the field is a grouping key `[code]`. The event builder resolves its
mission IDs to Lua objects (`0x14042da70–0x14042daa6`) and passes the
key unchanged as the second argument of `PlayerPathAdd` at
`0x14042dabe–0x14042dad9` `[code]`. The format is `TU` at `0x1409ed30c`:
a mission table followed by the unsigned key `[code]`. There is no
contact, quest, or communicator table lookup on this path, and no shipped Lua handles `PlayerPathAdd`; the server-side key namespace of `batch_key` remains unproven `[code][lua]`.

For each record in turn (`FUN_14056ed20`) `[code]`:

1. A mission without a `PathMission.tbl` row, or not of the current episode, ends the whole message there: neither the sound event nor `PlayerPathAdd` below comes.
2. The first record shows the path's tutorial (`FUN_140437a10`): 78 for a Soldier, 95 for a Settler, 87 for an Explorer, none for a Scientist.
3. A new mission that is complete runs its completion (vtable `+0x98`, `FUN_14056d690`: `PlayerPathMissionComplete`, its call and tutorial 75). One with a zero batch key makes its call and fires `PlayerPathMissionUnlocked`, but for a scan (types 2 and 14) without state bit 0.
4. Whatever it was, it is then activated (`FUN_140570340`) and `PlayerPathMissionUpdate` fires.

At the end `PlayerPathMissionUnlockedSound` (no arguments) fires if any `PlayerPathMissionUnlocked` did, then the `PlayerPathAdd`s.

## Second-reading verification

Independent binary re-derivation (`FUN_14006c290` at `0x140071d86`, `FUN_14008d6b0`, `FUN_14008d600`, `FUN_14056ed20`) matched the `32 + count * 115` bit layout and handler behavior field-for-field. Promoted `status` from `partial` to `derived`; the server-side key namespace for nonzero `batch_key` values remains unproven.
