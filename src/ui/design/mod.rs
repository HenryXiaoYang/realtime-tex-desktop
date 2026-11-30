// The design system's tokens that a theme file does not hold: spacing, radii, the type roles,
// motion and shadows, and the surfaces made of them. Its colours are the themes', made by
// scripts/themes/design.py, the backdrop's gradient and the pane glass among them
// (themes::gradient, themes::glass).
//
// The kit fills what it draws opaque and GPUI blurs nothing behind a surface, so a theme colour
// the kit paints (background, popover, muted, secondary, list, primary, inputs, dialogs, menus) is
// opaque: what the design's frosted glass shows over the middle of the gradient. Only a surface
// the app paints straight onto the backdrop keeps the design's alpha: the title, status and tab
// bars, the tabs, the sidebar and its hover; so do the borders and the hover and selected-row
// washes, which lie over whatever is under them.
#![allow(
    dead_code,
    reason = "the interface takes up the tokens over the design units; the last one drops this"
)]

use gpui_kit::{FontWeight, Styled, TextSystem, relative, rems};
use std::borrow::Cow;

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
    /// The backdrop between the panes of a window, and round them.
    pub const FRAME: Pixels = S8;
}

/// The sidebar's widths.
pub mod sidebar {
    use gpui_kit::{Pixels, px};

    pub const WIDTH: Pixels = px(240.);
    /// Folded to a rail of icons.
    pub const RAIL: Pixels = px(56.);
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
/// Code's: the theme's `mono_font.family`. The design's Berkeley Mono is not free, and of its
/// fallbacks (ui-monospace, Menlo) a family name finds only Menlo on macOS: SF Mono is a hidden
/// system font.
pub const MONO: &str = "Menlo";

/// Inter 4.1 (rsms/inter, OFL-1.1) at the roles' weights, 400 to 700: few Macs have it installed.
const INTER: [&[u8]; 4] = [
    include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Bold.ttf"),
];

/// Inter in the text system every window draws with.
pub fn add_fonts(ts: &TextSystem) -> anyhow::Result<()> {
    ts.add_fonts(INTER.iter().map(|f| Cow::Borrowed(*f)).collect())
}

/// The design's type hierarchy in the product (its serif is for marketing only).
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

/// A role's type, as the design gives it.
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

    /// The design's curve, CSS's cubic-bezier(0.32, 0.72, 0, 1): `t`, the time gone, to the
    /// progress. For `Animation::with_easing`.
    pub fn ease(t: f32) -> f32 {
        cubic_bezier(0.32, 0.72, 0., 1.)(t)
    }
}

pub mod shadow {
    use gpui_kit::{BoxShadow, Hsla, black, px};

    /// A pane or card over the backdrop.
    pub fn pane() -> BoxShadow {
        BoxShadow::new(px(0.), px(8.), black().opacity(0.08)).blur_radius(px(32.))
    }

    /// The sidebar's active tab: the pane's, at a tab's scale.
    pub fn tab() -> BoxShadow {
        BoxShadow::new(px(0.), px(2.), black().opacity(0.08)).blur_radius(px(8.))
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

mod button;
mod surface;
pub use button::primary;
pub use surface::{Surface, backdrop, handle};

#[cfg(test)]
mod lever;

#[cfg(test)]
mod tests {
    use super::motion::ease;

    /// Once added, Inter, the themes' family, is a font of its own in the text system (not a
    /// fallback for a family it lacks), with a face at each weight.
    #[cfg(target_os = "macos")]
    #[test]
    fn inter_is_registered() {
        use super::{SANS, add_fonts};
        use gpui_kit::{Font, FontWeight, TextSystem, font};
        use std::collections::HashSet;
        use std::sync::Arc;
        let ts = TextSystem::new(Arc::new(gpui_apple::AppleTextSystem::new()));
        add_fonts(&ts).unwrap();
        assert!(ts.all_font_names().iter().any(|n| n == SANS));
        let weights = [
            FontWeight::NORMAL,
            FontWeight::MEDIUM,
            FontWeight::SEMIBOLD,
            FontWeight::BOLD,
        ];
        let faces: HashSet<_> = (weights.into_iter())
            .map(|weight| {
                let inter = Font {
                    weight,
                    ..font(SANS)
                };
                let id = ts.resolve_font(&inter);
                assert_eq!(ts.get_font_for_id(id), Some(inter), "{weight:?}");
                id
            })
            .collect();
        assert_eq!(faces.len(), weights.len());
    }

    /// The curve as CSS draws cubic-bezier(0.32, 0.72, 0, 1): from 0 to 1, never back, and its
    /// points where an f64 bisection of the CSS definition puts them.
    #[test]
    fn ease_is_the_designs_curve() {
        assert_eq!(ease(0.), 0.);
        assert_eq!(ease(1.), 1.);
        let mut last = 0.;
        for step in 0..=1000 {
            let y = ease(step as f32 / 1000.);
            assert!(y >= last, "back at {step}: {y} < {last}");
            last = y;
        }
        for (t, y) in [
            (0.1, 0.269821),
            (0.25, 0.779131),
            (0.5, 0.954809),
            (0.75, 0.992349),
        ] {
            assert!((ease(t) - y).abs() < 1e-3, "{t}: {} not {y}", ease(t));
        }
    }
}
