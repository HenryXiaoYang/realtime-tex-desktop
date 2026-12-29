// The grid that sizes a new table, in the ribbon and in the + menu of the pages: hover over it to
// choose rows × columns, or type the two sizes under it.
use crate::ui::controls::{Button, small_input};
use beui::field::Field as TextField;
use gpui_kit::component::ActiveTheme;
use gpui_kit::*;
use std::rc::Rc;

/// What closes the panel the grid is in, and what is called with the rows and columns picked.
type Close = Rc<dyn Fn(&mut Window, &mut App)>;
type OnPick = Rc<dyn Fn((usize, usize), &mut Window, &mut App)>;

/// The rows and columns typed in the grid's fields, if there can be so many.
pub fn table_size_of(
    rows: &Entity<TextField>,
    cols: &Entity<TextField>,
    cx: &App,
) -> Option<(usize, usize)> {
    let size = |input: &Entity<TextField>| {
        let n = input.read(cx).text().trim().parse::<usize>().ok();
        n.filter(|n| (1..=50).contains(n))
    };
    size(rows).zip(size(cols))
}

/// The grid itself, in a panel that `close` closes.
pub fn table_size(
    close: Close,
    rows: Entity<TextField>,
    cols: Entity<TextField>,
    on_pick: OnPick,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    const ROWS: usize = 8;
    const COLS: usize = 8;
    let theme = cx.theme().clone();
    let hover = window.use_keyed_state("table-grid", cx, |_, _| (0usize, 0usize));
    let (hr, hc) = *hover.read(cx);
    let mut grid = div().flex().flex_col().gap_0p5();
    for r in 1..=ROWS {
        let mut row = div().flex().gap_0p5();
        for c in 1..=COLS {
            let on = r <= hr && c <= hc;
            let (hover, close, on_pick) = (hover.clone(), close.clone(), on_pick.clone());
            row = row.child(
                div()
                    .id(("cell", r * 16 + c))
                    .size(px(18.0))
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(if on { theme.primary } else { theme.input })
                    .bg(if on {
                        theme.primary.opacity(0.2)
                    } else {
                        transparent_black()
                    })
                    .on_hover(move |entered, _, cx| {
                        if *entered {
                            hover.update(cx, |hover, cx| {
                                *hover = (r, c);
                                cx.notify();
                            });
                        }
                    })
                    .on_click(move |_, window, cx| {
                        on_pick((r, c), window, cx);
                        close(window, cx);
                    }),
            );
        }
        grid = grid.child(row);
    }
    // the same from the keyboard: sizes typed, then Insert
    let field = |field, name| {
        let input = small_input(field).aria_label(name);
        div().w(px(48.0)).child(input)
    };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_sm().child(if hr == 0 {
            "Insert a table".to_string()
        } else {
            format!("{hr} × {hc} table")
        }))
        .child(grid)
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .text_xs()
                .child(field(&rows, "Rows"))
                .child("×")
                .child(field(&cols, "Columns"))
                .child(div().flex_1())
                .child(
                    Button::new("ins-table-ok")
                        .label("Insert")
                        .main()
                        .small()
                        .outline()
                        .tooltip("1 to 50 rows and columns")
                        .on_click(move |_, window, cx| {
                            if let Some(rc) = table_size_of(&rows, &cols, cx) {
                                on_pick(rc, window, cx);
                                close(window, cx);
                            }
                        }),
                ),
        )
}
