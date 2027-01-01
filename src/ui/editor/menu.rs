// The right-click menu on the pages: what the click was on, found once, and the rows for it. What
// is special to it comes first, then Cut, Copy and Paste, and the rare commands under More.
use super::elsewhere::{Line, Look};
use super::*;
use crate::ui::REVEAL;
use beui::context_menu::{MenuEntry, MenuItem, MenuSeparator, MenuSub, MenuTone};
use document::element::{Kind, element_at};
use document::insert::IMAGE_TYPES;
use insert_menu::Item;
use table_handles::Op;

/// What a right-click was on.
#[derive(Debug, PartialEq)]
pub(super) enum On {
    /// A misspelled word, now the selected text, and the checker's guesses for it.
    Word(String, Vec<String>),
    /// The selected text.
    Text,
    /// A formula within text, now the selected text, else one that is a block.
    Formula { in_text: bool },
    /// A picture, and its file when it has one there.
    Picture(Option<PathBuf>),
    /// A table, and the cell (row and column) of a `tabular`.
    Table(Option<(usize, usize)>),
    /// A paragraph, a heading, a list.
    Block,
    /// Several selected blocks.
    Blocks,
    /// The empty space at this height (sp) of a page.
    Space(u32, f64),
    /// Text of another file, as printed: where, and what the look for its file found, once it has.
    Elsewhere(String, (u32, Line), Option<Look>),
}

/// A right-click: found out once, as the menu's rows are made again at each redraw.
pub(super) struct Clicked {
    pub(super) on: On,
    /// Where the block clicked starts, kept on it by `Doc::replace`: a row finds the block again
    /// by it, since the blocks may have changed meanwhile.
    pub(super) at: Option<usize>,
    /// What a person calls that block.
    noun: &'static str,
    /// What the sidebar has settings for.
    settings: Option<&'static str>,
    /// The caret is in the block's text: a paste goes in there.
    caret: bool,
    /// There is something to paste.
    paste: bool,
    /// What can be added there.
    adds: Vec<&'static Item>,
    /// How far under the pointer the menu opens, to leave what was clicked in sight.
    down: Pixels,
    open: bool,
    /// The look for the file of the text clicked.
    _look: Option<Task<()>>,
}

type Act = Rc<dyn Fn(&mut Doc, &mut Window, &mut Context<Doc>)>;

/// A row of the menu.
enum Row {
    Line,
    Do {
        label: SharedString,
        act: Act,
        /// The commands it is, for its key: the caret's and the selected blocks' differ.
        keys: Vec<Box<dyn Action>>,
        red: bool,
        off: bool,
    },
    Sub(&'static str, Vec<Row>),
}

impl Row {
    fn key(mut self, action: impl Action) -> Self {
        if let Row::Do { keys, .. } = &mut self {
            keys.push(Box::new(action));
        }
        self
    }

    fn red(mut self) -> Self {
        if let Row::Do { red, .. } = &mut self {
            *red = true;
        }
        self
    }

    fn off(mut self, on: bool) -> Self {
        if let Row::Do { off, .. } = &mut self {
            *off = on;
        }
        self
    }
}

fn row(
    label: impl Into<SharedString>,
    act: impl Fn(&mut Doc, &mut Window, &mut Context<Doc>) + 'static,
) -> Row {
    Row::Do {
        label: label.into(),
        act: Rc::new(act),
        keys: vec![],
        red: false,
        off: false,
    }
}

/// A row for the block clicked, or all the selected ones when it is among them.
fn blocks_row(
    label: impl Into<SharedString>,
    act: fn(&mut Doc, usize, usize, &mut Window, &mut Context<Doc>),
) -> Row {
    row(label, move |d, window, cx| {
        let Some(ix) = d.clicked_block() else { return };
        // the paragraph the caret is in is selected, as its commands leave it
        if d.caret.is_some() {
            let start = d.blocks[ix].range.start;
            d.select_blocks(start, start);
        }
        let (lo, hi) = d.selection_with(ix);
        act(d, lo, hi, window, cx)
    })
}

/// A row for a command of the workspace.
fn send(label: impl Into<SharedString>, action: impl Action) -> Row {
    row(label, move |_, window, cx| {
        window.dispatch_action(action.boxed_clone(), cx)
    })
}

/// `item` added in the empty space clicked, or under the block.
fn add_row(item: &'static Item) -> Row {
    row(item.name, move |d, window, cx| {
        if let Some(spot) = d.clicked_spot() {
            d.caret = None;
            d.insert_item(item, spot, window, cx)
        }
    })
}

/// A block's name in the menu.
fn noun(src: &str, block: Range<usize>) -> &'static str {
    let text = &src[block.clone()];
    match element_at(src, Some(block.clone()), block.start).kind {
        _ if text.contains("\\begin{tikzpicture}") => "Picture",
        Kind::Document if text.contains("\\begin{tabular}") => "Table",
        Kind::Document => "Paragraph",
        kind => name(kind),
    }
}

fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::Figure | Kind::Image => "Picture",
        Kind::Equation => "Formula",
        kind => kind.title(),
    }
}

impl Clicked {
    fn rows(&self) -> Vec<Row> {
        use Row::{Line, Sub};
        if let On::Elsewhere(text, place, found) = &self.on {
            let edit = match found {
                // (the first row, chosen by Return: its name comes in a moment)
                None => Some(row("Edit in …", |_, _, _| {})),
                Some(Look::There(there)) => {
                    let (to, place) = (there.clone(), *place);
                    let label = format!("Edit in {}", there.name);
                    Some(row(label, move |d, _, cx| {
                        d.go_there(to.clone(), place, cx)
                    }))
                }
                Some(_) => None,
            };
            let text = text.clone();
            let copy = row("Copy", move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
            });
            return edit.into_iter().chain([copy]).collect();
        }
        let noun = self.noun;
        let settings = || {
            let what = self.settings?;
            Some(send(format!("{what} Settings"), ShowSettings))
        };
        let delete = || {
            blocks_row(format!("Delete {noun}"), |d, lo, hi, w, cx| {
                d.delete_blocks(lo, hi, w, cx)
            })
            .key(DeleteBlock)
            .red()
        };
        let adds = || self.adds.iter().map(|item| add_row(item)).collect();
        let mut rows = vec![];
        match &self.on {
            On::Word(word, guesses) => {
                for guess in guesses.iter().take(3) {
                    let guess = guess.clone();
                    rows.push(row(guess.clone(), move |d, _, cx| {
                        if let Some(word) = d.selection_range() {
                            d.checkpoint();
                            d.replace(word, &document::scan::escape(&guess), cx);
                        }
                    }));
                }
                let word = word.clone();
                rows.push(row("Add to Dictionary", move |d, _, cx| {
                    d.learn_word(&word, cx)
                }));
            }
            On::Formula { .. } => rows.push(row("Edit Formula", |d, window, cx| {
                let start = d.selection_range().map(|r| r.start);
                let Some(at) = start.or(d.menu.as_ref().and_then(|m| m.at)) else {
                    return;
                };
                d.checkpoint();
                if !d.open_formula(at + 1, at + 1, false, window, cx)
                    && let Some(ix) = d.clicked_block()
                {
                    d.activate(ix, 0, window, cx)
                }
            })),
            On::Picture(file) => {
                rows.extend(settings());
                if file.is_some() {
                    rows.push(row("Replace Picture…", |d, _, cx| {
                        d.choose_replacement(cx)
                    }));
                }
            }
            On::Table(cell) => {
                rows.push(send("Edit Cells…", EditCells));
                if let &Some(cell) = cell {
                    let op = |label, op| {
                        row(label, move |d, _, cx| {
                            if let Some(ix) = d.clicked_block() {
                                d.table_op(ix, op, cell, cx)
                            }
                        })
                    };
                    rows.push(Sub(
                        "Add",
                        vec![
                            op("Row Above", Op::RowAbove),
                            op("Row Below", Op::RowBelow),
                            Line,
                            op("Column Left", Op::ColLeft),
                            op("Column Right", Op::ColRight),
                        ],
                    ));
                    let table =
                        blocks_row("Table", |d, lo, hi, w, cx| d.delete_blocks(lo, hi, w, cx));
                    rows.push(Sub(
                        "Delete",
                        vec![
                            op("Row", Op::DelRow).red(),
                            op("Column", Op::DelCol).red(),
                            Line,
                            table.red(),
                        ],
                    ));
                }
                rows.extend(settings());
            }
            On::Space(..) => rows.push(Sub("Add", adds())),
            On::Text | On::Block | On::Blocks | On::Elsewhere(..) => {}
        }
        if !rows.is_empty() {
            rows.push(Line);
        }

        let paste = row("Paste", |d, w, cx| d.paste_clicked(w, cx))
            .key(Paste)
            .off(!self.paste);
        if let On::Space(..) = self.on {
            rows.push(paste);
            return rows;
        }
        let whole = |what: &str| match self.caret {
            true => format!("{what} {noun}"),
            false => what.to_string(),
        };
        let cut = row(whole("Cut"), |d, window, cx| {
            if d.copy_selection(cx) {
                d.delete_selection(cx);
            } else if let Some((lo, hi)) = d.clicked_blocks() {
                d.copy_blocks(lo, hi, cx);
                d.caret = None;
                d.delete_blocks(lo, hi, window, cx);
            }
        });
        let copy = row(whole("Copy"), |d, _, cx| {
            if !d.copy_selection(cx)
                && let Some((lo, hi)) = d.clicked_blocks()
            {
                d.copy_blocks(lo, hi, cx)
            }
        });
        // (with a caret alone the keys are not for the paragraph)
        rows.extend(match self.caret {
            true => [cut, copy],
            false => [cut.key(Cut), copy.key(Copy)],
        });
        rows.extend([paste, Line]);

        let several = self.on == On::Blocks;
        let of = |before: &str, after: &str| match several {
            true => format!("{before}{after}"),
            false => format!("{before} {noun}{after}"),
        };
        let (up, down) = (of("Move", " Up"), of("Move", " Down"));
        let up = blocks_row(up, |d, lo, hi, _, cx| d.move_blocks(lo, hi, true, cx));
        let down = blocks_row(down, |d, lo, hi, _, cx| d.move_blocks(lo, hi, false, cx));
        let duplicate = blocks_row(of("Duplicate", ""), |d, lo, hi, _, cx| {
            d.duplicate_blocks(lo, hi, cx)
        });
        let mut order = vec![
            duplicate.key(DuplicateBlock),
            up.key(MoveBlockUp).key(MoveParagraphUp),
            down.key(MoveBlockDown).key(MoveParagraphDown),
        ];
        let mut below = Some(Sub("Add Below", adds()));
        let mut last = Some(delete());
        match &self.on {
            On::Text => {
                rows.extend([
                    row("Bold", |d, w, cx| {
                        d.format(FormatOp::Inline("textbf"), w, cx)
                    })
                    .key(FormatBold),
                    row("Italic", |d, w, cx| {
                        d.format(FormatOp::Inline("textit"), w, cx)
                    })
                    .key(FormatItalic),
                    send("Add Link…", InsertLink).key(InsertLink),
                    row("Add Comment", |d, w, cx| d.insert_comment(w, cx)),
                ]);
            }
            On::Block => rows.extend(
                [below.take(), Some(Line), last.take()]
                    .into_iter()
                    .flatten(),
            ),
            On::Blocks => {
                rows.append(&mut order);
                rows.push(Line);
                rows.push(
                    blocks_row("Delete", |d, lo, hi, w, cx| d.delete_blocks(lo, hi, w, cx))
                        .key(DeleteBlock)
                        .red(),
                );
                last = None;
            }
            // (More is about the paragraph)
            On::Formula { in_text: true } => rows.push(
                row("Delete Formula", |d, _, cx| {
                    d.delete_selection(cx);
                })
                .key(Backspace)
                .red(),
            ),
            On::Table(Some(_)) => last = None,
            On::Formula { .. } | On::Picture(_) | On::Table(None) => rows.extend(last.take()),
            On::Word(..) | On::Space(..) | On::Elsewhere(..) => {}
        }

        let mut more = vec![];
        if let On::Word(word, _) = &self.on {
            let word = word.clone();
            more.push(row("Ignore Spelling", move |d, _, cx| {
                d.ignore_word(&word, cx)
            }));
            more.push(Line);
        }
        if !order.is_empty() {
            more.append(&mut order);
            more.push(Line);
        }
        more.push(blocks_row("Add Paragraph Above", |d, lo, _, w, cx| {
            d.at_spot(Spot::Above(lo), w, cx, |_, _, _| {})
        }));
        more.extend(below);
        more.push(Line);
        if let On::Picture(Some(file)) = &self.on {
            let file = file.clone();
            more.push(row(REVEAL, move |_, _, cx| cx.reveal_path(&file)));
        }
        if !matches!(self.on, On::Picture(_) | On::Table(_) | On::Blocks) {
            more.extend(settings());
        }
        more.push(
            blocks_row("Edit LaTeX", |d, lo, hi, w, cx| {
                d.activate_range(lo, hi, w, cx)
            })
            .key(EditBlock),
        );
        more.push(blocks_row("Show in Source", |d, lo, hi, w, cx| {
            d.show_in_source(lo, hi, w, cx)
        }));
        if let Some(delete) = last {
            more.extend([Line, delete]);
        }
        if !matches!(rows.last(), Some(Line)) {
            rows.push(Line);
        }
        rows.push(Sub("More", more));
        rows
    }
}

impl Doc {
    /// The block clicked.
    fn clicked_block(&self) -> Option<usize> {
        self.block_at(self.menu.as_ref()?.at?)
    }

    fn clicked_blocks(&self) -> Option<(usize, usize)> {
        Some(self.selection_with(self.clicked_block()?))
    }

    /// Where a block added from the menu goes.
    fn clicked_spot(&self) -> Option<Spot> {
        match self.menu.as_ref()?.on {
            On::Space(page, y) => Some(Spot::Gap(page, y)),
            _ => Some(Spot::Below(self.clicked_blocks()?.1)),
        }
    }

    pub(super) fn menu_open(&self) -> bool {
        self.menu.as_ref().is_some_and(|m| m.open)
    }

    /// The key context of the pages.
    pub(super) fn keys(&self) -> &'static str {
        match self.caret.is_some() && self.active.is_none() {
            true => "Caret",
            false => "Pages",
        }
    }

    /// The block to outline while the menu is open on it with the caret in its text.
    pub(super) fn outlined_by_menu(&self) -> Option<(usize, usize)> {
        let open = self.menu.as_ref().is_some_and(|m| m.open && m.caret);
        open.then(|| self.clicked_blocks())?
    }

    /// The clipboard, where the click was: at the caret or over the selected text, under the
    /// selected blocks, or as a paragraph in the empty space.
    fn paste_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(&On::Space(page, y)) = self.menu.as_ref().map(|m| &m.on)
            && !self.in_blank()
        {
            return self.at_spot(Spot::Gap(page, y), window, cx, |d, _, cx| {
                d.paste(false, true, cx)
            });
        }
        self.paste(false, self.caret.is_none(), cx)
    }

    /// The file chooser for another picture in the place of the one clicked.
    pub fn choose_replacement(&mut self, cx: &mut Context<Self>) {
        let el = self.element();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Replace".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(file) = paths.first()
            {
                let _ = this.update(cx, |d, cx| {
                    d.replace_picture(el.kind, el.range.start, file, cx)
                });
            }
        })
        .detach();
    }

    /// `file`, copied into figures/ like any picture put in, in the place of the one of the
    /// element of `kind` at `start`: its caption, label and size stay.
    pub(super) fn replace_picture(
        &mut self,
        kind: Kind,
        start: usize,
        file: &Path,
        cx: &mut Context<Self>,
    ) {
        let name = file
            .file_name()
            .map_or("image.png".into(), |n| n.to_string_lossy().to_string());
        match self.picture_path(file, &name) {
            Ok(rel) => self.set_field_at(kind, start, "file", &rel, cx),
            Err(why) => self.notices.push(Notice::Failed {
                what: "Couldn’t replace the picture".into(),
                why,
            }),
        }
        cx.notify();
    }

    /// The file of the only picture in the block at `start`, if it is there.
    fn picture_file(&self, block: Range<usize>) -> Option<PathBuf> {
        if self.source[block].matches("includegraphics").count() != 1 {
            return None;
        }
        let fields = self.element_fields().1;
        let named = &fields.iter().find(|f| f.key == "file")?.value;
        let path = self.dir().join(named);
        let mut tries = vec![path.clone()];
        // LaTeX finds `pic` as pic.png
        tries.extend(IMAGE_TYPES.iter().map(|ext| {
            let mut p = path.clone().into_os_string();
            p.push(format!(".{ext}"));
            PathBuf::from(p)
        }));
        tries.into_iter().find(|p| p.is_file())
    }

    /// A right-click at `ev` on page `n`: what it is on, for the menu that opens next. As in any
    /// editor, one on the selected text keeps it and one in other text puts the caret there; a
    /// picture, a formula or a block among the selected ones is what the menu is about.
    pub(super) fn right_click(
        &mut self,
        n: u32,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_insert_menu(window, cx);
        let Some((x, y, bi)) = self.hit(n, ev.position) else {
            return;
        };
        self.leave(window, cx);
        self.focus.focus(window, cx);
        // (the text of a box just closed may have made other blocks)
        let bi = bi.filter(|&i| i < self.blocks.len());
        self.elsewhere = None;
        let there = self.line_elsewhere(n, x, y);
        let bi = bi.filter(|_| there.is_none());
        // (the empty block with the caret stays, and takes what is pasted)
        let blank = self.in_blank() && self.in_room(n, ev.position);
        let bi = bi.filter(|_| !blank);
        let on = match bi {
            Some(bi) => self.select_clicked(bi, n, (x, y), ev.modifiers.shift, cx),
            None => {
                if !blank {
                    self.drop_caret(cx);
                }
                match there {
                    Some(line) => On::Elsewhere(self.printed_with(n, line), (n, line), None),
                    None => On::Space(n, y),
                }
            }
        };
        let kind = self.element().kind;
        let block = bi.map(|bi| self.blocks[bi].range.clone());
        let mut menu = Clicked {
            at: block.as_ref().map(|b| b.start),
            noun: match (&on, block) {
                (On::Table(_), _) => "Table",
                (_, Some(b)) => noun(&self.source, b),
                (_, None) => "",
            },
            settings: (kind != Kind::Document).then(|| name(kind)),
            caret: self.caret.is_some() && self.selection_range().is_none(),
            paste: cx.read_from_clipboard().is_some_and(|c| {
                c.entries().iter().any(|e| match e {
                    ClipboardEntry::String(s) => !s.text.is_empty(),
                    _ => true,
                })
            }),
            adds: vec![],
            down: match there {
                Some(line) => px(page_px(line.bbox[3] - y, self.zoom) + 4.0),
                None => bi.map_or(px(0.0), |bi| self.clear_of(bi, n, y)),
            },
            open: true,
            _look: there.map(|line| {
                self.look_elsewhere((n, line), (x, y), cx, move |d, found| {
                    if let Some(m) = d.menu.as_mut() {
                        match (found, &mut m.on) {
                            (Look::Here, on) => *on = On::Space(n, y),
                            (found, On::Elsewhere(.., look)) => *look = Some(found),
                            _ => {}
                        }
                    }
                })
            }),
            on,
        };
        let below = |bi| Spot::Below(self.selection_with(bi).1);
        menu.adds = self.insert_items(bi.map_or(Spot::Gap(n, y), below));
        // (beui keeps the menu in the window, but does not count this in)
        let room = window.viewport_size().height - px(8.0) - ev.position.y;
        menu.down = menu
            .down
            .min(room - height(&menu.rows(), window))
            .max(px(0.0));
        self.menu = Some(menu);
        cx.notify();
    }

    /// Select what is at `(x, y)` of block `bi` on page `n`, or put the caret there.
    fn select_clicked(
        &mut self,
        bi: usize,
        n: u32,
        (x, y): (f64, f64),
        shift: bool,
        cx: &mut Context<Self>,
    ) -> On {
        if shift && let Some(a) = self.selected.and_then(|(a, _)| self.block_at(a)) {
            self.set_selection(a, bi, cx);
        }
        if self.selection_with(bi) != (bi, bi) {
            return On::Blocks;
        }
        let kept = self.selection_range().filter(|r| {
            self.boxes_over(n, r.clone(), false).iter().any(|b| {
                // the lines' boxes do not touch
                let gap = 0.2 * (b[3] - b[1]);
                (b[0]..=b[2]).contains(&x) && (b[1] - gap..=b[3] + gap).contains(&y)
            })
        });
        let word = self
            .misspelled_under(n, x, y)
            .and_then(|at| self.misspelled_at(at));
        if let Some((r, word)) = word
            && kept
                .as_ref()
                .is_none_or(|k| r.start <= k.start && k.end <= r.end)
        {
            self.select_text(r, cx);
            let guesses = super::spell::suggestions(&word, self.spelling.language());
            return On::Word(word, guesses);
        }
        if kept.is_some() {
            return On::Text;
        }

        let block = self.blocks[bi].range.clone();
        let text = &self.source[block.clone()];
        let display = document::is_display_math(text);
        let cell = self.lines_of(bi, n).filter(|l| {
            let near = 4.0 * 65536.0;
            let [left, top, right, bottom] = l.bbox;
            (left - near..=right + near).contains(&x) && (top - near..=bottom + near).contains(&y)
        });
        let cell = cell.and_then(|_| self.table_cell_at(bi, n, x, y));
        let name = noun(&self.source, block.clone());
        if cell.is_none()
            && !display
            && !self.is_plain_text_at(bi, n, x, y)
            && let Some(off) = self.source_under(bi, n, x, y)
            && let Some(f) = document::math::formula_at(&self.source, off)
            && block.start <= f.start
            && f.end <= block.end
        {
            self.select_text(f, cx);
            return On::Formula { in_text: true };
        }
        self.drop_caret(cx);
        // a picture is a thing, but its caption is text
        let on_line = self.map_of(bi, n).is_some_and(|m| {
            m.stop_near(x, y).is_some_and(|i| {
                let s = &m.stops[i];
                (s.y - s.size..=s.y + 0.5 * s.size).contains(&y)
            })
        });
        let text = !display && (name != "Picture" || on_line);
        if !(text && self.caret_click(bi, n, x, y, cx)) {
            self.selected = Some((block.start, block.start));
        }
        match name {
            _ if cell.is_some() => On::Table(cell),
            "Table" if self.tabular_range().is_some() => On::Table(None),
            "Picture" => On::Picture(self.picture_file(block)),
            _ if display => On::Formula { in_text: false },
            _ => On::Block,
        }
    }

    fn select_text(&mut self, r: Range<usize>, cx: &mut Context<Self>) {
        self.set_caret(r.start, cx);
        self.extending(cx, |d, cx| d.set_caret(r.end, cx));
    }

    /// How far a menu opened at `y` (sp) of page `n` goes down to be under block `bi`, or under
    /// its line there when the block goes on for long.
    fn clear_of(&self, bi: usize, n: u32, y: f64) -> Pixels {
        let bottoms = || {
            let rows = self.blocks[bi].rows.iter();
            rows.filter(|r| r.page == n).map(|r| r.bbox[3])
        };
        let whole = bottoms().fold(y, f64::max);
        let line = bottoms().filter(|b| *b >= y).fold(whole, f64::min);
        [whole, line]
            .map(|b| page_px(b - y, self.zoom) + 4.0)
            .into_iter()
            .find(|d| *d <= 48.0)
            .map_or(px(0.0), px)
    }

    /// The menu for the caret or what is selected, by a key: a right-click there.
    pub(super) fn menu_by_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active.is_some() {
            return cx.propagate();
        }
        let block = self.selection().map(|(lo, _)| lo);
        let Some(off) = self
            .caret
            .as_ref()
            .map(|c| c.off)
            .or(block.map(|lo| self.blocks[lo].range.start))
        else {
            return;
        };
        self.scroll_to(off, true, cx);
        cx.on_next_frame(window, move |d, window, cx| {
            let spot = match d.caret_at() {
                Some((page, x, y, size)) => Some((page, x, y - 0.3 * size)),
                None => block
                    .and_then(|lo| d.blocks.get(lo)?.rows.first())
                    .map(|r| {
                        let [left, top, right, bottom] = r.bbox;
                        (r.page, (left + right) / 2.0, (top + bottom) / 2.0)
                    }),
            };
            let pages = d.page_bounds.take();
            d.page_bounds.set(pages.clone());
            let at = spot.and_then(|(page, x, y)| {
                let origin = pages.iter().find(|(p, _)| *p == page)?.1.origin;
                Some(origin + point(px(page_px(x, d.zoom)), px(page_px(y, d.zoom))))
            });
            let Some(position) = at.filter(|at| d.scroll.bounds().contains(at)) else {
                return;
            };
            window.defer(cx, move |window, cx| {
                let button = MouseButton::Right;
                let down = MouseDownEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                };
                let up = MouseUpEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                };
                window.dispatch_event(PlatformInput::MouseDown(down), cx);
                window.dispatch_event(PlatformInput::MouseUp(up), cx);
            });
        });
    }

    /// The menu, over the pages.
    pub(super) fn page_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (doc, closed) = (cx.entity().downgrade(), cx.entity().downgrade());
        let down = self.menu.as_ref().map_or(px(0.0), |m| m.down);
        context_menu("page-menu", move |window, cx| {
            let Some(d) = doc.upgrade() else {
                return vec![];
            };
            let d = d.read(cx);
            let rows = d.menu.as_ref().map_or(vec![], Clicked::rows);
            entries(rows, &doc, d.keys(), window)
        })
        .down(down)
        .on_close(move |_, cx| {
            let _ = closed.update(cx, |d, cx| {
                if let Some(m) = d.menu.as_mut() {
                    m.open = false;
                }
                cx.notify();
            });
        })
    }
}

/// How high beui draws a level of `rows`.
fn height(rows: &[Row], window: &Window) -> Pixels {
    let lines = rows.iter().filter(|r| matches!(r, Row::Line)).count();
    px(18.0 + 9.0 * lines as f32) + window.rem_size() * 2.0 * (rows.len() - lines) as f32
}

/// `rows` as beui draws them, with the keys their commands have in the `context` of the pages.
fn entries(
    rows: Vec<Row>,
    doc: &WeakEntity<Doc>,
    context: &'static str,
    window: &Window,
) -> Vec<MenuEntry> {
    let rows = rows.into_iter().enumerate().map(|(i, row)| match row {
        Row::Line => MenuSeparator::new().into(),
        Row::Sub(label, rows) => MenuSub::new(i)
            .label(label)
            .entries(entries(rows, doc, context, window))
            .into(),
        Row::Do {
            label,
            act,
            keys,
            red,
            off,
        } => {
            let doc = doc.clone();
            let key = keys.iter().find_map(|a| {
                let context = KeyContext::parse(context).ok()?;
                let binding =
                    window.highest_precedence_binding_for_action_in_context(&**a, context)?;
                let key = binding.keystrokes().first()?.inner();
                Some(crate::ui::keymap::display(
                    &key.unparse(OperatingSystem::Mac),
                ))
            });
            let mut item = MenuItem::new(i).label(label);
            if let Some(key) = key {
                item = item.shortcut(key);
            }
            if red {
                item = item.tone(MenuTone::Destructive);
            }
            item.disabled(off)
                .on_select(move |window, cx| {
                    let (doc, act) = (doc.clone(), act.clone());
                    // once the menu has closed: that gives the keys back to the pages, and what
                    // the row opens takes them
                    window.defer(cx, move |window, cx| {
                        let _ = doc.update(cx, |d, cx| act(d, window, cx));
                    });
                })
                .into()
        }
    });
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::insert_menu::{
        ITEMS,
        tests::{HEAD, TAIL, doc},
    };
    use super::typing::tests::typeset;
    use super::{
        Clicked, Context, Doc, HashSet, MouseButton, MouseDownEvent, On, PathBuf, REVEAL, Row,
        Window, page_px, px,
    };
    use gpui_kit::{Bounds, TestAppContext, point};

    /// A level's names: `-` is a line and `Add >` a submenu.
    fn level(rows: &[Row]) -> Vec<String> {
        let name = |r: &Row| match r {
            Row::Line => "-".into(),
            Row::Do { label, .. } => label.to_string(),
            Row::Sub(label, _) => format!("{label} >"),
        };
        rows.iter().map(name).collect()
    }

    impl Doc {
        /// The first level of the menu of the last right-click.
        pub(in crate::ui) fn menu_names(&self) -> String {
            level(&self.menu.as_ref().expect("a menu").rows()).join(" | ")
        }

        /// Choose the row at `path`, a name a level.
        pub(in crate::ui) fn choose(
            &mut self,
            path: &[&str],
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let mut rows = self.menu.as_ref().expect("a menu").rows();
            for name in path {
                let found = rows.into_iter().find_map(|r| match r {
                    Row::Do { label, act, .. } if label == *name => Some(Err(act)),
                    Row::Sub(label, rows) if label == *name => Some(Ok(rows)),
                    _ => None,
                });
                match found.unwrap_or_else(|| panic!("no {name} of {path:?}")) {
                    Ok(level) => rows = level,
                    Err(act) => return act(self, window, cx),
                }
            }
        }
    }

    fn clicked(on: On, noun: &'static str, settings: Option<&'static str>, caret: bool) -> Clicked {
        Clicked {
            on,
            at: Some(0),
            noun,
            settings,
            caret,
            paste: true,
            adds: ITEMS.iter().collect(),
            down: px(0.0),
            open: true,
            _look: None,
        }
    }

    /// Each thing a right-click can be on: its rows, and those under More.
    #[test]
    fn each_thing_has_its_own_short_list() {
        let guesses = ["world", "wold", "would", "worlds"].map(String::from);
        let file = Some(PathBuf::from("pic.png"));
        let of_paragraph = "Duplicate Paragraph | Move Paragraph Up | Move Paragraph Down | - | \
                            Add Paragraph Above | Add Below > | - | Edit LaTeX | Show in Source | \
                            - | Delete Paragraph";
        let cases: &[(Clicked, &str, String)] = &[
            (
                clicked(On::Text, "Paragraph", None, false),
                "Cut | Copy | Paste | - | Bold | Italic | Add Link… | Add Comment | - | More >",
                of_paragraph.into(),
            ),
            (
                clicked(
                    On::Word("wrold".into(), guesses.to_vec()),
                    "Paragraph",
                    None,
                    false,
                ),
                "world | wold | would | Add to Dictionary | - | Cut | Copy | Paste | - | More >",
                format!("Ignore Spelling | - | {of_paragraph}"),
            ),
            (
                clicked(On::Block, "Paragraph", None, true),
                "Cut Paragraph | Copy Paragraph | Paste | - | Add Below > | - | \
                 Delete Paragraph | - | More >",
                "Duplicate Paragraph | Move Paragraph Up | Move Paragraph Down | - | \
                 Add Paragraph Above | - | Edit LaTeX | Show in Source"
                    .into(),
            ),
            (
                clicked(On::Block, "Heading", Some("Heading"), true),
                "Cut Heading | Copy Heading | Paste | - | Add Below > | - | Delete Heading | - | \
                 More >",
                "Duplicate Heading | Move Heading Up | Move Heading Down | - | \
                 Add Paragraph Above | - | Heading Settings | Edit LaTeX | Show in Source"
                    .into(),
            ),
            (
                clicked(On::Table(Some((1, 0))), "Table", Some("Table"), true),
                "Edit Cells… | Add > | Delete > | Table Settings | - | Cut Table | Copy Table | \
                 Paste | - | More >",
                "Duplicate Table | Move Table Up | Move Table Down | - | Add Paragraph Above | \
                 Add Below > | - | Edit LaTeX | Show in Source"
                    .into(),
            ),
            (
                clicked(On::Table(None), "Table", Some("Table"), true),
                "Edit Cells… | Table Settings | - | Cut Table | Copy Table | Paste | - | \
                 Delete Table | - | More >",
                "Duplicate Table | Move Table Up | Move Table Down | - | Add Paragraph Above | \
                 Add Below > | - | Edit LaTeX | Show in Source"
                    .into(),
            ),
            (
                clicked(On::Picture(file), "Picture", Some("Picture"), false),
                "Picture Settings | Replace Picture… | - | Cut | Copy | Paste | - | \
                 Delete Picture | - | More >",
                format!(
                    "Duplicate Picture | Move Picture Up | Move Picture Down | - | \
                     Add Paragraph Above | Add Below > | - | {REVEAL} | Edit LaTeX | Show in Source"
                ),
            ),
            (
                clicked(
                    On::Formula { in_text: false },
                    "Formula",
                    Some("Formula"),
                    false,
                ),
                "Edit Formula | - | Cut | Copy | Paste | - | Delete Formula | - | More >",
                "Duplicate Formula | Move Formula Up | Move Formula Down | - | \
                 Add Paragraph Above | Add Below > | - | Formula Settings | Edit LaTeX | \
                 Show in Source"
                    .into(),
            ),
            (
                clicked(On::Formula { in_text: true }, "Paragraph", None, false),
                "Edit Formula | - | Cut | Copy | Paste | - | Delete Formula | - | More >",
                of_paragraph.into(),
            ),
            (
                clicked(On::Blocks, "Paragraph", None, false),
                "Cut | Copy | Paste | - | Duplicate | Move Up | Move Down | - | Delete | - | More >",
                "Add Paragraph Above | Add Below > | - | Edit LaTeX | Show in Source".into(),
            ),
            (
                clicked(On::Space(1, 0.0), "", None, false),
                "Add > | - | Paste",
                String::new(),
            ),
        ];
        fn check(rows: &[Row], most: usize) {
            let names = level(rows);
            let named: Vec<_> = names.iter().filter(|n| *n != "-").collect();
            assert!(named.len() <= most, "{named:?}");
            let once: HashSet<_> = named.iter().collect();
            assert_eq!(once.len(), named.len(), "a name twice: {named:?}");
            let ends = [names.first(), names.last()];
            assert!(ends.iter().all(|n| n.unwrap() != "-"), "{names:?}");
            assert!(!names.windows(2).any(|w| w[0] == "-" && w[1] == "-"));
            for pair in rows.windows(2) {
                let delete = matches!(pair[1], Row::Do { red: true, .. });
                assert!(!(delete && level(pair)[0] == "Paste"), "{names:?}");
            }
            for r in rows {
                match r {
                    Row::Sub("Add" | "Add Below", rows) if rows.len() > 6 => {
                        assert_eq!(
                            level(rows),
                            ITEMS.iter().map(|i| i.name).collect::<Vec<_>>()
                        )
                    }
                    Row::Sub(_, rows) => check(rows, 10),
                    Row::Do { label, red, .. } => {
                        assert_eq!(label.starts_with("Delete "), *red && label.contains(' '))
                    }
                    Row::Line => {}
                }
            }
        }
        for (clicked, first, more) in cases {
            let rows = clicked.rows();
            assert_eq!(level(&rows).join(" | "), *first);
            check(&rows, 8);
            let under = match rows.last() {
                Some(Row::Sub("More", rows)) => level(rows).join(" | "),
                _ => String::new(),
            };
            assert_eq!(under, *more, "{first}");
        }
    }

    /// The menu is about the block that was clicked, also when the text around it changes
    /// while the menu is open; a click in the empty space is about none.
    #[gpui_kit::test]
    fn the_menus_block_moves_with_the_text(cx: &mut TestAppContext) {
        let (doc, cx) = doc("menu", "One.\n\nTwo.\n\nThree.", cx);
        doc.update_in(cx, |d, window, cx| {
            let lines = [[("One.", 100.0)], [("Two.", 120.0)], [("Three.", 140.0)]];
            typeset(d, &lines.each_ref().map(|l| (l[0].0, &l[..])));
            d.page_bounds.set(vec![(1, Bounds::default())]);
            let base = d.source.clone();
            let click = |d: &mut Doc, y: f64, window: &mut Window, cx: &mut Context<Doc>| {
                let at = |v: f64| px(page_px(v * 65536.0, d.zoom));
                let ev = MouseDownEvent {
                    button: MouseButton::Right,
                    position: point(at(80.0), at(y)),
                    ..Default::default()
                };
                d.right_click(1, &ev, window, cx);
            };
            click(d, 119.0, window, cx);
            d.replace(HEAD.len()..HEAD.len(), "Zero.\n\n", cx);
            let end = d.source.len() - TAIL.len();
            d.replace(end..end, " More.", cx);
            d.choose(&["Delete Paragraph"], window, cx);
            let want = format!("{HEAD}Zero.\n\nOne.\n\nThree. More.{TAIL}");
            assert_eq!(d.source, want);
            d.undo(window, cx);
            let edited = base.replace("One.", "Zero.\n\nOne.");
            assert_eq!(d.source, edited.replace("Three.", "Three. More."));

            click(d, 300.0, window, cx);
            assert_eq!(d.menu_names(), "Add > | - | Paste");
            assert_eq!(d.clicked_block(), None);
        });
    }
}
