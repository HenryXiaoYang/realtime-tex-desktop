# Changelog

## Unreleased

- Bullets over a quote of several paragraphs keep the quote whole.
- Quitting with an empty document open no longer waits.
- Backspace deletes an item's only letter, and a tie at the start of a text.
- Words no longer vanish from the PDF after a comment: Backspace at the start of a line, an item or
  a paragraph keeps them out of the comment above, and headings, tables and options that end in a
  comment no longer stop LaTeX.
- Backspace or Enter in a list item no longer deletes the items before it on the same source line. A
  list split in two keeps its options, and comments before its first item stay.
- Deleting or replacing a whole source line no longer splits the paragraph, nor does Shift-Enter at
  its end.
- A letter typed, pasted or composed right after a command such as `\item` or `\LaTeX` no longer
  joins its name, also after Undo or when bold is taken off, and a `[` typed first in an item is
  printed.
- Editing a caption leaves its citations, references and formulas as they are, and a short title may
  have brackets.
- Columns and lines go into tables with number columns (`S`, `D`) and repeated ones without breaking
  them. Numbered on or off keeps an `alignat`'s columns.
- Text pasted from Google Docs is no longer all bold, and bold paragraphs paste as paragraphs.
- Renaming or moving a file also updates `\input` without braces, listings, `\includepdf`,
  `\import`, subfiles and your own packages, and says which names and files it could not change.
- A paragraph that shares a group with another is no longer dragged out of it, which stopped LaTeX.
- Text half typed in a LaTeX box or in the preamble panel is no longer lost when its tab, its window
  or the app closes, also with Auto-save on.
- Text typed or changed beside the code in Source mode is no longer lost at the next key. The pages
  there leave the keys to the code, and Undo takes such a change back.
- A save that fails midway, for example on a full disk, leaves the file as it was.
- An export with LaTeX errors never replaces a PDF that is already there. The old one is kept, and
  the app says so.
- One bad value in the settings file no longer resets all your settings.
- A shortcut left half recorded in Settings no longer takes the keys typed in a document.
- Another style on a heading keeps its label, its short title and the paragraph after it.
- rtex 0.0.12, which the app downloads by itself: a paper opens on its last pages and can be typed
  in sooner, typing goes on while a new layout comes in, a loop in the TeX no longer blocks later
  edits, and the theorems and environments of a class in the project are typed in on the page.
- Deep in a long paper, the page stays under the pointer as you zoom, and a jump, a page number and
  the edge scrolling go by what is in view.
- A long paper no longer stops for up to half a second when typing pauses and its words are
  spell-checked.
- The status bar says Typesetting until LaTeX has run for the last time, and a reference shows the
  number it is to get until then, not ??.
- The result under a formula's source is of the text as it is now, in a fast edit too.
- A paper whose whole body is in one environment (`spacing`, `multicols`, `CJK*`), a long list or a
  long paragraph no longer freezes the window as you type. A click there puts the caret on the word
  clicked, also after a footnote.
- Blocks moved, copied, duplicated or deleted from inside such an environment to outside it leave
  its `\begin` and `\end` in place, and a deleted listing or `\verb` leaves no brace behind.
- Click in the text right after an equation that starts its paragraph to type there.
- Bold, a color or another format over a whole paper goes on its text alone, also in headings,
  captions and tables, and the paper still typesets. Bold, italic and the like pressed again take it
  off every paragraph.
- Enter after a web address with a percent sign no longer closes the app, nor does a table or a
  `\usepackage` that is not finished.
- Insert a table or a cross-reference into a long paper, open a search result, type in a large table
  or put the caret in a title or bold text without a wait.
- A figure made anew by its script shows on the pages after Recompile. Photos and dense plots are
  drawn smoother, a page with several keeps up as you type, and an opened photo takes less memory.
- The terminal has a font and size of its own in Settings → Editor, and no longer follows the source
  font. It starts out in Maple Mono at 13, which comes with the app and has the Nerd Font icons.
- The terminal goes on after an accent key or an empty paste.
- Type Chinese, Japanese and Korean in the terminal: the text shows at the cursor as you compose it,
  and goes to the shell once you choose it.
- Replace All, its undo, paste and reload keep each paragraph of a long paper in place on the
  pages, and no longer freeze the window.
- A picture's Width refuses a percentage typed with `\linewidth` after it, blue text such as
  tracked insertions is lighter on dark pages, and the status bar says Typesetting until the
  first pages and why Next Misspelling found nothing.
- Spell check reads the document's language from babel, polyglossia or the class, else takes
  yours, so mistypings such as “teh” are underlined.
- Recompile (⌘⇧R) while a LaTeX run is under way restarts the typesetting engine, so a run that
  loops no longer leaves the pages compiling forever. The file is saved first.
- Right-click on the pages for a short menu about what you clicked: selected text, a misspelled
  word, a paragraph, a table's cell, a picture, a formula, several blocks or empty space. Selected
  text stays selected, and Cut and Copy take it and not its paragraph. Replace a picture with its
  caption and size kept. Paste beside a block goes in as text, not as raw LaTeX.
- Draw the app with [beui](https://github.com/HenryXiaoYang/beui-for-gpui): its light and dark
  themes, Inter, the document on a rounded card, and its motion. Drag a file's tab to move it.
  The other themes, theme files, accent and page colors are gone.
- Tab goes from field to field, then to a dialog's main button, and stays in the dialog or panel;
  F6 goes to the next part of the window and Escape back to the page. ⌘Return presses the main
  button from a field of several lines.
- Work with files in the project panel as in a file manager: keys, several files selected, drag into
  folders and from Finder or Explorer, cut, copy, paste, duplicate and undo. Moving or renaming a file
  that the TeX names asks before it changes those names. Rows show unsaved edits, LaTeX errors and
  the state in Git, and a filter finds files by name.
- See the whole paper in the outline, also when it is in several files. Fold sections, filter them,
  rename, promote, demote and move them, and list pictures, tables and equations.
- Add a paragraph, equation, picture, table, section or list from a + beside the text, with ⌘↩,
  or with / in an empty paragraph, and type it on the page. Click under the text to go on writing.
  A document with no text opens as an empty page.
- Add an abstract and keywords from the +, a right-click, the Insert tab or the Insert menu. They are
  typed on the page and go where the paper's class wants them, in its own form, and into the main file
  from a chapter. A paper that has them takes you to them.
- A new table, or spreadsheet cells pasted as one, has the lines journals ask for and its caption
  above: `booktabs`, or what IEEE, MNRAS and REVTeX use. Tables you have stay as they are; **Caption
  position** in the side panel moves a caption above or below.
- Click text that is in another file of the paper, and a note beside it names the file. **Edit
  There**, or Return, opens it with the caret at the same word and the page where it was; a source
  in the list of references leads to its entry in the .bib file. The status bar no longer lists the
  files to open for a main file with no text of its own.
- A picture, table, graph, equation or page break from the ribbon, the menu bar or a shortcut goes
  beside the caret's paragraph, as from the +, and no longer splits a word or a sentence. An
  equation has no blank line over it, which LaTeX would print as an empty line.
- A citation, cross-reference or footnote put in with the caret inside a word goes to its end.
- The status bar counts the words of a whole paper in several files, with what is typed in its other
  tabs, and with a chapter open those of the chapter. It says which. Parts of formulas, section
  numbers and the title no longer count as words.
- Undo Enter or a paste of blocks over a selection in one step in a long session too, where it took
  two and the first brought back the text without the selection.
- Call the drawing tool Diagram everywhere, and the button with ready-made TikZ code TikZ Templates.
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
  command, a DOI, a label, a branch or a picture's setting cannot be used.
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

- Cite by author, year or title, several sources at once, and refer to any heading, picture, table
  or equation, with a label or without. Its number comes to the page by itself.
- Graph a function as you type it, or points typed or pasted into a table.
- Set pictures and tables in the side panel: the file from the project, the width by a number or a
  column, across both columns, where it goes, and a table's lines.
- Set the page from menus, in the main file whichever chapter is open. Packages are found by name.
- Choose a color by eye, by its code or from those the paper has, and a list's numbers as they print.
- Show the latest text of every file of a document on its pages and in the exported PDF, typed in
  any tab or changed on disk.
- Go on typesetting after a run that failed on a half-typed `\label`.
- Number a `\label` or a new citation typed by hand once its key is left.
- Typeset `\include{folder/file}` when the main file is itself in a folder of the project.
- Preview an included chapter, adjust the page image budget and inspect performance.
  Reuse saved page images and unchanged search paragraphs between edits.
- Use Layout, References and contextual ribbon tabs, drag sections in the outline,
  copy formatting, adjust a ruler, track visual typing and switch to Focus.
- Manage BibTeX and custom commands, import a DOI, find equations and symbols,
  and preview project-wide label renames and prose replacements.

### Editing and navigation

- Go on typing over the end of a line, in a new paragraph too: what follows makes room at once, in its
  own column, while footnotes and page numbers stay where they are.
- Edit papers in a template with a class of its own on the page, and open a selected block with the
  button over it.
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

- Pin the official rtex download to 0.0.12. With engines that send restored layouts,
  preserve pending edits and wait for a fresh layout before completing an export.
