---
opcode: 0x03F1
name: GiftPendingItemGroupToAccount
direction: C2S
client_functions:
  size: FUN_1400a0500
  write: FUN_1400a0550
  sender: FUN_140006e50
  uses: FUN_1400161d0, FUN_140085170, FUN_1404e5270
status: derived
date: 2026-11-18
---

# 0x03F1 GiftPendingItemGroupToAccount (C2S)

Gifts an unclaimed escrow group (`mgr+0x38`) to an account-level friend (`FriendshipLib` account friend ID). Wrapped inside C2S `0x038C` selector `0x13` (`19`) via `FUN_1400161d0`.

**Where in the flow:** pregame or in world (`AccountInventory.lua`): sent by `AccountItemLib.GiftPendingItemGroupToAccount(group_id, friend_account_id)` (`FUN_1404e5270` -> `FUN_140006e50`). Answered to sender by S2C [0x097D AccountPendingItemGroupRemove](0x097D-AccountPendingItemGroupRemove.md) + S2C [0x0970 AccountOperationResults](0x0970-AccountOperationResults.md) `{operation_type = 4 (GiftItem), result_code = 0}`, and delivers [0x0976 AccountPendingItemAdd](0x0976-AccountPendingItemAdd.md) to the recipient. See [_STORE.md](_STORE.md).

## Fields in wire order

174 fixed bits (`0xae`) plus 1 `wstring`:

| # | bits | type | name | meaning |
|---|---|---|---|---|
| 0 | str | wstring | `group_id` | `AccountPendingItemRecord.group_id` (`+0x00`, `FUN_140336040`) |
| 1 | 64 | u64 | `friend_account_id` | target account friend ID (`+0x08`) |
| 2 | 32 | u32 | `reserved_zero` | `0` (`+0x10`, zeroed in `FUN_140006e50`) |
| 3 | struct | ItemCharacterIdentity | `sender` | `{14-bit realm_id, u64 character_id}` of the active character (`+0x18..+0x27`, `FUN_140085170`; `{0, 0}` in pregame) |

## Behaviour

- **`FUN_140006e50`:** needs the player's unit, verifies `group_id` exists in `mgr+0x38`, populates `sender` from the unit's `+0x1a0`, and sends `0x03F1` on selector `19`. It asks nothing else `[code]`.
- The `AccountGiftItem` confirm button (16) refuses a group with an item that has `AccountItem.flags & 1` or `can_return_flag != 0` as it gets its data (`FUN_1405191f0`), for a friend of either kind; its click (`FUN_140519260`) sends this or [0x03F2](0x03F2-GiftPendingItemGroupToCharacter.md) `[code]`.
- **PROVISIONAL**: that `FUN_1404e5270` checks gift eligibility (`gifter_identity.character_id == 0`, `purchase_currency_type != 6`, `(AccountItem.flags & 1) == 0`) before it.

## Confidence and open questions

- **High confidence:** exact 174-bit + `wstring` layout (`FUN_1400a0500` / `FUN_1400a0550`), what `FUN_140006e50` asks, and selector `19`.
- **Unproven from client binary alone:** server-side purpose of `u32` `0` at `+0x10`.

## Evidence
