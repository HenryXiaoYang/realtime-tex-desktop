// The design's primary button. Its gradient is the theme's: the theme file gives it to the kit's
// primary buttons (`button.primary.background`). Its shadow, in the theme colour, grows while the
// pointer is over it. The kit takes the button's hover style for its own, and its `on_hover` for
// the tooltip (a second one panics), so the pointer is followed here.
use super::shadow;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Disableable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    App, DispatchPhase, ElementId, MouseMoveEvent, ParentElement, Styled, Window, canvas,
};

/// Primary button `id`; disabled, it casts no shadow.
pub fn primary(
    id: impl Into<ElementId>,
    enabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> Button {
    let id = id.into();
    let hovered = window.use_keyed_state(id.clone(), cx, |_, _| false);
    let lift = match *hovered.read(cx) {
        true => shadow::primary_hover,
        false => shadow::primary,
    };
    let theme = cx.theme().primary;
    // shortcut: it follows the pointer over the label's box, not the button's padding at its
    // sides; until the kit lets a button's hover style grow
    let follow = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                let on = bounds.contains(&e.position);
                if phase == DispatchPhase::Capture && on != *hovered.read(cx) {
                    hovered.update(cx, |h, cx| {
                        *h = on;
                        cx.notify();
                    });
                }
            })
        },
    )
    .absolute()
    .size_full();
    Button::new(id)
        .primary()
        .disabled(!enabled)
        .when(enabled, |b| b.shadow(vec![lift(theme)]).child(follow))
}

#[cfg(test)]
mod tests {
    use super::primary;
    use crate::ui::settings::AppSettings;
    use crate::ui::{palette, themes};
    use gpui_kit::component::Root;
    use gpui_kit::{
        AppContext, Context, IntoElement, ParentElement, Render, TestAppContext, Window, div,
        linear_color_stop, linear_gradient,
    };

    struct Host;

    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().child(primary("go", true, window, cx).label("Go"))
        }
    }

    /// In Sunset, a primary button is painted with the theme's gradient, #FF7E5F to #FEB47B at
    /// 135°, as the theme file names it.
    #[gpui_kit::test]
    fn a_primary_button_is_the_themes_gradient(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            cx.set_global(AppSettings {
                theme: "light".into(),
                ..AppSettings::default()
            });
            themes::init(cx);
            AppSettings::apply(cx);
        });
        let (_, vcx) = cx.add_window_view(|window, cx| {
            let host = cx.new(|_| Host);
            Root::new(host, window, cx)
        });
        let stop = |hex| palette::hex_color(hex).unwrap();
        let sunset = linear_gradient(
            135.,
            linear_color_stop(stop("#FF7E5F"), 0.),
            linear_color_stop(stop("#FEB47B"), 1.),
        );
        let painted = vcx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window
                .painted_quads()
                .iter()
                .any(|q| q.background == sunset)
        });
        assert!(painted);
    }
}
