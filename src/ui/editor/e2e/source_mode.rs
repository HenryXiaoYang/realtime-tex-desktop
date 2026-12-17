// Switching to Source mode opens the code editor where the pages were being edited: `cargo test
// --release source_mode_opens_where_you_were -- --ignored --nocapture`.
use super::{open, scratch};
use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};
use std::time::Duration;

#[gpui_kit::test]
#[ignore]
fn source_mode_opens_where_you_were(cx: &mut TestAppContext) {
    let mut tex = String::from("\\documentclass{article}\n\\begin{document}\n");
    for i in 0..60 {
        tex.push_str(&format!(
            "Paragraph {i}: the quick brown fox jumps over the lazy dog.\n\n"
        ));
    }
    tex.push_str("\\end{document}\n");
    let (doc, cx) = open(cx, scratch("source-mode", &tex), "main.tex", 50);
    let code_at = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let (r, scroll) = d
                .code
                .read_with(cx, |s, _| (s.selected_range(), s.scroll_offset().y));
            (r.start, scroll)
        })
    };
    let settle = |cx: &mut gpui_kit::VisualTestContext| {
        for _ in 0..5 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    };

    // a block being edited: the code editor's caret is where the box's was, and is in view
    let start = cx.read(|cx| doc.read(cx).blocks[45].range.start);
    doc.update_in(cx, |d, window, cx| d.activate(45, 7, window, cx));
    doc.update_in(cx, |d, window, cx| d.set_source_mode(true, window, cx));
    settle(cx);
    let (at, scroll) = code_at(cx);
    assert_eq!(at, start + 7);
    assert!(scroll < px(0.0), "the editor scrolled to it ({scroll:?})");

    // back on the pages, scrolled with nothing being edited: the first block in view
    doc.update_in(cx, |d, window, cx| d.set_source_mode(false, window, cx));
    settle(cx);
    let pages_focused = doc.update_in(cx, |d, window, _| d.focus.is_focused(window));
    assert!(
        pages_focused,
        "the pages take focus back, so ⌘S and the other keys reach them"
    );
    doc.update_in(cx, |d, _, cx| {
        d.caret = None;
        d.scroll.set_offset(point(px(0.0), px(-4000.0)));
        cx.notify();
    });
    settle(cx);
    doc.update_in(cx, |d, window, cx| d.set_source_mode(true, window, cx));
    settle(cx);
    let (at, scroll) = code_at(cx);
    let first = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks.iter().position(|b| b.range.start == at)
    });
    assert!(
        first.is_some_and(|b| b > 5),
        "a block far down, not the top: {at}"
    );
    assert!(scroll < px(0.0), "the editor scrolled to it ({scroll:?})");
}

// Source mode shows the pages beside the source: the caret on them follows the code editor's
// cursor, and a click on them puts that cursor on the text clicked: `cargo test --release
// source_mode_previews_beside_the_source -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn source_mode_previews_beside_the_source(cx: &mut TestAppContext) {
    let mut tex = String::from("\\documentclass{article}\n\\begin{document}\n");
    for i in 0..60 {
        tex.push_str(&format!(
            "Paragraph {i}: the quick brown fox jumps over the lazy dog.\n\n"
        ));
    }
    tex.push_str("\\end{document}\n");
    let (doc, cx) = open(cx, scratch("source-preview", &tex), "main.tex", 50);
    let settle = |cx: &mut gpui_kit::VisualTestContext| {
        for _ in 0..5 {
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    };
    let cursor = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| doc.read(cx).code.read_with(cx, |s, _| s.cursor()))
    };
    doc.update_in(cx, |d, window, cx| d.set_source_mode(true, window, cx));
    settle(cx);

    // the pages are drawn, right of the editor
    let first = cx.read(|cx| {
        let cell = &doc.read(cx).page_bounds;
        let v = cell.take();
        cell.set(v.clone());
        v
    });
    let width = cx.update(|window, _| window.viewport_size().width);
    assert!(
        first
            .iter()
            .any(|(_, b)| b.origin.x > width / 2.0 - px(40.0)),
        "pages in the right half: {first:?}"
    );

    // a click on a word of paragraph 3 puts the code cursor in it
    let (page, bbox, range) = cx.read(|cx| {
        let d = doc.read(cx);
        let b = d
            .blocks
            .iter()
            .find(|b| d.source[b.range.clone()].starts_with("Paragraph 3:"))
            .unwrap();
        (b.rows[0].page, b.rows[0].bbox, b.range.clone())
    });
    let origin = first.iter().find(|(n, _)| *n == page).unwrap().1.origin;
    let zoom = cx.read(|cx| doc.read(cx).zoom);
    let at = |sp: f64| px(super::super::page_px(sp, zoom));
    let x = origin.x + at((bbox[0] + bbox[2]) / 2.0);
    let y = origin.y + at((bbox[1] + bbox[3]) / 2.0);
    cx.simulate_click(point(x, y), Default::default());
    settle(cx);
    let c = cursor(cx);
    assert!(
        range.start < c && c < range.end,
        "cursor {c} in paragraph 3 ({range:?})"
    );
    assert_eq!(
        cx.read(|cx| doc.read(cx).caret.as_ref().map(|c| c.off)),
        Some(c)
    );

    // the cursor moved far down in the editor: the caret follows and the pages scroll to it
    let far = cx.read(|cx| {
        let d = doc.read(cx);
        d.source.find("Paragraph 55:").unwrap() + 4
    });
    doc.update_in(cx, |d, _, cx| {
        d.code
            .update(cx, |s, cx| s.set_selected_range(far..far, cx))
    });
    settle(cx);
    let (off, scroll) = cx.read(|cx| {
        let d = doc.read(cx);
        (d.caret.as_ref().map(|c| c.off), d.scroll.offset().y)
    });
    assert_eq!(off, Some(far));
    let (top, view) = cx.read(|cx| {
        let d = doc.read(cx);
        let b = d.blocks.iter().find(|b| b.range.contains(&far)).unwrap();
        let r = &b.rows[0];
        (
            d.page_y(r.page) + super::super::page_px(r.bbox[3], d.zoom),
            d.scroll.bounds().size.height,
        )
    });
    assert!(
        px(top) + scroll <= view && px(top) + scroll > px(0.0),
        "the pages scrolled to it: line at {top:?}, scroll {scroll:?}, view {view:?}"
    );
    assert!(
        cx.read(|cx| doc.read(cx).caret_bounds.get()).is_some(),
        "the caret is drawn"
    );
}

/// A long document in Source mode, its pages typeset beside the code.
fn long_source<'a>(
    cx: &'a mut TestAppContext,
    name: &str,
) -> (
    gpui_kit::Entity<super::super::Doc>,
    &'a mut VisualTestContext,
) {
    let mut tex = String::from("\\documentclass{article}\n\\begin{document}\n");
    for i in 0..150 {
        tex.push_str(&format!(
            "Paragraph {i}: the quick brown fox jumps over the lazy dog.\n\n"
        ));
    }
    tex.push_str("\\end{document}\n");
    let (doc, cx) = open(cx, scratch(name, &tex), "main.tex", 50);
    doc.update_in(cx, |d, window, cx| d.set_source_mode(true, window, cx));
    settle(cx);
    (doc, cx)
}

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..5 {
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

// Source mode syncs as Overleaf does: a click in the code scrolls the pages to its text, every
// time, even when the pages were scrolled away since the last click there: `cargo test --release
// code_click_scrolls_the_pages -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn code_click_scrolls_the_pages(cx: &mut TestAppContext) {
    let (doc, cx) = long_source(cx, "source-code-click");
    let far = cx.read(|cx| doc.read(cx).source.find("Paragraph 140:").unwrap() + 4);
    // the code editor shows paragraph 140 (the pages follow its cursor there)
    doc.update_in(cx, |d, _, cx| {
        d.code
            .update(cx, |s, cx| s.set_selected_range(far..far, cx))
    });
    settle(cx);
    let in_view = |cx: &mut VisualTestContext| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let b = d.blocks.iter().find(|b| b.range.contains(&far)).unwrap();
            let r = &b.rows[0];
            let top = d.page_y(r.page) + super::super::page_px(r.bbox[1], d.zoom);
            let y = top + f32::from(d.scroll.offset().y);
            y >= 0.0 && y <= f32::from(d.scroll.bounds().size.height)
        })
    };
    assert!(in_view(cx), "the pages followed the code cursor");
    let lit = |cx: &mut VisualTestContext| {
        cx.read(|cx| {
            let d = doc.read(cx);
            d.flash
                .as_ref()
                .filter(|f| !f.in_code)
                .map(|f| d.source[f.range.clone()].to_string())
        })
    };
    assert_eq!(
        lit(cx),
        None,
        "only a click flashes, not a cursor moved by keys"
    );

    // the reader scrolls the pages back to the top, then clicks the same spot in the code
    doc.update_in(cx, |d, _, cx| {
        d.scroll.set_offset(point(px(0.0), px(0.0)));
        cx.notify();
    });
    settle(cx);
    assert!(!in_view(cx), "scrolled away");
    let spot = cx.read(|cx| {
        doc.read(cx)
            .code
            .read_with(cx, |s, _| s.range_to_bounds(&(far..far + 1)))
            .expect("paragraph 140 laid out in the code editor")
    });
    cx.simulate_click(spot.center(), Default::default());
    settle(cx);
    assert_eq!(
        cx.read(|cx| doc.read(cx).code.read_with(cx, |s, _| s.cursor())),
        far,
        "the click put the code cursor where it was"
    );
    assert!(in_view(cx), "the click scrolled the pages to it");
    assert!(
        lit(cx).is_some_and(|l| l.starts_with("Paragraph 140:")),
        "the clicked line flashes on the pages: {:?}",
        lit(cx)
    );
    cx.executor().advance_clock(Duration::from_secs(1));
    settle(cx);
    assert_eq!(lit(cx), None, "the flash has faded");

    // a drag that selects text is no click
    let none = Modifiers::default();
    let to = spot.center() + point(px(60.0), px(0.0));
    cx.simulate_mouse_down(spot.center(), MouseButton::Left, none);
    cx.simulate_mouse_move(to, MouseButton::Left, none);
    cx.simulate_mouse_up(to, MouseButton::Left, none);
    settle(cx);
    assert!(
        cx.read(|cx| !doc.read(cx).code.read(cx).selected_range().is_empty()),
        "the drag selected text"
    );
    assert_eq!(lit(cx), None, "a drag that selects text does not flash");
}

// A click on the pages scrolls the code editor to the source of what was clicked: `cargo test
// --release page_click_scrolls_the_code -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn page_click_scrolls_the_code(cx: &mut TestAppContext) {
    let (doc, cx) = long_source(cx, "source-page-click");
    // the code editor at the top, the pages scrolled down to paragraph 140
    let range = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks
            .iter()
            .find(|b| d.source[b.range.clone()].starts_with("Paragraph 140:"))
            .unwrap()
            .range
            .clone()
    });
    doc.update_in(cx, |d, _, cx| d.jump_to(range.start, cx));
    settle(cx);
    let code_scroll = |cx: &mut VisualTestContext| {
        cx.read(|cx| doc.read(cx).code.read_with(cx, |s, _| s.scroll_offset().y))
    };
    assert_eq!(
        code_scroll(cx),
        px(0.0),
        "the code editor starts at the top"
    );

    let (page, bbox) = cx.read(|cx| {
        let d = doc.read(cx);
        let b = d.blocks.iter().find(|b| b.range == range).unwrap();
        (b.rows[0].page, b.rows[0].bbox)
    });
    let origin = cx.read(|cx| {
        let cell = &doc.read(cx).page_bounds;
        let v = cell.take();
        cell.set(v.clone());
        v.iter().find(|(n, _)| *n == page).unwrap().1.origin
    });
    let zoom = cx.read(|cx| doc.read(cx).zoom);
    let at = |sp: f64| px(super::super::page_px(sp, zoom));
    let x = origin.x + at((bbox[0] + bbox[2]) / 2.0);
    let y = origin.y + at((bbox[1] + bbox[3]) / 2.0);
    cx.simulate_click(point(x, y), Default::default());
    settle(cx);
    let (c, shown) = cx.read(|cx| {
        doc.read(cx).code.read_with(cx, |s, _| {
            let c = s.cursor();
            let view = s.input_bounds();
            let third = view.size.height / 3.;
            let shown = s.range_to_bounds(&(c..c)).is_some_and(|b| {
                view.top() + third < b.center().y && b.center().y < view.bottom() - third
            });
            (c, shown)
        })
    });
    assert!(range.start < c && c < range.end, "cursor {c} in {range:?}");
    assert!(code_scroll(cx) < px(0.0), "the code editor scrolled");
    assert!(
        shown,
        "the cursor's line is in the middle of the code editor, not at its edge"
    );
    let lit = |cx: &mut VisualTestContext| cx.read(|cx| doc.read(cx).code_flash.get_ranges(cx));
    assert_eq!(
        lit(cx),
        vec![
            range.start
                ..range.start + "Paragraph 140: the quick brown fox jumps over the lazy dog.".len()
        ],
        "the clicked paragraph's source flashes in the code editor"
    );
    cx.executor().advance_clock(Duration::from_secs(1));
    settle(cx);
    assert!(lit(cx).is_empty(), "the flash has faded");

    // scrolled away in the code editor, the same click brings it back
    doc.update_in(cx, |d, _, cx| {
        d.code
            .update(cx, |s, cx| s.set_scroll_offset(point(px(0.0), px(0.0)), cx))
    });
    settle(cx);
    assert_eq!(code_scroll(cx), px(0.0));
    cx.simulate_click(point(x, y), Default::default());
    settle(cx);
    assert!(code_scroll(cx) < px(0.0), "the code editor scrolled again");
}
