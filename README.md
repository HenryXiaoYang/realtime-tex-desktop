<p align="center">
  <img src="assets/icon.png" alt="Realtime Tex Desktop logo" width="128">
</p>

<h1 align="center">Realtime Tex Desktop</h1>

<p align="center">
  A WYSIWYG LaTeX editor for macOS. You type on the typeset pages.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache-2.0"></a>
</p>

![A short article in Visual mode. A display formula is open in the formula panel, with its TeX under the typeset formula.](docs/images/formula-panel.png)

The pages in the window are the real LuaLaTeX output from the
[realtime-tex](https://github.com/HenryXiaoYang/realtime-tex) engine (`rtex serve`). You write on
them as in a word processor. Click in a paragraph for a caret and type. rtex re-typesets the
paragraph in milliseconds, so the lines reflow as you write. Bold, fonts, lists and styles come
from a Word-like ribbon, and each one is an edit to the `.tex` file. Double-click a formula to edit
its TeX in a panel under it. To work in TeX anywhere else, right-click a paragraph and choose
**Edit Source**. Its source opens in place, and the rest of the page stays typeset. The app is
written in Rust with [GPUI](https://gpui.rs) (through gpui-kit).

![Typing on a typeset page. The sentence "Copper spreads heat nine times faster than steel." goes in after "axis." and the paragraph reflows with each keystroke. Then "nine" is double-clicked and made bold with ⌘B.](docs/images/typing.gif)

## Highlights

- Type, select, copy and undo on the typeset pages, with input methods composing in place.
- Format text from a Word-like ribbon: fonts, sizes, colours, lists, alignment and styles.
- Edit a formula in a panel with symbol buttons while the page redraws it on each keystroke.
- Open any paragraph, macro, reference or citation as its TeX source in place.
- Insert tables, pictures, TikZ pictures, links, cross-references, footnotes and citations.
- Change a figure, table, heading, equation or the page setup from the sidebar.
- Switch to Source mode for the whole file in a code editor, with its pages beside it.
- Find and replace over the printed text, through markup.
- Drag a picture or any block to a new place; wrap text around pictures; crop them.
- Spell check with the system's dictionaries, comments, named text styles and tracked changes.
- Export a PDF, or an OpenDocument file for Word.
- Pick a light and a dark theme, including ports of VS Code themes, and change any color.

The [guide](docs/guide.md) describes every feature.

## Get started

Build and run the app from source, with a folder (it opens `main.tex`) or a `.tex` file:

```sh
cargo run --release -- path/to/project
```

To package the app:

```sh
scripts/bundle.sh   # builds "Realtime Tex Desktop.app"
scripts/dmg.sh      # a .dmg to share: the app with rtex inside, ad-hoc signed
```

### Get a build from CI

Every push to `main` or `experimental`, and every pull request, runs `.github/workflows/build.yml`:
the tests, then a build for macOS (Apple chip and Intel, a .dmg with rtex inside), Windows x86_64
(a .zip of the .exe) and Linux x86_64 and arm64 (a .tar.gz of the binary). The packages are the
run's artifacts, on its page under Actions. Pushing a tag `v<version>` also makes a draft GitHub
Release with all of them; check it and publish it by hand. The builds are not signed or notarized,
so macOS and Windows warn on first launch. On Windows and Linux the app downloads rtex at first
launch.

## Requirements

- LuaLaTeX, from a TeX distribution. Without one, Set Up LaTeX (from the welcome window, and at
  the first launch) installs the full TeX Live without its documentation (about 5 GB, no
  administrator password) from the fastest CTAN mirror, or says how to install the system's
  own: MacTeX, MiKTeX or TeX Live's Windows installer, or the Linux distribution's packages.
- `rtex`: `$RTEX_BIN`, else `rtex` on `PATH`, else the copy inside the app, else the copy the app
  downloads for itself from the rtex releases into its own folder (at launch, when there is none). rtex's build files go to `~/Library/Caches/realtime-tex-desktop`.

## Essential shortcuts

| Shortcut | |
|---|---|
| ⌘S | Save |
| ⌘Z / ⌘⇧Z | Undo / redo |
| ⌘B ⌘I ⌘U | Bold, italic, underline |
| ⌘M | Insert a formula |
| ⌘F | Find (⌘⌥F with the replace row) |
| ⌘⇧E | Switch between Visual and Source |
| ⌘⇧R | Recompile (full LaTeX run) |
| ⌘⌥E | Export PDF |
| ⌘⌥⇧E | Export for Word (.odt) |
| ⌘, | Settings |

The [full list](docs/guide.md#keyboard-shortcuts) is in the guide. You can change every shortcut
in Settings → Keyboard shortcuts.

## Documentation

- The [guide](docs/guide.md) covers every feature, all the shortcuts and the settings.
- [Developing Realtime Tex Desktop](docs/development.md) covers the source layout, the layout
  checks, headless debugging and how to retake the screenshots.

## License

Realtime Tex Desktop is licensed under the [Apache License 2.0](LICENSE). Forks and
redistributions must keep the [NOTICE](NOTICE) file, which credits the original project and its
author.
