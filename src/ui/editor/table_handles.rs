// Sizing a table by dragging its lines on the page, and adding rows and columns: with a table
// selected or the caret in it, each column's right line and each row's bottom line is a handle
// (unseen, a resize pointer over it, a guide drawn while it is dragged), with a button at its
// end, drawn while the pointer is over it. A column's line sets its width (`p{…}`), a row's the
// room under it (`\\[…pt]`). The source follows the pointer as it moves, so the table is typeset
// as it is sized; the drag is one undo step, made at its first change. A row's button adds a row
// under it, a column's a column after it.
use super::*;
use crate::document::table;
use crate::document::table_lines::{self, Lines};

const PT: f64 = 65536.0;
/// The least and most a dragged column is wide, in points.
const COL_LEAST: f64 = 10.0;
const COL_MOST: f64 = 500.0;
/// The most room a dragged row keeps under it, in points.
const ROW_MOST: f64 = 60.0;
/// How wide a handle is to grab, in pixels.
const GRAB: f32 = 9.0;
/// How big an add button is, the spot around it that shows and takes it, and how far it stands
/// from the table, in pixels.
const BUTTON: f32 = 11.0;
const HIT: f32 = 20.0;
const BUTTON_GAP: f32 = 8.0;

/// The line held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Edge {
    Col(usize),
    Row(usize),
}

/// What the table's buttons and its menu do to its grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Op {
    RowBelow,
    ColRight,
    DelRow,
    DelCol,
}

/// A line of the selected table held, being dragged.
pub(super) struct LineDrag {
    page: u32,
    edge: Edge,
    /// The lines when it was taken: they are drawn while the page typesets the new size.
    lines: Lines,
    /// Where the pointer was (sp) and the size then (pt).
    from: f64,
    size: f64,
    /// The size last written (pt): the source is changed when it differs.
    now: f64,
    /// A change has been made: the undo step is taken.
    pub(super) began: bool,
}

impl Doc {
    /// The block whose table has its handles out: the one block selected, else the caret's.
    fn table_block(&self) -> Option<usize> {
        if self.active.is_some() {
            return None;
        }
        match (self.selection(), &self.caret) {
            (Some((lo, hi)), _) => (lo == hi).then_some(lo),
            (None, Some(c)) => self.block_of(c.off),
            (None, None) => None,
        }
    }

    /// The page and lines of the table with its handles out.
    pub(super) fn table_lines(&self) -> Option<(u32, Lines)> {
        let bi = self.table_block()?;
        let table = table::find(&self.source, self.blocks[bi].range.clone())?;
        self.pages_of(bi).find_map(|page| {
            let map = self.map_of(bi, page)?;
            let lines = table_lines::lines(&table, &self.source, &map, &self.rules_of(bi, page))?;
            Some((page, lines))
        })
    }

    /// The handles on page `n`, and while one is dragged its ghost at the size it asks for.
    pub(super) fn render_table_handles(
        &self,
        n: u32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (page, lines, held) = match &self.line_drag {
            Some(d) => (d.page, d.lines.clone(), Some(d)),
            None => {
                let (page, lines) = self.table_lines()?;
                (page, lines, None)
            }
        };
        if page != n {
            return None;
        }
        let accent = palette::marks(self.dark_pages(cx), cx).accent;
        let px_of = |v: f64| page_px(v, self.zoom);
        let [bl, bt, br, bb] = lines.bbox.map(px_of);
        let (top, height) = (bt - 6.0, bb - bt + 12.0);
        let (left, width) = (bl - 6.0, br - bl + 12.0);
        let mut out = div().absolute().inset_0();
        for c in &lines.cols {
            let edge = Edge::Col(c.col);
            // the held line stands where the drag asks for it
            let x = match held {
                Some(d) if d.edge == edge => c.x + (d.now - d.size) * PT,
                _ => c.x,
            };
            let x = px_of(x);
            let on = held.is_some_and(|d| d.edge == edge);
            let size = c.width;
            out = out.child(
                div()
                    .id(("table-col-line", c.col))
                    .role(Role::Button)
                    .aria_label("Resize the column")
                    .absolute()
                    .left(px(x - GRAB / 2.0))
                    .top(px(top))
                    .w(px(GRAB))
                    .h(px(height))
                    .cursor_ew_resize()
                    .when(on, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(GRAB / 2.0 - 1.0))
                                .w(px(2.0))
                                .h_full()
                                .bg(accent),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(px(GRAB + 2.0))
                                .top_0()
                                .text_xs()
                                .text_color(accent)
                                .child(format!("{:.1} pt", held.map_or(size, |h| h.now))),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let Some((from, _, _)) = this.hit(page, ev.position) else {
                                return;
                            };
                            this.hold_line(page, edge, from, size, cx);
                        }),
                    ),
            );
        }
        for (r, space) in lines.rows.iter().filter_map(|r| Some((r, r.space?))) {
            let edge = Edge::Row(r.row);
            let y = match held {
                Some(d) if d.edge == edge => r.y + (d.now - d.size) * PT,
                _ => r.y,
            };
            let y = px_of(y);
            let on = held.is_some_and(|d| d.edge == edge);
            let size = space;
            out = out.child(
                div()
                    .id(("table-row-line", r.row))
                    .role(Role::Button)
                    .aria_label("Resize the row")
                    .absolute()
                    .left(px(left))
                    .top(px(y - GRAB / 2.0))
                    .w(px(width))
                    .h(px(GRAB))
                    .cursor_ns_resize()
                    .when(on, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(GRAB / 2.0 - 1.0))
                                .h(px(2.0))
                                .w_full()
                                .bg(accent),
                        )
                        .child(
                            div()
                                .absolute()
                                .right_0()
                                .top(px(GRAB + 2.0))
                                .text_xs()
                                .text_color(accent)
                                .child(format!("{:.1} pt", held.map_or(size, |h| h.now))),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let Some((_, from, _)) = this.hit(page, ev.position) else {
                                return;
                            };
                            this.hold_line(page, edge, from, size, cx);
                        }),
                    ),
            );
        }
        if held.is_none() {
            let marks = palette::marks(self.dark_pages(cx), cx);
            let edges = lines.rows.iter().map(|r| Edge::Row(r.row));
            for edge in edges.chain(lines.cols.iter().map(|c| Edge::Col(c.col))) {
                let Some((x, y)) = add_spot(&lines, edge, self.zoom) else {
                    continue;
                };
                let (id, label, icon) = match edge {
                    Edge::Row(r) => (
                        ("table-add-row", r),
                        "Add a row below",
                        "icons/chevron-down.svg",
                    ),
                    Edge::Col(c) => (
                        ("table-add-col", c),
                        "Add a column to the right",
                        "icons/chevron-right.svg",
                    ),
                };
                out = out.child(
                    div()
                        .id(id)
                        .role(Role::Button)
                        .aria_label(label)
                        .tooltip(move |window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx)
                        })
                        .group("table-add")
                        .absolute()
                        .left(px(x - HIT / 2.0))
                        .top(px(y - HIT / 2.0))
                        .size(px(HIT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(
                            div()
                                .size(px(BUTTON))
                                .opacity(0.0)
                                .group_hover("table-add", |s| s.opacity(1.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(marks.accent)
                                .text_color(marks.on_accent)
                                .child(Icon::default().path(icon).size(px(8.0))),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.add_line(edge, cx);
                            }),
                        ),
                );
            }
        }
        Some(out.into_any_element())
    }

    /// A row under the row `edge` ends, or a column after the column it ends, in the table with
    /// its handles out; the caret goes into the new column on its own row (else the first).
    fn add_line(&mut self, edge: Edge, cx: &mut Context<Self>) {
        let Some(bi) = self.table_block() else {
            return;
        };
        let row = self
            .caret
            .as_ref()
            .and_then(|c| self.table_cell(bi, c.off))
            .map_or(0, |(r, _)| r);
        match edge {
            Edge::Row(r) => self.table_op(bi, Op::RowBelow, (r, 0), cx),
            Edge::Col(c) => self.table_op(bi, Op::ColRight, (row, c), cx),
        }
    }

    /// A line taken at `from` (sp) when its size is `size` (pt).
    pub(super) fn hold_line(
        &mut self,
        page: u32,
        edge: Edge,
        from: f64,
        size: f64,
        cx: &mut Context<Self>,
    ) {
        let Some((_, lines)) = self.table_lines() else {
            return;
        };
        self.line_drag = Some(LineDrag {
            page,
            edge,
            lines,
            from,
            size,
            now: size,
            began: false,
        });
        cx.notify();
    }

    /// The pointer is at `pos` on page `page` with a line held: the size it asks for is written.
    pub(super) fn line_drag_to(&mut self, page: u32, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((edge, from, size, now, began)) = self
            .line_drag
            .as_ref()
            .filter(|d| d.page == page)
            .map(|d| (d.edge, d.from, d.size, d.now, d.began))
        else {
            return;
        };
        let Some((x, y, _)) = self.hit(page, pos) else {
            return;
        };
        let moved = match edge {
            Edge::Col(_) => x - from,
            Edge::Row(_) => y - from,
        };
        // a click on a line, the pointer's jitter in it, is no drag: the size, rounded, would
        // still be written (4cm as 113.8pt)
        if !began && page_px(moved.abs(), self.zoom) < image_move::SLACK {
            return;
        }
        let want = match edge {
            Edge::Col(_) => {
                (((size + moved / PT).clamp(COL_LEAST, COL_MOST)) * 10.0).round() / 10.0
            }
            Edge::Row(_) => (((size + moved / PT).clamp(0.0, ROW_MOST)) * 2.0).round() / 2.0,
        };
        if want == now {
            return;
        }
        let Some(b) = self.table_block().and_then(|bi| self.blocks.get(bi)) else {
            return;
        };
        let Some(t) = table::find(&self.source, b.range.clone()) else {
            return;
        };
        let change = match edge {
            Edge::Col(c) => t.set_col_width(&self.source, c, want),
            Edge::Row(r) => t.set_row_space(&self.source, r, want).map(|c| (c, vec![])),
        };
        let Some((ch, packages)) = change else {
            return;
        };
        if !began {
            self.checkpoint();
        }
        if self.source[ch.range.clone()] != ch.text {
            self.replace(ch.range, &ch.text, cx);
            self.add_packages(&packages, cx);
        }
        if let Some(d) = self.line_drag.as_mut() {
            d.now = want;
            d.began = true;
        }
        cx.notify();
    }

    pub(super) fn line_drag_end(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.line_drag.take() {
            if d.began {
                // the live engine draws a resized table from where its baseline was: only a run
                // puts it in place, and rtex starts none for an edit inside one unit
                self.run_now();
            }
            cx.notify();
        }
    }

    /// The cell of block `bi`'s table holding source offset `off`: its row and column.
    fn table_cell(&self, bi: usize, off: usize) -> Option<(usize, usize)> {
        let src = &self.source;
        let t = table::find(src, self.blocks.get(bi)?.range.clone())?;
        if !t.body.contains(&off) {
            return None;
        }
        let r = t.rows.iter().rposition(|r| r.start <= off)?;
        let c = t.rows[r].cells.iter().rposition(|c| c.start <= off);
        Some((r, t.col_of(src, r, c.unwrap_or(0))))
    }

    /// The cell of block `bi`'s table at (`x`, `y`) on `page` (sp), by its lines: the row whose
    /// bottom line is the first under it and the column whose right line is the first past it
    /// (the last row or column past the table).
    pub(super) fn table_cell_at(
        &self,
        bi: usize,
        page: u32,
        x: f64,
        y: f64,
    ) -> Option<(usize, usize)> {
        let t = table::find(&self.source, self.blocks.get(bi)?.range.clone())?;
        let map = self.map_of(bi, page)?;
        let l = table_lines::lines(&t, &self.source, &map, &self.rules_of(bi, page))?;
        let row = l.rows.iter().find(|r| y <= r.y).or(l.rows.last())?.row;
        let col = l.cols.iter().find(|c| x <= c.x).or(l.cols.last())?.col;
        Some((row, col))
    }

    /// `op` on block `bi`'s table at its cell (`row`, `col`), as one undo step. A row or column
    /// added, the caret goes into its cell in `row` or `col`, for typing.
    pub(super) fn table_op(
        &mut self,
        bi: usize,
        op: Op,
        (row, col): (usize, usize),
        cx: &mut Context<Self>,
    ) {
        let Some(range) = self.blocks.get(bi).map(|b| b.range.clone()) else {
            return;
        };
        let Some(t) = table::find(&self.source, range.clone()) else {
            return;
        };
        let src = &self.source;
        let (changes, new_cell) = match op {
            Op::RowBelow => (
                t.insert_row(src, row + 1).map(|c| vec![c]),
                Some((row + 1, 0)),
            ),
            Op::ColRight => (t.insert_col(src, col + 1), Some((row, col + 1))),
            Op::DelRow => (t.del_row(src, row).map(|c| vec![c]), None),
            Op::DelCol => (t.del_col(src, col), None),
        };
        let Some(changes) = changes else {
            return;
        };
        self.checkpoint();
        let new = table::apply(&self.source, changes);
        self.replace(0..self.source.len(), &new, cx);
        // as at the end of a line's drag
        self.run_now();
        // the edit is after the block's start, so its table is still the first from there
        let src = &self.source;
        let at = new_cell.and_then(|(r, c)| {
            let t = table::find(src, range.start..src.len())?;
            let cells = &t.rows.get(r)?.cells;
            let ci = (0..cells.len()).find(|&ci| t.col_of(src, r, ci) == c)?;
            Some(cells[ci].start)
        });
        if let Some(at) = at {
            self.set_caret(at, cx);
        }
        cx.notify();
    }
}

/// The centre (px on the page) of the add button at the end of a row's or column's line: past
/// the table's right edge on a row's line, under its bottom on a column's.
pub(super) fn add_spot(lines: &Lines, edge: Edge, zoom: f32) -> Option<(f32, f32)> {
    let px_of = |v: f64| page_px(v, zoom);
    let out = BUTTON / 2.0 + BUTTON_GAP;
    Some(match edge {
        Edge::Row(r) => {
            let y = lines.rows.iter().find(|l| l.row == r)?.y;
            (px_of(lines.bbox[2]) + out, px_of(y))
        }
        Edge::Col(c) => {
            let x = lines.cols.iter().find(|l| l.col == c)?.x;
            (px_of(x), px_of(lines.bbox[3]) + out)
        }
    })
}
