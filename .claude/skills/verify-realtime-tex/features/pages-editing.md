# Pages editing

The user writes on the typeset pages: a click in text, a table's cell included, puts a caret there, and typing goes into the .tex file and is re-typeset live (Enter starts a paragraph). A single click on a display formula, picture or TikZ drawing selects it (an outline, and its settings in the right sidebar). A double-click on a formula opens the Formula panel with its TeX; on TikZ, the `TikZ` panel; on other macro text, the LaTeX source box. Escape or a click outside closes them and keeps the edit. New blocks come from the + in the margin, ⌘↩, or / in an empty paragraph.

## Sub-features

- `pages-type` click in a paragraph, type, the page re-typesets with the words.
- `pages-word` double-click a word in running text selects it; the ribbon's B makes it bold (`\textbf` in the source).
- `pages-add` ⌘↩, / in an empty paragraph, or the + beside a block (⌥-click: above) opens a menu with the field `What to add` (Paragraph, Equation, Picture, Table, Section, lists, Quote, Code, …). The block is typed on the page; nothing is written before its first letter.
- `pages-select` a single click on a display formula outlines it, with an `Edit Formula` button, and shows `Formula` (Numbered, Label) in the sidebar.
- `pages-box` double-click a formula opens the Formula panel (`Formula` / `Esc or $ to finish`, the TeX between the delimiters, symbol tabs); the page itself redraws the formula, no preview under the panel.
- `pages-box-close` Escape or a click outside closes the panel or box and keeps the edit.
- `pages-undo` ⌘Z undoes on the pages.
- `pages-drag` dragging in text selects from where the press began, across lines and list items (also deep in a long list).
- `pages-triple` a triple-click selects the paragraph's text; a Shift-click extends the selection from the caret.
- `pages-image` a click on a picture selects it: 8 grips and a round ↻ handle, and `Picture` (File, Width (% of line), Alignment, Caption, …) in the sidebar. A corner scales it; the left or right grip stretches it and writes `width=` plus `height=` when the source has no `height=` yet (only `width=` when it has one); the top or bottom grip writes `height=` alone; ↻ writes `angle=`, and a turned picture keeps only ↻. No handles with `scale`, or a width that is not a plain fraction of `\linewidth`, `\textwidth` or `\columnwidth`.
- `pages-tikz` a double-click on a TikZ picture opens the `TikZ` panel (`Esc to finish`): its source, a canvas with a dot per coordinate, `+ Line`, `+ Arrow`, `+ Rectangle`, `+ Circle`, `+ Text` and more. Dragging a dot rewrites that coordinate and the page redraws.
- `pages-table` a click in a cell types there, and the sidebar shows `Table`. Lines between columns and rows drag. Cells are merged, split and sized in the Table Cells dialog: right-click › Edit Cells…, or Edit Cells on the ribbon's Table tab.
- `pages-menu` a right-click, or ⌃↩ at the caret, opens a short menu about what is there.
- `pages-elsewhere` a click on text of another file shows the note `This text is in <file>` with Edit There.

## How to get to it (user POV)

- Open a project (Welcome › Open, or `launch <folder>`) and click on the pages.
- The tour project (see [tour.md](tour.md)) has a ready document with a display formula in section 2.

## Driving it with rtd.sh

Preconditions:

- A folder with any `pic.png` and this `main.tex`; `$R launch --build <folder>`; wait until a shot shows the page and the status bar starts with `Page 1 of`. `$R doctor` exits 0.

```tex
\documentclass{article}
\usepackage{graphicx}
\usepackage{tikz}
\begin{document}
Alpha beta gamma.

\[ e^{i\pi} + 1 = 0 \]

\begin{figure}[htbp]
  \centering
  \includegraphics[width=0.5\linewidth]{pic.png}
\end{figure}

\begin{tabular}{|p{4cm}|p{4cm}|}
  \hline
  cat & dog \\
  \hline
\end{tabular}

\begin{tikzpicture}
  \draw (0,0) -- (2,1);
\end{tikzpicture}
\end{document}
```

Shoot again before every click: each edit moves what is under it.

- **Type.** Click after `gamma.`; `$R type " Hello"`; `$R shot pages-typed`: the words are on the page.
- **Bold.** `$R dclick` on `beta`; `$R hotkey CmdOrCtrl+B`; the word is bold; the file has `\textbf{beta}`.
- **Add.** Click after `Hello`, `$R key Return`, `$R type "/"`; `$R shot pages-add`: `What to add`. `$R type "bul"`, `$R key Return`, `$R type "milk"`: a bullet on the page, `\item milk` in an `itemize` in the file.
- **Formula.** `$R click` on it: an outline and `Formula` in the sidebar. `$R dclick`; `$R shot pages-box`: the panel shows `e^{i\pi} + 1 = 0` (no `\[ \]`) and the symbol tabs. `$R key Escape`; the panel closes.
- **Selection.** `$R drag X1 Y1 X2 Y2` from a paragraph's first word to its last; `$R tclick` on a paragraph; `$R click` then `$R sclick` further on. Each shot shows the highlight over exactly that text.
- **Picture.** `$R click` it: the handles, `Picture` with 50. `$R drag` the right grip outward: Width grows; the file has `width=0.<n>\linewidth, height=<h>cm`.
- **Table.** Click after `cat`; `$R type " nap"`: `Table` in the sidebar, `cat nap & dog` in the file.
- **TikZ.** `$R dclick` the line (scroll so the panel's canvas is on screen); `$R drag` a dot: the panel's source and the page's line both change. `$R key Escape`.
- **Undo.** `$R hotkey CmdOrCtrl+Z`; after ⌘S the file has lost the last edit only. Enter or typing over a selected word is one step: one ⌘Z brings the word back.
- **Proof.** Shots before and after each action; `$R hotkey CmdOrCtrl+S`, then the saved `main.tex` copied into `$($R evidence)`.

## Gotchas

- A single click on a display formula or picture selects it; inline math in a paragraph takes a caret beside it. The panel needs a double-click.
- A TikZ picture with `$…$` in a node can open the Formula panel instead of TikZ: the formula check runs first.
- The + shows beside a block after a click in it; ⌘↩ and / open the same menu. Its list scrolls: bring an item into view before clicking it. `rclick` needs `RTD_RESTORE=1`, which takes the user's screen; use ⌃↩ for the same menu.
- Typing `$` on the pages opens a new formula, `\` the paragraph's source box, and `/` in an empty paragraph the menu: don't `$R type` text with them.
- A double-click on a picture that has a caption selects a word of the caption: press Escape before typing.
- The panel covers the lines under the formula while open, and opening it can scroll the page.
- 175% in the status bar's zoom menu makes words easy to hit in a 1460-point window.
- Pages draw a spinner while a full LaTeX run is in progress; wait for the pages before clicking.
- In the dark theme with Dark pages on, the page is black and syntax colors in the box are faint; compare shapes, not contrast.
