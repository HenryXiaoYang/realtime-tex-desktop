# Realtime Tex Desktop verification map

The maintained source for verifying what a user of Realtime Tex Desktop can see and do. Read this index before driving the app, then use the matching feature file as the recipe.

## Baseline preconditions

- `R=.claude/skills/verify-realtime-tex/rtd.sh` from the repo root; `$R launch --build` (add a project path or `--fresh-tour` as the feature says).
- `$R doctor` exits 0. A "not readable" window with permissions granted means the screen is locked: report that, don't drive.
- Never drive a window whose process `doctor` did not vouch for (the user's own app is the same binary).
- TeX is at `/Library/TeX/texbin`; rtex is copied from the user's support folder by `launch`.

## Driving conventions

- Target buttons, tabs, fields and native panels by name (`ax`/`axclick`, or cua-driver's `name`), and what is on the pages by window points from `$R shot` (multiply small-copy pixels by the printed factor).
- Settings opens as a separate window titled `''`: `$R windows`, then `$R use <id>`.
- Re-shoot after every action that changes layout; coordinates are only valid for the screenshot they came from.
- Start each recipe from a fresh launch unless it says otherwise; `$R stop` between recipes.

## Proof and skip reporting

- Before and after screenshots for each action, named `<feature-id>-<step>`.
- Mutations: the saved value too (`$R settings`, files under `$R home` or the project).
- Record the feature ID and the entry point used (menu, shortcut, button) with each artifact.
- An unreachable path is reported with the command tried and the unmet precondition; never reported as verified through a different path.

## Features

- [tour.md](tour.md): the first-run spotlight tour.
- [settings.md](settings.md): the Settings window: its pages, search, resets and shortcuts.
- [pages-editing.md](pages-editing.md): typing, selecting and adding blocks on the pages; formulas, TikZ, pictures and tables.
- [export.md](export.md): Export PDF through the native Save panel, and what each outcome says.
- [source-mode.md](source-mode.md): the source beside its pages, cursor and clicks linked.

Not yet mapped: Welcome window (src/ui/welcome.rs), TeX setup window (src/ui/tex_setup.rs), About window (src/ui/about.rs), terminal (src/ui/terminal.rs), command palette (src/ui/palette.rs), find bar (src/ui/editor/find_bar.rs), spell check (src/ui/editor/spell.rs), the disk-conflict banner (src/ui/editor/disk.rs), and in src/ui/workspace: project panel (files_panel.rs), outline (outline_panel.rs), the right sidebar and page setup (inspector.rs, page_setup.rs), the Table Cells dialog (cells.rs), ribbon tabs (ribbon.rs, insert_tab.rs), search in the project (search.rs), review and comments (review.rs, discussions.rs), Git (git_review.rs), Problems and the log (chrome.rs).
