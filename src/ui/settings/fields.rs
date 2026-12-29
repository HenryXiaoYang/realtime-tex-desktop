// The Settings window's controls, each a row reading and writing one setting: switches, numbers,
// lists, text, paths and fonts.
use super::model::AppSettings;
use super::rows::{FIELD, Row};
use crate::ui::controls::{Button, small_input, small_select};
use crate::ui::tab;
use beui::combobox::{Combobox, ComboboxItem};
use beui::field::{Field as TextField, FieldEvent};
use beui::input::Input;
use beui::select::SelectItem;
use beui::switch::Switch;
use beui::tabs::{Tab, Tabs, TabsVariant};
use gpui_kit::base::{StepAction, step_value};
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::*;
use std::rc::Rc;

/// A switch for a setting.
pub(super) fn switch(
    title: &'static str,
    get: fn(&AppSettings) -> bool,
    set: fn(&mut AppSettings, bool),
) -> Row {
    Row::new(title, move |row, _, cx| {
        Switch::new(row.key("switch"))
            .aria_label(title)
            .checked(get(AppSettings::get(cx)))
            .disabled(row.disabled)
            .on_change(move |on, _, cx| AppSettings::set(cx, |s| set(s, on)))
    })
    .resets(get, set)
}

/// A field's text, and the setting it was last made from or put in.
struct Typed<T> {
    field: Entity<TextField>,
    shown: T,
    _sub: Subscription,
}

/// A number from `min` to `max`, typed, or changed by `step` with its buttons and the arrow keys
/// (by ten steps with Page Up and Page Down).
pub(super) fn number(
    title: &'static str,
    (min, max, step): (f64, f64, f64),
    get: fn(&AppSettings) -> f64,
    set: fn(&mut AppSettings, f64),
) -> Row {
    Row::new(title, move |row, window, cx| {
        let value = get(AppSettings::get(cx));
        let state = window.use_keyed_state(row.key("number"), cx, |window, cx| {
            let field = cx.new(|cx| {
                TextField::new(window, cx)
                    .with_text(value.to_string())
                    .accepts(|c| c.is_ascii_digit() || c == '.')
            });
            let _sub = cx.subscribe(
                &field,
                move |this: &mut Typed<f64>, field, ev, cx| match ev {
                    // what is typed is left as it is, and the setting kept in its range
                    FieldEvent::Change => {
                        if let Ok(typed) = field.read(cx).text().parse::<f64>() {
                            this.shown = typed.clamp(min, max);
                            if this.shown != get(AppSettings::get(cx)) {
                                AppSettings::set(cx, |s| set(s, this.shown));
                                // (a setting may be whole)
                                this.shown = get(AppSettings::get(cx));
                            }
                        }
                    }
                    FieldEvent::Blur | FieldEvent::Submit => {
                        this.shown = get(AppSettings::get(cx));
                        field.update(cx, |f, cx| f.set_text(this.shown.to_string(), cx));
                    }
                    _ => {}
                },
            );
            Typed {
                field,
                shown: value,
                _sub,
            }
        });
        // changed elsewhere (a step, the page's reset): shown
        state.update(cx, |state, cx| {
            if state.shown != value {
                state.shown = value;
                state
                    .field
                    .update(cx, |f, cx| f.set_text(value.to_string(), cx));
            }
        });
        let field = state.read(cx).field.clone();
        let change = move |way: StepAction, by: f64, cx: &mut App| {
            let now = get(AppSettings::get(cx)).to_string();
            let next = step_value(&now, way, by, Some(min), Some(max));
            if let Some(next) = next.and_then(|n| n.parse().ok()) {
                AppSettings::set(cx, |s| set(s, next));
            }
        };
        let button = |icon: &str, what: &str, way: StepAction, end: f64| {
            Button::new(row.key(what))
                .icon(Icon::default().path(format!("icons/{icon}.svg")))
                .ghost()
                .height(22.0)
                .accessibility_label(format!("{what} {title}"))
                .aside()
                .disabled(row.disabled || value == end)
                .on_click(move |_, _, cx| change(way, step, cx))
        };
        let steps = div()
            .flex()
            .pr(px(3.0))
            .child(button("minus", "Decrease", StepAction::Decrement, min))
            .child(button("plus", "Increase", StepAction::Increment, max));
        div()
            .w(px(128.0))
            .capture_key_down(move |ev, _, cx| {
                let (way, by) = match ev.keystroke.key.as_str() {
                    _ if ev.keystroke.modifiers.modified() => return,
                    "up" => (StepAction::Increment, step),
                    "down" => (StepAction::Decrement, step),
                    "pageup" => (StepAction::Increment, step * 10.0),
                    "pagedown" => (StepAction::Decrement, step * 10.0),
                    _ => return,
                };
                cx.stop_propagation();
                change(way, by, cx);
            })
            .child(
                small_input(&field)
                    .aria_label(title)
                    .disabled(row.disabled)
                    .text_style(|t| t.pr(px(50.0)))
                    .right_icon(steps),
            )
    })
    .resets(get, set)
}

/// What a list of options shows and sets: the options go by their places in it.
struct Options<T: 'static> {
    options: Vec<(T, SharedString)>,
    get: fn(&AppSettings) -> T,
    set: fn(&mut AppSettings, T),
}

impl<T: PartialEq + Clone> Options<T> {
    fn new<L: Into<SharedString>>(
        options: impl IntoIterator<Item = (T, L)>,
        get: fn(&AppSettings) -> T,
        set: fn(&mut AppSettings, T),
    ) -> Rc<Self> {
        let options = options.into_iter().map(|(v, l)| (v, l.into())).collect();
        Rc::new(Self { options, get, set })
    }

    fn labels(&self) -> impl Iterator<Item = (SharedString, SharedString)> {
        let place =
            |(ix, (_, label)): (usize, &(T, SharedString))| (ix.to_string().into(), label.clone());
        self.options.iter().enumerate().map(place)
    }

    fn now(&self, cx: &App) -> SharedString {
        let now = (self.get)(AppSettings::get(cx));
        let at = self.options.iter().position(|(v, _)| *v == now);
        at.unwrap_or_default().to_string().into()
    }

    fn pick(&self, place: &str, cx: &mut App) {
        if let Some((value, _)) = place
            .parse::<usize>()
            .ok()
            .and_then(|ix| self.options.get(ix))
        {
            AppSettings::set(cx, |s| (self.set)(s, value.clone()));
        }
    }
}

/// A list of `options`, each a value and its label.
pub(super) fn choice<T: PartialEq + Clone + 'static, L: Into<SharedString>>(
    title: &'static str,
    options: impl IntoIterator<Item = (T, L)>,
    get: fn(&AppSettings) -> T,
    set: fn(&mut AppSettings, T),
) -> Row {
    let options = Options::new(options, get, set);
    Row::new(title, move |row, _, cx| {
        let picked = options.clone();
        let items = options.labels();
        let list = small_select(row.key("list"))
            .aria_label(title)
            .items(items.map(|(place, label)| SelectItem::new(place).label(label)))
            .value(Some(options.now(cx)))
            .disabled(row.disabled)
            .on_change(move |place, _, cx| picked.pick(place, cx))
            .w(FIELD);
        tab::list(title, list)
    })
    .resets(get, set)
}

/// The same for two or three short options, all in view.
pub(super) fn segments<T: PartialEq + Clone + 'static>(
    title: &'static str,
    options: impl IntoIterator<Item = (T, &'static str)>,
    get: fn(&AppSettings) -> T,
    set: fn(&mut AppSettings, T),
) -> Row {
    let options = Options::new(options, get, set);
    Row::new(title, move |row, _, cx| {
        let picked = options.clone();
        let tab = |(place, label)| {
            Tab::new(place, label)
                .px_3()
                .py(px(3.0))
                .text_size(px(12.0))
                .line_height(px(16.0))
        };
        Tabs::new(row.key("segments"))
            .aria_label(title)
            .variant(TabsVariant::Segment)
            .value(options.now(cx))
            .tabs(options.labels().map(tab))
            .on_change(move |place, _, cx| picked.pick(place, cx))
    })
    .resets(get, set)
}

/// A text field whose placeholder says what empty means; the setting follows each keystroke,
/// trimmed.
fn text_field(
    placeholder: &'static str,
    get: fn(&AppSettings) -> String,
    set: fn(&mut AppSettings, String),
    row: &Row,
    window: &mut Window,
    cx: &mut App,
) -> Input {
    let state = window.use_keyed_state(row.key("text"), cx, |window, cx| {
        let shown = get(AppSettings::get(cx));
        let text = shown.clone();
        let field = cx.new(|cx| {
            TextField::new(window, cx)
                .placeholder(placeholder)
                .with_text(text)
        });
        let _sub = cx.subscribe(&field, move |this: &mut Typed<String>, field, ev, cx| {
            let typed = field.read(cx).text().trim().to_string();
            if matches!(ev, FieldEvent::Change) && this.shown != typed {
                this.shown = typed.clone();
                AppSettings::set(cx, |s| set(s, typed));
            }
        });
        Typed { field, shown, _sub }
    });
    // changed elsewhere (the page's reset, Choose…): shown; a space being typed is kept
    let value = get(AppSettings::get(cx));
    state.update(cx, |state, cx| {
        if state.shown != value {
            state.shown = value.clone();
            state.field.update(cx, |f, cx| f.set_text(value, cx));
        }
    });
    small_input(&state.read(cx).field)
        .aria_label(row.title)
        .disabled(row.disabled)
}

/// A text setting's field.
pub(super) fn text(
    title: &'static str,
    placeholder: &'static str,
    get: fn(&AppSettings) -> String,
    set: fn(&mut AppSettings, String),
) -> Row {
    Row::new(title, move |row, window, cx| {
        text_field(placeholder, get, set, row, window, cx).w(FIELD)
    })
    .resets(get, set)
}

/// A path's text field, and Choose… beside it for the system's file (or folder) chooser.
pub(super) fn path(
    title: &'static str,
    placeholder: &'static str,
    folder: bool,
    get: fn(&AppSettings) -> String,
    set: fn(&mut AppSettings, String),
) -> Row {
    Row::new(title, move |row, window, cx| {
        let field = text_field(placeholder, get, set, row, window, cx);
        div()
            .w_full()
            .flex()
            .gap_2()
            .child(field.flex_1().min_w_0())
            .child(
                Button::new(row.key("choose"))
                    .label("Choose…")
                    .outline()
                    .small()
                    .disabled(row.disabled)
                    .on_click(move |_, _, cx| choose_path(folder, set, cx)),
            )
    })
    .wide()
    .resets(get, set)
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

/// A searchable list of the installed fonts, each drawn in its face; the first, `default`
/// (drawn in `face`), leaves the setting empty.
pub(super) fn font(
    title: &'static str,
    default: &'static str,
    face: Option<&'static str>,
    get: fn(&AppSettings) -> String,
    set: fn(&mut AppSettings, String),
) -> Row {
    Row::new(title, move |row, window, cx| {
        let now = get(AppSettings::get(cx));
        let choices = font_choices(default, face, crate::ui::font_names(cx), &now);
        let now: SharedString = match face {
            Some(f) if f == now => "".into(),
            _ => now.into(),
        };
        let shown = choices.iter().find(|c| c.name == now);
        let shown = shown.and_then(|c| c.face.clone());
        // the search is typed in the interface's font
        let open = window.use_keyed_state(row.key("open"), cx, |_, _| false);
        let shown = shown.filter(|_| !*open.read(cx));
        let items = choices.into_iter().map(|c| {
            let FontChoice { name, label, face } = c;
            ComboboxItem::new(name)
                .label(label.clone())
                .content(move |_, _| {
                    let row = div().truncate().child(label);
                    row.when_some(face, |d, f| d.font_family(f))
                })
        });
        let list = Combobox::new(row.key("fonts"))
            .aria_label(title)
            .placeholder("Search fonts")
            .empty("No fonts found")
            .entries(items)
            .value(Some(now))
            .filter(|_, query, names| {
                let query = query.to_lowercase();
                names.iter().any(|n| n.to_lowercase().contains(&query))
            })
            .disabled(row.disabled)
            .on_open_change(move |now, _, cx| open.write(cx, now))
            .on_change(move |name, _, cx| {
                let name = name.to_string();
                AppSettings::set(cx, |s| set(s, name));
            })
            .h(px(28.0))
            .pl_3p5()
            .pr_3()
            .text_size(px(12.0))
            .when_some(shown, |c, f| c.font_family(f));
        div().w(FIELD).child(tab::list(title, list))
    })
    .resets(get, set)
}

/// Clear: the build files of the documents not open now removed, in the background (an open
/// document's rtex is using its own).
pub(super) fn clear_cache_button(_: &Row, window: &mut Window, cx: &mut App) -> Button {
    let cleared = window.use_keyed_state("cache-cleared", cx, |_, _| false);
    let done = *cleared.read(cx);
    Button::new("clear-cache")
        .label(if done { "Cleared" } else { "Clear" })
        .outline()
        .small()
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
mod tests {
    use super::font_choices;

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
}
