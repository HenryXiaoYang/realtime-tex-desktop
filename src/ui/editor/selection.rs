// Selecting whole blocks on the pages and the commands on them: move, copy, cut, delete, duplicate.
use super::*;
use document::caret;

impl Doc {
    /// The block starting at source offset `off` (or containing it).
    pub(super) fn block_at(&self, off: usize) -> Option<usize> {
        self.blocks
            .iter()
            .position(|b| b.range.start == off)
            .or_else(|| self.blocks.iter().position(|b| b.range.contains(&off)))
    }

    /// The selected blocks, first and last index.
    pub(super) fn selection(&self) -> Option<(usize, usize)> {
        let (a, h) = self.selected?;
        let (a, h) = (self.block_at(a)?, self.block_at(h)?);
        Some((a.min(h), a.max(h)))
    }

    /// The selection if it holds block `ix`, else just `ix` (a menu on one of several selected
    /// blocks acts on all of them).
    pub(super) fn selection_with(&self, ix: usize) -> (usize, usize) {
        self.selection()
            .filter(|(lo, hi)| (*lo..=*hi).contains(&ix))
            .unwrap_or((ix, ix))
    }

    pub(super) fn set_selection(&mut self, anchor: usize, head: usize, cx: &mut Context<Self>) {
        let (Some(a), Some(h)) = (self.blocks.get(anchor), self.blocks.get(head)) else {
            return;
        };
        let (first, off) = (a.range.start, h.range.start);
        self.select_blocks(first, off);
        self.scroll_to(off, true, cx);
        cx.notify();
    }

    /// Whole blocks selected instead of a caret: from the one that starts at `anchor` to `head`'s.
    pub(super) fn select_blocks(&mut self, anchor: usize, head: usize) {
        self.picked_block = None;
        self.selected = Some((anchor, head));
        self.caret = None;
    }

    /// No caret and nothing selected on the pages: Return and Escape go to the window.
    pub fn drop_caret(&mut self, cx: &mut Context<Self>) {
        self.caret = None;
        self.selected = None;
        cx.notify();
    }

    pub(super) fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.picked_block = None;
        self.selected = None;
        cx.notify();
    }

    /// Move the selection's head by `step` blocks, keeping its anchor (⇧↑, ⇧↓).
    pub(super) fn extend_selection(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some((a, h)) = self.selected else { return };
        let (Some(a), Some(h)) = (self.block_at(a), self.block_at(h)) else {
            return;
        };
        let Some(h) = h
            .checked_add_signed(step)
            .filter(|h| *h < self.blocks.len())
        else {
            return;
        };
        self.set_selection(a, h, cx);
    }

    /// Source of blocks `lo..=hi` and its range, if the blocks match the source.
    pub(super) fn blocks_source(&self, lo: usize, hi: usize) -> Option<(Range<usize>, String)> {
        if self.spans_pending > 0 || lo > hi {
            return None;
        }
        let r = self.blocks.get(lo)?.range.start..self.blocks.get(hi)?.range.end;
        Some((r.clone(), self.source.get(r)?.to_string()))
    }

    /// Whether the text at source offset `off` is on the pages yet.
    pub fn box_ready(&self, off: usize) -> bool {
        self.block_at(off).is_some()
    }

    /// Edit the block at source offset `off` (an outline heading).
    pub fn edit_at(&mut self, off: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.block_at(off) {
            self.set_source_mode(false, window, cx);
            self.scroll_to(off, true, cx);
            self.activate(ix, 0, window, cx);
        }
    }

    /// Source mode, at the block at source offset `off`.
    pub fn source_at(&mut self, off: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.block_at(off) {
            self.show_in_source(ix, ix, window, cx);
        }
    }

    /// Move blocks `lo..=hi` past the block above (`up`) or below, keeping the space between.
    pub(super) fn move_blocks(&mut self, lo: usize, hi: usize, up: bool, cx: &mut Context<Self>) {
        // swap the runs a and b, a before b
        let (a, b) = if up {
            (lo.wrapping_sub(1)..=lo.wrapping_sub(1), lo..=hi)
        } else {
            (lo..=hi, hi + 1..=hi + 1)
        };
        let (Some((ra, ta)), Some((rb, tb))) = (
            self.blocks_source(*a.start(), *a.end()),
            self.blocks_source(*b.start(), *b.end()),
        ) else {
            return;
        };
        let around = ra.start..rb.end;
        let (Some(was), Some(sep)) = (
            self.source.get(around.clone()),
            self.source.get(ra.end..rb.start),
        ) else {
            return;
        };
        let mut now = format!("{tb}{sep}{ta}");
        let mut moved = if up { 0 } else { tb.len() + sep.len() };
        // over the edge of an environment that would part its `\begin` from its `\end`: the block
        // moved past goes to the other side, and what is between the two stays with the selection
        if !caret::same_unpaired(was, &now) {
            let edge = sep.trim();
            if up {
                now = format!("{edge}\n{tb}\n\n{ta}");
                moved = edge.len() + 1;
            } else {
                let line = self.source[rb.end..].starts_with('\n');
                let end = if line { "" } else { "\n" };
                now = format!("{tb}\n\n{ta}\n{edge}{end}");
                moved = tb.len() + 2;
            }
            // (a group that opens in one paragraph and closes in the other)
            if !caret::same_unpaired(was, &now) {
                self.status = "These paragraphs are in one group and stay in order".into();
                cx.notify();
                return;
            }
        }
        // where the selection's last block starts in it
        let first = if up { rb.start } else { ra.start };
        let last = self.blocks[hi].range.start - first;
        self.checkpoint();
        if self.replace(around.clone(), &now, cx) {
            let moved = around.start + moved;
            self.selected = Some((moved, moved + last));
        }
    }

    /// The source of blocks `lo..=hi`, marked as such for a paste back here.
    pub(super) fn copy_blocks(&self, lo: usize, hi: usize, cx: &mut App) {
        if let Some((r, _)) = self.blocks_source(lo, hi) {
            let t = caret::copied(&self.source, r);
            let tagged = format!("{}{t}", text_selection::BLOCKS_TAG);
            cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(t, tagged));
        }
    }

    /// Remove blocks `lo..=hi` with the blank lines after them; the block after them is
    /// selected.
    pub(super) fn delete_blocks(
        &mut self,
        lo: usize,
        hi: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((r, _)) = self.blocks_source(lo, hi) else {
            return;
        };
        let ws = self.source[r.end..]
            .bytes()
            .take_while(|c| c.is_ascii_whitespace())
            .count();
        let kept = caret::delete_range(&self.source, r.start, r.end).text;
        let end = r.end + if kept.is_empty() { ws } else { 0 };
        self.leave(window, cx);
        self.checkpoint();
        let picture = lo == hi && self.remember_flow_deletion(lo);
        if self.replace(r.start..end, &kept, cx) {
            if picture {
                self.present_together();
                self.run_after_edits(cx);
            }
            self.selected = Some((r.start, r.start));
        }
    }

    /// A copy of blocks `lo..=hi` right after them.
    pub(super) fn duplicate_blocks(&mut self, lo: usize, hi: usize, cx: &mut Context<Self>) {
        let Some((r, _)) = self.blocks_source(lo, hi) else {
            return;
        };
        let t = caret::copied(&self.source, r.clone());
        self.checkpoint();
        self.replace(r.end..r.end, &format!("\n\n{t}"), cx);
    }

    /// Show the file in Source mode with the caret at block `ix`.
    /// Source mode with blocks `lo..=hi` selected in it.
    pub(super) fn show_in_source(
        &mut self,
        lo: usize,
        hi: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((r, _)) = self.blocks_source(lo, hi) else {
            return;
        };
        self.leave(window, cx);
        self.selected = None;
        self.set_source_mode(true, window, cx);
        self.code.update(cx, |s, cx| s.set_selected_range(r, cx));
    }

    /// Edit blocks `lo..=hi` together in one box holding all their source.
    pub(super) fn activate_range(
        &mut self,
        lo: usize,
        hi: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if lo == hi {
            return self.activate(lo, 0, window, cx);
        }
        self.sync_box(true, cx);
        let Some((r, text)) = self.blocks_source(lo, hi) else {
            return;
        };
        self.checkpoint();
        self.open_box(Active::new(self.blocks[lo].span, r, false, None));
        self.edit_in_box(text, 0, window, cx);
    }
}
