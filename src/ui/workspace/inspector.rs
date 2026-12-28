// The sidebar on the right: the settings of the element at the caret or selected (a figure, a
// table, a heading, an equation, a list; the document when nothing is), its common ones first
// and the rest under Advanced. Changes apply as they are made (a text field's a moment after
// typing stops). It shows unless closed (⌘⌥\ or its ×), which is remembered.
use super::*;
use crate::document::element::{self, Field, Input as FieldInput, Kind};
use crate::ui::controls::{OwnSize, small_select};
use beui::collapsible::{Collapsible, CollapsibleContent, CollapsibleTrigger};
use beui::select::SelectItem;
use beui::switch::Switch;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis};
use std::collections::HashMap;
use std::time::Duration;

/// The sidebar's own state: its text fields, for the element they were filled for.
#[derive(Default)]
pub struct Inspector {
    pub(super) inputs: HashMap<&'static str, Entity<TextField>>,
    /// The element the fields were last filled from: its kind and where it starts.
    shown: Option<(Kind, usize)>,
    pub(super) advanced: bool,
    /// A field's change waiting for typing to stop, by field: one per field, so typing in a
    /// second field does not drop the first one's.
    pending: HashMap<&'static str, Task<()>>,
    /// The field that Enter was pressed in.
    entered: Option<&'static str>,
    /// What is wrong with what a field holds, by field, shown under it.
    hints: HashMap<&'static str, &'static str>,
    pub(super) packages: page_setup::Packages,
    pub(super) scroll: ScrollHandle,
    pub(super) pictures: figure_fields::Pictures,
    /// The field to scroll to and give the keys to, and what holds them on the way.
    pub(super) wanted: Option<(&'static str, FocusHandle)>,
    pub(super) _subs: Vec<Subscription>,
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
        let (el, mut fields) = doc.read(cx).element_fields();
        let document = el.kind == Kind::Document;
        if document {
            self.find_setup(cx);
            // a chapter's are its main file's
            fields = self.setup(cx).map_or(vec![], |(_, src)| {
                element::fields(src, &element::element_at(src, None, 0))
            });
        }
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
            // (Enter shows what became of it, 2cm of a 2)
            let entered = self.inspector.entered.take_if(|k| *k == f.key).is_some();
            if refill || ((!focused || entered) && input.read(cx).text() != f.value) {
                let v = f.value.clone();
                input.update(cx, |s, cx| {
                    s.set_text(v, cx);
                    // (a long one shows its beginning)
                    if !focused {
                        s.move_to(0, cx);
                    }
                });
            }
        }
        if let Some(f) = fields.iter().find(|f| f.key == "file") {
            self.look_for_pictures(&f.value, cx);
        }
        let advanced = self.inspector.advanced;
        let (common, more): (Vec<&Field>, Vec<&Field>) = fields
            .iter()
            .filter(|f| !(document && page_setup::MARGIN_KEYS.contains(&f.key)))
            .partition(|f| !f.advanced);
        let mut body = div().flex().flex_col().gap_3().p_3();
        for f in common {
            body = body.child(self.inspector_field(f, &fields, cx));
        }
        if document && fields.is_empty() {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("No main file found"),
            );
        } else if document {
            body = body
                .child(self.page_setup(&fields, cx))
                .child(self.package_list(cx))
                .children(self.preamble_source(window, cx));
        }
        if !more.is_empty() {
            let more = more
                .into_iter()
                .map(|f| self.inspector_field(f, &fields, cx));
            // a press beside the controls, or on the name, leaves the keys where they are
            let keep = |area: Div| {
                area.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            };
            let more = keep(div().flex().flex_col().gap_3().pt_2()).children(more);
            let trigger = CollapsibleTrigger::new()
                .label("Advanced")
                .indicator(true)
                .child(keep(div().absolute().inset_0()))
                .min_h(px(28.0))
                .py_1();
            // its padding pulled out, so its name stays flush with the fields' labels
            body = body.child(
                div().mx(px(-12.0)).child(
                    Collapsible::new("inspector-advanced")
                        .open(advanced)
                        .on_open_change(cx.processor(|this, open: bool, _, cx| {
                            this.inspector.advanced = open;
                            cx.notify();
                        }))
                        .trigger(trigger)
                        .content(CollapsibleContent::new().px_3().child(more)),
                ),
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
                if matches!(ev, FieldEvent::Blur) {
                    input.update(cx, |s, cx| s.move_to(0, cx));
                }
                if !matches!(ev, FieldEvent::Change | FieldEvent::Submit) {
                    return;
                }
                // only what the user typed: a refill is not focused
                if !input.focus_handle(cx).is_focused(window) {
                    return;
                }
                let now = matches!(ev, FieldEvent::Submit);
                this.typed(key, now, window, cx);
            },
        );
        self.inspector._subs.push(sub);
        self.inspector.inputs.insert(key, input.clone());
        input
    }

    /// What field `key` holds goes in, `now` or a moment after typing stops; or its hint shows.
    fn typed(&mut self, key: &'static str, now: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(input), Some(doc)) = (self.inspector.inputs.get(key), self.doc().cloned()) else {
            return;
        };
        let value = input.read(cx).text().to_string();
        // the document and element it was typed for (the user may switch tabs or move the caret
        // before it applies)
        let el = doc.read(cx).element();
        let hint = element::hint(el.kind, key, &value);
        let had = match hint {
            Some(h) => self.inspector.hints.insert(key, h).is_some(),
            None => self.inspector.hints.remove(key).is_some(),
        };
        if hint.is_some() || had {
            cx.notify();
        }
        if hint.is_some() {
            self.inspector.pending.remove(key);
            return;
        }
        let delay = Duration::from_millis(if now { 0 } else { 400 });
        let task = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.inspector.pending.remove(key);
                if !this.tabs.contains(&doc) {
                    return;
                }
                if el.kind == Kind::Document {
                    this.change_setup(&doc, window, cx, |d, cx| d.page_field(key, &value, cx));
                } else {
                    let start = el.range.start;
                    doc.update(cx, |d, cx| d.set_field_at(el.kind, start, key, &value, cx));
                }
                if now {
                    this.inspector.entered = Some(key);
                    cx.notify();
                }
            });
        });
        self.inspector.pending.insert(key, task);
    }

    /// Field `key` of the element at hand made `value`.
    fn set_field(&mut self, key: &str, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        match doc.read(cx).element().kind {
            Kind::Document => self.set_page(key, value, window, cx),
            _ => doc.update(cx, |d, cx| d.set_element_field(key, value, cx)),
        }
    }

    /// The text field of `key`. The arrow keys, and Page Up and Page Down by ten, change a number
    /// or a length in it.
    pub(super) fn field_input(&self, key: &'static str, cx: &mut Context<Self>) -> Div {
        let Some(input) = self.inspector.inputs.get(key) else {
            return div();
        };
        let field = input.clone();
        div()
            .capture_key_down(cx.listener(move |_, ev: &KeyDownEvent, _, cx| {
                let steps = match ev.keystroke.key.as_str() {
                    _ if ev.keystroke.modifiers.modified() => return,
                    "up" => 1.0,
                    "down" => -1.0,
                    "pageup" => 10.0,
                    "pagedown" => -10.0,
                    _ => return,
                };
                if let Some(next) = element::step(key, field.read(cx).text(), steps) {
                    cx.stop_propagation();
                    field.update(cx, |f, cx| {
                        f.set_text(next, cx);
                        cx.emit(FieldEvent::Change);
                    });
                }
            }))
            .child(small_input(input))
    }

    /// One field: its label over its control.
    pub(super) fn inspector_field(
        &self,
        f: &Field,
        fields: &[Field],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let key = f.key;
        let special = self.figure_field(f, fields, cx);
        let control: AnyElement = match &f.input {
            _ if special.is_some() => special.unwrap_or_else(|| div().into_any_element()),
            FieldInput::Text | FieldInput::Number => self.field_input(key, cx).into_any_element(),
            FieldInput::Toggle => {
                let on = f.value == "true";
                return div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_sm().child(f.label))
                    .child(OwnSize(
                        Switch::new(SharedString::from(format!("insp-{key}")))
                            .aria_label(f.label)
                            .checked(on)
                            .on_change(cx.processor(move |this, on: bool, window, cx| {
                                let v = if on { "true" } else { "false" };
                                this.set_field(key, v, window, cx);
                            }))
                            .into_any_element(),
                    ))
                    .into_any_element();
            }
            FieldInput::Choice(options) => {
                // (a journal's class is none of those to choose)
                let own = options.iter().all(|(v, _)| *v != f.value);
                let own = own.then(|| SelectItem::new(f.value.clone()).label(f.value.clone()));
                let weak = cx.entity().downgrade();
                small_select(SharedString::from(format!("insp-{key}")))
                    .aria_label(f.label)
                    .items(own)
                    .items(options.iter().map(|(v, l)| SelectItem::new(*v).label(*l)))
                    .value(Some(f.value.clone()))
                    .placeholder(f.value.clone())
                    .on_change(move |v, window, cx| {
                        let _ = weak.update(cx, |this, cx| this.set_field(key, v, window, cx));
                    })
                    .into_any_element()
            }
        };
        let field = div()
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
                d.child(div().text_xs().text_color(theme.danger).child(*h))
            });
        self.wanted_field(key, field, cx).into_any_element()
    }
}
