---
title: Mouse Cursors (which picture the mouse has over the UI, the world and its units)
status: partial
date: 2026-12-27
client_functions:
  - FUN_1400d1710
  - FUN_1400e9500
  - FUN_1400e9780
  - FUN_14011b590
  - FUN_140154d40
---

# Mouse Cursors

Read from the data and the stock UI, with what other specs found in the binary. Nothing here was traced for it: §4 lists
what to look at.

**In Openstar**: `openstar_ui::cursor` (the table, the UI's choice), `Units::mouse_over_cursor` (units), the client's
`cursor.rs` (the window's cursor).

## 1. The table

`UI\Assets\Docs\General\ApolloCursors.xml` `[data]` has 49 `<ApolloCursor Name Filename HotspotX HotspotY/>`, and after them
two `<ApolloCrosshair>` in a root of their own (`Default` and `DefaultGame`, both `UI_Cursor_ReticleCircle`).

- The textures are in `UI\Cursors\`, 32x32 (the two `feather` and two `hammer` ones 31x32), cut out by their alpha. The
  names end in `.dds`, `.tga` or `.tex`; the archives have `.tex`.
- The hot spot is the top left pixel but for: `DefaultResizeNS` 5,10; `DefaultResizeEW` 10,5; `DefaultResizeNESW` and
  `DefaultResizeNWSE` 10,10; `DragDropTrade` 5,16; `AttackESPer` 15,15; `Feather` and `FeatherInactive` 2,9; `Loot` and
  `LootInactive` 0,1.
- `Default` is the pointing hand (`point`), `DefaultGame` the blue arrow (`UI_CRB_Cursor_PointBlue`). The file names 41 of
  the folder's 84 textures; `default.tex`, `hand.tex`, `text.tex` and `hourglass.tex` are among the others.

## 2. Over the UI

- Each window template names five `[data]`: `DefaultCursor`, `ResizeNSCursor`, `ResizeEWCursor`, `ResizeNESWCursor` and
  `ResizeNWSECursor`. All 40 of the stock ones have `Default` and the four `DefaultResize*`. The sizing handles set the
  latter (`FUN_1400d1710`) `[code]`.
- No form names a cursor. So a text field, a button and a link have none of their own that the data shows; there is a
  `Link` cursor (`UI_CRB_Cursor_MapInfo`), probably an MLWindow link's.
- A drag has `DragDropValid`, `DragDropIgnore` or `DragDropInvalid` by what the window under it answers
  (`FUN_1400e9500`, `FUN_1400e9780`) `[code]`. What shows `DragDropTrash` and `DragDropTrade` is not known.
- No stock addon calls `Apollo.SetCursor` (`FUN_14011b590`), `ApolloCursor.new` or `GetCursor` (`FUN_140154d40`); three
  `require "ApolloCursor"` and do nothing with it `[lua]`.

**PROVISIONAL:** a sizing or a drag in progress goes first, then the handle under the mouse, then the template's
`DefaultCursor`; a window without a template has `Default`. The PreGame screens have `Default` beside their windows too.

## 3. Over the world

- A unit whose activation row ([interaction.md](interaction.md) §1) has a cursor shows it, out of its reach the second name.
  The table has every row's cursor twice, `X` and `XInactive` `[data]`, and row 38's two names are `Interact` and
  `InteractInactive` `[code]`. The path, `Recall`, `Vendor` and `Instance` pairs are the same picture twice.
- `Attack`, `AttackWarrior`, `AttackSpellslinger`, `AttackESPer` and `AttackMedic` `[data]`: there is none for the
  Engineer and the Stalker.
- `PendingSpell` and `PendingSpellInvalid` `[data]` are for a spell waiting for its place, which Openstar does not have.
- The cursor is hidden while a mouse button turns the camera ([camera.md](camera.md) §2) and over a cinematic
  ([cinematics.md](cinematics.md)); a movie that shows it has `Point.tex` ([movies.md](movies.md)).

**PROVISIONAL:** all other rows take their second name as `X` + `Inactive`. A row's cursor goes before an attack cursor.
The attack cursor is the player's class's, `Attack` for the two without one, over a living unit that is hostile, or neutral
and offering nothing: the rule of the mouse's context bits ([key-bindings.md](key-bindings.md)). Over no unit it is
`DefaultGame`.

## 4. Not traced

1. Which of `Default` and `DefaultGame` shows where: over the world, over windows in the world, on the PreGame screens and
   the loading screen (which loads `UI\Cursors\Hourglass.tex`, `docs/WORLD_LOADING.md`).
2. What picks an `Attack*` cursor (class or weapon), for which units, and whether it or the row's goes first.
3. Whether the reach that picks a row's second name is the one that acts (`FUN_1403ebe80`) or the row's own.
4. What shows `Link`, `DragDropTrash`, `DragDropTrade` and `PendingSpellInvalid`, and what the two crosshairs are.
5. The order of the choices in §2, and what `Apollo.SetCursor` takes, returns and overrides, and for how long.

## 5. How Openstar shows it

The client's own frames have the cursor in them `[capture]`, so it draws it itself. Openstar gives the picture to the window
as its cursor and the system draws it: a **deliberate deviation**, as it then follows the mouse without a frame's delay and
moves while a frame takes long. A capture made with `OPENSTAR_MOUSE` has it drawn in.
