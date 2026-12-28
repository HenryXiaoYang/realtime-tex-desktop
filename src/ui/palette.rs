// The editor's colours. The marks it draws on the typeset pages (the selected block, the insert
// line, the text selection, find matches, the source box) take their hue from beui's accent and
// warning, made to stand out from the paper they sit on, white or dark. And the surfaces the pages
// lie in.
use crate::render::DARK;
use crate::ui::settings::AppSettings;
use gpui_kit::component::{ActiveTheme, Theme};
use gpui_kit::{App, Hsla, rgb};

/// The window behind its panels: the project panel and the bars lie on it, the document on a
/// rounded card over it.
pub fn backdrop(theme: &Theme) -> Hsla {
    theme.sidebar
}

/// The desk the pages lie on: darker than white paper in the light, lighter than black in the
/// dark.
pub fn desk(theme: &Theme) -> Hsla {
    if theme.mode.is_dark() {
        theme.background
    } else {
        theme.muted
    }
}

/// Pages on dark paper: the dark theme, unless the settings keep pages white.
pub fn dark_pages(cx: &App) -> bool {
    cx.theme().mode.is_dark() && AppSettings::get(cx).dark_pages
}

/// Paper, as the renderer draws it.
pub fn paper(dark: bool) -> Hsla {
    from_rgb8(if dark { DARK.paper } else { [255; 3] })
}

/// Ink on that paper, as the renderer draws text.
pub fn ink(dark: bool) -> Hsla {
    from_rgb8(if dark { DARK.ink } else { [0; 3] })
}

/// What to do in an empty place on that paper: pale, but read.
pub fn hint(dark: bool) -> Hsla {
    readable_on(rgb(0x8a8a8a).into(), paper(dark), 4.5)
}

fn from_rgb8([r, g, b]: [u8; 3]) -> Hsla {
    rgb(u32::from_be_bytes([0, r, g, b])).into()
}

/// What the editor draws over the pages.
pub struct Marks {
    /// The selected block's outline, the insert line, the source box's frame.
    pub accent: Hsla,
    /// An icon on the accent.
    pub on_accent: Hsla,
    /// Under selected text.
    pub text_selection: Hsla,
    /// Under the find match at hand, and under the others.
    pub match_current: Hsla,
    pub match_other: Hsla,
}

/// The marks for pages on `dark` paper: beui's accent at a lightness that stands 3:1 from the paper
/// (WCAG's floor for marks and controls), and its warning for find, as a highlighter's.
pub fn marks(dark: bool, cx: &App) -> Marks {
    let theme = beui::ActiveTheme::theme(cx);
    let paper = paper(dark);
    let accent = readable_on(theme.accent, paper, 3.0);
    let white: Hsla = rgb(0xffffff).into();
    let black: Hsla = rgb(0x000000).into();
    Marks {
        accent,
        on_accent: if contrast(white, accent) >= contrast(black, accent) {
            white
        } else {
            black
        },
        // (dark paper needs more of it)
        text_selection: accent.opacity(cover(
            accent,
            paper,
            ink(dark),
            if dark { 0.6 } else { 0.4 },
        )),
        match_current: theme
            .warning
            .opacity(cover(theme.warning, paper, ink(dark), 0.6)),
        match_other: theme.warning.opacity(0.28),
    }
}

/// How much of `c`, at most `most`, lies over text: less where the text, which it tints as well as
/// the paper, would read under 4.5:1.
fn cover(c: Hsla, paper: Hsla, ink: Hsla, most: f32) -> f32 {
    let mut a = most;
    while a > 0.2 && contrast(ink.blend(c.alpha(a)), paper.blend(c.alpha(a))) < 4.5 {
        a -= 0.05;
    }
    a
}

/// The source box's background and text over `dark` paper: a step off the paper.
pub fn source_box(dark: bool) -> (Hsla, Hsla) {
    let (bg, fg) = if dark {
        (0x262626, 0xe6e6e6)
    } else {
        (0xebebeb, 0x1f1f1f)
    };
    (rgb(bg).into(), rgb(fg).into())
}

/// WCAG relative luminance.
fn luminance(c: Hsla) -> f32 {
    let c = c.to_rgb();
    let f = |v: f32| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
}

/// The WCAG contrast ratio of two colours.
pub(crate) fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `c` darkened (on light `bg`) or lightened (on dark) until it stands `ratio` from `bg`.
pub fn readable_on(c: Hsla, bg: Hsla, ratio: f32) -> Hsla {
    let darken = luminance(bg) > 0.5;
    let mut c = c;
    while contrast(c, bg) < ratio && (darken && c.l > 0.0 || !darken && c.l < 1.0) {
        c.l = (c.l + if darken { -0.02 } else { 0.02 }).clamp(0.0, 1.0);
    }
    c
}

/// `c` as a theme names it: #RRGGBB, or #RRGGBBAA when translucent.
pub fn hex(c: Hsla) -> String {
    let c = c.to_rgb();
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (r, g, b, a) = (byte(c.r), byte(c.g), byte(c.b), byte(c.a));
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

#[cfg(test)]
mod tests {
    use super::{contrast, cover, ink, paper, readable_on};
    use gpui_kit::{Hsla, rgb};

    #[test]
    fn marks_read_on_either_paper() {
        let (white, black): (Hsla, Hsla) = (rgb(0xffffff).into(), rgb(0x000000).into());
        assert!((contrast(white, black) - 21.0).abs() < 0.1);
        // the light theme's selection blue is too pale on white; the dark theme's too deep on black
        for c in [0x55a0fc, 0x1d4ed8, 0xfde047] {
            let c: Hsla = rgb(c).into();
            assert!(contrast(readable_on(c, white, 3.0), white) >= 3.0);
            assert!(contrast(readable_on(c, black, 3.0), black) >= 3.0);
        }
        // a selection fill shows on either paper: the accent blended over it
        let blend = |c: Hsla, a: f32, bg: Hsla| {
            let (c, bg) = (c.to_rgb(), bg.to_rgb());
            let mix = |x: f32, y: f32| x * a + y * (1.0 - a);
            let r = gpui_kit::Rgba {
                r: mix(c.r, bg.r),
                g: mix(c.g, bg.g),
                b: mix(c.b, bg.b),
                a: 1.0,
            };
            Hsla::from(r)
        };
        // over the app's own ink and paper: the selection stands 1.5:1 from the paper, the find
        // match at hand 1.4:1, and the text under them reads
        for (theme, dark) in [(beui::Theme::light(), false), (beui::Theme::dark(), true)] {
            let (paper, ink) = (paper(dark), ink(dark));
            let accent = readable_on(theme.accent, paper, 3.0);
            let most = if dark { 0.6 } else { 0.4 };
            for (c, most, stands) in [(accent, most, 1.5), (theme.warning, 0.6, 1.4)] {
                let a = cover(c, paper, ink, most);
                let (fill, text) = (blend(c, a, paper), blend(c, a, ink));
                assert!(contrast(fill, paper) >= stands, "{}", contrast(fill, paper));
                assert!(contrast(text, fill) >= 4.5, "{}", contrast(text, fill));
            }
        }
        // a colour that already reads stays as it is
        let ok: Hsla = rgb(0x1d4ed8).into();
        assert_eq!(readable_on(ok, white, 3.0), ok);
    }
}
