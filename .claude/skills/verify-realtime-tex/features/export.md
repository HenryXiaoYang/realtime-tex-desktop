# Export PDF

Export PDF typesets the whole document into a PDF the user saves through the native Save panel. The app makes it in its cache, checks it, then puts it in place. A PDF with LaTeX errors is saved only where there is no file yet: an old one stays, also after Replace in the panel. The result is a notification at the bottom right of the pages and a text in the status bar.

## Sub-features

- `export-button` the title bar's Export PDF button (greyed out unless the active tab is a .tex file) opens the Save panel, with the main file's name and folder, from a chapter's tab too (the tour: the run's Documents, else its HOME).
- `export-shortcut` ⌥⌘E does the same.
- `export-save` Save writes the PDF where chosen; the status bar counts (`Exporting main.pdf… about 3 s left`, `Validating PDF…`).
- `export-cancel` Cancel writes nothing and changes nothing.
- `export-errors` the outcomes below.
- `export-quit` General › Export the PDF when quitting (off by default) exports each open main document beside its file, without a panel; the next window says `The old PDF was kept` when it did not replace one.

| Outcome | Notification | Button | Status bar |
|---|---|---|---|
| Good | `Exported main.pdf` / `Saved in <folder name>` | Open PDF | `Exported main.pdf · 1 page` |
| Errors, no old file | `Exported main.pdf, with LaTeX errors` | Show Problems | `Exported main.pdf with LaTeX errors (see Problems)` |
| Errors, an old file | `Kept the old main.pdf` / `The new one has LaTeX errors. …` | Show Problems | `Kept the old main.pdf: the new one has LaTeX errors (see Problems)` |
| LaTeX made no PDF | `Couldn’t export the PDF` | Show Problems | `Couldn’t export the PDF: LaTeX made none. …` |
| Damaged, or not written | `Couldn’t export main.pdf` | Dismiss | `Couldn’t export main.pdf` |
| Whole, but the app can't read it (saved) | `Couldn’t validate main.pdf` | Dismiss | `Couldn’t validate main.pdf` |

With General › Open the PDF after export on (off by default) a good PDF opens in the system viewer and its notification has no button. With View › Chapter Only on, nothing is exported and the status bar says to switch it off.

## How to get to it (user POV)

- Export PDF at the top right of a project window.
- ⌥⌘E, or File › Export PDF….

## Driving it with rtd.sh

Preconditions:

- A project window open (any folder with `main.tex`, or the tour), a .tex tab active and its pages drawn (Export does nothing before rtex runs). `$R doctor` exits 0.

- **Open the panel.** Click Export PDF (top right; position from a shot). `$R windows` lists a `Save` window.
- **Rename (optional).** `$R ax main.pdf <save-id>` finds the name field (`text field (settable), Value: main.pdf`; a search for "text field" also lists every file of the column view); `$R axset <index> "proof.pdf" <save-id>`.
- **Save.** `$R ax Save <save-id>`, then `$R axclick <index of "button Save"> <save-id>`.
- **Result.** `$R shot export-good` within 8 s for the notification; `ls -l <folder>/main.pdf` and its `shasum`. For the tour, `find "$($R home)" -maxdepth 2 -name "*.pdf"`.
- **Errors over the old PDF.** Put `\notamacro` in the text of `main.tex` on disk (the app takes the change in) and wait until Problems is not 0. Export to the same name (confirm Replace if macOS asks). `$R shot export-kept`: `Kept the old main.pdf`; its `shasum` is unchanged.
- **Proof.** The shots, and the PDF copied into `$($R evidence)`.

## Gotchas

- The Save panel ignores background keys (Return does nothing, `--restore-window` cannot focus it); only `axclick` works.
- Every click on Export PDF opens another panel; cancel extras with `ax Cancel <id>` / `axclick`.
- Only the good notification hides itself, after 8 s (hovering holds it); the others stay until dismissed. The next layout clears the status bar's text.
- In the tour, a cancelled export does not finish step 14; a PDF with errors, or an old one kept, does.
