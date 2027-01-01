# Developing Realtime Tex Desktop

This page covers where things are in the source, the layout checks, and the tools for debugging the app without its window. To build and run the app, see the [README](../README.md).

## Where things are

Each layer uses only those before it: `engine` → `render` → `document` → `ui` (what any window uses)
→ `ui/editor` (one open file) → `ui/workspace` (the window around the files) → `ui/projects`,
`ui/welcome`, `ui/about` and `main`. `cargo test layers` says where one does not, and which file is
missing here.

What the writer does goes through three folders: the edit as TeX, with no UI; the open file; the
window around it. The first comment of a file says more.

| What the writer does | `src/document/` | `src/ui/editor/` | `src/ui/workspace/` |
|---|---|---|---|
| types, moves the caret, undoes | `caret.rs` | `typing.rs`, `text.rs` | |
| selects, copies, pastes | `html.rs` | `text_selection.rs`, `selection.rs` | |
| edits TeX in a box or as source | | `source_box.rs`, `editing.rs`, `complete.rs`, `gutter.rs` | |
| adds a block (+, `/`, the Insert tab) | `insert.rs` | `blank.rs`, `insert_menu.rs`, `inserting.rs` | `insert_tab.rs`, `library.rs` |
| changes the element selected, in the sidebar | `element/mod.rs`, `element/value.rs` | `element_edit.rs` | `inspector.rs`, `figure_fields.rs` |
| tables | `table.rs`, `table_lines.rs`, `element/table.rs` | `table_handles.rs` | `cells.rs` |
| pictures | `element/picture.rs`, `element/wrap.rs` | `image_move.rs`, `hold_move.rs`, `image_resize.rs`, `autoscroll.rs` | `figure_fields.rs` |
| captions, labels and where a figure or table goes | `element/caption.rs`, `element/float.rs` | `element_edit.rs` | `figure_fields.rs` |
| page-fixed lines, arrows and pictures | `page_object.rs` (embeds page_wrap.lua, page_pictures.lua and page_pictures.tex) | `page_objects.rs`, `page_objects/` | `insert_tab.rs` |
| diagrams and graphs | `tikz.rs` | `tikz_points.rs` | `designer.rs`, `designer/` |
| formulas | `math.rs`, `element/equation.rs` | `formula.rs` | `insert_tab.rs` |
| cites and refers | `refer.rs`, `academic.rs` | `references.rs`, `numbers.rs` | `insert_tab/`, `academic.rs` |
| writes the abstract and keywords, in what the journal's class has for them | `front.rs`, `classes.rs` | `blank.rs` | `academic.rs` |
| formats text, makes headings and lists | `format.rs`, `styles.rs`, `element/heading.rs`, `element/list.rs` | `formatting.rs`, `authoring.rs` | `ribbon.rs`, `widgets.rs` |
| sets up the page | `preamble.rs`, `pagelayout.rs`, `element/document.rs` | `preamble_panel.rs` | `page_setup.rs`, `layout_edit.rs`, `authoring.rs` |
| writes in several files | `main_file.rs`, `whose.rs` | `chapters.rs`, `elsewhere.rs`, `performance.rs` | `main_file.rs` |
| goes by the outline | `outline.rs` | `session.rs` | `outline_panel.rs`, `headings.rs`, `rows.rs` |
| finds and replaces | `find.rs`, `search.rs` | `find_bar.rs` | `search.rs`, `academic.rs` |
| reviews, comments, goes back to a version | `review.rs` | `authoring.rs`, `history.rs` | `review.rs`, `discussions.rs`, `git_review.rs` |
| checks spelling | `spell.rs` | `spell.rs` | |
| right-clicks | | `menu.rs` | |
| opens, renames and saves files | `file_refs.rs` | `disk.rs`, `file_view.rs`, `file_view/` | `files.rs`, `files_panel.rs`, `file_ops.rs`, `marks.rs` |
| exports a PDF | | `export_progress.rs` | `chrome.rs` |
| moves about, zooms, reads | | `navigation.rs`, `pages.rs` | `navigate.rs`, `reader.rs`, `thumbnails.rs` |

What these stand on:

| In `src/document/` | |
|---|---|
| `mod.rs`, `preview.rs` | what is typeset where: the pages of the last full run, with the live paragraphs over them |
| `blocks.rs` | the pages as blocks to edit, made from rtex's spans |
| `wrapped.rs`, `columns.rs` | the paragraphs of a body in one environment, and the lines of a page of columns, which rtex tells as one |
| `glyphmap.rs` | which source a glyph on the page comes from |
| `scan.rs` | reading TeX without typesetting it: verbatim, formulas, comments, groups |
| `command.rs` | a command in the source with its `[options]`: found, read and changed |
| `fuzz.rs` | randomised tests of the edits |

| In `src/ui/editor/` | |
|---|---|
| `mod.rs` | `Doc`, one open file: its state, opening and saving, starting rtex, drawing |
| `text.rs` | `Source`, the text and its undo steps; `Doc::replace`, the one way the text changes |
| `blocks.rs` | `Blocks`, the blocks of the pages, with what is worked out from them: caret maps, lines, text |
| `session.rs` | what rtex answers: layouts, live paragraphs, errors |
| `images.rs` | the pages as images, drawn as they come near the view |
| `saved_pages.rs` | the last typeset pages, shown while a document reopens |
| `e2e/` | tests with a real rtex, run by hand |

| In `src/ui/workspace/` | |
|---|---|
| `mod.rs` | `Workspace`, a window: its state and where its parts go |
| `chrome.rs`, `layout.rs` | the title bar, the tabs and the status bar; what steps aside as the window narrows |
| `project_panel.rs`, `rows.rs` | the panel of files and outline; the rows both lists are made of |
| `ribbon.rs`, `ribbon_tools.rs`, `insert_tab.rs` | the ribbon's tabs |
| `insert_tab/` | the dialogs for citations and references, and the command palette |
| `runtime.rs` | the tabs opened again, and engines paused (View → Performance) |
| `notices.rs` | notifications that must not be missed |
| `tour.rs` | the tour |
| `insets.rs`, `tab_walk.rs`, `paper.rs`, `chapters.rs` | tests of whole windows: edges, the Tab key, a paper's tools, several files with a real rtex |

| In `src/ui/` | |
|---|---|
| `mod.rs`, `themes.rs`, `palette.rs` | the start of the UI, its colours, and the marks on the pages |
| `controls.rs`, `card.rs`, `dialog.rs`, `tab.rs` | buttons, menus and fields; the card and the split in a window; dialogs; the Tab key |
| `actions.rs`, `keymap.rs` | every command by name; its shortcut |
| `settings/` | the settings (`model.rs`) and their window |
| `projects.rs`, `welcome.rs`, `about.rs`, `unsaved.rs` | the windows open, the welcome and About windows, closing with edits not saved |
| `table_size.rs`, `saved_blocks.rs` | what the ribbon and the + menu both have: the grid that sizes a table; the blocks saved by name |
| `terminal.rs`, `tex_setup.rs`, `app_icon.rs` | the terminal, setting up LaTeX, the app's icon |

| In `src/` | |
|---|---|
| `main.rs` | the app's start: menus, keys, the first window |
| `engine/mod.rs`, `engine/process.rs`, `engine/protocol.rs` | rtex: its process, and what is said to it and by it |
| `engine/download.rs`, `engine/tex_install.rs` | rtex and TeX Live fetched by the app |
| `engine/packages.rs`, `engine/project.rs` | a project's packages and its own preferences |
| `render/` | pages, fonts, pictures and PDFs to pixels |
| `dev/` | a look at a document without the window, and the check of this page |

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

For paste and undo regressions, put LuaLaTeX on PATH, set `RTEX_BIN` and run
`cargo test --release --locked -- --ignored --test-threads=1 clipboard_frames_keep_structured_text a_paste_beside_a_block --nocapture`.
The clipboard test checks surrounding text and the cached page image while rtex typesets a
replacement. It also injects an early paragraph removal so the check does not depend on a slow
machine. The menu test clicks the original formula position after undo, since comparing source
alone cannot detect leftover space from a removed block.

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

`cargo test --release --locked portable_drag_latency -- --ignored --nocapture`
uses GPUI's portable headless test platform. Put LuaLaTeX on PATH and set RTEX_BIN
for your OS. The test measures synthetic input through scene construction and CPU
composition of page images, masks and word crops at 2×. It reports event/scene and
CPU replay costs separately; the 50 ms limit applies to their sum on every drag
sample, the table drop and the Wrap click. It checks that text and pictures stay
visible through layout replacement. The normal test suite also checks cropping at
1× and 2× and wrap geometry without TeX. Neither test times platform GPU work,
window presentation, monitor refresh or the final TeX pass. The saved frames show
only the software-composited layers, not font rendering for the UI or vector strokes.

For wide tables, run `cargo test --release --locked wide_table -- --ignored --test-threads=1 --nocapture`.
The drag fixture uses a 2× CPU replay and checks the colored body text, headings and
lifted table on each sampled frame, including the switch to the new page rasters.
The layout fixture needs `pdftotext`: it checks words underneath the graphic and
counts them across the preview and export, including a tall minipage and a footnote.

Run `cargo test --release --locked large_edit_costs -- --ignored --nocapture`.
This creates 500 synthetic pages, inserts 30 characters near the end in each of three
modes and compares the resulting block ranges and outline with a full rebuild.
The modes exercise a direct insertion, a caller supplying the entire buffer and a
Source editor rope change. Repeat on the same machine and compare the median time
per edit for each mode separately. These timings exclude TeX, drawing and display
latency. For a real scroll test set `RTD_TYPE` to the absolute path of a disposable
project copy and run `cargo test --release --locked page_images_stay_near_the_view --
--ignored --nocapture` with rtex available.
