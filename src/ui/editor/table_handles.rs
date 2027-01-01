// Sizing a table by dragging its lines on the page, and adding rows and columns as Word does:
// with a table selected or the caret in it, each column's right line and each row's bottom line
// is a handle (unseen, a resize pointer over it, a guide drawn while it is dragged). A column's
// line sets its width (`p{…}`), a row's the room under it (`\\[…pt]`). The source follows the
// pointer as it moves, so the table is typeset as it is sized; the drag is one undo step, made at
// its first change. Any table's grid lines take a row or column: with the pointer just left of
// the table near a row line, or just over it near a column line, a ⊕ there and an accent along
// the line; a click on the ⊕ puts an empty row or column in at that line.
use super::*;
use crate::document::element::{self, Element, Kind};
use crate::document::preamble;
use crate::document::table;
use crate::document::table_lines::{self, Lines};
use crate::document::{caret, insert};

const PT: f64 = 65536.0;
/// The least and most a dragged column is wide, in points.
const COL_LEAST: f64 = 10.0;
const COL_MOST: f64 = 500.0;
/// The most room a dragged row keeps under it, in points.
const ROW_MOST: f64 = 60.0;
/// How wide a handle is to grab, in pixels.
const GRAB: f32 = 9.0;
/// How far out from a table's left (top) edge the pointer shows a row's (column's) ⊕, and how far
/// past the ends of the edge, in pixels; the ⊕ is midway out.
const ZONE: f32 = 24.0;
const ZONE_PAST: f32 = 12.0;
/// How big the ⊕ is, and the spot around it that takes a click, in pixels.
const PLUS: f32 = 16.0;
const PLUS_HIT: f32 = 22.0;

/// The line held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Edge {
    Col(usize),
    Row(usize),
}

/// A line of a table's grid, where a row or column goes in: row line `n` is over row `n` and
/// column line `n` before column `n`; the count is the bottom (right) edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Insert {
    Row(usize),
    Col(usize),
}

/// What the table's ⊕, Tab and its menu do to its grid, at a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Op {
    RowAbove,
    RowBelow,
    ColLeft,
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

/// The row and column of the cell that source offset `off` is in.
fn cell_of(t: &table::Table, src: &str, off: usize) -> Option<(usize, usize)> {
    if !t.body.contains(&off) {
        return None;
    }
    let r = t.rows.iter().rposition(|r| r.start <= off)?;
    let c = t.rows[r].cells.iter().rposition(|c| c.start <= off);
    Some((r, t.col_of(src, r, c.unwrap_or(0))))
}

impl Doc {
    /// The block whose table has its handles out: the one block selected, else the caret's.
    pub fn tabular_range(&self) -> Option<std::ops::Range<usize>> {
        let range = self.blocks.get(self.table_block()?)?.range.clone();
        self.source
            .get(range.clone())?
            .contains("\\begin{tabular}")
            .then_some(range)
    }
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
        self.pages_of(bi)
            .find_map(|page| Some((page, self.lines_of(bi, page)?)))
    }

    /// The lines of block `bi`'s table on `page`.
    pub(super) fn lines_of(&self, bi: usize, page: u32) -> Option<Lines> {
        let table = table::find(&self.source, self.blocks.get(bi)?.range.clone())?;
        let map = self.map_of(bi, page)?;
        table_lines::lines(&table, &self.source, &map, &self.rules_of(bi, page))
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
                // (not for each page in view: a table is on one or two)
                let bi = self.table_block()?;
                self.pages_of(bi).find(|page| *page == n)?;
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
                                .whitespace_nowrap()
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
                                .whitespace_nowrap()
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
        Some(out.into_any_element())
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

    /// Tab (Shift-Tab: `back`) with the caret in a table's cell, as in Word: the caret to the end
    /// of the next (previous) cell's text, row by row; Tab in the last cell adds a row and goes
    /// into its first. False with the caret in no cell.
    pub(super) fn table_tab(&mut self, back: bool, cx: &mut Context<Self>) -> bool {
        let Some(off) = self.caret.as_ref().map(|c| c.off) else {
            return false;
        };
        let Some(bi) = self.block_of(off) else {
            return false;
        };
        let Some(t) = table::find(&self.source, self.blocks[bi].range.clone()) else {
            return false;
        };
        let cells: Vec<Range<usize>> = t.rows.iter().flat_map(|r| r.cells.clone()).collect();
        let Some(i) = cells
            .iter()
            .rposition(|c| c.start <= off)
            .filter(|_| t.body.contains(&off))
        else {
            return false;
        };
        let to = if back { i.checked_sub(1) } else { Some(i + 1) };
        match to.map(|i| cells.get(i)) {
            Some(Some(c)) => self.set_caret(c.end, cx),
            Some(None) => self.table_op(bi, Op::RowBelow, (t.rows.len() - 1, 0), cx),
            // Shift-Tab in the first cell stays
            None => {}
        }
        true
    }

    /// The cell of block `bi`'s table holding source offset `off`: its row and column.
    fn table_cell(&self, bi: usize, off: usize) -> Option<(usize, usize)> {
        let src = &self.source;
        let t = table::find(src, self.blocks.get(bi)?.range.clone())?;
        cell_of(&t, src, off)
    }

    /// The columns of table `el` to align: the caret's, else all; and how they are now, if alike.
    /// None where they cannot be (numbers lined up by siunitx, say).
    pub(super) fn table_columns(&self, el: &Element) -> Option<(Range<usize>, Option<char>)> {
        let src = &self.source;
        let t = table::find(src, (el.kind == Kind::Table).then(|| el.range.clone())?)?;
        let caret = self.caret.as_ref().filter(|_| self.selection().is_none());
        let cell = caret.and_then(|c| cell_of(&t, src, c.off));
        let cols = cell.map_or(0..t.cols(), |(_, c)| c..c + 1);
        let (_, array) = t.set_align(src, cols.clone(), 'c')?;
        // (REVTeX and array have an error for every column of a fixed width)
        if array && preamble::class(src).is_some_and(|c| c.starts_with("revtex")) {
            return None;
        }
        let mut all = cols.clone().map(|c| t.align(src, c));
        let first = all.next()?;
        Some((cols, first.filter(|_| all.all(|a| a == first))))
    }

    /// The edit that aligns them `a`.
    pub(super) fn align_columns(&self, el: &Element, a: &str) -> Option<element::Change> {
        let (cols, _) = self.table_columns(el)?;
        let t = table::find(&self.source, el.range.clone())?;
        let a = a.chars().next().filter(|a| "lcr".contains(*a))?;
        let (change, array) = t.set_align(&self.source, cols, a)?;
        Some(element::Change {
            range: change.range,
            text: change.text,
            packages: if array { vec!["array"] } else { vec![] },
        })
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
        let l = self.lines_of(bi, page)?;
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
            Op::RowAbove | Op::RowBelow => {
                let at = row + usize::from(op == Op::RowBelow);
                (t.insert_row(src, at).map(|c| vec![c]), Some((at, 0)))
            }
            Op::ColLeft | Op::ColRight => {
                let at = col + usize::from(op == Op::ColRight);
                (t.insert_col(src, at), Some((row, at)))
            }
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

impl Doc {
    /// The table and grid line whose ⊕ the pointer at `pos` on `page` shows.
    pub(super) fn table_insert_at(&self, page: u32, pos: Point<Pixels>) -> Option<(usize, Insert)> {
        let (x, y, _) = self.hit(page, pos)?;
        let (x, y) = (page_px(x, self.zoom), page_px(y, self.zoom));
        let reach = ZONE + ZONE_PAST;
        let near = |r: &[f64; 4]| {
            let [l, t, rt, b] = r.map(|v| page_px(v, self.zoom));
            x > l - reach && x < rt && y > t - reach && y < b + reach
        };
        let mut at: Vec<usize> = self
            .blocks
            .rows_on(page)
            .iter()
            .filter(|(_, r)| near(r))
            .map(|(bi, _)| *bi)
            .collect();
        at.dedup();
        at.into_iter().find_map(|bi| {
            let lines = self.lines_of(bi, page)?;
            Some((bi, insert_near(&lines, x, y, self.zoom)?))
        })
    }

    /// The ⊕ and the accent along its line on page `n`, while the pointer is at one.
    pub(super) fn render_table_insert(&self, n: u32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (bi, page, at) = self
            .table_insert
            .filter(|t| t.1 == n && self.active.is_none() && self.line_drag.is_none())?;
        let lines = self.lines_of(bi, page)?;
        let (x, y) = insert_spot(&lines, at, self.zoom)?;
        let marks = palette::marks(self.dark_pages(cx), cx);
        let [left, top, right, bottom] = lines.bbox.map(|v| page_px(v, self.zoom));
        let (line, label) = match at {
            Insert::Row(_) => (
                div()
                    .left(px(left))
                    .top(px(y - 1.0))
                    .w(px(right - left))
                    .h(px(2.0)),
                "Insert a row here",
            ),
            Insert::Col(_) => (
                div()
                    .left(px(x - 1.0))
                    .top(px(top))
                    .w(px(2.0))
                    .h(px(bottom - top)),
                "Insert a column here",
            ),
        };
        let plus = div()
            .id("table-insert")
            .role(Role::Button)
            .aria_label(label)
            .absolute()
            .left(px(x - PLUS_HIT / 2.0))
            .top(px(y - PLUS_HIT / 2.0))
            .size(px(PLUS_HIT))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(
                div()
                    .size(px(PLUS))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(marks.accent)
                    .text_color(marks.on_accent)
                    .child(Icon::default().path("icons/plus.svg").size(px(10.0))),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.focus.focus(window, cx);
                    this.insert_line(bi, at, cx);
                }),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .child(line.absolute().bg(marks.accent))
                .child(plus)
                .into_any_element(),
        )
    }

    /// An empty row or column at grid line `at` of block `bi`'s table; the caret goes into the
    /// new row's first cell, or the new column's cell in its own row (else the first).
    pub(super) fn insert_line(&mut self, bi: usize, at: Insert, cx: &mut Context<Self>) {
        match at {
            Insert::Row(n) => self.table_op(bi, Op::RowAbove, (n, 0), cx),
            Insert::Col(n) => {
                let row = self
                    .caret
                    .as_ref()
                    .and_then(|c| self.table_cell(bi, c.off))
                    .map_or(0, |(r, _)| r);
                self.table_op(bi, Op::ColLeft, (row, n), cx)
            }
        }
    }
}

/// Where grid line `at` of a table with `lines` stands (sp): a row line's y, a column line's x.
fn grid_line(lines: &Lines, at: Insert) -> Option<f64> {
    let [left, top, _, _] = lines.bbox;
    match at {
        Insert::Row(0) => Some(top),
        Insert::Row(n) => Some(lines.rows.iter().find(|l| l.row == n - 1)?.y),
        Insert::Col(0) => Some(left),
        Insert::Col(n) => Some(lines.cols.iter().find(|l| l.col == n - 1)?.x),
    }
}

/// The grid line whose ⊕ the pointer at (`x`, `y`) on the page (px) shows, for a table with
/// `lines`: a row line's when it is just left of the table, a column line's just over it; the
/// nearest line, and in the corner the edge it is further out from.
pub(super) fn insert_near(lines: &Lines, x: f32, y: f32, zoom: f32) -> Option<Insert> {
    let [left, top, right, bottom] = lines.bbox.map(|v| page_px(v, zoom));
    let nearest = |ats: &mut dyn Iterator<Item = Insert>, along: f32| {
        ats.filter_map(|at| Some((at, page_px(grid_line(lines, at)?, zoom))))
            .min_by(|a, b| (a.1 - along).abs().total_cmp(&(b.1 - along).abs()))
            .map(|(at, _)| at)
    };
    let beside = |out: f32, along: f32, from: f32, to: f32| {
        (0.0..ZONE).contains(&out) && (from - ZONE_PAST..=to + ZONE_PAST).contains(&along)
    };
    let (row_out, col_out) = (left - x, top - y);
    let rows = lines.rows.iter().map(|r| r.row + 1).max()?;
    let cols = lines.cols.iter().map(|c| c.col + 1).max()?;
    match (
        beside(row_out, y, top, bottom),
        beside(col_out, x, left, right),
    ) {
        (true, true) if row_out >= col_out => nearest(&mut (0..=rows).map(Insert::Row), y),
        (true, false) => nearest(&mut (0..=rows).map(Insert::Row), y),
        (_, true) => nearest(&mut (0..=cols).map(Insert::Col), x),
        (false, false) => None,
    }
}

/// The centre (px on the page) of grid line `at`'s ⊕: left of the table on a row line, over it
/// on a column line.
pub(super) fn insert_spot(lines: &Lines, at: Insert, zoom: f32) -> Option<(f32, f32)> {
    let line = page_px(grid_line(lines, at)?, zoom);
    let [left, top, _, _] = lines.bbox.map(|v| page_px(v, zoom));
    Some(match at {
        Insert::Row(_) => (left - ZONE / 2.0, line),
        Insert::Col(_) => (line, top - ZONE / 2.0),
    })
}

impl Doc {
    pub fn paste_grid(&mut self, grid: table::Grid, cx: &mut Context<Self>) {
        if self.active.is_some() || self.spans_pending > 0 {
            self.status = "Finish editing and wait for the layout before pasting cells".into();
        } else if let Some(bi) = self.table_block()
            && let Some(t) = table::find(&self.source, self.blocks[bi].range.clone())
        {
            let cell = self.caret.as_ref().and_then(|c| self.table_cell(bi, c.off));
            if let Some((r, c)) = cell
                && let Some(changes) = grid.paste(&t, &self.source, r, c)
            {
                let Some(at) = self.caret.as_ref().map(|c| c.off) else {
                    return;
                };
                let new = table::apply(&self.source, changes);
                self.checkpoint();
                self.replace(0..self.source.len(), &new, cx);
                self.run_now();
                self.set_caret(new.floor_char_boundary(at.min(new.len())), cx);
            } else {
                self.status =
                    "Choose a starting cell with enough unmerged cells to fit the selection".into();
            }
        } else {
            let (label, class) = self.new_table(cx);
            let caption = format!("Table{}", caret::MARK);
            let tex = insert::table_of(&grid.0, &caption, &label, class);
            self.insert_block(&tex, class.table_packages(), cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::super::insert_menu::tests::doc;
    use super::{
        Context, Doc, Edge, Insert, LineDrag, Lines, Op, PT, SP_PER_BP, insert_near, insert_spot,
        page_px, table,
    };
    use crate::document::table_lines::{ColLine, RowLine};
    use gpui_kit::{Bounds, TestAppContext, point, px};

    #[test]
    fn the_pointer_just_outside_a_table_shows_the_nearest_lines_plus() {
        // at zoom 1, a px is a bp: a table from (100, 100) to (300, 160) px, two rows and columns
        let sp = |v: f32| v as f64 * SP_PER_BP;
        let lines = Lines {
            bbox: [sp(100.0), sp(100.0), sp(300.0), sp(160.0)],
            cols: vec![
                ColLine {
                    col: 0,
                    x: sp(200.0),
                    width: 0.0,
                },
                ColLine {
                    col: 1,
                    x: sp(300.0),
                    width: 0.0,
                },
            ],
            rows: vec![
                RowLine {
                    row: 0,
                    y: sp(130.0),
                    space: None,
                },
                RowLine {
                    row: 1,
                    y: sp(160.0),
                    space: None,
                },
            ],
        };
        let at = |x, y| insert_near(&lines, x, y, 1.0);
        // left of the table: row lines, the top and bottom edges too
        assert_eq!(at(90.0, 133.0), Some(Insert::Row(1)));
        assert_eq!(at(80.0, 102.0), Some(Insert::Row(0)));
        assert_eq!(at(99.0, 168.0), Some(Insert::Row(2)));
        // over it: column lines, the left and right edges too
        assert_eq!(at(195.0, 90.0), Some(Insert::Col(1)));
        assert_eq!(at(104.0, 80.0), Some(Insert::Col(0)));
        assert_eq!(at(310.0, 95.0), Some(Insert::Col(2)));
        // in the corner, the edge it is further out from
        assert_eq!(at(90.0, 95.0), Some(Insert::Row(0)));
        assert_eq!(at(95.0, 90.0), Some(Insert::Col(0)));
        // too far out, past an edge's ends, inside, right of it or under it: none
        for (x, y) in [
            (70.0, 130.0),
            (90.0, 180.0),
            (150.0, 130.0),
            (310.0, 130.0),
            (200.0, 170.0),
        ] {
            assert_eq!(at(x, y), None, "({x}, {y})");
        }
        // the ⊕ midway out from the edge, on its line
        assert_eq!(
            insert_spot(&lines, Insert::Row(1), 1.0),
            Some((88.0, 130.0))
        );
        assert_eq!(
            insert_spot(&lines, Insert::Col(1), 1.0),
            Some((200.0, 88.0))
        );
    }

    /// What is in the cells of the document's table.
    fn cells(src: &str) -> Vec<Vec<&str>> {
        let t = table::find(src, src.find("\\begin{tabular}").unwrap()..src.len()).unwrap();
        let text = |c: &std::ops::Range<usize>| src[c.clone()].trim();
        let rows = t.rows.iter().map(|r| r.cells.iter().map(text).collect());
        rows.collect()
    }

    /// A row or column put in or taken out, by the menu, the ⊕ and Tab: the other cells as they
    /// were, the next word typed in the new one, and one undo for it. So for cells pasted over.
    #[gpui_kit::test]
    fn a_row_or_column_is_one_undo_step(cx: &mut TestAppContext) {
        type Act = fn(&mut Doc, &mut Context<Doc>);
        let at = |d: &Doc, cell: &str| d.source.find(cell).unwrap();
        let acts: &[(&str, Act, &[&[&str]])] = &[
            (
                "row above",
                |d, cx| d.table_op(1, Op::RowAbove, (1, 1), cx),
                &[&["a1", "b1"], &["x", ""], &["a2", "b2"]],
            ),
            (
                "row below",
                |d, cx| d.table_op(1, Op::RowBelow, (1, 1), cx),
                &[&["a1", "b1"], &["a2", "b2"], &["x", ""]],
            ),
            (
                "column left",
                |d, cx| d.table_op(1, Op::ColLeft, (1, 1), cx),
                &[&["a1", "", "b1"], &["a2", "x", "b2"]],
            ),
            (
                "column right",
                |d, cx| d.table_op(1, Op::ColRight, (1, 1), cx),
                &[&["a1", "b1", ""], &["a2", "b2", "x"]],
            ),
            (
                "the row line's ⊕",
                |d, cx| d.insert_line(1, Insert::Row(1), cx),
                &[&["a1", "b1"], &["x", ""], &["a2", "b2"]],
            ),
            (
                "the column line's ⊕, the caret in the second row",
                |d, cx| d.insert_line(1, Insert::Col(1), cx),
                &[&["a1", "", "b1"], &["a2", "x", "b2"]],
            ),
            (
                "Tab in the last cell",
                |d, cx| assert!(d.table_tab(false, cx)),
                &[&["a1", "b1"], &["a2", "b2"], &["x", ""]],
            ),
            (
                "delete the row",
                |d, cx| d.table_op(1, Op::DelRow, (1, 1), cx),
                &[&["a1", "b1"]],
            ),
            (
                "delete the column",
                |d, cx| d.table_op(1, Op::DelCol, (1, 1), cx),
                &[&["a1"], &["a2"]],
            ),
            (
                "cells pasted over",
                |d, cx| {
                    d.set_caret(d.source.find("a2").unwrap(), cx);
                    d.paste_grid(table::Grid::parse("A&B\t50%").unwrap(), cx)
                },
                &[&["a1", "b1"], &[r"A\&B", r"50\%"]],
            ),
        ];
        let table = "\\begin{tabular}{ll}\n  a1 & b1 \\\\\n  a2 & b2 \\\\\n\\end{tabular}";
        let (doc, cx) = doc("rows", &format!("Before.\n\n{table}\n\nAfter."), cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            for (what, act, want) in acts {
                d.lay_paragraphs();
                d.source.set_steps(vec![], vec![]);
                d.set_caret(at(d, "b2") + 2, cx);
                act(d, cx);
                let done = d.source.clone();
                let new = want.iter().any(|r| r.contains(&"x"));
                if new {
                    d.type_text("x", false, cx);
                }
                assert_eq!(cells(&d.source), *want, "{what}");
                let (before, _) = base.split_once("\\begin{tabular}").unwrap();
                let (_, after) = base.split_once("\\end{tabular}").unwrap();
                assert!(d.source.starts_with(before), "{what}");
                assert!(d.source.ends_with(after), "{what}");
                if new {
                    d.undo(window, cx);
                    assert_eq!(d.source, done, "{what}: the word");
                }
                d.undo(window, cx);
                assert_eq!(d.source, base, "{what}: one step");
                assert!(d.source.steps().is_empty(), "{what}: one step");
            }

            // Tab and Shift-Tab between the cells there are only move
            d.lay_paragraphs();
            d.set_caret(at(d, "a1"), cx);
            for (back, cell) in [(false, "b1"), (false, "a2"), (true, "b1"), (true, "a1")] {
                assert!(d.table_tab(back, cx));
                assert_eq!(d.caret_offset(), Some(at(d, cell) + 2), "{cell}");
            }
            assert!(d.table_tab(true, cx), "the first cell");
            assert_eq!(d.caret_offset(), Some(at(d, "a1") + 2));
            assert_eq!(d.source, base);
            assert!(d.source.steps().is_empty());
        });
    }

    /// A table's line dragged writes the size as it goes, as one undo step: the 200 kept are the
    /// writer's. A click on it, the pointer's jitter in it, writes nothing.
    #[gpui_kit::test]
    fn a_line_drag_is_one_undo_step(cx: &mut TestAppContext) {
        let table = "\\begin{tabular}{p{4cm}l}\n  a & b \\\\\n\\end{tabular}";
        let (doc, cx) = doc("line", table, cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            d.page_bounds.set(vec![(1, Bounds::default())]);
            d.select_block(0, cx);
            // the first column's line, 50pt from its left, dragged `to` points to the right
            let mut drag = |d: &mut Doc, to: &[f64]| {
                d.line_drag = Some(LineDrag {
                    page: 1,
                    edge: Edge::Col(0),
                    lines: Lines {
                        bbox: [0.0; 4],
                        cols: vec![],
                        rows: vec![],
                    },
                    from: 0.0,
                    size: 50.0,
                    now: 50.0,
                    began: false,
                });
                for pt in to {
                    let x = px(page_px(pt * PT, d.zoom));
                    d.line_drag_to(1, point(x, px(0.0)), cx);
                }
                d.line_drag_end(cx);
            };
            drag(d, &[1.0, 0.0]);
            assert_eq!(d.source, base, "a click");
            assert!(d.source.steps().is_empty(), "a click");

            let steps = ["an edit before".to_string(), base.clone()];
            d.source.set_steps(steps[..1].to_vec(), vec![]);
            drag(d, &[20.0, 30.0, 40.0]);
            assert_eq!(d.source, base.replace("p{4cm}", "p{90pt}"));
            assert_eq!(d.source.steps(), steps);
            d.undo(window, cx);
            assert_eq!(d.source, base);
        });
    }
}
