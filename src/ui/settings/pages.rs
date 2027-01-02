// The Settings window's pages: the settings each lists, in its groups.
use super::fields::{choice, clear_cache_button, font, number, path, segments, switch, text};
use super::model::{AppSettings, OnLaunch, OutlineDepth, SPELL_AVAILABLE, TexView, Zoom};
use super::rows::{Group, Page, Row, group};
use crate::ui::controls::Button;
use crate::ui::keymap;
use gpui_kit::component::{Icon, Theme};
use gpui_kit::prelude::*;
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
fn shortcuts_page() -> Page {
    let all = keymap::commands();
    let mut groups: Vec<Group> = shortcut_groups(&all)
        .into_iter()
        .map(|name| {
            let of = all.iter().filter(|c| c.group == name).map(|c| {
                let id = c.id;
                Row::new(c.label, move |_, _, cx| shortcut_keys(id, cx))
                    .keywords(["shortcut", "key"])
            });
            group(name, of)
        })
        .collect();
    let reset = Row::new("All shortcuts", |_, _, cx| {
        Button::new("shortcuts-reset-all")
            .label("Reset all to defaults")
            .small()
            .outline()
            .disabled(AppSettings::get(cx).shortcuts.is_empty())
            .on_click(|_, window, cx| {
                keymap::reset_all(cx);
                window.refresh();
            })
    });
    groups.push(Group {
        title: None,
        rows: vec![reset.keywords(["reset"])],
    });
    Page {
        title: "Keyboard shortcuts",
        icon: "keyboard",
        groups,
    }
}

/// A command's key (click to record another) and reset; or, after a recorded key another command
/// has, Replace and Cancel.
fn shortcut_keys(id: &'static str, cx: &mut App) -> AnyElement {
    let all = keymap::commands();
    let Some(c) = all.iter().find(|c| c.id == id) else {
        return div().into_any_element();
    };
    let key = keymap::key_of(c, cx);
    let rec = cx.try_global::<keymap::Recording>();
    let recording = rec.is_some_and(|r| r.id == Some(id));
    let refused = rec.and_then(|r| r.refused.clone()).filter(|_| recording);
    let clash = rec
        .and_then(|r| r.clash.clone())
        .filter(|(who, ..)| *who == id);
    let row = div().flex().items_center();
    if let Some((_, new, other)) = clash {
        let other_label = all
            .iter()
            .find(|c| c.id == other)
            .map_or(other, |c| c.label);
        return row
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .text_color(Theme::global(cx).danger)
                    .child(format!("{} is {other_label}'s", keymap::display(&new))),
            )
            .child(
                Button::new(SharedString::from(format!("sc-replace-{id}")))
                    .debug_selector(|| format!("sc-replace-{id}"))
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
            )
            .into_any_element();
    }
    let changed = key != c.key;
    let default = c.key.clone();
    row.gap_1()
        .children(refused.map(|why| {
            div()
                .debug_selector(|| "sc-refused".into())
                .pr_1()
                .text_xs()
                .text_color(Theme::global(cx).danger)
                .child(why)
        }))
        .child(
            Button::new(SharedString::from(format!("sc-{id}")))
                .debug_selector(|| format!("sc-{id}"))
                .label(if recording {
                    "Press keys…".to_string()
                } else {
                    keymap::display(&key)
                })
                .small()
                .outline()
                .w(px(120.0))
                .accessibility_label(format!(
                    "{}: {}",
                    c.label,
                    if key.is_empty() {
                        "none".into()
                    } else {
                        keymap::display(&key)
                    }
                ))
                .tooltip("Click, then press the new shortcut (⌫ removes it, Escape cancels)")
                .on_click(move |_, window, cx| {
                    keymap::record(id, window, cx);
                    window.refresh();
                }),
        )
        .child(
            Button::new(SharedString::from(format!("sc-reset-{id}")))
                .debug_selector(|| format!("sc-reset-{id}"))
                .icon(Icon::default().path("icons/undo.svg"))
                .ghost()
                .xsmall()
                .tip("Back to the default")
                .accessibility_label(format!("{}: back to the default", c.label))
                .disabled(!changed)
                .on_click(move |_, window, cx| {
                    keymap::set_key(id, &default, cx);
                    window.refresh();
                }),
        )
        .into_any_element()
}

/// The Settings window's pages, the most used first on each.
pub(super) fn pages(cx: &App) -> Vec<Page> {
    let s = AppSettings::get(cx);
    let startup = group(
        "Startup",
        [
            choice(
                "On launch",
                [
                    (OnLaunch::Reopen, "Reopen last projects"),
                    (OnLaunch::Welcome, "Show the Welcome window"),
                ],
                |s| s.on_launch,
                |s, v| s.on_launch = v,
            ),
            number(
                "Recent projects kept",
                (5.0, 100.0, 1.0),
                |s| s.recent_kept as f64,
                |s, v| s.recent_kept = v.round() as usize,
            ),
        ],
    );
    let saving = group(
        "Saving",
        [
            switch("Auto-save", |s| s.autosave, |s, v| s.autosave = v),
            number(
                "Auto-save delay (seconds)",
                (0.5, 60.0, 0.5),
                |s| s.autosave_delay,
                |s, v| s.autosave_delay = v,
            )
            .disabled(!s.autosave),
            switch(
                "Compile when quitting",
                |s| s.compile_on_quit,
                |s, v| s.compile_on_quit = v,
            ),
            number(
                "Compile runs when quitting",
                (1.0, 5.0, 1.0),
                |s| s.compile_runs as f64,
                |s, v| s.compile_runs = (v.round() as u32).clamp(1, 5),
            )
            .disabled(!s.compile_on_quit),
        ],
    );
    let export = group(
        "Export",
        [
            switch(
                "Open the PDF after export",
                |s| s.open_after_export,
                |s, v| s.open_after_export = v,
            ),
            switch(
                "Export the PDF when quitting",
                |s| s.export_on_quit,
                |s, v| s.export_on_quit = v,
            ),
        ],
    );
    let window = group(
        "Window",
        [
            segments(
                "Theme",
                [("system", "System"), ("light", "Light"), ("dark", "Dark")]
                    .map(|(v, label)| (v.to_string(), label)),
                |s| s.theme.clone(),
                |s, v| s.theme = v,
            ),
            number(
                "Interface font size",
                (10.0, 24.0, 1.0),
                |s| s.ui_font_size,
                |s, v| s.ui_font_size = v,
            ),
            switch("Dark pages", |s| s.dark_pages, |s, v| s.dark_pages = v),
            switch(
                "Blinking caret",
                |s| s.cursor_blink,
                |s, v| s.cursor_blink = v,
            )
            .keywords(["cursor"]),
        ],
    );
    let layout = group(
        "Layout",
        [
            switch(
                "Show ribbon tools",
                |s| !s.ribbon_collapsed,
                |s, v| s.ribbon_collapsed = !v,
            )
            .keywords(["toolbar"]),
            switch(
                "Show sidebar",
                |s| !s.inspector_closed,
                |s, v| s.inspector_closed = !v,
            )
            .keywords(["inspector"]),
        ],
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
    let mut on_pages = vec![
        choice(
            "Open files at",
            zooms,
            |s| s.default_zoom,
            |s, v| s.default_zoom = v,
        )
        .keywords(["zoom"]),
        segments(
            "Open .tex files in",
            [(TexView::Visual, "Visual"), (TexView::Source, "Source")],
            |s| s.open_tex_in,
            |s, v| s.open_tex_in = v,
        ),
        switch(
            "Live formula preview",
            |s| s.live_preview,
            |s, v| s.live_preview = v,
        ),
        switch(
            "Enter makes a gap with \\\\\\\\ (no first-line indent), not a paragraph",
            |s| s.enter_no_indent,
            |s, v| s.enter_no_indent = v,
        ),
    ];
    // (where there is a checker to ask)
    if SPELL_AVAILABLE {
        on_pages.push(
            switch(
                "Underline misspelled words",
                |s| s.spell_check,
                |s, v| s.spell_check = v,
            )
            .keywords(["spelling", "spell check"]),
        );
    }
    on_pages.extend([
        switch(
            "Typing \\ opens the source",
            |s| s.backslash_opens_source,
            |s, v| s.backslash_opens_source = v,
        )
        .keywords(["backslash"]),
        switch("Pinch to zoom", |s| s.pinch_zoom, |s, v| s.pinch_zoom = v),
    ]);
    let source = group(
        "Source",
        [
            font(
                "Source font",
                crate::ui::MONO,
                Some(crate::ui::MONO),
                |s| s.source_font.clone(),
                |s, v| s.source_font = v,
            ),
            number(
                "Source font size",
                (9.0, 28.0, 1.0),
                |s| s.source_font_size,
                |s, v| s.source_font_size = v,
            ),
            font(
                "Source box font",
                "Document font",
                None,
                |s| s.source_box_font.clone(),
                |s, v| s.source_box_font = v,
            ),
            switch(
                "Line numbers",
                |s| s.line_numbers,
                |s, v| s.line_numbers = v,
            ),
            switch("Soft wrap", |s| s.soft_wrap, |s, v| s.soft_wrap = v),
            switch(
                "Autocomplete",
                |s| s.autocomplete,
                |s, v| s.autocomplete = v,
            )
            .keywords(["completion"]),
        ],
    );
    let terminal = group(
        "Terminal",
        [
            font(
                "Terminal font",
                "Maple Mono (built-in)",
                Some(crate::ui::TERMINAL_FONT),
                |s| s.terminal_font.clone(),
                |s, v| s.terminal_font = v,
            ),
            number(
                "Terminal font size",
                (9.0, 28.0, 1.0),
                |s| s.terminal_font_size,
                |s, v| s.terminal_font_size = v,
            ),
        ],
    );
    let find = group(
        "Find",
        [switch(
            "Match case by default",
            |s| s.find_match_case,
            |s, v| s.find_match_case = v,
        )],
    );
    let project = group(
        "Project panel",
        [
            switch(
                "Show hidden files",
                |s| s.show_hidden_files,
                |s, v| s.show_hidden_files = v,
            ),
            text(
                "Hide files matching",
                "*.aux, *.log",
                |s| s.hide_files.clone(),
                |s, v| s.hide_files = v,
            ),
            choice(
                "Outline depth",
                [
                    (OutlineDepth::Sections, "Sections"),
                    (OutlineDepth::Subsections, "Subsections"),
                    (OutlineDepth::Subsubsections, "Subsubsections"),
                    (OutlineDepth::Paragraphs, "Paragraphs"),
                ],
                |s| s.outline_depth,
                |s, v| s.outline_depth = v,
            ),
        ],
    );
    let engine = group(
        "Engine",
        [
            path(
                "rtex binary",
                "Automatic",
                false,
                |s| s.rtex_path.clone(),
                |s, v| s.rtex_path = v,
            )
            .keywords(["engine", "path"]),
            path(
                "TeX folder",
                "Automatic",
                true,
                |s| s.tex_bin.clone(),
                |s, v| s.tex_bin = v,
            )
            .keywords(["lualatex", "path"]),
            switch(
                "Download rtex automatically",
                |s| s.download_rtex,
                |s, v| s.download_rtex = v,
            ),
        ],
    );
    let performance = group(
        "Performance",
        [
            number(
                "Paragraph time limit (ms)",
                (10.0, 1000.0, 10.0),
                |s| s.fast_budget_ms,
                |s, v| s.fast_budget_ms = v,
            )
            .keywords(["budget", "live"]),
            switch(
                "Reuse drawn pictures",
                |s| s.picture_cache,
                |s, v| s.picture_cache = v,
            )
            .keywords(["tikz", "cache"]),
        ],
    );
    let troubleshooting = group(
        "Troubleshooting",
        [
            path(
                "Diagnostics folder",
                "None",
                true,
                |s| s.debug_dir.clone(),
                |s, v| s.debug_dir = v,
            )
            .keywords(["debug"]),
            Row::new("Build cache", clear_cache_button),
        ],
    );
    let page = |title, icon, groups| Page {
        title,
        icon,
        groups,
    };
    vec![
        page(
            "General",
            "sliders-horizontal",
            vec![startup, saving, export],
        ),
        page("Appearance", "palette", vec![window, layout]),
        page(
            "Editor",
            "pencil-line",
            vec![group("Pages", on_pages), source, terminal, find],
        ),
        page("Files", "folder", vec![project]),
        page(
            "Typesetting",
            "type",
            vec![engine, performance, troubleshooting],
        ),
        shortcuts_page(),
    ]
}

#[cfg(test)]
mod tests {
    use super::{pages, shortcut_groups};
    use crate::ui::settings::model::AppSettings;
    use gpui_kit::TestAppContext;

    /// What a row remembers is kept under its title.
    #[gpui_kit::test]
    fn no_two_rows_of_a_page_share_a_title(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(AppSettings::default()));
        for page in cx.update(|cx| pages(cx)) {
            let rows = page.groups.iter().flat_map(|g| &g.rows);
            let mut titles: Vec<_> = rows.map(|r| r.title).collect();
            let all = titles.len();
            titles.sort();
            titles.dedup();
            assert_eq!(titles.len(), all, "{}", page.title);
        }
    }

    #[test]
    fn every_command_group_has_a_shortcuts_group() {
        assert_eq!(
            shortcut_groups(&crate::ui::keymap::commands()),
            [
                "File",
                "Edit",
                "Insert",
                "Format",
                "View",
                "Go",
                "Project Panel"
            ],
            "Insert's commands (Link, Picture, Page Break…) can be rebound too"
        );
    }
}
