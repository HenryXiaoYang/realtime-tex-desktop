# The design system

The interface takes every colour, size, radius, gap, shadow, type style and motion from the new
design system. This page lists its tokens, where each one lives, how to add a theme, the check
that keeps literals out of the interface's code, and what the design asks for that the app cannot
draw yet. To build the app, see the [README](../README.md); for the source layout, see
[Developing Realtime Tex Desktop](development.md).

## Where the tokens live

- `src/ui/design/mod.rs` holds the spacing, the sidebar's widths, the radii, the type roles, the
  two font families and the shadows.
- `src/ui/design/motion.rs` holds the timings, the curve, and the helpers that the interface
  moves with.
- `src/ui/design/surface.rs` makes the surfaces out of the tokens: the window's backdrop, cards,
  panes, pills and the handles between panes. `src/ui/design/button.rs` makes the primary button.
- The colours are the themes': `src/ui/theme.json` and `src/ui/themes/design.json`, both written
  by `scripts/themes/design.py`. `src/ui/themes.rs` reads the colours that are the app's own
  (the gradient, the pane glass and the pages' colours).

## Colours

Each theme comes in light and dark, and starts from two colours: the theme colour and the
gradient's end.

| Theme | Light | Dark | Gradient |
| --- | --- | --- | --- |
| Sunset (the default) | Realtime Tex Light | Realtime Tex Dark | `#FF7E5F` to `#FEB47B` |
| Twilight | Twilight Light | Twilight Dark | `#7F5AF0` to `#E84393` |
| Aurora | Aurora Light | Aurora Dark | `#16F2B3` to `#0DB4F7` |

Light is the design's own: ink `#1A1A1F` on white frosted glass over the gradient. The design
has no dark mode, so the script derives one: each gradient stop moves halfway to `#141419`, the
glass is that colour, and the text is the inverse ink `#FAFAFA`.

A theme holds two kinds of colour:

- **Opaque.** The kit fills what it draws opaque, and GPUI blurs nothing behind a surface. So
  each colour the kit paints is the colour its glass shows over the middle of the gradient:
  `background`, `popover`, `muted`, `secondary`, the list colours the kit fills rows with,
  `primary`, the inputs, dialogs and menus.
- **Translucent.** A surface that the app paints straight onto the backdrop keeps the design's
  alpha: the title, status and tab bars, `tab` and `tab.active`, `sidebar` and
  `sidebar.accent`. The borders and the hover and selected-row washes keep theirs too, because
  they lie over whatever is under them.

The app's own colour keys sit beside the kit's. The script writes the first two rows into each
theme. A theme file or **Settings › Appearance** can set the other two; with none, the app
derives them from the theme.

| Key | What it colours |
| --- | --- |
| `gradient.start`, `gradient.end` | The backdrop of every window, at 135° |
| `glass.pane`, `glass.border` | A pane's glass and its edge (white at 0.4 in light, 0.1 in dark) |
| `accent` | The theme colour |
| `pages.*` | The marks on the pages: selection, find matches, the selected block, the source box, dark paper and ink |

The script checks contrast as it writes: text reads 4.5:1, and the focus ring and the caret 3:1,
on what they are drawn on. A translucent surface is checked over the background and over each
gradient stop.

## Spacing and layout

`design::space` is a 4px scale: `S4`, `S8`, `S12`, `S16`, `S24`, `S32`, `S48` and `S64`. `S2`,
half the base unit, is for the gaps in a grid of swatches or a group of tool buttons, and for a
nudge onto a line of text. Two names say where a step is used:

| Token | Value | Use |
| --- | --- | --- |
| `space::PANE` | 24px | The padding inside a pane or card |
| `space::FRAME` | 8px | The backdrop between a window's panes, and round them |
| `sidebar::WIDTH` | 240px | The sidebar, unfolded |
| `sidebar::RAIL` | 56px | The sidebar folded to a rail of icons |

## Radii

| Token | Value | Use |
| --- | --- | --- |
| `radius::SMALL` | 4px | A swatch, a grid's cell, a grip or a tag |
| `radius::TAB` | 8px | A sidebar tab, a row of a list, a chip, a symbol |
| `radius::CONTROL` | 12px | Buttons, controls and small cards; the theme's `radius` |
| `radius::INPUT` | 14px | Inputs, the command bar, an editor box |
| `radius::PANE` | 16px | Panes and cards; the theme's `radius.lg` |
| `radius::PILL` | 9999px | A pill, a dot, a disc |

`SMALL` is the app's own: the design's smallest radius is a tab's, too round for a 16px swatch.

## Type

The interface's family is Inter (`design::SANS`), bundled in `assets/fonts` at 400, 500, 600 and
700 because few Macs have it. Code is in Menlo (`design::MONO`).

Each text takes a role with `.text_role(TextRole::…)`. A role's size is in rems of the body's
size, so the **Interface font size** setting scales every role.

| Role | Size | Weight | Line height | Use |
| --- | --- | --- | --- | --- |
| `PageH1` | 32px | 700 | 1.2 | A Settings page's title, the app's name in About |
| `PageH2` | 22px | 600 | 1.25 | Groups, card titles, the app's name on the welcome window |
| `TabTitle` | 13px | 500 | 1.3 | Tab names, the project tree, the outline, recent projects |
| `Body` | 15px | 400 | 1.55 | Prose, notices, settings rows |
| `Caption` | 12px | 500 | 1.4 | The status bar, paths, field labels, dense controls |
| `Code` | 13px | 400 | 1.5 | The source boxes' strip, the log, install commands |

## Shadows

| Token | Shadow | Use |
| --- | --- | --- |
| `shadow::pane()` | 0 8px 32px, black at 0.08 | A pane or card over the backdrop, and a page on the desk |
| `shadow::tab()` | 0 2px 8px, black at 0.08 | The shown sidebar tab |
| `shadow::primary(theme, lift)` | 0 4px 16px at 0.3, to 0 8px 24px at 0.4 | A primary button, at rest (`lift` 0) and under the pointer (`lift` 1), in the theme colour |

## Motion

Three timings, one curve, CSS's `cubic-bezier(0.32, 0.72, 0, 1)` (`motion::ease`):

| Token | Value | What moves |
| --- | --- | --- |
| `motion::HOVER` | 200ms | A hover's wash fading in and out, a handle's pill, a primary button's shadow |
| `motion::TAB` | 320ms | A tab growing in or collapsing out, a tab swap, a small card coming in |
| `motion::EXPAND` | 480ms | The sidebar folding to its rail and back, the inspector coming in |

Two distances go with them. `motion::SHIFT` (1px) is how far a tab swap moves the pages as they
blend in, with no change of scale. `motion::RISE` (8px) is how far a card or pane rises into
place as it comes in.

The interface moves through four helpers in `motion.rs`:

- `tween(id, target, over, …)` gives the value to draw now on the way to `target`, such as the
  sidebar's width or a tab's glass.
- `once(over)` is a one-shot animation on the curve, for GPUI's `with_animation`.
- `.enter(id, over, rise)` fades an element in and raises it into place the first time it is
  drawn: the find bar, the formula and TikZ panel, the table editor, the tour's cards, the bar
  about a file changed on disk, and the inspector.
- `.hover_fade(paint)` replaces `.hover()`: `paint` styles the element at how lit it is, from 0
  to 1.

`motion::kit` sets the kit's own motion tokens from the same timings and curve, so its ribbon
tab underline, switches, checkboxes, sliders, collapsibles, dialogs, progress bars and inputs'
focus move on the design too. Its springs are critically damped, because the curve never
overshoots.

Every motion snaps to its end when macOS's **Reduce motion** is on (System Settings,
Accessibility, Display). The kit reads the switch at launch, and the workspace reads it again
each time its window comes to the front.

## The design check

`cargo test design_tokens -- --nocapture` fails on a literal in `src/ui` and lists them by file.
A literal is one of these:

- A radius: `.rounded_md()`, `.rounded(px(…))`.
- A text size or weight: `.text_sm()`, `.text_size(px(13.))`, `.font_weight(FontWeight::BOLD)`.
- A colour: `rgb(0x…)`, `hsla(0.…)`, `white()`, `black()`.
- A shadow: `.shadow_md()`.
- Motion: `Duration::from_millis(200)`, a curve such as `cubic_bezier(` or `ease_out_cubic`,
  and a hover with no fade, `.hover(|s| …)` or `.group_hover(…)`.
- Spacing: padding, margins and gaps in the kit's rem steps, such as `.gap_2()`, or in px.

Tests and the e2e folders are not checked, and a timer's duration is not motion.

`src/ui/design/allow.txt` lists the literals that stay, one per line as `path | text | why`. A
path is a file or a folder. With no text, the entry covers every line under the path. An entry
that covers no line fails the check, so the list stays short.

## Add a theme

1. Add the theme to `FILES` in `scripts/themes/design.py`, with its name, theme colour, gradient
   end, and the names of its light and dark themes.
2. Run `python3 scripts/themes/design.py`. It writes the theme files and prints each colour it
   moved to meet a contrast floor.
3. Run `cargo test themes` to check the contrast the app measures.

`python3 scripts/themes/design.py --check` exits with 1 when a theme file on disk differs from
what the script writes.

## See the interface without a window

`RTD_SHOTS=dir cargo test shots -- --ignored` draws every window off screen with the Metal
renderer, in four themes, and writes `dir/<theme>-<window>.png`. No window opens on screen.

The same command runs `motion_shots`, which draws the workspace on the test clock and stops it at
the start, the middle and the end of the sidebar folding, a tab closing and the sidebar unfolding:
`dir/motion-<n>-<start|half|end>.png`.

## Test motion

`ui::start_app` starts a test's app the way `main.rs` does, with Reduce motion on: a test clock
moves only when a test moves it, so anything that animates would ask for frames forever. A test of
motion turns Reduce motion off, moves the clock with `advance_clock`, and checks what is drawn
half-way and at the end. `src/ui/workspace/sidebar.rs` has examples. GPUI ends an animation once
its time has passed, not at it, so advance the clock past the end before you check that nothing
asks for a frame.

## What the app cannot draw yet

- **Letter spacing.** GPUI has none, so each role's tracking in `TextSpec` is never applied.
- **Blur.** GPUI blurs nothing behind a surface inside the window. The kit's surfaces are opaque
  instead, in the colour the glass would show over the middle of the gradient.
- **The design's mono family.** It is not free. Menlo is its fallback that a family name can
  find on macOS.
- **The kit's own hover, focus ring and padding.** The app cannot fade a hover that a kit
  component draws for itself: buttons, the file tree's rows, menu and dropdown items, the
  ribbon's tabs and the colour picker. The kit's inputs draw their own focus ring, not the
  design's 4px ring in the theme colour, and its controls keep their own padding.
- **The kit's own timings.** Notifications, dropdowns, tooltips and scrollbars move on constants
  of the kit's, not on its motion tokens.
- **Leaving.** A card, a pane or a file's pages go at once when they close. Only a closed tab is
  drawn while it collapses out.
