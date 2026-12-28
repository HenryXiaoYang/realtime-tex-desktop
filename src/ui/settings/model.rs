// The settings themselves: their values and defaults, the JSON file they are kept in, and
// applying them to the app.
use crate::ui::palette;
use crate::ui::themes;
use gpui_kit::component::input::CursorBlink;
use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    /// "system", "light" or "dark".
    pub theme: String,
    /// The accent of settings files from before each theme had its own: read, carried to the
    /// chosen themes (`migrated`), never written.
    #[serde(skip_serializing)]
    pub accent: String,
    /// The theme in light mode and in dark mode, by name.
    pub light_theme: String,
    pub dark_theme: String,
    /// Colours changed from a theme's own: theme name to colour key (as theme files write it) to
    /// "#RRGGBB" or "#RRGGBBAA". The theme's accent is among them (`themes::ACCENT`); the others
    /// win over it.
    pub colors: BTreeMap<String, BTreeMap<String, String>>,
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
            accent: String::new(),
            light_theme: themes::DEFAULT_LIGHT.into(),
            dark_theme: themes::DEFAULT_DARK.into(),
            colors: BTreeMap::new(),
            ui_font_size: 16.0,
            dark_pages: true,
            cursor_blink: true,
            source_font_size: 13.0,
            source_font: String::new(),
            source_box_font: String::new(),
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

impl AppSettings {
    /// Read the saved settings (defaults when there are none) and apply them.
    pub fn init(cx: &mut App) {
        let s = std::fs::read_to_string(file())
            .ok()
            .and_then(|t| serde_json::from_str::<AppSettings>(&t).ok())
            .unwrap_or_default()
            .migrated();
        cx.set_global::<AppSettings>(s);
        themes::init(cx);
        if let Err(e) = ThemeRegistry::watch_dir(themes::dir(), cx, |_| {}) {
            eprintln!("the themes folder: {e}");
        }
        crate::ui::workspace::place_notifications(cx);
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
            Theme::change(mode, None, cx);
            Self::apply_typography(cx);
        }
    }

    /// A settings file from before each theme had its own accent: its accent becomes the chosen
    /// light and dark themes' own where they have none, so nothing on screen changes. Colours
    /// under keys renamed since take their new ones.
    fn migrated(mut self) -> Self {
        let accent = std::mem::take(&mut self.accent);
        if palette::hex_color(&accent).is_some() {
            for theme in [self.light_theme.clone(), self.dark_theme.clone()] {
                (self.colors.entry(theme).or_default())
                    .entry(themes::ACCENT.into())
                    .or_insert_with(|| accent.clone());
            }
        }
        for colors in self.colors.values_mut() {
            for (old, new) in themes::RENAMED {
                if let Some(c) = colors.remove(old) {
                    colors.entry(new.into()).or_insert(c);
                }
            }
        }
        self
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
        // tests change settings too: never the real file
        if !cfg!(test) {
            let _ = crate::engine::project::write(&path, s);
        }
        Self::apply(cx);
        cx.refresh_windows();
    }

    fn apply(cx: &mut App) {
        let s = Self::get(cx).clone();
        themes::install(cx);
        match s.theme.as_str() {
            "light" => Theme::change(ThemeMode::Light, None, cx),
            "dark" => Theme::change(ThemeMode::Dark, None, cx),
            _ => Theme::sync_system_appearance(None, cx),
        }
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
            "" => crate::ui::editor::MONO.into(),
            f => f.to_string().into(),
        }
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
    use crate::ui::palette;
    use crate::ui::themes;
    use gpui_kit::component::{
        ActiveTheme, Theme, ThemeConfig, ThemeMode, ThemeRegistry, ThemeSet,
    };
    use gpui_kit::{App, TestAppContext};
    use std::collections::BTreeMap;
    use std::rc::Rc;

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
            "source_font_size": 13.0, "source_box_font": "", "default_zoom": 90.0,
            "live_preview": true, "line_numbers": true, "soft_wrap": true, "autosave": true,
            "autosave_delay": 2.0, "open_after_export": false, "fast_budget_ms": 50.0,
            "picture_cache": true, "debug_dir": "", "rtex_path": "",
            "tex_bin": "/Library/TeX/texbin", "ribbon_collapsed": false,
            "inspector_closed": false, "tour_seen": true, "shortcuts": {}
        }"#;
        let s: AppSettings = serde_json::from_str(old).unwrap();
        assert_eq!(s.default_zoom, Zoom::Percent(90.0));
        assert_eq!((s.theme.as_str(), s.autosave_delay), ("dark", 2.0));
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
        assert!(s.accent.is_empty() && s.colors.is_empty());
        assert_eq!(
            (s.light_theme.as_str(), s.dark_theme.as_str()),
            (themes::DEFAULT_LIGHT, themes::DEFAULT_DARK)
        );
        // and what this version writes reads back the same
        let new = AppSettings {
            default_zoom: Zoom::FitWidth,
            on_launch: OnLaunch::Welcome,
            outline_depth: OutlineDepth::Paragraphs,
            dark_theme: "Nord".into(),
            colors: BTreeMap::from([(
                "Nord".to_string(),
                BTreeMap::from([
                    ("syntax.keyword".to_string(), "#FF000080".to_string()),
                    (themes::ACCENT.to_string(), "#7C4DDB".to_string()),
                ]),
            )]),
            ..s.clone()
        };
        let json = serde_json::to_string(&new).unwrap();
        assert!(json.contains(r#""default_zoom":null"#), "{json}");
        assert!(json.contains(r#""on_launch":"welcome""#), "{json}");
        assert!(
            serde_json::from_str::<serde_json::Value>(&json)
                .unwrap()
                .get("accent")
                .is_none()
        );
        assert_eq!(serde_json::from_str::<AppSettings>(&json).unwrap(), new);
        // with no accent of its own, reading it changes nothing
        assert_eq!(s.clone().migrated(), s);
    }

    /// A settings file from when the accent was one for all themes: the chosen light and dark
    /// themes each get it, unless they have their own; nothing else changes, and it is not
    /// written again. An empty or unreadable one changes nothing.
    #[test]
    fn an_old_accent_goes_to_the_chosen_themes() {
        let old = r##"{
            "accent": "#C93A85", "light_theme": "Solarized Light", "dark_theme": "Nord",
            "colors": {
                "Nord": {"accent": "#1E7F47", "background": "#000000"},
                "Gruvbox Dark": {"background": "#111111", "highlight.editor_background": "#222222"}
            }
        }"##;
        let s = serde_json::from_str::<AppSettings>(old).unwrap().migrated();
        let map = |pairs: &[(&str, &str)]| {
            (pairs.iter())
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<BTreeMap<_, _>>()
        };
        assert_eq!(
            s.colors,
            BTreeMap::from([
                ("Solarized Light".to_string(), map(&[("accent", "#C93A85")])),
                (
                    "Nord".to_string(),
                    map(&[("accent", "#1E7F47"), ("background", "#000000")])
                ),
                (
                    "Gruvbox Dark".to_string(),
                    map(&[
                        ("background", "#111111"),
                        ("highlight.editor.background", "#222222")
                    ])
                ),
            ])
        );
        let json = serde_json::to_string(&s).unwrap();
        assert!(
            serde_json::from_str::<serde_json::Value>(&json)
                .unwrap()
                .get("accent")
                .is_none()
        );
        // the themes chosen by default when the file names none
        let s = serde_json::from_str::<AppSettings>(r##"{"accent": "#7C4DDB"}"##)
            .unwrap()
            .migrated();
        assert_eq!(
            s.colors.keys().collect::<Vec<_>>(),
            [themes::DEFAULT_DARK, themes::DEFAULT_LIGHT]
        );
        for accent in ["", "blue"] {
            let file = format!(r#"{{"accent": "{accent}", "theme": "dark"}}"#);
            let s = serde_json::from_str::<AppSettings>(&file)
                .unwrap()
                .migrated();
            assert_eq!(
                s,
                AppSettings {
                    theme: "dark".into(),
                    // (it was never chosen)
                    spell_check: false,
                    ..AppSettings::default()
                }
            );
        }
    }

    /// Each theme has its own accent: it colours the theme at launch (an old settings file's,
    /// carried to both chosen themes) and on each change, a switch of mode (the system's too)
    /// keeps it, and changing the dark theme's leaves the light one's. None: the theme's own.
    #[gpui_kit::test]
    fn the_accent_belongs_to_its_theme(cx: &mut TestAppContext) {
        let hex = |c| palette::hex(c);
        let old = r##"{"theme": "light", "accent": "#C93A85"}"##;
        started(
            serde_json::from_str::<AppSettings>(old).unwrap().migrated(),
            cx,
        );
        let accent = |cx: &App| themes::page_color(themes::ACCENT, cx).map(palette::hex);
        cx.update(|cx| {
            assert_eq!(hex(cx.theme().primary), "#C93A85");
            AppSettings::set(cx, |s| s.theme = "dark".into());
            assert!(cx.theme().mode.is_dark());
            assert_eq!(hex(cx.theme().primary), "#C93A85");
            assert_ne!(hex(cx.theme().ring), "#86A1FF");
            // the dark theme's accent changed: the light one keeps its own
            set(themes::ACCENT, "#1E7F47", cx);
            assert_eq!(hex(cx.theme().primary), "#1E7F47");
            assert_eq!(accent(cx).as_deref(), Some("#1E7F47"));
            Theme::change(ThemeMode::Light, None, cx);
            assert_eq!(hex(cx.theme().primary), "#C93A85");
            Theme::change(ThemeMode::Dark, None, cx);
            assert_eq!(hex(cx.theme().primary), "#1E7F47");
            AppSettings::set(cx, |s| s.theme = "light".into());
            assert_eq!(hex(cx.theme().primary), "#C93A85");
            assert_eq!(accent(cx).as_deref(), Some("#C93A85"));
            // the theme's own: theme.json's light green and dark blue
            themes::set_color(themes::ACCENT, None, cx);
            assert_eq!(hex(cx.theme().primary), "#3D7A2E");
            assert_eq!(hex(cx.theme().ring), "#3D7A2E");
            assert_eq!(accent(cx), None);
            AppSettings::set(cx, |s| s.theme = "dark".into());
            assert_eq!(hex(cx.theme().primary), "#1E7F47");
            themes::set_color(themes::ACCENT, None, cx);
            assert_eq!(hex(cx.theme().primary), "#4A68E8");
            assert_eq!(hex(cx.theme().ring), "#86A1FF");
            assert_eq!(hex(cx.theme().link), "#86A1FF");
            assert!(AppSettings::get(cx).colors.is_empty());
            // a colour no one can read is the theme's own
            set(themes::ACCENT, "blue", cx);
            assert_eq!(hex(cx.theme().primary), "#4A68E8");
        });
        cx.run_until_parked();
    }

    /// The app as AppSettings::init leaves it, with `s`.
    pub(in crate::ui::settings) fn started(s: AppSettings, cx: &mut TestAppContext) {
        // the theme registry's observer in place, which puts back a theme it holds by name
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            cx.set_global(s);
            themes::init(cx);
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
            assert!(cx.theme().is_dark());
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
                assert_eq!(cx.theme().font_size, px(19.));
            }
        });
    }

    /// theme.json's theme `name`, as the registry reads it.
    fn theme_json(name: &str) -> ThemeConfig {
        let set: ThemeSet = serde_json::from_str(include_str!("../theme.json")).unwrap();
        set.themes.into_iter().find(|t| t.name == name).unwrap()
    }

    /// With nothing set, the colours on screen are theme.json's, in either mode.
    #[gpui_kit::test]
    fn no_colour_settings_is_theme_json(cx: &mut TestAppContext) {
        started(AppSettings::default(), cx);
        cx.update(|cx| {
            for (mode, name) in [
                (ThemeMode::Light, themes::DEFAULT_LIGHT),
                (ThemeMode::Dark, themes::DEFAULT_DARK),
            ] {
                Theme::change(mode, None, cx);
                let mut want = Theme::default();
                want.apply_config(&Rc::new(theme_json(name)));
                assert_eq!(cx.theme().colors, want.colors, "{name}");
            }
        });
    }

    pub(in crate::ui::settings) fn set(key: &str, value: &str, cx: &mut App) {
        themes::set_color(key, Some(value.into()), cx);
    }

    /// A colour changed in the dark theme is on screen at once, and stays through every switch of
    /// mode and every change to the registry (a theme file added): the registry's observer puts
    /// back a theme it holds by name, so a colour set on the theme on screen alone would be lost.
    #[gpui_kit::test]
    fn a_changed_colour_survives_a_switch_of_mode(cx: &mut TestAppContext) {
        started(
            AppSettings {
                theme: "dark".into(),
                ..AppSettings::default()
            },
            cx,
        );
        let hex = |c| palette::hex(c);
        cx.update(|cx| {
            set("tab.active.background", "#123456", cx);
            assert_eq!(hex(cx.theme().tab_active), "#123456");
            // the accent is under it
            set(themes::ACCENT, "#C93A85", cx);
            assert_eq!(hex(cx.theme().tab_active), "#123456");
            assert_eq!(hex(cx.theme().primary), "#C93A85");
            set("primary.background", "#00FF0080", cx);
            assert_eq!(hex(cx.theme().primary), "#00FF0080");
            // a selection stays faint enough to read through
            set("selection.background", "#FF0000", cx);
            assert_eq!(hex(cx.theme().selection), "#FF00004D");
            Theme::change(ThemeMode::Light, None, cx);
            Theme::change(ThemeMode::Dark, None, cx);
            assert_eq!(hex(cx.theme().tab_active), "#123456");
            ThemeRegistry::global_mut(cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(hex(cx.theme().tab_active), "#123456");
            assert_eq!(hex(cx.theme().primary), "#00FF0080");
            themes::set_color("tab.active.background", None, cx);
            assert_eq!(hex(cx.theme().tab_active), "#1D1E22");
        });
    }

    /// Colours are changed per theme: the dark theme's leave the light one as it is; another dark
    /// theme shows its own, and the first one's come back with it.
    #[gpui_kit::test]
    fn changed_colours_belong_to_their_theme(cx: &mut TestAppContext) {
        started(
            AppSettings {
                theme: "dark".into(),
                ..AppSettings::default()
            },
            cx,
        );
        let hex = |c| palette::hex(c);
        cx.update(|cx| {
            set("background", "#FF0000", cx);
            assert_eq!(hex(cx.theme().background), "#FF0000");
            assert!(AppSettings::get(cx).colors[themes::DEFAULT_DARK].contains_key("background"));
            AppSettings::set(cx, |s| s.theme = "light".into());
            assert_eq!(hex(cx.theme().background), "#FFFFFF");
            AppSettings::set(cx, |s| {
                s.theme = "dark".into();
                s.dark_theme = "Nord".into();
            });
            assert_eq!(hex(cx.theme().background), "#2E3440");
            assert_eq!(themes::active(cx).as_deref(), Some("Nord"));
            assert!(
                AppSettings::get(cx)
                    .colors
                    .contains_key(themes::DEFAULT_DARK)
            );
            AppSettings::set(cx, |s| s.dark_theme = themes::DEFAULT_DARK.into());
            assert_eq!(hex(cx.theme().background), "#FF0000");
            // a theme no longer there: the app's own
            AppSettings::set(cx, |s| s.dark_theme = "Gone".into());
            assert_eq!(themes::active(cx).as_deref(), Some(themes::DEFAULT_DARK));
        });
    }

    /// A syntax colour changed is the one the source editor's highlighter gives its tokens, the
    /// theme's weight and style kept.
    #[gpui_kit::test]
    fn a_changed_syntax_colour_reaches_the_highlighter(cx: &mut TestAppContext) {
        started(
            AppSettings {
                theme: "dark".into(),
                dark_theme: "Gruvbox Dark".into(),
                ..AppSettings::default()
            },
            cx,
        );
        cx.update(|cx| {
            let style = |name: &str, cx: &App| cx.theme().highlight_theme.style(name).unwrap();
            assert_eq!(palette::hex(style("keyword", cx).color.unwrap()), "#FB4934");
            set("syntax.keyword", "#00FF00", cx);
            set("syntax.function", "#0000FF", cx);
            assert_eq!(palette::hex(style("keyword", cx).color.unwrap()), "#00FF00");
            let function = style("function", cx);
            assert_eq!(palette::hex(function.color.unwrap()), "#0000FF");
            assert_eq!(function.font_weight, Some(gpui_kit::FontWeight::BOLD));
            // and what Settings shows
            assert_eq!(
                themes::shown(cx)["syntax.keyword"]
                    .map(palette::hex)
                    .as_deref(),
                Some("#00FF00")
            );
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
