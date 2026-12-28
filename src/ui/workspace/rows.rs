// The rows of the project panel: what the file tree and the outline share. A list that draws only
// the rows in view, in beui's look (its file tree's measures, tighter), with a highlight that
// glides to the row under the pointer or the keys; the arrow keys and typing to find a row; and
// the field that filters the list.
use super::*;
use crate::ui::tab::in_sight;
use beui::interaction::focus_visible;
use beui::motion::{self, Ease, Transition, animated, animated_from, presence, reduced_motion};
use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation as _;

/// How tall each row is, in px.
pub(super) const ROW: f32 = 28.0;
/// How much deeper each level sits: under the name of what it is in would leave no room for the
/// names in a narrow panel.
const INDENT: f32 = 14.0;
/// From a row's left edge to its arrow.
const PAD: f32 = 8.0;
/// The arrow's column.
const ARROW: f32 = 12.0;
/// The room between the rows and the panel's edges.
pub(super) const MARGIN: f32 = 4.0;
/// The rows drawn past each edge of what is in view.
const OVERSCAN: usize = 4;
/// How long typing a name goes on: a letter after a longer pause begins another.
const TYPING: Duration = Duration::from_millis(1000);

actions!(
    project_panel,
    [
        RowUp,
        RowDown,
        RowLeft,
        RowRight,
        RowHome,
        RowEnd,
        RowPageUp,
        RowPageDown,
        ExtendUp,
        ExtendDown,
        ExtendHome,
        ExtendEnd,
        OpenRow,
        PreviewRow,
        LeaveRows,
        RenameRow,
        FilterRows,
    ]
);

/// Where the keys go to rows: a field among them (a name being typed) keeps its own.
pub const ROWS: &str = "Rows && !Input";

/// The fixed keys of both lists; the ones you can change are in ui::keymap.
pub fn bind_keys(cx: &mut App) {
    let on = Some(ROWS);
    cx.bind_keys([
        KeyBinding::new("up", RowUp, on),
        KeyBinding::new("down", RowDown, on),
        KeyBinding::new("left", RowLeft, on),
        KeyBinding::new("right", RowRight, on),
        KeyBinding::new("home", RowHome, on),
        KeyBinding::new("end", RowEnd, on),
        KeyBinding::new("pageup", RowPageUp, on),
        KeyBinding::new("pagedown", RowPageDown, on),
        KeyBinding::new("shift-up", ExtendUp, on),
        KeyBinding::new("shift-down", ExtendDown, on),
        KeyBinding::new("shift-home", ExtendHome, on),
        KeyBinding::new("shift-end", ExtendEnd, on),
        KeyBinding::new("enter", OpenRow, on),
        KeyBinding::new("space", PreviewRow, on),
        KeyBinding::new("escape", LeaveRows, on),
    ]);
    files_panel::bind_keys(cx);
}

/// A row of a list.
#[derive(Clone)]
pub(super) struct Row<T> {
    /// What tells it from the others, also from one frame to the next.
    pub id: SharedString,
    pub name: SharedString,
    pub depth: usize,
    /// Whether what is in it shows; none for a row that holds nothing.
    pub open: Option<bool>,
    pub data: T,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Move {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

/// What a move does: goes to a row, or folds or unfolds the one it is on.
#[derive(Debug, PartialEq)]
pub(super) enum Step {
    To(usize),
    Toggle,
}

/// Where `go` leads from the row `at` (none yet: from outside the list), `page` rows to a page.
pub(super) fn step<T>(rows: &[Row<T>], at: Option<usize>, go: Move, page: usize) -> Option<Step> {
    let last = rows.len().checked_sub(1)?;
    let Some(at) = at else {
        return Some(Step::To(if matches!(go, Move::Up | Move::End) {
            last
        } else {
            0
        }));
    };
    let row = &rows[at];
    let to = match go {
        Move::Up => at.checked_sub(1)?,
        Move::Down => (at < last).then_some(at + 1)?,
        Move::Home => 0,
        Move::End => last,
        Move::PageUp => at.saturating_sub(page),
        Move::PageDown => (at + page).min(last),
        Move::Right if row.open == Some(false) => return Some(Step::Toggle),
        Move::Right => {
            (row.open.is_some() && rows.get(at + 1)?.depth > row.depth).then_some(at + 1)?
        }
        Move::Left if row.open == Some(true) => return Some(Step::Toggle),
        Move::Left => rows[..at].iter().rposition(|r| r.depth < row.depth)?,
    };
    Some(Step::To(to))
}

/// The row whose name begins with what is typed, from `at` on and round again: the next one for a
/// first letter, the same one while it still fits a longer word.
fn typed<T>(rows: &[Row<T>], at: Option<usize>, text: &str) -> Option<usize> {
    let text = text.to_lowercase();
    // the same letter again and again goes through the names that begin with it
    let first = text.chars().next()?;
    let again = text.chars().all(|c| c == first);
    let text = if again { first.to_string() } else { text };
    let from = at.map_or(0, |at| at + usize::from(again));
    let fits = |i: &usize| rows[*i].name.to_lowercase().starts_with(&text);
    (from..rows.len()).chain(0..from.min(rows.len())).find(fits)
}

/// What a list keeps between frames.
pub(super) struct Rows {
    /// Its keys: the row they are on has them, so that VoiceOver reads it.
    pub focus: FocusHandle,
    pub scroll: ScrollHandle,
    /// The row the keys are on.
    pub cursor: Option<SharedString>,
    /// The field that filters it, and whether it shows.
    pub filter: Entity<TextField>,
    pub filtering: bool,
    _sub: Subscription,
    hovered: Option<SharedString>,
    typed: Option<(String, Instant)>,
    /// A row to scroll into view once it is there, and since when.
    reveal: Option<(SharedString, Instant)>,
    /// The rows last drawn (by where they are kept) and each one's place, for those that move to
    /// slide there.
    order: (usize, HashMap<SharedString, usize>),
    /// The row the highlight is on, or was last, whether it shows, and how often it came up: it
    /// appears in place and glides from there.
    highlight: usize,
    lit: bool,
    shown: usize,
}

impl Rows {
    pub fn new(side: Side, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let filter = match side {
            Side::Files => "Find a file",
            Side::Outline => "Find a heading",
        };
        let filter = cx.new(|cx| TextField::new(window, cx).placeholder(filter));
        let _sub = cx.subscribe_in(&filter, window, move |this, _, ev: &FieldEvent, _, cx| {
            if matches!(ev, FieldEvent::Change) {
                this.filter_rows(side, cx);
            }
        });
        Self {
            focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            cursor: None,
            filter,
            _sub,
            filtering: false,
            hovered: None,
            typed: None,
            reveal: None,
            order: Default::default(),
            highlight: 0,
            lit: false,
            shown: 0,
        }
    }

    /// What the filter has, in lower case; none when nothing is typed in it.
    pub fn query(&self, cx: &App) -> Option<String> {
        let text = self.filter.read(cx).text().trim().to_lowercase();
        (self.filtering && !text.is_empty()).then_some(text)
    }

    /// Scrolls `id` into view, as soon as it is among the rows.
    pub fn show(&mut self, id: impl Into<SharedString>) {
        self.reveal = Some((id.into(), Instant::now()));
    }

    pub fn at<T>(&self, rows: &[Row<T>]) -> Option<usize> {
        let id = self.cursor.as_ref()?;
        rows.iter().position(|r| r.id == *id)
    }

    /// The rows that fit in view.
    pub fn page(&self) -> usize {
        ((f32::from(self.scroll.bounds().size.height) / ROW) as usize).max(2) - 1
    }

    /// A character typed on the rows: the one it leads to.
    pub fn find<T>(&mut self, c: &str, rows: &[Row<T>]) -> Option<usize> {
        let mut text = match self.typed.take() {
            Some((text, at)) if at.elapsed() < TYPING => text,
            _ => String::new(),
        };
        text.push_str(c);
        let to = typed(rows, self.at(rows), &text);
        self.typed = Some((text, Instant::now()));
        to
    }

    /// Whether a name is being typed: a space is part of it then.
    pub fn typing(&self) -> bool {
        self.typed
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() < TYPING)
    }

    /// The row at `y` in the window, or past the last one.
    pub fn row_at(&self, y: Pixels) -> usize {
        let top = self.scroll.bounds().top() + self.scroll.offset().y;
        (f32::from(y - top) / ROW).max(0.0) as usize
    }

    /// How far down the list is scrolled, and how tall its view is.
    fn view(&self, count: usize, window: &Window) -> (f32, f32) {
        let height = match f32::from(self.scroll.bounds().size.height) {
            // not drawn yet
            h if h <= 0.0 => f32::from(window.viewport_size().height),
            h => h,
        };
        let most = (count as f32 * ROW - height).max(0.0);
        (
            (-f32::from(self.scroll.offset().y)).clamp(0.0, most),
            height,
        )
    }

    /// Scrolls as far as it must for the row waited for.
    fn scroll_to_waiting<T>(&mut self, rows: &[Row<T>], window: &Window) {
        let Some((id, since)) = &self.reveal else {
            return;
        };
        let found = rows.iter().position(|r| r.id == *id);
        let drawn = self.scroll.bounds().size.height > px(0.0);
        if let Some(at) = found.filter(|_| drawn) {
            let (from, height) = self.view(rows.len(), window);
            let top = at as f32 * ROW;
            let to = from.min(top).max(top + ROW - height);
            if to != from {
                self.scroll.set_offset(point(px(0.0), px(-to)));
            }
        }
        if found.is_some() && drawn || since.elapsed() > Duration::from_secs(5) {
            self.reveal = None;
        }
    }
}

/// Which of the panel's two lists.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Side {
    Files,
    Outline,
}

impl Side {
    fn id(self) -> &'static str {
        match self {
            Side::Files => "files",
            Side::Outline => "outline",
        }
    }

    /// The key context of its own commands, beside the one both have.
    fn context(self) -> &'static str {
        match self {
            Side::Files => "Rows Files",
            Side::Outline => "Rows Outline",
        }
    }
}

/// How a row stands among the others, for the one who draws it.
pub(super) struct Look {
    /// The keys are on it, and it is to be seen.
    pub ringed: bool,
    /// How far from its place it still is.
    offset: f32,
}

impl Workspace {
    pub(super) fn rows(&mut self, side: Side) -> &mut Rows {
        match side {
            Side::Files => &mut self.files.list,
            Side::Outline => &mut self.headings.list,
        }
    }

    /// The list of `rows`, each drawn by `draw` in the box this makes for it. `pinned` is drawn
    /// also out of view: it has a field with the keys.
    pub(super) fn draw_rows<T: 'static>(
        &mut self,
        (side, name): (Side, &'static str),
        rows: &Rc<[Row<T>]>,
        pinned: Option<usize>,
        mut draw: impl FnMut(&mut Self, usize, Look, &mut Window, &mut Context<Self>) -> AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let count = rows.len();
        let still = reduced_motion(cx) || self.rows(side).query(cx).is_some();
        let ringed = {
            let focus = self.rows(side).focus.clone();
            window.with_id(side.id(), |window| {
                focus_visible("ringed", &focus, window, cx)
            })
        };
        let state = self.rows(side);
        state.scroll_to_waiting(rows, window);
        let at = state.at(rows);
        // where the rows were, when they are others than in the last frame
        let (key, before) = (rows.as_ptr() as usize, &mut state.order);
        let moved = (before.0 != key && !still).then(|| std::mem::take(&mut before.1));
        if before.0 != key {
            let places = rows.iter().map(|r| r.id.clone()).zip(0..);
            *before = (
                key,
                if still {
                    HashMap::new()
                } else {
                    places.collect()
                },
            );
        }
        let hovered = |s: &Rows| {
            let id = s.hovered.as_ref()?;
            rows.iter().position(|r| r.id == *id)
        };
        let lit = hovered(state).or(at.filter(|_| ringed));
        state.shown += usize::from(lit.is_some() && !state.lit);
        state.lit = lit.is_some();
        state.highlight = lit.unwrap_or(state.highlight);
        let (lit, place, generation) = (state.lit, state.highlight, state.shown);
        let (scrolled, height) = state.view(count, window);
        let (focus, scroll) = (state.focus.clone(), state.scroll.clone());
        let highlight = window.with_id(side.id(), |window| {
            highlight(lit, place, generation, still, window, cx)
        });
        let first = ((scrolled / ROW) as usize).saturating_sub(OVERSCAN);
        let end = (((scrolled + height) / ROW).ceil() as usize + OVERSCAN).min(count);
        let view = first.min(end)..end;
        let outside = |i: &usize| !view.contains(i);
        let pinned = pinned.filter(outside);
        // (the row with the keys is drawn wherever it is, or they would be lost)
        let keyed = at.filter(outside).filter(|at| Some(*at) != pinned);
        let mut drawn = vec![];
        for i in view.clone().chain(pinned).chain(keyed) {
            let row = &rows[i];
            let id = row.id.clone();
            let offset = if still {
                0.0
            } else {
                window.with_id((ElementId::from(id.clone()), side.id()), |window| {
                    slide(i, moved.as_ref().map(|m| m.get(&row.id)), window, cx)
                })
            };
            let look = Look {
                ringed: ringed && at == Some(i),
                offset,
            };
            let body = draw(self, i, look, window, cx);
            drawn.push(body);
        }
        let list = div()
            .id(side.id())
            .debug_selector(move || side.id().into())
            .key_context(side.context())
            .role(Role::Tree)
            .aria_label(name)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .when(at.is_none(), |d| {
                let keys = focus.clone();
                d.track_focus(&focus)
                    .child(in_sight(move |window, _| keys.is_focused(window)))
            })
            .on_mouse_down(MouseButton::Left, {
                let focus = focus.clone();
                move |_, window, cx| window.focus(&focus, cx)
            })
            .on_mouse_down(MouseButton::Right, {
                let focus = focus.clone();
                move |_, window, cx| window.focus(&focus, cx)
            })
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                if !inside && this.rows(side).hovered.take().is_some() {
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                this.type_on_rows(side, ev, window, cx)
            }));
        let list = row_keys(list, side, cx);
        list.child(
            div()
                .relative()
                .w_full()
                .h(px(count as f32 * ROW))
                .children(highlight)
                .children(drawn),
        )
    }

    /// The box of a row: what the pointer and the keys do with it is put on it by its list.
    pub(super) fn row_box<T>(
        &mut self,
        side: Side,
        i: usize,
        row: &Row<T>,
        look: &Look,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = row.id.clone();
        let state = self.rows(side);
        let on = state.cursor.as_ref() == Some(&id);
        let focus = state.focus.clone();
        div()
            .id(id.clone())
            .debug_selector(move || {
                format!(
                    "{}-{i}",
                    if side == Side::Files {
                        "row"
                    } else {
                        "heading"
                    }
                )
            })
            .absolute()
            .top(px(i as f32 * ROW + look.offset))
            .left_0()
            .w_full()
            .h(px(ROW))
            .flex()
            .items_center()
            .pl(px(PAD + row.depth as f32 * INDENT))
            .pr(px(PAD))
            .rounded(px(ROW / 2.0))
            .text_size(rems(0.8125))
            .whitespace_nowrap()
            .cursor_pointer()
            .role(Role::TreeItem)
            .aria_level(row.depth + 1)
            .when_some(row.open, |d, open| d.aria_expanded(open))
            .when(on, |d| {
                d.track_focus(&focus)
                    .child(in_sight(move |window, _| focus.is_focused(window)))
            })
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                let state = this.rows(side);
                if *inside && state.hovered.as_ref() != Some(&id) {
                    state.hovered = Some(id.clone());
                    cx.notify();
                }
            }))
            .children(guides(row.depth, cx))
            .when(look.ringed, |d| d.child(ring(cx)))
    }

    fn move_on_rows(
        &mut self,
        side: Side,
        go: Move,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = self.rows(side);
        let (page, cursor) = (list.page(), list.cursor.clone());
        let step = match side {
            Side::Files => step(
                &self.files.shown,
                self.files.list.at(&self.files.shown),
                go,
                page,
            ),
            Side::Outline => {
                let rows = &self.headings.shown;
                step(rows, self.headings.list.at(rows), go, page)
            }
        };
        match (step, side) {
            (Some(Step::To(i)), Side::Files) => self.go_to_file(i, extend, cx),
            (Some(Step::To(i)), Side::Outline) => self.go_to_heading(i, cx),
            (Some(Step::Toggle), Side::Files) => {
                let at = cursor.and_then(|id| self.files.shown.iter().position(|r| r.id == id));
                if let Some(i) = at {
                    self.open_file_row(i, false, window, cx)
                }
            }
            (Some(Step::Toggle), Side::Outline) => {
                if let Some(i) = self.headings.list.at(&self.headings.shown) {
                    self.toggle_heading(i, cx)
                }
            }
            (None, _) => {}
        }
    }

    fn open_row(&mut self, side: Side, keys: bool, window: &mut Window, cx: &mut Context<Self>) {
        match side {
            Side::Files => {
                if let Some(i) = self.files.list.at(&self.files.shown) {
                    self.open_file_row(i, keys, window, cx)
                }
            }
            Side::Outline => {
                if let Some(i) = self.headings.list.at(&self.headings.shown) {
                    self.open_heading_row(i, keys, window, cx)
                }
            }
        }
    }

    fn find_row(&mut self, side: Side, text: &str, cx: &mut Context<Self>) {
        match side {
            Side::Files => {
                let rows = self.files.shown.clone();
                if let Some(i) = self.files.list.find(text, &rows) {
                    self.go_to_file(i, false, cx)
                }
            }
            Side::Outline => {
                let rows = self.headings.shown.clone();
                if let Some(i) = self.headings.list.find(text, &rows) {
                    self.go_to_heading(i, cx)
                }
            }
        }
    }

    fn rename_row(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        match side {
            Side::Files => {
                if let [rel] = &self.files.picked()[..] {
                    self.start_rename(rel.clone(), window, cx)
                }
            }
            Side::Outline => {
                if let Some(id) = self.headings.list.cursor.clone() {
                    self.start_retitle(id, window, cx)
                }
            }
        }
    }

    fn type_on_rows(
        &mut self,
        side: Side,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &ev.keystroke;
        let m = &key.modifiers;
        let plain = !(m.platform || m.control || m.alt || m.function);
        let text = key
            .key_char
            .as_ref()
            .filter(|c| plain && !c.chars().any(char::is_control) && !c.trim().is_empty());
        if let Some(text) = text.filter(|_| self.rows(side).focus.is_focused(window)) {
            self.find_row(side, text, cx);
            cx.stop_propagation();
        }
    }

    /// The filter gone and all rows back; `keys`: they go to the list.
    pub(super) fn close_filter(
        &mut self,
        side: Side,
        keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.rows(side);
        state.filtering = false;
        let (field, focus) = (state.filter.clone(), state.focus.clone());
        field.update(cx, |f, cx| f.set_text("", cx));
        self.filter_rows(side, cx);
        if let Some(id) = self.rows(side).cursor.clone() {
            // where it was found, among all the others now
            match side {
                Side::Files => self.reveal(&id, cx),
                Side::Outline => self.reveal_heading(&id, cx),
            }
            self.rows(side).show(id);
        }
        if keys {
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    fn filter_rows(&mut self, side: Side, cx: &mut Context<Self>) {
        match side {
            Side::Files => self.filter_files(cx),
            Side::Outline => self.filter_headings(cx),
        }
    }

    /// The field that filters a list, under its title: Enter opens the first that is found, Down
    /// and Tab go to the list, Escape closes it.
    pub(super) fn filter_bar(&mut self, side: Side, cx: &mut Context<Self>) -> Option<Div> {
        let state = self.rows(side);
        if !state.filtering {
            return None;
        }
        let (field, focus) = (state.filter.clone(), state.focus.clone());
        // (not a `Button`: Tab passes it by, as Escape does the same)
        let hover = cx.theme().list_hover;
        let clear = div()
            .id((side.id(), 1usize))
            .flex()
            .flex_none()
            .size(px(24.0))
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(move |d| d.bg(hover))
            .role(Role::Button)
            .aria_label("Close")
            .child(Icon::default().path("icons/x.svg").size(px(14.0)))
            .on_click(
                cx.listener(move |this, _, window, cx| this.close_filter(side, true, window, cx)),
            );
        let clear = crate::ui::controls::tooltip((side.id(), 2usize), "Close (Esc)", clear);
        let input = small_input(&field)
            .aria_label(match side {
                Side::Files => "Find a file",
                Side::Outline => "Find a heading",
            })
            .on_submit(cx.listener(move |this, _: &str, window, cx| {
                this.open_row(side, true, window, cx);
                this.close_filter(side, false, window, cx);
            }));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .px_2()
                .pb_1()
                .debug_selector(move || format!("{}-filter", side.id()))
                .capture_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                    match ev.keystroke.key.as_str() {
                        "escape" => this.close_filter(side, true, window, cx),
                        "down" => window.focus(&focus, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                }))
                .child(div().flex_1().min_w_0().child(input))
                .child(clear),
        )
    }

    /// The filter of a list shown with the keys in it.
    pub(super) fn open_filter(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        match side {
            Side::Files => self.files.open = true,
            Side::Outline => self.headings.open = true,
        }
        let state = self.rows(side);
        let first = !std::mem::replace(&mut state.filtering, true);
        let field = state.filter.clone();
        if first && side == Side::Files {
            self.look_at_all(cx);
        }
        crate::ui::controls::focus(&field, window, cx);
        cx.notify();
    }
}

/// The keys both lists have, each on its own.
fn row_keys(list: Stateful<Div>, side: Side, cx: &mut Context<Workspace>) -> Stateful<Div> {
    macro_rules! moves {
        ($list:expr, $($action:ident => $go:ident, $extend:literal);* $(;)?) => {
            $list$(.on_action(cx.listener(move |this, _: &$action, window, cx| {
                this.move_on_rows(side, Move::$go, $extend, window, cx)
            })))*
        };
    }
    moves!(list,
        RowUp => Up, false;
        RowDown => Down, false;
        RowLeft => Left, false;
        RowRight => Right, false;
        RowHome => Home, false;
        RowEnd => End, false;
        RowPageUp => PageUp, false;
        RowPageDown => PageDown, false;
        ExtendUp => Up, true;
        ExtendDown => Down, true;
        ExtendHome => Home, true;
        ExtendEnd => End, true;
    )
    .on_action(
        cx.listener(move |this, _: &OpenRow, window, cx| this.open_row(side, true, window, cx)),
    )
    .on_action(cx.listener(move |this, _: &PreviewRow, window, cx| {
        // part of a name being typed, else it opens the row and leaves the keys here
        if this.rows(side).typing() {
            this.find_row(side, " ", cx)
        } else {
            this.open_row(side, false, window, cx)
        }
    }))
    .on_action(
        cx.listener(move |this, _: &RenameRow, window, cx| this.rename_row(side, window, cx)),
    )
    .on_action(
        cx.listener(move |this, _: &FilterRows, window, cx| this.open_filter(side, window, cx)),
    )
    .on_action(cx.listener(move |this, _: &LeaveRows, window, cx| {
        let done = match side {
            _ if cx.stop_active_drag(window) => true,
            Side::Files => this.let_go(cx),
            Side::Outline => this.cancel_retitle(window, cx),
        };
        if done {
            return;
        }
        this.take_keys(window, cx)
    }))
}

/// The highlight behind the row at `place`, or fading there.
fn highlight(
    lit: bool,
    place: usize,
    generation: usize,
    still: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<Div> {
    let quick = |t| if still { Transition::NONE } else { t };
    let fade = quick(Transition::tween(0.2, Ease::OUT));
    let shown = presence("lit", lit, fade, fade, window, cx)?;
    let top = place as f32 * ROW;
    let top = animated(
        ("glide", generation),
        top,
        quick(motion::SPRING_LAYOUT),
        window,
        cx,
    );
    Some(
        div()
            .absolute()
            .top(px(top))
            .left_0()
            .w_full()
            .h(px(ROW))
            .rounded(px(ROW / 2.0))
            .opacity(shown.progress.clamp(0.0, 1.0))
            .bg(cx.theme().list_hover),
    )
}

/// How far row `at` still is from its place: it springs there from where it `was` when the rows
/// around it changed. A row that only scrolls into view is at rest, one that is new too.
fn slide(at: usize, was: Option<Option<&usize>>, window: &mut Window, cx: &mut App) -> f32 {
    // (from no farther than a view away: it would fly through the whole list)
    let from = match was {
        Some(Some(was)) => (*was).clamp(at.saturating_sub(40), at + 40),
        _ => at,
    };
    let (from, to) = (from as f32 * ROW, at as f32 * ROW);
    let spring = motion::SPRING_LAYOUT_FROM_REST;
    animated_from("place", from, to, spring, window, cx) - to
}

/// The ring around a row (inside it: outside, the panel's edge would cut it).
pub(super) fn ring(cx: &App) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(px(ROW / 2.0))
        .border_2()
        .border_color(cx.theme().ring)
}

/// The faint lines down a row under each folder or section it is in, joined up from row to row.
fn guides(depth: usize, cx: &App) -> Vec<Div> {
    let color = cx.theme().sidebar_foreground.opacity(0.15);
    let left = |level: usize| PAD + level as f32 * INDENT + ARROW / 2.0;
    let line = |level| {
        div()
            .absolute()
            .top_0()
            .h_full()
            .left(px(left(level)))
            .w(px(1.0))
    };
    (0..depth).map(|level| line(level).bg(color)).collect()
}

/// The arrow of a row that holds others, turning as it opens; its room, for one that does not.
pub(super) fn arrow(
    id: &SharedString,
    open: Option<bool>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let column = div().flex_none().w(px(ARROW)).flex().justify_center();
    let Some(open) = open else {
        return column;
    };
    let turn = if reduced_motion(cx) {
        Transition::NONE
    } else {
        motion::SPRING_SWAP
    };
    let quarter = std::f32::consts::FRAC_PI_2;
    let angle = if open { quarter } else { 0.0 };
    let angle = animated(
        (ElementId::from(id.clone()), "arrow"),
        angle,
        turn,
        window,
        cx,
    );
    column.child(
        Icon::default()
            .path("icons/chevron-right.svg")
            .size(px(ARROW))
            .rotate(radians(angle))
            .text_color(cx.theme().muted_foreground),
    )
}

/// Where a name is cut when it does not fit: its extension and the letters before it stay, as the
/// names of a project's files often differ there only.
fn split(name: &str) -> usize {
    let ends = name.grapheme_indices(true).count();
    let dot = name.rfind('.').filter(|&i| i > 0 && name.len() - i <= 6);
    if ends <= 10 || dot.is_none() {
        return name.len();
    }
    let stem = &name[..dot.unwrap_or(name.len())];
    let kept = stem.grapheme_indices(true).rev().nth(2);
    kept.map_or(name.len(), |(i, _)| i)
}

/// Where `name` begins to differ from the one of `others` most like it: at the start of the word
/// or number that does.
fn differs(name: &str, others: &[Option<SharedString>]) -> usize {
    let same = |other: &SharedString| {
        let pairs = name.chars().zip(other.chars());
        let same = pairs.take_while(|(a, b)| a.to_lowercase().eq(b.to_lowercase()));
        same.map(|(a, _)| a.len_utf8()).sum::<usize>()
    };
    let at = others.iter().flatten().map(same).max().unwrap_or(0);
    let word = name[..at].trim_end_matches(char::is_alphanumeric).len();
    // (a long word shows from where it differs)
    if at - word <= 6 { word } else { at }
}

/// `name` as it fits in `room`: cut short in its middle, one without an extension at its end; but
/// where it differs from the names beside it, `others`, it shows. None when the whole of it fits.
pub(super) fn cut(
    name: &str,
    others: &[Option<SharedString>],
    room: f32,
    medium: bool,
    window: &Window,
) -> Option<SharedString> {
    let shape = |text: &str| {
        let mut face = font(beui::font::SANS);
        if medium {
            face.weight = FontWeight::MEDIUM;
        }
        let run = TextRun {
            len: text.len(),
            font: face,
            color: black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size = window.rem_size() * 0.8125;
        let text = SharedString::from(text.to_string());
        window.text_system().shape_line(text, size, &[run], None)
    };
    let whole = shape(name);
    if f32::from(whole.width()) <= room {
        return None;
    }
    let wide = |text: &str| f32::from(shape(text).width());
    // as much of the start of `text` as is `wide`
    let start = |text: &str, wide: f32| {
        let line = shape(text);
        let end = line.index_for_x(px(wide.max(0.0))).unwrap_or(text.len());
        text[..text.floor_char_boundary(end)].trim_end().to_string()
    };
    // (more of the ending where there is room: the names of plots differ late)
    let ending = whole.width() - px(room * 0.4);
    let at = match split(name) {
        at if at < name.len() => at.min(whole.index_for_x(ending).unwrap_or(at)),
        at => at,
    };
    let (head, tail) = name.split_at(name.floor_char_boundary(at));
    let shown = start(head, room - wide(&format!("…{tail}")));
    if shown.chars().count() < 3 {
        // hardly any room: the extension alone after its start, or not even that
        let end = name.rfind('.').map_or("", |i| &name[i..]);
        let short = start(name, room - wide(&format!("…{end}")));
        return Some(match short.chars().count() {
            0..2 => format!("{}…", start(name, room - wide("…"))).into(),
            _ => format!("{short}…{end}").into(),
        });
    }
    let own = differs(name, others);
    if own < shown.len() || own >= name.len() - tail.len() {
        return Some(format!("{shown}…{tail}").into());
    }
    // what tells it apart would be cut: from there to the end, or as far as there is room for
    let rest = &name[own..];
    let left = room - wide(&format!("…{rest}"));
    if left > room * 0.1 {
        return Some(format!("{}…{rest}", start(name, left)).into());
    }
    let first = start(name, room * 0.15);
    let end = &name[split(name)..];
    let middle = start(rest, room - wide(&format!("{first}……{end}")));
    Some(format!("{first}…{middle}…{end}").into())
}

/// The room a row at `depth` has for its name and what stands beside it, `width` wide.
pub(super) fn room(width: f32, depth: usize) -> f32 {
    width - PAD * 2.0 - depth as f32 * INDENT - ARROW
}

/// The bar at the start of the row that is in view beside the panel.
pub(super) fn here(cx: &App) -> Div {
    div()
        .absolute()
        .left(px(2.0))
        .top(px((ROW - 14.0) / 2.0))
        .w(px(3.0))
        .h(px(14.0))
        .rounded_full()
        .bg(cx.theme().sidebar_foreground)
}

/// The field a row's name is typed in; why it cannot be is under it, over the rows there.
pub(super) fn field(
    field: &Entity<TextField>,
    error: Option<String>,
    label: &'static str,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    div()
        .relative()
        .w_full()
        // (the press is the field's: the list would take the keys)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            small_input(field)
                .aria_label(label)
                .box_style(|b| b.h(px(24.0))),
        )
        .children(error.map(|why| {
            deferred(
                div()
                    .absolute()
                    .top(px(26.0))
                    .left_0()
                    .w_full()
                    .px_2()
                    .py_1()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.popover)
                    .shadow_md()
                    .text_xs()
                    .whitespace_normal()
                    .text_color(theme.danger)
                    .child(why),
            )
        }))
}

/// `row` with a tooltip, when it has something to say that does not show.
pub(super) fn tipped(id: SharedString, tip: SharedString, row: Stateful<Div>) -> AnyElement {
    if tip.is_empty() {
        return row.into_any_element();
    }
    crate::ui::controls::tooltip(id, tip, row)
        .side(beui::overlay::Side::Right)
        .into_any_element()
}

/// `list` in its margins, with its scrollbar over it.
pub(super) fn scrolls(list: Stateful<Div>, scroll: &ScrollHandle) -> Div {
    use gpui_kit::component::scroll::ScrollableElement as _;
    div()
        .size_full()
        .px(px(MARGIN))
        .child(list)
        .vertical_scrollbar(scroll)
}

/// Whether each word of `query` is in `name` (both in lower case).
pub(super) fn matches(name: &str, query: &str) -> bool {
    query.split_whitespace().all(|word| name.contains(word))
}

/// The names before and after row `i` among those beside it.
pub(super) fn siblings<T>(rows: &[Row<T>], i: usize) -> [Option<SharedString>; 2] {
    // (not far: past the rows of a large open folder the names are alike only by chance)
    const NEAR: usize = 200;
    let depth = rows[i].depth;
    let beside = |rows: &mut dyn Iterator<Item = &Row<T>>| {
        rows.take(NEAR)
            .take_while(|r| r.depth >= depth)
            .find(|r| r.depth == depth)
            .map(|r| r.name.clone())
    };
    [
        beside(&mut rows[..i].iter().rev()),
        beside(&mut rows[i + 1..].iter()),
    ]
}

/// What an empty list says.
pub(super) fn nothing(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .p_4()
        .flex()
        .flex_col()
        .items_center()
        .gap_3()
        .text_xs()
        .text_center()
        .text_color(cx.theme().muted_foreground)
        .child(div().w_full().child(text.into()))
}

/// The rows from `a` to `b`, whichever is first.
pub(super) fn between(a: usize, b: usize) -> Range<usize> {
    a.min(b)..a.max(b) + 1
}

#[cfg(test)]
mod tests {
    use super::{Move, Row, Step, differs, siblings, split, step, typed};

    fn rows(of: &[(&'static str, usize, Option<bool>)]) -> Vec<Row<()>> {
        of.iter()
            .map(|&(name, depth, open)| Row {
                id: name.into(),
                name: name.into(),
                depth,
                open,
                data: (),
            })
            .collect()
    }

    #[test]
    fn arrows_go_through_the_rows_fold_and_go_to_the_folder() {
        let rows = rows(&[
            ("a", 0, Some(true)),
            ("a/b", 1, Some(false)),
            ("a/c", 1, None),
            ("d", 0, None),
        ]);
        let go = |at: usize, m| step(&rows, Some(at), m, 2);
        assert_eq!(go(0, Move::Down), Some(Step::To(1)));
        assert_eq!(go(3, Move::Down), None);
        assert_eq!(go(0, Move::Up), None);
        assert_eq!(go(0, Move::Right), Some(Step::To(1)), "into an open folder");
        assert_eq!(go(1, Move::Right), Some(Step::Toggle));
        assert_eq!(go(2, Move::Right), None);
        assert_eq!(go(0, Move::Left), Some(Step::Toggle));
        assert_eq!(go(2, Move::Left), Some(Step::To(0)), "to its folder");
        assert_eq!(go(3, Move::Left), None);
        assert_eq!(go(2, Move::Home), Some(Step::To(0)));
        assert_eq!(go(0, Move::End), Some(Step::To(3)));
        assert_eq!(go(0, Move::PageDown), Some(Step::To(2)));
        // from outside: the first row, or the last
        assert_eq!(step(&rows, None, Move::Down, 2), Some(Step::To(0)));
        assert_eq!(step(&rows, None, Move::Up, 2), Some(Step::To(3)));
        assert_eq!(step::<()>(&[], None, Move::Down, 2), None);
    }

    #[test]
    fn typing_finds_the_next_name_that_begins_so() {
        let rows = rows(&[
            ("main.tex", 0, None),
            ("macros.tex", 0, None),
            ("My notes.txt", 0, None),
            ("refs.bib", 0, None),
        ]);
        assert_eq!(typed(&rows, Some(0), "m"), Some(1), "the next one");
        assert_eq!(typed(&rows, Some(1), "mm"), Some(2));
        assert_eq!(typed(&rows, Some(2), "mmm"), Some(0), "and round again");
        assert_eq!(typed(&rows, Some(1), "my "), Some(2));
        assert_eq!(typed(&rows, Some(2), "my n"), Some(2), "it still fits");
        assert_eq!(typed(&rows, None, "r"), Some(3));
        assert_eq!(typed(&rows, Some(3), "x"), None);
    }

    #[test]
    fn a_long_name_keeps_its_ending() {
        let cut = |name: &str| {
            let at = split(name);
            (name[..at].to_string(), name[at..].to_string())
        };
        let parts = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            cut("temperature-of-the-rod-01.pdf"),
            parts("temperature-of-the-rod", "-01.pdf")
        );
        assert_eq!(
            cut("main.tex"),
            parts("main.tex", ""),
            "a short one is whole"
        );
        assert_eq!(
            cut("a folder with a long name"),
            parts("a folder with a long name", "")
        );
        assert_eq!(
            cut("wärmeleitungsgleichung.tex"),
            parts("wärmeleitungsgleich", "ung.tex")
        );
        assert_eq!(
            cut(".gitattributes-and-more"),
            parts(".gitattributes-and-more", "")
        );
    }

    #[test]
    fn what_tells_a_name_apart_is_found() {
        let from = |name: &str, others: [&str; 2]| {
            let others = others.map(|o| (!o.is_empty()).then(|| o.to_string().into()));
            name[differs(name, &others)..].to_string()
        };
        let ten = "rod-after-ten-minutes.png";
        assert_eq!(
            from(ten, ["", "rod-after-twenty-minutes.png"]),
            "ten-minutes.png"
        );
        assert_eq!(
            from("plot 12.png", ["plot 11.png", "plot 2.png"]),
            "12.png",
            "the number"
        );
        assert_eq!(from("Größe-a.png", ["größe-b.png", ""]), "a.png");
        assert_eq!(from("a.png", ["", ""]), "a.png");
        let rows = rows(&[
            ("d", 0, Some(true)),
            ("d/a", 1, None),
            ("d/b", 1, Some(true)),
            ("d/b/x", 2, None),
            ("d/c", 1, None),
            ("e", 0, None),
        ]);
        let of = |i| siblings(&rows, i).map(|s| s.map(|s| s.to_string()).unwrap_or_default());
        assert_eq!(of(4), ["d/b", ""], "past what is in the folder before it");
        assert_eq!(of(0), ["", "e"]);
    }
}
