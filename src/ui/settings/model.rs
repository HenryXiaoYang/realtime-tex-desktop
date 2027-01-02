// The settings themselves: their values and defaults, the JSON file they are kept in, and
// applying them to the app.
use crate::ui::themes;
use gpui_kit::component::input::CursorBlink;
use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Whether this system has a spelling checker the app can ask.
pub const SPELL_AVAILABLE: bool = cfg!(target_os = "macos");

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    /// "system", "light" or "dark".
    pub theme: String,
    pub ui_font_size: f64,
    /// Pages on dark paper in the dark theme.
    pub dark_pages: bool,
    /// The caret blinks (the pages' and every text field's).
    pub cursor_blink: bool,
    /// The Source mode editor and the Document panel's preamble editor, at 100% zoom.
    pub source_font_size: f64,
    /// Their font family; empty: Menlo.
    pub source_font: String,
    /// The source box on the page: a font family, or empty for the document's own font.
    pub source_box_font: String,
    pub terminal_font_size: f64,
    /// The terminal's font family; empty: the one in the app, `ui::TERMINAL_FONT`.
    pub terminal_font: String,
    /// The zoom a file opens at.
    pub default_zoom: Zoom,
    /// A .tex file opens in Visual mode (its pages) or Source mode.
    pub open_tex_in: TexView,
    /// A pinch on the trackpad zooms the pages.
    pub pinch_zoom: bool,
    /// A formula's typeset result under its source while it is edited.
    pub live_preview: bool,
    /// A `\` typed on the pages opens the paragraph's source there; off, it is typed as text.
    pub backslash_opens_source: bool,
    /// Enter in running text puts two line breaks (`\\\\`) in the same paragraph, so what
    /// follows has no first-line indent; off, it starts a paragraph (a blank line).
    pub enter_no_indent: bool,
    /// Misspelled words are underlined on the pages, and the right-click menu offers corrections.
    /// (Off in settings saved before there was the choice.)
    #[serde(default)]
    pub spell_check: bool,
    pub line_numbers: bool,
    pub soft_wrap: bool,
    /// The LaTeX completion menu opens as you type.
    pub autocomplete: bool,
    /// Find starts out matching case.
    pub find_match_case: bool,
    /// At launch: the projects open when the app quit, or the welcome window.
    pub on_launch: OnLaunch,
    /// How many projects the recent list keeps.
    pub recent_kept: usize,
    /// rtex fetched at launch when it is nowhere the app looks.
    pub download_rtex: bool,
    /// The file tree shows names starting with a dot.
    pub show_hidden_files: bool,
    /// Names the file tree leaves out: comma-separated patterns (`*` any run, `?` one character).
    pub hide_files: String,
    /// The deepest heading the outline lists.
    pub outline_depth: OutlineDepth,
    /// Save a file `autosave_delay` seconds after the last edit.
    pub autosave: bool,
    pub autosave_delay: f64,
    /// Quitting saves and runs the full LaTeX compile `compile_runs` times first.
    pub compile_on_quit: bool,
    pub compile_runs: u32,
    /// Quitting also exports each document's PDF beside its .tex file (after the compile runs).
    pub export_on_quit: bool,
    /// Open an exported PDF in the default viewer.
    pub open_after_export: bool,
    /// rtex's fast-path budget per paragraph, in ms (`--fast-budget-ms`).
    pub fast_budget_ms: f64,
    /// Reuse pictures (TikZ) a full run drew before, rather than drawing each again.
    pub picture_cache: bool,
    /// Where rtex writes a bundle per engine failure (`--debug-dir`); empty: none.
    pub debug_dir: String,
    /// The rtex binary; empty finds it ($RTEX_BIN, PATH, the app's own copy).
    pub rtex_path: String,
    /// Folders with lualatex and kpsewhich, added to PATH.
    pub tex_bin: String,
    /// The ribbon folded to its tab row.
    pub ribbon_collapsed: bool,
    /// The sidebar on the right closed (it stays so until shown again).
    pub inspector_closed: bool,
    /// The tour was started once (the first launch starts it no more).
    pub tour_seen: bool,
    /// Shortcuts changed from their defaults: command to key (empty: none).
    pub shortcuts: BTreeMap<String, String>,
}

/// The zoom a file opens at: saved as a number, or null for fit width (a number is what
/// settings files from before fit width hold).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(untagged)]
pub enum Zoom {
    Percent(f64),
    FitWidth,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TexView {
    #[default]
    Visual,
    Source,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OnLaunch {
    #[default]
    Reopen,
    Welcome,
}

/// Each is how many heading levels the outline lists from \section down; chapters always show.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OutlineDepth {
    Sections = 1,
    Subsections = 2,
    #[default]
    Subsubsections = 3,
    Paragraphs = 4,
}

impl OutlineDepth {
    /// Whether the outline lists a heading of `depth` (`Heading::depth`: 0 \chapter or \section).
    pub fn shows(self, depth: usize) -> bool {
        depth < self as usize
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            ui_font_size: 16.0,
            dark_pages: true,
            cursor_blink: true,
            source_font_size: 13.0,
            source_font: String::new(),
            source_box_font: String::new(),
            terminal_font_size: 13.0,
            terminal_font: String::new(),
            default_zoom: Zoom::Percent(100.0),
            open_tex_in: TexView::Visual,
            pinch_zoom: true,
            live_preview: true,
            backslash_opens_source: true,
            enter_no_indent: false,
            spell_check: true,
            line_numbers: true,
            soft_wrap: true,
            autocomplete: true,
            find_match_case: false,
            on_launch: OnLaunch::Reopen,
            recent_kept: 30,
            download_rtex: true,
            show_hidden_files: false,
            hide_files: String::new(),
            outline_depth: OutlineDepth::Subsubsections,
            autosave: true,
            autosave_delay: 1.0,
            compile_on_quit: false,
            compile_runs: 2,
            export_on_quit: false,
            open_after_export: false,
            fast_budget_ms: 50.0,
            picture_cache: true,
            debug_dir: String::new(),
            rtex_path: String::new(),
            tex_bin: crate::engine::default_tex_bin().into(),
            ribbon_collapsed: false,
            inspector_closed: false,
            tour_seen: false,
            shortcuts: Default::default(),
        }
    }
}

impl Global for AppSettings {}

/// The open documents' rtex restart that waits for the engine settings to settle; a newer one
/// replaces (and so cancels) it.
struct EngineRestart {
    _task: Task<()>,
}

impl Global for EngineRestart {}

/// Where the app keeps what it remembers.
pub fn support_dir() -> PathBuf {
    crate::engine::app_dir()
}

fn file() -> PathBuf {
    support_dir().join("settings.json")
}

/// The settings in a file's `text`, each value that cannot be (a slip, a choice of a newer
/// version) at its default. None when the text is no JSON.
fn saved(text: &[u8]) -> Option<AppSettings> {
    use serde_json::{Map, Value, from_value};
    let mut good = serde_json::from_slice::<Map<String, Value>>(text).ok()?;
    let fits = |key: &String, value: &Value| {
        let alone = Map::from_iter([(key.clone(), value.clone())]);
        from_value::<AppSettings>(alone.into()).is_ok()
    };
    good.retain(|key, value| {
        // (one wrong shortcut leaves the others)
        if let Value::Object(each) = value {
            each.retain(|k, v| fits(key, &Map::from_iter([(k.clone(), v.clone())]).into()));
        }
        fits(key, value)
    });
    from_value(good.into()).ok()
}

impl AppSettings {
    /// Read the saved settings (defaults when there are none) and apply them.
    pub fn init(cx: &mut App) {
        let s = std::fs::read(file()).ok().map(|t| {
            saved(&t).unwrap_or_else(|| {
                // unreadable: a copy kept aside, which the next change does not write over
                let _ = std::fs::copy(file(), file().with_extension("json.bad"));
                AppSettings::default()
            })
        });
        cx.set_global::<AppSettings>(s.unwrap_or_default());
        // where the system does not hide scrollbars the kit shows them all the time: here on hover
        if !cx.should_auto_hide_scrollbars() {
            Theme::set_scrollbar_mode(ScrollbarMode::Hover, cx);
        }
        Self::apply(cx);
        Self::watch_appearance(cx);
    }

    fn watch_appearance(cx: &mut App) {
        // Every kit window has one Root, including Settings and Welcome.
        cx.observe_new::<base::Root>(|_, window, cx| {
            if let Some(window) = window {
                Self::sync_appearance(window.appearance(), cx);
                window
                    .observe_window_appearance(|window, cx| {
                        Self::sync_appearance(window.appearance(), cx);
                    })
                    .detach();
                cx.observe_window_activation(window, |_, window, cx| {
                    if window.is_window_active() {
                        Self::sync_appearance(window.appearance(), cx);
                    }
                })
                .detach();
            }
        })
        .detach();
    }

    fn sync_appearance(appearance: WindowAppearance, cx: &mut App) {
        if matches!(Self::get(cx).theme.as_str(), "light" | "dark") {
            return;
        }
        let mode = ThemeMode::from(appearance);
        if Theme::global(cx).mode != mode {
            themes::change(mode, cx);
            Self::apply_typography(cx);
        }
    }

    pub fn get(cx: &App) -> &AppSettings {
        cx.global::<AppSettings>()
    }

    /// Change, save and apply; every window redraws with the new values, and the open
    /// documents' rtex starts again on changed engine settings.
    pub fn set(cx: &mut App, f: impl FnOnce(&mut AppSettings)) {
        let engine_before = Self::get(cx).engine();
        f(cx.global_mut::<AppSettings>());
        if Self::get(cx).engine() != engine_before {
            // once they stop changing: a field sets them at each keystroke
            let restart = cx.spawn(async |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                cx.update(crate::ui::projects::restart_engines);
            });
            cx.set_global(EngineRestart { _task: restart });
        }
        let s = Self::get(cx);
        let path = file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // tests change settings too: never the real file, and their own only where one asks
        #[cfg(not(test))]
        let writes = true;
        #[cfg(test)]
        let writes = cx.has_global::<tests::Writes>();
        if writes {
            let _ = crate::engine::project::write(&path, s);
        }
        Self::apply(cx);
        cx.refresh_windows();
    }

    fn apply(cx: &mut App) {
        let s = Self::get(cx).clone();
        let mode = match s.theme.as_str() {
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            _ => cx.window_appearance().into(),
        };
        themes::change(mode, cx);
        crate::engine::configure(&s.rtex_path, &s.tex_bin);
        crate::engine::configure_serve(s.serve_args());
        Self::apply_typography(cx);
    }

    fn apply_typography(cx: &mut App) {
        let s = Self::get(cx);
        let size = px(s.ui_font_size as f32);
        let blink = s.cursor_blink;
        Theme::update(cx, |t| {
            t.font_size = size;
            t.cursor_blink = if blink {
                CursorBlink::default()
            } else {
                CursorBlink::steady()
            };
        });
    }

    /// What `rtex serve` is started with.
    fn engine(&self) -> (String, String, Vec<String>) {
        (
            self.rtex_path.clone(),
            self.tex_bin.clone(),
            self.serve_args(),
        )
    }

    /// The family Source mode and the preamble editor show source in.
    pub fn source_family(&self) -> SharedString {
        match self.source_font.trim() {
            "" => crate::ui::MONO.into(),
            f => f.to_string().into(),
        }
    }

    /// The terminal's font, the app's own too where the one chosen is not installed: GPUI would
    /// draw in a proportional one. A ligature would take its characters out of their cells, and
    /// fonts have them in each of these features.
    pub fn terminal_face(&self, cx: &App) -> Font {
        let face = |family: &str| Font {
            features: FontFeatures(Arc::new(
                ["calt", "liga", "clig"].map(|tag| (tag.into(), 0)).into(),
            )),
            ..font(family.to_string())
        };
        let ts = cx.text_system();
        let installed = |f: &Font| {
            let drawn = ts.get_font_for_id(ts.resolve_font(f));
            drawn.is_some_and(|drawn| drawn.family == f.family)
        };
        Some(self.terminal_font.trim())
            .filter(|family| !family.is_empty())
            .map(face)
            .filter(installed)
            .unwrap_or_else(|| face(crate::ui::TERMINAL_FONT))
    }

    /// The options `rtex serve` gets from these settings.
    fn serve_args(&self) -> Vec<String> {
        let mut a = vec![
            "--fast-budget-ms".into(),
            (self.fast_budget_ms.round() as u64).to_string(),
        ];
        if !self.picture_cache {
            a.push("--no-picture-cache".into());
        }
        if !self.debug_dir.is_empty() {
            a.extend(["--debug-dir".into(), self.debug_dir.clone()]);
        }
        a
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::{AppSettings, OnLaunch, OutlineDepth, TexView, Zoom};
    use gpui_kit::TestAppContext;
    use gpui_kit::component::ActiveTheme;

    #[test]
    fn rtex_gets_the_engine_settings() {
        let d = AppSettings::default();
        assert_eq!(d.serve_args(), ["--fast-budget-ms", "50"]);
        let s = AppSettings {
            fast_budget_ms: 120.4,
            picture_cache: false,
            debug_dir: "/tmp/rtex debug".into(),
            ..d
        };
        assert_eq!(
            s.serve_args(),
            [
                "--fast-budget-ms",
                "120",
                "--no-picture-cache",
                "--debug-dir",
                "/tmp/rtex debug"
            ]
        );
        // a settings file from before these settings reads with their defaults
        let old: AppSettings = serde_json::from_str(r#"{"autosave":true}"#).unwrap();
        assert_eq!(old.autosave_delay, 1.0);
        // (spell checking is not turned on for someone who never chose it; a new install has it)
        assert!(!old.spell_check && AppSettings::default().spell_check);
        assert!(old.picture_cache);
        assert!(!old.compile_on_quit);
        assert!(!old.export_on_quit);
        assert_eq!(old.compile_runs, 2);
    }

    /// The last version's file: its zoom a number; the settings added since at their defaults.
    #[test]
    fn an_old_settings_file_still_reads() {
        let old = r#"{
            "theme": "dark", "ui_font_size": 15.0, "dark_pages": true,
            "source_font_size": 15.0, "source_box_font": "", "default_zoom": 90.0,
            "live_preview": true, "line_numbers": true, "soft_wrap": true, "autosave": true,
            "autosave_delay": 2.0, "open_after_export": false, "fast_budget_ms": 50.0,
            "picture_cache": true, "debug_dir": "", "rtex_path": "",
            "tex_bin": "/Library/TeX/texbin", "ribbon_collapsed": false,
            "inspector_closed": false, "tour_seen": true, "shortcuts": {}
        }"#;
        let s: AppSettings = serde_json::from_str(old).unwrap();
        assert_eq!(s.default_zoom, Zoom::Percent(90.0));
        assert_eq!((s.theme.as_str(), s.autosave_delay), ("dark", 2.0));
        assert_eq!((s.terminal_font.as_str(), s.terminal_font_size), ("", 13.0));
        assert_eq!(
            (s.on_launch, s.recent_kept, s.outline_depth, s.open_tex_in),
            (
                OnLaunch::Reopen,
                30,
                OutlineDepth::Subsubsections,
                TexView::Visual
            )
        );
        assert!(s.cursor_blink && s.download_rtex && s.autocomplete && s.pinch_zoom);
        assert!(!s.show_hidden_files && s.hide_files.is_empty() && s.source_font.is_empty());
        // and what this version writes reads back the same
        let new = AppSettings {
            default_zoom: Zoom::FitWidth,
            on_launch: OnLaunch::Welcome,
            outline_depth: OutlineDepth::Paragraphs,
            ..s.clone()
        };
        let json = serde_json::to_string(&new).unwrap();
        assert!(json.contains(r#""default_zoom":null"#), "{json}");
        assert!(json.contains(r#""on_launch":"welcome""#), "{json}");
        assert_eq!(serde_json::from_str::<AppSettings>(&json).unwrap(), new);
    }

    /// Each character in a cell of its own: in a font with its ligatures in `liga` (Helvetica's fi)
    /// or in `calt` (beUI Sans's arrow) too.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_terminal_draws_in_the_font_chosen_or_the_apps_own() {
        use crate::ui::TERMINAL_FONT;
        use gpui_kit::{TextRun, WindowTextSystem, px};
        crate::ui::with_mac_fonts(|cx| {
            let face = |family: &str| {
                let terminal_font = family.into();
                AppSettings {
                    terminal_font,
                    ..Default::default()
                }
                .terminal_face(cx)
            };
            for (chosen, drawn) in [
                ("", TERMINAL_FONT),
                ("Menlo", "Menlo"),
                ("Gone Mono", TERMINAL_FONT),
            ] {
                assert_eq!(face(chosen).family, drawn, "{chosen:?}");
            }
            let ts = WindowTextSystem::new(cx.text_system().clone());
            for (family, text) in [("Helvetica", "fi"), (beui::font::SANS, "->")] {
                let run = TextRun {
                    len: text.len(),
                    font: face(family),
                    ..Default::default()
                };
                let line = ts.layout_line(text, px(13.0), &[run], None);
                let glyphs: usize = line.runs.iter().map(|r| r.glyphs.len()).sum();
                assert_eq!(glyphs, 2, "{text} in {family}");
            }
        });
    }

    /// A file from when the app had themes of its own, an accent and changed colours: those are
    /// passed over, and every other setting in it is kept.
    #[test]
    fn a_file_with_the_old_themes_keeps_its_other_settings() {
        let old = r##"{
            "theme": "dark", "accent": "#C93A85", "light_theme": "Solarized Light",
            "dark_theme": "Nord", "colors": {"Nord": {"accent": "#1E7F47"}},
            "ui_font_size": 18.0, "hide_files": "*.aux", "shortcuts": {"save": "cmd-s"}
        }"##;
        let s: AppSettings = serde_json::from_str(old).unwrap();
        let want = AppSettings {
            theme: "dark".into(),
            ui_font_size: 18.0,
            hide_files: "*.aux".into(),
            shortcuts: [("save".to_string(), "cmd-s".to_string())].into(),
            // (it was never chosen)
            spell_check: false,
            ..AppSettings::default()
        };
        assert_eq!(s, want);
    }

    /// Only the value that cannot be is at its default.
    #[test]
    fn one_bad_value_leaves_the_other_settings() {
        let text =
            br#"{"theme": "dark", "autosave": false, "recent_kept": -1, "default_zoom": null,
            "on_launch": "of-a-newer-version", "spell_check": true,
            "shortcuts": {"save": "cmd-s", "undo": 3}}"#;
        let want = AppSettings {
            theme: "dark".into(),
            autosave: false,
            default_zoom: super::Zoom::FitWidth,
            shortcuts: [("save".to_string(), "cmd-s".to_string())].into(),
            ..AppSettings::default()
        };
        assert_eq!(super::saved(text), Some(want));
        assert_eq!(super::saved(br#"{"theme": "dark",}"#), None);
    }

    /// There: `AppSettings::set` writes the file in this test.
    pub(super) struct Writes;
    impl gpui_kit::Global for Writes {}

    /// A slip in a settings file edited by hand, or a choice of a newer version: what is right in
    /// the file is still in it, or in one beside it, after the next change is saved.
    #[gpui_kit::test]
    fn a_damaged_settings_file_is_kept_aside(cx: &mut TestAppContext) {
        let path = super::file();
        assert!(path.starts_with(std::env::temp_dir()), "the real settings");
        let folder = path.parent().unwrap();
        std::fs::create_dir_all(folder).unwrap();
        cx.set_global(Writes);
        // (a name of its own each time: the files kept of those before stay)
        for (i, damage) in [
            r#""of_a_newer_version": 1, "theme": "dark""#,
            r#""recent_kept": -1, "theme": "dark""#,
            r#""on_launch": "of-a-newer-version", "theme": "dark""#,
            r#""theme": "dark","#,
        ]
        .into_iter()
        .enumerate()
        {
            let good = [
                format!(r#""hide_files": "*.{i}""#),
                format!(r#""ui_font_size": 1{i}.5"#),
            ];
            let text = format!("{{{}, {damage}}}", good.join(", "));
            std::fs::write(&path, &text).unwrap();
            cx.update(|cx| {
                crate::ui::init(cx);
                AppSettings::init(cx);
                AppSettings::set(cx, |s| s.show_hidden_files = true);
            });
            cx.run_until_parked();
            for good in good {
                let kept = std::fs::read_dir(folder)
                    .unwrap()
                    .flatten()
                    .any(|e| std::fs::read_to_string(e.path()).is_ok_and(|t| t.contains(&good)));
                assert!(kept, "{good} of {text} is in no file");
            }
            let now = std::fs::read_to_string(&path).unwrap();
            assert!(now.contains(r#""show_hidden_files": true"#), "{now}");
        }
        std::fs::remove_file(path).unwrap();
    }

    /// The app as AppSettings::init leaves it, with `s`.
    pub(in crate::ui::settings) fn started(s: AppSettings, cx: &mut TestAppContext) {
        cx.update(crate::ui::init);
        cx.update(|cx| {
            cx.set_global(s);
            AppSettings::apply(cx);
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn live_appearance_follows_system_and_respects_overrides(cx: &mut TestAppContext) {
        use gpui_kit::{AppContext, EmptyView, WindowAppearance, px};
        started(
            AppSettings {
                ui_font_size: 19.,
                ..Default::default()
            },
            cx,
        );
        cx.update(|cx| {
            AppSettings::watch_appearance(cx);
            AppSettings::sync_appearance(WindowAppearance::Dark, cx);
            assert!(cx.theme().is_dark() && beui::ActiveTheme::theme(cx).dark);
            assert_eq!(cx.theme().font_size, px(19.));
            gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(|_| EmptyView)).detach();
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(!cx.theme().is_dark(), "a new light window resyncs the app");
            for (choice, event, dark) in [
                ("dark", WindowAppearance::Light, true),
                ("light", WindowAppearance::Dark, false),
                ("system", WindowAppearance::Dark, true),
                ("system", WindowAppearance::Light, false),
            ] {
                AppSettings::set(cx, |s| s.theme = choice.into());
                AppSettings::sync_appearance(event, cx);
                assert_eq!(cx.theme().is_dark(), dark);
                assert_eq!(beui::ActiveTheme::theme(cx).dark, dark);
                assert_eq!(cx.theme().font_size, px(19.));
            }
        });
    }

    #[test]
    fn the_outline_lists_headings_down_to_its_depth() {
        let o = crate::document::outline(
            "\\section{A}\n\\subsection{B}\n\\subsubsection{C}\n\\paragraph{D}\n",
        );
        let titles = |d: OutlineDepth| {
            o.iter()
                .filter(|h| d.shows(h.depth))
                .map(|h| h.title.as_str())
                .collect::<String>()
        };
        assert_eq!(titles(OutlineDepth::Sections), "A");
        assert_eq!(titles(OutlineDepth::Subsections), "AB");
        assert_eq!(titles(OutlineDepth::Subsubsections), "ABC");
        assert_eq!(titles(OutlineDepth::Paragraphs), "ABCD");
    }

    #[test]
    fn a_reports_chapters_always_show_and_the_depth_counts_from_sections() {
        let o = crate::document::outline(
            "\\documentclass{report}\n\\begin{document}\n\\chapter{H}\n\\section{A}\n\\subsection{B}\n\\subsubsection{C}\n\\paragraph{D}\n",
        );
        let titles = |d: OutlineDepth| {
            o.iter()
                .filter(|h| d.shows(h.depth))
                .map(|h| h.title.as_str())
                .collect::<String>()
        };
        assert_eq!(titles(OutlineDepth::Sections), "HA");
        assert_eq!(titles(OutlineDepth::Subsections), "HAB");
        assert_eq!(titles(OutlineDepth::Subsubsections), "HABC");
        assert_eq!(titles(OutlineDepth::Paragraphs), "HABCD");
    }
}
