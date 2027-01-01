//! A first-frame approximation, not a second typesetter. Index words once on
//! the raster worker, then blit from that very texture. Geometry is in bp.
//! No edits, font loads, PDF reads or new textures in the pointer path.
use super::*;

#[derive(Clone, Copy, Debug)]
struct Word {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    base: f32,
}

#[derive(Clone)]
struct Row {
    unit: Option<i64>,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    base: f32,
    words: Vec<Word>,
    fixed: bool,
}

#[derive(Clone, Default)]
pub(in crate::ui::editor) struct Map {
    rows: Vec<Row>,
    runs: Vec<Range<usize>>,
    pub(super) body: bands::Body,
    baked: Vec<Placement>,
    height: f32,
    ink: Vec<(u32, u32)>,
    scale: f64,
    under: Option<(Arc<RenderImage>, [f32; 4])>,
}

fn bp(v: f64) -> f32 {
    (v / SP_PER_BP) as f32
}

impl Map {
    pub(in crate::ui::editor) fn build(
        job: &render::Job,
        baked: Vec<Placement>,
        protected: &[[f64; 4]],
        raster: &(u32, u32, Vec<u8>),
    ) -> Self {
        // Cache the horizontal extent of the printed ink at each scanline. TeX
        // often reports a full column even for a tiny standalone diagram.
        let paper = job.dark.map_or(255, |d| d.paper[0]);
        let ink = |p: &[u8]| p[..3].iter().any(|c| c.abs_diff(paper) > 16);
        let scanlines = raster
            .2
            .chunks_exact(4 * raster.0.max(1) as usize)
            .map(|row| {
                let mut pixels = row.chunks_exact(4);
                let Some(start) = pixels.position(ink) else {
                    return (0, 0);
                };
                let end = pixels.rposition(ink).map_or(start + 1, |n| start + n + 2);
                (start as u32, end as u32)
            })
            .collect();
        let mut map = Self {
            rows: vec![],
            runs: vec![],
            body: Default::default(),
            baked,
            height: bp(job.region[3]),
            ink: scanlines,
            scale: job.scale,
            under: None,
        };
        // PDF jobs have only the live overlays in rows; the base lines are in other.
        if let Some(dl) = job.other.as_ref().filter(|_| job.pdf.is_some()) {
            for l in &dl.lines {
                if !job.clear.iter().any(|r| r[0] == l.x && r[1] == l.y - l.h) {
                    map.add(l, 0., 0.);
                }
            }
        }
        for r in &job.rows {
            map.add(&r.dl.lines[r.line], r.dx, r.dy);
        }
        // A TeX line may enclose an entire tabular, including rules and text
        // at unrelated baselines. Its glyphs must never be rewrapped as prose.
        for row in &mut map.rows {
            row.fixed |= protected
                .iter()
                .any(|r| row.base >= bp(r[1]) - 0.2 && row.base <= bp(r[3]) + 0.2);
        }
        // Foreground tabular/TikZ labels can share a baseline with body text.
        // They move with the object crop, not as extra rows of the paragraph.
        map.rows.retain(|r| {
            r.unit.is_some()
                || !map.baked.iter().any(|o| {
                    let [l, t, u, v] = o.points.map(|p| bp(p as f64));
                    o.picture
                        && r.left >= l - 2.
                        && r.right <= u + 2.
                        && r.top >= t - 2.
                        && r.bottom <= v + 2.
                })
        });
        map.rows.sort_by(|a, b| a.base.total_cmp(&b.base));
        map.runs = map.index_runs();
        let bounds = map
            .rows
            .iter()
            .filter(|r| r.unit.is_some())
            .map(|r| (r.top, r.bottom))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        map.body = bands::Body::index(
            [bp(job.region[2]), map.height],
            (job.scale * SP_PER_BP) as f32,
            &map.ink,
            protected,
            bounds,
        );
        map
    }

    // Free-position pictures are baked over text in the PDF. Cache just the
    // affected rows from rtex, otherwise copying the obscured words would
    // scatter pieces of the picture over the page when turning Wrap on.
    pub(in crate::ui::editor) fn prepare_underlay(
        &mut self,
        job: &render::Job,
        pictures: &[Placement],
        fonts: &mut render::Resources,
    ) {
        let Some(dl) = &job.other else {
            return;
        };
        let Some([x, y, u, v]) = union(
            self.rows
                .iter()
                .filter(|r| {
                    !r.fixed
                        && pictures
                            .iter()
                            .any(|p| !p.wrap && p.cut(r.top, r.bottom).is_some())
                })
                .flat_map(|r| r.words.iter())
                .map(|w| [w.left, w.top, w.right, w.bottom].map(|n| n as f64 * SP_PER_BP)),
        ) else {
            return;
        };
        let pad = SP_PER_BP;
        let region = [x - pad, y - pad, u - x + 2. * pad, v - y + 2. * pad];
        let rows = dl
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                l.y >= y - pad && l.y <= v + pad && !l.items.iter().any(|item| item[0] == "i")
            })
            .map(|(line, _)| render::Row {
                dl: dl.clone(),
                line,
                dx: 0.,
                dy: 0.,
            })
            .collect();
        let extra = render::Job {
            rows,
            other: None,
            region,
            scale: job.scale.min((2_000_000. / (region[2] * region[3])).sqrt()),
            pdf: None,
            clear: vec![],
            dark: job.dark,
            other_reflow: vec![],
        };
        let (w, h, data) = render::render(fonts, &extra);
        self.under = Some((to_image(w, h, data), region.map(bp)));
    }
    pub(in crate::ui::editor) fn release(self, window: &mut Window) {
        if let Some((texture, _)) = self.under {
            let _ = window.drop_image(texture);
        }
    }

    // Snap a cut to actual white space between rows, not the nominal TeX
    // bounding box: a rule on the next table can be less than 1 bp away.
    pub(in crate::ui::editor) fn gap(&self, y: f64) -> Option<f64> {
        if self.scale <= 0. {
            return None;
        }
        let middle = (y * self.scale).round() as usize;
        let radius = (4. * SP_PER_BP * self.scale).ceil() as usize;
        let lo = middle.saturating_sub(radius);
        let hi = middle.saturating_add(radius).min(self.ink.len());
        let row = (lo..hi)
            .filter(|i| self.ink[*i].1 == 0)
            .min_by_key(|i| i.abs_diff(middle))?;
        Some((row as f64 + 0.5) / self.scale)
    }

    pub(in crate::ui::editor) fn trim(&self, rect: &mut [f64; 4]) {
        if self.scale <= 0. {
            return;
        }
        let begin = (rect[1] * self.scale).ceil() as usize;
        let end = ((rect[3] * self.scale).floor() as usize).min(self.ink.len());
        let mut x = u32::MAX;
        let mut y = 0;
        for &(a, b) in self.ink.get(begin..end).unwrap_or_default() {
            if a < b {
                x = x.min(a);
                y = y.max(b);
            }
        }
        let l = rect[0].max(x as f64 / self.scale - SP_PER_BP);
        let r = rect[2].min(y as f64 / self.scale + SP_PER_BP);
        if r > l {
            rect[0] = l;
            rect[2] = r;
        }
    }

    fn add(&mut self, l: &engine::Line, dx: f64, dy: f64) {
        let base = bp(l.y + dy);
        let top = base - bp(l.h) - 0.8;
        let bottom = base + bp(l.d) + 0.8;
        if bottom <= top || l.w <= 0. {
            return;
        }
        let mut words: Vec<Word> = vec![];
        // Equations and oversize titles must not break in the middle.
        let atomic = bottom - top > 14. || l.items.iter().any(|it| it[0] == "r");
        for it in &l.items {
            let Some(a) = it.as_array().filter(|a| a.len() >= 7 && a[0] == "g") else {
                continue;
            };
            let Some((x, advance)) = a[4].as_f64().zip(a[6].as_f64()) else {
                continue;
            };
            let x = bp(x + dx);
            let end = x + bp(advance);
            if !x.is_finite() || !end.is_finite() || end <= x {
                continue;
            }
            if let Some(last) = words.last_mut()
                && (atomic || x - last.right < 1.2)
            {
                last.left = last.left.min(x - 0.55);
                last.right = last.right.max(end + 0.55);
            } else {
                words.push(Word {
                    left: x - 0.55,
                    right: end + 0.55,
                    top,
                    bottom,
                    base,
                });
            }
        }
        if words.is_empty() {
            return;
        }
        let left = bp(l.x + dx).min(words[0].left);
        let right = bp(l.x + l.w + dx).max(words.last().unwrap().right);
        self.rows.push(Row {
            unit: l.unit,
            left,
            right,
            top,
            bottom,
            base,
            words,
            fixed: bottom - top > 24. || l.items.iter().any(|it| it[0] == "i"),
        });
    }
}

impl Placement {
    // Same full-band intersection and padding as page_wrap.lua. A sloping
    // line cuts a different interval on every row, not its bounding box.
    fn cut(&self, top: f32, bottom: f32) -> Option<(f32, f32)> {
        let [mut a, b, mut c, d] = self.points.map(|v| bp(v as f64));
        let pad = if self.picture {
            5.
        } else {
            4. + self.width as f32 / 20.
        };
        if top - pad >= b.max(d) || bottom + pad <= b.min(d) {
            return None;
        }
        if self.picture && !self.wrap {
            return Some((f32::MIN, f32::MAX));
        }
        if !self.picture && b != d {
            let x = |y: f32| a + (c - a) * ((y - b) / (d - b)).clamp(0., 1.);
            (a, c) = (x(top - pad), x(bottom + pad));
        }
        Some((a.min(c) - pad, a.max(c) + pad))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Blit {
    word: Word,
    x: f32,
    y: f32,
    scale: f32,
}

// Greedy word packing, preserving source order. Only paint a group if every
// word has a destination; never lose a tail when there is no room on this page.
fn pack(
    rows: &[Row],
    obstacles: &[Placement],
    top: f32,
    limit: f32,
    scale: f32,
    out: &mut Vec<Blit>,
) -> Option<f32> {
    let first = &rows[0];
    let left = rows.iter().map(|r| r.left).fold(first.left, f32::min);
    let right = rows.iter().map(|r| r.right).fold(first.right, f32::max);
    let above = rows.iter().map(|r| r.base - r.top).fold(0., f32::max) * scale;
    let below = rows.iter().map(|r| r.bottom - r.base).fold(0., f32::max) * scale;
    let step = (above + below + 0.35).max(11.8 * scale);
    let mut y = top;
    let mut words = rows.iter().flat_map(|r| &r.words).peekable();
    let mut cuts = vec![];
    while words.peek().is_some() {
        if y + above + below > limit + 0.1 {
            return None;
        }
        cuts.clear();
        cuts.extend(obstacles.iter().filter_map(|o| o.cut(y, y + above + below)));
        cuts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut x = left;
        for &(end, next) in cuts.iter().chain(std::iter::once(&(right, right))) {
            while let Some(&word) = words.peek() {
                let width = (word.right - word.left) * scale;
                if x + width > end.min(right) + 0.1 {
                    break;
                }
                out.push(Blit {
                    word: *word,
                    x,
                    y: y + above - (word.base - word.top) * scale,
                    scale,
                });
                x += width + 2.1 * scale;
                words.next();
            }
            x = x.max(next);
        }
        y += step;
    }
    Some(y - step + above + below)
}

impl Map {
    // The next paragraph can move, unlike a fixed table or a second column.
    // Keep paragraph runs separate so the final short line never acquires
    // words from the next unit. A run either moves in full or stays intact.
    fn index_runs(&self) -> Vec<Range<usize>> {
        let mut runs = Vec::new();
        let mut i = 0;
        while i < self.rows.len() {
            let start = i;
            let first = &self.rows[i];
            i += 1;
            while let Some(r) = self.rows.get(i) {
                let prev = &self.rows[i - 1];
                if r.fixed
                    || first.fixed
                    || r.unit != first.unit
                    || (r.left - first.left).abs() > 20.
                    || r.top < prev.bottom - 1.
                    || r.base - prev.base > 17.
                    || r.bottom - r.top > 14.
                {
                    break;
                }
                i += 1;
            }
            if !first.fixed
                && (start == 0 || self.rows[start - 1].bottom <= first.top + 1.)
                && self
                    .rows
                    .get(i)
                    .is_none_or(|r| r.top >= self.rows[i - 1].bottom - 1.)
            {
                runs.push(start..i);
            }
        }
        runs
    }

    // When a side exclusion is removed, a wrapped paragraph can lose several
    // baselines. Project the selected boundary back onto the full-width lines.
    pub(super) fn released_space(&self, id: u32, bottom: f64) -> f64 {
        let Some(old) = self.baked.iter().find(|p| p.id == id && p.wrap) else {
            return 0.;
        };
        let mut space = 0.;
        for run in &self.runs {
            let rows = &self.rows[run.clone()];
            let first = &rows[0];
            let last = rows.last().unwrap();
            if last.bottom > bp(bottom) + 2. {
                break;
            }
            if rows.len() < 2 || old.cut(first.top, last.bottom).is_none() {
                continue;
            }
            let mut line = 1;
            let mut x = first.left;
            for word in rows.iter().flat_map(|r| &r.words) {
                let w = word.right - word.left;
                if x + w > first.right + 0.1 {
                    line += 1;
                    x = first.left;
                }
                x += w + 2.1;
            }
            let step = (last.base - first.base) / (rows.len() - 1) as f32;
            space += rows.len().saturating_sub(line) as f32 * step;
        }
        space as f64 * SP_PER_BP
    }

    // A failed word pack is not permission to paint a picture over a row.
    // The caller can instead shift whole strips, including fixed blocks.
    pub(super) fn preview(&self, now: &[Placement]) -> Result<Vec<Blit>, Placement> {
        if now.len() == self.baked.len() && now.iter().all(|o| self.baked.contains(o)) {
            return Ok(Vec::new());
        }
        let mut covered = Vec::new();
        for o in now.iter().filter(|o| o.picture && !self.baked.contains(o)) {
            let mut touched = false;
            for r in &self.rows {
                let Some((l, u)) = o.cut(r.top, r.bottom) else {
                    continue;
                };
                touched = true;
                if l >= r.right || u <= r.left {
                    continue;
                }
                let min_slot = (0.25 * (r.right - r.left)).min(72.);
                if (l - r.left).max(r.right - u) < min_slot || r.fixed || r.bottom - r.top > 14. {
                    return Err(*o);
                }
                if r.words.iter().any(|w| w.right > l && w.left < u) {
                    covered.push((r.base, *o));
                }
            }
            if !touched && self.body.hits(o) {
                return Err(*o);
            }
        }
        let plan = self.plan(now);
        // The blits are emitted in source order; check completeness in a single pass.
        if !covered.is_empty() {
            let mut bases = plan.iter().map(|b| b.word.base).peekable();
            for (base, o) in covered {
                while bases.peek().is_some_and(|&v| v < base) {
                    bases.next();
                }
                if bases.peek() != Some(&base) {
                    return Err(o);
                }
            }
        }
        Ok(plan)
    }

    fn plan(&self, now: &[Placement]) -> Vec<Blit> {
        let mut out = vec![];
        let runs = &self.runs;
        let mut i = 0;
        while i < runs.len() {
            let start = i;
            let first = &self.rows[runs[i].start];
            i += 1;
            while i < runs.len() && runs[i - 1].end == runs[i].start {
                let next = &self.rows[runs[i].start];
                if (next.left - first.left).abs() > 20. || (next.right - first.right).abs() > 24. {
                    break;
                }
                i += 1;
            }
            let end = runs[i - 1].end;
            let limit = self.rows.get(end).map_or(self.height - 12., |r| r.top);
            let n = out.len();
            for scale in [1., 0.95, 0.9, 0.85, 0.8, 0.75, 0.7] {
                if self.chain(&runs[start..i], now, limit, scale, &mut out) {
                    break;
                }
                out.truncate(n);
            }
        }
        out
    }

    fn chain(
        &self,
        runs: &[Range<usize>],
        now: &[Placement],
        limit: f32,
        scale: f32,
        out: &mut Vec<Blit>,
    ) -> bool {
        let mut floor = 0f32;
        for run in runs {
            let rows = &self.rows[run.clone()];
            let first = &rows[0];
            let bottom = rows.last().unwrap().bottom;
            let mut top = first.top;
            // Close a baked band when toggling back to side wrap or moving it.
            for old in &self.baked {
                if old.picture && !old.wrap && !now.contains(old) {
                    let [_, y, _, v] = old.points.map(|v| bp(v as f64));
                    if (v..=v + 22.).contains(&first.top) {
                        top = top.min(y);
                    }
                }
            }
            top = top.max(floor);
            let hit = |o: &Placement, y, b| {
                o.cut(y, b)
                    .is_some_and(|(l, r)| l < first.right && r > first.left)
            };
            let touches = self.baked.iter().any(|o| hit(o, first.top, bottom))
                || now.iter().any(|o| hit(o, top, bottom + top - first.top));
            if !touches {
                if top == first.top {
                    floor = bottom;
                    continue;
                }
                // A displaced paragraph clear of both positions needs only a
                // translation. Keep TeX's spacing and paint one crop per line.
                let dy = top - first.top;
                if scale == 1.
                    && bottom + dy <= limit
                    && !now.iter().any(|o| hit(o, first.top, bottom))
                {
                    for row in rows {
                        let word = Word {
                            left: row.words[0].left,
                            right: row.words.last().unwrap().right,
                            top: row.top,
                            bottom: row.bottom,
                            base: row.base,
                        };
                        out.push(Blit {
                            word,
                            x: word.left,
                            y: word.top + dy,
                            scale,
                        });
                    }
                    floor = bottom + dy + 1.5;
                    continue;
                }
            }
            // First try to fit the whole paragraph above the band at full
            // width. If that fails move it as a unit, never just its tail.
            let checkpoint = out.len();
            let end = loop {
                let next_band = now
                    .iter()
                    .filter(|o| o.picture && !o.wrap)
                    .map(|o| (bp(o.points[1] as f64) - 5., bp(o.points[3] as f64) + 5.))
                    .filter(|&(_, end)| end > top)
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let stop = next_band.map_or(limit, |(start, _)| limit.min(start));
                if let Some(end) = pack(rows, now, top, stop, scale, out) {
                    break end;
                }
                out.truncate(checkpoint);
                let Some((_, below)) = next_band else {
                    return false;
                };
                if below >= limit {
                    return false;
                }
                top = below;
            };
            floor = end + 1.5;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paragraph() -> Map {
        let mut map = Map {
            height: 80.,
            ..Default::default()
        };
        map.add(
            &engine::Line {
                unit: Some(1),
                par: None,
                x: 0.,
                y: 12. * SP_PER_BP,
                w: 110. * SP_PER_BP,
                h: 8. * SP_PER_BP,
                d: 2. * SP_PER_BP,
                gsign: 0,
                items: (0..7)
                    .map(|i| {
                        serde_json::json!([
                            "g",
                            0,
                            0,
                            0,
                            (1. + i as f64 * 15.) * SP_PER_BP,
                            0,
                            10. * SP_PER_BP
                        ])
                    })
                    .collect(),
            },
            0.,
            0.,
        );
        map.runs = map.index_runs();
        map
    }

    fn obstacle(picture: bool, points: [f64; 4]) -> Placement {
        Placement {
            id: 1,
            page: 1,
            points: points.map(|p| (p * SP_PER_BP).round() as i32),
            picture,
            wrap: true,
            width: 10,
        }
    }

    #[::core::prelude::v1::test]
    fn preview_keeps_words_in_order_around_pictures_and_lines() {
        let map = paragraph();
        for o in [
            obstacle(true, [35., 0., 60., 30.]),
            obstacle(false, [85., 35., 20., 0.]),
        ] {
            let plan = map.plan(std::slice::from_ref(&o));
            assert_eq!(plan.len(), 7);
            assert!(plan.windows(2).all(|p| p[0].word.left < p[1].word.left));
            assert!(plan.iter().any(|b| b.y > b.word.top));
            for b in plan {
                let w = b.word;
                if let Some((l, r)) = o.cut(b.y, b.y + (w.bottom - w.top) * b.scale) {
                    assert!(b.x + (w.right - w.left) * b.scale <= l + 0.1 || b.x >= r);
                }
            }
        }
    }

    #[::core::prelude::v1::test]
    fn wide_table_moves_both_paragraphs_without_joining_them() {
        let mut map = Map {
            height: 430.,
            ..Default::default()
        };
        for i in 0..8 {
            let top = i as f32 * 12.;
            let base = top + 8.;
            let bottom = top + 10.;
            let words = (0..14)
                .map(|j| {
                    let left = j as f32 * 25.;
                    Word {
                        left,
                        right: left + 22.,
                        top,
                        bottom,
                        base,
                    }
                })
                .collect();
            map.rows.push(Row {
                unit: Some(1 + i / 4),
                left: 0.,
                right: 350.,
                top,
                bottom,
                base,
                words,
                fixed: false,
            });
        }
        map.runs = map.index_runs();
        for width in [80., 180., 260.] {
            let table = obstacle(true, [175. - width / 2., 12., 175. + width / 2., 84.]);
            let plan = map.plan(&[table]);
            assert_eq!(plan.len(), 112);
            assert!(plan[55].y + 10. < plan[56].y);
            assert!(plan.iter().all(|b| b.scale == 1.));
            for (i, b) in plan.iter().enumerate() {
                assert_eq!(b.word.left, (i % 14) as f32 * 25.);
                assert_eq!(b.word.top, (i / 14) as f32 * 12.);
                if let Some((l, r)) = table.cut(b.y, b.y + 10.) {
                    assert!(b.x + 22. <= l + 0.1 || b.x >= r);
                }
            }
        }
        let mut off = obstacle(true, [120., 53., 230., 125.]);
        off.wrap = false;
        let plan = map.plan(&[off]);
        assert_eq!(plan.len(), 56);
        assert!(plan.iter().all(|b| b.word.top >= 48. && b.y >= 129.99));
    }

    #[::core::prelude::v1::test]
    fn preview_does_not_clear_partial_or_fixed_rows() {
        let mut map = paragraph();
        let picture = obstacle(true, [30., 0., 110., 80.]);
        map.height = 30.;
        assert!(map.plan(std::slice::from_ref(&picture)).is_empty());
        map.height = 140.;
        assert_eq!(map.plan(std::slice::from_ref(&picture)).len(), 7);
        map.rows[0].fixed = true;
        map.runs = map.index_runs();
        assert!(map.plan(&[picture]).is_empty());
    }
}

impl Doc {
    pub(super) fn word_layer(
        &self,
        page: u32,
        dark: bool,
        blits: Arc<Vec<Blit>>,
    ) -> Option<AnyElement> {
        let image = self.images.get(&page)?;
        if blits.is_empty() {
            return None;
        }
        let texture = image.img.clone();
        let under = image.wrap.under.clone();
        let zoom = self.zoom;
        let paper = palette::paper(dark);
        Some(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let pos = |x, y| bounds.origin + point(px(x * zoom), px(y * zoom));
                    let size_of = |w: Word, s: f32| {
                        size(
                            px((w.right - w.left) * s * zoom),
                            px((w.bottom - w.top) * s * zoom),
                        )
                    };
                    // Clear only the words we will redraw, then read their original
                    // pixels from the immutable page texture, not the composited frame.
                    for b in blits.iter() {
                        let w = b.word;
                        window.paint_quad(fill(
                            Bounds::new(pos(w.left, w.top), size_of(w, 1.)),
                            paper,
                        ));
                    }
                    for b in blits.iter() {
                        let w = b.word;
                        let target = Bounds::new(pos(b.x, b.y), size_of(w, b.scale));
                        let (pixels, [x, y, width, height]) = under
                            .as_ref()
                            .filter(|(_, r)| {
                                w.top >= r[1]
                                    && w.bottom <= r[1] + r[3]
                                    && w.left >= r[0]
                                    && w.right <= r[0] + r[2]
                            })
                            .map_or(
                                (
                                    &texture,
                                    [
                                        0.,
                                        0.,
                                        f32::from(bounds.size.width) / zoom,
                                        f32::from(bounds.size.height) / zoom,
                                    ],
                                ),
                                |(tex, r)| (tex, *r),
                            );
                        let source = Bounds::new(
                            pos(b.x - (w.left - x) * b.scale, b.y - (w.top - y) * b.scale),
                            size(px(width * zoom * b.scale), px(height * zoom * b.scale)),
                        );
                        let _ = window.paint_image(
                            target,
                            source,
                            Default::default(),
                            pixels.clone(),
                            0,
                            false,
                        );
                    }
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }
}
