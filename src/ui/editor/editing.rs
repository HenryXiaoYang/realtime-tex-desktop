// Editing a block as source: opening the box over its lines (or at an insert spot), typing in it,
// and leaving it; and Source mode, the whole file in a code editor beside its pages.
use super::*;
use gpui_kit::component::input::{Rope, RopeExt as _};

/// Compare whole rope chunks first so a one-character edit only materializes
/// the changed chunk. replace() narrows the remaining difference to characters.
pub(super) fn code_change(old: &str, new: &Rope) -> (Range<usize>, String) {
    let mut start = 0;
    for chunk in new.chunks() {
        if !old[start..].starts_with(chunk) {
            break;
        }
        start += chunk.len();
    }
    let mut suffix = 0;
    for chunk in new.chunks_at(new.len()).0.reversed() {
        if chunk.len() > new.len() - start - suffix
            || !old[start..old.len() - suffix].ends_with(chunk)
        {
            break;
        }
        suffix += chunk.len();
    }
    (
        start..old.len() - suffix,
        new.slice(start..new.len() - suffix).to_string(),
    )
}

impl Doc {
    /// Where the source box goes: over its block's lines on their first page; for new text not
    /// typeset yet, where it was opened; for text that lost its lines, where it last was.
    pub(super) fn box_place(&self) -> Option<BoxPlace> {
        let a = self.active.as_ref().filter(|a| !a.frame && !a.in_panel())?;
        // the box covers every block its text spans, from the first one's page
        let covered: Vec<&document::Block> = self
            .blocks
            .iter()
            .filter(|b| b.range.end.min(a.range.end) > b.range.start.max(a.range.start))
            .collect();
        let multi = covered.len() > 1;
        let set = if multi {
            covered
        } else {
            self.active_block().into_iter().collect()
        };
        let rows: Vec<&document::PlacedRow> = set.iter().flat_map(|b| &b.rows).collect();
        if let Some(page) = rows.iter().map(|r| r.page).min() {
            let rect = union(rows.iter().filter(|r| r.page == page).map(|r| r.bbox))?;
            let font = glyphmap::main_font(&rows.iter().map(|r| &r.row).collect::<Vec<_>>());
            let count = rows.iter().filter(|r| r.page == page).count();
            a.last.set(Some((page, rect, font.clone())));
            return Some(BoxPlace {
                page,
                rect,
                font,
                count,
                lines: true,
                multi,
            });
        }
        if let Some((page, rect, font)) = a.last.take() {
            a.last.set(Some((page, rect, font.clone())));
            return Some(BoxPlace {
                page,
                rect,
                font,
                count: 1,
                lines: false,
                multi,
            });
        }
        // new text: the size of the text it follows
        let g = a.gap.as_ref()?;
        let font = self
            .blocks
            .iter()
            .rev()
            .find(|b| b.range.end <= a.range.start)
            .and_then(|b| glyphmap::main_font(&b.rows.iter().map(|r| &r.row).collect::<Vec<_>>()));
        Some(BoxPlace {
            page: g.page,
            rect: [f64::NAN, g.y, f64::NAN, g.y],
            font,
            count: 0,
            lines: false,
            multi,
        })
    }

    pub(super) fn active_block(&self) -> Option<&document::Block> {
        let a = self.active.as_ref().filter(|a| !a.frame)?;
        let overlap =
            |r: &Range<usize>| r.end.min(a.range.end) as i64 - r.start.max(a.range.start) as i64;
        // new text is no block until it overlaps one; its neighbours only touch it
        let min = if a.gap.is_some() { 1 } else { 0 };
        self.blocks
            .iter()
            .filter(|b| (a.gap.is_none() && b.span == a.span) || overlap(&b.range) >= min)
            .max_by_key(|b| (overlap(&b.range), b.span == a.span))
    }

    pub(super) fn activate(
        &mut self,
        ix: usize,
        caret: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // the box open now keeps what was typed in it
        self.sync_box(true, cx);
        // stale spans only shift where the box opens; destructive actions wait for fresh ones
        let Some(text) = self
            .blocks
            .get(ix)
            .and_then(|b| self.source.get(b.range.clone()))
        else {
            return;
        };
        let text = text.to_string();
        self.checkpoint();
        let b = &self.blocks[ix];
        self.open_box(Active::new(b.span, b.range.clone(), false, None));
        self.edit_in_box(text, caret, window, cx);
    }

    /// Edit the preamble (`\documentclass` … `\begin{document}`) or the trailer, which print
    /// nothing on the page, in their strip above the first page or below the last.
    pub(super) fn activate_frame(
        &mut self,
        kind: &str,
        caret: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_box(true, cx);
        if !self.blocks.spans().iter().any(|s| s.kind == kind) {
            return;
        }
        self.checkpoint();
        let Some(sp) = self.blocks.spans().iter().find(|s| s.kind == kind) else {
            return;
        };
        let range = document::trim(
            &self.source,
            sp.range.start..sp.range.end.min(self.source.len()),
        );
        let text = self.source[range.clone()].to_string();
        self.active = Some(Active::new(sp.id, range, true, None));
        self.edit_in_box(text, caret, window, cx);
    }

    /// The box `active` over its lines. The caret stays for when it closes.
    pub(super) fn open_box(&mut self, active: Active) {
        self.selected = None;
        self.active = Some(active);
    }

    /// The panel `active` under the page. It says itself where the caret goes when it closes.
    pub(super) fn open_panel(&mut self, active: Active, cx: &mut Context<Self>) {
        self.drop_caret(cx);
        self.burst.end();
        self.active = Some(active);
    }

    pub(super) fn edit_in_box(
        &mut self,
        text: String,
        caret: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            let c = caret.min(s.value().len());
            s.set_selected_range(c..c, cx);
            s.focus(window, cx);
        });
        self.drop_live(window);
        self.render_live(window, cx);
        cx.notify();
    }

    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_box(window, cx);
    }

    /// What the box or the preamble's panel holds back goes in, half typed as it is: the text is
    /// about to be saved, or its tab to close.
    pub fn take_typed(&mut self, cx: &mut Context<Self>) {
        self.sync_box(true, cx);
        self.preamble_left(cx);
    }

    /// Close the source box or the formula editor; for a formula, where the caret belongs after it.
    pub(super) fn close_box(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        // nothing open: no redraw (a click on the title bar must not disturb its window drag)
        if self.active.is_none() && self.live.is_none() {
            return None;
        }
        // what a command left half typed in it goes in now
        self.sync_box(true, cx);
        let after = self.end_formula(cx);
        self.active = None;
        self.new_comment = None;
        self.pointing = None;
        self.tikz_ui = Default::default();
        // a hidden box keeps focus otherwise and takes ⌘Z; the pages take it (and its actions)
        if self.input.focus_handle(cx).is_focused(window) {
            self.focus.focus(window, cx);
        }
        self.drop_live(window);
        cx.notify();
        after
    }

    pub(super) fn on_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.panel == Some(Panel::Formula))
            && self.dollar_closes(window, cx)
        {
            return;
        }
        self.sync_box(false, cx);
    }

    /// The box's text into the source, unless (`!force`) a command is still being typed in it:
    /// that waits until it is whole (or the box closes), so LaTeX never sees `\\ti` or `\\`.
    pub(super) fn sync_box(&mut self, force: bool, cx: &mut Context<Self>) {
        let (mut new, at) = self
            .input
            .read_with(cx, |s, _| (s.value().to_string(), s.cursor()));
        if !force && document::caret::unfinished(&new, at) {
            return;
        }
        let Some(a) = self.active.as_ref() else {
            return;
        };
        let region = a.range.clone();
        let formula = a.panel == Some(Panel::Formula);
        let mut inside = region.start;
        if let Some(g) = &a.gap {
            if new.is_empty() {
                new.clone_from(&g.was);
            } else {
                inside += g.place.before.len();
                new = format!("{}{new}{}", g.place.before, g.place.after);
            }
        }
        // a new formula's first character: from now on the panel edits what is between its
        // delimiters, as it does any formula's
        let written = formula && inside > region.start;
        let first = a.gap.as_ref().is_some_and(|g| {
            new != g.was && self.source.get(region.clone()) == Some(g.was.as_str())
        });
        if first {
            self.checkpoint();
        }
        let after = self.active.as_ref().and_then(|a| a.gap.as_ref());
        let after = after.map_or(0, |g| g.place.after.len());
        if self.replace(region.clone(), &new, cx)
            && let Some(a) = self.active.as_mut()
        {
            a.range.end = region.start + new.len();
            if written {
                a.range = inside..a.range.end - after;
                a.gap = None;
            }
        }
    }

    pub(super) fn on_code(&mut self, cx: &mut Context<Self>) {
        let (region, new) = code_change(&self.source, self.code.read(cx).text());
        self.replace(region, &new, cx);
        self.code_behind = false;
        self.follow_code(false, cx);
    }

    /// An edit made beside the code editor (by a dialog, a panel, Undo, another program) goes into
    /// it too, as a step of its own undo: its next key would take the edit out again (`on_code`).
    /// The cursor and what is in view stay on their text.
    pub(super) fn give_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.code_behind) || self.tex && !self.source_mode {
            return;
        }
        let (region, was) = code_change(&self.source, self.code.read(cx).text());
        let now = &self.source[region.clone()];
        if was == now {
            return;
        }
        let moved = document::moved_offsets(&was, now);
        let follow = |at: usize| match at.checked_sub(region.start) {
            None => at,
            Some(i) if i < was.len() => region.start + moved(i),
            Some(i) => region.end + i - was.len(),
        };
        let row = |s: &EditorState, at: usize| {
            let line = s.text().offset_to_point(at).row;
            s.display_map().buffer_line_to_display_row(line) as f32
        };
        self.code.update(cx, |s, cx| {
            // the cursor's line stays where it is, or when that is out of view the first one
            let line = s.cursor_position().line as usize;
            let view = s.line_height().zip(s.visible_row_range());
            let view = view.map(|(height, shown)| {
                let line = if shown.contains(&line) {
                    line
                } else {
                    shown.start
                };
                let at = s.text().line_start_offset(line);
                let down = s.scroll_offset() + point(px(0.0), height * row(s, at));
                (height, at, down)
            });
            let (selected, reversed) = (s.selected_range(), s.is_selection_reversed());
            s.begin_undo_group();
            s.replace_ranges([(region.start..region.start + was.len(), now)], window, cx);
            let selected = follow(selected.start)..follow(selected.end);
            s.set_selected_range_with_direction(selected, reversed, cx);
            s.end_undo_group();
            if let Some((height, at, down)) = view {
                let up = height * row(s, follow(at));
                s.set_scroll_offset(down - point(px(0.0), up), cx);
            }
        });
    }

    /// Source mode: the caret on the pages where the code editor's cursor is, the pages
    /// scrolled to it if it is out of view. A click does so even where the cursor already was
    /// (the pages may have been scrolled away since), and flashes what its line shows.
    pub(super) fn follow_code(&mut self, clicked: bool, cx: &mut Context<Self>) {
        if !self.source_mode {
            return;
        }
        let code = self.code.read(cx);
        // an edit not passed on yet: the cursor is an offset in text the blocks do not have
        if code.text().len() != self.source.len() {
            return;
        }
        let off = code.cursor();
        if clicked || self.caret.as_ref().is_none_or(|c| c.off != off) {
            self.set_caret(off, cx);
        }
        if clicked && let Some((before, after)) = self.source.split_at_checked(off) {
            let start = before.rfind('\n').map_or(0, |i| i + 1);
            let end = after.find('\n').map_or(self.source.len(), |i| off + i);
            self.flash(start..end, false, cx);
        }
    }

    /// Source mode: light `range` up in the code editor (`in_code`) or on the pages, fading out.
    fn flash(&mut self, range: Range<usize>, in_code: bool, cx: &mut Context<Self>) {
        const STEPS: u32 = 8;
        let fade = cx.spawn(async move |this, cx| {
            for left in (0..STEPS).rev() {
                cx.background_executor()
                    .timer(Duration::from_millis(90))
                    .await;
                let lit = this.update(cx, |d, cx| {
                    match d.flash.as_mut() {
                        Some(f) if left > 0 => f.lit = left as f32 / STEPS as f32,
                        _ => d.flash = None,
                    }
                    d.paint_code_flash(cx);
                });
                if lit.is_err() {
                    return;
                }
            }
        });
        self.flash = Some(Flash {
            range,
            in_code,
            lit: 1.0,
            _fade: fade,
        });
        self.paint_code_flash(cx);
    }

    fn paint_code_flash(&mut self, cx: &mut Context<Self>) {
        let lit = match &self.flash {
            Some(f) if f.in_code => vec![
                RangeDecoration::new(f.range.clone())
                    .with_style(RangeDecorationStyle::Fill)
                    .with_color(cx.theme().selection.opacity(f.lit)),
            ],
            _ => vec![],
        };
        self.code_flash.set(lit, cx);
        cx.notify();
    }

    /// Source mode: the flash on page `n`, over the lines of the blocks it lights.
    pub(super) fn render_flash(&self, n: u32, cx: &App) -> Vec<AnyElement> {
        let (r, opacity) = if let Some(r) = &self.reading {
            // Don't scan every block for each offscreen page in long documents.
            if r.is_empty() || !self.images.contains_key(&n) {
                return vec![];
            }
            (r, 0.32)
        } else if let Some(f) = self.flash.as_ref().filter(|f| !f.in_code) {
            (&f.range, f.lit)
        } else {
            return vec![];
        };
        let color = palette::marks(self.dark_pages(cx), cx)
            .match_current
            .opacity(opacity);
        self.blocks
            .iter()
            .filter(|b| {
                (b.range.start < r.end || (r.is_empty() && b.range.start == r.start))
                    && r.start < b.range.end
            })
            .flat_map(|b| &b.rows)
            .filter(|row| row.page == n)
            .map(|row| {
                let [x0, y0, x1, y1] = row.bbox;
                div()
                    .absolute()
                    .left(px(page_px(x0, self.zoom)))
                    .top(px(page_px(y0, self.zoom)))
                    .w(px(page_px(x1 - x0, self.zoom)))
                    .h(px(page_px(y1 - y0, self.zoom)))
                    .bg(color)
                    .into_any_element()
            })
            .collect()
    }

    /// Source mode: a click on the pages puts the code editor's cursor on the source of the
    /// character clicked (a formula, a picture: its block's start).
    pub(super) fn jump_to_source(
        &mut self,
        page: u32,
        pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((x, y, Some(bi))) = self.hit(page, pos) else {
            return;
        };
        let off = self
            .is_text_block(bi)
            .then(|| self.map_of(bi, page))
            .flatten()
            .and_then(|m| m.stop_near(x, y).map(|i| m.stops[i].off))
            .unwrap_or(self.blocks[bi].range.start);
        self.code.update(cx, |s, cx| {
            let shown = s.visible_row_range();
            s.set_selected_range(off..off, cx);
            s.focus(window, cx);
            // gpui-kit scrolls a line out of sight just to the editor's edge, where the jump reads
            // as none: centre it instead
            let line = s.cursor_position().line as usize;
            if let Some(lh) = s.line_height()
                && shown.is_none_or(|r| line <= r.start || line + 1 >= r.end)
            {
                let y = lh * s.display_map().buffer_line_to_display_row(line) as f32;
                let mid = (s.input_bounds().size.height - lh) / 2.;
                s.set_scroll_offset(point(s.scroll_offset().x, (mid - y).min(px(0.))), cx);
            }
        });
        self.set_caret(off, cx);
        let b = &self.blocks[bi].range;
        let lines = b.start..b.start + self.source.get(b.clone()).map_or(0, |s| s.trim_end().len());
        self.flash(lines, true, cx);
    }

    /// One outstanding span query and one trailing query, regardless of typing rate. Edits
    /// themselves still reach rtex immediately.
    pub(super) fn ask_spans(&mut self) {
        let Some(r) = self.rtex.as_mut() else { return };
        if self.spans_pending == 0 {
            r.request_spans();
            self.spans_pending = 1;
        } else {
            self.performance.spans_again = true;
            self.performance.coalesced += 1;
        }
    }

    /// The source offset the user is working at on the pages, for the code editor to open at: the
    /// caret in the box being edited, else the caret, else the selection, else the first block in
    /// view.
    pub(super) fn source_focus(&self, cx: &App) -> Option<usize> {
        if let Some(a) = &self.active {
            let inside = (!a.in_panel()).then(|| self.input.read(cx).cursor());
            // (after what new text is given around it, once there is some)
            let new = a
                .gap
                .as_ref()
                .filter(|g| self.source[a.range.clone()] != g.was);
            let before = new.map_or(0, |g| g.place.before.len());
            return Some(a.range.start + before + inside.unwrap_or(0));
        }
        if let Some(c) = &self.caret {
            return Some(c.off);
        }
        if let Some((lo, _)) = self.selection() {
            return self.blocks.get(lo).map(|b| b.range.start);
        }
        let top = -f32::from(self.scroll.offset().y);
        self.blocks
            .iter()
            .find(|b| {
                b.rows
                    .last()
                    .is_some_and(|r| self.page_y(r.page) + page_px(r.bbox[3], self.zoom) > top)
            })
            .map(|b| b.range.start)
    }

    /// Switch a .tex file between its typeset pages and its source in the code editor.
    pub fn set_source_mode(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if on == self.source_mode || !self.tex {
            return;
        }
        if on {
            self.checkpoint();
            self.drop_blank(cx);
            self.room = None;
            // the pages beside the editor are a preview: no block menu from Visual mode
            self.menu = None;
            // the editor sees the file as edited on the pages, with the caret where editing was
            let at = self.source_focus(cx);
            self.leave(window, cx);
            let text = self.source.clone();
            self.code.update(cx, |s, cx| {
                if s.value().as_ref() != text {
                    s.set_value(text, window, cx);
                }
                if let Some(c) = at {
                    s.set_selected_range(c..c, cx);
                }
                s.focus(window, cx);
            });
            self.code_behind = false;
        } else if self.code.focus_handle(cx).is_focused(window) {
            // the hidden editor keeps focus otherwise, and ⌘S and the other keys reach nothing
            self.focus.focus(window, cx);
        }
        self.source_mode = on;
        cx.notify();
    }

    /// Escape leaves the block; Up on its first line or Down on its last moves to the next one.
    pub(super) fn on_box_key(
        &mut self,
        ks: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active.is_none() || !self.input.focus_handle(cx).is_focused(window) {
            return;
        }
        // the arrows and Escape belong to an open completion menu
        if self.input.read(cx).completion_menu_state().open {
            return;
        }
        let key = ks.key.as_str();
        if key == "escape" {
            let text = self.input.read(cx).value();
            let cancelled = self.new_comment.take().is_some_and(|t| t == text.as_ref());
            self.finish_formula(window, cx);
            if cancelled {
                self.undo(window, cx);
            }
            cx.stop_propagation();
            return;
        }
        // the formula editor has no neighbouring blocks to move to
        if self.active.as_ref().is_some_and(|a| a.in_panel()) {
            return;
        }
        if ks.modifiers.modified() || (key != "up" && key != "down") {
            return;
        }
        let (text, cursor) = self
            .input
            .read_with(cx, |s, _| (s.value().to_string(), s.cursor()));
        let line = text[..cursor.min(text.len())].matches('\n').count();
        let (first, last) = (line == 0, line == text.matches('\n').count());
        let n = self.blocks.len();
        // the preamble sits before block 0 and the trailer after the last block
        let ix = match self.active.as_ref() {
            Some(a) if a.frame => {
                if a.range.start == 0 {
                    -1
                } else {
                    n as i64
                }
            }
            // a box over several blocks leaves from its first (up) or last (down) one
            Some(a) => {
                let r = a.range.clone();
                let covered =
                    |b: &document::Block| b.range.end.min(r.end) > b.range.start.max(r.start);
                let ix = if key == "up" {
                    self.blocks.iter().position(covered)
                } else {
                    self.blocks.iter().rposition(covered)
                };
                let Some(ix) = ix.or_else(|| {
                    let cur = self.active_block()?.range.start;
                    self.blocks.iter().position(|b| b.range.start == cur)
                }) else {
                    return;
                };
                ix as i64
            }
            None => return,
        };
        let target = match key {
            "up" if first => ix - 1,
            "down" if last => ix + 1,
            _ => return,
        };
        // (the preamble is edited in the Document panel: up from the first block goes nowhere)
        if target < 0 || target > n as i64 {
            return;
        }
        if target == n as i64 {
            self.activate_frame("Trailer", 0, window, cx);
        } else if key == "up" {
            let len = self.blocks[target as usize].range.len();
            self.activate(target as usize, len, window, cx);
        } else {
            self.activate(target as usize, 0, window, cx);
        }
        cx.stop_propagation();
    }
}

/// Source mode: the source a click on one side lights up on the other, fading out.
pub(super) struct Flash {
    pub(super) range: Range<usize>,
    /// In the code editor, else on the pages.
    pub(super) in_code: bool,
    /// From 1, just lit, down to 0.
    lit: f32,
    _fade: Task<()>,
}

#[cfg(test)]
mod tests {
    use super::super::insert_menu::tests::doc;
    use super::{Doc, FormatOp, Rope, code_change};
    use crate::document::element::Kind;
    use gpui_kit::component::input::{Redo, Undo};
    use gpui_kit::{
        Context, Entity, Modifiers, TestAppContext, VisualTestContext, Window, point, px, size,
    };

    const PAPER: &str = r"\documentclass{article}
\usepackage{xcolor}
\usepackage{changes}
\begin{document}
\section{One}\label{sec:one}

A cat \added{and a dog}, see \ref{sec:one}.

The middle stays.

A cat \deleted{or two}.
\end{document}
";

    /// `text` in Source mode, its code editor with the keys.
    fn in_source_mode<'a>(
        name: &str,
        text: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Doc>, &'a mut VisualTestContext) {
        let (doc, cx) = doc(&format!("source-{name}"), "One.", cx);
        cx.simulate_resize(size(px(1200.0), px(800.0)));
        cx.update(|window, _| window.activate_window());
        show(&doc, text, cx);
        (doc, cx)
    }

    fn show(doc: &Entity<Doc>, text: &str, cx: &mut VisualTestContext) {
        doc.update_in(cx, |d, w, cx| {
            d.set_source_mode(false, w, cx);
            d.replace(0..d.source.len(), text, cx);
            d.lay_paragraphs();
            d.set_source_mode(true, w, cx);
        });
        put(doc, "middle", cx);
    }

    /// The code editor's cursor before `at`, and the keys there.
    fn put(doc: &Entity<Doc>, at: &str, cx: &mut VisualTestContext) {
        doc.update_in(cx, |d, w, cx| {
            let at = d.source.find(at).unwrap();
            d.code.update(cx, |s, cx| {
                s.set_selected_range(at..at, cx);
                s.focus(w, cx);
            })
        });
        cx.run_until_parked();
    }

    /// The source, which the code editor has too.
    fn text(doc: &Entity<Doc>, cx: &mut VisualTestContext) -> String {
        cx.read(|cx| {
            let d = doc.read(cx);
            assert_eq!(d.code.read(cx).text().to_string(), *d.source);
            d.source.to_string()
        })
    }

    /// Source mode's pages are a preview: however they come to the keys, what is typed goes into
    /// the code, and stays there.
    #[gpui_kit::test]
    fn source_mode_types_in_the_code_alone(cx: &mut TestAppContext) {
        let (doc, cx) = in_source_mode("keys", PAPER, cx);
        let grey = |cx: &mut VisualTestContext| {
            let pages = cx.read(|cx| doc.read(cx).scroll.bounds());
            let at = point(pages.right() - px(12.0), pages.bottom() - px(12.0));
            cx.simulate_click(at, Modifiers::default());
        };
        grey(cx);
        cx.simulate_input("a");
        // as when a dialog over the pages closes
        doc.update_in(cx, |d, w, cx| d.focus.focus(w, cx));
        cx.run_until_parked();
        cx.simulate_input("b");
        // the outline has the keys until its Show in Source
        cx.update(|w, cx| w.blur(cx));
        doc.update_in(cx, |d, w, cx| {
            d.source_at(d.source.find("The ab").unwrap(), w, cx)
        });
        cx.simulate_keystrokes("left");
        cx.simulate_input("c");
        let typed = PAPER.replace("The middle", "cThe abmiddle");
        assert_eq!(text(&doc, cx), typed);

        // nor is a box opened there, which is not shown
        let acts: [fn(&mut Doc, &mut Window, &mut Context<Doc>); 4] = [
            Doc::insert_math,
            Doc::insert_display_math,
            Doc::insert_footnote,
            Doc::insert_comment,
        ];
        for act in acts {
            doc.update_in(cx, |d, w, cx| {
                act(d, w, cx);
                assert!(!d.box_open() && d.status.contains("visual mode"));
            });
        }
        assert_eq!(text(&doc, cx), typed);

        // on Visual mode's pages it takes the keys, as ever
        doc.update_in(cx, |d, w, cx| d.set_source_mode(false, w, cx));
        cx.run_until_parked();
        cx.update(|w, cx| w.blur(cx));
        grey(cx);
        cx.run_until_parked();
        assert!(cx.update(|w, cx| doc.read(cx).focus.is_focused(w)));
    }

    /// What is done to the file beside the code editor is in it at once: ⌘Z there takes it back,
    /// and the next key keeps it.
    #[gpui_kit::test]
    fn an_edit_beside_the_code_stays_at_its_next_key(cx: &mut TestAppContext) {
        type Act = fn(&mut Doc, &mut Window, &mut Context<Doc>);
        fn find(d: &mut Doc, w: &mut Window, cx: &mut Context<Doc>) {
            d.open_find(true, w, cx);
            let f = d.find.as_ref().unwrap();
            let (query, with) = (f.query.clone(), f.with.clone());
            query.update(cx, |s, cx| s.set_text("cat", cx));
            with.update(cx, |s, cx| s.set_text("cow", cx));
            d.refind(cx);
        }
        let acts: &[(&str, Act)] = &[
            ("accept changes", |d, _, cx| {
                d.resolve_changes(true, cx);
            }),
            ("reject changes", |d, _, cx| {
                d.resolve_changes(false, cx);
            }),
            ("track changes", |d, w, cx| d.toggle_tracking("Ann", w, cx)),
            ("margins", |d, _, cx| d.page_field("margin", "30mm", cx)),
            ("load a package", |d, _, cx| d.add_package("booktabs", cx)),
            ("drop a package", |d, _, cx| d.remove_package("xcolor", cx)),
            ("a style", |d, _, cx| {
                d.define_style("mine", &["bold"], cx);
            }),
            ("rename a label", |d, _, cx| {
                let keys: Vec<_> = d.source.match_indices("sec:one").collect();
                let keys: Vec<_> = keys.iter().map(|k| k.0..k.0 + k.1.len()).collect();
                d.replace_ranges(&keys, "sec:uno", cx)
            }),
            ("a label", |d, _, cx| {
                let at = d.source.find("\\section").unwrap();
                d.set_field_at(Kind::Heading, at, "label", "sec:uno", cx)
            }),
            ("replace", |d, w, cx| {
                find(d, w, cx);
                d.replace_current(w, cx);
                d.replace_current(w, cx);
                d.close_find(w, cx)
            }),
            ("replace all", |d, w, cx| {
                find(d, w, cx);
                d.replace_all(cx);
                d.close_find(w, cx)
            }),
            ("a table", |d, _, cx| d.insert_table(2, 2, cx)),
            ("a citation", |d, _, cx| {
                d.insert_citation("knuth", "cite", cx)
            }),
            ("bold", |d, w, cx| {
                d.format(FormatOp::Inline("textbf"), w, cx)
            }),
            ("a bibliography", |d, _, cx| {
                let end = d.source.find("\\end{document}").unwrap();
                let parts = [
                    (0, "% one\n".into()),
                    (end, "\\bibliography{refs}\n".into()),
                ];
                d.insert_parts(&parts, false, cx)
            }),
            ("a review", |d, w, cx| {
                d.review_edit(PAPER, &PAPER.replace("cat", "emu"), w, cx)
            }),
            ("an older version", |d, w, cx| {
                d.restore_version(PAPER, &PAPER.replace("cat", "emu"), w, cx)
            }),
            ("another program", |d, w, cx| {
                d.save(cx);
                let file = d.root.join(&d.path);
                std::fs::write(file, PAPER.replace("cat", "emu, its tail")).unwrap();
                d.check_disk(w, cx)
            }),
            ("the preamble", |d, w, cx| {
                d.type_in_preamble("\n% mine", w, cx);
                d.preamble_left(cx)
            }),
        ];
        let (doc, cx) = in_source_mode("beside", PAPER, cx);
        let (mut lost, mut stuck) = (vec![], vec![]);
        for (what, act) in acts {
            show(&doc, PAPER, cx);
            doc.update_in(cx, |d, w, cx| act(d, w, cx));
            cx.run_until_parked();
            let made = cx.read(|cx| doc.read(cx).source.to_string());
            assert_ne!(made, PAPER, "{what}");
            put(&doc, "middle", cx);
            cx.simulate_input("x");
            let typed = cx.read(|cx| doc.read(cx).source.to_string());
            if typed != made.replace("middle", "xmiddle") {
                lost.push(*what);
                continue;
            }
            cx.dispatch_action(Undo);
            cx.dispatch_action(Undo);
            if text(&doc, cx) != PAPER {
                stuck.push(*what);
                continue;
            }
            cx.dispatch_action(Redo);
            assert_eq!(text(&doc, cx), made, "{what}");
            cx.simulate_input("x");
            assert_eq!(text(&doc, cx).len(), made.len() + 1, "{what}: one cursor");
        }
        let none: Vec<&str> = vec![];
        assert_eq!((lost, stuck), (none.clone(), none));
    }

    /// ⌘Z with the keys elsewhere, or a notice's Undo, takes back what was typed last in the code,
    /// not all there is since Source mode began.
    #[gpui_kit::test]
    fn undo_from_beside_the_code_takes_its_last_step(cx: &mut TestAppContext) {
        let (doc, cx) = in_source_mode("steps", PAPER, cx);
        cx.simulate_input("a");
        put(&doc, "stays", cx);
        cx.simulate_input("b");
        let both = PAPER.replace("middle stays", "amiddle bstays");
        assert_eq!(text(&doc, cx), both);
        cx.update(|w, cx| w.blur(cx));
        doc.update_in(cx, |d, w, cx| d.undo(w, cx));
        assert_eq!(text(&doc, cx), PAPER.replace("middle", "amiddle"));
        cx.update(|w, cx| w.blur(cx));
        doc.update_in(cx, |d, w, cx| d.redo(w, cx));
        assert_eq!(text(&doc, cx), both);
    }

    /// The cursor, or what is selected, stays on its text and where it is in the window when the
    /// file is changed above and below it; and the first line in view does with the cursor
    /// elsewhere.
    #[gpui_kit::test]
    fn an_edit_beside_the_code_moves_nothing_in_view(cx: &mut TestAppContext) {
        let line = |i: usize| format!("Line {i} has a cat.\n\n");
        let body: String = (0..200).map(line).collect();
        let paper = PAPER.replace("The middle", &format!("{body}The middle"));
        let (doc, cx) = in_source_mode("view", &paper, cx);
        let at = |what: &str, cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                let code = doc.read(cx).code.read(cx);
                let at = code.text().to_string().find(what).unwrap();
                let top = code.range_to_bounds(&(at..at)).map(|b| b.top());
                (code.selected_range(), top.expect("in view"))
            })
        };
        let edit = |cx: &mut VisualTestContext| {
            doc.update(cx, |d, cx| {
                // in every tenth line, with a new one after it
                let new = d
                    .source
                    .replace("0 has a cat.", "0 has a dog.\n\nAnd more.");
                d.replace(0..d.source.len(), &new, cx);
            })
        };
        put(&doc, "Line 120 ", cx);
        doc.update(cx, |d, cx| {
            let at = d.source.find("120 has").unwrap();
            d.code.update(cx, |s, cx| {
                s.set_selected_range_with_direction(at..at + 7, true, cx)
            })
        });
        let (was, top) = at("Line 120 ", cx);
        edit(cx);
        let (now, still) = at("Line 120 ", cx);
        assert!(now.start > was.start);
        doc.read_with(cx, |d, cx| {
            assert_eq!(&d.source[now], "120 has");
            assert!(d.code.read(cx).is_selection_reversed());
        });
        assert!((top - still).abs() < px(1.0), "{top:?} -> {still:?}");

        // the cursor left behind by the scrolling
        show(&doc, &paper, cx);
        put(&doc, "Line 3 ", cx);
        let first = doc.update(cx, |d, cx| {
            d.code.update(cx, |s, cx| {
                let down = s.line_height().unwrap() * 150.0;
                s.set_scroll_offset(point(px(0.0), -down), cx);
            });
            d.code.clone()
        });
        cx.run_until_parked();
        let shown = cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let s = first.read(cx);
            let rows = s.visible_row_range().unwrap();
            let text = s.text().to_string();
            let mut lines = text.lines().skip(rows.start);
            lines
                .find(|l| l.starts_with("Line"))
                .unwrap()
                .replace("cat.", "")
        });
        let (_, top) = at(&shown, cx);
        edit(cx);
        let (_, still) = at(&shown, cx);
        assert!(
            (top - still).abs() < px(1.0),
            "{shown}: {top:?} -> {still:?}"
        );
    }

    #[test]
    fn code_changes_keep_multibyte_boundaries_and_unchanged_chunks() {
        let old = "📝 abc 界".repeat(10000);
        for (range, text) in [
            (0..0, "語"),
            (4..old.len(), ""),
            (5000..5000, "🙂"),
            (old.len()..old.len(), "!"),
            (0..old.len(), ""),
            (0..0, ""),
        ] {
            let mut new = old.clone();
            let range = old.floor_char_boundary(range.start)..old.floor_char_boundary(range.end);
            new.replace_range(range, text);
            let (region, change) = code_change(&old, &Rope::from_str(&new));
            let mut actual = old.clone();
            actual.replace_range(region, &change);
            assert_eq!(actual, new);
            assert!(change.len() < 4096);
        }
    }
}
