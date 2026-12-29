---
title: Apollo events the client fires for units, items, money, death and loot
status: derived
date: 2026-12-22
client_functions:
  - FUN_1400ea3e0
  - FUN_1404218a0
  - FUN_140456880
  - FUN_14047dcf0
  - FUN_14055b150
  - FUN_1403d9590
  - FUN_14045ef50
  - FUN_1403c1080
  - FUN_140425850
  - FUN_140425910
  - FUN_140429cb0
  - FUN_1403d9a60
  - FUN_1400a8020
  - FUN_1403b8060
  - FUN_1403c74d0
---

# Apollo events the client fires for units, items, money, death and loot

Where the client fires the events the stock addons wait for. Every event goes out
through `FUN_1400ea3e0(uiManager, name, format, args...)`, with the UI manager at `world + 0x7340`. The format
string names the arguments in order: `U` a unit (from its id), `S` a string, `i` an integer, `b` a boolean, `f` a
float, `T` a table the caller built on the Lua stack, `Q` a quest, `O` / `o` an item, and an empty string for no
arguments. The formats below are read from the binary at each call `[code]`.

A row marked *(by address)* names the message handler the firing code sits inside going by its address alone: the
code between was not read, so treat the trigger as **PROVISIONAL** until it is.

## 1. Units

| Event | Format | Fired from | When |
|-------|--------|------------|------|
| `UnitCreated` | `U` | end of the unit's set-up, `FUN_140456880` (`0x140457f6e`), from 0x0262 RegisterWorldUnit | always, except for a unit whose `unit + 0x54 > 1` that is neither the player's target (`player + 0x108`) nor one `FUN_14045a950` accepts |
| `UnitCreated` | `U` | `FUN_14047dcf0(unit, 0)` | `unit + 0x54` goes from 2 back to 1; not for the player's own unit |
| `UnitCreated` | `U` | `FUN_14055b150`, the target change | the new target has `unit + 0x54 > 1`, unless GameFormula 0x303's value is 0 and `FUN_14045a950` refuses it |
| `UnitDestroyed` | `U` | `FUN_1403d9590`, the world's unit removal (0x0355 UnitDestroy, 0x08A5, a world change) | always |
| `UnitDestroyed` | `U` | `FUN_14045ef50` | before it calls the removal, so a unit removed this way is announced twice |
| `UnitDestroyed` | `U` | `FUN_14047dcf0(unit, 1)` | `unit + 0x54` goes from 1 to 2, unless it is the player's target |
| `UnitDestroyed` | `U` | `FUN_14055b150` | the old target has `unit + 0x54 > 1` and `FUN_14045a950` refuses it |
| `UnitNameChanged` | `US` | `0x14045b4b6` in `FUN_14045b030` | the unit had a name and gets another: spell effects 82 and 99 ([spell-effects.md](spell-effects.md) §2.2); its other callers were not read |
| `UnitLevelChanged` | `U` | `FUN_14045ffd0`, which sets the unit's level (`unit + 0x38`); `0x140460215` in `FUN_140460070`, which sets its scaled one (`+0x3c`) | always; a new level of the player's own fires `StanceChanged` first when they have a class object (`world + 0x6d90`), a scaled one has every item of theirs rebuilt (`FUN_14056a430`) first |
| `UnitGibbed` | `U` | `0x1405d7fe5` in `FUN_1405d79f0` | a critical hit kills the unit and tears it apart ([creature-presentation.md](creature-presentation.md) §5.2) |
| `UnitMemberOfGuildChange` | `U` | `FUN_140584240`, 0x04D4 UnitGuildMembershipsUpdate | on the message |
| `UnitTextBubbleCreate` | `USbf` | `FUN_140475fd0`, `0x140476211` | a unit's speech bubble ([creature-presentation.md](creature-presentation.md)) |
| `UnitTextBubblesDestroyed` | `U` | `0x140476389` in `FUN_1404762c0` | the bubble is culled or over |
| `UnitActivationTypeChanged` | `U` | `FUN_14046c300`, `FUN_140479200` | the unit's activation row (`unit + 0x1908`) changed ([interaction.md](interaction.md) §1) |
| `UnitMiniMapMarkerChanged` | `U` | `0x1403ede16`, 0x088A UnitMiniMapMarkerChanged | on the message |
| `UnitMiniMapMarkerChanged` | `U` | `0x1403edece`, 0x08AC UnitVisibility | on the message, for a creature with a `tradeskillHarvestingInfoId` (`def + 0xa8`) |
| `InteractiveUnitChanged` | `US` | `0x140397584` in `FUN_1403971c0` | the choice of the unit to interact with changed ([interaction.md](interaction.md)) |
| `UnitEvaded` | `UUiS` | `FUN_1403db920`, 0x0897 UnitEvaded | on the message |

`unit + 0x54` is the unit's stealth state: 1 is shown and 2 hidden, which `FUN_14047dcf0` sets while it fades the
model (`spec/protocol/0x08F5-UnitStealth.md`). So a unit going into stealth is
announced as destroyed and one coming out as created, and a hidden unit that becomes the target is announced as
created. `FUN_14045a950(player, unit)` is the disposition ([creature-presentation.md](creature-presentation.md) §3.4), and it
"accepts" a unit that is not hostile (a result other than 0) `[code]`.

## 2. Death

| Event | Format | Fired from | When |
|-------|--------|------------|------|
| `ShowResurrectDialog` | `T` | `FUN_140425850`, called by `FUN_1403c1080` (0x01B3 PlayerControlState) at `0x1403c1310` | on every 0x01B3: the dead branch stores the timers at `world + 0x1b48..0x1b78` first, and the alive branch (`0x1403c12c3`) falls through to the same call, which is how the dialog closes on a revive |
| `UpdateResurrectDialog` | `T` | `FUN_140425910`, 0x01AB ResurrectOptions | only while the player's unit is dead; the message is ignored with no player unit (`0x1403ee11c`) |

Both pass the table `GameLib.GetPlayerDeathState` returns (`FUN_14050e830`). `ForceResurrect` and `ScriptResurrect`
are never fired: `spec/rules/death-and-resurrection.md` shows the names are only string tokens. The condition
`FUN_1403c1080` tests before the dead branch is in that spec.

## 3. Throttled events

The UI manager holds a row of timers built by its constructor `FUN_1404218a0`, each 0x88 bytes with a callback that
fires one event with no arguments. A timer holds the clock of its window's start (`+0x00`, built as now less the
interval), the firings in that window (`+0x04`), the length of a window (`+0x08`), the firings a window allows
(`+0x0c`, 1 on every timer here), the interval in milliseconds (`+0x10`, equal to `+0x08`) and the armed state
(`+0x50`). Game code asks for the event by passing the timer's address to `FUN_1400a8020` `[code]`:

- while the timer is armed, nothing happens;
- an interval or more after the last firing, the callback runs at once;
- else the timer is armed for the end of that interval, where it calls `FUN_1400a8020` again, which fires.

So a first request goes out at once and further ones within the interval make one more firing when it ends.
`crates/lua/src/ui_throttle.rs` does the same.

| Timer (`uiManager +`) | Interval | Event | Requested by |
|-----------------------|----------|-------|--------------|
| `0xe88` | 200 ms | `UpdateInventory` | 0x0111 ItemAdd, 0x0148 ItemRemove, 0x017F ItemStackCount (their specs), 0x0568 ItemSwap, 0x0569 ItemMove, 0x0199 SupplySatchelCount *(by address)* |
| `0xf10` | 50 ms | `HazardUpdated` | 0x0109 HazardNotify, action 2 (`FUN_1404a6560`) |
| `0xf98` | 50 ms | `RefreshHealthShieldBar` | not traced |
| `0x1020` | 50 ms | `PlayerCurrencyChanged` | `0x14000b6bf`, `0x1403b591c`, `FUN_1404550d0`, 0x048D GuildCurrencyAndInfluenceUpdate when the War Coins changed (`FUN_14057cce0`); the first three were not read |
| `0x10a8` | 200 ms | `AccountCurrencyChanged` | `0x140037511`, not read |
| `0x1130` | 50 ms | `MoneyTradeLimitChanged` | `0x14000b6bf`, 0x0919 PlayerCounterUpdate (type 30) |
| `0x11b8` | 1000 ms | `Group_Updated` | 0x0414, 0x0462, 0x0466, 0x0467, 0x0468, for the primary group |
| `0x1240` | 50 ms | `PersonaUpdateCharacterStats` | 0x0568 ItemSwap, 0x0569 ItemMove, 0x093A UnitProperties, `0x140192440`, `0x1405b5070`, `0x1405b82a0` |
| `0x12c8` | 200 ms | `UpdateRewardProperties`, with a table (§4) | `FUN_1404297c0`, 0x092C RewardProperties |
| `0x1350` | 1000 ms | `WarplotBattleStateChanged` | 0x0958 WarplotBattleStateUpdate |
| `0x13d8` | 1000 ms | `MatchingEligibilityChanged` | 0x05B8 MatchingEligibilityUpdate |

`AppearanceChanged` and `BonusEventsChanged` have timers of the same kind further on.

## 4. Items, level and abilities

| Event | Format | Fired from | When |
|-------|--------|------------|------|
| `ItemAdded` | `oiiO` | `FUN_1403b8060`, called by 0x0111 ItemAdd and 0x017F ItemStackCount (`0x1403c0c16`) | item data, how many were gained, the reason, and the item instance (the pointer the item-data row at `+0x08` of the same holder belongs to; no stock handler reads it); not for reason 49. It also calls the loot channel (`FUN_140427fa0`) |
| `ItemRemoved` | `oii` | `FUN_1403b8250` (`0x1403b82be`), 0x0148 ItemRemove and 0x017F ItemStackCount | item data, how many went, the reason: any but 24, so also 49, which `FUN_1403b8380` gives for the item a new one replaces (`FUN_1403b7d40` with 0x31) `[code]` |
| `ItemSentToCrate` | `oii` | `FUN_1403b8250` (`0x1403b8294`) | in place of `ItemRemoved` for reason 24 |
| `ItemModified` | `O` | `FUN_1403b85a0` (0x056B ItemInstanceData), `0x14056ab66`, `0x14056ac56`, `0x14056acef` | the item instance, after it is rebuilt (`FUN_14056a430`) |
| `ItemDurabilityUpdate` | `Oi` | `FUN_1403b9690`, 0x01A7 ItemDurability | on the message; the durability in points before it |
| `BuybackItemsUpdated` | no args | 0x00BC BuybackItemList, 0x00BA BuybackItemAdded, 0x00BD BuybackItemRemoved (`0x1403b89e7`) | on the message; not for a 0x00BD whose id is unknown |
| `PlayerLevelChange` | `iii` | `FUN_1403d9a60` (0x0938 UnitStatInteger, stat 10), `FUN_14045edd0` | the player's level fell: at once; it rose: 2 s later, then 0x07A5 is sent. Level, `attributePointsPerLevel`, `abilityPointsPerLevel` |
| `UI_EffectiveLevelChanged` | `i` | `FUN_140429cb0(uiManager, which, ...)`, called by `FUN_1403d9a60` for the player | stat 11: the scaled level |
| `SprintEnergyUpdated`, `DashEnergyUpdated` | amount, maximum | the same function, which also fires `UI_HealthChanged` | stats 2 and 9. The maximum is the float at `unit + 0x60c` (property 9) and `unit + 0x6f4` (property 38), as `Unit:GetMaxResource(0)` / `(7)` |
| `SprintStateUpdated` | `b` | `FUN_14053dd00`, `FUN_140561ad0` | the player's own cast of the spell `GameFormula` 415 names at the mount state starts or is removed; row 1227's spell only while `player.moveSpeed` is 1 (`key-bindings.md` §6.7) |
| `PlayerMovementSpeedUpdate` | `i` | `FUN_1404dafb0`, by the 0x063B sender | `player.moveSpeed` changed in the world; its new value |
| `AbilityBookChange` | no args | 0x01A0 AbilityBook *(by address)*, 0x017B AbilityUpdate, 0x0169 AbilityPoints, 0x00B2 ActionSetCacheClear, 0x0111 ItemAdd to location 4 (`0x1403b7894`; not for reason 49) | on the message |
| `UpdateRewardProperties` | `T` | `0x140429c52`, throttled (§3) | a list of `{ eRewardProperty, nObjectId }` for what 0x092C changed |
| `ExperienceGained` | `iUSii` | `FUN_1403c8760`, 0x01AC ExperienceGained | on the message ([its spec](../protocol/0x01AC-ExperienceGained.md)) |
| `CombatMomentum` | `iiS` | `0x1403c7969` (`FUN_1403c76d0`), `0x1403c7e0c` (`FUN_1403c7ac0`) | 0x0919 types 23 to 28 ([its spec](../protocol/0x0919-PlayerCounterUpdate.md)) |

Seen in a live session on the test server (2026-12-23; which client was run is not recorded): credits added give
`PlayerCurrencyChanged`; an item added
`ItemAdded(data, 1, 21, instance)` then `UpdateInventory`; its deletion `ItemRemoved(data, 1, 15)` then
`UpdateInventory`; a durability change `ItemDurabilityUpdate(item, points before)` for each item and
`PersonaUpdateCharacterStats`; a level gained `PlayerLevelChange(level, 0, 0)` 2 s after the stat. `ItemModified` comes before
`ItemAdded` for an item the constructor (`FUN_140569c90`) builds something for: once for gear with rune slots (81281, a `rune_count` of 1),
twice for a crafted item, never for the others (checked against the real client on 2026-12-29). **PROVISIONAL**: by
`FUN_14056aa20` for `unknown_70` or `multipliers` and by `FUN_14056aba0` for `runes`; the constructor is not read.

## 5. Quests

| Event | Format | Fired from |
|-------|--------|------------|
| `QuestStateChanged` | `Qib` | `FUN_1404261e0`, called by 0x035C QuestState *(by address, with the message's own state: a quest without objectives comes as 1 although `Quest:GetState` is 2 at once)* and 0x0176 ContextSpellShortcut (`FUN_1403b9fb0`, a quest's) |
| `QuestObjectiveUpdated` | `Qib` | `FUN_140426240`, called by 0x0361 QuestObjectiveProgress and 0x0176 (an objective's) |
| `QuestFloater` | `USQ` | `FUN_140430b90`, called by `FUN_140551170`, `0x14055153f` |

The integer is the quest's state or the objective's index. The boolean of `QuestStateChanged` is whether the quest's
`subMissionPathType` (`Quest2 + 0x12c`) is below 4 (`0x140426208`), and `QuestObjectiveUpdated`'s is the same (`0x140426268`)
`[code]`. A contract (`Quest2.flags` 0x80000) fires
`ContractStateChanged` / `ContractObjectiveUpdated` instead (`"Bi"`, `0x1405fb788` / `0x1405fb8a0`, and `FUN_1403b9fb0` for
0x0176): the `Game.Contract` and the same integer, without the boolean `[code]`. `ContractGoodQualityChanged` (`"BB"`) is
[0x0252](../protocol/0x0252-ContractGoodQualityChanged.md)'s.

## 6. World entry

| Event | Format | Fired from |
|-------|--------|------------|
| `ChangeWorld` | no args | `FUN_1403b6de0`, 0x00AD WorldEntryPrepare for a player already in a world, after `PendingWorldRemovalCancel` and `P2PCancelTrade(1)` |
| `ZoneCompletionUpdated` | `i` | `FUN_1403c74d0`, 0x0061 WorldEntered, before `PlayerEnteredWorld`: the `MapZone` id that the search (`FUN_140448be0`, [map-zones.md](map-zones.md) §3) finds for the current world, the world's `WorldZone` (`world + 0x7150`) and the player's position; nothing when it finds none. Also fired as a zone's counts change |
| `PlayerEnteredWorld` | no args | `FUN_1403c74d0`, 0x0061 WorldEntered |
| `PlayerChanged` | no args | `FUN_1403b5ad0`, 0x019B AssignLocalPlayer |
| `LogOut` | no args | `FUN_1403b6a80`, 0x0594 LeaveWorld back to the character screen (its spec has the reasons that are not) |
| `CharacterCreated` | no args | 0x025E CharacterInitialize, see `spec/rules/ui-lifecycle.md` |
| `ResolutionChanged` | width, height | `0x140539568`, `0x14053ac4a` |

`SetPlayerPath` (no args, `0x1403eccc3`) and `PVPDeathmatchPoolUpdated` (`0x1403efa5d`) are fired inside the message
dispatcher's own body (`FUN_1403ec6a0`). `SetPlayerPath` is 0x06BC PathInitialization's: its case (`0x1403ecc9b`),
taken only with a player unit, calls the handler `FUN_1404927d0` and fires the event straight after it `[code]`. `PVPDeathmatchPoolUpdated` ("ii", the lives left to team 1 and team 2) is 0x05E5's, whose case (`0x1403efa1f`)
stores both and fires it `[code]`.

Seen in the same session: a teleport to another world gives `PendingWorldRemovalCancel`,
`P2PCancelTrade(1)`, `ChangeWorld`, `PlayerChanged`, `PlayerPathRefresh`, `SetPlayerPath`, `ZoneCompletionUpdated`,
`PlayerEnteredWorld`; `CharacterCreated` comes only at the first entry.

## 7. Vendor and loot

| Event | Format | Fired from |
|-------|--------|------------|
| `InvokeVendorWindow` | `U` | 0x090B VendorItems (`FUN_1403db9a0`) with `open_window`, for the player's interaction; `VendorItemsUpdated` (no args) after it, and for each later 0x090B |
| `ShowBank`, `MailBoxActivate` | no args | `FUN_1403a71f0`, the interaction change (0x0237 InteractionClose, 0x07EA SetInteraction) |
| `CloseVendorWindow` | no args | `FUN_140426ac0`, which then ends interaction 0x31 through `FUN_1403a71f0` |
| `ChannelUpdate_Loot` | `iT` | `FUN_140427fa0`, called by `FUN_1403b8060`, 0x0199, 0x00DD LootCurrencyNotice and 0x08A6 LootItemNotice *(by address)*, `FUN_140610a50`, `FUN_140659b00` |
| `LootTakenBy` | `T` | `FUN_140427d40`, 0x08A5 UnitDestroyedByEvent |
| `LootRollSelected`, `LootRollPassed` | `T` | 0x08A2 LootRollChoiceNotice *(by address)* |
| `LootRoll` | `T` | 0x08A3 LootRollResult *(by address)* |
| `LootRollWon`, `LootRollAllPassed`, `LootAssigned` | `T` | `0x1403db706`, after 0x08A3's handler *(by address)* |
| `LootBindcheck` | `T` | `FUN_140430e00`, 0x011C LootBindCheck |
| `CanVacuumChange` | `b` | `0x1403e86c8`, in the world update `FUN_1403e85d0`, when the flag `world + 0x66e0` changes (what sets it is **PROVISIONAL**, see `crates/lua/src/loot.rs`) |
| `ChannelUpdate_Crafting` | `iT` | `0x140428260`, called by `FUN_1403b8060` for an item gained with reason 17 |

The tables these pass were not read; these keys are the ones the stock addons read (ChatLog, LootConfirm,
LootNotificationWindow, MasterLoot, NeedVsGreed) [lua]:

| Event | Table |
|-------|-------|
| `ChannelUpdate_Loot` 1 (`Item`) | `itemNew`, `nCount`, and `unitLooter` for what another player got |
| `ChannelUpdate_Loot` 2 (`Currency`) | `monNew`, `monSignatureBonus`, `monEssenceBonus` |
| `ChannelUpdate_Loot` 3 (`ItemDestroy`) | `itemDestroyed` |
| `ChannelUpdate_Crafting` 1 (`Item`) | `itemNew` (**PROVISIONAL**: `nCount` is passed too) |
| `LootTakenBy` | `nLootId`, `itemLoot`, `unitLooter` |
| `LootBindcheck` | `nLootId`, `itemDrop` |
| `LootRollSelected` | `nLootId`, `strPlayer`, `itemLoot`, `bNeed` |
| `LootRollPassed`, `LootAssigned` | `nLootId`, `strPlayer`, `itemLoot` |
| `LootRoll` | `nLootId`, `strPlayer`, `itemLoot`, `bNeed`, `nRoll` |
| `LootRollWon` | `nLootId`, `strPlayer`, `itemLoot`, `bNeed` |
| `LootRollAllPassed` | `nLootId`, `itemLoot` |

The Vendor addon takes the vendor from `InvokeVendorWindow(unit)` and then asks the unit for its lists. The entries of
`Unit:GetVendorItems`, `GetBuybackItems` and `GetRepairableItems` have keys of these [lua], the vendor's all of them but `idLocation`:
`idUnique` (0x090B's index, the buyback id), `idLocation` (repairs), `eType` (`Item.CodeEnumLootItemType`), `idItem`,
`strName`, `strIcon`, `itemData` or `splData`, `nStackSize`, `nStockCount` (0 for no limit), `idGroup`, `idPrereq`,
`bMeetsPreq`, `bIsSpecial`, `bFutureStock` and `tPriceInfo`: for each of two prices, `nAmount1`, `monPrice1` and one of
`eCurrencyType1` with `eAltType1` (0 and 0 for no price, `FUN_140659eb0`), `itemExchange1` or `eAccountCurrencyType1`.
`GetBuybackItems` lacks `eType`, `idGroup`, `idPrereq`, `bIsSpecial` and `bFutureStock`, and its `nStockCount` is 1. `GetRepairableItems` (`FUN_14065f740`) has only
`idLocation`, `idItem`, `nStackSize` and `nStockCount` (1), `bMeetsPreq` (true), `tPriceInfo` (the second price 0 credits),
`itemData`, `strIcon` and `strName` (checked against the real client on 2026-12-29). `GetVendorGroups` gives
`{ idGroup, strName }`.
