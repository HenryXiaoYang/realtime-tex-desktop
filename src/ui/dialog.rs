// What lies over a window: the dialogs, on beui's modal, and its notifications. A dialog is built
// again at each redraw from the closure it was opened with, as the views under it are.
use super::controls::{Button, focus};
use super::tab::{self, TabExt as _};
use beui::ActiveTheme as _;
use beui::animated_toast_stack::{ToastPosition, Toaster};
use beui::center_morph_modal::CenterMorphModal;
use beui::field::Field;
use futures::channel::oneshot;
use gpui_kit::component::Icon;
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::any::Any;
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
    question: bool,
    keys: Option<AnyElement>,
    first: Option<Entity<Field>>,
    children: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    /// One of `actions` is the main one.
    main: bool,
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

    /// No padding, heading or close button: the content is the whole panel, and the title only
    /// names it for VoiceOver.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Its first button, the one Return presses, stands at the right end, where the button that
    /// goes on is in every dialog.
    pub fn question(mut self) -> Self {
        self.question = true;
        self
    }

    /// What takes the keys as it opens, in place of its first control: it takes no room.
    pub fn keys(mut self, element: impl IntoElement) -> Self {
        self.keys = Some(div().tab_start().child(element).into_any_element());
        self
    }

    /// Opens with the keys in `field`, where its first control is not what it is for.
    // (for the graph dialog, which comes with beui/paper)
    #[allow(dead_code)]
    pub fn opens_on(mut self, field: &Entity<Field>) -> Self {
        self.first = Some(field.clone());
        self
    }

    /// A button of the row at its foot. Tab comes to them after what the dialog holds, whatever
    /// their order here: first to the main one, which looks primary and which ⌘↩ presses, then to
    /// the others.
    pub fn action(mut self, button: impl IntoElement + 'static) -> Self {
        let mut button = Some(button);
        let button = match (&mut button as &mut dyn Any).downcast_mut::<Option<Button>>() {
            Some(button) => button.take().map(|button| {
                if button.is_primary() && !self.main || button.is_main() {
                    self.main = true;
                    button.main().into_any_element()
                } else {
                    button.after_main().into_any_element()
                }
            }),
            None => button.map(IntoElement::into_any_element),
        };
        self.actions.extend(button);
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
    scroll: ScrollHandle,
    /// Where the answer of a [`prompt`] goes; dropped, there is none.
    reply: Option<oneshot::Sender<usize>>,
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
    /// Which dialog is in front, for what comes back to it later.
    fn front_dialog(&mut self, cx: &mut App) -> Option<usize>;
}

fn dialogs<'a>(window: &Window, cx: &'a mut App) -> &'a mut Vec<Open> {
    let id = window.window_handle().window_id();
    cx.default_global::<Dialogs>().of.entry(id).or_default()
}

/// What is `gone` closes, and is let go of once it has folded away.
fn close(gone: impl Fn(&Open) -> bool, window: &mut Window, cx: &mut App) {
    for dialog in dialogs(window, cx).iter_mut().filter(|d| gone(d)) {
        dialog.open = false;
        dialog.reply = None;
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
        if id == 1 {
            // a window's dialogs go with it, and with them the questions they ask
            cx.on_window_closed(|cx, window| {
                cx.default_global::<Dialogs>().of.remove(&window);
            })
            .detach();
        }
        dialogs(self, cx).push(Open {
            id,
            build: Rc::new(build),
            open: true,
            scroll: ScrollHandle::new(),
            reply: None,
        });
        self.refresh();
    }

    fn close_dialog(&mut self, cx: &mut App) {
        if let Some(id) = self.front_dialog(cx) {
            close(|d| d.id == id, self, cx);
        }
    }

    fn has_active_dialog(&mut self, cx: &mut App) -> bool {
        self.front_dialog(cx).is_some()
    }

    fn front_dialog(&mut self, cx: &mut App) -> Option<usize> {
        dialogs(self, cx).iter().rfind(|d| d.open).map(|d| d.id)
    }
}

/// Asks over `window` which of `buttons` to press, the first by Return: its index, or none when
/// Escape, the close button, a press outside or the window's end closes the question.
pub fn prompt(
    title: &str,
    detail: Option<&str>,
    buttons: &'static [&'static str],
    window: &mut Window,
    cx: &mut App,
) -> impl Future<Output = Option<usize>> + 'static + use<> {
    let (reply, answer) = oneshot::channel();
    let title = SharedString::from(title.to_string());
    let detail = detail.map(|text| SharedString::from(text.to_string()));
    window.open_dialog(cx, move |dialog, _, _| {
        let dialog = dialog
            .title(title.clone())
            .when_some(detail.clone(), Dialog::description)
            .question();
        buttons
            .iter()
            .enumerate()
            .fold(dialog, |dialog, (ix, label)| {
                let button = Button::new(("answer", ix)).label(*label);
                dialog.action(
                    if ix == 0 {
                        button.primary()
                    } else {
                        button.outline()
                    }
                    .on_click(move |_, window, cx| {
                        // the question in front: nothing under it takes a press
                        let asked = dialogs(window, cx).iter_mut().rfind(|d| d.open);
                        if let Some(reply) = asked.and_then(|d| d.reply.take()) {
                            let _ = reply.send(ix);
                        }
                        window.close_dialog(cx);
                    }),
                )
            })
    });
    if let Some(question) = dialogs(window, cx).last_mut() {
        question.reply = Some(reply);
    }
    async move { answer.await.ok() }
}

/// Whether a [`prompt`] waits for its answer over `window`.
pub fn asking(window: &Window, cx: &mut App) -> bool {
    dialogs(window, cx).iter().any(|d| d.reply.is_some())
}

/// A window's dialogs, for the end of its view.
pub fn layers(window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let layer = |dialog: &Open| Layer {
        id: dialog.id,
        build: dialog.build.clone(),
        open: dialog.open,
        scroll: dialog.scroll.clone(),
    };
    dialogs(window, cx)
        .iter()
        .map(|dialog| layer(dialog).into_any_element())
        .collect()
}

/// A dialog, built when it is laid out: the view under it, which it may read, is free again then.
#[derive(IntoElement)]
struct Layer {
    id: usize,
    build: Build,
    open: bool,
    scroll: ScrollHandle,
}

/// What of a small window's height a dialog leaves free: beui's margins around it.
const AROUND: f32 = 98.0;

impl RenderOnce for Layer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id, open, scroll, ..
        } = self;
        let dialog = (self.build)(Dialog::default(), window, cx);
        let bare = dialog.bare;
        let tallest = window.viewport_size().height - px(AROUND);
        CenterMorphModal::new(("dialog", id))
            .open(open)
            .on_open_change(move |open, window, cx| {
                if !open {
                    close(|d| d.id == id, window, cx);
                }
            })
            .close_button(false)
            .when_some(dialog.title.clone(), |m, title| m.aria_label(title))
            .when_some(dialog.width, |m, width| m.max_w(width))
            .content(move |_, window, cx| {
                let opened = window.use_keyed_state("opened", cx, |_, _| false);
                let opened = opened.update(cx, |opened, _| std::mem::replace(opened, true));
                if let Some(first) = dialog.first.filter(|_| !opened) {
                    // after beui, which asked for the same frame, has given them to the first
                    window.on_next_frame(move |window, cx| focus(&first, window, cx));
                }
                let theme = *cx.theme();
                let content = tab::region(format!("dialog {id}"))
                    .on_key_down(tab::on_key)
                    .flex()
                    .flex_col()
                    .text_sm()
                    .line_height(rems(1.25))
                    // a press on nothing leaves the keys on the control that has them
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
                let children = dialog
                    .children
                    .into_iter()
                    .enumerate()
                    .map(|(ix, child)| tab::seen(("dialog-child", ix), child));
                if bare {
                    return content.children(children);
                }
                let heading = (dialog.title.is_some() || dialog.description.is_some()).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap_1()
                        // clear of the close button
                        .pr_8()
                        .children(dialog.title.map(|title| {
                            div()
                                .text_size(rems(1.0625))
                                .line_height(rems(1.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title)
                        }))
                        .children(
                            dialog
                                .description
                                .map(|text| div().text_color(theme.muted_foreground).child(text)),
                        )
                });
                // what it holds scrolls between its title and its buttons, which stay in sight
                const RING: f32 = 6.0;
                let body = (children.len() > 0).then(|| {
                    div()
                        .id("dialog-body")
                        .flex_shrink(1.0)
                        .min_h_0()
                        // (room for the controls' focus rings, which it would cut)
                        .m(px(-RING))
                        .p(px(RING))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .reveals_in(&scroll)
                        .child(div().flex().flex_col().gap_4().children(children))
                });
                let actions = (!dialog.actions.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_none()
                        .flex_wrap()
                        .map(|row| match dialog.question {
                            true => row.flex_row_reverse(),
                            false => row.justify_end(),
                        })
                        .gap_2()
                        .children(dialog.actions)
                });
                // (not beui's, which Tab would stop at: Escape does the same)
                let close = Button::new("dialog-close")
                    .icon(Icon::default().path("icons/x.svg"))
                    .ghost()
                    .height(32.0)
                    .bg(theme.foreground.opacity(0.05))
                    .text_color(theme.muted_foreground)
                    .tip("Close (Esc)")
                    .aside()
                    .on_click(move |_, window, cx| close(|d| d.id == id, window, cx));
                content
                    .relative()
                    .max_h(tallest)
                    .gap_4()
                    .p_6()
                    .children(dialog.keys)
                    .children(heading)
                    .children(body)
                    .children(actions)
                    .child(div().absolute().top_4().right_4().child(close))
            })
    }
}

/// The button that closes its dialog.
pub fn cancel(id: &'static str) -> Button {
    Button::new(id)
        .label("Cancel")
        .outline()
        .after_main()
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
        // not its own 3: the oldest may be a file that could not be saved
        .max_visible(usize::MAX)
        .close_button(true)
}

/// The root of a window's view: beui's font and colours, the Tab key, the Edit menu's commands for
/// its text fields.
pub fn window_root(cx: &App) -> Div {
    let theme = cx.theme();
    let root = div()
        .relative()
        .size_full()
        .font_family(beui::font::SANS)
        .bg(theme.background)
        .text_color(theme.foreground)
        .on_key_down(tab::on_key)
        // (a dialog keeps the keys)
        .on_action(|_: &tab::NextRegion, window, cx| {
            if !window.has_active_dialog(cx) {
                tab::step_region(false, window, cx)
            }
        })
        .on_action(|_: &tab::PreviousRegion, window, cx| {
            if !window.has_active_dialog(cx) {
                tab::step_region(true, window, cx)
            }
        });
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
        // (plain `parse` knows no "secondary": it needs the system)
        if let Ok(key) = Keystroke::parse_with_os(key, cx.platform_info().os) {
            AGAIN.set(true);
            window.dispatch_keystroke(key, cx);
            AGAIN.set(false);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{WindowExt as _, layers, toaster, window_root};
    use crate::ui::controls::{focus, text_input};
    use beui::field::Field;
    use gpui_kit::component::Root;
    use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
    use gpui_kit::{
        Action, Context, Edges, Entity, IntoElement, Render, TestAppContext, VisualTestContext,
        Window, prelude::*, px, size,
    };

    /// A window with a text field, which draws dialogs and notifications as the workspace does.
    struct Form {
        field: Entity<Field>,
        drawn: usize,
    }

    impl Render for Form {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.drawn += 1;
            let notices =
                (!window.has_active_dialog(cx)).then(|| toaster(Edges::all(px(8.0)), window));
            window_root(cx)
                .child(text_input(&self.field))
                .children(layers(window, cx))
                .children(notices)
        }
    }

    fn form(cx: &mut TestAppContext) -> (Entity<Form>, &mut VisualTestContext) {
        cx.update(crate::ui::init);
        let mut made = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let field = cx.new(|cx| Field::new(window, cx));
            let form = cx.new(|_| Form { field, drawn: 0 });
            made = Some(form.clone());
            Root::new(form, window, cx)
        });
        cx.simulate_resize(size(px(720.0), px(480.0)));
        cx.run_until_parked();
        (made.unwrap(), cx)
    }

    /// The next frames, which hand the keys on and draw what was measured.
    fn frames(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
    }

    /// Every command of the Edit menu works in a text field, as the menu sends it.
    #[gpui_kit::test]
    fn the_edit_menu_reaches_text_fields(cx: &mut TestAppContext) {
        let (form, cx) = form(cx);
        let field = cx.read(|cx| form.read(cx).field.clone());
        cx.update(|window, cx| focus(&field, window, cx));
        cx.run_until_parked();
        cx.simulate_input("words");
        let menu = |cx: &mut VisualTestContext, command: &dyn Action| {
            cx.update(|window, cx| window.dispatch_action(command.boxed_clone(), cx));
            cx.run_until_parked();
            cx.read(|cx| field.read(cx).text().to_string())
        };
        let copied = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()))
        };
        menu(cx, &SelectAll);
        assert_eq!(menu(cx, &Copy), "words");
        assert_eq!(copied(cx).as_deref(), Some("words"));
        cx.simulate_input("more");
        menu(cx, &SelectAll);
        assert_eq!(menu(cx, &Cut), "");
        assert_eq!(copied(cx).as_deref(), Some("more"));
        assert_eq!(menu(cx, &Paste), "more");
        assert_eq!(menu(cx, &Undo), "");
        assert_eq!(menu(cx, &Redo), "more");
    }

    /// A dialog may change the view that draws it, as Document Performance does.
    #[gpui_kit::test]
    fn a_dialog_may_use_the_view_under_it(cx: &mut TestAppContext) {
        let (form, cx) = form(cx);
        let under = form.downgrade();
        cx.update(|window, cx| {
            window.open_dialog(cx, move |dialog, _, cx| {
                let drawn = under.update(cx, |form, _| form.drawn).unwrap();
                dialog.title(format!("Drawn {drawn} times"))
            })
        });
        frames(cx);
        assert!(cx.update(|window, cx| window.has_active_dialog(cx)));
    }

    /// Tab brings a control under the fold of a small window's dialog into sight, and the
    /// buttons at its foot never leave it.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn tab_scrolls_a_dialog(cx: &mut TestAppContext) {
        use crate::ui::controls::{Button, text_area};
        const ROWS: [&str; 16] = [
            "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "r13",
            "r14", "r15",
        ];
        let (_, cx) = form(cx);
        let field = cx.update(|window, cx| cx.new(|cx| Field::new(window, cx)));
        let note = cx.update(|window, cx| cx.new(|cx| Field::new(window, cx).multiline(true)));
        let shown = (field.clone(), note.clone());
        cx.update(|window, cx| {
            window.open_dialog(cx, move |dialog, _, _| {
                let row = |id: &'static str| Button::new(id).debug_selector(move || id.into());
                dialog
                    .title("Rows")
                    .children(ROWS.map(|id| row(id).label(id)))
                    .child(text_input(&shown.0))
                    .child(row("under").label("Under"))
                    .child(text_area(&shown.1, 2, "Note"))
                    .action(row("done").label("Done"))
            })
        });
        frames(cx);
        for id in ROWS {
            let row = cx.debug_bounds(id).unwrap();
            let done = cx.debug_bounds("done").unwrap();
            assert!(done.bottom() < px(480.0), "{done:?}");
            assert!(
                row.top() > px(0.0) && row.bottom() < done.top(),
                "{id}: {row:?}"
            );
            cx.simulate_keystrokes("tab");
            frames(cx);
        }
        // past them, the text field
        assert!(cx.update(|window, cx| field.read(cx).is_focused(window)));
        let last = cx.debug_bounds("r15").unwrap();
        let done = cx.debug_bounds("done").unwrap();
        assert!(last.bottom() + px(36.0) < done.top(), "{last:?} {done:?}");
        cx.simulate_keystrokes("tab tab");
        frames(cx);
        assert!(cx.update(|window, cx| note.read(cx).is_focused(window)));
        let under = cx.debug_bounds("under").unwrap();
        assert!(under.bottom() + px(58.0) < done.top(), "{under:?} {done:?}");
    }

    /// A question's buttons stand from the right in their order, the first with the keys, and
    /// each answers with its own index, by key as by click.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn a_question_answers_with_the_button_pressed(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt;
        const BUTTONS: [&str; 3] = ["Save", "Don’t Save", "Cancel"];
        const IDS: [&str; 3] = ["answer-0", "answer-1", "answer-2"];
        let (_, cx) = form(cx);
        for (ix, id) in IDS.into_iter().enumerate() {
            for click in [true, false] {
                let answer = cx.update(|window, cx| {
                    super::prompt("Save your changes?", None, &BUTTONS, window, cx)
                });
                frames(cx);
                let [save, dont, cancel] = IDS.map(|id| cx.debug_bounds(id).unwrap());
                assert!(cancel.right() < dont.left() && dont.right() < save.left());
                if click {
                    let at = cx.debug_bounds(id).unwrap().center();
                    cx.simulate_click(at, Default::default());
                } else {
                    for _ in 0..ix {
                        cx.update(|window, cx| window.press("tab", cx));
                    }
                    cx.update(|window, cx| window.press("enter", cx));
                }
                assert_eq!(cx.foreground_executor().block_test(answer), Some(ix));
                // the question gone, for the next
                cx.executor()
                    .advance_clock(std::time::Duration::from_secs(2));
                frames(cx);
            }
        }
    }

    /// A notification waits for a dialog to close: it could lie on the dialog's buttons.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn a_notification_waits_for_dialogs(cx: &mut TestAppContext) {
        use super::toaster_of;
        use beui::animated_toast_stack::{Toast, ToastContent};
        use gpui_kit::div;
        let (_, cx) = form(cx);
        cx.update(|window, cx| {
            let words = || div().debug_selector(|| "words".into()).child("Not saved");
            Toast::error(ToastContent::element(move |_, _| words()))
                .toaster(toaster_of(window))
                .duration(std::time::Duration::ZERO)
                .show(cx);
        });
        frames(cx);
        assert!(cx.debug_bounds("words").is_some());
        cx.update(|window, cx| window.open_dialog(cx, |dialog, _, _| dialog.title("Asks")));
        frames(cx);
        assert!(cx.debug_bounds("words").is_none(), "clear of the dialog");
        cx.update(|window, cx| window.close_dialog(cx));
        frames(cx);
        assert!(cx.debug_bounds("words").is_some(), "back after it");
    }
}
