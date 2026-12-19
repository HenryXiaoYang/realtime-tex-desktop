// The Settings window's pages: the settings each lists, in its groups.
use super::fields::{
    accent_field, choice, clear_cache_button, color_field, font, group, number, path, switch, text,
    theme_list,
};
use super::model::{AppSettings, OnLaunch, OutlineDepth, TexView, Zoom};
use crate::ui::Tip;
use crate::ui::keymap;
use crate::ui::setting::{RenderOptions, SettingField, SettingItem, SettingPage};
use crate::ui::themes;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, ThemeMode, h_flex};
use gpui_kit::*;
use std::rc::Rc;

/// The commands' groups in the order the keymap lists them, so no group is left off the page.
fn shortcut_groups(all: &[keymap::Command]) -> Vec<&'static str> {
    let mut groups = Vec::new();
    for c in all {
        if !groups.contains(&c.group) {
            groups.push(c.group);
        }
    }
    groups
}

/// Keyboard shortcuts: each command and its key; click the key and press a new one.
fn shortcuts_page(cx: &App) -> SettingPage {
    let all = keymap::commands();
    let mut page = SettingPage::new("Keyboard shortcuts");
    for name in shortcut_groups(&all) {
        let items: Vec<SettingItem> = all
            .iter()
            .filter(|c| c.group == name)
            .map(|c| {
                let (id, label) = (c.id, c.label);
                SettingItem::render(move |_, window, cx| shortcut_row(id, label, window, cx))
                    .keywords([label, "shortcut", "key"])
            })
            .collect();
        page = page.group(group(cx).title(name).items(items));
    }
    page.group(
        group(cx).item(
            SettingItem::render(|_, _, cx| {
                let changed = !AppSettings::get(cx).shortcuts.is_empty();
                div().flex().justify_end().child(
                    Button::new("shortcuts-reset-all")
                        .label("Reset all to defaults")
                        .small()
                        .outline()
                        .disabled(!changed)
                        .on_click(|_, window, cx| {
                            keymap::reset_all(cx);
                            window.refresh();
                        }),
                )
            })
            .keywords(["reset", "shortcuts"]),
        ),
    )
}

/// A command's row: its name, its key (click to record another), and reset; or, after a
/// recorded key another command has, Replace and Cancel.
fn shortcut_row(id: &'static str, label: &'static str, _: &mut Window, cx: &mut App) -> AnyElement {
    let all = keymap::commands();
    let Some(c) = all.iter().find(|c| c.id == id) else {
        return div().into_any_element();
    };
    let key = keymap::key_of(c, cx);
    let theme = cx.theme().clone();
    let rec = cx.try_global::<keymap::Recording>();
    let recording = rec.is_some_and(|r| r.id == Some(id));
    let clash = rec
        .and_then(|r| r.clash.clone())
        .filter(|(who, ..)| *who == id);
    let row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(div().text_sm().child(label));
    if let Some((_, new, other)) = clash {
        let other_label = all
            .iter()
            .find(|c| c.id == other)
            .map_or(other, |c| c.label);
        return row
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.danger)
                            .child(format!("{} is {other_label}'s", keymap::display(&new))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("sc-replace-{id}")))
                            .label("Replace")
                            .xsmall()
                            .primary()
                            .on_click(move |_, window, cx| {
                                cx.set_global(keymap::Recording::default());
                                keymap::set_key(other, "", cx);
                                keymap::set_key(id, &new, cx);
                                window.refresh();
                            }),
                    )
                    .child(
                        Button::new(SharedString::from(format!("sc-cancel-{id}")))
                            .label("Cancel")
                            .xsmall()
                            .outline()
                            .on_click(|_, window, cx| {
                                cx.set_global(keymap::Recording::default());
                                window.refresh();
                            }),
                    ),
            )
            .into_any_element();
    }
    let changed = key != c.key;
    let default = c.key.clone();
    row.child(
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                Button::new(SharedString::from(format!("sc-{id}")))
                    .label(if recording {
                        "Press keys…".to_string()
                    } else {
                        keymap::display(&key)
                    })
                    .small()
                    .outline()
                    .w(px(120.0))
                    .tooltip("Click, then press the new shortcut (Escape cancels)")
                    .on_click(move |_, window, cx| {
                        keymap::record(id, cx);
                        window.refresh();
                    }),
            )
            .child(
                Button::new(SharedString::from(format!("sc-reset-{id}")))
                    .icon(Icon::default().path("icons/undo.svg"))
                    .ghost()
                    .xsmall()
                    .tip("Back to the default")
                    .disabled(!changed)
                    .on_click(move |_, window, cx| {
                        keymap::set_key(id, &default, cx);
                        window.refresh();
                    }),
            ),
    )
    .into_any_element()
}

/// `page` with the theme on screen: a group named after it with its accent, Export and Reset all,
/// and nested in it every colour of the theme, by group, each changeable. The page's reset puts
/// back this theme's accent and colours, as Reset all does, and no other theme's.
fn with_theme_colors(page: SettingPage, cx: &App) -> SettingPage {
    let name = themes::active(cx).unwrap_or_default();
    let shown = Rc::new(themes::shown(cx));
    let changed = AppSettings::get(cx).colors.contains_key(name.as_ref());
    // by the name this page shows: the page's reset may change the theme on screen first
    let has = move |name: &str, key: Option<&str>, cx: &App| {
        let colors = AppSettings::get(cx).colors.get(name);
        colors.is_some_and(|c| key.is_none_or(|k| c.contains_key(k)))
    };
    // `key` of theme `name` back to the theme's own; None: all of them
    let clear = move |name: &str, key: Option<&str>, cx: &mut App| {
        if has(name, key, cx) {
            AppSettings::set(cx, |s| {
                let c = s.colors.entry(name.to_string()).or_default();
                if let Some(k) = key {
                    c.remove(k);
                }
                if key.is_none() || c.is_empty() {
                    s.colors.remove(name);
                }
            });
        }
    };
    let reset = |key: Option<&'static str>| {
        let (n1, n2) = (name.clone(), name.clone());
        (
            move |cx: &App| has(&n1, key, cx),
            move |_: &mut Window, cx: &mut App| clear(&n2, key, cx),
        )
    };
    let (dirty, back) = reset(Some(themes::ACCENT));
    let accent = SettingItem::new(
        "Accent color",
        SettingField::render(accent_field).on_reset(dirty, back),
    )
    .keywords(["colour", "highlight"]);
    let (dirty, back) = reset(None);
    let shows = name.clone();
    let actions = SettingItem::render(move |_, _, _| {
        let shows = shows.clone();
        h_flex()
            .justify_end()
            .gap_2()
            .child(
                Button::new("colors-export")
                    .label("Export theme")
                    .small()
                    .outline()
                    .on_click(|_, _, cx| match themes::export(cx) {
                        Ok(path) => cx.reveal_path(&path),
                        Err(e) => eprintln!("export theme: {e}"),
                    }),
            )
            .child(
                Button::new("colors-reset-all")
                    .label("Reset all colors")
                    .small()
                    .outline()
                    .disabled(!changed)
                    .on_click(move |_, _, cx| clear(&shows, None, cx)),
            )
    })
    .keywords(["export", "reset", "theme"])
    .on_reset(dirty, back);
    let colors = themes::groups().iter().map(|g| {
        let items = g.keys.iter().map(|k| {
            let (key, label) = (k.key.clone(), SharedString::from(k.label.clone()));
            let color = shown.get(&k.key).copied().flatten();
            SettingItem::new(
                k.label.clone(),
                SettingField::render(move |_: &RenderOptions, window, cx| {
                    color_field(&key, &label, color, window, cx)
                }),
            )
            .keywords([k.key.clone()])
        });
        group(cx).title(g.title).items(items.collect::<Vec<_>>())
    });
    page.group(
        group(cx)
            .title(name)
            .items([accent, actions])
            .groups(colors),
    )
}

/// The Settings window's pages, the most used first on each.
pub(super) fn pages(cx: &App) -> Vec<SettingPage> {
    let s = AppSettings::get(cx);
    let icon = |name: &str| Icon::default().path(format!("icons/{name}.svg"));
    let general = SettingPage::new("General")
        .icon(icon("sliders-horizontal"))
        .group(group(cx).title("Startup").items([
            SettingItem::new(
                "On launch",
                choice(
                    [
                        (OnLaunch::Reopen, "Reopen last projects"),
                        (OnLaunch::Welcome, "Show the Welcome window"),
                    ],
                    |s| s.on_launch,
                    |s, v| s.on_launch = v,
                ),
            ),
            SettingItem::new(
                "Recent projects kept",
                number(
                    (5.0, 100.0, 1.0),
                    |s| s.recent_kept as f64,
                    |s, v| s.recent_kept = v.round() as usize,
                ),
            ),
        ]))
        .group(
            group(cx).title("Saving").items([
                SettingItem::new("Auto-save", switch(|s| s.autosave, |s, v| s.autosave = v)),
                SettingItem::new(
                    "Auto-save delay (seconds)",
                    number(
                        (0.5, 60.0, 0.5),
                        |s| s.autosave_delay,
                        |s, v| s.autosave_delay = v,
                    ),
                )
                .disabled(!s.autosave),
                SettingItem::new(
                    "Compile when quitting",
                    switch(|s| s.compile_on_quit, |s, v| s.compile_on_quit = v),
                ),
                SettingItem::new(
                    "Compile runs when quitting",
                    number(
                        (1.0, 5.0, 1.0),
                        |s| s.compile_runs as f64,
                        |s, v| s.compile_runs = (v.round() as u32).clamp(1, 5),
                    ),
                )
                .disabled(!s.compile_on_quit),
            ]),
        )
        .group(group(cx).title("Export").items([
            SettingItem::new(
                "Open the PDF after export",
                switch(|s| s.open_after_export, |s, v| s.open_after_export = v),
            ),
            SettingItem::new(
                "Export the PDF when quitting",
                switch(|s| s.export_on_quit, |s, v| s.export_on_quit = v),
            ),
        ]));
    let appearance = SettingPage::new("Appearance")
        .icon(icon("palette"))
        .group(
            group(cx).title("Window").items([
                SettingItem::new(
                    "Theme",
                    SettingField::dropdown(
                        vec![
                            ("system".into(), "System".into()),
                            ("light".into(), "Light".into()),
                            ("dark".into(), "Dark".into()),
                        ],
                        |cx| AppSettings::get(cx).theme.clone().into(),
                        |v, cx| AppSettings::set(cx, |s| s.theme = v.to_string()),
                    )
                    .default_value(AppSettings::default().theme),
                ),
                SettingItem::new(
                    "Light theme",
                    theme_list(
                        ThemeMode::Light,
                        |s| &s.light_theme,
                        |s, v| s.light_theme = v,
                        cx,
                    ),
                ),
                SettingItem::new(
                    "Dark theme",
                    theme_list(
                        ThemeMode::Dark,
                        |s| &s.dark_theme,
                        |s, v| s.dark_theme = v,
                        cx,
                    ),
                ),
                SettingItem::new(
                    "Themes folder",
                    SettingField::render(|options: &RenderOptions, _, _| {
                        Button::new("themes-folder")
                            .label("Open")
                            .outline()
                            .with_size(options.size())
                            .on_click(|_, _, cx| {
                                let dir = themes::dir();
                                let _ = std::fs::create_dir_all(&dir);
                                cx.open_with_system(&dir);
                            })
                    }),
                ),
                SettingItem::new(
                    "Interface font size",
                    number(
                        (10.0, 24.0, 1.0),
                        |s| s.ui_font_size,
                        |s, v| s.ui_font_size = v,
                    ),
                ),
                SettingItem::new(
                    "Dark pages",
                    switch(|s| s.dark_pages, |s, v| s.dark_pages = v),
                ),
                SettingItem::new(
                    "Blinking caret",
                    switch(|s| s.cursor_blink, |s, v| s.cursor_blink = v),
                )
                .keywords(["cursor"]),
            ]),
        )
        .group(
            group(cx).title("Layout").items([
                SettingItem::new(
                    "Show ribbon tools",
                    switch(|s| !s.ribbon_collapsed, |s, v| s.ribbon_collapsed = !v),
                )
                .keywords(["toolbar"]),
                SettingItem::new(
                    "Show sidebar",
                    switch(|s| !s.inspector_closed, |s, v| s.inspector_closed = !v),
                )
                .keywords(["inspector"]),
            ]),
        );
    let appearance = with_theme_colors(appearance, cx);
    let mut zooms: Vec<(Zoom, SharedString)> = [50, 75, 100, 125, 150, 200]
        .map(|p| (Zoom::Percent(p.into()), format!("{p}%").into()))
        .into();
    zooms.insert(0, (Zoom::FitWidth, "Fit width".into()));
    // a zoom typed in before there was this list
    if let Zoom::Percent(p) = s.default_zoom
        && !zooms.iter().any(|z| z.0 == s.default_zoom)
    {
        zooms.push((s.default_zoom, format!("{p}%").into()));
    }
    let editor = SettingPage::new("Editor")
        .icon(icon("pencil-line"))
        .group(
            group(cx)
                .title("Pages")
                .items([
                    SettingItem::new(
                        "Open files at",
                        choice(zooms, |s| s.default_zoom, |s, v| s.default_zoom = v),
                    )
                    .keywords(["zoom"]),
                    SettingItem::new(
                        "Open .tex files in",
                        choice(
                            [(TexView::Visual, "Visual"), (TexView::Source, "Source")],
                            |s| s.open_tex_in,
                            |s, v| s.open_tex_in = v,
                        ),
                    ),
                    SettingItem::new(
                        "Live formula preview",
                        switch(|s| s.live_preview, |s, v| s.live_preview = v),
                    ),
                    SettingItem::new(
                        "Enter makes a gap with \\\\\\\\ (no first-line indent), not a paragraph",
                        switch(|s| s.enter_no_indent, |s, v| s.enter_no_indent = v),
                    ),
                ])
                // (where there is a checker to ask)
                .items(crate::ui::editor::SPELL_AVAILABLE.then(|| {
                    SettingItem::new(
                        "Underline misspelled words",
                        switch(|s| s.spell_check, |s, v| s.spell_check = v),
                    )
                    .keywords(["spelling", "spell check"])
                }))
                .items([
                    SettingItem::new(
                        "Typing \\ opens the source",
                        switch(
                            |s| s.backslash_opens_source,
                            |s, v| s.backslash_opens_source = v,
                        ),
                    )
                    .keywords(["backslash"]),
                    SettingItem::new(
                        "Pinch to zoom",
                        switch(|s| s.pinch_zoom, |s, v| s.pinch_zoom = v),
                    ),
                ]),
        )
        .group(
            group(cx).title("Source").items([
                SettingItem::new(
                    "Source font",
                    font(
                        crate::ui::editor::MONO,
                        Some(crate::ui::editor::MONO),
                        |s| &s.source_font,
                        |s, v| s.source_font = v,
                    ),
                ),
                SettingItem::new(
                    "Source font size",
                    number(
                        (9.0, 28.0, 1.0),
                        |s| s.source_font_size,
                        |s, v| s.source_font_size = v,
                    ),
                ),
                SettingItem::new(
                    "Source box font",
                    font(
                        "Document font",
                        None,
                        |s| &s.source_box_font,
                        |s, v| s.source_box_font = v,
                    ),
                ),
                SettingItem::new(
                    "Line numbers",
                    switch(|s| s.line_numbers, |s, v| s.line_numbers = v),
                ),
                SettingItem::new("Soft wrap", switch(|s| s.soft_wrap, |s, v| s.soft_wrap = v)),
                SettingItem::new(
                    "Autocomplete",
                    switch(|s| s.autocomplete, |s, v| s.autocomplete = v),
                )
                .keywords(["completion"]),
            ]),
        )
        .group(group(cx).title("Find").item(SettingItem::new(
            "Match case by default",
            switch(|s| s.find_match_case, |s, v| s.find_match_case = v),
        )));
    let files = SettingPage::new("Files").icon(icon("folder")).group(
        group(cx).title("Project panel").items([
            SettingItem::new(
                "Show hidden files",
                switch(|s| s.show_hidden_files, |s, v| s.show_hidden_files = v),
            ),
            SettingItem::new(
                "Hide files matching",
                text("*.aux, *.log", |s| &s.hide_files, |s, v| s.hide_files = v),
            ),
            SettingItem::new(
                "Outline depth",
                choice(
                    [
                        (OutlineDepth::Sections, "Sections"),
                        (OutlineDepth::Subsections, "Subsections"),
                        (OutlineDepth::Subsubsections, "Subsubsections"),
                        (OutlineDepth::Paragraphs, "Paragraphs"),
                    ],
                    |s| s.outline_depth,
                    |s, v| s.outline_depth = v,
                ),
            ),
        ]),
    );
    let typesetting = SettingPage::new("Typesetting")
        .icon(icon("type"))
        .group(
            group(cx).title("Engine").items([
                SettingItem::new(
                    "rtex binary",
                    path("Automatic", false, |s| &s.rtex_path, |s, v| s.rtex_path = v),
                )
                .layout(Axis::Vertical)
                .keywords(["engine", "path"]),
                SettingItem::new(
                    "TeX folder",
                    path("Automatic", true, |s| &s.tex_bin, |s, v| s.tex_bin = v),
                )
                .layout(Axis::Vertical)
                .keywords(["lualatex", "path"]),
                SettingItem::new(
                    "Download rtex automatically",
                    switch(|s| s.download_rtex, |s, v| s.download_rtex = v),
                ),
            ]),
        )
        .group(
            group(cx).title("Performance").items([
                SettingItem::new(
                    "Paragraph time limit (ms)",
                    number(
                        (10.0, 1000.0, 10.0),
                        |s| s.fast_budget_ms,
                        |s, v| s.fast_budget_ms = v,
                    ),
                )
                .keywords(["budget", "live"]),
                SettingItem::new(
                    "Reuse drawn pictures",
                    switch(|s| s.picture_cache, |s, v| s.picture_cache = v),
                )
                .keywords(["tikz", "cache"]),
            ]),
        )
        .group(
            group(cx).title("Troubleshooting").items([
                SettingItem::new(
                    "Diagnostics folder",
                    path("None", true, |s| &s.debug_dir, |s, v| s.debug_dir = v),
                )
                .layout(Axis::Vertical)
                .keywords(["debug"]),
                SettingItem::new("Build cache", SettingField::render(clear_cache_button)),
            ]),
        );
    vec![
        general,
        appearance,
        editor,
        files,
        typesetting,
        shortcuts_page(cx).icon(icon("keyboard")),
    ]
}

#[cfg(test)]
pub(super) mod tests {
    use super::{pages, shortcut_groups};
    use crate::ui::palette;
    use crate::ui::setting::{SelectIndex, SettingGroup, SettingItem, SettingPage, Settings};
    use crate::ui::settings::fields::tests::COLOR_ROWS;
    use crate::ui::settings::model::AppSettings;
    use crate::ui::settings::model::tests::{set, started};
    use crate::ui::settings::window::SettingsView;
    use crate::ui::themes;
    use gpui_kit::component::color_picker::ColorPickerState;
    use gpui_kit::component::{ActiveTheme, Theme, ThemeMode, ThemeRegistry};
    use gpui_kit::test::{TestQueryExt, TestWindowExt};
    use gpui_kit::{
        App, Context, ElementId, Entity, IntoElement, Modifiers, Pixels, Point, Render,
        ScrollDelta, ScrollEvent, SharedString, Styled, TestAppContext, VisualTestContext, Window,
        div, point, px, size,
    };
    use std::cell::Cell;
    use std::collections::HashSet;
    use std::rc::Rc;

    /// A theme file in the themes folder is offered in its mode's list, after the app's own,
    /// which the registry drops when it reads the folder (its own reading starts a file watcher
    /// thread the test scheduler refuses, so the test reads the file as it does: a registry of
    /// the folder's themes alone).
    #[gpui_kit::test]
    fn a_theme_in_the_themes_folder_is_offered(cx: &mut TestAppContext) {
        started(AppSettings::default(), cx);
        let dir = std::env::temp_dir().join(format!("rtex-themes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = r##"{"name": "Mine", "themes": [
            {"name": "Midnight Mine", "mode": "dark", "colors": {"background": "#010203"}}
        ]}"##;
        std::fs::write(dir.join("mine.json"), file).unwrap();
        cx.update(|cx| {
            let mut read = ThemeRegistry::default();
            let json = std::fs::read_to_string(dir.join("mine.json")).unwrap();
            read.load_themes_from_str(&json).unwrap();
            cx.set_global(read);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let dark = themes::names(ThemeMode::Dark, cx);
            assert_eq!(dark[0], themes::DEFAULT_DARK, "{dark:?}");
            assert_eq!(
                dark.last().map(|n| n.as_ref()),
                Some("Midnight Mine"),
                "{dark:?}"
            );
            assert!(!dark.iter().any(|n| n == "Default Dark"), "{dark:?}");
            let light = themes::names(ThemeMode::Light, cx);
            assert_eq!(
                light,
                [
                    themes::DEFAULT_LIGHT,
                    "Catppuccin Latte",
                    "GitHub Light",
                    "Gruvbox Light",
                    "High Contrast Light",
                    "Light Owl",
                    "Solarized Light",
                    "Tokyo Night Light"
                ]
            );
            AppSettings::set(cx, |s| {
                s.theme = "dark".into();
                s.dark_theme = "Midnight Mine".into();
            });
            assert_eq!(palette::hex(cx.theme().background), "#010203");
        });
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The pages' colours, each changed in Settings, are what the editor draws, for the theme on
    /// screen alone; unchanged, they are what it drew before they could be changed, and the
    /// Appearance shows what is drawn.
    #[gpui_kit::test]
    fn page_colours_reach_the_pages(cx: &mut TestAppContext) {
        started(
            AppSettings {
                theme: "dark".into(),
                ..AppSettings::default()
            },
            cx,
        );
        let hex = |c| palette::hex(c);
        let drawn = |cx: &App| {
            let dark = palette::dark_pages(cx);
            let m = palette::marks(dark, cx);
            let (bg, fg) = palette::source_box(dark, cx);
            let d = palette::dark_paper(cx);
            [
                hex(m.text_selection),
                hex(m.match_current),
                hex(m.match_other),
                hex(m.accent),
                hex(bg),
                hex(fg),
                format!("{:?}", d.paper),
                format!("{:?}", d.ink),
                hex(m.on_accent),
            ]
        };
        // what Settings shows is what is drawn, key by key in themes::PAGES' order
        let shown = |cx: &App| {
            let s = themes::shown(cx);
            (themes::PAGES.iter())
                .map(|(k, _)| s[*k].map(palette::hex).unwrap())
                .collect::<Vec<_>>()
        };
        let as_hex = |d: [String; 9], cx: &App| {
            let mut v = d[..6].to_vec();
            v.push(hex(palette::paper(true, cx)));
            v.push(hex(palette::ink(true, cx)));
            v
        };
        let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // as the editor drew them before: the theme's selection colour (opaque for the block and
        // insert line, 60% under selected text, 40% on white) and warning amber, the source box a
        // step off the paper, black paper with light gray ink
        let dark_before = strings(&[
            "#4A68E899",
            "#FACC1599",
            "#FACC1547",
            "#4A68E8",
            "#262626",
            "#E6E6E6",
            "[0, 0, 0]",
            "[224, 224, 224]",
            "#FFFFFF",
        ]);
        let light_before = strings(&[
            "#3D7A2E66",
            "#CA8A0499",
            "#CA8A0447",
            "#3D7A2E",
            "#EBEBEB",
            "#1F1F1F",
            "[0, 0, 0]",
            "[224, 224, 224]",
            "#FFFFFF",
        ]);
        cx.update(|cx| {
            assert_eq!(drawn(cx).to_vec(), dark_before);
            assert_eq!(shown(cx), as_hex(drawn(cx), cx));
            // the selection follows a changed accent (a pale one, less of it, so the light ink
            // over it still reads), and the icon on it reads
            set("pages.accent", "#FFE066", cx);
            let d = drawn(cx);
            assert_eq!(
                (&*d[0], &*d[3], &*d[8]),
                ("#FFE06666", "#FFE066", "#000000")
            );
            let mine = [
                ("pages.selection", "#00FF0040"),
                ("pages.find.current", "#FF000080"),
                ("pages.find.other", "#FF000030"),
                ("pages.accent", "#123456"),
                ("pages.source_box.background", "#202040"),
                ("pages.source_box.foreground", "#FFEEDD"),
                ("pages.paper", "#101830"),
                ("pages.ink", "#FAF0C8"),
            ];
            for (k, v) in mine {
                set(k, v, cx);
            }
            let want = strings(&[
                "#00FF0040",
                "#FF000080",
                "#FF000030",
                "#123456",
                "#202040",
                "#FFEEDD",
                "[16, 24, 48]",
                "[250, 240, 200]",
                "#FFFFFF",
            ]);
            assert_eq!(drawn(cx).to_vec(), want);
            assert_eq!(shown(cx), as_hex(drawn(cx), cx));
            assert_eq!(shown(cx), mine.map(|(_, v)| v.to_string()));
            assert_eq!(
                palette::paper(true, cx),
                palette::hex_color("#101830").unwrap()
            );
            // the light theme's are its own; back in the dark one, the changed ones are back
            AppSettings::set(cx, |s| s.theme = "light".into());
            assert_eq!(drawn(cx).to_vec(), light_before);
            assert_eq!(shown(cx), as_hex(drawn(cx), cx));
            AppSettings::set(cx, |s| s.theme = "dark".into());
            Theme::change(ThemeMode::Light, None, cx);
            Theme::change(ThemeMode::Dark, None, cx);
            assert_eq!(drawn(cx).to_vec(), want);
            // another dark theme has none of them
            AppSettings::set(cx, |s| s.dark_theme = "Nord".into());
            assert_eq!(drawn(cx)[4..8], dark_before[4..8]);
            AppSettings::set(cx, |s| s.dark_theme = themes::DEFAULT_DARK.into());
            assert_eq!(drawn(cx).to_vec(), want);
            // back to the theme's
            for (k, _) in mine {
                themes::set_color(k, None, cx);
            }
            assert_eq!(drawn(cx).to_vec(), dark_before);
            assert!(AppSettings::get(cx).colors.is_empty());
        });
    }

    /// Appearance draws a row for every colour of the theme schema; there is no page of colours
    /// apart from it (the pages are those every_page_draws counts).
    #[gpui_kit::test]
    fn appearance_has_a_row_per_colour(cx: &mut TestAppContext) {
        started(AppSettings::default(), cx);
        COLOR_ROWS.with(|r| r.borrow_mut().clear());
        let t = std::time::Instant::now();
        let (_, vcx) = cx.add_window_view(|_, _| OnPage(1));
        // tall enough that the page's list draws every group
        vcx.simulate_resize(size(px(1000.0), px(200_000.0)));
        vcx.run_until_parked();
        eprintln!("Appearance, every colour row, drew in {:?}", t.elapsed());
        let t = std::time::Instant::now();
        vcx.update(|window, _| window.refresh());
        vcx.run_until_parked();
        eprintln!("and again in {:?}", t.elapsed());
        let keys: HashSet<String> = (themes::groups().iter())
            .flat_map(|g| g.keys.iter().map(|k| k.key.clone()))
            .collect();
        COLOR_ROWS.with(|r| assert_eq!(r.borrow().keys().cloned().collect::<HashSet<_>>(), keys));
        // and the theme's actions with them
        let export = vcx.update(|window, cx| {
            window.render_frame(cx);
            window.try_find("colors-export").is_some()
        });
        assert!(export);
    }

    /// Appearance's reset puts back its settings and the accent and colours of the theme it
    /// shows, as Reset all colors does, and leaves the other themes' alone.
    #[gpui_kit::test]
    fn appearance_reset_leaves_other_themes_colours(cx: &mut TestAppContext) {
        started(
            AppSettings {
                theme: "dark".into(),
                ui_font_size: 18.0,
                ..AppSettings::default()
            },
            cx,
        );
        cx.update(|cx| {
            set(themes::ACCENT, "#1E7F47", cx);
            set("tab.active.background", "#123456", cx);
            AppSettings::set(cx, |s| s.theme = "light".into());
            set(themes::ACCENT, "#C93A85", cx);
            AppSettings::set(cx, |s| s.theme = "dark".into());
        });
        let (_, vcx) = cx.add_window_view(|_, _| OnPage(1));
        vcx.simulate_resize(size(px(860.0), px(586.0)));
        vcx.run_until_parked();
        let reset = vcx.update(|window, cx| {
            window.render_frame(cx);
            window.try_find("reset").map(|b| b.bounds().center())
        });
        vcx.simulate_click(reset.expect("the page's reset"), Modifiers::default());
        vcx.run_until_parked();
        vcx.update(|_, cx| {
            let s = AppSettings::get(cx);
            assert_eq!((s.theme.as_str(), s.ui_font_size), ("system", 16.0));
            assert!(
                !s.colors.contains_key(themes::DEFAULT_DARK),
                "{:?}",
                s.colors
            );
            assert_eq!(
                (s.colors[themes::DEFAULT_LIGHT].get(themes::ACCENT)).map(String::as_str),
                Some("#C93A85")
            );
        });
    }

    /// The Settings window opened on page `0`.
    pub(in crate::ui::settings) struct OnPage(pub(in crate::ui::settings) usize);

    impl Render for OnPage {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            Settings::new("settings")
                .pages(pages(cx))
                .default_selected_index(SelectIndex {
                    page_ix: self.0,
                    group_ix: None,
                })
        }
    }

    /// The window, and each of its pages, draws (the test text system has no fonts: nothing
    /// about how it looks is checked).
    #[gpui_kit::test]
    fn every_page_draws(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(AppSettings::default());
        });
        cx.add_window_view(SettingsView::new).1.run_until_parked();
        let n = cx.update(|cx| pages(cx).len());
        assert_eq!(n, 6);
        for i in 0..n {
            cx.add_window_view(|_, _| OnPage(i)).1.run_until_parked();
        }
    }

    fn on_pages(cx: &mut TestAppContext) -> &mut VisualTestContext {
        started(
            AppSettings {
                theme: "dark".into(),
                ..AppSettings::default()
            },
            cx,
        );
        // the Settings window's size, less its title bar
        let (_, vcx) = cx.add_window_view(|_, _| OnPage(1));
        vcx.simulate_resize(size(px(860.0), px(586.0)));
        vcx.run_until_parked();
        // the Pages group at the top, as its entry in the sidebar shows it
        while swatch("pages.selection", vcx).is_none_or(|at| at.y > px(140.0)) {
            vcx.simulate_event(ScrollEvent {
                position: point(px(600.0), px(300.0)),
                delta: ScrollDelta::Pixels(point(px(0.0), px(-20.0))),
                ..Default::default()
            });
            vcx.run_until_parked();
        }
        vcx
    }

    fn picker(key: &str) -> Entity<ColorPickerState> {
        COLOR_ROWS.with(|r| r.borrow()[key].clone())
    }

    /// The middle of `key`'s swatch, when it is on screen.
    fn swatch(key: &str, vcx: &mut VisualTestContext) -> Option<Point<Pixels>> {
        let id = SharedString::from(format!("swatch-{key}"));
        vcx.update(|window, cx| {
            window.render_frame(cx);
            (window.try_find(id))
                .filter(|s| s.visible())
                .map(|s| s.bounds().center())
        })
    }

    /// Where each palette colour of `key`'s open picker is, found by hovering, as a user would.
    fn cells(key: &str, vcx: &mut VisualTestContext) -> Vec<(String, Point<Pixels>)> {
        let p = picker(key);
        let size = vcx.update(|window, _| window.viewport_size());
        // what it shows before any hover
        let at_first = vcx.update(|_, cx| p.read(cx).preview().map(palette::hex));
        let mut found: Vec<(String, Point<Pixels>)> = at_first
            .into_iter()
            .map(|h| (h, point(px(-1.0), px(-1.0))))
            .collect();
        let (mut x, mut y) = (px(0.0), px(0.0));
        while y < size.height {
            while x < size.width {
                vcx.simulate_mouse_move(point(x, y), None, Modifiers::default());
                let shown = vcx.update(|_, cx| p.read(cx).preview().map(palette::hex));
                if let Some(h) = shown.filter(|h| !found.iter().any(|(f, _)| f == h)) {
                    // the middle of the cell: 20 px, 4 px apart
                    found.push((h, point(x + px(8.0), y + px(8.0))));
                }
                x += px(4.0);
            }
            (x, y) = (px(0.0), y + px(4.0));
        }
        found.retain(|(_, at)| at.x >= px(0.0));
        found
    }

    fn stored(key: &str, cx: &App) -> Option<String> {
        let name = themes::active(cx)?;
        AppSettings::get(cx)
            .colors
            .get(name.as_ref())?
            .get(key)
            .cloned()
    }

    /// A click on any colour of a row's palette, in any column, picks it for that row.
    #[gpui_kit::test]
    fn a_click_on_any_palette_cell_picks_it(cx: &mut TestAppContext) {
        let vcx = on_pages(cx);
        let key = "pages.selection";
        let at = swatch(key, vcx).expect("the Selected text row is on screen");
        vcx.simulate_click(at, Modifiers::default());
        vcx.run_until_parked();
        let cells = cells(key, vcx);
        // the 12 featured colours and the palette's 9 rows of 11
        assert!(cells.len() >= 100, "{} cells found", cells.len());
        for (hex, cell) in &cells {
            if !vcx.update(|_, cx| picker(key).read(cx).is_open()) {
                vcx.simulate_click(at, Modifiers::default());
                vcx.run_until_parked();
            }
            vcx.simulate_click(*cell, Modifiers::default());
            vcx.run_until_parked();
            let got = vcx.update(|_, cx| stored(key, cx));
            assert_eq!(got.as_deref(), Some(hex.as_str()), "the cell at {cell:?}");
        }
    }

    /// A row's picker opens at the row's colour: not at a colour under the pointer that opened
    /// it, nor at one hovered the last time it was open.
    #[gpui_kit::test]
    fn a_picker_opens_at_its_rows_colour(cx: &mut TestAppContext) {
        let vcx = on_pages(cx);
        let keys: Vec<&str> = (themes::groups().iter())
            .flat_map(|g| g.keys.iter().map(|k| k.key.as_str()))
            .collect();
        let shown = vcx.update(|_, cx| themes::shown(cx));
        let opened = |key: &str, vcx: &mut VisualTestContext| {
            vcx.update(|_, cx| picker(key).read(cx).preview().map(palette::hex))
        };
        let mut tried = 0;
        for key in keys {
            let Some(at) = swatch(key, vcx) else { continue };
            vcx.simulate_click(at, Modifiers::default());
            // the pointer that opened it, still over the swatch
            vcx.simulate_mouse_move(at, None, Modifiers::default());
            vcx.run_until_parked();
            assert!(vcx.update(|_, cx| picker(key).read(cx).is_open()), "{key}");
            assert_eq!(opened(key, vcx), shown[key].map(palette::hex), "{key}");
            vcx.simulate_keystrokes("escape");
            vcx.run_until_parked();
            tried += 1;
        }
        assert!(tried >= 8, "{tried} rows on screen");
        // a colour hovered, the picker closed without a pick, and opened again
        let key = "pages.selection";
        let at = swatch(key, vcx).unwrap();
        vcx.simulate_click(at, Modifiers::default());
        vcx.run_until_parked();
        let (hex, cell) = cells(key, vcx).pop().unwrap();
        vcx.simulate_mouse_move(cell, None, Modifiers::default());
        assert_eq!(opened(key, vcx), Some(hex));
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!vcx.update(|_, cx| picker(key).read(cx).is_open()));
        vcx.simulate_click(at, Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(opened(key, vcx), shown[key].map(palette::hex));
        assert_eq!(vcx.update(|_, cx| stored(key, cx)), None);
    }

    /// A mark over text chosen opaque is drawn at the mark's own strength, so the text under it
    /// still reads, and the row shows that; one chosen with an alpha is drawn as chosen. The
    /// selected block's outline and insert line, over no text, are drawn as chosen.
    #[gpui_kit::test]
    fn an_opaque_mark_over_text_keeps_it_readable(cx: &mut TestAppContext) {
        let drawn = |cx: &App| {
            let m = palette::marks(palette::dark_pages(cx), cx);
            [m.text_selection, m.match_current, m.match_other, m.accent].map(palette::hex)
        };
        let shown = |cx: &App| {
            let s = themes::shown(cx);
            [
                "pages.selection",
                "pages.find.current",
                "pages.find.other",
                "pages.accent",
            ]
            .map(|k| palette::hex(s[k].unwrap()))
        };
        for (theme, selection) in [("dark", "#EA580C99"), ("light", "#EA580C66")] {
            started(
                AppSettings {
                    theme: theme.into(),
                    ..AppSettings::default()
                },
                cx,
            );
            cx.update(|cx| {
                for k in ["pages.selection", "pages.find.current", "pages.find.other"] {
                    set(k, "#EA580C", cx);
                }
                set("pages.accent", "#123456", cx);
                let want = [selection, "#EA580C99", "#EA580C47", "#123456"];
                assert_eq!(drawn(cx), want, "{theme}");
                assert_eq!(shown(cx), want, "{theme}");
                set("pages.selection", "#EA580C40", cx);
                assert_eq!(drawn(cx)[0], "#EA580C40", "{theme}");
                for k in [
                    "pages.selection",
                    "pages.find.current",
                    "pages.find.other",
                    "pages.accent",
                ] {
                    themes::set_color(k, None, cx);
                }
            });
        }
    }

    /// The Settings window on Appearance, tall enough for its whole sidebar, Appearance's entry
    /// clicked open.
    fn on_appearance(cx: &mut TestAppContext) -> &mut VisualTestContext {
        started(
            AppSettings {
                theme: "dark".into(),
                ..AppSettings::default()
            },
            cx,
        );
        let (_, vcx) = cx.add_window_view(|_, _| OnPage(1));
        vcx.simulate_resize(size(px(860.0), px(1100.0)));
        vcx.run_until_parked();
        click_entry("0-1", vcx);
        vcx
    }

    /// The sidebar's entries, top to bottom, each by its place in the tree, as the sidebar
    /// numbers its elements: "0-1-2" is the third entry under the second page. Their names are
    /// drawn text, which the test text system leaves out.
    fn entries(vcx: &mut VisualTestContext) -> Vec<String> {
        let sidebar = ElementId::Name("settings-sidebar".into());
        vcx.update(|window, cx| {
            window.render_frame(cx);
            (window.elements().into_iter())
                .filter(|e| e.path().contains(&sidebar))
                .filter_map(|e| match e.path().last() {
                    Some(ElementId::Name(id))
                        if id.split('-').all(|n| n.parse::<usize>().is_ok()) =>
                    {
                        Some(id.to_string())
                    }
                    _ => None,
                })
                .collect()
        })
    }

    /// Clicks the row of the sidebar entry `id`, left of its caret.
    fn click_entry(id: &str, vcx: &mut VisualTestContext) {
        let row = vcx.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(id.to_string()).map(|e| e.bounds().origin)
        });
        let at = row.expect(id) + point(px(20.0), px(14.0));
        vcx.simulate_click(at, Modifiers::default());
        vcx.run_until_parked();
    }

    /// Where the top of element `id` is, while it is on screen.
    fn top(id: &str, vcx: &mut VisualTestContext) -> Option<Pixels> {
        vcx.update(|window, cx| {
            window.render_frame(cx);
            (window.try_find(id.to_string()))
                .filter(|e| e.visible())
                .map(|e| e.bounds().top())
        })
    }

    /// Where the colour group `title` is among the theme's, and its first colour's swatch.
    fn colour_group(title: &str) -> (usize, String) {
        let ix = (themes::groups().iter().position(|g| g.title == title)).unwrap();
        (ix, format!("swatch-{}", themes::groups()[ix].keys[0].key))
    }

    /// Under Appearance the sidebar lists its three groups (Window, Layout, the theme on screen),
    /// and under the third, the theme's, one entry per colour group; the other pages stay closed.
    #[gpui_kit::test]
    fn the_sidebar_nests_the_colour_groups_under_the_theme(cx: &mut TestAppContext) {
        let vcx = on_appearance(cx);
        let mut want: Vec<String> = ["0-0", "0-1", "0-1-0", "0-1-1", "0-1-2"]
            .map(String::from)
            .into();
        want.extend((0..themes::groups().len()).map(|k| format!("0-1-2-{k}")));
        want.extend((2..6).map(|p| format!("0-{p}")));
        assert_eq!(entries(vcx), want);
    }

    /// A click on a colour group's entry scrolls the page to that group, the last one as far as
    /// the page goes; a click on the theme's entry scrolls back to the theme's own settings.
    #[gpui_kit::test]
    fn a_nested_entry_scrolls_to_its_group(cx: &mut TestAppContext) {
        let vcx = on_appearance(cx);
        let (tabs, swatch) = colour_group("Tabs");
        assert!(top(&swatch, vcx).is_none_or(|y| y > px(200.0)));
        click_entry(&format!("0-1-2-{tabs}"), vcx);
        let y = top(&swatch, vcx).expect("the Tabs group on screen");
        // under the page's header and the group's title
        assert!(y > px(60.0) && y < px(200.0), "{y:?}");
        let (syntax, swatch) = colour_group("Source syntax");
        assert!(top(&swatch, vcx).is_none());
        click_entry(&format!("0-1-2-{syntax}"), vcx);
        assert!(
            top(&swatch, vcx).is_some(),
            "the Source syntax group on screen"
        );
        click_entry("0-1-2", vcx);
        let y = top("accent-Green", vcx).expect("the accent on screen");
        assert!(y > px(60.0) && y < px(200.0), "{y:?}");
    }

    /// Searching a colour's key shows its row alone on Appearance, and in the sidebar the theme
    /// under Appearance and that colour's group under the theme, nothing else.
    #[gpui_kit::test]
    fn searching_a_colour_shows_it_under_the_theme(cx: &mut TestAppContext) {
        let vcx = on_appearance(cx);
        let search = vcx.update(|window, cx| {
            window.render_frame(cx);
            (window.elements().into_iter())
                .find(|e| e.placeholder() == Some("Search..."))
                .map(|e| e.bounds().center())
        });
        vcx.simulate_click(search.expect("the search box"), Modifiers::default());
        vcx.simulate_input("tab.active.background");
        vcx.run_until_parked();
        assert!(swatch("tab.active.background", vcx).is_some());
        assert!(swatch("pages.selection", vcx).is_none());
        // Appearance alone, now first, its entry closed as the first one was
        assert_eq!(entries(vcx), ["0-0"]);
        click_entry("0-0", vcx);
        assert_eq!(entries(vcx), ["0-0", "0-0-0", "0-0-0-0"]);
        click_entry("0-0-0-0", vcx);
        assert!(swatch("tab.active.background", vcx).is_some());
    }

    /// A page with a setting in a group nested in another, which notes whether it was reset.
    struct Nested(Rc<Cell<bool>>);

    impl Render for Nested {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (dirty, reset) = (self.0.clone(), self.0.clone());
            let item = SettingItem::render(|_, _, _| div().h(px(20.0)))
                .on_reset(move |_| dirty.get(), move |_, _| reset.set(false));
            let parent = SettingGroup::new()
                .title("Parent")
                .groups([SettingGroup::new().title("Child").item(item)]);
            Settings::new("settings").pages(vec![SettingPage::new("Page").group(parent)])
        }
    }

    /// A page's reset reaches the settings of the groups nested in its groups.
    #[gpui_kit::test]
    fn a_page_reset_reaches_nested_groups(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let dirty = Rc::new(Cell::new(true));
        let (_, vcx) = cx.add_window_view(|_, _| Nested(dirty.clone()));
        vcx.run_until_parked();
        let reset = vcx.update(|window, cx| {
            window.render_frame(cx);
            window.try_find("reset").map(|b| b.bounds().center())
        });
        vcx.simulate_click(reset.expect("the page's reset"), Modifiers::default());
        vcx.run_until_parked();
        assert!(!dirty.get());
    }

    #[test]
    fn every_command_group_has_a_shortcuts_group() {
        assert_eq!(
            shortcut_groups(&crate::ui::keymap::commands()),
            ["File", "Edit", "Insert", "Format", "View", "Go"],
            "Insert's commands (Link, Picture, Page Break…) can be rebound too"
        );
    }
}
