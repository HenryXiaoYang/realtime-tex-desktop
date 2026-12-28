// Adding a block on the pages: the +, the space between blocks and under them, an empty document.
use super::*;
use crate::ui::editor::{SP_PER_BP, Spot, insert_menu::TEXT};
use gpui_kit::{Modifiers, MouseButton, Pixels, Point, point, px};

const DOC: &str = "\\documentclass{article}
\\begin{document}
One long paragraph, with enough words in it that it goes on over the end of its line and has a second one, or even a third one if the words are long.

Two is short.

\\begin{equation}
  a = b
\\end{equation}

Four is last.
\\end{document}
";

/// The middle of block `ix`'s first line on page 1, or its top or bottom edge (-1, 1), in the
/// window; `x` from the text's left edge (bp).
fn at(
    cx: &mut VisualTestContext,
    doc: &Entity<Doc>,
    ix: usize,
    x: f64,
    edge: i32,
) -> Point<Pixels> {
    cx.read(|cx| {
        let d = doc.read(cx);
        let pages = d.page_bounds.take();
        d.page_bounds.set(pages.clone());
        let origin = pages.iter().find(|p| p.0 == 1).unwrap().1.origin;
        let rows = &d.blocks[ix].rows;
        let (first, last) = (rows[0].bbox, rows[rows.len() - 1].bbox);
        let y = match edge {
            -1 => first[1],
            1 => last[3],
            _ => (first[1] + first[3]) / 2.0,
        };
        let zoomed = |bp: f64| px(bp as f32 * d.zoom);
        origin + point(zoomed(134.0 + x), zoomed(y / SP_PER_BP))
    })
}

/// The pointer moved to `to`, as a real move: the middle of the + it shows.
fn hover(
    cx: &mut VisualTestContext,
    doc: &Entity<Doc>,
    to: Point<Pixels>,
) -> Option<Point<Pixels>> {
    cx.simulate_mouse_move(to, None, Modifiers::default());
    cx.run_until_parked();
    cx.read(|cx| {
        let d = doc.read(cx);
        let (x, y) = d.plus_at(&d.hover?);
        let pages = d.page_bounds.take();
        d.page_bounds.set(pages.clone());
        let origin = pages.iter().find(|p| p.0 == 1)?.1.origin;
        Some(origin + point(px(x + 12.0), px(y + 12.0)))
    })
}

/// The + shows beside any line of a block, stays on the way to it, and adds under the block, or
/// over it with ⌥. A press between two blocks is still one on their text.
#[gpui_kit::test]
#[ignore]
fn the_plus_is_reached_and_steals_no_click(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("plus", DOC), "main.tex", 3);
    let base = src(cx, &doc);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let from = at(cx, &doc, 0, 100.0, 0);
    let plus = hover(cx, &doc, from).expect("beside the first line");
    let low = at(cx, &doc, 0, 100.0, 1) - point(px(0.0), px(5.0));
    assert_eq!(
        hover(cx, &doc, low),
        Some(plus),
        "beside its last line, the same"
    );
    // every point on the straight way there keeps it
    for i in 0..=20 {
        let f = i as f32 / 20.0;
        let on_way = point(low.x + (plus.x - low.x) * f, low.y + (plus.y - low.y) * f);
        assert_eq!(hover(cx, &doc, on_way), Some(plus), "{i} of 20 on the way");
    }
    for (keys, body) in [
        (Modifiers::default(), "long.\n\nNew\n\nTwo"),
        (Modifiers::alt(), "\\begin{document}\nNew\n\nOne"),
    ] {
        let from = at(cx, &doc, 0, 100.0, 0);
        let plus = hover(cx, &doc, from).unwrap();
        cx.simulate_click(plus, keys);
        cx.run_until_parked();
        assert_eq!(src(cx, &doc), base, "nothing yet");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("New");
        let now = src(cx, &doc);
        assert!(now.contains(body), "{now}");
        typesets_and_undoes(cx, &doc, &base, "a paragraph");
    }

    // between two paragraphs, on the line there: the text is pressed and dragged over as ever
    let gap = at(cx, &doc, 1, 20.0, -1);
    assert!(hover(cx, &doc, gap).is_some());
    let to = at(cx, &doc, 1, 40.0, 0);
    cx.simulate_mouse_down(gap, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    let (blank, selected) = cx.read(|cx| {
        let d = doc.read(cx);
        (d.in_blank(), d.selection_range())
    });
    assert!(!blank && selected.is_some(), "text selected: {selected:?}");
    assert_eq!(src(cx, &doc), base);

    // anywhere under the last block: a last paragraph
    let under = at(cx, &doc, 3, 200.0, 1) + point(px(0.0), px(120.0));
    cx.simulate_click(under, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.read(|cx| doc.read(cx).in_blank()));
    cx.simulate_input("End");
    let now = src(cx, &doc);
    let end = "Four is last.\n\nEnd\n\\end{document}\n";
    assert!(now.ends_with(end), "{now}");
    typesets_and_undoes(cx, &doc, &base, "a last paragraph");
}

/// A new block asked for while an edit is on its way to the page waits, and goes where it was
/// asked for. A picture put in it lands selected, with its handles.
#[gpui_kit::test]
#[ignore]
fn a_picture_lands_selected(cx: &mut TestAppContext) {
    let dir = scratch("lands", DOC);
    let (doc, cx) = open(cx, dir.clone(), "main.tex", 3);
    doc.update_in(cx, |d, window, cx| {
        let one = d.blocks[0].range.start;
        d.set_caret(one, cx);
        d.type_text("A", false, cx);
        assert!(d.spans_pending > 0);
        d.insert_item(&TEXT, Spot::Below(1), window, cx);
        assert!(!d.in_blank(), "waits");
    });
    wait(cx, &doc, "the empty block", |d| d.in_blank());
    // (what the file chooser ends with)
    doc.update(cx, |d, cx| d.insert_pictures(&[dir.join("pic.png")], cx));
    wait(cx, &doc, "the picture selected", |d| {
        d.selection().is_some()
    });
    cx.read(|cx| {
        let d = doc.read(cx);
        let (lo, hi) = d.selection().unwrap();
        assert_eq!(lo, hi);
        let start = d.blocks[lo].range.start;
        let before = d.source[..start].trim_end();
        assert!(d.source[start..].starts_with("\\begin{figure}"));
        assert!(before.ends_with("Two is short."), "{before}");
    });
}

/// A document with no text is a sheet to type on, not a failure; emptied again, one again.
#[gpui_kit::test]
#[ignore]
fn an_empty_document_is_a_sheet(cx: &mut TestAppContext) {
    let tex = "\\documentclass{article}\n\\begin{document}\n\n\\end{document}\n";
    let (doc, cx) = start(cx, scratch("sheet", tex), "main.tex");
    let sheet = |d: &Doc| d.in_blank() && d.preview.pages.len() == 1;
    wait(cx, &doc, "the sheet", sheet);
    cx.read(|cx| {
        let d = doc.read(cx);
        assert!(!d.typeset_failed && d.status.is_empty(), "{}", d.status);
    });
    cx.update(|window, _| window.activate_window());
    doc.update_in(cx, |d, window, cx| d.focus.focus(window, cx));
    cx.simulate_input("Hello");
    assert_eq!(src(cx, &doc), tex.replace("\n\n", "\nHello\n"));
    wait(cx, &doc, "the text on its page", |d| {
        d.blocks.len() == 1 && !d.blocks[0].rows.is_empty()
    });
    calm(cx, &doc);
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    assert_eq!(src(cx, &doc), tex);
    wait(cx, &doc, "the sheet again", sheet);
}
