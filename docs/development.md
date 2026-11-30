# Developing Realtime Tex Desktop

This page covers the source layout, the layout checks, and the tools for debugging the app without its window. To build and run the app, see the [README](../README.md).

## Layout

Each layer uses only the ones below it: `ui` → `document` → `render` → `engine`.

```
src/
  main.rs              app start: menus, key bindings, the window
  engine/              the realtime-tex engine, run as `rtex serve`
    protocol.rs        events and replies (display lists, placements, spans)
    process.rs         the child process; finding rtex, TeX and the build folder
  document/            the document model, no UI
    preview.rs         pages from the background layout plus live paragraph overlays
    blocks.rs          editable blocks: spans, with display math split out
    outline.rs         the section outline
    glyphmap.rs        click-to-source: glyph text aligned with the visible source
    caret.rs           where a caret stands among glyphs; typing, Enter, Tab, Backspace as edits
    find.rs            find and replace over the printed text
    html.rs            rich text pasted from other apps (their HTML) as TeX
    math.rs            which formula a spot is in, and the TeX inside its delimiters
    table.rs           a tabular's cells, and the edits that change a cell, a row or a column
    format.rs          formatting as source edits: inline commands, sizes, colours, fonts, lists,
                       alignment, styles, packages
  render/              rasterizing (skrifa, tiny-skia, hayro)
    mod.rs             display lists to pixels, dark paper
    resources.rs       fonts (OpenType, Type1 via pdftex.map) and images (PNG, JPG, PDF)
    viewer.rs          PDF and image files opened as tabs
  ui/
    design/            the design system's tokens: spacing, radii, type roles, shadows, the
                       surfaces, the primary button, the Inter font; motion.rs, the timings and
                       what the interface moves with; lever.rs, the check that keeps literals out
                       of the interface (see below and the design system page)
    settings.rs        settings and the Settings window
    setting/           the Settings window's widget: gpui-component 0.9.0's, copied (Apache-2.0)
                       so a group can hold groups
    keymap.rs          the shortcuts you can change: commands, defaults, overrides, recording
    workspace/         the window: title bar, status bar (chrome.rs), the ribbon (ribbon.rs),
                       the sidebar's tabs of the open files (sidebar.rs), project panel,
                       files and file commands (files.rs)
    editor/            one open file (Doc)
      session.rs       keeping in step with rtex: layouts, live paragraphs, page images
      pages.rs         drawing a page, split around the source box, with the compile spinner
      typing.rs        Visual mode's caret: moving, typing, input methods, the typed-text overlay
      text_selection.rs  selecting text on the pages; deleting, typing over, copying, pasting it
      formatting.rs    the ribbon's side: the state at the caret, formatting operations
      find_bar.rs      the Find and Replace bar and its highlights
      source_box.rs    the inline source box
      formula.rs       the formula editor and the TikZ source panel: under the page, which stays typeset
      table_panel.rs   the table editor: one input per cell, written into the tabular
      editing.rs       opening, typing in and leaving the box; insert spots; undo
      selection.rs     block selection and block commands
      navigation.rs    hit-testing, clicks, scrolling, zoom
      menu.rs          the right-click menu and Insert templates
      file_view.rs     non-TeX files: PDFs and images
      complete.rs      LaTeX autocomplete
  dev/inspect.rs       a headless look at blocks and pages (see below)
  dev/shots.rs         the windows drawn off screen, as PNGs (see below)
```


The interface takes its look from `ui::design` and the theme, not from literals. `cargo test
design_tokens -- --nocapture` fails on a literal radius, text size or weight, colour, shadow,
motion (a duration, a curve, a hover with no fade) or spacing (padding, margins and gaps, in the
kit's rem steps such as `.gap_2()` or in px) in `src/ui`, and lists them by file.
`src/ui/design/allow.txt` lists the literals that stay, each with its reason. [The design
system](design-system.md) lists the tokens to use instead.

Every new control in a bar, header or tab gets a `debug_selector` and an `assert_inset` check in `src/ui/workspace/insets.rs`, which runs under `cargo test` and on every pull request in CI (gpui records selectors only with debug assertions on).

## Debug without the window

`RTD_INSPECT=file.tex cargo test --release inspect -- --ignored --nocapture` prints each block's
source and typeset text; `RTD_INSPECT_PNG=dir` also writes the pages as PNGs, and
`RTD_INSPECT_EDIT='find|replace'` makes one live edit first, and `RTD_INSPECT_CARET=1` marks
where the caret can stand (`RTD_INSPECT_CHARS=text` also lists the char map of blocks containing
`text`; `RTD_INSPECT_FONTS=1` lists the first page's fonts). `RTD_TYPE=/abs/copy/main.tex cargo test --release type_on_pages -- --ignored
--nocapture` types on a real document through rtex (caret, escaping, undo steps, Enter,
Backspace, lists, an input method) and prints how long typing took to typeset. `RTD_TYPE=… cargo
test --release edit_everywhere -- --ignored --nocapture` types, presses Enter, Shift-Enter,
Backspace and Delete at the start, middle and end of every block, through rtex, and fails on a
LaTeX error, a lost caret, a caret Enter moved the wrong way or an undo that does not restore the
source (`RTD_SWEEP_ONLY=26:` or `26:enter@end` runs one block or edit and shows it). `RTD_LOG_INPUT=1`
when launching the app logs what macOS and input methods send to the pages' text input.

`RTD_SHOTS=dir cargo test shots -- --ignored` draws every window off screen with the Metal
renderer, in Sunset light and dark, Twilight Light and Dracula, and writes each as
`dir/<theme>-<window>.png`: a look at the interface with no window on screen. The workspace has a
document and a text file open but no rtex, so it shows no pages; `workspace-folded` is a narrower
one, the text file shown and the project panel folded to its rail.

Set `RTD_LOG=1` to print the rtex protocol traffic to stderr.

## Retake the screenshots

The README screenshot and GIF in `docs/images/` show the sample document in
`docs/sample/main.tex`. They were taken with the `verify-realtime-tex` project skill, which
starts a copy of the app with its own `HOME`, so no recent projects or settings of yours show in
the window.

1. Copy `docs/sample` to a scratch folder named `heat-equation`. The window title shows the
   folder name.
2. Run `.claude/skills/verify-realtime-tex/rtd.sh launch --build <scratch>/heat-equation` from
   the repo root, and wait until the pages show.
3. In Settings → Appearance, set Theme to Light and turn off Blinking caret.
4. Set the zoom menu in the status bar to 125%.
5. For `formula-panel.png`, double-click the display formula in section 2 and scroll up one
   step so the title shows.
6. For `typing.gif`, set the zoom to 150% and turn off Show sidebar (Settings → Appearance).
   Click just before "Let" in the first line of section 1 and press Left, so the caret is after
   "axis.". Then run, from the repo root:

   ```sh
   RTD_GIF_CROP=1198:690:262:0 RTD_GIF_AFTER="dclick 624 466; hotkey CmdOrCtrl+B" \
     scripts/typing-gif.sh docs/images/typing.gif " Copper spreads heat nine times faster than steel."
   ```

   The script types the sentence two characters at a time and takes a shot once the page
   settles after each. Then it double-clicks "nine" (at 624, 466 once the paragraph has
   reflowed), bolds it, and writes the GIF with ffmpeg (`FFMPEG` names another binary). If it
   stops with "frames repeat", the window stopped redrawing behind other windows. Run it again
   with `RTD_RESTORE=1`, which brings the window to the front for every input.
   The script runs on macOS only: it uses `md5 -q` and the verify skill's `rtd.sh`.
7. Take each PNG with `rtd.sh shot <name>`, copy the full-size PNG from
   `target/verify/<run>/` to `docs/images/`, then run `rtd.sh stop`.

The window is 1460 × 900 points.
