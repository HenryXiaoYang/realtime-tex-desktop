// The document's headings, under the files: the section being read is marked, a click goes to one,
// a drag moves a section among its siblings.
use super::rows::{self, Look, Row, Rows, Side};
use super::*;

pub(super) type HeadingRow = Row<Place>;

/// A heading's place in the file, and the number LaTeX prints before it.
#[derive(Clone, PartialEq)]
pub(super) struct Place {
    offset: usize,
    number: Option<String>,
}

pub(super) struct Headings {
    pub list: Rows,
    pub open: bool,
    pub shown: Rc<[HeadingRow]>,
    /// The heading last marked as the one the pages are under.
    pub seen: Option<SharedString>,
    /// The heading that was right-clicked.
    pub target: Rc<RefCell<Option<(usize, String)>>>,
}

impl Headings {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self {
            list: Rows::new(Side::Outline, window, cx),
            open: true,
            shown: Rc::new([]),
            seen: None,
            target: Default::default(),
        }
    }
}

impl Workspace {
    /// The rows made again when the headings are others than those shown.
    fn sync_headings(&mut self, cx: &mut Context<Self>) {
        let depth = settings::AppSettings::get(cx).outline_depth;
        let doc = self.doc().map(|d| d.read(cx));
        let headings = doc.iter().flat_map(|d| &d.outline);
        let rows: Vec<HeadingRow> = headings
            .enumerate()
            .filter(|(_, h)| depth.shows(h.depth))
            .map(|(i, h)| Row {
                id: format!("heading-{i}").into(),
                name: h.title.clone().into(),
                depth: h.level,
                open: None,
                data: Place {
                    offset: h.offset,
                    number: h.number.clone(),
                },
            })
            .collect();
        let same = |(a, b): (&HeadingRow, &HeadingRow)| {
            a.id == b.id && a.name == b.name && a.depth == b.depth && a.data == b.data
        };
        let shown = &mut self.headings.shown;
        if rows.len() != shown.len() || !rows.iter().zip(shown.iter()).all(same) {
            *shown = rows.into();
        }
    }

    pub(super) fn go_to_heading(&mut self, i: usize, cx: &mut Context<Self>) {
        let headings = &mut self.headings;
        if let Some(row) = headings.shown.get(i) {
            headings.list.cursor = Some(row.id.clone());
            headings.list.show(row.id.clone());
            cx.notify();
        }
    }

    pub(super) fn open_heading_row(
        &mut self,
        i: usize,
        keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self.headings.shown.get(i).map(|r| r.data.offset) else {
            return;
        };
        self.remember(cx);
        self.with_doc(cx, |d, cx| d.jump_to(at, cx));
        if keys {
            self.take_keys(window, cx);
        }
    }

    pub(super) fn render_headings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        self.sync_headings(cx);
        let rows = self.headings.shown.clone();
        // the heading the pages are under is marked, and the outline scrolls to it when the
        // reader moves on to another
        let reading = self.doc().and_then(|d| d.read(cx).reading_offset());
        let current = reading
            .and_then(|at| crate::document::heading_at(rows.iter().map(|r| r.data.offset), at))
            .and_then(|at| rows.iter().find(|r| r.data.offset == at))
            .map(|r| r.id.clone());
        if current != self.headings.seen {
            self.headings.seen = current.clone();
            if let Some(id) = current.clone() {
                self.headings.list.show(id);
            }
        }
        let width = self.fit.left_w.get() - 2.0 * rows::MARGIN;
        let list = self.draw_rows(
            (Side::Outline, "Outline"),
            &rows.clone(),
            None,
            move |this, i, look, window, cx| {
                let current = current.as_ref() == Some(&rows[i].id);
                this.heading_row(i, &rows[i], look, current, width, window, cx)
            },
            window,
            cx,
        );
        let target = self.headings.target.clone();
        div()
            .relative()
            .size_full()
            .capture_any_mouse_down(move |_, _, _| *target.borrow_mut() = None)
            .child(self.heading_menu(cx))
            .child(rows::scrolls(list, &self.headings.list.scroll))
    }

    #[allow(clippy::too_many_arguments)]
    fn heading_row(
        &mut self,
        i: usize,
        row: &HeadingRow,
        look: Look,
        current: bool,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let (at, title) = (row.data.offset, row.name.to_string());
        let number = row.data.number.clone();
        let full: SharedString = match &number {
            Some(n) => format!("{n} {title}").into(),
            None => row.name.clone(),
        };
        let cut = rows::cut(
            &full,
            &[],
            rows::room(width, row.depth) - 6.0,
            current,
            window,
        );
        let tip = cut.map_or("".into(), |_| full.clone());
        let target = self.headings.target.clone();
        let body = self
            .row_box(Side::Outline, i, row, &look, cx)
            .gap_1p5()
            .aria_label(full)
            .aria_selected(current)
            .when(current, |d| {
                d.bg(theme.list_active)
                    .font_weight(FontWeight::MEDIUM)
                    .child(rows::here(cx))
            })
            .child(rows::arrow(&row.id, row.open, window, cx))
            .children(number.map(|n| {
                div()
                    .flex_none()
                    .text_color(theme.muted_foreground)
                    .child(n)
            }))
            .child(div().flex_1().min_w_0().truncate().child(row.name.clone()))
            .when_some(self.doc(), |row, doc| {
                row.on_drag(
                    authoring::Section(doc.entity_id(), at, title.clone()),
                    authoring::section_drag,
                )
                .drag_over::<authoring::Section>(|s, _, _, cx| {
                    s.border_t_2().border_color(cx.theme().link)
                })
                .on_drop(cx.listener(
                    move |this, drag: &authoring::Section, w, cx| {
                        this.move_section(drag, at, w, cx)
                    },
                ))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    this.go_to_heading(i, cx);
                    *target.borrow_mut() = Some((at, title.clone()));
                }),
            )
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                this.go_to_heading(i, cx);
                this.open_heading_row(i, ev.click_count() > 1, window, cx)
            }));
        rows::tipped(row.id.clone(), tip, body)
    }

    fn heading_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (weak, target) = (cx.entity().downgrade(), self.headings.target.clone());
        crate::ui::controls::context_menu("outline-menu", move |_, _| {
            let Some((off, title)) = target.borrow().clone() else {
                return vec![];
            };
            type Act = fn(&mut Doc, usize, &mut Window, &mut Context<Doc>);
            let item = |label: &'static str, f: Act| {
                let weak = weak.clone();
                MenuItem::new(label)
                    .label(label)
                    .on_select(move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.remember(cx);
                            this.with_doc(cx, |d, cx| f(d, off, window, cx));
                        });
                    })
                    .into()
            };
            vec![
                item("Go to Section", |d, off, _, cx| d.jump_to(off, cx)),
                item("Edit Heading", |d, off, w, cx| d.edit_at(off, w, cx)),
                item("Show in Source", |d, off, w, cx| d.source_at(off, w, cx)),
                MenuSeparator::new().into(),
                MenuItem::new("Copy Title")
                    .label("Copy Title")
                    .on_select(move |_, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(title.clone()))
                    })
                    .into(),
            ]
        })
    }
}
