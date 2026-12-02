// The sidebar's side of a document: the element at the caret or selected (else the document),
// its fields, and setting one as an undo step, with the packages it needs.
use super::*;
use document::element::{self, Element, Field};
use document::preamble;

impl Doc {
    /// The element the sidebar shows: the selected block's, the caret's, else the document.
    pub fn element(&self) -> Element {
        if self.active.is_none()
            && let Some((lo, _)) = self.selection()
        {
            let b = self.blocks[lo].range.clone();
            return element::element_at(&self.source, Some(b.clone()), b.start);
        }
        let Some(c) = self.caret.as_ref().filter(|_| self.active.is_none()) else {
            return element::element_at(&self.source, None, 0);
        };
        let block = self.block_of(c.off).map(|i| self.blocks[i].range.clone());
        element::element_at(&self.source, block, c.off)
    }

    /// The element and its fields now.
    pub fn element_fields(&self) -> (Element, Vec<Field>) {
        let el = self.element();
        let fields = element::fields(&self.source, &el);
        (el, fields)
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
        let el = if kind == element::Kind::Document {
            element::element_at(&self.source, None, 0)
        } else {
            let Some(b) = self.block_of(start).map(|i| self.blocks[i].range.clone()) else {
                return;
            };
            element::element_at(&self.source, Some(b), (start + 1).min(self.source.len()))
        };
        if el.kind == kind && el.range.start == start {
            self.set_field_of(&el, key, value, cx);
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

    fn set_field_of(&mut self, el: &Element, key: &str, value: &str, cx: &mut Context<Self>) {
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
        let Some(change) = element::set(&self.source, el, key, value) else {
            return;
        };
        if self.source.get(change.range.clone()) == Some(change.text.as_str()) {
            return;
        }
        if checkpoint {
            self.checkpoint();
        }
        self.typing = None;
        self.overlay = None;
        // the selection and caret stay on the element (they follow the edit)
        self.replace(change.range.clone(), &change.text, cx);
        self.add_packages(&change.packages, cx);
        cx.notify();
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
        self.checkpoint();
        self.typing = None;
        self.overlay = None;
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
        if !preamble::is_package_name(name) {
            return;
        }
        self.checkpoint();
        self.typing = None;
        self.overlay = None;
        self.add_packages(&[name], cx);
        cx.notify();
    }

    /// Stop loading package `name`, as an undo step.
    pub fn remove_package(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(change) = preamble::remove_package(&self.source, name) else {
            return;
        };
        self.checkpoint();
        self.typing = None;
        self.overlay = None;
        self.replace(change.range, &change.text, cx);
        cx.notify();
    }
}
