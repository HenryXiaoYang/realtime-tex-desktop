//! What the code editor's gutter lacks in gpui-kit, drawn over it: a line between the gutter
//! and the text, and the fold chevrons at all times (gpui-kit draws them only under the pointer,
//! on the cursor's line, and on folded lines).

use gpui_kit::component::RopeExt as _;
use gpui_kit::component::input::EditorState;
use gpui_kit::*;

// shortcut: gpui-kit 0.9's private gutter sizes and chevron, so these sit exactly on its own;
// recheck them on a gpui-kit upgrade, or drop this file if it gains always-visible chevrons.
const ICON: Pixels = px(14.);
const ICON_HITBOX: Pixels = px(18.);
const RIGHT_MARGIN: Pixels = px(6.);
const DOWN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;

/// Where the gutter's marks go in the editor's last layout: the x of the line after the fold
/// chevrons, and the chevrons gpui-kit leaves out with the mouse at `mouse`.
struct Marks {
    rule_x: Pixels,
    chevrons: Vec<Bounds<Pixels>>,
}

fn marks(s: &EditorState, mouse: Point<Pixels>) -> Option<Marks> {
    let rows = s.visible_row_range()?;
    let text = s.text_bounds()?;
    let view = s.input_bounds();
    let map = s.display_map();
    let row = |line: usize| {
        let at = s.text().line_start_offset(line);
        s.range_to_bounds(&(at..at))
    };
    let first = rows.clone().find(|&l| !map.is_buffer_line_hidden(l))?;
    let first = row(first)?;
    // the text starts this far right of the editor's edge, scrolled sideways or not
    let gutter = first.left() - text.left();
    let rule_x = view.left() + gutter - RIGHT_MARGIN;
    let hovered = Bounds::new(
        point(view.left(), first.top()),
        size(gutter, view.size.height),
    )
    .contains(&mouse);
    let current = s.cursor_position().line as usize;
    let chevrons = if hovered {
        vec![]
    } else {
        rows.filter(|&l| {
            l != current
                && !map.is_buffer_line_hidden(l)
                && map.is_fold_candidate(l)
                && !map.is_folded_at(l)
        })
        .filter_map(row)
        .map(|r| {
            let at = point(
                rule_x - ICON_HITBOX + (ICON_HITBOX - ICON) / 2.,
                r.top() + (r.size.height - ICON) / 2.,
            );
            Bounds::new(at, size(ICON, ICON))
        })
        .collect()
    };
    Some(Marks { rule_x, chevrons })
}

/// The marks over `code`'s editor, a later sibling of it so its layout this frame is the one read.
pub(super) fn gutter(code: Entity<EditorState>, rule: Hsla, chevron: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let Some(m) = marks(code.read(cx), window.mouse_position()) else {
                return;
            };
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_quad(fill(
                    Bounds::new(
                        point(m.rule_x, bounds.top()),
                        size(px(1.), bounds.size.height),
                    ),
                    rule,
                ));
                for b in m.chevrons {
                    let _ = window.paint_svg(
                        b,
                        "input-fold-chevron-down".into(),
                        Some(DOWN),
                        TransformationMatrix::default(),
                        chevron,
                        cx,
                    );
                }
            });
        },
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::{gutter, marks};
    use gpui_kit::component::RopeExt as _;
    use gpui_kit::component::input::{Editor, EditorState, Position};
    use gpui_kit::{
        AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, TestAppContext,
        VisualTestContext, Window, black, div, point, px, size,
    };

    struct Host(Entity<EditorState>);

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .relative()
                .size_full()
                .child(Editor::new(&self.0).h_full())
                .child(gutter(self.0.clone(), black(), black()))
        }
    }

    #[gpui_kit::test]
    fn the_chevrons_show_away_from_the_pointer_and_a_line_parts_gutter_and_text(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let (host, cx) = cx.add_window_view(|window, cx| {
            Host(cx.new(|cx| {
                let mut s = EditorState::new(window, cx)
                    .language("tex")
                    .line_number(true);
                // a fold for each group in braces over lines
                s.set_value("\\newcommand{\\a}{\nb\n}\n".repeat(4), window, cx);
                // off the folds: gpui-kit draws the chevron on the cursor's line itself
                s.set_cursor_position(Position::new(10, 0), window, cx);
                s
            }))
        });
        cx.simulate_resize(size(px(600.0), px(400.0)));
        cx.run_until_parked();
        let code = cx.read(|cx| host.read(cx).0.clone());
        let row = |cx: &mut VisualTestContext, line: usize| {
            cx.read(|cx| {
                let s = code.read(cx);
                let at = s.text().line_start_offset(line);
                s.range_to_bounds(&(at..at)).unwrap()
            })
        };
        let folds = [0, 3, 6, 9].map(|l| row(cx, l));
        let first = folds[0];
        let view = cx.read(|cx| code.read(cx).input_bounds());

        let away = cx.read(|cx| marks(code.read(cx), point(px(500.0), px(300.0))).unwrap());
        assert!(
            view.left() < away.rule_x && away.rule_x < first.left(),
            "the line between the gutter ({view:?}) and the text ({first:?}): {:?}",
            away.rule_x
        );
        assert_eq!(away.chevrons.len(), 4, "one per fold: {:?}", away.chevrons);
        for (c, r) in away.chevrons.iter().zip(folds) {
            assert!(
                view.left() <= c.left() && c.right() <= away.rule_x,
                "in the gutter: {c:?}"
            );
            assert!(
                r.top() <= c.top() && c.bottom() <= r.bottom(),
                "on its line {r:?}: {c:?}"
            );
        }

        let over = point(view.left() + px(4.0), first.top() + px(2.0));
        let on = cx.read(|cx| marks(code.read(cx), over).unwrap());
        assert!(
            on.chevrons.is_empty(),
            "under the pointer gpui-kit draws them: {:?}",
            on.chevrons
        );
    }
}
