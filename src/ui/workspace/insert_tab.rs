// The ribbon's Insert tab: pages (a page break, space, the contents), a table, a picture,
// formulas, a footnote, a link (⌘K, in a dialog), and a cross-reference or citation chosen
// from a searchable list of the document's labels or its .bib entries.
mod cite;
mod commands;
mod refer;
use super::*;
use crate::document::insert::fold;
use crate::ui::controls::{self, menu};
use crate::ui::dialog::WindowExt;

/// One row of a picker: its group, what it shows, what else a search finds it by, and the TeX it
/// puts in.
#[derive(Clone)]
pub(super) struct PickItem {
    pub(super) group: SharedString,
    pub(super) title: SharedString,
    pub(super) detail: SharedString,
    pub(super) also: String,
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
    input: Entity<TextField>,
    /// None while they are read.
    items: Option<Vec<PickItem>>,
    empty: &'static str,
    on_pick: OnPick,
    /// The row ↑/↓ have moved to (among the matches).
    selected: usize,
    scroll: ScrollHandle,
    /// The row last scrolled to, and among how many.
    seen: Option<(usize, usize)>,
    /// ↑ or ↓ was pressed since the last letter: Space then takes the row.
    moved: bool,
    /// Several can be taken: the sources of a citation.
    cite: Option<cite::Cite>,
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
    fn new<T: 'static>(
        (placeholder, empty): (&'static str, &'static str),
        mode: MatchMode,
        items: impl FnOnce() -> Vec<PickItem> + Send + 'static,
        on_pick: OnPick,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> Entity<Self> {
        let input = cx.new(|cx| TextField::new(window, cx).placeholder(placeholder));
        let read = cx.background_executor().spawn(async move { items() });
        cx.new(|cx| {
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
                |p: &mut Picker, _, ev: &FieldEvent, window, cx| match ev {
                    FieldEvent::Submit => p.take(window, cx),
                    FieldEvent::Change => {
                        p.selected = 0;
                        p.moved = false;
                        p.typed(cx);
                        cx.notify();
                    }
                    _ => {}
                },
            );
            Picker {
                mode,
                input,
                items: None,
                empty,
                on_pick,
                selected: 0,
                scroll: ScrollHandle::new(),
                seen: None,
                moved: false,
                cite: None,
                _read: read,
                _sub: sub,
            }
        })
    }

    fn matches(&self, cx: &App) -> Vec<&PickItem> {
        let q = self.input.read(cx).text().to_lowercase();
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
        let q = fold(&q);
        let has = |hay: String| {
            let hay = fold(&hay);
            q.split_whitespace().all(|w| hay.contains(w))
        };
        let mut rows: Vec<_> = self
            .items
            .iter()
            .flatten()
            .filter(|it| has(format!("{} {} {}", it.title, it.detail, it.also)))
            .collect();
        // what it is called comes before what else it says
        rows.sort_by_key(|it| !has(it.title.to_string()));
        rows
    }

    /// The selected row, the list's `child`, in view as it changes, not at each redraw: the wheel
    /// scrolls away from it.
    fn show_selected(&mut self, child: usize, total: usize) {
        let now = Some((self.selected, total));
        if std::mem::replace(&mut self.seen, now) != now {
            self.scroll.scroll_to_item(child);
        }
    }

    /// The selected row taken.
    fn take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cite.is_some() {
            return self.take_sources(window, cx);
        }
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
            .capture_key_down(cx.listener(|p, ev: &KeyDownEvent, window, cx| {
                // (the buttons below have keys of their own)
                if !p.input.read(cx).is_focused(window) {
                    return;
                }
                let n = p.matches(cx).len().min(PICKER_ROWS);
                match ev.keystroke.key.as_str() {
                    "down" if n > 0 => p.selected = (p.selected + 1).min(n - 1),
                    "up" => p.selected = p.selected.saturating_sub(1),
                    "space" if p.moved && matches!(p.mode, MatchMode::Words) => {
                        match p.cite.is_some() {
                            true => p.tick_selected(cx),
                            false => p.take(window, cx),
                        }
                        return cx.stop_propagation();
                    }
                    _ => return,
                }
                p.moved = true;
                cx.stop_propagation();
                cx.notify();
            }));
        if !matches!(self.mode, MatchMode::Words) {
            return shell.child(self.command_palette(window, cx));
        }
        let theme = cx.theme().clone();
        let mut list = div()
            .id("picker-list")
            .debug_selector(|| "picker-list".into())
            // the whole dialog fits the smallest window
            .h((window.viewport_size().height - px(260.)).clamp(px(96.), px(320.)))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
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
        let going = self.sources(cx);
        // the list's children, headings included, to scroll the selected row into view
        let mut child = 0;
        let mut selected_child = 0;
        for (i, it) in all.into_iter().take(PICKER_ROWS).enumerate() {
            // (sources are all one group)
            if self.cite.is_none() && group.as_ref() != Some(&it.group) {
                group = Some(it.group.clone());
                list = list.child(
                    div()
                        .flex_none()
                        .px_3()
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
            list = list.child(match self.cite.is_some() {
                true => self.source_row(i, &it, going.contains(&it.value), cx),
                false => self.word_row(i, &it, cx),
            });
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
        self.show_selected(selected_child, total);
        let search = text_input(&self.input)
            .aria_label("Search")
            .left_icon(Icon::default().path("icons/search.svg").size(px(14.0)));
        shell
            .child(search)
            .children(self.picked_sources(cx))
            .child(list)
            .children(self.cite_foot(cx))
    }
}

impl Picker {
    /// A row of a list of things to put in: its name over what it says of itself.
    fn word_row(&self, i: usize, it: &PickItem, cx: &mut Context<Self>) -> Stateful<Div> {
        let on_pick = self.on_pick.clone();
        let value = it.value.clone();
        let name = if it.detail.is_empty() {
            it.title.to_string()
        } else {
            format!("{}, {}", it.title, it.detail)
        };
        result(("pick", i), name, i == self.selected, cx)
            .when(i == self.selected, |b| {
                b.debug_selector(|| "picker-selected".into())
            })
            .py_1p5()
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
                                .text_color(cx.theme().muted_foreground)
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
            })
    }
}

/// What names the control under it in a dialog, as beui's Input names itself.
pub(super) fn field_label(text: &'static str) -> Div {
    div()
        .px_1()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .child(text)
}

/// A row of results under a search field. ↑ and ↓ in the field move through them (Tab goes past),
/// a click takes one.
fn result(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    selected: bool,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    div()
        .id(id)
        .role(Role::ListBoxOption)
        .aria_label(name)
        .aria_selected(selected)
        .flex_none()
        .w_full()
        .px_3()
        .rounded(px(10.0))
        .cursor_pointer()
        .map(|d| match selected {
            true => d.bg(theme.foreground.opacity(0.09)),
            false => d.hover(|d| d.bg(theme.foreground.opacity(0.04))),
        })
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

    /// The document, with a caret for what is about to be chosen; None once it is said why not.
    pub(super) fn ready_doc(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Doc>> {
        if !self.visual_ready(cx) {
            return None;
        }
        let doc = self.doc()?.clone();
        doc.update(cx, |d, cx| d.ready_caret(window, cx))
            .then_some(doc)
    }

    /// The Insert tab's groups.
    pub(super) fn insert_body(&self, enabled: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // (what goes into the text makes itself a caret)
        let inline = self.doc().is_some_and(|d| d.read(cx).can_insert());
        // (its button opens the signs at once)
        let symbols = self.doc().is_some_and(|d| d.read(cx).has_text_block());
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
            .children(self.front_tools(cx))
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
                inline,
                cx,
                |this, window, cx| this.with_doc(cx, |d, cx| d.insert_math(window, cx)),
            ))
            .child(self.symbol_menu(inline && symbols, cx))
            .child(self.big_tool(
                "ins-display",
                "icons/sigma.svg",
                "Equation",
                inline,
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
                inline,
                cx,
                |this, window, cx| this.open_link_dialog(window, cx),
            ))
            .child(self.big_tool(
                "ins-ref",
                "icons/bookmark.svg",
                "Cross-reference",
                inline,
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
                inline,
                cx,
                |this, window, cx| this.with_doc(cx, |d, cx| d.insert_footnote(window, cx)),
            ))
            .child(self.big_tool(
                "ins-comment",
                "icons/message-square.svg",
                "Comment",
                inline,
                cx,
                |this, window, cx| this.with_doc(cx, |d, cx| d.insert_comment(window, cx)),
            ))
            .child(self.big_tool(
                "ins-cite",
                "icons/quote.svg",
                "Citation",
                inline,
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
                            )
                            .debug_selector(|| "design-plot".into())
                            .on_click(cx.listener(|s, _, w, c| s.designer(true, w, c))),
                        )
                        .child(
                            widgets::big_button(
                                "design-tikz",
                                "icons/shapes.svg",
                                "Diagram",
                                false,
                                self.insert_compact(),
                                true,
                            )
                            .debug_selector(|| "design-tikz".into())
                            .on_click(cx.listener(|s, _, w, c| s.designer(false, w, c))),
                        )
                        .child(self.lines_menu(inline))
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
        widgets::big_button(id, icon, label, false, self.insert_compact(), enabled)
            .debug_selector(move || id.into())
            .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)))
    }

    pub(super) fn insert_block(&self, tex: &str, cx: &mut Context<Self>) {
        self.with_doc(cx, |d, cx| d.insert_block(tex, &[], cx));
    }

    /// A big button that opens a menu of `choices`, each a name and what it does.
    fn choices<T: Copy + 'static>(
        face: Button,
        choices: &'static [(&'static str, T)],
        run: fn(&mut Self, T, &mut Window, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> AnyElement {
        let weak = cx.entity().downgrade();
        menu(face, move |_, _| {
            let rows = choices.iter().map(|&(name, what)| {
                let weak = weak.clone();
                MenuItem::new(name)
                    .label(name)
                    .on_select(move |window, cx| {
                        let _ = weak.update(cx, |this, cx| run(this, what, window, cx));
                    })
                    .into()
            });
            rows.collect()
        })
        .into_any_element()
    }

    /// Lines are drawn on the page, so unlike a block they need no text caret.
    fn lines_menu(&self, enabled: bool) -> AnyElement {
        use beui::prelude::lucide;

        let face = widgets::big_button(
            "design-lines",
            "icons/arrow-up-right.svg",
            "Lines/Vector",
            true,
            self.insert_compact(),
            enabled,
        )
        .debug_selector(|| "design-lines".into())
        .tooltip("Lines and vectors: draw a line or arrow on the page");
        let Some(doc) = self.doc().cloned() else {
            return face.disabled(true).into_any_element();
        };
        menu(face, move |_, _| {
            [
                ("Line", lucide::MINUS, 0),
                ("Arrow", lucide::ARROW_RIGHT, 1),
                ("Double arrow", lucide::MOVE_HORIZONTAL, 2),
            ]
            .into_iter()
            .map(|(name, icon, tips)| {
                let doc = doc.clone();
                MenuItem::new(name)
                    .icon(icon)
                    .label(name)
                    .on_select(move |window, cx| {
                        // Let the menu restore focus before the page takes the keys.
                        let doc = doc.clone();
                        window.defer(cx, move |window, cx| {
                            doc.update(cx, |d, cx| d.arm_page_line(tips, window, cx));
                        });
                    })
                    .into()
            })
            .collect()
        })
        .into_any_element()
    }

    /// TikZ Templates: a menu of pictures to start from, each edited as code once it is in.
    fn tikz_menu(&self, enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        let face = widgets::big_button(
            "ins-tikz",
            "icons/network.svg",
            "TikZ Templates",
            true,
            self.insert_compact(),
            enabled,
        );
        let insert =
            |this: &mut Self, tex: &'static str, _: &mut Window, cx: &mut Context<Self>| {
                this.with_doc(cx, |d, cx| d.insert_block(tex, &["tikz"], cx))
            };
        Self::choices(face, crate::document::insert::TIKZ, insert, cx)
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
        );
        const SPACES: &[(&str, &str)] = &[
            ("Small", "\\smallskip"),
            ("Medium", "\\medskip"),
            ("Large", "\\bigskip"),
            ("Fill the rest of the page", "\\vfill"),
        ];
        Self::choices(
            face,
            SPACES,
            |this, tex, _, cx| this.insert_block(tex, cx),
            cx,
        )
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
        );
        let weak = cx.entity().downgrade();
        controls::popover(face, move |popover, _, _| {
            let mut grid = div().flex().flex_wrap().gap_0p5().w(px(292.0));
            for (i, (sign, tex)) in SYMBOLS.iter().enumerate() {
                let (weak, popover) = (weak.clone(), popover.clone());
                grid = grid.child(
                    Button::new(("symbol", i))
                        .ghost()
                        .small()
                        .w(px(34.0))
                        .px_0()
                        .label(*sign)
                        .accessibility_label(*tex)
                        .on_click(move |_, window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if let Some(doc) = this.ready_doc(window, cx) {
                                    doc.update(cx, |d, cx| d.insert_inline(tex, &[], cx))
                                }
                            });
                            popover.close(window, cx);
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
        );
        const LISTS: &[(&str, &str)] = &[
            ("Table of Contents", "\\tableofcontents"),
            ("List of Figures", "\\listoffigures"),
            ("List of Tables", "\\listoftables"),
        ];
        Self::choices(
            face,
            LISTS,
            |this, tex, _, cx| this.insert_block(tex, cx),
            cx,
        )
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
        );
        let Some(doc) = self.doc().cloned() else {
            return face.disabled(true).into_any_element();
        };
        let weak = cx.entity().downgrade();
        menu(face, move |_, cx| {
            let mut rows: Vec<MenuEntry> = vec![];
            for (name, body) in doc.read(cx).styles() {
                let weak = weak.clone();
                rows.push(
                    MenuItem::new(name.clone())
                        .label(name.clone())
                        // its looks, as the preamble writes them
                        .shortcut(body.replace("#1", "text"))
                        .on_select(move |window, cx| {
                            let op = crate::ui::editor::FormatOp::Inline(intern(&name));
                            let _ = weak.update(cx, |this, cx| {
                                this.with_doc(cx, |d, cx| d.format(op, window, cx))
                            });
                        })
                        .into(),
                );
            }
            if rows.is_empty() {
                rows.push(MenuLabel::new("Make a style, then apply it to selected text").into());
            }
            rows.push(MenuSeparator::new().into());
            let weak = weak.clone();
            rows.push(
                MenuItem::new("new-style")
                    .label("New Style…")
                    .on_select(move |window, cx| {
                        let _ = weak.update(cx, |this, cx| this.open_style_dialog(window, cx));
                    })
                    .into(),
            );
            rows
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
        );
        type Run = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);
        fn mark(
            this: &mut Workspace,
            with: &'static str,
            window: &mut Window,
            cx: &mut Context<Workspace>,
        ) {
            let op = crate::ui::editor::FormatOp::Inline(with);
            this.with_doc(cx, |d, cx| {
                d.format_with_author(op, &this.reviewer, window, cx)
            })
        }
        fn settle(this: &mut Workspace, accept: bool, cx: &mut Context<Workspace>) {
            this.with_doc(cx, |d, cx| {
                d.resolve_changes(accept, cx);
            })
        }
        const CHANGES: &[(&str, Run)] = &[
            ("Mark as Added", |this, w, cx| mark(this, "added", w, cx)),
            ("Mark as Deleted", |this, w, cx| {
                mark(this, "deleted", w, cx)
            }),
            ("Accept All Changes", |this, _, cx| settle(this, true, cx)),
            ("Reject All Changes", |this, _, cx| settle(this, false, cx)),
            ("Review Changes…", |this, w, cx| {
                this.review_changes(w, cx)
            }),
            ("Set Reviewer ID…", |this, w, cx| this.set_reviewer(w, cx)),
        ];
        Self::choices(face, CHANGES, |this, run, w, cx| run(this, w, cx), cx)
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
            cx.new(|cx| TextField::new(window, cx).placeholder("Name, letters only (keyterm)"));
        let looks = Rc::new(std::cell::RefCell::new(vec![
            false;
            crate::document::styles::LOOKS
                .len()
        ]));
        // what it lacks, told once they ask for it
        let lacks: Rc<std::cell::Cell<Option<&'static str>>> = Default::default();
        let ok: Rc<OnOk> = {
            let (doc, name, looks) = (doc.clone(), name.clone(), looks.clone());
            let lacks = lacks.clone();
            Rc::new(move |window, cx| {
                let n = name.read(cx).text().trim().to_string();
                let chosen: Vec<&str> = crate::document::styles::LOOKS
                    .iter()
                    .zip(looks.borrow().iter())
                    .filter(|(_, on)| **on)
                    .map(|(l, _)| l.0)
                    .collect();
                window.refresh();
                if doc.read(cx).style_name_problem(&n).is_some() {
                    lacks.set(n.is_empty().then_some("Give it a name"));
                    controls::focus(&name, window, cx);
                } else if chosen.is_empty() {
                    lacks.set(Some("Choose a look"));
                } else if doc.update(cx, |d, cx| d.define_style(&n, &chosen, cx)) {
                    window.close_dialog(cx);
                } else {
                    lacks.set(Some("This file has no preamble: make it in the main file"));
                }
            })
        };
        self._dialog_subs = {
            let (ok, lacks) = (ok.clone(), lacks.clone());
            vec![cx.subscribe_in(
                &name,
                window,
                move |_, _, ev: &FieldEvent, window, cx| match ev {
                    FieldEvent::Submit => ok(window, cx),
                    FieldEvent::Change => lacks.set(None),
                    _ => {}
                },
            )]
        };
        window.open_dialog(cx, move |dialog, _, cx| {
            let ok = ok.clone();
            let n = name.read(cx).text().trim().to_string();
            let problem = if n.is_empty() {
                None
            } else {
                doc.read(cx).style_name_problem(&n)
            };
            let mut row = div().flex().flex_wrap().gap_1p5().tools("looks", 1);
            for (i, (label, _, _)) in crate::document::styles::LOOKS.iter().enumerate() {
                let (looks, lacks) = (looks.clone(), lacks.clone());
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
                            lacks.set(None);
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
                        .child(text_input(&name).label("Name").invalid(problem.is_some()))
                        // (Input's own message reads under 4.5:1)
                        .when_some(problem, |d, p| {
                            d.child(div().px_1().text_xs().text_color(cx.theme().danger).child(p))
                        })
                        .child(field_label("Looks").mt_2())
                        .child(row)
                        .children(lacks.get().map(|what| {
                            div()
                                .debug_selector(|| "style-lacks".into())
                                .px_1()
                                .text_xs()
                                .text_color(cx.theme().danger)
                                .child(what)
                        }))
                        .child(
                            div()
                                .px_1()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("It is saved in the preamble as a macro: change it there to change every use."),
                        ),
                )
                .action(dialog::cancel("style-cancel"))
                .action(
                            Button::new("style-ok")
                                .label("Create")
                                .primary()
                                .disabled(problem.is_some())
                                .on_click(move |_, window, cx| ok(window, cx)),
                        )
        });
    }

    /// Table: a grid to size it, as in Word.
    fn table_menu(&self, enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.entity().downgrade();
        let face = widgets::big_button(
            "ins-table",
            "icons/table.svg",
            "Table",
            true,
            self.insert_compact(),
            enabled,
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
        let Some(doc) = self.ready_doc(window, cx) else {
            return;
        };
        let selected = doc.read(cx).selected_text();
        let text = cx.new(|cx| {
            TextField::new(window, cx)
                .placeholder("Text to show (optional)")
                .with_text(selected)
        });
        let url = cx.new(|cx| TextField::new(window, cx).placeholder("https://"));
        let ok: Rc<OnOk> = {
            let (doc, text, url) = (doc, text.clone(), url.clone());
            Rc::new(move |window, cx| {
                let (t, u) = (
                    text.read(cx).text().to_string(),
                    url.read(cx).text().to_string(),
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
                cx.subscribe_in(input, window, move |_, _, ev: &FieldEvent, window, cx| {
                    if matches!(ev, FieldEvent::Submit) {
                        ok(window, cx);
                    }
                })
            })
            .collect();
        window.open_dialog(cx, move |dialog, _, _| {
            let ok = ok.clone();
            dialog
                .title("Insert Link")
                .w(px(420.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(text_input(&url).label("Address"))
                        .child(text_input(&text).label("Text")),
                )
                .action(dialog::cancel("link-cancel"))
                .action(
                    Button::new("link-ok")
                        .label("Insert")
                        .primary()
                        .on_click(move |_, window, cx| ok(window, cx)),
                )
        });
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
            MatchMode::Fuzzy => title,
            MatchMode::Words => "Search",
        };
        let picker = Picker::new((placeholder, empty), mode, items, on_pick, window, cx);
        window.open_dialog(cx, move |dialog, window, _| {
            let dialog = dialog.title(title);
            if !matches!(mode, MatchMode::Words) {
                dialog
                    .bare()
                    .w(px(600.).min(window.viewport_size().width - px(32.)))
                    .child(picker.clone())
            } else {
                dialog.w(px(460.0)).child(picker.clone())
            }
        });
    }
}

// it finds elements by `debug_selector`, which gpui records in debug builds only
#[cfg(all(test, debug_assertions))]
mod tests {
    use super::super::search::tests::{project, untouched};
    use super::{WindowExt, Workspace};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{Context, TestAppContext, Window};

    /// The wheel goes past the selected row, which a redraw does not pull the list back to; the
    /// next key does.
    #[gpui_kit::test]
    fn the_wheel_leaves_the_selected_row(cx: &mut TestAppContext) {
        use gpui_kit::{ScrollDelta, ScrollEvent, point, px};
        let bib: String = (0..40)
            .map(|i| format!("@book{{key{i},title={{Book {i}}}}}\n"))
            .collect();
        let dir = project(
            "wheel",
            &[("main.tex", SRC.as_bytes()), ("refs.bib", bib.as_bytes())],
        );
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        ws.update_in(cx, |s, w, c| {
            let doc = s.doc().unwrap().clone();
            doc.update(c, |d, c| d.visit_offset(SRC.find("Hello").unwrap(), w, c));
            s.open_citation_picker(w, c)
        });
        let frames = |cx: &mut gpui_kit::VisualTestContext| {
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update(|window, cx| window.simulate_next_frame(cx));
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        frames(cx);
        let list = cx.debug_bounds("picker-list").unwrap();
        cx.simulate_event(ScrollEvent {
            position: list.center(),
            delta: ScrollDelta::Pixels(point(px(0.), px(-400.))),
            ..Default::default()
        });
        frames(cx);
        let row = cx.debug_bounds("picker-selected").unwrap();
        assert!(row.bottom() < list.top(), "{row:?} in {list:?}");
        cx.update(|window, cx| window.press("down", cx));
        frames(cx);
        let row = cx.debug_bounds("picker-selected").unwrap();
        assert!(row.top() >= list.top() && row.bottom() <= list.bottom());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// New Style says what it lacks, and keeps what is there.
    #[gpui_kit::test]
    fn a_new_style_says_what_it_lacks(cx: &mut TestAppContext) {
        let dir = project(
            "style",
            &[("main.tex", SRC.as_bytes()), ("one.tex", b"Words\n")],
        );
        // in a chapter it has no preamble to go into
        for (file, lacks) in [("main.tex", 2), ("one.tex", 3)] {
            let (ws, cx) = untouched(&dir, Some(file), cx);
            ws.update_in(cx, Workspace::open_style_dialog);
            let told = |cx: &mut gpui_kit::VisualTestContext, keys: &[&str]| {
                for key in keys {
                    match *key {
                        "keyterm" => cx.simulate_input(key),
                        _ => cx.update(|w, cx| w.press(key, cx)),
                    }
                    for _ in 0..2 {
                        cx.run_until_parked();
                        cx.update(|w, cx| w.simulate_next_frame(cx));
                        cx.update(|w, cx| w.draw(cx).clear(cx));
                    }
                }
                cx.debug_bounds("style-lacks").is_some()
            };
            assert!(!told(cx, &["shift"]));
            let steps: [&[&str]; 3] = [
                &["enter"],
                &["keyterm", "enter"],
                &["tab", "space", "shift-tab", "enter"],
            ];
            for (i, keys) in steps.iter().enumerate() {
                assert_eq!(told(cx, keys), i < lacks, "{file} {i}");
                assert_eq!(cx.update(|w, cx| w.has_active_dialog(cx)), i < lacks);
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// With nowhere in the text for it, nothing is asked for, and it says what to do.
    #[gpui_kit::test]
    fn nothing_opens_without_a_place_for_it(cx: &mut TestAppContext) {
        let dir = project("nowhere", &[("main.tex", SRC.as_bytes()), ("a.txt", b"")]);
        // (an rtex would have its own to say)
        crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
        type Open = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);
        let opens: [Open; 7] = [
            Workspace::open_link_dialog,
            Workspace::open_reference_picker,
            Workspace::open_citation_picker,
            Workspace::symbols,
            |s, w, c| s.with_doc(c, |d, c| d.insert_math(w, c)),
            |s, w, c| s.with_doc(c, |d, c| d.insert_display_math(w, c)),
            |s, w, c| s.with_doc(c, |d, c| d.insert_footnote(w, c)),
        ];
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        for (i, open) in opens.iter().enumerate() {
            ws.update_in(cx, |s, w, c| {
                s.with_doc(c, |d, _| d.forget_layout());
                open(s, w, c)
            });
            cx.run_until_parked();
            assert!(!cx.update(|w, cx| w.has_active_dialog(cx)), "{i}");
            cx.read(|cx| {
                let d = ws.read(cx).doc().unwrap().read(cx);
                assert_eq!(
                    (d.status.as_str(), d.source.as_str()),
                    ("Click in the text first", SRC)
                );
            });
            ws.update(cx, |s, c| s.with_doc(c, |d, _| d.status.clear()));
        }
        // nor in a file that is no document
        ws.update_in(cx, |s, w, c| s.open("a.txt".into(), w, c));
        for open in &opens[..4] {
            ws.update_in(cx, open);
            assert!(!cx.update(|w, cx| w.has_active_dialog(cx)));
            ws.update(cx, |s, _| {
                assert!(!std::mem::take(&mut s.status).is_empty())
            });
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    const SRC: &str = "\\documentclass{article}\n\\begin{document}\nHello\n\n\\section{One}\\label{sec:one}\nWords\n\n\\section{Two}\\label{sec:two}\nMore\n\\bibliography{refs}\n\\end{document}\n";

    /// What a dialog writes, byte for byte: how it is opened, what is typed or pressed (or, after
    /// an @, clicked), what that adds to the preamble and what it puts at the caret.
    #[gpui_kit::test]
    fn dialogs_write_the_same_latex(cx: &mut TestAppContext) {
        type Open = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);
        type Case = (Open, &'static [&'static str], &'static str, &'static str);
        let cases: &[Case] = &[
            (
                Workspace::open_link_dialog,
                &["https://a.b/c_d?e=1%2", "tab", "50% off_", "enter"],
                "\\usepackage{hyperref}\n",
                "\\href{https://a.b/c_d?e=1\\%2}{50\\% off\\_}",
            ),
            (
                Workspace::open_reference_picker,
                &["down", "enter"],
                "",
                "Section~\\ref{sec:two}",
            ),
            (
                Workspace::open_reference_picker,
                &["one", "enter"],
                "",
                "Section~\\ref{sec:one}",
            ),
            (
                Workspace::open_citation_picker,
                &["fourier", "down", "up", "down", "enter"],
                "",
                "\\cite{b}",
            ),
            (Workspace::open_citation_picker, &["escape"], "", ""),
            (
                Workspace::symbols,
                &["therefore", "enter"],
                "\\usepackage{amssymb}\n",
                "$\\therefore$",
            ),
            (
                Workspace::open_style_dialog,
                &[
                    "keyterm", "tab", "space", "tab", "tab", "tab", "tab", "tab", "tab", "tab",
                    "enter",
                ],
                "\\newcommand{\\keyterm}[1]{\\textbf{#1}}\n",
                "",
            ),
            (
                Workspace::header_editor,
                &["Head \\& tail", "tab", "Foot", "enter"],
                "\\usepackage{fancyhdr}\n\\pagestyle{fancy}\n\\fancyhf{}\n\\fancyhead[C]{Head \\& tail}\n\\renewcommand{\\headrulewidth}{0pt}\n\\fancyfoot[C]{\\thepage}\n\\fancyfoot[L]{Foot}\n",
                "",
            ),
            (
                |s, w, c| s.designer(true, w, c),
                &["@drawing-save"],
                "\\usepackage{pgfplots}\n",
                r#"\begin{tikzpicture}
\begin{axis}[width=10cm,height=6cm,xlabel={x},ylabel={y},grid=major,xmin=-0.4,xmax=4.4,ymin=-0.5,ymax=5.5]
\addplot[blue,thick,mark=*] coordinates {
  (0,1)
  (1,3)
  (2,2)
  (3,5)
  (4,4)
};
\end{axis}
\end{tikzpicture}
% RTD drawing {"plot":true,"tool":"Line","nodes":[{"pos":[0.0,1.0],"kind":"Line","label":""},{"pos":[1.0,3.0],"kind":"Line","label":""},{"pos":[2.0,2.0],"kind":"Line","label":""},{"pos":[3.0,5.0],"kind":"Line","label":""},{"pos":[4.0,4.0],"kind":"Line","label":""}],"edges":[],"x":"x","y":"y","grid":true}

"#,
            ),
            (
                |s, w, c| s.designer(false, w, c),
                &["@drawing-sheet", "@drawing-save"],
                "\\usepackage{tikz}\n",
                r#"\begin{tikzpicture}
\node[draw=blue!70!black,fill=blue!6,minimum height=0.8cm,rectangle,minimum width=1.5cm] (v0) at (5,2.5) {A};
\end{tikzpicture}
% RTD drawing {"plot":false,"tool":"Box","nodes":[{"pos":[5.0,2.5],"kind":"Box","label":"A"}],"edges":[],"x":"x","y":"y","grid":true}

"#,
            ),
            // it shows the workspace's own figures, which it could not read while that is drawn
            (Workspace::performance_dialog, &["enter"], "", ""),
        ];
        let dir = project("dialogs", &[]);
        for (i, (open, keys, preamble, inserted)) in cases.iter().enumerate() {
            std::fs::write(dir.join("main.tex"), SRC).unwrap();
            let bib =
                "@book{a,author={Fourier}}\n@book{b,author={Fourier}}\n@book{c,author={Euler}}\n";
            std::fs::write(dir.join("refs.bib"), bib).unwrap();
            let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
            ws.update_in(cx, |s, w, c| {
                let doc = s.doc().unwrap().clone();
                doc.update(c, |d, c| d.visit_offset(SRC.find("Hello").unwrap(), w, c));
                open(s, w, c)
            });
            cx.run_until_parked();
            // the frame that hands it the keys
            cx.update(|window, cx| window.simulate_next_frame(cx));
            for key in *keys {
                match key.strip_prefix('@') {
                    Some(id) => {
                        let at = cx.debug_bounds(id).unwrap().center();
                        cx.simulate_click(at, Default::default());
                    }
                    None if ["tab", "enter", "escape", "down", "up", "space"].contains(key) => {
                        cx.update(|window, cx| window.press(key, cx))
                    }
                    None => cx.simulate_input(key),
                }
                cx.run_until_parked();
            }
            assert!(
                !cx.update(|window, cx| window.has_active_dialog(cx)),
                "dialog {i} is open"
            );
            let source = cx.read(|cx| ws.read(cx).doc().unwrap().read(cx).source.clone());
            assert_eq!(
                // a block goes after a blank line while the paragraphs are not known: without rtex
                source.replace("{document}\n\n\n", "{document}\n"),
                SRC.replace(
                    "\\begin{document}",
                    &format!("{preamble}\\begin{{document}}")
                )
                .replace("Hello", &format!("{inserted}Hello")),
                "dialog {i}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
