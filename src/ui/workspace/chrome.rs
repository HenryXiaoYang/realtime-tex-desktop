// The window around the documents: the title bar (the project's name, the tabs, the view switches
// and Export), the status bar.
use super::*;
use crate::ui::controls::{self, menu, progress, tooltip};
use beui::tabs::{Tab, Tabs, TabsVariant};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis};

/// The title bar's left inset, clear of the traffic lights (gpui-component's own padding).
pub(super) const TRAFFIC_LIGHTS: f32 = if cfg!(target_os = "macos") {
    80.0
} else {
    12.0
};

/// An open file's tab on its way to another place among them.
struct DraggedTab {
    doc: EntityId,
    name: SharedString,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .h(px(28.0))
            .px_3()
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(beui::font::SANS)
            .text_xs()
            .shadow_md()
            .child(self.name.clone())
    }
}

impl Workspace {
    /// One row: the project's name over the project panel, the tabs, then the tools.
    pub(super) fn render_title_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let project = self
            .root
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().to_string());
        let can_export = self.doc().is_some_and(|d| d.read(cx).tex);
        // the name over the project panel, so that the first tab starts where the card does
        let title = div()
            .flex()
            .flex_none()
            .h_full()
            .items_center()
            .gap_1p5()
            .pl(px(TRAFFIC_LIGHTS))
            .overflow_hidden()
            .text_xs()
            .when(self.fit.left, |d| {
                d.w(px(self.fit.left_w.get().max(TRAFFIC_LIGHTS)))
                    .pr_2()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        Icon::default()
                            .path("icons/folder-open.svg")
                            .xsmall()
                            .text_color(theme.muted_foreground),
                    )
                    .child(div().min_w_0().truncate().child(project.clone()))
            })
            .when(!self.fit.left, |d| {
                d.max_w(px(TRAFFIC_LIGHTS + 100.0))
                    .pr_2()
                    .text_color(theme.muted_foreground)
                    .child(div().min_w_0().truncate().child(project))
            });
        let tex = self.doc().filter(|d| d.read(cx).tex);
        let tools = div()
            .flex()
            .flex_none()
            .h_full()
            .items_center()
            .gap_2()
            .pr(px(CARD_GAP))
            .debug_selector(|| "title-tools".into())
            // a press on a tool is the tool's: it neither moves the window nor keeps the box open
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.with_doc(cx, |d, cx| d.leave(window, cx));
                }),
            )
            .when_some(tex, |d, doc| {
                let source = doc.read(cx).source_mode;
                d.child(
                    div()
                        .relative()
                        .child(
                            Button::new("recompile")
                                .icon(Icon::default().path("icons/refresh-cw.svg"))
                                .small()
                                .ghost()
                                .tip("Recompile: run the full LaTeX compile now (⌘⇧R)")
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.recompile(window, cx)),
                                ),
                        )
                        .children(self.tour_mark("recompile")),
                )
                .child(self.render_mode_switch(source, cx))
            })
            .child(
                div()
                    .relative()
                    .child(
                        Button::new("export")
                            .debug_selector(|| "export".into())
                            .icon(Icon::default().path("icons/file-output.svg"))
                            .label("Export PDF")
                            .small()
                            .primary()
                            .disabled(!can_export)
                            .tooltip(crate::ui::keys_in(
                                "Typeset the whole document to a PDF (⌘⌥E)",
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.export(cx))),
                    )
                    .children(self.tour_mark("export")),
            );
        TitleBar::new()
            .h(px(TITLE_BAR_H))
            // the row draws its own padding, on the window's backdrop
            .pl_0()
            .border_b_0()
            .bg(transparent_black())
            .child(
                // the bar's empty part moves the window: AppKit's drag starts from the press
                // itself (the title bar's own start-on-move did not drag here), and a
                // double-click zooms as in any Mac title bar; tabs and tools keep their presses
                div()
                    .id("title-drag")
                    .debug_selector(|| "title-drag".into())
                    .flex()
                    .flex_1()
                    // many tabs scroll: they do not push the tools out of the window
                    .min_w_0()
                    .h_full()
                    // full screen, the kit's bar pads its left: the row still starts at the edge
                    .when(window.is_fullscreen(), |d| d.ml(px(-12.0)))
                    .on_mouse_down(MouseButton::Left, |ev, window, cx| {
                        cx.stop_propagation();
                        if ev.click_count == 2 {
                            window.titlebar_double_click();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .child(title)
                    .child(self.render_tabs(window, cx))
                    // past the tabs, room to grab the window however many are open
                    .child(div().flex_none().w(px(40.0)))
                    .child(tools),
            )
    }

    /// The open files, each a pill; the one shown is on a raised one, which glides from tab to
    /// tab. Too many scroll sideways; a tab dragged takes another's place.
    fn render_tabs(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use beui::interaction::bounds_tracker;
        use beui::motion::{SPRING_GLIDE, Transition, animated, reduced_motion};
        let theme = cx.theme().clone();
        let row = bounds_tracker("file-tabs-row", window, cx);
        let places: Vec<_> = self
            .tabs
            .iter()
            .map(|d| bounds_tracker(("file-tab-place", d.entity_id()), window, cx))
            .collect();
        // where the shown tab is in the row, known once both have been drawn
        let place = |ix: usize, cx: &App| {
            let (tab, row) = (places.get(ix)?.get(cx)?, row.get(cx)?);
            Some((
                f32::from(tab.left() - row.left()),
                f32::from(tab.size.width),
            ))
        };
        let pill = place(self.active, cx).map(|(left, width)| {
            let glide = if reduced_motion(cx) {
                Transition::NONE
            } else {
                SPRING_GLIDE
            };
            let left = animated("file-tabs-left", left, glide, window, cx);
            let width = animated("file-tabs-width", width, glide, window, cx);
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(left))
                .w(px(width))
                .rounded_full()
                .bg(theme.background)
                .border_1()
                .border_color(theme.border)
                .shadow_xs()
        });
        let no_pill = pill.is_none();
        let count = self.tabs.len();
        let tabs = self
            .tabs
            .iter()
            .zip(&places)
            .enumerate()
            .map(|(ix, (d, place))| {
                let id = d.entity_id();
                let d = d.read(cx);
                let active = ix == self.active;
                let name: SharedString = d.name().to_string().into();
                // an unsaved file shows a dot before its name
                let lead = if d.dirty {
                    div()
                        .mx(px(3.0))
                        .size(px(6.0))
                        .rounded_full()
                        .bg(theme.foreground)
                        .into_any_element()
                } else {
                    Icon::default()
                        .path(if d.tex {
                            "icons/file-text.svg"
                        } else {
                            "icons/file.svg"
                        })
                        .size(px(12.0))
                        .into_any_element()
                };
                let close = Button::new(("close", ix))
                    .icon(
                        Icon::default()
                            .path("icons/x.svg")
                            .text_color(theme.muted_foreground),
                    )
                    .ghost()
                    .height(18.0)
                    .aside()
                    .tip("Close Tab (⌘W)")
                    .debug_selector(move || format!("tab-close-{ix}"))
                    .on_click(cx.listener(move |this, _, window, cx| this.close(ix, window, cx)));
                let tab = div()
                    .id(("file-tab", id))
                    .debug_selector(move || format!("tab-{ix}"))
                    .role(Role::Tab)
                    .aria_selected(active)
                    .aria_position_in_set(ix + 1)
                    .aria_size_of_set(count)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1p5()
                    .h_full()
                    .max_w(px(200.0))
                    .pl(px(10.0))
                    .pr(px(5.0))
                    .rounded_full()
                    .text_color(if active {
                        theme.foreground
                    } else {
                        theme.muted_foreground
                    })
                    .when(active && no_pill, |d| d.bg(theme.background))
                    .when(!active, |d| {
                        d.hover(|d| d.bg(theme.list_hover).text_color(theme.foreground))
                    })
                    // a press on a tab is the tab's: it neither moves nor zooms the window
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.with_doc(cx, |d, cx| d.leave(window, cx));
                        if this.active != ix {
                            this.remember(cx);
                        }
                        this.activate(ix, cx)
                    }))
                    .on_drag(
                        DraggedTab {
                            doc: id,
                            name: name.clone(),
                        },
                        |tab, _, _, cx| {
                            let (doc, name) = (tab.doc, tab.name.clone());
                            cx.new(|_| DraggedTab { doc, name })
                        },
                    )
                    .on_drag_move(cx.listener(
                        move |this, ev: &DragMoveEvent<DraggedTab>, _, cx| {
                            let from = ev.drag(cx).doc;
                            this.drag_tab(from, ix, ev.event.position, ev.bounds, cx);
                        },
                    ))
                    .child(place.probe())
                    .child(lead)
                    .child(div().min_w_0().truncate().child(name.clone()))
                    .child(close);
                tab::pressable(("file-tab", id), name, tab)
            });
        let tabs: Vec<_> = tabs.collect();
        div()
            .id("file-tabs")
            .role(Role::TabList)
            .aria_label("Open files")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .overflow_x_scroll()
            .track_scroll(&self.fit.tabs_scroll)
            .reveals_in(&self.fit.tabs_scroll)
            .tools("files", 1)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .gap_0p5()
                    .h(px(28.0))
                    .text_xs()
                    .child(row.probe())
                    .children(pill)
                    .children(tabs),
            )
    }

    /// The tab of `doc` held over tab `ix`: past its middle, it takes its place.
    fn drag_tab(
        &mut self,
        doc: EntityId,
        ix: usize,
        at: Point<Pixels>,
        over: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(from) = self.tabs.iter().position(|d| d.entity_id() == doc) else {
            return;
        };
        let past = if from < ix {
            at.x > over.center().x
        } else {
            at.x < over.center().x
        };
        if from == ix || !over.contains(&at) || !past {
            return;
        }
        let shown = self.doc().map(|d| d.entity_id());
        let tab = self.tabs.remove(from);
        self.tabs.insert(ix, tab);
        if let Some(active) = self.tabs.iter().position(|d| Some(d.entity_id()) == shown) {
            self.active = active;
        }
        cx.notify();
    }

    /// Visual (the typeset pages, edited in place) or Source (the file in a code editor).
    pub(super) fn render_mode_switch(
        &self,
        source: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let option = |id: &'static str, label: &'static str, icon: &'static str| {
            Tab::new(id, label)
                .icon(move || Icon::default().path(icon).size(px(12.0)))
                .px_2p5()
                .py(px(3.0))
                .text_xs()
                .line_height(rems(1.0))
        };
        let switch = Tabs::new("mode-switch")
            .variant(TabsVariant::Segment)
            .aria_label("View")
            .value(if source { "mode-source" } else { "mode-visual" })
            .tab(option("mode-visual", "Visual", "icons/eye.svg"))
            .tab(option("mode-source", "Source", "icons/code.svg"))
            .on_change(cx.listener(|this, to: &SharedString, window, cx| {
                let source = to.as_ref() == "mode-source";
                this.with_doc(cx, |d, cx| {
                    if d.source_mode != source {
                        d.set_source_mode(source, window, cx)
                    }
                })
            }));
        tooltip(
            "mode-switch-tip",
            crate::ui::keys_in("Edit on the typeset pages, or the LaTeX file (⌘⇧E)"),
            // (its track has the backdrop's colour: a border shows it)
            controls::keep_focus(div())
                .debug_selector(|| "mode-switch".into())
                .rounded_full()
                .border_1()
                .border_color(cx.theme().border)
                .child(tab::seen("mode-switch", switch)),
        )
    }

    pub(super) fn render_zoom(&self, zoom: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        let set = move |f: fn(&mut Doc, f32, &mut Window, &mut Context<Doc>), z: f32| {
            let weak = weak.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = weak.update(cx, |this, cx| {
                    this.with_doc(cx, |d, cx| f(d, z, window, cx))
                });
            }
        };
        div()
            .flex()
            .items_center()
            .gap_0p5()
            .px_2()
            .child(
                Button::new("zoom-out")
                    .debug_selector(|| "zoom-out".into())
                    .icon(Icon::default().path("icons/zoom-out.svg"))
                    .ghost()
                    .xsmall()
                    .tip("Zoom Out (⌘-)")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.with_doc(cx, |d, cx| d.zoom_step(-1, window, cx))
                    })),
            )
            .child(
                menu(
                    Button::new("zoom")
                        .debug_selector(|| "zoom".into())
                        .label(format!("{}%", (zoom * 100.0).round()))
                        .accessibility_label("Zoom")
                        .ghost()
                        .xsmall()
                        .caret(),
                    move |_, _| {
                        // the page as wide as the column, whatever the window
                        let fit = MenuItem::new("fit").label("Fit Width").on_select(set(
                            |d, _, window, cx| {
                                d.fit_width(window, cx);
                            },
                            0.0,
                        ));
                        let zooms = ZOOMS.into_iter().map(|z| {
                            let set = set(|d, z, window, cx| d.set_zoom(z, None, window, cx), z);
                            let name = format!("{}%", (z * 100.0).round());
                            MenuCheckboxItem::new(name.clone(), (z - zoom).abs() < 0.001)
                                .label(name)
                                .close_on_select(true)
                                .on_change(move |_, window, cx| set(window, cx))
                                .into()
                        });
                        [fit.into(), MenuSeparator::new().into()]
                            .into_iter()
                            .chain(zooms)
                            .collect()
                    },
                )
                .above()
                .at_end(),
            )
            .child(
                Button::new("zoom-in")
                    .debug_selector(|| "zoom-in".into())
                    .icon(Icon::default().path("icons/zoom-in.svg"))
                    .ghost()
                    .xsmall()
                    .tip("Zoom In (⌘=)")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.with_doc(cx, |d, cx| d.zoom_step(1, window, cx))
                    })),
            )
    }

    pub(super) fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let zoom = self
            .doc()
            .map(|d| d.read(cx))
            .filter(|d| d.view.is_some() || d.tex)
            .map(|d| d.zoom);
        let mut export = None;
        let (status, pages) = match self.doc() {
            Some(d) => {
                let d = d.read(cx);
                // an export under way: its bar, and how far it is in words
                let progress = d.export_progress();
                let status = if let Some((part, words)) = progress {
                    export = Some(part);
                    words
                } else if !self.status.is_empty() {
                    self.status.clone()
                } else if d.status.is_empty() && d.compiling {
                    "Compiling… (this part is not live: the page updates after the full LaTeX run)"
                        .to_string()
                } else {
                    d.status.clone()
                };
                let (page, total) = d.status_position();
                let words = |n: usize| match n {
                    1 => "1 word".to_string(),
                    n => format!("{n} words"),
                };
                (
                    status,
                    (total > 0).then(|| match d.words {
                        (0, _) => format!("Page {page} of {total}"),
                        (n, of) => format!("Page {page} of {total} · {}{of}", words(n)),
                    }),
                )
            }
            None => (self.status.clone(), None),
        };
        let status = crate::ui::keys_in(&status);
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(STATUS_BAR_H))
            .pl(px(6.0))
            .pr(px(CARD_GAP))
            .gap_2()
            .text_xs()
            .debug_selector(|| "status-bar".into())
            .tools("status", 1)
            .text_color(theme.muted_foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(
                        div()
                            .relative()
                            .flex()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .relative()
                                    .child(
                                        Button::new("toggle-sidebar")
                                            .debug_selector(|| "toggle-sidebar".into())
                                            .icon(Icon::default().path("icons/panel-left.svg"))
                                            .ghost()
                                            .xsmall()
                                            .selected(self.fit.left)
                                            .tip("Show or Hide Project Panel (⌘\\)")
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.toggle_left(cx)),
                                            ),
                                    )
                                    .children(self.tour_mark("panel-toggle")),
                            )
                            .children(pages.map(|p| {
                                tooltip(
                                    "go-to-page",
                                    crate::ui::keys_in("Go to Page (⌥⌘G)"),
                                    tab::pressable(
                                        "go-to-page",
                                        "Go to Page",
                                        div()
                                            .id("go-to-page")
                                            .role(Role::Button)
                                            .min_w_0()
                                            .truncate()
                                            .cursor_pointer()
                                            .hover(|d| d.text_color(theme.foreground))
                                            .on_click(
                                                cx.listener(|this, _, w, cx| this.go_page(w, cx)),
                                            )
                                            .child(p),
                                    ),
                                )
                            })),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .child(self.problems_button(cx))
                            .children(self.tour_mark("problems")),
                    )
                    .children(self.text_elsewhere(cx))
                    .children(export.map(|part| {
                        div().flex_none().map(|d| match part {
                            Some(part) => d.w(px(96.0)).child(progress(
                                "export-progress",
                                part,
                                "PDF exported",
                            )),
                            None => d.child(
                                beui::loader::Loader::new("export-progress")
                                    .size(px(14.0))
                                    .aria_label("Exporting the PDF"),
                            ),
                        })
                    }))
                    // a long message (a LaTeX error) cut short, whole in its tooltip
                    .child({
                        let text = if status.is_empty() {
                            "Ready".to_string()
                        } else {
                            status
                        };
                        let shown = div().id("status").min_w_0().truncate().child(text.clone());
                        tooltip("status", text, shown)
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .gap_2()
                    .pr_1()
                    // the pages' zoom (a PDF's or a picture's too), not the source editor's
                    .children(zoom.map(|z| self.render_zoom(z, cx)))
                    .child(
                        Button::new("toggle-terminal")
                            .debug_selector(|| "toggle-terminal".into())
                            .icon(Icon::default().path("icons/terminal.svg"))
                            .ghost()
                            .xsmall()
                            .selected(self.terminal_open)
                            .tip("Show or Hide the Terminal (⌃`)")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.toggle_terminal(window, cx)),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                Button::new("toggle-logs")
                                    .debug_selector(|| "toggle-logs".into())
                                    .icon(Icon::default().path("icons/logs.svg"))
                                    .ghost()
                                    .xsmall()
                                    .selected(self.bottom == Some(Bottom::Logs))
                                    .tip("Show or Hide the rtex Log")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_bottom(Bottom::Logs, cx)
                                    })),
                            )
                            .children(self.tour_mark("logs")),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                Button::new("settings")
                                    .debug_selector(|| "settings".into())
                                    .icon(Icon::default().path("icons/settings.svg"))
                                    .ghost()
                                    .xsmall()
                                    .tip("Settings (⌘,)")
                                    .on_click(|_, _, cx| open_settings(cx)),
                            )
                            .children(self.tour_mark("settings")),
                    )
                    .child({
                        let visual = self.visual(cx);
                        Button::new("toggle-inspector")
                            .debug_selector(|| "toggle-inspector".into())
                            .icon(Icon::default().path("icons/panel-right.svg"))
                            .ghost()
                            .xsmall()
                            .disabled(!visual)
                            .selected(visual && self.fit.right)
                            .tip(if visual {
                                "Show or Hide Sidebar (⌥⌘\\)"
                            } else {
                                "Sidebar is available in Visual mode"
                            })
                            .on_click(cx.listener(|this, _, w, cx| this.toggle_right(w, cx)))
                    }),
            )
    }

    /// For a main file that only \input's others: they are named, each a link that opens it,
    /// since its own pages have nothing to edit.
    fn text_elsewhere(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let files = self.doc()?.read(cx).text_elsewhere();
        (!files.is_empty()).then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .child("To edit, open")
                .children(files.into_iter().enumerate().map(|(i, f)| {
                    Button::new(("text-elsewhere", i))
                        .label(f.clone())
                        .link()
                        .xsmall()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.remember(cx);
                            this.open(f.clone(), window, cx)
                        }))
                }))
        })
    }

    /// A notice over the pages when the open file changed on disk while it has unsaved edits
    /// here: the user keeps their version or takes the file's.
    pub(super) fn render_conflict(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let doc = self.doc()?.clone();
        let msg = doc.read(cx).conflict_summary()?;
        let theme = cx.theme().clone();
        let (mine, disk) = (doc.clone(), doc);
        Some(
            tab::region("conflict")
                .absolute()
                .top_2()
                .left_0()
                .right_0()
                .px_2()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("disk-conflict")
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .max_w(px(760.0))
                        .rounded(px(18.0))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.background)
                        .shadow_lg()
                        .child(
                            Icon::default()
                                .path("icons/triangle-alert.svg")
                                .text_color(theme.warning),
                        )
                        .child(
                            div().flex_1().min_w_0().text_sm().child(format!(
                                "{msg} Keep your version, or load the one on disk (undo brings yours back)."
                            )),
                        )
                        .child(
                            Button::new("conflict-mine")
                                .label("Keep mine")
                                .outline()
                                .small()
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    mine.update(cx, |d, cx| d.resolve_conflict(true, window, cx))
                                })),
                        )
                        .child(
                            Button::new("conflict-disk")
                                .label("Load from disk")
                                .primary()
                                .small()
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    disk.update(cx, |d, cx| d.resolve_conflict(false, window, cx))
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    pub(super) fn close_terminal(&mut self, w: &mut Window, c: &mut Context<Self>) {
        self.terminal_open = false;
        self.take_keys(w, c);
        c.notify();
    }
    pub(super) fn toggle_terminal(&mut self, w: &mut Window, c: &mut Context<Self>) {
        if self.terminal_open {
            self.close_terminal(w, c);
            return;
        }
        self.focus_mode = false;
        let t = self.terminal.get_or_insert_with(|| {
            c.new(|c| crate::ui::terminal::Terminal::new(self.root.clone(), w, c))
        });
        w.focus(&t.read(c).focus.clone(), c);
        self.terminal_open = true;
        c.notify();
    }

    pub(super) fn render_terminal(&self, c: &mut Context<Self>) -> AnyElement {
        let theme = c.theme().clone();
        let title = self
            .terminal
            .as_ref()
            .and_then(|t| t.read(c).title().map(str::to_owned))
            .unwrap_or_else(|| "Terminal".into());
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .h_9()
                    .items_center()
                    .px_3()
                    .gap_1p5()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        Icon::default()
                            .path("icons/terminal.svg")
                            .size(px(14.))
                            .text_color(theme.muted_foreground),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .child(
                        Button::new("restart-terminal")
                            .ghost()
                            .xsmall()
                            .icon(Icon::default().path("icons/refresh-cw.svg"))
                            .tip("Restart Terminal")
                            .on_click(c.listener(|s, _, w, c| {
                                if let Some(t) = &s.terminal {
                                    t.update(c, |t, c| t.restart(w, c));
                                }
                            })),
                    )
                    .child(
                        Button::new("close-terminal")
                            .ghost()
                            .xsmall()
                            .icon(Icon::default().path("icons/x.svg"))
                            .aside()
                            .tip("Hide Terminal (⌃`)")
                            .on_click(c.listener(|s, _, w, c| s.close_terminal(w, c))),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .children(self.terminal.clone()),
            )
            .into_any_element()
    }

    /// The problems or the log under the pages, or neither: a second click closes it.
    fn toggle_bottom(&mut self, b: Bottom, cx: &mut Context<Self>) {
        self.bottom = (self.bottom != Some(b)).then_some(b);
        cx.notify();
    }

    /// The count of the open file's errors and warnings, in red while there are errors; a click
    /// lists them under the pages.
    fn problems_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let problems = self
            .doc()
            .map(|d| d.read(cx).problems.clone())
            .unwrap_or_default();
        let errors = problems.iter().filter(|p| p.severity == "error").count();
        let warnings = problems.len() - errors;
        let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
        let (icon, color) = if errors > 0 {
            ("icons/circle-x.svg", theme.danger)
        } else if warnings > 0 {
            ("icons/triangle-alert.svg", theme.warning)
        } else {
            ("icons/circle-check.svg", theme.muted_foreground)
        };
        Button::new("toggle-problems")
            .debug_selector(|| "toggle-problems".into())
            .icon(Icon::default().path(icon).text_color(color))
            .label(problems.len().to_string())
            .ghost()
            .xsmall()
            .selected(self.bottom == Some(Bottom::Problems))
            .tip(format!(
                "Problems: {}, {}",
                plural(errors, "error"),
                plural(warnings, "warning")
            ))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_bottom(Bottom::Problems, cx)))
    }

    /// Brings the line of a problem into view, in the file it is in.
    pub(super) fn show_problem(
        &mut self,
        p: &crate::engine::Diagnostic,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        let Some((path, line)) = doc.read(cx).problem_place(p) else {
            let file = p.file.clone().unwrap_or_default();
            self.status = format!("{file} is not a file of this project");
            return cx.notify();
        };
        self.remember(cx);
        if doc.read(cx).path == path {
            return doc.update(cx, |d, cx| d.jump_to(d.line_start(line), cx));
        }
        self.open(path.clone(), window, cx);
        // (a file that does not open says why)
        if let Some(doc) = self.doc().filter(|d| d.read(cx).path == path).cloned() {
            doc.update(cx, |d, cx| d.visit_offset(d.line_start(line), window, cx));
        }
    }

    /// The open file's errors and warnings from its last full run; a click on one goes to it.
    pub(super) fn render_problems(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let problems = self.doc().map_or(vec![], |d| d.read(cx).problems.clone());
        let rows = problems.into_iter().enumerate().map(|(i, p)| {
            // (not in a class or a package of TeX's own)
            let ours = p.file.as_ref().is_none_or(|f| {
                let f = Path::new(f);
                f.is_relative() || f.starts_with(&self.root)
            });
            let shown = p.clone();
            let (icon, color) = if p.severity == "error" {
                ("icons/circle-x.svg", theme.danger)
            } else {
                ("icons/triangle-alert.svg", theme.warning)
            };
            let place = match (&p.file, p.line) {
                (Some(f), Some(l)) => format!("{}:{l}", f.trim_start_matches("./")),
                (None, Some(l)) => format!("line {l}"),
                (Some(f), None) => f.trim_start_matches("./").to_string(),
                (None, None) => String::new(),
            };
            let name = format!("{}, {place}", p.message);
            let goes = ours && p.line.is_some();
            let row = div()
                .id(("problem", i))
                .debug_selector(move || format!("problem-{i}"))
                .flex()
                .items_start()
                .gap_2()
                .px_2()
                .py_1()
                .rounded_lg()
                .when(goes, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(theme.list_hover))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.show_problem(&shown, window, cx)
                        }))
                })
                .child(
                    Icon::default()
                        .path(icon)
                        .text_color(color)
                        .xsmall()
                        .mt(px(2.0)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(div().text_color(theme.foreground).child(p.message))
                                .child(div().text_color(theme.muted_foreground).child(place)),
                        )
                        .children(p.context.filter(|c| !c.is_empty()).map(|c| {
                            div()
                                .font_family(crate::ui::editor::MONO)
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .child(c)
                        })),
                );
            match goes {
                true => {
                    tab::pressable(("problem", i), name, row.role(Role::Button)).into_any_element()
                }
                false => row.into_any_element(),
            }
        });
        let rows: Vec<_> = rows.collect();
        let count = rows.len();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .h_8()
                    .items_center()
                    .px_3()
                    .gap_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if count == 0 {
                        "Problems".to_string()
                    } else {
                        format!("Problems ({count})")
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new("close-problems")
                            .debug_selector(|| "close-problems".into())
                            .ghost()
                            .xsmall()
                            .icon(Icon::default().path("icons/x.svg"))
                            .aside()
                            .tip("Close Problems")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.bottom = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("problems")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.problems_scroll)
                            .reveals_in(&self.problems_scroll)
                            .tools("problems", 1)
                            .p_1()
                            .text_xs()
                            .when(rows.is_empty(), |d| {
                                d.px_3()
                                    .py_2()
                                    .text_color(theme.muted_foreground)
                                    .child("No problems in the last LaTeX run")
                            })
                            .children(rows),
                    )
                    .child(Scrollbar::new(&self.problems_scroll).axis(ScrollbarAxis::Vertical)),
            )
    }

    /// The open file's rtex log (its events and stderr), kept scrolled to its end as lines come in.
    pub(super) fn render_logs(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let log = self
            .doc()
            .map(|d| d.read(cx).log.clone())
            .unwrap_or_default();
        if log.len() != self.log_seen {
            self.log_seen = log.len();
            self.log_scroll.scroll_to_bottom();
        }
        let log_copy = log.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .h_8()
                    .items_center()
                    .px_3()
                    .gap_1p5()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("rtex Log")
                    .child(div().flex_1())
                    .child(
                        Button::new("copy-rtex-log")
                            .ghost()
                            .xsmall()
                            .disabled(log_copy.is_empty())
                            .icon(Icon::default().path("icons/copy.svg"))
                            .tip("Copy Log")
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(log_copy.clone()));
                            }),
                    )
                    .child(
                        Button::new("close-logs")
                            .ghost()
                            .xsmall()
                            .icon(Icon::default().path("icons/x.svg"))
                            .aside()
                            .tip("Close rtex Log")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.bottom = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("rtex-log")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.log_scroll)
                            .px_3()
                            .py_2()
                            .font_family(crate::ui::editor::MONO)
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(if log.is_empty() {
                                "rtex has written nothing yet".to_string()
                            } else {
                                log
                            }),
                    )
                    .child(Scrollbar::new(&self.log_scroll).axis(ScrollbarAxis::Vertical)),
            )
    }
}

/// What the panel under the pages shows.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Bottom {
    Problems,
    Logs,
}

#[cfg(test)]
mod e2e {
    #[gpui_kit::test]
    #[ignore]
    fn terminal_panel_keeps_the_shell(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::{project, untouched};
        let tex = "\\documentclass{article}\n\\begin{document}\nFirst.\n\\end{document}";
        let root = project("terminal-panel", &[("main.tex", tex.as_bytes())]);
        let (ws, cx) = untouched(&root, Some("main.tex"), cx);
        ws.update_in(cx, |s, w, c| {
            s.toggle_terminal(w, c);
            let shell = s.terminal.clone();
            assert!(s.terminal_open && s.bottom.is_none());
            s.toggle_terminal(w, c);
            assert!(!s.terminal_open);
            s.toggle_terminal(w, c);
            assert!(s.terminal == shell);
            s.close_terminal(w, c);
            assert!(!s.terminal_open);
        });
        let _ = std::fs::remove_dir_all(root);
    }

    use super::super::Workspace;
    use super::TRAFFIC_LIGHTS;
    use crate::engine;
    use crate::ui::settings::AppSettings;
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, Window, px, size};
    use std::time::{Duration, Instant};

    /// More tabs than a small window holds scroll: they do not push the tools out of it.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn many_tabs_leave_the_tools_in_the_window(cx: &mut TestAppContext) {
        use super::super::search::tests::{project, untouched};
        let files = ["one.txt", "two.txt", "three.txt", "four.txt", "five.txt"];
        let dir = project("many-tabs", &files.map(|f| (f, b"words" as &[u8])));
        let (ws, cx) = untouched(&dir, None, cx);
        cx.simulate_resize(size(px(720.0), px(480.0)));
        for file in files {
            ws.update_in(cx, |ws, window, cx| ws.open(file.into(), window, cx));
        }
        for _ in 0..3 {
            cx.run_until_parked();
        }
        let tools = cx.debug_bounds("title-tools").unwrap();
        assert!(tools.right() <= px(720.0), "{tools:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// One row on top: the open files' tabs in the title bar, the first where the document's
    /// card starts (or past the traffic lights with the panel hidden), Export after the view
    /// switch; a click on a tab closes the source box of the file it leaves.
    /// `cargo test --release tabs_sit_in_the_title_bar -- --ignored --nocapture` (opens a
    /// document with rtex).
    #[gpui_kit::test]
    #[ignore]
    fn tabs_sit_in_the_title_bar(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-title-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let tex = "\\documentclass{article}\n\\begin{document}\nSome text.\n\\end{document}\n";
        std::fs::write(dir.join("main.tex"), tex).unwrap();
        std::fs::write(dir.join("notes.txt"), "notes").unwrap();
        cx.executor().allow_parking();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        engine::configure("", "/Library/TeX/texbin");
        let (ws, cx) = cx.add_window_view(|window: &mut Window, cx| {
            Workspace::new(dir.clone(), Some("main.tex".into()), window, cx)
        });
        cx.simulate_resize(size(px(1460.0), px(900.0)));
        let frames = |cx: &mut VisualTestContext| {
            // the title measures the project panel on one frame and spans it on the next
            for _ in 0..3 {
                cx.run_until_parked();
            }
        };
        frames(cx);
        let at = |cx: &mut VisualTestContext, name: &'static str| {
            cx.debug_bounds(name)
                .unwrap_or_else(|| panic!("{name} not drawn"))
        };
        let bar = at(cx, "title-drag");
        let switch = at(cx, "mode-switch");
        for name in ["tab-0", "mode-switch", "export"] {
            let b = at(cx, name);
            assert!(
                b.top() >= bar.top() && b.bottom() <= bar.bottom(),
                "{name} {b:?} in the title bar {bar:?}"
            );
        }
        assert!(at(cx, "export").left() >= switch.right());
        let (main, card) = (at(cx, "tab-0"), at(cx, "card"));
        assert!(
            (main.left() - card.left()).abs() < px(1.0),
            "the first tab {main:?} over the card {card:?}"
        );

        // typeset, a source box open on the pages; a click on the other tab closes it
        let doc = cx.read(|cx| ws.read(cx).tabs[0].clone());
        let until = Instant::now() + Duration::from_secs(60);
        while cx.read(|cx| doc.read(cx).page_position().1 == 0) {
            assert!(Instant::now() < until, "timed out waiting for the pages");
            std::thread::sleep(Duration::from_millis(20));
            cx.run_until_parked();
        }
        ws.update_in(cx, |ws, window, cx| ws.open("notes.txt".into(), window, cx));
        ws.update(cx, |ws, cx| ws.activate(0, cx));
        frames(cx);
        doc.update_in(cx, |d, window, cx| {
            let at = d.source.find("Some text").unwrap();
            d.edit_at(at, window, cx)
        });
        frames(cx);
        assert!(cx.read(|cx| doc.read(cx).box_open()), "the box open");
        let notes = at(cx, "tab-1").center();
        cx.simulate_mouse_move(notes, None, Modifiers::default());
        cx.simulate_click(notes, Modifiers::default());
        frames(cx);
        assert_eq!(cx.read(|cx| ws.read(cx).active), 1, "the clicked tab shown");
        assert!(!cx.read(|cx| doc.read(cx).box_open()), "the box closed");

        // the project panel hidden: no name, the tabs from the traffic lights on
        ws.update(cx, |ws, cx| ws.toggle_left(cx));
        frames(cx);
        assert!(at(cx, "tab-0").left() >= px(TRAFFIC_LIGHTS));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// it finds elements by `debug_selector`, which gpui records in debug builds only
#[cfg(all(test, debug_assertions))]
mod tests {
    use super::super::search::tests::{project, untouched};
    use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};

    /// A tab dragged past the middle of another takes its place, and the file shown stays.
    #[gpui_kit::test]
    fn a_dragged_tab_takes_another_place(cx: &mut TestAppContext) {
        let files: [(&str, &[u8]); 3] = [("a.txt", b"a"), ("b.txt", b"b"), ("c.txt", b"c")];
        let dir = project("drag-tabs", &files);
        let (ws, cx) = untouched(&dir, Some("a.txt"), cx);
        for name in ["b.txt", "c.txt"] {
            ws.update_in(cx, |ws, window, cx| ws.open(name.into(), window, cx));
        }
        cx.run_until_parked();
        let names = |cx: &mut VisualTestContext| {
            cx.read(|cx| {
                let ws = ws.read(cx);
                let names: Vec<_> = ws.tabs.iter().map(|d| d.read(cx).path.clone()).collect();
                (names.join(" "), ws.active)
            })
        };
        assert_eq!(names(cx), ("a.txt b.txt c.txt".to_string(), 2));
        let first = cx.debug_bounds("tab-0").unwrap().center();
        let last = cx.debug_bounds("tab-2").unwrap();
        cx.simulate_mouse_move(first, None, Modifiers::default());
        cx.simulate_mouse_down(first, MouseButton::Left, Modifiers::default());
        for to in [
            first + point(px(20.0), px(0.0)),
            last.center() + point(px(8.0), px(0.0)),
        ] {
            cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        }
        cx.simulate_mouse_up(last.center(), MouseButton::Left, Modifiers::default());
        assert_eq!(names(cx), ("b.txt c.txt a.txt".to_string(), 1));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
