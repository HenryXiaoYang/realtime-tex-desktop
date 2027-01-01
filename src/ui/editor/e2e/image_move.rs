// Moving a figure by dragging its picture: `cargo test --release a_figure_is_dragged -- --ignored
// --nocapture`.
use super::{calm, open, scratch};
use gpui_kit::{Modifiers, MouseButton, TestAppContext, point, px};

const DOC: &str = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nBefore.\n\n\\begin{figure}[h]\n\\centering\n\\includegraphics[width=0.3\\linewidth]{pic.png}\n\\caption{A cap}\n\\end{figure}\n\nAfter.\n\\end{document}\n";

#[gpui_kit::test]
#[ignore]
fn dragging_an_appendix_keeps_it_inside_the_environment(cx: &mut TestAppContext) {
    let text = r"\documentclass{article}
\usepackage{appendix}
\begin{document}
\begin{appendices}
\section{Blackwell}\label{sec:gpu}
GPU text.

\subsection{Details}
Details body.

\section{Architecture}
CPU text.

\section{Conclusion}
Last paragraph.
\end{appendices}
\end{document}";
    let (doc, cx) = open(cx, scratch("appendix-sections", text), "main.tex", 0);
    cx.simulate_resize(gpui_kit::size(px(1024.), px(1200.)));
    cx.update(|_, c| crate::ui::bind_keys(c));
    calm(cx, &doc);
    let (grip, to) = cx.read(|c| {
        let d = doc.read(c);
        let row =
            |title: &str| d.blocks[d.block_at(text.find(title).unwrap()).unwrap()].rows[0].bbox;
        let [x, y, _, b] = row("Blackwell");
        let [u, v, _, bottom] = row("Last paragraph");
        (
            super::menu::on_page(d, x, (y + b) * 0.5) - point(px(14.), px(0.)),
            super::menu::on_page(d, u + 20. * 65781.76, (v + bottom) * 0.5),
        )
    });
    let left = MouseButton::Left;
    let plain = Modifiers::default();
    cx.simulate_mouse_down(grip, left, plain);
    cx.simulate_mouse_move(to, Some(left), plain);
    cx.simulate_mouse_up(to, left, plain);
    calm(cx, &doc);
    let moved = super::src(cx, &doc);
    assert!(moved.find("Conclusion") < moved.find("Blackwell"));
    assert!(moved.find("Details body") < moved.find("\\end{appendices}"));
    doc.update_in(cx, |d, w, c| d.undo(w, c));
    assert_eq!(super::src(cx, &doc), text);
}

#[gpui_kit::test]
#[ignore]
fn long_press_reorders_sections_and_renumbers(cx: &mut TestAppContext) {
    let text = r"\documentclass{article}
\begin{document}
\setcounter{section}{3}
\section{Blackwell}\label{sec:gpu}
GPU text.

\subsection{Details}
Details body.

\section{Architecture}
CPU text.

\section{Conclusion}
Last paragraph.
\end{document}";
    let (doc, cx) = open(cx, scratch("held-sections", text), "main.tex", 4);
    cx.simulate_resize(gpui_kit::size(px(1024.), px(1200.)));
    cx.update(|_, c| crate::ui::bind_keys(c));
    calm(cx, &doc);
    let (from, to) = cx.read(|c| {
        let d = doc.read(c);
        let at = |key: &str| {
            let index = d.block_at(text.find(key).unwrap()).unwrap();
            let [x, y, _, b] = d.blocks[index].rows[0].bbox;
            super::menu::on_page(d, x + 20. * 65781.76, (y + b) * 0.5)
        };
        (at("Blackwell"), at("CPU text"))
    });
    let left = MouseButton::Left;
    let plain = Modifiers::default();
    let (grip, heading) = cx.read(|c| {
        let d = doc.read(c);
        let row =
            |title: &str| d.blocks[d.block_at(text.find(title).unwrap()).unwrap()].rows[0].bbox;
        let [x, y, _, bottom] = row("Blackwell");
        let [u, v, _, _] = row("Architecture");
        (
            super::menu::on_page(d, x, (y + bottom) * 0.5) - point(px(14.), px(0.)),
            super::menu::on_page(d, u + 15. * 65781.76, v + 65781.76),
        )
    });
    for start in [grip, from] {
        cx.simulate_mouse_down(start, left, plain);
        if start == grip {
            cx.read(|c| assert!(doc.read(c).moving.is_some(), "no grip"));
        }
        cx.simulate_mouse_move(heading, Some(left), plain);
        cx.simulate_mouse_up(heading, left, plain);
        let moved = super::src(cx, &doc);
        assert!(moved.find("CPU text") < moved.find("Blackwell"));
        assert!(moved.find("Details body") < moved.find("Conclusion"));
        doc.update_in(cx, |d, w, c| d.undo(w, c));
        calm(cx, &doc);
        assert_eq!(super::src(cx, &doc), text);
    }
    for cancel in [true, false] {
        cx.simulate_mouse_down(from, left, plain);
        cx.simulate_mouse_move(from + point(px(6.), px(2.)), Some(left), plain);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(450));
        cx.run_until_parked();
        cx.read(|c| assert!(doc.read(c).moving.is_some(), "heading not picked up"));
        cx.simulate_mouse_move(to, Some(left), plain);
        if cancel {
            cx.simulate_keystrokes("escape");
        }
        cx.simulate_mouse_up(to, left, plain);
        if cancel {
            assert_eq!(super::src(cx, &doc), text);
        }
    }
    calm(cx, &doc);
    cx.read(|c| {
        let d = doc.read(c);
        assert!(d.source.contains("\\section{Blackwell}\\label{sec:gpu}"));
        assert!(d.source.find("CPU text") < d.source.find("Blackwell"));
        assert!(d.source.find("Details body") < d.source.find("Conclusion"));
        let outline = d
            .outline
            .iter()
            .map(|h| (h.title.as_str(), h.number.as_deref()))
            .collect::<Vec<_>>();
        assert_eq!(
            outline,
            [
                ("Architecture", Some("4")),
                ("Blackwell", Some("5")),
                ("Details", Some("5.1")),
                ("Conclusion", Some("6"))
            ]
        );
        let printed = d.printed().split_whitespace().collect::<String>();
        assert!(
            printed.contains("4Architecture")
                && printed.contains("5Blackwell")
                && printed.contains("5.1Details"),
            "{printed}"
        );
    });
    doc.update_in(cx, |d, w, c| d.undo(w, c));
    assert_eq!(super::src(cx, &doc), text);
}

#[gpui_kit::test]
#[ignore]
fn direct_drag_moves_diagram_graph_and_table(app: &mut TestAppContext) {
    for (name, body) in [
        (
            "diagram",
            r#"\begin{tikzpicture}\node[draw] (a) at (0,0) {A};\node[draw] (b) at (3,0) {B};\draw[->] (a) -- (b);\end{tikzpicture}
% RTD drawing {"plot":false}"#,
        ),
        (
            "graph",
            r#"\begin{tikzpicture}\begin{axis}[width=6cm,height=4cm]\addplot coordinates {(0,1) (1,2) (2,0)};\end{axis}\end{tikzpicture}
% RTD drawing {"plot":true}"#,
        ),
        (
            "table",
            r"\begin{table}[h]\centering\begin{tabular}{cc}Name & Value \\ Red & 5 \\ Green & 2\end{tabular}\caption{Sample}\label{tab:sample}\end{table}",
        ),
    ] {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{pgfplots}}\n\\begin{{document}}\nBefore.\n\n{body}\n\nAfter.\n\nFinal.\n\\end{{document}}\n"
        );
        let (doc, cx) = open(
            app,
            scratch(&format!("hold-{name}"), &source),
            "main.tex",
            2,
        );
        cx.simulate_resize(gpui_kit::size(px(1024.), px(1200.)));
        calm(cx, &doc);
        let (from, to) = cx.read(|c| {
            let d = doc.read(c);
            let index = d.block_at(source.find(body).unwrap()).unwrap();
            let b = &d.blocks[index];
            assert!(!b.rows.is_empty(), "{name} has no rows");
            let [l, t, r, bottom] = d.block_bounds(index, 1).unwrap();
            let last = d.blocks.last().unwrap().rows.last().unwrap().bbox;
            (
                super::menu::on_page(d, (l + r) / 2., (t + bottom) / 2.),
                super::menu::on_page(d, l + 4. * 65781.76, last[3] + 5. * 65781.76),
            )
        });
        let left = MouseButton::Left;
        let plain = Modifiers::default();
        cx.simulate_mouse_down(from, left, plain);
        cx.simulate_mouse_up(from, left, plain);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(500));
        cx.run_until_parked();
        assert!(cx.read(|c| doc.read(c).moving.is_none()));
        cx.simulate_mouse_down(from, left, plain);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(500));
        cx.run_until_parked();
        assert!(
            cx.read(|c| doc.read(c).moving.is_none()),
            "{name} dragged without selection"
        );
        cx.simulate_mouse_up(from, left, plain);
        for click_count in 1..=2 {
            cx.simulate_event(gpui_kit::MouseDownEvent {
                position: from,
                button: left,
                modifiers: plain,
                click_count,
                first_mouse: false,
            });
            cx.simulate_event(gpui_kit::MouseUpEvent {
                position: from,
                button: left,
                modifiers: plain,
                click_count,
            });
        }
        cx.run_until_parked();
        cx.read(|c| {
            let d = doc.read(c);
            let i = d.picked().expect("double-click selects the whole block");
            assert_eq!(d.selection(), Some((i, i)));
            assert!(d.caret.is_none() && d.active.is_none());
        });
        // A fast follow-up press may be reported as click three on macOS.
        let click_count = if name == "diagram" { 3 } else { 1 };
        cx.simulate_event(gpui_kit::MouseDownEvent {
            position: from,
            button: left,
            modifiers: plain,
            click_count,
            first_mouse: false,
        });
        // No paragraph boundary crossed: a purely horizontal move has to stick.
        let dest = from + point(px(42.), px(0.));
        cx.simulate_mouse_move(dest, Some(left), plain);
        let placement = cx.read(|c| {
            let d = doc.read(c);
            assert!(d.dragging_object(), "{name} did not enter free positioning");
            assert_eq!(d.source.as_str(), source);
            let o = d.visible_objects().next().unwrap();
            assert!(o.wrap && o.picture.as_deref() == Some(body));
            let i = d.block_at(source.find(body).unwrap()).unwrap();
            let rect = d.block_bounds(i, 1).unwrap();
            assert!(
                (super::super::page_px(o.points[0] as f64 - rect[0], d.zoom) - 42.).abs() < 0.1
            );
            o.clone()
        });
        cx.simulate_mouse_up(dest, left, plain);
        calm(cx, &doc);
        super::wait(cx, &doc, "positioned block", |d| {
            !d.compiling && d.wait_layout.is_none() && d.images[&1].key.0 == d.versions[&1]
        });
        cx.read(|c| {
            let d = doc.read(c);
            assert!(!d.typeset_failed, "{name}: {}", d.log);
            assert_eq!(d.source.objects(), std::slice::from_ref(&placement));
        });
        // Check the actual exported PDF, not just the UI position or source record.
        let pdf = cx.read(|c| doc.read(c).root.join("positioned.pdf"));
        doc.update(cx, |d, c| {
            d.rtex.as_mut().unwrap().export_pdf(&pdf);
            d.export_started(&pdf, c);
        });
        super::wait(cx, &doc, "positioned export", |d| d.exporting.is_none());
        let raster = crate::render::pdf_page(&pdf, 0, 1224, 1584, true).expect("positioned PDF");
        let [l, t, r, b] = placement
            .points
            .map(|v| (2. * v as f64 / super::super::SP_PER_BP).round() as usize);
        let ink = raster
            .data()
            .chunks_exact(4)
            .enumerate()
            .filter(|(i, p)| {
                (l..r).contains(&(i % 1224)) && (t..b).contains(&(i / 1224)) && p[0] < 130
            })
            .count();
        assert!(
            ink > 100,
            "{name} missing at {l},{t}..{r},{b} in {} ({ink} ink pixels)",
            pdf.display()
        );
        cx.simulate_mouse_down(dest, left, plain);
        cx.read(|c| {
            assert!(
                doc.read(c).dragging_object(),
                "{name}: not selectable at the new position"
            )
        });
        cx.simulate_mouse_move(dest + point(px(0.), px(12.)), Some(left), plain);
        cx.simulate_mouse_up(dest + point(px(0.), px(12.)), left, plain);
        let moved = super::src(cx, &doc);
        let objects = crate::document::page_object::read(&moved);
        if name == "table" {
            // The Insert ribbon queries the character map before fresh spans arrive.
            cx.read(|c| {
                let d = doc.read(c);
                let _ = d.has_text_block();
                for i in 0..d.blocks.len() {
                    let _ = d.is_text_block(i);
                }
            });
            let record = moved.find("% rtd-object ").unwrap();
            let end = record + moved[record..].find('\n').unwrap();
            assert!(crate::document::table::find(&moved, record..end).is_none());
        }
        assert_eq!(objects.len(), 1);
        assert!(objects[0].points[1] > placement.points[1]);
        doc.update(cx, |d, c| assert!(d.remove_object(true, c)));
        assert_eq!(super::src(cx, &doc), source, "{name}: Flow lost source");
        calm(cx, &doc);
        super::wait(cx, &doc, "back in flow", |d| {
            d.wait_layout.is_none() && d.images[&1].key.0 == d.versions[&1]
        });
        for click_count in 1..=2 {
            cx.simulate_event(gpui_kit::MouseDownEvent {
                position: from,
                button: left,
                modifiers: plain,
                click_count,
                first_mouse: false,
            });
            cx.simulate_event(gpui_kit::MouseUpEvent {
                position: from,
                button: left,
                modifiers: plain,
                click_count,
            });
        }
        // Alt retains the old in-flow reorder gesture.
        cx.simulate_event(gpui_kit::MouseDownEvent {
            position: from,
            button: left,
            modifiers: Modifiers { alt: true, ..plain },
            click_count,
            first_mouse: false,
        });
        let mut timings = Vec::new();
        for i in 1..=32 {
            let start = std::time::Instant::now();
            let pos = from + gpui_kit::point(px(6. + i as f32), px(0.));
            cx.simulate_mouse_move(pos, Some(left), plain);
            cx.update(|w, c| w.draw(c).clear(c));
            timings.push(start.elapsed());
            cx.read(|c| {
                let d = doc.read(c);
                let m = d.moving.as_ref().expect("no hold needed");
                assert!(m.began() && m.ghost.is_some());
                assert!(d.images.contains_key(&m.page));
                assert_eq!(d.source.as_str(), source);
            });
        }
        timings.sort();
        eprintln!(
            "{name} event to GPUI draw: median {:?}, p95 {:?}, max {:?}",
            timings[16], timings[30], timings[31]
        );
        assert!(timings[31] < std::time::Duration::from_millis(50));
        cx.simulate_mouse_move(to, Some(left), plain);
        let before_release = std::time::Instant::now();
        cx.simulate_event(gpui_kit::MouseUpEvent {
            position: to,
            button: left,
            modifiers: plain,
            click_count,
        });
        cx.update(|w, c| w.draw(c).clear(c));
        let elapsed = before_release.elapsed();
        eprintln!("{name} drop to GPUI draw: {elapsed:?}");
        assert!(elapsed < std::time::Duration::from_millis(50));
        cx.read(|c| {
            let d = doc.read(c);
            assert!(d.images.contains_key(&1));
            assert!(d.reordered.is_some() || d.wait_layout.is_none());
        });
        let changed = super::src(cx, &doc);
        assert!(
            changed.find(body).unwrap() > changed.find("Final.").unwrap(),
            "{name}: {changed}"
        );
        calm(cx, &doc);
        cx.read(|c| assert!(!doc.read(c).typeset_failed, "{name}"));
        super::wait(cx, &doc, "the complete replacement page", |d| {
            assert!(d.images.contains_key(&1), "lost the old page");
            d.reordered.is_none() && d.wait_layout.is_none() && d.images[&1].key.0 == d.versions[&1]
        });
        doc.update_in(cx, |d, w, c| d.undo(w, c));
        assert_eq!(super::src(cx, &doc), source);
    }
}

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
    // Option-drag keeps the figure in the block flow.
    let (left, plain) = (
        Some(MouseButton::Left),
        Modifiers {
            alt: true,
            ..Default::default()
        },
    );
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
