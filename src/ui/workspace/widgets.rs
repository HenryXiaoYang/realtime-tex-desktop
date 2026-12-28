// Small pieces of the ribbon and the sidebar: xcolor's colours as swatches, the grid that picks a
// table's size, and a segmented choice.
use super::*;
use crate::ui::controls::popover;
use crate::ui::dialog::{Dialog, WindowExt};
use crate::ui::tab;
use beui::color_picker::{ColorPicker, ColorPickerArea, ColorPickerHexInput, ColorPickerHue};

/// What a widget calls with the value picked.
pub(in crate::ui) type OnPick<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// xcolor's base colours: name, label, and RGB as xcolor defines them.
pub(super) const XCOLORS: &[(&str, &str, u32)] = &[
    ("black", "Black", 0x000000),
    ("darkgray", "Dark gray", 0x404040),
    ("gray", "Gray", 0x808080),
    ("lightgray", "Light gray", 0xbfbfbf),
    ("white", "White", 0xffffff),
    ("brown", "Brown", 0xbf8040),
    ("red", "Red", 0xff0000),
    ("orange", "Orange", 0xff8000),
    ("yellow", "Yellow", 0xffff00),
    ("lime", "Lime", 0xbfff00),
    ("olive", "Olive", 0x808000),
    ("green", "Green", 0x00ff00),
    ("teal", "Teal", 0x008080),
    ("cyan", "Cyan", 0x00ffff),
    ("blue", "Blue", 0x0000ff),
    ("violet", "Violet", 0x800080),
    ("purple", "Purple", 0xbf0040),
    ("magenta", "Magenta", 0xff00ff),
    ("pink", "Pink", 0xffbfbf),
];

fn hex_of(c: Hsla) -> u32 {
    let rgb = c.to_rgb();
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (byte(rgb.r) << 16) | (byte(rgb.g) << 8) | byte(rgb.b)
}

/// A colour as the TeX names it: an xcolor name when it is one, else HTML hex.
pub(super) fn color_spec(c: Hsla) -> String {
    let hex = hex_of(c);
    match XCOLORS.iter().find(|(_, _, x)| *x == hex) {
        Some((name, ..)) => name.to_string(),
        None => format!("{hex:06X}"),
    }
}

/// A TeX colour spec as a person reads it: xcolor's name, or the hex code; empty, Automatic.
pub(super) fn color_name(spec: &str) -> String {
    match XCOLORS.iter().find(|(n, ..)| *n == spec) {
        Some((_, label, _)) => label.to_string(),
        None if spec.is_empty() => "Automatic".into(),
        None if color_of(spec).is_some() => format!("#{spec}"),
        // (one that the document names)
        None => spec.into(),
    }
}

/// The colour a TeX spec names (an xcolor name, or HTML hex), to show it.
pub(super) fn color_of(spec: &str) -> Option<Hsla> {
    if let Some((_, _, x)) = XCOLORS.iter().find(|(n, ..)| *n == spec) {
        return Some(rgb(*x).into());
    }
    u32::from_str_radix(spec, 16)
        .ok()
        .filter(|_| spec.len() == 6)
        .map(|x| rgb(x).into())
}

/// Two of the Home tab's small-button rows and the gap between them, so both tabs stand as tall.
const BIG_BUTTON_H: f32 = 60.0;

/// A big ribbon button: its icon over its name, with a caret when it opens a menu. A real
/// button (focusable, named for VoiceOver, Enter and Space press it).
/// `compact` (a narrow ribbon): the icon alone, its name in the tooltip.
pub(super) fn big_button(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: &'static str,
    caret: bool,
    compact: bool,
    enabled: bool,
) -> Button {
    let b = Button::new(id)
        .ghost()
        .disabled(!enabled)
        .accessibility_label(label);
    if compact {
        // as tall as the others, so that the ribbon does not jump
        let button = b
            .small()
            .my(px((BIG_BUTTON_H - 28.0) / 2.0))
            .tooltip(label)
            .icon(Icon::default().path(icon));
        // as narrow as the smallest window needs for the whole Insert tab
        if caret {
            button.caret().px_0p5().gap_0p5()
        } else {
            button.w(px(24.0))
        }
    } else {
        b.h_auto()
            .p_0()
            .rounded(px(14.0))
            .child(big_face(icon, label, caret))
    }
}

/// A big ribbon button's face: its icon over its name, with a caret when it opens a menu.
fn big_face(icon: &'static str, label: &'static str, caret: bool) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_1p5()
        .px_2()
        // one height for all, menu or not, so their names line up
        .h(px(BIG_BUTTON_H))
        .line_height(rems(1.0))
        .min_w(px(48.0))
        .text_xs()
        .child(Icon::default().path(icon).size(px(20.0)))
        .child(
            div()
                .flex()
                .items_center()
                .gap_0p5()
                .child(label)
                .when(caret, |d| {
                    d.child(
                        Icon::default()
                            .path("icons/chevron-down.svg")
                            .size(px(10.0)),
                    )
                }),
        )
}

/// A swatch: a button of colour `c` named `name` (for VoiceOver and its tooltip), ringed when
/// `on`.
fn swatch(id: impl Into<ElementId>, c: Hsla, name: SharedString, on: bool, cx: &App) -> Button {
    let theme = cx.theme();
    Button::new(id)
        .ghost()
        .height(22.0)
        .w(px(22.0))
        .p_0()
        .selected(on)
        .accessibility_label(name.clone())
        .tooltip(name)
        .child(
            div()
                .size(px(16.0))
                .rounded_full()
                .bg(c)
                .border_1()
                // (white on a light panel, black on a dark one: the ring is all that shows)
                .border_color(if on {
                    theme.primary
                } else {
                    theme.foreground.opacity(0.25)
                }),
        )
}

/// The text-colour button, split as Word's: the A puts on `last` (the colour last picked, shown
/// under it); the arrow opens the palette (`now` checked, the colour at the caret): xcolor's
/// named colours (which read well in the TeX), those `used` before (each with its hex code), and
/// any other, chosen by eye or by its hex code. A pick becomes the button's colour too.
pub(super) fn color_palette(
    now: Option<String>,
    last: &str,
    used: impl Fn(&mut App) -> Vec<(String, String)> + 'static,
    on_pick: OnPick<String>,
    on_apply: OnPick<()>,
    enabled: bool,
    cx: &App,
) -> AnyElement {
    // automatic: the text's own colour (black on paper, but visible in dark mode)
    let shown = color_of(last).unwrap_or(cx.theme().foreground);
    let apply = Button::new("rb-color")
        .ghost()
        .small()
        .disabled(!enabled)
        .tip(format!("Text color: {}", color_name(last)))
        .on_click(move |_, window, cx| on_apply((), window, cx))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                // an A over the colour (the baseline icon's own rule would be a second)
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .line_height(px(14.0))
                        .child("A"),
                )
                .child(div().w(px(14.0)).h(px(5.0)).rounded_sm().bg(shown)),
        );
    let menu = popover(
        Button::new("rb-color-more")
            .ghost()
            .height(20.0)
            .disabled(!enabled)
            .icon(Icon::default().path("icons/chevron-down.svg"))
            .tip("More colors"),
        move |popover, window, cx| {
            let pick = |spec: String| {
                let (on_pick, popover) = (on_pick.clone(), popover.clone());
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    on_pick(spec.clone(), window, cx);
                    popover.close(window, cx);
                }
            };
            let mut named = div()
                .flex()
                .flex_wrap()
                .gap_0p5()
                .w(px(10.0 * 24.0))
                .tools("named colors", 10);
            for (i, (name, label, x)) in XCOLORS.iter().enumerate() {
                let on = now.as_deref() == Some(*name);
                named = named.child(
                    swatch(("xc", i), rgb(*x).into(), (*label).into(), on, cx)
                        .on_click(pick(name.to_string())),
                );
            }
            let used = used(cx);
            let mut mine = div()
                .flex()
                .flex_wrap()
                .gap_0p5()
                .w(px(10.0 * 24.0))
                .tools("used colors", 10);
            for (i, (spec, hex)) in used.iter().enumerate() {
                let c = color_of(hex).unwrap_or(cx.theme().foreground);
                let on = now.as_deref() == Some(spec);
                mine = mine.child(
                    swatch(("used", i), c, color_name(spec).into(), on, cx)
                        .debug_selector(move || format!("used-{i}"))
                        .on_click(pick(spec.clone())),
                );
            }
            // the colour being chosen, and whether Enter was the last key: it goes on with Enter or
            // Apply alone, so that finding it by eye is one undo step
            let start = now.as_ref().and_then(|n| {
                let known = used.iter().find(|u| u.0 == *n).map(|u| u.1.as_str());
                color_of(known.unwrap_or(n))
            });
            let start = format!("#{:06x}", hex_of(start.unwrap_or(rgb(0x1f77b4).into())));
            let chosen = window.use_keyed_state("chosen", cx, |_, _| (start, false));
            let shown = chosen.read(cx).0.clone();
            let apply = {
                let (on_pick, popover, chosen) = (on_pick.clone(), popover.clone(), chosen.clone());
                Rc::new(move |window: &mut Window, cx: &mut App| {
                    let hex = chosen.read(cx).0.clone();
                    if let Some(c) = color_of(hex.trim_start_matches('#')) {
                        on_pick(color_spec(c), window, cx);
                        popover.close(window, cx);
                    }
                })
            };
            let (change, commit, entered, enter) =
                (chosen.clone(), chosen.clone(), chosen, apply.clone());
            let other = ColorPicker::new("other-color")
                .aria_label("Another color")
                .alpha(false)
                .value(shown)
                .on_change(move |hex, _, cx| {
                    change.update(cx, |c, cx| {
                        c.0 = hex.to_string();
                        cx.notify();
                    })
                })
                .on_commit(move |hex, window, cx| {
                    let now = commit.update(cx, |c, _| {
                        c.0 = hex.to_string();
                        std::mem::take(&mut c.1)
                    });
                    if now {
                        enter(window, cx);
                    }
                })
                .child(|p| ColorPickerArea::new(p).h(px(110.0)))
                .child(ColorPickerHue::new)
                .child(move |p| {
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .debug_selector(|| "color-hex".into())
                                .flex_1()
                                .min_w_0()
                                .child(ColorPickerHexInput::new(p).aria_label("Hex code")),
                        )
                        .child(
                            Button::new("color-apply")
                                .debug_selector(|| "color-apply".into())
                                .primary()
                                .small()
                                .label("Apply")
                                .on_click(move |_, window, cx| apply(window, cx)),
                        )
                });
            let theme = cx.theme().clone();
            let label =
                |t: &'static str| div().text_xs().text_color(theme.muted_foreground).child(t);
            div()
                .flex()
                .flex_col()
                .gap_2()
                // the colour off again: the text's own
                .child(
                    Button::new("xc-auto")
                        .ghost()
                        .small()
                        .w_full()
                        .justify_start()
                        .selected(now.is_none())
                        .icon(Icon::default().path("icons/baseline.svg"))
                        .label("Automatic")
                        .on_click(pick(String::new())),
                )
                .child(label("Named colors"))
                .child(named)
                .when(!used.is_empty(), |d| {
                    d.child(label("Used before")).child(mine)
                })
                .child(label("Another color"))
                .child(
                    div()
                        .capture_key_down(move |ev, _, cx| {
                            let enter = ev.keystroke.key == "enter";
                            entered.update(cx, |c, _| c.1 = enter);
                        })
                        .child(tab::seen("other-color", other)),
                )
        },
    );
    div()
        .flex()
        .items_center()
        .child(apply)
        .child(menu)
        .into_any_element()
}

/// The grid that sizes a new table: hover over it to choose rows × columns, click to insert;
/// or (from the keyboard) the sizes typed in `rows` and `cols`, fields the caller keeps.
pub(super) fn table_grid(
    trigger: Button,
    rows: Entity<TextField>,
    cols: Entity<TextField>,
    on_pick: OnPick<(usize, usize)>,
) -> impl IntoElement {
    popover(trigger, move |popover, window, cx| {
        let popover = popover.clone();
        let close = Rc::new(move |window: &mut Window, cx: &mut App| popover.close(window, cx));
        table_size(close, rows, cols, on_pick, window, cx)
    })
}

/// What closes the panel a widget is in.
type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// The rows and columns typed in the grid's fields, if there can be so many.
pub(in crate::ui) fn table_size_of(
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
pub(in crate::ui) fn table_size(
    close: Close,
    rows: Entity<TextField>,
    cols: Entity<TextField>,
    on_pick: OnPick<(usize, usize)>,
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

/// A dialog with buttons and no field to type in. A new dialog hands the keys to its first
/// control, and Enter would press it (Restore, Stage, Apply to All…): here they stay on an
/// element of no size, so Enter closes the dialog until Tab or a click picks a control.
pub(super) fn open_dialog(
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(Dialog, &mut Window, &mut App) -> Dialog + 'static,
) {
    let keys = cx.focus_handle().tab_stop(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        let first = div()
            .id("dialog-keys")
            .absolute()
            .size_0()
            .track_focus(&keys)
            .on_key_down(|ev, window, cx| {
                if ev.keystroke.key == "enter" {
                    cx.stop_propagation();
                    window.close_dialog(cx);
                }
            });
        build(dialog.keys(first), window, cx)
    });
}

/// A choice among a few options as one row of segments (an icon or a label each).
pub(super) fn segmented(
    id: &'static str,
    options: &[(&'static str, Option<&'static str>, &'static str)],
    now: &str,
    on_pick: OnPick<&'static str>,
) -> AnyElement {
    use beui::tabs::{Tab, Tabs, TabsVariant};
    let values: Vec<&'static str> = options.iter().map(|o| o.0).collect();
    let tabs = Tabs::new(id)
        .variant(TabsVariant::Segment)
        .value(now.to_string())
        .tabs(options.iter().map(|&(value, _, label)| {
            Tab::new(value, label)
                .px_3()
                .py(px(3.0))
                .text_xs()
                .line_height(rems(1.0))
        }))
        .on_change(move |picked, window, cx| {
            if let Some(value) = values.iter().find(|v| **v == picked.as_ref()) {
                on_pick(value, window, cx)
            }
        });
    tab::seen(id, tabs).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::super::search::tests::{project, untouched};
    use super::{color_of, color_spec};
    use crate::ui::controls::Button;
    use crate::ui::dialog::WindowExt;
    use gpui_kit::TestAppContext;
    use gpui_kit::prelude::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::Cell, rc::Rc};

    /// Enter closes a dialog of buttons without pressing one; after Tab it presses the first.
    #[gpui_kit::test]
    fn a_dialog_of_buttons_waits_for_a_choice(cx: &mut TestAppContext) {
        let dir = project("buttons", &[("notes.txt", b"words")]);
        let (_, cx) = untouched(&dir, Some("notes.txt"), cx);
        let pressed = Rc::new(Cell::new(0));
        for (keys, want) in [(&["enter"][..], 0), (&["tab", "enter"], 1)] {
            let pressed_in = pressed.clone();
            cx.update(|window, cx| {
                super::open_dialog(window, cx, move |dialog, _, _| {
                    let pressed = pressed_in.clone();
                    dialog.title("Restore?").child(
                        Button::new("restore")
                            .label("Restore")
                            .on_click(move |_, window, cx| {
                                pressed.set(pressed.get() + 1);
                                window.close_dialog(cx);
                            }),
                    )
                })
            });
            cx.run_until_parked();
            // the frame that hands it the keys
            cx.update(|window, cx| window.simulate_next_frame(cx));
            for key in keys {
                cx.update(|window, cx| window.press(key, cx));
                cx.run_until_parked();
            }
            assert_eq!(pressed.get(), want, "{keys:?}");
            assert!(!cx.update(|window, cx| window.has_active_dialog(cx)));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn colours_name_themselves() {
        assert_eq!(color_spec(color_of("red").unwrap()), "red");
        assert_eq!(color_spec(color_of("teal").unwrap()), "teal");
        assert_eq!(color_spec(color_of("1A2B3C").unwrap()), "1A2B3C");
        assert_eq!(color_of("nope"), None);
    }
}
