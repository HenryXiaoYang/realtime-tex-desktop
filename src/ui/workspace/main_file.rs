// What a paper is set up with (its class, title, margins and packages) is in its main file. With
// a chapter open, that file's is what shows and what changes.
use super::*;
use crate::document::{element, main_for, preamble};
use crate::ui::controls::menu;
use beui::dropdown_menu::{MenuRadioGroup, MenuRadioItem};
use std::time::SystemTime;

/// The main file of the open one, while no tab has it.
#[derive(Default)]
pub(super) struct MainFile {
    /// The file it is the main one of.
    of: String,
    path: String,
    read: Option<(Option<SystemTime>, String)>,
}

fn has_setup(doc: &Doc) -> bool {
    preamble::begin_document(&doc.source).is_some()
}

impl Workspace {
    /// Looks up the main file of the open one, before `setup` is asked for: its text is read when
    /// it has changed.
    pub(super) fn find_setup(&mut self, cx: &App) {
        let Some(doc) = self.doc().map(|d| d.read(cx)).filter(|d| !has_setup(d)) else {
            return;
        };
        if self.main.of != doc.path {
            let of = doc.path.clone();
            let path = main_for(&self.root, &of);
            self.main = MainFile {
                of,
                path,
                read: None,
            };
        }
        let file = self.root.join(&self.main.path);
        let stamp = file.metadata().and_then(|m| m.modified()).ok();
        if self.main.read.as_ref().is_none_or(|r| r.0 != stamp) {
            let text = std::fs::read_to_string(file).unwrap_or_default();
            self.main.read = Some((stamp, text));
        }
    }

    /// The file with the document's preamble, and its text; None for a file of no document.
    pub(super) fn setup<'a>(&'a self, cx: &'a App) -> Option<(&'a str, &'a str)> {
        let doc = self.doc()?.read(cx);
        if has_setup(doc) {
            return Some((&doc.path, &doc.source));
        }
        let main = Some(&self.main).filter(|m| m.of == doc.path && m.path != doc.path)?;
        let tab = self.tabs.iter().map(|t| t.read(cx));
        let text = match tab.into_iter().find(|t| t.path == main.path) {
            Some(tab) => &tab.source,
            None => &main.read.as_ref()?.1,
        };
        preamble::begin_document(text)?;
        Some((&main.path, text))
    }

    /// `edit` on the document that has the setup of `doc`: itself, or its main file, in its tab,
    /// opened behind when there is none.
    pub(super) fn change_setup(
        &mut self,
        doc: &Entity<Doc>,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Doc, &mut Context<Doc>),
    ) {
        let path = doc.read(cx).path.clone();
        let main = match has_setup(doc.read(cx)) {
            true => path.clone(),
            false => main_for(&self.root, &path),
        };
        if main == path {
            return doc.update(cx, edit);
        }
        if !self.tabs.iter().any(|t| t.read(cx).path == main) {
            let was = self.active;
            self.open_tab(main.clone(), true, window, cx);
            self.activate(was, cx);
        }
        let Some(tab) = self.tabs.iter().find(|t| t.read(cx).path == main).cloned() else {
            return;
        };
        let changed = tab.update(cx, |d, cx| {
            d.leave(window, cx);
            d.check_disk(window, cx);
            let before = d.source.clone();
            if d.conflict.is_none() {
                edit(d, cx);
            }
            d.source != before
        });
        let said = tab.read(cx).status.clone();
        self.status = match changed {
            true => format!("Changed {main}. Undo it in its tab"),
            false if tab.read(cx).conflict.is_some() => {
                format!("{main} changed on disk. Open it to choose a version")
            }
            false => said,
        };
        cx.notify();
    }

    /// The document's field `key` made `value`.
    pub(super) fn set_page(
        &mut self,
        key: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(doc) = self.doc().cloned() {
            self.change_setup(&doc, window, cx, |d, cx| d.page_field(key, value, cx));
        }
    }

    /// The packages that `doc`, a chapter, needs for what was put into it, loaded by its main
    /// file.
    pub(super) fn load_wanted(
        &mut self,
        doc: &Entity<Doc>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wanted = doc.update(cx, |d, _| std::mem::take(&mut d.wanted));
        if !wanted.is_empty() {
            self.change_setup(doc, window, cx, |d, cx| d.load_packages(&wanted, cx));
        }
    }

    /// A big button of the Layout tab with a menu of `choices` for the document's field `key`, the
    /// one it has now checked. The field's own choices come first; margins may be others too.
    pub(super) fn page_menu(
        &self,
        face: Button,
        key: &'static str,
        choices: &'static [(&'static str, &'static str)],
        cx: &Context<Self>,
    ) -> AnyElement {
        let weak = cx.weak_entity();
        menu(face, move |_, cx| {
            let now = weak.update(cx, |this, cx| {
                this.find_setup(cx);
                let (_, src) = this.setup(cx)?;
                let class = preamble::journal(src).map(str::to_string);
                let fields = element::fields(src, &element::element_at(src, None, 0));
                Some((fields.into_iter().find(|f| f.key == key), class))
            });
            let field = match now.ok().flatten() {
                Some((Some(field), _)) => field,
                Some((None, class)) => {
                    let class = class.unwrap_or_else(|| "the class".into());
                    return vec![MenuLabel::new(format!("Set by {class}")).into()];
                }
                None => return vec![MenuLabel::new("No main file found").into()],
            };
            let choices = match field.input {
                element::Input::Choice(choices) => choices,
                _ => choices.to_vec(),
            };
            let mut value = field.value;
            if key == "margin" {
                // (1in is as wide as 25.4mm)
                let mm = preamble::length_mm(&value);
                let same = |v: &str| {
                    let v = preamble::length_mm(v);
                    mm.zip(v).is_some_and(|(a, b)| (a - b).abs() < 0.06)
                };
                let choice = choices.iter().find(|c| same(c.0));
                value = choice.map_or(value, |c| c.0.into());
            }
            let set = weak.clone();
            // (a value of its own, which none of them is: the empty one would be taken for none)
            let id = |v: &str| format!("{key}={v}");
            let group =
                MenuRadioGroup::new(id(&value))
                    .items(choices.iter().map(|(v, name)| {
                        MenuRadioItem::new(id(v)).label(*name).close_on_select(true)
                    }))
                    .on_change(move |v, window, cx| {
                        let v = v.split_once('=').map_or("", |(_, v)| v).to_string();
                        let _ = set.update(cx, |this, cx| this.set_page(key, &v, window, cx));
                    });
            let mut rows: Vec<MenuEntry> = vec![group.into()];
            if key == "margin" {
                let weak = weak.clone();
                rows.push(MenuSeparator::new().into());
                rows.push(
                    MenuItem::new("custom")
                        .label("Custom…")
                        .on_select(move |window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                // (the document shows where nothing else is at hand)
                                this.with_doc(cx, |d, cx| d.drop_caret(cx));
                                this.show_field("margin", window, cx);
                            });
                        })
                        .into(),
                );
            }
            rows
        })
        .into_any_element()
    }
}
