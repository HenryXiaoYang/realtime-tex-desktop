// The sidebar on the right: the settings of the element at the caret or selected (a figure, a
// table, a heading, an equation, a list; the document when nothing is), its common ones first
// and the rest under Advanced. Changes apply as they are made (a text field's a moment after
// typing stops). It shows unless closed (⌘⌥\ or its ×), which is remembered.
use super::*;
use crate::document::element::{self, Field, Input as FieldInput, Kind};
use crate::ui::controls::{OwnSize, small_select};
use crate::ui::tab;
use beui::collapsible::{Collapsible, CollapsibleContent, CollapsibleTrigger};
use beui::select::SelectItem;
use beui::switch::Switch;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis};
use std::collections::HashMap;
use std::time::Duration;

/// The sidebar's own state: its text fields, for the element they were filled for.
#[derive(Default)]
pub struct Inspector {
    inputs: HashMap<&'static str, Entity<TextField>>,
    /// The element the fields were last filled from: its kind and where it starts.
    shown: Option<(Kind, usize)>,
    advanced: bool,
    /// A field's change waiting for typing to stop, by field: one per field, so typing in a
    /// second field does not drop the first one's.
    pending: HashMap<&'static str, Task<()>>,
    /// The label being typed, and what it is for. It waits for Enter or for the keys to go
    /// elsewhere, as references may have to change with it.
    label: Option<(Entity<Doc>, (Kind, usize), String)>,
    /// What is wrong with what a field holds, by field, shown under it.
    hints: HashMap<&'static str, SharedString>,
    /// The field that adds a package (the document's settings).
    pub(super) new_package: Option<Entity<TextField>>,
    scroll: ScrollHandle,
    pub(super) _subs: Vec<Subscription>,
}

#[cfg(test)]
impl Inspector {
    /// What the field for `key` holds.
    pub(super) fn typed(&self, key: &str, cx: &App) -> Option<String> {
        Some(self.inputs.get(key)?.read(cx).text().to_string())
    }
}

/// The icon of an element's kind, beside its name.
fn kind_icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Figure | Kind::Image => "icons/image.svg",
        Kind::Table => "icons/table.svg",
        Kind::Heading => "icons/heading.svg",
        Kind::Equation => "icons/sigma.svg",
        Kind::List => "icons/list.svg",
        Kind::Document => "icons/file-text.svg",
    }
}

impl Workspace {
    pub(super) fn inspector_visible(&self, cx: &App) -> bool {
        !settings::AppSettings::get(cx).inspector_closed && self.visual(cx)
    }

    /// The sidebar shown, in the terminal's place too, with the keys in the first text field of
    /// the element at hand.
    pub(super) fn show_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_mode = false;
        if self.terminal_open {
            self.close_terminal(window, cx);
        }
        // (narrow or not: a wide window takes it back)
        self.fit.right_anyway = true;
        if settings::AppSettings::get(cx).inspector_closed {
            settings::AppSettings::set(cx, |s| s.inspector_closed = false);
        }
        self.inspector.shown = None;
        let fields = self.doc().map(|d| d.read(cx).element_fields().1);
        let first = fields
            .into_iter()
            .flatten()
            .find(|f| !f.advanced && matches!(f.input, FieldInput::Text | FieldInput::Number));
        if let Some(f) = first {
            let input = self.inspector_input(f.key, window, cx);
            crate::ui::controls::focus(&input, window, cx);
        }
        cx.notify();
    }

    /// The sidebar for the open document.
    pub(super) fn render_inspector(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(doc) = self.doc().cloned() else {
            return div().into_any_element();
        };
        let (el, fields) = doc.read(cx).element_fields();
        // other element: its values into the text fields (not while one is being typed in)
        let id = (el.kind, el.range.start);
        let refill = self.inspector.shown != Some(id);
        if refill {
            self.inspector.hints.clear();
        }
        self.inspector.shown = Some(id);
        for f in fields
            .iter()
            .filter(|f| matches!(f.input, FieldInput::Text | FieldInput::Number))
        {
            let input = self.inspector_input(f.key, window, cx);
            let focused = input.focus_handle(cx).is_focused(window);
            // (what is not applied yet stays, and what is wrong, to be put right)
            let kept = focused
                || self.inspector.pending.contains_key(f.key)
                || self.inspector.hints.contains_key(f.key)
                || (f.key == "label" && self.inspector.label.is_some());
            if refill || (!kept && input.read(cx).text() != f.value) {
                let v = f.value.clone();
                input.update(cx, |s, cx| s.set_text(v, cx));
            }
        }
        let advanced = self.inspector.advanced;
        let document = el.kind == Kind::Document;
        let (common, more): (Vec<&Field>, Vec<&Field>) = fields
            .iter()
            .filter(|f| !(document && page_setup::MARGIN_KEYS.contains(&f.key)))
            .partition(|f| !f.advanced);
        let mut body = div().flex().flex_col().gap_3().p_3();
        for f in common {
            body = body.child(self.inspector_field(f, cx));
        }
        if document {
            body = body
                .child(self.page_setup(&fields, cx))
                .child(self.package_list(window, cx))
                .children(self.preamble_source(window, cx));
        }
        if !more.is_empty() {
            let fields = more.into_iter().map(|f| self.inspector_field(f, cx));
            // a press beside the controls, or on the name, leaves the keys where they are
            let keep = |area: Div| {
                area.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            };
            let fields = keep(div().flex().flex_col().gap_3().pt_2()).children(fields);
            let trigger = CollapsibleTrigger::new()
                .label("Advanced")
                .indicator(true)
                .child(keep(div().absolute().inset_0()))
                .min_h(px(28.0))
                .py_1();
            // its padding pulled out, so its name stays flush with the fields' labels
            body = body.child(
                div().mx(px(-12.0)).child(tab::seen(
                    "advanced",
                    Collapsible::new("inspector-advanced")
                        .open(advanced)
                        .on_open_change(cx.processor(|this, open: bool, _, cx| {
                            this.inspector.advanced = open;
                            cx.notify();
                        }))
                        .trigger(trigger)
                        .content(CollapsibleContent::new().px_3().child(fields)),
                )),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h_9()
                    .debug_selector(|| "inspector-header".into())
                    .px_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                Icon::default()
                                    .path(kind_icon(el.kind))
                                    .size(px(14.0))
                                    .text_color(theme.muted_foreground),
                            )
                            .child(el.kind.title()),
                    )
                    .child(
                        Button::new("inspector-close")
                            .icon(Icon::default().path("icons/x.svg"))
                            .ghost()
                            .xsmall()
                            .debug_selector(|| "inspector-close".into())
                            .aside()
                            .tip("Hide the sidebar (⌘⌥\\)")
                            .on_click(cx.listener(|this, _, w, cx| this.toggle_right(w, cx))),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("inspector-body")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.inspector.scroll)
                            .reveals_in(&self.inspector.scroll)
                            .child(body),
                    )
                    .child(Scrollbar::new(&self.inspector.scroll).axis(ScrollbarAxis::Vertical)),
            )
            .into_any_element()
    }

    /// The text field for `key`, made the first time, applying what is typed a moment after
    /// typing stops.
    fn inspector_input(
        &mut self,
        key: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextField> {
        if let Some(i) = self.inspector.inputs.get(key) {
            return i.clone();
        }
        let input = cx.new(|cx| TextField::new(window, cx));
        let sub = cx.subscribe_in(
            &input,
            window,
            move |this, input, ev: &FieldEvent, window, cx| {
                // (another app in front leaves the keys here)
                let left = matches!(ev, FieldEvent::Blur) && window.is_window_active();
                if key == "label" && (left || matches!(ev, FieldEvent::Submit)) {
                    this.apply_label(window, cx);
                }
                // Tab applies it at once, as Enter does
                let tabbed = left && tab::by_tab() && this.inspector.pending.contains_key(key);
                if !tabbed && !matches!(ev, FieldEvent::Change | FieldEvent::Submit) {
                    return;
                }
                // only what the user typed: a refill is not focused
                if !left && !input.focus_handle(cx).is_focused(window) {
                    return;
                }
                let value = input.read(cx).text().to_string();
                let kind_now = this.doc().map(|d| d.read(cx).element().kind);
                let hint = kind_now.and_then(|k| element::hint(k, key, &value));
                let label = key == "label" && kind_now != Some(Kind::List);
                if label && matches!(ev, FieldEvent::Submit) {
                    return;
                }
                let had = match hint {
                    Some(h) => this.inspector.hints.insert(key, h.into()).is_some(),
                    None => this.inspector.hints.remove(key).is_some(),
                };
                if hint.is_some() || had {
                    cx.notify();
                }
                if hint.is_some() {
                    this.inspector.pending.remove(key);
                    if label {
                        this.inspector.label = None;
                    }
                    return;
                }
                // the document and element it was typed for (the user may switch tabs or move the caret before it applies)
                let Some((target_doc, kind, start)) = this.doc().map(|d| {
                    let el = d.read(cx).element();
                    (d.clone(), el.kind, el.range.start)
                }) else {
                    return;
                };
                if label {
                    this.inspector.label = Some((target_doc, (kind, start), value));
                    return;
                }
                let delay = if tabbed || matches!(ev, FieldEvent::Submit) {
                    0
                } else {
                    400
                };
                let task = cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(delay))
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.inspector.pending.remove(key);
                        if this
                            .tabs
                            .iter()
                            .any(|d| d.entity_id() == target_doc.entity_id())
                        {
                            target_doc
                                .update(cx, |d, cx| d.set_field_at(kind, start, key, &value, cx));
                        }
                    });
                });
                this.inspector.pending.insert(key, task);
            },
        );
        self.inspector._subs.push(sub);
        self.inspector.inputs.insert(key, input.clone());
        input
    }

    /// The label typed goes in, or says why not: under its field, or in the status bar once that
    /// shows another element.
    pub(in crate::ui) fn apply_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((doc, at, label)) = self.inspector.label.take() else {
            return;
        };
        if !self.tabs.contains(&doc) {
            return;
        }
        let Err(why) = self.set_label(&doc, at, &label, window, cx) else {
            return;
        };
        if self.doc() == Some(&doc) && self.inspector.shown == Some(at) {
            self.inspector.hints.insert("label", why);
        } else {
            self.status = format!("Label “{}” not set. {why}", label.trim());
        }
        cx.notify();
    }

    /// One field: its label over its control.
    pub(super) fn inspector_field(&self, f: &Field, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let key = f.key;
        let set = {
            let weak = cx.entity().downgrade();
            Rc::new(move |v: &'static str, _: &mut Window, cx: &mut App| {
                let _ = weak.update(cx, |this, cx| {
                    this.with_doc(cx, |d, cx| d.set_element_field(key, v, cx));
                });
            })
        };
        let control: AnyElement = match &f.input {
            FieldInput::Choice(_) if key == "align" => widgets::segmented(
                "insp-align",
                &[
                    ("left", Some("icons/text-align-start.svg"), "Left"),
                    ("center", Some("icons/text-align-center.svg"), "Center"),
                    ("right", Some("icons/text-align-end.svg"), "Right"),
                ],
                &f.value,
                set,
            ),
            // a float's placement: each letter on or off
            FieldInput::Text if key == "placement" => {
                let now = f.value.clone();
                let mut row = div().flex().gap_1().tools(key, 1);
                for (i, (c, tip)) in [
                    ('h', "Here"),
                    ('t', "Top of a page"),
                    ('b', "Bottom of a page"),
                    ('p', "A page of floats"),
                    ('!', "Even if it looks bad"),
                ]
                .into_iter()
                .enumerate()
                {
                    let on = now.contains(c);
                    let next: String = if on {
                        now.chars().filter(|x| *x != c).collect()
                    } else {
                        // in LaTeX's order
                        "htbp!"
                            .chars()
                            .filter(|x| *x == c || now.contains(*x))
                            .collect()
                    };
                    row = row.child(
                        Button::new(("insp-place", i))
                            .label(c.to_string())
                            .small()
                            .map(|b| if on { b.primary() } else { b.outline() })
                            .selected(on)
                            .tip(format!("{tip} ({c})"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.with_doc(cx, |d, cx| d.set_element_field(key, &next, cx));
                            })),
                    );
                }
                row.into_any_element()
            }
            FieldInput::Text | FieldInput::Number => match self.inspector.inputs.get(key) {
                Some(i) => small_input(i).aria_label(f.label).into_any_element(),
                None => div().into_any_element(),
            },
            FieldInput::Toggle => {
                let on = f.value == "true";
                let row = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_sm().child(f.label))
                    .child(OwnSize(
                        Switch::new(SharedString::from(format!("insp-{key}")))
                            .aria_label(f.label)
                            .checked(on)
                            .on_change(cx.processor(move |this, on: bool, _, cx| {
                                let v = if on { "true" } else { "false" };
                                this.with_doc(cx, |d, cx| d.set_element_field(key, v, cx));
                            }))
                            .into_any_element(),
                    ));
                return tab::seen(key, row).into_any_element();
            }
            FieldInput::Choice(options) => {
                let weak = cx.entity().downgrade();
                let select = small_select(SharedString::from(format!("insp-{key}")))
                    .aria_label(f.label)
                    .items(options.iter().map(|(v, l)| SelectItem::new(*v).label(*l)))
                    .value(Some(f.value.clone()))
                    .placeholder(f.value.clone())
                    .on_change(move |v, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.with_doc(cx, |d, cx| d.set_element_field(key, v, cx));
                        });
                    });
                tab::list(key, select).into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(f.label),
            )
            .child(control)
            .when_some(self.inspector.hints.get(key), |d, h| {
                d.child(div().text_xs().text_color(theme.danger).child(h.clone()))
            })
            .into_any_element()
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::super::search::tests::{project, untouched};
    use super::{Workspace, settings};
    use crate::ui::controls::focus;
    use crate::ui::dialog::WindowExt as _;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{TestAppContext, VisualTestContext, px, size};

    /// A menu's Settings row shows the sidebar wherever it was, the terminal in its place or the
    /// window too narrow for it, with the keys in the first field.
    #[gpui_kit::test]
    fn settings_show_the_sidebar_in_the_terminals_place(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-settings-row-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tex = "\\documentclass{article}\n\\begin{document}\nOne\n\\end{document}\n";
        std::fs::write(dir.join("main.tex"), tex).unwrap();
        // no rtex: the sidebar alone
        crate::engine::configure("/nonexistent/rtex", "");
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(settings::AppSettings {
                inspector_closed: true,
                ..Default::default()
            });
        });
        let (ws, cx) = cx.add_window_view(|window, cx| {
            Workspace::new(dir.clone(), Some("main.tex".into()), window, cx)
        });
        for width in [1460.0, 800.0] {
            cx.simulate_resize(size(px(width), px(900.0)));
            ws.update(cx, |ws, cx| {
                ws.terminal_open = true;
                cx.notify();
            });
            cx.run_until_parked();
            assert!(cx.read(|cx| !ws.read(cx).fit.right));
            ws.update_in(cx, |ws, window, cx| ws.show_settings(window, cx));
            cx.run_until_parked();
            ws.update_in(cx, |ws, window, cx| {
                assert!(ws.fit.right && !ws.terminal_open, "{width}");
                let mut inputs = ws.inspector.inputs.values();
                assert!(inputs.any(|i| i.read(cx).is_focused(window)), "{width}");
            });
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    const MAIN: &str = r"\documentclass[twocolumn]{revtex4-2}
\usepackage[numbers]{natbib}
\begin{document}
See \ref{fig:a}, \cref{fig:b,fig:a} and \ref{sec:old name}.

\begin{figure}
  \includegraphics{a}
  \caption{A}
  \label{fig:a}
\end{figure}

\begin{figure}
  \includegraphics{b}
  \caption{B}
  \label{fig:b}
\end{figure}

\section{Old}\label{sec:old name}

Autumn, Figure~\ref{fig:a} % \ref{fig:a}

\include{part}
\end{document}
";
    const PART: &str =
        "\\section{Part}\\label{sec:part}\n\nFigure~\\ref{fig:b} and \\ref{sec:part}.\n";

    /// The label of the element at `at` typed over with `new`, with keys to end it.
    fn label(cx: &mut VisualTestContext, ws: &gpui_kit::Entity<super::Workspace>, new: &str) {
        let field = cx.read(|cx| ws.read(cx).inspector.inputs["label"].clone());
        cx.update(|w, cx| focus(&field, w, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes(&crate::ui::keymap::platform_key("cmd-a"));
        if new.is_empty() {
            cx.simulate_keystrokes("backspace");
        } else {
            cx.simulate_input(new);
        }
        // the time after which other fields apply
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
    }

    /// The label being typed as its window closes is not lost.
    #[gpui_kit::test]
    fn a_label_being_typed_goes_in_as_the_window_closes(cx: &mut TestAppContext) {
        let files = [("main.tex", MAIN.as_bytes()), ("part.tex", PART.as_bytes())];
        let dir = project("label-close", &files);
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        cx.update(|w, cx| {
            w.activate_window();
            cx.set_global(crate::ui::projects::Projects::default());
        });
        let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
        // (fig:b has a reference in another file: that waits for its preview, and so does closing)
        for (at, new, closes) in [("{b}", "fig:second", false), ("{a}", "fig:first", true)] {
            doc.update_in(cx, |d, w, cx| {
                d.lay_paragraphs();
                let at = format!("\\includegraphics{at}");
                d.visit_offset(d.source.find(&at).unwrap() + 1, w, cx)
            });
            cx.run_until_parked();
            label(cx, &ws, new);
            let weak = ws.downgrade();
            let closed = cx.update(|w, cx| crate::ui::projects::should_close(&dir, &weak, w, cx));
            assert_eq!(closed, closes, "{new}");
            let source = cx.read(|cx| doc.read(cx).source.clone());
            let renamed = source.contains(&format!("\\label{{{new}}}"));
            assert_eq!(renamed, closes, "{new}");
            if closes {
                assert_eq!(
                    std::fs::read_to_string(dir.join("main.tex")).unwrap(),
                    source
                );
            }
            cx.update(|w, cx| w.close_dialog(cx));
            cx.run_until_parked();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A label changes with every reference to it, on Enter or as its field is left, in one undo
    /// step; not to one there is, nor away from references. Other files wait for the preview.
    #[gpui_kit::test]
    fn a_label_takes_its_references_along(cx: &mut TestAppContext) {
        let dir = project(
            "label",
            &[("main.tex", MAIN.as_bytes()), ("part.tex", PART.as_bytes())],
        );
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        cx.update(|w, _| w.activate_window());
        // (a heading's label is there)
        ws.update(cx, |ws, _| ws.inspector.advanced = true);
        let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
        let to = |cx: &mut VisualTestContext, at: &str| {
            doc.update_in(cx, |d, w, cx| {
                d.lay_paragraphs();
                d.visit_offset(d.source.find(at).unwrap() + 1, w, cx)
            });
            cx.run_until_parked();
        };
        let source = |cx: &mut VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
        let hint = |cx: &mut VisualTestContext| {
            cx.read(|cx| ws.read(cx).inspector.hints.get("label").cloned())
        };
        let shown = |cx: &mut VisualTestContext| {
            cx.read(|cx| {
                ws.read(cx).inspector.inputs["label"]
                    .read(cx)
                    .text()
                    .to_string()
            })
        };
        let undo = |cx: &mut VisualTestContext| {
            doc.update_in(cx, |d, w, cx| d.undo(w, cx));
            cx.run_until_parked();
            assert_eq!(source(cx), MAIN);
        };
        let renamed = |old: &str, new: &str| {
            MAIN.replace(old, new)
                .replace(&format!("% \\ref{{{new}}}"), &format!("% \\ref{{{old}}}"))
        };

        for end in ["tab", "enter"] {
            to(cx, "\\includegraphics{a}");
            label(cx, &ws, "fig:first");
            assert_eq!(source(cx), MAIN, "still typing");
            cx.update(|w, cx| w.press(end, cx));
            cx.run_until_parked();
            assert_eq!(source(cx), renamed("fig:a", "fig:first"), "{end}");
            undo(cx);
        }
        // left by a press on the page, where another element is
        to(cx, "\\includegraphics{a}");
        label(cx, &ws, "fig:first");
        to(cx, "Autumn");
        cx.run_until_parked();
        assert_eq!(source(cx), renamed("fig:a", "fig:first"));
        undo(cx);
        // one with a space in it, of a heading
        to(cx, "\\section{Old}");
        label(cx, &ws, "sec:new");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(source(cx), renamed("sec:old name", "sec:new"));
        undo(cx);
        // in use, here or in another file, or needed: it says so, keeps what was typed and does
        // not hold the person there
        for (new, why) in [
            ("fig:b", "Already used in main.tex"),
            ("sec:part", "Already used in part.tex"),
            ("", "Needed by 3 references"),
            ("a,b", "No \\ { } # % ~ $ & ^ or commas"),
        ] {
            to(cx, "\\includegraphics{a}");
            label(cx, &ws, new);
            cx.update(|w, cx| w.press("tab", cx));
            cx.run_until_parked();
            assert_eq!(source(cx), MAIN, "{new}");
            assert_eq!(hint(cx).as_deref(), Some(why));
            assert_eq!(shown(cx), new);
            to(cx, "Autumn");
        }
        // with references in another file, nothing changes until the preview is accepted
        to(cx, "\\includegraphics{b}");
        label(cx, &ws, "fig:second");
        cx.simulate_keystrokes("enter");
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|w, cx| w.simulate_next_frame(cx));
        }
        assert_eq!(source(cx), MAIN);
        let apply = cx.debug_bounds("apply-project").unwrap().center();
        cx.simulate_click(apply, Default::default());
        cx.run_until_parked();
        assert_eq!(source(cx), renamed("fig:b", "fig:second"));
        let part = cx.read(|cx| ws.read(cx).tabs[1].read(cx).source.clone());
        assert_eq!(part, PART.replace("fig:b", "fig:second"));
        undo(cx);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
