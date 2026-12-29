---
title: The Costume Window (3D models inside windows)
status: partial
date: 2026-12-29
client_functions:
  - FUN_1400c9c30
  - FUN_1401e6820
  - FUN_1404670b0
  - FUN_1404846c0
  - FUN_14017ecd0
  - FUN_1404f4bc0
  - FUN_1404f54f0
  - FUN_1404f5840
  - FUN_1404f5960
  - FUN_1404f59a0
  - FUN_1404f5aa0
  - FUN_1404f6060
  - FUN_1404f6590
  - FUN_1404f6670
  - FUN_1404f6750
  - FUN_1404f6810
  - FUN_1404f68d0
  - FUN_1404f69b0
  - FUN_1404f7f50
  - FUN_1404f83d0
  - FUN_1404f8870
  - FUN_1404f8a40
  - FUN_1404f8b00
  - FUN_1404f8bb0
  - FUN_1404f8d00
  - FUN_1404f8d90
  - FUN_1404f8ea0
  - FUN_1404f9000
  - FUN_1404f90c0
  - FUN_1404f9190
  - FUN_1404f9260
  - FUN_1404f92a0
  - FUN_1404f9360
  - FUN_1404f9390
  - FUN_1404f9580
  - FUN_1404f9970
  - FUN_1404f9ca0
  - FUN_1404f9ff0
  - FUN_14057aa00
  - FUN_1401e5bc0
  - FUN_1404fa0b0
  - FUN_1404fa200
  - FUN_1404fa280
  - FUN_1404fa760
  - FUN_1404fe4a0
  - FUN_1404fe990
  - FUN_1404ff5b0
  - FUN_1404ffdd0
  - FUN_1404fffb0
client_tables:
  - Creature2.tbl
  - Creature2DisplayGroupEntry.tbl
  - Creature2DisplayInfo.tbl
  - Creature2OutfitGroupEntry.tbl
  - DyeColorRamp.tbl
  - GuildStandardPart.tbl
  - Item2Type.tbl
  - ItemColorSet.tbl
  - ItemDisplay.tbl
  - ItemSlot.tbl
  - ModelAttachment.tbl
  - ModelCamera.tbl
  - ModelSequence.tbl
---

# The costume window

`Apollo.CostumeWindow` (vtable `0x140b69f70`, Lua method table `0x140c59430`, 55 methods) shows a 3D model in a
window: the Character window's paper doll, the Holo-Wardrobe, the Collectibles' mounts and pets, the quest contacts and
the unit frames' portraits. Read from the decompilation of build 16042 (`[code]`), the tables and models (`[table]`),
the stock addons (`[lua]`, `[xml]`) and captures of the real client (`[capture]`). What is not read is in §7.

**The form** (`FUN_1404f7f50`) `[code]`: `DisableRotate`, `DisableZoom` and `DrawClientSprite` are bits 0, 1 and 2 of the
class flags `+0x298` (the names at `0x140b0fa30`); then `Camera` (`+0x820`), `Overlay`, `Mask`, `Animated` (`+0x414`),
`Quality` (`+0x420`), `Frame` (`+0x41c`) and `Speed` (`+0x424`). The constructor `FUN_1404f4bc0` begins with the camera 1
(`Portrait`), the sequence 7864 (§4) and 1 for `Quality` and `Speed`. `FallbackCamera`, which the TargetFrame's form gives
two of its CostumeWindows `[xml]`, is an attribute of the `ModelWindow` (`FUN_14017ecd0`): a CostumeWindow does not read it.

Implemented in `crates/ui/src/costume.rs` (state, mouse), `crates/lua/src/costume_window.rs` (natives),
`crates/client/src/preview.rs` (which model) and `crates/client/src/scene/preview.rs` (rendering).

The class's own vtable slots `[code]`:

| Slot | Function | |
|---|---|---|
| `+0x10` | `FUN_1404f54f0` | deleting destructor (the destructor is `FUN_1404f5530`) |
| `+0xd0` / `+0xd8` | `FUN_1404f5840` / `FUN_1404f5960` | by what they do the graphics device's loss and return: the textures blanked and marked to be made again, the picture marked to be drawn again (`+0x410`) |
| `+0xe0` | `FUN_1404f6060` | per frame, with the seconds passed |
| `+0xe8` | `FUN_1404f6590` | paint |
| `+0x138` / `+0x140` / `+0x148` | `FUN_1404f6750` / `FUN_1404f6810` / `FUN_1404f68d0` | mouse moved, button down, button up |
| `+0x150` | `FUN_1404f6670` | mouse wheel |
| `+0x180` | `FUN_1404f59a0` | laid out: the client rect's size to `+0x428` / `+0x42c`, their ratio to `+0x430`, new targets (`FUN_1404ffa00`) |
| `+0x230` | `FUN_1404f83d0` | the Lua metatable `Apollo.CostumeWindow` |

## 1. Drawing `[code]`

The window's paint `FUN_1404f6590` draws only a texture, `window + 0x860`, `+0x428` x `+0x42c` pixels large, over the
window (renderer `+0xf0`). While `+0x410` is set it first calls `FUN_1404ff5b0`, which renders it:

1. The model goes into the texture behind `+0x850`, through the preview scene `+0x870`: its camera is set from the
   matrices `+0x440`, `+0x480` and `+0x4c0`, and it is drawn with `+0x4d0`, `+0x4c0` and `+0x510`. Bit 2 of the
   class flags `+0x298`, `DrawClientSprite`, passes the texture `+0x868` too: the window's own sprite (`+0x318`) at the
   window's size. It is set on the four windows with a backdrop `[xml]`.
2. `+0x860` is cleared to (0, 0, 0, 0), and one quad is drawn into it with the textures `+0x848`, `+0x850` (the model)
   and `+0x858`, its alpha the window's opacity (`FUN_1400c9c30`).

So a window shows what is behind it around the model, and the model is cut out by a mask. The forms name a sprite
(`BasicSprites:WhiteCircle`) or a texture file for `Mask`, and leave `Overlay` empty wherever it is set `[xml]`.
Per frame `FUN_1404f6060` draws the sprite `+0x828` into the texture `+0x848` and the sprite `+0x830` into `+0x858`,
each at the window's size, once it is loaded. Without a sprite `+0x848` is one texel of 0 and `+0x858` one of
0xff000000: what is left out must change nothing, so `+0x848` is the overlay and `+0x858` the mask, which cuts by its
alpha. **Openstar** cuts out by a mask that is a sprite; a texture file as mask cuts nothing (the ones the forms name
are plain white fills but one), and the overlay is not drawn.

The model is drawn again (`FUN_1404fe4a0`, then `+0x410` set) every frame while the window is `Animated` (`+0x414`),
and otherwise only after something sets `+0x410`: `SetCamera`, `SetZoom`, `ResetZoom`, `ResetSpin` and the wheel do, a
drag and a spin do not. No stock window that is not animated takes the mouse, so Openstar draws all of them every frame.

## 2. Which model

| Native | Model |
|---|---|
| `SetCostume(unit [, sheathed])` `0x1404f8a40` | the unit's, in what it wears; nil for none. True if it took |
| `SetCostumeToCreatureId(id)` `0x1404f8b00` | the `Creature2` row's (`FUN_1404f7960`) |
| `SetCostumeToRaceGender(race, sex)` `0x1404f9390` | a race's body with no items or customization (`FUN_1404f7040`) |
| `SetCostumeFromCostumeWindow(wnd)` `0x1404f9970` | the player's, customized as the other window's (below) |
| `SetCostumeToGuildStandard(tStandard)` `0x1404f9580` | the guild banner (below) |

- A unit whose `Creature2.creature2DisplayInfoIdPortraitOverride` is not 0 is shown by that display
  (`FUN_1404670b0`, [nameplate-placement.md](nameplate-placement.md) §5) `[code]`.
- A creature's display and outfit come from its `creature2DisplayGroupId` and `creature2OutfitGroupId`: the client
  draws one of the group's entries by weight: a random number from 1 to the sum of the weights, and the first entry
  whose running sum reaches it (`FUN_1404846c0`) `[code]`. **PROVISIONAL**: each `SetCostumeToCreatureId` draws anew.
- The display's `assetTexture00..05` go into the model's texture slots `modelTextureId00..05`. The Arctic Shredder
  (creature 73309, display 38270) is the plain skiff model with a texture in slot 1; without it the model shows its
  own miner's paint `[table][capture]`.

**The guild banner** (`0x1404f9580`, `FUN_1404f75d0`) `[code]`: the model `Art\Prop\Custom_Banners\Models\PRP_HoloBanner_000.m3`
through the camera 5 (`Paperdoll`). Each layer of the standard, `tBackgroundIcon`, `tForegroundIcon` and `tScanLines`, with a
`GuildStandardPart.tbl` row puts the row's `itemDisplayIdStandard` in the slot of the display's `Item2Type` (52 to 56), dyed: the
word has bit 31 whatever the layer's three colours are, and the `rampIndex` of each colour's `DyeColorRamp.tbl` row, 0 without
one (`FUN_14057aa00`). No such display has a dye map `[table]`. What is no table is a bare banner. `SetGuildStandardPart(tPart)`
(`0x1404f9ca0`) puts one layer on whatever model the window has.

The displays are crops for the regions `Guild_Main`, `Guild_Trim` and `Guild_Scanlines` (`ComponentRegion.componentMap` 2,
layout 1), and the model samples them in its texture slots 9 and 10 `[table]`. An atlas is composed (`FUN_1401e5bc0`) over a blank
that all atlases share (`+0x50` colour, `+0x58` normal, of the object at the atlas's `+0x10`), so the model's own colour map, the
picture of the first foreground icon, is not under the layers. **PROVISIONAL**: that the blank is clear; what makes it was not read.

**From another window** (`SetCostumeFromCostumeWindow`, `0x1404f9970`) `[code]`: the window is given the **player**
(`world + 0x78`) with its weapon sheathed, and is then customized as the other's figure is: the race and sex if they are others,
the value of every label, and the sliders. What the other window's model wears is not taken over. The client gives a slider's
`CustomizationParameter.tbl` id where `SetBone`'s place is meant, so the sliders end up on others; so do Openstar's. It answers
false without a window or a player.

What the model wears in this window only `[code]`. All of it goes to the window's costume (`+0x878`): its `+0x50`
takes a slot, an `ItemDisplay` and a dye word, its `+0x58` empties a slot.

- `SetItem(item)` (`FUN_1404fa0b0`): the item's slot (record `+0x17c`) and display (`+0x184`), in the colours of its
  `ItemColorSet` (`+0x188`) and its instance's dyes (`+0x88`), which `FUN_140445140` puts together.
- `SetItemDye(item, id1, id2, id3)` (`FUN_1404fa280`): the same for an item or a table of up to six, dyed with three
  `DyeColorRamp` rows' `rampIndex`. A channel whose id has no row takes the one of the item's `ItemColorSet`.
- `RemoveItem(slot)` (`FUN_1404fa200`).
- `SetAttachment(slot, itemDisplay)` (`FUN_1404fa760`): the display undyed; nothing if either is left out or negative.

The addons call these again after each `SetCostume` `[lua]`, and must: `SetCostume` (`FUN_1404f69b0`) makes a new costume,
or, for the unit the window shows already, keeps the model and gives its 72 slots what the unit's costume has in them
`[code]`. It leaves the camera, the zoom, the angle and the sequence as they are `[code]`; Openstar goes back to the stand
(`CostumeData::show`).

Where an item's model hangs is `FUN_1401e6820`'s, by its `ItemSlot` and the display's `item2TypeId` `[code][table]`:

| `ItemSlot` | `Item2Type` | `ModelAttachment` |
|---|---|---|
| 3 `ArmorHead` | any | 15 `HEAD` (no such display has an object model) |
| 7 `WeaponTool` | any | 3 `HAND_RT`, if the tool is equipped (costume `+0xc48`) and the weapon not sheathed |
| 65 `Mount` | 367 | 89 `BOARD` |
| 66 `MountFront` | 368 / 372 / 376 | 89 `BOARD` / 188 `MOUNT_FRONT` / 21 `FX_MISC01` |
| 67 `MountBack` | 369 / 373 | 89 `BOARD` / 189 `MOUNT_BACK` |
| 68 `MountLeft` | 370 / 374 | 89 `BOARD` / 190 `MOUNT_LF` |
| 69 `MountRight` | 371 / 375 | 89 `BOARD` / 191 `MOUNT_RT` |
| 20 `WeaponPrimary` | any | the costume's drawn points, `+0xc58` right and `+0xc5c` left, or its sheathed ones, `+0xc50` and `+0xc54` |

Types 367 to 371 are a hoverboard's parts, 372 to 375 a mount's and 376 a scanbot's. `HoverboardAttachmentPoint` is
slot 65 and `GetPreviewAttachSlot` gives 66 to 69 `[lua]`. A hoverboard is shown on an invisible creature (62426,
`Invisible_Character_Ground.m3`: bones and cameras, no vertices).

The weapon takes the sheathed points while its side's bit is set in the costume's `+0xc44` (2 right, 1 left) or a tool
is equipped, and none if `+0xc4c` is set too. `SetSheathed(b)` (`FUN_1404f8ea0`) sets or clears both bits, through the
costume's `+0xa8`; it sets them whatever `b` is for a Psyblade: `FUN_1404fffb0` gives the `item2TypeId` of the display in
slot 20 (0x22d without one), and 0x2e is the Psyblade's. `SetCostume` sets or clears them the same way `[code]`. Openstar
does so for a figure when it builds the model. The four points are the weapon's `Item2Type`'s ([spell-animation.md](spell-animation.md) §4.2). The Holo-Wardrobe shows a weapon by itself on an invisible creature of its type (72588 to
72593, `PRP_Store_WeaponCameraAttachments_000_*.m3`) without sheathing it, and these models have a camera and only the
points it can hang from: `CLAW_RT` 204 and `CLAW_LF` 203 for claws, `HAND_RT` 3 and `HAND_LF` 2 for pistols and shock
paddles, and 3 for a sword, a Psyblade and a heavy gun `[table][lua]`.

`ModelLoaded` fires on the window once its model is there: MountCustomization shows its loading symbol until then
`[lua]`. `FUN_1404fe4a0` raises it (window event 0x4f, `FUN_1400d4070`, by the names at `0x140c2c4d0`) when the costume has
become ready; the effects that waited for the model start then (`FUN_1404fe990`) `[code]`.

## 3. The camera

`Camera` (attribute) and `SetCamera(name)` name a `ModelCamera.tbl` row by `EnumName`. `SetCamera` (`FUN_1404f8870`)
keeps the row's id at `+0x820`, and changes nothing for a name no row has `[code]`. The models carry these cameras
themselves, under the row's id, each on a bone of its own `[table]`.

**Which camera** (`FUN_1404fe4a0`, each time the picture is made again) `[code]`:

1. The window's (`+0x820`); for a unit that is a hoverboard (`FUN_14047c060`: its `UnitVehicle.vehicleTypeEnum` is 4), 48
   in place of 2.
2. It is looked for on the body, then on the models hung on it, slot by slot.
3. Where none has it, another is looked for the same way: `Portrait` for `Datachron`; for a hoverboard
   `Paperdoll` for 48 and then `Target`. For any other camera nothing is: the picture keeps the camera it had.

**PROVISIONAL** in Openstar (`scene/preview.rs`, `model_camera`): the fallbacks are the form's `FallbackCamera`, then
`Portrait`, whatever the camera. The windows use:

| Id | Name | Used by |
|---|---|---|
| 1 | `Portrait` | a window that names none |
| 2 | `Target` | the unit frames |
| 4 | `Datachron` | the quest contacts |
| 5 | `Paperdoll` | Character, Holo-Wardrobe, mounts |
| 48 | `HoverboardTarget` | hoverboards |
| 49..54 | `Armor_Head` .. `Armor_Pants` | the Holo-Wardrobe's items |

The camera stands at its bone's skinning matrix applied to the origin and looks down its −Z, +Y up, as the PreGame
rigs' cameras do. `Human_M.m3`'s `Paperdoll` is at (0, 1.196, 7.30) with a field of view of 0.349 rad (20°). That is
the window's **vertical** field of view whatever its shape: the figure in the Character window (tall), the mount in
Collectibles and Commander Durek's portrait (square) then come out the size and in the place the real client shows
them `[capture]`.

At a model with none of these cameras Openstar looks from the front, at 20°, with its bounding sphere just in the window;
the client has no such view. (`FUN_1401dfee0` is no camera: it gives the costume the size of a pixel at the model's
distance.)

The zoom `+0x900` goes from 0 to 1 `[code]`: `SetZoom(z)` (`FUN_1404f92a0`) sets it, `ResetZoom()` (`FUN_1404f9360`)
clears it, and the wheel (`FUN_1404f6670`) moves it by 0.1 a message, up for a positive one, unless `DisableZoom`.

**What it does** (`FUN_1404f5aa0`) `[code]`. Only for the camera 5 (`Paperdoll`), when the costume's `+0x08` is not 1 (not
read; a creature display's is 0, [creature-presentation.md](creature-presentation.md) §2.2), and with `DisableZoom` only while the zoom is not 0. With `V` the camera's view, `T` where it puts
the model's origin, `P` where it puts the point (0, 0, 1), and `h` the height of the model's `CHEST` attachment (8), or
without one its box's height less 0.5 (`+0x904`), the origin goes to

    P / |P| × |T| × (1 − 0.7 zoom) − (0, 1, 0) × h × (1.1 zoom − 0.1)

in the view, so at 1 the camera is at three tenths of its distance and higher by `h`. **Openstar** has another zoom, for any
camera: nearer along its view, that much of the way to the model's centre, up to 0.9.

## 4. Playing and turning

- The model plays the `ModelSequence` at `+0x418`: `SetModelSequence(id)`'s (`FUN_1404f8d00`), or 278 `Default_Talk`
  for `PlayTalkSequence()` (`FUN_1404f8d90`) `[code][table]`. 7864, which it has to begin with and again after
  `StopTalkSequence()` (`0x1404f8dc0`), stands for none chosen, and `FUN_1404ffdd0` then plays 1543 `Camera_Stand` (150
  where a model lacks it, `FallBackID`) `[code][table]`. Through the camera 5, a figure of a player's race with its weapon
  drawn stands as its weapon has it, by the `item2TypeId` in slot 20 `[code][table]`:

  | `Item2Type` | Sequence |
  |---|---|
  | 45 | 452 `Pistols_Stand` |
  | 46 | 1455 `Psyblade_Stand` |
  | 51 | 94 `2H_Stand` |
  | 79 | 1322 `ShockPaddles_Stand` |
  | 204 | 7198 `HeavyGun_Stand` |
  | 348 | 1151 `Claws_Stand` |

  So the figure in the Character window, whose script calls `SetSheathed(false)` until its button is pressed `[lua]`, holds
  its weapon ready (checked against the real client on 2026-12-29). Openstar has the same table (`preview.rs`, `weapon_stand`).
- It plays at `Speed` (`+0x424`, 1), or at 0 unless `Animated` / `SetAnimated` (`+0x414`, `FUN_1404f8bb0`), and begins `Frame`
  (`+0x41c`, 0) ms in: they are the parameters 2 and 3 of the instance's play
  ([screen-model-stage.md](screen-model-stage.md) §2.2), with flag 2, so that it begins again though it plays already
  (`FUN_1404ffdd0`). A model that is not animated so stands at `Frame`. `SetFrame(n)` (`0x1404f8c60`) and `SetSpeed(n)`
  (`0x1404f8cb0`) set them and play it anew `[code]`. No stock form or script uses either.
- How far it is turned is one angle in radians, `+0x8f0`. `FUN_1404f5aa0` turns the camera about the model's Y axis by as
  much the other way, so a larger angle turns the model's front to the viewer's right `[code]`.
- `SetSpin(n)` (`FUN_1404f9000`) sets the angle to `n` whole degrees. It does not go on turning: the store's figures
  stand at 30 degrees `[code][lua]`. `ResetSpin()` (`FUN_1404f9260`) sets it to 0 and stops the toggled spins.
- `ToggleLeftSpin(b)` (`FUN_1404f90c0`) and `ToggleRightSpin(b)` (`FUN_1404f9190`) stop their spin (`+0x8e4`, `+0x8e8`)
  if it runs and else start it in place of the other, for 99 s if `b` is `true` and for 0.3 s otherwise (`+0x8ec`)
  `[code]`. So a button that calls it with `true` when pressed and `false` when let go turns the model while it is
  held. The left spin adds 1.6 radians a second and the right one takes them off, while the window is shown and has a
  model (`FUN_1404f6060`); the frame the time runs out in turns by the time past the end instead of the time left. The
  Character window's *rotate right* button toggles the left spin and the other way round `[lua]`.
- Any mouse button takes hold of the model (`+0x8fc`, `FUN_1404f6810`) unless `DisableRotate`, and
  the mouse then adds a radian for each quarter of the window's width it moves (`FUN_1404f6750`), counted from
  `+0x8f4`, which only the left button's press sets `[code]`.

## 5. The light

The preview scene (`+0x870`) has its own light, whose set-up is not read: none of the functions above builds it.
**PROVISIONAL**: Openstar lights creatures and figures with a white light from the front, its strength set so that the Arctic
Shredder comes out as bright as in the real Collectibles window. Pale skin and glowing armour come out near white in it.

Figures and the items hung on them go through all their materials' layers, as in the world. The layers matter: the first one
of `AMR_Raid_Spellslinger_002_Head` has no maps, its armour is on the second `[data]`.

## 6. The wardrobe's mannequins

The unlock window of the stock `Costumes` addon does not show the player. `Costumes:SetItemToWindow` calls
`SetCostumeToCreatureId` with 47305 for a male player and 56135 for a female one, then `SetCamera` and `SetItem` with the
piece `[lua]`. Whatever the player's race, these are the Human costumes 29204 and 30222: the race's skin, eyes and hair with
`CHR_Human_M_Face_Mannequin`, whose model `Mannequin_000` is a whole figure `[table]`. Each of its parts has the rank 14 (the
ears 16), above the body's 0 and the hair's 5 and below most gear's 20, and its texture is in no substitution slot `[data]`.
So by the rules of `docs/CHARACTERS.md` ("Which of two worn parts shows") a grey, bald figure wears the piece.

## 7. Not built

The paint of most hoverboards in a costume window: their displays name region crops (`skinColorMap`, `skinNormalMap`,
`skinDyeMap` with `Hoverboard_*` regions) for the model's texture slots 11 and 12. Openstar composes them for the board a figure
rides (`build_board_atlas`) but not for one hung on a creature's model, as the Collectibles window does, so such a board is white
there `[table]`.

These log once and do nothing:

- `SetToolEquipped(b)`.
- `SetVisualFromItem(item)` (`0x1404f9ff0`): when the item's record names a spell (`+0x11c`, `Spell4`), the effects on the model
  end and those of the spell's visual begin (window `+0x8b8`) `[code]`. Openstar draws no effects in costume windows.
- `SetOverlay(strSprite)` (`0x1404f89d0`), the sprite `+0x828` of §1: `FUN_1404f68e0` and the shader that puts the three textures
  together were not read.
- `SetQuality(n)` (`0x1404f8c10`): sets `+0x420`, 1 at first, and makes the targets anew (`FUN_1404ffa00`, not read).

No stock script or form uses the last three. Particle effects of the models are not drawn either.

`SetCostumeToActor` (`0x1404f9500`) and `SetItemsByCreationId` (`0x1404f9ee0`) are built: the second adds the row's items
without taking off what is worn, unlike the actor's (`FUN_14004adb0`) `[code]`.

## 8. Not read

What the functions above call, by what is still open:

- `FUN_1404ffa00` (the targets), and what `Quality` changes.
- What the costume's `+0x08` says, which stops the zoom when it is 1.
- `FUN_1404f7e80` (`SetMask`) and `FUN_1404f68e0` (`SetOverlay`): how a name becomes a sprite.
- `FUN_1401e6bf0` with what fills the costume's `+0xc50` to `+0xc5c`.
