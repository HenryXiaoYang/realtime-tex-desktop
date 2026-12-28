// Preview state: background pages plus fast-path overlays (realtime-tex docs/VERSIONING.md).
// A port of realtime-tex-vsc-plugin webview/model.ts.
use crate::engine::{DisplayList, Fragment, PageUpdate, Placement};
use crate::render::Row;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

const MATCH_TOLERANCE: f64 = 64.0; // sp

/// A temporary vertical shift applied to content below a live-edited paragraph that grew or
/// shrank before the background full pass finishes re-paginating the page.
#[derive(Clone, Debug, PartialEq)]
pub struct ReflowShift {
    /// Page-space baseline (sp) below which items shift.
    pub after_y: f64,
    /// Horizontal column span (sp) of the edited paragraph so multi-column pages stay independent.
    pub col_x0: f64,
    pub col_x1: f64,
    /// Vertical delta in sp (`> 0` pushes down, `< 0` pulls up).
    pub dy: f64,
}

/// Cumulative vertical reflow shift (sp) for an item spanning `[x0, x1]` at page-space `y`.
pub fn reflow_dy(shifts: &[ReflowShift], x0: f64, x1: f64, y: f64, footer_y: f64) -> f64 {
    if shifts.is_empty() || y >= footer_y {
        return 0.0;
    }
    const COL_PAD: f64 = 2.0 * 65536.0;
    shifts
        .iter()
        .filter(|s| y > s.after_y && x1 >= s.col_x0 - COL_PAD && x0 <= s.col_x1 + COL_PAD)
        .map(|s| s.dy)
        .sum()
}

struct Overlay {
    dl: Arc<DisplayList>,
    fragments: Vec<Fragment>,
    revision: u64,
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
    /// the background pass catches up, plus the page's running-footer threshold `footer_y`.
    pub fn reflow_for_page(&self, page: u32) -> (Vec<ReflowShift>, f64) {
        if self.inexact.contains(&page) || self.overlays.is_empty() {
            return (Vec::new(), f64::INFINITY);
        }
        let Some(dl) = self.pages.get(&page) else {
            return (Vec::new(), f64::INFINITY);
        };
        let page_w = dl.page_width.unwrap_or(612.0 * 65536.0);
        let page_h = dl.page_height.unwrap_or(792.0 * 65536.0);
        // Running footers have `unit: None` near the bottom of the page; never shift them.
        let footer_y = dl
            .lines
            .iter()
            .filter(|l| l.unit.is_none() && l.y > page_h * 0.85)
            .map(|l| l.y - l.h - MATCH_TOLERANCE)
            .fold(page_h - 36.0 * 65536.0, f64::min);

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
            let (mut col_x0, mut col_x1) = (f64::INFINITY, f64::NEG_INFINITY);
            for &(p, idx) in self.placed_lines.get(&par_id).into_iter().flatten() {
                if p == page
                    && let Some(l) = dl.lines.get(idx)
                {
                    col_x0 = col_x0.min(l.x);
                    col_x1 = col_x1.max(l.x + l.w);
                }
            }
            if !col_x0.is_finite() || col_x1 <= col_x0 {
                col_x0 = 0.0;
                col_x1 = page_w;
            }
            shifts.push(ReflowShift {
                after_y: old_bottom + MATCH_TOLERANCE,
                col_x0,
                col_x1,
                dy,
            });
        }
        shifts.sort_by(|a, b| a.after_y.total_cmp(&b.after_y));
        (shifts, footer_y)
    }

    fn overlay_rows(&self, ov: &Overlay, page: Option<u32>) -> Vec<(u32, Row)> {
        let mut out = vec![];
        for f in ov
            .fragments
            .iter()
            .filter(|f| page.is_none_or(|p| p == f.page))
        {
            let (shifts, footer_y) = self.reflow_for_page(f.page);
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
            let extra_dy = reflow_dy(&shifts, col_x0, col_x1, first_base, footer_y);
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
                ));
            }
        }
        out
    }

    /// What `page` draws: its own lines minus those replaced by overlays, the overlay rows, and
    /// the boxes (sp) of the replaced lines.
    pub fn page_parts(&self, page: u32) -> (Vec<Row>, Vec<Row>, Vec<[f64; 4]>) {
        let Some(dl) = self.pages.get(&page) else {
            return Default::default();
        };
        let (shifts, footer_y) = self.reflow_for_page(page);
        let hidden: BTreeSet<usize> = self
            .overlays
            .keys()
            .filter_map(|id| self.placed_lines.get(id))
            .flatten()
            .filter_map(|&(p, i)| (p == page).then_some(i))
            .collect();
        let own = (0..dl.lines.len())
            .filter(|i| !hidden.contains(i))
            .map(|i| {
                let l = &dl.lines[i];
                let dy = if l.unit.is_some() {
                    reflow_dy(&shifts, l.x, l.x + l.w, l.y, footer_y)
                } else {
                    0.0
                };
                Row {
                    dl: dl.clone(),
                    line: i,
                    dx: 0.0,
                    dy,
                }
            })
            .collect();
        let live = self
            .overlays
            .values()
            .flat_map(|ov| self.overlay_rows(ov, Some(page)))
            .map(|(_, r)| r)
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
        let (shifts, footer_y) = self.reflow_for_page(page);
        let l = &dl.lines[line];
        let dy = if l.unit.is_some() {
            reflow_dy(&shifts, l.x, l.x + l.w, l.y, footer_y)
        } else {
            0.0
        };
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
        if let Some(ov) = self.overlays.get(&par_id) {
            return self
                .overlay_rows(ov, None)
                .into_iter()
                .map(|(p, r)| placed(p, r))
                .collect();
        }
        self.placed_lines
            .get(&par_id)
            .into_iter()
            .flatten()
            .map(|&line| self.layout_row(line))
            .collect()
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
            let (shifts, footer_y) = self.reflow_for_page(page);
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
                            let dy = reflow_dy(&shifts, x0, x1, y0, footer_y);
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
/// positioned relative to the first placement row of each page; extra rows continue on the last.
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
        while i < rows.len() && (i >= pl.len() || pl[i].0 == page) {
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
}
