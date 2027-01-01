// The preamble's source, edited in the sidebar's Document panel: the one place the preamble is
// edited. The panel's controls (class, size, paper, margins, packages) change it by command, and
// this editor holds all of it as text, for custom macros and what the controls do not cover. Its
// text goes into the source as it is typed (one undo step for a visit), and takes the source's
// back whenever something else changes it.
use super::*;

impl Doc {
    /// The preamble in the source: its range, from `\documentclass` to the line before
    /// `\begin{document}`, which is not the editor's to delete.
    pub(super) fn preamble_range(&self) -> Option<Range<usize>> {
        let sp = self.blocks.spans().iter().find(|s| s.kind == "Preamble")?;
        let len = self.source.len();
        let start = self.source.floor_char_boundary(sp.range.start.min(len));
        let end = self.source.floor_char_boundary(sp.range.end.min(len));
        if start > end {
            return None;
        }
        let mut r = document::trim(&self.source, start..end);
        const BEGIN: &str = "\\begin{document}";
        if let Some(body) = self.source.get(r.clone())?.strip_suffix(BEGIN) {
            r.end = r.start + body.trim_end().len();
        }
        // Loading tens of KB of generated Lua into the syntax editor on every
        // pointer edit blocks the UI. Keep the managed suffix in Source only;
        // the panel reads and replaces precisely the same user-owned prefix.
        if self.source.contains("% rtd-object ")
            && let Some(begin) = document::preamble::begin_document(&self.source)
            && let Some(start) = document::page_object::managed_suffix(&self.source[..begin])
            && start >= r.start
        {
            r.end = self.source[..start].trim_end().len().max(r.start);
        }
        Some(r)
    }

    /// The panel's editor, and the preamble's text as the source has it now (None before the
    /// pages say where it is).
    pub fn preamble_editor(&self) -> (Entity<EditorState>, Option<String>) {
        let text = self.preamble_range().map(|r| self.source[r].to_string());
        (self.preamble.clone(), text)
    }

    /// The editor takes the source's preamble when something other than the editor changed it,
    /// focused or not: else its next keystroke would write the old preamble back.
    pub fn refresh_preamble_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.preamble_range().map(|r| self.source[r].to_string()) else {
            return;
        };
        if self.preamble_seen.as_ref() == Some(&t) {
            return;
        }
        if self.preamble.read(cx).value().as_ref() != t {
            self.preamble
                .update(cx, |s, cx| s.set_value(t.clone(), window, cx));
        }
        self.preamble_seen = Some(t);
    }

    /// The editor's text into the source, unless (`!force`) a command is still being typed in it
    /// (LaTeX never sees `\\ti`); one undo step for the whole visit.
    pub(super) fn on_preamble(&mut self, force: bool, cx: &mut Context<Self>) {
        let (new, at) = self
            .preamble
            .read_with(cx, |s, _| (s.value().to_string(), s.cursor()));
        if !force && document::caret::unfinished(&new, at) {
            return;
        }
        let Some(range) = self.preamble_range() else {
            return;
        };
        // what the source has already (the editor was just given it): nothing to do
        if self.source[range.clone()] == new {
            return;
        }
        if !self.preamble_step {
            self.checkpoint();
            self.preamble_step = true;
        }
        self.replace(range, &new, cx);
        // as the source reads it back (trimmed): the editor's own change, not one to reload
        self.preamble_seen = self.preamble_range().map(|r| self.source[r].to_string());
    }

    /// The editor lost focus: what is left half typed goes in, and the next change is a new step.
    pub(super) fn preamble_left(&mut self, cx: &mut Context<Self>) {
        self.on_preamble(true, cx);
        self.preamble_step = false;
    }
}
