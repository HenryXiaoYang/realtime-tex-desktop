// The right-click menu on the pages and its Insert templates.
use super::*;
use beui::context_menu::{MenuEntry, MenuItem, MenuSeparator, MenuSub};

/// Starters for the Insert menu; MARK is where the caret goes.
pub(super) const TEMPLATES: &[(&str, &str)] = &[
    ("Section", "\\section{\u{E000}}"),
    ("Subsection", "\\subsection{\u{E000}}"),
    ("Equation", "\\begin{equation}\n  \u{E000}\n\\end{equation}"),
    ("Display Math", "\\[\n  \u{E000}\n\\]"),
    (
        "Bulleted List",
        "\\begin{itemize}\n  \\item \u{E000}\n\\end{itemize}",
    ),
    (
        "Numbered List",
        "\\begin{enumerate}\n  \\item \u{E000}\n\\end{enumerate}",
    ),
    (
        "Figure",
        "\\begin{figure}[h]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{\u{E000}}\n  \\caption{}\n\\end{figure}",
    ),
    (
        "Table",
        "\\begin{table}[h]\n  \\centering\n  \\begin{tabular}{ll}\n    \u{E000} & \\\\\n  \\end{tabular}\n  \\caption{}\n\\end{table}",
    ),
];

/// What a right-click finds out once, for the menu it opens: the menu's rows are made again at
/// each redraw while it shows.
#[derive(Default)]
pub(super) struct MenuFacts {
    /// The clipboard's text.
    clip: Option<String>,
    /// The checker's guesses for the misspelled word clicked.
    guesses: Vec<String>,
}

impl Doc {
    /// Before the menu opens on the misspelled word at `word`, if one was clicked.
    pub(super) fn menu_facts(&self, word: Option<usize>, cx: &App) -> MenuFacts {
        MenuFacts {
            clip: cx
                .read_from_clipboard()
                .and_then(|c| c.text())
                .filter(|t| !t.is_empty()),
            guesses: word
                .and_then(|at| self.misspelled_at(at))
                .map(|(_, word)| super::spell::suggestions(&word))
                .unwrap_or_default(),
        }
    }

    /// The rows of the right-click menu on the pages: acting on the block clicked (found again by
    /// its start when a row runs, since the blocks may have changed meanwhile), or new text at the
    /// empty space clicked.
    pub(super) fn page_menu(
        &self,
        cx: &mut Context<Self>,
    ) -> impl FnOnce(&mut Window, &mut App) -> Vec<MenuEntry> + 'static {
        type Act = Rc<dyn Fn(&mut Doc, usize, &mut Window, &mut Context<Doc>)>;
        let (weak, target) = (cx.entity().downgrade(), self.menu_target.clone());
        move |_, cx| {
            let (Some((page, x, y, off, word)), Some(doc)) = (target.get(), weak.upgrade()) else {
                return vec![];
            };
            let d = doc.read(cx);
            // `f` gets the block's index; in empty space, usize::MAX
            let item = |label: &'static str, f: Act| {
                let weak = weak.clone();
                MenuItem::new(label)
                    .label(label)
                    .on_select(move |window, cx| {
                        let _ = weak.update(cx, |d, cx| match off {
                            Some(o) => {
                                if let Some(ix) = d.block_at(o) {
                                    f(d, ix, window, cx)
                                }
                            }
                            None => f(d, usize::MAX, window, cx),
                        });
                    })
            };
            let spot = move |ix: usize| {
                if ix == usize::MAX {
                    Spot::Gap(page, y)
                } else {
                    Spot::Below(ix)
                }
            };
            let clip = d.menu_facts.clip.clone();
            let paste = {
                let empty = clip.is_none();
                let clip = clip.unwrap_or_default();
                item(
                    if off.is_some() {
                        "Paste Below"
                    } else {
                        "Paste Here"
                    },
                    Rc::new(move |d, ix, w, cx| d.insert_at(spot(ix), &clip, w, cx)),
                )
                .disabled(empty)
            };
            let templates = |label: &'static str| {
                let mut menu = MenuSub::new("templates").label(label);
                for (i, (label, text)) in TEMPLATES.iter().enumerate() {
                    if i == 2 || i == 4 || i == 6 {
                        menu = menu.entry(MenuSeparator::new());
                    }
                    menu = menu.entry(item(
                        label,
                        Rc::new(move |d, ix, w, cx| d.insert_at(spot(ix), text, w, cx)),
                    ));
                }
                menu
            };
            let line = || MenuEntry::from(MenuSeparator::new());
            if off.is_none() {
                return vec![
                    item(
                        "Insert Paragraph Here",
                        Rc::new(move |d, ix, w, cx| d.insert_at(spot(ix), "", w, cx)),
                    )
                    .into(),
                    templates("Insert").into(),
                    line(),
                    paste.into(),
                ];
            }
            let mut menu: Vec<MenuEntry> = vec![];
            // a misspelled word: the checker's guesses, and leaving it be
            if let Some((range, word)) = word.and_then(|at| d.misspelled_at(at)) {
                let was = d.source.get(range.clone()).unwrap_or_default().to_string();
                for (i, g) in d.menu_facts.guesses.iter().take(5).cloned().enumerate() {
                    let (weak, range, was) = (weak.clone(), range.clone(), was.clone());
                    menu.push(
                        MenuItem::new(("guess", i))
                            .label(g.clone())
                            .on_select(move |_, cx| {
                                let _ = weak.update(cx, |d, cx| {
                                    // not if the text has moved on since the menu opened
                                    if d.source.get(range.clone()) == Some(was.as_str()) {
                                        d.checkpoint();
                                        d.replace(range.clone(), &document::scan::escape(&g), cx);
                                    }
                                });
                            })
                            .into(),
                    );
                }
                let (w1, w2, word2) = (weak.clone(), weak.clone(), word.clone());
                menu.extend([
                    MenuItem::new("ignore")
                        .label("Ignore Spelling")
                        .on_select(move |_, cx| {
                            let _ = w1.update(cx, |d, cx| d.ignore_word(&word, cx));
                        })
                        .into(),
                    MenuItem::new("learn")
                        .label("Add to Dictionary")
                        .on_select(move |_, cx| {
                            let _ = w2.update(cx, |d, cx| d.learn_word(&word2, cx));
                        })
                        .into(),
                    line(),
                ]);
            }
            // the clicked element's settings, in the sidebar (right-click selected it)
            let kind = off
                .and_then(|o| d.block_at(o))
                .and_then(|ix| d.blocks.get(ix))
                .map(|b| {
                    let (r, start) = (b.range.clone(), b.range.start);
                    document::element::element_at(&d.source, Some(r), start).kind
                })
                .filter(|k| *k != document::element::Kind::Document);
            if let Some(k) = kind {
                menu.push(
                    MenuItem::new("settings")
                        .label(format!("{} Settings", k.title()))
                        .on_select(|_, cx| AppSettings::set(cx, |s| s.inspector_closed = false))
                        .into(),
                );
                if k == document::element::Kind::Table {
                    use table_handles::Op;
                    let ops = |id, label: &'static str, ops: &[(&'static str, Op)]| {
                        let rows = ops.iter().map(|&(label, op)| {
                            item(
                                label,
                                Rc::new(move |d, ix, _, cx| {
                                    if let Some(cell) = d.table_cell_at(ix, page, x, y) {
                                        d.table_op(ix, op, cell, cx)
                                    }
                                }),
                            )
                        });
                        MenuEntry::from(MenuSub::new(id).label(label).entries(rows))
                    };
                    menu.push(ops(
                        "table-insert",
                        "Insert",
                        &[
                            ("Columns to the Left", Op::ColLeft),
                            ("Columns to the Right", Op::ColRight),
                            ("Rows Above", Op::RowAbove),
                            ("Rows Below", Op::RowBelow),
                        ],
                    ));
                    menu.push(ops(
                        "table-delete",
                        "Delete",
                        &[("Delete Columns", Op::DelCol), ("Delete Rows", Op::DelRow)],
                    ));
                }
                menu.push(line());
            }
            menu.extend([
                item(
                    "Edit Source",
                    Rc::new(|d, ix, w, cx| {
                        let (lo, hi) = d.selection_with(ix);
                        d.activate_range(lo, hi, w, cx)
                    }),
                )
                .into(),
                item(
                    "Show in Source",
                    Rc::new(|d, ix, w, cx| {
                        let (lo, hi) = d.selection_with(ix);
                        d.show_in_source(lo, hi, w, cx)
                    }),
                )
                .into(),
                line(),
                // these act on all selected blocks when the clicked one is among them
                item(
                    "Cut",
                    Rc::new(|d, ix, w, cx| {
                        let (lo, hi) = d.selection_with(ix);
                        d.copy_blocks(lo, hi, cx);
                        d.delete_blocks(lo, hi, w, cx);
                    }),
                )
                .into(),
                item(
                    "Copy",
                    Rc::new(|d, ix, _, cx| {
                        let (lo, hi) = d.selection_with(ix);
                        d.copy_blocks(lo, hi, cx)
                    }),
                )
                .into(),
                paste.into(),
                item(
                    "Duplicate",
                    Rc::new(|d, ix, _, cx| {
                        let (lo, hi) = d.selection_with(ix);
                        d.duplicate_blocks(lo, hi, cx)
                    }),
                )
                .into(),
                item(
                    "Delete",
                    Rc::new(|d, ix, w, cx| {
                        let (lo, hi) = d.selection_with(ix);
                        d.delete_blocks(lo, hi, w, cx)
                    }),
                )
                .into(),
                line(),
                item(
                    "Move Up",
                    Rc::new(|d, ix, _, cx| {
                        let (lo, hi) = d.selection_with(ix);
                        d.move_blocks(lo, hi, true, cx)
                    }),
                )
                .into(),
                item(
                    "Move Down",
                    Rc::new(|d, ix, _, cx| {
                        let (lo, hi) = d.selection_with(ix);
                        d.move_blocks(lo, hi, false, cx)
                    }),
                )
                .into(),
                line(),
                item(
                    "Insert Paragraph Above",
                    Rc::new(|d, ix, w, cx| d.insert_at(Spot::Above(ix), "", w, cx)),
                )
                .into(),
                item(
                    "Insert Paragraph Below",
                    Rc::new(|d, ix, w, cx| d.insert_at(Spot::Below(ix), "", w, cx)),
                )
                .into(),
                templates("Insert Below").into(),
            ]);
            menu
        }
    }
}
