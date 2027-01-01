// What can be added to a document as a block, and the menu that offers it: opened by the + on the
// pages, by / in an empty paragraph, or by its command, under the empty block it is about. A search
// field has the keys; ↑ and ↓ move, Enter or Tab takes a row, Escape goes back.
// (beui's Command Palette is a window over everything, and finds the starts of words only.)
use super::*;
use crate::ui::controls::text_input;
use crate::ui::saved_blocks::saved_blocks;
use crate::ui::table_size::{table_size, table_size_of};
use beui::field::{Field as TextField, FieldEvent};
use beui::motion::{Ease, Transition, animated, reduced_motion};
use beui::overlay::Align;
use beui::popover::MorphPopover;
use document::{format::Style, insert::Place};

/// Something to add, as the menus name it.
pub(super) struct Item {
    pub(super) name: &'static str,
    pub(super) icon: &'static str,
    /// Other names it is found by.
    words: &'static str,
    pub(super) what: What,
}

/// What an item adds.
pub(super) enum What {
    /// A block typed on the page: its source around the text, what an empty one says after its
    /// mark, how far in it starts and how big it is (of the text's size).
    Text {
        around: (&'static str, &'static str),
        hint: (&'static str, &'static str),
        indent: f64,
        scale: f64,
    },
    /// Text taken as it is, typed in a box: its source around it.
    Plain((&'static str, &'static str)),
    /// A formula of its own, in the formula editor: its source around it.
    Equation((&'static str, &'static str)),
    /// A table, once its size is picked.
    Table,
    /// Source as it is.
    Tex(&'static str),
    /// The workspace's own dialog: a file, a drawing.
    Ask(fn() -> Box<dyn Action>),
}

const fn text(
    name: &'static str,
    icon: &'static str,
    words: &'static str,
    around: (&'static str, &'static str),
    hint: (&'static str, &'static str),
    (indent, scale): (f64, f64),
) -> Item {
    Item {
        name,
        icon,
        words,
        what: What::Text {
            around,
            hint,
            indent,
            scale,
        },
    }
}

/// A plain paragraph.
pub(super) const TEXT: Item = text(
    "Paragraph",
    "icons/pilcrow.svg",
    "text",
    ("", ""),
    ("", "Type, or press / to add"),
    (0.0, 1.0),
);

/// A numbered equation's source around it.
pub(super) const EQUATION: (&str, &str) = ("\\begin{equation}\n  ", "\n\\end{equation}");

/// The paper's abstract and its keywords, once their place is found.
pub(super) static ABSTRACT: Item = text(
    "Abstract",
    "icons/text-initial.svg",
    "summary",
    ("", ""),
    ("", "Abstract"),
    (0.0, 1.0),
);
pub(super) static KEYWORDS: Item = text(
    "Keywords",
    "icons/tags.svg",
    "index terms",
    ("", ""),
    ("", "Keywords, with commas between them"),
    (0.0, 1.0),
);

/// Everything that can be added, as often as a paper needs it.
pub(super) const ITEMS: &[Item] = &[
    TEXT,
    Item {
        name: "Equation",
        icon: "icons/sigma.svg",
        words: "formula math",
        what: What::Equation(EQUATION),
    },
    Item {
        name: "Unnumbered Equation",
        icon: "icons/sigma.svg",
        words: "display math formula",
        what: What::Equation(("\\[\n  ", "\n\\]")),
    },
    Item {
        name: "Picture",
        icon: "icons/image.svg",
        words: "figure image photo includegraphics",
        what: What::Ask(|| Box::new(InsertPicture)),
    },
    Item {
        name: "Table",
        icon: "icons/table.svg",
        words: "tabular grid",
        what: What::Table,
    },
    text(
        "Section",
        "icons/heading-1.svg",
        "heading title",
        ("\\section{", "}"),
        ("", "Section title"),
        (0.0, 1.44),
    ),
    text(
        "Subsection",
        "icons/heading-2.svg",
        "subheading heading title",
        ("\\subsection{", "}"),
        ("", "Subsection title"),
        (0.0, 1.2),
    ),
    Item {
        what: What::Ask(|| Box::new(InsertAbstract)),
        ..ABSTRACT
    },
    Item {
        what: What::Ask(|| Box::new(InsertKeywords)),
        ..KEYWORDS
    },
    text(
        "Bulleted List",
        "icons/list.svg",
        "itemize points",
        ("\\begin{itemize}\n  \\item ", "\n\\end{itemize}"),
        ("•", "List item"),
        (2.5, 1.0),
    ),
    text(
        "Numbered List",
        "icons/list-ordered.svg",
        "enumerate steps",
        ("\\begin{enumerate}\n  \\item ", "\n\\end{enumerate}"),
        ("1.", "List item"),
        (2.5, 1.0),
    ),
    text(
        "Quote",
        "icons/text-quote.svg",
        "quotation citation",
        ("\\begin{quote}\n", "\n\\end{quote}"),
        ("", "Quote"),
        (2.5, 1.0),
    ),
    Item {
        name: "Code",
        icon: "icons/code.svg",
        words: "verbatim listing program",
        what: What::Plain(("\\begin{verbatim}\n", "\n\\end{verbatim}")),
    },
    Item {
        name: "Graph",
        icon: "icons/chart-line.svg",
        words: "plot chart pgfplots",
        what: What::Ask(|| Box::new(InsertGraph)),
    },
    Item {
        name: "Diagram",
        icon: "icons/shapes.svg",
        words: "tikz drawing flowchart",
        what: What::Ask(|| Box::new(InsertDiagram)),
    },
    Item {
        name: "Page Break",
        icon: "icons/separator-horizontal.svg",
        words: "newpage",
        what: What::Tex("\\newpage"),
    },
];

impl Item {
    pub(super) fn is(&self, other: &Item) -> bool {
        self.name == other.name
    }

    pub(super) fn around(&self) -> (&'static str, &'static str) {
        match self.what {
            What::Text { around, .. } | What::Plain(around) => around,
            _ => ("", ""),
        }
    }

    pub(super) fn hint(&self) -> (&'static str, &'static str) {
        match self.what {
            What::Text { hint, .. } => hint,
            _ => ("", ""),
        }
    }

    pub(super) fn indent(&self) -> f64 {
        match self.what {
            What::Text { indent, .. } => indent,
            _ => 0.0,
        }
    }

    pub(super) fn scale(&self) -> f64 {
        match self.what {
            What::Text { scale, .. } => scale,
            _ => 1.0,
        }
    }

    /// The block a formatting command makes of an empty one.
    fn formatted(op: &FormatOp) -> Option<&'static Item> {
        let open = match op {
            FormatOp::Style(Style::Normal) => return Some(&TEXT),
            FormatOp::Style(Style::Heading(cmd)) => format!("\\{cmd}{{"),
            FormatOp::Style(Style::Quote) => "\\begin{quote}".into(),
            FormatOp::List(env) => format!("\\begin{{{env}}}"),
            _ => return None,
        };
        ITEMS.iter().find(|i| i.around().0.starts_with(&open))
    }

    /// What the ribbon shows as on in an empty one.
    pub(super) fn shown(&self) -> RibbonState {
        let is = |op| Item::formatted(&op).is_some_and(|i| i.is(self));
        let mut list = ["itemize", "enumerate"].into_iter();
        let style = ["section", "subsection"].map(Style::Heading);
        let mut style = style.into_iter().chain([Style::Quote, Style::Normal]);
        RibbonState {
            list: list.find(|env| is(FormatOp::List(env))).map(String::from),
            style: style.find(|s| is(FormatOp::Style(*s))),
            ..Default::default()
        }
    }

    /// About the space LaTeX leaves over and under it, of its own size.
    pub(super) fn air(&self) -> (f64, f64) {
        match self.what {
            What::Text { scale, .. } if scale > 1.0 => (1.1, 0.2),
            What::Text { indent, .. } if indent > 0.0 => (0.8, 0.8),
            _ => (0.0, 0.0),
        }
    }

    /// Whether it can go at `place`: a heading or a page break not inside a quote or a box. (What
    /// has to be at the top level, a figure or a table, goes after what `place` is in.)
    pub(super) fn fits(&self, src: &str, place: &Place) -> bool {
        let anywhere = match self.what {
            What::Text { around, .. } => !around.0.contains("section{"),
            What::Tex(_) => false,
            _ => true,
        };
        anywhere || place.top_level(src)
    }
}

/// How high a row is, and the most of the list shown, in px.
const ROW: f32 = 34.0;
const PAD: f32 = 6.0;
const LIST: f32 = 7.5 * ROW + PAD;

/// The menu, open.
pub(super) struct InsertMenu {
    doc: WeakEntity<Doc>,
    search: Entity<TextField>,
    items: Vec<&'static Item>,
    /// The user's saved blocks: name, source and packages.
    saved: Vec<(String, String, Vec<String>)>,
    /// The row the keys are on, among those that match.
    at: usize,
    scroll: ScrollHandle,
    /// Picking a table's size: its rows and columns, to type.
    table: Option<[Entity<TextField>; 2]>,
    /// The caret to go back to when nothing is taken.
    back: Option<Caret>,
    /// A / typed in the text opened it: going back leaves what was typed.
    slash: bool,
    _subs: Vec<Subscription>,
}

/// A row of the menu: something the app adds, or a block of the user's.
#[derive(Clone, Copy)]
enum Row {
    Item(&'static Item),
    Saved(usize),
}

impl InsertMenu {
    fn name(&self, row: Row) -> SharedString {
        match row {
            Row::Item(item) => item.name.into(),
            Row::Saved(i) => self.saved[i].0.clone().into(),
        }
    }

    /// The rows for what is typed: those a word of which begins with it first.
    fn rows(&self, cx: &App) -> Vec<Row> {
        let typed = self.search.read(cx).text().trim().to_lowercase();
        let items = self.items.iter().map(|i| Row::Item(i));
        let all = items.chain((0..self.saved.len()).map(Row::Saved));
        let mut found: Vec<(usize, Row)> = all
            .filter_map(|row| {
                let name = self.name(row).to_lowercase();
                let words = match row {
                    Row::Item(item) => item.words,
                    Row::Saved(_) => "",
                };
                let starts = |s: &str| s.split_whitespace().any(|w| w.starts_with(&typed));
                let rank = [
                    name.starts_with(&typed),
                    starts(&name),
                    starts(words),
                    name.contains(&typed) || words.contains(&typed),
                ];
                Some((rank.iter().position(|r| *r)?, row))
            })
            .collect();
        found.sort_by_key(|f| f.0);
        found.into_iter().map(|f| f.1).collect()
    }

    /// The row the keys are on taken.
    fn take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        if let Some(row) = rows.get(self.at) {
            self.pick(*row, window, cx);
        }
    }

    fn pick(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        let saved = match row {
            Row::Item(_) => None,
            Row::Saved(i) => Some(self.saved.swap_remove(i)),
        };
        let doc = self.doc.clone();
        // (the document closes the menu, which is being updated)
        window.defer(cx, move |window, cx| {
            let _ = doc.update(cx, |d, cx| match (row, saved) {
                (Row::Item(item), _) => d.take_item(item, window, cx),
                (_, Some((_, tex, packages))) => {
                    d.close_menu(window, cx);
                    let packages: Vec<&str> = packages.iter().map(String::as_str).collect();
                    d.insert_block(&tex, &packages, cx);
                }
                _ => {}
            });
        });
    }

    /// Nothing taken: `typed` stays as text after a /.
    fn cancel(&self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let typed = format!("/{}", self.search.read(cx).text());
        let doc = self.doc.clone();
        window.defer(cx, move |window, cx| {
            let _ = doc.update(cx, |d, cx| {
                d.cancel_menu(keep.then_some(&typed), window, cx)
            });
        });
    }

    /// The size to pick a table by instead of the list, its first field with the keys.
    fn ask_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut field = || cx.new(|cx| TextField::new(window, cx).with_text("3"));
        let fields = [field(), field()];
        for f in &fields {
            self._subs.push(
                cx.subscribe_in(f, window, |m, _, ev: &FieldEvent, window, cx| {
                    if matches!(ev, FieldEvent::Submit)
                        && let Some([rows, cols]) = &m.table
                        && let Some(size) = table_size_of(rows, cols, cx)
                    {
                        let doc = m.doc.clone();
                        window.defer(cx, move |window, cx| {
                            let _ = doc.update(cx, |d, cx| d.take_table(size, window, cx));
                        });
                    }
                }),
            );
        }
        fields[0].update(cx, |f, cx| f.select_all(cx));
        crate::ui::controls::focus(&fields[0], window, cx);
        self.table = Some(fields);
        cx.notify();
    }

    fn row(&self, i: usize, row: Row, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let name = self.name(row);
        let icon = match row {
            Row::Item(item) => item.icon,
            Row::Saved(_) => "icons/library.svg",
        };
        div()
            .id(("insert", i))
            .debug_selector({
                let name = name.clone();
                move || format!("insert-{name}")
            })
            .role(Role::ListBoxOption)
            .aria_label(name.clone())
            .aria_selected(i == self.at)
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .h(px(ROW))
            .px_3()
            .rounded_lg()
            .cursor_pointer()
            .text_sm()
            .child(
                Icon::default()
                    .path(icon)
                    .size(px(16.0))
                    .flex_none()
                    .text_color(theme.muted_foreground),
            )
            .child(div().min_w_0().truncate().child(name))
            .on_mouse_move(cx.listener(move |m, _, _, cx| {
                if m.at != i {
                    m.at = i;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |m, _, window, cx| m.pick(row, window, cx)))
            .into_any_element()
    }
}

impl Render for InsertMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some([rows, cols]) = self.table.clone() {
            let (picked, doc) = (self.doc.clone(), self.doc.clone());
            let size = table_size(
                Rc::new(move |window, cx| {
                    let _ = doc.update(cx, |d, cx| d.close_menu(window, cx));
                }),
                rows,
                cols,
                Rc::new(move |size, window, cx| {
                    let _ = picked.update(cx, |d, cx| d.take_table(size, window, cx));
                }),
                window,
                cx,
            );
            return div().p_3().child(size);
        }
        let theme = cx.theme().clone();
        let rows = self.rows(cx);
        self.at = self.at.min(rows.len().saturating_sub(1));
        let glide = match reduced_motion(cx) {
            true => Transition::NONE,
            false => Transition::tween(0.15, Ease::OUT),
        };
        let fill = animated("fill", self.at as f32 * ROW + PAD, glide, window, cx);
        let list = div()
            .id("insert-list")
            .role(Role::ListBox)
            .relative()
            .flex()
            .flex_col()
            .max_h(px(LIST))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(px(PAD));
        let list = match rows.is_empty() {
            true => list.child(
                div()
                    .px_3()
                    .py_2()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("Nothing matches"),
            ),
            false => list
                .children(
                    rows.iter()
                        .enumerate()
                        .map(|(i, row)| self.row(i, *row, cx)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(PAD))
                        .right(px(PAD))
                        .top(px(fill))
                        .h(px(ROW))
                        .rounded_lg()
                        .bg(theme.foreground.opacity(0.06)),
                ),
        };
        div()
            .w(px(264.0))
            .debug_selector(|| "insert-menu".into())
            .flex()
            .flex_col()
            .key_context("InsertMenu")
            .on_action(cx.listener(|m, _: &Indent, window, cx| m.take(window, cx)))
            .capture_key_down(cx.listener(|m, ev: &KeyDownEvent, window, cx| {
                let n = m.rows(cx).len();
                match ev.keystroke.key.as_str() {
                    "down" if n > 0 => m.at = (m.at + 1) % n,
                    "up" if n > 0 => m.at = (m.at + n - 1) % n,
                    // the / itself goes
                    "backspace" if m.search.read(cx).text().is_empty() => {
                        m.cancel(false, window, cx)
                    }
                    _ => return,
                }
                m.scroll.scroll_to_item(m.at);
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                div()
                    .p(px(PAD))
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        text_input(&self.search)
                            .aria_label("What to add")
                            .left_icon(Icon::default().path("icons/search.svg").size(px(14.0))),
                    ),
            )
            .child(list)
    }
}

impl Doc {
    /// What can be added at `spot`.
    pub(super) fn insert_items(&self, spot: Spot) -> Vec<&'static Item> {
        match self.place(spot) {
            Some((place, _)) => self.items_at(&place),
            None => vec![],
        }
    }

    fn items_at(&self, place: &Place) -> Vec<&'static Item> {
        let fits = |i: &&Item| i.fits(&self.source, place);
        ITEMS.iter().filter(fits).collect()
    }

    /// `item` added at `spot`: the caret in an empty one to type in, or its panel, size, file or
    /// drawing asked for first. One undo step once there is something in it, none before.
    pub(super) fn insert_item(
        &mut self,
        item: &'static Item,
        spot: Spot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.at_spot(spot, window, cx, move |d, window, cx| {
            d.take_item(item, window, cx)
        });
    }

    /// The menu of what can be added at `spot`, under the empty block there.
    pub(super) fn add_at(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(window, cx);
        let back = self.caret.take();
        self.at_spot(spot, window, cx, move |d, window, cx| {
            d.open_menu(back, false, window, cx)
        });
    }

    /// The menu for a new block after the caret's, or the selected ones; with neither, in the
    /// middle of what is on screen.
    pub(super) fn add_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_front() {
            self.drop_blank(cx);
        }
        if self.in_blank() {
            return self.open_menu_here(false, window, cx);
        }
        let at = match (self.selection(), &self.caret) {
            (Some((_, last)), _) => Some(last),
            (None, Some(c)) => self.block_of(c.off),
            (None, None) => None,
        };
        let spot = at.map(Spot::Below).or_else(|| self.middle_of_view());
        let end = self.blocks.len().saturating_sub(1);
        let spot = spot.unwrap_or(Spot::Below(end));
        self.add_at(spot, window, cx);
    }

    /// A / typed at the caret: the menu, in an empty paragraph; false anywhere else.
    pub(super) fn slash(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(c) = self.caret.as_ref().filter(|c| c.anchor.is_none()) else {
            return false;
        };
        if let Some(b) = &c.blank {
            let plain = b.item.is(&TEXT);
            if plain {
                self.open_menu_here(true, window, cx);
            }
            return plain;
        }
        let off = c.off;
        // (a stale map could put it inside a word; there / is a slash)
        let Some(place) = Place::empty(&self.source, off).filter(|_| self.tracking.is_none())
        else {
            return false;
        };
        let back = self.caret.take();
        self.enter_blank(place, false, cx);
        self.open_menu(back, true, window, cx);
        true
    }

    /// The menu on the empty block the caret is in.
    fn open_menu_here(&mut self, slash: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.caret.as_ref() else { return };
        let mut back = Caret::at(c.off);
        back.blank.clone_from(&c.blank);
        self.open_menu(Some(back), slash, window, cx);
    }

    fn open_menu(
        &mut self,
        back: Option<Caret>,
        slash: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(blank) = self.caret.as_ref().and_then(|c| c.blank.as_ref()) else {
            return;
        };
        let items = self.items_at(&blank.place);
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("What to add"));
        crate::ui::controls::focus(&search, window, cx);
        let doc = cx.weak_entity();
        let menu = cx.new(|cx| {
            let changed = |m: &mut InsertMenu,
                           _: &Entity<TextField>,
                           ev: &FieldEvent,
                           window: &mut Window,
                           cx: &mut Context<InsertMenu>| match ev {
                FieldEvent::Submit => m.take(window, cx),
                FieldEvent::Change => {
                    m.at = 0;
                    m.scroll.scroll_to_item(0);
                    // words, not the name of something to add
                    if m.slash && m.search.read(cx).text().ends_with(' ') && m.rows(cx).is_empty() {
                        m.cancel(true, window, cx);
                    }
                    cx.notify();
                }
                _ => {}
            };
            InsertMenu {
                doc,
                _subs: vec![cx.subscribe_in(&search, window, changed)],
                search,
                items,
                saved: saved_blocks(),
                at: 0,
                scroll: ScrollHandle::new(),
                table: None,
                back,
                slash,
            }
        });
        self.insert_menu = Some(menu);
        cx.notify();
    }

    /// A formatting command in an empty block: a style or a list makes it one of those (a list's
    /// again, a paragraph); the rest is for text.
    pub(super) fn format_blank(&mut self, op: &FormatOp, cx: &mut Context<Self>) {
        let item = Item::formatted(op).filter(|_| !self.in_front());
        if let Some(b) = self.caret.as_mut().and_then(|c| c.blank.as_mut())
            && let Some(item) = item.filter(|i| i.fits(&self.source, &b.place))
        {
            let again = matches!(op, FormatOp::List(_)) && b.item.is(item);
            b.item = if again { &TEXT } else { item };
        } else {
            self.status = "Type the text first, then format it".into();
        }
        cx.notify();
    }

    /// The menu gone, the keys back on the pages.
    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_menu = None;
        self.focus.focus(window, cx);
        self.restart_blink(cx);
        cx.notify();
    }

    /// The menu gone with nothing taken, the caret back where it was; `typed` (a / and what
    /// followed) is text after all.
    fn cancel_menu(&mut self, typed: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.insert_menu.clone() else {
            return;
        };
        let (back, slash) = menu.update(cx, |m, _| (m.back.take(), m.slash));
        self.caret = back;
        self.close_menu(window, cx);
        if let Some(typed) = typed.filter(|_| slash) {
            self.type_text(typed, false, cx);
        }
    }

    /// The menu gone at a press elsewhere, before what that does.
    pub(super) fn leave_insert_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = &self.insert_menu {
            let typed = format!("/{}", menu.read(cx).search.read(cx).text());
            self.cancel_menu(Some(&typed), window, cx);
        }
    }

    /// `item` in the empty block at the caret.
    fn take_item(&mut self, item: &'static Item, window: &mut Window, cx: &mut Context<Self>) {
        match item.what {
            What::Table => {
                if self.insert_menu.is_none() {
                    self.open_menu_here(false, window, cx);
                }
                if let Some(menu) = self.insert_menu.clone() {
                    menu.update(cx, |m, cx| m.ask_size(window, cx));
                }
            }
            What::Text { .. } | What::Plain(_) => {
                if let Some(b) = self.caret.as_mut().and_then(|c| c.blank.as_mut()) {
                    b.item = item;
                }
                self.close_menu(window, cx);
                if matches!(item.what, What::Plain(_)) {
                    self.edit_tex_at_caret("", window, cx);
                }
            }
            What::Equation(around) => {
                self.close_menu(window, cx);
                self.insert_formula(around, window, cx);
            }
            What::Tex(tex) => {
                self.close_menu(window, cx);
                self.insert_block(tex, &[], cx);
            }
            What::Ask(action) => {
                self.close_menu(window, cx);
                window.dispatch_action(action(), cx);
            }
        }
    }

    /// A table of `size` (rows, columns) in the empty block at the caret, the first cell's text
    /// selected.
    fn take_table(&mut self, size: (usize, usize), window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(window, cx);
        self.insert_table(size.0, size.1, cx);
        const FIRST: &str = "Column 1";
        if let Some(c) = self.caret.as_mut()
            && self.source[..c.off].ends_with(FIRST)
        {
            c.anchor = Some(c.off - FIRST.len());
        }
    }

    /// From where to where (sp) the menu leaves the page free: the empty block and the paragraph it
    /// is beside, or that one's nearest line when it goes on for long.
    fn clear_of_menu(&self, r: &Room) -> (f64, f64) {
        let blank = self.caret.as_ref().and_then(|c| c.blank.as_ref());
        let above = blank.is_some_and(|b| b.above);
        // a line's near and far edge, away from the empty block
        let away = |b: &[f64; 4]| match above {
            true => (b[1] - r.cut, b[3] - r.cut),
            false => (r.cut - b[3], r.cut - b[1]),
        };
        let rows = self.blocks.rows_on(r.page);
        let lines = rows
            .iter()
            .filter(|(_, b)| b[2] > r.cover.0 && b[0] < r.cover.1)
            .map(|(bi, b)| (bi, away(b)))
            .filter(|(_, (near, _))| *near >= 0.0);
        let first = lines.clone().min_by(|a, b| a.1.0.total_cmp(&b.1.0));
        let far = first.map_or(0.0, |(bi, (_, line))| {
            let own = lines.filter(|l| l.0 == bi).map(|l| l.1.1);
            let whole = own.fold(line, f64::max);
            if page_px(whole, self.zoom) <= 48.0 {
                whole
            } else {
                line
            }
        });
        let (top, bottom) = (r.base - r.size, r.base + 0.3 * r.size);
        match above {
            true => (top, bottom.max(r.cut + r.gap + far)),
            false => (top.min(r.cut - far), bottom),
        }
    }

    /// The menu under the empty block on page `n`, or over it with no room there.
    pub(super) fn render_insert_menu(&self, n: u32) -> Option<AnyElement> {
        let menu = self.insert_menu.clone()?;
        let r = self.blank_room().filter(|r| r.page == n)?;
        let zoomed = |v: f64| page_px(v, self.zoom);
        let (top, bottom) = self.clear_of_menu(&r);
        let (over, height) = (menu.downgrade(), px(zoomed(bottom - top)));
        let popover = MorphPopover::new("insert-menu")
            .open(true)
            .align(Align::Start)
            .side_offset(px(4.0))
            .aria_label("Add a block")
            .on_open_change(move |open, window, cx| {
                if !open {
                    let _ = over.update(cx, |m, cx| m.cancel(true, window, cx));
                }
            })
            .trigger(move |_, _, _| div().w(px(1.0)).h(height))
            .content(move |_, _, _| crate::ui::tab::region("Add a block").child(menu));
        Some(
            div()
                .absolute()
                .left(px(zoomed(r.x)))
                .top(px(zoomed(top)))
                .child(popover)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::text::Source;
    use super::super::typing::tests::typeset;
    use super::super::{AppSettings, Doc, FormatOp, Spot, e2e};
    use super::{ITEMS, Item, Style, TEXT, What};
    use crate::document::element::Kind;
    use crate::engine::{ByteRange, Span};
    use crate::ui::dialog::window_root;
    use gpui_kit::{
        AppContext as _, ClipboardItem, Context, Entity, EntityInputHandler, Focusable, Image,
        ImageFormat, IntoElement, ParentElement as _, Render, TestAppContext, VisualTestContext,
        Window,
    };
    use gpui_kit::{component::Root, test::TestWindowExt as _};

    /// The document in a window with the app's own Tab.
    struct Shown(Entity<Doc>);

    impl Render for Shown {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            window_root(cx).child(self.0.clone())
        }
    }

    pub(in crate::ui::editor) const HEAD: &str = "\\documentclass{article}\n\\begin{document}\n";
    pub(in crate::ui::editor) const TAIL: &str = "\n\\end{document}\n";

    /// A document of `paragraphs` without rtex, its blocks known.
    pub(in crate::ui::editor) fn doc<'a>(
        name: &str,
        text: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Doc>, &'a mut VisualTestContext) {
        let dir = std::env::temp_dir().join(format!("rtd-add-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.tex"), format!("{HEAD}{text}{TAIL}")).unwrap();
        std::fs::write(dir.join("my pic.png"), e2e::PNG).unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let mut doc = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let main = "main.tex".into();
            let view = cx.new(|cx| {
                // (set aside, then not: no engine is started)
                let mut d = Doc::load(dir, main, Default::default(), true, window, cx);
                d.deferred = false;
                spans(&mut d);
                d
            });
            doc = Some(view.clone());
            Root::new(cx.new(|_| Shown(view)), window, cx)
        });
        let doc = doc.unwrap();
        (doc, cx)
    }

    /// The blocks as rtex would tell them: what blank lines are around.
    fn spans(d: &mut Doc) {
        let body = HEAD.len()..d.source.find(TAIL).unwrap();
        let mut at = body.start;
        let spans = d.source[body]
            .split("\n\n")
            .enumerate()
            .map(|(i, p)| {
                let range = ByteRange {
                    start: at,
                    end: at + p.len(),
                };
                at += p.len() + 2;
                Span {
                    id: i as u64,
                    kind: "Body".into(),
                    range,
                }
            })
            .collect();
        d.blocks.take_spans(spans);
        d.blocks.rebuild(&d.source, &d.preview);
    }

    fn item(name: &str) -> &'static Item {
        ITEMS.iter().find(|i| i.name == name).unwrap()
    }

    /// Every item at the start, in the middle and at the end of a document: the source it makes,
    /// byte for byte, in one undo step; and nothing before there is something in it.
    #[gpui_kit::test]
    fn each_item_writes_clean_latex(cx: &mut TestAppContext) {
        let table = "\\begin{table}[htbp]\n  \\centering\n  \\caption{Table}\n  \\label{tab:1}\n  \\medskip\n  \\begin{tabular}{l}\n    \\toprule\n    Column 1 \\\\\n    \\midrule\n     \\\\\n    \\bottomrule\n  \\end{tabular}\n\\end{table}";
        let figure = "\\begin{figure}[htbp]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{my pic.png}\n  \\caption{my pic}\n  \\label{fig:my-pic}\n\\end{figure}";
        let written: &[(&str, &str)] = &[
            ("Paragraph", "50\\% \\& more"),
            ("Section", "\\section{50\\% \\& more}"),
            ("Subsection", "\\subsection{50\\% \\& more}"),
            (
                "Bulleted List",
                "\\begin{itemize}\n  \\item 50\\% \\& more\n\\end{itemize}",
            ),
            (
                "Numbered List",
                "\\begin{enumerate}\n  \\item 50\\% \\& more\n\\end{enumerate}",
            ),
            ("Quote", "\\begin{quote}\n50\\% \\& more\n\\end{quote}"),
            ("Equation", "\\begin{equation}\n  a % b\n\\end{equation}"),
            ("Unnumbered Equation", "\\[\n  a % b\n\\]"),
            ("Code", "\\begin{verbatim}\na % b\n\\end{verbatim}"),
            ("Page Break", "\\newpage"),
            ("Table", table),
            ("Picture", figure),
            ("Graph", "\\begin{tikzpicture}\\end{tikzpicture}"),
            ("Diagram", "\\begin{tikzpicture}\\end{tikzpicture}"),
        ];
        // (the abstract and the keywords have places of their own: workspace/paper.rs)
        assert_eq!(written.len() + 2, ITEMS.len());
        let (doc, cx) = doc("each", "One.\n\nTwo.", cx);
        let base = cx.read(|cx| doc.read(cx).source.clone());
        for (name, tex) in written {
            let packages = match *name {
                "Picture" => "\\usepackage{graphicx}\n",
                "Graph" => "\\usepackage{pgfplots}\n",
                "Diagram" => "\\usepackage{tikz}\n",
                "Table" => "\\usepackage{booktabs}\n",
                _ => "",
            };
            let head = HEAD.replace(
                "\\begin{document}",
                &format!("{packages}\\begin{{document}}"),
            );
            // (a blank line over a display would print as one more line)
            let under = match name.ends_with("Equation") {
                true => "\n",
                false => "\n\n",
            };
            for (spot, body) in [
                (Spot::Above(0), format!("{tex}\n\nOne.\n\nTwo.")),
                (Spot::Below(0), format!("One.{under}{tex}\n\nTwo.")),
                (Spot::Below(1), format!("One.\n\nTwo.{under}{tex}")),
            ] {
                let what = item(name);
                doc.update_in(cx, |d, window, cx| {
                    d.insert_item(what, spot, window, cx);
                    match what.what {
                        What::Tex(_) => {}
                        What::Table => d.take_table((2, 1), window, cx),
                        // what the file chooser and the drawing dialogs end with
                        What::Ask(_) if *name == "Picture" => {
                            let file = d.root.join("my pic.png");
                            d.insert_pictures(&[file], cx)
                        }
                        What::Ask(_) => {
                            let with = if *name == "Graph" { "pgfplots" } else { "tikz" };
                            d.insert_block(tex, &[with], cx)
                        }
                        _ => {
                            assert_eq!(d.source, base, "{name}: nothing yet");
                            assert!(d.source.steps().is_empty(), "{name}: nothing to undo yet");
                        }
                    }
                });
                cx.run_until_parked();
                doc.update_in(cx, |d, window, cx| match what.what {
                    What::Text { .. } => {
                        // (a space first is none)
                        for t in [" ", "50%", " ", "&", " ", "more"] {
                            d.type_text(t, false, cx);
                        }
                    }
                    What::Equation(_) | What::Plain(_) => d.input.update(cx, |s, cx| {
                        s.replace_text_in_range(None, "a % b", window, cx)
                    }),
                    _ => {}
                });
                cx.run_until_parked();
                doc.update_in(cx, |d, window, cx| {
                    d.leave(window, cx);
                    assert_eq!(d.source, format!("{head}{body}{TAIL}"), "{name} {spot:?}");
                    // (typing makes steps of its own words)
                    while d.source != base {
                        assert!(
                            d.source.steps().len() == 1 || matches!(what.what, What::Text { .. }),
                            "{name}: one step"
                        );
                        d.undo(window, cx);
                    }
                    d.source.set_steps(vec![], vec![]);
                    spans(d);
                });
            }
        }
    }

    /// A block put in at the caret (the ribbon, the menu bar, a shortcut, a dialog) never splits a
    /// paragraph: it goes before it from its start, else after it, and in the place of an empty one.
    /// The source to the byte, in one undo step.
    #[gpui_kit::test]
    fn a_block_goes_beside_the_carets_paragraph(cx: &mut TestAppContext) {
        type Add = fn(&mut Doc, &mut Window, &mut Context<Doc>);
        const GRAPH: &str = "\\begin{tikzpicture}\\end{tikzpicture}";
        const FIGURE: &str = "\\begin{figure}[htbp]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{my pic.png}\n  \\caption{my pic}\n  \\label{fig:my-pic}\n\\end{figure}";
        const TABLE: &str = "\\begin{table}[htbp]\n  \\centering\n  \\caption{Table}\n  \\label{tab:1}\n  \\medskip\n  \\begin{tabular}{l}\n    \\toprule\n    Column 1 \\\\\n    \\bottomrule\n  \\end{tabular}\n\\end{table}";
        let ways: &[(&str, Add, &str)] = &[
            (
                "break",
                |d, _, cx| d.insert_block("\\newpage", &[], cx),
                "\\newpage",
            ),
            (
                "graph",
                |d, _, cx| d.insert_block(GRAPH, &["tikz"], cx),
                GRAPH,
            ),
            ("table", |d, _, cx| d.insert_table(1, 1, cx), TABLE),
            (
                "picture",
                |d, _, cx| d.insert_pictures(&[d.root.join("my pic.png")], cx),
                FIGURE,
            ),
            (
                "equation",
                |d, window, cx| {
                    d.insert_display_math(window, cx);
                    d.input
                        .update(cx, |s, cx| s.replace_text_in_range(None, "x", window, cx));
                },
                "\\begin{equation}\n  x\n\\end{equation}",
            ),
        ];
        let (doc, cx) = doc("beside", "Copper cools faster.\n\nThree.", cx);
        let base = cx.read(|cx| doc.read(cx).source.clone());
        let body = |d: &Doc| {
            let at = d.source.find("\\begin{document}\n").unwrap() + "\\begin{document}\n".len();
            d.source[at..d.source.find(TAIL).unwrap()].to_string()
        };
        for (way, add, tex) in ways {
            // (a display is still its paragraph's: a blank line over it would print as one more)
            let under = if *way == "equation" { "\n" } else { "\n\n" };
            for (at, enter, want) in [
                (
                    "",
                    false,
                    format!("{tex}\n\nCopper cools faster.\n\nThree."),
                ),
                (
                    "Copper cools fast",
                    false,
                    format!("Copper cools faster.{under}{tex}\n\nThree."),
                ),
                (
                    "Copper cools faster.",
                    false,
                    format!("Copper cools faster.{under}{tex}\n\nThree."),
                ),
                (
                    "Copper cools faster.\n\nThree.",
                    false,
                    format!("Copper cools faster.\n\nThree.{under}{tex}"),
                ),
                // Enter first: the empty paragraph gives its place, and two halves stay two
                (
                    "Copper cools faster.",
                    true,
                    format!("Copper cools faster.{under}{tex}\n\nThree."),
                ),
                (
                    "Copper cools fast",
                    true,
                    format!("Copper cools fast\n\n{tex}\n\ner.\n\nThree."),
                ),
            ] {
                let what = format!("{way} at {at:?}, Enter {enter}");
                doc.update(cx, |d, cx| {
                    d.set_caret(HEAD.len() + at.len(), cx);
                    if enter {
                        d.enter(false, cx);
                    }
                });
                let (before, steps) = cx.read(|cx| {
                    let d = doc.read(cx);
                    (d.source.clone(), d.source.steps().len())
                });
                doc.update_in(cx, *add);
                cx.run_until_parked();
                doc.update_in(cx, |d, window, cx| {
                    d.leave(window, cx);
                    assert_eq!(body(d), want, "{what}");
                    assert_eq!(d.source.steps().len(), steps + 1, "{what}: one step");
                    d.undo(window, cx);
                    assert_eq!(d.source, before, "{what}");
                    while d.source != base {
                        d.undo(window, cx);
                    }
                    d.source.set_steps(vec![], vec![]);
                    spans(d);
                });
            }
        }
        // two pictures keep their order over the paragraph
        doc.update(cx, |d, cx| {
            std::fs::copy(d.root.join("my pic.png"), d.root.join("b.png")).unwrap();
            d.set_caret(HEAD.len(), cx);
            d.insert_pictures(&["my pic.png", "b.png"].map(|f| d.root.join(f)), cx);
            let at = ["{my pic.png}", "{b.png}", "Copper"].map(|t| d.source.find(t).unwrap());
            assert!(at.is_sorted(), "{}", d.source);
        });
    }

    /// With the caret inside a word a footnote and a citation go to the word's end; at its edge they
    /// go in there.
    #[gpui_kit::test]
    fn a_reference_does_not_split_a_word(cx: &mut TestAppContext) {
        let text = "Copper cools faster, don't it? 热扩散方程。";
        let (doc, cx) = doc("word", text, cx);
        let base = cx.read(|cx| doc.read(cx).source.clone());
        for (at, ends) in [
            ("", ""),
            ("Cop", "Copper"),
            ("Copper cools fast", "Copper cools faster"),
            ("Copper cools faster", "Copper cools faster"),
            ("Copper cools faster, do", "Copper cools faster, don't"),
            (
                "Copper cools faster, don't it? 热扩",
                "Copper cools faster, don't it? 热扩",
            ),
            (text, text),
        ] {
            for (tex, footnote) in [("\\cite{k}", false), ("\\footnote{n}", true)] {
                doc.update_in(cx, |d, window, cx| {
                    d.set_caret(HEAD.len() + at.len(), cx);
                    match footnote {
                        true => d.insert_footnote(window, cx),
                        false => d.insert_citation("k", "cite", cx),
                    }
                });
                cx.run_until_parked();
                doc.update_in(cx, |d, window, cx| {
                    if footnote {
                        d.input
                            .update(cx, |s, cx| s.replace_text_in_range(None, "n", window, cx));
                    }
                });
                cx.run_until_parked();
                doc.update_in(cx, |d, window, cx| {
                    d.leave(window, cx);
                    let mut want = base.clone();
                    want.insert_str(HEAD.len() + ends.len(), tex);
                    assert_eq!(d.source, want, "{at:?}");
                    assert_eq!(d.source.steps().len(), 1, "{at:?}: one step");
                    d.undo(window, cx);
                    assert_eq!(d.source, base, "{at:?}");
                    d.source.set_steps(vec![], vec![]);
                    spans(d);
                });
            }
        }
    }

    /// An empty block left alone leaves the source and the undo steps as they were, however it is
    /// left; Backspace makes a list a paragraph first.
    #[gpui_kit::test]
    fn an_abandoned_block_leaves_nothing(cx: &mut TestAppContext) {
        type Leave = fn(&mut Doc, &mut Window, &mut Context<Doc>);
        let ways: &[(&str, Leave)] = &[
            ("Escape", |d, _, cx| d.drop_blank(cx)),
            ("a click elsewhere", |d, _, cx| d.set_caret(HEAD.len(), cx)),
            ("⌘Z", |d, window, cx| d.undo(window, cx)),
            ("Source mode", |d, window, cx| {
                d.set_source_mode(true, window, cx);
                d.set_source_mode(false, window, cx);
            }),
            ("Backspace twice", |d, _, cx| {
                d.delete(true, cx);
                assert!(d.in_blank(), "a paragraph first");
                d.delete(true, cx);
            }),
        ];
        let (doc, cx) = doc("left", "One.\n\nTwo.", cx);
        let base = cx.read(|cx| doc.read(cx).source.clone());
        for (way, leave) in ways {
            doc.update_in(cx, |d, window, cx| {
                d.source.set_steps(vec![], vec![]);
                d.insert_item(item("Bulleted List"), Spot::Below(0), window, cx);
                assert!(d.in_blank(), "{way}: {:?} {}", d.blocks.len(), d.status);
                leave(d, window, cx);
                assert!(!d.in_blank(), "{way}");
                assert_eq!(d.source, base, "{way}");
                assert!(
                    d.source.steps().iter().all(|u| *u == base),
                    "{way}: nothing to undo"
                );
                assert!(!d.dirty, "{way}");
            });
        }
        // a formula with nothing in it, too
        doc.update_in(cx, |d, window, cx| {
            d.source.set_steps(vec![], vec![]);
            d.insert_item(item("Equation"), Spot::Below(1), window, cx);
            d.finish_formula(window, cx);
            assert_eq!(d.source, base);
            assert!(d.source.steps().is_empty());
        });
    }

    /// / opens the menu in an empty paragraph, and is a slash anywhere else; Escape leaves it as
    /// text, and what is taken leaves nothing of the empty paragraph.
    #[gpui_kit::test]
    fn a_slash_opens_the_menu_in_an_empty_paragraph_only(cx: &mut TestAppContext) {
        let (doc, cx) = doc("slash", "One.\n\nTwo.", cx);
        let body = |d: &Doc| d.source[HEAD.len()..d.source.len() - TAIL.len()].to_string();
        let slash = |cx: &mut VisualTestContext| {
            doc.update_in(cx, |d, window, cx| {
                d.replace_text_in_range(None, "/", window, cx);
                d.insert_menu.is_some()
            })
        };
        let end = HEAD.len() + "One.".len();
        // after text
        doc.update(cx, |d, cx| d.set_caret(end, cx));
        assert!(!slash(cx));
        assert_eq!(cx.read(|cx| body(doc.read(cx))), "One./\n\nTwo.");
        doc.update_in(cx, |d, window, cx| d.undo(window, cx));
        // in the paragraph Enter opened, however it breaks lines
        for soft in [false, true] {
            cx.update(|_, cx| AppSettings::set(cx, |s| s.enter_no_indent = soft));
            let entered = doc.update(cx, |d, cx| {
                spans(d);
                d.set_caret(end, cx);
                d.enter(false, cx);
                body(d)
            });
            let back = cx.read(|cx| doc.read(cx).caret.as_ref().unwrap().off);
            assert!(slash(cx), "{entered:?}");
            // Escape: a slash after all, where it was typed
            doc.update_in(cx, |d, window, cx| {
                d.cancel_menu(Some("/a"), window, cx);
                let mut typed = entered.clone();
                typed.insert_str(back - HEAD.len(), "/a");
                assert_eq!(body(d), typed);
                d.undo(window, cx);
                d.set_caret(back, cx);
            });
            // a heading instead: no empty paragraph, no line breaks before it
            assert!(slash(cx));
            doc.update_in(cx, |d, window, cx| {
                d.take_item(item("Section"), window, cx);
                assert_eq!(body(d), entered, "nothing yet");
                d.type_text("H", false, cx);
                assert_eq!(body(d), "One.\n\n\\section{H}\n\nTwo.");
                d.undo(window, cx);
                assert_eq!(body(d), entered, "one step");
                d.undo(window, cx);
                assert_eq!(body(d), "One.\n\nTwo.");
            });
        }
    }

    /// A document with no text, its sheet on the pages with the keys.
    fn sheet<'a>(
        name: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Doc>, &'a mut VisualTestContext) {
        let (doc, cx) = doc(name, "", cx);
        cx.update(|window, cx| {
            crate::ui::bind_keys(cx);
            window.activate_window();
        });
        doc.update_in(cx, |d, window, cx| {
            d.empty_sheet(window, cx);
            d.focus.focus(window, cx);
        });
        cx.run_until_parked();
        (doc, cx)
    }

    /// The keys in the menu: the field has them from the start, ↑ and ↓ move and go round, Enter
    /// and Tab take the row, Escape and Backspace go back.
    #[gpui_kit::test]
    fn the_menus_keys(cx: &mut TestAppContext) {
        let (doc, cx) = sheet("keys", cx);
        let source = |cx: &mut VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
        let base = source(cx);
        for (keys, taken) in [
            ("enter", "Paragraph"),
            ("tab", "Paragraph"),
            ("s e c enter", "Section"),
            ("l i s t down tab", "Numbered List"),
            // three match: up from the first is the last
            ("l i s t up up tab", "Numbered List"),
            ("backspace", "Paragraph"),
        ] {
            cx.simulate_keystrokes("/");
            cx.run_until_parked();
            assert!(cx.read(|cx| doc.read(cx).insert_menu.is_some()), "{keys}");
            for key in keys.split_whitespace() {
                cx.simulate_keystrokes(key);
                cx.run_until_parked();
            }
            cx.update(|window, cx| {
                let d = doc.read(cx);
                assert!(d.insert_menu.is_none(), "{keys}: closed");
                assert!(d.focus.is_focused(window), "{keys}: the keys on the page");
                let blank = d.caret.as_ref().and_then(|c| c.blank.as_ref());
                assert_eq!(blank.map(|b| b.item.name), Some(taken), "{keys}");
            });
            // a section or a list is a paragraph again, where / means the menu
            doc.update(cx, |d, cx| d.plain_blank(cx));
        }
        assert_eq!(source(cx), base);
        // Escape: a / after all; words that name nothing too, at the space after them
        for (keys, text) in [("escape", "/"), ("q u x space", "/qux ")] {
            cx.simulate_keystrokes("/");
            cx.run_until_parked();
            for key in keys.split_whitespace() {
                cx.simulate_keystrokes(key);
                cx.run_until_parked();
            }
            let written = format!("{HEAD}{text}{TAIL}");
            assert_eq!(source(cx).replace("\n\n", "\n"), written, "{keys}");
            doc.update_in(cx, |d, window, cx| {
                d.undo(window, cx);
                d.empty_sheet(window, cx);
            });
        }
        assert_eq!(source(cx), base);
    }

    /// An input method composes in an empty block: nothing is written until it is done.
    #[gpui_kit::test]
    fn an_input_method_composes_in_an_empty_block(cx: &mut TestAppContext) {
        let (doc, cx) = sheet("compose", cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            for typed in ["n", "ni", ""] {
                d.replace_and_mark_text_in_range(None, typed, None, window, cx);
                assert_eq!(d.source, base, "{typed:?}");
                assert!(d.in_blank());
            }
            d.replace_and_mark_text_in_range(None, "ni", None, window, cx);
            d.replace_text_in_range(None, "你", window, cx);
            assert_eq!(d.source, format!("{HEAD}你{TAIL}"));
            d.undo(window, cx);
            assert_eq!(d.source, base, "one step");
        });
    }

    /// The size of a table by the keys alone: rows, columns, Insert.
    #[gpui_kit::test]
    fn a_tables_size_is_walked_with_tab(cx: &mut TestAppContext) {
        let (doc, cx) = sheet("size", cx);
        cx.simulate_keystrokes("/");
        cx.run_until_parked();
        cx.simulate_keystrokes("t a b l e enter");
        cx.run_until_parked();
        let on = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                let menu = doc.read(cx).insert_menu.clone().unwrap();
                let [rows, cols] = menu.read(cx).table.clone().unwrap();
                match () {
                    _ if rows.focus_handle(cx).is_focused(window) => "Rows",
                    _ if cols.focus_handle(cx).is_focused(window) => "Columns",
                    _ => "Insert",
                }
            })
        };
        assert_eq!(on(cx), "Rows");
        #[cfg(debug_assertions)]
        assert_eq!(
            crate::ui::tab::walk::walk(cx).unwrap(),
            ["Rows", "Columns", "Insert"]
        );
        // (what is there is selected: the digit takes its place)
        cx.simulate_keystrokes("2 tab");
        assert_eq!(on(cx), "Columns");
        cx.simulate_keystrokes("shift-tab");
        assert_eq!(on(cx), "Rows");
        cx.simulate_keystrokes("tab 4 tab");
        assert_eq!(on(cx), "Insert");
        // (a button is pressed when the key is let go)
        cx.update(|window, cx| window.press("enter", cx));
        cx.run_until_parked();
        cx.read(|cx| {
            let d = doc.read(cx);
            assert!(d.source.contains("{llll}"), "{}", d.source);
            assert_eq!(d.source.matches("\\\\\n").count(), 2, "{}", d.source);
            assert!(d.insert_menu.is_none());
            assert_eq!(d.selected_text(), "Column 1");
        });
    }

    /// What the search field finds, best first; a paragraph with nothing typed.
    #[gpui_kit::test]
    fn the_menu_finds_by_name_and_by_latex_word(cx: &mut TestAppContext) {
        let (doc, cx) = doc("find", "One.", cx);
        doc.update_in(cx, |d, window, cx| d.add_at(Spot::Below(0), window, cx));
        let menu = cx.read(|cx| doc.read(cx).insert_menu.clone().unwrap());
        for (typed, first) in [
            ("", "Paragraph"),
            ("sec", "Section"),
            ("head", "Section"),
            ("sub", "Subsection"),
            ("fig", "Picture"),
            ("LIST", "Bulleted List"),
            ("item", "Bulleted List"),
            ("math", "Equation"),
            ("display math", "Unnumbered Equation"),
            ("text", "Paragraph"),
            ("summary", "Abstract"),
            ("index", "Keywords"),
        ] {
            let found = menu.update(cx, |m, cx| {
                m.search.update(cx, |f, cx| f.set_text(typed, cx));
                m.rows(cx).first().map(|r| m.name(*r).to_string())
            });
            assert_eq!(found.as_deref(), Some(first), "{typed:?}");
        }
        menu.update(cx, |m, cx| {
            m.search.update(cx, |f, cx| f.set_text("xyz", cx));
            assert!(m.rows(cx).is_empty());
        });
    }

    /// With Track Changes on, a new block and its first letter are one undo step and take no other
    /// with them, however many there are; a refused letter leaves nothing.
    #[gpui_kit::test]
    fn a_tracked_block_is_one_step_or_none(cx: &mut TestAppContext) {
        let (doc, cx) = doc("track", "One.", cx);
        doc.update_in(cx, |d, window, cx| {
            d.tracking = Some("Alex".into());
            // (200 are kept)
            for before in [1, 200] {
                spans(d);
                d.source
                    .set_steps((1..before).map(|i| format!("step {i}")).collect(), vec![]);
                let first = d.source.clone();
                d.set_caret(HEAD.len(), cx);
                d.type_text("x", false, cx);
                let edited = d.source.clone();
                assert_ne!(edited, first);
                spans(d);
                let steps = d.source.steps().to_vec();
                assert_eq!(steps.len(), before);

                // refused: two paragraphs at once
                d.source.set_steps(steps.clone(), vec!["redone".into()]);
                d.insert_item(item("Section"), Spot::Below(0), window, cx);
                d.type_text("a\n\nb", false, cx);
                assert_eq!(d.source, edited);
                assert_eq!(d.source.steps(), steps);
                assert_eq!(d.source.undone(), ["redone"]);
                assert!(d.in_blank(), "still there to type in");
                // Backspace is about the empty block, not the text before it
                d.delete(true, cx);
                d.delete(true, cx);
                assert!(!d.in_blank());
                assert_eq!(d.source, edited);
                assert_eq!(d.source.steps(), steps);

                d.insert_item(item("Section"), Spot::Below(0), window, cx);
                d.type_text("a", false, cx);
                d.type_text("b", false, cx);
                let section = "\n\n\\section{\\added[id=Alex]{ab}}";
                assert_eq!(d.source, edited.replace(TAIL, &format!("{section}{TAIL}")));
                assert!(d.source.steps().len() >= before);
                d.undo(window, cx);
                assert_eq!(d.source, edited, "one undo takes the block");
                d.undo(window, cx);
                assert_eq!(d.source, first, "the next the edit before it");
                // the oldest step made room for the new one, as for any
                assert_eq!(d.source.steps().len(), (before - 1).min(198));
            }
        });
    }

    /// The ribbon's styles and lists make an empty block one of theirs, never the text before it.
    #[gpui_kit::test]
    fn formatting_an_empty_block_is_about_that_block(cx: &mut TestAppContext) {
        let (doc, cx) = doc("format", "One \\cite{a}", cx);
        let base = cx.read(|cx| doc.read(cx).source.clone());
        doc.update_in(cx, |d, window, cx| {
            d.insert_item(&TEXT, Spot::Below(0), window, cx);
            let mut on = |d: &mut Doc, op| {
                d.format(op, window, cx);
                assert_eq!(d.source, base);
                (d.ribbon_state().style, d.ribbon_state().list)
            };
            let section = Style::Heading("section");
            assert_eq!(on(d, FormatOp::Style(section)), (Some(section), None));
            let list = Some("itemize".to_string());
            assert_eq!(on(d, FormatOp::List("itemize")), (None, list));
            // again: off; bold is for text
            let plain = (Some(Style::Normal), None);
            assert_eq!(on(d, FormatOp::List("itemize")), plain);
            assert_eq!(on(d, FormatOp::Inline("textbf")), plain);
            // a citation is not one more in the paragraph's before it
            d.insert_citation("b", "cite", cx);
            assert_eq!(
                d.source,
                format!("{HEAD}One \\cite{{a}}\n\n\\cite{{b}}{TAIL}")
            );
        });
    }

    /// What the caret is in is told from the source as it is now, after an edit that leaves the
    /// caret where it was and the text as long.
    #[gpui_kit::test]
    fn the_list_at_the_caret_follows_an_edit(cx: &mut TestAppContext) {
        let list = "\\begin{itemize}\n\\item One\n\\end{itemize}";
        let (doc, cx) = doc("list", list, cx);
        doc.update_in(cx, |d, _, cx| {
            let at = d.source.find("One").unwrap() + 1;
            let mut shown = |d: &mut Doc| {
                spans(d);
                d.set_caret(at, cx);
                (d.ribbon_state().list, d.element().kind)
            };
            let bullets = (Some("itemize".to_string()), Kind::List);
            assert_eq!(shown(d), bullets);
            let source = d.source.to_string();
            d.source = Source::opened(source.replace("itemize", "wrapped"));
            assert_eq!(shown(d), (None, Kind::Document));
            d.source = Source::opened(source);
            assert_eq!(shown(d), bullets);
        });
    }

    /// Bold over several paragraphs and pressed again: as it was, and each press one undo step.
    #[gpui_kit::test]
    fn a_format_over_paragraphs_is_taken_off_by_pressing_it_again(cx: &mut TestAppContext) {
        let (doc, cx) = doc(
            "again",
            "One.\n\n\\section{Two}\n\nThree \\emph{and} on.",
            cx,
        );
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.to_string();
            for cmd in ["textbf", "textit", "underline", "sout", "texttt"] {
                spans(d);
                let (lo, hi) = (d.source.find("One").unwrap(), d.source.find(TAIL).unwrap());
                d.set_caret(lo, cx);
                d.extending(cx, |d, cx| d.set_caret(hi, cx));
                d.format(FormatOp::Inline(cmd), window, cx);
                let on = d.source.to_string();
                assert_eq!(on.matches(&format!("\\{cmd}{{")).count(), 3, "{on}");
                spans(d);
                d.format(FormatOp::Inline(cmd), window, cx);
                let body = |s: &str| s[s.find("\\begin{document}").unwrap()..].to_string();
                assert_eq!(body(&d.source), body(&base));
                d.undo(window, cx);
                assert_eq!(d.source, on);
                d.undo(window, cx);
                assert_eq!(d.source, base);
            }
        });
    }

    /// While rtex has not told where the last edit's blocks are, a block waits; with no rtex to
    /// tell, the status bar says so.
    #[gpui_kit::test]
    fn a_block_waits_for_the_places_of_the_blocks(cx: &mut TestAppContext) {
        let (doc, cx) = doc("wait", "One.\n\nTwo.", cx);
        doc.update_in(cx, |d, window, cx| {
            d.spans_pending = 1;
            d.insert_item(&TEXT, Spot::Below(0), window, cx);
            assert!(!d.in_blank());
            assert!(d.status.contains("Recompile"), "{}", d.status);
        });
    }

    /// Only a paragraph's own kind of block goes inside a quote.
    #[gpui_kit::test]
    fn a_quote_takes_no_heading(cx: &mut TestAppContext) {
        let (doc, cx) = doc("legal", "One.\n\n\\begin{quote}a\n\nb\\end{quote}", cx);
        cx.read(|cx| {
            let d = doc.read(cx);
            let names =
                |spot| -> Vec<&str> { d.insert_items(spot).iter().map(|i| i.name).collect() };
            assert_eq!(names(Spot::Below(0)).len(), ITEMS.len());
            let quoted = names(Spot::Below(1));
            assert!(quoted.contains(&"Paragraph") && quoted.contains(&"Table"));
            assert!(!quoted.contains(&"Section") && !quoted.contains(&"Page Break"));
        });
    }

    /// The first `words` of the source selected.
    fn select(d: &mut Doc, words: &str, cx: &mut Context<Doc>) {
        let at = d.source.find(words).unwrap();
        d.set_caret(at, cx);
        d.extending(cx, |d, cx| d.set_caret(at + words.len(), cx));
    }

    /// Text cut and pasted back here keeps its citations, formulas and bold; what holds half a
    /// group goes as plain words.
    #[gpui_kit::test]
    fn a_cut_sentence_comes_back_with_its_latex(cx: &mut TestAppContext) {
        let sentence = r"As \cite{crank} shows, $E=mc^2$ \textbf{holds}.";
        let text = format!(r"{sentence} \textbf{{Up 5\%}} to now. End.");
        let (doc, cx) = doc("cut", &text, cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            select(d, sentence, cx);
            assert!(d.copy_selection(cx) && d.delete_selection(cx));
            assert_eq!(d.source, base.replacen(sentence, "", 1));
            let plain = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
            assert!(plain.contains("shows") && !plain.contains('\\'), "{plain}");
            // elsewhere: after the last word
            d.set_caret(d.source.find(TAIL).unwrap(), cx);
            d.paste_at_caret(false, cx);
            let moved = base.replacen(sentence, "", 1);
            assert_eq!(d.source, moved.replace(TAIL, &format!("{sentence}{TAIL}")));
            d.undo(window, cx);
            d.undo(window, cx);
            assert_eq!(d.source, base);

            select(d, r"5\%} to", cx);
            d.copy_selection(cx);
            d.set_caret(d.source.find(TAIL).unwrap(), cx);
            d.paste_at_caret(false, cx);
            assert_eq!(d.source, base.replace(TAIL, &format!(r"5\% to{TAIL}")));
        });
    }

    /// Track Changes: what is typed over words keeps both, the new ones first as `changes` has
    /// them; what it cannot mark without breaking the TeX changes nothing.
    #[gpui_kit::test]
    fn tracked_edits_over_text_keep_both_words(cx: &mut TestAppContext) {
        let text = r"One two three. It is 10\,km and 5\% of $x$ or \textbf{bold} words.";
        let (doc, cx) = doc("tracked", text, cx);
        doc.update_in(cx, |d, window, cx| {
            d.tracking = Some("Al".into());
            let base = d.source.clone();
            select(d, "two", cx);
            d.type_text("2", false, cx);
            let both = base.replace("two", r"\replaced[id=Al]{2}{two}");
            assert_eq!(d.source, both);
            let settled = |accept| crate::document::review::resolve(&both, accept).unwrap();
            assert_eq!(settled(true), base.replace("two", "2"));
            assert_eq!(settled(false), base);
            d.undo(window, cx);
            assert_eq!(d.source, base);

            d.set_caret(d.source.find(" three").unwrap(), cx);
            d.delete(true, cx);
            assert_eq!(d.source, base.replace("two", r"tw\deleted[id=Al]{o}"));
            let before = d.source.find(r"\deleted").unwrap();
            assert_eq!(d.caret.as_ref().unwrap().off, before);
            d.undo(window, cx);
            assert_eq!(d.source, base);

            d.set_caret(d.source.find("two").unwrap(), cx);
            d.delete(false, cx);
            assert_eq!(d.source, base.replace("two", r"\deleted[id=Al]{t}wo"));
            d.undo(window, cx);
            assert_eq!(d.source, base);

            for before in ["km", " of", " or"] {
                d.set_caret(d.source.find(before).unwrap(), cx);
                d.delete(true, cx);
                assert_eq!(d.source, base, "Backspace before {before:?}");
            }
            type Over = fn(&mut Doc, &mut Window, &mut Context<Doc>);
            let ways: [Over; 4] = [
                |d, _, cx| d.type_text("x", false, cx),
                |d, _, cx| d.enter(false, cx),
                |d, _, cx| d.enter(true, cx),
                |d, window, cx| d.type_dollar(window, cx),
            ];
            for over in ways {
                select(d, r"or \textbf{bold} words", cx);
                over(d, window, cx);
                assert!(d.active.is_none());
                assert_eq!(d.source, base);
            }
            assert!(d.source.steps().is_empty(), "nothing to undo");
        });
    }

    /// Pasting under a selected block: text goes in as text, a picture as a figure and a block
    /// copied here as its LaTeX, by the key too; at the caret text goes in as text.
    #[gpui_kit::test]
    fn a_paste_beside_a_block_is_text_a_picture_or_our_latex(cx: &mut TestAppContext) {
        let (doc, cx) = doc("paste", "One.\n\n\\[ E = mc^2 \\]\n\nTwo.", cx);
        cx.update(|window, cx| {
            crate::ui::bind_keys(cx);
            window.activate_window();
        });
        let base = cx.read(|cx| doc.read(cx).source.clone());
        let under = |tex: &str| base.replace("One.", &format!("One.\n\n{tex}"));
        doc.update_in(cx, |d, window, cx| {
            d.select_blocks(HEAD.len(), HEAD.len());
            d.focus.focus(window, cx);
        });
        cx.write_to_clipboard(ClipboardItem::new_string("50% & more".into()));
        cx.run_until_parked();
        cx.simulate_keystrokes(&crate::ui::keymap::platform_key("cmd-v"));
        doc.update_in(cx, |d, window, cx| {
            assert_eq!(d.source, under(r"50\% \& more"));
            d.undo(window, cx);
            assert_eq!(d.source, base, "one step");
            d.set_caret(HEAD.len() + "One.".len(), cx);
            d.paste_at_caret(false, cx);
            assert_eq!(d.source, base.replace("One.", r"One.50\% \& more"));
            d.undo(window, cx);

            d.copy_blocks(1, 1, cx);
            d.select_blocks(HEAD.len(), HEAD.len());
            d.paste(false, true, cx);
            let lines = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
            assert_eq!(lines(&d.source), lines(&under(r"\[ E = mc^2 \]")));
            d.undo(window, cx);
            spans(d);

            let png = Image::from_bytes(ImageFormat::Png, e2e::PNG.to_vec());
            cx.write_to_clipboard(ClipboardItem::new_image(&png));
            d.select_blocks(HEAD.len(), HEAD.len());
            d.paste(false, true, cx);
            let (_, figure) = d.source.split_once("One.\n\n").unwrap();
            assert!(figure.starts_with("\\begin{figure}"), "{}", d.source);
            assert!(figure.contains("{figures/pasted.png}"), "{}", d.source);
            let file = d.root.join("figures").join("pasted.png");
            assert_eq!(std::fs::read(file).unwrap(), e2e::PNG);
        });
    }

    /// Track Changes writes what it needs into the preamble, once: without `changes` each
    /// `\added` is an undefined command, and an author twice is an error.
    #[gpui_kit::test]
    fn tracking_loads_its_package_once(cx: &mut TestAppContext) {
        let (doc, cx) = doc("tracking", "One.", cx);
        doc.update_in(cx, |d, window, cx| {
            // the preamble's lines with `name` in braces
            let naming = |d: &Doc, name: &str| -> Vec<String> {
                let (preamble, _) = d.source.split_once("\\begin{document}").unwrap();
                let lines = preamble
                    .lines()
                    .filter(|l| l.contains(&format!("{{{name}}}")));
                lines.map(str::to_string).collect()
            };
            let loaded = |d: &Doc| {
                let lines = naming(d, "changes");
                assert!(
                    lines.len() == 1 && lines[0].starts_with("\\usepackage"),
                    "{lines:?}"
                );
            };
            let base = d.source.clone();
            d.toggle_tracking("", window, cx);
            loaded(d);
            assert!(!d.source.contains("\\definechangesauthor"), "no name");
            d.toggle_tracking("", window, cx);
            d.undo(window, cx);
            assert_eq!(d.source, base);

            // a name in a comment is no author yet
            let note = r"% \definechangesauthor{Al}";
            let noted = base.replace("\\begin", &format!("{note}\n\\begin"));
            d.replace(0..base.len(), &noted, cx);
            d.toggle_tracking("Al", window, cx);
            let ready = d.source.clone();
            loaded(d);
            assert_eq!(naming(d, "Al"), [note, r"\definechangesauthor{Al}"]);
            d.toggle_tracking("Al", window, cx);
            assert!(d.tracking.is_none());
            d.toggle_tracking("Al", window, cx);
            assert_eq!(d.tracking.as_deref(), Some("Al"));
            assert_eq!(d.source, ready, "once");
            d.undo(window, cx);
            assert_eq!(d.source, noted, "one step");
        });
    }

    /// All marked changes accepted or rejected: one undo brings every mark back.
    #[gpui_kit::test]
    fn changes_are_accepted_and_rejected_in_one_step(cx: &mut TestAppContext) {
        let text = r"One\added{ new} word, \replaced{2}{two}\deleted{ old} more.";
        let (doc, cx) = doc("resolve", text, cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            for (accept, want) in [
                (true, "One new word, 2 more."),
                (false, "One word, two old more."),
            ] {
                assert!(d.resolve_changes(accept, cx));
                assert_eq!(d.source, format!("{HEAD}{want}{TAIL}"));
                assert_eq!(d.source.steps().len(), 1);
                d.undo(window, cx);
                assert_eq!(d.source, base);
            }
        });
    }

    /// A picture put in a chapter is named from the main file's folder, where LaTeX runs, and has
    /// a label no other file has.
    #[gpui_kit::test]
    fn a_picture_in_a_chapter_goes_by_the_main_file(cx: &mut TestAppContext) {
        let (doc, cx) = doc("chapter", r"\label{fig:x} \input{chapters/one}", cx);
        let root = cx.read(|cx| doc.read(cx).root.clone());
        std::fs::create_dir_all(root.join("chapters")).unwrap();
        std::fs::write(root.join("chapters").join("one.tex"), "One.\n").unwrap();
        let outside = std::env::temp_dir().join(format!("rtd-add-outside-{}", std::process::id()));
        std::fs::create_dir_all(&outside).unwrap();
        let picture = outside.join("x.png");
        std::fs::write(&picture, e2e::PNG).unwrap();
        cx.update(|window, cx| {
            let path = "chapters/one.tex".into();
            let of = root.clone();
            let chapter = cx.new(|cx| Doc::load(of, path, Default::default(), true, window, cx));
            chapter.update(cx, |d, cx| d.insert_pictures(&[picture], cx));
            let source = &chapter.read(cx).source;
            assert!(source.contains("{figures/x.png}"), "{source}");
            assert!(source.contains("\\label{fig:x-2}"), "{source}");
        });
        let copy = std::fs::read(root.join("figures").join("x.png")).unwrap();
        assert_eq!(copy, e2e::PNG);
        let _ = std::fs::remove_dir_all(outside);
    }

    /// A backslash starts a command in TeX: a picture with one in its name goes by a copy's.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_picture_with_a_backslash_in_its_name_is_copied(cx: &mut TestAppContext) {
        let (doc, cx) = doc("backslash", "One.", cx);
        doc.update(cx, |d, cx| {
            let odd = d.root.join("up\\down.png");
            std::fs::copy(d.root.join("my pic.png"), &odd).unwrap();
            d.insert_pictures(&[odd], cx);
            let (_, rest) = d.source.split_once("\\linewidth]{").unwrap();
            let (name, _) = rest.split_once('}').unwrap();
            assert!(!name.contains('\\'), "{name}");
            assert_eq!(std::fs::read(d.root.join(name)).unwrap(), e2e::PNG);
        });
    }

    /// A link goes around the selected words, which are there once; over two paragraphs, which
    /// `\href` cannot hold, there is none.
    #[gpui_kit::test]
    fn a_link_goes_around_the_selected_words(cx: &mut TestAppContext) {
        let (doc, cx) = doc("link", "work together now\n\nTwo.", cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            select(d, "together", cx);
            d.insert_link("https://example.com/#x", "together", cx);
            let want = base
                .replace("\\begin", "\\usepackage{hyperref}\n\\begin")
                .replace("together", r"\href{https://example.com/\#x}{together}");
            assert_eq!(d.source, want);
            d.undo(window, cx);
            assert_eq!(d.source, base);
            select(d, "now\n\nTwo", cx);
            d.insert_link("https://example.com", "", cx);
            assert_eq!(d.source, base);
            assert!(d.source.steps().is_empty());
        });
    }

    /// With a formula selected and no caret, a citation goes after the text before it: inside the
    /// formula LaTeX would print it there, or stop.
    #[gpui_kit::test]
    fn a_citation_without_a_caret_goes_after_the_text_before(cx: &mut TestAppContext) {
        let formula = r"\[ x = 1 \]";
        let (doc, cx) = doc("cite", &format!("One.\n\n{formula}\n\nTwo."), cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            let lines = [[("One.", 100.0)], [(formula, 120.0)], [("Two.", 140.0)]];
            typeset(d, &lines.each_ref().map(|l| (l[0].0, &l[..])));
            d.select_block(1, cx);
            assert!(d.ready_caret(window, cx));
            d.insert_citation("crank", "cite", cx);
            assert_eq!(d.source, base.replace("One.", r"One.\cite{crank}"));
        });
    }
}
