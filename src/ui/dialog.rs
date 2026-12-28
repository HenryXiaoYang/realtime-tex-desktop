// What lies over a window: the dialogs, on beui's modal, and its notifications. A dialog is built
// again at each redraw from the closure it was opened with, as the views under it are.
use super::controls::Button;
use beui::ActiveTheme as _;
use beui::animated_toast_stack::{ToastPosition, Toaster};
use beui::center_morph_modal::CenterMorphModal;
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

type Build = Rc<dyn Fn(Dialog, &mut Window, &mut App) -> Dialog>;

/// What a dialog shows.
#[derive(Default)]
pub struct Dialog {
    title: Option<SharedString>,
    description: Option<SharedString>,
    width: Option<Pixels>,
    bare: bool,
    children: Vec<AnyElement>,
    actions: Vec<AnyElement>,
}

impl Dialog {
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }

    pub fn w(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// No padding and no close button: the content is the whole panel.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// A button of the row at its foot.
    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.actions.push(button.into_any_element());
        self
    }
}

impl FluentBuilder for Dialog {}

impl ParentElement for Dialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

struct Open {
    id: usize,
    build: Build,
    /// Closed, it stays for its way out.
    open: bool,
}

/// Each window's dialogs, the last in front.
#[derive(Default)]
struct Dialogs {
    next: usize,
    of: HashMap<WindowId, Vec<Open>>,
}

impl Global for Dialogs {}

/// The dialogs of a window whose view draws [`layers`]. The first control of a new one takes the
/// keys, which go back to where they were as it closes: the caller does not move them.
pub trait WindowExt {
    fn open_dialog(
        &mut self,
        cx: &mut App,
        build: impl Fn(Dialog, &mut Window, &mut App) -> Dialog + 'static,
    );
    /// Closes the dialog in front.
    fn close_dialog(&mut self, cx: &mut App);
    fn has_active_dialog(&mut self, cx: &mut App) -> bool;
}

fn dialogs<'a>(window: &Window, cx: &'a mut App) -> &'a mut Vec<Open> {
    let id = window.window_handle().window_id();
    cx.default_global::<Dialogs>().of.entry(id).or_default()
}

/// What is `gone` closes, and is let go of once it has folded away.
fn close(gone: impl Fn(&Open) -> bool, window: &mut Window, cx: &mut App) {
    for dialog in dialogs(window, cx).iter_mut().filter(|d| gone(d)) {
        dialog.open = false;
    }
    window.refresh();
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let _ = cx.update(|window, cx| dialogs(window, cx).retain(|d| d.open));
        })
        .detach();
}

impl WindowExt for Window {
    fn open_dialog(
        &mut self,
        cx: &mut App,
        build: impl Fn(Dialog, &mut Window, &mut App) -> Dialog + 'static,
    ) {
        let store = cx.default_global::<Dialogs>();
        store.next += 1;
        let id = store.next;
        dialogs(self, cx).push(Open {
            id,
            build: Rc::new(build),
            open: true,
        });
        self.refresh();
    }

    fn close_dialog(&mut self, cx: &mut App) {
        if let Some(id) = dialogs(self, cx).iter().rfind(|d| d.open).map(|d| d.id) {
            close(|d| d.id == id, self, cx);
        }
    }

    fn has_active_dialog(&mut self, cx: &mut App) -> bool {
        dialogs(self, cx).iter().any(|d| d.open)
    }
}

/// A window's dialogs, for the end of its view.
pub fn layers(window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    dialogs(window, cx)
        .iter()
        .map(|d| {
            let (id, build, open) = (d.id, d.build.clone(), d.open);
            Layer { id, build, open }.into_any_element()
        })
        .collect()
}

/// Its content is made once the view that draws it has let go of itself: it may read that view.
#[derive(IntoElement)]
struct Layer {
    id: usize,
    build: Build,
    open: bool,
}

impl RenderOnce for Layer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let dialog = (self.build)(Dialog::default(), window, cx);
        modal(self.id, dialog, self.open)
    }
}

fn modal(id: usize, dialog: Dialog, open: bool) -> CenterMorphModal {
    let bare = dialog.bare;
    CenterMorphModal::new(("dialog", id))
        .open(open)
        .on_open_change(move |open, window, cx| {
            if !open {
                close(|d| d.id == id, window, cx);
            }
        })
        .close_button(!bare)
        .when_some(dialog.title.clone(), |m, title| m.aria_label(title))
        .when_some(dialog.width, |m, width| m.max_w(width))
        .content(move |_, _, cx| {
            let theme = *cx.theme();
            div()
                .flex()
                .flex_col()
                .text_size(px(14.0))
                .line_height(px(20.0))
                .when(!bare, |d| d.gap_4().p_6())
                .children(
                    (dialog.title.is_some() || dialog.description.is_some()).then(|| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            // clear of the close button
                            .pr_8()
                            .children(dialog.title.map(|title| {
                                div()
                                    .text_size(px(17.0))
                                    .line_height(px(24.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title)
                            }))
                            .children(
                                dialog.description.map(|text| {
                                    div().text_color(theme.muted_foreground).child(text)
                                }),
                            )
                    }),
                )
                .children(dialog.children)
                .when(!dialog.actions.is_empty(), |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_end()
                            .gap_2()
                            .children(dialog.actions),
                    )
                })
        })
}

/// The button that closes its dialog.
pub fn cancel(id: &'static str) -> Button {
    Button::new(id)
        .label("Cancel")
        .outline()
        .on_click(|_, window, cx| window.close_dialog(cx))
}

/// The name of a window's notifications: they go to it even while another window is in front.
pub fn toaster_of(window: &Window) -> SharedString {
    format!("{:?}", window.window_handle().window_id()).into()
}

/// A window's notifications, `offset` from its edges.
pub fn toaster(offset: Edges<Pixels>, window: &Window) -> Toaster {
    Toaster::new("toaster")
        .name(toaster_of(window))
        .position(ToastPosition::BottomRight)
        .offset(offset)
        .mobile_offset(offset)
        .expand(true)
        // more than its own 3: the oldest may be a file that could not be saved
        .max_visible(10)
        .close_button(true)
}

/// The root of a window's view: beui's font and colours, the Edit menu's commands for its text
/// fields.
pub fn window_root(cx: &App) -> Div {
    let theme = cx.theme();
    let root = div()
        .relative()
        .size_full()
        .font_family(beui::font::SANS)
        .bg(theme.background)
        .text_color(theme.foreground);
    let root = edit::<Copy>(root, "secondary-c");
    let root = edit::<Cut>(root, "secondary-x");
    let root = edit::<Paste>(root, "secondary-v");
    let root = edit::<SelectAll>(root, "secondary-a");
    let root = edit::<Undo>(root, "secondary-z");
    edit::<Redo>(root, "secondary-shift-z")
}

/// Whether the keys go to a text field.
pub fn in_field(window: &Window) -> bool {
    window.context_stack().iter().any(|c| c.contains("Input"))
}

/// beui's text fields know the editing keys but not the menu bar's commands, which take those keys
/// first: the command `A` becomes its key again, for the field.
fn edit<A: Action>(root: Div, key: &'static str) -> Div {
    thread_local!(static AGAIN: Cell<bool> = const { Cell::new(false) });
    root.on_action(move |_: &A, window, cx| {
        if AGAIN.get() || !in_field(window) {
            return cx.propagate();
        }
        if let Ok(key) = Keystroke::parse(key) {
            AGAIN.set(true);
            window.dispatch_keystroke(key, cx);
            AGAIN.set(false);
        }
    })
}
