# Settings

One Settings window: a search field and the page names on the left, the page on a rounded card on the right, rows with plain labels and no description lines. Every change applies at once and is saved to `settings.json`. A page's header has a reset arrow (`Reset All`) once a row on it differs from its default; Keyboard shortcuts has an undo on each row and "Reset all to defaults" at its end instead. The app has two looks, light and dark: there are no other themes, accents or color settings.

## Sub-features

- `settings-open` opens from ⌘, and Realtime Tex Desktop › Settings…; opening it again brings it forward; ⌘W closes it.
- `settings-pages` General (Startup, Saving, Export), Appearance (Window, Layout), Editor (Pages, Source, Terminal, Find), Files (Project panel), Typesetting (Engine, Performance, Troubleshooting), Keyboard shortcuts (File, Edit, Insert, Format, View, Go, Project Panel). The page shown lists its groups under its name when it has more than one.
- `settings-mode` Appearance › Theme, segments System / Light / Dark.
- `settings-fonts` Editor › Source font, Source box font, Terminal font: searchable font lists, each name in its own face.
- `settings-paths` Typesetting › rtex binary, TeX folder, Diagnostics folder with Choose….
- `settings-search` finds rows by their label and hidden keywords, not by page or group name; `No matching settings` when none.
- `settings-reset` the arrow restores the rows shown: the whole page, or during a search only the rows found.
- `settings-shortcuts` click a row's key (`Press keys…`) and press the new one: Backspace removes the shortcut, Escape cancels. A key without ⌘, ⌃ or ⌥ and a fixed one (⌘C) are refused; one in use names its owner (`⌘K is Link’s`) with Replace and Cancel.
- `settings-bad-file` a value that cannot be falls back alone; a file that is not JSON is copied to `settings.json.bad` and the defaults load.

## How to get to it (user POV)

- ⌘, in any window, or Realtime Tex Desktop › Settings… in the menu bar.
- The gear in the status bar of a project window, and in the Welcome window's title bar.
- `Open Settings` on the "rtex couldn’t start" notice, which lands on Typesetting.

## Driving it with rtd.sh

Preconditions:

- `$R launch --build`; the Welcome window is listed. `$R doctor` exits 0.

- **Open.** `$R hotkey CmdOrCtrl+,`; `$R windows` lists a new window titled `''` (860x620); `$R use <id>`; `$R shot settings-open`. General is selected, with no reset arrow.
- **Theme.** Click `Appearance`, then `Dark` (`Light` when the Mac is dark); `$R shot settings-theme`: every window changes and the arrow appears. `$R settings` has `"theme": "dark"`.
- **Reset.** Click the arrow: System is picked, the arrow is gone, `"theme": "system"`.
- **Search.** Click the search field, `$R type lualatex`; `$R shot settings-search`: Typesetting only, with the TeX folder row. `$R hotkey CmdOrCtrl+A`, `$R type zzzz`: `No matching settings`.
- **Shortcut.** `$R hotkey CmdOrCtrl+A`, `$R type recompile`; click its key, `$R hotkey CmdOrCtrl+Shift+K`: the row reads ⇧⌘K with its undo enabled; `$R settings` has `"shortcuts": {"recompile": "cmd-shift-k"}`. Click the row's undo: `"shortcuts": {}`.
- **Proof.** Shots before and after each change plus `$R settings > "$($R evidence)/settings-after.json"`.

## Gotchas

- Background ⌘, sometimes doesn't arrive right after launch; wait a second and retry once. If it still fails, `$R stop` and relaunch (orca can't click the menu bar in the background; cua-driver's `invoke_menu` can).
- The Settings window has the empty title `''`; `use` its id before driving it.
- On launch, Open files at, Outline depth and the fonts open a list over the row; shoot again before clicking an option.
- End a shortcut recording (a key or Escape) before closing the window. Until then it takes the next keys typed in a document, and Backspace there removes the shortcut.
- `launch` writes `{"tour_seen": true}`, which reads as a file from before spell check: Underline misspelled words is off and Editor shows a reset arrow from the start.
- rtd.sh has no restart-in-place: persistence is proved by the saved `settings.json`, and `settings-bad-file` only by the tests.
