// Review and View use the same workspace commands as the menus and command palette.
// Pair related secondary commands vertically so the ribbon stays one tool high.
use super::*;

struct Tools<'a, 'b> {
    compact: bool,
    small_icons: bool,
    cx: &'a Context<'b, Workspace>,
}

impl Tools<'_, '_> {
    fn big(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        action: fn(&mut Workspace, &mut Window, &mut Context<Workspace>),
    ) -> Button {
        widgets::big_button(id, icon, label, false, self.compact, true)
            .debug_selector(move || id.into())
            .on_click(self.cx.listener(move |this, _, w, cx| action(this, w, cx)))
    }
    fn small(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        action: fn(&mut Workspace, &mut Window, &mut Context<Workspace>),
    ) -> Button {
        Button::new(id)
            .ghost()
            .xsmall()
            .h(px(24.))
            .justify_start()
            .icon(Icon::default().path(icon))
            .debug_selector(move || id.into())
            .accessibility_label(label)
            .when(!self.small_icons, |b| b.label(label))
            .when(self.small_icons, |b| b.tooltip(label))
            .on_click(self.cx.listener(move |this, _, w, cx| action(this, w, cx)))
    }
}
fn pair(a: Button, b: Button) -> Div {
    div().flex().flex_col().gap_1().child(a).child(b)
}
fn row() -> Div {
    div().flex().items_center().gap_1()
}

impl Workspace {
    pub(super) fn content_tools(&self, cx: &Context<Self>) -> AnyElement {
        let t = Tools {
            compact: self.insert_compact(),
            small_icons: self.label_level(ribbon::RibbonTab::Insert, true) > 1,
            cx,
        };
        pair(
            t.small(
                "ins-library",
                "icons/library.svg",
                "Content Library",
                Self::library,
            ),
            t.small(
                "ins-save-content",
                "icons/book-plus.svg",
                "Save Block",
                Self::save_content,
            ),
        )
        .into_any_element()
    }

    pub(super) fn review_body(&self, doc: &Doc, cx: &Context<Self>) -> Vec<AnyElement> {
        let level = self.label_level(ribbon::RibbonTab::Review, self.visual(cx));
        let compact = level > 0;
        let mark = self
            .visual(cx)
            .then(|| self.changes_menu(doc.can_format(), compact, cx));
        let t = Tools {
            compact,
            small_icons: level > 1,
            cx,
        };
        let tracking = row()
            .when(self.visual(cx), |r| {
                r.child(
                    t.big(
                        "track-typing",
                        "icons/pencil.svg",
                        "Track Changes",
                        |this, w, cx| {
                            this.with_doc(cx, |d, cx| d.toggle_tracking(&this.reviewer, w, cx))
                        },
                    )
                    .selected(doc.tracking.is_some()),
                )
            })
            .children(mark)
            .when(doc.tex, |d| {
                d.child(t.big(
                    "review-edits",
                    "icons/file-diff.svg",
                    "Review Edits",
                    Self::review_changes,
                ))
            })
            .child(
                t.big(
                    "review-id",
                    "icons/user-round.svg",
                    "Reviewer ID",
                    Self::set_reviewer,
                )
                .selected(!self.reviewer.is_empty()),
            );
        let comments = row()
            .child(t.big(
                "review-new",
                "icons/message-square-plus.svg",
                "New Thread",
                Self::start_thread,
            ))
            .child(t.big(
                "review-threads",
                "icons/messages-square.svg",
                "Threads",
                Self::show_threads,
            ));
        let versions = row()
            .when(doc.tex, |d| {
                d.child(t.big(
                    "review-health",
                    "icons/file-check.svg",
                    "Health",
                    Self::health,
                ))
            })
            .child(pair(
                t.small(
                    "review-checkpoint",
                    "icons/clock-plus.svg",
                    "Save Checkpoint",
                    Self::save_checkpoint,
                ),
                t.small(
                    "review-versions",
                    "icons/file-clock.svg",
                    "Version History",
                    Self::versions,
                ),
            ));
        let git = row()
            .child(t.big(
                "git-branches",
                "icons/git-graph.svg",
                "Branches",
                Self::branches,
            ))
            .child(pair(
                t.small(
                    "review-diff",
                    "icons/git-compare.svg",
                    "Git Diff",
                    Self::git_diff,
                ),
                t.small(
                    "review-history",
                    "icons/file-clock.svg",
                    "File History",
                    Self::git_history,
                ),
            ))
            .child(pair(
                t.small(
                    "review-conflicts",
                    "icons/git-merge-conflict.svg",
                    "Resolve Conflicts",
                    Self::git_conflicts,
                ),
                t.small(
                    "review-stage",
                    "icons/clipboard-check.svg",
                    "Mark Resolved",
                    Self::git_stage,
                ),
            ));
        vec![
            Self::group("Tracking", vec![tracking.into_any_element()], cx),
            Self::group("Comments", vec![comments.into_any_element()], cx),
            Self::group("Document", vec![versions.into_any_element()], cx),
            Self::last_group("Git", vec![git.into_any_element()], cx),
        ]
    }
    pub(super) fn view_body(&self, doc: &Doc, cx: &Context<Self>) -> Vec<AnyElement> {
        let level = self.label_level(ribbon::RibbonTab::View, self.visual(cx));
        let t = Tools {
            compact: level > 0,
            small_icons: level > 1,
            cx,
        };
        let pages = doc.tex || doc.view.as_ref().is_some_and(|v| v.pdf);
        let thumbs = self.fit.left && self.thumbs.shown && self.search.is_none();
        let panels = row()
            .when(self.visual(cx), |d| {
                d.child(
                    t.big(
                        "read-mode",
                        "icons/book-marked.svg",
                        "Reading",
                        Self::read_mode,
                    )
                    .debug_selector(|| "read-mode".into()),
                )
            })
            .child(
                t.big("focus-mode", "icons/eye.svg", "Focus", |this, _, cx| {
                    this.focus_mode = true;
                    this.terminal_open = false;
                    cx.notify()
                }),
            )
            .child(
                t.big(
                    "view-panel",
                    "icons/panel-left.svg",
                    "Project Panel",
                    |this, _, cx| this.toggle_left(cx),
                )
                .selected(self.fit.left),
            )
            .when(pages, |d| {
                d.child(
                    t.big(
                        "view-thumbnails",
                        "icons/gallery-vertical-end.svg",
                        "Thumbnails",
                        Self::thumbnails,
                    )
                    .selected(thumbs),
                )
            })
            .when(self.visual(cx), |d| {
                d.child(
                    t.big(
                        "view-inspector",
                        "icons/panel-right.svg",
                        "Inspector",
                        |this, w, cx| this.toggle_right(w, cx),
                    )
                    .selected(self.fit.right),
                )
            });
        let panels = panels.child(
            t.big(
                "view-terminal",
                "icons/terminal.svg",
                "Terminal",
                Self::toggle_terminal,
            )
            .selected(self.terminal_open),
        );
        let browse = row()
            .child(pair(
                t.small(
                    "view-open",
                    "icons/folder-open.svg",
                    "Quick Open",
                    Self::quick_open,
                ),
                t.small(
                    "view-search",
                    "icons/folder-search.svg",
                    "Search Project",
                    Self::open_search,
                ),
            ))
            .child(t.big(
                "view-replace",
                "icons/replace.svg",
                "Replace Project",
                Self::replace_project,
            ));
        let navigate = row()
            .when(pages, |d| {
                d.child(t.big(
                    "view-page",
                    "icons/file-search.svg",
                    "Go to Page",
                    Self::go_page,
                ))
            })
            .child(pair(
                t.small("view-back", "icons/arrow-left.svg", "Back", Self::back),
                t.small(
                    "view-forward",
                    "icons/arrow-right.svg",
                    "Forward",
                    Self::forward,
                ),
            ))
            .child(pair(
                t.small(
                    "view-mark",
                    "icons/bookmark-plus.svg",
                    "Toggle Bookmark",
                    Self::bookmark,
                ),
                t.small(
                    "view-marks",
                    "icons/book-marked.svg",
                    "Bookmarks",
                    Self::bookmarks,
                ),
            ));
        let mut groups = vec![
            Self::group("Panels", vec![panels.into_any_element()], cx),
            Self::group("Files", vec![browse.into_any_element()], cx),
        ];
        if doc.tex {
            groups.insert(
                1,
                Self::group(
                    "Typesetting",
                    vec![
                        pair(
                            t.small(
                                "chapter-only",
                                "icons/scan-text.svg",
                                "Chapter Only",
                                |this, w, cx| this.with_doc(cx, |d, cx| d.toggle_chapter(w, cx)),
                            )
                            .selected(doc.chapter_only()),
                            t.small(
                                "performance",
                                "icons/file-check.svg",
                                "Performance",
                                Self::performance_dialog,
                            ),
                        )
                        .into_any_element(),
                    ],
                    cx,
                ),
            );
        }
        if doc.tex || doc.view.is_some() {
            let zoom = row()
                .child(t.big(
                    "view-fit",
                    "icons/chevrons-left-right.svg",
                    "Fit Width",
                    |this, w, cx| {
                        this.with_doc(cx, |d, cx| {
                            d.fit_width(w, cx);
                        })
                    },
                ))
                .child(t.big(
                    "view-reset",
                    "icons/scan-text.svg",
                    "100%",
                    |this, w, cx| {
                        this.with_doc(cx, |d, cx| {
                            d.set_zoom(1., None, w, cx);
                        })
                    },
                ))
                .child(pair(
                    t.small(
                        "view-zoom-in",
                        "icons/zoom-in.svg",
                        "Zoom In",
                        |this, w, cx| {
                            this.with_doc(cx, |d, cx| {
                                d.zoom_step(1, w, cx);
                            })
                        },
                    ),
                    t.small(
                        "view-zoom-out",
                        "icons/zoom-out.svg",
                        "Zoom Out",
                        |this, w, cx| {
                            this.with_doc(cx, |d, cx| {
                                d.zoom_step(-1, w, cx);
                            })
                        },
                    ),
                ));
            groups.push(Self::group(
                "Navigate",
                vec![navigate.into_any_element()],
                cx,
            ));
            groups.push(Self::last_group("Zoom", vec![zoom.into_any_element()], cx));
        } else {
            groups.push(Self::last_group(
                "Navigate",
                vec![navigate.into_any_element()],
                cx,
            ));
        }
        groups
    }
}

impl Workspace {
    pub(super) fn performance_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        let weak = cx.entity().downgrade();
        widgets::open_dialog(w, cx, move |dialog, _, cx| {
            let dashboard = weak.update(cx, |s, c| s.dashboard(c)).ok();
            let d = doc.read(cx);
            let picked = doc.clone();
            let budget = widgets::segmented(
                "budget",
                &[
                    ("32", None, "32 MiB"),
                    ("64", None, "64 MiB"),
                    ("96", None, "96 MiB"),
                    ("192", None, "192 MiB"),
                ],
                &d.performance.limit().to_string(),
                Rc::new(move |mb, w, cx| {
                    picked.update(cx, |d, cx| {
                        d.performance.budget_mb = mb.parse().unwrap_or(d.performance.budget_mb);
                        cx.notify();
                    });
                    w.refresh();
                }),
            );
            dialog.title("Document Performance").w(px(630.)).child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_sm()
                    .children(dashboard)
                    .children(d.metrics().into_iter().map(|s| div().child(s)))
                    .child(insert_tab::field_label("Page image budget for this tab").mt_3())
                    .child(crate::ui::controls::keep_focus(div().flex().child(budget)))
                    .child(
                        div()
                            .px_1()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(
                                "Visible pages take priority. The budget controls nearby page images.",
                            ),
                    ),
            )
        });
    }
}

impl Workspace {
    fn tools<'a, 'b>(&self, cx: &'a Context<'b, Self>) -> Tools<'a, 'b> {
        let l = self.label_level(self.ribbon_tab, self.visual(cx));
        Tools {
            cx,
            compact: l > 0,
            small_icons: l > 1,
        }
    }
    pub(super) fn paint_tools(&self, cx: &Context<Self>) -> AnyElement {
        let t = self.tools(cx);
        Self::group(
            "Format",
            vec![
                pair(
                    t.small(
                        "paint-copy",
                        "icons/pipette.svg",
                        "Copy Format",
                        |this, _, cx| {
                            this.painter = this
                                .doc()
                                .map(|d| d.read(cx).ribbon_state())
                                .filter(|s| s.enabled);
                            this.status = if this.painter.is_some() {
                                "Select text, then choose Apply Format"
                            } else {
                                "Place the caret inside formatted text"
                            }
                            .into();
                            cx.notify()
                        },
                    )
                    .selected(self.painter.is_some()),
                    t.small(
                        "paint-paste",
                        "icons/clipboard-paste.svg",
                        "Apply Format",
                        |this, w, cx| {
                            if let Some(style) = &this.painter {
                                this.with_doc(cx, |d, cx| d.paint_text(style, w, cx));
                            }
                        },
                    )
                    .disabled(self.painter.is_none()),
                )
                .into_any_element(),
            ],
            cx,
        )
    }
    pub(super) fn layout_body(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let t = self.tools(cx);
        let setup = row()
            .child(t.big(
                "layout-section",
                "icons/separator-horizontal.svg",
                "Section Breaks",
                Self::section_layout,
            ))
            .child(t.big(
                "layout-header",
                "icons/file-text.svg",
                "Header & Footer",
                Self::header_editor,
            ))
            .child(t.big(
                "layout-margin",
                "icons/panel-left.svg",
                "Margins",
                |s, w, c| {
                    s.page_choices(
                        "margin",
                        "Margins",
                        &[
                            ("Narrow", "12.7mm"),
                            ("Moderate", "20mm"),
                            ("Normal", "25.4mm"),
                            ("Wide", "32mm"),
                        ],
                        w,
                        c,
                    )
                },
            ))
            .child(t.big(
                "layout-orient",
                "icons/refresh-cw.svg",
                "Orientation",
                |s, w, c| {
                    s.page_choices(
                        "landscape",
                        "Orientation",
                        &[("Portrait", "false"), ("Landscape", "true")],
                        w,
                        c,
                    )
                },
            ))
            .child(
                t.big("layout-size", "icons/file.svg", "Paper Size", |s, w, c| {
                    s.page_choices(
                        "paper",
                        "Paper Size",
                        &[
                            ("A4", "a4paper"),
                            ("A5", "a5paper"),
                            ("Letter", "letterpaper"),
                            ("Legal", "legalpaper"),
                        ],
                        w,
                        c,
                    )
                }),
            )
            .child(t.big(
                "layout-columns",
                "icons/panel-right.svg",
                "Columns",
                |s, w, c| {
                    s.page_choices(
                        "twocolumn",
                        "Columns",
                        &[("One column", "false"), ("Two columns", "true")],
                        w,
                        c,
                    )
                },
            ));
        let text = row()
            .child(t.big(
                "layout-number",
                "icons/file-text.svg",
                "Page Numbers",
                |s, w, c| {
                    s.page_choices(
                        "pagenumber",
                        "Page Numbers",
                        &[
                            ("Bottom centre", "center"),
                            ("Bottom right", "right"),
                            ("Top right", "headright"),
                            ("None", "none"),
                        ],
                        w,
                        c,
                    )
                },
            ))
            .child(t.big(
                "layout-spacing",
                "icons/move-vertical.svg",
                "Line Spacing",
                |s, w, c| {
                    s.page_choices(
                        "spacing",
                        "Line Spacing",
                        &[
                            ("Single", ""),
                            ("One and a half", "onehalf"),
                            ("Double", "double"),
                        ],
                        w,
                        c,
                    )
                },
            ))
            .child(
                t.big(
                    "layout-ruler",
                    "icons/chevrons-left-right.svg",
                    "Ruler",
                    |s, _, c| {
                        s.ruler = !s.ruler;
                        c.notify()
                    },
                )
                .selected(self.ruler),
            );
        vec![
            Self::group("Page Setup", vec![setup.into_any_element()], cx),
            Self::last_group("Document", vec![text.into_any_element()], cx),
        ]
    }
    pub(super) fn references_body(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let t = self.tools(cx);
        let library = row()
            .child(t.big(
                "refs-manager",
                "icons/library.svg",
                "Bibliography",
                Self::bibliography,
            ))
            .child(pair(
                t.small(
                    "refs-new",
                    "icons/book-plus.svg",
                    "New Entry",
                    Self::add_entry,
                ),
                t.small("refs-doi", "icons/link.svg", "Import DOI", Self::import_doi),
            ));
        let tools = row()
            .child(pair(
                t.small(
                    "refs-rename",
                    "icons/pencil.svg",
                    "Rename Label",
                    Self::rename_label,
                ),
                t.small(
                    "refs-equations",
                    "icons/radical.svg",
                    "Equations",
                    Self::equations,
                ),
            ))
            .child(pair(
                t.small("refs-symbols", "icons/omega.svg", "Symbols", Self::symbols),
                t.small(
                    "refs-macros",
                    "icons/code.svg",
                    "Commands",
                    Self::macro_manager,
                ),
            ));
        if !self.visual(cx) {
            return vec![Self::group("Sources", vec![library.into_any_element()], cx)];
        }
        let cites = row()
            .child(t.big(
                "refs-caption",
                "icons/file-text.svg",
                "Caption",
                |s, w, c| {
                    if s.doc().is_some_and(|d| {
                        d.read(c)
                            .element_fields()
                            .1
                            .iter()
                            .any(|f| f.key == "caption")
                    }) {
                        s.field_dialog("caption", "Caption", w, c);
                    } else {
                        s.status = "Select a figure or table to edit its caption".into();
                        c.notify();
                    }
                },
            ))
            .child(t.big(
                "refs-cite",
                "icons/quote.svg",
                "Citation",
                Self::open_citation_picker,
            ))
            .child(t.big(
                "refs-link",
                "icons/link.svg",
                "Cross-reference",
                Self::open_reference_picker,
            ))
            .child(t.big(
                "refs-note",
                "icons/superscript.svg",
                "Footnote",
                |s, w, c| s.with_doc(c, |d, c| d.insert_footnote(w, c)),
            ));
        let contents = row().child(pair(
            t.small(
                "refs-toc",
                "icons/list-tree.svg",
                "Table of Contents",
                |s, _, c| s.insert_block("\\tableofcontents", c),
            ),
            t.small(
                "refs-bib",
                "icons/book-marked.svg",
                "Print Bibliography",
                |s, _, c| {
                    if s.declared(c).iter().any(|p| p == "biblatex") {
                        s.insert_block("\\printbibliography", c);
                    } else {
                        s.status =
                            "Print Bibliography requires biblatex and a bibliography resource"
                                .into();
                        c.notify();
                    }
                },
            ),
        ));
        vec![
            Self::group("Insert", vec![cites.into_any_element()], cx),
            Self::group("Sources", vec![library.into_any_element()], cx),
            Self::group("Tools", vec![tools.into_any_element()], cx),
            Self::group("Lists", vec![contents.into_any_element()], cx),
            Self::last_group(
                "Check",
                vec![
                    t.big("refs-check", "icons/file-check.svg", "Health", Self::health)
                        .into_any_element(),
                ],
                cx,
            ),
        ]
    }
    pub(super) fn context_body(&self, doc: &Doc, cx: &Context<Self>) -> Vec<AnyElement> {
        use crate::document::element::Kind;
        let t = self.tools(cx);
        let original = doc.element().kind;
        let kind = if doc.tabular_range().is_some() {
            Kind::Table
        } else {
            original
        };
        let mut tools =
            row().child(
                t.big("ctx-source", "icons/code.svg", "Edit Source", |s, w, c| {
                    s.with_doc(c, |d, c| {
                        d.edit_at(
                            d.tabular_range().unwrap_or_else(|| d.element().range).start,
                            w,
                            c,
                        )
                    })
                }),
            );
        if matches!(original, Kind::Figure | Kind::Table) {
            tools = tools
                .child(
                    t.big("ctx-caption", "icons/quote.svg", "Caption", |s, w, c| {
                        s.field_dialog("caption", "Caption", w, c)
                    }),
                )
                .child(t.big(
                    "ctx-position",
                    "icons/move-vertical.svg",
                    "Placement",
                    |s, w, c| s.field_dialog("placement", "Placement", w, c),
                ));
        }
        if kind == original && kind != Kind::Image {
            tools = tools.child(
                t.big("ctx-label", "icons/bookmark.svg", "Label", |s, w, c| {
                    s.field_dialog("label", "Label", w, c)
                }),
            );
        }
        let cur_fields = self
            .doc()
            .map(|d| d.read(cx).element_fields().1)
            .unwrap_or_default();
        let field_val = |k: &str| {
            cur_fields
                .iter()
                .find(|f| f.key == k)
                .map(|f| f.value.as_str())
                .unwrap_or("")
        };
        let wrap_val = field_val("wrap");
        let eq_numbered = field_val("numbered") == "true";
        tools = match kind {
            Kind::Figure | Kind::Image => tools
                .when(kind == Kind::Figure, |d| {
                    d.child(pair(
                        t.small(
                            "wrap-left",
                            "icons/panel-left.svg",
                            "Wrap Left",
                            |s, _, c| s.with_doc(c, |d, c| d.set_element_field("wrap", "left", c)),
                        )
                        .selected(wrap_val == "left"),
                        t.small(
                            "wrap-right",
                            "icons/panel-right.svg",
                            "Wrap Right",
                            |s, _, c| s.with_doc(c, |d, c| d.set_element_field("wrap", "right", c)),
                        )
                        .selected(wrap_val == "right"),
                    ))
                    .child(
                        t.big("wrap-off", "icons/file.svg", "No Wrap", |s, _, c| {
                            s.with_doc(c, |d, c| d.set_element_field("wrap", "none", c))
                        })
                        .selected(wrap_val.is_empty() || wrap_val == "none"),
                    )
                })
                .child(t.big(
                    "ctx-width",
                    "icons/chevrons-left-right.svg",
                    "Width",
                    |s, w, c| s.field_dialog("width", "Picture Width", w, c),
                ))
                .child(
                    t.big("ctx-angle", "icons/refresh-cw.svg", "Rotate", |s, w, c| {
                        s.field_dialog("angle", "Rotate Picture", w, c)
                    }),
                ),
            Kind::Table => tools
                .child(t.big("table-cells", "icons/sheet.svg", "Edit Cells", Self::cells))
                .child(t.big(
                    "ctx-paste",
                    "icons/clipboard-paste.svg",
                    "Paste Cells",
                    Self::paste_spreadsheet,
                )),
            Kind::Equation => tools.child(
                t.big(
                    "ctx-number",
                    "icons/list-ordered.svg",
                    "Numbering",
                    |s, _, c| {
                        s.with_doc(c, |d, c| {
                            let on = d
                                .element_fields()
                                .1
                                .iter()
                                .any(|f| f.key == "numbered" && f.value == "true");
                            d.set_element_field("numbered", if on { "false" } else { "true" }, c);
                        })
                    },
                )
                .selected(eq_numbered),
            ),
            _ => tools,
        };
        vec![Self::last_group(
            kind.title(),
            vec![tools.into_any_element()],
            cx,
        )]
    }
}
