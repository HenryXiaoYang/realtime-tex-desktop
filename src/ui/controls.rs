// The app's controls, drawn by beui: a button as dense as a ribbon needs, with its tooltip; the
// menu, the popover and the right-click menu, which give the keys back to what had them; and the
// one-line text field.
use super::palette::readable_on;
use super::tab::{self, TabExt as _, in_sight};
use beui::context_menu::ContextMenu;
use beui::dropdown_menu::{DropdownMenu, MenuEntry};
use beui::field::Field;
use beui::input::Input;
use beui::loader::{Loader, LoaderVariant};
use beui::overlay::{Align, Side};
use beui::popover::{MorphPopover, PopoverHandle};
use beui::select::Select;
use beui::tooltip::Tooltip;
use beui::{ActiveTheme as _, button as beui_button};
use gpui_kit::accesskit::HasPopup;
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// How a [`Button`] stands out.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// A bordered card.
    Plain,
    Primary,
    Ghost,
    Outline,
    Danger,
    Link,
}

/// beui's button with an icon, a tooltip, a lit state and the sizes of a dense toolbar. A press
/// leaves the keys where they are, so that a tool of the ribbon acts on the text being edited.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    look: Look,
    height: f32,
    icon: Option<Icon>,
    label: Option<SharedString>,
    caret: bool,
    name: Option<SharedString>,
    tip: Option<SharedString>,
    selected: Option<bool>,
    disabled: bool,
    loading: bool,
    own_press: bool,
    aside: bool,
    /// Its place in its region's Tab order: the main button after the fields, the others last.
    order: isize,
    selector: Option<String>,
    opens: Option<(HasPopup, bool, FocusHandle)>,
    focus: Option<FocusHandle>,
    children: Vec<AnyElement>,
    on_click: Option<OnClick>,
    style: StyleRefinement,
}

// (some of these are for windows still to move to beui)
#[allow(dead_code)]
impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            look: Look::Plain,
            height: 36.0,
            icon: None,
            label: None,
            caret: false,
            name: None,
            tip: None,
            selected: None,
            disabled: false,
            loading: false,
            own_press: false,
            aside: false,
            order: 0,
            selector: None,
            opens: None,
            focus: None,
            children: Vec::new(),
            on_click: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// A small arrow after the label: it opens a menu.
    pub fn caret(mut self) -> Self {
        self.caret = true;
        self
    }

    pub fn small(mut self) -> Self {
        self.height = 28.0;
        self
    }

    pub fn xsmall(mut self) -> Self {
        self.height = 24.0;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }

    pub fn primary(self) -> Self {
        self.look(Look::Primary)
    }

    pub fn ghost(self) -> Self {
        self.look(Look::Ghost)
    }

    pub fn outline(self) -> Self {
        self.look(Look::Outline)
    }

    pub fn danger(self) -> Self {
        self.look(Look::Danger)
    }

    pub fn link(self) -> Self {
        self.look(Look::Link)
    }

    /// The tooltip, which is also its name for VoiceOver, without the shortcut in brackets: an
    /// icon gives a button no name.
    pub fn tip(self, tip: impl Into<SharedString>) -> Self {
        let tip: SharedString = super::keys_in(&tip.into()).into();
        let name = super::spoken(&tip);
        self.accessibility_label(name).tooltip(tip)
    }

    pub fn tooltip(mut self, tip: impl Into<SharedString>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    pub fn accessibility_label(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Makes it a toggle, lit while `on`.
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = Some(on);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Its work is under way: a spinner in the icon's place, and it takes no clicks.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// A press on it is not one on what it lies in, such as a bar that moves the window.
    pub fn own_press(mut self) -> Self {
        self.own_press = true;
        self
    }

    /// It helps the field beside it (clears it, steps its number): Tab passes it by.
    pub fn aside(mut self) -> Self {
        self.aside = true;
        self
    }

    /// The button that goes on, in a form that is not a dialog's own row: Tab comes to it after
    /// the fields, wherever it is drawn, and ⌘↩ presses it from any of them.
    pub fn main(mut self) -> Self {
        self.order = MAIN;
        self
    }

    /// A button beside the main one, such as Cancel: Tab comes to it after that.
    pub fn after_main(mut self) -> Self {
        self.order = MAIN + 1;
        self
    }

    /// Whether it looks like the one that goes on.
    pub(super) fn is_primary(&self) -> bool {
        matches!(self.look, Look::Primary | Look::Danger)
    }

    pub(super) fn is_main(&self) -> bool {
        self.order == MAIN
    }

    /// The name tests find it by, its id if there is none.
    pub fn debug_selector(mut self, name: impl FnOnce() -> String) -> Self {
        self.selector = Some(name());
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    fn opens(mut self, what: HasPopup, open: bool, focus: &FocusHandle) -> Self {
        self.opens = Some((what, open, focus.clone()));
        self
    }
}

/// The main button's place in the Tab order; a field's is 0.
const MAIN: isize = 1;

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for Button {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// The part of `style` that places an element among its siblings, taken out of it for the box
/// around the element.
fn placement(style: &mut StyleRefinement) -> StyleRefinement {
    let mut outer = StyleRefinement {
        position: style.position.take(),
        inset: std::mem::take(&mut style.inset),
        margin: std::mem::take(&mut style.margin),
        flex_basis: style.flex_basis.take(),
        flex_grow: style.flex_grow.take(),
        flex_shrink: style.flex_shrink.take(),
        align_self: style.align_self.take(),
        ..Default::default()
    };
    outer.size.width = style.size.width.take();
    outer.min_size.width = style.min_size.width.take();
    outer.max_size.width = style.max_size.width.take();
    outer
}

impl RenderOnce for Button {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use beui_button::ButtonVariant::*;
        let theme = *cx.theme();
        let on = self.selected == Some(true);
        let open = self.opens.as_ref().is_some_and(|(_, open, _)| *open);
        let outer = placement(&mut self.style);
        // an icon alone is round
        let round = self.label.is_none() && self.children.is_empty() && !self.caret;
        let icon = f32::min(16.0, self.height - 10.0);
        let mut button = beui_button::Button::new(self.id.clone())
            .variant(match self.look {
                Look::Plain => Secondary,
                Look::Primary | Look::Danger => Primary,
                Look::Ghost | Look::Link => Ghost,
                Look::Outline => Outline,
            })
            .flex_auto()
            .min_w_0()
            .h(px(self.height))
            .gap(px(if self.height < 30.0 { 5.0 } else { 7.0 }))
            .map(|b| match self.height {
                _ if round => b.w(px(self.height)).px_0(),
                h if h < 26.0 => b.px_2().text_xs(),
                h if h < 30.0 => b.px_2p5().text_xs(),
                _ => b.px_4().text_size(rems(0.8125)),
            })
            .disabled(self.disabled)
            .busy(self.loading);
        // a tool reads as the text does; what is lit, or has its menu open, on a faint fill
        if self.look == Look::Ghost {
            button = button.text_color(theme.foreground);
        }
        if (on || open) && !matches!(self.look, Look::Primary | Look::Danger) {
            button = button
                .bg(theme.foreground.opacity(0.09))
                .text_color(theme.foreground);
        }
        match self.look {
            Look::Danger => {
                let red = readable_on(theme.destructive, white(), 4.5);
                button = button.bg(red).text_color(white())
            }
            Look::Link => button = button.px_1().text_color(theme.foreground).underline(),
            _ => {}
        }
        if let Some(name) = self.name.or_else(|| self.label.clone()) {
            button = button.aria_label(name);
        }
        if let Some(on) = self.selected {
            button = button.toggled(on);
        }
        if let Some((what, open, _)) = &self.opens {
            button = button.opens(*what, *open);
        }
        let menu = self.opens.map(|(_, _, focus)| focus);
        let focus = menu.or(self.focus).unwrap_or_else(|| {
            let id = (self.id.clone(), "focus");
            let own = window.use_keyed_state(id, cx, |_, cx| cx.focus_handle());
            own.read(cx).clone()
        });
        button = button.track_focus(&focus);
        let main = self.order == MAIN && !self.disabled && !self.loading;
        let press = self.on_click.clone().filter(|_| main);
        if let Some(on_click) = self.on_click {
            button = button.on_click(move |ev, window, cx| on_click(ev, window, cx));
        }
        button.style().refine(&self.style);
        let button = button
            .children(match (self.loading, self.icon) {
                (true, _) => Some(Loader::new("loading").size(px(icon)).into_any_element()),
                (_, icon_of) => icon_of.map(|i| i.size(px(icon)).flex_none().into_any_element()),
            })
            .children(
                self.label
                    .map(|label| div().min_w_0().truncate().child(label)),
            )
            .children(self.children)
            .when(self.caret, |b| {
                b.child(
                    Icon::default()
                        .path("icons/chevron-down.svg")
                        .size(px(11.0))
                        .text_color(theme.muted_foreground),
                )
            });
        let mut place = div().flex().flex_none().relative();
        place.style().refine(&outer);
        let (selector, id) = (self.selector, self.id.clone());
        let place = place
            .debug_selector(move || selector.unwrap_or_else(|| id.to_string()))
            .child(button)
            .child(in_sight(move |window, _| focus.is_focused(window)));
        let place = keep_focus(place)
            .when(self.own_press, |d| {
                d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            })
            .when(self.aside, |d| d.aside())
            .when(self.order != 0, |d| d.tab_index(self.order).tab_group())
            .when_some(press, |d, press| {
                tab::main_button(d, move |window, cx| {
                    press(&ClickEvent::default(), window, cx)
                })
            });
        match self.tip {
            Some(tip) if !open => tooltip(self.id, tip, place).into_any_element(),
            _ => place.into_any_element(),
        }
    }
}

/// The spinner for work that can take seconds (LaTeX). It steps on a timer: the default ring
/// asks for every frame of the screen, and each one draws the whole window.
pub fn waiting(id: impl Into<ElementId>) -> Loader {
    Loader::new(id).variant(LoaderVariant::Ascii)
}

/// A press in `area` leaves the keys where they are: beui's controls take them, as a browser's do.
pub fn keep_focus(area: Div) -> Div {
    area.capture_any_mouse_down(|_, window, _| window.prevent_default())
}

/// `child` with a tooltip, in beui's look.
pub fn tooltip(
    id: impl Into<ElementId>,
    tip: impl Into<SharedString>,
    child: impl IntoElement,
) -> Tooltip {
    Tooltip::new((id.into(), "tip"))
        .label(tip)
        // as long as the system's own: a tooltip on every tool must not chase the pointer
        .delay(Duration::from_millis(600))
        .child(child)
}

/// Whether what a control opens is open, and what had the keys before: they go back there when it
/// closes, not to the control.
#[derive(Default)]
struct Opened {
    open: bool,
    keys: Option<FocusHandle>,
}

fn opened(id: &ElementId, window: &mut Window, cx: &mut App) -> Entity<Opened> {
    window.use_keyed_state((id.clone(), "opened"), cx, |_, _| Opened::default())
}

fn set_open(state: &Entity<Opened>, open: bool, window: &mut Window, cx: &mut App) {
    let focused = window.focused(cx);
    let keys = state.update(cx, |state, cx| {
        if state.open == open {
            return None;
        }
        state.open = open;
        cx.notify();
        if open {
            state.keys = focused;
            return None;
        }
        state.keys.take()
    });
    if let Some(keys) = keys {
        window.focus(&keys, cx);
    }
}

type Entries = Box<dyn FnOnce(&mut Window, &mut App) -> Vec<MenuEntry>>;

/// A menu on `button`. Its rows are made only while it shows: a font menu has hundreds.
#[derive(IntoElement)]
pub struct Menu {
    button: Button,
    entries: Entries,
    align: Align,
    side: Side,
    height: Option<Pixels>,
}

pub fn menu(
    button: Button,
    entries: impl FnOnce(&mut Window, &mut App) -> Vec<MenuEntry> + 'static,
) -> Menu {
    Menu {
        button,
        entries: Box::new(entries),
        align: Align::Start,
        side: Side::Bottom,
        height: None,
    }
}

impl Menu {
    /// Its right edge on the button's.
    pub fn at_end(mut self) -> Self {
        self.align = Align::End;
        self
    }

    /// Above the button.
    pub fn above(mut self) -> Self {
        self.side = Side::Top;
        self
    }

    /// Scrolls past this height.
    pub fn max_h(mut self, height: Pixels) -> Self {
        self.height = Some(height);
        self
    }
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.button.id.clone();
        let state = opened(&id, window, cx);
        let open = state.read(cx).open;
        let entries = shows(&id, open, window, cx).then(|| (self.entries)(window, cx));
        let button = self.button;
        let (disabled, label) = (button.disabled, button.name.clone());
        DropdownMenu::new((id, "menu"))
            .open(open)
            .disabled(disabled)
            .on_open_change(move |open, window, cx| set_open(&state, open, window, cx))
            .align(self.align)
            .side(self.side)
            .aria_label(label.unwrap_or_default())
            .when_some(self.height, |menu, height| menu.max_h(height))
            .trigger(move |trigger, _, _| {
                button.opens(HasPopup::Menu, trigger.open, &trigger.focus_handle)
            })
            .entries(entries.unwrap_or_default())
    }
}

/// Whether to build what opens: while it is open and until it has faded.
fn shows(id: &ElementId, open: bool, window: &mut Window, cx: &mut App) -> bool {
    use beui::motion::{Transition, presence};
    let fade = Transition::tween(0.3, beui::motion::Ease::OUT);
    presence(
        (id.clone(), "shows"),
        open,
        Transition::NONE,
        fade,
        window,
        cx,
    )
    .is_some()
}

/// A panel on `button`, closed by its handle.
pub fn popover<E: IntoElement>(
    button: Button,
    content: impl FnOnce(&PopoverHandle, &mut Window, &mut App) -> E + 'static,
) -> impl IntoElement {
    Popover {
        button,
        content: Box::new(move |handle, window, cx| content(handle, window, cx).into_any_element()),
    }
}

type PopoverContent = Box<dyn FnOnce(&PopoverHandle, &mut Window, &mut App) -> AnyElement>;

#[derive(IntoElement)]
struct Popover {
    button: Button,
    content: PopoverContent,
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.button.id.clone();
        let state = opened(&id, window, cx);
        let name = format!("popover {id}");
        let (button, content) = (self.button, self.content);
        let (disabled, label) = (button.disabled, button.name.clone());
        MorphPopover::new((id, "popover"))
            .open(state.read(cx).open)
            .disabled(disabled)
            .on_open_change(move |open, window, cx| set_open(&state, open, window, cx))
            .align(Align::Start)
            .aria_label(label.unwrap_or_default())
            .trigger(move |trigger, _, _| {
                button.opens(HasPopup::Dialog, trigger.open, &trigger.focus_handle)
            })
            .p_3()
            .content(move |handle, window, cx| tab::region(name).child(content(handle, window, cx)))
    }
}

/// A right-click menu over the box it is put in, which has to be `relative()`. Put it before the
/// box's other children: what they do with the press then comes first, so that `entries`, made
/// as the menu opens, can be about what was pressed. Without any, no menu opens.
pub fn context_menu(
    id: impl Into<ElementId>,
    entries: impl FnOnce(&mut Window, &mut App) -> Vec<MenuEntry> + 'static,
) -> RightClick {
    RightClick {
        id: id.into(),
        entries: Box::new(entries),
        down: px(0.0),
        on_close: Box::new(|_, _| {}),
    }
}

type OnClose = Box<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct RightClick {
    id: ElementId,
    entries: Entries,
    down: Pixels,
    on_close: OnClose,
}

impl RightClick {
    /// Opens this far under the pointer.
    pub fn down(mut self, down: Pixels) -> Self {
        self.down = down;
        self
    }

    pub fn on_close(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Box::new(f);
        self
    }
}

impl RenderOnce for RightClick {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = opened(&self.id, window, cx);
        let open = state.read(cx).open;
        let (entries, closed) = match shows(&self.id, open, window, cx) {
            true => ((self.entries)(window, cx), None),
            false => (vec![], Some(self.entries)),
        };
        // the press reaches this before the menu, which it opens
        let closed = Cell::new(closed);
        let none = move |window: &mut Window, cx: &mut App| {
            if closed.take().is_some_and(|e| e(window, cx).is_empty()) {
                cx.stop_propagation();
            }
        };
        let area = div().size_full();
        // Windows opens menus as the button is let go
        let area = if cfg!(target_os = "windows") {
            area.on_mouse_up(MouseButton::Right, move |_, window, cx| none(window, cx))
        } else {
            area.on_mouse_down(MouseButton::Right, move |_, window, cx| none(window, cx))
        };
        let on_close = self.on_close;
        div().absolute().inset_0().grid().child(
            ContextMenu::new(self.id)
                .open(open)
                .mt(self.down)
                .on_open_change(move |open, window, cx| {
                    set_open(&state, open, window, cx);
                    if !open {
                        on_close(window, cx);
                    }
                })
                .trigger(|_, _, _| area)
                .entries(entries),
        )
    }
}

/// A one-line text field, as high as a button.
pub fn text_input(field: &Entity<Field>) -> Input {
    let focus = field.downgrade();
    Input::new(("field", field.entity_id()))
        .field(field)
        .box_style(|b| b.h(px(36.0)))
        .text_style(|t| t.pr_3().text_size(rems(0.8125)))
        // (nothing to see: the only place in it that knows where it is)
        .right_icon(
            div()
                .relative()
                .w(px(8.0))
                .h_full()
                .child(in_sight(move |window, cx| {
                    focus
                        .read_with(cx, |f, _| f.is_focused(window))
                        .unwrap_or(false)
                })),
        )
}

/// Puts the caret in `field`.
pub fn focus(field: &Entity<Field>, window: &mut Window, cx: &mut App) {
    let handle = field.read(cx).focus_handle(cx);
    window.focus(&handle, cx);
}

/// The same, for a row of small buttons.
pub fn small_input(field: &Entity<Field>) -> Input {
    text_input(field)
        .box_style(|b| b.h(px(28.0)))
        .text_style(|t| t.pr_2p5().text_xs())
}

/// A text field of several lines, `rows` high, which scrolls past that; for a `Field` made with
/// `multiline(true)`. `name` is what VoiceOver calls it.
pub fn text_area(
    field: &Entity<Field>,
    rows: usize,
    name: impl Into<SharedString>,
) -> impl IntoElement {
    TextArea {
        field: field.clone(),
        rows,
        name: name.into(),
    }
}

#[derive(IntoElement)]
struct TextArea {
    field: Entity<Field>,
    rows: usize,
    name: SharedString,
}

impl RenderOnce for TextArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let line = window.rem_size() * 1.25;
        let theme = *cx.theme();
        let id = ("text-area", self.field.entity_id());
        let scroll = window.use_keyed_state(id, cx, |_, _| ScrollHandle::new());
        let scroll = scroll.read(cx).clone();
        let focused = self.field.read(cx).is_focused(window);
        let height = line * self.rows as f32;
        let pressed = self.field.clone();
        let area = div()
            .id(id)
            .w_full()
            .h(height + px(18.0))
            .px_3()
            .py_2()
            .rounded(px(14.0))
            .border_1()
            .border_color(if focused {
                theme.foreground.opacity(0.4)
            } else {
                theme.border
            })
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .cursor_text()
            .text_size(rems(0.8125))
            .line_height(line)
            // a press under the last line is the field's too
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                if !window.default_prevented() {
                    window.prevent_default();
                    pressed.update(cx, |field, cx| field.press(event, window, cx));
                }
            })
            .child(
                beui::field::field(&self.field)
                    .aria_label(self.name)
                    .keep_caret_in_view(&scroll)
                    .min_h(height),
            );
        div()
            .relative()
            .w_full()
            .child(area)
            .child(in_sight(move |_, _| focused))
    }
}

/// A choice from a list, as high as a small button, its text in line with a field's.
pub fn small_select(id: impl Into<ElementId>) -> Select {
    Select::new(id).trigger_style(|t| t.h(px(28.0)).pl_3p5().pr_3().text_xs())
}

/// A control at beui's own size: some of beui's parts follow the interface's font size (a rem) and
/// some do not, and a switch's thumb would miss its track's end.
pub struct OwnSize(pub AnyElement);

const REM: Option<Pixels> = Some(px(16.0));

impl Element for OwnSize {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout = window.with_rem_size(REM, |window| self.0.request_layout(window, cx));
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_rem_size(REM, |window| self.0.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_rem_size(REM, |window| self.0.paint(window, cx));
    }
}

/// A bar filled as far as `part` (0 to 1) of the work `name` says is done.
pub fn progress(id: impl Into<ElementId>, part: f32, name: &'static str) -> impl IntoElement {
    Progress {
        id: id.into(),
        part: part.clamp(0.0, 1.0),
        name,
    }
}

#[derive(IntoElement)]
struct Progress {
    id: ElementId,
    part: f32,
    name: &'static str,
}

impl RenderOnce for Progress {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use beui::motion::{Ease, Transition, animated};
        let theme = *cx.theme();
        let glide = Transition::tween(0.3, Ease::OUT);
        let part = animated((self.id.clone(), "part"), self.part, glide, window, cx);
        div()
            .id(self.id)
            .role(Role::ProgressIndicator)
            .aria_label(self.name)
            .aria_numeric_value(f64::from(self.part) * 100.0)
            .w_full()
            .h(px(4.0))
            .rounded_full()
            .overflow_hidden()
            .bg(theme.foreground.opacity(0.1))
            .child(
                div()
                    .h_full()
                    .w(relative(part))
                    .rounded_full()
                    .bg(theme.primary),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{MenuEntry, context_menu};
    use beui::dropdown_menu::MenuItem;
    use gpui_kit::{
        Context, IntoElement, Modifiers, MouseButton, Render, TestAppContext, Window, div, point,
        prelude::*, px,
    };

    /// A right-click anywhere in the box opens its menu, under what lies over it too.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn a_right_click_opens_the_menu(cx: &mut TestAppContext) {
        use gpui_kit::{App, component::Root};
        use std::{cell::Cell, rc::Rc};
        struct Area(Rc<Cell<bool>>);

        impl Render for Area {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let picked = self.0.clone();
                let entries = move |_: &mut Window, _: &mut App| {
                    let row = MenuItem::new("open")
                        .child(div().debug_selector(|| "open".into()).child("Open"))
                        .on_select(move |_, _| picked.set(true));
                    vec![row.into()]
                };
                div()
                    .relative()
                    .size(px(300.0))
                    .child(context_menu("menu", entries))
                    .child(div().size_full().child("over it"))
            }
        }

        cx.update(crate::ui::init);
        let picked = Rc::new(Cell::new(false));
        let area = picked.clone();
        let (_, cx) = cx.add_window_view(|window, cx| {
            let area = cx.new(|_| Area(area));
            Root::new(area, window, cx)
        });
        let at = point(px(150.0), px(250.0));
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        cx.run_until_parked();
        let row = cx.debug_bounds("open").expect("the menu shows");
        cx.simulate_click(row.center(), Modifiers::default());
        assert!(picked.get());
    }

    struct Page {
        rows: usize,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let rows = self.rows;
            div()
                .relative()
                .size_full()
                .child(context_menu("menu", move |_, _| {
                    (0..rows)
                        .map(|i| MenuEntry::from(MenuItem::new(i).label("Row")))
                        .collect()
                }))
        }
    }

    #[gpui_kit::test]
    fn a_right_click_menu_opens_only_with_rows(cx: &mut TestAppContext) {
        cx.update(crate::ui::init);
        for rows in [0, 2] {
            let (_, cx) = cx.add_window_view(|_, _| Page { rows });
            let at = point(px(50.0), px(50.0));
            cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update(|window, cx| window.simulate_next_frame(cx));
            }
            // an open menu has the keys
            let open = cx.update(|window, cx| window.focused(cx).is_some());
            assert_eq!(open, rows > 0);
        }
    }
}
