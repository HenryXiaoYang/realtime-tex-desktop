// The sidebar's controls for a figure or a table that are more than a field: its file from the
// project's pictures, its width by the columns of the paper, a turn by 90°, and its placement in
// words; and the way there from the ribbon.
use super::*;
use crate::document::element::{self, Field, Input as FieldInput};
use crate::ui::controls::small_select;
use beui::combobox::{Combobox, ComboboxItem};
use beui::select::SelectItem;
use std::path::PathBuf;

/// The pictures LaTeX reads.
const PICTURES: [&str; 4] = ["pdf", "png", "jpg", "jpeg"];

/// What stands for no value: a list with nothing chosen takes an empty one for that.
const OWN: &str = "own";

/// The project's pictures, by the names that the document has for them.
#[derive(Default)]
pub(super) struct Pictures {
    /// The folder that they are named from, and the file asked for.
    of: Option<(PathBuf, String)>,
    names: Vec<String>,
    /// Whether the file asked for is not there.
    missing: bool,
    task: Option<Task<()>>,
}

fn is_picture(name: &str) -> bool {
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    PICTURES.iter().any(|p| ext.eq_ignore_ascii_case(p))
}

/// Whether LaTeX finds picture `name` from `dir`, in the folders of `\graphicspath` too.
fn is_there(dir: &Path, folders: &[String], name: &str) -> bool {
    let named = |file: PathBuf| {
        file.is_file()
            || PICTURES.iter().chain(&["eps"]).any(|ext| {
                let mut file = file.clone().into_os_string();
                file.push(format!(".{ext}"));
                Path::new(&file).is_file()
            })
    };
    named(dir.join(name)) || folders.iter().any(|f| named(dir.join(f).join(name)))
}

/// The folders of `\graphicspath{{figures/}{plots/}}`.
fn graphics_path(src: &str) -> Vec<String> {
    let Some((_, rest)) = src.split_once("\\graphicspath") else {
        return vec![];
    };
    let list = rest.split("}}").next().unwrap_or_default();
    let folders = list.split(['{', '}']).map(str::trim);
    folders.filter(|f| !f.is_empty()).map(Into::into).collect()
}

impl Workspace {
    /// The sidebar shown, in the terminal's place too, with the keys in field `key` of the
    /// element at hand.
    pub(super) fn show_field(
        &mut self,
        key: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        let (_, fields) = doc.read(cx).element_fields();
        let Some(field) = fields.iter().find(|f| f.key == key) else {
            self.status = "Put the caret in a figure or a table first".into();
            cx.notify();
            return;
        };
        self.focus_mode = false;
        if self.terminal_open {
            self.close_terminal(window, cx);
        }
        // (narrow or not: a wide window takes it back)
        self.fit.right_anyway = true;
        if settings::AppSettings::get(cx).inspector_closed {
            settings::AppSettings::set(cx, |s| s.inspector_closed = false);
        }
        self.inspector.advanced |= field.advanced;
        self.inspector.wanted = Some((key, cx.focus_handle()));
        cx.notify();
    }

    /// Field `key`'s control as it is drawn: scrolled to, and given the keys, when it is wanted.
    pub(super) fn wanted_field(
        &self,
        key: &'static str,
        field: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let wanted = self.inspector.wanted.as_ref().filter(|w| w.0 == key);
        let Some((_, handle)) = wanted.cloned() else {
            return field;
        };
        let (weak, scroll) = (cx.weak_entity(), self.inspector.scroll.clone());
        let place = canvas(
            move |bounds, window, _| {
                let view = scroll.bounds();
                let over = (bounds.bottom() - view.bottom() + px(12.0)).max(px(0.0));
                let under = (view.top() - bounds.top() + px(12.0)).max(px(0.0));
                scroll.set_offset(scroll.offset() + point(px(0.0), under - over));
                // its element has to be painted before what is in it can have the keys
                window.on_next_frame(move |window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        let Some((key, handle)) = this.inspector.wanted.take() else {
                            return;
                        };
                        window.focus(&handle, cx);
                        window.focus_next(cx);
                        // (typing goes over what a text field has)
                        let field = this.inspector.inputs.get(key);
                        if let Some(field) = field.filter(|f| f.read(cx).is_focused(window)) {
                            field.update(cx, |f, cx| f.select_all(cx));
                        }
                        cx.notify();
                    });
                });
                window.refresh();
            },
            |_, _, _, _| {},
        );
        field
            .relative()
            .track_focus(&handle)
            .child(place.absolute().size_full())
    }

    /// What picks a value for a field, `set` gets what was picked.
    fn picks(
        &self,
        f: &Field,
        name: &str,
        items: impl IntoIterator<Item = (String, String)>,
        now: Option<String>,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Doc, &str, &mut Context<Doc>) + 'static,
    ) -> beui::select::Select {
        let weak = cx.weak_entity();
        small_select(SharedString::from(format!("insp-{}-{name}", f.key)))
            .aria_label(f.label)
            .items(items.into_iter().map(|(v, l)| SelectItem::new(v).label(l)))
            .value(now)
            .on_change(move |v, _, cx| {
                let _ = weak.update(cx, |this, cx| this.with_doc(cx, |d, cx| set(d, v, cx)));
            })
    }

    /// The control of a figure's or a table's field `f`, one of `fields`; None for a plain one.
    pub(super) fn figure_field(
        &self,
        f: &Field,
        fields: &[Field],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let span = fields.iter().find(|f| f.key == "span");
        Some(match f.key {
            "placement" => {
                let both = self.doc()?.read(cx).element_spans_both();
                let places = element::places(&f.value, both);
                let words =
                    self.picks(f, "words", places, Some(f.value.clone()), cx, |d, v, cx| {
                        d.set_element_field("placement", v, cx)
                    });
                tab::list("placement", words).into_any_element()
            }
            // the widths of a paper's columns, and any other as a number
            "width" => {
                let choices: &[(&str, &str)] = match span {
                    Some(_) => &[
                        ("one 100", "Column width"),
                        ("both 100", "Full text width"),
                        (OWN, "Its own size"),
                    ],
                    None => &[
                        ("50", "Half the line"),
                        ("75", "Three quarters"),
                        ("100", "Full text width"),
                        (OWN, "Its own size"),
                    ],
                };
                let now = match span {
                    Some(s) if !f.value.is_empty() => format!("{} {}", s.value, f.value),
                    _ if f.value.is_empty() => OWN.into(),
                    _ => f.value.clone(),
                };
                let known = choices.iter().any(|(v, _)| *v == now);
                let choices = choices.iter().map(|(v, l)| (v.to_string(), l.to_string()));
                let common = self
                    .picks(
                        f,
                        "common",
                        choices,
                        known.then_some(now),
                        cx,
                        |d, v, cx| match v.split_once(' ') {
                            Some((span, width)) => d.set_element_fields(
                                &[("span", span.into()), ("width", width.into())],
                                cx,
                            ),
                            None if v == OWN => d.set_element_field("width", "", cx),
                            None => d.set_element_field("width", v, cx),
                        },
                    )
                    .placeholder("Other")
                    .panel_style(|p| p.min_w(px(148.0)));
                div()
                    .flex()
                    .gap_1p5()
                    .child(div().w(px(64.0)).flex_none().child(self.field_input(f, cx)))
                    .child(div().flex_1().min_w_0().child(tab::list("common", common)))
                    .into_any_element()
            }
            // a list's: as it prints, and any other as LaTeX has it
            "label" if fields.iter().any(|f| f.key == "nosep") => {
                let numbered = fields
                    .iter()
                    .any(|f| f.key == "env" && f.value == "enumerate");
                let choices = match numbered {
                    true => element::NUMBERS,
                    false => element::BULLETS,
                };
                let now = match f.value.as_str() {
                    "" => OWN,
                    v => v,
                };
                let choices = [(OWN, "Default")]
                    .into_iter()
                    .chain(choices.iter().copied());
                let choices: Vec<_> = choices.map(|(v, l)| (v.into(), l.into())).collect();
                let known = choices.iter().any(|(v, _): &(String, String)| v == now);
                let set = |d: &mut Doc, v: &str, cx: &mut Context<Doc>| {
                    d.set_element_field("label", if v == OWN { "" } else { v }, cx)
                };
                let common = self
                    .picks(f, "common", choices, known.then(|| now.into()), cx, set)
                    .placeholder("Other");
                div()
                    .flex()
                    .gap_1p5()
                    .child(self.field_input(f, cx).w(px(76.0)).flex_none())
                    .child(div().flex_1().min_w_0().child(tab::list("common", common)))
                    .into_any_element()
            }
            "angle" => {
                let input = self.field_input(f, cx).flex_1().min_w_0();
                let turn = |id: &'static str, icon: &'static str, tip: &'static str, by: f64| {
                    let now = f.value.parse::<f64>().unwrap_or(0.0);
                    let to = (now + by + 180.0).rem_euclid(360.0) - 180.0;
                    // (upside down is 180, not −180)
                    let to = if to == -180.0 { 180.0 } else { to };
                    let to = if to == 0.0 {
                        String::new()
                    } else {
                        to.to_string()
                    };
                    Button::new(id)
                        .icon(Icon::default().path(icon))
                        .small()
                        .outline()
                        .tip(tip)
                        .aside()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.with_doc(cx, |d, cx| d.set_element_field("angle", &to, cx))
                        }))
                };
                div()
                    .flex()
                    .gap_1p5()
                    .child(input)
                    .child(turn(
                        "turn-left",
                        "icons/rotate-ccw.svg",
                        "Turn left by 90°",
                        90.0,
                    ))
                    .child(turn(
                        "turn-right",
                        "icons/rotate-cw.svg",
                        "Turn right by 90°",
                        -90.0,
                    ))
                    .into_any_element()
            }
            "file" => {
                // (no picture has this name)
                const CHOOSE: &str = "/";
                let pictures = &self.inspector.pictures;
                let mut names = pictures.names.clone();
                if !f.value.is_empty() && !names.contains(&f.value) {
                    names.insert(0, f.value.clone());
                }
                let (weak, opened) = (cx.weak_entity(), cx.weak_entity());
                let list = Combobox::new("insp-file")
                    .aria_label(f.label)
                    .placeholder("Search pictures")
                    .entries(names.into_iter().map(ComboboxItem::new))
                    .entry(ComboboxItem::new(CHOOSE).label("Choose a File…"))
                    .filter(|value, query, names| {
                        let query = query.to_lowercase();
                        let mut named = names.iter().map(|n| n.to_lowercase());
                        value == CHOOSE || named.any(|n| n.contains(&query))
                    })
                    .value(Some(f.value.clone()))
                    // a picture saved meanwhile is in it
                    .on_open_change(move |open, _, cx| {
                        let _ = opened.update(cx, |this, cx| {
                            if open {
                                this.inspector.pictures.of = None;
                                cx.notify();
                            }
                        });
                    })
                    .on_change(move |v, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.with_doc(cx, |d, cx| match v {
                                _ if v == CHOOSE => d.choose_replacement(cx),
                                _ => d.set_element_field("file", v, cx),
                            });
                        });
                    })
                    // (beui's least is wider than the sidebar's)
                    .min_w_0()
                    .h(px(28.0))
                    .pl_3p5()
                    .pr_3()
                    .text_size(px(12.0));
                let missing =
                    pictures.missing && pictures.of.as_ref().is_some_and(|o| o.1 == f.value);
                let danger = cx.theme().danger;
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(tab::list("file", list))
                    .when(missing, |d| {
                        d.child(
                            div()
                                .debug_selector(|| "file-missing".into())
                                .text_xs()
                                .text_color(danger)
                                .child("No such file"),
                        )
                    })
                    .into_any_element()
            }
            "align" | "columns" => {
                let weak = cx.weak_entity();
                let key = f.key;
                let set = Rc::new(move |v: &'static str, _: &mut Window, cx: &mut App| {
                    let _ = weak.update(cx, |this, cx| {
                        this.with_doc(cx, |d, cx| d.set_element_field(key, v, cx));
                    });
                });
                let FieldInput::Choice(options) = &f.input else {
                    return None;
                };
                let options: Vec<_> = options.iter().map(|(v, l)| (*v, None, *l)).collect();
                let id = if key == "align" {
                    "insp-align"
                } else {
                    "insp-columns"
                };
                widgets::segmented(id, &options, &f.value, set)
            }
            _ => return None,
        })
    }

    /// Looks for the pictures of the project, and for `file` among them, unless it just did.
    pub(super) fn look_for_pictures(&mut self, file: &str, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else {
            return;
        };
        let doc = doc.read(cx);
        let (dir, folders) = (doc.dir(), graphics_path(&doc.source));
        let of = (dir.clone(), file.to_string());
        if self.inspector.pictures.of.as_ref() == Some(&of) {
            return;
        }
        self.inspector.pictures.of = Some(of);
        self.inspector.pictures.missing = false;
        let (settings, file) = (settings::AppSettings::get(cx).clone(), file.to_string());
        let job = cx.background_executor().spawn(async move {
            let (mut names, _) = search::project_files(&dir, &settings, is_picture);
            // (the paper itself is no picture of it)
            names.retain(|n| !dir.join(n).with_extension("tex").is_file());
            (names, !file.is_empty() && !is_there(&dir, &folders, &file))
        });
        self.inspector.pictures.task = Some(cx.spawn(async move |this, cx| {
            let (names, missing) = job.await;
            let _ = this.update(cx, |this, cx| {
                let pictures = &mut this.inspector.pictures;
                (pictures.names, pictures.missing) = (names, missing);
                cx.notify();
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::{graphics_path, is_there};

    #[test]
    fn a_picture_is_found_as_latex_finds_it() {
        let dir = std::env::temp_dir().join(format!("rtd-pictures-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("figures")).unwrap();
        std::fs::write(dir.join("figures/a.png"), "").unwrap();
        let folders = graphics_path("\\usepackage{graphicx}\n\\graphicspath{{plots/}{figures/}}\n");
        assert_eq!(folders, ["plots/", "figures/"]);
        for (name, there) in [
            ("figures/a.png", true),
            ("figures/a", true),
            ("a.png", true),
            ("a", true),
            ("b.png", false),
            ("figures", false),
        ] {
            assert_eq!(is_there(&dir, &folders, name), there, "{name}");
        }
        assert!(!is_there(&dir, &[], "a.png"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
