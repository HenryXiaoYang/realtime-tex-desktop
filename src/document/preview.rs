// Preview state: background pages plus fast-path overlays (realtime-tex docs/VERSIONING.md).
// A port of realtime-tex-vsc-plugin webview/model.ts.
use crate::engine::{DisplayList, Fragment, Line, PageUpdate, Placement};
use crate::render::Row;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

const MATCH_TOLERANCE: f64 = 64.0; // sp

/// A temporary vertical shift applied to content below a live-edited paragraph that grew or
/// shrank before the background full pass finishes re-paginating the page.
#[derive(Clone, Debug, PartialEq)]
pub struct ReflowShift {
    /// Page-space baseline (sp) below which items shift.
    pub after_y: f64,
    /// Top (sp) of what stays in place at the foot of the column: footnotes, the page number.
    pub foot_y: f64,
    /// Bottom (sp) of the edited paragraph as it is now.
    pub live_y: f64,
    /// Horizontal span (sp) of the edited paragraph's column, so multi-column pages stay independent.
    pub col_x0: f64,
    pub col_x1: f64,
    /// Vertical delta in sp (`> 0` pushes down, `< 0` pulls up).
    pub dy: f64,
}

impl ReflowShift {
    fn in_column(&self, x0: f64, x1: f64) -> bool {
        const COL_PAD: f64 = 2.0 * 65536.0;
        x1 >= self.col_x0 - COL_PAD && x0 <= self.col_x1 + COL_PAD
    }

    /// Whether it moves an item spanning `[x0, x1]` at page-space `y`.
    fn moves(&self, x0: f64, x1: f64, y: f64) -> bool {
        y > self.after_y && y < self.foot_y && self.in_column(x0, x1)
    }
}

/// Cumulative vertical reflow shift (sp) for an item spanning `[x0, x1]` at page-space `y`.
pub fn reflow_dy(shifts: &[ReflowShift], x0: f64, x1: f64, y: f64) -> f64 {
    shifts
        .iter()
        .filter(|s| s.moves(x0, x1, y))
        .map(|s| s.dy)
        .sum()
}

/// Whether an item at `y`, from `top` to `bottom`, waits undrawn for the full pass: pushed over the
/// foot of its column, or at the foot where the edited paragraph itself has grown over it.
pub fn waits(shifts: &[ReflowShift], [x0, x1]: [f64; 2], y: f64, top: f64, bottom: f64) -> bool {
    let dy = reflow_dy(shifts, x0, x1, y);
    shifts.iter().any(|s| {
        (dy > 0.0 && s.moves(x0, x1, y) && bottom + dy > s.foot_y)
            || (y >= s.foot_y && top < s.live_y && s.in_column(x0, x1))
    })
}

/// Top (sp) of a page number that is no line of its own, as in LaTeX's plain page style: the
/// glyphs that end `other`, low on the page and clear of all above them. The last row of a body
/// table or a centred line in `other` is as near the row above as any text.
fn page_number_top(dl: &DisplayList, page_h: f64) -> Option<f64> {
    let num = |it: &Value, i: usize| it[i].as_f64().unwrap_or(0.0);
    let drawn = || {
        dl.other
            .iter()
            .filter(|it| matches!(it[0].as_str(), Some("g" | "r" | "i")))
    };
    let last = drawn().next_back().filter(|it| it[0] == "g")?;
    let y = num(last, 5);
    let font = dl.fonts.get(&last[1].to_string());
    let size = font.and_then(|f| f.size).unwrap_or(655360.0);
    let bottoms = drawn()
        .map(|it| match it[0].as_str() {
            Some("g") => num(it, 5),
            Some("r") => num(it, 2) + num(it, 4),
            _ => num(it, 3) + num(it, 5),
        })
        .filter(|b| (b - y).abs() > MATCH_TOLERANCE)
        .chain(dl.lines.iter().map(|l| l.y + l.d));
    let clear = bottoms.fold(0.0, f64::max) < y - 1.5 * size;
    (clear && y > 0.75 * page_h).then_some(y - size)
}

/// How far a line of the layout moves; one without a unit (a footnote's) stays.
fn line_dy(shifts: &[ReflowShift], l: &Line) -> f64 {
    if l.unit.is_some() {
        reflow_dy(shifts, l.x, l.x + l.w, l.y)
    } else {
        0.0
    }
}

struct Overlay {
    dl: Arc<DisplayList>,
    fragments: Vec<Fragment>,
    revision: u64,
}

impl Overlay {
    /// How far the last line of `f` goes under its baseline.
    fn last_depth(&self, f: &Fragment) -> f64 {
        let last = f.first_line + f.baselines.len() - 2;
        self.dl.lines.get(last).map_or(0.0, |l| l.d)
    }
}

#[derive(Default)]
pub struct Preview {
    pub pages: BTreeMap<u32, Arc<DisplayList>>,
    pub pages_total: u32,
    /// Pages the display list cannot draw exactly (TikZ and the like).
    pub inexact: BTreeSet<u32>,
    placements: HashMap<u64, Vec<Fragment>>,
    overlays: HashMap<u64, Overlay>,
    // Page and line indices are stable across edits and live paragraph replies.
    placed_lines: HashMap<u64, Vec<(u32, usize)>>,
    free_lines: Vec<(u32, usize)>,
    // The shifts on each page with live paragraphs, worked out when either changes.
    reflow: BTreeMap<u32, Vec<ReflowShift>>,
    // The units as they come in the source, and where those the layout does not have yet go.
    order: Vec<u64>,
    new: HashMap<u64, NewUnit>,
}

/// Where a live paragraph that the layout does not have goes. (rtex puts it a line under the one
/// before it, over what follows that.)
#[derive(Clone, Copy, Default)]
struct NewUnit {
    /// How much lower than rtex put it (sp).
    dy: f64,
    /// How much room it takes.
    room: f64,
    /// Its rows under this wait for the full pass: what is above it has pushed it down there.
    foot_y: Option<f64>,
}

/// The last row of a unit: where the layout has it, and where it is drawn now (sp).
#[derive(Clone, Copy)]
struct Tail {
    page: u32,
    old_y: f64,
    /// Where rtex has it now, not moved with the page.
    live_y: f64,
    y: f64,
    /// What is above it has grown and moved it down.
    pushed: bool,
    /// How far from the row before it, if there is one.
    step: Option<f64>,
    column: (f64, f64),
}

/// A line of a unit where it is drawn now, with its box on the page in sp.
#[derive(Clone)]
pub struct PlacedRow {
    pub page: u32,
    pub row: Row,
    /// x, top, right, bottom
    pub bbox: [f64; 4],
    /// Set at natural width (no glue stretch): a display formula, a centred line.
    pub display: bool,
}

impl Preview {
    /// Install a background layout; returns the pages to redraw. Overlays from revisions at or
    /// after `stale_since` stay, the layout does not include them yet.
    pub fn apply_layout(
        &mut self,
        pages: Vec<PageUpdate>,
        pages_total: u32,
        placements: Vec<Placement>,
        stale_since: Option<u64>,
    ) -> BTreeSet<u32> {
        // pages with overlays redraw: where they draw, and where they hid the layout's lines
        // (a removed paragraph's overlay draws nothing but blanks its old lines)
        let mut dirty: BTreeSet<u32> = self
            .overlays
            .iter()
            .flat_map(|(id, o)| {
                o.fragments
                    .iter()
                    .chain(self.placements.get(id).into_iter().flatten())
                    .map(|f| f.page)
            })
            .collect();
        for p in pages {
            dirty.insert(p.page);
            if p.exact {
                self.inexact.remove(&p.page);
            } else {
                self.inexact.insert(p.page);
            }
            self.pages.insert(p.page, Arc::new(p.dl));
        }
        self.pages_total = pages_total;
        self.pages.retain(|n, _| *n <= pages_total);
        self.placements = placements
            .into_iter()
            .map(|p| (p.par_id, p.fragments))
            .collect();
        self.index_lines();
        let placements = &self.placements;
        self.overlays.retain(|id, ov| {
            if stale_since.is_none_or(|s| ov.revision < s) {
                return false;
            }
            if let Some(placed) = placements.get(id) {
                ov.fragments = reanchor(placed, &ov.dl);
            }
            dirty.extend(ov.fragments.iter().map(|f| f.page));
            true
        });
        self.index_reflow();
        dirty.retain(|n| *n <= pages_total);
        dirty
    }

    /// Install a fast-path result; returns the pages to redraw.
    pub fn apply_paragraph(
        &mut self,
        par_id: u64,
        dl: DisplayList,
        fragments: Vec<Fragment>,
        revision: u64,
    ) -> BTreeSet<u32> {
        let mut dirty: BTreeSet<u32> = fragments.iter().map(|f| f.page).collect();
        if let Some(old) = self.overlays.get(&par_id) {
            dirty.extend(old.fragments.iter().map(|f| f.page));
        }
        dirty.extend(
            self.placements
                .get(&par_id)
                .into_iter()
                .flatten()
                .map(|f| f.page),
        );
        self.overlays.insert(
            par_id,
            Overlay {
                dl: Arc::new(dl),
                fragments,
                revision,
            },
        );
        self.index_reflow();
        dirty
    }

    /// Indices of the page's lines that belong to unit `par_id` in the last layout: lines at its
    /// placement rows, plus every other line of the same capture unit (`line.unit`).
    fn own_lines(&self, page: u32, par_id: u64) -> BTreeSet<usize> {
        let mut set = BTreeSet::new();
        let Some(dl) = self.pages.get(&page) else {
            return set;
        };
        let mut units = BTreeSet::new();
        for f in self
            .placements
            .get(&par_id)
            .into_iter()
            .flatten()
            .filter(|f| f.page == page)
        {
            for (k, &base) in f.baselines.iter().enumerate() {
                let x = f.xs.get(k).copied().unwrap_or(f.x);
                for (i, line) in dl.lines.iter().enumerate() {
                    if (line.y - base).abs() <= MATCH_TOLERANCE
                        && (line.x - x).abs() <= MATCH_TOLERANCE
                    {
                        set.insert(i);
                        units.extend(line.unit);
                    }
                }
            }
        }
        for (i, line) in dl.lines.iter().enumerate() {
            if line.unit.is_some_and(|u| units.contains(&u)) {
                set.insert(i);
            }
        }
        set
    }

    /// Vertical reflow shifts from active live overlays on `page` whose height changed before
    /// the background pass catches up.
    pub fn reflow_for_page(&self, page: u32) -> &[ReflowShift] {
        self.reflow.get(&page).map_or(&[], Vec::as_slice)
    }

    /// The units as they come in the source; returns the pages to redraw.
    pub fn set_order(&mut self, order: Vec<u64>) -> BTreeSet<u32> {
        if self.order == order {
            return BTreeSet::new();
        }
        self.order = order;
        let placed = |id: &&u64| !self.placements.contains_key(id);
        let new = self.overlays.iter().filter(|(id, _)| placed(id));
        let pages = new
            .flat_map(|(_, o)| o.fragments.iter().map(|f| f.page))
            .collect();
        self.index_reflow();
        pages
    }

    /// How much room the paragraphs that the layout does not have take on `page` (sp).
    pub fn made_room(&self, page: u32) -> f64 {
        let on_page = |id: &&u64| self.overlays[id].fragments.iter().any(|f| f.page == page);
        let new = self.new.iter().filter(|(id, _)| on_page(id));
        new.map(|(_, n)| n.room).sum()
    }

    fn index_reflow(&mut self) {
        let pages: BTreeSet<u32> = self
            .overlays
            .values()
            .flat_map(|o| o.fragments.iter().map(|f| f.page))
            .collect();
        self.reflow = pages
            .into_iter()
            .map(|p| (p, self.page_shifts(p)))
            .collect();
        self.place_new();
    }

    /// Where what stays in place at the foot of a column of `page` begins (sp), under `after_y`:
    /// its footnotes, with their rule up to 4pt above, or the page number.
    pub fn foot(&self, page: u32, after_y: f64, (x0, x1): (f64, f64)) -> f64 {
        let Some(dl) = self.pages.get(&page) else {
            return f64::INFINITY;
        };
        let page_h = dl.page_height.unwrap_or(792.0 * 65536.0);
        // in every column: the page number can stand between two
        let page_foot = page_number_top(dl, page_h).unwrap_or(page_h - 36.0 * 65536.0);
        // lines without a unit stay in place
        dl.lines
            .iter()
            .filter(|l| l.unit.is_none() && l.y > after_y && l.x <= x1 && l.x + l.w >= x0)
            .map(|l| l.y - l.h - 5.0 * 65536.0)
            .fold(page_foot, f64::min)
    }

    /// The column `f` (a fragment of `par_id` where the layout has it) is in: a paragraph can
    /// start in the column before.
    fn column_of(&self, par_id: u64, f: &Fragment) -> (f64, f64) {
        let xs = || f.xs.iter().copied().chain([f.x]);
        let (at0, at1) = (
            xs().fold(f64::INFINITY, f64::min),
            xs().fold(f64::NEG_INFINITY, f64::max),
        );
        let (mut x0, mut x1) = (at0, at1);
        for &(p, idx) in self.placed_lines.get(&par_id).into_iter().flatten() {
            if p == f.page
                && let Some(l) = self.pages.get(&p).and_then(|dl| dl.lines.get(idx))
                && l.x <= at1 + MATCH_TOLERANCE
                && l.x + l.w >= at0 - MATCH_TOLERANCE
            {
                x0 = x0.min(l.x);
                x1 = x1.max(l.x + l.w);
            }
        }
        (x0, x1)
    }

    fn page_shifts(&self, page: u32) -> Vec<ReflowShift> {
        if !self.pages.contains_key(&page) || self.inexact.contains(&page) {
            return Vec::new();
        }
        let mut shifts = Vec::new();
        for (&par_id, ov) in &self.overlays {
            let old_frag = self.placements.get(&par_id).and_then(|fs| {
                fs.iter()
                    .rfind(|f| f.page == page && !f.baselines.is_empty())
            });
            let new_frag = ov
                .fragments
                .iter()
                .rfind(|f| f.page == page && !f.baselines.is_empty());
            let (Some(old_f), Some(new_f)) = (old_frag, new_frag) else {
                continue;
            };
            let old_bottom = *old_f.baselines.last().unwrap();
            let new_bottom = *new_f.baselines.last().unwrap();
            let dy = new_bottom - old_bottom;
            if dy.abs() <= MATCH_TOLERANCE {
                continue;
            }
            let (col_x0, col_x1) = self.column_of(par_id, old_f);
            // shortened out of that column: the last fragments are in two different ones
            if new_f.x < col_x0 - MATCH_TOLERANCE || new_f.x > col_x1 + MATCH_TOLERANCE {
                continue;
            }
            let after_y = old_bottom + MATCH_TOLERANCE;
            shifts.push(ReflowShift {
                after_y,
                foot_y: self.foot(page, after_y, (col_x0, col_x1)),
                live_y: new_bottom + ov.last_depth(new_f),
                col_x0,
                col_x1,
                dy,
            });
        }
        shifts.sort_by(|a, b| a.after_y.total_cmp(&b.after_y));
        shifts
    }

    /// The live paragraphs that the layout does not have, each under the one before it in the
    /// source, or over the one after it; what follows makes room for them.
    fn place_new(&mut self) {
        self.new.clear();
        if self
            .overlays
            .keys()
            .all(|id| self.placements.contains_key(id))
        {
            return;
        }
        const LINE: f64 = 12.0 * 65536.0;
        let mut before: Option<Tail> = None;
        for (i, &id) in self.order.iter().enumerate() {
            let ov = self.overlays.get(&id);
            let old = self.placements.get(&id).and_then(|fs| fs.last());
            let live = match ov {
                Some(ov) => ov.fragments.last(),
                None => old,
            };
            let Some(f) = live.filter(|f| !f.baselines.is_empty()) else {
                continue;
            };
            let (first, last) = (f.baselines[0], *f.baselines.last().unwrap());
            let rows = f.baselines.len();
            let step = (rows > 1).then(|| last - f.baselines[rows - 2]);
            let step = step.filter(|s| *s > 0.0);
            if let Some(old) = old.filter(|f| !f.baselines.is_empty()) {
                let column = self.column_of(id, old);
                let moved = reflow_dy(self.reflow_for_page(f.page), column.0, column.1, first);
                before = Some(Tail {
                    page: old.page,
                    old_y: *old.baselines.last().unwrap(),
                    live_y: last,
                    y: last + moved,
                    pushed: moved > 0.0,
                    step,
                    column,
                });
                continue;
            }
            let Some(ov) = ov.filter(|_| !self.inexact.contains(&f.page)) else {
                continue;
            };
            let high = last - first;
            let (tail, step) = match before.filter(|t| t.page == f.page) {
                Some(t) => {
                    let apart = Some(first - t.live_y).filter(|d| *d > 0.0);
                    let step = step.or(t.step).or(apart).unwrap_or(LINE);
                    (t, step)
                }
                // over the first unit the layout has: in its place
                None => {
                    let placed = |id: &u64| Some((*id, self.placements.get(id)?.first()?));
                    let next = self.order[i + 1..].iter().find_map(placed);
                    let Some((next, n)) = next.filter(|(_, n)| n.page == f.page) else {
                        continue;
                    };
                    let step = step.unwrap_or(LINE);
                    let over = n.baselines.first().map_or(n.x, |y| y - step);
                    let tail = Tail {
                        page: n.page,
                        old_y: over,
                        live_y: over,
                        y: over,
                        pushed: false,
                        step: None,
                        column: self.column_of(next, n),
                    };
                    (tail, step)
                }
            };
            let dy = tail.y + step - first;
            let after_y = tail.old_y + MATCH_TOLERANCE;
            let foot_y = self.foot(f.page, after_y, tail.column);
            let new = NewUnit {
                dy,
                room: high + step,
                foot_y: tail.pushed.then_some(foot_y),
            };
            let shift = ReflowShift {
                after_y,
                foot_y,
                live_y: last + dy + ov.last_depth(f),
                col_x0: tail.column.0,
                col_x1: tail.column.1,
                dy: high + step,
            };
            before = Some(Tail {
                live_y: last,
                y: last + dy,
                step: Some(step),
                ..tail
            });
            self.new.insert(id, new);
            let shifts = self.reflow.entry(f.page).or_default();
            shifts.push(shift);
            shifts.sort_by(|a, b| a.after_y.total_cmp(&b.after_y));
        }
    }

    /// The live rows of `ov`, each with its page and whether it waits undrawn.
    fn overlay_rows(&self, (id, ov): (&u64, &Overlay), page: Option<u32>) -> Vec<(u32, Row, bool)> {
        let new = self.new.get(id);
        let mut out = vec![];
        for f in ov
            .fragments
            .iter()
            .filter(|f| page.is_none_or(|p| p == f.page))
        {
            let shifts = self.reflow_for_page(f.page);
            let first_base = f.baselines.first().copied().unwrap_or(0.0);
            let col_x0 = f.xs.iter().copied().fold(f.x, f64::min);
            let col_x1 = f
                .baselines
                .iter()
                .enumerate()
                .filter_map(|(k, _)| ov.dl.lines.get(f.first_line + k - 1))
                .map(|l| f.x + l.w)
                .fold(col_x0, f64::max);
            // Shift this overlay if another overlay strictly above it on the same page grew/shrank.
            let extra_dy = match new {
                Some(new) => new.dy,
                None => reflow_dy(shifts, col_x0, col_x1, first_base),
            };
            for (k, &base) in f.baselines.iter().enumerate() {
                let idx = f.first_line + k - 1;
                let Some(line) = ov.dl.lines.get(idx) else {
                    continue;
                };
                let x = f.xs.get(k).copied().unwrap_or(f.x);
                out.push((
                    f.page,
                    Row {
                        dl: ov.dl.clone(),
                        line: idx,
                        dx: x - line.x,
                        dy: base - line.y + extra_dy,
                    },
                    match new {
                        Some(new) => new.foot_y.is_some_and(|y| base + new.dy + line.d > y),
                        None => waits(
                            shifts,
                            [col_x0, col_x1],
                            first_base,
                            base - line.h,
                            base + line.d,
                        ),
                    },
                ));
            }
        }
        out
    }

    /// What `page` draws: its own lines minus those replaced by overlays, the overlay rows, and
    /// the boxes (sp) of the replaced lines. Lines pushed over the page's foot wait, undrawn, for
    /// the layout that moves them to the next page, and the foot for an edited paragraph over it.
    pub fn page_parts(&self, page: u32) -> (Vec<Row>, Vec<Row>, Vec<[f64; 4]>) {
        let Some(dl) = self.pages.get(&page) else {
            return Default::default();
        };
        let shifts = self.reflow_for_page(page);
        let hidden: BTreeSet<usize> = self
            .overlays
            .keys()
            .filter_map(|id| self.placed_lines.get(id))
            .flatten()
            .filter_map(|&(p, i)| (p == page).then_some(i))
            .collect();
        let own = (0..dl.lines.len())
            .filter(|i| !hidden.contains(i))
            .filter(|&i| {
                let l = &dl.lines[i];
                !waits(shifts, [l.x, l.x + l.w], l.y, l.y - l.h, l.y + l.d)
            })
            .map(|i| Row {
                dl: dl.clone(),
                line: i,
                dx: 0.0,
                dy: line_dy(shifts, &dl.lines[i]),
            })
            .collect();
        let live = self
            .overlays
            .iter()
            .flat_map(|ov| self.overlay_rows(ov, Some(page)))
            .filter(|(.., waits)| !waits)
            .map(|(_, r, _)| r)
            .collect();
        let boxes = hidden
            .iter()
            .map(|&i| &dl.lines[i])
            .map(|l| [l.x, l.y - l.h, l.x + l.w, l.y + l.d])
            .collect();
        (own, live, boxes)
    }

    /// Match the layout's line positions once. A live overlay can hide its unit's
    /// original lines, but cannot change which lines the layout assigned to it.
    fn index_lines(&mut self) {
        self.placed_lines.clear();
        self.free_lines.clear();
        let mut owned = BTreeMap::new();
        for (&id, fragments) in &self.placements {
            let pages: BTreeSet<_> = fragments.iter().map(|f| f.page).collect();
            let mut lines = vec![];
            for p in pages {
                let Some(dl) = self.pages.get(&p) else {
                    continue;
                };
                let used = owned
                    .entry(p)
                    .or_insert_with(|| vec![false; dl.lines.len()]);
                for i in self.own_lines(p, id) {
                    used[i] = true;
                    lines.push((p, i));
                }
            }
            self.placed_lines.insert(id, lines);
        }
        for (&p, dl) in &self.pages {
            let used = owned.get(&p);
            for (i, line) in dl.lines.iter().enumerate() {
                if line.unit.is_some() && !used.is_some_and(|u| u[i]) {
                    self.free_lines.push((p, i));
                }
            }
        }
    }

    fn layout_row(&self, (page, line): (u32, usize)) -> PlacedRow {
        let dl = self.pages[&page].clone();
        let dy = line_dy(self.reflow_for_page(page), &dl.lines[line]);
        placed(
            page,
            Row {
                dl,
                line,
                dx: 0.,
                dy,
            },
        )
    }

    /// The rows of unit `par_id` where they are drawn now, in order.
    pub fn unit_rows(&self, par_id: u64) -> Vec<PlacedRow> {
        if let Some(ov) = self.overlays.get_key_value(&par_id) {
            return self
                .overlay_rows(ov, None)
                .into_iter()
                .map(|(p, r, _)| placed(p, r))
                .collect();
        }
        self.placed_lines
            .get(&par_id)
            .into_iter()
            .flatten()
            .map(|&line| self.layout_row(line))
            .collect()
    }

    /// Every line of `page`.
    pub fn rows_of(&self, page: u32) -> Vec<PlacedRow> {
        let lines = self.pages.get(&page).map_or(0, |dl| dl.lines.len());
        (0..lines).map(|i| self.layout_row((page, i))).collect()
    }

    /// Captured lines without a placement, in page order. Running heads have no unit.
    pub fn unplaced_rows(&self) -> Vec<PlacedRow> {
        self.free_lines
            .iter()
            .map(|&line| self.layout_row(line))
            .collect()
    }

    /// Images drawn directly in vertical-mode boxes (`dl.other`, such as `\centerline{\includegraphics{…}}`),
    /// which have no line entry in `dl.lines`: `(page, [left, top, right, bottom])` in sp.
    pub fn unplaced_images(&self) -> Vec<(u32, [f64; 4])> {
        let num = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0);
        let mul = |a: [f64; 6], b: [f64; 6]| {
            [
                a[0] * b[0] + a[2] * b[1],
                a[1] * b[0] + a[3] * b[1],
                a[0] * b[2] + a[2] * b[3],
                a[1] * b[2] + a[3] * b[3],
                a[0] * b[4] + a[2] * b[5] + a[4],
                a[1] * b[4] + a[3] * b[5] + a[5],
            ]
        };
        const ID: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let mut out = vec![];
        for (&page, dl) in &self.pages {
            let shifts = self.reflow_for_page(page);
            let mut cur = ID;
            let mut stack = vec![];
            for it in &dl.other {
                let Some(a) = it.as_array() else { continue };
                match a.first().and_then(serde_json::Value::as_str) {
                    Some("M") if a.len() >= 4 => match a[1].as_str() {
                        Some("save") => stack.push(cur),
                        Some("restore") => cur = stack.pop().unwrap_or(ID),
                        _ => {
                            let v: Vec<f64> = a
                                .get(4)
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .split_whitespace()
                                .filter_map(|t| t.parse().ok())
                                .collect();
                            if v.len() == 4 {
                                let (ma, mb, mc, md) = (v[0], -v[1], -v[2], v[3]);
                                let (px, py) = (num(&a[2]), num(&a[3]));
                                cur = mul(
                                    cur,
                                    [
                                        ma,
                                        mb,
                                        mc,
                                        md,
                                        px - (ma * px + mc * py),
                                        py - (mb * px + md * py),
                                    ],
                                );
                            }
                        }
                    },
                    Some("i") if a.len() >= 6 => {
                        let id = a[1].as_i64().unwrap_or(0).to_string();
                        if dl.images_info.get(&id).is_some_and(|i| i.cached_picture) {
                            continue;
                        }
                        let (x, y) = (num(&a[2]), num(&a[3]));
                        let (ax, ay, aw, ah) = (
                            cur[0] * x + cur[4],
                            cur[3] * y + cur[5],
                            num(&a[4]) * cur[0],
                            num(&a[5]) * cur[3],
                        );
                        if aw.abs() > 0.0 && ah.abs() > 0.0 {
                            let (x0, x1) = (ax.min(ax + aw), ax.max(ax + aw));
                            let (y0, y1) = (ay.min(ay + ah), ay.max(ay + ah));
                            let dy = reflow_dy(shifts, x0, x1, y0);
                            out.push((page, [x0, y0 + dy, x1, y1 + dy]));
                        }
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

fn placed(page: u32, row: Row) -> PlacedRow {
    let l = &row.dl.lines[row.line];
    let (x, y) = (l.x + row.dx, l.y + row.dy);
    PlacedRow {
        page,
        bbox: [x, y - l.h, x + l.w, y + l.d],
        display: l.gsign == 0,
        row,
    }
}

/// Place a unit's rows at a layout's placement rows (rtex layout.rs `fragments`): rows are
/// positioned relative to the first placement row of each page column (a row above the one before
/// starts a column); extra rows continue on the last.
fn reanchor(placed: &[Fragment], dl: &DisplayList) -> Vec<Fragment> {
    let rows = &dl.lines;
    let pl: Vec<(u32, f64, f64)> = placed
        .iter()
        .flat_map(|f| {
            f.baselines
                .iter()
                .enumerate()
                .map(move |(k, &y)| (f.page, f.xs.get(k).copied().unwrap_or(f.x), y))
        })
        .collect();
    let mut frags = vec![];
    let mut i = 0;
    while i < pl.len() && i < rows.len() {
        let (page, ax0, ay0) = pl[i];
        let (rx, ry) = (rows[i].x, rows[i].y);
        let first = i;
        let (mut xs, mut baselines) = (vec![], vec![]);
        while i < rows.len()
            && (i >= pl.len() || (pl[i].0 == page && (i == first || pl[i].2 > pl[i - 1].2)))
        {
            xs.push(ax0 + rows[i].x - rx);
            baselines.push(ay0 + rows[i].y - ry);
            i += 1;
        }
        frags.push(Fragment {
            page,
            first_line: first + 1,
            x: xs[0],
            xs,
            baselines,
        });
    }
    frags
}

#[cfg(test)]
mod tests {
    use super::*;

    fn val<T: serde::de::DeserializeOwned>(j: &str) -> T {
        serde_json::from_str(j).unwrap()
    }

    #[test]
    fn line_index_tracks_layout_replacements_and_missing_pages() {
        let mut preview = Preview::default();
        let page: PageUpdate = val(
            r#"{"page":1,"dl":{"lines":[{"unit":1,"x":0,"y":10,"w":1,"h":1,"d":0,"items":[]},{"unit":2,"x":0,"y":1000,"w":1,"h":1,"d":0,"items":[]}]}}"#,
        );
        let placement: Placement = val(
            r#"{"par_id":3,"fragments":[{"page":1,"first_line":1,"x":0,"xs":[],"baselines":[10]}]}"#,
        );
        preview.apply_layout(vec![], 1, vec![placement.clone()], None);
        assert!(preview.unit_rows(3).is_empty());
        preview.apply_layout(vec![page], 1, vec![placement], None);
        assert_eq!(preview.unit_rows(3)[0].row.line, 0);
        assert_eq!(preview.unplaced_rows()[0].row.line, 1);
        preview.apply_paragraph(3, val(r#"{"lines":[]}"#), vec![], 2);
        assert!(preview.unit_rows(3).is_empty());
        assert_eq!(preview.page_parts(1).0.len(), 1);
        assert_eq!(preview.unplaced_rows().len(), 1);
        preview.apply_layout(vec![], 1, vec![], None);
        assert!(preview.unit_rows(3).is_empty());
        assert_eq!(preview.unplaced_rows().len(), 2);
    }

    #[test]
    fn a_layout_redraws_pages_a_removed_paragraph_blanked() {
        let mut p = Preview::default();
        let page: PageUpdate = val(r#"{"page":1,"dl":{"lines":[]}}"#);
        let placed: Placement = val(
            r#"{"par_id":5,"fragments":[{"page":1,"first_line":1,"x":0,"xs":[0],"baselines":[10]}]}"#,
        );
        p.apply_layout(vec![page], 1, vec![placed], None);
        // the paragraph is deleted: its overlay has no fragments
        p.apply_paragraph(5, val(r#"{"lines":[]}"#), vec![], 2);
        // an unchanged layout (undo restored the text) must still redraw page 1
        let dirty = p.apply_layout(vec![], 1, vec![], None);
        assert!(dirty.contains(&1));
    }

    #[test]
    fn live_reflow_shifts_following_same_column_content_and_keeps_footers_and_other_columns() {
        let pt = 65536.0;
        let mut preview = Preview::default();
        // Left column: par 1 (y=100pt), heading 2 (y=130pt), image in dl.other (y=160pt).
        // Right column: par 3 (x=320pt, y=130pt). Running footer (unit=null, y=750pt).
        let page: PageUpdate = val(&format!(
            r#"{{
                "page": 1,
                "dl": {{
                    "page_width": {},
                    "page_height": {},
                    "lines": [
                        {{"unit": 1, "x": {}, "y": {}, "w": {}, "h": {}, "d": 0, "items": []}},
                        {{"unit": 2, "x": {}, "y": {}, "w": {}, "h": {}, "d": 0, "items": []}},
                        {{"unit": 3, "x": {}, "y": {}, "w": {}, "h": {}, "d": 0, "items": []}},
                        {{"unit": null, "x": {}, "y": {}, "w": {}, "h": {}, "d": 0, "items": []}}
                    ],
                    "other": [
                        ["i", 1, {}, {}, {}, {}]
                    ],
                    "images_info": {{"1": {{"file": "qr.png", "cached_picture": false}}}}
                }}
            }}"#,
            612.0 * pt,
            792.0 * pt,
            72.0 * pt,
            100.0 * pt,
            200.0 * pt,
            10.0 * pt,
            72.0 * pt,
            130.0 * pt,
            200.0 * pt,
            10.0 * pt,
            320.0 * pt,
            130.0 * pt,
            200.0 * pt,
            10.0 * pt,
            72.0 * pt,
            750.0 * pt,
            200.0 * pt,
            10.0 * pt,
            100.0 * pt,
            160.0 * pt,
            100.0 * pt,
            100.0 * pt,
        ));
        let placements: Vec<Placement> = vec![
            val(&format!(
                r#"{{"par_id": 10, "fragments": [{{"page": 1, "first_line": 1, "x": {}, "xs": [{}], "baselines": [{}]}}]}}"#,
                72.0 * pt,
                72.0 * pt,
                100.0 * pt
            )),
            val(&format!(
                r#"{{"par_id": 20, "fragments": [{{"page": 1, "first_line": 1, "x": {}, "xs": [{}], "baselines": [{}]}}]}}"#,
                72.0 * pt,
                72.0 * pt,
                130.0 * pt
            )),
            val(&format!(
                r#"{{"par_id": 30, "fragments": [{{"page": 1, "first_line": 1, "x": {}, "xs": [{}], "baselines": [{}]}}]}}"#,
                320.0 * pt,
                320.0 * pt,
                130.0 * pt
            )),
        ];
        preview.apply_layout(vec![page], 1, placements, None);

        // Live edit grows par 10 by +14pt (from 1 line at 100pt to 2 lines at 100pt, 114pt).
        let live_dl: DisplayList = val(&format!(
            r#"{{"lines": [
                {{"unit": 1, "x": 0, "y": 0, "w": {}, "h": {}, "d": 0, "items": []}},
                {{"unit": 1, "x": 0, "y": {}, "w": {}, "h": {}, "d": 0, "items": []}}
            ]}}"#,
            200.0 * pt,
            10.0 * pt,
            14.0 * pt,
            200.0 * pt,
            10.0 * pt
        ));
        let live_frags: Vec<Fragment> = vec![val(&format!(
            r#"{{"page": 1, "first_line": 1, "x": {}, "xs": [{}, {}], "baselines": [{}, {}]}}"#,
            72.0 * pt,
            72.0 * pt,
            72.0 * pt,
            100.0 * pt,
            114.0 * pt
        ))];
        preview.apply_paragraph(10, live_dl, live_frags, 2);

        let (own, _live, _clear) = preview.page_parts(1);
        // Heading 2 (line 1, left col) shifted down by +14pt.
        let h2 = own.iter().find(|r| r.line == 1).unwrap();
        assert!((h2.dy - 14.0 * pt).abs() < 1.0);
        // Par 3 (line 2, right col) did NOT shift.
        let p3 = own.iter().find(|r| r.line == 2).unwrap();
        assert!(p3.dy.abs() < 1.0);
        // Running footer (line 3, unit=None) did NOT shift.
        let footer = own.iter().find(|r| r.line == 3).unwrap();
        assert!(footer.dy.abs() < 1.0);
        // Hit-testing boxes for par 20 and unplaced QR image shifted down by +14pt too.
        assert!((preview.unit_rows(20)[0].row.dy - 14.0 * pt).abs() < 1.0);
        let imgs = preview.unplaced_images();
        assert_eq!(imgs.len(), 1);
        assert!((imgs[0].1[1] - 174.0 * pt).abs() < 1.0);
    }

    /// A page of `lines`, each its unit, x, baseline and width in pt, with `other` on it.
    fn page_of(lines: &[(Option<i64>, f64, f64, f64)], other: serde_json::Value) -> PageUpdate {
        let pt = 65536.0;
        let lines: Vec<_> = lines
            .iter()
            .map(|(unit, x, y, w)| {
                serde_json::json!({"unit": unit, "x": x * pt, "y": y * pt, "w": w * pt,
                    "h": 7.0 * pt, "d": 2.0 * pt, "items": []})
            })
            .collect();
        serde_json::from_value(
            serde_json::json!({"page": 1, "dl": {"page_width": 612.0 * pt,
            "page_height": 792.0 * pt, "lines": lines, "other": other}}),
        )
        .unwrap()
    }

    /// A page column's rows of a paragraph on page 1, in pt.
    fn fragment(first_line: usize, x: f64, baselines: &[f64]) -> Fragment {
        let sp = |v: &f64| v * 65536.0;
        Fragment {
            page: 1,
            first_line,
            x: sp(&x),
            xs: vec![sp(&x); baselines.len()],
            baselines: baselines.iter().map(sp).collect(),
        }
    }

    /// `n` lines 200pt wide and 12pt apart, as a live paragraph comes.
    fn live_lines(n: usize) -> DisplayList {
        let rows: Vec<_> = (0..n)
            .map(|i| (Some(1), 0.0, 12.0 * i as f64, 200.0))
            .collect();
        page_of(&rows, serde_json::json!([])).dl
    }

    /// Baselines (pt) of `rows` where they are drawn; live paragraphs come in any order.
    fn drawn(rows: &[Row]) -> Vec<f64> {
        let y = |r: &Row| (r.dl.lines[r.line].y + r.dy) / 65536.0;
        let mut ys: Vec<f64> = rows.iter().map(y).collect();
        ys.sort_by(f64::total_cmp);
        ys
    }

    #[test]
    fn a_paragraph_across_two_columns_shifts_only_the_column_it_ends_in() {
        // left: paragraph 1, then 2, which goes on at the top of the right column, before 3
        let page = page_of(
            &[
                (Some(1), 72.0, 588.0, 200.0),
                (Some(2), 72.0, 600.0, 200.0),
                (Some(2), 72.0, 612.0, 200.0),
                (Some(2), 320.0, 72.0, 200.0),
                (Some(3), 320.0, 84.0, 200.0),
            ],
            serde_json::json!([]),
        );
        let placements = vec![
            Placement {
                par_id: 1,
                fragments: vec![fragment(1, 72.0, &[588.0])],
            },
            Placement {
                par_id: 2,
                fragments: vec![
                    fragment(1, 72.0, &[600.0, 612.0]),
                    fragment(3, 320.0, &[72.0]),
                ],
            },
            Placement {
                par_id: 3,
                fragments: vec![fragment(1, 320.0, &[84.0])],
            },
        ];
        let mut p = Preview::default();
        p.apply_layout(vec![page], 1, placements.clone(), None);
        // two lines longer
        p.apply_paragraph(
            2,
            live_lines(5),
            vec![
                fragment(1, 72.0, &[600.0, 612.0]),
                fragment(3, 320.0, &[72.0, 84.0, 96.0]),
            ],
            2,
        );
        let (own, live, _) = p.page_parts(1);
        assert_eq!(drawn(&own), [108.0, 588.0], "only paragraph 3 moves");
        assert_eq!(drawn(&live), [72.0, 84.0, 96.0, 600.0, 612.0]);
        // a layout from before the edit keeps each column's lines in it
        p.apply_layout(vec![], 1, placements, Some(1));
        let (own, live, _) = p.page_parts(1);
        assert_eq!(drawn(&own), [108.0, 588.0]);
        assert_eq!(drawn(&live), [72.0, 84.0, 96.0, 600.0, 612.0]);
        // shortened out of the right column: nothing to measure there, so nothing moves
        p.apply_paragraph(2, live_lines(1), vec![fragment(1, 72.0, &[600.0])], 3);
        assert_eq!(drawn(&p.page_parts(1).0), [84.0, 588.0]);
    }

    #[test]
    fn shifted_lines_are_not_drawn_over_a_footnote() {
        let pt = 65536.0;
        // left: paragraphs 1 to 3 over a footnote and its rule; right: 4, as far down as the note
        let page = page_of(
            &[
                (Some(1), 72.0, 600.0, 200.0),
                (Some(2), 72.0, 612.0, 200.0),
                (Some(3), 72.0, 624.0, 200.0),
                (Some(3), 72.0, 636.0, 200.0),
                (None, 72.0, 669.0, 200.0),
                (Some(4), 320.0, 669.0, 200.0),
            ],
            serde_json::json!([["r", 72.0 * pt, 659.0 * pt, 80.0 * pt, 0.4 * pt]]),
        );
        let placement = |par_id, baselines: &[f64]| Placement {
            par_id,
            fragments: vec![fragment(1, 72.0, baselines)],
        };
        let mut p = Preview::default();
        p.apply_layout(
            vec![page],
            1,
            vec![
                placement(1, &[600.0]),
                placement(2, &[612.0]),
                placement(3, &[624.0, 636.0]),
            ],
            None,
        );
        assert_eq!(p.page_parts(1).0.len(), 6);
        // two lines more fit above the note for all but the last line
        p.apply_paragraph(
            1,
            live_lines(3),
            vec![fragment(1, 72.0, &[600.0, 612.0, 624.0])],
            2,
        );
        assert_eq!(drawn(&p.page_parts(1).0), [636.0, 648.0, 669.0, 669.0]);
        let rule = reflow_dy(p.reflow_for_page(1), 72.0 * pt, 152.0 * pt, 659.0 * pt);
        assert_eq!(rule, 0.0, "the note's rule stays with it");
        // the same once that paragraph is live too
        p.apply_paragraph(
            3,
            live_lines(2),
            vec![fragment(1, 72.0, &[624.0, 636.0])],
            3,
        );
        let (own, live, _) = p.page_parts(1);
        assert_eq!(drawn(&own), [636.0, 669.0, 669.0]);
        assert_eq!(drawn(&live), [600.0, 612.0, 624.0, 648.0]);
    }

    #[test]
    fn the_page_number_stays_while_the_text_above_it_moves() {
        let pt = 65536.0;
        let g = |x: f64, y: f64| serde_json::json!(["g", 1, 49, 1, x * pt, y * pt, 5.0 * pt, 0]);
        // paragraphs 1 and 2, with a table's row and rule in `other` between them
        let page = page_of(
            &[
                (Some(1), 72.0, 612.0, 400.0),
                (Some(1), 72.0, 624.0, 400.0),
                (Some(2), 72.0, 663.0, 400.0),
                (Some(2), 72.0, 675.0, 400.0),
            ],
            serde_json::json!([
                g(100.0, 640.0),
                ["r", 90.0 * pt, 643.0 * pt, 50.0 * pt, 0.4 * pt],
                g(304.0, 705.0)
            ]),
        );
        let placement = |par_id, baselines: &[f64]| Placement {
            par_id,
            fragments: vec![fragment(1, 72.0, baselines)],
        };
        let mut p = Preview::default();
        let placements = vec![placement(1, &[612.0, 624.0]), placement(2, &[663.0, 675.0])];
        p.apply_layout(vec![page], 1, placements, None);
        // how far a glyph of `other` at (x, y) moves; None: it waits
        let moved = |p: &Preview, x: f64, y: f64| {
            let (s, x, y) = (p.reflow_for_page(1), x * pt, y * pt);
            let gone = waits(s, [x, x], y, y - 10.0 * pt, y);
            (!gone).then(|| reflow_dy(s, x, x, y) / pt)
        };
        // two lines longer: the last line would reach the number, so it waits
        let longer = [612.0, 624.0, 636.0, 648.0];
        p.apply_paragraph(1, live_lines(4), vec![fragment(1, 72.0, &longer)], 2);
        assert_eq!(moved(&p, 304.0, 705.0), Some(0.0), "the page number stays");
        assert_eq!(moved(&p, 100.0, 640.0), Some(24.0), "the table moves");
        assert_eq!(drawn(&p.page_parts(1).0), [687.0]);
        // a line shorter
        p.apply_paragraph(1, live_lines(1), vec![fragment(1, 72.0, &[612.0])], 3);
        assert_eq!(moved(&p, 304.0, 705.0), Some(0.0), "the page number stays");
        assert_eq!(moved(&p, 100.0, 640.0), Some(-12.0), "the table moves");
        assert_eq!(drawn(&p.page_parts(1).0), [651.0, 663.0]);
    }

    #[test]
    fn only_a_page_number_is_taken_for_one() {
        let pt = 65536.0;
        let g = |y: f64| serde_json::json!(["g", 1, 49, 1, 304.0 * pt, y * pt, 5.0 * pt, 0]);
        let rule = |y: f64| serde_json::json!(["r", 72.0 * pt, y * pt, 50.0 * pt, 0.4 * pt]);
        let top = |other: &[Value]| {
            let line = [(Some(1), 72.0, 675.0, 400.0)];
            let dl = page_of(&line, serde_json::json!(other)).dl;
            page_number_top(&dl, 792.0 * pt).map(|y| y / pt)
        };
        assert_eq!(top(&[g(100.0), g(705.0), g(705.0)]), Some(695.0));
        assert_eq!(
            top(&[g(690.0), rule(694.0)]),
            None,
            "a table ends in its rule"
        );
        assert_eq!(
            top(&[g(687.0), g(699.0)]),
            None,
            "rows of a table without rules"
        );
        assert_eq!(top(&[g(687.0)]), None, "a centred line below the text");
        assert_eq!(top(&[g(100.0)]), None, "a running head");
        assert_eq!(top(&[]), None);
    }

    /// Paragraphs 1 to 3 of the source, of two lines, one and two, 12pt apart and a footnote under
    /// them; paragraph 9 is new, the way rtex gives it.
    fn with_new(order: &[u64], paragraphs: &[(u64, usize, &[f64])]) -> Preview {
        let page = page_of(
            &[
                (Some(1), 72.0, 600.0, 200.0),
                (Some(1), 72.0, 612.0, 200.0),
                (Some(2), 72.0, 624.0, 200.0),
                (Some(3), 72.0, 636.0, 200.0),
                (Some(3), 72.0, 648.0, 200.0),
                (None, 72.0, 700.0, 200.0),
                (Some(4), 320.0, 640.0, 200.0),
            ],
            serde_json::json!([]),
        );
        let placement = |par_id, x, baselines: &[f64]| Placement {
            par_id,
            fragments: vec![fragment(1, x, baselines)],
        };
        let mut p = Preview::default();
        p.apply_layout(
            vec![page],
            1,
            vec![
                placement(1, 72.0, &[600.0, 612.0]),
                placement(2, 72.0, &[624.0]),
                placement(3, 72.0, &[636.0, 648.0]),
                placement(4, 320.0, &[640.0]),
            ],
            None,
        );
        for (id, n, at) in paragraphs {
            let of = vec![fragment(1, 72.0, at)];
            p.apply_paragraph(*id, live_lines(*n), of, 2);
        }
        p.set_order(order.to_vec());
        p
    }

    #[test]
    fn a_new_paragraph_makes_room_for_itself() {
        let all = |p: &Preview| (drawn(&p.page_parts(1).0), drawn(&p.page_parts(1).1));
        // rtex puts it on the line of paragraph 3
        let p = with_new(&[1, 2, 9, 3, 4], &[(9, 1, &[636.0])]);
        let rest = |third: &[f64]| {
            let mut own = [&[600.0, 612.0, 624.0], third, &[700.0, 640.0]].concat();
            own.sort_by(f64::total_cmp);
            own
        };
        assert_eq!(all(&p), (rest(&[648.0, 660.0]), vec![636.0]));
        assert_eq!(p.unit_rows(9)[0].bbox[3], 638.0 * 65536.0);
        // its line wraps
        let p = with_new(&[1, 2, 9, 3, 4], &[(9, 2, &[636.0, 648.0])]);
        assert_eq!(all(&p), (rest(&[660.0, 672.0]), vec![636.0, 648.0]));
        // a second one after it, which rtex puts under it, and the first grown since then
        let two: [(u64, usize, &[f64]); 2] = [(9, 2, &[636.0, 648.0]), (10, 1, &[648.0])];
        let p = with_new(&[1, 2, 9, 10, 3, 4], &two);
        assert_eq!(all(&p), (rest(&[672.0, 684.0]), vec![636.0, 648.0, 660.0]));
        // under a paragraph grown by a line, which rtex has counted in
        let two: [(u64, usize, &[f64]); 2] = [(2, 2, &[624.0, 636.0]), (9, 1, &[648.0])];
        let p = with_new(&[1, 2, 9, 3, 4], &two);
        let own = vec![600.0, 612.0, 640.0, 660.0, 672.0, 700.0];
        assert_eq!(all(&p), (own, vec![624.0, 636.0, 648.0]));
        // under one that such a paragraph has moved
        let two: [(u64, usize, &[f64]); 2] = [(1, 3, &[600.0, 612.0, 624.0]), (9, 1, &[636.0])];
        let p = with_new(&[1, 2, 9, 3, 4], &two);
        let own = vec![636.0, 640.0, 660.0, 672.0, 700.0];
        assert_eq!(all(&p), (own, vec![600.0, 612.0, 624.0, 648.0]));
        // over the first one, in its place
        let p = with_new(&[9, 1, 2, 3, 4], &[(9, 1, &[588.0])]);
        let own = vec![612.0, 624.0, 636.0, 640.0, 648.0, 660.0, 700.0];
        assert_eq!(all(&p), (own, vec![600.0]));
        // the last lines wait where they would be on the footnote
        let long: Vec<f64> = (0..5).map(|i| 636.0 + 12.0 * i as f64).collect();
        let p = with_new(&[1, 2, 9, 3, 4], &[(9, 5, &long)]);
        assert_eq!(all(&p), (rest(&[]), long));
    }

    #[test]
    fn a_footnote_gives_way_to_the_paragraph_typed_over_it() {
        let pt = 65536.0;
        let page = page_of(
            &[
                (Some(1), 72.0, 640.0, 200.0),
                (None, 72.0, 669.0, 200.0),
                (None, 72.0, 679.0, 200.0),
            ],
            serde_json::json!([]),
        );
        let mut p = Preview::default();
        let placement = Placement {
            par_id: 1,
            fragments: vec![fragment(1, 72.0, &[640.0])],
        };
        p.apply_layout(vec![page], 1, vec![placement], None);
        let mut grow = |lines: &[f64]| {
            let live = live_lines(lines.len());
            p.apply_paragraph(1, live, vec![fragment(1, 72.0, lines)], 2);
            let (own, live, _) = p.page_parts(1);
            assert_eq!(drawn(&live), lines, "what is typed shows");
            let rule = [659.0 * pt, 659.4 * pt];
            let column = [72.0 * pt, 152.0 * pt];
            let no_rule = waits(p.reflow_for_page(1), column, rule[0], rule[0], rule[1]);
            (drawn(&own), no_rule)
        };
        assert_eq!(grow(&[640.0, 652.0]), (vec![669.0, 679.0], false));
        // over the note's rule and its first line, not its second
        assert_eq!(grow(&[640.0, 652.0, 664.0]), (vec![679.0], true));
    }
}
