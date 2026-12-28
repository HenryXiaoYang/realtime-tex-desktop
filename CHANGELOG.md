# Changelog

## Unreleased

- Right-click on the pages for a short menu about what you clicked: selected text, a misspelled
  word, a paragraph, a table's cell, a picture, a formula, several blocks or empty space. Selected
  text stays selected, and Cut and Copy take it and not its paragraph. Replace a picture with its
  caption and size kept. Paste beside a block goes in as text, not as raw LaTeX.
- Draw the app with [beui](https://github.com/HenryXiaoYang/beui-for-gpui): its light and dark
  themes, Inter, the document on a rounded card, and its motion. Drag a file's tab to move it.
  The other themes, theme files, accent and page colours are gone.
- Tab goes from field to field, then to a dialog's main button, and stays in the dialog or panel;
  F6 goes to the next part of the window and Escape back to the page. ⌘Return presses the main
  button from a field of several lines.
- Work with files in the project panel as in a file manager: keys, several files selected, drag into
  folders and from Finder or Explorer, cut, copy, paste, duplicate and undo. Moving or renaming a file
  that the TeX names asks before it changes those names. Rows show unsaved edits, LaTeX errors and
  the state in Git, and a filter finds files by name.
- See the whole paper in the outline, also when it is in several files. Fold sections, filter them,
  rename, promote, demote and move them, and list figures, tables and equations.
- Add a paragraph, equation, picture, table, section or list from a + beside the text, with ⌘↩,
  or with / in an empty paragraph, and type it on the page. Click under the text to go on writing.
  A document with no text opens as an empty page.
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
