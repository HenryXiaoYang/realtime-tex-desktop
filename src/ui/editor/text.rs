// The file's text and its undo steps. The text is read everywhere, as a string, and changed in one
// place, `Doc::replace`, which tells rtex, the blocks, the caret, the outline and auto-save.
use super::*;
use gpui_kit::component::input::{Redo, Undo};
use std::ops::Deref;

/// How many undo steps are kept.
const STEPS: usize = 200;

#[derive(Debug, Default)]
pub struct Source {
    text: String,
    /// The text before each edit made on the pages (a source box, a menu action), for ⌘Z
    /// outside the box; the box and Source mode have their own undo while focused.
    undo: Vec<String>,
    redo: Vec<String>,
    /// What the last edit made: the bytes it wrote.
    last_edit: Range<usize>,
}

impl Deref for Source {
    type Target = String;
    fn deref(&self) -> &String {
        &self.text
    }
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.text.fmt(f)
    }
}

impl<T: ?Sized> PartialEq<T> for Source
where
    String: PartialEq<T>,
{
    fn eq(&self, other: &T) -> bool {
        self.text == *other
    }
}

impl Source {
    /// The text of a file just read.
    pub(super) fn opened(text: String) -> Self {
        Self {
            text,
            ..Default::default()
        }
    }

    /// The bytes the last edit wrote.
    pub(super) fn last_edit(&self) -> Range<usize> {
        self.last_edit.clone()
    }

    /// The last edit is said to have written `range`: with it, what Track Changes put round it.
    pub(super) fn wrote(&mut self, range: Range<usize>) {
        self.last_edit = range;
    }

    /// The last step, back to `text`, made part of the one before it, if that goes further back.
    pub(super) fn join_last_step(&mut self, text: &str) {
        if let [.., before, last] = &self.undo[..]
            && last == text
            && before != text
        {
            self.undo.pop();
        }
    }

    fn step_to(&mut self, before: String) {
        if self.undo.last() != Some(&before) {
            self.undo.push(before);
            if self.undo.len() > STEPS {
                self.undo.remove(0);
            }
        }
    }
}

#[cfg(test)]
impl Source {
    pub(super) fn steps(&self) -> &[String] {
        &self.undo
    }

    pub(super) fn undone(&self) -> &[String] {
        &self.redo
    }

    pub(super) fn set_steps(&mut self, undo: Vec<String>, redo: Vec<String>) {
        (self.undo, self.redo) = (undo, redo);
    }
}

impl Doc {
    /// Remember the source as it is before an edit.
    pub(super) fn checkpoint(&mut self) {
        self.source.step_to(self.source.text.clone());
    }

    /// A new undo step for an edit that is not typing.
    pub(super) fn new_step(&mut self) {
        self.checkpoint();
        self.burst.end();
    }

    /// The edits `f` makes as one undo step, whatever steps it makes itself; none when the text
    /// ends as it was.
    pub(super) fn one_step<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.source.text.clone();
        let undo = std::mem::take(&mut self.source.undo);
        let done = f(self);
        self.source.undo = undo;
        if self.source.text != before {
            self.source.step_to(before);
        }
        done
    }

    /// The same, but when `f` says that its edits are refused, the text, the undo steps and what
    /// can be redone are as before.
    pub(super) fn one_step_or_none(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Self, &mut Context<Self>) -> bool,
    ) -> bool {
        let (before, redo) = (self.source.text.clone(), self.source.redo.clone());
        let done = self.one_step(|d| {
            let done = f(d, cx);
            if !done {
                d.replace(0..d.source.len(), &before, cx);
            }
            done
        });
        if !done {
            self.source.redo = redo;
        }
        done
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
        let Some(old) = self.source.text.get(region.clone()) else {
            return false;
        };
        if old == new {
            return false;
        }
        // a new edit ends the redo history (undo and redo put theirs back)
        self.source.redo.clear();
        // what is held over the pages was about the blocks as they were
        self.hover = None;
        self.insert_menu = None;
        // the selection is offsets: keep it on its blocks across edits before them
        let shift = |o: usize| {
            if o >= region.end {
                Some(o + new.len() - old.len())
            } else {
                (o <= region.start).then_some(o)
            }
        };
        if let Some((a, h)) = self.selected {
            self.selected = shift(a).zip(shift(h));
        }
        if let Some(m) = self.menu.as_mut() {
            m.at = m.at.and_then(shift);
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
            self.unanswered += 1;
            self.edited_at = Instant::now();
            self.ask_spans();
            self.refresh_saved_later(cx);
        }
        let shifted = self.blocks.follow(&self.source, start..end, text);
        let defer_outline = self.source.len() >= 128 * 1024
            && !self.source[start..end].contains(['\\', '{', '}', '%', '\n'])
            && !text.contains(['\\', '{', '}', '%', '\n']);
        let mv = |o: usize| o + text.len() - (end - start);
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
        self.source.last_edit = start..start + text.len();
        self.source.text.replace_range(start..end, text);
        if numbers::brings_numbers(&self.source, self.source.last_edit.clone()) {
            self.run_after_edits(cx);
        }
        if !shifted {
            self.blocks.rebuild(&self.source, &self.preview);
        }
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
        self.code_behind = true;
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

    /// Back to the source before the last edit (⌘Z with no editor focused).
    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.source_mode {
            return self.step_in_code(Undo, window, cx);
        }
        if self.in_blank() {
            return self.drop_blank(cx);
        }
        // a box opened without a change left a checkpoint equal to now
        while self.source.undo.last() == Some(&self.source.text) {
            self.source.undo.pop();
        }
        let Some(prev) = self.source.undo.pop() else {
            return;
        };
        self.leave(window, cx);
        let mut redo = std::mem::take(&mut self.source.redo);
        redo.push(self.source.clone());
        self.replace(0..self.source.len(), &prev, cx);
        self.source.redo = redo;
        self.room = None;
        self.after_history();
    }

    pub fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.source_mode {
            return self.step_in_code(Redo, window, cx);
        }
        let Some(next) = self.source.redo.pop() else {
            return;
        };
        self.leave(window, cx);
        self.source.undo.push(self.source.clone());
        let redo = std::mem::take(&mut self.source.redo);
        self.replace(0..self.source.len(), &next, cx);
        self.source.redo = redo;
        self.after_history();
    }

    /// Source mode's steps are the code editor's own: what is typed there makes none here, where the
    /// last one is from before all of it.
    fn step_in_code(&mut self, step: impl Action, window: &mut Window, cx: &mut Context<Self>) {
        self.take_focus(window, cx);
        window.dispatch_action(Box::new(step), cx);
    }

    /// After undo or redo: the caret at the end of what changed, or where it was when only the
    /// preamble did; a new typing step.
    fn after_history(&mut self) {
        self.burst.end();
        let end = self.source.last_edit.end.min(self.source.len());
        let body = document::preamble::begin_document(&self.source)
            .map_or(0, |at| at + "\\begin{document}".len());
        if let Some(c) = self.caret.as_mut() {
            if body <= end {
                c.off = document::caret::text_place(&self.source, end);
            }
            c.anchor = None;
            c.goal_x = None;
        }
    }
}
