// The Settings window's pages: the settings each lists, in its groups.
use super::fields::{choice, clear_cache_button, font, group, number, path, switch, text};
use super::model::{AppSettings, OnLaunch, OutlineDepth, TexView, Zoom};
use crate::ui::Tip;
use crate::ui::keymap;
use crate::ui::setting::{SettingField, SettingItem, SettingPage};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable};
use gpui_kit::*;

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
    use crate::ui::setting::{SelectIndex, SettingGroup, SettingItem, SettingPage, Settings};
    use crate::ui::settings::model::AppSettings;
    use crate::ui::settings::window::SettingsView;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        Context, IntoElement, Modifiers, Render, Styled, TestAppContext, Window, div, px,
    };
    use std::cell::Cell;
    use std::rc::Rc;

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
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        cx.add_window_view(SettingsView::new).1.run_until_parked();
        let n = cx.update(|cx| pages(cx).len());
        assert_eq!(n, 6);
        for i in 0..n {
            cx.add_window_view(|_, _| OnPage(i)).1.run_until_parked();
        }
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
        cx.update(crate::ui::init);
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
