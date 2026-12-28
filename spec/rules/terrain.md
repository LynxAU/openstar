---
title: The land: how a terrain cell's layers are mixed, bent and lit, and what lod.landLod changes
status: derived
date: 2026-12-27
client_functions:
  - FUN_1403613f0
  - FUN_14037eab0
  - FUN_1402da040
  - FUN_14043ddb0
---

# The land

A terrain cell is drawn once, by `LandVS` / `LandPS`, into the G-buffer: up to four `WorldLayer`s mixed by the cell's blend
map, tinted by its colour map. The deferred lights then light it as they do a model (`ARCHITECTURE.md`, *Deferred
sun-and-sky light*). What follows is read from the bytecode of `Shaders\LandPS.ps_4_0.sho` (1,537 shaders) and
`LandVS.vs_4_0.sho` `[data]`, unless another source is named. What grows on it is in [clutter.md](clutter.md), its shadows in
[sun-shadows.md](sun-shadows.md), where the maps lie in the file in `docs/WORLD_LOADING.md`.

## 1. Which shader

The container's table of 2,048 keys gives a shader for each key:

| Bits | |
|---|---|
| 0..7 | two bits a layer, layer 3 the lowest and layer 0 the highest: 0 no such layer, else `WorldLayer.Projection` + 1 (§3) |
| 8..9 | the **detail level**: 0 depth alone, 1, 2 or 3 (§4) |
| 10 | overlays from five more textures (t11..t15, cb1[21..24]), as `ClutterPS` has for a housing plot and the editor |

`LandVS` keys: the low two bits are the same detail level (2 adds the tangents, 3 also the way to the eye), bit 2 another
vertex format.

`lod.landLod` (0..2, default 1) is the fifth word of the land renderer's settings (`FUN_14043ddb0`), and the detail level is taken
to be it plus 1: there are three values and three families, and the client's pictures at 0, 1 and 2 are what levels 1 and 2 give
(§6). **PROVISIONAL**: the code that makes the key was not read, nor whether the distance lowers the level.

## 2. What goes in

| | |
|---|---|
| t0..t3 | the layers' `ColorMapPath`: colour, and in alpha how much shines or glows |
| t4..t7 | their `NormalMapPath`: x in alpha, y in green, the height in red, and in blue the mix of the two lighting ids |
| t8, t9 | the cell's blend map (`.area` cell field 17) and what its compression lost (field 18) |
| t10 | the cell's colour map (field 13); its alpha is the baked sunlight |
| cb0[2].xy | the map's two lighting ids (`TerrainPresetId`, else 2 and 3; `FUN_1403613f0`) |
| cb0[4] | (2, 1, 0, 0): t10's colour is doubled, its alpha left |
| cb1[0..3] | a layer's texture offset (xy) and scale (z), 1 / `MetersPerTextureTile` |
| cb1[4..7] | a layer's glow, colour and amount. `WorldLayer.emissiveGlow`, `0xAARRGGBB` as the clutter's |
| cb1[8], [9] | the four layers' `HeightScale` and `HeightOffset` |
| cb1[10], [11] | the four layers' parallax scale and offset (§4) |
| cb1[18..20] | where t8, t9 and t10 lie |

`WorldLayer.specularPower` is not among them. That the glow's colour is not doubled, as the clutter's is, is **PROVISIONAL**, and
what fills cb1[0..3].xy was not read: `scrollSpeed00` and `scrollSpeed01`, set in 24 rows, are likely to.

## 3. How a layer lies on the ground

`Projection` picks the two axes a layer is read along: 0 X and Z, 1 X and the height, 2 Z and the height. Layers with 1 and
2 are for cliffs `[data]`: in the middle of Eastern (tiles 0x38..0x50 by 0x34..0x44) the ground they cover has normals of
(±.38, .47, ±.69) and (±.67, .48, ±.37) on average, that of the others .86 up.

The height runs down the texture: only then do the axes below and the texture's own agree. **PROVISIONAL** (cb0[7].x, whose
value was not read).

## 4. The G-buffer

    w.xyz  = t8.rgb + t9.rgb × (31/15, 63/31, 31/15) − 1
    w.w    = 1 − (w.x + w.y + w.z)
    w      = saturate(w) × t8.a                               a layer the key leaves out counts nothing
    S      = Σ w

    detail level 2 and 3:
      h_i  = w_i × (t(4+i).r × HeightScale_i + HeightOffset_i) + 0.001
      w_i  = S × h_i² / Σ h²

    e_i      = c_i.a × glow_i.a                                c_i: layer i's colour map
    cm       = t10 × 2 (its alpha × 1)
    painted  = (Σ w_i × c_i.rgb × (1 − e_i) + 0.5 × (1 − S)) × cm.rgb
    glowing  = Σ w_i × c_i.rgb × e_i × glow_i.rgb × cm.rgb
    o0       = painted + glowing,   o0.w = luma(glowing) / (luma(o0) + 0.001)      luma = (0.2125, 0.7154, 0.0721)
    o1.xy    = the two lighting ids
    o1.z     = Σ w_i × t(4+i).b
    o1.w     = Σ w_i × c_i.a × (1 − glow_i.a)                  the GLOSS
    o2.xy    = the normal, o2.z = cm.a, the baked sunlight, o2.w = 1

What no layer covers is grey, and has no gloss.

**The gloss is much of the land's light.** Most layers have no glow, so the whole alpha of their colour map shines: the
sun's specular and what the ground reflects of the sky both go by it. An alpha of only 25 of 255 on average (layer 2, long
grass) still takes the ground there from a mean green of 90 to 109 by day (§6).

**The normal** is the vertices' own at detail level 1. At 2 and 3 each layer's map bends it:

    x = 2 A − 1,  y = 1 − 2 G,  z = √(1 − min(x² + y², 1))
    n = normalize(Σ w_i × (x × T_i + y × B_i + z × N) + (1 − S) × N)

| `Projection` | T | B |
|---|---|---|
| 0 | N × Z | X × N |
| 1 | N × Z | N × N.y − Y |
| 2 | X × N | N × N.y − Y |

(X, Y, Z the world's axes, Y up, each of the results made of length 1.) The maps have their green up `[data]`: in 94 of them the
slope of the heights goes against A along the texture's x in 92, and with G down its y in 63.

**Detail level 3** also shifts where each layer is read, before anything else is sampled: with the weights and the heights at the
place itself, `shift = Σ w_i × (R_i × parallaxScale_i + parallaxOffset_i)`, and the layer's coordinates move by
`shift × (T·V, B·V) × cb1[i].z`, V the way from the eye. The table's `ParallaxScale` goes from −16 to 4 and most rows have 0. The
unit the client turns it into is neither in the shader nor in the table: `[unproven]`.

## 5. A cell without a map

`[unproven]` what is bound for a cell without a blend map (1,849 of 76,130 in Eastern's middle), without its finer steps, or for
a layer whose texture is missing.

## 6. Checked against the real client

Pictures of 2026-12-27 at world 22, (−2610.4, −744.1, −4056.97), 12:20 to 12:30, facing (−1, 0, −0.06), `camera.fovY` 120,
`lod.viewDistance` 256, `lod.clutterDensity` 0. Mean colours of the same part of the picture `[capture]`:

| | near ground | far slope |
|---|---|---|
| the client, `lod.landLod` 0, no cloud over it | (40, 108, 66) | (32, 67, 51) |
| Openstar without the gloss | (29, 90, 55) | (16, 49, 41) |
| Openstar with it | (40, 109, 66) | (34, 72, 55) |
| the client, `lod.landLod` 2, no cloud | (42, 111, 67) | (33, 69, 52) |
| Openstar, `lod.landLod` 1 and 2 | (40, 109, 66) | (34, 72, 55) |

From 1 on dark twigs show through the grass: they are the layer of pine needles, whose heights (`HeightScale` 5) put it over the
long grass (3) where both lie. Openstar shows the same twigs at the same places as the client's picture at 2. The setting
hardly changes the mean colour: the client's pictures at 0 and 1 are darker, (27, 75, 52) and (26, 73, 51), for a cloud over
both. Level 3 can be told from 2 only on ground whose layers have a parallax, and those that cover this one have none.

The clouds have to be told apart from a setting's effect in such pictures: [sun-shadows.md](sun-shadows.md) §7.

## 7. In Openstar

`world.rs` reads the maps and the rows, `scene/world_view.rs` and `scene.rs` (`set_land_layer`) bind them, `scene.wgsl` `land`
draws. It lights as it draws, with the same light the other materials have, so there is no G-buffer to pack.

- The two blend maps are added up when a tile is read, and held to 0..1 there, so the fourth weight is 1 less the held ones. It
  differs where the sum leaves 0..1, in 0.8 % of the texels.
- **PROVISIONAL**: a cell without a blend map is all layer 0.
- Arcterra's and the Hall of the Hundred's own lighting ids are not read.
- `lod.landLod` 1 and 2 draw detail level 2: the heights and the normals. **What level 3 adds is not built**, its unit being
  unknown, so 2 looks as 1 does.
- Not built: the overlays, the scrolling.
