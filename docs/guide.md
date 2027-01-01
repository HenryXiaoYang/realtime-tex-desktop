# Realtime Tex Desktop guide

This page lists what the app does and how to reach each feature. To build and run the app, see the [README](../README.md).

## Open a project

- At launch the app opens again the projects whose windows were open when it quit. With none, the
  welcome window lists the projects opened before (type to search, ↑ ↓ and Return to open one,
  ⌘⌫ to take one off the list), with **New Project** (a folder with a main.tex to start from,
  ⌘⇧N) and **Open** (a folder or a .tex file, ⌘O). Closing the last project window brings it back.

## Find your way around the window

- The window is laid out like Zed: the project name and **Export PDF** in the title bar, a
  project panel (files and outline) you can resize or hide, tabs for open files, and a status bar
  with the engine state, the page number and the number of words of the text (each Chinese character or kana counts as one, as in a word processor; formulas, code and the numbers LaTeX prints are none). With the main file of a paper in several files open it counts them all, “words in all”; with a chapter open, that chapter, “words in this chapter”. While a PDF exports, the status bar shows a bar and about how long is left, estimated from the document's last export (else its last full LaTeX run): rtex does not report its progress.
- The window adapts to its width (down to 720 × 480): below 1100 px the project panel steps
  aside for the pages, below 940 px the sidebar too (⌘\\ or ⌘⌥\\ brings one back while the window
  stays narrow); the ribbon scrolls sideways when it does not fit (the styles sit in two rows, none hidden);
  Insert, Review and View shorten to icons with tooltips when space is tight. View → Fit Width (or the
  zoom menu) sizes the pages to the column.
- The ribbon has six main tabs in Visual mode. **Home** formats text. **Insert** adds content,
  including **Paste Cells**, **Content Library** and **Save Block**. **Layout** adjusts pages and the ruler.
  **References** manages citations, labels, equations and commands. **Review** groups tracked
  changes, comment threads, document health, version history and Git. **View** has page
  thumbnails, bookmarks, navigation, panels and zoom. Source files show Review and View.
  BibTeX files also have a References tab.
  PDFs and images show View. Double-click a tab to fold or expand the ribbon.
- The menu bar holds common commands (Edit → Find, Insert, Format, View, Window), each with its
  shortcut. Every control has a name VoiceOver reads (icon buttons, swatches, styles), and each
  page exposes its text to VoiceOver. Everything but the pages, the source and the terminal works
  with Tab: see [Moving with the keyboard](#moving-with-the-keyboard).
- Zoom: pinch on the trackpad, ⌘= / ⌘- / ⌘0, or the controls at the right of the tab bar. A pinch
  keeps the spot under the pointer where it is, and a page wider than the window scrolls
  sideways to both of its edges.

## Terminal

Open **View → Terminal** (Control + backtick) in the resizable right panel.
Closing the panel keeps the shell running and restores the inspector if it
was visible. Problems and Logs can stay open below the pages.

The terminal's font is Maple Mono, which comes with the app and has the Nerd Font icons that many
shell prompts use. To change the font or its size, go to **Settings → Editor → Terminal**. The
terminal draws no ligatures in any font. If the font you picked is no longer installed, it uses
Maple Mono.

## Navigate a project

Open **Go** in the menu bar. In a list, type to filter, use ↑ and ↓ to move, then press Return or click a result. Escape cancels.

- **Command Palette** (⌘⇧P) searches commands available where you are and shows their current shortcuts. Commands used from the palette come first the next time you open it in that window.
- **Quick Open** (⌘P) searches file names and their folders in the project. It follows the file panel’s hidden-file settings and skips build folders named `target` and `node_modules`. Both Quick Open and the palette match letters in order, so `chpt` can find `chapter.tex`.
- **Go to Page** (⌘⌥G) jumps to a page in the typeset document or an open PDF. You can also click the page count in the status bar. Count from 1, including any cover or unnumbered pages. ⌘G still finds the next match.
- **Go Back** (⌘[) and **Go Forward** (⌘]) return to places visited through the file panel, tabs, outline, project search and Go commands. Each window keeps its own history. While you type in the source box or Source mode, ⌘[ and ⌘] outdent and indent the lines instead: use the Go menu or the View tab there, or give the commands other keys in Settings, which work everywhere.
- **Toggle Bookmark** (⌘⌥B) saves or removes your place. **Show Bookmarks** (⌘⌥⇧B) lists this project’s bookmarks. They are stored locally outside the project, with a short excerpt for finding the same text after edits. A bookmark without a text position remembers the page.
- In Visual mode, pause over a printed reference such as `\ref{fig:setup}` or `\eqref{energy}` to see its label and, when the target block is laid out in this file, a crop of the typeset page. ⌘-click (Ctrl-click outside macOS) to follow it. Use Go Back to return. References with multiple keys or ambiguous printed text may have no preview.

Choose **View → Page Thumbnails** to browse a typeset document or an open PDF. Select a
page to jump to it. Previous and Next move between groups of six pages. Choose Files to
return to the project tree. Thumbnails use the latest available PDF, so recent edits can
take until the next full compile to appear.

## Write and reorganize a long document

- Use **Layout** on the main file to change margins, orientation, paper size, columns,
  page numbers or line spacing. Turn on **Ruler** and drag a margin or the paragraph
  indent to a tick. Ticks are 5 mm apart. These settings affect the whole document.
- Drag the **⋮⋮** beside a heading, drag vertically from its title, or hold the title for
  a quarter second before dragging. Drop on a sibling heading or at the insertion line.
  The section moves with its text, labels and subsections among siblings in the same file.
  The drag label previews the destination number; LaTeX renumbers the headings on release.
  For a project split into chapter files, see [The outline](#the-outline).
- Double-click a diagram, graph or table to select it, then drag immediately. You can also
  drag on the second click. In a main document a single-page TikZ drawing, plot or standard
  table stays where you release it, with **Wrap** on. Drag again to reposition it or use
  **Flow** to put the original LaTeX back and edit cells or the drawing. While in flow,
  click a cell to edit text or restore resize handles. **Option** (Alt) + drag reorders the
  selected block instead. Multi-page tables and unsupported wrappers stay in flow.
  Escape cancels a move; ⌘Z undoes a completed move.
- On **Home**, use **Copy Format**, select destination text and choose **Apply Format**.
  This copies common inline styles and explicit size, font and color settings.
  Select a table, a picture or a formula to show its own tab.
- **Review → Track Changes** marks ordinary visual typing, deletion and replacement
  within a paragraph. It uses the changes package. For an included file, set up the
  package and reviewer in the main file first. Use manual review tools for structured
  TeX. Source edits, formatting and bulk operations bypass automatic tracking.
- **View → Focus** hides the panels and tools. Use the exit control above the pages to return.

## Work with references and project text

- **Citation** finds a source by any of its authors, its year or words of its title; accents
  need not be typed. Enter puts in the one found. To cite several, press ↓ and tick them with
  Space (or click them), search again for the next, and Enter puts them all in one `\cite`.
  When natbib or biblatex is loaded, by the document or by its class, choose between
  “(Author, year)” and “Author (year)”. **New Entry** and **Import DOI** are in the same window.
- **Cross-reference** lists every numbered heading, figure, table and equation, with its number
  and its caption or formula. One without a label is given one as the reference to it goes in.
  Its number shows at once; a full LaTeX run, started by itself, then prints it.
  With the caret inside a word, a citation, a cross-reference or a footnote goes to its end.
- **References → Bibliography** searches project BibTeX records and edits the complete
  entry. **New Entry** can create a project-relative file. A document with no bibliography
  gets one with its first entry or citation, or from **Print Bibliography**: at the end of the
  main file, `\bibliography` and the style its class is used with (none where the class or the
  document sets one), or with biblatex `\addbibresource` and `\printbibliography`.
- **Import DOI** runs curl when you choose **Look Up**. It sends the DOI to doi.org
  and follows HTTPS redirects to retrieve BibTeX. Review the returned TeX and the
  destination file before adding the entry. Imported metadata can contain TeX commands.
- **Equations** searches display math by expression, file, label and number. Numbers
  come from the last available LaTeX auxiliary file and can be stale. “Display” gives
  the position within the source file when a printed number is unavailable.
- **Symbols** shows glyphs and their TeX. **Commands** edits common command definitions
  such as \newcommand and \renewcommand. Create new commands from the main file.
- **Rename Label** updates a unique label and standard references across the project. So does
  changing a **Label** in the side panel, on Enter or as you leave the field: at once in the same
  file, with a preview when other files refer to it.
  Custom reference commands and dynamically built keys may need manual edits.
  **View → Replace Project** finds case-sensitive printed text. Both show a preview
  with up to 18 changed lines per file. Review the file list before applying. Changed
  files open in tabs, normal auto-save applies and each tab has its own undo.

## Read and annotate

Choose **View → Reading** in a visual TeX tab. Toggle **Outline** to show or hide
the list. Fold headings with the chevrons or click a title to jump. Use plus and
minus to zoom. Click a passage to highlight its block and choose **Annotate**, or
select text before entering Reading. **Notes** lists comment threads for this file.
Select one to revisit a passage, reply or resolve it. Annotations use the project's
discussion storage and stay out of the printed document. **Exit Reading** returns
to editing.

## Design graphs and diagrams

**Insert → Graph** opens a PGFPlots preview. **Points** has a table of x and y beside it: type in
a cell, press Enter for the one below, or paste two columns copied from a spreadsheet. Drag a
point on the graph, or click to add one. Choose Line, Scatter or Bars. Points connect in the
order of the table, 250 at most.

**Function** draws a formula as you type it: `sin(x)`, `x^2 - 1`, `3x exp(-x/2)`, and the ends of
x beside it (`-2pi` will do). It knows sin, cos, tan, their inverses and hyperbolics (in radians),
exp, ln, log10, log2, sqrt, abs, pi and e. What is wrong is said under the field that has it. The
TeX has the formula itself, for pgfplots to draw.

**Insert → Diagram** opens a canvas with rectangles, rounded boxes and circles. Type a label,
choose a shape and click to place it. Drag to move it or select it and use **Apply**
to relabel it. Click a selected shape again to deselect it. In **Connect**, each pair of
clicks draws one arrow: click A, B, C, D for **A → B** and **C → D**. For a chain,
click A, B, B, C. Click the starting shape again or empty canvas to cancel a pending
arrow. Removing a node also removes its connectors. **Undo** reverses canvas edits.

**Insert** writes ordinary TeX plus a `% RTD drawing` comment for reopening.
Place the caret inside an unchanged generated picture and open the same designer
to update it. If the picture or comment has changed, the designer starts a new
picture. Edit custom pictures in source. The preview approximates TeX spacing,
fonts and ticks. Check the typeset pages for the final result.

## Type on the pages

- Visual mode: click text on a page for a caret there and type, as in a word processor. What
  you type goes into the source escaped (`%` becomes `\%`), rtex re-typesets the paragraph in
  milliseconds, and until it has, the typed text is drawn at the caret. Input methods (pinyin…)
  compose in place, underlined. Arrows, ⌥←/⌥→ (word), ⌘←/⌘→ (line) and ⌘↑/⌘↓ (document) move the
  caret. Enter in running text puts two line breaks (`\\\\`) in the same paragraph, so what
  follows has no first-line indent and the source no blank line (Settings → Editor: "Enter makes
  a gap with `\\\\`"; off, it starts a paragraph, closing and reopening `\textbf{…}` and the like
  around the break); in a list it is an item (on an empty item, leaves the list); Shift-Enter is a
  line break (`\\`); Tab and Shift-Tab nest and un-nest list items; Backspace and Delete remove a character,
  a whole `\ref`/`\cite` or formula, or join two paragraphs or items. Undo takes back a word at a
  time (in Chinese, Japanese, Thai…, one input-method commit). ⌘M opens a formula in the
  formula editor, and typing `\` opens the paragraph's source box with the command begun (with its
  completions), so `\title{…}` goes in as TeX. A command still being typed (`\ti`, an open
  `{`) waits in the box and reaches the source once it is whole or the box closes, so LaTeX never
  typesets half of it. An empty heading (just its number) takes the caret after the number, and
  Backspace removes it. Enter at the start of a paragraph or heading
  opens a new paragraph above it; in a heading's middle it splits it in two; in a table it does
  nothing yet.
- On an empty text line, press Enter again to leave a visible blank line and keep typing
  below it. Repeat for more space. Backspace immediately after a blank line removes one.
  These lines are saved as LaTeX struts so the space survives reopening and PDF export.
- Selecting text: drag over it, Shift-click, Shift with any caret move (⇧←/→/↑/↓, ⌥⇧ by word,
  ⌘⇧ to the line's or document's ends), double-click a word, triple-click a paragraph, ⌘A for
  all. Typing replaces the selection, Backspace/Delete removes it (markup it only partly holds,
  like the `}` of a `\textbf` that began before it or a list's `\end`, stays whole), ⌘C copies it
  as plain text and, when it stands on its own, as TeX that ⌘V pastes back here as it was; ⌘X
  cuts. ⌘V of rich text from another app (a web page, Word, Pages) keeps its bold, italic,
  underline, links (adding hyperref), headings, paragraphs, line breaks, lists, code and super-
  and subscripts as TeX, the rest as plain text; ⌘⇧V pastes plain text.
- Adding a block: point at a block and a + appears beside it. Click it to add something below, or
  ⌥-click to add it above; a line shows where it will go. Between two blocks, above the first and
  below the last, the + is at the same place beside the text. ⌘↩ (Insert → Add Below…) does the
  same from the keyboard, and so does `/` in an empty paragraph.
- The menu that opens has the keys: Enter adds a paragraph at once; or type part of a name
  (equation, picture, table, section, list, quote, code…) or a LaTeX word (`itemize`), move with
  ↑ and ↓, and take it with Enter or Tab. Your saved content blocks are at its end. Escape goes back.
  The menu covers neither the new line nor the paragraph beside it.
- What you add is an empty block on the page to type in, with a pale hint. It goes into the source
  with its first letter: leave it empty and the document stays as it was. An equation opens the
  formula editor, a table asks for its size, a picture for its file. In an empty block the ribbon's
  styles and lists choose what it is, and Backspace makes a list or a heading a paragraph again.
- **Abstract** and **Keywords** are in the same menu, in **Add** on a right-click, on the Insert tab
  and in the Insert menu. Each opens under the title, whatever you clicked, and goes where the class
  of the paper wants it: after `\maketitle` in `article`, `report`, the Japanese classes (`jsarticle`,
  `ltjsarticle`, `jlreq`, `bxjsarticle`), IEEE, MNRAS and Springer's `llncs`, before it in REVTeX, ACM, AMS, APA (`apa6`, `apa7`) and ASME
  (`asmejour`) classes, inside `frontmatter` in Elsevier's. A paper that
  has one takes you to it, in whichever file it is; from a chapter a new one goes into the main file.
  Type keywords with commas between them: they become what the class has there (`\sep`, `\and`), and
  a class with no markup for them gets a line that begins **Keywords:**. In REVTeX the option
  `showkeys` is added, without which it does not print them. A class with no place for one says so, and so does
  one not known here whose own abstract may not print there.
- In a paper split into files, the pages show all of it and you type in the file that is open. Click
  text that is in another one and a note beside it says which: “This text is in results.tex”.
  **Edit There**, or Return, opens that file with the caret at the same word, the page where it was.
  It works from the main file, from any chapter and with edits not saved, on headings, captions,
  tables, formulas and footnotes too; a source in the list of references leads to its entry in the
  .bib file. Escape or a click elsewhere closes the note, and Go Back (⌘[) returns. A right-click on
  such text has **Edit in** that file, and **Copy** for the paragraph as printed. There is no note
  where the app cannot tell the file, as for words that a class or a macro prints on their own.
- A click in the empty space under the last block starts a new last paragraph. A document with no
  text yet shows an empty page to type on.
- The preamble (`\documentclass` … `\begin{document}`) prints nothing: it is edited as text at
  the bottom of the sidebar's Document panel (nothing selected), where the controls above it
  (class, size, paper, margins, packages) change the same text. `\end{document}` prints nothing
  either, so it sits in a thin strip below the last page; click it to edit it.

## Format text and find it

- The ribbon (under the file tabs, in Visual mode; double-click its tab to fold it): Home has
  paste/cut/copy/undo/redo; the font (Serif, Sans, Mono or any installed font through fontspec, each shown in its own face,
  which also names LuaLaTeX for the file), the size (LaTeX's named sizes or points, ⌘⇧. / ⌘⇧,
  a step), bold ⌘B, italic ⌘I, underline ⌘U, strikethrough, sub- and superscript, small caps,
  color (a palette of xcolor's named colors, those the document has or you picked before, and any
  other by eye or by its hex code, put on with **Apply** or Enter; the button shows the
  color at the caret); bullets, numbering, indent; alignment (⌘L, ⌘E, ⌘R, ⌘J); and styles (Normal, Title,
  Part/Chapter when the class has them, Section, Subsection, Subsubsection, Paragraph, ⌘⌥1–3, Quote). The
  buttons light up for the text at the caret and turn off what is on. They act on the
  selection (or the caret's word, or its paragraphs); a package an edit needs (xcolor, ulem,
  fontspec) goes into the preamble with a note in the status bar.
- Find & Replace: ⌘F (⌘⌥F with the replace row) over the pages; matches are found in the printed
  text (through markup, not in formulas or pictures) and highlighted, the current one stronger;
  Enter or ⌘G next, ⇧Enter or ⌘⇧G previous, Escape closes. Replace puts the text in as typed,
  keeping markup a match runs through; Replace All is one undo step.
- Search Project: ⌘⇧F (Edit → Find → Search Project…) searches the printed text of every `.tex`
  and `.ltx` file of the project, with unsaved edits, and lists the matches by file in the project
  panel's place; choosing one opens its file with the match selected. Comments, labels, `.bib`
  files and the preamble are not searched. × or Escape in the search closes it.

## Insert blocks and change their settings

- The Insert tab: a page break, space, the table of contents (or a list of figures or of tables), the abstract and the keywords, a table (sized on a grid, as in
  Word), a picture, a formula
  (⌘M) or a numbered equation, a link (⌘K: over the selection it becomes the link's text), a
  symbol (a grid of signs a keyboard lacks, put in as TeX), a cross-reference (to any heading, figure, table or equation, in the document's other files too; it goes in as "Figure~\\ref{…}"),
  a text style (Styles lists the one-argument macros the preamble defines, such as `\newcommand{\keyterm}[1]{\textbf{\textit{#1}}}`, and applies one to the selected text; New Style… writes one from a name and looks like bold, italic or small capitals; change the macro in the preamble editor to change every use),
  a footnote, a comment (a note to yourself or a co-author, shown as a box in the text by `todonotes`; delete it when done), and a citation (the entries of the .bib files the document names, or of those
  beside it, searchable). A block (a table, a picture, an equation, a page break…) never splits
  your text: it goes after the caret's paragraph, before it when the caret is at its start, or in
  the place of an empty one. To put one inside a paragraph, press Enter there first. In a list item
  it is a paragraph of that item, but a picture or a table with a caption goes after the list; from
  a heading, a caption or a table's cell it goes after them. A picture
  (chosen, pasted with ⌘V, or dragged from the file manager onto the pages) is copied into figures/
  beside the main document when needed (GIF, TIFF, BMP, WebP and, on a Mac, HEIC convert to PNG).
  The figure uses an absolute path to that picture. Moving or sharing the project can therefore
  break the reference; update the picture path on the other machine. Existing relative references
  are not rewritten. Folder names containing `%`, `#`, braces, a backslash or a quote cannot be
  used for new absolute picture paths. It goes in as a figure with
  its caption and label, graphicx added. A new table is set as journals want it, with its caption
  above, a line over it, one under its header and one under it: `booktabs`, or `\hline` in IEEE and
  MNRAS papers and `ruledtabular` in REVTeX. Tables you have stay as they are. Right-click a picture or a table for its settings, which the sidebar shows
  (in the terminal's place when that is open).
- The sidebar on the right (Visual mode; ⌘⌥\\ or its × hides it, remembered) shows the settings
  of what the caret is in or what is selected — a figure (its file from the project's
  pictures, with a warning when it is not there; its width as a number, or the width of a column or
  of the full text; whether text wraps around it, caption, label, and where it goes: near here,
  exactly here, at the top or bottom of a page or on its own page), an image, a table (its columns'
  alignment, its lines: all, journal style as the paper's class has it, or none, and its caption above or below), a heading (level, numbered, short title, label), an equation (numbered,
  environment, label), a list, or the document (class, font size, paper, orientation, columns, margins) — common ones
  first, the rest under Advanced. Changes apply as they are made, adding any package they need;
  a value that cannot go into the TeX (a width that is not a number, a label with a `#`) is
  kept out, with a note under the field saying what it takes.
- With nothing selected the sidebar is the document's page setup: the paper drawn to scale with
  its text area, a margin field for all sides and one per side (written as `geometry` options,
  which are added when missing; a number alone takes the unit in use, and ↑ and ↓ change it),
  landscape, and the packages the preamble loads — × stops
  loading one, and the list below adds one, from those often used or any other typed by name; one
  that the TeX installation does not have says so. A journal's class sets its own page, so there
  the margins say **Set by** it, and nothing is put over them. With a chapter open these are the
  main file's settings, and a change goes there, in its tab; so do the packages that a table or a
  picture put into the chapter needs. The Layout tab's menus set the same, the choice in use checked. Above the margins are how headings are set (the class's own, sans-serif, small capitals, centered; by `sectsty`), the title, author and date of the title page (`none` for no date), the line spacing (single,
  1.5 lines or double, by `setspace`), the space between paragraphs, where the page number goes
  (bottom center, bottom right, top right or none) and a header and footer text (by `fancyhdr`). Each change is one undo step. Custom macros
  are not listed: they stay in the preamble's source, the editor under the controls, which
  holds everything before `\begin{document}` as text. What is typed there goes into the source
  as it is typed (one undo step for a visit), except a command still being typed (`\ti`), which
  waits until it is whole or the editor loses focus.

Select text or whole blocks, then choose **Insert → Save Content Block**. Give the block a
name, review the LaTeX and enter any required packages separated by commas. You can also
write a block from scratch. In visual mode, choose **Insert → Content Library** to search
your saved blocks and insert one. Blocks are shared across projects on this computer.
Images and linked files still need to be available in the destination project.

## Edit formulas, tables and TikZ pictures

- Copy a rectangular range from a spreadsheet and choose **Insert → Paste Spreadsheet Cells**
  in visual mode. Click in an existing table first to fill cells starting at the caret.
  The range must fit without overwriting merged cells. Elsewhere the command creates a
  table in the journal's style, the caret in its caption. It reads tab-separated text, escapes LaTeX characters and converts
  line breaks inside quoted cells to spaces. Undo reverses the paste in one step.

- Formulas have their own editor: double-click one (`$…$`, `\(…\)`, `$$…$$`, `\[…\]` or an
  equation environment), type `$` or press ⌘M at the caret, or choose Formula or Equation on the
  Insert tab, and a panel opens under it with the formula's
  TeX and buttons for structures, Greek letters, operators, relations and arrows. The page keeps
  the formula typeset in place and redraws it with each keystroke; the paragraph around it is
  not turned into source. A second `$` or Escape closes the panel with the caret after the
  formula (a formula left blank goes). `\$` in the source box still prints a dollar sign.
- In the main file, choose **Layout → Header & Footer** to edit the centered header,
  left footer and page number position. `%`, `&`, `#` and `_` are escaped; commands such as
  `\leftmark` go in as they are.
  **Layout → Section Breaks** toggles a page break, an odd-page break or landscape
  pages for a heading. Landscape includes its subsections up to the next peer or
  higher heading. Use headings on their own lines. For a separate chapter file,
  load `pdflscape` in the main preamble.
- In the formula editor, choose **Templates** to insert a fraction, nested fraction,
  matrix, vector or integral. Type at the insertion point and replace the example entries.
- **Insert → Design → Lines/Vector** in the main file's Visual view: choose Line, Arrow or
  Double arrow, then drag from the start to the end on the page. Select a line and drag either
  endpoint to change its length and direction, or its middle to move it. Choose **Style** to change
  weight, color, solid/dashed/dotted/dash-dot patterns, tips at either or both ends, or reverse
  direction. Escape cancels a drag; Delete removes a selected object.
- Drag a single standard picture directly for free placement, or select **Free + wrap**. Drag it
  again to reposition it, or use the lower-right handle to scale. **Option** (Alt) + drag on a
  normal figure moves it among blocks instead. **Flow** restores the original figure and its
  settings at the source anchor. Use normal controls for composite or rotated figures.
- New drawings and freely dragged pictures wrap by default. **Wrap: on** lets text in
  consecutive paragraphs use both sides. Switch it off for a picture, table, graph or
  diagram to snap it to a nearby paragraph boundary and reserve the full width above and
  below the object instead. This keeps the object selected and resizable. **Flow** puts
  the original source back at its anchor. Lines and arrows with wrapping off can still
  cross text. Hold **Shift** while dragging to invert wrapping. Text moves provisionally as you drag; pause for
  exact typesetting. Release to commit the move as one undo step. Drawing hooks live in a marked preamble section; leave it intact.
  Coordinates stay on a physical page, not a paragraph. Export uses the same LuaLaTeX layout.
  In standard single-column documents, wrapped pictures reserve space for the picture and
  caption before LaTeX breaks the page. If neither side is wide enough, the drag preview
  moves whole lines and headings below the object and can show the overflow on the next
  sheet. The final typesetting can change the exact line breaks. Reopen and save older files to update intact
  generated hooks. Two-column layouts and lines alone still wrap within the existing column.
  Check unusually tall objects, custom page layouts, captions and figure numbering before export.
- Select a picture and choose **Picture → Wrap Left** or **Wrap Right**. Drag its
  picture between paragraphs or to the other side of the page. **No Wrap** returns
  it to normal figure placement. LaTeX determines the final page position.
- The other tools of the **Picture** and **Table** tabs put the keys into their field in the
  sidebar. In a paper of two columns, **Across** sets a picture or a table over both (`figure*`,
  `table*`).
- Select a standard `tabular` and open **Table → Edit Cells**. Select a cell in
  the grid. **Merge →** combines it with its right neighbor and **Split** undoes
  that span. **Wider** and **Narrower** affect the column. **Taller** and **Shorter**
  adjust spacing under the row. Choose **Apply** to write the changes.
- Click into a table to use the handles on each column's right line and each row's bottom
  line. Dragging a column's line sets that column's width (`p{…}`); dragging a row's sets the room
  under it (`\\[…pt]`). The table is typeset as it is dragged, and one drag is one undo step.
- A selected figure's picture has eight handles and a round one above it. A corner scales the
  picture with its shape kept; a side stretches it, the width alone (left, right) or the height
  alone (top, bottom); the round handle turns it about its middle, to whole degrees and snapping
  at 0°, 90° and 180° (written as `angle=`). Under Advanced, Crop left, bottom, right and top (percent of the picture) cut the picture's edges: the picture becomes an `\adjincludegraphics` with `trim` and `clip` (`adjustbox` is added), and taking all crops out brings back `\includegraphics`. A dashed outline shows the new size from the release
  until the page has been typeset with it. Each drag is one undo step. Dragging the picture
  itself moves the figure: a blue line shows which two blocks it will go between (up or down the
  pointer decides), and the left, middle or right third of the line sets its alignment (for a
  figure the text wraps around, the side it is on). Releasing writes the new order and alignment
  as one undo step. In Flow mode LaTeX places figures between blocks. A press on a figure's picture selects it and drags it in one go. Any selected block
  has a grip (⋮⋮) in the left margin by its first line: drag it to move that block among the others (no alignment
  change). While you drag a figure, a block or a text selection, the pages scroll by themselves when the pointer
  is near the top or bottom edge of the view.
- TikZ pictures: Insert → TikZ Templates puts in ready-made code to change (shapes, axes and a curve,
  a flowchart, a graph, a grid; `tikz` is added to the preamble). Double-click a TikZ picture to select it, then choose **Edit LaTeX** to open its code in
  a panel under it, the picture staying typeset above; it redraws when rtex has run the code
  (TikZ is not on the millisecond path, so after a moment). Escape closes it. Under the code, a
  canvas shows each point as a draggable dot. Choose a line, rectangle, circle, text label,
  arrow or Bézier curve and click to place it. Snap sets the grid spacing. Turn on **Align points**
  to match the horizontal or vertical coordinate of a nearby point as you drag. You can edit
  labels in place, drag a circle's radius and set a shape's color, line width, dashes and arrow. Before a change from the canvas is made,
  the picture's TeX is checked (brackets that do not match, a path without its `;`, a path that
  ends on `--`, an empty coordinate, a `\node` without its text): a change that would add a
  problem is not made, and the panel says which line and why. The panel also says when the
  picture has no problems.

## Edit the TeX source

- Macros' text, references and citations are edited as source: double-click one to edit its
  block's source, with the caret at the clicked character; Up on the first line or Down on the
  last moves to the neighboring block; Escape leaves it. Escape on the caret selects its block
  instead. The button over a selected block, or right-click → More → Edit LaTeX, opens any
  block this way.
- The source box shows the source in the font the document sets that text in (Latin Modern,
  Times, whatever fontspec loaded), at its size and the zoom; Settings → Source box font can name
  another family. TFM-based Latin Modern and Computer Modern fonts (`ec-lmr12`, `cmbx10`) show
  in their OpenType Latin Modern twins from the TeX tree; other fonts the app cannot load (Type1
  fonts from TFM-era documents) fall back to Menlo. Text typed on the pages shows, until it is
  typeset, in the font (and weight and slant) of the character before the caret.
- **Visual / Source** (right of the tab bar): edit on the typeset pages, or the whole file in a
  code editor with LaTeX highlighting and line numbers, its pages beside it. Edits in either show
  in the other. Switching to Source opens it where you were: at the caret in the box being edited,
  else the caret, the selection, or the first block on screen, scrolled into view. In Source, a
  caret on the pages follows the editor's cursor, and a click on the pages puts the cursor on the
  character clicked; the status bar's zoom (Fit Width) sizes the pages to their half.
- Autocomplete, in the source box and in Source mode: `\` commands (with the caret placed in
  the first argument), environments after `\begin{` (inserting the matching `\end`) and
  `\end{`, labels after `\ref{`/`\eqref{`/`\cref{`, citation keys from the project's `.bib`
  files after `\cite{`, packages after `\usepackage{`, and files after `\input{` or
  `\includegraphics{`. Enter accepts, Escape closes the menu.

## Work with whole blocks

- Right-click anything on the pages for a short menu about it, which it outlines. Cut, Copy and
  Paste are in every one, and **More** has the rest: duplicating and moving, adding a paragraph above,
  **Edit LaTeX** and **Show in Source**.
  - Selected text stays selected: Bold, Italic, Add Link… (⌘K) and Add Comment act on it, and
    Cut, Copy and Paste on the text alone.
  - A paragraph, a heading or a list gets the caret where you click, so Paste goes in there. Cut
    Paragraph, Copy Paragraph and Delete Paragraph take all of it. **Add Below** puts a paragraph, section,
    equation, list, picture or table under it.
  - A table: Edit Cells…, **Add** and **Delete** for the row or column you clicked (or the whole
    table), and Table Settings.
  - A picture: Picture Settings, Replace Picture… (its caption, label and size stay) and, under More,
    Reveal in Finder (Show in Explorer on Windows). A formula: Edit Formula opens the formula
    panel, as a double-click does.
  - Several selected blocks are duplicated, moved and deleted together. In empty space the menu adds
    or pastes there.
  - A misspelled word is underlined in red (the system's spell checker, so its language and your own
    dictionary; Settings → Underline misspelled words turns it off). Its menu has the checker's
    guesses, Add to Dictionary and, under More, Ignore Spelling. ⌘; (Edit → Find → Next Misspelled
    Word) selects the next one. The language follows the system's spelling settings.
  - The menu works by keyboard too: ⌃↩ on the Mac, ⇧F10 or the menu key elsewhere, opens it for the caret or
    what is selected. Then use the arrows, a row's first letter, Enter and Escape.
- Paste puts plain text in as text (`50% & more` prints as written), rich text with its formatting
  and a picture as a figure. With a block selected, or in empty space, it goes in as a block of
  its own. LaTeX copied from the pages stays LaTeX.
- Selecting blocks, while no source box is open: a click or right-click selects one (outlined in blue),
  Shift-click or Shift-right-click extends to another, ⇧↑/⇧↓ extend by a block, ⌘A selects all.
  On the selection: Enter (or Edit LaTeX) edits all of it in one box, Show in Source selects it there, ↑/↓ select the previous/next block, ⌃⇧↑/⌃⇧↓ move
  them, ⌫ deletes them, ⌘D duplicates them, ⌘C/⌘X copy or cut their source, ⌘V pastes below,
  Escape clears. With a box open, all these keys edit the box's text instead.

## Manage files

- The project panel (⌘\) has the project's files above the document's outline. Drag the line between
  them, or click a title to fold its part.
- The keys in both: ↑/↓, Home and End go through the rows, → and ← unfold, fold and go to what a row
  is in, and typing the start of a name goes to it. Enter opens the row, Space opens it and leaves the
  keys in the list, Escape goes back to the pages.
- ⌘F in either, or the magnifier beside its title, finds a row by name, also in folders and sections
  that are folded away. Enter opens the first one, Escape shows all rows again.

### The files

- Click **New File**, type a name and press Enter to open a blank, editable document. A new `.tex`
  file starts with its own `article` setup unless the project already includes it with `\input` or
  `\include`. In that case it starts as an empty chapter. Use ⌘D to duplicate an existing file.
- Click a file to open it, double-click to go on typing in it. ⇧-click and ⌘-click (Ctrl-click on
  Windows and Linux) select several, and the commands below act on all of them.
- Drag files into a folder, which opens when you hold them over it. Files dropped from Finder or
  Explorer are copied in. ⌘X, ⌘C, ⌘V and ⌘D cut, copy, paste and duplicate, F2 renames in place, and
  ⌘⌫ (Delete on Windows and Linux) moves to the Trash. ⌘Z in the files takes back the last move,
  rename or paste.
- Nothing is written over: when a name is taken, the app asks whether to keep both. A file with edits
  not saved is asked about before it goes to the Trash.
- When a file that moves is named in the TeX (`\input`, `\include`, `\includegraphics`,
  `\bibliography`, `\addbibresource`…), the app says how many names there are and in which files, and
  asks before it changes them. A name it cannot be sure of is left as it is.
- The signs on a row: a dot for edits not saved, a cross for LaTeX errors, a pencil for a file changed
  since the last commit, a plus for one that is not in Git yet, two branches for a conflict. A folder
  has the signs of what is in it, and a tooltip says each in words. The open book is the main file.
- Right-click for these and Open in Default App, New File, New Folder, Reveal in Finder, Copy Path and
  Copy Relative Path. In the empty space under the files the menu is about the project's folder.

### The outline

- It shows the sections of the whole document in order, whichever of its files is open; those of other
  files are fainter, and a click opens the right one. The section you are reading is marked, or the
  one it is folded away in. Folds are kept for the next time.
- Headings are numbered as LaTeX prints them (letters after `\appendix`, `\setcounter` followed, a
  `[short title]` shown when a heading has one), and once a full run has finished they have the numbers
  from the contents page LaTeX wrote.
- F2 renames a heading in its row, as TeX. ⌥⇧← and ⌥⇧→ (Alt+Shift on Windows and Linux) take it a
  level up or down with everything under it, ⌥⇧↑ and ⌥⇧↓ move its section past the one before or
  after, and so does dragging it. Chapters in files of their own change places by their `\include`
  lines. Each is one step for ⌘Z.
- The picture button lists pictures, tables and equations with a caption or a label too.
- Right-click a heading for these and Go to Section, Edit Heading, Show in Source and Copy Title.

### Tabs and typesetting

- For `.html` and `.htm`, choose **View** or **Source** at the top right (⌘⇧E). View uses the current text, including unsaved edits. Plain documents have selectable text. Styled pages use a static preview with inline styles, `<style>` blocks and linked `.css` files in the project. It supports common colors, typography, spacing, borders, flex layouts, equal-width grids, local images, inline SVG and form previews. It doesn’t run scripts, submit forms, fetch remote resources or implement all browser CSS (e.g. media queries).
- Unsupported files such as `.docx` open in a read-only tab with an icon, the file name, its path and **File Not Supported**.
- Files open in tabs from the project panel: `.tex` files typeset, other text files (`.bib`…)
  open as source, PDFs and PNG/JPEG images open in a viewer (zoom, Fit Width and pinch work there too). Auto-save is on by default, so closing a tab or the window, or quitting, saves the edits without asking. Only with auto-save turned off in Settings → Saving does closing or quitting with edits not saved ask first: Save, Don’t Save (the files stay as they are on disk) or Cancel. With Settings → Saving → Compile when quitting on, ⌘Q first saves and runs the full LaTeX compile on every open TeX file (1–5 runs, 2 by default, enough for references and the contents to settle; a failed run ends them) and quits when they are done, or after 45 s a run; ⌘Q again quits at once.
- A `.tex` file typeset before shows its last pages as soon as it opens, to read and scroll only, until the new ones are ready (which takes minutes for a long document). A label at the top says which they are: **Last typeset pages · updating…**, **Saved pages that don’t match the file · updating…** when the files have changed since, or hold unsaved changes you didn’t keep, (small edits are typeset a paragraph at a time, so about 20 seconds after you stop typing the app has the whole document typeset once more to bring the saved pages up to date; changes made just before closing may not be in them), or **Saved pages · couldn’t be updated** when LaTeX or rtex failed. Clearing the build cache (Settings) removes them.
- A `.tex` file with Windows line endings (`\r\n`) is rewritten with Unix ones (`\n`) when it opens, and the status bar says so: paragraphs are told apart by a blank line, and the editor and rtex have to count the same bytes. Other files keep their endings.
- A `.tex` file that is not a document itself (a chapter brought in with `\input`) is typeset through the document that brings it in. Name that document with the usual magic comment in the chapter's first lines, `% !TEX root = ../main.tex` (relative to the chapter's folder), or leave it out and the main file of the chapter's folder, or the project's, is used.
- A document in several files is typeset with the latest text of each: what is typed in another tab, saved or not, and what another program or Git writes to disk. The tab in view takes it in when you switch to it and within about a second after that, with one full run however much changed; the tabs not in view wait. **Recompile**, **Export PDF** and the runs when quitting take it in first. Only saving writes your files. A `.bib` or `.sty` file is read from disk at the next full run, so save it and use Recompile.
- Chinese, Japanese and Korean need a document class or package that brings a font, as in any LaTeX document: `\documentclass[fontset=fandol]{ctexart}` typesets Chinese with the fonts TeX Live ships (`ctexart` alone asks for system fonts such as STSong and STKaiti, which current macOS no longer has, and fails with a fontspec error). Without one the characters are typed and kept in the source but LaTeX prints nothing for them.

## Review changes and check the document

- **File → Save Checkpoint** records the current editor text under a name. **File → Version
  History** also keeps the last 30 automatic snapshots of the previous file contents on save,
  made at least five minutes apart. Renaming a file or folder in the project panel keeps its
  versions.
  Named checkpoints, recovered drafts and backups made before a restore survive that rotation.
  Select a version to see excerpts of what changed. **Restore Entire File** replaces the full
  editor text, follows your auto-save setting and can be undone.
- During editing, the app writes a local draft after about a second of unsaved changes.
  After an interruption, reopen the same file and look for **Recovered** in Version History.
  Recovery leaves the project file untouched until you choose to restore. History is keyed
  by file path. On macOS the plain-text copies are in the History folder under
  ~/Library/Application Support/Realtime Tex Desktop. Saved blocks are in blocks.json there.
- If an open file is deleted on disk, saving stops and the app asks. **Write File Again**
  saves your edits in a new file at the same place.
- If the editor cannot verify a change on disk, saving stops. Keep the tab open, copy your
  edits somewhere safe and inspect the file before retrying. If saving still fails at close, the editor tries to keep a separate
  copy such as `notes.tex.mine`. Check the reported location.
- **File → Document Health** combines compiler diagnostics with checks for duplicate labels,
  unresolved references and citations, and missing files. Choose a result in the scanned
  source to jump to its line. The scanner looks for literal commands on a single line and
  resolves file names relative to the main document. Custom macros, search paths and
  generated files may need a full compile to verify.
- After export, the app checks the PDF header, end marker, page tree and page dimensions
  before opening it. Review the output for visual problems and check Problems for LaTeX errors.

## Review a file with other authors

On the **Review** tab, choose **Reviewer ID** to sign new changes and replies for this
window. Use up to 32 ASCII letters or digits. A blank ID leaves new contributions anonymous.
IDs are labels chosen by each reviewer. The app does not verify identity.

- Select text on a page, then use **Review → Changes → Mark as Added** or **Mark as Deleted**.
  The editor adds the `changes` package and a declaration for a new ID in a standalone
  document. The Changes menu also offers Accept All and Reject All for the current file body.
  When editing an included chapter, declare the ID in the main preamble first,
  for example `\definechangesauthor{Ana}` after loading `changes`.
- **Review Edits** lists additions, deletions and replacements in the current file body.
  Search by author or text, choose a change to compare the two versions and select Accept
  or Reject. Each decision is a separate undo step. Typing normally stays unmarked.
- **New Thread** anchors a discussion to the selected source or the caret.
  **Threads** lists discussions across the project. Select a thread to jump
  to its passage, reply, resolve or reopen it. When a passage moves, the editor looks for
  its wording and nearby text. A deleted passage can leave a thread without a location.
- The project file `.rtex-review.json` holds comments, author IDs, timestamps and excerpts
  of the source in plain text. Include it when sharing discussions. Check it for private
  content before sharing a project. The app does not upload or sync threads automatically.

### Git on the Review tab

**Branches** shows up to 150 recent commits across refs with merge paths. Select
a commit for its repository-wide diff. Create a branch at HEAD, switch to a local
branch, rename the current branch or delete a merged branch. Creating leaves the
current branch active. Save tabs and commit or stash changes before switching.
Untracked files also block switching. Local branch operations skip Git hooks.
These controls do not push to a remote.


Git must be available on the application’s PATH. Open the project in a local working tree.
**Git Diff** compares the active editor text, including unsaved changes, against HEAD.
Green lines are additions and red lines are deletions. **File History** lists up to
200 commits for the current path. Select a commit to see its patch.

**Resolve Conflicts** lists textual conflict blocks in the open file. Choose the current
(top) text, incoming (bottom) text or both, then review the result. For a custom resolution,
edit the source directly. The editor recognizes standard and diff3 markers. Once all conflicts
are resolved, save the file and choose **Mark Resolved**. Confirming stages the entire
saved file, including other edits in that file. Git commits and pushes remain manual.

## Keyboard shortcuts

| Shortcut | |
|---|---|
| ⌘⇧P / ⌘P | Command Palette / Quick Open |
| ⌘⌥G | Go to Page |
| ⌘[ / ⌘] | Go Back / Go Forward; in the source box and Source mode, outdent / indent |
| F6 / ⇧F6 | Next / previous part of the window (fn F6 where the top row has other uses) |
| ⌘⌥B / ⌘⌥⇧B | Toggle Bookmark / Show Bookmarks |
| ⌘S | Save |
| ⌘Z / ⌘⇧Z | Undo / redo: in the source box or Source mode, its own edits; on the pages, a whole edit (a box's changes, a menu action) at a time |
| ⌘X ⌘C ⌘V ⌘A | Cut, copy, paste, select all in the source box and Source mode (also in the Edit menu) |
| ⌘⇧R | Recompile (full LaTeX run) |
| ⌘, | Settings |
| ⌘⌥E | Export PDF |
| ⌘W | Close tab |
| ⌘H | Hide Realtime Tex Desktop on macOS, keeping documents open |
| ⌘\ | Toggle the project panel |
| ⌘B ⌘I ⌘U | Bold, italic, underline (on the pages) |
| ⌘↩ | Add a block below |
| ⌘⇧. / ⌘⇧, | Bigger / smaller text |
| ⌘⌥1 ⌘⌥2 ⌘⌥3 | Section, subsection, subsubsection |
| ⌘L ⌘E ⌘R ⌘J | Align left, center, right, justify |
| ⌘⇧E | Switch between Visual and Source |
| ⌃⇧↑ / ⌃⇧↓ | Move the paragraph at the caret (or the selected blocks) up / down |
| ⌘F / F2 | In the project panel: find a file or heading / rename it |
| ⌘D / ⌘⌫ | In the project's files: duplicate / move to the Trash (Delete on Windows and Linux) |
| ⌥⇧← ⌥⇧→ ⌥⇧↑ ⌥⇧↓ | In the outline: promote, demote, move the section up, down |

Every shortcut above except the plain editing keys can be changed in Settings → Keyboard
shortcuts: click a key and press the new one (⌫ removes it, Escape cancels); a key another command has asks
whether to take it from that one; each row and the whole list reset to the defaults. Only the
changes are saved, under `shortcuts` in the settings file.

### Moving with the keyboard

- **Tab** goes to the next thing to fill in, and its text is selected, so typing replaces it. What
  you typed is kept and applied. After the last one comes the main button (Insert, Save, Apply),
  then the others, then the first again. **⇧Tab** goes back.
- **Return** in a one-line field presses the main button. In a field of several lines it starts a
  new line; **⌘Return** presses the main button from anywhere in a dialog.
- In an open list, ↑ and ↓ choose and Tab takes what is highlighted and moves on.
- A row of tools, a group of the ribbon, a grid of colors is one stop: the arrow keys go
  through it, and Space or Return presses. Buttons that only help, such as − and + beside a number,
  are not stops.
- A dialog, and each part of the window, keeps Tab to itself. **F6** goes to the next part: the
  pages, the side panel, the preamble, the terminal, the status bar, the title bar, the project
  panel and the ribbon. **Escape** closes a dialog, and from any other part but the terminal it goes
  back to the page, with the caret where it was.
- The pages, the source and the terminal use Tab for themselves: the next table cell, a list level,
  an indent, a completion. F6 leaves them.

## Settings

Settings (⌘, or the gear in the status bar) has six pages:

- General: what opens at launch, recent projects kept, auto-save and its delay, compiling when
  quitting and how many full runs, exporting each document's PDF beside its file when quitting
  (⌘Q again quits without waiting), opening an exported PDF.
- Appearance: light, dark or system, font size, dark pages, blinking caret, ribbon and sidebar.
- Editor: the zoom files open at, Visual or Source, live formula preview, the `\` key, pinch to
  zoom, source fonts, line numbers, soft wrap, autocomplete, the terminal's font and size, Find's
  match case.
- Files: hidden files, names to hide, outline depth.
- Typesetting: the rtex binary and TeX folder, downloading rtex, the live paragraph time limit,
  picture reuse, a diagnostics folder, clearing the build cache.
- Keyboard shortcuts: see [Keyboard shortcuts](#keyboard-shortcuts).

A change to the engine settings restarts the open documents' rtex. Settings are saved in
`~/Library/Application Support/Realtime Tex Desktop/settings.json`. The themes, accent and
colors that earlier versions kept there are no longer used.

## Reopening large documents

The official rtex 0.0.11 download supports normal editing. Engines with layout restoration
can also show the previous layout before the first new pass finishes. Those pages may be
out of date. Pending edits remain in the editor and export waits for fresh output.
The engine may keep source text and PDF files under `bg/restore` in the build folder.
Exclude that folder when sharing a project. Treat local history, discussion files and
saved blocks as copies of potentially sensitive text.

## Keep large projects responsive

**View → Chapter Only** previews an included TeX file with the main file’s preamble.
It creates a temporary wrapper in the build folder. Numbering, cross-references and
commands defined in other chapters can differ. Turn it off to check the whole project
and export. The source file you edit is the same in both modes.

**View → Performance** shows timings, page rendering and cache use. The per-tab image
budget adjusts how many nearby pages are prepared. Visible pages take priority and
can exceed the budget. It does not cap total app or engine memory. The app caches
rasters for up to four saved pages locally and adapts its idle refresh delay to the
last full run. Project search reuses indexed paragraphs that have not changed.

### Project settings and recovery

Reopening a project restores up to 100 existing tabs, their source or visual mode,
and the active tab. Opening a specific file takes precedence. The app keeps session
information locally alongside project settings. Use the draft recovery history
to review unsaved text after an interruption.

**View → Performance** keeps up to 30 full compile times per open document. After
three earlier runs it flags a slowdown exceeding both 25% and 100 ms above the
previous median. Compare similar runs, since a longer document may take more time.

- **Project Engine** overrides the fast layout budget and picture cache. Choose
  zero to four inactive engines to keep warm (one by default) and a page image
  budget of 32–512 MiB per tab. Idle tabs release page images.
- **Offline Packages** checks declared packages and accepts the absolute path to a
  trusted local `.sty`, `.cls`, `.def`, `.cfg`, `.ldf` or `.tex` file. Enable or disable
  copies for this project. Add required companion files individually.
- **Profile Packages** runs a separate LuaLaTeX probe on demand. Only run it on
  trusted packages. It flags slow loads around 100 ms. The probe uses a minimal
  article with default package options. The first package to load a shared
  dependency includes that cost, so timings can differ from your actual document.
