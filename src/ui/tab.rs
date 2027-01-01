// The Tab key: from field to field of a dialog, a panel or a bar, then to its main button and the
// others, and round again. It is GPUI's own order of what is drawn, with three marks on the way,
// which are key contexts, for GPUI tells those around what has the keys:
// - a region keeps Tab inside, and F6 goes on to the next one;
// - a row of tools is one stop, with the arrow keys inside;
// - what only helps a field is passed by.
use beui::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;

const REGION: &str = "region";
const TOOLS: &str = "tools";
/// (beui's own name for what Tab leaves out: its dialogs open on the first control without it)
const ASIDE: &str = "BeuiInert";
/// Where a dialog of buttons starts, which Tab does not come back to.
const START: &str = "TabStart";
const MAIN: &str = "MainButton";

fn context(key: &'static str, value: impl Into<SharedString>) -> KeyContext {
    let mut context = KeyContext::default();
    context.set(key, value);
    context
}

fn mark(name: &'static str) -> KeyContext {
    let mut context = KeyContext::default();
    context.add(name);
    context
}

/// A part of the window that Tab stays in, to give children to.
pub fn region(name: impl Into<SharedString>) -> Div {
    div().key_context(context(REGION, name))
}

pub trait TabExt: InteractiveElement + ParentElement + Styled + Sized {
    /// Tools that Tab takes for one, their `name` its own in the region: the arrow keys go from
    /// one to the next, ↑ and ↓ by `per_line`. Not on a region itself, which has one name for keys.
    fn tools(self, name: impl Into<SharedString>, per_line: usize) -> Self {
        self.key_context(context(TOOLS, name))
            .on_key_down(move |ev, window, cx| along(per_line, ev, window, cx))
    }

    /// Not a stop: what is in it helps a field.
    fn aside(self) -> Self {
        self.key_context(mark(ASIDE))
    }

    /// Has the keys as its dialog opens, and never again.
    fn tab_start(self) -> Self {
        self.key_context(mark(START))
    }

    /// Scrolled by `by` pixels, so that what the keys come to shows in `view`, with some `room`.
    fn reveals(
        self,
        room: Pixels,
        view: impl Fn() -> Bounds<Pixels> + 'static,
        by: impl Fn(Point<Pixels>) + 'static,
    ) -> Self {
        self.on_action(move |show: &Show, window, cx| {
            cx.propagate();
            let (view, (at, clip)) = (view(), show.0.get());
            // only what this area cuts off scrolls with it: not a popover over it
            let mut shift = Point::default();
            if clip.left() >= view.left() && clip.right() <= view.right() {
                shift.x = into_view(room, at.left()..at.right(), view.left()..view.right());
            }
            if clip.top() >= view.top() && clip.bottom() <= view.bottom() {
                shift.y = into_view(room, at.top()..at.bottom(), view.top()..view.bottom());
            }
            if shift != Point::default() {
                by(shift);
                show.0.set((at + shift, clip));
                window.refresh();
            }
        })
    }

    /// As [`reveals`](Self::reveals), for an area that `scroll` scrolls.
    fn reveals_in(self, scroll: &ScrollHandle) -> Self {
        let (view, scroll) = (scroll.clone(), scroll.clone());
        self.reveals(
            px(8.0),
            move || view.bounds(),
            move |by| {
                let (to, most) = (scroll.offset() + by, scroll.max_offset());
                scroll.set_offset(point(
                    to.x.min(px(0.0)).max(-most.x),
                    to.y.min(px(0.0)).max(-most.y),
                ));
            },
        )
    }
}

impl<E: InteractiveElement + ParentElement + Styled> TabExt for E {}

/// How far to move `control`, to have it in `view` with `room` around: its start, if it is too long.
fn into_view(room: Pixels, control: Range<Pixels>, view: Range<Pixels>) -> Pixels {
    let spare = view.end - view.start - (control.end - control.start);
    let room = room.min(spare / 2.0).max(px(0.0));
    if control.start - room < view.start || spare < px(0.0) {
        view.start + room - control.start
    } else {
        (view.end - room - control.end).min(px(0.0))
    }
}

/// Sent up from what has the keys: where it is, and what cuts it off there.
#[derive(Action, Clone, PartialEq)]
#[action(no_json, no_register)]
struct Show(Cell<(Bounds<Pixels>, Bounds<Pixels>)>);

thread_local! {
    /// What had the keys in each window when it was last drawn, and where.
    static AT: RefCell<HashMap<WindowId, (WeakFocusHandle, Hitbox)>> = Default::default();
    static LAST: Cell<bool> = const { Cell::new(false) };
}

/// Whether the last key was Tab: a field left by it applies what is typed, as Enter does.
pub fn by_tab() -> bool {
    LAST.get()
}

/// Laid over a control, shows it as the keys come to it: once, as the wheel may take it out of
/// sight again.
pub fn in_sight(focused: impl Fn(&Window, &App) -> bool + 'static) -> impl IntoElement {
    let show = move |bounds, window: &mut Window, cx: &mut App| {
        let Some(keys) = window.focused(cx).filter(|_| focused(window, cx)) else {
            return;
        };
        let id = window.window_handle().window_id();
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let before = AT.with_borrow_mut(|at| at.insert(id, (keys.downgrade(), hitbox)));
        if before.is_some_and(|(before, _)| before == keys) {
            return;
        }
        window.defer(cx, move |window, cx| {
            let at = AT.with_borrow(|at| {
                let (_, hitbox) = at.get(&id)?;
                Some((hitbox.bounds, hitbox.content_mask.bounds))
            });
            if let Some(at) = at {
                keys.dispatch_action(&Show(Cell::new(at)), window, cx);
            }
        });
    };
    canvas(show, |_, _, _, _| {}).absolute().inset_0()
}

/// A control of beui's own, or a row with one: scrolled into sight as the keys come to it, as the
/// app's own controls are.
pub fn seen(id: impl Into<ElementId>, child: impl IntoElement) -> impl IntoElement {
    Seen {
        id: id.into(),
        child: child.into_any_element(),
        list: false,
    }
}

/// A control that opens a list, in which Tab takes the entry that the keys went to, as Enter does,
/// and goes on.
pub fn list(id: impl Into<ElementId>, child: impl IntoElement) -> impl IntoElement {
    Seen {
        id: id.into(),
        child: child.into_any_element(),
        list: true,
    }
}

#[derive(IntoElement)]
struct Seen {
    id: ElementId,
    child: AnyElement,
    list: bool,
}

impl RenderOnce for Seen {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state((self.id, "seen"), cx, |_, cx| {
            // (whether the keys are choosing in its list)
            (cx.focus_handle(), false)
        });
        let area = state.read(cx).0.clone();
        let within = area.clone();
        div()
            .relative()
            .track_focus(&area)
            // under what is in it, which knows better where it is
            .child(in_sight(move |window, cx| {
                within.contains_focused(window, cx)
            }))
            .child(self.child)
            .when(self.list, |d| {
                d.capture_key_down(move |ev, window, cx| {
                    let key = ev.keystroke.key.as_str();
                    let choosing = !matches!(key, "tab" | "enter" | "escape");
                    let chose = state.update(cx, |s, _| std::mem::replace(&mut s.1, choosing));
                    // (Escape, which closes the list, does not come by: the button has the keys then)
                    let open = window.focused(cx).is_some_and(|f| !f.tab_stop)
                        || super::dialog::in_field(window);
                    if chose && open && tab(&ev.keystroke).is_some() {
                        window.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                        cx.stop_propagation();
                        // the same Tab again, after the list has given the keys back
                        let again = ev.keystroke.clone();
                        window.defer(cx, move |window, cx| {
                            window.dispatch_keystroke(again, cx);
                        });
                    }
                })
            })
    }
}

/// Makes `row`, something of the app's own to click such as a line of a list, a stop with a ring
/// and a name, which Return and Space press too.
pub fn pressable(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    row: Stateful<Div>,
) -> impl IntoElement {
    Pressable {
        id: id.into(),
        name: name.into(),
        row,
    }
}

#[derive(IntoElement)]
struct Pressable {
    id: ElementId,
    name: SharedString,
    row: Stateful<Div>,
}

impl RenderOnce for Pressable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state((self.id, "press"), cx, |_, cx| cx.focus_handle());
        let focus = focus.read(cx).clone().tab_stop(true);
        let ring = BoxShadow {
            color: cx.theme().ring,
            offset: Point::default(),
            blur_radius: px(0.0),
            spread_radius: px(2.0),
            inset: false,
        };
        self.row
            .relative()
            .aria_label(self.name)
            .track_focus(&focus)
            .focus_visible(|s| s.shadow(vec![ring]))
            // a press leaves the keys where they are, as one on a button does
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .child(in_sight(move |window, _| focus.is_focused(window)))
    }
}

/// Whether `key` is Tab, and if so whether it goes back.
fn tab(key: &Keystroke) -> Option<bool> {
    let m = key.modifiers;
    (key.key == "tab" && !m.control && !m.platform && !m.alt).then_some(m.shift)
}

/// Before any window: the kit's own Tab, which knows no regions, gives way to [`on_key`]; and with
/// nothing focused, as in a window just opened, Tab goes to the first stop.
pub fn init(cx: &mut App) {
    cx.bind_keys(["tab", "shift-tab"].map(|key| KeyBinding::new(key, NoAction, Some("Root"))));
    cx.intercept_keystrokes(|ev, window, cx| {
        let back = tab(&ev.keystroke);
        LAST.set(back.is_some());
        let nothing = window.focused(cx).is_none_or(|f| !f.is_rendered(window));
        if let Some(back) = back.filter(|_| nothing) {
            window.blur(cx);
            step(back, window, cx);
            cx.stop_propagation();
        }
    })
    .detach();
}

/// Tab, and ⌘↩ for the main button, for what holds regions: a window, a dialog.
pub fn on_key(ev: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let key = &ev.keystroke;
    if let Some(back) = tab(key) {
        step(back, window, cx);
        cx.stop_propagation();
    } else if key.key == "enter" && key.modifiers.secondary(cx) && press_main(window, cx) {
        cx.stop_propagation();
    }
}

/// The region that has the keys.
pub fn region_of(window: &Window) -> Option<SharedString> {
    let around = window.context_stack();
    around.iter().rev().find_map(|c| c.get(REGION).cloned())
}

/// The row of tools that has the keys: one around the region, as the ribbon's is around what opens
/// from it, does not count.
fn tools_of(window: &Window) -> Option<SharedString> {
    let around = window.context_stack();
    let inside = around.iter().rev().take_while(|c| c.get(REGION).is_none());
    inside.filter_map(|c| c.get(TOOLS).cloned()).next()
}

fn is(name: &str, window: &Window) -> bool {
    window.context_stack().iter().any(|c| c.contains(name))
}

/// Somewhere Tab can go.
struct Stop {
    focus: FocusHandle,
    region: Option<SharedString>,
    tools: Option<SharedString>,
    main: bool,
}

/// The window's stops in GPUI's order. It tells what is around one only while that has the keys,
/// so they go round once, and back.
fn stops(window: &mut Window, cx: &mut App) -> Vec<Stop> {
    let start = window.focused(cx);
    window.blur(cx);
    let (mut seen, mut stops) = (Vec::new(), Vec::new());
    loop {
        window.focus_next(cx);
        let Some(focus) = window.focused(cx).filter(|f| !seen.contains(f)) else {
            break;
        };
        seen.push(focus.clone());
        if !is(ASIDE, window) && !is(START, window) {
            stops.push(Stop {
                focus,
                region: region_of(window),
                tools: tools_of(window),
                main: is(MAIN, window),
            });
        }
    }
    match start {
        Some(start) => window.focus(&start, cx),
        None => window.blur(cx),
    }
    stops
}

/// Goes on to the next stop, round in its region.
pub fn step(back: bool, window: &mut Window, cx: &mut App) {
    let start = window.focused(cx);
    let (from, tools) = (region_of(window), tools_of(window));
    let mut to = stops(window, cx);
    // a window or a popover that has the keys itself: Tab goes into it
    let area = start.clone().filter(|f| !f.tab_stop);
    let inside = |stop: &Stop| {
        area.as_ref()
            .is_some_and(|a| a.contains(&stop.focus, window))
    };
    if to.iter().any(inside) {
        to.retain(inside);
    } else {
        to.retain(|stop| stop.region == from && (tools.is_none() || stop.tools != tools));
    }
    // a row of tools is come into at its first
    let mut rows = Vec::new();
    to.retain(|stop| {
        let new = stop.tools.is_none() || !rows.contains(&stop.tools);
        rows.push(stop.tools.clone());
        new
    });
    if to.is_empty() && from.is_none() {
        return step_region(back, window, cx);
    }
    // on from where the keys are, which may be no stop any more
    let mut seen = Vec::new();
    loop {
        match back {
            true => window.focus_prev(cx),
            false => window.focus_next(cx),
        }
        let now = window.focused(cx);
        if to.iter().any(|stop| Some(&stop.focus) == now.as_ref()) {
            return;
        }
        if now.is_none() || seen.contains(&now) {
            break;
        }
        seen.push(now);
    }
    if let Some(start) = start {
        window.focus(&start, cx);
    }
}

/// Goes on to the next region, F6.
pub fn step_region(back: bool, window: &mut Window, cx: &mut App) {
    let from = region_of(window);
    let stops = stops(window, cx);
    let mut regions: Vec<_> = stops.iter().filter_map(|s| s.region.clone()).collect();
    let mut seen = Vec::new();
    regions.retain(|r| {
        !seen.contains(r) && {
            seen.push(r.clone());
            true
        }
    });
    if back {
        regions.reverse();
    }
    let at = regions.iter().position(|r| Some(r) == from.as_ref());
    let to = regions.get(at.map_or(0, |at| (at + 1) % regions.len()));
    let first = stops
        .iter()
        .find(|s| to.is_some() && s.region.as_ref() == to);
    if let Some(first) = first {
        window.focus(&first.focus, cx);
    }
}

/// An arrow key in a row of tools.
fn along(per_line: usize, ev: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let line = per_line as isize;
    let by = match ev.keystroke.key.as_str() {
        _ if ev.keystroke.modifiers.modified() => return,
        "left" => -1,
        "right" => 1,
        "up" => -line,
        "down" => line,
        _ => return,
    };
    if tools_of(window).is_none() {
        return;
    }
    cx.stop_propagation();
    let (region, tools) = (region_of(window), tools_of(window));
    let mut row = stops(window, cx);
    row.retain(|s| s.region == region && s.tools == tools);
    let now = window.focused(cx);
    let Some(at) = row.iter().position(|s| Some(&s.focus) == now.as_ref()) else {
        return;
    };
    let to = match (at as isize + by, by.abs()) {
        (to, 1) => to.rem_euclid(row.len() as isize),
        // no line above or under: it stays
        (to, _) => to,
    };
    if let Some(to) = usize::try_from(to).ok().and_then(|to| row.get(to)) {
        window.focus(&to.focus, cx);
    }
}

#[derive(Action, Clone, PartialEq)]
#[action(no_json, no_register)]
struct Press;

/// Makes `button` the one that ⌘↩ presses from anywhere in its region, with `press`.
pub fn main_button(button: Div, press: impl Fn(&mut Window, &mut App) + 'static) -> Div {
    button
        .key_context(mark(MAIN))
        .on_action(move |_: &Press, window, cx| press(window, cx))
}

/// For `on_submit` of a one-line field: Enter presses the main button, as ⌘↩ does.
pub fn enter(_: &str, window: &mut Window, cx: &mut App) {
    press_main(window, cx);
}

fn press_main(window: &mut Window, cx: &mut App) -> bool {
    let from = region_of(window);
    let main = stops(window, cx)
        .into_iter()
        .find(|s| s.main && s.region == from);
    if let Some(main) = &main {
        main.focus.dispatch_action(&Press, window, cx);
    }
    main.is_some()
}

/// The walk a window's test takes with Tab.
#[cfg(all(test, debug_assertions))]
pub mod walk {
    use super::{AT, START, is};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{Bounds, FocusHandle, Point, VisualTestContext, px};
    use std::time::Duration;

    /// Draws until what opened has the keys, has been measured and has scrolled to them.
    pub fn settle(cx: &mut VisualTestContext) {
        frames(3, cx);
    }

    fn frames(count: usize, cx: &mut VisualTestContext) {
        for _ in 0..count {
            // (long enough for what moves to be there)
            cx.executor().advance_clock(Duration::from_millis(300));
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        cx.run_until_parked();
    }

    pub fn press(key: &str, cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.press(key, cx));
        // (one to scroll, one to be there)
        frames(2, cx);
    }

    /// What has the keys: its name for VoiceOver, or what is wrong with it as a stop.
    fn stop(cx: &mut VisualTestContext) -> (FocusHandle, Result<String, String>) {
        cx.update(|window, cx| {
            let focus = window.focused(cx).expect("the keys on something");
            let tree = window.debug_a11y_tree_json().expect("a tree for VoiceOver");
            let tree: serde_json::Value = serde_json::from_str(&tree).unwrap();
            let node = tree["gpui_focus"].as_str().map(|id| &tree["nodes"][id]);
            let of = |key: &str| node.and_then(|n| n["aria"][key].as_str()).unwrap_or("");
            let name = [of("label"), of("placeholder")]
                .into_iter()
                .find(|n| !n.is_empty());
            let Some(name) = name else {
                let id = node
                    .map(|n| n["element_id"].to_string())
                    .unwrap_or_default();
                return (focus, Err(format!("a stop without a name {id}")));
            };
            let wrong = |what: &str| Err(format!("{name}: {what}"));
            let at = AT.with_borrow(|at| at.get(&window.window_handle().window_id()).cloned());
            let Some((_, hitbox)) = at.filter(|(keys, _)| *keys == focus) else {
                return (
                    focus,
                    wrong("not in a `tab::seen`, so where it is is not known"),
                );
            };
            let (shown, screen) = (
                hitbox.content_mask.bounds,
                Bounds::new(Point::default(), window.viewport_size()),
            );
            let cut = |b: Bounds<_>, view: Bounds<_>| {
                let view = view.dilate(px(1.0));
                let y = b.size.height <= view.size.height
                    && (b.top() < view.top() || b.bottom() > view.bottom());
                let x = b.size.width <= view.size.width
                    && (b.left() < view.left() || b.right() > view.right());
                x || y
            };
            let result = if !focus.tab_stop {
                wrong("disabled")
            } else if cut(hitbox.bounds, shown) {
                wrong(&format!("cut off, {:?} in {shown:?}", hitbox.bounds))
            // (a list longer than the area it scrolls in goes on past the window's edge)
            } else if cut(hitbox.bounds.intersect(&shown), screen) {
                wrong("outside the window")
            } else if !hitbox.is_hovered_at(hitbox.bounds.center(), window) {
                wrong("covered")
            } else {
                Ok(name.to_string())
            };
            (focus, result)
        })
    }

    /// The name of the stop that has the keys.
    pub fn at(cx: &mut VisualTestContext) -> String {
        cx.simulate_accessibility_activation();
        settle(cx);
        stop(cx).1.unwrap()
    }

    /// The names of the stops in their order, from the one that has the keys until Tab comes back
    /// to it; ⇧Tab has to go the same way back.
    pub fn walk(cx: &mut VisualTestContext) -> Result<Vec<String>, String> {
        cx.simulate_accessibility_activation();
        settle(cx);
        if cx.update(|window, _| is(START, window)) {
            press("tab", cx);
            // nothing in it takes the keys
            if cx.update(|window, _| is(START, window)) {
                return Ok(vec![]);
            }
        }
        let mut lap = |key| {
            let (first, name) = stop(cx);
            let mut names = vec![name?];
            loop {
                press(key, cx);
                let (now, name) = stop(cx);
                if now == first {
                    return Ok(names);
                }
                names.push(name.map_err(|e| format!("{e}, after {names:?}"))?);
                if names.len() > 150 {
                    return Err(format!("{key} never comes round: {names:?}"));
                }
            }
        };
        let names = lap("tab")?;
        let mut back = lap("shift-tab")?;
        back[1..].reverse();
        match back == names {
            true => Ok(names),
            false => Err(format!("Tab goes {names:?}, back {back:?}")),
        }
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::walk::{at, press, settle, walk};
    use super::{TabExt as _, by_tab, enter, list, region, region_of};
    use crate::ui::controls::{Button, popover, small_select, text_area, text_input};
    use crate::ui::dialog::{Dialog, WindowExt as _, cancel, layers, window_root};
    use crate::ui::keymap::platform_key;
    use beui::field::Field;
    use beui::select::SelectItem;
    use gpui_kit::component::Root;
    use gpui_kit::{
        Context, Entity, IntoElement, Render, TestAppContext, VisualTestContext, Window, div,
        prelude::*,
    };
    use std::{cell::Cell, rc::Rc};

    /// A window with two regions, and a dialog over them that holds one of everything.
    struct Form {
        fields: [Entity<Field>; 3],
        picked: Rc<Cell<&'static str>>,
        saved: Rc<Cell<usize>>,
    }

    impl Render for Form {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let bar = |name: &'static str| region(name).child(Button::new(name).label(name));
            window_root(cx)
                .child(bar("Bar"))
                .child(region("page").child(text_input(&self.fields[0]).aria_label("Page")))
                .children(layers(window, cx))
        }
    }

    impl Form {
        fn dialog(&self, dialog: Dialog) -> Dialog {
            let button = |name: &'static str| Button::new(name).label(name);
            let (picked, saved) = (self.picked.clone(), self.saved.clone());
            dialog
                .title("Form")
                .child(
                    div()
                        .child(text_input(&self.fields[1]).label("Name").on_submit(enter))
                        .child(button("Clear").aside()),
                )
                .child(
                    div()
                        .flex()
                        .tools("looks", 2)
                        .children(["A", "B", "C", "D"].map(button)),
                )
                .child(list(
                    "list",
                    small_select("select")
                        .aria_label("List")
                        .items(["one", "two", "three"].map(|v| SelectItem::new(v).label(v)))
                        .value(Some(picked.get()))
                        .on_change(move |v, window, _| {
                            picked.set(
                                ["one", "two", "three"]
                                    .into_iter()
                                    .find(|x| *x == v.as_ref())
                                    .unwrap(),
                            );
                            window.refresh();
                        }),
                ))
                .child(popover(button("More"), move |_, _, _| {
                    div().child(button("In 1")).child(button("In 2"))
                }))
                .child(text_area(&self.fields[2], 2, "Note"))
                .action(cancel("cancel"))
                .action(button("Delete"))
                .action(
                    button("Save")
                        .primary()
                        .on_click(move |_, _, _| saved.set(saved.get() + 1)),
                )
        }
    }

    fn form(cx: &mut TestAppContext) -> (Entity<Form>, &mut VisualTestContext) {
        cx.update(crate::ui::init);
        let mut made = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let form = cx.new(|cx| Form {
                fields: [false, false, true]
                    .map(|lines| cx.new(|cx| Field::new(window, cx).multiline(lines))),
                picked: Rc::new(Cell::new("one")),
                saved: Default::default(),
            });
            made = Some(form.clone());
            Root::new(form, window, cx)
        });
        settle(cx);
        (made.unwrap(), cx)
    }

    fn open(form: &Entity<Form>, cx: &mut VisualTestContext) {
        let form = form.clone();
        cx.update(|window, cx| {
            window.open_dialog(cx, move |dialog, _, cx| form.read(cx).dialog(dialog))
        });
        settle(cx);
    }

    fn region_now(cx: &mut VisualTestContext) -> Option<String> {
        cx.update(|window, _| region_of(window).map(|r| r.to_string()))
    }

    /// Fields in their order, a row and a list each one stop, then the main button and the others;
    /// not the button that helps a field, the dialog's × or what is under it.
    #[gpui_kit::test]
    fn a_dialog_has_its_fields_then_its_main_button(cx: &mut TestAppContext) {
        let (form, cx) = form(cx);
        open(&form, cx);
        let want = [
            "Name", "A", "List", "More", "Note", "Save", "Cancel", "Delete",
        ];
        assert_eq!(walk(cx).unwrap(), want);
    }

    /// The keys go back to what had them, and Tab stays in each region: another is F6.
    #[gpui_kit::test]
    fn tab_stays_in_its_region(cx: &mut TestAppContext) {
        let (form, cx) = form(cx);
        // nothing has the keys yet
        press("tab", cx);
        assert_eq!(walk(cx).unwrap(), ["Bar"]);
        for back in [false, true] {
            cx.update(|window, cx| super::step_region(back, window, cx));
            settle(cx);
            let to = region_now(cx);
            assert_eq!(to.as_deref(), Some(if back { "Bar" } else { "page" }));
        }
        cx.update(|window, cx| super::step_region(false, window, cx));
        settle(cx);
        assert_eq!(walk(cx).unwrap(), ["Page"]);
        open(&form, cx);
        assert!(region_now(cx).unwrap().starts_with("dialog"));
        press("escape", cx);
        assert_eq!(region_now(cx).as_deref(), Some("page"));
    }

    #[gpui_kit::test]
    fn arrows_go_through_a_row(cx: &mut TestAppContext) {
        let (form, cx) = form(cx);
        open(&form, cx);
        press("tab", cx);
        for (key, name) in [
            ("right", "B"),
            ("down", "D"),
            ("down", "D"),
            ("right", "A"),
            ("left", "D"),
            ("up", "B"),
            ("shift-tab", "Name"),
            ("tab", "A"),
        ] {
            press(key, cx);
            assert_eq!((at(cx).as_str(), by_tab()), (name, key.contains("tab")));
        }
    }

    /// Tab in an open list takes what the keys went to, but nothing in one only passed through.
    #[gpui_kit::test]
    fn tab_takes_what_a_list_is_at(cx: &mut TestAppContext) {
        let (form, cx) = form(cx);
        open(&form, cx);
        let picked = |cx: &mut VisualTestContext| form.read_with(cx, |form, _| form.picked.get());
        press("tab", cx);
        press("tab", cx);
        assert_eq!(at(cx), "List");
        for (keys, want, to) in [
            (&["down", "down", "tab"][..], "two", "More"),
            (
                &["shift-tab", "down", "down", "escape", "tab"],
                "two",
                "More",
            ),
            (&["shift-tab", "enter", "tab"], "two", "More"),
            (&["shift-tab", "enter", "down", "shift-tab"], "three", "A"),
        ] {
            for key in keys {
                press(key, cx);
            }
            assert_eq!((picked(cx), at(cx).as_str()), (want, to), "{keys:?}");
        }
    }

    /// Tab selects what a field holds, a bare one of beui's and one after a list too. A dialog opens
    /// on the field its caller names.
    #[gpui_kit::test]
    fn tab_selects_what_a_field_holds(cx: &mut TestAppContext) {
        let (_, cx) = form(cx);
        let fields = cx.update(|window, cx| {
            // (a field hears of the keys only in the window in front)
            window.activate_window();
            [(); 2].map(|()| cx.new(|cx| Field::new(window, cx).with_text("old")))
        });
        let shown = fields.clone();
        cx.update(|window, cx| {
            window.open_dialog(cx, move |dialog, _, _| {
                let items = ["one", "two"].map(|v| SelectItem::new(v).label(v));
                let select = small_select("select").aria_label("List").items(items);
                dialog
                    .title("Plain")
                    .child(list("list", select))
                    .child(beui::field::field(&shown[0]).aria_label("Plain"))
                    .child(text_input(&shown[1]).label("Named"))
                    .opens_on(&shown[1])
            })
        });
        settle(cx);
        assert_eq!(at(cx), "Named");
        for (keys, name, field) in [
            (&["shift-tab"][..], "Plain", 0),
            (&["tab"], "Named", 1),
            (&["tab", "down", "down", "tab"], "Plain", 0),
        ] {
            keys.iter().for_each(|key| press(key, cx));
            assert_eq!(at(cx), name);
            cx.simulate_input("new");
            settle(cx);
            let text = cx.read(|cx| fields[field].read(cx).text().to_string());
            assert_eq!(text, "new", "{keys:?}");
        }
    }

    /// A popover that a key opened has the keys, and gives them back to its button on Escape.
    #[gpui_kit::test]
    fn tab_stays_in_a_popover(cx: &mut TestAppContext) {
        let (form, cx) = form(cx);
        open(&form, cx);
        (0..3).for_each(|_| press("tab", cx));
        press("enter", cx);
        assert_eq!(walk(cx).unwrap(), ["In 1", "In 2"]);
        press("escape", cx);
        assert_eq!(at(cx), "More");
    }

    /// ⌘↩ presses the main button from anywhere, Enter from a field of one line; the button takes
    /// no keys for it.
    #[gpui_kit::test]
    fn enter_presses_the_main_button(cx: &mut TestAppContext) {
        let (form, cx) = form(cx);
        open(&form, cx);
        let saved = |cx: &mut VisualTestContext| form.read_with(cx, |form, _| form.saved.get());
        press("enter", cx);
        assert_eq!(saved(cx), 1);
        press(&platform_key("cmd-enter"), cx);
        assert_eq!(saved(cx), 2);
        (0..4).for_each(|_| press("tab", cx));
        press("enter", cx);
        assert_eq!(saved(cx), 2, "a new line");
        press(&platform_key("cmd-enter"), cx);
        assert_eq!(saved(cx), 3);
        assert_eq!(at(cx), "Note");
        let note = form.read_with(cx, |form, cx| form.fields[2].read(cx).text().to_string());
        assert_eq!(note, "\n");
    }
}
