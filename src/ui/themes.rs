// The colours: beui's light and dark themes. gpui-kit's theme is made from them, so that what is
// still the kit's (the code editor, the file tree, split handles, scrollbars) looks the same.
use crate::ui::palette::{hex, readable_on};
use beui::Theme as Beui;
use gpui_kit::component::highlighter::{HighlightTheme, HighlightThemeStyle};
use gpui_kit::component::{Theme, ThemeConfig, ThemeMode};
use gpui_kit::{App, Hsla, SharedString};
use std::rc::Rc;

/// The corners of what the kit still draws: small controls, and panels.
const RADIUS: usize = 8;
const RADIUS_LG: usize = 16;

fn beui_theme(mode: ThemeMode) -> Beui {
    if mode.is_dark() {
        Beui::dark()
    } else {
        // its red is 3.9:1 as text, as under a field that is filled in wrong
        let t = Beui::light();
        Beui {
            destructive: readable_on(t.destructive, t.card, 4.5),
            ..t
        }
    }
}

/// beui's `t` as a theme of the kit's.
fn config(t: &Beui, mode: ThemeMode) -> ThemeConfig {
    let mut config = ThemeConfig::default();
    config.name = if t.dark { "beui Dark" } else { "beui Light" }.into();
    config.mode = mode;
    config.font_family = Some(beui::font::SANS.into());
    config.radius = Some(RADIUS);
    config.radius_lg = Some(RADIUS_LG);
    let c = &mut config.colors;
    let set = |v: Hsla| Some(SharedString::from(hex(v)));
    // colours that text is written in too, on the backdrop as on the card
    let text = |c: Hsla| set(readable_on(readable_on(c, t.card, 4.5), t.background, 4.5));
    c.background = set(t.background);
    c.foreground = set(t.foreground);
    c.border = set(t.border);
    c.input = set(t.border_strong);
    c.accent = set(t.foreground.opacity(0.06));
    c.accent_foreground = set(t.foreground);
    c.muted = set(t.muted);
    c.muted_foreground = set(t.muted_foreground);
    c.popover = set(t.popover);
    c.popover_foreground = set(t.popover_foreground);
    c.primary = set(t.primary);
    c.primary_hover = set(t.primary.opacity(0.9));
    c.primary_active = set(t.primary.opacity(0.8));
    c.primary_foreground = set(t.primary_foreground);
    c.secondary = set(t.secondary);
    c.secondary_hover = set(t.foreground.opacity(0.06));
    c.secondary_active = set(t.foreground.opacity(0.1));
    c.secondary_foreground = set(t.secondary_foreground);
    c.ring = set(t.foreground.opacity(0.4));
    c.selection = set(t.accent.opacity(0.3));
    c.caret = set(t.foreground);
    c.link = set(t.foreground);
    c.link_hover = set(t.muted_foreground);
    c.link_active = set(t.muted_foreground);
    c.danger = text(t.destructive);
    c.warning = text(t.warning);
    c.success = text(t.success);
    c.list = set(t.background);
    c.list_active = set(t.foreground.opacity(0.08));
    c.list_active_border = set(t.border_strong);
    c.list_hover = set(t.foreground.opacity(0.05));
    // the thumb alone, over what it scrolls
    c.scrollbar = set(gpui_kit::transparent_black());
    c.sidebar = set(t.card);
    c.sidebar_foreground = set(t.foreground);
    c.sidebar_border = set(t.border);
    c.sidebar_accent = set(t.foreground.opacity(0.06));
    c.sidebar_accent_foreground = set(t.foreground);
    c.title_bar = set(t.card);
    c.title_bar_border = set(t.border);
    c.window_border = set(t.border);
    // no track: left out, it is the background's colour and covers the edge of what scrolls
    c.scrollbar = set(t.foreground.opacity(0.0));
    c.scrollbar_thumb = set(t.foreground.opacity(0.25));
    c.scrollbar_thumb_hover = set(t.foreground.opacity(0.4));
    // the kit's syntax colours, the one that is too pale on beui's light background darkened
    let kit = if t.dark {
        HighlightTheme::default_dark()
    } else {
        HighlightTheme::default_light()
    };
    let mut style = HighlightThemeStyle::default();
    style.status = kit.style.status.clone();
    style.syntax = kit.style.syntax.clone();
    if let Some(attribute) = &mut style.syntax.attribute {
        attribute.color = attribute.color.map(|c| readable_on(c, t.background, 4.5));
    }
    config.highlight = Some(style);
    config
}

/// Both of beui's themes in the kit's slots, where a switch of mode takes them.
pub fn init(cx: &mut App) {
    let made = |mode| Rc::new(config(&beui_theme(mode), mode));
    Theme::update(cx, |t| {
        t.light_theme = made(ThemeMode::Light);
        t.dark_theme = made(ThemeMode::Dark);
    });
}

/// Light or dark, for beui and the kit alike.
pub fn change(mode: ThemeMode, cx: &mut App) {
    beui_theme(mode).set(cx);
    Theme::change(mode, None, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::palette::{self, contrast};

    /// Text reads 4.5:1 on what it is drawn on, in both themes, the source editor's syntax
    /// colours among it (a comment, meant to recede, 3:1).
    #[test]
    fn text_reads_in_both_themes() {
        let mut short = Vec::new();
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let mut t = Theme::default();
            t.apply_config(&Rc::new(config(&beui_theme(mode), mode)));
            let mut floor = |what: &str, fg: Hsla, bg: Hsla, least: f32| {
                let r = contrast(bg.blend(fg), bg);
                println!("{mode:?} {what}: {r:.2}:1");
                if r < least {
                    short.push(format!("{mode:?} {what}: {r:.2}:1"));
                }
            };
            for (on, bg) in [
                ("the card", t.background),
                ("the backdrop", palette::backdrop(&t)),
                ("a menu", t.popover),
            ] {
                floor(&format!("text on {on}"), t.foreground, bg, 4.5);
                floor(&format!("muted text on {on}"), t.muted_foreground, bg, 4.5);
            }
            for (on, bg) in [
                ("the card", t.background),
                ("the backdrop", palette::backdrop(&t)),
            ] {
                floor(&format!("an error on {on}"), t.danger, bg, 4.5);
                floor(&format!("a warning on {on}"), t.warning, bg, 4.5);
                floor(&format!("a success on {on}"), t.success, bg, 4.5);
            }
            let beui = beui_theme(mode);
            floor("a field's error", beui.destructive, t.background, 4.5);
            let tint = t.background.blend(beui.destructive.opacity(0.05));
            floor("an alert", t.danger, tint, 4.5);
            floor(
                "a lit button's text",
                t.foreground,
                t.background.blend(t.list_active),
                4.5,
            );
            floor(
                "a primary button's text",
                t.primary_foreground,
                t.primary,
                4.5,
            );
            let syntax = serde_json::to_value(&t.highlight_theme.style.syntax).unwrap();
            for (name, style) in syntax.as_object().unwrap() {
                if let Ok(color) = serde_json::from_value(style["color"].clone()) {
                    let least = if name.starts_with("comment") {
                        3.0
                    } else {
                        4.5
                    };
                    floor(&format!("syntax {name}"), color, t.background, least);
                }
            }
        }
        assert!(short.is_empty(), "{}", short.join("\n"));
    }
}
