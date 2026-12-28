# Characters: appearance assembly and render issues

How a character's stored appearance becomes the figure on screen, and the rendering issues still open.

- [Appearance assembly](#appearance-assembly): the costume system, from the server's appearance list to models, the
  skin atlas and dyes.
- [Render issues](#render-issues): what differs from the real client, with the tools for chasing it.

# Appearance assembly

How WildStar turns a character's stored appearance into the models and textures that make up the visible figure (face,
eyes, ears, hair, tail, skin). This is the "costume" system. All table and field names are verbatim from the `.tbl`
files; the Human Male is the worked example.

## The short version

A character is **not** one mesh. It is a **base body M3** plus a set of **per-slot pieces**, each piece chosen by an
`itemDisplayId` and resolved through `ItemDisplay.tbl` into model(s) + texture(s). The base body (`Race.tbl` →
`Human_M.M3`) is only the torso and limbs with a bald head shell; the face, eyes, ears, hair and tail are separate
pieces, and the skin of all of them is one composited atlas.

## Where the per-slot choices come from

1. **At character select and in the world:** the server character summary's **`appearance` ItemVisual list** already
   carries the resolved choice per slot: `slot` (7b) + `display` = `itemDisplayId` (15b) + colour (14b) + dye (32b).
   For each one `ItemSlot` tells the body slot and `ItemDisplay[display]` the geometry and textures; no other table is
   needed.
2. **At the creation screen:** `CharacterCustomization.tbl` turns the chosen `(label, value)` pairs into the display of
   each slot, which then feeds the same assembly. `openstar_rules::customization` has these rules, the face's bone
   sliders and the slider codes (`spec/rules/character-customization.md`); `costume::customized::appearance` makes of
   such a figure what `costume::assemble_appearance` builds.

## The body slots (`ItemSlot.tbl`, EnumName)

Customization-relevant slots (the `Body*` block):

| id | EnumName  | piece                                   |
|----|-----------|-----------------------------------------|
| 24 | BodySkin  | skin colour/normal maps for the body    |
| 25 | BodyFace  | the head model (eyes/brows/mouth geo)   |
| 26 | BodyEye   | eyes                                    |
| 27 | BodyEar   | ears                                    |
| 28 | BodyHair  | hair                                    |
| 29 | BodyTatoo | tattoo/warpaint overlay                 |
| 30 | BodyTail  | tail (tailed races)                     |
| 31 | BodyHand  | hands                                   |
| 39 | BodyFacialHair | facial hair, jewelry               |
| 70 | BodyType  | no piece: a pose the body holds (below) |

(1–23 are armor/weapon/held slots; gear uses the same `ItemDisplay` resolution.)

## `ItemDisplay.tbl` (8737 records, 44 fields) — the resolver

The fields that matter for body pieces:

- `description` — human label, e.g. `CHR_Human_M_Skin_01`, `CHR_Human_M_Face_01`.
- `skinnedModel` / `skinnedModelL` — an M3 **skinned to the body skeleton** (the
  face/eye/hair/tail geometry). `L` = a lower-detail variant.
- `skinnedTexture0/1`, `modelTextureIdSkinned00/01` — textures for that model
  (often empty; the real texture is the skin*Map below).
- `objectModel` / `attachedModel` (+ `modelAttachmentIdAttached`) — a rigid model
  attached at a bone (used by some pieces / gear), vs the skinned path.
- `skinColorMap`, `skinNormalMap`, `skinMaskMap`, `skinDyeMap` — the **actual
  textures** to bind, e.g. `CHR_Human_M_Face_01_Color.tex`. For BodySkin (id 24
  display) these REPLACE the body's skin texture; for BodyFace they texture the
  head model.
- `armorColorMap` / `armorNormalMap` / `armorMaskMap` / `armorDyeMap` — same, for
  gear.
- `modelMeshId00..03` — **submesh gating**: which geometry group(s) to show for
  this piece (e.g. Face_01 → `modelMeshId00 = 12`). The body M3's 36 submeshes
  are no such groups but the parts of the body, which the pieces stand in for ("Which parts of the body show" below).
- `componentRegionFlags` — which atlas regions this display owns: a bitmask over
  `ComponentRegion` ids (below).
- `dyeChannelFlags`, `itemColorSetId` — dye/tint channels (colour14/dye32 from the
  ItemVisual drive these). See "Dyes" below.

### Worked example (Human Male)

- `ItemDisplay[5]` = `CHR_Human_M_Skin_01` (a **BodySkin**): no model; just
  `skinColorMap = ...\CHR_Human_M_Skin_01_Color.tex` + `skinNormalMap`. Replaces
  the body's skin texture.
- `ItemDisplay[135]` = `CHR_Human_M_Face_01` (a **BodyFace**):
  - `skinnedModel = Art\Character\Human\Male\Heads\Face_01.M3`
  - `skinColorMap = ...\CHR_Human_M_Face_01_Color.tex`
  - `modelMeshId00 = 12`

## A piece's file and skeleton

- **Path token.** `skinnedModel` is stored as `...\Heads\Face_01.M3`, but the file on disk is **`Face_01_Human_M.m3`**:
  the stem gets a `_{Race}_{M|F}` token before the extension (Race = the race folder's name, e.g. `Human`). The literal
  `Face_01.M3` does not exist (`costume::rewrite_skinned_path`, which reads race and sex from the path's own folders).
- **Skeleton of its own.** `Face_01_Human_M.m3` has 3641 vertices, 14 submeshes, 8 animations and **its own 38 bones**
  (the body has 177). Its raw vertices are at another scale (about 0.24 units wide, y 1.84 to 2.08, against the body's 17
  and up to 8.64), which the bones' bind poses take up. Its embedded material texture is a placeholder
  (`Art\Dev\BLANK_Grey.tex`); the real one is `ItemDisplay.skinColorMap`.

## How Openstar assembles it (`crates/client/src/costume.rs`)

- **A piece's bones follow the body's by name hash.** The u32 at bone record `0x08` is a per-bone name hash (`0` on
  unnamed helpers), identical in a body and its pieces (Aurin F thigh `0xA6CE75CE` in the body and in
  `AMR_Medium_Medium_002_Pants_Aurin_F`). `FUN_140300fd0` reads it, binary-searches the parent model's bones for it
  through the hash-sorted lookup at header slot `0x1A0`, and copies that bone's pose. The `KeyBoneId` at record offset
  `0x00` (`Bone.id`; **62 neck, 73 head**, at the same bind positions in a head and its body) is `0xFFFF` on armour's
  thighs, shins and arm chains, so it cannot stand in for the hash. The two skeletons share one bind space, so no scale
  fix-up is needed. `scene.rs` `piece_drivers` finds the body bone of each piece bone (one without a match takes its
  nearest ancestor's) and `attachment_skin` skins the piece with it; a piece with no vertex weights, as the Granok hair
  spikes and earrings, hangs whole on the head bone.
- **Skin is a composited atlas, not per-submesh textures (the component system).**
  - `ComponentRegion.tbl` names each region (`Skin_Head`, `Skin_Eye`, `Skin_Body`, …) and its `componentMap` (0 = skin,
    1 = armor, 2 = guild, 3 = hoverboard).
  - `ComponentRegionRect.tbl` gives, per `(componentLayoutId, regionId)`, the pixel rectangle that region occupies in a
    1024² skin atlas. The race's `componentLayoutId` comes from `Race.tbl` (`componentLayoutId{Male,Female}`; Human = 2).
  - Each source skin map ships **pre-cropped to exactly that rectangle** as a `<stem>.<RegionEnumName>.tex` sibling:
    `Skin_Head` = 704×384 = the `(320,640)-(1024,1024)` rect of layout 2, `Skin_Eye` = 192×128, `Skin_Body` = 320×1024.
  - A single model's UVs address the **whole atlas** (a head model's submeshes sample the eye, head and body rects, so a
    crop cannot be bound per submesh). `costume::build_skin_atlas` seeds colour and normal from the body model's embedded
    full-atlas skin maps, then lays each body visual's region crops into their rects: BodySkin first, then by
    `ItemDisplay.componentPriority` (face 10, eye 15, hair 20, jewelry 30). The finished atlas is bound to the body
    **and every piece**, colour → substitution slot 1, normal → slot 2.
  - **Coverage comes from the mask map**, not the colour map's alpha, which is one value per texture (0, 184 or 255). A
    visual with a `skinMaskMap` (hairline, brows, sideburns, jewelry, underwear) blends through the mask's red channel,
    and paints nothing in a region the mask has no split for; one without a mask replaces the regions it owns.
  - **A visual only paints the regions it owns.** A skin colour map ships a `.<Region>.tex` split for EVERY region (a hair
    map carries an opaque-black `Skin_Body`/`Skin_Arm` split; an eye map a black `Skin_Arm`), so two gates apply:
    1. **`componentRegionFlags`**, a bitmask over `ComponentRegion` ids: region `r` is owned iff bit `r` is set (eye
       `256` = bit 8 = `Skin_Eye`; Human hair `30` = bits 1, 2, 3, 4 = `FacialHair/Hair/EarHorn/Head`, *not* Body/Arm).
    2. **`Skin_Body` and `Skin_Arm` are BodySkin's (slot 24)** among the visuals without a mask, as some overlays' flags
       do claim them (Aurin hair `54` sets bit 5 = `Skin_Body`, and its split there is opaque black). Masked ones may draw
       there: the underwear, and the Aurin ear jewelry (`CHR_Jewelry_Exile_NN`, slot 39, whose only split is a masked
       `Skin_Body`).
  - **BodySkin composites opaquely.** Some races' base skin colour map has a **zero alpha channel** (Human F,
    `CHR_Human_F_Skin_01_Color`).
  - The eyeball submesh's native UVs point at the atlas eye rect, and `BodyEye` (slot 26, model-less) contributes the iris
    crop to `Skin_Eye` like any other visual.
- **Stem → crop resolution** is exact (`resolve_region_split`): `<stem>.<Region>.tex` via the case-insensitive VFS, with a
  `_{Race}_{Sex}` token inserted before the `_Color`/`_Normal`/`_Mask`/`_Dye` suffix for the races that store a token-less
  stem (`CHR_Eyes_Mask.tex` → `CHR_Eyes_Mordesh_M_Mask.*`).
- **Which submeshes show.** The active `modelMeshId` keys are held against the M3's geoset table
  (`costume::apply_geoset_gating`): one beard of the face model, one ear piece per Aurin jewelry variant (keys 22..30, 111
  and 112). Submeshes whose UVs are all one point are dropped (`costume::drop_placeholder_submeshes`): the Mordesh and
  Mechari bodies carry a bald stand-in head (submesh 0, anatomy 15, `BLANK_Grey`, every UV 0,0) that would lie over the
  face in the eye's colour.
- **Which parts of the body show.** A body is cut into parts, one submesh each, and a piece is cut the same way: the `u16`
  at submesh record `+0x22` numbers the part, alike in every race's body and in what is worn on it. Those seen: 1, 2, 5, 6,
  18, 19, 35, 36 the feet; 7, 8 the shins; 24, 25 the knees; 33, 34 the thighs; 27 the hips; 9, 37 the belly; 10, 85 the
  chest; 29, 30 the shoulders; 3, 4 the upper arms; 13, 14 the elbows; 20, 21 and 38, 39 the forearms; 22, 23 the palms;
  16, 17 the fingers; 26 the neck; 15 the head; 81 the scalp; 11, 12 the ears; 0 no part. **A piece's submesh is drawn
  instead of the body's of the same part** (`costume::hide_worn_over`, `Submesh::stands_in_for`); a part no worn piece has
  stays, bare or with the sleeve the armour's atlas paints on it. `ItemDisplay` has no say in it. Two more fields count:
  - `+0x24` (`u16`, 0 or 1; 1 in 792 of the 118,700 submeshes of the pieces): 1 = it lies over the part, which stays. The
    cuffs of `AMR_Arcane_Arcane_002_Gloves_Granok_M.m3` have it on the palms they do not cover; without it the hand has a
    gap. Of the parts Human F's gear has with 0, 0 to 1 % of the body's vertices are further than 8 cm from the piece, slot
    by slot; of those with 1, 35 % at the pants and 50 % at the helmets. `AMR_General_Invisible_000_Chest` and
    `AMR_Helm_HeadlessHat_000_Head`, there to hide the figure, name its parts with 0 and have next to no geometry.
  - `+0x26` (`u16`): a rank, 0 on the bodies (5 on Aurin M's scalp and one head part of Mechari M and Chua), mostly 20 on
    gear. A part of the body that ranks above the piece's stays: only Chua's head (5, with `+0x24` set, against the faces' 3).

  This is read off the files, not the binary, and so **PROVISIONAL**, as is that the piece wins at equal rank.
- **Which of two worn parts shows.** Of the submeshes of one part among all that is worn, those of the highest rank are
  drawn (`costume::hide_outranked`, `Submesh::outranks`); one with `+0x24` set hides none. The hair shows how it is meant:
  a hairstyle's scalp (81) is there three times, whole at rank 5 with no geoset, and cut for a hat at rank 20 under the
  `ModelMesh` keys 124 `Hat_Hair01` and 125 `Hat_Hair02` (174 of the 180 or so hair models). So:
  - a closed helmet, which has a scalp of its own (241 of the 383 head displays with a model at rank 20, others at 10 to
    30), hides the hair;
  - a hat whose `ItemDisplay.modelMeshId00..03` name 124 (53 of them, 38 with no scalp of their own) switches on the cut
    hair, which hides the whole hair. 125 is named by one test display alone;
  - goggles and other open headgear (76), with neither, leave the hair whole.

  **PROVISIONAL**, read off the files as well: that the submeshes of one piece are held against each other in the same way
  (the hair needs it; some 80 pieces have a part twice at two ranks with no geoset, and lose the lower), and that both are
  drawn at equal rank (9 hats with 124 have a scalp at 20 too; a chest's sleeves and the gloves).
- **Underwear.** `Race.tbl` `itemDisplayIdUnderwear{LegsMale,LegsFemale,ChestFemale}`, composited as masked `Skin_Body`
  layers (`costume::underwear_visuals`). Mordesh M and Draken M have none in the table (Mordesh M's shorts are part of its
  base skin). It is left out where legs or chest gear is worn (**PROVISIONAL**: the client's rule is not traced).
- **Default appearance.** When the summary's `appearance` list is empty, the character looks as a new one of its race, sex
  and faction does before anything is chosen (the smallest value of every label).
- **The face's bones.** A character's `bones` (and the sliders of one being made) move eleven bones of the BodyFace model,
  within the limits that model carries. `customized::FaceBones::shape` moves the face's vertices once, when the costume is
  assembled (`spec/rules/character-customization.md` §4). No other piece moves.
- **The body type.** The display in slot 70 names a `ModelPose.tbl` pose and its weight (`modelPoseId`,
  `modelPoseBlend`), which the body holds over all its animations (`Costume::body_pose`, `scene/poses.rs`).

## Weapons (`ItemSlot` 20 `WeaponPrimary`)

Most weapons are not skinned pieces but rigid **object models** the costume holds at body attachment points
(`ModelAttachment.tbl`). `FUN_1401e6bf0` loads `ItemDisplay.objectModel` into the right-hand instance and, when
`objectModelL` is set, the same `objectModel` path again into the left one. `objectTexture0/1` go into the model's texture
substitution slots named by `modelTextureIdObject00/01` (3 and 4 on the generic claws and resonators, whose embedded
textures are the defaults). It switches on geoset key `0x3d` and `modelMeshId00..03` (those below `0xca`), then plays
sequence 150. The `skinnedModel` / `skinnedModelL` and `attachedModel` (at `modelAttachmentIdAttached`) of the same row
load beside them.

`spec/rules/spell-animation.md` §4.2 has the rest: the points by `Item2Type`, drawn and sheathed (`FUN_1401e23c0`,
`FUN_1401e6820`), the weapon classes (`FUN_1401e0b40`; `ModelSequenceByWeapon.tbl`'s columns, by which `FUN_1401db470`
remaps sequences), when a weapon is drawn, and that a point is its bone's skinning matrix (`scene::attachment_anchor`).
`FUN_1401e0a70` sets the costume's `+0xc48` (a tool is in the hand), and `FUN_1401e7940` attaches the instances through
the body's vtable `+0x380`.
In Openstar, `costume::weapon_points` gives the points and `scene/sheath.rs` the hands and the drawing. Claws sheathed are
at no point (0, taken as not shown: **PROVISIONAL**). The character select stage always shows the weapon sheathed. Weapons
stay at their bind pose (sequence 150 is not played).

**A hoverboard is the rider's**, not the mount's: the mount the player steers is an invisible model
(`Invisible_Board`), and the server puts the board's `ItemDisplay` in slots 65 to 69 of the rider's visuals (0x0905).
`FUN_1401e6820` hangs it on the rider's attachment 89 (`BOARD`), and the rider stands on the mount's 66
(`MOUNT_PLAYER`). Its textures are region pieces of their own atlas (`costume::build_board_atlas`). So the player's
figure is rebuilt whenever its visuals change (`sync_world_character`).

## Dyes (`crates/client/src/dye.rs`)

Reverse-engineered from `WildStar64.exe` (component compositor around
`0x1401e5bc0`, layer loader `0x1401e4b60`, colour-set packer `0x1401dc0d0`) and
the disassembled `Shaders/ComponentPS.ps_4_0.sho` (12 permutations, D3DCompiler).

**Data chain.** A dyeable display has a `skinDyeMap` (split per region like the
other maps, `<stem>_Dye.<Region>.tex`) and an `itemColorSetId`. `ItemColorSet`
gives three `DyeColorRamp` ids (one per dye channel); `DyeColorRamp.rampIndex` is
a row of `Art/Dev/DyeColor_Skin_Ramp.tex` (256×300 BGRA strip, rows 1..108 used;
`componentMapEnum` 0 = skin ramps, ids 161..343; the armour ramps live in
`DyeColor_Armor_Ramp.tex`). Hair colour choices in `CharacterCustomization` are
just different display rows that share textures and differ only by colour set
(e.g. Mordesh F `Hair_Black_06` = set 44, `Hair_Purple_06` = set 40).

**Packed dye.** The client packs the three rampIndex values as
`0x80000000 | r2<<20 | r1<<10 | r0` (10 bits each). The server
`ItemVisual.dye_data` uses the same layout and wins when its high bit is set;
otherwise the display's colour set is packed. The dye map is only loaded when
the layer has a packed dye.

**Shader.** Per texel with dye value `d` (red channel) > 0:
`rgb = lerp(rgb, ramp(u = d − 0.5/255, row = r0), weight)`; normals pass through;
the result is then masked like any layer. The cbuffer is
`cb0 = (u scale, u offset)`, `cb1 = (v0, v1−v0, v2−v1, rowScale)` with
`vN = rN·rowScale + rowOffset`; the `cb1.w < v` test means *rampIndex ≥ 1*
(row 0 = undyed). Permutation index = `(dyeMap not L8) + 2·(skin ? 1 : 2) + 6·hasMask`:
- **Skin** uses only ramp 0 over the full `d` range.
- **Armour** (map ≠ 0; `SkinDyes::apply_armor`, sampling
  `Art/Dev/DyeColor_Armor_Ramp.tex`) packs three channels into thirds of `d`:
  `s = 3d − 1.5/255`, channel = ⌊s⌋ selects r0/r1/r2, `u = frac(s)`.
- **Weight**: dye maps stored as **L8** (format 6, which is every character dye
  map; the client uploads them as `R8_UNORM`, so green reads 0) use the dyed fraction
  of the 3×3 neighbourhood (1 inside, an anti-aliased edge); other formats use
  the dye map's green channel.

A dyed layer with no colour map (Chua hair, Mordesh F `Hair_06_XXXX`) dyes the
client's default 1×1 colour texture, opaque black. A display with no colour set and no `dye_data` stays undyed (Mordesh
M hair 2602 is grey). Dev probe:
`OPENSTAR_DYE_SET=<slot>:<colourSetId>,…` re-dyes a slot with another colour set
(e.g. `28:40` = purple hair) for comparing against reference shots.

# Render issues

Issues of the figures and their costumes, on the character-select stage and in the world. Effects, holograms, lights and
the units' behaviour are in the GitHub issues.

- **Draken male, Horns 5** (`CHR_Draken_M_Horns_05`, display 1777) are black over their lower half. Seen with
  `OPENSTAR_FAKE_CHARACTERS=5:0 OPENSTAR_FAKE_LOOK=preset:1`; the cause is not known.
- **Mordesh male, shoulders**: seen to cull wrongly while the figure turned (back faces or winding). Materials are culled
  by their own two-sided flag; whether that cured it was not checked on a turning figure.
- **The costume windows' figures** are drawn from the colour atlas alone, lit from vertex normals by a stand-in light
  (`scene.rs` `LayeredMaterials::None`). A model's texture in no substitution slot is its own there too and not the
  atlas's (`is_own_texture`): the glass of `AMR_Raid_Medic_002_Head`, all of `Mannequin_000`. The PreGame stage's and the world's go through their materials' layers
  (`CharacterAtlas`), with their normal maps, gloss, glow and lighting ids, and are lit by the sky and the models' lights
  around them (`spec/rules/model-lights.md`).
- **The Mordesh's glass** (blend 7) is drawn as the client's for the PreGame figures alone (`spec/rules/model-lights.md`
  §5, §7).
- **Two pieces with the same part at the same rank** (some gloves over a chest's sleeves) are both drawn, and the lower one
  can show through as the body did ([#709](https://github.com/TheResinger/openstar/issues/709), cured for the body).
- **The face does not move**: only the neck and head bones it shares with the body follow the body's animation.
- NPCs: boots and hats whose model path does not resolve ([#558](https://github.com/TheResinger/openstar/issues/558)),
  and outfit colours that are missing ([#552](https://github.com/TheResinger/openstar/issues/552)).
- Weapons: a rifle's or heavy gun's left hand hangs open, resonators are drawn white, and creature weapons from
  `itemIdDisplayItemRight` are not drawn ([#310](https://github.com/TheResinger/openstar/issues/310)).

To chase one, compare with a real-client shot of the same race and sex. Captures are taken offline with
`OPENSTAR_FAKE_CHARACTERS=<race>:<sex>` (one character selected on the stage), `OPENSTAR_FAKE_LOOK` for its looks and
`OPENSTAR_CHAR_ZOOM=1` for the client's own face close-up. Without a look the fake roster has the `CharacterCustomization`
defaults, so hair, skin and eye colours differ from another character's legitimately: compare structure and texturing.
`--dump-costume` prints the assembled costume, `--dump-atlas` writes the composited skin atlas as raw RGBA8
(`<w>x<h>.rgba`), `OPENSTAR_ATLAS_SKIP` drops layers of it, and `--dump-account` dumps the costumes of a live account's
characters. The switches are described in `docs/agents/debugging.md`; `vfs_ls` has `grep:<substr>` (find paths) and
`tblgrep:<table>|<substr>` (find table rows). `OPENSTAR_WORLD_CREATURE` shows any creature.
