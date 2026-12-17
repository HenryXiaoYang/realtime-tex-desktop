// Pinch zoom keeps the spot under the fingers where it is, measured on the laid-out pages:
// `cargo test --release zoom_ -- --ignored --nocapture`.
use super::{calm, open, scratch};
use gpui_kit::{Pixels, Point, TestAppContext, VisualTestContext, point, px};
use std::time::Duration;

const DOC: &str = "\\documentclass{article}\n\\begin{document}\nPage one.\n\n\\newpage\nPage two.\n\n\\newpage\nPage three.\n\n\\newpage\nPage four.\n\\end{document}\n";

#[gpui_kit::test]
#[ignore]
fn zoom_holds_the_spot_under_the_pointer(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("zoom-spot", DOC), "main.tex", 3);
    calm(cx, &doc);
    // page `n`'s box on screen now (window px)
    let bounds = |cx: &mut VisualTestContext, n: u32| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let b = d.page_bounds.take();
            let r = b.iter().find(|(p, _)| *p == n).map(|(_, b)| *b);
            d.page_bounds.set(b);
            r.unwrap_or_else(|| panic!("page {n} not laid out"))
        })
    };
    // the fraction of page `n` under the point `p`
    let frac = |cx: &mut VisualTestContext, n: u32, p: Point<gpui_kit::Pixels>| {
        let b = bounds(cx, n);
        (
            f32::from(p.x - b.origin.x) / f32::from(b.size.width),
            f32::from(p.y - b.origin.y) / f32::from(b.size.height),
        )
    };
    doc.update_in(cx, |d, window, cx| d.set_zoom(1.0, None, window, cx));
    cx.run_until_parked();
    for (n, from, to) in [
        (3u32, 1.0f32, 2.0f32),
        (4, 2.0, 4.0),
        (2, 4.0, 1.0),
        (4, 1.0, 3.0),
    ] {
        // bring the page's upper part to the middle of the view, then pinch on it
        doc.update_in(cx, |d, window, cx| {
            d.set_zoom(from, None, window, cx);
            let top = d.page_y(n);
            let view = d.scroll.bounds();
            d.scroll
                .set_offset(point(d.scroll.offset().x, px(-(top - 200.0)).min(px(0.0))));
            let _ = view;
            cx.notify();
        });
        cx.run_until_parked();
        let b = bounds(cx, n);
        let at = point(
            b.origin.x + b.size.width * 0.3,
            b.origin.y + b.size.height * 0.1,
        );
        let before = frac(cx, n, at);
        doc.update_in(cx, |d, window, cx| d.set_zoom(to, Some(at), window, cx));
        cx.run_until_parked();
        let after = frac(cx, n, at);
        // sideways it holds only when the page then fills the view
        let overflows = cx.read(|cx| doc.read(cx).scroll.max_offset().x > px(0.0));
        let tag = format!("page {n} {from}→{to}: {before:?} → {after:?}");
        assert!((after.1 - before.1).abs() < 0.004, "{tag}");
        if overflows {
            assert!((after.0 - before.0).abs() < 0.004, "{tag}");
        }
    }
}

#[gpui_kit::test]
#[ignore]
fn zoom_far_in_scrolls_to_both_edges(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("zoom-edges", DOC), "main.tex", 3);
    calm(cx, &doc);
    doc.update_in(cx, |d, window, cx| d.set_zoom(4.0, None, window, cx));
    cx.run_until_parked();
    let (page, view, max) = cx.read(|cx| {
        let d = doc.read(cx);
        let b = d.page_bounds.take();
        let page = b.iter().find(|(n, _)| *n == 1).map(|(_, b)| *b).unwrap();
        d.page_bounds.set(b);
        (page, d.scroll.bounds(), d.scroll.max_offset())
    });
    // wider than the view: there is room to scroll, and the left edge is not out of reach
    assert!(page.size.width > view.size.width, "{page:?} {view:?}");
    assert!(max.x > px(0.0), "{max:?}");
    doc.update_in(cx, |d, window, cx| {
        d.scroll.set_offset(point(px(0.0), d.scroll.offset().y));
        window.refresh();
        cx.notify();
    });
    cx.run_until_parked();
    let left = cx.read(|cx| {
        let d = doc.read(cx);
        let b = d.page_bounds.take();
        let r = b
            .iter()
            .find(|(n, _)| *n == 1)
            .map(|(_, b)| b.origin.x)
            .unwrap();
        d.page_bounds.set(b);
        r
    });
    assert!(
        left >= view.origin.x,
        "the page's left edge is out of reach: {left:?}"
    );
}

/// A pinch in and out in small steps, a frame each, deep in a long document: the spot under the
/// pointer stays within a pixel of where it was on every frame. Then a fast pinch out, which
/// brings pages into view: none of them shows blank.
#[gpui_kit::test]
#[ignore]
fn zoom_is_steady_on_every_frame(cx: &mut TestAppContext) {
    let pages: String = (1..=30)
        .map(|i| format!("Page {i}.\n\n\\newpage\n"))
        .collect();
    let tex =
        format!("\\documentclass{{article}}\n\\begin{{document}}\n{pages}\\end{{document}}\n");
    let (doc, cx) = open(cx, scratch("zoom-steady", &tex), "main.tex", 20);
    calm(cx, &doc);
    cx.simulate_resize(gpui_kit::size(px(1000.0), px(800.0)));
    // at `zoom`, with the view's top `by` px below page `n`'s, and the pages there drawn
    let show = |cx: &mut VisualTestContext, zoom: f32, n: u32, by: f32| {
        doc.update_in(cx, |d, window, cx| {
            d.set_zoom(zoom, None, window, cx);
            let top = d.page_y(n) + by;
            d.scroll.set_offset(point(px(0.0), px(-top)));
            cx.notify();
        });
        cx.executor().advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
    };
    // one frame of a pinch
    let pinch = |cx: &mut VisualTestContext, by: f32, at: Option<Point<Pixels>>| {
        doc.update_in(cx, |d, window, cx| d.set_zoom(d.zoom * by, at, window, cx));
        cx.executor().advance_clock(Duration::from_millis(8));
        cx.run_until_parked();
    };
    // every page's box on screen now, and the pages in view with no image
    let laid_out = |cx: &mut VisualTestContext| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let boxes = d.page_bounds.take();
            d.page_bounds.set(boxes.clone());
            let view = d.scroll.bounds();
            let bare: Vec<u32> = boxes
                .iter()
                .filter(|(n, b)| b.intersects(&view) && !d.images.contains_key(n))
                .map(|(n, _)| *n)
                .collect();
            (boxes, bare)
        })
    };
    // where 40% down page `n` is on screen
    let spot = |cx: &mut VisualTestContext, n: u32| {
        let (boxes, _) = laid_out(cx);
        let b = boxes.iter().find(|(p, _)| *p == n).unwrap().1;
        point(b.center().x, b.origin.y + b.size.height * 0.4)
    };
    let mut worst = 0f32;
    for n in [5, 12, 25] {
        for out_first in [false, true] {
            show(cx, 1.0, n, -200.0);
            let at = spot(cx, n);
            let (mut off, mut jump, mut last) = (0f32, 0f32, 0f32);
            for i in 0..160 {
                let up = (i / 40 == 0 || i / 40 == 3) != out_first;
                pinch(cx, if up { 1.017 } else { 1.0 / 1.017 }, Some(at));
                let y = f32::from(spot(cx, n).y - at.y);
                off = off.max(y.abs());
                jump = jump.max((y - last).abs());
                last = y;
            }
            println!(
                "page {n} {}: off by at most {off:.2} px, moves at most {jump:.2} px between frames",
                if out_first { "out, in" } else { "in, out" }
            );
            worst = worst.max(off);
        }
    }
    // from 400% to 40%
    show(cx, 4.0, 12, 800.0);
    assert_eq!(laid_out(cx).1, [0u32; 0], "blank before the pinch");
    let mut blank = vec![];
    for _ in 0..60 {
        pinch(cx, 0.962, None);
        let (_, bare) = laid_out(cx);
        if !bare.is_empty() {
            blank.push((cx.read(|cx| doc.read(cx).zoom), bare));
        }
    }
    println!(
        "fast pinch out from 400%: {} of 60 frames show a blank page, the first (zoom, pages) {:?}",
        blank.len(),
        blank.first()
    );
    assert!(
        worst <= 1.0 && blank.is_empty(),
        "off by {worst:.2} px, {} frames with a blank page",
        blank.len()
    );
}
