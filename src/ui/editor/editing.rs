// Editing a block as source: opening the box over its lines (or at an insert spot), typing in it,
// sending the edits to rtex, undo, and leaving it.
use super::*;
use gpui_kit::component::input::Rope;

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
        self.selected = None;
        let b = &self.blocks[ix];
        self.active = Some(Active::new(b.span, b.range.clone(), false, None));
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
        if !self.spans.iter().any(|s| s.kind == kind) {
            return;
        }
        self.checkpoint();
        let Some(sp) = self.spans.iter().find(|s| s.kind == kind) else {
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

    /// `text` (source; the caret at its MARK, or after it) in a new paragraph at `spot`, in the
    /// source box; without any, an empty paragraph there to type in on the page.
    pub(super) fn insert_at(
        &mut self,
        spot: Spot,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.to_string();
        self.at_spot(spot, window, cx, move |d, window, cx| {
            if !text.is_empty() {
                d.edit_tex_at_caret(&text, window, cx);
            }
        });
    }

    /// Remember the source as it is before an edit.
    pub(super) fn checkpoint(&mut self) {
        if self.undo.last() != Some(&self.source) {
            self.undo.push(self.source.clone());
            if self.undo.len() > 200 {
                self.undo.remove(0);
            }
        }
    }

    /// Back to the source before the last edit (⌘Z with no editor focused).
    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_blank() {
            return self.drop_blank(cx);
        }
        // a box opened without a change left a checkpoint equal to now
        while self.undo.last() == Some(&self.source) {
            self.undo.pop();
        }
        let Some(prev) = self.undo.pop() else { return };
        self.leave(window, cx);
        let mut redo = std::mem::take(&mut self.redo);
        redo.push(self.source.clone());
        self.replace(0..self.source.len(), &prev, cx);
        self.redo = redo;
        self.room = None;
        self.after_history();
    }

    pub fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = self.redo.pop() else { return };
        self.leave(window, cx);
        self.undo.push(self.source.clone());
        let redo = std::mem::take(&mut self.redo);
        self.replace(0..self.source.len(), &next, cx);
        self.redo = redo;
        self.after_history();
    }

    /// After undo or redo: the caret at the end of what changed, a new typing step.
    fn after_history(&mut self) {
        self.typing = None;
        self.overlay = None;
        let end = self.last_edit.end.min(self.source.len());
        if let Some(c) = self.caret.as_mut() {
            c.off = end;
            c.anchor = None;
            c.goal_x = None;
        }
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
        if let Some((old, ..)) = self.live.take() {
            let _ = window.drop_image(old);
        }
        self.render_live(window, cx);
        cx.notify();
    }

    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_box(window, cx);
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
        if let Some((old, ..)) = self.live.take() {
            let _ = window.drop_image(old);
        }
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

    /// rtex's first reply, before any edit, says what revision its count began at.
    pub(super) fn note_revision(&mut self, rev: u64) {
        if self.first_revision.is_none() && self.edits_sent == 0 {
            self.first_revision = Some(rev);
        }
    }

    pub(super) fn on_code(&mut self, cx: &mut Context<Self>) {
        let (region, new) = code_change(&self.source, self.code.read(cx).text());
        self.replace(region, &new, cx);
        self.follow_code(false, cx);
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

    /// Make `source[region]` read `new`, telling rtex only the changed bytes so it keeps the span
    /// (and its id) of the edited block. False when nothing changed.
    pub(super) fn replace(
        &mut self,
        region: Range<usize>,
        new: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        // a range from an out-of-date layout: never cut the source at a wrong place
        let Some(old) = self.source.get(region.clone()) else {
            return false;
        };
        if old == new {
            return false;
        }
        // a new edit ends the redo history (undo and redo put theirs back)
        self.redo.clear();
        // what is held over the pages was about the blocks as they were
        self.hover = None;
        self.insert_menu = None;
        // the selection is offsets: keep it on its blocks across edits before them
        if let Some((a, h)) = self.selected {
            let shift = |o: usize| {
                if o >= region.end {
                    Some(o + new.len() - old.len())
                } else {
                    (o <= region.start).then_some(o)
                }
            };
            self.selected = shift(a).zip(shift(h));
        }
        let p = old
            .char_indices()
            .zip(new.chars())
            .find(|((_, a), b)| a != b)
            .map_or(old.len().min(new.len()), |((i, _), _)| i);
        let max_s = (old.len() - p).min(new.len() - p);
        let mut s = old
            .bytes()
            .rev()
            .zip(new.bytes().rev())
            .take(max_s)
            .take_while(|(a, b)| a == b)
            .count();
        while !old.is_char_boundary(old.len() - s) || !new.is_char_boundary(new.len() - s) {
            s -= 1;
        }
        let (start, end) = (region.start + p, region.end - s);
        let text = &new[p..new.len() - s];
        if let Some(r) = self.rtex.as_mut() {
            r.edit(start, end, text);
            self.edits_sent += 1;
            self.edited_at = Instant::now();
            // One outstanding span query and one trailing query, regardless
            // of typing rate. Edits themselves still reach rtex immediately.
            if self.spans_pending == 0 {
                r.request_spans();
                self.spans_pending = 1;
            } else {
                self.performance.spans_again = true;
                self.performance.coalesced += 1;
            }
            self.refresh_saved_later(cx);
        }
        // the spans and the caret follow the edit until rtex's spans come back: the blocks stay
        // on their text, and new text at a block's start or end joins that block
        let shifted = document::shift_blocks(
            &mut self.blocks,
            &self.spans,
            &self.source,
            start..end,
            text,
        );
        let defer_outline = self.source.len() >= 128 * 1024
            && !self.source[start..end].contains(['\\', '{', '}', '%', '\n'])
            && !text.contains(['\\', '{', '}', '%', '\n']);
        let mv = |o: usize| o + text.len() - (end - start);
        let to_next = start == end && self.spans.iter().any(|s| s.range.start == start);
        for sp in &mut self.spans {
            let r = &mut sp.range;
            if r.start > end || (r.start == end && start < end) {
                (r.start, r.end) = (mv(r.start), mv(r.end));
            } else if r.end > start || (r.end == start && !to_next) {
                (r.start, r.end) = (r.start.min(start), mv(r.end.max(end)));
            }
        }
        let follow = |o: usize| {
            if o <= start {
                o
            } else if o >= end {
                mv(o)
            } else {
                start + text.len()
            }
        };
        if let Some(c) = self.caret.as_mut() {
            c.off = follow(c.off);
            c.anchor = c.anchor.map(follow);
            c.blank = None;
        }
        self.last_edit = start..start + text.len();
        self.source.replace_range(start..end, text);
        if !shifted {
            self.blocks = document::blocks(&self.spans, &self.source, &self.preview);
            self.blocks_changed();
        }
        self.maps.borrow_mut().clear();
        self.restart_blink(cx);
        if self.find.is_some() {
            self.refind(cx);
        }
        // Keep navigation targets accurate while typing. On long documents parse
        // titles and numbering once the burst ends, or immediately on structural edits.
        self.outline_task = None;
        if defer_outline {
            for h in &mut self.outline {
                if h.offset >= end {
                    h.offset = mv(h.offset);
                }
            }
            self.outline_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let _ = this.update(cx, |d, cx| {
                    d.refresh_outline();
                    cx.notify();
                });
            }));
        } else {
            self.refresh_outline();
        }
        self.dirty = true;
        self.recovery_due.get_or_insert_with(Instant::now);
        let s = AppSettings::get(cx);
        if s.autosave {
            // restarted by each edit: saves once typing pauses for the delay
            let delay = Duration::from_secs_f64(s.autosave_delay.max(0.5));
            self.autosave = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(delay).await;
                let _ = this.update(cx, |this, cx| this.save(cx));
            }));
        }
        cx.notify();
        true
    }

    /// The source offset the user is working at on the pages, for the code editor to open at: the
    /// caret in the box being edited, else the caret, else the selection, else the first block in
    /// view.
    fn source_focus(&self, cx: &App) -> Option<usize> {
        if let Some(a) = &self.active {
            let inside = (!a.in_panel()).then(|| self.input.read(cx).cursor());
            return Some(a.range.start + inside.unwrap_or(0));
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
            self.menu_target.set(None);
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
    use super::{Rope, code_change};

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
