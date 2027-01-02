# Source mode

A .tex file's other view: the TeX source in a code editor on the left and its typeset pages on the right, with a divider that drags. The pages there are a preview: they follow the edits as the user types, a caret on them shows where the code cursor is, and a click on them puts the code cursor on the character clicked (a formula or picture: its block's start). A click on either side lights up the same place on the other for a moment. The ribbon keeps only Review and View, and the right sidebar is not available.

## Sub-features

- `source-switch` the `Visual | Source` switch in the title bar, between Recompile and Export PDF, or ⌘⇧E. Settings › Editor › Pages › "Open .tex files in" picks the one a file opens in; a project opened again gives each tab its last one, and files of the tour always open in Visual. Other files have no switch.
- `source-split` the code editor left, the pages right, no source box on the pages (the preamble is edited in the Document panel in Visual).
- `source-live` typing in the code editor re-typesets the pages; the page caret follows the code cursor.
- `source-jump` a click on the pages puts the code cursor at the character boundary nearest the click and keeps the editor focused.

## How to get to it (user POV)

- `Source` in the title bar of a .tex tab, or ⌘⇧E (View › Switch Visual / Source).
- Show in Source: under More in the pages' right-click menu, or in the menu of an outline row.

## Driving it with rtd.sh

Preconditions:

- A folder with `main.tex`: `Alpha brown fox.`, a display formula, `Second lazy dog.`; `$R launch --build <folder>`; pages drawn, the status bar starts with `Page 1 of 1`. `$R doctor` exits 0.

- **Switch.** `$R shot source-before`; click `Source`. `$R shot source-split`: source left with line numbers, the page right, the ribbon's tabs Review and View only.
- **Type.** Click past the end of the `Alpha` line, `$R type " Added"`; `$R shot source-typed`: "Added" on the page with the caret after it.
- **Jump.** Click just left of `lazy` on the page, `$R type "X"`; `$R shot source-jump-typed`: `Xlazy` in the code and on the page.
- **Back.** `$R hotkey CmdOrCtrl+Shift+E`; all the ribbon's tabs and the pages are back with the edits.
- **Proof.** `$R hotkey CmdOrCtrl+S`, then `grep -nE "Added|Xlazy" <folder>/main.tex`; the file copied into `$($R evidence)`.

## Gotchas

- At 100% a letter page is wider than its half of a 1460-point window; use the zoom menu's Fit Width.
- The page caret blinks; a single shot may catch it off.
- Click a page, not the grey beside it: what is typed then shows on the page but not in the code, and the next key in the code deletes it.
- The pages scroll to the code cursor as you type; shoot again before the next click on them.
