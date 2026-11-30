// The design's surfaces, made of the tokens and the theme's colours: the backdrop every window is
// painted with, the cards and panes that lie over it, and the handles between them.
use super::{TextRole, Typography, motion, radius, shadow, space};
use crate::ui::themes;
use gpui_kit::base::{ResizeHandleRenderer, ResizeHandleState};
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    App, Axis, Background, FontWeight, IntoElement, ParentElement, Styled, div, linear_color_stop,
    linear_gradient, px,
};
use std::rc::Rc;

/// A window's backdrop: the theme's gradient at 135°, its start top left. The window stays
/// opaque: a Blurred one shows the desktop through what is translucent, and the text floors the
/// themes keep are measured on the gradient, not on the wallpaper.
pub fn backdrop(cx: &App) -> Background {
    let (start, end) = themes::gradient(cx);
    linear_gradient(
        135.,
        linear_color_stop(start, 0.),
        linear_color_stop(end, 1.),
    )
}

/// A resize handle between panes: nothing at rest, the gap between them showing where it is; under
/// the pointer, the kit's pill, longer as it is pressed and dragged, fading and growing over HOVER.
pub fn handle() -> ResizeHandleRenderer {
    Rc::new(|handle, window, cx| {
        let length = match handle.state() {
            ResizeHandleState::Idle => px(0.),
            ResizeHandleState::Hovered => px(20.),
            ResizeHandleState::Pressed => px(28.),
            ResizeHandleState::Dragging => px(44.),
        };
        let shown = if length > px(0.) { 1. } else { 0. };
        let length = motion::tween("pill-length", length, motion::HOVER, window, cx);
        let shown = motion::tween("pill-shown", shown, motion::HOVER, window, cx);
        let pill = div()
            .flex_none()
            .rounded(radius::PILL)
            .bg(cx.theme().muted_foreground.opacity(0.6 * shown));
        let (line, thick) = (px(1.), px(3.));
        let overhang = (line - thick) / 2.;
        let band = match handle.axis() {
            Axis::Horizontal => (div().w(line).h_full().flex().items_center())
                .when(length > px(0.), |d| {
                    d.child(pill.w(thick).h(length).ml(overhang))
                }),
            _ => (div().h(line).w_full().flex().justify_center()).when(length > px(0.), |d| {
                d.child(pill.h(thick).w(length).mt(overhang))
            }),
        };
        Some(band.flex_none().into_any_element())
    })
}

pub trait Surface: Styled + Sized {
    /// A card over the backdrop or the pages: a pane's radius, shadow and glass edge, on a fill of
    /// its own.
    fn card(self, cx: &App) -> Self {
        let (_, edge) = themes::glass(cx);
        self.rounded(radius::PANE)
            .border_1()
            .border_color(edge)
            .shadow(vec![shadow::pane()])
    }

    /// A pane: a card of the pane glass.
    fn pane(self, cx: &App) -> Self {
        let (glass, _) = themes::glass(cx);
        self.card(cx).bg(glass)
    }

    /// A tag or chip: the theme colour's wash under text in its readable form, fully round, 12px
    /// at 600.
    fn pill(self, cx: &App) -> Self {
        let t = cx.theme();
        (self.py(space::S4).px(px(10.)).rounded(radius::PILL))
            .bg(t.list_active)
            .text_color(t.link)
            .text_role(TextRole::Caption)
            .font_weight(FontWeight::SEMIBOLD)
    }
}

impl<E: Styled> Surface for E {}

#[cfg(test)]
mod tests {
    use crate::ui::projects::Projects;
    use crate::ui::settings::AppSettings;
    use crate::ui::workspace::{Workspace, open_settings};
    use crate::ui::{about, palette, tex_setup, welcome};
    use gpui_kit::{
        AppContext, TestAppContext, WindowBounds, WindowOptions, linear_color_stop,
        linear_gradient, px, size,
    };

    /// Each window, the project's and the four others, is painted edge to edge with the theme's
    /// gradient.
    #[gpui_kit::test]
    fn every_window_lies_on_the_themes_gradient(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-backdrop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notes.txt"), "notes").unwrap();
        cx.update(|cx| {
            crate::ui::start_app(
                AppSettings {
                    theme: "light".into(),
                    ..AppSettings::default()
                },
                cx,
            );
            cx.set_global(Projects::default());
            welcome::open_window(cx);
            about::open_about(cx);
            tex_setup::open_tex_setup(cx);
            open_settings(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::centered(size(px(1000.), px(700.)), cx)),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Workspace::new(dir.clone(), Some("notes.txt".into()), window, cx))
            })
            .unwrap();
        });
        cx.run_until_parked();
        let stop = |hex| palette::hex_color(hex).unwrap();
        let sunset = linear_gradient(
            135.,
            linear_color_stop(stop("#FF7E5F"), 0.),
            linear_color_stop(stop("#FEB47B"), 1.),
        );
        let windows = cx.update(|cx| cx.windows());
        assert_eq!(windows.len(), 5);
        for w in windows {
            let covered = cx
                .update_window(w, |_, window, cx| {
                    window.draw(cx).clear(cx);
                    let full = window.viewport_size().scale(window.scale_factor());
                    (window.painted_quads().iter())
                        .any(|q| q.background == sunset && q.bounds.size == full)
                })
                .unwrap();
            assert!(covered, "{w:?} has no backdrop");
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
