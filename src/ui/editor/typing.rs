// Visual mode: a text caret on the typeset pages. Typing, Enter, Tab and Backspace become source
// edits at the caret (document::caret makes them); rtex re-typesets the block, and until the
// pages catch up the typed text is drawn where it goes. Input methods compose in place.
use super::*;
use document::caret::{self, CharMap, Edit};
use document::format::{Align, Style};
use document::scan;

/// The caret: a source offset, kept on its text across edits.
pub(super) struct Caret {
    pub off: usize,
    /// Where a selection began; the selection runs from here to `off`.
    pub anchor: Option<usize>,
    /// Where Up and Down aim across (sp), from the column the caret was in.
    pub goal_x: Option<f64>,
    /// An input method's text being composed at the caret (not in the source yet), and the
    /// selection inside it (UTF-16).
    pub marked: Option<(String, Option<Range<usize>>)>,
    /// It is in an empty block that is not in the source yet; anything that puts the caret
    /// elsewhere leaves nothing of it.
    pub blank: Option<Blank>,
}

impl Caret {
    pub(super) fn at(off: usize) -> Self {
        Self {
            off,
            anchor: None,
            goal_x: None,
            marked: None,
            blank: None,
        }
    }
}

/// Text typed since the pages last caught up, drawn where it goes until they do.
pub(super) struct Overlay {
    page: u32,
    /// Where it starts: x and baseline (sp), and the font of the text there.
    x: f64,
    y: f64,
    size: f64,
    font: Option<engine::FontDesc>,
    /// Text column bounds and line step (sp) so optimistic typing wraps inside the margins.
    margin_left: f64,
    margin_right: f64,
    line_step: f64,
    /// What was typed, each with its source byte count (`\%` for a %) and source revision.
    units: Vec<(String, usize, u64)>,
    /// The source offset after it.
    end: usize,
    /// A typeset update with the last of it came in.
    seen: bool,
    /// The source revision rtex gives the edit that made the last of it: the update it waits for.
    need: u64,
    /// Highest source revision already delivered to the preview (for trimming rendered prefixes).
    acked_rev: u64,
}

impl Overlay {
    /// The source offset it starts at.
    pub(super) fn start(&self) -> usize {
        self.end - self.units.iter().map(|u| u.1).sum::<usize>()
    }
}

/// What is being typed. An edit that is not typing ends all of it (`Doc::new_step`).
#[derive(Default)]
pub(super) struct Burst {
    step: Option<Typing>,
    overlay: Option<Overlay>,
}

impl Burst {
    /// What is typed next is another undo step. The text drawn stays until the pages have it.
    pub(super) fn end_step(&mut self) {
        self.step = None;
    }

    pub(super) fn end(&mut self) {
        *self = Self::default();
    }

    pub(super) fn overlay(&self) -> Option<&Overlay> {
        self.overlay.as_ref()
    }
}

/// The undo step typing is in.
struct Typing {
    at: Instant,
    /// Where it ended: typing elsewhere starts another step.
    end: usize,
    text: String,
    delete: bool,
}

/// A pause that ends a typing step.
const STEP_PAUSE: Duration = Duration::from_secs(1);

impl Doc {
    /// The caret map of block `bi` on `page`, cached until the blocks or the source change.
    pub(super) fn map_of(&self, bi: usize, page: u32) -> Option<Rc<CharMap>> {
        self.blocks.map(bi, page, |b| {
            let on_page = b.rows.iter().filter(|r| r.page == page);
            let rows: Vec<&render::Row> = on_page.map(|r| &r.row).collect();
            if rows.is_empty() {
                return None;
            }
            let src = self.source.get(b.range.clone())?;
            let gt = glyphmap::glyph_text_of(&rows);
            let mut m = caret::char_map(&gt, src, b.range.start);
            self.add_empty_items(bi, page, &mut m);
            self.add_empty_heading(bi, page, &mut m);
            self.add_empty_cells(bi, page, &mut m);
            Some(m)
        })
    }

    /// A block the caret goes into: running text with somewhere to stand, not a formula.
    pub(super) fn is_text_block(&self, bi: usize) -> bool {
        let Some(b) = self.blocks.get(bi) else {
            return false;
        };
        let display = self
            .source
            .get(b.range.clone())
            .is_none_or(document::is_display_math);
        !display
            && self
                .pages_of(bi)
                .any(|p| self.map_of(bi, p).is_some_and(|m| !m.stops.is_empty()))
    }

    pub(super) fn pages_of(&self, bi: usize) -> impl Iterator<Item = u32> + '_ {
        let set: BTreeSet<u32> = self.blocks[bi].rows.iter().map(|r| r.page).collect();
        set.into_iter()
    }

    /// The block holding source offset `off` (its ends included).
    pub(super) fn block_of(&self, off: usize) -> Option<usize> {
        self.blocks
            .iter()
            .position(|b| b.range.start <= off && off <= b.range.end)
    }

    /// Where `off` stands: its block, page, that page's map and the stop in it.
    fn stop_at(&self, off: usize) -> Option<(usize, u32, Rc<CharMap>, usize)> {
        // spaces typed after a paragraph's text are not in its range (TeX prints none)
        let bi = self
            .block_of(off)
            .or_else(|| self.block_of(self.source[..off].trim_end_matches([' ', '\t', '~']).len()))
            .filter(|&bi| self.is_text_block(bi))?;
        let mut best = None;
        for page in self.pages_of(bi) {
            let Some(m) = self.map_of(bi, page) else {
                continue;
            };
            if let Some(i) = m.stop_for(off, &self.source) {
                let exact = m.stops[i].off == off;
                best = Some((bi, page, m, i));
                if exact {
                    break;
                }
            }
        }
        // before the block's first stop: that stop
        best.or_else(|| {
            let page = self.pages_of(bi).next()?;
            let m = self.map_of(bi, page)?;
            (!m.stops.is_empty()).then_some((bi, page, m, 0))
        })
    }

    /// Where the caret stands: its block, page, that page's map and the stop in it.
    pub(super) fn caret_stop(&self) -> Option<(usize, u32, Rc<CharMap>, usize)> {
        self.stop_at(self.caret.as_ref().filter(|c| c.blank.is_none())?.off)
    }

    /// Page, x, baseline (sp) and font size for source offset `off`, from the typeset text.
    fn spot_at(&self, off: usize) -> Option<(u32, f64, f64, f64)> {
        if let Some((_, page, m, i)) = self.stop_at(off) {
            let s = m.stops[i];
            if s.off != off
                && let Some(at) = self.item_spot(&m, off)
            {
                return Some((page, at.0, at.1, s.size));
            }
            // after spaces TeX did not print (a paragraph's last): as far on as typed, a space's
            // width for each tie and one for a run of spaces
            let gap = self.source.get(s.off..off).unwrap_or("x");
            let spaces = if gap.trim_matches([' ', '\t', '~']).is_empty() {
                gap.matches('~').count() + gap.contains([' ', '\t']) as usize
            } else {
                0
            };
            let x = s.x + 0.333 * s.size * spaces as f64;
            return Some((page, x, s.y, s.size));
        }
        None
    }

    /// The caret's page, x and baseline (sp) and font size, from the typeset text; between
    /// blocks (a new paragraph not typeset yet), under the block before.
    pub(super) fn caret_at(&self) -> Option<(u32, f64, f64, f64)> {
        if let Some(r) = self.blank_room() {
            return Some((r.page, r.x, r.cut, r.size));
        }
        let off = self.caret.as_ref()?.off;
        if let Some(spot) = self.spot_at(off) {
            return Some(spot);
        }
        let size = |b: &document::Block| {
            glyphmap::main_font(&b.rows.iter().map(|r| &r.row).collect::<Vec<_>>())
                .and_then(|f| f.size)
                .unwrap_or(10.0 * 65536.0)
        };
        let left = |page: u32| {
            self.preview
                .pages
                .get(&page)
                .map(|dl| dl.lines.iter().map(|l| l.x).fold(f64::MAX, f64::min))
                .filter(|x| *x < f64::MAX)
                .unwrap_or(72.0 * 65536.0)
        };
        // in the gap between the blocks around it, above the text it precedes; blocks that
        // print nothing (\\newpage) have nowhere to draw it
        let shown = |b: &&document::Block| !b.rows.is_empty();
        let prev = self
            .blocks
            .iter()
            .rposition(|b| b.range.end <= off && shown(&b))
            .map(|i| &self.blocks[i]);
        let next = self
            .blocks
            .iter()
            .find(|b| b.range.start >= off && shown(b));
        let below = |b: &document::Block| {
            let r = b.rows.last()?;
            Some((r.page, r.bbox[3]))
        };
        let above = |b: &document::Block| {
            let r = b.rows.first()?;
            Some((r.page, r.bbox[1]))
        };
        match (prev.and_then(below), next.and_then(above)) {
            (Some((p, bottom)), Some((q, top))) if p == q && top > bottom => {
                let s = size(prev.or(next)?);
                // a line's baseline in the middle of the gap, never into the text below
                let y = ((bottom + top) / 2.0 + 0.35 * s)
                    .min(top - 0.05 * s)
                    .max(bottom + 0.1 * s);
                Some((p, left(p), y, s))
            }
            (_, Some((q, top))) => Some((q, left(q), top - 0.25 * size(next?), size(next?))),
            (Some((p, bottom)), None) => {
                let s = size(prev?);
                Some((p, left(p), bottom + 1.5 * s, s))
            }
            (None, None) => None,
        }
    }

    /// Where an empty item at `off` with no line of its own goes (inside a box, a minipage's
    /// list): under the item before, at its text's column, as far below as items are apart.
    fn item_spot(&self, m: &CharMap, off: usize) -> Option<(f64, f64)> {
        let src = &self.source;
        let it = caret::item_at(src, off).filter(|it| it.text.is_empty())?;
        let before = |it: &caret::Item| {
            caret::item_at(src, it.line.checked_sub(1)?)
                .filter(|p| p.list == it.list && p.item < it.item)
        };
        let lines = |it: &caret::Item| {
            let st: Vec<&caret::Stop> = m
                .stops
                .iter()
                .filter(|s| s.off >= it.text.start && s.off <= it.text.end)
                .collect();
            let first = **st.first()?;
            let last = st.iter().map(|s| s.y).fold(first.y, f64::max);
            Some((first, last))
        };
        let prev = before(&it)?;
        let (first, last) = lines(&prev)?;
        let gap = before(&prev)
            .and_then(|pp| lines(&pp))
            .map(|(_, pp_last)| first.y - pp_last)
            .filter(|g| *g > 0.0)
            .unwrap_or(1.5 * first.size);
        Some((first.x, last + gap))
    }

    /// The font of the text at the caret, for text typed there before it is typeset: the char
    /// before it (as typing takes its formatting), else the one after, else its block's.
    pub(super) fn caret_font(&self) -> Option<engine::FontDesc> {
        if let Some((_, _, m, i)) = self.caret_stop() {
            let k = m.stops[i].k;
            let font = |c: Option<&caret::Char>| c.filter(|c| c.glyph).and_then(|c| c.font.clone());
            if let Some(f) =
                font(k.checked_sub(1).and_then(|j| m.chars.get(j))).or_else(|| font(m.chars.get(k)))
            {
                return Some(f);
            }
        }
        let off = self.caret.as_ref()?.off;
        let bi = self.block_of(off).or_else(|| {
            self.blocks
                .iter()
                .rposition(|b| b.range.end <= off && !b.rows.is_empty())
        })?;
        let b = &self.blocks[bi];
        glyphmap::main_font(&b.rows.iter().map(|r| &r.row).collect::<Vec<_>>())
    }

    /// Put the caret at `off`, ending any typing step there.
    pub(super) fn set_caret(&mut self, off: usize, cx: &mut Context<Self>) {
        let off = self.source.floor_char_boundary(off.min(self.source.len()));
        self.selected = None;
        self.caret = Some(Caret::at(off));
        self.burst.end_step();
        self.reveal = None;
        self.restart_blink(cx);
        self.scroll_to(off, true, cx);
        cx.notify();
    }

    /// Show the caret and blink it from now, at the theme's rate: each move or edit restarts
    /// the blink, as in any editor. It stops, shown, when the caret goes or its pages (in
    /// Source mode, the code editor) lose focus in the active window; focus restarts it.
    pub(super) fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_on = true;
        let Some(interval) = cx.theme().cursor_blink.interval() else {
            self.blink = None;
            return;
        };
        self.blink = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(interval).await;
                let on = cx.update(|cx| {
                    // a doc in an inactive window is checked against the active one, so counts as unfocused
                    let window = cx.active_window()?;
                    window
                        .update(cx, |_, window, cx| {
                            this.update(cx, |d, cx| {
                                let focused = d.focus.is_focused(window)
                                    || (d.source_mode
                                        && d.code.focus_handle(cx).is_focused(window));
                                if d.caret.is_none() || !focused {
                                    return false;
                                }
                                d.caret_on = !d.caret_on;
                                cx.notify();
                                true
                            })
                        })
                        .ok()?
                        .ok()
                });
                if on != Some(true) {
                    // stopped: leave the caret shown, however the loop ended
                    let _ = this.update(cx, |d, cx| {
                        d.caret_on = true;
                        cx.notify();
                    });
                    break;
                }
            }
        }));
    }

    /// A click at (`x`, `y`) sp on `page` in block `bi`: the caret there. False when the
    /// block takes no caret (a formula, a picture).
    pub(super) fn caret_click(
        &mut self,
        bi: usize,
        page: u32,
        x: f64,
        y: f64,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_text_block(bi) {
            return false;
        }
        let Some(m) = self.map_of(bi, page) else {
            return false;
        };
        let Some(i) = m.stop_near(x, y) else {
            return false;
        };
        let s = m.stops[i];
        // In a mixed block (prose with \lipsum, a code listing or a picture), a click on a line
        // without a stop of its own selects the block instead of teleporting the caret across
        // the macro output.
        let beside = |v: f64, lo: f64, hi: f64| (lo - v).max(v - hi).max(0.0);
        let row = self.blocks[bi]
            .rows
            .iter()
            .filter(|r| r.page == page && !r.row.dl.lines[r.row.line].items.is_empty())
            .min_by(|a, b| {
                let far = |r: &document::PlacedRow| {
                    let [x0, y0, x1, y1] = r.bbox;
                    (beside(y, y0, y1), beside(x, x0, x1))
                };
                let (a, b) = (far(a), far(b));
                a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
            });
        if row.is_some_and(|r| {
            let [x0, y0, x1, y1] = r.bbox;
            !m.stops
                .iter()
                .any(|s| beside(s.y, y0, y1) < 0.1 * s.size && beside(s.x, x0, x1) < s.size)
        }) {
            return false;
        }
        self.set_caret(s.off, cx);
        true
    }

    /// An empty heading (`\\subsection{}`, just its number on the page): a stop after the
    /// number, where its title goes, so the caret can go there and Backspace can remove it.
    fn add_empty_heading(&self, bi: usize, page: u32, m: &mut CharMap) {
        let b = &self.blocks[bi];
        let Some(title) = self
            .source
            .get(b.range.clone())
            .and_then(|src| caret::heading_title(src, b.range.start))
        else {
            return;
        };
        if !m.stops.is_empty() || glyphmap::has_visible(&self.source[title.clone()]) {
            return;
        }
        let Some(r) = b.rows.iter().find(|r| r.page == page) else {
            return;
        };
        let last = m.chars.iter().rev().find(|c| c.glyph);
        let size = last.map_or(10.0 * 65536.0, |c| c.bbox[3]);
        let x = last.map_or(r.bbox[0], |c| c.bbox[0] + c.bbox[2] + 0.5 * size);
        m.stops.push(caret::Stop {
            k: m.chars.len(),
            off: title.start,
            x,
            y: r.bbox[3] - r.row.dl.lines[r.row.line].d,
            size,
        });
    }

    /// The rules block `bi` draws on `page`: x, top, width and height (sp).
    pub(super) fn rules_of(&self, bi: usize, page: u32) -> Vec<[f64; 4]> {
        self.blocks[bi]
            .rows
            .iter()
            .filter(|r| r.page == page)
            .flat_map(|r| {
                let (dx, dy) = (r.row.dx, r.row.dy);
                r.row.dl.lines[r.row.line]
                    .items
                    .iter()
                    .filter_map(|it| it.as_array().filter(|a| a.len() >= 5 && a[0] == "r"))
                    .map(move |a| {
                        let v = |i: usize| a[i].as_f64().unwrap_or(0.0);
                        [v(1) + dx, v(2) + dy, v(3), v(4)]
                    })
            })
            .collect()
    }

    /// Stops in the empty cells of block `bi`'s table, which print nothing: where each cell's
    /// text goes.
    fn add_empty_cells(&self, bi: usize, page: u32, m: &mut CharMap) {
        let b = &self.blocks[bi];
        let Some(t) = document::table::find(&self.source, b.range.clone()) else {
            return;
        };
        let rules = self.rules_of(bi, page);
        for (off, x, y) in document::table_lines::empty_cells(&t, &self.source, m, &rules) {
            let size = m
                .stops
                .iter()
                .min_by(|a, b| (a.y - y).abs().total_cmp(&(b.y - y).abs()))
                .map_or(10.0 * 65536.0, |s| s.size);
            let at = m
                .stops
                .iter()
                .position(|s| s.off > off)
                .unwrap_or(m.stops.len());
            let k = m.stops.get(at).map_or(m.chars.len(), |s| s.k);
            m.stops.insert(at, caret::Stop { k, off, x, y, size });
        }
    }

    /// Whether `off` is an empty table cell's spot, which borrows the next cell's place in the
    /// map (`add_empty_cells`).
    pub(super) fn in_empty_cell(&self, off: usize) -> bool {
        self.block_of(off)
            .and_then(|bi| document::table::find(&self.source, self.blocks[bi].range.clone()))
            .is_some_and(|t| {
                t.rows
                    .iter()
                    .flat_map(|r| &r.cells)
                    .any(|c| c.is_empty() && c.start == off)
            })
    }

    /// Stops on the lines of block `bi` that have no text of their own (empty list items,
    /// just their label): where each item's text goes, at the start of its line.
    fn add_empty_items(&self, bi: usize, page: u32, m: &mut CharMap) {
        let b = &self.blocks[bi];
        let base = |r: &document::PlacedRow| r.bbox[3] - r.row.dl.lines[r.row.line].d;
        let stops = m.stops.clone();
        let bare = |y: f64| !stops.iter().any(|s| (s.y - y).abs() < 0.5 * s.size);
        // an empty item's line holds its label, hanging left of the line, and nothing else (a
        // picture's lines have no stops either)
        let label_only = |r: &document::PlacedRow| {
            let l = &r.row.dl.lines[r.row.line];
            let glyphs: Vec<(f64, f64)> = l
                .items
                .iter()
                .filter_map(|it| it.as_array().filter(|a| a.len() >= 7 && a[0] == "g"))
                .map(|a| (a[4].as_f64().unwrap_or(0.0), a[6].as_f64().unwrap_or(0.0)))
                .collect();
            !glyphs.is_empty() && glyphs.iter().all(|(x, w)| x + w <= l.x + 32768.0)
        };
        let mut rows: Vec<&document::PlacedRow> = b
            .rows
            .iter()
            .filter(|r| r.page == page && bare(base(r)) && label_only(r))
            .collect();
        rows.sort_by(|a, b| base(a).total_cmp(&base(b)));
        let src = &self.source;
        for (k, r) in rows.iter().enumerate() {
            let line = base(r);
            // the text around it, and which of the bare lines between is this one
            let above: Vec<&caret::Stop> = stops.iter().filter(|s| s.y < line).collect();
            let lo = above.iter().map(|s| s.off).max().unwrap_or(b.range.start);
            let top = above.iter().map(|s| s.y).reduce(f64::max);
            let after = stops.iter().filter(|s| s.y > line).min_by_key(|s| s.off);
            let hi = after.map_or(b.range.end, |s| s.off);
            let n = rows[..k]
                .iter()
                .filter(|q| top.is_none_or(|t| base(q) > t))
                .count();
            let mut empty = vec![];
            let mut at = lo;
            while let Some(i) = src.get(at..hi).and_then(|t| t.find("\\item")) {
                let p = at + i + "\\item".len();
                if let Some(it) = caret::item_at(src, p).filter(|it| it.text.is_empty()) {
                    empty.push(it.text.start);
                }
                at = p;
            }
            let Some(&off) = empty.get(n) else { continue };
            let size = after
                .or(above.last().copied())
                .map_or(10.0 * 65536.0, |s| s.size);
            let stop = caret::Stop {
                k: after.map_or(m.chars.len(), |s| s.k),
                off,
                x: r.bbox[0],
                y: line,
                size,
            };
            let at = m
                .stops
                .iter()
                .position(|s| s.off > off)
                .unwrap_or(m.stops.len());
            m.stops.insert(at, stop);
        }
    }

    /// Whether the char under (`x`, `y`) on `page` in block `bi` is text the caret edits (not a
    /// formula or a macro's output, which a double-click opens as source).
    pub(super) fn is_plain_text_at(&self, bi: usize, page: u32, x: f64, y: f64) -> bool {
        let Some(m) = self.map_of(bi, page).filter(|_| self.is_text_block(bi)) else {
            return false;
        };
        let near = m.chars.iter().min_by(|a, b| {
            let d = |c: &caret::Char| {
                let (cx, cy) = (c.bbox[0] + c.bbox[2] / 2.0, c.bbox[1] - 0.25 * c.bbox[3]);
                (cy - y).abs() * 4.0 + (cx - x).abs()
            };
            d(a).total_cmp(&d(b))
        });
        // a table's rules are not text, so its nearest char is always a cell's: only a click on
        // a glyph is on text (a space spans the gap to the next cell)
        let in_table = self
            .blocks
            .get(bi)
            .is_some_and(|b| crate::document::table::find(&self.source, b.range.clone()).is_some());
        near.is_some_and(|c| {
            let pad = 0.5 * c.bbox[3];
            c.src.is_some()
                && (!in_table
                    || (c.glyph && x >= c.bbox[0] - pad && x <= c.bbox[0] + c.bbox[2] + pad))
        })
    }

    /// The next (`dir` 1) or previous (-1) block and page after (`bi`, `page`) that the caret
    /// can stand in.
    fn next_spot(&self, bi: usize, page: u32, dir: i32) -> Option<(usize, u32)> {
        if dir == 0 || bi >= self.blocks.len() {
            return None;
        }
        let check = |b: usize, p: u32| {
            self.is_text_block(b) && self.map_of(b, p).is_some_and(|m| !m.stops.is_empty())
        };
        if dir > 0 {
            for p in self.pages_of(bi).filter(|&p| p > page) {
                if check(bi, p) {
                    return Some((bi, p));
                }
            }
            for b in (bi + 1)..self.blocks.len() {
                if !self.is_text_block(b) {
                    continue;
                }
                for p in self.pages_of(b) {
                    if self.map_of(b, p).is_some_and(|m| !m.stops.is_empty()) {
                        return Some((b, p));
                    }
                }
            }
        } else {
            let prev_pages: Vec<u32> = self.pages_of(bi).filter(|&p| p < page).collect();
            for p in prev_pages.into_iter().rev() {
                if check(bi, p) {
                    return Some((bi, p));
                }
            }
            for b in (0..bi).rev() {
                if !self.is_text_block(b) {
                    continue;
                }
                let ps: Vec<u32> = self.pages_of(b).collect();
                for p in ps.into_iter().rev() {
                    if self.map_of(b, p).is_some_and(|m| !m.stops.is_empty()) {
                        return Some((b, p));
                    }
                }
            }
        }
        None
    }

    /// The first (or last) stop at (`bi`, `page`).
    pub(super) fn edge_stop(&self, bi: usize, page: u32, last: bool) -> Option<usize> {
        let m = self.map_of(bi, page)?;
        let s = if last {
            m.stops.last()
        } else {
            m.stops.first()
        };
        s.map(|s| s.off)
    }

    /// ← and →: one character, on into the block before or after.
    pub(super) fn move_h(&mut self, dir: i32, cx: &mut Context<Self>) {
        let Some(off) = self.caret.as_ref().map(|c| c.off) else {
            return;
        };
        let target = match self.caret_stop() {
            Some((bi, page, m, i)) => {
                let exact = m.stops[i].off == off;
                let j = match dir {
                    d if d < 0 && exact => i as i64 - 1,
                    d if d < 0 => i as i64,
                    _ => i as i64 + 1,
                };
                match usize::try_from(j).ok().and_then(|j| m.stops.get(j)) {
                    Some(s) => Some(s.off),
                    None => self
                        .next_spot(bi, page, dir)
                        .and_then(|(b, p)| self.edge_stop(b, p, dir < 0)),
                }
            }
            // between blocks: into the one on that side
            None => {
                let bi = if dir < 0 {
                    self.blocks
                        .iter()
                        .rposition(|b| b.range.end <= off && !b.rows.is_empty())
                } else {
                    self.blocks
                        .iter()
                        .position(|b| b.range.start >= off && !b.rows.is_empty())
                };
                bi.and_then(|b| {
                    let p = if dir < 0 {
                        self.pages_of(b).last()
                    } else {
                        self.pages_of(b).next()
                    }?;
                    if self.is_text_block(b) {
                        self.edge_stop(b, p, dir < 0)
                    } else {
                        self.next_spot(b, p, dir)
                            .and_then(|(b, p)| self.edge_stop(b, p, dir < 0))
                    }
                })
            }
        };
        if let Some(t) = target {
            self.set_caret(t, cx);
        }
    }

    /// ⌥← and ⌥→: to the start of this or the previous word, or the end of this or the next.
    pub(super) fn move_word(&mut self, dir: i32, cx: &mut Context<Self>) {
        let Some((_, _, m, i)) = self.caret_stop() else {
            return self.move_h(dir, cx);
        };
        let wordy = |k: usize| m.chars.get(k).is_some_and(|c| c.ch.is_alphanumeric());
        let is_start = |s: &caret::Stop| wordy(s.k) && (s.k == 0 || !wordy(s.k - 1));
        let is_end = |s: &caret::Stop| s.k > 0 && wordy(s.k - 1) && !wordy(s.k);
        let off = m.stops[i].off;
        let found = if dir < 0 {
            m.stops[..i]
                .iter()
                .rev()
                .find(|s| is_start(s) && s.off < off)
        } else {
            m.stops[i + 1..].iter().find(|s| is_end(s))
        };
        match found {
            Some(s) => self.set_caret(s.off, cx),
            None => self.move_h(dir, cx),
        }
    }

    /// The stops of every text block on `page`.
    pub(super) fn page_stops(&self, page: u32) -> Vec<caret::Stop> {
        (0..self.blocks.len())
            .filter(|&b| {
                self.blocks[b].rows.iter().any(|r| r.page == page) && self.is_text_block(b)
            })
            .filter_map(|b| self.map_of(b, page))
            .flat_map(|m| m.stops.clone())
            .collect()
    }

    /// ↑ and ↓: the line above or below, near the column the caret came from.
    pub(super) fn move_v(&mut self, dir: i32, cx: &mut Context<Self>) {
        let Some((page, x, y, size)) = self.caret_at() else {
            return;
        };
        let goal = self.caret.as_ref().and_then(|c| c.goal_x).unwrap_or(x);
        // (an empty block is between two lines, not on one)
        let off_line = if self.in_blank() { 0.0 } else { 0.5 * size };
        let same = |a: f64, b: f64, s: f64| (a - b).abs() < 0.5 * s;
        let pick = |stops: &[caret::Stop], ty: f64| {
            stops
                .iter()
                .filter(|s| same(s.y, ty, s.size))
                .min_by(|a, b| (a.x - goal).abs().total_cmp(&(b.x - goal).abs()))
                .copied()
        };
        let here = self.page_stops(page);
        let line = if dir > 0 {
            here.iter()
                .filter(|s| s.y > y + off_line)
                .map(|s| s.y)
                .reduce(f64::min)
        } else {
            here.iter()
                .filter(|s| s.y < y - off_line)
                .map(|s| s.y)
                .reduce(f64::max)
        };
        let target = match line {
            Some(ty) => pick(&here, ty),
            // the next page's first line, the previous page's last
            None => {
                let pages: Vec<u32> = self.preview.pages.keys().copied().collect();
                let at = pages.iter().position(|&p| p == page);
                let other = at.and_then(|a| {
                    let mut k = a as i64;
                    loop {
                        k += dir as i64;
                        let p = *pages.get(usize::try_from(k).ok()?)?;
                        let st = self.page_stops(p);
                        if !st.is_empty() {
                            return Some(st);
                        }
                    }
                });
                other.and_then(|st| {
                    let ys = st.iter().map(|s| s.y);
                    let ty = if dir > 0 {
                        ys.reduce(f64::min)
                    } else {
                        ys.reduce(f64::max)
                    }?;
                    pick(&st, ty)
                })
            }
        };
        if let Some(s) = target {
            self.set_caret(s.off, cx);
            if let Some(c) = self.caret.as_mut() {
                c.goal_x = Some(goal);
            }
        }
    }

    /// ⌘← and ⌘→: the start or end of the line.
    fn move_line_edge(&mut self, end: bool, cx: &mut Context<Self>) {
        let Some((_, _, m, i)) = self.caret_stop() else {
            return;
        };
        let s = m.stops[i];
        let line = m.stops.iter().filter(|t| (t.y - s.y).abs() < 0.5 * s.size);
        let t = if end {
            line.max_by(|a, b| a.x.total_cmp(&b.x))
        } else {
            line.min_by(|a, b| a.x.total_cmp(&b.x))
        };
        if let Some(t) = t.copied() {
            self.set_caret(t.off, cx);
        }
    }

    /// ⌘↑ and ⌘↓: the start or end of the document's text.
    fn move_doc_edge(&mut self, end: bool, cx: &mut Context<Self>) {
        let n = self.blocks.len();
        let mut order: Box<dyn Iterator<Item = usize>> = if end {
            Box::new((0..n).rev())
        } else {
            Box::new(0..n)
        };
        let Some(bi) = order.find(|&b| self.is_text_block(b)) else {
            return;
        };
        let page = if end {
            self.pages_of(bi).last()
        } else {
            self.pages_of(bi).next()
        };
        if let Some(off) = page.and_then(|p| self.edge_stop(bi, p, end)) {
            self.set_caret(off, cx);
        }
    }

    /// Start a new undo step unless this edit continues the one typing is in.
    fn step(&mut self, text: &str, delete: bool, force: bool) {
        let off = self.caret.as_ref().map_or(0, |c| c.off);
        let goes_on = self
            .burst
            .step
            .as_ref()
            .filter(|t| t.end == off && t.delete == delete && t.at.elapsed() < STEP_PAUSE);
        let new = match goes_on {
            Some(t) => force || (!delete && caret::new_step(&t.text, text)),
            None => true,
        };
        if new {
            self.checkpoint();
        }
        let before = if new {
            String::new()
        } else {
            self.burst.step.take().map(|t| t.text).unwrap_or_default()
        };
        self.burst.step = Some(Typing {
            at: Instant::now(),
            end: off,
            text: before + text,
            delete,
        });
    }

    /// Type `text` at the caret (escaped, so it prints as typed). `commit`: an input method's
    /// commit, an undo step of its own.
    pub(super) fn type_text(&mut self, text: &str, commit: bool, cx: &mut Context<Self>) {
        // an empty block takes no space first; its first letter writes it, in the same undo step
        if self.in_blank() && text.trim().is_empty() {
            return;
        }
        if self.track_blank(text, cx)
            || self.track_prose(Some(text), false, cx) != authoring::TrackOutcome::Off
        {
            return;
        }
        let room = self.blank_room();
        let filled = self.fill_blank(cx);
        // typing over a selection replaces it, in the same undo step
        let replaced = filled || self.delete_selection(cx);
        let Some(off) = self.caret.as_ref().map(|c| c.off) else {
            return;
        };
        // a space after a space, or before any text, prints nothing in TeX: a tie (~) does
        let src = &self.source;
        let blank = text.trim().is_empty()
            && (off == 0 || src[..off].ends_with(|c: char| c.is_whitespace() || c == '~'));
        let esc = match text {
            " " if blank => "~".to_string(),
            _ if blank => return,
            _ => {
                let tex = scan::escape(text);
                let tex = document::front::commas(src, off, &tex).unwrap_or(tex);
                caret::fitted(&src[..off], &tex, &src[off..])
            }
        };
        let (at, font) = match &room {
            Some(r) => (Some((r.page, r.x, r.base, r.size)), r.font.clone()),
            None => (self.caret_at(), self.caret_font()),
        };
        if replaced {
            self.burst.step = Some(Typing {
                at: Instant::now(),
                end: off,
                text: text.to_string(),
                delete: false,
            });
        } else {
            self.step(text, false, commit);
        }
        if !self.replace(off..off, &esc, cx) {
            return;
        }
        let end = off + esc.len();
        if let Some(c) = self.caret.as_mut() {
            c.off = end;
            c.goal_x = None;
        }
        if let Some(t) = self.burst.step.as_mut() {
            t.end = end;
        }
        let need = self.expected_revision();
        if let Some(r) = room {
            self.room = Some(Room { need, ..r });
        }
        match self.burst.overlay.as_mut().filter(|o| o.end == off) {
            Some(o) => {
                o.units.push((text.to_string(), esc.len(), need));
                o.end = end;
                o.seen = false;
                o.need = need;
            }
            None => {
                self.burst.overlay = at.map(|(page, x, y, size)| {
                    let (margin_left, margin_right, line_step) = match &self.room {
                        Some(r) if r.need == need && r.base == y => (r.x, r.right, 1.2 * size),
                        _ => self.overlay_column(off, page, x, size),
                    };
                    Overlay {
                        page,
                        x,
                        y,
                        size,
                        font,
                        margin_left,
                        margin_right,
                        line_step,
                        units: vec![(text.to_string(), esc.len(), need)],
                        end,
                        seen: false,
                        need,
                        acked_rev: 0,
                    }
                })
            }
        }
    }

    /// Apply `e`, the caret where it says, as an undo step of its own.
    pub(super) fn apply(&mut self, e: Edit, cx: &mut Context<Self>) {
        self.new_step();
        self.replace(e.range.clone(), &e.text, cx);
        if let Some(c) = self.caret.as_mut() {
            c.off = e.caret.min(self.source.len());
            c.goal_x = None;
        }
        cx.notify();
    }

    /// Backspace (`back`) or Delete: the char beside the caret, a whole macro or formula, or at
    /// a paragraph's or item's edge, joining it to the one before (after).
    pub(super) fn delete(&mut self, back: bool, cx: &mut Context<Self>) {
        if self.clear_blank(cx)
            || self.track_prose(None, back, cx) != authoring::TrackOutcome::Off
            || self.delete_selection(cx)
        {
            return;
        }
        let Some(off) = self.caret.as_ref().map(|c| c.off) else {
            return;
        };
        // the chars beside an empty cell's spot are its neighbours', so nothing goes
        if self.in_empty_cell(off) {
            return;
        }
        // an empty heading goes whole, with the blank line after it
        if let Some(bi) = self.block_of(off)
            && let Some(range) =
                caret::empty_heading_cut(&self.source, self.blocks[bi].range.clone())
        {
            let e = Edit {
                caret: range.start,
                range,
                text: String::new(),
            };
            return self.apply(e, cx);
        }
        // text typed but not typeset yet: its last char
        if back
            && let Some(o) = self.burst.overlay.as_mut().filter(|o| o.end == off)
            && let Some((_, n, _)) = o.units.pop()
        {
            o.end -= n;
            o.seen = false;
            self.step("", true, false);
            self.replace(off - n..off, "", cx);
            let need = self.expected_revision();
            if let Some(o) = self.burst.overlay.as_mut() {
                o.need = need;
            }
            if let Some(c) = self.caret.as_mut() {
                c.off = off - n;
            }
            if let Some(t) = self.burst.step.as_mut() {
                t.end = off - n;
            }
            return;
        }
        // the comma between two keywords, whatever its class has there; and what was just typed in an
        // abstract or keywords whose lines the page has only with its title's
        let comma = back.then(|| document::front::comma_before(&self.source, off));
        let undrawn = || {
            if self.caret_stop().is_some() {
                return None;
            }
            let inner = document::front::around(&self.source, off)?;
            let r = caret::source_deletion(&self.source, off, back)?;
            (inner.start <= r.start && r.end <= inner.end).then_some(r)
        };
        if let Some(r) = comma.flatten().or_else(undrawn) {
            self.burst.overlay = None;
            self.step("", true, false);
            let e = caret::cut(&self.source, r);
            self.replace(e.range, &e.text, cx);
            if let Some(c) = self.caret.as_mut() {
                (c.off, c.goal_x) = (e.caret, None);
            }
            if let Some(t) = self.burst.step.as_mut() {
                t.end = e.caret;
            }
            return;
        }
        if back
            && let Some(it) = caret::item_at(&self.source, off)
            && off >= it.text.start
            && !glyphmap::has_visible(&self.source[it.text.start..off])
            && let Some(e) = caret::backspace_item(&self.source, &it, off)
        {
            return self.apply(e, cx);
        }
        if let Some((bi, page, m, i)) = self.caret_stop() {
            // spaces past the text TeX printed (a paragraph's end): a tie, or the run of spaces
            let gap = self
                .source
                .get(m.stops[i].off..off)
                .filter(|g| back && !g.is_empty() && g.trim_matches([' ', '\t', '~']).is_empty());
            let spaces = gap.map(|g| match g.strip_suffix('~') {
                Some(_) => off - 1..off,
                None => g.trim_end_matches([' ', '\t']).len() + off - g.len()..off,
            });
            // the page's map lags the source while TeX catches up: then it is not trusted, and
            // what it gives is checked to be what lies beside the caret either way
            let stale = self.spans_pending > 0 || self.text_behind();
            let mapped = spaces
                .or_else(|| {
                    if stale {
                        return None;
                    }
                    m.deletion(i, back, &self.source)
                })
                .or_else(|| {
                    if stale {
                        return None;
                    }
                    // the block goes on from the page before (after)
                    let pages: Vec<u32> = self.pages_of(bi).collect();
                    let at = pages.iter().position(|&p| p == page)?;
                    let other = if back {
                        pages.get(at.checked_sub(1)?)
                    } else {
                        pages.get(at + 1)
                    }?;
                    let m = self.map_of(bi, *other)?;
                    let j = if back {
                        m.stops.len().checked_sub(1)?
                    } else {
                        0
                    };
                    m.deletion(j, back, &self.source)
                })
                .filter(|r| caret::sane_deletion(&self.source, r, off, back));
            let gone = mapped.or_else(|| caret::source_deletion(&self.source, off, back));
            if let Some(r) = gone {
                // until the page catches up the old glyphs no longer match the source, so the
                // caret is held where the removed text began: not thrown back to a word's start
                let held = m.stops.iter().find(|s| s.off == r.start).map(|s| {
                    let (margin_left, margin_right, line_step) =
                        self.overlay_column(r.start, page, s.x, s.size);
                    Overlay {
                        page,
                        x: s.x,
                        y: s.y,
                        size: s.size,
                        font: self.caret_font(),
                        margin_left,
                        margin_right,
                        line_step,
                        units: vec![],
                        end: r.start,
                        seen: false,
                        need: 0,
                        acked_rev: 0,
                    }
                });
                self.burst.overlay = None;
                self.step("", true, false);
                let at = self.drop_text(caret::cut(&self.source, r), cx);
                let need = self.expected_revision();
                self.burst.overlay = held.filter(|o| o.end == at).map(|o| Overlay { need, ..o });
                if let Some(c) = self.caret.as_mut() {
                    c.off = at;
                    c.goal_x = None;
                }
                if let Some(t) = self.burst.step.as_mut() {
                    t.end = at;
                }
                return;
            }
            // at the block's edge: it joins the one beside it; elsewhere nothing is guessed at
            let b = self.blocks[bi].range.clone();
            let edge = if back {
                self.source
                    .get(b.start.min(off)..off)
                    .is_some_and(|s| !glyphmap::has_visible(s))
            } else {
                self.source
                    .get(off..b.end.max(off))
                    .is_some_and(|s| !glyphmap::has_visible(s))
            };
            if edge {
                return self.join(bi, back, cx);
            }
            return;
        }
        // at the start of a paragraph not drawn yet (Backspace right after Enter): joined as a
        // drawn one is
        if back
            && let Some(bi) = self.block_of(off)
            && let b = self.blocks[bi].range.clone()
            && self
                .source
                .get(b.start.min(off)..off)
                .is_some_and(|s| !glyphmap::has_visible(s))
            && self
                .source
                .get(off..b.end.max(off))
                .is_some_and(glyphmap::has_visible)
        {
            return self.join(bi, true, cx);
        }
        // between blocks (an empty new paragraph): back to the block before
        if back && let Some(i) = self.blocks.iter().rposition(|b| b.range.end <= off) {
            let end = self.blocks[i].range.end;
            if self
                .source
                .get(end..off)
                .is_some_and(|s| s.trim().is_empty())
            {
                // (text right after the caret keeps a space from the text before it)
                let glued = self.source[off..].starts_with(|c: char| !c.is_whitespace());
                self.apply(caret::joined(&self.source, end..off, glued), cx);
            }
        }
    }

    /// Backspace at a block's start (Delete at its end): one paragraph with the block before
    /// (after) when both are running text; otherwise the caret goes into that block, or it is
    /// selected (a formula, a picture).
    fn join(&mut self, bi: usize, back: bool, cx: &mut Context<Self>) {
        // the nearest block that prints something (not a \\newpage), or text not drawn yet
        let shown = |&o: &usize| {
            let b = &self.blocks[o];
            !b.rows.is_empty()
                || self
                    .source
                    .get(b.range.clone())
                    .is_some_and(|t| caret::is_prose(t) && glyphmap::has_visible(t))
        };
        let other = if back {
            (0..bi).rev().find(shown)
        } else {
            (bi + 1..self.blocks.len()).find(shown)
        };
        let Some(other) = other else {
            return;
        };
        let (a, b) = if back { (other, bi) } else { (bi, other) };
        let (ra, rb) = (self.blocks[a].range.clone(), self.blocks[b].range.clone());
        let prose = |r: &Range<usize>| self.source.get(r.clone()).is_some_and(caret::is_prose);
        let between = self.source.get(ra.end..rb.start).unwrap_or("x");
        if prose(&ra) && prose(&rb) && between.trim().is_empty() {
            let mut e = caret::joined(&self.source, ra.end..rb.start, true);
            e.caret += usize::from(!back);
            return self.apply(e, cx);
        }
        if self.is_text_block(other) {
            let page = if back {
                self.pages_of(other).last()
            } else {
                self.pages_of(other).next()
            };
            if let Some(off) = page.and_then(|p| self.edge_stop(other, p, back)) {
                self.set_caret(off, cx);
            }
        } else {
            let start = self.blocks[other].range.start;
            self.select_blocks(start, start);
            cx.notify();
        }
    }

    /// Enter: a new list item, or a paragraph break (two line breaks, `\\\\`, by the settings);
    /// Shift-Enter (`line`): a line break. Not in a table's cells (rows come with table editing).
    pub(super) fn enter(&mut self, line: bool, cx: &mut Context<Self>) {
        // (an empty block stays one, a list left without an item goes)
        if self.in_blank() {
            self.plain_blank(cx);
            return;
        }
        // one undo step with the selection it replaces (as typing over it is)
        self.one_step(|d| d.enter_over_selection(line, cx));
    }

    fn enter_over_selection(&mut self, line: bool, cx: &mut Context<Self>) {
        // (Track Changes can refuse the deletion: then nothing changes)
        if self.delete_selection_checked(cx).is_none() {
            return;
        }
        let Some(off) = self.caret.as_ref().map(|c| c.off) else {
            return;
        };
        if caret::in_table(&self.source, off) {
            return;
        }
        let item = caret::item_at(&self.source, off).filter(|it| off >= it.text.start);
        let e = match (&item, line) {
            (Some(it), false) => caret::enter_in_item(&self.source, it, off),
            (Some(it), true) => caret::line_break(&self.source, it.text.clone(), off),
            // an empty paragraph stays one: TeX has no blank paragraphs
            (None, _) => self.block_of(off).and_then(|bi| {
                let b = self.blocks[bi].range.clone();
                if line {
                    caret::line_break(&self.source, b, off)
                } else {
                    let soft = AppSettings::get(cx).enter_no_indent;
                    caret::enter_in_paragraph(&self.source, b, off, soft)
                }
            }),
        };
        if let Some(e) = e {
            self.apply(e, cx);
        }
    }

    /// Tab (Shift-Tab: `out`) in a table: the next (previous) cell; in a list: the item one level
    /// in (out).
    pub(super) fn tab(&mut self, out: bool, cx: &mut Context<Self>) {
        let Some(off) = self
            .caret
            .as_ref()
            .filter(|c| c.blank.is_none())
            .map(|c| c.off)
        else {
            return;
        };
        if self.table_tab(out, cx) {
            return;
        }
        let Some(it) = caret::item_at(&self.source, off) else {
            return;
        };
        let e = if out {
            caret::outdent_item(&self.source, &it, off)
        } else {
            caret::indent_item(&self.source, &it, off)
        };
        if let Some(e) = e {
            self.apply(e, cx);
        }
    }

    /// Escape: the caret's block selected instead, for the block commands.
    fn select_caret_block(&mut self, cx: &mut Context<Self>) {
        // Escape in an empty block: it goes, the caret to the text beside it
        if self.in_blank() {
            return self.drop_blank(cx);
        }
        let Some(off) = self.caret.take().map(|c| c.off) else {
            return;
        };
        self.selected = self
            .block_of(off)
            .map(|i| (self.blocks[i].range.start, self.blocks[i].range.start));
        cx.notify();
    }

    /// ⌘M: a formula at the caret (after what is selected), open in the formula editor.
    pub fn insert_math(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready_caret(window, cx) {
            return;
        }
        if let Some(c) = self.caret.as_mut() {
            c.off = c.anchor.take().map_or(c.off, |a| a.max(c.off));
        }
        self.type_dollar(window, cx);
    }

    /// The caret's paragraph opened as source, with `text` (TeX, the caret at its MARK) typed
    /// at the caret: a footnote, or a command begun with `\\`.
    pub(super) fn edit_tex_at_caret(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(off) = self.caret.as_ref().map(|c| c.off) else {
            return;
        };
        self.burst.end();
        let room = self.blank_room().map(|r| (r.page, r.cut));
        let blank = self.take_blank();
        if blank.is_none()
            && let Some(bi) = self.block_of(off)
        {
            let start = self.blocks[bi].range.start;
            self.activate(bi, off - start, window, cx);
            self.input
                .update(cx, |s, cx| s.replace_text_in_range(None, text, window, cx));
            return;
        }
        // in a new paragraph: a box of its own there
        let gap = match blank {
            // (its undo step is made when something is typed in it)
            Some(blank) => {
                let (page, y) = room.unwrap_or((1, 0.0));
                Gap::new(page, y, &self.source, blank.filled())
            }
            None => {
                let Some((page, _, y, size)) = self.caret_at() else {
                    return;
                };
                self.checkpoint();
                Gap::at(page, y - 0.75 * size, off)
            }
        };
        self.sync_box(true, cx);
        let range = gap.place.range.clone();
        self.active = Some(Active::new(u64::MAX, range, false, Some(gap)));
        let caret = text.find(complete::MARK).unwrap_or(text.len());
        self.edit_in_box(text.replace(complete::MARK, ""), caret, window, cx);
        self.on_input(window, cx);
    }

    /// The block holding the caret moved up or down (⌃⇧↑, ⌃⇧↓), the caret with it.
    fn move_caret_block(&mut self, up: bool, cx: &mut Context<Self>) {
        let Some(off) = self.caret.as_ref().map(|c| c.off) else {
            return;
        };
        let Some(bi) = self.block_of(off) else {
            return;
        };
        let rel = off - self.blocks[bi].range.start;
        self.move_blocks(bi, bi, up, cx);
        if let Some((start, _)) = self.selected.take() {
            self.caret = Some(Caret::at(start + rel));
        }
    }

    /// Caught up: the typed text is on the pages, so the overlay goes. If an intermediate
    /// layout has already painted a prefix of the typed units, trim that prefix and re-anchor
    /// the remaining unrendered tail to the new typeset position so we never double-draw.
    pub(super) fn settle_overlay(&mut self) {
        let fresh = |page: u32| {
            self.images
                .get(&page)
                .is_some_and(|im| im.key.0 == self.versions.get(&page).copied().unwrap_or(0))
        };
        // rtex that has not said in a while that it has the text is not going to, unless LaTeX is
        // still at it
        let late = !self.text_behind() && self.edited_at.elapsed() > Duration::from_secs(2);
        // the room made for a new block closes once the page has the block, and what is typed on
        // since goes on where the page put it
        if let Some(r) = self.room.as_ref()
            // (what follows is moved for it once the spans have said where it is)
            && (r.seen && self.spans_pending == 0 || late)
            && fresh(r.page)
        {
            let (page, cut) = (r.page, r.cut);
            let line = self.first_line_under(r);
            self.room = None;
            if let Some(o) = self
                .burst
                .overlay
                .as_mut()
                .filter(|o| o.page == page && o.y > cut)
                && let Some((x, y)) = line
            {
                (o.x, o.y) = (x, y);
            }
        }
        let Some(o) =
            (self.burst.overlay.as_ref()).filter(|o| self.room.is_none() && fresh(o.page))
        else {
            return;
        };
        // the page shows the typed text once its paragraph is typeset, even while a full run
        // (a heading's, for the contents) is still going
        if (o.seen || late) && self.spans_pending == 0 {
            self.burst.overlay = None;
            return;
        }
        if o.acked_rev > 0 {
            let acked = o.acked_rev;
            let drop_count = o.units.iter().take_while(|(_, _, r)| *r <= acked).count();
            if drop_count > 0 {
                let remaining_bytes: usize = o.units[drop_count..].iter().map(|(_, n, _)| *n).sum();
                let anchor_off = o.end.saturating_sub(remaining_bytes);
                if let Some((page, x, y, size)) = self.spot_at(anchor_off) {
                    let (margin_left, margin_right, line_step) =
                        self.overlay_column(anchor_off, page, x, size);
                    if let Some(o) = self.burst.overlay.as_mut() {
                        o.units.drain(..drop_count);
                        o.page = page;
                        o.x = x;
                        o.y = y;
                        o.size = size;
                        o.margin_left = margin_left;
                        o.margin_right = margin_right;
                        o.line_step = line_step;
                    }
                }
            }
        }
    }

    /// A typeset update at source revision `rev` came in: the overlay's text is in it once it has
    /// the revision of the edit that typed it (an older reply, still on its way, does not).
    pub(super) fn overlay_seen(&mut self, rev: u64) {
        if let Some(o) = self.burst.overlay.as_mut() {
            o.acked_rev = o.acked_rev.max(rev);
            o.seen |= rev >= o.need;
        }
        self.room_seen(rev, false);
    }

    /// The revision rtex gives the last edit sent.
    pub(super) fn expected_revision(&self) -> u64 {
        self.revision + self.unanswered
    }

    /// rtex answered an edit or a file given: its revision then, none if it was refused.
    pub(super) fn answered(&mut self, revision: Option<u64>) {
        self.revision = revision.unwrap_or(self.revision);
        self.unanswered = self.unanswered.saturating_sub(1);
    }

    /// Width in px of `text` in `face` at `size` px.
    fn text_width(face: &Font, size: f32, text: &str, cx: &App) -> f32 {
        let ts = cx.text_system();
        let id = ts.resolve_font(face);
        text.chars()
            .map(|c| {
                ts.advance(id, px(size), c)
                    .map_or(size * 0.5, |a| f32::from(a.width))
            })
            .sum()
    }

    /// Where the caret is drawn: page, x, baseline y, size (sp) and font. At the overlay that
    /// holds it while the page catches up with an edit, else at its stop.
    pub(super) fn caret_spot(&self) -> Option<CaretSpot> {
        if let Some(r) = self.blank_room() {
            return Some((r.page, r.x, r.base, r.size, r.font));
        }
        let off = self.caret.as_ref()?.off;
        match self.burst.overlay.as_ref().filter(|o| o.end == off) {
            Some(o) => Some((o.page, o.x, o.y, o.size, o.font.clone())),
            None => {
                let (p, x, y, s) = self.caret_at()?;
                Some((p, x, y, s, self.caret_font()))
            }
        }
    }

    /// Column bounds `(margin_left, margin_right, line_step)` in sp for wrapping what is typed at
    /// `off` on `page` as TeX will, from the lines around `x`.
    fn overlay_column(&self, off: usize, page: u32, x: f64, size: f64) -> (f64, f64, f64) {
        // (a paragraph can go on in the next column)
        let around = |r: &&document::PlacedRow| {
            r.page == page && r.bbox[0] <= x + size && x <= r.bbox[2] + size
        };
        let rows = self.block_of(off).map(|bi| &self.blocks[bi].rows);
        let rows: Vec<_> = rows.into_iter().flatten().filter(around).collect();
        let base = |r: &&document::PlacedRow| r.row.dl.lines[r.row.line].y + r.row.dy;
        let mut ys: Vec<f64> = rows.iter().map(base).collect();
        ys.sort_by(f64::total_cmp);
        // the leading, not the wider space between the paragraphs of a block
        let steps = ys.windows(2).map(|w| w[1] - w[0]);
        let step = steps
            .filter(|d| (size * 0.9..=size * 2.5).contains(d))
            .fold(f64::INFINITY, f64::min);
        let step = if step.is_finite() { step } else { size * 1.2 };
        // a line is as wide as its column, but for a box of its own, such as a table's
        let own = union(rows.iter().map(|r| r.bbox));
        let (left, right) = match own.filter(|b| b[2] - b[0] >= 12.0 * size) {
            Some(b) => (b[0], b[2]),
            None => {
                let text = blank::column(&self.blocks.rows_on(page), [x, 0.0, x, 0.0]).1;
                (own.map_or(text.0, |b| b[0]), text.1)
            }
        };
        let page_w = self.preview.pages.get(&page).and_then(|dl| dl.page_width);
        let page_w = page_w.unwrap_or(612.0 * 65536.0);
        let edge = (page_w - 18.0 * 65536.0).max(x + size);
        // nothing beside it to go by: margins as wide as each other
        let right = match right > left + 4.0 * size {
            true => right,
            false => page_w - left,
        };
        (left, right.min(edge).max(left + 4.0 * size), step)
    }

    /// The text typed at the caret, which is at `spot`, that is not typeset yet, and an input
    /// method's text being composed after it, as they go over the lines.
    pub(super) fn typed_text(&self, spot: &CaretSpot, cx: &App) -> Option<Typed> {
        let c = self.caret.as_ref()?;
        let overlay = self.burst.overlay.as_ref().filter(|o| o.end == c.off);
        let &(page, x, _, size, ref desc) = spot;
        let fs = page_px(size, self.zoom);
        let face = self
            .doc_font(desc.as_ref(), cx)
            .unwrap_or_else(|| font(MONO));
        let typed: String = overlay.map_or(String::new(), |o| {
            o.units.iter().map(|u| u.0.as_str()).collect()
        });
        let (marked, sel) = c.marked.clone().unwrap_or_default();
        // the caret inside composed text: where the input method's selection ends
        let in_marked = match sel {
            Some(r) => byte_of(&marked, r.end),
            None => marked.len(),
        };
        let (left, right, step) = match (overlay, self.blank_room()) {
            (Some(o), _) => (o.margin_left, o.margin_right, o.line_step),
            (None, Some(r)) => (r.x, r.right, 1.2 * size),
            _ => self.overlay_column(c.off, page, x, size),
        };
        let zoomed = |v: f64| page_px(v, self.zoom);
        let (left, right, step) = (zoomed(left), zoomed(right), zoomed(step));
        let full = format!("{typed}{marked}");
        let at = typed.len() + in_marked;
        let (lines, line, caret_x) = wrap_overlay(&full, at, zoomed(x), left, right, |s| {
            Self::text_width(&face, fs, s, cx)
        });
        Some(Typed {
            face,
            size: fs,
            typed: typed.len(),
            full,
            lines,
            caret: (line, caret_x),
            right,
            step,
        })
    }

    /// The caret on page `n`, if `spot` (`caret_spot`, worked out once for all pages: it reads
    /// the source) is on it, with typed text not typeset yet and an input method's text being
    /// composed (underlined), drawn where they go.
    pub(super) fn render_caret(
        &self,
        n: u32,
        spot: Option<&CaretSpot>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.caret.as_ref().filter(|_| self.active.is_none())?;
        // in Source mode it shows where the code editor's cursor is
        if !(self.source_mode || self.focus.is_focused(window)) {
            return None;
        }
        let (page, _, y, ..) = *spot?;
        if page != n {
            return None;
        }
        let Typed {
            face,
            size: fs,
            full,
            typed,
            lines: wrapped,
            caret: (caret_line, caret_x),
            right: margin_right,
            step: line_step,
        } = self.typed_text(spot?, cx)?;
        // on TeX's baseline: GPUI sets a line's baseline its ascent below the line's top, after
        // half the line height the font's ascent and descent leave
        let lh = fs * 1.25;
        let (ascent, descent) = {
            let ts = cx.text_system();
            let id = ts.resolve_font(&face);
            (
                f32::from(ts.ascent(id, px(fs))),
                f32::from(ts.descent(id, px(fs))).abs(),
            )
        };
        let baseline = (lh - ascent - descent) / 2.0 + ascent;
        let top = page_px(y, self.zoom) - baseline;
        // the renderer's ink on its paper
        let fg = palette::ink(self.dark_pages(cx));
        let paper = palette::paper(self.dark_pages(cx));
        let bounds = self.caret_bounds.clone();
        let covers = self.room_on(n).is_none();
        let line_count = wrapped.len();
        let text_lines: Vec<AnyElement> = wrapped
            .into_iter()
            .enumerate()
            .filter(|(_, line)| !line.range.is_empty())
            // the paper of a line under what hangs from the one over it
            .rev()
            .map(|(idx, line)| {
                let t_end = line.range.end.min(typed);
                let t_start = line.range.start.min(t_end);
                let m_start = line.range.start.max(typed).min(line.range.end);
                let line_typed = full[t_start..t_end].to_string();
                let line_marked = full[m_start..line.range.end].to_string();
                let line_top = top + (idx as f32) * line_step;
                let fill_to_margin = idx + 1 < line_count;
                div()
                    .absolute()
                    .left(px(line.x))
                    .top(px(line_top))
                    .h(px(lh))
                    .line_height(px(lh))
                    .when(fill_to_margin, |d| {
                        d.min_w(px((margin_right - line.x).max(0.0)))
                    })
                    .whitespace_nowrap()
                    .font_family(face.family.clone())
                    .font_features(face.features.clone())
                    .font_weight(face.weight)
                    .when(face.style == FontStyle::Italic, |d| d.italic())
                    .text_size(px(fs))
                    .text_color(fg)
                    // (in the room for a new block there is nothing to hide)
                    .when(covers, |d| d.bg(paper))
                    // (side by side: composed text goes on where the typed text ends)
                    .flex()
                    .child(line_typed)
                    .when(!line_marked.is_empty(), |d| {
                        d.child(div().underline().child(line_marked))
                    })
                    .into_any_element()
            })
            .collect();
        let caret = div()
            .absolute()
            .left(px(caret_x))
            .top(px(
                page_px(y, self.zoom) + (caret_line as f32) * line_step - 0.8 * fs
            ))
            .w(px(1.5))
            .h(px(fs * 1.05))
            .when(self.caret_on, |c| c.bg(fg))
            .child(
                canvas(move |b, _, _| bounds.set(Some(b)), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            );
        // over the whole page: an absolute element is placed in its parent; clipped so
        // optimistic typing can never spill past the paper edge
        Some(
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .children(text_lines)
                .child(caret)
                .into_any_element(),
        )
    }
}

/// The text that `render_caret` draws, in px.
pub(super) struct Typed {
    face: Font,
    size: f32,
    /// What was typed, then what is being composed, and where that begins.
    full: String,
    typed: usize,
    pub(super) lines: Vec<OverlayLine>,
    /// The line the caret is on, and how far across.
    caret: (usize, f32),
    /// The column's right edge, and from line to line.
    right: f32,
    pub(super) step: f32,
}

pub(super) struct OverlayLine {
    x: f32,
    range: Range<usize>,
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F
            | 0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFF00..=0xFFEF
    )
}

/// Word-wrap `full` starting at `start_x` on line 0 and `margin_left` on subsequent lines so no
/// line's text extends past `margin_right`. Returns `(lines, caret_line, caret_x)`.
fn wrap_overlay(
    full: &str,
    caret_byte: usize,
    start_x: f32,
    margin_left: f32,
    margin_right: f32,
    measure: impl Fn(&str) -> f32,
) -> (Vec<OverlayLine>, usize, f32) {
    if full.is_empty() {
        return (Vec::new(), 0, start_x);
    }
    let mut lines: Vec<OverlayLine> = Vec::new();
    let mut pos = 0;
    while pos < full.len() {
        let line_idx = lines.len();
        let line_x = if line_idx == 0 { start_x } else { margin_left };
        let avail = (margin_right - line_x).max(0.0);
        let mut end = pos;
        let mut last_break: Option<usize> = None;
        for (rel_i, ch) in full[pos..].char_indices() {
            let next = pos + rel_i + ch.len_utf8();
            // a space at the line's end takes no room: TeX drops it and keeps the word before
            if !ch.is_whitespace() && measure(&full[pos..next]) > avail {
                if let Some(brk) = last_break {
                    end = brk;
                } else if line_idx == 0 && start_x > margin_left + 1.0 {
                    // First word overflows the remaining space on line 0: if it fits on a full
                    // line, push the whole word onto line 1 instead of splitting it mid-word.
                    let word_end = full[pos..]
                        .find(|c: char| c.is_whitespace() || is_cjk(c))
                        .map_or(full.len(), |i| pos + i);
                    let full_avail = (margin_right - margin_left).max(0.0);
                    if word_end > pos && measure(&full[pos..word_end]) <= full_avail {
                        lines.push(OverlayLine {
                            x: start_x,
                            range: pos..pos,
                        });
                        end = pos;
                        break;
                    }
                    if end == pos {
                        end = next;
                    }
                } else if end == pos {
                    // Single character wider than avail: advance at least one char.
                    end = next;
                }
                break;
            }
            end = next;
            if ch.is_whitespace() || is_cjk(ch) {
                last_break = Some(next);
            }
        }
        if end == pos && lines.last().is_some_and(|l| l.range.is_empty()) {
            continue;
        }
        lines.push(OverlayLine {
            x: line_x,
            range: pos..end,
        });
        pos = end;
    }

    let caret_byte = caret_byte.min(full.len());
    let mut caret_line = lines.len().saturating_sub(1);
    let mut caret_x = margin_left;
    for (idx, line) in lines.iter().enumerate() {
        if line.range.start <= caret_byte && caret_byte <= line.range.end {
            caret_line = idx;
            caret_x = line.x + measure(&full[line.range.start..caret_byte]);
        }
    }
    (lines, caret_line, caret_x.min(margin_right))
}

/// The source as an input method sees it: with the composed text at the caret.
fn with_marked<'a>(src: &'a str, c: &Caret) -> std::borrow::Cow<'a, str> {
    match &c.marked {
        Some((m, _)) => format!("{}{m}{}", &src[..c.off], &src[c.off..]).into(),
        None => src.into(),
    }
}

/// What the input handler is asked, on stderr, with `RTD_LOG_INPUT` set (to see what macOS and
/// input methods send).
fn log_input(what: std::fmt::Arguments) {
    if std::env::var_os("RTD_LOG_INPUT").is_some() {
        eprintln!("input: {what}");
    }
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Byte offset in `s` of UTF-16 offset `u`.
fn byte_of(s: &str, u: usize) -> usize {
    let mut n = 0;
    for (i, ch) in s.char_indices() {
        if n >= u {
            return i;
        }
        n += ch.len_utf16();
    }
    s.len()
}

impl EntityInputHandler for Doc {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        log_input(format_args!("text for {range:?}"));
        let c = self.caret.as_ref()?;
        let text = with_marked(&self.source, c);
        let (a, b) = (byte_of(&text, range.start), byte_of(&text, range.end));
        *adjusted = Some(utf16_len(&text[..a])..utf16_len(&text[..b]));
        Some(text[a..b].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let c = self.caret.as_ref()?;
        let at = utf16_len(&self.source[..c.off])
            + c.marked
                .as_ref()
                .map_or(0, |(m, s)| s.as_ref().map_or(utf16_len(m), |s| s.end));
        Some(UTF16Selection {
            range: at..at,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let c = self.caret.as_ref()?;
        let (m, _) = c.marked.as_ref()?;
        let at = utf16_len(&self.source[..c.off]);
        Some(at..at + utf16_len(m))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        log_input(format_args!("unmark"));
        if let Some((m, _)) = self.caret.as_mut().and_then(|c| c.marked.take()) {
            self.type_text(&m, true, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        log_input(format_args!(
            "replace {range:?} with {text:?}; caret {:?} selection {:?}",
            self.caret
                .as_ref()
                .map(|c| (c.off, c.anchor, c.marked.clone())),
            self.selection_range()
        ));
        let Some(c) = self.caret.as_mut() else { return };
        if c.marked.take().is_some() {
            return self.type_text(text, true, cx);
        }
        // a backslash starts a command: nobody types one to print it, so TeX it is, in the
        // paragraph's source box (with its completions) at the caret
        if text.starts_with('\\') && AppSettings::get(cx).backslash_opens_source {
            if self.delete_selection_checked(cx).is_none() {
                return;
            }
            let text = format!("{text}{}", complete::MARK);
            return self.edit_tex_at_caret(&text, window, cx);
        }
        if text == "/" && range.is_none() && self.slash(window, cx) {
            return;
        }
        // a dollar sign opens a formula, closed by the next one
        if text == "$" && range.is_none() {
            return self.type_dollar(window, cx);
        }
        // a range other than the caret: the accent menu replacing the char before it
        if let Some(r) = range {
            let (a, b) = (byte_of(&self.source, r.start), byte_of(&self.source, r.end));
            if a < b && b <= self.source.len() {
                self.step(text, false, true);
                let (before, after) = (&self.source[..a], &self.source[b..]);
                let esc = caret::fitted(before, &scan::escape(text), after);
                self.replace(a..b, &esc, cx);
                if let Some(c) = self.caret.as_mut() {
                    c.off = a + esc.len();
                }
                return;
            }
        }
        self.type_text(text, false, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        new_text: &str,
        new_selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        log_input(format_args!("mark {new_text:?} selecting {new_selected:?}"));
        let Some(c) = self.caret.as_mut() else { return };
        c.marked = (!new_text.is_empty()).then(|| (new_text.to_string(), new_selected));
        self.restart_blink(cx);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.caret_bounds.get()
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

/// The caret keys, on the pages while the caret is there.
pub(super) fn caret_actions(view: Stateful<Div>, cx: &mut Context<Doc>) -> Stateful<Div> {
    view.on_action(cx.listener(|d, _: &CaretLeft, _, cx| {
        if !d.collapse(false, cx) {
            d.move_h(-1, cx)
        }
    }))
    .on_action(cx.listener(|d, _: &CaretRight, _, cx| {
        if !d.collapse(true, cx) {
            d.move_h(1, cx)
        }
    }))
    .on_action(cx.listener(|d, _: &SelectLeft, _, cx| d.extending(cx, |d, cx| d.move_h(-1, cx))))
    .on_action(cx.listener(|d, _: &SelectRight, _, cx| d.extending(cx, |d, cx| d.move_h(1, cx))))
    .on_action(cx.listener(|d, _: &SelectUp, _, cx| d.extending(cx, |d, cx| d.move_v(-1, cx))))
    .on_action(cx.listener(|d, _: &SelectDown, _, cx| d.extending(cx, |d, cx| d.move_v(1, cx))))
    .on_action(
        cx.listener(|d, _: &SelectWordLeft, _, cx| d.extending(cx, |d, cx| d.move_word(-1, cx))),
    )
    .on_action(
        cx.listener(|d, _: &SelectWordRight, _, cx| d.extending(cx, |d, cx| d.move_word(1, cx))),
    )
    .on_action(cx.listener(|d, _: &SelectLineStart, _, cx| {
        d.extending(cx, |d, cx| d.move_line_edge(false, cx))
    }))
    .on_action(cx.listener(|d, _: &SelectLineEnd, _, cx| {
        d.extending(cx, |d, cx| d.move_line_edge(true, cx))
    }))
    .on_action(cx.listener(|d, _: &SelectDocStart, _, cx| {
        d.extending(cx, |d, cx| d.move_doc_edge(false, cx))
    }))
    .on_action(
        cx.listener(|d, _: &SelectDocEnd, _, cx| {
            d.extending(cx, |d, cx| d.move_doc_edge(true, cx))
        }),
    )
    .on_action(cx.listener(|d, _: &CaretUp, _, cx| d.move_v(-1, cx)))
    .on_action(cx.listener(|d, _: &CaretDown, _, cx| d.move_v(1, cx)))
    .on_action(cx.listener(|d, _: &CaretWordLeft, _, cx| d.move_word(-1, cx)))
    .on_action(cx.listener(|d, _: &CaretWordRight, _, cx| d.move_word(1, cx)))
    .on_action(cx.listener(|d, _: &CaretLineStart, _, cx| d.move_line_edge(false, cx)))
    .on_action(cx.listener(|d, _: &CaretLineEnd, _, cx| d.move_line_edge(true, cx)))
    .on_action(cx.listener(|d, _: &CaretDocStart, _, cx| d.move_doc_edge(false, cx)))
    .on_action(cx.listener(|d, _: &CaretDocEnd, _, cx| d.move_doc_edge(true, cx)))
    .on_action(cx.listener(|d, _: &Backspace, _, cx| d.delete(true, cx)))
    .on_action(cx.listener(|d, _: &DeleteForward, _, cx| d.delete(false, cx)))
    .on_action(cx.listener(|d, _: &NewParagraph, _, cx| d.enter(false, cx)))
    .on_action(cx.listener(|d, _: &LineBreak, _, cx| d.enter(true, cx)))
    .on_action(cx.listener(|d, _: &Indent, _, cx| d.tab(false, cx)))
    .on_action(cx.listener(|d, _: &Outdent, _, cx| d.tab(true, cx)))
    .on_action(cx.listener(|d, _: &SelectCaretBlock, _, cx| d.select_caret_block(cx)))
    .on_action(cx.listener(|d, _: &InsertMath, w, cx| d.insert_math(w, cx)))
    .on_action(cx.listener(|d, _: &FormatBold, w, cx| d.format(FormatOp::Inline("textbf"), w, cx)))
    .on_action(
        cx.listener(|d, _: &FormatItalic, w, cx| d.format(FormatOp::Inline("textit"), w, cx)),
    )
    .on_action(
        cx.listener(|d, _: &FormatUnderline, w, cx| d.format(FormatOp::Inline("underline"), w, cx)),
    )
    .on_action(cx.listener(|d, _: &FontBigger, w, cx| d.format(FormatOp::Grow(1), w, cx)))
    .on_action(cx.listener(|d, _: &FontSmaller, w, cx| d.format(FormatOp::Grow(-1), w, cx)))
    .on_action(cx.listener(|d, _: &Heading1, w, cx| {
        d.format(FormatOp::Style(Style::Heading("section")), w, cx)
    }))
    .on_action(cx.listener(|d, _: &Heading2, w, cx| {
        d.format(FormatOp::Style(Style::Heading("subsection")), w, cx)
    }))
    .on_action(cx.listener(|d, _: &Heading3, w, cx| {
        d.format(FormatOp::Style(Style::Heading("subsubsection")), w, cx)
    }))
    .on_action(cx.listener(|d, _: &AlignLeft, w, cx| d.format(FormatOp::Align(Align::Left), w, cx)))
    .on_action(
        cx.listener(|d, _: &AlignCenter, w, cx| d.format(FormatOp::Align(Align::Center), w, cx)),
    )
    .on_action(
        cx.listener(|d, _: &AlignRight, w, cx| d.format(FormatOp::Align(Align::Right), w, cx)),
    )
    .on_action(
        cx.listener(|d, _: &AlignJustify, w, cx| d.format(FormatOp::Align(Align::Justify), w, cx)),
    )
    .on_action(cx.listener(|d, _: &MoveParagraphUp, _, cx| {
        if d.caret.is_some() {
            d.move_caret_block(true, cx)
        } else {
            cx.propagate()
        }
    }))
    .on_action(cx.listener(|d, _: &MoveParagraphDown, _, cx| {
        if d.caret.is_some() {
            d.move_caret_block(false, cx)
        } else {
            cx.propagate()
        }
    }))
}

#[cfg(test)]
pub(super) mod tests {
    use super::{Doc, FormatOp, Overlay};
    use crate::engine::{ByteRange, Fragment, Placement, Span};
    use crate::ui::editor::{page_px, text_selection::BLOCKS_TAG};
    use crate::ui::settings::AppSettings;
    use gpui_kit::{
        Bounds, ClipboardItem, Context, Entity, EntityInputHandler, Focusable, TestAppContext,
        VisualTestContext, Window, point, px,
    };
    use std::ops::Range;
    use std::path::Path;
    use std::time::Duration;

    const PT: f64 = 65536.0;

    /// A document with `body`, the file alone: no rtex.
    pub(crate) fn doc_of<'a>(
        dir: &Path,
        body: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Doc>, &'a mut VisualTestContext) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join("main.tex"),
            format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"),
        )
        .unwrap();
        crate::engine::configure("/nonexistent/rtex", "");
        // that it is not there is told from another thread
        cx.executor().allow_parking();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let dir = dir.to_path_buf();
        cx.add_window_view(|window, cx| {
            Doc::new(dir, "main.tex".into(), Default::default(), window, cx)
        })
    }

    /// Replace All and its undo are one edit over many paragraphs: before rtex answers, each
    /// block is still its own paragraph, so a click lands where it did.
    #[gpui_kit::test]
    fn an_edit_over_many_paragraphs_keeps_each_block_its_own(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-replace-all-{}", std::process::id()));
        // (the heading's span ends where the first match begins, as rtex tells it)
        let body =
            "\\section{Pets}\nCat one.\n\nThe cat ran to a cat.\n\nNo pets.\n\nOne more cat.";
        let parts = |s: &str| {
            let (heading, rest) = s.split_at(s.find('\n').unwrap() + 1);
            let mut parts = vec![heading.trim_end().to_string()];
            parts.extend(rest.split("\n\n").map(str::to_string));
            parts
        };
        let (doc, cx) = doc_of(&dir, body, cx);
        doc.update_in(cx, |d, window, cx| {
            let blocks = |d: &Doc| {
                let text = |b: &crate::document::Block| d.source[b.range.clone()].to_string();
                d.blocks.iter().map(text).collect::<Vec<_>>()
            };
            let mut spans = vec![];
            for (id, part) in (1..).zip(parts(body)) {
                let start = d.source.find(&part).unwrap();
                let end = start + part.len() + usize::from(id == 1);
                let (range, kind) = (ByteRange { start, end }, "Body".into());
                spans.push(Span { id, range, kind });
            }
            d.blocks.take_spans(spans);
            d.blocks.rebuild(&d.source, &d.preview);
            d.open_find(true, window, cx);
            let f = d.find.as_ref().unwrap();
            let (query, with) = (f.query.clone(), f.with.clone());
            query.update(cx, |s, cx| s.set_text("cat", cx));
            with.update(cx, |s, cx| s.set_text("horse", cx));
            d.refind(cx);
            d.replace_all(cx);
            let after = body.replace("cat", "horse").replace("Cat", "horse");
            assert_eq!(blocks(d), parts(&after));
            assert!(d.find.as_ref().unwrap().matches.is_empty());
            d.undo(window, cx);
            assert_eq!(blocks(d), parts(body));
            assert_eq!(d.find.as_ref().unwrap().matches.len(), 4);
        });
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A command half typed in the LaTeX box waits outside the source, for LaTeX would stop at it,
    /// and goes in as the box closes. A comment nothing was typed in leaves nothing behind.
    #[gpui_kit::test]
    fn a_box_keeps_what_was_typed(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-box-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "first.", cx);
        let before = cx.read(|cx| doc.read(cx).source.clone());
        doc.update_in(cx, |d, w, cx| {
            d.lay_paragraphs();
            d.type_in(before.find("\n\\end").unwrap(), false, w, cx);
            d.type_in_box("\\titl", w, cx);
        });
        doc.update_in(cx, |d, w, cx| {
            assert_eq!(d.source, *before);
            d.leave(w, cx);
            assert_eq!(d.source, before.replace("first.", "first.\\titl"));
            d.undo(w, cx);
            assert_eq!(d.source, *before);
        });
        let commented = before
            .replace("\n\\begin", "\n\\usepackage{todonotes}\n\\begin")
            .replace("first.", "first.\\todo[inline]{check}");
        for (typed, after) in [("", &*before), ("check", &commented)] {
            doc.update_in(cx, |d, w, cx| {
                d.lay_paragraphs();
                d.visit_offset(d.source.find("\n\\end").unwrap(), w, cx);
                d.insert_comment(w, cx);
            });
            doc.update_in(cx, |d, w, cx| d.type_in_box(typed, w, cx));
            cx.simulate_keystrokes("escape");
            assert_eq!(cx.read(|cx| doc.read(cx).source.to_string()), after);
        }
        doc.update_in(cx, |d, w, cx| d.undo(w, cx));
        assert_eq!(cx.read(|cx| doc.read(cx).source.to_string()), *before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Source mode shows what the pages made of the file, so that its first key keeps it.
    #[gpui_kit::test]
    fn source_mode_begins_with_what_the_pages_have(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-source-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "One.\n\nTwo.", cx);
        doc.update_in(cx, |d, w, cx| {
            d.lay_paragraphs();
            let at = d.source.find("One").unwrap();
            d.replace(at..at + 3, "First", cx);
            d.visit_offset(d.source.find("Two").unwrap() + 3, w, cx);
            d.set_source_mode(true, w, cx);
            // typed where the caret was on the pages
            d.code
                .update(cx, |s, cx| s.replace_text_in_range(None, "!", w, cx));
        });
        cx.read(|cx| {
            let source = &doc.read(cx).source;
            assert!(source.contains("\nFirst.\n\nTwo!.\n"), "{source}");
        });
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The preamble's panel has what was added elsewhere, so that its next key keeps it.
    #[gpui_kit::test]
    fn the_preamble_panel_keeps_what_was_changed_elsewhere(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-preamble-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "One.", cx);
        doc.update_in(cx, |d, w, cx| d.type_in_preamble("\n% mine", w, cx));
        let added = doc.update(cx, |d, cx| {
            d.preamble_left(cx);
            d.add_package("booktabs", cx);
            d.source.to_string()
        });
        for package in ["\\usepackage{booktabs}", "% mine"] {
            assert_eq!(added.matches(package).count(), 1, "{added}");
        }
        doc.update_in(cx, |d, w, cx| {
            d.type_in_preamble("\n\\newcommand{\\N}{n}", w, cx)
        });
        doc.update_in(cx, |d, w, cx| {
            let typed = "\n\\newcommand{\\N}{n}\n\\begin{document}";
            assert_eq!(d.source, added.replace("\n\\begin{document}", typed));
            d.undo(w, cx);
            assert_eq!(d.source, added);
        });
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What a dialog was opened on has changed since: its copy of the file is not put over it.
    #[gpui_kit::test]
    fn a_review_of_older_text_changes_nothing(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-review-older-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "One café.", cx);
        doc.update_in(cx, |d, w, cx| {
            let old = d.source.to_string();
            let at = old.find("One").unwrap();
            d.replace(at..at, "new words ", cx);
            let now = d.source.to_string();
            d.review_edit(&old, &old.replace("One", "Uno"), w, cx);
            assert_eq!(d.source, now);
            assert!(d.status.contains("changed"), "{}", d.status);
            // (the two letters begin with the same byte)
            let new = now.replace('é', "è");
            d.review_edit(&now, &new, w, cx);
            assert_eq!(d.source, new);
            d.undo(w, cx);
            assert_eq!(d.source, now);
        });
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// rtex answers a large edit paragraph by paragraph, and they are taken together: the
    /// blocks show all of them after, not only the last.
    #[gpui_kit::test]
    fn paragraphs_taken_together_all_reach_the_blocks(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-paragraphs-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "first.\n\nsecond.", cx);
        doc.update_in(cx, |d, window, cx| {
            typeset(
                d,
                &[
                    ("first.", &[("first.", 100.0)]),
                    ("second.", &[("second.", 120.0)]),
                ],
            );
            let lines = |d: &Doc| d.blocks.iter().map(|b| b.rows.len()).collect::<Vec<_>>();
            assert_eq!(lines(d), [1, 1]);
            let gone = |par_id| crate::engine::Msg::Paragraph {
                par_id,
                removed: true,
                dl: serde_json::from_str("{}").unwrap(),
                fragments: vec![],
                source_revision: 2,
            };
            let log = crate::engine::Msg::Log("a line".into());
            d.on_msgs(vec![gone(1), log, gone(2)], window, cx);
            assert_eq!(lines(d), [0, 0]);
        });
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// LaTeX can run for a long time: the spinner that says so must not ask for every frame of
    /// the screen, as each one draws the whole window.
    #[gpui_kit::test]
    fn compiling_does_not_redraw_every_frame(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-spinner-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "text.", cx);
        doc.update(cx, |d, cx| {
            typeset(d, &[("text.", &[("text.", 100.0)])]);
            d.compiling = true;
            cx.notify();
        });
        cx.run_until_parked();
        // (what a first drawing asks for once is run first)
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        cx.update(|window, cx| assert_eq!(window.simulate_next_frame(cx), 0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Page 1 as if typeset: each block's source with its `lines` of 10pt text (baseline in pt),
    /// each glyph 5pt wide.
    pub(in crate::ui::editor) fn typeset(d: &mut Doc, blocks: &[(&str, &[(&str, f64)])]) {
        let line = |(text, y): &(&str, f64)| {
            let glyphs = text.char_indices().filter(|(_, c)| *c != ' ');
            let items = glyphs.map(|(i, c)| {
                let x = (72.0 + 5.0 * i as f64) * PT;
                serde_json::json!(["g", 1, c as u32, 1, x, y * PT, 5.0 * PT, 0])
            });
            ([72.0, *y, 200.0], items.collect())
        };
        let blocks = blocks.iter();
        lay(
            d,
            blocks.map(|(b, lines)| (*b, lines.iter().map(line).collect())),
        );
    }

    /// Page 1 with each block's lines: x, baseline and width (pt), and what is on it.
    fn lay<'a>(
        d: &mut Doc,
        blocks: impl Iterator<Item = (&'a str, Vec<([f64; 3], Vec<serde_json::Value>)>)>,
    ) {
        let (mut json, mut placements, mut spans) = (vec![], vec![], vec![]);
        let mut at = body_of(d).start;
        for (id, (block, lines)) in (1..).zip(blocks) {
            let columns = lines.chunk_by(|a, b| a.0[0] == b.0[0]);
            placements.push(Placement {
                par_id: id,
                fragments: columns
                    .map(|lines| Fragment {
                        page: 1,
                        first_line: 1,
                        x: lines[0].0[0] * PT,
                        xs: vec![],
                        baselines: lines.iter().map(|l| l.0[1] * PT).collect(),
                    })
                    .collect(),
            });
            json.extend(lines.into_iter().map(|([x, y, w], items)| {
                serde_json::json!({"unit": id, "x": x * PT, "y": y * PT, "w": w * PT,
                    "h": 7.0 * PT, "d": 2.0 * PT, "items": items})
            }));
            // (after the one before it: a short one may read like a part of another)
            let start = at + d.source[at..].find(block).unwrap();
            let end = start + block.len();
            at = end;
            spans.push(Span {
                id,
                range: ByteRange { start, end },
                kind: "Body".into(),
            });
        }
        let page = serde_json::json!({"page": 1, "dl": {
            "fonts": {"1": {"id": 1, "size": 10.0 * PT}}, "lines": json}});
        let page = serde_json::from_value(page).unwrap();
        d.preview.apply_layout(vec![page], 1, placements, None);
        d.blocks.take_spans(spans);
        d.blocks.rebuild(&d.source, &d.preview);
    }

    /// The body made of `blocks`, as `typeset` takes them, after Backspace before the word `at`,
    /// with the caret as `|`.
    fn backspaced(
        name: &str,
        blocks: &[(&str, &[(&str, f64)])],
        at: &str,
        cx: &mut TestAppContext,
    ) -> String {
        let dir = std::env::temp_dir().join(format!("rtd-{name}-{}", std::process::id()));
        let body: Vec<&str> = blocks.iter().map(|b| b.0).collect();
        let (doc, cx) = doc_of(&dir, &body.join("\n\n"), cx);
        let out = doc.update(cx, |d, cx| {
            typeset(d, blocks);
            d.set_caret(d.source.find(at).unwrap(), cx);
            d.delete(true, cx);
            let mut out = d.source.to_string();
            out.insert(d.caret.as_ref().unwrap().off, '|');
            out
        });
        std::fs::remove_dir_all(dir).unwrap();
        let (_, body) = out.split_once("\\begin{document}\n").unwrap();
        body.strip_suffix("\n\\end{document}\n").unwrap().into()
    }

    #[gpui_kit::test]
    fn backspace_never_joins_a_line_to_a_comment(cx: &mut TestAppContext) {
        let mut out = |src| {
            let line = ("One two three.", 100.0);
            backspaced("line-comment", &[(src, &[line])], "two", cx)
        };
        assert_eq!(out("One\ntwo three."), "One|two three.");
        for src in ["One % note\ntwo three.", "One\n% a whole note\ntwo three."] {
            // (the space before the comment may go: the words join there)
            let out = out(src);
            assert!(!out.contains("note|"), "{out:?}");
            assert!(out.replace('|', "").contains("note\ntwo three."), "{out:?}");
        }
    }

    #[gpui_kit::test]
    fn joining_after_a_comment_keeps_the_words(cx: &mut TestAppContext) {
        for (first, printed, want) in [
            ("One here.", "One here.", "One here. Two words."),
            ("One 50\\%", "One 50%", "One 50\\% Two words."),
            (
                "One here. % note",
                "One here.",
                "One here. % note\nTwo words.",
            ),
            (
                "One here.\n% a note",
                "One here.",
                "One here.\n% a note\nTwo words.",
            ),
        ] {
            let blocks = [
                (first, &[(printed, 100.0)][..]),
                ("Two words.", &[("Two words.", 120.0)]),
            ];
            let out = backspaced("join-comment", &blocks, "Two", cx);
            assert_eq!(out.replace('|', ""), want);
            // (what is typed next is printed too)
            assert!(!out.contains("note|"), "{out:?}");
        }
    }

    /// A click on page 1, at `x` and `y` in pt.
    fn click(x: f64, y: f64, d: &mut Doc, window: &mut Window, cx: &mut Context<Doc>) {
        d.page_bounds.set(vec![(1, Bounds::default())]);
        let at = |pt: f64| px(page_px(pt * PT, d.zoom));
        d.on_page_click(1, point(at(x), at(y)), 1, false, window, cx);
    }

    /// Words that are all different, `n` of them from the `from`th on.
    fn words(from: usize, n: usize) -> Vec<String> {
        let letter = |k: usize| char::from(b'a' + (k % 26) as u8);
        let word = |k: usize| {
            [k / 676, k / 26, k]
                .map(|k| [letter(k), letter(k * 7 + 3)])
                .concat()
        };
        (from..from + n).map(|k| word(k).iter().collect()).collect()
    }

    /// Lines of five words, at most `per_page` on a page, as rtex tells them: `page_of_one` is a
    /// page whose columns it makes one line of. Each line is a unit of `unit`, if one is given.
    fn set_on_pages(
        d: &mut Doc,
        lines: &[String],
        per_page: usize,
        (unit, page_of_one): (Option<u64>, bool),
        spans: Vec<Span>,
    ) {
        let mut placements = vec![];
        let mut pages = vec![];
        for (p, lines) in lines.chunks(per_page).enumerate() {
            let mut json = vec![];
            let mut baselines = vec![];
            for (n, text) in lines.iter().enumerate() {
                let y = (100.0 + 14.0 * n as f64) * PT;
                baselines.push(y);
                let glyphs = text.char_indices().filter(|(_, c)| *c != ' ');
                let items: Vec<_> = glyphs
                    .map(|(i, c)| {
                        let x = (72.0 + 5.0 * i as f64) * PT;
                        serde_json::json!(["g", 1, c as u32, 1, x, y, 5.0 * PT, 0])
                    })
                    .collect();
                json.push(
                    serde_json::json!({"unit": unit.unwrap_or((p * 100 + n) as u64),
                    "x": 72.0 * PT, "y": y, "w": 400.0 * PT, "h": 7.0 * PT, "d": 2.0 * PT,
                    "gsign": 1, "items": items}),
                );
            }
            if page_of_one {
                let items = json
                    .iter()
                    .flat_map(|l| l["items"].as_array().unwrap().clone());
                json = vec![
                    serde_json::json!({"unit": 1, "par": 0, "gsign": 1, "x": 72.0 * PT,
                    "y": 600.0 * PT, "w": 400.0 * PT, "h": 550.0 * PT, "d": 2.0 * PT,
                    "items": items.collect::<Vec<_>>()}),
                ];
            }
            let page = p as u32 + 1;
            placements.push(Fragment {
                page,
                first_line: 1,
                x: 72.0 * PT,
                xs: vec![],
                baselines,
            });
            pages.push(
                serde_json::from_value(serde_json::json!({"page": page, "dl": {
                    "fonts": {"1": {"id": 1, "size": 10.0 * PT}}, "lines": json}}))
                .unwrap(),
            );
        }
        let placed = unit.map(|par_id| Placement {
            par_id,
            fragments: placements,
        });
        let total = pages.len() as u32;
        d.preview
            .apply_layout(pages, total, placed.into_iter().collect(), None);
        d.blocks.take_spans(spans);
        d.blocks.rebuild(&d.source, &d.preview);
    }

    /// A click on a printed word puts the caret in that word, and what is typed goes there: on
    /// every page of a paper whose body is in one environment, of a long list, and of a long
    /// paragraph.
    #[gpui_kit::test]
    fn a_click_on_any_page_types_in_the_word_clicked(cx: &mut TestAppContext) {
        const PARAS: usize = 40;
        // paragraphs of 60 words, set 12 lines each
        let paras: Vec<Vec<String>> = (0..PARAS).map(|p| words(60 * p, 60)).collect();
        let lines: Vec<String> = paras
            .iter()
            .flat_map(|p| p.chunks(5).map(|l| l.join(" ")))
            .collect();
        let text = |sep: &str| {
            let paras: Vec<String> = paras.iter().map(|p| p.join(" ")).collect();
            paras.join(sep)
        };
        let body = text("\n\n");
        let cases = [
            (
                "\\begin{spacing}{1.5}\n",
                &body,
                "\n\\end{spacing}",
                (Some(1), false),
            ),
            (
                "\\begin{multicols}{2}\n",
                &body,
                "\n\\end{multicols}",
                (None, true),
            ),
            (
                "\\begin{CJK*}{UTF8}{gbsn}\n",
                &body,
                "\n\\end{CJK*}",
                (None, false),
            ),
            (
                "\\begin{itemize}\n\\item ",
                &text("\n\\item "),
                "\n\\end{itemize}",
                (Some(1), false),
            ),
            ("", &text(" "), "", (Some(1), false)),
        ];
        for (n, (open, body, close, how)) in cases.into_iter().enumerate() {
            let dir = std::env::temp_dir().join(format!("rtd-any-page-{n}-{}", std::process::id()));
            let whole = format!("{open}{body}{close}");
            let (doc, cx) = doc_of(&dir, &whole, cx);
            doc.update_in(cx, |d, window, cx| {
                let start = d.source.find(&whole).unwrap();
                let span = Span {
                    id: 1,
                    range: ByteRange {
                        start,
                        end: start + whole.len(),
                    },
                    kind: if open.is_empty() { "Body" } else { "Env" }.into(),
                };
                // (a page ends inside a paragraph)
                set_on_pages(d, &lines, 47, how, vec![span]);
                for (at, line) in lines.iter().enumerate().step_by(9) {
                    let (page, row) = ((at / 47) as u32 + 1, at % 47);
                    let word = line.split(' ').nth(2).unwrap();
                    let was = d.source.clone();
                    let y = (100.0 + 14.0 * row as f64) * PT;
                    // before its fourth letter
                    let x = (72.0 + 5.0 * (line.find(word).unwrap() + 3) as f64 + 0.5) * PT;
                    let on = |b: &crate::document::PlacedRow| {
                        b.page == page && b.bbox[1] <= y && y <= b.bbox[3]
                    };
                    let bi = d.blocks.iter().position(|b| b.rows.iter().any(on)).unwrap();
                    d.leave(window, cx);
                    assert!(d.caret_click(bi, page, x, y, cx), "{open} {word}");
                    d.type_text("X", false, cx);
                    let typed = format!("{}X{}", &word[..3], &word[3..]);
                    assert_eq!(
                        d.source,
                        was.replacen(word, &typed, 1),
                        "{open} page {page}"
                    );
                    d.undo(window, cx);
                    assert_eq!(d.source, was);
                }
            });
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The picture of a formula being edited is of the text as it is now, in whatever order the
    /// drawings of it end, and of none once its box is closed.
    #[gpui_kit::test(iterations = 20)]
    fn a_formula_shows_its_latest_text_and_nothing_once_closed(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-live-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "first second third fourth fifth", cx);
        let show = |d: &mut Doc, lines: &[&str]| {
            let start = d.source.find("first").unwrap();
            let end = start + "first second third fourth fifth".len();
            let span = Span {
                id: 1,
                range: ByteRange { start, end },
                kind: "Body".into(),
            };
            let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            set_on_pages(d, &lines, 47, (Some(1), false), vec![span]);
        };
        let tall = doc.update_in(cx, |d, window, cx| {
            show(d, &["first second third fourth fifth"]);
            let range = d.blocks[0].range.clone();
            d.open_box(super::Active::new(1, range, false, None));
            d.render_live(window, cx);
            show(d, &["first second third", "fourth fifth"]);
            d.render_live(window, cx);
            super::union(d.blocks[0].rows.iter().map(|r| r.bbox)).unwrap()[3]
        });
        cx.run_until_parked();
        doc.update_in(cx, |d, window, cx| {
            let [_, y, _, h] = d.live.as_ref().unwrap().1;
            assert!(y + h > tall, "an older text");
            d.render_live(window, cx);
            d.close_box(window, cx);
        });
        cx.run_until_parked();
        assert!(cx.read(|cx| doc.read(cx).live.is_none()), "a closed box's");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Blocks deleted from before an environment into it leave the environment whole.
    #[gpui_kit::test]
    fn blocks_deleted_into_an_environment_leave_it_whole(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-into-env-{}", std::process::id()));
        let (first, inside) = ("Before it.", "One.\n\nTwo.\n\nThree.");
        let around = format!("\\begin{{spacing}}{{1.5}}\n{inside}\n\\end{{spacing}}");
        let (doc, cx) = doc_of(&dir, &format!("{first}\n\n{around}"), cx);
        doc.update_in(cx, |d, window, cx| {
            let span = |id, text: &str, kind: &str| {
                let start = d.source.find(text).unwrap();
                let end = start + text.len();
                let range = ByteRange { start, end };
                let kind = kind.into();
                Span { id, range, kind }
            };
            let spans = vec![span(1, first, "Body"), span(2, &around, "Env")];
            d.blocks.take_spans(spans);
            d.blocks.rebuild(&d.source, &d.preview);
            assert_eq!(d.blocks.len(), 4);
            d.delete_blocks(0, 1, window, cx);
            let left = "\\begin{spacing}{1.5}\n\nTwo.\n\nThree.\n\\end{spacing}";
            assert!(d.source.contains(left), "{:?}", d.source);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Blocks from in an environment to outside it, moved, copied or duplicated: each environment
    /// keeps its two ends, and no text is lost.
    #[gpui_kit::test]
    fn blocks_over_an_environments_edge_keep_it_whole(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-over-edge-{}", std::process::id()));
        let parts = [
            ("First.", "Body"),
            (
                "\\begin{spacing}{1.5}\nSecond.\n\nThird.\n\\end{spacing}",
                "Env",
            ),
            ("Fourth.", "Body"),
            (
                "\\begin{multicols}{2}\nFifth.\n\nSixth.\n\\end{multicols}",
                "Env",
            ),
        ];
        let body = parts.map(|p| p.0).join("\n\n");
        let (doc, cx) = doc_of(&dir, &body, cx);
        let words = |s: &str| -> Vec<String> {
            let body = &s[s.find("\\begin{document}").unwrap()..];
            let words = body.split_whitespace().filter(|w| w.ends_with('.'));
            words.map(str::to_string).collect()
        };
        doc.update_in(cx, |d, window, cx| {
            let was = d.source.to_string();
            let spans = parts.iter().zip(1..).map(|((text, kind), id)| {
                let start = was.find(text).unwrap();
                let range = ByteRange {
                    start,
                    end: start + text.len(),
                };
                let kind = kind.to_string();
                Span { id, range, kind }
            });
            let spans: Vec<Span> = spans.collect();
            let all = words(&was);
            for (lo, hi) in (0..6).flat_map(|lo| (lo..6).map(move |hi| (lo, hi))) {
                for act in ["duplicate", "up", "down", "copy", "cut"] {
                    d.blocks.take_spans(spans.clone());
                    d.blocks.rebuild(&d.source, &d.preview);
                    assert_eq!(d.blocks.len(), 6);
                    let start = |d: &Doc, i: usize| d.blocks[i].range.start;
                    d.select_blocks(start(d, lo), start(d, hi));
                    let mut want = all.clone();
                    let chosen = all[lo..=hi].to_vec();
                    match act {
                        "duplicate" => {
                            d.duplicate_blocks(lo, hi, cx);
                            want.splice(hi + 1..hi + 1, chosen);
                        }
                        "up" => {
                            d.move_blocks(lo, hi, true, cx);
                            want[lo.saturating_sub(1)..=hi].rotate_left(usize::from(lo > 0));
                        }
                        "down" => {
                            d.move_blocks(lo, hi, false, cx);
                            want[lo..=(hi + 1).min(5)].rotate_right(usize::from(hi < 5));
                        }
                        "copy" => {
                            d.copy_blocks(lo, hi, cx);
                            d.select_blocks(start(d, 5), start(d, 5));
                            d.paste(false, true, cx);
                            want.extend(chosen);
                        }
                        _ => {
                            d.copy_blocks(lo, hi, cx);
                            d.delete_blocks(lo, hi, window, cx);
                            assert!(crate::document::scan::balanced(&d.source), "{}", d.source);
                            want.drain(lo..=hi);
                            assert_eq!(words(&d.source), want, "cut {lo} to {hi}");
                            let end = d.source.find("\\end{document}").unwrap();
                            d.set_caret(end, cx);
                            d.paste(false, true, cx);
                            want.extend(chosen);
                        }
                    }
                    let now = d.source.to_string();
                    assert_eq!(words(&now), want, "{act} {lo} to {hi}: {now}");
                    assert!(
                        crate::document::scan::balanced(&now),
                        "{act} {lo} to {hi}: {now}"
                    );
                    if matches!(act, "up" | "down") && now != was {
                        let (a, b) = d.selected.unwrap();
                        let at = [(a, lo), (b, hi)];
                        assert!(at.iter().all(|(o, i)| now[*o..].starts_with(&all[*i])));
                    }
                    while d.source != was {
                        d.undo(window, cx);
                    }
                }
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What one act does to a selection is one undo step, with a few steps kept and with as many as
    /// are kept (200).
    #[gpui_kit::test]
    fn an_act_over_a_selection_is_one_undo_step(cx: &mut TestAppContext) {
        type Act = fn(&mut Doc, &mut Window, &mut Context<Doc>);
        let acts: [(&str, Act); 5] = [
            ("Enter", |d, _, cx| d.enter(false, cx)),
            ("a paste of blocks", |d, _, cx| {
                let blocks = format!("{BLOCKS_TAG}New.");
                let item = ClipboardItem::new_string_with_metadata("New.".into(), blocks);
                cx.write_to_clipboard(item);
                d.paste(false, true, cx);
            }),
            ("the format painter", |d, window, cx| {
                let mut style = d.ribbon_state();
                style.formats = vec!["textbf".into(), "textit".into()];
                d.paint_text(&style, window, cx);
            }),
            ("a reference and its label", |d, _, cx| {
                let (text, end) = (d.source.clone(), d.blocks[0].range.end);
                d.insert_labelled((&text, end, "\\label{a}"), "\\ref{a}", cx);
            }),
            ("a comment", |d, window, cx| d.insert_comment(window, cx)),
        ];
        let dir = std::env::temp_dir().join(format!("rtd-one-step-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "first second third.\n\nother.", cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            for (name, act) in acts {
                for kept in [3, 200] {
                    d.source
                        .set_steps((0..kept).map(|i| format!("step {i}")).collect(), vec![]);
                    d.lay_paragraphs();
                    let word = base.find("second").unwrap();
                    d.set_caret(word, cx);
                    d.extending(cx, |d, cx| d.set_caret(word + "second".len(), cx));
                    act(d, window, cx);
                    assert_ne!(d.source, base, "{name}");
                    d.undo(window, cx);
                    assert_eq!(d.source, base, "{name}, {kept} steps kept");
                    let before = d.source.steps().last().map(String::as_str);
                    assert_eq!(before, Some(&*format!("step {}", kept - 1)), "{name}");
                }
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What each way to go somewhere else while typing leaves there: the caret, blocks selected, a
    /// box or panel open, the undo step the typing is in, and the typed text drawn over the pages.
    #[gpui_kit::test]
    fn each_way_out_of_typing_leaves_this(cx: &mut TestAppContext) {
        type Way = fn(&mut Doc, &mut Window, &mut Context<Doc>);
        let ways: [(&str, Way, &str); 14] = [
            ("nowhere", |_, _, _| {}, "caret step typed"),
            (
                "a click in the text",
                |d, w, cx| click(80.0, 98.0, d, w, cx),
                "caret typed",
            ),
            (
                "a click after its line",
                |d, w, cx| click(400.0, 98.0, d, w, cx),
                "caret typed",
            ),
            ("an arrow", |d, _, cx| d.move_h(-1, cx), "caret typed"),
            (
                "Escape",
                |d, _, cx| d.select_caret_block(cx),
                "blocks step typed",
            ),
            (
                "another block",
                |d, _, cx| d.select_block(1, cx),
                "blocks step typed",
            ),
            (
                "its LaTeX",
                |d, w, cx| d.activate(0, 0, w, cx),
                "caret box step typed",
            ),
            (
                "a formula",
                |d, w, cx| {
                    let at = d.source.find("$x$").unwrap() + 1;
                    assert!(d.open_formula(at, at, false, w, cx));
                },
                "panel",
            ),
            (
                "a drawing's LaTeX",
                |d, w, cx| assert!(d.open_source_panel(2, w, cx)),
                "panel",
            ),
            ("a page", |d, w, cx| d.visit_page(1, w, cx), "step typed"),
            ("Undo", |d, w, cx| d.undo(w, cx), "caret"),
            (
                "a margin",
                |d, _, cx| d.page_field("margin", "2cm", cx),
                "caret",
            ),
            ("Enter", |d, _, cx| d.enter(false, cx), "caret"),
            (
                "the window's keys",
                |d, _, cx| d.drop_caret(cx),
                "step typed",
            ),
        ];
        for (way, go, left) in ways {
            let dir = std::env::temp_dir().join(format!("rtd-ways-{}", std::process::id()));
            let drawing = "\\begin{tikzpicture}\\end{tikzpicture}";
            let (doc, cx) = doc_of(
                &dir,
                &format!("first words\n\nwith $x$ in\n\n{drawing}"),
                cx,
            );
            doc.update_in(cx, |d, window, cx| {
                typeset(
                    d,
                    &[
                        ("first words", &[("first words", 100.0)]),
                        ("with $x$ in", &[("with x in", 120.0)]),
                        (drawing, &[("node", 140.0)]),
                    ],
                );
                d.set_caret(d.blocks[0].range.start + "first".len(), cx);
                d.type_text("a", false, cx);
                d.type_text("b", false, cx);
                go(d, window, cx);
                let there = [
                    (d.caret.is_some(), "caret"),
                    (d.selected.is_some(), "blocks"),
                    (d.active.as_ref().is_some_and(|a| a.panel.is_none()), "box"),
                    (
                        d.active.as_ref().is_some_and(|a| a.panel.is_some()),
                        "panel",
                    ),
                    (d.burst.step.is_some(), "step"),
                    (d.burst.overlay.is_some(), "typed"),
                ];
                let there = there.iter().filter(|t| t.0).map(|t| t.1);
                assert_eq!(there.collect::<Vec<_>>().join(" "), left, "{way}");
            });
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[gpui_kit::test]
    fn a_click_between_wide_lines_places_the_caret(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-wide-click-{}", std::process::id()));
        let body = "first words second words third words";
        let (doc, cx) = doc_of(&dir, body, cx);
        doc.update(cx, |d, cx| {
            // \linespread{1.3}: 15.6pt from line to line of 10pt text
            let lines = [
                ("first words", 100.0),
                ("second words", 115.6),
                ("third words", 131.2),
            ];
            typeset(d, &[(body, &lines)]);
            for i in 0..=62 {
                let y = 100.0 + 0.5 * i as f64;
                assert!(
                    d.caret_click(0, 1, 90.0 * PT, y * PT, cx),
                    "a click at {y}pt"
                );
            }
            // the last two lines print what is not in the source, as \lipsum does
            let lines = [
                ("first words second words third words", 100.0),
                ("Quisque ullamcorper", 115.6),
                ("Vestibulum", 131.2),
            ];
            typeset(d, &[(body, &lines)]);
            for (y, placed) in [(98.0, true), (104.0, true), (112.0, false), (128.0, false)] {
                assert_eq!(
                    d.caret_click(0, 1, 90.0 * PT, y * PT, cx),
                    placed,
                    "at {y}pt"
                );
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn settling_drops_the_typed_text_already_on_the_page(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-settle-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "Hello new", cx);
        doc.update(cx, |d, _| {
            // "new" was typed a letter at a time; the page has the first two
            typeset(d, &[("Hello new", &[("Hello ne", 100.0)])]);
            let key = (0, (0, None));
            let img = crate::ui::editor::to_image(1, 1, vec![0; 4]);
            d.images
                .insert(1, crate::ui::editor::PageImage { img, key });
            d.versions.insert(1, 0);
            d.compiling = true;
            let end = d.source.find("new").unwrap() + 3;
            d.burst.overlay = Some(Overlay {
                page: 1,
                x: 102.0 * PT,
                y: 100.0 * PT,
                size: 10.0 * PT,
                font: None,
                margin_left: 72.0 * PT,
                margin_right: 272.0 * PT,
                line_step: 12.0 * PT,
                units: vec![("n".into(), 1, 1), ("e".into(), 1, 2), ("w".into(), 1, 3)],
                end,
                seen: false,
                need: 3,
                acked_rev: 0,
            });
            d.settle_overlay();
            assert_eq!(
                d.burst.overlay.as_ref().unwrap().units.len(),
                3,
                "none on the page"
            );
            d.overlay_seen(2);
            d.settle_overlay();
            let o = d
                .burst
                .overlay
                .as_ref()
                .expect("the last letter is not on the page yet");
            assert_eq!(o.units, [("w".to_string(), 1, 3)]);
            assert_eq!((o.x, o.y, o.end), (112.0 * PT, 100.0 * PT, end));
            d.overlay_seen(3);
            d.settle_overlay();
            assert!(d.burst.overlay.is_none(), "all on the page");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn what_is_typed_during_a_run_stays_when_the_run_ends(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-typed-in-run-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "Hello", cx);
        doc.update_in(cx, |d, window, cx| {
            typeset(d, &[("Hello", &[("Hello", 100.0)])]);
            // the run is of revision 1, the edit typed meanwhile is 2
            (d.revision, d.unanswered) = (1, 1);
            d.set_caret(d.source.find("Hello").unwrap() + 5, cx);
            d.type_text("s", false, cx);
            let mut drawn_after = |stale_since, source_revision| {
                let run_ended = crate::engine::Msg::Layout {
                    pages: vec![],
                    pages_total: 1,
                    placements: vec![],
                    layout_version: 1,
                    stale_since,
                    again: false,
                    source_revision,
                };
                d.on_msg(run_ended, window, cx);
                let img = crate::ui::editor::to_image(1, 1, vec![0; 4]);
                let key = (d.versions.get(&1).copied().unwrap_or(0), (0, None));
                d.images
                    .insert(1, crate::ui::editor::PageImage { img, key });
                d.settle_overlay();
                let typed = d.burst.overlay.iter().flat_map(|o| &o.units);
                typed.map(|u| u.0.as_str()).collect::<String>()
            };
            assert_eq!(drawn_after(Some(2), 1), "s");
            assert_eq!(drawn_after(None, 2), "", "the pages have it");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn typed_text_wraps_in_its_own_column(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-column-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "Title\n\nfirst second\n\nother", cx);
        doc.update(cx, |d, _| {
            // a title over two columns, and a paragraph that goes on in the second
            let line = |x: f64, y: f64, w: f64| ([x, y, w], vec![]);
            let blocks = [
                ("Title", vec![line(72.0, 90.0, 460.0)]),
                (
                    "first second",
                    vec![
                        line(72.0, 688.0, 220.0),
                        line(72.0, 700.0, 220.0),
                        line(312.0, 112.0, 220.0),
                        line(312.0, 124.0, 220.0),
                    ],
                ),
                (
                    "other",
                    vec![line(312.0, 136.0, 220.0), line(72.0, 124.0, 220.0)],
                ),
            ];
            lay(d, blocks.into_iter());
            let off = |text: &str| d.source.find(text).unwrap() + 1;
            let column = |off: usize, x: f64| {
                let (left, right, step) = d.overlay_column(off, 1, x * PT, 10.0 * PT);
                (left / PT, right / PT, step / PT)
            };
            assert_eq!(column(off("first"), 100.0), (72.0, 292.0, 12.0));
            assert_eq!(column(off("first"), 400.0), (312.0, 532.0, 12.0));
            // in no block yet: the column it is in, not the title's width
            let between = d.source.find("\n\nother").unwrap() + 1;
            assert_eq!(column(between, 312.0), (312.0, 532.0, 12.0));
            assert_eq!(column(between, 72.0), (72.0, 292.0, 12.0));
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A selected block has a button that opens it.
    // (a plain release build has no names to find elements by)
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn the_selected_block_opens_by_its_button(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-edit-button-{}", std::process::id()));
        let body = "Words \\emph{here}.";
        let (doc, cx) = doc_of(&dir, body, cx);
        doc.update(cx, |d, cx| {
            typeset(d, &[(body, &[("Words here.", 200.0)])]);
            cx.notify();
        });
        let button = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.debug_bounds("edit-selected-block")
        };
        assert!(button(cx).is_none(), "nothing is selected");
        doc.update(cx, |d, cx| {
            let start = d.blocks[0].range.start;
            d.selected = Some((start, start));
            cx.notify();
        });
        let at = button(cx).expect("the button");
        cx.simulate_click(at.center(), Default::default());
        cx.run_until_parked();
        cx.read(|cx| assert!(doc.read(cx).active.is_some(), "its LaTeX is open"));
        assert!(button(cx).is_none(), "not while it is");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What `tex` prints, of the little TeX these tests are written in; `$W$` is one sign.
    fn printed(tex: &str) -> String {
        const PRINTS: [(&str, &str); 18] = [
            ("\\begin{itemize}", ""),
            ("\\end{itemize}", ""),
            ("\\section{", ""),
            ("\\textbf{", ""),
            ("\\emph{", ""),
            ("{\\small ", ""),
            ("{\\small}", ""),
            ("{\\small\\", "\\"),
            ("\\item ", ""),
            ("\\item\n", ""),
            ("\\item\\", "\\"),
            ("\\[\\frac{a}{b}\\]", " ab "),
            ("$W$", "W"),
            ("\\%", "%"),
            ("{", ""),
            ("}", ""),
            ("~", " "),
            ("\n", " "),
        ];
        let print = |t: String, (tex, print): &(&str, &str)| t.replace(tex, print);
        PRINTS.iter().fold(tex.to_string(), print)
    }

    fn body_of(d: &Doc) -> Range<usize> {
        let begin = "\\begin{document}\n";
        d.source.find(begin).unwrap() + begin.len()..d.source.rfind("\n\\end{document}").unwrap()
    }

    /// The body, with a `|` where the caret is.
    fn with_caret(d: &Doc) -> String {
        let (body, off) = (body_of(d), d.caret.as_ref().unwrap().off);
        let end = body.end.max(off);
        format!("{}|{}", &d.source[body.start..off], &d.source[off..end])
    }

    /// The pages and the blocks as rtex tells them for the source as it is now: a line for each
    /// paragraph, and for each item of a list.
    fn catch_up(d: &mut Doc) {
        let body = d.source[body_of(d)].to_string();
        let mut y = 100.0;
        let parts = body.split("\n\n").filter(|p| !p.trim().is_empty());
        let parts = parts.map(|part| {
            let lines = part.split("\\item").enumerate().map(|(n, text)| {
                y += 12.0;
                let item = if n > 0 { "\\item" } else { "" };
                let text = printed(&format!("{item}{text}"));
                (
                    format!("{}{}", if n > 0 { "• " } else { "" }, text.trim()),
                    y,
                )
            });
            (part, lines.filter(|l| !l.0.is_empty()).collect())
        });
        let parts: Vec<(&str, Vec<(String, f64)>)> = parts.collect();
        let lines = parts.iter().map(|(_, lines)| {
            let lines = lines.iter().map(|(text, y)| (text.as_str(), *y));
            lines.collect::<Vec<_>>()
        });
        let lines: Vec<_> = lines.collect();
        let parts = parts.iter().zip(&lines);
        typeset(d, &parts.map(|(p, l)| (p.0, &l[..])).collect::<Vec<_>>());
        (d.spans_pending, d.burst.overlay) = (0, None);
    }

    /// The body made `text`, with the caret at its `|`, and nothing to undo.
    fn write(d: &mut Doc, text: &str, cx: &mut Context<Doc>) {
        let at = body_of(d).start + text.find('|').unwrap();
        d.replace(body_of(d), &text.replacen('|', "", 1), cx);
        d.source.set_steps(vec![], vec![]);
        catch_up(d);
        d.set_caret(at, cx);
    }

    /// Backspace and Delete in running text take the character beside the caret, or the whole of
    /// what is one sign on the page, and one undo brings it back.
    #[gpui_kit::test]
    fn backspace_takes_what_is_beside_the_caret(cx: &mut TestAppContext) {
        // the text, Backspace or Delete, what is left, and whether it goes while the page is behind
        // too (then only what the source alone shows to be one character or formula does)
        let cases = [
            ("first| end", true, "firs| end", true),
            ("first| end", false, "first|end", true),
            ("first |end", true, "first|end", true),
            ("a😀é|", true, "a😀|", true),
            ("a😀| b", true, "a| b", true),
            ("a|中b", false, "a|b", true),
            ("Let $W$| be", true, "Let | be", true),
            ("Let |$W$ be", false, "Let | be", true),
            ("50\\%| off", true, "50| off", false),
            ("50|\\% off", false, "50| off", false),
            ("a \\textbf{bo|} c", true, "a \\textbf{b|} c", true),
            ("a \\textbf{b|} c", true, "a | c", false),
            ("a \\textbf{|b} c", false, "a | c", false),
            ("word  |", true, "word|", false),
            ("word ~|", true, "word |", false),
            ("\\section{|}\n\nText.", true, "|Text.", false),
            (
                "\\begin{itemize}\n\\item one\n\\item |two\n\\end{itemize}",
                true,
                "\\begin{itemize}\n\\item one| two\n\\end{itemize}",
                false,
            ),
            ("|first", true, "|first", true),
            ("first|", false, "first|", true),
        ];
        let dir = std::env::temp_dir().join(format!("rtd-beside-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            for (text, back, want, behind) in cases {
                for pending in [0, 1] {
                    write(d, text, cx);
                    let was = d.source.clone();
                    d.spans_pending = pending;
                    d.delete(back, cx);
                    let left = with_caret(d);
                    if pending == 0 || behind || left != text {
                        assert_eq!(left, want, "{text}, {pending} pending");
                    }
                    d.undo(window, cx);
                    assert_eq!(d.source, was, "{text}: one undo");
                }
            }
            // what was just typed, and is not on the page yet
            for (typed, tex) in [
                ("x", "x"),
                ("%", "\\%"),
                ("&", "\\&"),
                ("é", "é"),
                ("中", "中"),
            ] {
                write(d, "first| end", cx);
                d.type_text(typed, false, cx);
                assert_eq!(with_caret(d), format!("first{tex}| end"));
                d.delete(true, cx);
                assert_eq!(with_caret(d), "first| end");
            }
            // an equation goes whole or stays whole
            const EQUATION: &str = "\\[\\frac{a}{b}\\]";
            let text = format!("So\n{EQUATION}\n|holds.");
            write(d, &text, cx);
            for _ in 0..4 {
                d.delete(true, cx);
                let left = with_caret(d).replace('|', "");
                let rest = left.replace(EQUATION, "");
                assert!(!rest.contains(['\\', '{', '}']), "{left}");
                assert!(left.ends_with("holds."), "{left}");
                catch_up(d);
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Any typing, deleting, Enter and undo, with the page caught up or behind: each key changes the
    /// text by what it says and nothing else, and undoing them all gives the paper back.
    #[gpui_kit::test]
    fn random_typing_keeps_the_rest_of_the_text(cx: &mut TestAppContext) {
        const TEXT: &str = "|One \\textbf{bold} two $W$ here.\n\nAbout 50\\% of {\\small it} is \\emph{new}.\n\n\\begin{itemize}\n\\item ab\n\\item cd\n\\end{itemize}\n\nLast words.";
        const KEYS: [&str; 12] = [
            "a", "é", "中", "%", " ", "back", "back", "back", "delete", "delete", "enter", "undo",
        ];
        // the signs on the page before and after the caret
        let signs = |d: &Doc| {
            let text = with_caret(d);
            let (before, after) = text.split_once('|').unwrap();
            [before, after].map(|tex| {
                let signs = printed(&format!("{tex} "));
                signs.chars().filter(|c| *c != ' ').collect::<String>()
            })
        };
        let dir = std::env::temp_dir().join(format!("rtd-random-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            for seed in 1..=100u64 {
                let mut state = seed;
                let mut rnd = |n: usize| {
                    state = state * 48271 % 0x7fff_ffff;
                    state as usize % n
                };
                write(d, TEXT, cx);
                let base = d.source.clone();
                let mut seen = vec![base.clone()];
                for step in 0..80 {
                    if rnd(3) == 0 {
                        catch_up(d);
                        if rnd(2) == 0 {
                            // a click somewhere
                            let maps = (0..d.blocks.len()).filter_map(|b| d.map_of(b, 1));
                            let stops = maps.flat_map(|m| m.stops.clone()).collect::<Vec<_>>();
                            d.set_caret(stops[rnd(stops.len())].off, cx);
                        }
                    }
                    let key = KEYS[rnd(KEYS.len())];
                    let (was, text) = (signs(d), with_caret(d));
                    let off = d.caret.as_ref().unwrap().off;
                    let word = d.source[..off].trim_end_matches(|c: char| c.is_ascii_alphabetic());
                    let (named, stands) = (word.ends_with('\\'), d.caret_stop().is_some());
                    let said = format!("seed {seed}, step {step}, {key:?} in\n{text}\ngives");
                    match key {
                        "back" | "delete" => d.delete(key == "back", cx),
                        "enter" => d.enter(false, cx),
                        "undo" => d.undo(window, cx),
                        _ => d.type_text(key, false, cx),
                    }
                    if d.source != *seen.last().unwrap() {
                        d.spans_pending = 1;
                    } else if d.caret.is_none() {
                        // (a block with no text to stand in is selected)
                        d.set_caret(off, cx);
                    }
                    let now = signs(d);
                    let said = format!("{said}\n{}", with_caret(d));
                    assert!(crate::document::scan::balanced(&d.source), "{said}");
                    let [before, after] = &was;
                    let whole = [before.as_str(), after].concat();
                    match key {
                        "undo" => assert!(seen.contains(&d.source), "{said}"),
                        "enter" | " " => assert_eq!(now.concat(), whole, "{said}"),
                        "back" | "delete" => {
                            let mut less = was.clone();
                            match key {
                                "back" => drop(less[0].pop()),
                                _ => less[1] = after.chars().skip(1).collect(),
                            }
                            // (no sign goes at a paragraph's edge, or where it is not sure which)
                            let (before, after) = text.split_once('|').unwrap();
                            let sure = match key {
                                "back" => !named && before.ends_with(char::is_alphanumeric),
                                _ => after.starts_with(char::is_alphanumeric),
                            };
                            let kept = !(sure && stands) && now.concat() == whole;
                            assert!(now == less || kept, "{said}");
                        }
                        typed => {
                            assert_eq!(now, [format!("{before}{typed}"), after.clone()], "{said}")
                        }
                    }
                    seen.push(d.source.to_string());
                }
                while !d.source.steps().is_empty() {
                    d.undo(window, cx);
                }
                assert_eq!(d.source, base, "seed {seed}");
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A letter typed right after a command does not join its name, nor is a `[` typed first in an
    /// item or after a line break taken for its option.
    #[gpui_kit::test]
    fn a_letter_after_a_command_stays_apart(cx: &mut TestAppContext) {
        let item = "\\begin{itemize}\n\\item|\n\\item two\n\\end{itemize}";
        let first = "\\begin{itemize}\n\\item |\n\\item two\n\\end{itemize}";
        let broken = "One\\\\\n|two.";
        let cases = [
            // (what goes well today)
            (first, "\\item", "heat"),
            (first, "\\item", "(1) first"),
            (broken, "\\\\", "(1) first"),
            ("In \\LaTeX{}|. It", "\\LaTeX", "s"),
            (item, "\\item", "heat"),
            ("In \\LaTeX|. It", "\\LaTeX", "s"),
            ("{\\small| tiny}", "\\small", "a"),
            (first, "\\item", "[1] first"),
            (broken, "\\\\", "[1] first"),
        ];
        let dir = std::env::temp_dir().join(format!("rtd-apart-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            let mut wrong = vec![];
            for (text, command, typed) in cases {
                write(d, text, cx);
                for c in typed.chars() {
                    d.replace_text_in_range(None, &c.to_string(), window, cx);
                }
                let left = with_caret(d).replace('|', "");
                let after = left.split_once(command).unwrap().1;
                let option = after.trim_start().starts_with('[');
                // (braces may set it apart)
                let signs = |s: &str| s.replace(['{', '}', ' ', '\n'], "");
                let kept = signs(after).starts_with(&signs(typed));
                if after.starts_with(char::is_alphabetic) || option || !kept {
                    wrong.push(left);
                }
            }
            assert!(wrong.is_empty(), "{wrong:#?}");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Nor does what is pasted or added there, nor what is left when the text between goes.
    #[gpui_kit::test]
    fn a_command_stays_apart_from_what_comes_beside_it(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-beside-cmd-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            for (text, put, want) in [
                ("In \\LaTeX|. It", "s", "In \\LaTeX s|. It"),
                ("In \\LaTeX|. It", " too", "In \\LaTeX{} too|. It"),
                ("In \\LaTeX|. It", "\\cite{a}", "In \\LaTeX\\cite{a}|. It"),
                ("One\\\\\n|two", "[1] ", "One\\\\\n{}[1] |two"),
                ("See |it", "\\TeX", "See \\TeX |it"),
                ("See| it", "\\TeX", "See\\TeX{}| it"),
            ] {
                write(d, text, cx);
                d.insert_inline(put, &[], cx);
                assert_eq!(with_caret(d), want, "{put} in {text}");
                d.undo(window, cx);
                assert_eq!(with_caret(d).replace('|', ""), text.replace('|', ""));
            }
            for (text, want) in [
                ("In \\LaTeX-|based", "In \\LaTeX |based"),
                ("In \\LaTeX,| too", "In \\LaTeX{}| too"),
                ("In a,| too", "In a| too"),
            ] {
                write(d, text, cx);
                d.delete(true, cx);
                assert_eq!(with_caret(d), want, "Backspace in {text}");
                write(d, text, cx);
                let off = d.caret.as_ref().unwrap().off;
                d.caret.as_mut().unwrap().anchor = Some(off - 1);
                d.delete_selection(cx);
                assert_eq!(with_caret(d), want, "a selection deleted in {text}");
            }
            // the accent menu, over the sign before the caret
            write(d, "In \\LaTeX-|. It", cx);
            let at = super::utf16_len(&d.source[..d.caret.as_ref().unwrap().off]);
            d.replace_text_in_range(Some(at - 1..at), "é", window, cx);
            assert_eq!(with_caret(d), "In \\LaTeX é|. It");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Undo leaves the caret where the text changed, not inside the command that follows.
    #[gpui_kit::test]
    fn typing_after_undo_stays_out_of_a_command(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-undo-command-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            // (the caret goes back well where no command follows)
            for (text, want) in [
                ("see | it", "see x| it"),
                ("see |\\emph{it}", "see x|\\emph{it}"),
            ] {
                write(d, text, cx);
                d.type_text("%", false, cx);
                d.undo(window, cx);
                d.type_text("x", false, cx);
                assert_eq!(with_caret(d), want);
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Backspace at the start of an item, and Enter in an empty one, keep the items before it on
    /// its line.
    #[gpui_kit::test]
    fn items_on_one_line_keep_their_text(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-one-line-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, _, cx| {
            let mut wrong = vec![];
            // (items on lines of their own do well today)
            for sep in ["\n", " "] {
                for (last, back) in [("|two", true), ("|", true), ("|", false)] {
                    let items = format!("\\item one{sep}\\item mid{sep}\\item {last}");
                    write(
                        d,
                        &format!("\\begin{{itemize}}\n{items}\n\\end{{itemize}}"),
                        cx,
                    );
                    let was = printed(&d.source);
                    match back {
                        true => d.delete(true, cx),
                        false => d.enter(false, cx),
                    }
                    let left = printed(&d.source);
                    let words = |s: &str| s.split_whitespace().collect::<String>();
                    if words(&left) != words(&was) || !crate::document::scan::balanced(&d.source) {
                        wrong.push((items, with_caret(d)));
                    }
                }
            }
            assert!(wrong.is_empty(), "{wrong:#?}");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Backspace at a paragraph's start and Delete at its end make one of the two, a space between
    /// their words; a heading or an equation is not run into the text.
    #[gpui_kit::test]
    fn paragraphs_join_with_a_space(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-join-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            for (text, back, drawn) in [
                ("One ends.\n\n|Two starts.", true, true),
                ("One ends.\n\n|Two starts.", true, false),
                ("One ends.|\n\nTwo starts.", false, true),
            ] {
                write(d, text, cx);
                let was = d.source.clone();
                if !drawn {
                    d.blocks.undrawn();
                }
                d.delete(back, cx);
                let left = with_caret(d);
                assert_eq!(left.replace('|', ""), "One ends. Two starts.", "{text}");
                let (before, after) = left.split_once('|').unwrap();
                let sides = (before.trim_end(), after.trim_start());
                assert_eq!(sides, ("One ends.", "Two starts."), "the caret stays");
                d.undo(window, cx);
                assert_eq!(d.source, was);
            }
            // right after Enter, the new paragraph not drawn yet
            write(d, "One |two.", cx);
            d.enter(false, cx);
            catch_up(d);
            d.blocks.undrawn();
            d.delete(true, cx);
            assert_eq!(with_caret(d).replace('|', ""), "One two.");

            for (text, back, there) in [
                ("\\section{Heat}\n\n|Two.", true, "\\section{Heat|}\n\nTwo."),
                (
                    "One.|\n\n\\section{Heat}",
                    false,
                    "One.\n\n\\section{|Heat}",
                ),
            ] {
                write(d, text, cx);
                d.delete(back, cx);
                assert_eq!(with_caret(d), there);
            }
            // what prints nothing between the two stays
            for between in ["\\newpage", "% To check."] {
                write(d, &format!("One.\n\n{between}\n\n|Two."), cx);
                let was = d.source.clone();
                d.delete(true, cx);
                assert_eq!(d.source, was);
            }
            write(d, "One.\n\n\\[\\frac{a}{b}\\]\n\n|Two.", cx);
            let (was, equation) = (d.source.clone(), d.blocks[1].range.start);
            d.delete(true, cx);
            assert_eq!(d.source, was);
            assert_eq!(d.selected, Some((equation, equation)));
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What empties a line of a paragraph leaves no blank one, which would end the paragraph; what is
    /// typed there next stands apart from the words around.
    #[gpui_kit::test]
    fn a_line_emptied_leaves_its_paragraph_whole(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-emptied-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            for (gone, line) in [
                ("G", "G|"),
                ("G", "\\textbf{G|}"),
                ("Gone.", "\\textbf{Gone.|}"),
            ] {
                write(d, &format!("One.\n{line}\nTwo."), cx);
                let was = d.source.clone();
                if gone.len() > 1 {
                    let c = d.caret.as_mut().unwrap();
                    c.anchor = Some(c.off - gone.len());
                }
                d.delete(true, cx);
                assert_eq!(with_caret(d), "One. |\nTwo.", "{line}");
                d.type_text("x", false, cx);
                assert_eq!(with_caret(d), "One. x|\nTwo.", "{line}");
                d.undo(window, cx);
                d.undo(window, cx);
                assert_eq!(d.source, was);
            }
            write(d, "One.\nGone. Gone.\nGone.\nTwo.|", cx);
            d.open_find(true, window, cx);
            let matches = crate::document::find::find(&d.source, &[body_of(d)], "Gone.", true);
            d.find.as_mut().unwrap().matches = matches;
            d.replace_all(cx);
            let left = &d.source[body_of(d)];
            assert!(!left.contains("\n\n"), "{left:?}");
            assert_eq!(
                printed(left).split_whitespace().collect::<Vec<_>>(),
                ["One.", "Two."]
            );
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A line emptied and written again stands where its line end counts: in a listing, after an
    /// `\end`, and before a bracket.
    #[gpui_kit::test]
    fn a_line_written_again_stays_where_it_was(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-again-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            for (text, left, again) in [
                (
                    "\\begin{lstlisting}\na();\n#\nb();\n\\end{lstlisting}",
                    "\\begin{lstlisting}\na();\n\nb();\n\\end{lstlisting}",
                    "\\begin{lstlisting}\na();\nz|\nb();\n\\end{lstlisting}",
                ),
                (
                    "\\begin{verbatim}\na\n\\end{verbatim}\n#\nTwo words.",
                    "\\begin{verbatim}\na\n\\end{verbatim}\n Two words.",
                    "\\begin{verbatim}\na\n\\end{verbatim}\nz| Two words.",
                ),
                (
                    "One.\\\\\n#\n[x] two.",
                    "One.\\\\{} \n[x] two.",
                    "One.\\\\{} z|\n[x] two.",
                ),
                (
                    "One.\\\\ % a\n#\n[x] two.",
                    "One.\\\\ % a\n{} [x] two.",
                    "One.\\\\ % a\n{}z| [x] two.",
                ),
            ] {
                // its last letter, a selection, and Replace All with nothing
                for gone in ["G", "Gone", ""] {
                    // (this page maps no letter of a listing)
                    if gone == "G" && text.contains("{lstlisting}") {
                        continue;
                    }
                    let line = if gone.is_empty() { "Gone" } else { gone };
                    write(d, &text.replace('#', &format!("{line}|")), cx);
                    if gone.is_empty() {
                        d.open_find(true, window, cx);
                        let all = [body_of(d)];
                        let matches = crate::document::find::find(&d.source, &all, line, true);
                        d.find.as_mut().unwrap().matches = matches;
                        d.replace_all(cx);
                        assert_eq!(&d.source[body_of(d)], left, "{text}");
                        continue;
                    }
                    if gone.len() > 1 {
                        let c = d.caret.as_mut().unwrap();
                        c.anchor = Some(c.off - gone.len());
                    }
                    d.delete(true, cx);
                    assert_eq!(&d.source[body_of(d)], left, "{text}");
                    d.type_text("z", false, cx);
                    assert_eq!(with_caret(d), again, "{text}");
                }
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The menu of accents (a key held down) gives the letter it replaces in UTF-16 units of the
    /// whole text: no other letter changes, whatever is written before it.
    #[gpui_kit::test]
    fn an_accent_replaces_the_letter_before_it(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-accent-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            write(d, "Über 中文 😀 cafe| ends.", cx);
            let was = d.source.clone();
            let caret = d.selected_text_range(false, window, cx).unwrap().range;
            let letter = caret.start - 1..caret.start;
            let asked = d.text_for_range(letter.clone(), &mut None, window, cx);
            assert_eq!(asked.as_deref(), Some("e"));
            d.replace_text_in_range(Some(letter), "é", window, cx);
            assert_eq!(with_caret(d), "Über 中文 😀 café| ends.");
            d.undo(window, cx);
            assert_eq!(d.source, was);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A formula begun with `$` right beside another never makes `$$`, which opens an equation.
    #[gpui_kit::test]
    fn a_formula_beside_a_formula_stays_apart(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-dollars-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            for (text, want) in [
                ("Let | be.", "Let $x$| be."),
                ("Let $W$| be.", "Let $W$ $x$| be."),
                ("Let |$W$ be.", "Let $x$| $W$ be."),
            ] {
                for typed in ["x", ""] {
                    write(d, text, cx);
                    d.replace_text_in_range(None, "$", window, cx);
                    // (then in the box of the formula, closed by the next `$`)
                    let keys = format!("{typed}$");
                    d.input
                        .update(cx, |s, cx| s.replace_text_in_range(None, &keys, window, cx));
                    d.on_input(window, cx);
                    let want = if typed.is_empty() { text } else { want };
                    assert_eq!(with_caret(d), want, "{typed:?} typed");
                }
            }
            write(d, "Let $|W$ be.", cx);
            d.replace_text_in_range(None, "$", window, cx);
            assert_eq!(with_caret(d), "Let $|W$ be.");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A number typed after a click in an empty cell goes into that cell; Backspace and Delete there
    /// take nothing of its neighbours.
    #[gpui_kit::test]
    fn a_click_in_an_empty_cell_types_there(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-empty-cell-{}", std::process::id()));
        let table = "\\begin{tabular}{ccc}\n1 & & 3 \\\\\n4 & 5 &\n\\end{tabular}";
        let (doc, cx) = doc_of(&dir, table, cx);
        doc.update_in(cx, |d, window, cx| {
            // the columns at 72, 97 and 122pt
            let lines = [("1         3", 100.0), ("4    5", 112.0)];
            for (x, y, want) in [
                (99.5, 98.0, [["1", "7", "3"], ["4", "5", ""]]),
                (124.5, 110.0, [["1", "", "3"], ["4", "5", "7"]]),
            ] {
                typeset(d, &[(table, &lines)]);
                let was = d.source.clone();
                click(x, y, d, window, cx);
                d.delete(true, cx);
                d.delete(false, cx);
                assert_eq!(d.source, was);
                d.type_text("7", false, cx);
                let t = crate::document::table::find(&d.source, body_of(d)).unwrap();
                let text = |c: &Range<usize>| d.source[c.clone()].to_string();
                let cells = t.rows.iter().map(|r| r.cells.iter().map(text).collect());
                let cells: Vec<Vec<String>> = cells.collect();
                assert_eq!(cells, want);
                d.undo(window, cx);
                assert_eq!(d.source, was);
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Typing after a click on the text of a file read in by `\input`, or between its lines, writes
    /// nothing into this one; under all the text it is a new paragraph.
    #[gpui_kit::test]
    fn text_of_another_file_takes_no_typing(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-not-here-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "Mine.\n\n\\input{chapter}", cx);
        doc.update_in(cx, |d, window, cx| {
            let chapter = [("Chapter words", 112.0), ("go on here", 126.0)];
            let blocks: [(&str, &[(&str, f64)]); 2] = [
                ("Mine.", &[("Mine.", 100.0)]),
                ("\\input{chapter}", &chapter),
            ];
            typeset(d, &blocks);
            let was = d.source.clone();
            // at the top of its first line (nearest to the text here), and between the two
            for y in [105.5, 116.5] {
                click(80.0, y, d, window, cx);
                d.replace_text_in_range(None, "x", window, cx);
                assert_eq!(d.source, was, "at {y}pt");
                d.delete(true, cx);
                assert_eq!(d.source, was, "at {y}pt");
            }
            click(80.0, 300.0, d, window, cx);
            d.replace_text_in_range(None, "x", window, cx);
            assert_eq!(with_caret(d), "Mine.\n\n\\input{chapter}\n\nx|");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TeX prints one space for several, and none before any text: each of them typed is a tie.
    #[gpui_kit::test]
    fn spaces_in_a_row_are_ties(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-ties-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, _, cx| {
            for (text, want, drawn) in [
                ("a|", "a ~~|", false),
                ("a|", "a ~~|", true),
                ("|a", "~~~|a", false),
            ] {
                write(d, text, cx);
                for _ in 0..3 {
                    d.type_text(" ", false, cx);
                }
                assert_eq!(with_caret(d), want);
                if drawn {
                    catch_up(d);
                }
                for _ in 0..3 {
                    d.delete(true, cx);
                }
                assert_eq!(with_caret(d), text, "three Backspaces");
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Backspace takes the sign before the caret also where the page has little else to go by.
    #[gpui_kit::test]
    #[ignore = "bug A30: Backspace does nothing after a list's only letter or a leading tie"]
    fn backspace_takes_a_lone_sign(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-lone-sign-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, _, cx| {
            let list = |item| format!("\\begin{{itemize}}\n\\item {item}\n\\end{{itemize}}");
            let cases = [
                // (what goes well today)
                (list("ab|"), list("a|")),
                (list("d|"), list("|")),
                ("~|ab".into(), "|ab".into()),
            ];
            let left = cases.clone().map(|(text, _)| {
                write(d, &text, cx);
                d.delete(true, cx);
                with_caret(d)
            });
            assert_eq!(left, cases.map(|c| c.1));
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A colour picked at the caret is that of the words typed next, and of no others.
    #[gpui_kit::test]
    fn a_colour_at_the_caret_takes_the_next_words(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-next-words-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            write(d, "some | words", cx);
            d.format(FormatOp::Color("red".into()), window, cx);
            d.type_text("a", false, cx);
            d.type_text("b", false, cx);
            let want = "some \\textcolor{red}{ab|} words";
            assert_eq!(with_caret(d), want);
            assert!(d.source.contains("\\usepackage{xcolor}"));
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Typing goes on right after a new reference, also when its label went into the text before.
    #[gpui_kit::test]
    fn typing_goes_on_after_a_reference(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-go-on-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, _, cx| {
            let figure = "\\begin{figure}\n\\caption{Rod}\n\\end{figure}";
            let sentence = "See it| here.";
            for parts in [[figure, sentence], [sentence, figure]] {
                let text = parts.join("\n\n");
                write(d, &text, cx);
                d.type_text(" ", false, cx);
                let found_in = d.source.clone();
                let caption = found_in.find("\n\\end{figure}").unwrap();
                let label = (found_in.as_str(), caption, "\\label{fig:rod}");
                d.insert_labelled(label, "Figure~\\ref{fig:rod}", cx);
                for c in " and".chars() {
                    d.type_text(&c.to_string(), false, cx);
                }
                d.insert_reference("\\cite{crank}", cx);
                d.type_text("!", false, cx);
                let want = text
                    .replace("{Rod}", "{Rod}\\label{fig:rod}")
                    .replace("it|", "it Figure~\\ref{fig:rod} and\\cite{crank}!|");
                assert_eq!(with_caret(d), want);
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The caret at the very end of the text, where a paper is mostly written, is kept in view.
    #[gpui_kit::test]
    fn the_view_follows_the_caret_at_the_end_of_the_text(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-view-end-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "One.\n\nLast.", cx);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        doc.update(cx, |d, cx| {
            let far = 3000.0;
            typeset(
                d,
                &[("One.", &[("One.", 100.0)]), ("Last.", &[("Last.", far)])],
            );
            d.set_caret(body_of(d).end, cx);
            let top = -f32::from(d.scroll.offset().y);
            let height = f32::from(d.scroll.bounds().size.height);
            let line = d.page_y(1) + page_px(far * PT, d.zoom);
            assert!(height > 0.0 && top > 0.0);
            assert!(
                top < line && line < top + height,
                "{line} in {height} from {top}"
            );
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Add Below with nothing selected and no caret adds where one is reading.
    #[gpui_kit::test]
    fn add_below_with_no_caret_adds_in_view(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-add-in-view-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "One.\n\nTwo.\n\nThree.", cx);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        doc.update_in(cx, |d, window, cx| {
            let lines = [[("One.", 100.0)], [("Two.", 300.0)], [("Three.", 500.0)]];
            typeset(d, &lines.each_ref().map(|l| (l[0].0, &l[..])));
            // the page with the gap after the first paragraph in the middle of the view
            let middle = d.scroll.bounds().center();
            let at = |pt: f64| px(page_px(pt * PT, d.zoom));
            let origin = point(middle.x - at(100.0), middle.y - at(200.0));
            let size = gpui_kit::size(at(612.0), at(792.0));
            d.page_bounds.set(vec![(1, Bounds { origin, size })]);
            d.add_block(window, cx);
            d.type_text("New.", false, cx);
            assert_eq!(with_caret(d), "One.\n\nNew.|\n\nTwo.\n\nThree.");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// How often the caret turns on or off over ten blinks.
    fn flips(doc: &Entity<Doc>, cx: &mut VisualTestContext) -> usize {
        let mut on = cx.read(|cx| doc.read(cx).caret_on);
        let mut n = 0;
        for _ in 0..10 {
            cx.executor().advance_clock(Duration::from_millis(500));
            cx.run_until_parked();
            let now = cx.read(|cx| doc.read(cx).caret_on);
            n += usize::from(now != on);
            on = now;
        }
        n
    }

    /// Blink until the caret is off, so the next step stops the blinking mid-blink.
    fn blink_off(doc: &Entity<Doc>, cx: &mut VisualTestContext) {
        for _ in 0..2 {
            if !cx.read(|cx| doc.read(cx).caret_on) {
                return;
            }
            cx.executor().advance_clock(Duration::from_millis(500));
            cx.run_until_parked();
        }
        assert!(!cx.read(|cx| doc.read(cx).caret_on), "the caret blinks off");
    }

    #[gpui_kit::test]
    fn the_caret_blinks_only_on_focused_pages_in_the_active_window(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-blink-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "Words", cx);
        cx.update(|window, _| window.activate_window());
        doc.update(cx, |d, cx| d.set_caret(d.source.find("Words").unwrap(), cx));
        cx.run_until_parked();
        assert_eq!(flips(&doc, cx), 0, "unfocused pages: no blinking");
        doc.update_in(cx, |d, window, cx| d.focus.focus(window, cx));
        assert!(flips(&doc, cx) >= 9, "focused pages blink");
        blink_off(&doc, cx);
        cx.deactivate_window();
        assert!(
            flips(&doc, cx) <= 1,
            "window in the background: no blinking"
        );
        assert!(
            cx.read(|cx| doc.read(cx).caret_on),
            "stopped in the background: caret shown"
        );
        cx.update(|window, _| window.activate_window());
        assert!(flips(&doc, cx) >= 9, "blinking again in the active window");
        blink_off(&doc, cx);
        cx.update(|window, cx| window.blur(cx));
        assert!(flips(&doc, cx) <= 1, "focus elsewhere: no blinking");
        assert!(
            cx.read(|cx| doc.read(cx).caret_on),
            "stopped on blur: caret shown"
        );
        doc.update_in(cx, |d, window, cx| d.focus.focus(window, cx));
        assert!(flips(&doc, cx) >= 9, "blinking again on focus");
        // Source mode: the caret on the pages is the code editor's, and blinks with its focus
        doc.update_in(cx, |d, window, cx| d.set_source_mode(true, window, cx));
        assert!(flips(&doc, cx) >= 9, "Source mode: blinking");
        cx.update(|window, cx| window.blur(cx));
        assert_eq!(
            flips(&doc, cx),
            0,
            "Source mode, focus elsewhere: no blinking"
        );
        doc.update_in(cx, |d, window, cx| {
            d.code.focus_handle(cx).focus(window, cx)
        });
        assert!(flips(&doc, cx) >= 9, "Source mode: blinking again on focus");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrap_overlay_never_overflows_right_margin() {
        use super::wrap_overlay;
        // Fixed-width 10px per char for deterministic assertions.
        let measure = |s: &str| s.chars().count() as f32 * 10.0;
        let full = "Still takes time to update the page layout and never overflows the right edge";
        let (lines, caret_line, caret_x) =
            wrap_overlay(full, full.len(), 180.0, 60.0, 260.0, measure);
        assert!(
            lines.len() >= 4,
            "long overlay text should wrap into multiple lines"
        );
        assert_eq!(lines[0].x, 180.0);
        for line in &lines[1..] {
            assert_eq!(line.x, 60.0);
        }
        let mut rebuilt = String::new();
        for line in &lines {
            let slice = &full[line.range.clone()];
            assert!(
                line.x + measure(slice.trim_end()) <= 260.0 + 0.01,
                "wrapped line {slice:?} overflowed right margin"
            );
            rebuilt.push_str(slice);
        }
        assert_eq!(rebuilt, full);
        assert_eq!(caret_line, lines.len() - 1);
        assert!(caret_x <= 260.0 + 0.01);

        // Starting near the right edge pushes the first whole word cleanly onto line 1.
        let word = "paragraph";
        let (lines, caret_line, caret_x) =
            wrap_overlay(word, word.len(), 230.0, 60.0, 260.0, measure);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].range.is_empty());
        assert_eq!(&word[lines[1].range.clone()], "paragraph");
        assert_eq!(caret_line, 1);
        assert_eq!(caret_x, 150.0);

        // Unspaced long token breaks by character and still never overflows.
        let long_word = "a".repeat(35);
        let (lines, _, caret_x) =
            wrap_overlay(&long_word, long_word.len(), 60.0, 60.0, 260.0, measure);
        assert_eq!(lines.len(), 2);
        assert!(
            lines
                .iter()
                .all(|l| l.x + measure(&long_word[l.range.clone()]) <= 260.0)
        );
        assert!(caret_x <= 260.0);

        // CJK text wraps cleanly at character boundaries.
        let cjk = "中文排版自动换行测试文本";
        let (lines, _, caret_x) = wrap_overlay(cjk, cjk.len(), 180.0, 60.0, 220.0, measure);
        assert!(lines.len() >= 2);
        assert!(
            lines
                .iter()
                .all(|l| l.x + measure(&cjk[l.range.clone()]) <= 220.0)
        );
        assert!(caret_x <= 220.0);

        // A word that just fits stays when a space is typed after it, the caret at the margin;
        // what comes after the space goes on the next line.
        let lines_of = |full: &str| {
            let (lines, line, x) = wrap_overlay(full, full.len(), 180.0, 60.0, 260.0, measure);
            let text: Vec<_> = lines
                .iter()
                .map(|l| full[l.range.clone()].to_string())
                .collect();
            (text, line, x)
        };
        assert_eq!(lines_of("it fits"), (vec!["it fits".into()], 0, 250.0));
        assert_eq!(
            lines_of("it fit up"),
            (vec!["it fit ".into(), "up".into()], 1, 80.0)
        );
        assert_eq!(lines_of("now fits "), (vec!["now fits ".into()], 0, 260.0));
        assert_eq!(
            lines_of("now fits x"),
            (vec!["now fits ".into(), "x".into()], 1, 70.0)
        );
    }
}
