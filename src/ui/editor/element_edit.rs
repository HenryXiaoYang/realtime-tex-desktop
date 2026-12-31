// The sidebar's side of a document: the element at the caret or selected (else the document),
// its fields, and setting one as an undo step, with the packages it needs.
use super::*;
use document::caret::Item;
use document::element::{self, Element, Field};
use document::preamble;

impl Doc {
    /// The element the sidebar shows: the selected block's, the caret's, else the document.
    pub fn element(&self) -> Element {
        if self.active.is_none()
            && let Some((lo, _)) = self.selection()
        {
            let b = self.blocks[lo].range.clone();
            let item = self.item_at(b.start);
            return element::element_in(&self.source, Some(b.clone()), b.start, item);
        }
        let Some(c) = self.caret.as_ref().filter(|_| self.active.is_none()) else {
            return element::element_at(&self.source, None, 0);
        };
        let block = self.block_of(c.off).map(|i| self.blocks[i].range.clone());
        element::element_in(&self.source, block, c.off, self.item_at(c.off))
    }

    /// The list's item at `off`. A frame asks more than once, and each answer takes reading the
    /// whole source: the last one is kept with the text it is of.
    pub(super) fn item_at(&self, off: usize) -> Option<Item> {
        let mut last = self.last_item.borrow_mut();
        if last.1 != off || self.source != last.0 {
            last.0.clone_from(&self.source);
            (last.1, last.2) = (off, document::caret::item_at(&self.source, off));
        }
        last.2.clone()
    }

    /// The element and its fields now.
    pub fn element_fields(&self) -> (Element, Vec<Field>) {
        let el = self.element();
        let fields = self.fields_of(&el);
        (el, fields)
    }

    /// The fields of `el`, with their values now.
    pub fn fields_of(&self, el: &Element) -> Vec<Field> {
        let mut fields = element::fields(&self.source, el);
        if let Some((cols, now)) = self.table_columns(el) {
            let label = match cols.len() {
                1 => "Column alignment",
                _ => "Alignment of all columns",
            };
            fields.insert(
                fields
                    .iter()
                    .take_while(|f| f.key != "lines")
                    .count()
                    .min(fields.len()),
                Field {
                    key: "columns",
                    label,
                    input: element::Input::Choice(vec![
                        ("l", "Left"),
                        ("c", "Center"),
                        ("r", "Right"),
                    ]),
                    advanced: false,
                    value: now.map_or(String::new(), String::from),
                },
            );
        }
        fields
    }

    /// Whether the element at hand is a float over both columns of the paper.
    pub fn element_spans_both(&self) -> bool {
        let t = &self.source[self.element().range];
        t.starts_with("\\begin{figure*}") || t.starts_with("\\begin{table*}")
    }

    /// Give field `key` of the element at hand `value`, as an undo step.
    pub fn set_element_field(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        let el = self.element();
        self.set_field_of(&el, key, value, cx);
    }

    /// Give field `key` of the element of `kind` starting at `start` `value`: a field typed in
    /// a moment ago, applied after the caret may have moved on to another element.
    pub fn set_field_at(
        &mut self,
        kind: element::Kind,
        start: usize,
        key: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(el) = self.element_from(kind, start) {
            self.set_field_of(&el, key, value, cx);
        }
    }

    /// The element of `kind` starting at `start`, while there is one.
    pub fn element_from(&self, kind: element::Kind, start: usize) -> Option<Element> {
        let el = if kind == element::Kind::Document {
            element::element_at(&self.source, None, 0)
        } else {
            let b = self.blocks[self.block_of(start)?].range.clone();
            element::element_at(&self.source, Some(b), (start + 1).min(self.source.len()))
        };
        (el.kind == kind && el.range.start == start).then_some(el)
    }

    /// `text` in place of each of `ranges`, in their order, as one undo step.
    pub fn replace_ranges(&mut self, ranges: &[Range<usize>], text: &str, cx: &mut Context<Self>) {
        self.new_step();
        // from the last, so that those before it stay where they are
        for r in ranges.iter().rev() {
            self.replace(r.clone(), text, cx);
        }
    }

    /// Several fields of the element at hand, as one undo step.
    pub fn set_element_fields(&mut self, fields: &[(&str, String)], cx: &mut Context<Self>) {
        self.checkpoint();
        for (key, value) in fields {
            let el = self.element();
            self.apply_field(&el, key, value, false, cx);
        }
    }

    pub(super) fn set_field_of(
        &mut self,
        el: &Element,
        key: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) {
        self.apply_field(el, key, value, true, cx);
    }

    fn apply_field(
        &mut self,
        el: &Element,
        key: &str,
        value: &str,
        checkpoint: bool,
        cx: &mut Context<Self>,
    ) {
        let change = match key {
            "columns" => self.align_columns(el, value),
            _ => element::set(&self.source, el, key, value),
        };
        let Some(change) = change else {
            return;
        };
        if self.source.get(change.range.clone()) == Some(change.text.as_str()) {
            return;
        }
        if checkpoint {
            self.checkpoint();
        }
        self.burst.end();
        // the selection and caret stay on the element (they follow the edit)
        self.replace(change.range.clone(), &change.text, cx);
        self.add_packages(&change.packages, cx);
        cx.notify();
    }

    /// How many marked changes (`\added`, `\deleted`, `\replaced`) the document has.
    pub fn marked_changes(&self) -> usize {
        document::review::count(&self.source)
    }

    /// How many marked changes the document has in its title and in its other files.
    fn changes_elsewhere(&self, cx: &App) -> usize {
        let others = self.files(cx).others();
        document::review::count_in_title(&self.source)
            + others
                .iter()
                .map(|t| document::review::count(t) + document::review::count_in_title(t))
                .sum::<usize>()
    }

    /// Every marked change accepted (or rejected), as one undo step; false when there are none.
    pub fn resolve_changes(&mut self, accept: bool, cx: &mut Context<Self>) -> bool {
        // the title's and the other files' are left, which is said
        let left = match self.changes_elsewhere(cx) {
            0 => String::new(),
            n => format!("; {n} in the title or the document’s other files left as they are"),
        };
        let Some(new) = document::review::resolve(&self.source, accept) else {
            self.status = format!("No marked changes in this text{left}");
            cx.notify();
            return false;
        };
        let n = self.marked_changes();
        self.apply_review(&new, cx);
        self.status = format!(
            "{} {n} change{}{left}. Undo (⌘Z) puts {} back",
            if accept { "Accepted" } else { "Rejected" },
            if n == 1 { "" } else { "s" },
            if n == 1 { "it" } else { "them" }
        );
        cx.notify();
        true
    }

    /// The text styles the preamble defines (name, and what each does to its text).
    pub fn styles(&self) -> Vec<(String, String)> {
        document::styles::styles(&self.source)
    }

    /// Why `name` cannot be a new style's name; None when it can.
    pub fn style_name_problem(&self, name: &str) -> Option<&'static str> {
        document::styles::name_problem(&self.source, name, super::complete::known_command)
    }

    /// A style `name` with `looks` written into the preamble, as one undo step; false when the
    /// name or the looks will not do.
    pub fn define_style(&mut self, name: &str, looks: &[&str], cx: &mut Context<Self>) -> bool {
        if self.style_name_problem(name).is_some() {
            return false;
        }
        let Some(change) = document::styles::define(&self.source, name, looks) else {
            return false;
        };
        self.new_step();
        self.replace(change.range, &change.text, cx);
        cx.notify();
        true
    }

    /// The packages the preamble loads.
    pub fn packages(&self) -> Vec<String> {
        preamble::packages(&self.source)
    }

    /// Load package `name` (already loaded: nothing), as an undo step.
    pub fn add_package(&mut self, name: &str, cx: &mut Context<Self>) {
        if crate::engine::packages::is_package_name(name) {
            self.load_packages(&[name.to_string()], cx);
        }
    }

    /// Load those of `names` that are not loaded yet, as one undo step.
    pub fn load_packages(&mut self, names: &[String], cx: &mut Context<Self>) {
        let have = self.packages();
        let names = names.iter().map(String::as_str);
        let new: Vec<&str> = names.filter(|n| !have.iter().any(|h| h == n)).collect();
        if new.is_empty() {
            return;
        }
        self.new_step();
        self.add_packages(&new, cx);
        cx.notify();
    }

    /// Stop loading package `name`, as an undo step.
    pub fn remove_package(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(change) = preamble::remove_package(&self.source, name) else {
            return;
        };
        self.new_step();
        self.replace(change.range, &change.text, cx);
        cx.notify();
    }
}

impl Doc {
    fn apply_review(&mut self, new: &str, cx: &mut Context<Self>) {
        self.new_step();
        // only the span that differs is replaced, so the caret and the view stay where they are
        let old = self.source.clone();
        let mut lo = old
            .bytes()
            .zip(new.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        while !old.is_char_boundary(lo) || !new.is_char_boundary(lo) {
            lo -= 1;
        }
        let mut tail = old[lo..]
            .bytes()
            .rev()
            .zip(new[lo..].bytes().rev())
            .take_while(|(a, b)| a == b)
            .count();
        while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
            tail -= 1;
        }
        self.replace(lo..old.len() - tail, &new[lo..new.len() - tail], cx);
    }

    pub fn review_edit(
        &mut self,
        expected: &str,
        new: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave(w, cx);
        self.check_disk(w, cx);
        if self.source != expected || self.conflict.is_some() {
            self.status = "File changed. Reopen the review before applying this edit.".into();
        } else {
            self.apply_review(new, cx);
            if !self.tex || self.source_mode {
                self.code
                    .update(cx, |s, cx| s.set_value(new.to_owned(), w, cx));
            }
            self.status = "Applied review edit".into();
        }
        cx.notify();
    }

    pub fn review_anchor(&self, cx: &App) -> Range<usize> {
        if let Some(r) = &self.reading {
            if r.is_empty() && r.start == 0 {
                let at = self.reading_offset().unwrap_or(0);
                return at..at;
            }
            return r.clone();
        }
        if !self.tex || self.source_mode {
            return self.code.read(cx).selected_range();
        }
        if let Some(r) = self.selection_range() {
            return r;
        }
        if let Some((lo, hi)) = self.selection()
            && let Some((r, _)) = self.blocks_source(lo, hi)
        {
            return r;
        }
        let at = self
            .caret
            .as_ref()
            .map(|c| c.off)
            .or_else(|| self.reading_offset())
            .unwrap_or(0);
        at..at
    }
}

#[cfg(test)]
impl Doc {
    /// Nothing on the pages, as before rtex's first layout.
    pub fn forget_layout(&mut self) {
        self.blocks = Default::default();
        self.caret = None;
    }

    /// The blocks rtex would give the body: one for each paragraph, nowhere on a page.
    pub fn lay_paragraphs(&mut self) {
        let mut at = preamble::begin_document(&self.source)
            .map_or(0, |b| b + self.source[b..].find('\n').unwrap() + 1);
        let end = self.source.rfind("\\end{document}");
        let body = self.source[at..end.unwrap_or(self.source.len())].to_owned();
        let mut spans = vec![];
        for (i, part) in body.split("\n\n").enumerate() {
            spans.push(crate::engine::Span {
                id: i as u64 + 1,
                range: crate::engine::ByteRange {
                    start: at,
                    end: at + part.len(),
                },
                kind: "Body".into(),
            });
            at += part.len() + 2;
        }
        self.blocks.take_spans(spans);
        self.blocks.rebuild(&self.source, &self.preview);
    }

    /// What waited for them.
    pub fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(held) = self.held.take() {
            held(self, window, cx)
        }
    }

    /// Block `i` selected, as by a click beside its text.
    pub fn select_block(&mut self, i: usize, cx: &mut Context<Self>) {
        self.set_selection(i, i, cx);
    }
}
