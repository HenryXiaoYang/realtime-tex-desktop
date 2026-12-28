// What the Settings window lists: pages of groups of rows, each a title and its control.
use super::model::AppSettings;
use beui::ActiveTheme as _;
use beui::card::Card;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;

/// How wide a text field, a list or a font field is.
pub(super) const FIELD: Pixels = px(240.0);

pub(super) struct Page {
    pub title: &'static str,
    /// Its icon's file name.
    pub icon: &'static str,
    pub groups: Vec<Group>,
}

pub(super) struct Group {
    pub title: Option<&'static str>,
    pub rows: Vec<Row>,
}

pub(super) fn group(title: &'static str, rows: impl IntoIterator<Item = Row>) -> Group {
    Group {
        title: Some(title),
        rows: rows.into_iter().collect(),
    }
}

type Draw = Rc<dyn Fn(&Row, &mut Window, &mut App) -> AnyElement>;

#[derive(Clone)]
pub(super) struct Row {
    /// Its name on its page, for VoiceOver and as the key of what its control remembers too.
    pub title: &'static str,
    /// Words the search finds it by, besides its title.
    keywords: Vec<&'static str>,
    /// The control takes the row's width, under the title.
    wide: bool,
    pub disabled: bool,
    draw: Draw,
    /// Whether the setting differs from its default, and putting it back.
    changed: Rc<dyn Fn(&App) -> bool>,
    pub reset: Rc<dyn Fn(&mut App)>,
}

impl Row {
    pub fn new<E: IntoElement>(
        title: &'static str,
        control: impl Fn(&Row, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        Self {
            title,
            keywords: Vec::new(),
            wide: false,
            disabled: false,
            draw: Rc::new(move |row, window, cx| control(row, window, cx).into_any_element()),
            changed: Rc::new(|_| false),
            reset: Rc::new(|_| {}),
        }
    }

    pub fn keywords(mut self, words: impl IntoIterator<Item = &'static str>) -> Self {
        self.keywords = words.into_iter().collect();
        self
    }

    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The page's reset puts this setting back to its default.
    pub fn resets<T: PartialEq + 'static>(
        mut self,
        get: fn(&AppSettings) -> T,
        set: fn(&mut AppSettings, T),
    ) -> Self {
        let default = || AppSettings::default();
        self.changed = Rc::new(move |cx| get(AppSettings::get(cx)) != get(&default()));
        self.reset = Rc::new(move |cx| AppSettings::set(cx, |s| set(s, get(&default()))));
        self
    }

    /// The key of a part of its control.
    pub fn key(&self, part: &str) -> SharedString {
        format!("{} {part}", self.title).into()
    }

    pub fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        std::iter::once(&self.title)
            .chain(&self.keywords)
            .any(|word| word.to_lowercase().contains(&query))
    }

    pub fn is_changed(&self, cx: &App) -> bool {
        (self.changed)(cx)
    }

    /// The title with the control at the row's end, or on a line of its own where the window is
    /// too narrow for both.
    fn draw(&self, window: &mut Window, cx: &mut App) -> Div {
        let control = div()
            .debug_selector(|| format!("control-{}", self.title))
            .child(OwnSize((self.draw)(self, window, cx)));
        let title = div()
            .text_sm()
            .when(self.disabled, |d| d.opacity(0.5))
            .child(self.title);
        let row = div()
            .debug_selector(|| format!("row-{}", self.title))
            .w_full()
            .min_h(px(48.0))
            .px_4()
            .py(px(10.0))
            .flex()
            .gap_x_4()
            .gap_y_2();
        if self.wide {
            row.flex_col().child(title).child(control)
        } else {
            row.flex_wrap()
                .items_center()
                .child(title.flex_1().min_w(px(180.0)))
                .child(control.flex_none().max_w_full())
        }
    }
}

impl Group {
    /// Its title over a card of its rows.
    pub fn draw(&self, window: &mut Window, cx: &mut App) -> Div {
        let theme = *cx.theme();
        let rows = self.rows.iter().enumerate().map(|(ix, row)| {
            row.draw(window, cx)
                .when(ix > 0, |d| d.border_t_1().border_color(theme.border))
        });
        let rows: Vec<Div> = rows.collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(self.title.map(|title| {
                div()
                    .px_1()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.muted_foreground)
                    .child(title)
            }))
            .child(
                Card::new(self.title.unwrap_or("card"))
                    .py_0()
                    .gap_0()
                    .children(rows),
            )
    }
}

/// A control at beui's own size: some of beui's parts follow the interface's font size (a rem) and
/// some do not, and a switch's thumb would miss its track's end.
struct OwnSize(AnyElement);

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
