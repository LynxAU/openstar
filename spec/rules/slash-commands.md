---
title: Slash Commands (the client's own, what each reads, sends and says)
status: derived
date: 2026-12-29
client_functions:
  - FUN_14053b4a0
  - FUN_140538fd0
  - FUN_1405ddf70
  - FUN_1404b49a0
  - FUN_1404050c0
  - FUN_140581620
  - FUN_14063fb40
  - FUN_14063ae00
  - FUN_1400ec4b0
  - FUN_14011b780
  - FUN_14040b680
  - FUN_14018f570
  - FUN_14018e820
  - FUN_1405846f0
  - FUN_140405e90
tables:
  - ChatChannel.tbl
  - Emotes.tbl
  - GuildPermission.tbl
  - GuildPerk.tbl
---

# Slash Commands (`WildStar64.exe` Build 16042)

What the client does for `/name rest`. The chat line, the channels' commands and the Lua ones are in
`crates/lua/src/chat.rs`; the commands here in `crates/lua/src/slash.rs`. Names are the English `LocalizedText`; the id is
what the client registers.

## 1. The command map `[code]`

`FUN_1400ec4b0(world + 0x7340, name, handler, context)` puts a command in the map at `+0xe10`, by its name without case
(`FUN_14018e2c0`), unless the name is there. `FUN_14011b780` finds it and calls `handler(rest, context)`.

`FUN_14053b4a0` fills the map as the world is set up, in this order:

1. `FUN_140538fd0`: `cfconfig`, then `FUN_1405ddf70` (§4) and `FUN_1404b49a0` (§5);
2. `FUN_1404050c0`: the emotes (§2.2), the channels built at setup, then the manager's own (§6);
3. `FUN_140581620` (§7);
4. `FUN_14063fb40`: `c` and `cc` ([0x03E0](../protocol/0x03E0-ServerConsoleCommand.md));
5. `FUN_14063ae00` (§3, §8), whose last three (`eval`, `str`, `strq`) have fixed names.

A channel the player is put on later adds its commands then (`FUN_140407e40`). `ChatSystemLib.GetCommands` had all 179 names
of these lists, sorted with the capital letters first, when checked against the real client on 2026-12-29.

## 2. Reading the line

### 2.1 Helpers `[code]`

| Function | Reads |
|---|---|
| `FUN_14040b680(out, rest, b)` | a character: with `b` a word before it (`out + 0x08`); the name (`+0x28`): the first word, and with it the second up to `@`, `-` or `.`, joined by a space; the realm (`+0x48`) after that; the rest (`+0x68`). A lone second word is always part of the name. |
| `FUN_14018f570` | words, cut at blanks outside of `"`, `\` taking the next character as it is |
| `FUN_14018e820`, `FUN_14018e8f0` | the number a word starts with, 32 and 64 bits, 0 for none |
| `FUN_1407df510` | `_wtoi` |
| `FUN_14063b7e0` | "on" (0x4fc7e) or "off" (0x4fc7d) |

"The target" is the unit `+0x108` of the controlled unit names (`world + 0x6490`), when the client knows it. "Says" is a line
on the System channel (`FUN_140003890(mgr, 2, 0, text)`).

### 2.2 Emotes, `FUN_140405e90` `[code][table]`

Out of combat, and not within 250 ms of the last one: [0x037E](../protocol/0x037E-Emote.md) with the row's `ID` and a random
seed up to 0xffff. A row whose `localizedTextIdArgToAll`, `localizedTextIdArgToArg` and `localizedTextIdArgToSelf` are all set
is made at the target, or at the unit of the name in the line; a name nobody has leaves the target's id but still says
`has_target`. `FUN_1404739b0` plays it at once and posts its line
([creature-presentation.md](creature-presentation.md) §4.3).

The setup also registers a row's command in lower case (`FUN_1400a7b60`) when `FUN_14018e2c0` finds that another name. It
compares without case, so for letters of ASCII there is none; the English client has no such command.

## 3. The group `[code]`

All on the primary group (`_GROUPS.md`); a member is found by the whole name (`FUN_140605380`).

| Command | Handler | Does |
|---|---|---|
| `invite`, `i` / `join` | `FUN_14063bbe0` / `FUN_14063bdc0` | 0x0416 / 0x0422 with name and realm, else with the target's name when it is a player |
| `kick`, `promote` | `FUN_14063ce90`, `FUN_14063bfa0` | 0x0428 (not oneself), 0x0446 |
| `accept`, `decline` | `0x14063cf50`, `0x14063cf70` | the invite, without roles (`FUN_1406019a0`, `FUN_140601a50`) |
| `leave`, `disband` | `FUN_14063d250`, `FUN_14063bb90` | 0x042B |
| `pchangeToRaid`, `pgoto`, `preadyCheck` | `FUN_14063ce40`, `FUN_14063cf90`, `0x14063ce20` | 0x0406 with flag 2, 0x0411, 0x044A with the line |
| `psetkick` 0x4, `psetinvite` 0x2, `psetRoleDps` 0x80, `psetRoleHealer` 0x40, `psetRoleTank` 0x20, `psetRaidAssistant` 0x400, `psetMainTank` 0x100, `psetMainAssist` 0x200, `psetRoleLocked` 0x1000, `psetCanMark` 0x2000 | `FUN_14063c060` .. `FUN_14063cb20` | 0x0408 (`FUN_140601d20`): the flag set when anything follows the name, else cleared |
| `psetready` | `FUN_14063c240` | the player's own 0x800, set with any word |
| `SetMarker` | `FUN_14063cc10` | the number's marker on the target (`FUN_1406020b0`, which takes it off a unit that has it) |
| `votekick` | `FUN_14063d070` | 0x05D1 for the member named, else the target; for oneself says 0x634f2 |
| `votesurrender` | `0x14063d220` | as `MatchingGameLib.InitiateVoteToSurrender` |
| `mentor` | `0x14063d2a0` | out of combat, the mentoring window (`FUN_140604f10(mgr, 0, 1)`) |
| `resetinstances`, `raidinfo` | `FUN_14063cfe0`, `FUN_14063d040` | 0x07B4, 0x0719 |

## 4. Friends, `FUN_1405ddf70` `[code]`

- `friend` 0, `ignore` 1, `rival` 3, `friendAccount` 8 (`FUN_1405e3030`): 0x03B4 with the rest as the note, else 0x03B3 for the
  target; with neither `FriendshipResult("", 0)`.
- `unfriend` 0, `unignore` 1, `unrival` 3 (`FUN_1405e3190`): 0x03C2 by name, else 0x03C1 for the target.
- `friendAccept` 0, `friendAcceptOneWay` 1, `friendDecline` 2, `friendDeclineIgnore` 3 (`FUN_1405de7a0`): 0x03BC for the invite
  with that `nId`, else `FriendshipResult(nil, 7)`.
- `friendNote` (`FUN_1405e3940`): 0x03C8 with a name, the rest the note (text type 12).
- `friendBlock` (`FUN_1405e39e0`): 0x00B8 for "on" and "off", anything else the other of what is set (`world + 0x6328` bit 1).
- `friendAccountInviteAccept`, `friendAccountInviteDecline` (0x03A1), `unfriendAccount` (0x03AF): the number, not 0, goes out as
  the id itself, with no look at the lists and no throttle.
- `friendAccountNote`, `friendAccountDisplayName`: nothing (`FUN_140001b70`).
- `afk`, `dnd` (`FUN_1405e3f40`, `FUN_1405e3fa0`): a text becomes the away or busy message (`FUN_1405de2e0`); then presence 1 or 2,
  or 0 when it is that already.

## 5. Neighbors, `FUN_1404b49a0` `[code]`

`neighbor` 0x0512 and `neighborEvict` 0x0515: by name (without its realm), else the target's identity, else
`HousingResult("", 3)`. `neighborAccept`, `neighborDecline`: 0x0513. `neighborPermission <name> <n>`: 0x0518. `housePrivate`,
`housePublic`: 0x00C9 with 3 and 0.

## 6. Channels, `FUN_1404050c0` `[code]`

The first word is a channel's command (`FUN_140404300`, the manager's hash at `+0x10`). One that is none fires
`ChatResult(Command channel, 1)`; a name that is no character's (text type 0) `ChatResult(Command channel, 20)`.

| Command | Handler | Sends |
|---|---|---|
| `chjoin <name> [<password>]` | `FUN_140406040` | 0x01BA, a custom channel (18). A name alone that is no channel's command but one of a `ChatChannel.tbl` row's (`FUN_140404390`) has that row's type; it is compared letter for letter (`FUN_14040b320`). |
| `chleave`, `chlist`, `chpassword` | `FUN_140406390`, `FUN_1404065f0`, `FUN_140406850` | 0x01BE, 0x01D2, 0x01D0 |
| `chowner`, `chkick` | `FUN_140406ca0`, `FUN_140406ad0` | 0x01CF, 0x01BD |
| `chmute`, `chmoderate` | `FUN_140407090`, `FUN_140406e70` | 0x01CE, 0x01CD: on, but for "false" (0x34ba6) and "0" after the name |
| `chmutechannel` | `FUN_1404072b0` | 0x01CE with no name |
| `who` | `FUN_140409b60` | 0x0959 |

## 7. Guilds, `FUN_140581620` `[code]`

`g...`, `wp...` and `com...` act on the first guild of type 1, 3 and 7 in the player's list, and say 0x1bdc8, 0x44fd1 or 0x99713
without one. `c...` takes a circle's chat command first (`FUN_1405846f0`: the guild whose members' channel it is), and says
0x3aba6 for none. With too few words they say how they are used; `c...` and `com...` look at that first, the others at the guild
first.

| Command (`g`, `wp`, `c`, `com`) | Sends |
|---|---|
| `register` | 0x0481 (`FUN_140584360`) with the words joined; `g` and `wp` skip the first, an emblem number. `comregister` does nothing. |
| `disband confirm` | [0x04B1](../protocol/0x04B1-GuildOperation.md) op 1, for the word 0x20d55 |
| `invite` 8, `quit` 10, `promote` 6, `demote` 7, `kick` 9, `master` 0x15 (`arg_u64` 1), `nameplate` 0x10 | 0x04B1 with the name; `g`, `wp` and `com` take the whole line, `c` leaves the realm out |
| `addrank` 2, `renamerank` 0xf, `removerank` 3 | rank from 1, name |
| `rank <n> <permission>` | op 4: the rank's mask with one bit turned over, of the row with that `localizedTextIdCommand`. The usage lists the rows of the guild's type in table order; a circle's is `/grank`'s text. |
| `vote` | op 5: `arg_u64` 1 for "Yes", 0 for "No", or a name of two words |
| `banktab`, `banktabname` | `FUN_14057ee50` (0x0477), 0x04B3 |
| `bankDeposit <bag> <n> <tab> <slot>`, `bankWithdraw <tab> <slot> <n> <bag>`, `bankMove <tab> <slot> <n> <tab> <slot>` | `FUN_14057f0b0` (0x0471, 0x0473) |
| `rankBank <rank> <tab> <limit 0-7> <see> <deposit> <2-step>` | op 0x17 with the tab's six bits replaced; every word has to fit |
| `rankBankMoney`, `grankBankRepair` | ops 0x18, 0x1e |
| `money` | 0x04A8 with the number as it is, unless it is over the trade limit (says 0xb5256) |
| `gpurchasePerk`, `gactivatePerk <id> confirm` | op 0x19, 0x04B2; without the word says what it would do, the perk's title in it |
| `motd` 0x1b, `note` 0x1c | the line, also an empty one but for `com`. `cnote` sends the circle's command with it (`0x14058b8b0`). |
| `gtax on`, `off` | op 0x1d with flag 1 set or cleared |
| `gaccept`, `gdecline` | 0x0490 |

How each is used, with the instruction that loads the text's id:

`gregister` 0x1b9aa (`0x140584d7f`), `gdisband` 0x1d8de (`0x14058515b`), `ginvite` 0x1b9ab (`0x14058525c`),
`gpromote` 0x1b9ac (`0x14058536c`), `gdemote` 0x1b9ad (`0x1405853fc`), `gaddrank` 0x1d8df (`0x140585627`),
`gremoverank` 0x1d8e0 (`0x1405858d7`), `grank` 0x1b9b0 (`0x140585f1d`), `grenamerank` 0x1d8df (`0x140586227`),
`gkick` 0x1b9b1 (`0x14058633c`), `gvote` 0x1b9b2 (`0x1405865eb`), `gbankDeposit` 0x47f74 (`0x1405869b7`),
`gbankWithdraw` 0x47f75 (`0x140586cf7`), `gbankMove` 0x47f78 (`0x14058702b`), `gmaster` 0x49d90 (`0x1405871fc`),
`gbanktabname` 0x4d03f (`0x140587427`), `grankBank` 0x4fc79 (`0x1405878e7`),
`grankBankMoney` 0x4fc7b (`0x140587b67`), `grankBankRepair` 0x6f3f8 (`0x140587e47`),
`gmoney` 0x504f5 (`0x14058811f`), `gpurchasePerk` 0x60ac6 (`0x14058849f`),
`gactivatePerk` 0x62124 (`0x14058883f`), `gtax` 0x6fa70 (`0x140588d77`), `cregister` 0x3aa23 (`0x140588f3f`),
`cdisband` 0x3aae1 (`0x14058925f`), `cinvite` 0x3aa5b (`0x140589480`), `cquit` 0x3ab71 (`0x14058969f`),
`cpromote` 0x3aa5c (`0x140589860`), `cdemote` 0x3aa62 (`0x140589a00`), `caddrank` 0x3aaf8 (`0x140589c1f`),
`cremoverank` 0x3aaf9 (`0x140589e7f`), `crank` 0x1b9b0 (`0x14058a452`), `crenamerank` 0x3ab03 (`0x14058a6ef`),
`ckick` 0x3aa66 (`0x14058a8d0`), `cvote` 0x3aae0 (`0x14058abc6`), `cnameplate` 0x3ce47 (`0x14058adcf`),
`cmaster` 0x49d91 (`0x14058af90`), `cmotd` 0x68a0a (`0x14058b1a8`), `cnote` 0x68c65 (`0x14058b659`),
`wpregister` 0x44fd2 (`0x14058ba9f`), `wpdisband` 0x44fdd (`0x14058be7b`), `wpinvite` 0x44fd3 (`0x14058bf7c`),
`wppromote` 0x44fd4 (`0x14058c08c`), `wpdemote` 0x44fd5 (`0x14058c11c`), `wpaddrank` 0x44fe0 (`0x14058c347`),
`wpremoverank` 0x44fe1 (`0x14058c5f7`), `wprank` 0x44fd6 (`0x14058cc3d`), `wprenamerank` 0x44fe0 (`0x14058cf47`),
`wpkick` 0x44fd7 (`0x14058d05c`), `wpvote` 0x44fd8 (`0x14058d30b`), `wpbankDeposit` 0x47f7d (`0x14058d6d7`),
`wpbankWithdraw` 0x47f7e (`0x14058da17`), `wpbankMove` 0x47f7f (`0x14058dd4b`),
`wpmaster` 0x49d92 (`0x14058df1c`), `wpbanktabname` 0x4d044 (`0x14058e147`),
`wprankBank` 0x4fc7a (`0x14058e607`), `wprankBankMoney` 0x4fc7c (`0x14058e887`),
`wpmoney` 0x504f7 (`0x14058eb5f`), `comdisband` 0x996d0 (`0x14058efdd`), `cominvite` 0x996d7 (`0x14058f0d7`),
`comkick` 0x996dc (`0x14058f1e7`), `comvote` 0x996de (`0x14058f3df`), `commaster` 0x996e0 (`0x14058f587`),
`commotd` 0x996e2 (`0x14058f617`), `comnote` 0x996e6 (`0x14058f6a7`)

The other texts: "Confirm" 0x20d55; the first ranks' names 0x244ad, 0x38595, 0x38596 (`0x140584e56`..), a circle's 0x3abbf,
0x3abc0, 0x3abc1 (`0x140589016`..) and a War Party's 0x44b50, 0x44b51, 0x44b52 (`0x14058bb76`..); 0xb5256 (`0x140588161`).

## 8. The rest, `FUN_14063ae00` `[code]`

| Command | Handler | Does |
|---|---|---|
| `stuck`, `bug`, `error`, `ticket`, `cfconfig` | | fires `ToggleStuckWindow`, `ToggleErrorDialog` (twice), `TogglePlayerTicketWindow`, `CombatFloaters_Configure` |
| `uievent <name>` | `FUN_14063d2d0` | fires that event |
| `loc` | `FUN_14063b890` | says "x y z heading", two decimals and degrees, and puts it on the clipboard |
| `time` | `FUN_14063e640` | says the time of day (0xbd2b) |
| `Assist [<name>]` | `FUN_14063df50` | targets what the player named (`FUN_1403d9200`), else the target, has as target. Says 0x58cb6 without a target (`0x14063e125`), 0x58cb7 for an unknown name (`0x14063e144`), 0x58db7 for no friend (`0x14063e2d6`), and from `FUN_14055b8b0` 0x58db9 for no player or pet (`0x14055b8d5`) and 0x58cb8 when they have no target (`0x14055b918`). The Assist key (`FUN_1404d8a00`) does the same for the target, and says 0x58db7 without one. The name is one word, or in `"`. |
| `AlternateTarget`, `ClearAlternateTarget`, `TargetAlternateTarget` | `0x14063e380` .. | `world + 0x6400`, and `AlternateTargetUnitChanged` |
| `SetStance`, `GetStance` | `FUN_14063e440`, `FUN_14063e490` | the class innate's tier from 1 (`FUN_1405e7490`), says 0x69a0e |
| `SetSpec`, `GetSpec` | `FUN_14063e510`, `FUN_14063e550` | the action set from 1 (`FUN_1403cd800`), says 0x6c99e |
| `pvptoggle` | `FUN_1403b5ef0` | 0x0173, out of combat and with no active PvP quest (`Quest2.type` 3) that is not Achieved (`FUN_1405fd420`) |
| `duel`; `forfeit`, `surrender`, `yield` | `FUN_14063e5e0`; `FUN_14063e610` | 0x00EC; 0x00EA in a duel |
| `inspect [<name>]` | `FUN_14063f2b0` | 0x0552 for the unit of that name (`FUN_1403d9160`), else the target |
| `roll`, `random` | `FUN_14063f320` | 0x071B: 1 to 100, 1 to n, or a to b; nothing over 1000000 or when a is over b |
| `suggest`, `played`, `ptrcopy` | | 0x0833, 0x0693, 0x06E8 |
| `eval` | `FUN_14063f210` | runs the line as Lua, an error to the Debug channel (3) |
| `str <text>`, `strq <quest> <text>` | `FUN_14063e8a0`, `FUN_14063ebd0` | the text formatted, to the Debug channel |
| `Follow` | `0x14063b980` | `DAT_140c89da0` vtable `+0x40` with 0 `[unproven]`. Not built. |
| `autoexec ["<file>"]` | `FUN_14063ba20` | runs a file's lines as commands (§8.1). Not built. |

### 8.1 `/autoexec` `[code]`

The file is what stands between the line's first and last `"`, as it is, wherever that is; without them `autoexec.scs` in the
process's current directory, else in the directory above (`FUN_14063d850`). One that cannot be read is the one line "File
not found". Its lines (`FUN_14063d680`) go to `FUN_14011b780` one by one, 16 ms apart (`FUN_14063d450`); `/wait [<ms>]`, 1000
without a number, is the time to the next instead (`FUN_14063d320`).

Openstar does not build it: the client reads any file the line names, and otherwise beside the game, not in the user's
folder.

## 9. Open

- **PROVISIONAL**: the test of `unit + 0xd50` in `loc`; which unit is found of several with one name; which way `gmoney`'s sign
  goes.
- `Follow`'s callee: the object at `DAT_140c89da0` is made at run time.
