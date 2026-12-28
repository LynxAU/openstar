---
title: "Leaving out what shows too small: world.propScreenHeightPercentMin"
status: derived
date: 2026-12-28
client_functions:
  - FUN_1403640d0
  - FUN_14093d270
  - FUN_14035a150
---

# Leaving out what shows too small

The client has no simpler versions of its models to draw far off. What keeps a town's thousands of small props out
of the frame is one test in the scene's pass over its objects: one whose bounding sphere shows smaller than a share
of the screen's height is not drawn.

## 1. The variable `[code]`

`world.propScreenHeightPercentMin` is a float console variable, registered by `FUN_14093d270`: default 4, least 0,
most 100. The Options screen's presets (`Options.lua`, `ktVideoSettingLevels64`) set it to 5 at every level `[lua]`.

## 2. The test (`FUN_1403640d0(scene)`) `[code]`

The pass walks the objects gathered for the frame (`scene + 0x13c0`). With `p` the variable's value:

```
full = p * 0.01
none = full * 0.75
```

For an object with centre `c` (`+0x290`) and radius `r` (`+0x2a0`), the eye at `e` (`scene + 0x390`), and only when
the projection is a perspective one (`scene + 0x52c` not 0):

```
size = 2 * r / |c - e| * scene[+0x514]
```

- `size <= none`: the object is not drawn this frame.
- `none < size <= full`: it is drawn with the opacity `(size - none) / (full - none)`, or its own if that is less.
- over `full`: as it is.

`scene + 0x500 .. +0x53c` is the projection matrix: `+0x514` is its Y scale, the cotangent of half the vertical field
of view, and `+0x52c` its `-1`. `[measured]` 2026-12-28 on the character select screen: `+0x500` 1.6588, `+0x514`
3.1717, `+0x52c` -1, with the variable at 4. So `size` is the height of the object's sphere in clip space, where the
whole screen is 2: at the default of 4 an object goes when its sphere is 1.5% of the screen's height and is whole at
2%; at the presets' 5, at 1.875% and 2.5%.

## 3. The far edge `[code]`

After that test the same pass fades an object out over the last twentieth of the view distance
(`scene + 0x10a0`): with `d` the level distance from the eye's focus (`scene + 0x360`) to the object's box
(`+0x2b0 .. +0x2cc`), the opacity is at most `20 - d / (0.05 * view distance)`, held to 0..1, so whole up to 0.95 of
the view distance and gone at it.

## 4. Which objects

The pass takes each object's kind from `vtable + 0x138`: kind 0 goes on when the scene's flag `0x20`
(`scene + 0x80`) is set, kind 1 when `0x40` is, kind 2 when `0x20` is and `scene + 0x84` has `0x100`. Which kinds
are props, units and the rest was not read. **PROVISIONAL**

## 5. In Openstar

`graphics::prop_opacity` is §2; `WorldView::frame` leaves out the placed props it gives 0
(`crates/client/src/scene/world_view.rs`). In Thayd at the top preset (world 51, 4232, -806, -2276, view distance
920) that takes the items in view from 10,190 to 2,411 and the triangles from 14.9 to 7.9 million, with no difference
to be seen in the picture.

Not built: the fade between `none` and `full` (a prop pops in at `none`), §3's fade at the far edge, and the test
for units and effect models (§4).

## 6. Beside it: the horizon `[code]`

`FUN_14035a150(scene)`, run when the scene's flag `0x1000000` is set and the projection is a perspective one, works
out for each terrain tile (`scene + 0x920`, linked by `+0x590`) the angles it spans as seen from the eye and how
high the ground before it stands (`tile + 0x510 .. +0x548`), and sets `scene + 0x354`. `FUN_1403640d0` then leaves
out a tile's objects that lie under that horizon (`(object + 0x284 - eye.y) * tile[+0x514 or +0x518] <
tile[+0x510]`). It is the client's occlusion by the land. **Not built**, and not read further.
