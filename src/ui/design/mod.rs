// Arc's design tokens (open-design's Arc design system, MIT) that a theme file does not hold:
// spacing, radii, the type roles, motion and shadows. Its colours are the themes'.
//
// The kit fills what it draws opaque and GPUI blurs nothing behind a surface, so a theme colour
// the kit paints (background, popover, muted, secondary, list, primary, inputs, dialogs, menus) is
// opaque: what Arc's frosted glass shows over the middle of the gradient. Only a surface the app
// paints straight onto the backdrop keeps Arc's alpha: the title, status and tab bars, the tabs,
// the sidebar and its hover; so do the borders and the hover and selection washes, which lie over
// whatever is under them.
#![allow(
    dead_code,
    reason = "the interface takes up the tokens over the Arc units; the last one drops this"
)]

use gpui_kit::{FontWeight, Styled, relative, rems};

/// The 4px scale.
pub mod space {
    use gpui_kit::{Pixels, px};

    pub const S4: Pixels = px(4.);
    pub const S8: Pixels = px(8.);
    pub const S12: Pixels = px(12.);
    pub const S16: Pixels = px(16.);
    pub const S24: Pixels = px(24.);
    pub const S32: Pixels = px(32.);
    pub const S48: Pixels = px(48.);
    pub const S64: Pixels = px(64.);
    /// Inside a pane or card.
    pub const PANE: Pixels = S24;
}

pub mod radius {
    use gpui_kit::{Pixels, px};

    pub const TAB: Pixels = px(8.);
    /// Buttons, controls and small cards: the theme's `radius`.
    pub const CONTROL: Pixels = px(12.);
    /// Inputs and the command bar.
    pub const INPUT: Pixels = px(14.);
    /// Panes and cards: the theme's `radius.lg`.
    pub const PANE: Pixels = px(16.);
    pub const PILL: Pixels = px(9999.);
}

/// The interface's family: the theme's `font.family`.
pub const SANS: &str = "Inter";
/// Code's: the theme's `mono_font.family`. Arc's Berkeley Mono is not free, and of its fallbacks
/// (ui-monospace, Menlo) a family name finds only Menlo on macOS: SF Mono is a hidden system font.
pub const MONO: &str = "Menlo";

/// Arc's type hierarchy in the product (its serif is for marketing only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextRole {
    /// Settings and the command bar's header.
    PageH1,
    PageH2,
    /// A tab's name in the sidebar.
    TabTitle,
    /// Settings prose and tooltips.
    Body,
    /// Metadata.
    Caption,
    Code,
}

/// A role's type, as Arc gives it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSpec {
    /// In px at the body size.
    pub size: f32,
    pub weight: FontWeight,
    /// A multiple of the size.
    pub line_height: f32,
    /// In em; GPUI's text has no letter spacing, so nothing applies it.
    pub tracking: f32,
}

impl TextRole {
    pub const fn spec(self) -> TextSpec {
        let (size, weight, line_height, tracking) = match self {
            TextRole::PageH1 => (32., FontWeight::BOLD, 1.2, -0.02),
            TextRole::PageH2 => (22., FontWeight::SEMIBOLD, 1.25, -0.01),
            TextRole::TabTitle => (13., FontWeight::MEDIUM, 1.3, -0.005),
            TextRole::Body => (15., FontWeight::NORMAL, 1.55, 0.),
            TextRole::Caption => (12., FontWeight::MEDIUM, 1.4, 0.01),
            TextRole::Code => (13., FontWeight::NORMAL, 1.5, 0.),
        };
        TextSpec {
            size,
            weight,
            line_height,
            tracking,
        }
    }
}

pub trait Typography: Styled + Sized {
    /// `role`'s size, weight and line height, Code in the mono family. The size is in rems of the
    /// body's, so the UI font size setting scales every role.
    fn text_role(self, role: TextRole) -> Self {
        let s = role.spec();
        let body = TextRole::Body.spec().size;
        let styled = self
            .text_size(rems(s.size / body))
            .font_weight(s.weight)
            .line_height(relative(s.line_height));
        match role {
            TextRole::Code => styled.font_family(MONO),
            _ => styled,
        }
    }
}

impl<E: Styled> Typography for E {}

pub mod motion {
    use gpui_kit::base::animation::cubic_bezier;
    use std::time::Duration;

    pub const HOVER: Duration = Duration::from_millis(200);
    /// A tab made or closed.
    pub const TAB: Duration = Duration::from_millis(320);
    /// A window or pane opening out.
    pub const EXPAND: Duration = Duration::from_millis(480);

    /// Arc's curve, CSS's cubic-bezier(0.32, 0.72, 0, 1): `t`, the time gone, to the progress.
    /// For `Animation::with_easing`.
    pub fn arc_ease(t: f32) -> f32 {
        cubic_bezier(0.32, 0.72, 0., 1.)(t)
    }
}

pub mod shadow {
    use gpui_kit::{BoxShadow, Hsla, black, px};

    /// A pane or card over the backdrop.
    pub fn pane() -> BoxShadow {
        BoxShadow::new(px(0.), px(8.), black().opacity(0.08)).blur_radius(px(32.))
    }

    /// A primary button, in the theme colour.
    pub fn primary(theme: Hsla) -> BoxShadow {
        BoxShadow::new(px(0.), px(4.), theme.opacity(0.3)).blur_radius(px(16.))
    }

    pub fn primary_hover(theme: Hsla) -> BoxShadow {
        BoxShadow::new(px(0.), px(8.), theme.opacity(0.4)).blur_radius(px(24.))
    }

    /// A focused control's ring, 4px out, in the theme colour.
    pub fn focus(theme: Hsla) -> BoxShadow {
        BoxShadow::new(px(0.), px(0.), theme.opacity(0.2)).spread_radius(px(4.))
    }
}

#[cfg(test)]
mod lever;

#[cfg(test)]
mod tests {
    use super::motion::arc_ease;

    /// The curve as CSS draws cubic-bezier(0.32, 0.72, 0, 1): from 0 to 1, never back, and its
    /// points where an f64 bisection of the CSS definition puts them.
    #[test]
    fn arc_ease_is_arcs_curve() {
        assert_eq!(arc_ease(0.), 0.);
        assert_eq!(arc_ease(1.), 1.);
        let mut last = 0.;
        for step in 0..=1000 {
            let y = arc_ease(step as f32 / 1000.);
            assert!(y >= last, "back at {step}: {y} < {last}");
            last = y;
        }
        for (t, y) in [
            (0.1, 0.269821),
            (0.25, 0.779131),
            (0.5, 0.954809),
            (0.75, 0.992349),
        ] {
            assert!(
                (arc_ease(t) - y).abs() < 1e-3,
                "{t}: {} not {y}",
                arc_ease(t)
            );
        }
    }
}
