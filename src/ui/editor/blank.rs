// Adding a block on the pages: the + beside the block under the pointer (or the line between two)
// and the empty block it opens, typed into where it goes. The empty block is not in the source: it
// belongs to the caret, and its first letter writes it. The page makes room for it by drawing what is
// under it lower down, until rtex has typeset it there.
use super::insert_menu::{ABSTRACT, Item, KEYWORDS, TEXT};
use super::*;
use beui::motion::{Ease, Transition, animated_from};
use document::classes::Class;
use document::front::{self, Opening, Part, There};
use document::{caret, insert::Place};

/// TeX collapses empty paragraphs. A strut gives one a real line, even at the top of a page.
/// After the no-indent setting's two line breaks, stay in that paragraph instead.
const EMPTY_LINE: &str = "\\noindent\\strut\n\n";
const SOFT_LINE: &str = "\\strut\\\\\n";

/// An empty block at the caret, not in the source yet.
#[derive(Clone)]
pub(super) struct Blank {
    pub(super) place: Place,
    pub(super) item: &'static Item,
    /// It goes over the block after it, not under the one before.
    pub(super) above: bool,
    /// It is the paper's abstract or its keywords, whose place is their own.
    pub(super) front: Option<Opening>,
}

impl Blank {
    /// Its source around the text.
    fn around(&self) -> (&'static str, &'static str) {
        let front = self.front.as_ref().map(|f| f.around);
        front.unwrap_or(self.item.around())
    }

    /// Where the text typed in it goes, with the markup around it.
    pub(super) fn filled(&self) -> Place {
        let (open, close) = self.around();
        Place {
            range: self.place.range.clone(),
            before: format!("{}{open}", self.place.before),
            after: format!("{close}{}", self.place.after),
        }
    }
}

/// What to do once the blocks are where the source has them.
pub(super) type Held = Box<dyn FnOnce(&mut Doc, &mut Window, &mut Context<Doc>)>;

/// The room made on a page for a new block (sp).
#[derive(Clone)]
pub(super) struct Room {
    pub(super) page: u32,
    /// Where the page is cut, and how far down what is under the cut goes.
    pub(super) cut: f64,
    pub(super) gap: f64,
    /// The column that moves.
    pub(super) cover: (f64, f64),
    /// Where its text starts and ends, its baseline, size and font.
    pub(super) x: f64,
    pub(super) right: f64,
    pub(super) base: f64,
    pub(super) size: f64,
    pub(super) font: Option<engine::FontDesc>,
    /// A list item's bullet or number.
    pub(super) mark: &'static str,
    /// The source revision that has its first letter, and whether a typeset update with it came.
    pub(super) need: u64,
    pub(super) seen: bool,
    /// The page as it was, for a list, a quote or a heading: rtex's quick answer has them in the
    /// wrong place until LaTeX has run, so the page waits for that. So does one drawn from the
    /// PDF, where nothing can be moved.
    pub(super) was: Option<Arc<RenderImage>>,
}

/// Where the pointer shows the + (sp).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Hover {
    pub(super) page: u32,
    pub(super) spot: Spot,
    /// The middle of the block's first line on the page, or of the line between two blocks.
    y: f64,
    /// Between two blocks.
    between: bool,
    /// The block's bottom on the page: the + of one that began out of view stays in view.
    bottom: f64,
    /// Where the line for a new block under it is, and over it, unless on another page.
    lines: [Option<f64>; 2],
    /// The pointer is on the +.
    on: bool,
    /// The text of the column it is in, from and to, and whether there is another to its left.
    text: (f64, f64),
    second: bool,
}

/// How big the + is, and how far from it the pointer still keeps it, in px.
const PLUS: f32 = 24.0;
const NEAR: f32 = 8.0;
/// How far left of the text the + is: past the grip of a selected block.
const PLUS_LEFT: f32 = 52.0;
/// The desk beside a page, for the + of a page whose margin is too narrow for it.
const DESK: f32 = navigation::COLUMN_PAD / 2.0;
/// How far under the last block, and over the first, its line shows, in sp.
const END_BAND: f64 = 24.0 * 65536.0;
/// How far into the text beside it the space between two blocks reaches, in px.
const REACH: f32 = 4.0;
/// How high a line is with the space over it, and its baseline under its top, in its font's size.
const LINE: f64 = 1.25;
const BASE: f64 = 1.0;

/// The column of `rows` that a line with box `of` is in: from where to where it has the page to
/// itself, and where its text starts and ends. A page has columns where lines stand side by side.
pub(super) fn column(rows: &[(usize, [f64; 4])], of: [f64; 4]) -> ((f64, f64), (f64, f64)) {
    let beside = |a: &[f64; 4], b: &[f64; 4]| a[2] <= b[0] && a[1] < b[3] && b[1] < a[3];
    let (mut from, mut to) = (0.0, f64::INFINITY);
    for (_, a) in rows {
        for (_, b) in rows.iter().filter(|(_, b)| beside(a, b)) {
            let middle = (a[2] + b[0]) / 2.0;
            if b[0] <= of[0] {
                from = f64::max(from, middle);
            } else if a[2] >= of[2] {
                to = f64::min(to, middle);
            }
        }
    }
    let inside = rows.iter().filter(|(_, r)| r[0] >= from && r[2] <= to);
    let text = inside.fold((of[0], of[2]), |(l, r), (_, b)| (l.min(b[0]), r.max(b[2])));
    ((from, to), text)
}

/// The line for a new block with the pointer at `y`, among blocks `(index, top, bottom)`: between
/// two, reaching `reach` into them, or just under the last one. Where it is drawn, and where the block
/// goes. (All in sp.)
pub(super) fn gap_in(mut spans: Vec<(usize, f64, f64)>, y: f64, reach: f64) -> Option<(f64, Spot)> {
    spans.sort_by(|a, b| a.1.total_cmp(&b.1));
    // (a line of text stays mostly text, however small)
    let into = |(_, top, bottom): (usize, f64, f64)| reach.min(0.3 * (bottom - top));
    for w in spans.windows(2) {
        let (a, b) = (w[0], w[1]);
        if y > a.2.min(b.1) - into(a) && y < b.1.max(a.2) + into(b) {
            return Some(((a.2 + b.1) / 2.0, Spot::Below(a.0)));
        }
    }
    let last = *spans.last()?;
    (y > last.2 - into(last) && y < last.2 + END_BAND)
        .then_some((last.2 + 6.0 * 65536.0, Spot::Below(last.0)))
}

impl Doc {
    /// The caret is in an empty block that is not in the source.
    pub fn in_blank(&self) -> bool {
        self.caret.as_ref().is_some_and(|c| c.blank.is_some())
    }

    /// That is the paper's abstract, or its keywords.
    pub(super) fn in_front(&self) -> bool {
        let blank = self.caret.as_ref().and_then(|c| c.blank.as_ref());
        blank.is_some_and(|b| b.front.is_some())
    }

    /// Where a new block at `spot` goes in the source, and whether that is over a block.
    pub(super) fn place(&self, spot: Spot) -> Option<(Place, bool)> {
        let (ix, above) = match spot {
            Spot::Above(ix) => (ix, true),
            Spot::Below(ix) => (ix, false),
            // after the last block above it
            Spot::Gap(page, y) => {
                let over = |b: &document::Block| {
                    let last = b.rows.last();
                    last.is_some_and(|r| r.page < page || (r.page == page && r.bbox[3] <= y))
                };
                match self.blocks.iter().rposition(over) {
                    Some(ix) => (ix, false),
                    None if self.blocks.is_empty() => {
                        return Some((Place::first(&self.source), false));
                    }
                    None => (0, true),
                }
            }
        };
        let r = &self.blocks.get(ix)?.range;
        let at = if above { r.start } else { r.end };
        Some((Place::at(&self.source, at, above), above))
    }

    pub(super) fn middle_of_view(&self) -> Option<Spot> {
        let middle = self.scroll.bounds().center();
        let pages = self.page_bounds.take();
        self.page_bounds.set(pages.clone());
        let (page, _) = pages.into_iter().find(|p| p.1.contains(&middle))?;
        let (_, y, _) = self.hit(page, middle)?;
        Some(Spot::Gap(page, y))
    }

    /// The end of the document, when `y` on `page` is under all of its text.
    pub(super) fn spot_under(&self, page: u32, y: f64) -> Option<Spot> {
        if self.blocks.is_empty() {
            return Some(Spot::Gap(page, y));
        }
        let rows = self.blocks.iter().flat_map(|b| &b.rows);
        let last = rows
            .map(|r| (r.page, r.bbox[3]))
            .fold((0, 0.0), |a, b| if b > a { b } else { a });
        // (the text of a file read in by \input is in no block; the page's number may be left)
        let near = 4.0 * SP_PER_BP;
        let (&end, dl) = self.preview.pages.last_key_value()?;
        let over = |l: &&engine::Line| l.y + l.d > y - near;
        let mut lines = dl.lines.iter().filter(over);
        let number = lines.next().is_none_or(|l| y < l.y - l.h - near) && lines.next().is_none();
        let free = page == end && number && (page, y) > last;
        free.then(|| Spot::Below(self.blocks.len() - 1))
    }

    /// The caret in an empty paragraph at `spot`, then `then`: at once, or when rtex has told where
    /// the blocks are after the last edit (offsets from before it could be inside a word).
    pub(super) fn at_spot(
        &mut self,
        spot: Spot,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.leave(window, cx);
        if self.spans_pending > 0 {
            if self.rtex.is_none() {
                self.status =
                    "The pages are out of date: Recompile (⌘⇧R), then add the block".into();
                return cx.notify();
            }
            // by its start: the blocks may be counted anew
            let start = |ix: usize| self.blocks.get(ix).map(|b| b.range.start);
            let at = match spot {
                Spot::Above(ix) | Spot::Below(ix) => start(ix),
                Spot::Gap(..) => None,
            };
            self.held = Some(Box::new(move |d, window, cx| {
                let ix = at.and_then(|at| d.block_at(at));
                let spot = match (spot, ix) {
                    (Spot::Above(_), Some(ix)) => Spot::Above(ix),
                    (Spot::Below(_), Some(ix)) => Spot::Below(ix),
                    (Spot::Gap(..), _) => spot,
                    _ => return,
                };
                d.at_spot(spot, window, cx, then);
            }));
            return;
        }
        let Some((place, above)) = self.place(spot) else {
            return;
        };
        self.enter_blank(place, above, cx);
        self.focus.focus(window, cx);
        then(self, window, cx);
    }

    /// The caret in an empty paragraph at `place`, not in the source yet.
    pub(super) fn enter_blank(&mut self, place: Place, above: bool, cx: &mut Context<Self>) {
        let at = if above {
            place.range.end
        } else {
            place.range.start
        };
        (self.hover, self.room) = (None, None);
        self.burst.end();
        self.set_caret(at, cx);
        if let Some(c) = self.caret.as_mut() {
            c.blank = Some(Blank {
                place,
                item: &TEXT,
                above,
                front: None,
            });
        }
        // now that the caret is where it is drawn
        self.scroll_to(at, true, cx);
    }

    /// The caret in the abstract or the keywords of this file, or in an empty one where `class` wants
    /// it, once the pages have the blocks.
    pub fn go_front(
        &mut self,
        part: Part,
        class: &'static Class,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_source_mode(false, window, cx);
        self.leave(window, cx);
        let opening = match front::find(&self.source, part) {
            Some(There::Text(at)) => return self.visit_offset(at, window, cx),
            Some(There::Empty(opening)) => Ok(opening),
            None => front::opening(&self.source, part, class),
        };
        let unread = self.blocks.is_empty() && !Place::none_yet(&self.source);
        if self.spans_pending > 0 || unread {
            // (not once the writer has gone on elsewhere)
            let now = |d: &Self| {
                let caret = d.caret.as_ref().map(|c| c.off);
                (caret, d.selected, d.source_mode, d.edited_at)
            };
            let then = now(self);
            self.held = Some(Box::new(move |d, window, cx| {
                if now(d) == then {
                    d.go_front(part, class, window, cx)
                }
            }));
            return;
        }
        match opening {
            Ok(opening) => {
                let item = match part {
                    Part::Abstract => &ABSTRACT,
                    Part::Keywords => &KEYWORDS,
                };
                self.enter_front(item, opening, cx);
                self.focus.focus(window, cx);
            }
            Err(why) => {
                self.status = why;
                cx.notify();
            }
        }
    }

    /// Nothing is done when the pages have the blocks.
    pub fn wait_no_more(&mut self) {
        self.held = None;
    }

    /// The caret in the paper's abstract, or its keywords, which `opening` is the place of: nothing
    /// is written before the first letter.
    pub(super) fn enter_front(
        &mut self,
        item: &'static Item,
        opening: Opening,
        cx: &mut Context<Self>,
    ) {
        self.enter_blank(opening.place.clone(), false, cx);
        let at = opening.place.range.start;
        if let Some(b) = self.caret.as_mut().and_then(|c| c.blank.as_mut()) {
            (b.item, b.front) = (item, Some(opening));
        }
        self.scroll_to(at, true, cx);
    }

    /// A document with no text yet, of which LaTeX makes no page: an empty one, the caret on it.
    pub(super) fn empty_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.preview.pages.is_empty();
        // (as big as the pages were, when there were any)
        let last = self.preview.pages.pop_first().map(|(_, dl)| dl);
        let sheet = engine::DisplayList {
            page_width: last.as_ref().and_then(|dl| dl.page_width),
            page_height: last.as_ref().and_then(|dl| dl.page_height),
            ..Default::default()
        };
        self.preview = Default::default();
        self.preview.pages.insert(1, Arc::new(sheet));
        self.preview.pages_total = 1;
        if first
            && !self.drop_saved(window, cx)
            && AppSettings::get(cx).default_zoom == Zoom::FitWidth
        {
            self.fit_width(window, cx);
        }
        self.bump([1].into());
        self.blocks.forget();
        self.status.clear();
        (self.compiling, self.full_since) = (false, None);
        (self.typeset_failed, self.typeset_notice) = (false, None);
        if self.active.is_none() && !self.source_mode && !self.in_blank() {
            self.enter_blank(Place::first(&self.source), false, cx);
        }
    }

    /// The empty block at the caret, taken from it: what comes next is written in its place.
    pub(super) fn take_blank(&mut self) -> Option<Blank> {
        self.caret.as_mut()?.blank.take()
    }

    /// The empty block at the caret written into the source, for what comes next to go in it, in the
    /// undo step made here. False when the caret is in none.
    pub(super) fn fill_blank(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.in_blank() {
            return false;
        }
        self.checkpoint();
        self.write_blank(cx);
        true
    }

    fn write_blank(&mut self, cx: &mut Context<Self>) {
        let Some(blank) = self.take_blank() else {
            return;
        };
        let place = blank.filled();
        self.burst.end();
        self.replace(
            place.range.clone(),
            &format!("{}{}", place.before, place.after),
            cx,
        );
        if let Some(c) = self.caret.as_mut() {
            c.off = place.range.start + place.before.len();
            c.goal_x = None;
        }
        if let Some(option) = blank.front.and_then(|f| f.option)
            && let Some((range, text)) = document::front::with_option(&self.source, option)
        {
            self.replace(range, &text, cx);
        }
    }

    /// `text` in the empty block at the caret with Track Changes on: one undo step with the block,
    /// and when it is refused, nothing at all. False when they are off or the caret is in none.
    pub(super) fn track_blank(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(c) = self.caret.as_ref().filter(|c| c.blank.is_some()) else {
            return false;
        };
        if self.tracking.is_none() {
            return false;
        }
        let mut caret = Caret::at(c.off);
        caret.blank.clone_from(&c.blank);
        let dirty = self.dirty;
        // (its own step, from the empty block, is none)
        let tracked = self.one_step_or_none(cx, |d, cx| {
            d.write_blank(cx);
            d.track_prose(Some(text), false, cx) != authoring::TrackOutcome::Blocked
        });
        if !tracked {
            (self.caret, self.dirty) = (Some(caret), dirty);
        }
        true
    }

    /// The empty block at the caret gone, the caret at the text beside it.
    pub(super) fn drop_blank(&mut self, cx: &mut Context<Self>) {
        // (in a document with no text there is no other place)
        if self.blocks.is_empty() && !self.preview.pages.is_empty() {
            return;
        }
        if self.take_blank().is_some() {
            self.restart_blink(cx);
            cx.notify();
        }
    }

    /// The empty block at the caret a paragraph again; false when it is one.
    pub(super) fn plain_blank(&mut self, cx: &mut Context<Self>) -> bool {
        let blank = self.caret.as_mut().and_then(|c| c.blank.as_mut());
        let Some(b) = blank.filter(|b| !b.item.is(&TEXT) && b.front.is_none()) else {
            return false;
        };
        b.item = &TEXT;
        cx.notify();
        true
    }

    /// Enter in a plain placeholder or on the empty line left by Enter. Leave the caret in
    /// the source (not a new placeholder), so Undo acts on this edit immediately.
    pub(super) fn add_empty_line(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(c) = self.caret.as_ref() else {
            return false;
        };
        let off = c.off;
        let edit = if let Some(blank) = &c.blank {
            if blank.front.is_some() || !blank.item.is(&TEXT) {
                return false;
            }
            blank.place.edit(EMPTY_LINE)
        } else {
            if Place::empty(&self.source, off).is_none() {
                return false;
            }
            let text = if self.source[..off].ends_with("\\\\\n") {
                SOFT_LINE
            } else {
                EMPTY_LINE
            };
            caret::Edit::marked(off..off, text)
        };
        self.room = None;
        self.apply(edit, cx);
        true
    }

    /// Backspace takes only a whole spacer immediately before the caret. In particular,
    /// never extend a deletion across the paragraph break into the preceding text.
    pub(super) fn remove_empty_line(&mut self, off: usize, cx: &mut Context<Self>) -> bool {
        let head = &self.source[..off];
        let Some(before) = head
            .strip_suffix(EMPTY_LINE)
            .or_else(|| head.strip_suffix(SOFT_LINE))
        else {
            return false;
        };
        let line = before.trim_end_matches([' ', '\t']);
        if !(line.is_empty() || line.ends_with('\n'))
            || caret::in_table(&self.source, off)
            || caret::item_at(&self.source, off).is_some()
        {
            return false;
        }
        self.room = None;
        self.apply(caret::Edit::marked(before.len()..off, ""), cx);
        true
    }

    /// Backspace in an empty block: a paragraph again, then gone. False when the caret is in none.
    pub(super) fn clear_blank(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.in_blank() {
            return false;
        }
        if !self.plain_blank(cx) {
            self.drop_blank(cx);
        }
        true
    }

    /// The font and size of text like that of an empty block of `item`: the nearest heading's of its
    /// level, else the nearest paragraph's, as much bigger as LaTeX would have it.
    fn blank_font(&self, item: &Item, at: usize) -> (Option<engine::FontDesc>, f64) {
        let nearest = |like: &dyn Fn(&str) -> bool| {
            let fits = |b: &&document::Block| {
                !b.rows.is_empty() && self.source.get(b.range.clone()).is_some_and(like)
            };
            let before = self.blocks.iter().rev().filter(|b| b.range.end <= at);
            let after = self.blocks.iter().filter(|b| b.range.start >= at);
            let b = before.chain(after).find(fits)?;
            glyphmap::main_font(&b.rows.iter().map(|r| &r.row).collect::<Vec<_>>())
        };
        let size = |f: &Option<engine::FontDesc>| f.as_ref().and_then(|f| f.size);
        let (open, _) = item.around();
        if open.starts_with("\\section") || open.starts_with("\\subsection") {
            let font = nearest(&|t| t.starts_with(open.trim_end_matches('{')));
            if let Some(size) = size(&font) {
                return (font, size);
            }
        }
        // (LaTeX's own, where there is no text yet)
        let font = nearest(&caret::is_prose).or_else(|| {
            Some(engine::FontDesc {
                name: Some("lmr10".into()),
                ..Default::default()
            })
        });
        let size = size(&font).unwrap_or(10.0 * 65536.0) * item.scale();
        // the first heading of a paper in LaTeX's own font: that font's bold
        let own = |f: &engine::FontDesc| {
            let name = f.name.as_deref().unwrap_or_default();
            name.contains("lmr") || name.contains("cmr")
        };
        let font = font.map(|f| match item.scale() > 1.0 && own(&f) {
            true => engine::FontDesc {
                name: Some("lmbx12".into()),
                ..Default::default()
            },
            false => f,
        });
        (font, size)
    }

    /// The room for the empty block at the caret, by the lines around its place.
    pub(super) fn blank_room(&self) -> Option<Room> {
        let c = self.caret.as_ref()?;
        let (head, tail) = self.source.split_at_checked(c.off)?;
        let (item, above_block, front, at) = if let Some(b) = &c.blank {
            let shown = b.front.as_ref().map(|f| f.shown..f.shown);
            (
                b.item,
                b.above,
                b.front.is_some(),
                shown.unwrap_or_else(|| b.place.range.clone()),
            )
        } else {
            // After a spacer the next line is ready to type on, but has no glyphs yet.
            if !(head.ends_with(EMPTY_LINE) || head.ends_with(SOFT_LINE))
                || !tail.lines().next().unwrap_or("").trim().is_empty()
            {
                return None;
            }
            (&TEXT, false, false, c.off..c.off)
        };
        let (font, size) = self.blank_font(item, at.start);
        let shown = |b: &&document::Block| !b.rows.is_empty();
        let mut before = self.blocks.iter().rev().filter(shown);
        let prev = before.find(|b| b.range.end <= at.start);
        let mut after = self.blocks.iter().filter(shown);
        let next = after.find(|b| b.range.start >= at.end);
        let under = |b: &document::Block| b.rows.last().map(|r| (r.page, r.bbox, true));
        let over = |b: &document::Block| b.rows.first().map(|r| (r.page, r.bbox, false));
        // (LaTeX leaves its space between a heading and what follows, so that goes over the next)
        let heading = |b: &document::Block| {
            let text = self.source.get(b.range.clone()).unwrap_or_default();
            caret::heading_title(text, 0).is_some()
        };
        // Count only spacers that rtex hasn't placed yet, even on a completely empty sheet.
        // Soft breaks share a single paragraph, whose final empty row is the typing line.
        let mut pending = 0;
        let mut on_row = false;
        if c.blank.is_none() {
            let mut rest = head;
            if head.ends_with(SOFT_LINE) {
                let placed = prev
                    .into_iter()
                    .flat_map(|b| b.rows.iter().rev())
                    .take_while(|r| r.row.dl.lines[r.row.line].items.is_empty())
                    .count();
                let start = rest.trim_end_matches(SOFT_LINE);
                let breaks = 2 + (rest.len() - start.len()) / SOFT_LINE.len();
                on_row = placed > 0;
                pending = breaks.saturating_sub(placed.max(1));
            } else {
                while let Some(before) = rest.strip_suffix(EMPTY_LINE) {
                    if prev.is_some_and(|b| b.range.start == before.len()) {
                        break;
                    }
                    pending += 1;
                    rest = before;
                }
            }
        }
        let above = above_block || prev.is_some_and(heading);
        let (prev, next) = (prev.and_then(under), next.and_then(over));
        // where LaTeX's own classes begin a page
        let start = [134.0, 116.0, 478.0, 124.0].map(|bp| bp * SP_PER_BP);
        let (prev, next) = match self.blocks.is_empty() || (prev.is_none() && next.is_none()) {
            true => (
                None,
                Some((*self.preview.pages.keys().next()?, start, false)),
            ),
            false => (prev, next),
        };
        let (page, of, under) = match (above, prev, next) {
            (true, Some(p), Some(n)) if !above_block && p.0 != n.0 => p,
            (true, prev, next) => next.or(prev)?,
            (false, prev, next) => prev.or(next)?,
        };
        let rows = self.blocks.rows_on(page);
        let (cover, text) = column(&rows, of);
        let rows = rows.iter().map(|r| r.1);
        let rows = rows.filter(|r| r[2] > cover.0 && r[0] < cover.1);
        let middle = (of[1] + of[3]) / 2.0;
        // a line as high as LaTeX would make it, in the space around such a block; under the last
        // one nothing has to move
        let (air, under_it) = if front { (0.8, 0.8) } else { item.air() };
        let line = (LINE + air + under_it) * size;
        let (cut, gap, top) = if under {
            let next = rows.map(|r| r[1]).filter(|t| *t > middle);
            match next.reduce(f64::min) {
                Some(next) => ((of[3] + next.max(of[3])) / 2.0, line, of[3]),
                None => (of[3], 0.0, of[3]),
            }
        } else {
            let prev = rows.map(|r| r[3]).filter(|b| *b < middle);
            let prev = prev.reduce(f64::max).unwrap_or(of[1] - 0.5 * size);
            (
                (prev.min(of[1]) + of[1]) / 2.0,
                line,
                of[1] - (LINE - BASE) * size,
            )
        };
        let base = top + if on_row { 0.0 } else { (air + BASE) * size };
        Some(Room {
            page,
            cut,
            gap: gap * (pending + usize::from(!on_row)) as f64,
            cover,
            x: text.0 + item.indent() * size,
            right: text.1,
            base: base + pending as f64 * line,
            size,
            font,
            mark: item.hint().0,
            need: 0,
            seen: false,
            was: (front || !item.around().0.is_empty() || self.preview.inexact.contains(&page))
                .then(|| self.images.get(&page).map(|im| im.img.clone()))
                .flatten(),
        })
    }

    /// rtex's update at source revision `rev` came in, from a whole LaTeX run or for a paragraph.
    pub(super) fn room_seen(&mut self, rev: u64, whole: bool) {
        if let Some(r) = self.room.as_mut().filter(|r| rev >= r.need)
            && (whole || r.was.is_none())
        {
            r.seen = true;
        }
    }

    /// The room on `page` now: the empty block's, or the one the block typed last still needs.
    pub(super) fn room_on(&self, page: u32) -> Option<Room> {
        let mut r = self
            .blank_room()
            .or_else(|| self.room.clone())
            .filter(|r| r.page == page)?;
        // (under the last block nothing has to move)
        if r.gap > 0.0 {
            r.gap += self.wrapped;
        }
        Some(r)
    }

    /// How much more room the text at `spot` needs than its first line (sp): that of the lines it
    /// goes on over, before the page has them.
    pub(super) fn more_room(&self, spot: Option<&CaretSpot>, cx: &App) -> f64 {
        if self.room.is_none() && !self.in_blank() {
            return 0.0;
        }
        spot.and_then(|spot| self.typed_text(spot, cx))
            .map_or(0.0, |t| {
                let more = t.lines.len().saturating_sub(1) as f32 * t.step;
                f64::from(more / self.zoom) * SP_PER_BP
            })
    }

    /// `y` on `page` at `x` (sp, as drawn) where the page has it without the room made on it.
    pub(super) fn under_room(&self, page: u32, x: f64, y: f64) -> f64 {
        match self.room_on(page) {
            Some(r) if y > r.cut && x > r.cover.0 && x < r.cover.1 => {
                // (rtex's quick answer has moved the blocks already, the picture has not)
                let moved = if r.was.is_some() {
                    self.preview.made_room(page)
                } else {
                    0.0
                };
                (y - r.gap + moved).max(r.cut)
            }
            _ => y,
        }
    }

    /// Whether `pos` is on the empty block itself.
    pub(super) fn in_room(&self, page: u32, pos: Point<Pixels>) -> bool {
        let Some((r, at)) = self.room_on(page).zip(self.on_page(page, pos)) else {
            return false;
        };
        let sp = |v: Pixels| f64::from(f32::from(v) / self.zoom) * SP_PER_BP;
        let (x, y) = (sp(at.x), sp(at.y));
        let bottom = (r.cut + r.gap).max(r.base + 0.5 * r.size);
        x > r.cover.0 && x < r.cover.1 && y > r.cut.min(r.base - r.size) && y < bottom
    }

    /// `pos` from the corner of `page`.
    pub(super) fn on_page(&self, page: u32, pos: Point<Pixels>) -> Option<Point<Pixels>> {
        let bounds = self.page_bounds.take();
        let at = bounds
            .iter()
            .find(|b| b.0 == page)
            .map(|b| pos - b.1.origin);
        self.page_bounds.set(bounds);
        at
    }

    /// Where the page has the block just typed: its first line's baseline, and its text's start if
    /// rtex has told what is where.
    pub(super) fn first_line_under(&self, room: &Room) -> Option<(f64, f64)> {
        let o = self.burst.overlay()?;
        let rows = self.blocks.iter().flat_map(|b| &b.rows);
        let base = |r: &document::PlacedRow| r.bbox[3] - r.row.dl.lines[r.row.line].d;
        let y = rows
            .filter(|r| r.page == room.page && r.bbox[2] > room.cover.0 && r.bbox[0] < room.cover.1)
            .map(base)
            .filter(|y| *y > room.cut)
            .fold(f64::INFINITY, f64::min);
        let start = o.start();
        let x = (self.spans_pending == 0)
            .then(|| self.block_of(start))
            .flatten()
            .and_then(|bi| self.map_of(bi, room.page))
            .and_then(|m| Some(m.stops[m.stop_for(start, &self.source)?].x));
        y.is_finite().then_some((x.unwrap_or(room.x), y))
    }

    /// The pointer moved over page `page`, or the desk beside it: show the + where it is.
    pub(super) fn on_page_hover(&mut self, page: u32, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let free = self.active.is_none() && self.insert_menu.is_none();
        let insert = free
            .then(|| self.table_insert_at(page, pos))
            .flatten()
            .map(|(bi, at)| (bi, page, at));
        if insert != self.table_insert {
            self.table_insert = insert;
            cx.notify();
        }
        let hover = free
            .then(|| self.hover_at(page, pos, insert.is_some()))
            .flatten();
        if hover != self.hover {
            self.hover = hover;
            cx.notify();
        }
    }

    /// The pointer left page `page`: the + goes, unless it is on the desk beside it.
    pub(super) fn leave_page(&mut self, page: u32, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let width = self.page_size(page).0;
        let near = self.on_page(page, pos).is_some_and(|p| {
            (-DESK..=width + DESK).contains(&f32::from(p.x))
                && (0.0..=self.page_size(page).1).contains(&f32::from(p.y))
        });
        if !near && self.hover.is_some_and(|h| h.page == page) {
            self.hover = None;
            cx.notify();
        }
        if self.table_insert.is_some_and(|t| t.1 == page) {
            self.table_insert = None;
            cx.notify();
        }
    }

    pub(super) fn page_size(&self, page: u32) -> (f32, f32) {
        let dl = self.preview.pages.get(&page);
        (
            page_px(
                dl.and_then(|d| d.page_width).unwrap_or(40258437.0),
                self.zoom,
            ),
            page_px(
                dl.and_then(|d| d.page_height).unwrap_or(52099153.0),
                self.zoom,
            ),
        )
    }

    /// The + for the pointer at `pos` on `page`; over a table's ⊕ not the line between blocks.
    fn hover_at(&self, page: u32, pos: Point<Pixels>, table: bool) -> Option<Hover> {
        // on its way to the +, or on it, the pointer keeps it
        if let Some(h) = self.hover.filter(|h| h.page == page)
            && let Some(at) = self.on_page(page, pos)
            && let (x, y) = self.plus_at(&h)
            && (x - NEAR..=x + PLUS + NEAR).contains(&f32::from(at.x))
            && (y - NEAR..=y + PLUS + NEAR).contains(&f32::from(at.y))
        {
            let on = (x..=x + PLUS).contains(&f32::from(at.x))
                && (y..=y + PLUS).contains(&f32::from(at.y));
            return Some(Hover { on, ..h });
        }
        let (x, y, _) = self.hit(page, pos)?;
        let rows = self.blocks.rows_on(page);
        let out = |v: f64, lo: f64, hi: f64| (lo - v).max(v - hi).max(0.0);
        // across first: a line of the other column may be level with a space in this one
        let nearest = rows.iter().min_by(|(_, a), (_, b)| {
            let d = |r: &[f64; 4]| (out(x, r[0], r[2]), out(y, r[1], r[3]));
            d(a).partial_cmp(&d(b)).unwrap_or(std::cmp::Ordering::Equal)
        })?;
        let (cover, text) = column(&rows, nearest.1);
        let mut spans: Vec<(usize, f64, f64)> = vec![];
        let own = || {
            rows.iter()
                .filter(|(_, r)| r[2] > cover.0 && r[0] < cover.1)
        };
        for (i, r) in own() {
            match spans.last_mut().filter(|s| s.0 == *i) {
                Some(s) => (s.1, s.2) = (s.1.min(r[1]), s.2.max(r[3])),
                None => spans.push((*i, r[1], r[3])),
            }
        }
        let hover = |spot, y, between, bottom, lines| Hover {
            page,
            spot,
            y,
            between,
            bottom,
            lines,
            on: false,
            text,
            second: cover.0 > 0.0,
        };
        let sp = |v: f32| f64::from(v / self.zoom) * SP_PER_BP;
        // over the document's first block
        let first = spans
            .iter()
            .find(|s| s.0 == 0 && self.blocks[0].rows[0].page == page);
        let line = gap_in(spans.clone(), y, sp(REACH)).or_else(|| {
            let top = first?.1;
            (y < top && y > top - END_BAND).then_some((top - 6.0 * 65536.0, Spot::Above(0)))
        });
        // under the page's last block only if it ends here: one that goes on over the page break
        // would take the new block after its rest, not where the line is
        let ends = |s: &Spot| match s {
            Spot::Below(i) => self.blocks[*i].rows.iter().all(|r| r.page <= page),
            _ => true,
        };
        if let Some((y, spot)) = line.filter(|l| !table && ends(&l.1)) {
            return Some(hover(spot, y, true, y, [Some(y); 2]));
        }
        // as far from the line as the + is high, the pointer may be on its way there
        let kept = |h: &Hover| {
            h.between && (h.page, h.text) == (page, text) && (y - h.y).abs() <= sp(PLUS / 2.0)
        };
        if let Some(h) = self.hover.filter(|h| !table && kept(h)) {
            return Some(Hover { on: false, ..h });
        }
        let far = |r: &[f64; 4]| out(y, r[1], r[3]);
        let bi = own().min_by(|a, b| far(&a.1).total_cmp(&far(&b.1)))?.0;
        let (_, top, bottom) = *spans.iter().find(|s| s.0 == bi)?;
        if out(y, top, bottom) >= 4.0 * SP_PER_BP {
            return None;
        }
        let line = rows.iter().find(|(i, r)| *i == bi && r[1] == top)?.1;
        // (halfway to the next block, or just past the last)
        let past = 6.0 * 65536.0;
        let next = spans.iter().map(|s| s.1).filter(|t| *t > top);
        let under = next
            .reduce(f64::min)
            .map_or(bottom + past, |t| (bottom + t) / 2.0);
        let prev = spans.iter().map(|s| s.2).filter(|b| *b < bottom);
        let over = prev
            .reduce(f64::max)
            .map_or(top - past, |b| (b + top) / 2.0);
        let starts = self.blocks[bi].rows.iter().all(|r| r.page >= page);
        let below = Spot::Below(bi);
        let lines = [ends(&below).then_some(under), starts.then_some(over)];
        let middle = (line[1] + line[3]) / 2.0;
        Some(hover(below, middle, false, bottom, lines))
    }

    /// The top left corner of the + on its page, in px: in the margin beside the text, or on the
    /// desk where the margin is too narrow.
    pub(super) fn plus_at(&self, h: &Hover) -> (f32, f32) {
        let px = |v: f64| page_px(v, self.zoom);
        let (left, right) = (px(h.text.0), px(h.text.1));
        let width = self.page_size(h.page).0;
        let x = if h.second {
            // (the other column is on its left)
            match right + NEAR {
                x if x + PLUS > width => width + (DESK - PLUS) / 2.0,
                x => x,
            }
        } else {
            let x = match left - PLUS_LEFT {
                x if x < 2.0 => -(DESK + PLUS) / 2.0,
                x => x,
            };
            // zoomed in, the margin may be out of view: as far left as the view goes, on the text
            // only where the pointer is between two blocks
            let view = self.on_page(h.page, self.scroll.bounds().origin);
            let seen = x.max(view.map_or(x, |v| f32::from(v.x) + 4.0));
            match h.between || seen + PLUS <= left {
                true => seen,
                false => x,
            }
        };
        let mut y = px(h.y) - PLUS / 2.0;
        if !h.between {
            // a long block's top may be out of view
            let view = -f32::from(self.scroll.offset().y) - self.page_y(h.page) + NEAR;
            y = y.max(view.min(px(h.bottom) - PLUS));
        }
        (x, y)
    }

    /// The + on page `n` while the pointer is by a block or between two, with the line the new block
    /// goes on once the pointer is on it or between two; and the desk beside the page, which keeps it.
    pub(super) fn render_plus(
        &self,
        n: u32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (width, height) = self.page_size(n);
        let mut out: Vec<AnyElement> = [("desk-left", -DESK), ("desk-right", width)]
            .into_iter()
            .map(|(side, x)| {
                div()
                    .id(side)
                    .absolute()
                    .left(px(x))
                    .top_0()
                    .w(px(DESK))
                    .h(px(height))
                    .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                        if ev.pressed_button.is_none() {
                            this.on_page_hover(n, ev.position, cx)
                        }
                    }))
                    .on_hover(cx.listener(move |this, over: &bool, window, cx| {
                        if !over {
                            this.leave_page(n, window.mouse_position(), cx)
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        let busy = self.active.is_some()
            || self.insert_menu.is_some()
            || self.moving.is_some()
            || self.resizing.is_some()
            || self.line_drag.is_some();
        let Some(h) = self.hover.filter(|h| h.page == n && !busy) else {
            return out;
        };
        let marks = palette::marks(self.dark_pages(cx), cx);
        let (x, y) = self.plus_at(&h);
        // on the + of a block, whose end may be far from it, the line says where a click adds one
        let above = usize::from(window.modifiers().alt);
        if let Some(y) = h.lines[above].filter(|_| h.on || h.between) {
            let (left, right) = (page_px(h.text.0, self.zoom), page_px(h.text.1, self.zoom));
            out.push(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(page_px(y, self.zoom) - 1.0))
                    .w(px(right - left))
                    .h(px(2.0))
                    .rounded_full()
                    .bg(marks.accent.opacity(0.6))
                    .into_any_element(),
            );
        }
        let spot = h.spot;
        let plus = div()
            .id("add-block")
            .debug_selector(|| "add-block".into())
            .role(Role::Button)
            .aria_label("Add a block")
            .size(px(PLUS))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(marks.accent)
            .bg(palette::paper(self.dark_pages(cx)))
            .text_color(marks.accent)
            .cursor_pointer()
            .hover(|s| s.bg(marks.accent).text_color(marks.on_accent))
            .child(Icon::default().path("icons/plus.svg").size(px(14.0)))
            // the press is not one on the page under it
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                cx.stop_propagation();
                let spot = match spot {
                    Spot::Below(ix) if ev.modifiers().alt => Spot::Above(ix),
                    spot => spot,
                };
                this.add_at(spot, window, cx);
            }));
        let tip = match h.between {
            true => "Add here".into(),
            false => crate::ui::keys_in("Add below (⌥-click: above)"),
        };
        out.push(
            Faded {
                id: ElementId::from(SharedString::from(format!("add-{n}-{x}-{y}"))),
                child: div().absolute().left(px(x)).top(px(y)).child(tooltip(
                    "add-block",
                    tip,
                    plus,
                )),
            }
            .into_any_element(),
        );
        out
    }

    /// The room on page `n` for a new block: the column under it drawn lower, and in an empty one
    /// what to do there, until the first letter.
    pub(super) fn render_room(
        &self,
        n: u32,
        image: Option<Arc<RenderImage>>,
        cx: &App,
    ) -> Option<AnyElement> {
        let r = self.room_on(n)?;
        let dark = self.dark_pages(cx);
        let zoomed = |v: f64| page_px(v, self.zoom);
        let (w, h) = self.page_size(n);
        let (left, right) = (zoomed(r.cover.0), zoomed(r.cover.1.min(1e12)).min(w));
        // what it is for goes with the first letter, a list's mark stays until the page has its own
        let text = self
            .caret
            .as_ref()
            .filter(|c| c.marked.is_none())
            .and_then(|c| c.blank.as_ref())
            .map_or("", |b| b.item.hint().1);
        let face = self
            .doc_font(r.font.as_ref(), cx)
            .unwrap_or_else(|| font(MONO));
        let fs = zoomed(r.size);
        // as `render_caret` sets the letters typed there
        let lh = fs * 1.25;
        let ts = cx.text_system();
        let id = ts.resolve_font(&face);
        let ascent = f32::from(ts.ascent(id, px(fs)));
        let descent = f32::from(ts.descent(id, px(fs))).abs();
        let top = zoomed(r.base) - (lh - ascent - descent) / 2.0 - ascent;
        // what stays in place at the page's foot does, and lines that would reach it wait
        let foot = self.preview.foot(n, r.cut, r.cover).max(r.cut);
        let rows = self.blocks.rows_on(n);
        let over = rows.iter().map(|row| row.1).filter(|b| {
            b[1] >= r.cut && b[2] > r.cover.0 && b[0] < r.cover.1 && b[3] + r.gap > foot
        });
        // (letters stand a little over their line's height)
        let end = over.map(|b| b[1] + r.gap - SP_PER_BP).fold(foot, f64::min);
        let line = move |x: f32, text: &'static str| {
            div()
                .absolute()
                .left(px(x))
                .top(px(top))
                .h(px(lh))
                .line_height(px(lh))
                .whitespace_nowrap()
                .font_family(face.family.clone())
                .font_features(face.features.clone())
                .font_weight(face.weight)
                .text_size(px(fs))
                .text_color(palette::hint(dark))
                .child(text)
        };
        let mark = line(zoomed(r.x - 1.2 * r.size), r.mark);
        let hint = line(zoomed(r.x) + 2.0, text);
        Some(
            div()
                .absolute()
                .inset_0()
                .children(image.filter(|_| r.gap > 0.0).map(|image| Parted {
                    image,
                    page: (w, h),
                    column: (left, right),
                    cut: zoomed(r.cut),
                    gap: zoomed(r.gap),
                    end: zoomed(end),
                    foot: zoomed(foot),
                    paper: palette::paper(dark),
                }))
                .child(mark)
                .child(hint)
                .into_any_element(),
        )
    }
}

/// What appears, fading in.
#[derive(IntoElement)]
struct Faded {
    id: ElementId,
    child: Div,
}

impl RenderOnce for Faded {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = animated_from(self.id, 0.0, 1.0, quick(0.15, cx), window, cx);
        self.child.opacity(shown)
    }
}

fn quick(seconds: f32, cx: &App) -> Transition {
    match beui::motion::reduced_motion(cx) {
        true => Transition::NONE,
        false => Transition::tween(seconds, Ease::OUT),
    }
}

/// A page's column (from, to; px) drawn over it again from `cut` down, `gap` lower: up to `end`,
/// and nothing from there to `foot`.
#[derive(IntoElement)]
struct Parted {
    image: Arc<RenderImage>,
    page: (f32, f32),
    column: (f32, f32),
    cut: f32,
    gap: f32,
    end: f32,
    foot: f32,
    paper: Hsla,
}

impl RenderOnce for Parted {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = animated_from("room", 0.0, 1.0, quick(0.16, cx), window, cx);
        let ((w, h), (left, right)) = (self.page, self.column);
        let blank = |top: f32, height: f32| {
            let blank = div().absolute().left_0().w_full().bg(self.paper);
            blank.top(px(top)).h(px(height.max(0.0)))
        };
        div()
            .absolute()
            .left(px(left))
            .top(px(self.cut))
            .w(px(right - left))
            .h(px((self.foot - self.cut).max(0.0)))
            .overflow_hidden()
            .bg(self.paper)
            .child(
                img(self.image)
                    .absolute()
                    .left(px(-left))
                    .top(px(self.gap * open - self.cut))
                    .w(px(w))
                    .h(px(h)),
            )
            // the last of the page as it was, over the image's part from above the cut
            .child(blank(0.0, self.gap * open))
            .child(blank(self.end - self.cut, self.foot - self.end))
    }
}

#[cfg(test)]
mod tests {
    use super::{Spot, column, gap_in};

    const PT: f64 = 65536.0;

    #[test]
    fn the_line_shows_between_blocks_and_just_into_them() {
        // two blocks: 0 from 10 to 20pt, 1 from 30 to 40pt
        let spans = || vec![(1, 30.0 * PT, 40.0 * PT), (0, 10.0 * PT, 20.0 * PT)];
        let at = |y: f64| gap_in(spans(), y * PT, 2.0 * PT).map(|(y, s)| (y / PT, s));
        assert_eq!(at(25.0), Some((25.0, Spot::Below(0))));
        assert_eq!(at(19.0), Some((25.0, Spot::Below(0))));
        assert_eq!(at(31.0), Some((25.0, Spot::Below(0))));
        // over a block's text, above the first block, far below the last: none
        assert_eq!(at(15.0), None);
        assert_eq!(at(5.0), None);
        assert_eq!(at(80.0), None);
        // just under the last block
        assert!(matches!(at(50.0), Some((_, Spot::Below(1)))));
        assert_eq!(gap_in(vec![], 5.0, 0.0), None);
        // lines that touch keep a line between them, and their own middles
        let tight = |y: f64| gap_in(vec![(0, 0.0, 10.0), (1, 10.0, 20.0)], y, 100.0);
        assert!(tight(9.0).is_some() && tight(5.0).is_none() && tight(15.0).is_none());
    }

    #[test]
    fn columns_are_where_lines_stand_side_by_side() {
        let title = [50.0, 0.0, 450.0, 10.0];
        let left = [50.0, 20.0, 240.0, 30.0];
        let right = [260.0, 20.0, 450.0, 30.0];
        let rows = [(0, title), (1, left), (2, right)];
        assert_eq!(column(&rows, left), ((0.0, 250.0), (50.0, 240.0)));
        assert_eq!(
            column(&rows, right),
            ((250.0, f64::INFINITY), (260.0, 450.0))
        );
        assert_eq!(column(&rows, title).1, (50.0, 450.0));
        // one column: a short formula has the paragraph's whole width
        let formula = [200.0, 20.0, 300.0, 30.0];
        let rows = [(0, title), (1, formula)];
        assert_eq!(
            column(&rows, formula),
            ((0.0, f64::INFINITY), (50.0, 450.0))
        );
    }
}
