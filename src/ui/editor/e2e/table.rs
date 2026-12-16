// The table editor on a real document: `cargo test --release the_table_editor -- --ignored
// --nocapture`.
use super::{calm, open, scratch, wait};
use crate::document::table::{self, Borders};
use crate::document::table_lines;
use crate::ui::editor::table_panel::Op;
use gpui_kit::{EntityInputHandler, Keystroke, TestAppContext};

const DOC: &str = "\\documentclass{article}\n\\begin{document}\nBefore.\n\n\
\\begin{tabular}{|l|l|}\n\\hline\na & b \\\\\n\\hline\nc & d \\\\\n\\hline\n\\end{tabular}\n\nAfter.\n\\end{document}\n";

#[gpui_kit::test]
#[ignore]
fn the_table_editor(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("table", DOC), "main.tex", 2);
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    let cells = |cx: &mut gpui_kit::VisualTestContext| {
        let s = src(cx);
        let t = table::find(&s, 0..s.len()).unwrap();
        t.rows
            .iter()
            .map(|r| {
                r.cells
                    .iter()
                    .map(|c| s[c.clone()].to_string())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    let bi = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tabular"))
            .unwrap()
    });
    doc.update_in(cx, |d, window, cx| assert!(d.open_table(bi, window, cx)));
    cx.run_until_parked();
    cx.read(|cx| {
        let d = doc.read(cx);
        assert!(
            d.active
                .as_ref()
                .is_some_and(|a| a.panel == Some(crate::ui::editor::Panel::Table))
                && d.box_place().is_none()
        );
        assert_eq!(d.table.as_ref().map(|t| t.cell_count()), Some(4));
    });
    // a cell typed in goes into the source; one holding an `&` waits
    let set = |cx: &mut gpui_kit::VisualTestContext, r: usize, c: usize, v: &str| {
        let v = v.to_string();
        doc.update_in(cx, |d, window, cx| {
            let cell = d.table.as_ref().unwrap().cell(r, c);
            cell.update(cx, |s, cx| {
                s.set_value(String::new(), window, cx);
                s.replace_text_in_range(None, &v, window, cx);
            });
        });
        cx.run_until_parked();
    };
    set(cx, 1, 1, "x & y");
    assert_eq!(cells(cx)[1], vec!["c", "d"]);
    set(cx, 1, 1, "dee");
    assert_eq!(cells(cx)[1], vec!["c", "dee"]);
    // rows and columns next to the focused cell (the first)
    doc.update_in(cx, |d, window, cx| d.table_op(Op::RowBelow, window, cx));
    assert_eq!(cells(cx).len(), 3);
    assert_eq!(cells(cx)[1], vec!["", ""]);
    doc.update_in(cx, |d, window, cx| d.table_op(Op::ColRight, window, cx));
    assert!(src(cx).contains("{|l|l|l|}"), "{}", src(cx));
    assert_eq!(cells(cx)[0].len(), 3);
    wait(cx, &doc, "the table typeset", |d| d.spans_pending == 0);
    // the focused column's alignment, a bold header, and each way of ruling: all typeset
    doc.update_in(cx, |d, window, cx| d.table_align('r', window, cx));
    assert!(src(cx).contains("{|l|r|l|}"), "{}", src(cx));
    doc.update(cx, |d, cx| d.table_header(cx));
    assert!(
        src(cx).contains("\\textbf{a} & & \\textbf{b}"),
        "{}",
        src(cx)
    );
    for style in [
        Borders::Booktabs,
        Borders::None,
        Borders::Lines,
        Borders::Grid,
    ] {
        doc.update(cx, |d, cx| d.table_borders(style, cx));
        wait(cx, &doc, "the table typeset", |d| d.spans_pending == 0);
        calm(cx, &doc);
        let status = cx.read(|cx| doc.read(cx).status.clone());
        assert!(!status.contains("LaTeX"), "{style:?}: {status}");
        let s = src(cx);
        let t = table::find(&s, 0..s.len()).unwrap();
        assert_eq!(t.borders(&s), style, "{s}");
        if style == Borders::Booktabs {
            assert!(s.contains("\\usepackage{booktabs}"), "{s}");
        }
    }
    // Escape closes it; one undo takes every change back
    doc.update_in(cx, |d, window, cx| {
        d.on_table_key(&Keystroke::parse("escape").unwrap(), window, cx)
    });
    cx.read(|cx| {
        let d = doc.read(cx);
        assert!(d.active.is_none() && d.table.is_none());
    });
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    assert_eq!(src(cx), DOC);
}

/// A column's width and a row's room are dragged by their edges, a cell is made bold and shaded;
/// the table typesets each time, and the whole drag is one undo step. `cargo test --release
/// the_table_sizes -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn the_table_sizes(cx: &mut TestAppContext) {
    use gpui_kit::{point, px};
    let (doc, cx) = open(cx, scratch("table-sizes", DOC), "main.tex", 2);
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    let before = src(cx);
    let bi = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tabular"))
            .unwrap()
    });
    doc.update_in(cx, |d, window, cx| assert!(d.open_table(bi, window, cx)));
    cx.run_until_parked();
    // the second column's edge pulled 60 px to the right of where it starts (112 px)
    doc.update_in(cx, |d, _, cx| {
        d.table_drag_start(Some(1), None, point(px(300.0), px(50.0)), cx);
        d.table_drag_to(point(px(360.0), px(50.0)), cx);
        d.table_drag_end(cx);
    });
    cx.run_until_parked();
    let s = src(cx);
    assert!(
        s.contains("{|l|>{\\raggedright\\arraybackslash}p{") && s.contains("\\usepackage{array}"),
        "{s}"
    );
    calm(cx, &doc);
    // the first row given room under it
    doc.update_in(cx, |d, _, cx| {
        d.table_drag_start(None, Some(0), point(px(300.0), px(100.0)), cx);
        d.table_drag_to(point(px(300.0), px(112.0)), cx);
        d.table_drag_end(cx);
    });
    cx.run_until_parked();
    assert!(
        src(cx).contains("a & b \\\\[") || src(cx).contains("pt]"),
        "{}",
        src(cx)
    );
    calm(cx, &doc);
    // a cell bold and shaded
    doc.update_in(cx, |d, window, cx| {
        d.focus_cell((1, 0), window, cx);
        d.table_cell_format(|t| table::toggle_cell(t, "textbf"), &[], window, cx);
        d.table_cell_format(
            |t| table::shade_cell(t, Some("yellow!35")),
            &["colortbl", "xcolor"],
            window,
            cx,
        );
    });
    cx.run_until_parked();
    let s = src(cx);
    assert!(s.contains("\\cellcolor{yellow!35}\\textbf{c}"), "{s}");
    assert!(
        s.contains("\\usepackage{colortbl}") && s.contains("\\usepackage{xcolor}"),
        "{s}"
    );
    calm(cx, &doc);
    let status = cx.read(|cx| doc.read(cx).status.clone());
    assert!(!status.contains("LaTeX"), "{status}");
    let _ = before;
}

/// A selected table's lines are dragged on the page: a column's line sets its width, a row's the
/// room under it; the table typesets each time and each drag is one undo step. `cargo test
/// --release the_table_lines -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn the_table_lines(cx: &mut TestAppContext) {
    use crate::ui::editor::table_handles::Edge;
    use gpui_kit::{point, px};
    let (doc, cx) = open(cx, scratch("table-lines", DOC), "main.tex", 2);
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    let select = |cx: &mut gpui_kit::VisualTestContext| {
        let off = cx.read(|cx| {
            let d = doc.read(cx);
            d.blocks
                .iter()
                .position(|b| d.source[b.range.clone()].contains("tabular"))
                .unwrap()
        });
        doc.update(cx, |d, cx| d.set_selection(off, off, cx));
    };
    // the pointer position (window coordinates) of a spot on the page, sp
    let at = |cx: &mut gpui_kit::VisualTestContext, page: u32, x: f64, y: f64| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let bounds = d.page_bounds.take();
            let o = bounds
                .iter()
                .find(|(n, _)| *n == page)
                .map(|(_, b)| b.origin)
                .unwrap();
            d.page_bounds.set(bounds);
            let px_of = |v: f64| px(crate::ui::editor::page_px(v, d.zoom));
            point(o.x + px_of(x), o.y + px_of(y))
        })
    };
    calm(cx, &doc);
    select(cx);
    let lines = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| doc.read(cx).table_lines())
            .expect("the table's lines")
    };
    let (page, first) = lines(cx);
    assert_eq!(first.cols.len(), 2, "{first:?}");
    assert_eq!(first.rows.len(), 2, "{first:?}");
    // the first column's line 40 pt to the right
    let (x, y) = (first.cols[0].x, (first.bbox[1] + first.bbox[3]) / 2.0);
    let grab = at(cx, page, x, y);
    let to = at(cx, page, x + 40.0 * 65536.0, y);
    doc.update(cx, |d, cx| {
        let from = d.hit(page, grab).unwrap().0;
        d.hold_line(page, Edge::Col(0), from, first.cols[0].width, cx);
        d.line_drag_to(page, to, cx);
        d.line_drag_end(cx);
    });
    let s = src(cx);
    assert!(
        s.contains("{|>{\\raggedright\\arraybackslash}p{") && s.contains("\\usepackage{array}"),
        "{s}"
    );
    calm(cx, &doc);
    let (_, wider) = lines(cx);
    let grew = wider.cols[0].width - first.cols[0].width;
    assert!((grew - 40.0).abs() < 2.0, "{grew} pt: {wider:?}");
    // the drag was one undo step
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    assert_eq!(src(cx), DOC);
    calm(cx, &doc);
    select(cx);
    // the first row's line 10 pt down: room under it
    let (page, first) = lines(cx);
    let (x, y) = ((first.bbox[0] + first.bbox[2]) / 2.0, first.rows[0].y);
    let grab = at(cx, page, x, y);
    let to = at(cx, page, x, y + 10.0 * 65536.0);
    doc.update(cx, |d, cx| {
        let from = d.hit(page, grab).unwrap().1;
        d.hold_line(page, Edge::Row(0), from, 0.0, cx);
        d.line_drag_to(page, to, cx);
        d.line_drag_end(cx);
    });
    assert!(src(cx).contains("a & b \\\\[10pt]"), "{}", src(cx));
    calm(cx, &doc);
    let (_, taller) = lines(cx);
    // the second row's baseline is 10 pt further from the first's (a table in a line is centred
    // on it, so both rows move)
    let gap = |l: &table_lines::Lines| {
        (l.rows[1].y - (l.rows[0].y - l.rows[0].space * 65536.0)) / 65536.0
    };
    let grew = gap(&taller) - gap(&first);
    assert!((grew - 10.0).abs() < 2.0, "{grew} pt: {taller:?}");
    let status = cx.read(|cx| doc.read(cx).status.clone());
    assert!(!status.contains("LaTeX"), "{status}");
    // a click that moves nothing writes nothing and leaves no undo step
    let before = src(cx);
    let steps = cx.read(|cx| doc.read(cx).undo.len());
    doc.update(cx, |d, cx| {
        d.hold_line(page, Edge::Col(1), 0.0, 10.0, cx);
        d.line_drag_end(cx);
    });
    assert_eq!(src(cx), before);
    assert_eq!(cx.read(|cx| doc.read(cx).undo.len()), steps);
}

/// A double-click on a cell's text selects the word; one in the cell beside its text opens the
/// table editor, through real mouse events. `cargo test --release double_click_beside_a_cells_text
/// -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn double_click_beside_a_cells_text(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, point, px};
    let wide = DOC.replace("{|l|l|}", "{|p{4cm}|p{4cm}|}");
    let (doc, cx) = open(cx, scratch("table-dclick", &wide), "main.tex", 2);
    // window points of cell "a": on its glyph, and 2cm to its right, still in the cell
    let (on, beside) = cx.read(|cx| {
        let d = doc.read(cx);
        let bi = d
            .blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tabular"))
            .unwrap();
        let bounds = d.page_bounds.take();
        d.page_bounds.set(bounds.clone());
        let (page, pb) = bounds[0];
        let m = d.map_of(bi, page).unwrap();
        let a = m
            .chars
            .iter()
            .find(|c| c.ch == 'a' && c.src.is_some())
            .unwrap();
        let p = |v: f64| px(super::super::page_px(v, d.zoom));
        let y = pb.origin.y + p(a.bbox[1] - 0.25 * a.bbox[3]);
        let x = |v: f64| pb.origin.x + p(v);
        let cm = 72.27 / 2.54 * 65536.0;
        (
            point(x(a.bbox[0] + a.bbox[2] / 2.0), y),
            point(x(a.bbox[0] + 2.0 * cm), y),
        )
    });
    let dclick = |cx: &mut gpui_kit::VisualTestContext, at| {
        for n in 1..=2 {
            let (button, modifiers) = (MouseButton::Left, Modifiers::default());
            cx.simulate_event(MouseDownEvent {
                position: at,
                button,
                modifiers,
                click_count: n,
                first_mouse: false,
            });
            cx.simulate_event(MouseUpEvent {
                position: at,
                button,
                modifiers,
                click_count: n,
            });
        }
        cx.run_until_parked();
    };
    dclick(cx, on);
    cx.read(|cx| {
        let d = doc.read(cx);
        let sel = d.selection_range().map(|r| d.source[r].to_string());
        assert_eq!(sel.as_deref(), Some("a"), "on the text: the word");
        assert!(d.active.is_none(), "on the text: no editor");
    });
    dclick(cx, beside);
    cx.read(|cx| {
        let d = doc.read(cx);
        assert!(
            d.active
                .as_ref()
                .is_some_and(|a| a.panel == Some(crate::ui::editor::Panel::Table)),
            "beside the text: the table editor"
        );
    });
}

/// `tex` opened, a click (a real mouse event) at the spot `at` picks on its table's page from the
/// header's glyph `ch` (x and baseline, sp), `typed` typed, then each of `deletes` (Backspace if
/// true, else Delete) pressed: the table's cells after.
fn click_and_type(
    cx: &mut TestAppContext,
    name: &str,
    tex: &str,
    ch: char,
    at: impl Fn(f64, f64) -> (f64, f64),
    typed: &str,
    deletes: &[bool],
) -> Vec<Vec<String>> {
    use gpui_kit::{Modifiers, point, px};
    let (doc, cx) = open(cx, scratch(name, tex), "main.tex", 2);
    calm(cx, &doc);
    let spot = cx.read(|cx| {
        let d = doc.read(cx);
        let bi = d
            .blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tabular"))
            .unwrap();
        let bounds = d.page_bounds.take();
        d.page_bounds.set(bounds.clone());
        let (page, pb) = bounds[0];
        let m = d.map_of(bi, page).unwrap();
        let g = m
            .chars
            .iter()
            .find(|c| c.ch == ch && c.src.is_some())
            .unwrap();
        let (x, y) = at(g.bbox[0], g.bbox[1]);
        let p = |v: f64| px(super::super::page_px(v, d.zoom));
        point(pb.origin.x + p(x), pb.origin.y + p(y))
    });
    cx.simulate_click(spot, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_input(typed);
    calm(cx, &doc);
    for &back in deletes {
        doc.update(cx, |d, cx| d.delete(back, cx));
        calm(cx, &doc);
    }
    let s = cx.read(|cx| doc.read(cx).source.clone());
    let t = table::find(&s, 0..s.len()).unwrap();
    t.rows
        .iter()
        .map(|r| r.cells.iter().map(|c| s[c.clone()].to_string()).collect())
        .collect()
}

const PT: f64 = 65536.0;

/// A click in an empty cell of a ruled table, under its bold header, and typing: the text goes
/// into that cell. `cargo test --release typing_into_an_empty_cell -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn typing_into_an_empty_cell(cx: &mut TestAppContext) {
    let tex = "\\documentclass{article}\n\\begin{document}\nBefore.\n\n\\begin{table}[h]\n\
\\centering\n\\begin{tabular}{|p{4cm}|p{4cm}|}\n\\hline\n\
\\textbf{Physical Factors} & \\textbf{Human Factors} \\\\\n\\hline\n & \\\\\n\\hline\n & \\\\\n\
\\hline\n\\end{tabular}\n\\caption{Table}\n\\end{table}\n\nAfter.\n\\end{document}\n";
    // in the second column, in the row under the header (12.4 pt down, with its rule)
    let cells = click_and_type(
        cx,
        "table-empty-cell",
        tex,
        'H',
        |x, y| (x + 10.0 * PT, y + 10.0 * PT),
        "zz",
        &[],
    );
    let header = ["\\textbf{Physical Factors}", "\\textbf{Human Factors}"];
    assert_eq!(cells, [&header[..], &["", "zz"], &["", ""]], "{cells:?}");
}

/// The same in an unruled table, in a row that has text in its other cell. `cargo test --release
/// typing_into_an_empty_cell_of_an_unruled_table -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn typing_into_an_empty_cell_of_an_unruled_table(cx: &mut TestAppContext) {
    let tex = "\\documentclass{article}\n\\begin{document}\nBefore.\n\n\\begin{tabular}{ll}\n\
\\hline\nName & Value \\\\\n\\hline\nalpha & \\\\\nbeta & 2 \\\\\n\\hline\n\\end{tabular}\n\n\
After.\n\\end{document}\n";
    // in the column of "Value", on the baseline of "alpha"
    let cells = click_and_type(
        cx,
        "table-empty-cell-unruled",
        tex,
        'V',
        |x, y| (x + 3.0 * PT, y + 12.0 * PT),
        "zz",
        &[],
    );
    assert_eq!(
        cells,
        [["Name", "Value"], ["alpha", "zz"], ["beta", "2"]],
        "{cells:?}"
    );
}

/// Delete, then Backspace, in an empty cell between two full ones: no cell changes. `cargo test
/// --release deleting_in_an_empty_cell -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn deleting_in_an_empty_cell(cx: &mut TestAppContext) {
    let tex = "\\documentclass{article}\n\\begin{document}\nBefore.\n\n\\begin{tabular}{lll}\n\
A & & C \\\\\nD & E & F \\\\\n\\end{tabular}\n\nAfter.\n\\end{document}\n";
    // in the middle column, a row above "E"
    let cells = click_and_type(
        cx,
        "table-empty-cell-delete",
        tex,
        'E',
        |x, y| (x + PT, y - 12.0 * PT),
        "",
        &[false, true],
    );
    assert_eq!(cells, [["A", "", "C"], ["D", "E", "F"]], "{cells:?}");
}

/// Typing in a table draws it from the fast path, moved to where the table is on the page; a
/// click in a cell of an empty row then, and typing: the text goes into that cell. `cargo test
/// --release typing_into_an_empty_cell_after_an_edit -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn typing_into_an_empty_cell_after_an_edit(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, point, px};
    let tex = "\\documentclass{article}\n\\begin{document}\nBefore.\n\n\
\\begin{tabular}{|p{4cm}|p{4cm}|}\n\\hline\n\
\\textbf{Physical Factors} & \\textbf{Human Factors} \\\\\n\\hline\nClimate & Population \\\\\n\
\\hline\n & \\\\\n\\hline\n & \\\\\n\\hline\n\\end{tabular}\n\nAfter.\n\\end{document}\n";
    let (doc, cx) = open(cx, scratch("table-empty-cell-moved", tex), "main.tex", 2);
    calm(cx, &doc);
    let table = |d: &crate::ui::editor::Doc| {
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tabular"))
            .unwrap()
    };
    // the window point (x, y) sp from the left and baseline of "Climate"'s C
    let from_c = |cx: &mut gpui_kit::VisualTestContext, x: f64, y: f64| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let bounds = d.page_bounds.take();
            d.page_bounds.set(bounds.clone());
            let (page, pb) = bounds[0];
            let m = d.map_of(table(d), page).unwrap();
            let c = m
                .chars
                .iter()
                .find(|c| c.ch == 'C' && c.src.is_some())
                .unwrap();
            let p = |v: f64| px(super::super::page_px(v, d.zoom));
            point(
                pb.origin.x + p(c.bbox[0] + x),
                pb.origin.y + p(c.bbox[1] + y),
            )
        })
    };
    let at = from_c(cx, 0.0, 0.0);
    cx.simulate_click(at, Modifiers::default());
    cx.simulate_input("x");
    wait(cx, &doc, "the table from the fast path", |d| {
        d.blocks[table(d)].rows.iter().any(|r| r.row.dy != 0.0)
    });
    // in the first column, in the row under "Climate"
    let at = from_c(cx, 10.0 * PT, 10.0 * PT);
    cx.simulate_click(at, Modifiers::default());
    cx.simulate_input("zz");
    calm(cx, &doc);
    let s = cx.read(|cx| doc.read(cx).source.clone());
    let t = table::find(&s, 0..s.len()).unwrap();
    let cells: Vec<Vec<&str>> = t
        .rows
        .iter()
        .map(|r| r.cells.iter().map(|c| &s[c.clone()]).collect())
        .collect();
    let header = ["\\textbf{Physical Factors}", "\\textbf{Human Factors}"];
    assert_eq!(
        cells,
        [
            &header[..],
            &["xClimate", "Population"],
            &["zz", ""],
            &["", ""]
        ],
        "{cells:?}"
    );
}

/// Henry's demo at 150%, with real clicks (each with the move at the same spot a real one
/// carries): with the table selected, a click on the line between two empty cells, then a
/// double-click into the first empty row's left cell, select nothing and leave the source
/// alone; "Rainfall" typed then goes into that cell, and a double-click on the caption selects
/// its word. `cargo test --release clicks_into_an_empty_cell -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn clicks_into_an_empty_cell(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, MouseButton, point, px};
    let tex = "\\documentclass{article}\n\\begin{document}\n\\section{Factors}\n\
Physical and human factors, side by side.\n\n\\begin{table}[h]\n\\centering\n\
\\begin{tabular}{|p{4cm}|p{4cm}|}\n\\hline\n\
\\textbf{Physical Factors} & \\textbf{Human Factors} \\\\\n\\hline\nClimate & Population \\\\\n\
\\hline\n & \\\\\n\\hline\n & \\\\\n\\hline\n\\end{tabular}\n\\caption{Table}\n\\end{table}\n\n\
\\end{document}\n";
    let (doc, cx) = open(cx, scratch("table-clicks", tex), "main.tex", 2);
    doc.update(cx, |d, cx| {
        d.zoom = 1.5;
        cx.notify();
    });
    cx.run_until_parked();
    // the window point (x, y) sp from the left and baseline of glyph `ch`, or from x = 0 with
    // `ch` None
    let from = |cx: &mut gpui_kit::VisualTestContext, ch: Option<char>, x: f64, y: f64| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let bounds = d.page_bounds.take();
            d.page_bounds.set(bounds.clone());
            let (page, pb) = bounds[0];
            let bi = d
                .blocks
                .iter()
                .position(|b| d.source[b.range.clone()].contains("tabular"))
                .unwrap();
            let m = d.map_of(bi, page).unwrap();
            let c = m
                .chars
                .iter()
                .find(|c| c.ch == 'C' && c.src.is_some())
                .unwrap()
                .bbox;
            let g = ch.map_or([0.0, c[1]], |ch| {
                let g = m.chars.iter().find(|c| c.ch == ch && c.src.is_some());
                let g = g.unwrap().bbox;
                [g[0], g[1]]
            });
            let p = |v: f64| px(super::super::page_px(v, d.zoom));
            point(pb.origin.x + p(g[0] + x), pb.origin.y + p(g[1] + y))
        })
    };
    let click = |cx: &mut gpui_kit::VisualTestContext, at, clicks: usize| {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        for n in 1..=clicks {
            cx.simulate_event(gpui_kit::MouseDownEvent {
                position: at,
                button,
                modifiers,
                click_count: n,
                first_mouse: false,
            });
            cx.simulate_event(gpui_kit::MouseMoveEvent {
                position: at,
                pressed_button: Some(button),
                modifiers,
            });
            cx.simulate_event(gpui_kit::MouseUpEvent {
                position: at,
                button,
                modifiers,
                click_count: n,
            });
            cx.run_until_parked();
        }
    };
    let caret = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| doc.read(cx).caret.as_ref().map(|c| (c.off, c.anchor)))
    };
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    // the table selected: its lines are handles
    doc.update(cx, |d, cx| {
        let bi = d
            .blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tabular"))
            .unwrap();
        d.set_selection(bi, bi, cx);
    });
    cx.run_until_parked();
    // the first empty row: under "Climate", its cells' text 12.4 pt lower
    let row = 10.0 * PT;
    let line = cx.read(|cx| {
        doc.read(cx)
            .table_lines()
            .expect("the table's lines")
            .1
            .cols[0]
            .x
    });
    let at = from(cx, None, line, row);
    click(cx, at, 1);
    assert_eq!(src(cx), tex, "a click on a column's line");
    let cell = tex.find("\\hline\n & ").unwrap() + "\\hline\n ".len();
    let at = from(cx, Some('C'), 10.0 * PT, row);
    click(cx, at, 2);
    assert_eq!(
        caret(cx),
        Some((cell, None)),
        "a double-click in an empty cell"
    );
    cx.simulate_input("Rainfall");
    calm(cx, &doc);
    assert_eq!(
        src(cx),
        tex.replacen("\\hline\n & ", "\\hline\n Rainfall& ", 1)
    );
    let at = from(cx, Some('T'), PT, -2.0 * PT);
    click(cx, at, 2);
    let sel = cx.read(|cx| {
        let d = doc.read(cx);
        d.selection_range().map(|r| d.source[r].to_string())
    });
    assert_eq!(
        sel.as_deref(),
        Some("Table"),
        "a double-click on the caption"
    );
}
