// Insert → Citation: the sources of the document's .bib files, found by author, year or title.
// Enter puts in the one found; Space (after an arrow) or a click ticks several to put in at once.
use super::*;
use crate::ui::controls::keep_focus;

/// What a picker of sources knows beyond its list.
#[derive(Default)]
pub(super) struct Cite {
    /// The keys ticked, in that order.
    picked: Vec<String>,
    /// Letters were typed since the last tick: Enter takes the source they found as well.
    typed: bool,
    /// The commands for (Author, year) and Author (year), when a package has them.
    commands: Option<[&'static str; 2]>,
    /// Author (year) is chosen.
    textual: bool,
}

/// The commands `packages` give the two forms of a citation.
fn commands(packages: &[String]) -> Option<[&'static str; 2]> {
    let has = |name: &str| packages.iter().any(|p| p == name);
    match () {
        _ if has("biblatex") => Some(["parencite", "textcite"]),
        _ if has("natbib") => Some(["citep", "citet"]),
        _ => None,
    }
}

impl Workspace {
    pub(in crate::ui::workspace) fn open_citation_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.doc().cloned().filter(|_| self.visual(cx)) else {
            return;
        };
        let files = doc.read(cx).files(cx);
        let items = move || {
            let sources = files.bib_entries().into_iter().map(|e| PickItem {
                group: "Sources".into(),
                title: match e.cited() {
                    who if who.is_empty() => e.key.clone().into(),
                    who => who.into(),
                },
                detail: e.title.into(),
                also: format!("{} {}", e.author, e.key),
                value: e.key,
            });
            sources.collect()
        };
        // its value is `command:keys`
        let insert: OnPick = Rc::new(move |value, _, cx| {
            if let Some((command, keys)) = value.split_once(':') {
                doc.update(cx, |d, cx| d.insert_citation(keys, command, cx))
            }
        });
        let picker = Picker::new(
            (
                "Author, year or title",
                "No sources yet. Add one with New Entry or Import DOI.",
            ),
            MatchMode::Words,
            items,
            insert,
            window,
            cx,
        );
        // what the preamble or the class loads
        let mut packages = self.declared(cx);
        let root = self.root.clone();
        let path = self.doc().map(|d| d.read(cx).path.clone());
        let loaded = cx.background_executor().spawn(async move {
            packages.extend(crate::engine::packages::loaded(&root, &path?));
            commands(&packages)
        });
        picker.update(cx, |p, cx| {
            p.cite = Some(Cite::default());
            cx.spawn(async move |p, cx| {
                let commands = loaded.await;
                let _ = p.update(cx, |p, cx| {
                    p.cite.get_or_insert_default().commands = commands;
                    cx.notify();
                });
            })
            .detach();
        });
        let weak = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let new = |id, icon, label, run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                let weak = weak.clone();
                Button::new(id)
                    .ghost()
                    .icon(Icon::default().path(icon))
                    .label(label)
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let weak = weak.clone();
                        window.defer(cx, move |window, cx| {
                            let _ = weak.update(cx, |this, cx| run(this, window, cx));
                        });
                    })
            };
            let chosen = picker.read(cx).sources(cx).len();
            let take = picker.clone();
            dialog
                .title("Insert Citation")
                .w(px(560.0))
                .child(picker.clone())
                .action(new(
                    "cite-new",
                    "icons/book-plus.svg",
                    "New Entry",
                    Self::add_entry,
                ))
                .action(new("cite-doi", "icons/link.svg", "Import DOI", Self::import_doi).mr_auto())
                .action(dialog::cancel("cite-cancel"))
                .action(
                    Button::new("cite-insert")
                        .primary()
                        .label(match chosen {
                            0 | 1 => "Insert".to_string(),
                            n => format!("Insert {n}"),
                        })
                        .disabled(chosen == 0)
                        .on_click(move |_, window, cx| {
                            take.update(cx, |p, cx| p.take_sources(window, cx))
                        }),
                )
        });
    }
}

impl Picker {
    /// The keys that go in now: those ticked, and the one just typed for.
    pub(super) fn sources(&self, cx: &App) -> Vec<String> {
        let Some(cite) = &self.cite else {
            return vec![];
        };
        let mut keys = cite.picked.clone();
        if (keys.is_empty() || cite.typed)
            && let Some(it) = self.matches(cx).get(self.selected)
            && !keys.contains(&it.value)
        {
            keys.push(it.value.clone());
        }
        keys
    }

    pub(super) fn take_sources(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys = self.sources(cx);
        let Some(cite) = self.cite.as_ref().filter(|_| !keys.is_empty()) else {
            return;
        };
        let command = cite
            .commands
            .map_or("cite", |c| c[usize::from(cite.textual)]);
        (self.on_pick)(&format!("{command}:{}", keys.join(",")), window, cx);
        window.close_dialog(cx);
    }

    pub(super) fn typed(&mut self, cx: &App) {
        let some = !self.input.read(cx).text().trim().is_empty();
        if let Some(cite) = &mut self.cite {
            cite.typed = some;
        }
    }

    /// Ticks the source `key`, or takes its tick off. What is typed next is a new search.
    fn tick(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(cite) = &mut self.cite else { return };
        cite.typed = false;
        match cite.picked.iter().position(|k| k == key) {
            Some(at) => _ = cite.picked.remove(at),
            None => cite.picked.push(key.into()),
        }
        self.input.update(cx, |input, cx| input.select_all(cx));
        cx.notify();
    }

    pub(super) fn tick_selected(&mut self, cx: &mut Context<Self>) {
        let key = self.matches(cx).get(self.selected).map(|m| m.value.clone());
        if let Some(key) = key {
            self.tick(&key, cx);
        }
    }

    /// The sources ticked, which a new search may hide: a press takes one off.
    pub(super) fn picked_sources(&self, cx: &mut Context<Self>) -> Option<Div> {
        let picked = &self.cite.as_ref()?.picked;
        let theme = cx.theme().clone();
        let rows = picked.iter().map(|key| {
            let items = self.items.iter().flatten();
            let name = items.into_iter().find(|it| it.value == *key);
            let key = key.clone();
            div()
                .id(SharedString::from(format!("ticked-{key}")))
                .flex()
                .items_center()
                .gap_1()
                .max_w_full()
                .px_2()
                .py_0p5()
                .rounded_full()
                .bg(theme.foreground.opacity(0.09))
                .cursor_pointer()
                .hover(|d| d.bg(theme.foreground.opacity(0.15)))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(name.map_or(key.clone().into(), |it| it.title.clone())),
                )
                .child(Icon::default().path("icons/x.svg").size(px(11.0)))
                .on_click(cx.listener(move |p, _, _, cx| p.tick(&key, cx)))
        });
        (!picked.is_empty())
            .then(|| keep_focus(div().flex().flex_wrap().gap_1p5().text_xs()).children(rows))
    }

    /// A source: who and when, what, and its key. Its box has a tick, and a lighter one when it is
    /// only `going` in with those ticked, as the one that was typed for.
    pub(super) fn source_row(
        &self,
        i: usize,
        it: &PickItem,
        going: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let ticked = self
            .cite
            .as_ref()
            .is_some_and(|c| c.picked.contains(&it.value));
        let key = it.value.clone();
        let line = || div().min_w_0().truncate();
        result(
            ("pick", i),
            format!("{}, {}, {}", it.title, it.detail, it.value),
            i == self.selected,
            cx,
        )
        .when(i == self.selected, |b| {
            b.debug_selector(|| "picker-selected".into())
        })
        .aria_toggled(match ticked {
            true => accesskit::Toggled::True,
            false => accesskit::Toggled::False,
        })
        .flex()
        .items_center()
        .gap_3()
        .py_1p5()
        .child(
            div()
                .flex()
                .flex_none()
                .size_4()
                .items_center()
                .justify_center()
                .rounded(px(5.0))
                .border_1()
                .border_color(theme.foreground.opacity(if ticked { 1.0 } else { 0.45 }))
                .when(ticked, |d| d.bg(theme.foreground))
                .when(ticked || going, |d| {
                    d.child(
                        Icon::default()
                            .path("icons/check.svg")
                            .size(px(12.0))
                            .text_color(match ticked {
                                true => theme.background,
                                false => theme.muted_foreground,
                            }),
                    )
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(line().text_sm().child(it.title.clone()))
                .when(!it.detail.is_empty(), |d| {
                    d.child(
                        line()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(it.detail.clone()),
                    )
                }),
        )
        .child(
            line()
                .max_w(relative(0.35))
                .font_family(beui::font::MONO)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(it.value.clone()),
        )
        // a second press puts in what the first one ticked
        .on_click(cx.listener(move |p, ev: &ClickEvent, window, cx| {
            p.selected = i;
            match ev.click_count() {
                2 => p.take_sources(window, cx),
                _ => p.tick(&key, cx),
            }
        }))
    }

    /// The two forms of a citation, where the document has both, and the keys of the list.
    pub(super) fn cite_foot(&self, cx: &mut Context<Self>) -> Option<Div> {
        let cite = self.cite.as_ref()?;
        let theme = cx.theme().clone();
        let weak = cx.entity().downgrade();
        let forms = cite.commands.map(|_| {
            let segments = widgets::segmented(
                "cite-form",
                &[
                    ("paren", None, "(Author, year)"),
                    ("text", None, "Author (year)"),
                ],
                if cite.textual { "text" } else { "paren" },
                Rc::new(move |form, _, cx| {
                    let _ = weak.update(cx, |p, cx| {
                        p.cite.get_or_insert_default().textual = form == "text";
                        cx.notify();
                    });
                }),
            );
            keep_focus(div().child(segments)).on_key_down(cx.listener(
                |p, ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "enter" {
                        cx.stop_propagation();
                        p.take_sources(window, cx);
                    }
                },
            ))
        });
        let keys = [
            (&["↑", "↓"][..], "Move"),
            (&["Space"], "Tick several"),
            (&["↵"], "Insert"),
        ];
        Some(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .children(keys.map(|(keys, what)| commands::hint(keys, what, &theme))),
                )
                .children(forms),
        )
    }
}
