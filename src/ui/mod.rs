// The window: the workspace around the open files, each file's editor, and the settings.
pub mod about;
pub mod actions;
pub mod app_icon;
pub mod card;
pub mod controls;
pub mod dialog;
pub mod editor;
pub mod keymap;
pub mod palette;
pub mod projects;
pub mod saved_blocks;
pub mod settings;
pub mod tab;
pub mod table_size;
pub mod terminal;
pub mod tex_setup;
pub mod themes;
pub mod unsaved;
pub mod welcome;
pub mod workspace;

use gpui_kit::{App, TextSystem, font, px};
use std::borrow::Cow;

/// The kit and beui ready, before any window: beui's fonts and the terminal's, and beui's colours
/// for both.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    beui::init(cx);
    let fonts = [
        include_bytes!("../../assets/fonts/MapleMonoNormalNL-Regular.ttf").as_slice(),
        include_bytes!("../../assets/fonts/MapleMonoNormalNL-Bold.ttf"),
        include_bytes!("../../assets/fonts/MapleMonoNormalNL-Italic.ttf"),
        include_bytes!("../../assets/fonts/MapleMonoNormalNL-BoldItalic.ttf"),
        include_bytes!("../../assets/fonts/MapleMonoNormalNL-NF-Regular.ttf"),
    ];
    cx.text_system()
        .add_fonts(fonts.map(Cow::Borrowed).into())
        .expect("the terminal's fonts are valid");
    tab::init(cx);
    themes::init(cx);
    let mode = gpui_kit::component::Theme::global(cx).mode;
    themes::change(mode, cx);
    // a test's clock stands still: what moves is drawn where it ends
    #[cfg(test)]
    cx.set_reduce_motion(true);
}

/// The keys that stay as they are, of the terminal, the project panel's lists and the pages. Before
/// `keymap::bind_all`: of two bindings the later one wins.
pub fn bind_keys(cx: &mut App) {
    terminal::bind_keys(cx);
    workspace::bind_row_keys(cx);
    editor::bind_keys(cx);
}

/// A path in the project written with `/`, as TeX writes it and as tab and file-tree ids are kept,
/// on Windows too.
pub fn slashed(rel: &std::path::Path) -> String {
    rel.iter()
        .map(|c| c.to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The font of code, and of source where the settings name no other.
pub const MONO: &str = "Menlo";

/// The font of the terminal where the settings name no other: `init` registers it.
pub const TERMINAL_FONT: &str = "Maple Mono Normal NL";

/// The icons of the terminal's font, in a font apart: they are the same in each style, and each
/// style's file would be 2 MB larger with them.
pub const TERMINAL_ICONS: &str = "Maple Mono Normal NL NF";

/// The installed font families, sorted, for the font menus. Listing them costs CoreText some 55 ms
/// and showing each in its face loads it (about 140 ms for all, the first time): done once, off
/// the main thread, at launch, so the menu opens at once.
static FONT_NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

fn list_fonts(ts: &TextSystem) -> Vec<String> {
    let mut names = ts.all_font_names();
    names.sort();
    names.dedup();
    names.retain(|n| !n.starts_with('.') && n != TERMINAL_ICONS);
    names
}

/// The font list read, and every face loaded, in the background.
pub fn warm_fonts(cx: &App) {
    let ts = cx.text_system().clone();
    cx.background_executor()
        .spawn(async move {
            let names = FONT_NAMES.get_or_init(|| list_fonts(&ts));
            for n in names {
                let id = ts.resolve_font(&font(n.clone()));
                let _ = ts.advance(id, px(13.0), 'A');
            }
        })
        .detach();
}

/// The installed families (listed now if the background has not yet).
pub fn font_names(cx: &App) -> &'static [String] {
    FONT_NAMES.get_or_init(|| list_fonts(cx.text_system()))
}

/// What a file error means, in a sentence a person reads in a notification: the common ones in
/// plain words, the rest as the system says them.
pub fn plain_error(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match e.kind() {
        PermissionDenied => "You don’t have permission to change this file or its folder".into(),
        StorageFull => "The disk is full".into(),
        ReadOnlyFilesystem => "The disk is read-only".into(),
        NotFound => "The file or its folder is no longer there".into(),
        AlreadyExists => "Something with that name is already there".into(),
        // reading a file that is not UTF-8 (GBK, Latin-1…): LuaLaTeX reads UTF-8 only
        InvalidData => {
            "The file is not UTF-8 text: save it again as UTF-8 (LuaLaTeX reads nothing else)"
                .into()
        }
        _ => {
            // "Operation timed out (os error 60)": the code means nothing to a person
            let s = e.to_string();
            s.split(" (os error").next().unwrap_or(&s).to_string()
        }
    }
}

/// How many of something there are: "1 line", "2 lines".
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `text` cut to `max` characters (not bytes: CJK and emoji are safe), with an ellipsis.
pub fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_string(),
    }
}

/// What the file manager is called here.
pub const REVEAL: &str = if cfg!(target_os = "macos") {
    "Reveal in Finder"
} else if cfg!(windows) {
    "Show in Explorer"
} else {
    "Show in File Manager"
};

/// `text` with its Mac shortcuts (⌘⇧R) as Windows and Linux write them (Ctrl+Shift+R).
pub fn keys_in(text: &str) -> String {
    if cfg!(target_os = "macos") {
        return text.to_string();
    }
    keys_off_mac(text)
}

fn keys_off_mac(text: &str) -> String {
    const MODS: &str = "⌃⌥⇧⌘";
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if !MODS.contains(c) {
            out.push(c);
            continue;
        }
        let mut mods = vec![c];
        while let Some(m) = chars.next_if(|m| MODS.contains(*m)) {
            mods.push(m);
        }
        for (of, name) in [("⌃⌘", "Ctrl+"), ("⌥", "Alt+"), ("⇧", "Shift+")] {
            if mods.iter().any(|m| of.contains(*m)) {
                out.push_str(name);
            }
        }
        // (⌥-click is Alt+click)
        let mut ahead = chars.clone();
        if ahead.next() == Some('-') && ahead.next().is_some_and(char::is_alphabetic) {
            chars.next();
        }
        match chars.next() {
            Some('⌫') => out.push_str("Backspace"),
            Some('↩') => out.push_str("Enter"),
            Some(k) => out.push(k),
            None => {}
        }
    }
    out
}

/// A tooltip as a name: without its shortcut, `Bold (⌘B)` is `Bold`.
fn spoken(tip: &str) -> String {
    tip.split(" (").next().unwrap_or(tip).trim().to_string()
}

/// `check` with the Mac's own text system, where a font draws or falls back as in the app.
#[cfg(all(test, target_os = "macos"))]
pub fn with_mac_fonts(check: fn(&mut App)) {
    let run = move |dispatcher, _| {
        let text = std::sync::Arc::new(gpui_platform_apple::AppleTextSystem::new());
        let cx = gpui_kit::TestAppContext::build_with_text_system(dispatcher, None, text);
        cx.update(|cx| {
            init(cx);
            check(cx);
        });
    };
    gpui_kit::run_test(1, &[], 0, &mut { run }, None);
}

#[cfg(test)]
mod tests {
    /// Each glyph is as wide as the others, in a face of its own for each style, not GPUI's
    /// fallback.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_terminals_font_comes_with_the_app() {
        use super::{TERMINAL_FONT, TERMINAL_ICONS};
        use gpui_kit::{font, px};
        super::with_mac_fonts(|cx| {
            let ts = cx.text_system();
            let listed = super::list_fonts(ts);
            assert!(listed.iter().any(|n| n == TERMINAL_FONT));
            assert!(!listed.iter().any(|n| n == TERMINAL_ICONS));
            let plain = font(TERMINAL_FONT);
            let (bold, italic) = (plain.clone().bold(), plain.clone().italic());
            let faces = [plain, bold.clone(), italic, bold.italic()].map(|face| {
                let id = ts.resolve_font(&face);
                assert_eq!(ts.get_font_for_id(id), Some(face));
                id
            });
            let apart = std::collections::HashSet::from(faces);
            assert_eq!(apart.len(), 4, "a style has no face of its own");
            let wide = |id, c| ts.advance(id, px(13.0), c).unwrap().width;
            for id in faces {
                for c in "Mi─█".chars() {
                    assert_eq!(wide(id, c), wide(faces[0], 'M'), "{c:?} in {id:?}");
                }
            }
            let icons = ts.resolve_font(&font(TERMINAL_ICONS));
            assert_eq!(wide(icons, '\u{f07b}'), wide(faces[0], 'M'));
        });
    }

    #[test]
    fn shortcuts_read_as_the_platform_writes_them() {
        assert_eq!(
            super::keys_off_mac("Recompile (⌘⇧R), then ⌥⌘\\ or ⌘⌫"),
            "Recompile (Ctrl+Shift+R), then Ctrl+Alt+\\ or Ctrl+Backspace"
        );
        assert_eq!(
            super::keys_off_mac("Smaller (⌘-), above (⌥-click)"),
            "Smaller (Ctrl+-), above (Alt+click)"
        );
    }

    #[test]
    fn errors_read_as_sentences() {
        use std::io::{Error, ErrorKind};
        let denied = Error::from(ErrorKind::PermissionDenied);
        assert_eq!(
            super::plain_error(&denied),
            "You don’t have permission to change this file or its folder"
        );
        let other = Error::from_raw_os_error(60);
        assert!(
            !super::plain_error(&other).contains("os error"),
            "{}",
            super::plain_error(&other)
        );
        assert_eq!(super::clip("短い文字列です", 3), "短い文…");
        assert_eq!(super::clip("short", 10), "short");
    }

    #[test]
    fn a_file_that_is_not_utf8_says_so() {
        let dir = std::env::temp_dir().join(format!("rtd-utf8-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("old.tex");
        std::fs::write(&f, [0xc4, 0xe3, 0xba, 0xc3]).unwrap(); // “你好” in GBK
        let e = std::fs::read_to_string(&f).unwrap_err();
        assert!(super::plain_error(&e).contains("not UTF-8"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tooltips_name_without_their_shortcuts() {
        assert_eq!(super::spoken("Bold (⌘B)"), "Bold");
        assert_eq!(super::spoken("Hide the sidebar (⌘⌥\\)"), "Hide the sidebar");
        assert_eq!(super::spoken("Text colour"), "Text colour");
    }
}
