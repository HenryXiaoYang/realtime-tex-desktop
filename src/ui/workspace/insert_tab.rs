// The ribbon's Insert tab: pages (a page break, space, the contents), a table, a picture,
// formulas, a footnote, a link (⌘K, in a dialog), and a cross-reference or citation chosen
// from a searchable list of the document's labels or its .bib entries.
mod commands;
use super::*;
use crate::document::insert::bib_line;
use gpui_kit::component::WindowExt;
use gpui_kit::component::dialog::DialogFooter;

/// One row of a picker: its group, what it shows, and the TeX it puts in.
#[derive(Clone)]
pub(super) struct PickItem {
    pub(super) group: SharedString,
    pub(super) title: SharedString,
    pub(super) detail: SharedString,
    pub(super) value: String,
}

pub(super) type OnPick = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnOk = dyn Fn(&mut Window, &mut App);

/// A command name as the `&'static str` a format takes: each name is kept once, for good (a
/// handful of styles at most).
fn intern(name: &str) -> &'static str {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static NAMES: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let mut names = NAMES.get_or_init(Default::default).lock().unwrap();
    names
        .entry(name.to_string())
        .or_insert_with(|| Box::leak(name.to_string().into_boxed_str()))
}

/// The most rows a picker draws at once (a .bib can hold thousands): typing narrows them down.
const PICKER_ROWS: usize = 200;

/// A searchable list in a dialog: typing filters it, ↑ and ↓ move through it, Enter or a click
/// takes a row.
struct Picker {
    mode: MatchMode,
    input: Entity<InputState>,
    /// None while they are read.
    items: Option<Vec<PickItem>>,
    empty: &'static str,
    on_pick: OnPick,
    /// The row ↑/↓ have moved to (among the matches).
    selected: usize,
    scroll: ScrollHandle,
    _read: Task<()>,
    _sub: Subscription,
}

#[derive(Clone, Copy)]
pub(super) enum MatchMode {
    Words,
    Fuzzy,
    Commands { recent: usize },
    Page,
}

impl Picker {
    fn matches(&self, cx: &App) -> Vec<&PickItem> {
        let q = self.input.read(cx).value().to_lowercase();
        if q.trim().is_empty() {
            return self.items.iter().flatten().collect();
        }
        if matches!(self.mode, MatchMode::Page) {
            let page = q.trim().parse::<u32>().ok();
            return self
                .items
                .iter()
                .flatten()
                .filter(|it| it.value.parse::<u32>().ok() == page)
                .collect();
        }
        if matches!(self.mode, MatchMode::Fuzzy | MatchMode::Commands { .. }) {
            let mut rows: Vec<_> = self
                .items
                .iter()
                .flatten()
                .filter_map(|it| {
                    // Also allow a path or a group followed by a command name.
                    let text = if matches!(self.mode, MatchMode::Commands { .. }) {
                        format!(
                            "{} {} {} {} {}",
                            it.title, it.value, it.group, it.detail, it.title
                        )
                    } else {
                        format!("{} {} {} {}", it.title, it.value, it.detail, it.title)
                    };
                    super::navigate::score(&text, q.trim()).map(|s| (s, it))
                })
                .collect();
            rows.sort_by_key(|r| r.0);
            return rows.into_iter().map(|r| r.1).collect();
        }
        self.items
            .iter()
            .flatten()
            .filter(|it| {
                let hay = format!("{} {} {}", it.title, it.detail, it.value).to_lowercase();
                q.split_whitespace().all(|w| hay.contains(w))
            })
            .collect()
    }

    /// The selected row taken.
    fn take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let m = self.matches(cx);
        if let Some(v) = m
            .get(self.selected.min(m.len().saturating_sub(1)))
            .map(|it| it.value.clone())
        {
            (self.on_pick)(&v, window, cx);
            window.close_dialog(cx);
        }
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = div()
            .flex()
            .flex_col()
            .gap_2()
            .capture_key_down(cx.listener(|p, ev: &KeyDownEvent, _, cx| {
                let n = p.matches(cx).len().min(PICKER_ROWS);
                match ev.keystroke.key.as_str() {
                    "down" if n > 0 => p.selected = (p.selected + 1).min(n - 1),
                    "up" => p.selected = p.selected.saturating_sub(1),
                    _ => return,
                }
                cx.stop_propagation();
                cx.notify();
            }));
        if let MatchMode::Commands { recent } = self.mode {
            return shell.child(self.command_palette(recent, window, cx));
        }
        let theme = cx.theme().clone();
        let mut list = div().flex().flex_col();
        let mut group: Option<SharedString> = None;
        let matches = self.matches(cx);
        let total = matches.len();
        let all: Vec<PickItem> = matches.into_iter().take(PICKER_ROWS).cloned().collect();
        self.selected = self.selected.min(total.saturating_sub(1));
        if all.is_empty() {
            list = list.child(
                div()
                    .p_2()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(match &self.items {
                        None => "Reading the document’s files…",
                        Some(items) if items.is_empty() => self.empty,
                        Some(_) => "Nothing matches. Try fewer letters",
                    }),
            );
        }
        // the list's children, headings included, to scroll the selected row into view
        let mut child = 0;
        let mut selected_child = 0;
        for (i, it) in all.into_iter().take(PICKER_ROWS).enumerate() {
            if group.as_ref() != Some(&it.group) {
                group = Some(it.group.clone());
                list = list.child(
                    div()
                        .px_2()
                        .pt_2()
                        .pb_1()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(it.group.clone()),
                );
                child += 1;
            }
            if i == self.selected {
                selected_child = child;
            }
            let on_pick = self.on_pick.clone();
            let value = it.value.clone();
            let name = if it.detail.is_empty() {
                it.title.to_string()
            } else {
                format!("{}, {}", it.title, it.detail)
            };
            list = list.child(
                Button::new(("pick", i))
                    .ghost()
                    .w_full()
                    .h_auto()
                    .py_1()
                    .justify_start()
                    // ↑ and ↓ move through the rows: Tab goes past them
                    .tab_stop(false)
                    .selected(i == self.selected)
                    .accessibility_label(name)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .min_w_0()
                            .child(div().text_sm().truncate().child(it.title.clone()))
                            .when(!it.detail.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(it.detail.clone()),
                                )
                            }),
                    )
                    .on_click(move |_, window, cx| {
                        on_pick(&value, window, cx);
                        window.close_dialog(cx);
                    }),
            );
            child += 1;
        }
        if total > PICKER_ROWS {
            list = list.child(
                div()
                    .p_2()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!(
                        "Showing {PICKER_ROWS} of {total}. Type to narrow them down"
                    )),
            );
        }
        self.scroll.scroll_to_item(selected_child);
        shell.child(Input::new(&self.input)).child(
            div()
                .id("picker-list")
                .h(px(320.0))
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(list),
        )
    }
}

/// The signs of the Symbol picker and the TeX each goes in as.
pub(super) const SYMBOLS: &[(&str, &str)] = &[
    ("©", "\\textcopyright{}"),
    ("®", "\\textregistered{}"),
    ("™", "\\texttrademark{}"),
    ("§", "\\S{}"),
    ("¶", "\\P{}"),
    ("†", "\\dag{}"),
    ("‡", "\\ddag{}"),
    ("•", "\\textbullet{}"),
    ("…", "\\ldots{}"),
    ("–", "--"),
    ("—", "---"),
    ("°", "\\textdegree{}"),
    ("€", "\\texteuro{}"),
    ("£", "\\pounds{}"),
    ("±", "$\\pm$"),
    ("×", "$\\times$"),
    ("÷", "$\\div$"),
    ("≠", "$\\neq$"),
    ("≤", "$\\leq$"),
    ("≥", "$\\geq$"),
    ("≈", "$\\approx$"),
    ("∞", "$\\infty$"),
    ("→", "$\\rightarrow$"),
    ("←", "$\\leftarrow$"),
    ("⇒", "$\\Rightarrow$"),
    ("∈", "$\\in$"),
    ("∂", "$\\partial$"),
    ("∑", "$\\sum$"),
    ("√", "$\\surd$"),
    ("∠", "$\\angle$"),
    ("α", "$\\alpha$"),
    ("β", "$\\beta$"),
    ("γ", "$\\gamma$"),
    ("δ", "$\\delta$"),
    ("θ", "$\\theta$"),
    ("λ", "$\\lambda$"),
    ("μ", "$\\mu$"),
    ("π", "$\\pi$"),
    ("σ", "$\\sigma$"),
    ("ω", "$\\omega$"),
    ("Δ", "$\\Delta$"),
    ("Ω", "$\\Omega$"),
];

impl Workspace {
    /// Whether the open document is a .tex file shown in Visual mode.
    pub(super) fn visual(&self, cx: &App) -> bool {
        self.doc().is_some_and(|d| {
            let d = d.read(cx);
            d.tex && !d.source_mode && d.view.is_none()
        })
    }

    /// The Insert tab's groups.
    pub(super) fn insert_body(&self, enabled: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pages = div()
            .flex()
            .gap_1()
            .child(self.big_tool(
                "ins-break",
                "icons/separator-horizontal.svg",
                "Page Break",
                enabled,
                cx,
                |this, _, cx| this.insert_block("\\newpage", cx),
            ))
            .child(self.space_menu(enabled, cx))
            .child(self.contents_menu(enabled, cx))
            .into_any_element();
        let tables = div()
            .flex()
            .gap_1()
            .child(self.table_menu(enabled, cx))
            .child(self.big_tool(
                "ins-spreadsheet",
                "icons/sheet.svg",
                "Paste Cells",
                true,
                cx,
                Self::paste_spreadsheet,
            ))
            .into_any_element();
        let blocks = self.content_tools(cx);
        let pictures = div()
            .flex()
            .gap_1()
            .child(self.big_tool(
                "ins-picture",
                "icons/image.svg",
                "Picture",
                enabled,
                cx,
                |this, _, cx| this.choose_picture(cx),
            ))
            .child(self.tikz_menu(enabled, cx))
            .into_any_element();
        let content = div()
            .flex()
            .gap_1()
            .child(self.styles_menu(enabled, cx))
            .child(blocks)
            .into_any_element();
        let formulas = div()
            .flex()
            .gap_1()
            .child(self.big_tool(
                "ins-math",
                "icons/radical.svg",
                "Formula",
                enabled,
                cx,
                |this, window, cx| this.with_doc(cx, |d, cx| d.insert_math(window, cx)),
            ))
            .child(self.symbol_menu(enabled, cx))
            .child(self.big_tool(
                "ins-display",
                "icons/sigma.svg",
                "Equation",
                enabled,
                cx,
                |this, window, cx| this.with_doc(cx, |d, cx| d.insert_display_math(window, cx)),
            ))
            .into_any_element();
        let links = div()
            .flex()
            .gap_1()
            .child(self.big_tool(
                "ins-link",
                "icons/link.svg",
                "Link",
                enabled,
                cx,
                |this, window, cx| this.open_link_dialog(window, cx),
            ))
            .child(self.big_tool(
                "ins-ref",
                "icons/bookmark.svg",
                "Cross-reference",
                enabled,
                cx,
                |this, window, cx| this.open_reference_picker(window, cx),
            ))
            .into_any_element();
        let refs = div()
            .flex()
            .gap_1()
            .child(self.big_tool(
                "ins-footnote",
                "icons/superscript.svg",
                "Footnote",
                enabled,
                cx,
                |this, window, cx| this.with_doc(cx, |d, cx| d.insert_footnote(window, cx)),
            ))
            .child(self.big_tool(
                "ins-comment",
                "icons/message-square.svg",
                "Comment",
                enabled,
                cx,
                |this, window, cx| this.with_doc(cx, |d, cx| d.insert_comment(window, cx)),
            ))
            .child(self.big_tool(
                "ins-cite",
                "icons/quote.svg",
                "Citation",
                enabled,
                cx,
                |this, window, cx| this.open_citation_picker(window, cx),
            ))
            .into_any_element();
        vec![
            Self::group(
                "Design",
                vec![
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            widgets::big_button(
                                "design-plot",
                                "icons/chart-line.svg",
                                "Graph",
                                false,
                                self.insert_compact(),
                                true,
                                cx,
                            )
                            .debug_selector(|| "design-plot".into())
                            .on_click(cx.listener(|s, _, w, c| s.designer(true, w, c))),
                        )
                        .child(
                            widgets::big_button(
                                "design-tikz",
                                "icons/shapes.svg",
                                "TikZ Canvas",
                                false,
                                self.insert_compact(),
                                true,
                                cx,
                            )
                            .debug_selector(|| "design-tikz".into())
                            .on_click(cx.listener(|s, _, w, c| s.designer(false, w, c))),
                        )
                        .into_any_element(),
                ],
                cx,
            ),
            Self::group("Pages", vec![pages], cx),
            Self::group("Tables", vec![tables], cx),
            Self::group("Content", vec![content], cx),
            Self::group("Illustrations", vec![pictures], cx),
            Self::group("Formulas", vec![formulas], cx),
            Self::group("Links", vec![links], cx),
            Self::last_group("References", vec![refs], cx),
        ]
    }

    /// A ribbon button with its icon over its name.
    fn big_tool(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Button {
        widgets::big_button(id, icon, label, false, self.insert_compact(), enabled, cx)
            .debug_selector(move || id.into())
            .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
    }

    pub(super) fn insert_block(&self, tex: &str, cx: &mut Context<Self>) {
        self.with_doc(cx, |d, cx| d.insert_block(tex, &[], cx));
    }

    /// TikZ: a menu of pictures to start from, each edited in the TikZ panel once it is in.
    fn tikz_menu(&self, enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        let face = widgets::big_button(
            "ins-tikz",
            "icons/network.svg",
            "TikZ",
            true,
            self.insert_compact(),
            enabled,
            cx,
        );
        if !enabled {
            return face.disabled(true).into_any_element();
        }
        let weak = cx.entity().downgrade();
        gpui_kit::component::popover::Popover::new("ins-tikz-menu")
            .trigger(face)
            .content(move |_, _, cx| {
                let popover = cx.entity();
                let mut list = div().flex().flex_col().min_w(px(180.0));
                for (i, (label, tex)) in crate::document::insert::TIKZ.iter().enumerate() {
                    let (weak, popover) = (weak.clone(), popover.clone());
                    list = list.child(
                        Button::new(("tikz", i))
                            .ghost()
                            .small()
                            .w_full()
                            .justify_start()
                            .label(*label)
                            .on_click(move |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.with_doc(cx, |d, cx| d.insert_block(tex, &["tikz"], cx))
                                });
                                popover.update(cx, |p, cx| p.dismiss(window, cx));
                            }),
                    );
                }
                list
            })
            .into_any_element()
    }

    /// Space: a menu of LaTeX's vertical skips.
    fn space_menu(&self, enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        let face = widgets::big_button(
            "ins-space",
            "icons/move-vertical.svg",
            "Space",
            true,
            self.insert_compact(),
            enabled,
            cx,
        );
        if !enabled {
            return face.disabled(true).into_any_element();
        }
        let weak = cx.entity().downgrade();
        gpui_kit::component::popover::Popover::new("ins-space-menu")
            .trigger(face)
            .content(move |_, _, cx| {
                let popover = cx.entity();
                let mut list = div().flex().flex_col().min_w(px(180.0));
                for (i, (label, tex)) in [
                    ("Small", "\\smallskip"),
                    ("Medium", "\\medskip"),
                    ("Large", "\\bigskip"),
                    ("Fill the rest of the page", "\\vfill"),
                ]
                .into_iter()
                .enumerate()
                {
                    let (weak, popover) = (weak.clone(), popover.clone());
                    list = list.child(
                        Button::new(("space", i))
                            .ghost()
                            .small()
                            .w_full()
                            .justify_start()
                            .label(label)
                            .on_click(move |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| this.insert_block(tex, cx));
                                popover.update(cx, |p, cx| p.dismiss(window, cx));
                            }),
                    );
                }
                list
            })
            .into_any_element()
    }

    /// Symbol: a grid of signs a keyboard lacks, put in at the caret as TeX (a text command, or
    /// inline math for the mathematical ones).
    fn symbol_menu(&self, enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        let face = widgets::big_button(
            "ins-symbol",
            "icons/omega.svg",
            "Symbol",
            true,
            self.insert_compact(),
            enabled,
            cx,
        );
        if !enabled {
            return face.disabled(true).into_any_element();
        }
        let weak = cx.entity().downgrade();
        gpui_kit::component::popover::Popover::new("ins-symbol-menu")
            .trigger(face)
            .content(move |_, _, cx| {
                let popover = cx.entity();
                let mut grid = div().flex().flex_wrap().gap_0p5().w(px(280.0)).p_1();
                for (i, (sign, tex)) in SYMBOLS.iter().enumerate() {
                    let (weak, popover) = (weak.clone(), popover.clone());
                    grid = grid.child(
                        Button::new(("symbol", i))
                            .ghost()
                            .small()
                            .w(px(34.0))
                            .label(*sign)
                            .accessibility_label(*tex)
                            .on_click(move |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.with_doc(cx, |d, cx| d.insert_inline(tex, &[], cx))
                                });
                                popover.update(cx, |p, cx| p.dismiss(window, cx));
                            }),
                    );
                }
                grid
            })
            .into_any_element()
    }

    /// Contents: the table of contents, or a list of the figures or the tables.
    fn contents_menu(&self, enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        let face = widgets::big_button(
            "ins-toc",
            "icons/list-tree.svg",
            "Contents",
            true,
            self.insert_compact(),
            enabled,
            cx,
        );
        if !enabled {
            return face.disabled(true).into_any_element();
        }
        let weak = cx.entity().downgrade();
        gpui_kit::component::popover::Popover::new("ins-toc-menu")
            .trigger(face)
            .content(move |_, _, cx| {
                let popover = cx.entity();
                let mut list = div().flex().flex_col().min_w(px(180.0));
                for (i, (label, tex)) in [
                    ("Table of Contents", "\\tableofcontents"),
                    ("List of Figures", "\\listoffigures"),
                    ("List of Tables", "\\listoftables"),
                ]
                .into_iter()
                .enumerate()
                {
                    let (weak, popover) = (weak.clone(), popover.clone());
                    list = list.child(
                        Button::new(("contents", i))
                            .ghost()
                            .small()
                            .w_full()
                            .justify_start()
                            .label(label)
                            .on_click(move |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| this.insert_block(tex, cx));
                                popover.update(cx, |p, cx| p.dismiss(window, cx));
                            }),
                    );
                }
                list
            })
            .into_any_element()
    }

    /// Styles: the text styles the preamble defines, applied to the selected text, and a dialog
    /// to make a new one.
    fn styles_menu(&self, enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        let face = widgets::big_button(
            "ins-styles",
            "icons/palette.svg",
            "Styles",
            true,
            self.insert_compact(),
            enabled,
            cx,
        );
        let Some(doc) = self.doc().cloned().filter(|_| enabled) else {
            return face.disabled(true).into_any_element();
        };
        let weak = cx.entity().downgrade();
        gpui_kit::component::popover::Popover::new("ins-styles-menu")
            .trigger(face)
            .content(move |_, _, cx| {
                let popover = cx.entity();
                let mut list = div().flex().flex_col().min_w(px(200.0));
                let styles = doc.read(cx).styles();
                for (i, (name, body)) in styles.iter().enumerate() {
                    let (weak, popover, name) = (weak.clone(), popover.clone(), name.clone());
                    let look = body.replace("#1", "text");
                    list = list.child(
                        Button::new(("style", i))
                            .ghost()
                            .small()
                            .w_full()
                            .justify_start()
                            .label(name.clone())
                            .tooltip(look)
                            .on_click(move |_, window, cx| {
                                let op = crate::ui::editor::FormatOp::Inline(intern(&name));
                                let _ = weak.update(cx, |this, cx| {
                                    this.with_doc(cx, |d, cx| d.format(op, window, cx))
                                });
                                popover.update(cx, |p, cx| p.dismiss(window, cx));
                            }),
                    );
                }
                if styles.is_empty() {
                    list = list.child(
                        div()
                            .p_2()
                            .text_xs()
                            .child("No styles yet. Make one, then apply it to selected text."),
                    );
                }
                let (weak, popover) = (weak.clone(), popover.clone());
                list.child(
                    Button::new("style-new")
                        .ghost()
                        .small()
                        .w_full()
                        .justify_start()
                        .label("New Style…")
                        .on_click(move |_, window, cx| {
                            let _ = weak.update(cx, |this, cx| this.open_style_dialog(window, cx));
                            popover.update(cx, |p, cx| p.dismiss(window, cx));
                        }),
                )
            })
            .into_any_element()
    }

    /// Changes: mark the selected text as added or deleted (the `changes` package), and accept
    /// or reject every marked change at once.
    pub(super) fn changes_menu(
        &self,
        enabled: bool,
        compact: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let face = widgets::big_button(
            "ins-changes",
            "icons/diff.svg",
            "Changes",
            true,
            compact,
            enabled,
            cx,
        );
        if !enabled {
            return face.disabled(true).into_any_element();
        }
        let weak = cx.entity().downgrade();
        gpui_kit::component::popover::Popover::new("ins-changes-menu")
            .trigger(face)
            .content(move |_, _, cx| {
                let popover = cx.entity();
                let mut list = div().flex().flex_col().min_w(px(200.0));
                for (i, label) in [
                    "Mark as Added",
                    "Mark as Deleted",
                    "Accept All Changes",
                    "Reject All Changes",
                    "Review Changes…",
                    "Set Reviewer ID…",
                ]
                .into_iter()
                .enumerate()
                {
                    let (weak, popover) = (weak.clone(), popover.clone());
                    list = list.child(
                        Button::new(("change", i))
                            .ghost()
                            .small()
                            .w_full()
                            .justify_start()
                            .label(label)
                            .on_click(move |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if i == 4 {
                                        return this.review_changes(window, cx);
                                    }
                                    if i == 5 {
                                        return this.set_reviewer(window, cx);
                                    }
                                    this.with_doc(cx, |d, cx| match i {
                                        0 => d.format_with_author(
                                            crate::ui::editor::FormatOp::Inline("added"),
                                            &this.reviewer,
                                            window,
                                            cx,
                                        ),
                                        1 => d.format_with_author(
                                            crate::ui::editor::FormatOp::Inline("deleted"),
                                            &this.reviewer,
                                            window,
                                            cx,
                                        ),
                                        _ => {
                                            d.resolve_changes(i == 2, cx);
                                        }
                                    })
                                });
                                popover.update(cx, |p, cx| p.dismiss(window, cx));
                            }),
                    );
                }
                list
            })
            .into_any_element()
    }

    /// A dialog to name a style and choose its looks.
    pub(super) fn open_style_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        if !self.visual(cx) {
            return;
        }
        let name =
            cx.new(|cx| InputState::new(window, cx).placeholder("Name, letters only (keyterm)"));
        let looks = Rc::new(std::cell::RefCell::new(vec![
            false;
            crate::document::styles::LOOKS
                .len()
        ]));
        let ok: Rc<OnOk> = {
            let (doc, name, looks) = (doc.clone(), name.clone(), looks.clone());
            Rc::new(move |window, cx| {
                let n = name.read(cx).value().trim().to_string();
                let chosen: Vec<&str> = crate::document::styles::LOOKS
                    .iter()
                    .zip(looks.borrow().iter())
                    .filter(|(_, on)| **on)
                    .map(|(l, _)| l.0)
                    .collect();
                if chosen.is_empty() || doc.read(cx).style_name_problem(&n).is_some() {
                    return;
                }
                if doc.update(cx, |d, cx| d.define_style(&n, &chosen, cx)) {
                    window.close_dialog(cx);
                }
            })
        };
        self._dialog_subs = {
            let ok = ok.clone();
            vec![
                cx.subscribe_in(&name, window, move |_, _, ev: &InputEvent, window, cx| {
                    if matches!(ev, InputEvent::PressEnter { .. }) {
                        ok(window, cx);
                    }
                }),
            ]
        };
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                name.focus_handle(cx).focus(window, cx);
            }
            let ok = ok.clone();
            let n = name.read(cx).value().trim().to_string();
            let problem = if n.is_empty() {
                None
            } else {
                doc.read(cx).style_name_problem(&n)
            };
            let mut row = div().flex().flex_wrap().gap_1();
            for (i, (label, _, _)) in crate::document::styles::LOOKS.iter().enumerate() {
                let looks = looks.clone();
                let on = looks.borrow()[i];
                row = row.child(
                    Button::new(("style-look", i))
                        .small()
                        .outline()
                        .selected(on)
                        .label(*label)
                        .on_click(move |_, window, _| {
                            let v = !looks.borrow()[i];
                            looks.borrow_mut()[i] = v;
                            window.refresh();
                        }),
                );
            }
            dialog
                .title("New Style")
                .w(px(440.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_xs().child("Name"))
                        .child(Input::new(&name))
                        .when_some(problem, |d, p| {
                            d.child(div().text_xs().text_color(cx.theme().danger).child(p))
                        })
                        .child(div().text_xs().child("Looks"))
                        .child(row)
                        .child(div().text_xs().child(
                            "It is saved in the preamble as a macro: change it there to change every use.",
                        )),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("style-cancel")
                                .label("Cancel")
                                .outline()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("style-ok")
                                .label("Create")
                                .primary()
                                .disabled(problem.is_some())
                                .on_click(move |_, window, cx| ok(window, cx)),
                        ),
                )
        });
    }

    /// Table: a grid to size it, as in Word.
    fn table_menu(&self, enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        if !enabled {
            return self
                .big_tool(
                    "ins-table-off",
                    "icons/table.svg",
                    "Table",
                    false,
                    cx,
                    |_, _, _| {},
                )
                .into_any_element();
        }
        let weak = cx.entity().downgrade();
        let face = widgets::big_button(
            "ins-table",
            "icons/table.svg",
            "Table",
            true,
            self.insert_compact(),
            enabled,
            cx,
        );
        widgets::table_grid(
            face,
            self.table_rows.clone(),
            self.table_cols.clone(),
            Rc::new(move |(rows, cols), _, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.with_doc(cx, |d, cx| d.insert_table(rows, cols, cx))
                });
            }),
        )
        .into_any_element()
    }

    /// The file chooser for a picture, then the picture as a figure at the caret.
    pub(super) fn choose_picture(&self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Insert".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.with_doc(cx, |d, cx| d.insert_pictures(&paths, cx))
                });
            }
        })
        .detach();
    }

    /// ⌘K: a link at the caret, its text the selection's.
    pub(super) fn open_link_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        if !self.visual(cx) {
            return;
        }
        let selected = doc.read(cx).selected_text();
        let text = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Text to show (optional)")
                .default_value(selected)
        });
        let url = cx.new(|cx| InputState::new(window, cx).placeholder("https://"));
        let ok: Rc<OnOk> = {
            let (doc, text, url) = (doc.clone(), text.clone(), url.clone());
            Rc::new(move |window, cx| {
                let (t, u) = (
                    text.read(cx).value().to_string(),
                    url.read(cx).value().to_string(),
                );
                // no address yet: the dialog stays for one
                if u.trim().is_empty() {
                    return;
                }
                doc.update(cx, |d, cx| d.insert_link(&u, &t, cx));
                window.close_dialog(cx);
            })
        };
        // Enter in either field inserts
        self._dialog_subs = [&url, &text]
            .into_iter()
            .map(|input| {
                let ok = ok.clone();
                cx.subscribe_in(input, window, move |_, _, ev: &InputEvent, window, cx| {
                    if matches!(ev, InputEvent::PressEnter { .. }) {
                        ok(window, cx);
                    }
                })
            })
            .collect();
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                url.focus_handle(cx).focus(window, cx);
            }
            let ok = ok.clone();
            dialog
                .title("Insert Link")
                .w(px(420.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_xs().child("Address"))
                        .child(Input::new(&url))
                        .child(div().text_xs().child("Text"))
                        .child(Input::new(&text)),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("link-cancel")
                                .label("Cancel")
                                .outline()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("link-ok")
                                .label("Insert")
                                .primary()
                                .on_click(move |_, window, cx| ok(window, cx)),
                        ),
                )
        });
    }

    /// Insert → Cross-reference: the document's labels, by kind.
    pub(super) fn open_reference_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        let files = doc.read(cx).files();
        let order = [
            "Chapter", "Section", "Figure", "Table", "Equation", "Item", "Label",
        ];
        let items = move || {
            let mut labels = files.labels();
            labels.sort_by_key(|l| order.iter().position(|k| *k == l.kind));
            labels
                .iter()
                .map(|l| PickItem {
                    group: match l.kind {
                        "Chapter" | "Section" => "Headings".into(),
                        "Figure" => "Figures".into(),
                        "Table" => "Tables".into(),
                        "Equation" => "Equations".into(),
                        "Item" => "Numbered items".into(),
                        _ => "Other labels".into(),
                    },
                    title: if l.title.is_empty() {
                        l.key.clone().into()
                    } else {
                        l.title.clone().into()
                    },
                    detail: if l.title.is_empty() {
                        SharedString::default()
                    } else {
                        l.key.clone().into()
                    },
                    value: l.reference(),
                })
                .collect()
        };
        let d = doc.clone();
        self.open_picker(
            "Insert Cross-reference",
            "No labels yet: give a figure, table, heading or equation a label in the sidebar.",
            items,
            Rc::new(move |tex, _, cx| d.update(cx, |d, cx| d.insert_inline(tex, &[], cx))),
            window,
            cx,
        );
    }

    /// Insert → Citation: the entries of the document's .bib files.
    pub(super) fn open_citation_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        let files = doc.read(cx).files();
        let items = move || {
            files
                .bib_entries()
                .iter()
                .map(|e| PickItem {
                    group: "Sources".into(),
                    title: e.key.clone().into(),
                    detail: bib_line(e).into(),
                    value: e.key.clone(),
                })
                .collect()
        };
        let d = doc.clone();
        self.open_picker(
            "Insert Citation",
            "No sources yet: put a .bib file beside the document, or name one with \\bibliography{…}.",
            items,
            Rc::new(move |key, _, cx| d.update(cx, |d, cx| d.insert_citation(key, cx))),
            window,
            cx,
        );
    }

    /// The dialog at once, its `items` when they are read (off the UI thread: they are in files).
    fn open_picker(
        &mut self,
        title: &'static str,
        empty: &'static str,
        items: impl FnOnce() -> Vec<PickItem> + Send + 'static,
        on_pick: OnPick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.visual(cx) {
            return;
        }
        Self::show_picker((title, empty), MatchMode::Words, items, on_pick, window, cx)
    }

    pub(super) fn show_picker(
        (title, empty): (&'static str, &'static str),
        mode: MatchMode,
        items: impl FnOnce() -> Vec<PickItem> + Send + 'static,
        on_pick: OnPick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = match mode {
            MatchMode::Page => "Page number",
            MatchMode::Commands { .. } => "Search commands…",
            _ => "Search",
        };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let read = cx.background_executor().spawn(async move { items() });
        let picker = cx.new(|cx| {
            let read = cx.spawn(async move |p, cx| {
                let items = read.await;
                let _ = p.update(cx, |p: &mut Picker, cx| {
                    p.items = Some(items);
                    cx.notify();
                });
            });
            let sub = cx.subscribe_in(
                &input,
                window,
                |p: &mut Picker, _, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { .. } => p.take(window, cx),
                    InputEvent::Change => {
                        p.selected = 0;
                        cx.notify();
                    }
                    _ => {}
                },
            );
            Picker {
                mode,
                input: input.clone(),
                items: None,
                empty,
                on_pick,
                selected: 0,
                scroll: ScrollHandle::new(),
                _read: read,
                _sub: sub,
            }
        });
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                input.focus_handle(cx).focus(window, cx);
            }
            if matches!(mode, MatchMode::Commands { .. }) {
                dialog
                    .close_button(false)
                    .p_0()
                    .w(px(600.).min(window.viewport_size().width - px(32.)))
                    .child(picker.clone())
            } else {
                dialog.title(title).w(px(460.0)).child(picker.clone())
            }
        });
    }
}
