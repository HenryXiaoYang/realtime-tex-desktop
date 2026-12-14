// Moving a figure by dragging its picture: `cargo test --release a_figure_is_dragged -- --ignored
// --nocapture`.
use super::{calm, open, scratch};
use gpui_kit::{Modifiers, MouseButton, TestAppContext, point, px};

const DOC: &str = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nBefore.\n\n\\begin{figure}[h]\n\\centering\n\\includegraphics[width=0.3\\linewidth]{pic.png}\n\\caption{A cap}\n\\end{figure}\n\nAfter.\n\\end{document}\n";

#[gpui_kit::test]
#[ignore]
fn a_figure_is_dragged(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("image-move", DOC), "main.tex", 2);
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    let off = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("figure"))
            .unwrap()
    });
    doc.update(cx, |d, cx| d.set_selection(off, off, cx));
    let img = cx.read(|cx| doc.read(cx).image_box()).unwrap();
    let (page, (line_left, line_w)) = (img.page, img.line());
    let (origin, zoom, first_top, last_bottom) = cx.read(|cx| {
        let d = doc.read(cx);
        let bounds = d.page_bounds.take();
        let o = bounds
            .iter()
            .find(|(n, _)| *n == page)
            .map(|(_, b)| b.origin)
            .unwrap();
        d.page_bounds.set(bounds);
        let top = d.blocks.first().unwrap().rows[0].bbox[1];
        let bottom = d.blocks.last().unwrap().rows.last().unwrap().bbox[3];
        (o, d.zoom, top, bottom)
    });
    let at = |v: f64| px(crate::ui::editor::page_px(v, zoom));
    let pos = |x: f64, y: f64| point(origin.x + at(x), origin.y + at(y));
    let drag = |cx: &mut gpui_kit::VisualTestContext, x: f64, y: f64| {
        doc.update(cx, |d, cx| {
            let [l, t, r, b] = img.rect;
            d.move_start(img.clone(), pos((l + r) / 2.0, (t + b) / 2.0));
            d.move_to(page, pos(x, y), cx);
            d.move_end(cx);
        });
    };

    // a press on the picture takes hold of it; one beside the picture does not
    let [l, t, r, b] = img.rect;
    doc.update(cx, |d, _| {
        d.grab_picture_at(page, pos((l + r) / 2.0, (t + b) / 2.0));
        assert!(d.moving.is_some(), "held");
        d.moving = None;
        d.grab_picture_at(page, pos(r + (r - l), (t + b) / 2.0));
        assert!(d.moving.is_none(), "not held beside it");
    });

    // a release where it started moves nothing
    doc.update(cx, |d, cx| {
        d.move_start(img.clone(), point(px(0.0), px(0.0)));
        d.move_end(cx);
    });
    assert_eq!(src(cx), DOC);

    // above the first paragraph, in the left third of the line: first, and aligned left
    drag(cx, line_left + line_w * 0.1, first_top);
    let moved = src(cx);
    let (f, b) = (
        moved.find("\\begin{figure}").unwrap(),
        moved.find("Before.").unwrap(),
    );
    assert!(f < b, "{moved}");
    assert!(moved.contains("\\raggedright"), "{moved}");
    assert!(!moved.contains("\\centering"), "{moved}");
    // one undo takes it all back
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    assert_eq!(src(cx), DOC);
    calm(cx, &doc);

    // (undo leaves the selection where the figure had moved to)
    doc.update(cx, |d, cx| d.set_selection(off, off, cx));

    // below the last paragraph, in the right third: last, and aligned right
    drag(cx, line_left + line_w * 0.9, last_bottom);
    let moved = src(cx);
    let (f, a) = (
        moved.find("\\begin{figure}").unwrap(),
        moved.find("After.").unwrap(),
    );
    assert!(f > a, "{moved}");
    assert!(moved.contains("\\raggedleft"), "{moved}");
    assert!(
        moved.ends_with("\\end{figure}\n\\end{document}\n"),
        "{moved}"
    );
    calm(cx, &doc);

    // any block moves by its grip, and keeps its alignment: the last paragraph goes first
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    calm(cx, &doc);
    let last = cx.read(|cx| doc.read(cx).blocks.len() - 1);
    doc.update(cx, |d, cx| d.set_selection(last, last, cx));
    doc.update(cx, |d, cx| {
        d.move_block_start(point(px(0.0), px(0.0)));
        d.move_to(page, pos(line_left + line_w * 0.5, first_top), cx);
        d.move_end(cx);
    });
    let moved = src(cx);
    assert!(
        moved.find("After.").unwrap() < moved.find("Before.").unwrap(),
        "{moved}"
    );
    assert!(moved.contains("\\centering"), "{moved}");
}

/// A drag let go off the pages is over: nothing moves then, nor when the pointer comes back; and
/// the figure dragged straight down keeps its alignment. A press that moves a pixel near the
/// view's edge scrolls nothing.
#[gpui_kit::test]
#[ignore]
fn a_drag_let_go_off_the_pages_is_over(cx: &mut TestAppContext) {
    let wide = DOC.replace("\\centering\n", "").replace("0.3", "0.9");
    let (doc, cx) = open(cx, scratch("drag-off", &wide), "main.tex", 2);
    let off = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("figure"))
            .unwrap()
    });
    doc.update(cx, |d, cx| d.set_selection(off, off, cx));
    cx.run_until_parked();
    let img = cx.read(|cx| doc.read(cx).image_box()).unwrap();
    let (origin, zoom, after, view) = cx.read(|cx| {
        let d = doc.read(cx);
        let bounds = d.page_bounds.take();
        let o = bounds[0].1.origin;
        d.page_bounds.set(bounds);
        let after = d.blocks.last().unwrap().rows.last().unwrap().bbox;
        (o, d.zoom, after, d.scroll.bounds())
    });
    let at = |v: f64| px(crate::ui::editor::page_px(v, zoom));
    let [l, t, r, b] = img.rect;
    let on = point(origin.x + at((l + r) / 2.0), origin.y + at((t + b) / 2.0));
    let below = point(on.x, origin.y + at(after[3]));
    let beside = point(view.left() + px(3.0), on.y);
    let (left, plain) = (Some(MouseButton::Left), Modifiers::default());
    // taken hold of, dragged below the last paragraph, and let go beside the pages
    cx.simulate_mouse_down(on, MouseButton::Left, plain);
    cx.simulate_mouse_move(below, left, plain);
    cx.read(|cx| {
        let m = doc.read(cx).moving.as_ref().expect("held");
        assert!(m.began() && m.drop.is_some());
    });
    cx.simulate_mouse_move(beside, left, plain);
    cx.simulate_mouse_up(beside, MouseButton::Left, plain);
    cx.simulate_mouse_move(below, None, plain);
    cx.read(|cx| {
        let d = doc.read(cx);
        assert!(d.moving.is_none() && d.scroll_task.is_none() && !d.dragging);
        assert_eq!(d.source, wide);
    });
    // let go out of the pages altogether
    cx.simulate_mouse_down(on, MouseButton::Left, plain);
    cx.simulate_mouse_move(below, left, plain);
    cx.simulate_mouse_up(point(px(-20.0), px(-20.0)), MouseButton::Left, plain);
    cx.simulate_mouse_move(below, None, plain);
    cx.read(|cx| {
        assert!(doc.read(cx).moving.is_none());
        assert_eq!(doc.read(cx).source, wide);
    });
    // straight down: moved, and aligned as it was
    cx.simulate_mouse_down(on, MouseButton::Left, plain);
    cx.simulate_mouse_move(below, left, plain);
    cx.simulate_mouse_up(below, MouseButton::Left, plain);
    let moved = cx.read(|cx| doc.read(cx).source.clone());
    assert!(
        moved.find("figure").unwrap() > moved.find("After.").unwrap(),
        "{moved}"
    );
    assert!(!moved.contains("\\ragged") && !moved.contains("\\centering"));
    calm(cx, &doc);
    // a click that jitters at the very edge of the view is no drag
    let edge = point(on.x, view.top() + px(2.0));
    doc.update(cx, |d, cx| {
        d.dragging = true;
        d.drag_from = Some(edge);
        d.drag_pointer(point(edge.x + px(1.0), edge.y), cx);
        assert!(d.scroll_task.is_none());
        d.drag_pointer(point(edge.x + px(9.0), edge.y), cx);
        assert!(d.scroll_task.is_some());
        d.drag_over(cx);
        assert!(d.scroll_task.is_none());
    });
}

/// A picture cropped by its sidebar fields typesets with real TeX (adjustbox is added) as
/// what is left of it, and taking the crop out brings the plain command back: `cargo test --release a_picture_is_cropped
/// -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn a_picture_is_cropped(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("image-crop", DOC), "main.tex", 2);
    let off = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("figure"))
            .unwrap()
    });
    doc.update(cx, |d, cx| d.set_selection(off, off, cx));
    // how tall the picture's row is for its width
    let shape = |cx: &mut gpui_kit::VisualTestContext| {
        let [l, t, r, b] = cx.read(|cx| doc.read(cx).image_box()).unwrap().rect;
        (b - t) / (r - l)
    };
    let whole = shape(cx);
    doc.update(cx, |d, cx| {
        d.set_element_fields(&[("crop_l", "20".into()), ("crop_t", "10".into())], cx)
    });
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(src.contains("\\usepackage{adjustbox}"), "{src}");
    assert!(src.contains("\\adjincludegraphics["), "{src}");
    calm(cx, &doc);
    let status = cx.read(|cx| doc.read(cx).status.clone());
    assert!(!status.contains("LaTeX"), "{status}");
    // as wide as before, so taller by what the sides lost and less by what the top did
    let cropped = shape(cx);
    assert!(
        (cropped / whole - 0.9 / 0.8).abs() < 0.03,
        "{whole} cropped is {cropped}"
    );
    doc.update(cx, |d, cx| {
        d.set_element_fields(&[("crop_l", String::new()), ("crop_t", String::new())], cx)
    });
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(src.contains("\\includegraphics[width"), "{src}");
    assert!(!src.contains("adjincludegraphics"), "{src}");
    calm(cx, &doc);
}
