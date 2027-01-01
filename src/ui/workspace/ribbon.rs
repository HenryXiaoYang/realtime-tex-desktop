// The ribbon under the file tabs, as in Word: the Home tab's groups (clipboard, font, paragraph,
// styles) acting on the selection or the caret of a .tex file in Visual mode, its buttons lit by
// what the text at the caret is set in; the Insert tab is in insert_tab.rs. A double-click on a
// tab folds the ribbon to its tab row.
use super::*;
use crate::document::format::{Align, Font, POINTS, SIZES, Size, Style, colors};
use crate::ui::controls::{keep_focus, menu, tooltip};
use crate::ui::editor::{FormatOp, RibbonState};
use crate::ui::font_names;
use beui::tabs::{Tab, Tabs};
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
    pub(super) fn render_ribbon(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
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
        let folded = settings::AppSettings::get(cx).ribbon_collapsed;
        let open = layout::slide("ribbon-open", !folded, window, cx);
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
                    Kind::Equation => Some("Formula"),
                    _ => None,
                }
            };
            if let Some(name) = name {
                available.push((name, Contextual));
            }
        }
        let theme = cx.theme().clone();
        let tab_ix = available
            .iter()
            .position(|(_, tab)| *tab == self.ribbon_tab)
            .unwrap_or(0);
        let tab = available[tab_ix].1;
        // a double-click folds it or opens it again; a click on a folded one (or another tab)
        // opens it
        let clicks = Rc::new(std::cell::Cell::new(0));
        let pressed = clicks.clone();
        let named = available.clone();
        let bar = Tabs::new("ribbon-tabs")
            .aria_label("Ribbon")
            .list_style(|row| row.gap_0().p_0p5())
            .value(available[tab_ix].0)
            .tabs(available.iter().map(|&(name, _)| {
                Tab::new(name, name)
                    .px_3()
                    .py(px(4.0))
                    .text_xs()
                    .line_height(rems(1.0))
            }))
            .on_change(cx.listener(move |this, name: &SharedString, _, cx| {
                let folded = settings::AppSettings::get(cx).ribbon_collapsed;
                if clicks.take() >= 2 || folded {
                    settings::AppSettings::set(cx, |s| s.ribbon_collapsed = !folded);
                }
                this.fit.ribbon_scroll.set_offset(point(px(0.), px(0.)));
                if let Some((_, tab)) = named.iter().find(|(n, _)| *n == name.as_ref()) {
                    this.ribbon_tab = *tab;
                }
                cx.notify();
            }));
        let tabs = div()
            .id("ribbon-tabs-row")
            .debug_selector(|| "ribbon-tabs-row".into())
            .flex()
            .items_center()
            .px_2()
            .pt_2()
            .pb(px(6.0))
            .child(tooltip(
                "ribbon-tabs-tip",
                "Double-click a tab to fold the ribbon",
                // (an arrow key picks a tab too: only a press counts its clicks)
                keep_focus(div().min_w_0())
                    .debug_selector(|| "ribbon-tabs".into())
                    .on_mouse_down(MouseButton::Left, move |ev, _, _| {
                        pressed.set(ev.click_count)
                    })
                    .child(tab::seen("ribbon-tabs", bar)),
            ));
        let ribbon = div()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(theme.border)
            .child(tabs);
        // folding, its tools are drawn until they are gone
        if open == 0.0 {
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
            .when(tab == Insert && self.insert_compact(), |d| d.gap_0().px_1())
            .pb_2()
            .overflow_x_scroll()
            .track_scroll(&self.fit.ribbon_scroll)
            .reveals_in(&self.fit.ribbon_scroll)
            .children(groups);
        // the ribbon's width, and whether its buttons' names fit, for next frame; and its height,
        // which it folds by
        let body = div()
            .relative()
            .child(self.measure_ribbon())
            .child(body)
            .child(self.watch_labels(tab, self.visual(cx)))
            .child(layout::measure_height(self.fit.ribbon_h.clone()));
        let body = if open < 1.0 {
            div()
                .h(px(open * self.fit.ribbon_h.get()))
                .overflow_hidden()
                .flex()
                .flex_col()
                .justify_end()
                .child(body.flex_none())
        } else {
            div().child(body)
        };
        Some(ribbon.child(body).into_any_element())
    }

    /// Colour `spec` on the selection (or at the caret), and the colour button's from now on.
    pub(super) fn pick_color(&mut self, spec: String, window: &mut Window, cx: &mut Context<Self>) {
        self.last_color = spec.clone();
        let known = self.used_colors(cx).into_iter().find(|c| c.0 == spec);
        let hex = widgets::color_of(&spec).filter(|_| widgets::color_name(&spec).starts_with('#'));
        if let Some(color) = known.or(hex.map(|_| (spec.clone(), spec.clone()))) {
            self.recent_colors.retain(|c| *c != color);
            self.recent_colors.insert(0, color);
        }
        self.format(FormatOp::Color(spec), window, cx);
    }

    /// The colours to offer again: those picked last, then the paper's own.
    fn used_colors(&mut self, cx: &App) -> Vec<(String, String)> {
        self.find_setup(cx);
        let setup = self.setup(cx).map_or("", |(_, src)| src);
        let own = self.doc().map_or("", |d| &d.read(cx).source);
        // (a name of another document's is none here)
        let named = colors(setup);
        let recent = self
            .recent_colors
            .iter()
            .filter(|c| c.0 == c.1 || named.contains(c));
        let mut out: Vec<(String, String)> = vec![];
        for c in recent.chain(&named).chain(&colors(own)) {
            if !out.contains(c) {
                out.push(c.clone());
            }
        }
        out.truncate(20);
        out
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
            .tools(name, 1)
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
            .icon(Icon::default().path(icon))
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
                .icon(Icon::default().path(icon))
                .ghost()
                .small()
                .tip(tip)
                .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                    // pressed by a key, it has the keys itself: what it is for is on the pages
                    if matches!(ev, ClickEvent::Keyboard(_)) {
                        this.take_keys(window, cx);
                    }
                    window.dispatch_action(a.boxed_clone(), cx)
                }))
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
                move |window: &mut Window, cx: &mut App| {
                    let _ = weak.update(cx, |this, cx| this.format(op.clone(), window, cx));
                }
            }
        };
        let font_menu = {
            let pick = pick.clone();
            let now = st.font.clone();
            menu(
                Button::new("rb-font")
                    .child(
                        div()
                            .w(px(100.0))
                            .truncate()
                            .font_family(face)
                            .child(family),
                    )
                    .outline()
                    .small()
                    .disabled(!en)
                    .caret()
                    .tooltip("Font")
                    .accessibility_label(format!("Font: {spoken_family}")),
                move |_, cx| {
                    // each name in its own face, as Word shows them
                    let named = |id: String, name: &str, face: &str| {
                        let face: SharedString = face.to_string().into();
                        let name: SharedString = name.to_string().into();
                        (id, name.clone(), div().font_family(face).child(name))
                    };
                    let mut rows: Vec<MenuEntry> = vec![MenuLabel::new("Document fonts").into()];
                    for (label, face, f) in [
                        ("Serif", SERIF_FACE, Font::Serif),
                        ("Sans", SANS_FACE, Font::Sans),
                        ("Mono", MONO_FACE, Font::Mono),
                    ] {
                        let (id, name, shown) = named(format!("own-{label}"), label, face);
                        rows.push(
                            MenuItem::new(id)
                                .text_value(name)
                                .child(shown)
                                .on_select(pick(FormatOp::Font(f)))
                                .into(),
                        );
                    }
                    rows.push(MenuSeparator::new().into());
                    rows.push(MenuLabel::new("Installed fonts (LuaLaTeX)").into());
                    for n in font_names(cx) {
                        let (id, name, shown) = named(n.clone(), n, n);
                        let pick = pick(FormatOp::Font(Font::Named(n.clone())));
                        rows.push(
                            MenuCheckboxItem::new(id, now.as_deref() == Some(n.as_str()))
                                .text_value(name)
                                .close_on_select(true)
                                .child(shown)
                                .on_change(move |_, window, cx| pick(window, cx))
                                .into(),
                        );
                    }
                    rows
                },
            )
            .max_h(px(480.0))
        };
        let size_menu = {
            let pick = pick.clone();
            let now = st.size;
            let shown = match now {
                Size::Named(s) => size_label(s).to_string(),
                Size::Pt(p) => format!("{p} pt"),
            };
            menu(
                Button::new("rb-size")
                    .label(shown.clone())
                    .outline()
                    .small()
                    .disabled(!en)
                    .caret()
                    .tooltip("Size")
                    .accessibility_label(format!("Size: {shown}")),
                move |_, _| {
                    let named = SIZES.iter().map(|s| {
                        let pick = pick(FormatOp::Size(Size::Named(s)));
                        let name = size_label(s);
                        MenuCheckboxItem::new(name, now == Size::Named(s))
                            .text_value(name)
                            .close_on_select(true)
                            .child(div().text_size(px(size_px(s))).child(name))
                            .on_change(move |_, window, cx| pick(window, cx))
                            .into()
                    });
                    // with the text's own, when it is none of them
                    let mut points = POINTS.to_vec();
                    if let Size::Pt(p) = now
                        && let Err(at) = points.binary_search_by(|q| q.total_cmp(&p))
                    {
                        points.insert(at, p);
                    }
                    let points = points.into_iter().map(|p| {
                        let pick = pick(FormatOp::Size(Size::Pt(p)));
                        let name = format!("{p} pt");
                        MenuCheckboxItem::new(name.clone(), now == Size::Pt(p))
                            .label(name)
                            .close_on_select(true)
                            .on_change(move |_, window, cx| pick(window, cx))
                            .into()
                    });
                    named
                        .chain([MenuSeparator::new().into(), MenuLabel::new("Points").into()])
                        .chain(points)
                        .collect()
                },
            )
            .max_h(px(420.0))
        };
        let color_menu = {
            let (used, pick, put) = (weak.clone(), weak.clone(), weak);
            widgets::color_palette(
                st.color.clone(),
                &self.last_color,
                move |cx| {
                    used.update(cx, |this, cx| this.used_colors(cx))
                        .unwrap_or_default()
                },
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
                                .text_size(rems(0.8125))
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

#[cfg(test)]
mod tests {
    use super::super::search::tests::{project, untouched};
    use super::{FormatOp, Size};

    /// Text sized in points shows those points, and grows and shrinks from them.
    #[gpui_kit::test]
    fn points_grow_from_points(cx: &mut gpui_kit::TestAppContext) {
        let src = "\\documentclass{letter}\n\\begin{document}\nA {\\fontsize{36}{43.2}\\selectfont title} here.\n\\end{document}\n";
        let dir = project("points", &[("main.tex", src.as_bytes())]);
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
        for (step, now) in [(1, "40}{48"), (-1, "28}{33.6")] {
            doc.update_in(cx, |d, w, cx| {
                d.lay_paragraphs();
                d.visit_offset(src.find("title").unwrap() + 2, w, cx);
                assert_eq!(d.ribbon_state().size, Size::Pt(36.0));
                d.format(FormatOp::Grow(step), w, cx);
                assert_eq!(d.source, src.replace("36}{43.2", now));
                d.undo(w, cx);
                assert_eq!(d.source, src);
            });
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
