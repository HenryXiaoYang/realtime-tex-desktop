// The formula editor and Enter's line breaks on a real document: `cargo test --release
// the_formula_editor -- --ignored --nocapture`.
use super::{calm, open, scratch, wait};
use crate::ui::settings::AppSettings;
use gpui_kit::{EntityInputHandler, TestAppContext};

const DOC: &str = "\\documentclass{article}\n\\begin{document}\n\
Euler says $e^{i\\pi}+1=0$ and it is famous.\n\n\\[\n  x^2\n\\]\n\nLast one here.\n\\end{document}\n";

#[gpui_kit::test]
#[ignore]
fn the_formula_editor(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("formula", DOC), "main.tex", 2);
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    // a dollar sign at the caret opens an empty formula, the page still typeset
    let off = src(cx).find(" and it").unwrap();
    doc.update_in(cx, |d, window, cx| {
        d.set_caret(off, cx);
        d.replace_text_in_range(None, "$", window, cx);
    });
    cx.run_until_parked();
    assert!(src(cx).contains("famous") && src(cx).contains("$e^{i\\pi}+1=0$ $ $ and"));
    cx.read(|cx| {
        let d = doc.read(cx);
        assert!(
            d.active
                .as_ref()
                .is_some_and(|a| a.panel == Some(crate::ui::editor::Panel::Formula)),
            "the formula editor is open"
        );
        assert!(d.box_place().is_none(), "no box replaces the lines");
        assert!(
            d.formula_anchor(
                d.active.as_ref().unwrap().range.start,
                d.active.as_ref().unwrap().panel
            )
            .is_some()
        );
    });
    // typing in it writes the formula; a symbol goes in at the cursor
    doc.update_in(cx, |d, window, cx| {
        d.input
            .update(cx, |s, cx| s.replace_text_in_range(None, "x^2", window, cx));
    });
    cx.run_until_parked();
    doc.update_in(cx, |d, window, cx| {
        d.insert_symbol(r"\frac{‸}{}", window, cx)
    });
    cx.run_until_parked();
    assert!(src(cx).contains("$x^2\\frac{}{}$"), "{}", src(cx));
    wait(cx, &doc, "the formula typeset", |d| d.spans_pending == 0);
    // a second dollar sign closes it, the caret after the formula
    doc.update_in(cx, |d, window, cx| {
        d.input
            .update(cx, |s, cx| s.replace_text_in_range(None, "$", window, cx));
    });
    cx.run_until_parked();
    let after = src(cx);
    assert!(after.contains("$ $x^2\\frac{}{}$ and"), "{after}");
    assert!(!after.contains("\\$"), "no escaped dollar");
    cx.read(|cx| {
        let d = doc.read(cx);
        assert!(d.active.is_none());
        let end = after.find("{}$ and").unwrap() + "{}$".len();
        assert_eq!(d.caret.as_ref().map(|c| c.off), Some(end));
    });
    // a formula left blank goes with its dollar signs
    let last = after.find("Last one").unwrap();
    doc.update_in(cx, |d, window, cx| {
        d.set_caret(last, cx);
        d.replace_text_in_range(None, "$", window, cx);
        d.finish_formula(window, cx);
    });
    assert_eq!(src(cx), after);
    // an existing display formula opens by its TeX alone
    let inside = src(cx).find("x^2\n").unwrap();
    doc.update_in(cx, |d, window, cx| {
        assert!(d.open_formula(inside, inside, false, window, cx));
        assert_eq!(d.input.read(cx).value().as_ref(), "\n  x^2\n");
        d.finish_formula(window, cx);
    });
    assert_eq!(src(cx), after);
    // Enter in running text: two line breaks, no blank line; Shift-Enter: one
    cx.update(|_, cx| {
        let mut s = AppSettings::get(cx).clone();
        s.enter_no_indent = true;
        cx.set_global(s);
    });
    let at = src(cx).find("Last one").unwrap() + "Last".len();
    doc.update(cx, |d, cx| {
        d.set_caret(at, cx);
        d.enter(false, cx);
    });
    assert!(src(cx).contains("Last \\\\\\\\\none here"), "{}", src(cx));
    wait(cx, &doc, "the break typeset", |d| d.spans_pending == 0);
    let here = src(cx).find("here.").unwrap();
    doc.update(cx, |d, cx| {
        d.set_caret(here, cx);
        d.enter(true, cx);
    });
    assert!(src(cx).contains("one \\\\\nhere."), "{}", src(cx));
}

const TIKZ_DOC: &str = "\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\nBefore.\n\n\
\\begin{tikzpicture}\n  \\draw (0,0) -- (1,1);\n\\end{tikzpicture}\n\nAfter.\n\\end{document}\n";

/// A TikZ picture opens in the source panel and the Insert menu's templates go in whole.
#[gpui_kit::test]
#[ignore]
fn the_tikz_panel(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("tikz", TIKZ_DOC), "main.tex", 2);
    let bi = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tikzpicture"))
            .unwrap()
    });
    doc.update_in(cx, |d, window, cx| {
        assert!(d.open_source_panel(bi, window, cx))
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let d = doc.read(cx);
        let a = d.active.as_ref().unwrap();
        assert_eq!(a.panel, Some(crate::ui::editor::Panel::Source));
        assert!(d.box_place().is_none(), "the picture stays on the page");
        assert!(d.input.read(cx).value().contains("\\draw (0,0) -- (1,1);"));
        assert!(d.formula_anchor(a.range.start, a.panel).is_some());
    });
    // what is typed goes into the source; Escape closes the panel
    doc.update_in(cx, |d, window, cx| {
        let end = d.input.read(cx).value().len();
        d.input.update(cx, |s, cx| {
            s.set_selected_range(end..end, cx);
            s.replace_text_in_range(None, "\n% more", window, cx)
        });
    });
    cx.run_until_parked();
    assert!(cx.read(|cx| doc.read(cx).source.contains("\\end{tikzpicture}\n% more")));
    doc.update_in(cx, |d, window, cx| {
        d.on_box_key(&gpui_kit::Keystroke::parse("escape").unwrap(), window, cx)
    });
    cx.read(|cx| assert!(doc.read(cx).active.is_none()));
    // a template goes in with its package
    doc.update_in(cx, |d, window, cx| {
        let off = d.source.find("After.").unwrap();
        d.set_caret(off, cx);
        d.insert_block(crate::document::insert::TIKZ[1].1, &["tikz"], cx);
        let _ = window;
    });
    let s = cx.read(|cx| doc.read(cx).source.clone());
    assert!(s.contains("plot (\\x, {0.25*\\x*\\x})"), "{s}");
    assert_eq!(
        s.matches("\\usepackage{tikz}").count(),
        1,
        "no second package line"
    );
    wait(cx, &doc, "the picture typeset", |d| {
        d.spans_pending == 0 && !d.compiling
    });
}

/// A TikZ picture's points are dots on a canvas: dragging one moves its numbers in the source,
/// and the whole drag undoes in one step.
#[gpui_kit::test]
#[ignore]
fn the_tikz_points(cx: &mut TestAppContext) {
    use gpui_kit::{point, px};
    let (doc, cx) = open(cx, scratch("tikz-points", TIKZ_DOC), "main.tex", 2);
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    let bi = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tikzpicture"))
            .unwrap()
    });
    let before = src(cx);
    doc.update_in(cx, |d, window, cx| {
        assert!(d.open_source_panel(bi, window, cx))
    });
    cx.run_until_parked();
    // two points, a unit apart: 80 px to a unit, so 40 px right and 20 px up are 0.5 and 0.25
    doc.update_in(cx, |d, window, cx| {
        d.point_down(0, point(px(100.0), px(100.0)), 600.0, cx);
        d.point_to(point(px(140.0), px(80.0)), window, cx);
        d.point_end(cx);
    });
    cx.run_until_parked();
    assert!(
        src(cx).contains("\\draw (0.5,0.25) -- (1,1);"),
        "{}",
        src(cx)
    );
    cx.read(|cx| assert!(doc.read(cx).input.read(cx).value().contains("(0.5,0.25)")));
    // the panel closed: one undo takes the picture back
    doc.update_in(cx, |d, window, cx| {
        d.on_box_key(&gpui_kit::Keystroke::parse("escape").unwrap(), window, cx)
    });
    cx.run_until_parked();
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    cx.run_until_parked();
    assert_eq!(src(cx), before);
}

const SHAPES_DOC: &str = "\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\nBefore.\n\n\
\\begin{tikzpicture}\n  \\draw (0,0) rectangle (2,1);\n  \\draw (3,1) circle (0.5);\n  \\node at (1,1.5) {Title};\n\\end{tikzpicture}\n\nAfter.\n\\end{document}\n";

/// Labels, shapes and their styles on the canvas: a label edited, a circle's radius dragged, a
/// shape restyled and new ones placed; the picture typesets and the panel's edits undo.
/// `cargo test --release the_tikz_shapes -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn the_tikz_shapes(cx: &mut TestAppContext) {
    use crate::document::tikz::{Shape, Style};
    let (doc, cx) = open(cx, scratch("tikz-shapes", SHAPES_DOC), "main.tex", 2);
    let panel = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| doc.read(cx).input.read(cx).value().to_string())
    };
    let bi = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tikzpicture"))
            .unwrap()
    });
    doc.update_in(cx, |d, window, cx| {
        assert!(d.open_source_panel(bi, window, cx))
    });
    cx.run_until_parked();
    // the label is edited in its own input
    doc.update_in(cx, |d, window, cx| {
        d.tikz_label(0, window, cx);
        let input = d.tikz_ui_label_input().unwrap();
        input.update(cx, |s, cx| {
            s.select_all(cx);
            s.insert("", cx);
            s.replace_text_in_range(None, "Heading", window, cx);
        });
    });
    cx.run_until_parked();
    assert!(panel(cx).contains("{Heading};"), "{}", panel(cx));
    // the picked statement (the label's) drawn red, thick, with an arrow
    doc.update_in(cx, |d, window, cx| {
        d.tikz_style(Style::Stroke(Some("red")), window, cx);
        d.tikz_style(Style::Width(Some("thick")), window, cx);
        d.tikz_style(Style::Arrow, window, cx);
    });
    assert!(
        panel(cx).contains("\\node [draw=red, thick, ->] at (1,1.5)"),
        "{}",
        panel(cx)
    );
    // the circle's radius pulled out: 0.5 to 1.0 is half a unit, `scale` px a unit
    doc.update_in(cx, |d, window, cx| {
        d.tikz_pick_circle(0, 600.0, cx);
        d.radius_to(1000.0, window, cx);
    });
    assert!(panel(cx).contains("circle ("), "{}", panel(cx));
    assert!(!panel(cx).contains("circle (0.5)"), "{}", panel(cx));
    // shapes placed
    doc.update_in(cx, |d, window, cx| {
        d.tikz_add(Shape::Rectangle, 4.0, 2.0, window, cx);
        d.tikz_add(Shape::Text, 5.0, 2.0, window, cx);
        d.tikz_style(Style::Fill(Some("yellow!40")), window, cx);
    });
    let p = panel(cx);
    assert!(p.contains("\\draw (4,2) rectangle (5,2.5);"), "{p}");
    assert!(
        p.contains("\\node [fill=yellow!40] at (5,2) {Text};"),
        "{p}"
    );
    // closed, it typesets without a LaTeX error
    doc.update_in(cx, |d, window, cx| {
        d.on_box_key(&gpui_kit::Keystroke::parse("escape").unwrap(), window, cx)
    });
    calm(cx, &doc);
    let status = cx.read(|cx| doc.read(cx).status.clone());
    assert!(!status.contains("LaTeX"), "{status}");
    assert!(cx.read(|cx| doc.read(cx).source.contains("{Heading}")));
}

/// The TikZ panel checks a change before it is made: one that would leave a path without its `;`
/// is turned down and the panel says why; a good one goes in. `cargo test --release
/// the_tikz_check -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn the_tikz_check(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("tikz-check", TIKZ_DOC), "main.tex", 2);
    let bi = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tikzpicture"))
            .unwrap()
    });
    doc.update_in(cx, |d, window, cx| {
        assert!(d.open_source_panel(bi, window, cx))
    });
    cx.run_until_parked();
    let text = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| doc.read(cx).input.read(cx).value().to_string())
    };
    let good = text(cx);
    assert!(good.contains("(1,1);"), "{good}");
    // the `;` taken off: not made, the panel says which line and why
    let bad = good.replace("(1,1);", "(1,1)");
    doc.update_in(cx, |d, window, cx| d.tikz_set(bad, window, cx));
    cx.run_until_parked();
    assert_eq!(text(cx), good, "the editor keeps what it had");
    let why = cx.read(|cx| doc.read(cx).tikz_refusal()).expect("a reason");
    assert!(why.contains("no `;`") && why.contains("line 2"), "{why}");
    // a change that is fine goes in, and the reason is gone
    let better = good.replace("(1,1)", "(2,2)");
    doc.update_in(cx, |d, window, cx| d.tikz_set(better.clone(), window, cx));
    cx.run_until_parked();
    assert_eq!(text(cx), better);
    assert_eq!(cx.read(|cx| doc.read(cx).tikz_refusal()), None);
}

/// The Formula and Equation buttons open the formula editor, wherever the caret is; what is
/// typed goes in as written, one undo takes it out, and left blank nothing stays behind.
/// `cargo test the_buttons_open -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn the_buttons_open_the_formula_editor(cx: &mut TestAppContext) {
    use crate::ui::editor::Panel;
    const TEX: &str = "\\documentclass{report}\n\\usepackage{graphicx}\n\\begin{document}\n\
\\section{Heat flow}\n\nHeat moves slowly here.\n\nMore words.\n\n\\begin{itemize}\n  \\item One thing\n\\end{itemize}\n\n\
\\begin{figure}\n  \\includegraphics{pic}\n  \\caption{A caption}\n\\end{figure}\n\nLast one.\n\\end{document}\n";
    let (doc, cx) = open(cx, scratch("buttons", TEX), "main.tex", 4);
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    let write = |cx: &mut gpui_kit::VisualTestContext, tex: &str| {
        doc.update_in(cx, |d, window, cx| {
            d.input
                .update(cx, |s, cx| s.replace_text_in_range(None, tex, window, cx));
        });
        cx.run_until_parked();
        doc.update_in(cx, |d, window, cx| d.finish_formula(window, cx));
    };
    const EQUATION: &str = "\n\\begin{equation}\n  E % energy\n\\end{equation}";
    for (at, after, line) in [
        ("flow", "flow}", ""),
        ("slowly", "slowly", "\n"),
        ("words.", "words.", ""),
        ("thing", "thing", ""),
        ("A caption", "\\end{figure}", ""),
        ("Last one.", "Last one.", ""),
    ] {
        for display in [false, true] {
            for typed in ["E % energy", "E", ""] {
                if typed.contains('%') != (display && !typed.is_empty()) {
                    continue;
                }
                doc.update_in(cx, |d, window, cx| {
                    d.set_caret(TEX.find(at).unwrap() + at.len(), cx);
                    match display {
                        true => d.insert_display_math(window, cx),
                        false => d.insert_math(window, cx),
                    }
                });
                calm(cx, &doc);
                cx.read(|cx| {
                    let d = doc.read(cx);
                    let a = d.active.as_ref().expect("open");
                    assert_eq!(a.panel, Some(Panel::Formula), "{at}");
                    assert!(d.formula_anchor(a.range.start, a.panel).is_some(), "{at}");
                    // LaTeX has nothing against it while it is blank
                    assert!(!d.status.contains("LaTeX"), "{at}: {}", d.status);
                    assert!(d.problems.is_empty(), "{at}: {:?}", d.problems);
                });
                write(cx, typed);
                let want = match (typed, display) {
                    ("", _) => TEX.to_string(),
                    (_, true) => TEX.replacen(after, &format!("{after}{EQUATION}{line}"), 1),
                    (_, false) => TEX.replacen(at, &format!("{at}$E$"), 1),
                };
                assert_eq!(src(cx), want, "{at}");
                calm(cx, &doc);
                if !typed.is_empty() {
                    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
                    assert_eq!(src(cx), TEX, "{at}: one undo step");
                    calm(cx, &doc);
                }
            }
        }
    }
    // a selection is not replaced by it, nor is a formula put into another
    doc.update_in(cx, |d, window, cx| {
        d.set_caret(TEX.find("slowly").unwrap(), cx);
        d.extending(cx, |d, cx| d.move_word(1, cx));
        d.insert_math(window, cx);
    });
    write(cx, "E");
    assert_eq!(src(cx), TEX.replace("slowly", "slowly$E$"));
    let with = src(cx);
    doc.update_in(cx, |d, window, cx| {
        d.set_caret(with.find("E$").unwrap(), cx);
        d.insert_math(window, cx);
        assert!(d.active.is_none());
        assert_eq!(d.status, "Already inside a formula: edit it there");
        d.undo(window, cx);
    });
    calm(cx, &doc);
    // where there is no text yet: a new paragraph
    doc.update_in(cx, |d, window, cx| {
        d.set_caret(TEX.find("words.").unwrap() + "words.".len(), cx);
        d.enter(false, cx);
        d.insert_math(window, cx);
        assert!(d.active.is_some());
    });
    write(cx, "E");
    calm(cx, &doc);
    assert_eq!(src(cx), TEX.replace("words.", "words.\n\n$E$"));
}
