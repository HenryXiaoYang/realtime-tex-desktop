// Selecting text on the pages: from the caret's anchor to the caret, by dragging, Shift-click,
// Shift with any caret move, a double-click (a word), a triple-click (a paragraph) or ⌘A; drawn
// as highlights over the glyphs; deleted, typed over, copied (plain text, and the TeX for a
// paste back here), cut and pasted.
use super::*;
use document::{caret, scan};
use inserting::is_picture;

/// What a copy puts beside the plain text: the TeX, for a paste back into a document.
const TEX_TAG: &str = "realtime-tex:";
/// The same for whole blocks, which go in as blocks.
pub(super) const BLOCKS_TAG: &str = "realtime-tex-blocks:";

impl Doc {
    /// The selected source, when the caret has one.
    pub(super) fn selection_range(&self) -> Option<Range<usize>> {
        let c = self.caret.as_ref()?;
        let a = c.anchor.filter(|a| *a != c.off)?;
        Some(a.min(c.off)..a.max(c.off))
    }

    /// Run the caret move `f`, keeping (or starting) the selection from where the caret was.
    pub(super) fn extending(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Self, &mut Context<Self>),
    ) {
        let Some(c) = self.caret.as_ref() else { return };
        let anchor = c.anchor.unwrap_or(c.off);
        f(self, cx);
        if let Some(c) = self.caret.as_mut() {
            c.anchor = (c.off != anchor).then_some(anchor);
        }
        cx.notify();
    }

    /// ← or → with a selection: the caret to its start (or end), the selection gone.
    pub(super) fn collapse(&mut self, to_end: bool, cx: &mut Context<Self>) -> bool {
        let Some(r) = self.selection_range() else {
            return false;
        };
        self.set_caret(if to_end { r.end } else { r.start }, cx);
        true
    }

    /// Delete the selection, keeping the markup it only partly holds; an undo step.
    /// Returns `None` if Track Changes refused the deletion, `Some(false)` with no selection,
    /// and `Some(true)` if the selection was deleted.
    pub(super) fn delete_selection_checked(&mut self, cx: &mut Context<Self>) -> Option<bool> {
        let Some(r) = self.selection_range() else {
            return Some(false);
        };
        match self.track_prose(None, false, cx) {
            authoring::TrackOutcome::Applied => return Some(true),
            authoring::TrackOutcome::Blocked => return None,
            authoring::TrackOutcome::Off => {}
        }
        let e = caret::delete_range(&self.source, r.start, r.end);
        self.new_step();
        self.replace(e.range.clone(), &e.text, cx);
        let mut at = e.caret.min(self.source.len());
        // a \textbf{} it emptied goes too
        while let Some(g) = caret::empty_group(&self.source, at) {
            self.replace(g.clone(), "", cx);
            at = g.start;
        }
        if let Some(c) = self.caret.as_mut() {
            c.off = at;
            c.anchor = None;
            c.goal_x = None;
        }
        cx.notify();
        Some(true)
    }

    /// Delete the selection, keeping the markup it only partly holds; an undo step. False with
    /// none.
    pub(super) fn delete_selection(&mut self, cx: &mut Context<Self>) -> bool {
        matches!(self.delete_selection_checked(cx), Some(true))
    }

    /// The stop on `page` nearest (`x`, `y`) sp, in any block there.
    fn stop_on_page(&self, page: u32, x: f64, y: f64) -> Option<usize> {
        let stops = self.page_stops(page);
        caret::nearest_stop(&stops, x, y).map(|i| stops[i].off)
    }

    /// The pointer dragged to `pos` on `page` with the button down: the caret follows it, the
    /// selection grows from where the drag began.
    pub(super) fn drag_to(&mut self, page: u32, pos: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.dragging || self.active.is_some() {
            return;
        }
        let Some((x, y, _)) = self.hit(page, pos) else {
            return;
        };
        let Some(off) = self.stop_on_page(page, x, y) else {
            return;
        };
        let Some(c) = self.caret.as_mut() else { return };
        if c.off == off {
            return;
        }
        let anchor = c.anchor.unwrap_or(c.off);
        c.off = off;
        c.anchor = (off != anchor).then_some(anchor);
        c.goal_x = None;
        self.burst.end_step();
        self.restart_blink(cx);
        cx.notify();
    }

    /// Shift-click at (`x`, `y`) on `page`: the selection from the caret to there.
    pub(super) fn extend_to_click(
        &mut self,
        page: u32,
        x: f64,
        y: f64,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(off) = self.stop_on_page(page, x, y) else {
            return false;
        };
        self.extending(cx, |d, cx| d.set_caret(off, cx));
        true
    }

    /// A double-click on running text: the word there (a run of letters and digits).
    pub(super) fn select_word(
        &mut self,
        bi: usize,
        page: u32,
        x: f64,
        y: f64,
        cx: &mut Context<Self>,
    ) {
        let Some(m) = self.map_of(bi, page) else {
            return;
        };
        let Some(i) = m
            .stop_near(x, y)
            .filter(|&i| !self.in_empty_cell(m.stops[i].off))
        else {
            return;
        };
        let wordy = |k: usize| m.chars.get(k).is_some_and(|c| c.ch.is_alphanumeric());
        let k = m.stops[i].k;
        // the word the click is in: from the char at the stop, else the one before it
        let at = if wordy(k) {
            k
        } else if k > 0 && wordy(k - 1) {
            k - 1
        } else {
            return;
        };
        let (mut a, mut b) = (at, at + 1);
        while a > 0 && wordy(a - 1) {
            a -= 1;
        }
        while wordy(b) {
            b += 1;
        }
        // the empty cells' and items' spots before a char share its place: the word starts at
        // the last of them
        let lo = m.stops.iter().rfind(|s| s.k == a).map(|s| s.off);
        let hi = m.stops.iter().find(|s| s.k == b).map(|s| s.off);
        if let (Some(lo), Some(hi)) = (lo, hi) {
            self.set_caret(lo, cx);
            self.extending(cx, |d, cx| d.set_caret(hi, cx));
        }
    }

    /// A triple-click: all the text of block `bi`.
    pub(super) fn select_block_text(&mut self, bi: usize, cx: &mut Context<Self>) {
        let pages: Vec<u32> = self.blocks[bi].rows.iter().map(|r| r.page).collect();
        let (Some(&first), Some(&last)) = (pages.iter().min(), pages.iter().max()) else {
            return;
        };
        let lo = self
            .map_of(bi, first)
            .and_then(|m| m.stops.first().map(|s| s.off));
        let hi = self
            .map_of(bi, last)
            .and_then(|m| m.stops.last().map(|s| s.off));
        if let (Some(lo), Some(hi)) = (lo, hi) {
            self.set_caret(lo, cx);
            self.extending(cx, |d, cx| d.set_caret(hi, cx));
        }
    }

    /// ⌘A: all the text of the document, from its first text block's start to its last's end.
    pub(super) fn select_all_text(&mut self, cx: &mut Context<Self>) {
        let len = self.blocks.len();
        let Some(first) = (0..len).find(|&b| self.is_text_block(b)) else {
            return;
        };
        let Some(last) = (first..len).rev().find(|&b| self.is_text_block(b)) else {
            return;
        };
        let edge = |d: &Self, b: usize, end: bool| {
            let pages: Vec<u32> = d.blocks[b].rows.iter().map(|r| r.page).collect();
            let p = if end {
                pages.iter().max()
            } else {
                pages.iter().min()
            }?;
            let m = d.map_of(b, *p)?;
            let s = if end { m.stops.last() } else { m.stops.first() }?;
            Some(s.off)
        };
        if let (Some(lo), Some(hi)) = (edge(self, first, false), edge(self, last, true)) {
            self.set_caret(lo, cx);
            self.extending(cx, |d, cx| d.set_caret(hi, cx));
        }
    }

    /// The selection's highlights on page `n`: a box over each run of selected glyphs on a line.
    pub(super) fn render_selection(&self, n: u32, cx: &App) -> Vec<AnyElement> {
        let Some(sel) = self.selection_range().filter(|_| self.active.is_none()) else {
            return vec![];
        };
        let h = self
            .preview
            .pages
            .get(&n)
            .and_then(|dl| dl.page_height)
            .map(|v| page_px(v, self.zoom))
            .unwrap_or(1000.0);
        if !self.near_view(self.page_y(n), h).0 {
            return vec![];
        }
        let color = palette::marks(self.dark_pages(cx), cx).text_selection;
        self.highlights(n, sel, color)
    }

    /// Boxes in `color` over the glyphs on page `n` that show the source `sel`.
    pub(super) fn highlights(&self, n: u32, sel: Range<usize>, color: Hsla) -> Vec<AnyElement> {
        self.boxes_over(n, sel, false)
            .into_iter()
            .map(|r| {
                div()
                    .absolute()
                    .left(px(page_px(r[0], self.zoom)))
                    .top(px(page_px(r[1], self.zoom)))
                    .w(px(page_px(r[2] - r[0], self.zoom).max(1.0)))
                    .h(px(page_px(r[3] - r[1], self.zoom)))
                    .bg(color)
                    .into_any_element()
            })
            .collect()
    }

    /// A line in `color` under each run of the glyphs on page `n` that show the source `sel`
    /// themselves (not the formulas between them).
    pub(super) fn underlines(&self, n: u32, sel: Range<usize>, color: Hsla) -> Vec<AnyElement> {
        self.boxes_over(n, sel, true)
            .into_iter()
            .map(|r| {
                div()
                    .absolute()
                    .left(px(page_px(r[0], self.zoom)))
                    .top(px(page_px(r[3], self.zoom) - 1.5))
                    .w(px(page_px(r[2] - r[0], self.zoom).max(1.0)))
                    .h(px(1.5))
                    .bg(color)
                    .into_any_element()
            })
            .collect()
    }

    /// `[left, top, right, bottom]`, in page units, of a box over each run of the glyphs on page
    /// `n` that show the source `sel`; `own`: only of those whose source it is.
    pub(super) fn boxes_over(&self, n: u32, sel: Range<usize>, own: bool) -> Vec<[f64; 4]> {
        let mut boxes: Vec<[f64; 4]> = vec![];
        for bi in 0..self.blocks.len() {
            let b = &self.blocks[bi];
            if b.range.end < sel.start
                || b.range.start > sel.end
                || !b.rows.iter().any(|r| r.page == n)
            {
                continue;
            }
            let Some(m) = self.map_of(bi, n) else {
                continue;
            };
            // a macro's text or a formula is selected when the text on both sides of it is
            let mut prev_end = vec![None; m.chars.len()];
            let mut last = None;
            for (k, c) in m.chars.iter().enumerate() {
                prev_end[k] = last;
                if let Some(r) = &c.src {
                    last = Some(r.end);
                }
            }
            let mut next_start = None;
            let mut picked = vec![false; m.chars.len()];
            for (k, c) in m.chars.iter().enumerate().rev() {
                picked[k] = match &c.src {
                    Some(r) => r.start >= sel.start && r.end <= sel.end,
                    None => {
                        !own && prev_end[k].is_some_and(|e| e >= sel.start)
                            && next_start.is_some_and(|s| s <= sel.end)
                    }
                };
                if let Some(r) = &c.src {
                    next_start = Some(r.start);
                }
            }
            for (c, _) in m.chars.iter().zip(&picked).filter(|(_, p)| **p) {
                let [x, y, w, size] = c.bbox;
                let (top, bottom) = (y - 0.8 * size, y + 0.25 * size);
                match boxes.last_mut() {
                    Some(r) if (r[1] - top).abs() < 0.3 * size && x <= r[2] + 0.5 * size => {
                        r[2] = r[2].max(x + w);
                        r[3] = r[3].max(bottom);
                        r[1] = r[1].min(top);
                    }
                    _ => boxes.push([x, top, x + w, bottom]),
                }
            }
        }
        boxes
    }

    /// ⌘C: the selection as plain text, and as its TeX (for a paste back here) when that stands
    /// on its own.
    pub(super) fn copy_selection(&self, cx: &mut App) -> bool {
        let Some(r) = self.selection_range() else {
            return false;
        };
        let tex = &self.source[r];
        let plain = glyphmap::plain_text(tex);
        cx.write_to_clipboard(if scan::balanced(tex) {
            ClipboardItem::new_string_with_metadata(plain, format!("{TEX_TAG}{tex}"))
        } else {
            ClipboardItem::new_string(plain)
        });
        true
    }

    /// ⌘V at the caret, over the selection: TeX copied here goes in as it was; rich text from
    /// another app (its HTML) as TeX for its bold, italic, links, headings, lists…; anything
    /// else (or everything, with `plain`: ⌘⇧V) as plain text, escaped.
    pub(super) fn paste_at_caret(&mut self, plain: bool, cx: &mut Context<Self>) {
        self.paste(plain, false, cx);
    }

    /// The same, or (`apart`) as a block of its own at the caret, or after the selected blocks.
    pub(super) fn paste(&mut self, plain: bool, apart: bool, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let before = self.expected_revision();
        let finish = |doc: &mut Self| {
            if doc.expected_revision() != before {
                doc.present_full_edit();
            }
        };
        // pictures: files copied in the Finder, or an image with no text beside it
        if !plain {
            let files: Vec<PathBuf> = item
                .entries()
                .iter()
                .filter_map(|e| match e {
                    ClipboardEntry::ExternalPaths(p) => Some(p.paths().to_vec()),
                    _ => None,
                })
                .flatten()
                .filter(|p| is_picture(p))
                .collect();
            if !files.is_empty() {
                self.insert_pictures(&files, cx);
                return finish(self);
            }
            // a browser's Copy Image may put an empty string beside the picture
            let text = item
                .entries()
                .iter()
                .any(|e| matches!(e, ClipboardEntry::String(s) if !s.text.trim().is_empty()));
            if !text
                && let Some(img) = item.entries().iter().find_map(|e| match e {
                    ClipboardEntry::Image(i) => Some(i),
                    _ => None,
                })
            {
                self.insert_picture_bytes(&img.bytes, img.format.extension(), cx);
                return finish(self);
            }
        }
        let Some(text) = item.text() else { return };
        let mut packages = vec![];
        let blocks = item
            .metadata()
            .and_then(|m| m.strip_prefix(BLOCKS_TAG))
            .filter(|_| !plain);
        let tex = if plain {
            None
        } else {
            item.metadata()
                .and_then(|m| m.strip_prefix(TEX_TAG))
                .or(blocks)
                .filter(|t| scan::balanced(t))
                .map(str::to_string)
                .or_else(|| {
                    let (tex, p) = document::html::html_to_tex(&clipboard_html()?);
                    packages = p;
                    // a converter that kept only the text adds nothing over the plain paste
                    (!tex.is_empty() && scan::balanced(&tex)).then_some(tex)
                })
        };
        let ins = tex.unwrap_or_else(|| scan::escape(&text));
        if ins.is_empty() {
            return;
        }
        let block = apart || blocks.is_some();
        // A paste can replace a whole unit or split it into new IDs. A removal
        // reply has no replacement pixels, even if the edit is one undo step.
        let structural = block
            || !packages.is_empty()
            || ins.contains(['\n', '\r', '\\'])
            || self.selection_range().is_some()
            || self.in_blank()
            || self.caret.as_ref().is_some_and(|c| {
                self.block_of(c.off)
                    .and_then(|i| self.source.get(self.blocks[i].range.clone()))
                    .is_none_or(|s| !caret::is_prose(s.trim_start()) || s.contains("\\item"))
            });
        if block {
            self.one_step(|d| {
                if d.delete_selection_checked(cx).is_some() {
                    d.insert_block(&ins, &packages, cx);
                }
            });
        } else {
            self.insert_inline(&ins, &packages, cx);
        }
        if structural || self.wait_layout.is_some() {
            finish(self);
        }
    }
}

/// The HTML on the clipboard (a web page's, Word's), which GPUI does not read: macOS gives it
/// to AppleScript as hex. None when there is none.
fn clipboard_html() -> Option<String> {
    // the tests' clipboard is not the system's
    if cfg!(test) {
        return None;
    }
    let out = std::process::Command::new("osascript")
        .args(["-e", "the clipboard as «class HTML»"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    applescript_html(&String::from_utf8(out.stdout).ok()?)
}

/// AppleScript's `«data HTML3C62…»`: the hex of the HTML, as text.
fn applescript_html(reply: &str) -> Option<String> {
    let hex = reply.trim().strip_prefix("«data HTML")?.strip_suffix('»')?;
    let bytes: Option<Vec<u8>> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

#[cfg(test)]
mod tests {
    use super::applescript_html;

    #[test]
    fn reads_applescripts_html_data() {
        // "<b>hé</b>" as UTF-8 hex
        assert_eq!(
            applescript_html("«data HTML3C623E68C3A93C2F623E»\n").as_deref(),
            Some("<b>hé</b>")
        );
        assert_eq!(applescript_html("some text"), None);
    }
}
