// Tables on a real document: `cargo test --release table -- --ignored --nocapture`.
use super::{calm, open, scratch, wait};
use crate::document::table;
use crate::document::table_lines;
use gpui_kit::TestAppContext;

const DOC: &str = "\\documentclass{article}\n\\begin{document}\nBefore.\n\n\
\\begin{tabular}{|l|l|}\n\\hline\na & b \\\\\n\\hline\nc & d \\\\\n\\hline\n\\end{tabular}\n\nAfter.\n\\end{document}\n";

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
        (l.rows[1].y - (l.rows[0].y - l.rows[0].space.unwrap() * 65536.0)) / 65536.0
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

/// A double-click on a cell's text selects the word; one in the cell beside its text leaves the
/// caret there, as one click does, through real mouse events. `cargo test --release double_click_beside_a_cells_text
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
        assert!(d.active.is_none(), "beside the text: no editor");
        let s = &d.source;
        let t = table::find(s, 0..s.len()).unwrap();
        let a = t.rows[0].cells[0].clone();
        let off = d.caret.as_ref().map(|c| c.off);
        assert!(
            off.is_some_and(|o| a.contains(&o) || o == a.end),
            "beside the text: the caret in its cell, at {off:?}"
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

/// Henry's table: a ruled one with a bold header and empty rows under it.
const RULED: &str = "\\documentclass{article}\n\\begin{document}\nBefore.\n\n\\begin{table}[h]\n\
\\centering\n\\begin{tabular}{|p{4cm}|p{4cm}|}\n\\hline\n\
\\textbf{Physical Factors} & \\textbf{Human Factors} \\\\\n\\hline\n & \\\\\n\\hline\n & \\\\\n\
\\hline\n\\end{tabular}\n\\caption{Table}\n\\end{table}\n\nAfter.\n\\end{document}\n";

/// With the caret in a table, the button at the end of a row adds a row under it and the one
/// under a column adds a column after it, each one undo step, and what is typed next goes into
/// the new cell; through real mouse events. `cargo test --release table_buttons -- --ignored
/// --nocapture`.
#[gpui_kit::test]
#[ignore]
fn table_buttons_add_rows_and_columns(cx: &mut TestAppContext) {
    use crate::ui::editor::table_handles::{Edge, Op, add_spot};
    use gpui_kit::{Modifiers, point, px};
    let (doc, cx) = open(cx, scratch("table-buttons", RULED), "main.tex", 2);
    calm(cx, &doc);
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    let cells = |cx: &mut gpui_kit::VisualTestContext| {
        let s = src(cx);
        let t = table::find(&s, 0..s.len()).unwrap();
        t.rows
            .iter()
            .map(|r| r.cells.iter().map(|c| s[c.clone()].to_string()).collect())
            .collect::<Vec<Vec<String>>>()
    };
    // a window point on the table's page, from page px or a char's x and baseline (sp)
    let window_at = |cx: &mut gpui_kit::VisualTestContext,
                     f: &dyn Fn(&crate::ui::editor::Doc, u32) -> (f32, f32)| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let bounds = d.page_bounds.take();
            d.page_bounds.set(bounds.clone());
            let (page, pb) = bounds[0];
            let (x, y) = f(d, page);
            point(pb.origin.x + px(x), pb.origin.y + px(y))
        })
    };
    let click = |cx: &mut gpui_kit::VisualTestContext, at| {
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    };
    let button = |cx: &mut gpui_kit::VisualTestContext, edge: Edge| {
        window_at(cx, &|d, page| {
            let (p, lines) = d.table_lines().expect("the table's lines");
            assert_eq!(p, page);
            add_spot(&lines, edge, d.zoom).expect("a button")
        })
    };
    let cell = window_at(cx, &|d, page| {
        let bi = d
            .blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tabular"))
            .unwrap();
        let m = d.map_of(bi, page).unwrap();
        let h = m
            .chars
            .iter()
            .find(|c| c.ch == 'H' && c.src.is_some())
            .unwrap();
        let (x, y) = (h.bbox[0] + 10.0 * PT, h.bbox[1] + 10.0 * PT);
        assert_eq!(d.table_cell_at(bi, page, x, y), Some((1, 1)));
        let p = |v: f64| crate::ui::editor::page_px(v, d.zoom);
        (p(x), p(y))
    });
    click(cx, cell);
    let (_, lines) = cx
        .read(|cx| doc.read(cx).table_lines())
        .expect("the table's lines");
    assert_eq!(lines.rows.len(), 3, "{lines:?}");
    assert_eq!(lines.cols.len(), 2, "{lines:?}");

    let before = src(cx);
    let at = button(cx, Edge::Row(1));
    click(cx, at);
    let undo = cx.read(|cx| doc.read(cx).undo.last().cloned());
    assert_eq!(undo.as_ref(), Some(&before), "one undo step back to before");
    assert_eq!(cells(cx).len(), 4, "{}", src(cx));
    cx.simulate_input("zz");
    calm(cx, &doc);
    let header = ["\\textbf{Physical Factors}", "\\textbf{Human Factors}"];
    assert_eq!(
        cells(cx),
        [&header[..], &["", ""], &["zz", ""], &["", ""]],
        "{}",
        src(cx)
    );

    let before = src(cx);
    let at = button(cx, Edge::Col(0));
    click(cx, at);
    let undo = cx.read(|cx| doc.read(cx).undo.last().cloned());
    assert_eq!(undo.as_ref(), Some(&before), "one undo step back to before");
    assert!(src(cx).contains("{|p{4cm}|l|p{4cm}|}"), "{}", src(cx));
    cx.simulate_input("yy");
    calm(cx, &doc);
    let got = cells(cx);
    assert_eq!(got[2], ["zz", "yy", ""], "{}", src(cx));
    assert!(got.iter().all(|r| r.len() == 3), "{got:?}");
    let status = cx.read(|cx| doc.read(cx).status.clone());
    assert!(!status.contains("LaTeX"), "{status}");

    doc.update(cx, |d, cx| {
        let bi = d
            .blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tabular"))
            .unwrap();
        d.table_op(bi, Op::DelCol, (2, 1), cx);
        let bi = d
            .blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tabular"))
            .unwrap();
        d.table_op(bi, Op::DelRow, (2, 0), cx);
    });
    let header = ["\\textbf{Physical Factors}", "\\textbf{Human Factors}"];
    assert_eq!(
        cells(cx),
        [&header[..], &["", ""], &["", ""]],
        "{}",
        src(cx)
    );
    assert!(src(cx).contains("{|p{4cm}|p{4cm}|}"), "{}", src(cx));
    let rules = |s: &str| s.matches("\\hline").count();
    assert_eq!(rules(&src(cx)), rules(RULED), "{}", src(cx));
}

/// Typing in a table draws it from the fast path, moved to where the table is on the page; its
/// buttons stand at its lines, and a click in a cell of an empty row then, and typing: the text
/// goes into that cell. `cargo test
/// --release typing_into_an_empty_cell_after_an_edit -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn typing_into_an_empty_cell_after_an_edit(cx: &mut TestAppContext) {
    use crate::ui::editor::table_handles::{Edge, add_spot};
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
    // each row's button on the rule drawn under it, the columns' under the last
    cx.read(|cx| {
        let d = doc.read(cx);
        let (page, lines) = d.table_lines().expect("the table's lines");
        let p = |v: f64| super::super::page_px(v, d.zoom);
        let drawn: Vec<f32> = d.blocks[table(d)]
            .rows
            .iter()
            .filter(|r| r.page == page)
            .flat_map(|r| {
                let dy = r.row.dy;
                r.row.dl.lines[r.row.line]
                    .items
                    .iter()
                    .filter_map(|it| it.as_array().filter(|a| a.len() >= 5 && a[0] == "r"))
                    .map(|a| [2, 3, 4].map(|i| a[i].as_f64().unwrap_or(0.0)))
                    .filter(|[_, w, h]| w > h)
                    .map(move |[top, _, h]| p(top + dy + h / 2.0))
            })
            .collect();
        assert_eq!(lines.rows.len(), 4, "{lines:?}");
        for l in &lines.rows {
            let (_, y) = add_spot(&lines, Edge::Row(l.row), d.zoom).unwrap();
            assert!(
                drawn.iter().any(|r| (r - y).abs() <= 1.0),
                "row {}: {y} px, rules at {drawn:?}",
                l.row
            );
        }
        let last = drawn.iter().copied().fold(f32::MIN, f32::max);
        for c in &lines.cols {
            let (_, y) = add_spot(&lines, Edge::Col(c.col), d.zoom).unwrap();
            assert!(y > last, "column {}: {y} px, last rule {last}", c.col);
        }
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
