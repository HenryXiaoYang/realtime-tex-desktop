// The card a window shows what it is about on (the document, the settings), with round corners on
// the backdrop, and the split between it and the panel beside it.
use gpui_kit::base;
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::rc::Rc;

/// The corners of a card.
pub const CARD_RADIUS: f32 = 16.0;

/// Panels side by side on the backdrop: no line between them, a grip under the pointer.
pub fn bare_split(id: &'static str) -> base::ResizablePanelGroup {
    use base::ResizeHandleState::*;
    use beui::motion::{Transition, animated};
    base::h_resizable(id).with_handle_appearance(Rc::new(|handle, window, cx| {
        let shown = match handle.state() {
            Idle => 0.0,
            Hovered => 0.35,
            Pressed | Dragging => 0.7,
        };
        let shown = animated("grip", shown, Transition::CSS, window, cx);
        let grip = div()
            .flex_none()
            .ml(px(-1.0))
            .w(px(3.0))
            .h(px(32.0))
            .rounded_full()
            .bg(cx.theme().foreground.opacity(shown));
        Some(
            div()
                .flex_none()
                .w(px(1.0))
                .h_full()
                .flex()
                .items_center()
                .child(grip)
                .into_any_element(),
        )
    }))
}

/// Over a card's corners, what is drawn under them (a page scrolled into one) covered with the
/// backdrop, and the card's thin border. A layer that clips the card would cost a pass of the
/// whole window at each frame.
pub fn round_corners(backdrop: Hsla, border: Hsla) -> impl IntoElement {
    // a thick ring round each corner, of which only the corner's square shows
    const COVER: f32 = 8.0;
    let corner = |right: bool, bottom: bool| {
        let ring = div()
            .absolute()
            .size(px(2.0 * (CARD_RADIUS + COVER)))
            .border(px(COVER))
            .border_color(backdrop)
            .rounded(px(CARD_RADIUS + COVER));
        div()
            .absolute()
            .size(px(CARD_RADIUS))
            .overflow_hidden()
            .map(|d| if right { d.right_0() } else { d.left_0() })
            .map(|d| if bottom { d.bottom_0() } else { d.top_0() })
            .child(
                ring.map(|d| {
                    if right {
                        d.right(px(-COVER))
                    } else {
                        d.left(px(-COVER))
                    }
                })
                .map(|d| {
                    if bottom {
                        d.bottom(px(-COVER))
                    } else {
                        d.top(px(-COVER))
                    }
                }),
            )
    };
    div()
        .absolute()
        .inset_0()
        .children(
            [(false, false), (true, false), (false, true), (true, true)].map(|(r, b)| corner(r, b)),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .border_1()
                .border_color(border)
                .rounded(px(CARD_RADIUS)),
        )
}
