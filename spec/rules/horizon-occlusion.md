---
title: "What the land hides: the horizon and the curtains"
status: derived
date: 2026-12-28
client_functions:
  - FUN_14035a150
  - FUN_1403617a0
  - FUN_1403640d0
  - FUN_14037d790
  - FUN_14037f750
  - FUN_1402df540
  - FUN_1402dfd40
---

# What the land hides

Before it draws the land and gathers what stands on it, the client works out a horizon round the eye from the land
itself and from lines laid along its ridges and walls, the curtains. Land that lies under the horizon is not drawn,
nor is anything that stands on it and does not rise over it.

## 1. The cells `[code]`

The land is a grid of cells 32 units a side, 2048 along each side of the map: a cell's column and row are
`floor(coord / 32) + 1024` (`FUN_14035a150` finds the eye's as `(coord * DAT_140c43fb8 + 0.5) * 2048`). The scene
keeps the cells it draws in a list (`scene + 0x920`, each linked to the next by `cell + 0x590`).

`FUN_14037d790` makes a cell's geometry and with it three boxes:

| Cell | What |
|---|---|
| `+0xc0 .. +0xdc` | the land's own box: least corner at `+0xc0`, greatest at `+0xd0`. `+0xc4` is the least of the 17 × 17 heights the cell is drawn from and `+0xd4` the greatest |
| `+0x100 .. +0x11c` | the box it is tested for view with: the land's, its `+0x104` lowered to `cell + 0x3fc` and its `+0x114` raised to `cell + 0x400` where those reach further |
| `+0x140 .. +0x15c` | the box the horizon takes it for, see below |

`cell + 0x3fc` and `+0x400` are the least and greatest height of the geometry `FUN_14037f750` cuts to the cell's four
sides out of what stands on it, and start at the land's.

`FUN_14037f750` sets the horizon's box (`+0x140`) to the land's and then, when the scene's `+0xe8` has bit 4, lowers
its least height (`+0x144`) to the bottom of every part that lies over the cell of the things listed in it, for the
parts whose `+0x30` has bit 0. **PROVISIONAL**: which parts those are was not read. They can only make a cell hide
less, so they stand for what is set into the land: where its bottom is lower than the land, the land is no wall.

## 2. The curtains `[data]` `[code]`

A map tile's `.area` file may hold a `CURT` block beside its land and props (`FUN_1402df540` reads the three, and
`FUN_1402dfd40` this one, which refuses a block shorter than its records). It is `count u32`, then `count` records
of 24 bytes, then points of three `f32` each, in world space:

| Offset | Type | Field |
|---|---|---|
| 0x00 | u32 | id |
| 0x04 | u16 | number of points |
| 0x06 | u16 × 4 | the cells it lies over: least column, least row, greatest column + 1, greatest row + 1 |
| 0x0E | u16 | 0 |
| 0x10 | u32 | offset of its points from the start of the block |
| 0x14 | u32 | another id, the same on several curtains; what it names is not known |

Read from the shipped data and checked on every curtain of `Map\Eastern` (780 in 155 tiles), `Map\Western` (466)
and `Map\NewCentral` (360): each offset lands after the records, and the points lie in exactly the cells the record
names. A curtain has from 1 to 131 points, each joined to the next, a stretch being up to some hundreds of units
long. One that crosses tiles is in each tile's file with the same id. They run along cliff tops, ridges and the
walls of towns: Thayd's tile has 18.

A cell keeps the stretches of curtain that concern it as pairs of points (`cell + 0x560`, their count at
`+0x568`). **PROVISIONAL**: how they get there was not read, in particular whether a stretch is cut where it leaves
the cell.

## 3. The horizon (`FUN_14035a150(scene)`) `[code]`

It runs when the scene's flag `0x1000000` (`scene + 0x80`) is set and the projection is a perspective one
(`scene + 0x52c` not 0), and first clears `scene + 0x354`. If the eye (`scene + 0x390`) is in a loaded cell and
lower than the least height of that cell's land (`cell + 0xc4`), it stops there: the eye is under the ground and
nothing is taken for hidden.

The horizon is a list of bearings round the eye, each with the slope (rise over distance along the ground) the
horizon has from that bearing to the next. It starts at the least number there is all round.

For each cell of the list in turn, with its box `+0x140` taken from the eye:

1. `near` is the distance over the ground to the box's nearest point, `far` to its farthest corner. Their inverses
   are kept in `cell + 0x514` and `+0x518`.
2. The cell's own slope is that of its least height seen where it looks lowest: `low / far` when it is over the eye,
   `low / near` when under.
3. Its span is the bearings between its corners, which the code picks by where the cell lies from the eye's
   (`FUN_1408fd190` gives a bearing); the eye's own cell spans them all. The search for the place in the list
   starts from the neighbouring cell on the eye's side when that one has been done already and is nearer
   (`+0x30`).
4. Over its span the horizon is raised to the cell's own slope where it stood lower, and the least the horizon
   then stands at anywhere in the span is kept in `cell + 0x510`.
5. Then each of its stretches of curtain raises the horizon over the bearings between its two ends, the short way
   round, to its own slope: the lower of its two ends' heights, over the distance to the farther end when that
   height is over the eye, and to the nearest point of the stretch when under.
6. Neighbouring entries with the same slope or the same bearing are made one.

At the end `scene + 0x354` is 1.

A cell's own slope and a stretch's are those under which no line of sight can pass: the land is nowhere lower in a
cell than its least height, so a line that is under that height anywhere over the cell has met the ground before,
and a curtain stands for a wall from its line down. That the list has the nearest cells first was not read
(**PROVISIONAL**); the rule needs it, since step 4 lets a cell be hidden only by what was taken before it.

## 4. What is left out `[code]`

**The land** (`FUN_1403617a0`, which calls §3 and then draws the list). With `scene + 0x354` set, a cell is drawn
only if its top can show: with `top = cell[+0x114] - eye.y`,

```
top * (top <= 0 ? cell[+0x518] : cell[+0x514]) >= cell[+0x510]
```

and then only if its box is in view (`FUN_14035bdf0`).

**What stands on it** (`FUN_1403640d0`, before its tests of `spec/rules/prop-culling.md`). For each cell of the list
it walks the things listed in the cell (`cell + 0x18`, `+0x30`) and takes each that is not yet gathered, unless,
with `top = thing[+0x284] - eye.y` the top of its box:

```
top * (top <= 0 ? cell[+0x518] : cell[+0x514]) < cell[+0x510]
```

A thing listed in several cells is drawn if any of them lets it through. A prop's record names the cells it lies
over (`openstar_vfs::area`, offset 0x3C).

## 5. In Openstar

`crates/client/src/horizon.rs` is §3 and §4; `openstar_vfs::area` reads §2 into `Area::curtains`.
`WorldView::frame` makes the horizon each frame from the land in view and leaves out the props it hides;
`Scene::draw_terrain` asks it for each cell of the land. `OPENSTAR_NO_HORIZON=1` turns it off.

It differs from the client where the client was not read or where it costs nothing to be safe, and never hides
more:

- The horizon is a slope for each of 2048 steps round the eye, not a list: a cell or a stretch raises only the
  steps it covers whole and is asked over every step it touches.
- The cells are taken by the distance of their middles, nearest first.
- A stretch of curtain is cut where it leaves a cell, and each piece kept with the cell it lies over (§2).
- A cell with a hole in its land (`openstar_vfs::area::is_hole`) raises nothing, in place of §1's lowered box.
- A prop is asked about as the ball round it, in every cell the ball lies over, and is hidden only if all of them
  hide it and all are in the horizon.
- Only the land in view goes into the horizon.

Not built: units and effect models are not asked about, nor the water, the clutter or what casts into the shadow
map (which must stay: a hidden thing's shadow may show).

In Thayd at the top preset (world 51, 4232, -806, -2276, view distance 920) the horizon takes some 1,170 cells with
their curtains and hides about 400 of the 1,770 props and cells in view.
