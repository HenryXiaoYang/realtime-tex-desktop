# Changelog

## Unreleased

- Draw the app with [beui](https://github.com/HenryXiaoYang/beui-for-gpui): its light and dark
  themes, Inter, the document on a rounded card, and its motion. Drag a file's tab to move it.
  The other themes, theme files, accent and page colours are gone.
- Move Terminal into a resizable right panel. The shell keeps running while hidden.
- Restore project tabs and editing modes, manage idle engines and limit page image
  memory. Track compile regressions, profile packages and enable local TeX dependencies
  from View → Performance.
- Edit headers and footers, mix portrait and landscape sections, wrap figures,
  merge and resize table cells, and insert equation templates from the visual editor.
- Browse the Git graph, inspect commit diffs and manage local branches from Review.
- Read typeset pages with a folding outline and annotate passages using project threads.
- Design PGFPlots charts and TikZ diagrams from Insert, including sampled functions,
  movable shapes and connected arrows. Reopen unchanged drawings for updates.
- Virtualize page rendering, cache parsed PDFs and layout paths, bound decoded image memory,
  shut down `rtex` off the UI thread, and make settings/projects/theme saves atomic. Polish
  the right-side terminal, Reading Mode, Focus Mode, dialogs, and bottom panel controls.

### Nothing fails without a word

- Keep a dialog open, with what was typed and the reason at its field, when a BibTeX entry, a
  command, a DOI, a label, a branch or a figure's setting cannot be used.
- Rename a label together with its references from the side panel, on Enter or as the field is
  left. A key in use, or one that references still need, is refused.
- Link the .bib file a paper cites from, in the main file and as its class or biblatex asks.
- Open the formula editor from Formula, Equation and ⌘M, and give Citation, Cross-reference,
  Symbol, Link and Footnote a place in the text before they ask for anything.
- Show and step sizes set in points, escape `%` and `&` in headers and footers, bring `float`
  for `[H]`, and drop a numbered list's label when it becomes bullets.
- Open the file a LaTeX error is in, refuse shortcuts that are editing keys, and open the one
  Settings window on the page asked for.

### Long documents and academic writing

- Preview an included chapter, adjust the page image budget and inspect performance.
  Reuse saved page images and unchanged search paragraphs between edits.
- Use Layout, References and contextual ribbon tabs, drag sections in the outline,
  copy formatting, adjust a ruler, track visual typing and switch to Focus.
- Manage BibTeX and custom commands, import a DOI, find equations and symbols,
  and preview project-wide label renames and prose replacements.

### Editing and navigation

- Jump to a page, bookmark a location, retrace navigation and preview references. Use the
  command palette, quick file picker or the Home, Insert, Layout, References, Review and View tabs.
- Browse page thumbnails, reuse saved TeX blocks, paste spreadsheet ranges and snap TikZ points.
- Follow system appearance changes while the app is open. Command-H hides the app on macOS.
- Reduce typing work in long files by applying smaller source changes, indexing placed lines,
  counting words in the background and delaying outline refresh after ordinary text edits.
- Keep only requested TeX font mappings in memory. Share the two texts across redraws of
  the version comparison dialog.

### Reviewing and saving

- Compare named checkpoints, automatic versions (made at least five minutes apart) and
  recovered drafts. They follow a file or folder renamed in the project panel. Check document
  health and validate the structure of exported PDFs.
- Review attributed edits and local discussions. Inspect Git history, resolve conflicts
  and confirm staging for the active file.
- Stop a save when a previously loaded file disappears or its contents cannot be verified.
  A deleted file can be written again from the dialog.

### Engine

- Pin the official rtex download to 0.0.11. With engines that send restored layouts,
  preserve pending edits and wait for a fresh layout before completing an export.
