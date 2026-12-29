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
    download.rs        rtex fetched from its GitHub release, checked and unpacked
    tex_install.rs     TeX Live installed by the app when no LuaLaTeX is found
  document/            the document model, no UI
    preview.rs         pages from the background layout plus live paragraph overlays
    blocks.rs          editable blocks: spans, with display math split out
    outline.rs         the section outline, and renaming, promoting and moving headings
    file_refs.rs       the names of files in the TeX, followed when the files move
    glyphmap.rs        click-to-source: glyph text aligned with the visible source
    whose.rs           whose text a printed line is: the file and place a click is on, in a
                       document of several files
    scan.rs            reading TeX without typesetting it: verbatim, formulas, pictures,
                       comments, groups, environments; text escaped as TeX
    caret.rs           where a caret stands among glyphs; typing, Enter, Tab, Backspace as edits
    main_file.rs       which file of a project LaTeX runs: main.tex, \documentclass, % !TEX root
    classes.rs         what the classes of papers want: references, abstract, keywords, tables
    front.rs           a paper's abstract and keywords: where they are, and where new ones go
    find.rs            find and replace over the printed text
    search.rs          what Find would match in a file, with no pages, for Search Project
    html.rs            rich text pasted from other apps (their HTML) as TeX
    math.rs            which formula a spot is in, and the TeX inside its delimiters
    table.rs           a tabular's cells, and the edits that change a cell, a row or a column
    table_lines.rs     where a typeset table's column and row lines are, from its glyphs
    format.rs          formatting as source edits: inline commands, sizes, colours, fonts, lists,
                       alignment, styles, packages
    styles.rs          named text styles: one-argument macros in the preamble
    insert.rs          what the Insert tab puts in, and the labels and citations it offers
    element.rs         the element the sidebar edits (figure, table, heading…) and its fields
    preamble.rs        the preamble as page setup shows it: packages, paper, margins
    pagelayout.rs      line spacing, paragraph spacing, header and footer as preamble lines
    review.rs          tracked changes (the `changes` package): accept and reject
    spell.rs           the words a document prints, with their source ranges
    tikz.rs            a TikZ picture's `(x,y)` points in its source
    fuzz.rs            randomised tests of the source editors
  render/              rasterizing (skrifa, tiny-skia, hayro)
    mod.rs             display lists to pixels, dark paper
    resources.rs       fonts (OpenType, Type1 via pdftex.map) and images (PNG, JPG, PDF)
    viewer.rs          PDF and image files opened as tabs
  ui/
    mod.rs             the window: the workspace, the editors and the settings
    settings/          settings and the Settings window
      model.rs         the settings, their defaults and settings.json; applying them
      fields.rs        the controls: switch, number, dropdown, text, path, font
      rows.rs          a page's groups and rows: a title and its control, matching and reset
      pages.rs         the pages and the settings each lists
      window.rs        the Settings window: the search, the pages' names and the page picked
    keymap.rs          the shortcuts you can change: commands, defaults, overrides, recording
    palette.rs         the editor's colours: marks on the pages, dark paper and ink
    themes.rs          beui's light and dark colours, and the kit's theme made from them
    projects.rs        the projects opened before, kept in projects.json
    welcome.rs         the welcome window: recent projects, new, open
    about.rs           the About window
    app_icon.rs        the icon the system shows for the app
    tex_setup.rs       setting up LaTeX: TeX Live installed by the app, or found
    terminal.rs        a terminal in the right panel (alacritty's model)
    unsaved.rs         closing or quitting with edits not saved: Save, Don't Save, Cancel
    workspace/         the window around the documents
      mod.rs           title bar, project panel and status bar, laid out like Zed
      chrome.rs        the title bar (tabs, view switches, Export) and the status bar
      layout.rs        which panels step aside as the window narrows
      project_panel.rs   the panel of the file tree and the outline, with their titles and buttons
      rows.rs          what both lists share: rows, keys, highlight, filter
      files_panel.rs   the file tree: reading, selecting, dragging
      file_ops.rs      moving, copying, renaming and trashing files, and undoing it
      marks.rs         the signs on a file: Git, errors, unsaved edits, the main file
      outline_panel.rs   the outline: going to headings, renaming and moving them
      headings.rs      the headings of the whole document, and which can change places
      files.rs         the project's files: opening in tabs, renaming
      search.rs        Search Project (⌘⇧F)
      ribbon.rs        the ribbon's Home tab
      insert_tab.rs    the ribbon's Insert tab
      widgets.rs       swatches, the table-size grid, a segmented choice
      inspector.rs     the sidebar: the element at the caret or selected, and its settings
      page_setup.rs    the sidebar's page setup: paper, margins, packages
      notices.rs       notifications that must not be missed, each with its action
      tour.rs          the tour: a scratch project (tour/) and a card per step
      insets.rs        layout checks: no control touches its bar's edge (tests)
    editor/            one open file (Doc)
      session.rs       keeping in step with rtex: layouts, live paragraphs, page images
      saved_pages.rs   the last typeset pages, shown while a document reopens
      disk.rs          the file on disk changed by something else while open
      pages.rs         drawing a page, split around the source box, with the compile spinner
      typing.rs        Visual mode's caret: moving, typing, input methods, the typed-text overlay
      text_selection.rs  selecting text on the pages; deleting, typing over, copying, pasting it
      formatting.rs    the ribbon's side: the state at the caret, formatting operations
      inserting.rs     the Insert tab's edits at the caret
      element_edit.rs  the sidebar's side: the element's fields, set as undo steps
      preamble_panel.rs  the preamble's source in the sidebar's Document panel
      find_bar.rs      the Find and Replace bar and its highlights
      source_box.rs    the inline source box
      formula.rs       the formula editor and the TikZ source panel: under the page, which stays typeset
      tikz_points.rs   a TikZ picture's points as dots to drag
      table_panel.rs   the table editor: one input per cell, written into the tabular
      table_handles.rs   sizing a table by dragging its lines on the page
      image_move.rs    moving a figure by dragging its picture
      image_resize.rs  resizing and turning a figure's picture by its handles
      autoscroll.rs    the pages scroll while a drag nears their top or bottom
      blank.rs         adding a block: the + beside the text, the empty block typed into, its room
      insert_menu.rs   what can be added as a block, and the menu that offers it
      editing.rs       opening, typing in and leaving the box; undo
      selection.rs     block selection and block commands
      navigation.rs    hit-testing, clicks, scrolling, zoom
      elsewhere.rs     the note beside text of another file, and going there
      menu.rs          the right-click menu: what the click was on, its rows, the Add templates
      spell.rs         spell checking with the system's checker
      export_progress.rs  how far a PDF export has got
      file_view.rs     non-TeX files: PDFs and images
      complete.rs      LaTeX autocomplete
      e2e/             end-to-end tests with a real rtex (ignored; run by hand)
  dev/inspect.rs       a headless look at blocks and pages (see below)
```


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

## Measuring edits in a large document

Run `cargo test --release --locked large_edit_costs -- --ignored --nocapture`.
This creates 500 synthetic pages, inserts 30 characters near the end in each of three
modes and compares the resulting block ranges and outline with a full rebuild.
The modes exercise a direct insertion, a caller supplying the entire buffer and a
Source editor rope change. Repeat on the same machine and compare the median time
per edit for each mode separately. These timings exclude TeX, drawing and display
latency. For a real scroll test set `RTD_TYPE` to the absolute path of a disposable
project copy and run `cargo test --release --locked page_images_stay_near_the_view --
--ignored --nocapture` with rtex available.
