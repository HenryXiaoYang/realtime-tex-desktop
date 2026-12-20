// Review and View use the same workspace commands as the menus and command palette.
// Pair related secondary commands vertically so the ribbon stays one tool high.
use super::*;
use gpui_kit::component::WindowExt;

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
        widgets::big_button(id, icon, label, false, self.compact, true, self.cx)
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
            .icon(widgets::tool_icon(icon, true, self.cx))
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
            .child(pair(
                t.small(
                    "review-diff",
                    "icons/git-compare.svg",
                    "Git Diff",
                    Self::git_diff,
                ),
                t.small(
                    "review-history",
                    "icons/git-graph.svg",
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
                        |this, _, cx| this.toggle_right(cx),
                    )
                    .selected(self.fit.right),
                )
            });
        let browse = row().child(pair(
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
                                "icons/file-search.svg",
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
    fn performance_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        w.open_dialog(cx,move |dialog,_,cx|{
            let d=doc.read(cx);
            dialog.title("Document Performance").w(px(470.)).child(
                div().flex().flex_col().gap_2().children(d.metrics().into_iter().map(|s|div().child(s)))
                .child(div().mt_3().child("Page image budget for this tab"))
                .child(row().children([32,64,96,192].map(|mb|{
                    let doc=doc.clone();
                    Button::new(("budget",mb)).small().label(format!("{mb} MiB")).selected(mb==d.performance.limit())
                    .on_click(move|_,w,cx|{doc.update(cx,|d,cx|{d.performance.budget_mb=mb;cx.notify();});w.refresh()})
                })))
                .child(div().text_sm().text_color(cx.theme().muted_foreground).child("Visible pages take priority. The budget controls nearby page images."))
            )
        });
    }
}
