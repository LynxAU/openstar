---
title: UI Controls (which button is checked, and the colours of labels, prompts, rows and markup)
status: partial
date: 2026-12-22
client_functions:
  - FUN_140131880
  - FUN_140131e90
  - FUN_14013f0d0
  - FUN_14013f3c0
  - FUN_140116940
  - FUN_140116d40
  - FUN_140160a20
  - FUN_1401610d0
  - FUN_140180be0
  - FUN_1401819d0
  - FUN_140181280
  - FUN_1401820b0
  - FUN_140182160
---

# UI Controls (which button is checked, and the colours of labels, prompts, rows and markup)

What the forms' attributes mean where the client combines them. `[code]` is read from the client function named,
`[lua]` from the stock addons and forms, `[capture]` measured on screenshots of the unmodified client, whose UI is
drawn unscaled, so a glyph's solid pixels have the exact text colour.

## 1. A button and its attached window

- `Button:AttachWindow(wnd)` (`FUN_140131e90`) records the window on the button (`+0x618`) `[code]`.
- Every write of the check state (`SetCheck`, `FUN_140131880`, and a click) shows the attached window when checked and
  hides it when not, even when the state does not change `[code]`.
- The other way round, a check button with an attached window is **checked while that window is shown**, whoever
  showed it `[lua][capture]`:
  - The Abilities window attaches `AbilityBuilderMain` to `AbilityBuilderTabBtn` and `AMPBuilderMain` to `AMPTabBtn`,
    and the Social window its four frames to the `Splash*Btn` tabs. No script checks a tab when the window opens. The
    form leaves one page of each visible, and the client lights that page's tab.
  - The Social window changes page with `Show` on the frames alone (`ToggleGuild`), and the client then lights the
    Guild tab.
  - `GuildRoster.lua:696`, `CirclesMain.lua:608` and `CommunitiesMain.lua:602` uncheck by hand the buttons whose
    windows they hid, with the comment "Since we aren't using AttachWindow".
- It is the window's own show value that counts, not whether its ancestors are shown.
- **How.** The Button's update (`0x140131130`, vtable `0x140b57c60` `+0xe0`) does it each frame: with an attached window, and
  while the mouse does not hold the button down (`+0x59c` bit 0x20), it sets the button's checked bit (`+0x59c` bit 0x40) to
  whether the window's show value (`+0x288`) is above 0. It writes the bit alone, so no `ButtonCheck` or `ButtonUncheck` comes of
  it, and `IsChecked` (`0x140131910` -> `FUN_1401301f0`) reads the same byte. An attached window that was destroyed is let go
  there `[code]`.

## 2. Button labels

- A button's label has the colour of its state: `NormalTextColor`, `PressedTextColor`, `FlybyTextColor`,
  `PressedFlybyTextColor`, `DisabledTextColor` `[lua][capture]`.
- With `DrawAsCheckbox` the label has the window's `TextColor` instead, checked or not `[capture]`:

  | Window | Button | `TextColor` | Measured |
  |--------|--------|-------------|----------|
  | Quest Log | FINISHED | `d3b285` | `d3b285` |
  | Achievements | PLAYER (checked), GUILD (unchecked) | `d3b285` | `d3b285` both |
  | Challenges | SHOW ALL (checked), COOLDOWN (unchecked) | `31fcf6` | `31fcf6` both |
  | Tradeskills | SHOW LOCKED | `d3b285` | `d3b285` |

  **PROVISIONAL:** the same colour under the mouse and disabled, which no screenshot shows.
- The label is inset by `ButtonTextXMargin` and `ButtonTextYMargin`. With `DrawAsCheckbox` the X margin counts from the
  box's edge, with no other gap `[capture]`: 0 in Tradeskills, 2 in the Quest Log and Challenges.
- A button with no `ButtonTextXMargin` has **5** `[capture]`: the Achievements and supply satchel check boxes, and the
  Character window's `AttributeExpanderBtn`, which is not a check box. **PROVISIONAL:** no `ButtonTextYMargin` is 0.

## 3. Edit box prompts

An EditBox's prompt has its `PromptColor`. Without one it is opaque `ff808080`, whatever the box's `TextColor`
`[capture]`: Challenges, Tradeskills, the supply satchel and the support ticket, over different backgrounds.

## 4. Grid rows

- A cell in the Normal state has its own colour (`cell + 0xa0`, `FUN_1401610d0`), in the other states the grid's
  `Text<State>Color` `[code]`. A cell's own colour starts as the grid's `TextNormalColor` `[capture]`: the support
  ticket's rows are `31fcf6`, its `TextNormalColor`, with columns whose `TextColor` is `2f94ac`.
- A column's `TextColor` (`+0x4c`) is its header's (`FUN_140160a20`) `[code]`.

## 5. MLWindow text

- Plain text from `SetText` has the window's `TextColor` `[capture]`: the Quest Log's `EpisodeSummaryTitle`
  (`UI_TextHoloBodyCyan`, `418c80`).
- Markup from `SetAML` has the colour its elements name, and **white** where none does, not the window's `TextColor`
  `[capture]`: the Quest Log's `EpisodeSummaryProgText`, "(0/2)", is `ffffff` in a window whose `TextColor` is
  `31fcf6`. `FUN_14013f0d0` starts each element's style from the document's `[code]`.

- An element's `Image` puts that sprite in the line before what the element holds, whatever the element's name
  (`FUN_14013f3c0`). It is as big as `Width` and `Height` say when both are numbers, else as the sprite's largest frame
  (`FUN_140101470`). It stands at the top of its line, whose height is that of the highest thing in it
  (`FUN_140140390`), is drawn in white, and is as wide as its box; a sprite lower than the box is drawn at its own height
  in the middle of it (`0x14013dfd0`) `[code]`.
- **Writing out.** `BeginDoogie(nRate)` starts the text from nothing and `nRate` pixels are added a second, 50 without
  one (`FUN_140117cc0`, `FUN_140116940`), along the lines one after the other: a run of text and an image each last as
  long as they are wide, and an image shows once the whole of its width is passed. At the end, or with `StopDoogie`, the
  whole text shows. `PauseDoogie` sets a flag (`+0x761`) that nothing reads `[code]`.
- **Clicks.** A mouse button let go over a run of text or an image (`FUN_140116d40`) first follows the `Link` attribute
  of the element it is directly in, unless the window has `IgnoreLinks`, then raises `MLNodeClick(strNode, tAttributes,
  eMouseButton)` with that element's name and its own attributes, all strings. When the handler returns true the window
  gets no `MouseButtonUp` `[code]`. The chat log names the elements it appends `Source` and `Link` and finds the speaker
  or the linked item by their attributes (`XmlDoc:AppendText`'s fourth and fifth arguments, `FUN_14012b670`) `[lua]`.
  An element with a `BrowserLink` opens one of twelve fixed pages in the system's browser instead `[code]`; Openstar does
  not follow it.

**PROVISIONAL:** only that one window shows it; `SetDoc` is taken to be the same. Markup passed to `SetText` or written
in the form is not measured, and keeps the window's `TextColor` in Openstar.

## 6. ColorPicker

- A field shows the shades of one hue, its saturation from left to right and its value from the bottom up. Right of it, at the client
  rect's right edge, a bar `HueBarWidth` wide (16 without) shows the hues from the top down, `HueFieldMargin` (5) from the
  field (`FUN_1401819d0`, `FUN_140181280`) `[code]`.
- A marker 4 high lies on each: `FieldLocationMarkerSprite`, 4 wide, and `HueLocationMarkerSprite`, as wide as the bar `[code]`.
- A press on either, and each move while the button is held, picks a colour and raises `ColorChanged(crNew)` `[code]`.
- `SetColor(cr)` (`FUN_1401820b0`) puts the markers on the colour, `GetColor()` (`FUN_140182160`) is what was picked last `[code]`.
- `SetColor` with something that is no colour takes the default one, black (`0x140c777d0`) `[code]`.
- **A bug of the client's.** The client's hue bar does not keep the shade: the two numbers a pick from the field leaves
  (`0x1401816fc`, `0x140181714`) and those `SetColor` leaves (`0x140181007`) are not what the pick of a hue takes them for
  (`0x140181234` to `0x14018125a`). After a pick from the field the value comes out upside down, and after `SetColor` the shade
  near white. `SetColor` ends in that same pick (`0x1401810d4`), so the client's `GetColor` right after it is near white too, not
  the colour given (`0x140181269` writes over `+0x400`) `[code]`.
- **DELIBERATE DEVIATION**, agreed with the owner on 2026-12-29: Openstar does not have that bug. The pick of a hue keeps the
  saturation and value of the shade, and `GetColor` after `SetColor` is the colour given, its alpha too, in steps of 255. In
  the client a player who changes only the hue of a telegraph's colour loses its shade. All else is as above.
