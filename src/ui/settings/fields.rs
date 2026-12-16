// The Settings window's controls, each reading and writing one setting: switches, numbers,
// dropdowns, text, paths, fonts, themes, colours and the accent.
use super::model::AppSettings;
use crate::ui::Tip;
use crate::ui::palette;
use crate::ui::setting::{NumberFieldOptions, RenderOptions, SettingField, SettingGroup};
use crate::ui::themes;
use gpui_kit::base::Scrollbar;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Colorize, Disableable, Icon, Sizable, ThemeMode, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::rc::Rc;

/// The accents offered beside a colour of one's own: each named, and its setting ("" is the
/// theme's own green, theme.json's).
pub(crate) const ACCENTS: [(&str, &str); 8] = [
    ("Green", ""),
    ("Blue", "#3557D4"),
    ("Purple", "#7C4DDB"),
    ("Pink", "#C93A85"),
    ("Red", "#CF3A3A"),
    ("Orange", "#C2570C"),
    ("Teal", "#0E7C86"),
    ("Graphite", "#5B6472"),
];

pub(crate) const THEME_GREEN: &str = "#3D7A2E";

/// A ring around a swatch, in its colour when `on`.
fn ring(color: Hsla, on: bool) -> Div {
    div()
        .size(px(22.0))
        .rounded_full()
        .border_2()
        .border_color(if on { color } else { transparent_black() })
        .flex()
        .items_center()
        .justify_center()
}

struct AccentField {
    picker: Entity<ColorPickerState>,
    _sub: Subscription,
}

/// The accent of the theme on screen: a round swatch for each of ACCENTS, the one in use ringed,
/// then the color picker for any other colour, which shows that colour while it is the accent.
pub(super) fn accent_field(options: &RenderOptions, window: &mut Window, cx: &mut App) -> Div {
    let current = themes::page_color(themes::ACCENT, cx)
        .map(palette::hex)
        .unwrap_or_default();
    let custom = !ACCENTS.iter().any(|(_, v)| *v == current);
    let state = window.use_keyed_state(field_key("accent", options), cx, |window, cx| {
        let picker = cx.new(|cx| ColorPickerState::new(window, cx));
        let _sub = cx.subscribe(&picker, |_, _, ev: &ColorPickerEvent, cx| {
            if let ColorPickerEvent::Change(Some(c)) = ev {
                themes::set_color(
                    themes::ACCENT,
                    Some(palette::hex(Hsla { a: 1.0, ..*c })),
                    cx,
                );
            }
        });
        AccentField { picker, _sub }
    });
    // the picker opens at the accent in use
    let shown = palette::hex_color(if current.is_empty() {
        THEME_GREEN
    } else {
        &current
    })
    .unwrap_or_default();
    let picker = state.read(cx).picker.clone();
    show_in_picker(&picker, Some(shown), window, cx);
    h_flex()
        .gap_1()
        .children(ACCENTS.map(|(name, value)| {
            let color = palette::hex_color(if value.is_empty() { THEME_GREEN } else { value })
                .unwrap_or_default();
            Button::new(SharedString::from(format!("accent-{name}")))
                .ghost()
                .p_0()
                .size(px(26.0))
                .rounded_full()
                .disabled(options.is_disabled())
                .accessibility_label(name)
                .tooltip(name)
                .child(
                    ring(color, !custom && current == value)
                        .child(div().size(px(14.0)).rounded_full().bg(color)),
                )
                .on_click(move |_, _, cx| {
                    let v = (!value.is_empty()).then(|| value.to_string());
                    themes::set_color(themes::ACCENT, v, cx)
                })
        }))
        .child(picker_button(
            &picker,
            ring(shown, custom).id("accent-custom").child(if custom {
                div()
                    .size(px(14.0))
                    .rounded_full()
                    .bg(shown)
                    .into_any_element()
            } else {
                Icon::default()
                    .path("icons/pipette.svg")
                    .size(px(14.0))
                    .into_any_element()
            }),
            "Custom color".into(),
            if custom {
                palette::hex(shown).into()
            } else {
                "Custom color".into()
            },
            window,
            cx,
        ))
}

/// A group of settings. The page leaves 1 rem beside its list for focus rings, but the
/// scrollbar's track, opaque while it shows, takes 16 px of the list's right edge: the group
/// keeps clear of it the 3 px ring of a control on its right edge, at every interface font size.
pub(super) fn group(cx: &App) -> SettingGroup {
    let clear = Scrollbar::width() + px(4.0) - cx.theme().font_size;
    SettingGroup::new().pr(clear.max(px(0.0)))
}

/// A switch for a setting.
pub(super) fn switch(
    get: fn(&AppSettings) -> bool,
    set: fn(&mut AppSettings, bool),
) -> SettingField<bool> {
    SettingField::switch(
        move |cx| get(AppSettings::get(cx)),
        move |v, cx| AppSettings::set(cx, |s| set(s, v)),
    )
    .default_value(get(&AppSettings::default()))
}

/// A number field for a setting, from `min` to `max` by `step`.
pub(super) fn number(
    (min, max, step): (f64, f64, f64),
    get: fn(&AppSettings) -> f64,
    set: fn(&mut AppSettings, f64),
) -> SettingField<f64> {
    SettingField::number_input(
        NumberFieldOptions { min, max, step },
        move |cx| get(AppSettings::get(cx)),
        move |v, cx| AppSettings::set(cx, |s| set(s, v)),
    )
    .default_value(get(&AppSettings::default()))
}

/// A dropdown of `options`, each a value and its label.
pub(super) fn choice<T: PartialEq + Copy + 'static, L: Into<SharedString>>(
    options: impl IntoIterator<Item = (T, L)>,
    get: fn(&AppSettings) -> T,
    set: fn(&mut AppSettings, T),
) -> SettingField<SharedString> {
    let (values, labels): (Vec<T>, Vec<SharedString>) =
        options.into_iter().map(|(v, l)| (v, l.into())).unzip();
    let values = Rc::new(values);
    // the dropdown's keys are the options' places in the list
    let key = {
        let values = values.clone();
        move |v: T| -> SharedString {
            let at = values.iter().position(|o| *o == v).unwrap_or_default();
            at.to_string().into()
        }
    };
    let default = key(get(&AppSettings::default()));
    let keys = labels
        .into_iter()
        .enumerate()
        .map(|(i, l)| (i.to_string().into(), l))
        .collect();
    SettingField::dropdown(
        keys,
        move |cx| key(get(AppSettings::get(cx))),
        move |k, cx| {
            if let Some(&v) = k.parse::<usize>().ok().and_then(|i| values.get(i)) {
                AppSettings::set(cx, |s| set(s, v));
            }
        },
    )
    .default_value(default)
}

/// The key of a field's own state: its kind and its place in the Settings window.
fn field_key(kind: &str, options: &RenderOptions) -> SharedString {
    format!(
        "{kind}-{}-{}-{}",
        options.page_ix(),
        options.group_ix(),
        options.item_ix()
    )
    .into()
}

/// `field`, which the page's reset puts back to the setting's default.
fn resettable(
    field: SettingField<SharedString>,
    get: fn(&AppSettings) -> &String,
    set: fn(&mut AppSettings, String),
) -> SettingField<SharedString> {
    field.on_reset(
        move |cx| get(AppSettings::get(cx)) != get(&AppSettings::default()),
        move |_, cx| AppSettings::set(cx, |s| set(s, get(&AppSettings::default()).clone())),
    )
}

struct TextField {
    input: Entity<InputState>,
    _sub: Subscription,
}

/// A text field whose placeholder says what empty means; the setting follows each keystroke,
/// trimmed.
fn text_input(
    placeholder: &'static str,
    get: fn(&AppSettings) -> &String,
    set: fn(&mut AppSettings, String),
    options: &RenderOptions,
    window: &mut Window,
    cx: &mut App,
) -> Input {
    let state = window.use_keyed_state(field_key("text", options), cx, |window, cx| {
        let value = get(AppSettings::get(cx)).clone();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(value)
        });
        let _sub = cx.subscribe(&input, move |_, input, ev: &InputEvent, cx| {
            let v = input.read(cx).value().trim().to_string();
            if matches!(ev, InputEvent::Change) && *get(AppSettings::get(cx)) != v {
                AppSettings::set(cx, |s| set(s, v));
            }
        });
        TextField { input, _sub }
    });
    let input = state.read(cx).input.clone();
    // changed elsewhere (the page's reset, Choose…): shown; a space being typed is kept
    let value = get(AppSettings::get(cx)).clone();
    if input.read(cx).value().trim() != value {
        input.update(cx, |s, cx| s.set_value(value, window, cx));
    }
    Input::new(&input)
        .disabled(options.is_disabled())
        .with_size(options.size())
}

/// A text setting's field.
pub(super) fn text(
    placeholder: &'static str,
    get: fn(&AppSettings) -> &String,
    set: fn(&mut AppSettings, String),
) -> SettingField<SharedString> {
    let field = SettingField::render(move |options: &RenderOptions, window, cx| {
        let field = text_input(placeholder, get, set, options, window, cx);
        if options.layout() == Axis::Horizontal {
            field.w_64()
        } else {
            field.w_full()
        }
    });
    resettable(field, get, set)
}

/// A path's text field, and Choose… beside it for the system's file (or folder) chooser.
pub(super) fn path(
    placeholder: &'static str,
    folder: bool,
    get: fn(&AppSettings) -> &String,
    set: fn(&mut AppSettings, String),
) -> SettingField<SharedString> {
    let field = SettingField::render(move |options: &RenderOptions, window, cx| {
        h_flex()
            .w_full()
            .gap_2()
            .child(text_input(placeholder, get, set, options, window, cx).flex_1())
            .child(
                Button::new(field_key("choose", options))
                    .label("Choose…")
                    .outline()
                    .with_size(options.size())
                    .disabled(options.is_disabled())
                    .on_click(move |_, _, cx| choose_path(folder, set, cx)),
            )
    });
    resettable(field, get, set)
}

/// The system's chooser, for a file or a folder; the one chosen becomes the setting.
fn choose_path(folder: bool, set: fn(&mut AppSettings, String), cx: &mut App) {
    let rx = cx.prompt_for_paths(PathPromptOptions {
        files: !folder,
        directories: folder,
        multiple: false,
        prompt: Some("Choose".into()),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = rx.await
            && let Some(p) = paths.first()
        {
            let p = p.to_string_lossy().into_owned();
            cx.update(|cx| AppSettings::set(cx, |s| set(s, p)));
        }
    })
    .detach();
}

/// A family in a font setting's list, drawn in its own face; `name` "" is the setting's default.
#[derive(Clone)]
struct FontChoice {
    name: SharedString,
    label: SharedString,
    face: Option<SharedString>,
}

impl FontChoice {
    fn named(n: &str) -> Self {
        let n: SharedString = n.to_string().into();
        FontChoice {
            name: n.clone(),
            label: n.clone(),
            face: Some(n),
        }
    }

    fn preview(&self) -> Div {
        div()
            .whitespace_nowrap()
            .overflow_hidden()
            .text_ellipsis()
            .when_some(self.face.clone(), |d, f| d.font_family(f))
            .child(self.label.clone())
    }
}

impl SelectItem for FontChoice {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn display_title(&self) -> Option<AnyElement> {
        Some(self.preview().into_any_element())
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.preview()
    }

    fn value(&self) -> &SharedString {
        &self.name
    }
}

/// A font setting's list: its default first (`default`, drawn in `face`), then the installed
/// families but that face, then `current` when it is none of them (a font since removed).
fn font_choices(
    default: &str,
    face: Option<&str>,
    names: &[String],
    current: &str,
) -> Vec<FontChoice> {
    let mut list = vec![FontChoice {
        name: "".into(),
        label: default.to_string().into(),
        face: face.map(|f| f.to_string().into()),
    }];
    list.extend(
        names
            .iter()
            .filter(|n| Some(n.as_str()) != face)
            .map(|n| FontChoice::named(n)),
    );
    if !current.is_empty() && Some(current) != face && !names.iter().any(|n| n == current) {
        list.push(FontChoice::named(current));
    }
    list
}

type FontSelect = SelectState<SearchableVec<FontChoice>>;

struct FontField {
    select: Entity<FontSelect>,
    /// The setting the list last showed.
    shown: Option<String>,
    _sub: Subscription,
}

impl FontField {
    fn new(
        default: &'static str,
        face: Option<&'static str>,
        get: fn(&AppSettings) -> &String,
        set: fn(&mut AppSettings, String),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let names = crate::ui::font_names(cx);
        let items = font_choices(default, face, names, get(AppSettings::get(cx)));
        let select = cx.new(|cx| {
            SelectState::new(SearchableVec::new(items), None, window, cx).searchable(true)
        });
        let _sub = cx.subscribe(&select, move |_, _, ev: &SelectEvent<_>, cx| {
            if let SelectEvent::Confirm(Some(name)) = ev
                && get(AppSettings::get(cx)) != name.as_ref()
            {
                let name = name.to_string();
                AppSettings::set(cx, |s| set(s, name));
            }
        });
        FontField {
            select,
            shown: None,
            _sub,
        }
    }
}

/// A searchable list of the installed fonts, each drawn in its face; the first, `default`
/// (drawn in `face`), leaves the setting empty.
pub(super) fn font(
    default: &'static str,
    face: Option<&'static str>,
    get: fn(&AppSettings) -> &String,
    set: fn(&mut AppSettings, String),
) -> SettingField<SharedString> {
    let field = SettingField::render(move |options: &RenderOptions, window, cx| {
        let state = window.use_keyed_state(field_key("font", options), cx, |window, cx| {
            FontField::new(default, face, get, set, window, cx)
        });
        // changed elsewhere (the page's reset): picked in the list
        let value = get(AppSettings::get(cx)).clone();
        if state.read(cx).shown.as_ref() != Some(&value) {
            let pick: SharedString = match face {
                Some(f) if f == value => "".into(),
                _ => value.clone().into(),
            };
            let select = state.read(cx).select.clone();
            select.update(cx, |s, cx| s.set_selected_value(&pick, window, cx));
            state.update(cx, |f, _| f.shown = Some(value));
        }
        let select = Select::new(&state.read(cx).select)
            .disabled(options.is_disabled())
            .with_size(options.size())
            .menu_max_h(px(320.0));
        if options.layout() == Axis::Horizontal {
            select.w_64()
        } else {
            select.w_full()
        }
    });
    resettable(field, get, set)
}

/// A theme list for `mode`: the themes of that mode, the one in use picked (the app's own when
/// the chosen one is gone).
pub(super) fn theme_list(
    mode: ThemeMode,
    get: fn(&AppSettings) -> &String,
    set: fn(&mut AppSettings, String),
    cx: &App,
) -> SettingField<SharedString> {
    let names = themes::names(mode, cx);
    SettingField::dropdown(
        names.into_iter().map(|n| (n.clone(), n)).collect(),
        move |cx| {
            let s = AppSettings::get(cx);
            themes::chosen(s, mode, cx).map_or_else(|| get(s).clone().into(), |t| t.name.clone())
        },
        move |v, cx| AppSettings::set(cx, |s| set(s, v.to_string())),
    )
    .default_value(get(&AppSettings::default()).clone())
}

struct ColorRow {
    picker: Entity<ColorPickerState>,
    _sub: Subscription,
}

/// A colour's field: its value, a swatch that opens the colour picker (transparency shows over a
/// checkerboard), and, while it is changed, reset to the theme's own. "Auto": a source colour the
/// theme leaves to the editor.
pub(super) fn color_field(
    key: &str,
    label: &SharedString,
    color: Option<Hsla>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    // keyed by the colour, not the row's place: a search moves rows
    let state = window.use_keyed_state(SharedString::from(format!("color-{key}")), cx, {
        let key = key.to_string();
        move |window, cx| {
            let picker = cx.new(|cx| ColorPickerState::new(window, cx));
            let _sub = cx.subscribe(&picker, move |_, _, ev: &ColorPickerEvent, cx| {
                if let ColorPickerEvent::Change(Some(c)) = ev {
                    themes::set_color(&key, Some(palette::hex(*c)), cx);
                }
            });
            ColorRow { picker, _sub }
        }
    });
    let picker = state.read(cx).picker.clone();
    #[cfg(test)]
    tests::COLOR_ROWS.with(|r| r.borrow_mut().insert(key.to_string(), picker.clone()));
    show_in_picker(&picker, color, window, cx);
    let changed = themes::active(cx).is_some_and(|name| {
        let colors = &AppSettings::get(cx).colors;
        colors
            .get(name.as_ref())
            .is_some_and(|c| c.contains_key(key))
    });
    let theme = cx.theme();
    let name: SharedString = color.map_or("Auto".into(), palette::hex).into();
    h_flex()
        .gap_2()
        .when(changed, |row| {
            let key = key.to_string();
            row.child(
                Button::new(SharedString::from(format!("color-reset-{key}")))
                    .icon(Icon::default().path("icons/undo.svg"))
                    .ghost()
                    .xsmall()
                    .tip("Back to the theme's color")
                    .on_click(move |_, _, cx| themes::set_color(&key, None, cx)),
            )
        })
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(name.clone()),
        )
        .child(
            picker_button(
                &picker,
                div()
                    .id(SharedString::from(format!("swatch-{key}")))
                    .size_8()
                    .rounded(theme.radius)
                    .bg(checkerboard(theme.muted_foreground.opacity(0.4), 4.0))
                    .child(
                        div()
                            .size_full()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(color.map_or(theme.input, |c| c.darken(0.3)))
                            .bg(color.unwrap_or(theme.background)),
                    ),
                label.clone(),
                name,
                window,
                cx,
            )
            .test_support(),
        )
}

/// `face`, a colour's button, opening `picker` on its left. The kit's own button opens it below,
/// or, short of room there, pushes it back up over the button (the anchor asked of it is not
/// passed on), the pointer that opened it already on a colour, which a second click picks. Here
/// the kit's button is a bare line reaching the picker's width (18 rem) left of `face`, and the
/// picker opens below that line, beside `face`.
fn picker_button(
    picker: &Entity<ColorPickerState>,
    face: Stateful<Div>,
    name: SharedString,
    tip: SharedString,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    // as this frame drew it: a click on `face` that closed it, being outside it, leaves it so
    let open = picker.read(cx).is_open();
    let toggle = picker.clone();
    face.relative()
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            if !open {
                toggle.update(cx, |p, cx| p.set_open(true, cx));
            }
        })
        .child(
            ColorPicker::new(picker)
                .accessibility_label(name)
                .icon(
                    Icon::default()
                        .path("icons/pipette.svg")
                        .text_color(transparent_black())
                        .w(window.rem_size() * 18.0 + px(4.0))
                        .h(px(1.0)),
                )
                .absolute()
                .top_0()
                .right_full(),
        )
}

/// `picker` at `color`, so it opens at it: the kit keeps the colour hovered last as its preview
/// once closed. While it is open only a change from elsewhere (a reset) moves it, not its own
/// slider being dragged.
fn show_in_picker(
    picker: &Entity<ColorPickerState>,
    color: Option<Hsla>,
    window: &mut Window,
    cx: &mut App,
) {
    let p = picker.read(cx);
    let stale = p.value().map(palette::hex) != color.map(palette::hex)
        || !p.is_open() && p.preview() != p.value();
    if stale {
        picker.update(cx, |p, cx| match color {
            Some(c) => p.set_value(c, window, cx),
            None => p.clear_value(window, cx),
        });
    }
}

/// Clear: the build files of the documents not open now removed, in the background (an open
/// document's rtex is using its own).
pub(super) fn clear_cache_button(
    options: &RenderOptions,
    window: &mut Window,
    cx: &mut App,
) -> Button {
    let cleared = window.use_keyed_state("cache-cleared", cx, |_, _| false);
    let done = *cleared.read(cx);
    Button::new("clear-cache")
        .label(if done { "Cleared" } else { "Clear" })
        .outline()
        .with_size(options.size())
        .disabled(done)
        .on_click(move |_, window, cx| {
            let keep = crate::ui::projects::open_build_dirs(cx);
            cx.background_executor()
                .spawn(async move { crate::engine::clear_build_cache(&keep) })
                .detach();
            cleared.update(cx, |c, _| *c = true);
            window.refresh();
        })
}

#[cfg(test)]
pub(super) mod tests {
    use super::{FontField, choice, font, font_choices, group};
    use crate::ui::editor::MONO;
    use crate::ui::setting::{AnySettingField, SettingField, SettingItem, SettingPage, Settings};
    use crate::ui::settings::model::{AppSettings, Zoom};
    use crate::ui::settings::window::SettingsView;
    use gpui_kit::base::Scrollbar;
    use gpui_kit::component::color_picker::ColorPickerState;
    use gpui_kit::component::select::SelectEvent;
    use gpui_kit::{
        AppContext, Axis, Context, Entity, IntoElement, Pixels, Render, Styled, TestAppContext,
        Window, canvas, px,
    };
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::Rc;

    thread_local! {
        /// The colour rows drawn, by key.
        pub(in crate::ui::settings) static COLOR_ROWS: RefCell<HashMap<String, Entity<ColorPickerState>>> =
            RefCell::default();
    }

    /// A page's reset puts a dropdown's and a text field's settings back to their defaults.
    #[gpui_kit::test]
    fn reset_brings_back_the_defaults(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(AppSettings::default());
        });
        let zoom = choice(
            [
                (Zoom::FitWidth, "Fit width"),
                (Zoom::Percent(100.0), "100%"),
            ],
            |s| s.default_zoom,
            |s, v| s.default_zoom = v,
        );
        let font = font(
            MONO,
            Some(MONO),
            |s| &s.source_font,
            |s, v| s.source_font = v,
        );
        let (_, cx) = cx.add_window_view(SettingsView::new);
        cx.update(|window, cx| {
            assert!(!zoom.is_resettable(cx) && !font.is_resettable(cx));
            AppSettings::set(cx, |s| {
                s.default_zoom = Zoom::FitWidth;
                s.source_font = "Fira Code".into();
            });
            assert!(zoom.is_resettable(cx) && font.is_resettable(cx));
            zoom.reset(window, cx);
            font.reset(window, cx);
            let s = AppSettings::get(cx);
            assert_eq!(s.default_zoom, Zoom::Percent(100.0));
            assert_eq!(s.source_font, "");
        });
    }

    /// A font list: the default first (meaning empty), the installed families without it, and
    /// a font no longer installed kept last.
    #[test]
    fn a_font_list_starts_with_its_default() {
        let names = ["Fira Code", "Menlo", "Monaco"].map(String::from);
        let list = font_choices("Menlo", Some("Menlo"), &names, "Gone Mono");
        let got: Vec<(&str, &str)> = list
            .iter()
            .map(|c| (c.name.as_ref(), c.label.as_ref()))
            .collect();
        assert_eq!(
            got,
            [
                ("", "Menlo"),
                ("Fira Code", "Fira Code"),
                ("Monaco", "Monaco"),
                ("Gone Mono", "Gone Mono"),
            ]
        );
        assert_eq!(list[0].face.as_deref(), Some("Menlo"));
        assert_eq!(list[1].face.as_deref(), Some("Fira Code"));
        let doc = font_choices("Document font", None, &names, "Monaco");
        assert_eq!(
            (doc[0].name.as_ref(), doc[0].label.as_ref()),
            ("", "Document font")
        );
        assert!(doc[0].face.is_none());
        assert_eq!(doc.len(), 4);
    }

    /// A font picked in the list is the setting; the first item empties it.
    #[gpui_kit::test]
    fn picking_a_font_sets_it(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(AppSettings::default());
        });
        let (_, cx) = cx.add_window_view(SettingsView::new);
        let field = cx.update(|window, cx| {
            cx.new(|cx| {
                FontField::new(
                    MONO,
                    Some(MONO),
                    |s| &s.source_font,
                    |s, v| s.source_font = v,
                    window,
                    cx,
                )
            })
        });
        let select = cx.update(|_, cx| field.read(cx).select.clone());
        for name in ["Fira Code", ""] {
            select.update(cx, |_, cx| cx.emit(SelectEvent::Confirm(Some(name.into()))));
            cx.run_until_parked();
            cx.update(|_, cx| assert_eq!(AppSettings::get(cx).source_font, name));
        }
    }

    /// A page with one full-width field, which notes where its right edge is drawn, at an
    /// interface font size.
    struct Probe(Rc<Cell<Pixels>>, f32);

    impl Render for Probe {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            // the app's Root sets it from the theme
            window.set_rem_size(px(self.1));
            let edge = self.0.clone();
            let field = SettingField::render(move |_, _, _| {
                let edge = edge.clone();
                canvas(move |b, _, _| edge.set(b.right()), |_, _, _, _| {})
                    .w_full()
                    .h(px(8.0))
            });
            let item = SettingItem::new("Field", field).layout(Axis::Vertical);
            Settings::new("settings")
                .pages(vec![SettingPage::new("Page").group(group(cx).item(item))])
        }
    }

    /// The focus ring (3 px) of a control on a group's right edge stays clear of the
    /// scrollbar's track, which covers the list's right edge while it shows.
    #[gpui_kit::test]
    fn focus_rings_clear_the_scrollbar(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(AppSettings::default());
        });
        for size in [10.0, 16.0, 24.0] {
            cx.update(|cx| AppSettings::set(cx, |s| s.ui_font_size = size));
            let edge = Rc::new(Cell::new(px(0.0)));
            let (_, vcx) = cx.add_window_view(|_, _| Probe(edge.clone(), size as f32));
            vcx.run_until_parked();
            let track = vcx.update(|window, _| window.viewport_size().width) - Scrollbar::width();
            assert!(edge.get() > px(0.0), "the field was drawn");
            assert!(
                edge.get() + px(3.0) < track,
                "at {size} px the ring reaches {:?}, the track starts at {track:?}",
                edge.get() + px(3.0)
            );
        }
    }
}
