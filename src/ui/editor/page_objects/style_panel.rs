//! In-flow controls for the selected line. The parent places the toolbar.
use super::*;

pub(super) const WIDTH: f32 = 252.;
pub(super) const HEIGHT: f32 = 116.;

const COLORS: [(&str, u32); 8] = [
    ("Black", 0x000000),
    ("Slate", 0x64748b),
    ("Red", 0xdc2626),
    ("Orange", 0xea580c),
    ("Green", 0x15803d),
    ("Blue", 0x2563eb),
    ("Violet", 0x7c3aed),
    ("White", 0xffffff),
];

fn control(
    o: &Object,
    cx: &mut Context<Doc>,
    id: impl Into<ElementId>,
    width: f32,
    edit: impl Fn(&mut Object, &ClickEvent) + 'static,
) -> Button {
    let original = o.clone();
    Button::new(id)
        .ghost()
        .xsmall()
        .w(px(width))
        .p_0()
        .rounded(px(5.))
        .text_size(px(12.))
        .on_click(cx.listener(move |doc, event, _, cx| {
            cx.stop_propagation();
            let mut updated = original.clone();
            edit(&mut updated, event);
            if updated != original {
                doc.write_object(updated, None, cx);
            }
        }))
}

// Use a constant weight and ink here so even a thin white stroke has legible controls.
fn sample(width: f32, pattern: u8, tips: u8, ink: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(6. + y));
            let mut path = PathBuilder::stroke(px(1.7));
            if let PathStyle::Stroke(style) = &mut path.style {
                style.line_cap = LineCap::Round;
            }
            path = match pattern {
                1 => path.dash_array(&[px(6.), px(5.)]),
                2 => path.dash_array(&[px(0.1), px(4.7)]),
                3 => path.dash_array(&[px(6.), px(4.), px(0.1), px(3.9)]),
                _ => path,
            };
            path.move_to(at(1., 0.));
            path.line_to(at(width - 1., 0.));
            let mut tip = |x, dx| {
                path.move_to(at(x + dx, -4.));
                path.line_to(at(x, 0.));
                path.line_to(at(x + dx, 4.));
            };
            if matches!(tips, 2 | 3) {
                tip(1., 5.);
            }
            if matches!(tips, 1 | 2) {
                tip(width - 1., -5.);
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        },
    )
    .w(px(width))
    .h(px(12.))
}

pub(super) fn panel(o: &Object, cx: &mut Context<Doc>) -> AnyElement {
    let theme = cx.theme().clone();
    // Each row has a 48 px label and 192 px of controls.
    let row = |label: &'static str| {
        div().flex().items_center().flex_none().h(px(24.)).child(
            div()
                .w(px(48.))
                .flex_none()
                .text_color(theme.muted_foreground)
                .child(label),
        )
    };
    let width = o.style.width;
    let bp = |w: u8| format!("{}.{} bp", w / 10, w % 10);
    let mut weight = row("Weight")
        .child(
            control(o, cx, "line-thinner", 24., |o, event| {
                let step = if event.modifiers().shift { 10 } else { 1 };
                o.style.width = o.style.width.saturating_sub(step).max(3);
            })
            .disabled(width == 3)
            .tip("Decrease by 0.1 bp · Shift for 1 bp")
            .label("−"),
        )
        .child(
            div()
                .flex()
                .justify_center()
                .w(px(48.))
                .flex_none()
                .child(bp(width)),
        )
        .child(
            control(o, cx, "line-thicker", 24., |o, event| {
                let step = if event.modifiers().shift { 10 } else { 1 };
                o.style.width = (o.style.width + step).min(100);
            })
            .disabled(width == 100)
            .tip("Increase by 0.1 bp · Shift for 1 bp")
            .label("+"),
        );
    for w in [5, 13, 30, 60] {
        weight = weight.child(
            control(o, cx, ("line-weight", w as usize), 24., move |o, _| {
                o.style.width = w;
            })
            .tip(bp(w))
            .selected(width == w)
            .child(
                div()
                    .w(px(16.))
                    .h(px((f32::from(w) / 8.).max(1.)))
                    .rounded_full()
                    .bg(theme.foreground),
            ),
        );
    }

    let mut colors = row("Color");
    for (name, color) in COLORS {
        let on = o.style.color == color;
        colors = colors.child(
            control(o, cx, ("line-color", color as usize), 24., move |o, _| {
                o.style.color = color;
            })
            .tip(format!("{name} · #{color:06X}"))
            .selected(on)
            .rounded_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(22.))
                    .rounded_full()
                    .when(on, |d| d.border_2().border_color(theme.primary))
                    .child(
                        div()
                            .size(px(16.))
                            .rounded_full()
                            .bg(rgb(color))
                            .border_1()
                            .border_color(theme.foreground.opacity(0.2)),
                    ),
            ),
        );
    }

    let mut patterns = row("Pattern");
    for (pattern, name) in [(0, "Solid"), (1, "Dashed"), (2, "Dotted"), (3, "Dash-dot")] {
        patterns = patterns.child(
            control(
                o,
                cx,
                ("line-pattern", pattern as usize),
                48.,
                move |o, _| {
                    o.style.pattern = pattern;
                },
            )
            .tip(name)
            .selected(o.style.pattern == pattern)
            .child(sample(36., pattern, 0, theme.foreground)),
        );
    }

    let mut tips = row("Tips");
    for (value, name) in [
        (0, "No arrow tips"),
        (3, "Arrow at start"),
        (1, "Arrow at end"),
        (2, "Arrows at both ends"),
    ] {
        tips = tips.child(
            control(o, cx, ("line-tips", value as usize), 32., move |o, _| {
                o.tips = value;
            })
            .tip(name)
            .selected(o.tips == value)
            .child(sample(22., 0, value, theme.foreground)),
        );
    }
    let reverse = control(o, cx, "line-reverse", 60., |o, _| {
        o.points.rotate_left(2);
    })
    .tip("Reverse direction")
    .label("Reverse");

    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .px(px(6.))
        .py(px(7.))
        .gap(px(2.))
        .rounded_md()
        .bg(theme.background)
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(theme.foreground)
        .cursor(CursorStyle::Arrow)
        // Shield the gutters as well as the controls, including double-click releases.
        .occlude()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_move(|_, _, cx| cx.stop_propagation())
        .child(weight)
        .child(colors)
        .child(patterns)
        .child(tips.child(div().w(px(4.))).child(reverse))
        .into_any_element()
}
