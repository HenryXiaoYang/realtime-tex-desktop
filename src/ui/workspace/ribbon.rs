// The ribbon under the file tabs, as in Word: the Home tab's groups (clipboard, font, paragraph,
// styles) acting on the selection or the caret of a .tex file in Visual mode, its buttons lit by
// what the text at the caret is set in; the Insert tab is in insert_tab.rs. A double-click on a
// tab folds the ribbon to its tab row.
use super::*;
use crate::document::format::{Align, Font, SIZES, Size, Style};
use crate::ui::editor::{FormatOp, RibbonState};
use crate::ui::{Tip, font_names};
use gpui_kit::component::input::{Copy, Cut, Paste};

/// The ribbon's tabs.
#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum RibbonTab {
    #[default]
    Home,
    Insert,
    Layout,
    References,
    Contextual,
    Review,
    View,
}

/// Faces that show what Serif, Sans and Mono look like (the system's, always there).
const SERIF_FACE: &str = "Times New Roman";
const SANS_FACE: &str = "Helvetica Neue";
const MONO_FACE: &str = "Menlo";

/// How big a named size shows in its menu (pixels, roughly LaTeX's at 10 pt).
fn size_px(s: &str) -> f32 {
    match s {
        "tiny" => 9.0,
        "scriptsize" => 10.0,
        "footnotesize" => 11.0,
        "small" => 12.0,
        "normalsize" => 13.0,
        "large" => 15.0,
        "Large" => 17.0,
        "LARGE" => 20.0,
        "huge" => 23.0,
        _ => 26.0,
    }
}

/// Point sizes offered beside the named ones.
const POINTS: &[f32] = &[
    8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 36.0,
];

/// How a named size reads in the menu.
fn size_label(s: &str) -> &'static str {
    match s {
        "tiny" => "Tiny",
        "scriptsize" => "Script",
        "footnotesize" => "Footnote",
        "small" => "Small",
        "normalsize" => "Normal",
        "large" => "Large",
        "Large" => "Larger",
        "LARGE" => "Largest",
        "huge" => "Huge",
        _ => "Hugest",
    }
}

impl Workspace {
    /// Apply a formatting operation to the open document.
    pub(super) fn format(&self, op: FormatOp, window: &mut Window, cx: &mut Context<Self>) {
        self.with_doc(cx, |d, cx| d.format(op, window, cx));
    }

    /// Keep file review available in source mode, including during merge conflicts.
    pub(super) fn render_ribbon(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use RibbonTab::*;
        if self.focus_mode {
            return Some(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Focus mode · Esc to exit"),
                    )
                    .child(
                        Button::new("exit-focus")
                            .small()
                            .ghost()
                            .label("Exit Focus")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focus_mode = false;
                                cx.notify()
                            })),
                    )
                    .into_any_element(),
            );
        }
        let doc = self.doc()?.read(cx);
        let available: &[_] = if self.visual(cx) {
            &[
                ("Home", Home),
                ("Insert", Insert),
                ("Layout", Layout),
                ("References", References),
                ("Review", Review),
                ("View", View),
            ]
        } else if doc.path.to_lowercase().ends_with(".bib") {
            &[
                ("References", References),
                ("Review", Review),
                ("View", View),
            ]
        } else if doc.has_text() {
            &[("Review", Review), ("View", View)]
        } else {
            &[("View", View)]
        };
        let mut available = available.to_vec();
        if self.visual(cx) {
            use crate::document::element::Kind;
            let name = if doc.tabular_range().is_some() {
                Some("Table")
            } else {
                match doc.element().kind {
                    Kind::Table => Some("Table"),
                    Kind::Figure | Kind::Image => Some("Picture"),
                    Kind::Equation => Some("Equation"),
                    _ => None,
                }
            };
            if let Some(name) = name {
                available.push((name, Contextual));
            }
        }
        let theme = cx.theme().clone();
        let collapsed = settings::AppSettings::get(cx).ribbon_collapsed;
        let tab_ix = available
            .iter()
            .position(|(_, tab)| *tab == self.ribbon_tab)
            .unwrap_or(0);
        let tab = available[tab_ix].1;
        // the whole width, so its hairline divides the tabs from the tools rather than stopping
        // after the last tab
        let mut bar = TabBar::new("ribbon-tabs")
            .underline()
            .small()
            .flex_1()
            .selected_index(tab_ix);
        for &(name, t) in &available {
            bar = bar.child(
                Tab::new()
                    .label(name)
                    .debug_selector(move || format!("ribbon-tab-{name}"))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        // a double-click folds it or opens it again; a click on a folded one
                        // (or another tab) opens it
                        let folded = settings::AppSettings::get(cx).ribbon_collapsed;
                        if ev.click_count() >= 2 || folded {
                            settings::AppSettings::set(cx, |s| s.ribbon_collapsed = !folded);
                        }
                        this.fit.ribbon_scroll.set_offset(point(px(0.), px(0.)));
                        this.ribbon_tab = t;
                        cx.notify();
                    })),
            );
        }
        let tabs = div()
            .id("ribbon-tabs-row")
            .debug_selector(|| "ribbon-tabs-row".into())
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            // room under the title bar's hairline
            .pt_1()
            .tooltip(|window, cx| {
                gpui_kit::component::tooltip::Tooltip::new("Double-click a tab to fold the ribbon")
                    .build(window, cx)
            })
            .child(bar);
        // folded, the tabs' own hairline is the ribbon's edge
        let ribbon = div()
            .flex()
            .flex_col()
            .when(!collapsed, |d| d.border_b_1())
            .border_color(theme.border)
            .bg(theme.title_bar)
            .child(tabs);
        if collapsed {
            return Some(ribbon.into_any_element());
        }
        let groups = match tab {
            // at full size: a narrow window scrolls the ribbon
            Home => {
                let state = doc.ribbon_state();
                vec![
                    self.clipboard_group(cx),
                    self.paint_tools(cx),
                    self.font_group(&state, cx),
                    self.paragraph_group(&state, cx),
                    self.styles_group(&state, cx),
                ]
            }
            Insert => self.insert_body(doc.can_format(), cx),
            Layout => self.layout_body(cx),
            References => self.references_body(cx),
            Contextual => self.context_body(doc, cx),
            Review => self.review_body(doc, cx),
            View => self.view_body(doc, cx),
        };
        let body = div()
            .id("ribbon-body")
            .debug_selector(|| "ribbon-body".into())
            .flex()
            .gap_3()
            .px_3()
            .when(tab == Insert && self.insert_compact(), |d| d.gap_1().px_1())
            .pt_2()
            .pb_2()
            .overflow_x_scroll()
            .track_scroll(&self.fit.ribbon_scroll)
            .children(groups);
        // the ribbon's width, and whether its buttons' names fit, for next frame
        // the tools on a card a step up from the bar they sit in: white on light, lifted gray
        // on dark
        let body = div()
            .relative()
            .m_2()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(if theme.mode.is_dark() {
                theme.muted
            } else {
                theme.background
            })
            .child(self.measure_ribbon())
            .child(body)
            .child(self.watch_labels(tab, self.visual(cx)));
        Some(ribbon.child(body).into_any_element())
    }

    /// Colour `spec` on the selection (or at the caret), and the colour button's from now on.
    pub(super) fn pick_color(&mut self, spec: String, window: &mut Window, cx: &mut Context<Self>) {
        self.last_color = spec.clone();
        self.format(FormatOp::Color(spec), window, cx);
    }

    /// A group of the ribbon: its tools, and its name under them; a rule after it.
    pub(super) fn group(name: &'static str, rows: Vec<AnyElement>, cx: &App) -> AnyElement {
        Self::group_ruled(name, rows, true, cx)
    }

    /// The tab's last group, with no rule after it.
    pub(super) fn last_group(name: &'static str, rows: Vec<AnyElement>, cx: &App) -> AnyElement {
        Self::group_ruled(name, rows, false, cx)
    }

    /// A group at least as wide as its tools (a narrow window scrolls the ribbon, it does not
    /// squeeze them); the room the ribbon has beyond, shared out among its groups, its tools
    /// in the middle of theirs.
    fn group_ruled(name: &'static str, rows: Vec<AnyElement>, rule: bool, cx: &App) -> AnyElement {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .flex_grow(1.0)
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .when(rule, |d| d.pr_2().border_r_1().border_color(theme.border))
            .children(rows)
            .child(
                // at the group's foot, so the names line up across the ribbon
                div()
                    .mt_auto()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .text_center()
                    .child(name),
            )
            .into_any_element()
    }

    /// A tool button: an icon, lit when `on`, with a tooltip.
    fn tool(
        &self,
        id: &'static str,
        icon: &'static str,
        tip: &'static str,
        (on, enabled): (bool, bool),
        op: FormatOp,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .icon(widgets::tool_icon(icon, enabled, cx))
            .ghost()
            .small()
            .selected(on)
            .disabled(!enabled)
            .tip(tip)
            .on_click(cx.listener(move |this, _, window, cx| this.format(op.clone(), window, cx)))
    }

    fn clipboard_group(&self, cx: &mut Context<Self>) -> AnyElement {
        let act = |id: &'static str, icon: &'static str, tip: &'static str, a: Box<dyn Action>| {
            Button::new(id)
                .icon(widgets::tool_icon(icon, true, cx))
                .ghost()
                .small()
                .tip(tip)
                .on_click(move |_, window, cx| window.dispatch_action(a.boxed_clone(), cx))
        };
        // paste, cut and copy above; undo and redo centred under them
        let top = div()
            .flex()
            .gap_0p5()
            .child(act(
                "rb-paste",
                "icons/clipboard-paste.svg",
                "Paste (⌘V)",
                Box::new(Paste),
            ))
            .child(act(
                "rb-cut",
                "icons/scissors.svg",
                "Cut (⌘X)",
                Box::new(Cut),
            ))
            .child(act(
                "rb-copy",
                "icons/copy.svg",
                "Copy (⌘C)",
                Box::new(Copy),
            ))
            .into_any_element();
        let bottom = div()
            .flex()
            .justify_center()
            .gap_0p5()
            .child(act(
                "rb-undo",
                "icons/undo.svg",
                "Undo (⌘Z)",
                Box::new(Undo),
            ))
            .child(act(
                "rb-redo",
                "icons/redo.svg",
                "Redo (⌘⇧Z)",
                Box::new(Redo),
            ))
            .into_any_element();
        Self::group("Clipboard", vec![top, bottom], cx)
    }

    fn font_group(&self, st: &RibbonState, cx: &mut Context<Self>) -> AnyElement {
        let en = st.enabled;
        let weak = cx.entity().downgrade();
        // the font at the caret, shown in itself
        let (family, face): (SharedString, &str) = if let Some(f) = &st.font {
            (f.clone().into(), f.as_str())
        } else if st.has("texttt") {
            ("Mono".into(), MONO_FACE)
        } else if st.has("textsf") {
            ("Sans".into(), SANS_FACE)
        } else {
            ("Serif".into(), SERIF_FACE)
        };
        let face: SharedString = face.to_string().into();
        let spoken_family = family.clone();
        let pick = {
            let weak = weak.clone();
            move |op: FormatOp| {
                let weak = weak.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    let _ = weak.update(cx, |this, cx| this.format(op.clone(), window, cx));
                }
            }
        };
        let font_menu = {
            let pick = pick.clone();
            let now = st.font.clone();
            Button::new("rb-font")
                .child(
                    div()
                        .w(px(104.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .font_family(face)
                        .child(family),
                )
                .outline()
                .small()
                .disabled(!en)
                .dropdown_caret(true)
                .tooltip("Font")
                .accessibility_label(format!("Font: {spoken_family}"))
                .dropdown_menu(move |mut menu, _, cx| {
                    // each name in its own face, as Word shows them
                    let face_item = |label: SharedString, face: SharedString| {
                        PopupMenuItem::element(move |_, _| {
                            div().font_family(face.clone()).child(label.clone())
                        })
                    };
                    menu = menu.label("Document fonts");
                    for (label, face, f) in [
                        ("Serif", SERIF_FACE, Font::Serif),
                        ("Sans", SANS_FACE, Font::Sans),
                        ("Mono", MONO_FACE, Font::Mono),
                    ] {
                        menu = menu.item(
                            face_item(label.into(), face.into()).on_click(pick(FormatOp::Font(f))),
                        );
                    }
                    menu = menu.separator().label("Installed fonts (LuaLaTeX)");
                    for n in font_names(cx).iter().cloned() {
                        let checked = now.as_deref() == Some(n.as_str());
                        menu = menu.item(
                            face_item(n.clone().into(), n.clone().into())
                                .checked(checked)
                                .on_click(pick(FormatOp::Font(Font::Named(n)))),
                        );
                    }
                    menu.scrollable(true).max_h(px(480.0)).min_w(px(240.0))
                })
        };
        let size_menu = {
            let pick = pick.clone();
            let now = st.size;
            Button::new("rb-size")
                .label(size_label(now))
                .outline()
                .small()
                .w(px(90.0))
                .disabled(!en)
                .dropdown_caret(true)
                .tooltip("Size")
                .accessibility_label(format!("Size: {}", size_label(now)))
                .dropdown_menu(move |mut menu, _, _| {
                    for s in SIZES {
                        let px_size = px(size_px(s));
                        menu = menu.item(
                            PopupMenuItem::element(move |_, _| {
                                div().text_size(px_size).child(size_label(s))
                            })
                            .checked(*s == now)
                            .on_click(pick(FormatOp::Size(Size::Named(s)))),
                        );
                    }
                    menu = menu.separator().label("Points");
                    for p in POINTS {
                        menu = menu.item(
                            PopupMenuItem::new(format!("{p} pt"))
                                .on_click(pick(FormatOp::Size(Size::Pt(*p)))),
                        );
                    }
                    menu.scrollable(true).max_h(px(420.0))
                })
        };
        let color_menu = {
            let (pick, put) = (weak.clone(), weak.clone());
            widgets::color_palette(
                st.color.clone(),
                &self.last_color,
                self.color_hex.clone(),
                Rc::new(move |spec, window, cx| {
                    let _ = pick.update(cx, |this, cx| this.pick_color(spec, window, cx));
                }),
                Rc::new(move |(), window, cx| {
                    let _ = put.update(cx, |this, cx| {
                        this.format(FormatOp::Color(this.last_color.clone()), window, cx)
                    });
                }),
                en,
                cx,
            )
        };
        let top = div()
            .flex()
            .gap_1()
            .child(font_menu)
            .child(size_menu)
            .child(self.tool(
                "rb-grow",
                "icons/a-arrow-up.svg",
                "Bigger (⌘⇧.)",
                (false, en),
                FormatOp::Grow(1),
                cx,
            ))
            .child(self.tool(
                "rb-shrink",
                "icons/a-arrow-down.svg",
                "Smaller (⌘⇧,)",
                (false, en),
                FormatOp::Grow(-1),
                cx,
            ))
            .into_any_element();
        let inline = |this: &Self, id, icon, tip, cmd: &'static str, cx: &mut Context<Self>| {
            this.tool(id, icon, tip, (st.has(cmd), en), FormatOp::Inline(cmd), cx)
        };
        let bottom = div()
            .flex()
            .gap_0p5()
            .child(
                div()
                    .relative()
                    .child(inline(
                        self,
                        "rb-bold",
                        "icons/bold.svg",
                        "Bold (⌘B)",
                        "textbf",
                        cx,
                    ))
                    .children(self.tour_mark("bold")),
            )
            .child(inline(
                self,
                "rb-italic",
                "icons/italic.svg",
                "Italic (⌘I)",
                "textit",
                cx,
            ))
            .child(inline(
                self,
                "rb-underline",
                "icons/underline.svg",
                "Underline (⌘U)",
                "underline",
                cx,
            ))
            .child(inline(
                self,
                "rb-strike",
                "icons/strikethrough.svg",
                "Strikethrough",
                "sout",
                cx,
            ))
            .child(inline(
                self,
                "rb-sub",
                "icons/subscript.svg",
                "Subscript",
                "textsubscript",
                cx,
            ))
            .child(inline(
                self,
                "rb-sup",
                "icons/superscript.svg",
                "Superscript",
                "textsuperscript",
                cx,
            ))
            .child(inline(
                self,
                "rb-caps",
                "icons/case-sensitive.svg",
                "Small caps",
                "textsc",
                cx,
            ))
            .child(color_menu)
            .into_any_element();
        Self::group("Font", vec![top, bottom], cx)
    }

    fn paragraph_group(&self, st: &RibbonState, cx: &mut Context<Self>) -> AnyElement {
        let en = st.enabled;
        let list = st.list.as_deref();
        let align = st.align;
        let top = div()
            .flex()
            .gap_0p5()
            .child(self.tool(
                "rb-bullets",
                "icons/list.svg",
                "Bullets",
                (list == Some("itemize"), en),
                FormatOp::List("itemize"),
                cx,
            ))
            .child(self.tool(
                "rb-numbers",
                "icons/list-ordered.svg",
                "Numbering",
                (list == Some("enumerate"), en),
                FormatOp::List("enumerate"),
                cx,
            ))
            .child(self.tool(
                "rb-outdent",
                "icons/list-indent-decrease.svg",
                "Decrease indent (⇧Tab)",
                (false, en && list.is_some()),
                FormatOp::Indent(false),
                cx,
            ))
            .child(self.tool(
                "rb-indent",
                "icons/list-indent-increase.svg",
                "Increase indent (Tab)",
                (false, en && list.is_some()),
                FormatOp::Indent(true),
                cx,
            ))
            .into_any_element();
        let bottom = div()
            .flex()
            .gap_0p5()
            .child(self.tool(
                "rb-left",
                "icons/text-align-start.svg",
                "Align left (⌘L)",
                (align == Some(Align::Left), en),
                FormatOp::Align(Align::Left),
                cx,
            ))
            .child(self.tool(
                "rb-center",
                "icons/text-align-center.svg",
                "Center (⌘E)",
                (align == Some(Align::Center), en),
                FormatOp::Align(Align::Center),
                cx,
            ))
            .child(self.tool(
                "rb-right",
                "icons/text-align-end.svg",
                "Align right (⌘R)",
                (align == Some(Align::Right), en),
                FormatOp::Align(Align::Right),
                cx,
            ))
            .child(self.tool(
                "rb-justify",
                "icons/text-align-justify.svg",
                "Justify (⌘J)",
                (align == Some(Align::Justify), en),
                FormatOp::Align(Align::Justify),
                cx,
            ))
            .into_any_element();
        Self::group("Paragraph", vec![top, bottom], cx)
    }

    fn styles_group(&self, st: &RibbonState, cx: &mut Context<Self>) -> AnyElement {
        let mut styles: Vec<(&'static str, Style)> =
            vec![("Normal", Style::Normal), ("Title", Style::Title)];
        for h in &st.headings {
            let label = match *h {
                "part" => "Part",
                "chapter" => "Chapter",
                // LaTeX's own names, as the source has them
                "section" => "Section",
                "subsection" => "Subsection",
                "subsubsection" => "Subsubsection",
                _ => "Paragraph",
            };
            styles.push((label, Style::Heading(h)));
        }
        styles.push(("Quote", Style::Quote));
        // two rows of small buttons, as the font's and the paragraph's tools are, filled column
        // by column (Normal over Title, Part over Section…) and spread across the group
        let weight = |style: Style| match style {
            Style::Heading(_) => FontWeight::BOLD,
            _ => FontWeight::NORMAL,
        };
        let mut row = div().w_full().flex().justify_center().gap_1();
        for (c, pair) in styles.chunks(2).enumerate() {
            let mut column = div().flex_1().max_w(px(160.0)).flex().flex_col().gap_1();
            for (k, &(label, style)) in pair.iter().enumerate() {
                column = column.child(
                    Button::new(("rb-style", c * 2 + k))
                        .ghost()
                        .small()
                        .w_full()
                        .selected(st.style == Some(style))
                        .disabled(!st.enabled)
                        .accessibility_label(format!("Style: {label}"))
                        // each style named in its own look
                        .child(
                            div()
                                .text_sm()
                                .font_weight(weight(style))
                                .whitespace_nowrap()
                                .when(style == Style::Quote, |d| d.italic())
                                .child(label),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.format(FormatOp::Style(style), window, cx)
                        })),
                );
            }
            row = row.child(column);
        }
        Self::last_group("Styles", vec![row.into_any_element()], cx)
    }
}
