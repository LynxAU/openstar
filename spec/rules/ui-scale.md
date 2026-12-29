---
title: The UI's Size and Its Scale to the Window
status: partial
date: 2026-12-28
client_functions:
  - FUN_1400e63a0
  - FUN_1400e74a0
  - FUN_14011c3f0
  - FUN_14011bd90
---

# The UI's Size and Its Scale to the Window (`WildStar64.exe` Build 16042)

The client lays its UI out at a size of its own and scales it to the window. Windows, the mouse as the addons see it and
the sizes they are told are in that size's units.

Openstar: `openstar-ui`'s `scale` (`DisplaySize`), which `LuaHost::frame` works out each frame.

## 1. The size `[code]`

`FUN_1400e63a0` runs each UI frame. `ui` is the UI manager, `raw` the picture's size in pixels, and `s` a table value, by
the performance setting, times the console variable `ui.scale` (`ui + 0xbe0`; 0.75 to 1.5, default 1).

1. `w = trunc(raw.w / s)` and `h = trunc(raw.h / s)`, neither below a global minimum.
2. The width (`ui + 0x50`) is `w` held between `ui + 0x38` and `ui + 0x3c` (1366 and 8192, set at `0x1400e2f9c`), and the
   height (`+ 0x54`) follows in proportion.
3. If that height is below `ui + 0x40` (768) it is 768, and the width follows in proportion.
4. The scale (`+ 0x58`) is `w * s / width`.

At 1920 x 1057 with `ui.scale` 1 the real client has a UI of 1920 x 1057 and a scale of 1 `[live]`. As the least width holds
at any scale, 1920 x 1080 with `ui.scale` 1.5 gives 1366 x 768 at 1.406 and no more.

**PROVISIONAL**, not read:

- The table by the performance setting: 1 in Openstar.
- The global minimum of step 1: 1 in Openstar.
- How the side that follows in proportion is made whole: cut, as in step 1.
- The branch taken when `ui + 0xb09` is set, which takes margins at `+ 0xbe8` to `+ 0xbf4` off. What sets it is not known
  and Openstar leaves it out.
- How the client makes the glyphs of a scaled UI. Openstar makes them at the size they have on the window.

## 2. What is told `[code]`

- `Apollo.GetDisplaySize()` (`FUN_14011c3f0`): `nWidth`, `nHeight` (the UI's), `nRawWidth`, `nRawHeight` (the picture's) and
  `fScale`. `Apollo.GetScreenSize()` (`FUN_14011bd90`): the UI's two.
- `ApplicationWindowSizeChanged(tSize)` when the size changes, with `nOldWidth`, `nOldHeight` and the five above
  (`FUN_1400e74a0`, `0x1400e7676`).

## 3. Between the picture and the UI

A place of the world on the screen is divided by the scale before a window hangs there (`FUN_1406c2fc0`,
`nameplate-placement.md` §2). **PROVISIONAL**: that the text floaters and the PreGame actors' windows are placed the same way.
