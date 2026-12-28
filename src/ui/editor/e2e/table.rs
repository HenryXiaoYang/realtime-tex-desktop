// Tables on a real document: `cargo test --release table -- --ignored --nocapture`.
use super::{calm, open, scratch, wait};
use crate::document::table;
use crate::document::table_lines;
use crate::ui::editor::table_handles::{Insert, insert_spot};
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
    // the first column's line 40 pt to the right, with the mouse: its strip draws nothing until
    // it is held, and takes the drag
    // in the first row, clear of the strip on its bottom line
    let (x, y) = (first.cols[0].x, (first.bbox[1] + first.rows[0].y) / 2.0);
    let grab = at(cx, page, x, y);
    let to = at(cx, page, x + 40.0 * 65536.0, y);
    let left = gpui_kit::MouseButton::Left;
    let none = gpui_kit::Modifiers::default();
    cx.run_until_parked();
    cx.simulate_mouse_down(grab, left, none);
    assert!(
        cx.read(|cx| doc.read(cx).line_drag.is_some()),
        "the line held"
    );
    cx.simulate_mouse_move(to, left, none);
    cx.simulate_mouse_up(to, left, none);
    cx.run_until_parked();
    assert!(cx.read(|cx| doc.read(cx).line_drag.is_none()), "and let go");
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

/// With the caret in a table, the ⊕ left of a row line adds a row there and the one over a column
/// line adds a column there, each one undo step, and what is typed next goes into the new cell;
/// through real mouse events. The menu's row above and column left go in at the cell's row and
/// column. `cargo test --release table_buttons -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn table_buttons_add_rows_and_columns(cx: &mut TestAppContext) {
    use crate::ui::editor::table_handles::Op;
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
    click_plus(cx, &doc, Insert::Row(2));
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
    click_plus(cx, &doc, Insert::Col(1));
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

    // the menu's Insert > Rows Above and Insert > Columns to the Left, at the cell of "zz" and then of "yy"
    doc.update(cx, |d, cx| {
        d.table_op(table_block(d), Op::RowAbove, (2, 0), cx)
    });
    cx.simulate_input("up");
    calm(cx, &doc);
    doc.update(cx, |d, cx| {
        d.table_op(table_block(d), Op::ColLeft, (3, 1), cx)
    });
    cx.simulate_input("lf");
    calm(cx, &doc);
    let got = cells(cx);
    assert_eq!(got[2], ["up", "", "", ""], "{}", src(cx));
    assert_eq!(got[3], ["zz", "lf", "yy", ""], "{}", src(cx));
    assert!(src(cx).contains("{|p{4cm}|l|l|p{4cm}|}"), "{}", src(cx));
    doc.update(cx, |d, cx| {
        d.table_op(table_block(d), Op::DelCol, (3, 1), cx);
        d.table_op(table_block(d), Op::DelRow, (2, 0), cx);
    });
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

/// A table with no bars, ruled with booktabs.
const BOOKTABS: &str = "\\documentclass{article}\n\\usepackage{booktabs}\n\\begin{document}\n\
Before.\n\n\\begin{tabular}{ll}\n\\toprule\nName & Value \\\\\n\\midrule\nalpha & one \\\\\n\
beta & two \\\\\n\\bottomrule\n\\end{tabular}\n\nAfter.\n\\end{document}\n";

/// The same with no rules at all.
const UNRULED: &str = "\\documentclass{article}\n\\begin{document}\nBefore.\n\n\
\\begin{tabular}{ll}\nName & Value \\\\\nalpha & one \\\\\nbeta & two \\\\\n\\end{tabular}\n\n\
After.\n\\end{document}\n";

/// `cargo test --release table_buttons_without_bars -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn table_buttons_without_bars_booktabs(cx: &mut TestAppContext) {
    buttons_without_bars(cx, "table-buttons-booktabs", BOOKTABS);
}

#[gpui_kit::test]
#[ignore]
fn table_buttons_without_bars_unruled(cx: &mut TestAppContext) {
    buttons_without_bars(cx, "table-buttons-unruled", UNRULED);
}

/// In a table with no bars (`tex`), through real mouse events: a row added with its ⊕, the
/// caret taken elsewhere, a click back into the new row, where it is on the page (a baseline
/// under the row before), and typing: the text is in that row; the same for a column added (a
/// column gap past the one before). The new row and column have lines and ⊕s of their own.
/// Then a right-click on a new empty row and Delete > Delete Rows deletes that row; and a click on a
/// column's line (its sizing strip) that does not move places the caret.
fn buttons_without_bars(cx: &mut TestAppContext, name: &str, tex: &str) {
    use crate::ui::editor::table_handles::Op;
    use gpui_kit::{Modifiers, MouseButton, point, px};
    let (doc, cx) = open(cx, scratch(name, tex), "main.tex", 2);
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
    // the caret's row and column, by its offset in the source
    let caret_cell = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let off = d.caret.as_ref()?.off;
            let t = table::find(&d.source, 0..d.source.len())?;
            let r = t.rows.iter().rposition(|r| r.start <= off)?;
            let c = t.rows[r].cells.iter().rposition(|c| c.start <= off)?;
            Some((r, c))
        })
    };
    // a window point from a spot on the table's page (sp), worked out from the doc
    let window_at =
        |cx: &mut gpui_kit::VisualTestContext,
         f: &dyn Fn(&crate::ui::editor::Doc, usize, u32) -> (f64, f64)| {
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
                let (x, y) = f(d, bi, page);
                let p = |v: f64| px(crate::ui::editor::page_px(v, d.zoom));
                point(pb.origin.x + p(x), pb.origin.y + p(y))
            })
        };
    // glyph `ch`'s x and baseline (sp)
    let glyph = |d: &crate::ui::editor::Doc, bi: usize, page: u32, ch: char| {
        let m = d.map_of(bi, page).unwrap();
        let g = m
            .chars
            .iter()
            .find(|c| c.ch == ch && c.src.is_some())
            .unwrap_or_else(|| panic!("no {ch} on the page"))
            .bbox;
        (g[0], g[1])
    };
    let on =
        |ch: char| move |d: &crate::ui::editor::Doc, bi: usize, page: u32| glyph(d, bi, page, ch);
    // one click each, wherever the last was
    let click = |cx: &mut gpui_kit::VisualTestContext, at| {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        cx.simulate_event(gpui_kit::MouseDownEvent {
            position: at,
            button,
            modifiers,
            click_count: 1,
            first_mouse: false,
        });
        cx.simulate_event(gpui_kit::MouseUpEvent {
            position: at,
            button,
            modifiers,
            click_count: 1,
        });
        cx.run_until_parked();
    };
    let lines = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| doc.read(cx).table_lines())
            .expect("the table's lines")
            .1
    };

    // into "alpha", then a row under the last
    let at = window_at(cx, &on('p'));
    click(cx, at);
    assert_eq!(caret_cell(cx), Some((1, 0)));
    assert_eq!(lines(cx).rows.len(), 3, "{:?}", lines(cx));
    click_plus(cx, &doc, Insert::Row(3));
    calm(cx, &doc);
    assert_eq!(cells(cx).len(), 4, "{}", src(cx));
    let l = lines(cx);
    assert_eq!(l.rows.len(), 4, "the new row has a line: {l:?}");
    assert!(
        insert_spot(&l, Insert::Row(4), 1.0).is_some(),
        "and a ⊕ under it"
    );
    // away, to "two", and back: a baseline (12 pt) under "beta", at its left
    let at = window_at(cx, &on('w'));
    click(cx, at);
    assert_eq!(caret_cell(cx), Some((2, 1)));
    let at = window_at(cx, &|d, bi, page| {
        let (x, y) = glyph(d, bi, page, 'b');
        (x + PT, y + 12.0 * PT)
    });
    click(cx, at);
    assert_eq!(caret_cell(cx), Some((3, 0)), "{}", src(cx));
    cx.simulate_input("zz");
    calm(cx, &doc);
    assert_eq!(cells(cx)[3], ["zz", ""], "{}", src(cx));

    // a column after the last, then away to "Name" and back: a column gap (12 pt) past the
    // widest text of the column before, on the header's baseline
    click_plus(cx, &doc, Insert::Col(2));
    calm(cx, &doc);
    assert!(cells(cx).iter().all(|r| r.len() == 3), "{}", src(cx));
    let l = lines(cx);
    assert_eq!(l.cols.len(), 3, "the new column has a line: {l:?}");
    assert!(
        insert_spot(&l, Insert::Col(3), 1.0).is_some(),
        "and a ⊕ past it"
    );
    let at = window_at(cx, &on('N'));
    click(cx, at);
    assert_eq!(caret_cell(cx), Some((0, 0)));
    let at = window_at(cx, &|d, bi, page| {
        let t = table::find(&d.source, d.blocks[bi].range.clone()).unwrap();
        let m = d.map_of(bi, page).unwrap();
        let right = m
            .chars
            .iter()
            .filter(|c| c.glyph)
            .filter(|c| {
                c.src.as_ref().is_some_and(|s| {
                    t.rows
                        .iter()
                        .any(|r| r.cells[1].start <= s.start && s.end <= r.cells[1].end)
                })
            })
            .map(|c| c.bbox[0] + c.bbox[2])
            .fold(f64::MIN, f64::max);
        (right + 13.0 * PT, glyph(d, bi, page, 'V').1)
    });
    click(cx, at);
    assert_eq!(caret_cell(cx), Some((0, 2)), "{}", src(cx));
    cx.simulate_input("yy");
    calm(cx, &doc);
    assert_eq!(cells(cx)[0], ["Name", "Value", "yy"], "{}", src(cx));

    // a row under the header, then a right-click on it, midway from "Name" to "alpha" (the new
    // row has no text: nothing of its own to hit), and Delete Rows as the menu does it
    let before = cells(cx);
    click_plus(cx, &doc, Insert::Row(1));
    calm(cx, &doc);
    assert_eq!(cells(cx)[1], ["", "", ""], "{}", src(cx));
    let at = window_at(cx, &|d, bi, page| {
        let (x, top) = glyph(d, bi, page, 'N');
        let (_, bottom) = glyph(d, bi, page, 'p');
        (x + PT, (top + bottom) / 2.0)
    });
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    doc.update(cx, |d, cx| {
        let (page, x, y, off, _) = d.menu_target.take().expect("the right-click's spot");
        let bi = d.block_at(off.unwrap()).unwrap();
        let cell = d.table_cell_at(bi, page, x, y);
        assert_eq!(cell, Some((1, 0)));
        d.table_op(bi, Op::DelRow, cell.unwrap(), cx);
    });
    calm(cx, &doc);
    assert_eq!(cells(cx), before, "{}", src(cx));

    // the menu shut, into "alpha", then a click on the first column's line at the header: no
    // drag, the caret goes to the header
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.read(|cx| doc.read(cx).active.is_none()));
    let at = window_at(cx, &on('p'));
    click(cx, at);
    assert_eq!(caret_cell(cx), Some((1, 0)));
    let before = src(cx);
    let at = window_at(cx, &|d, bi, page| (lines_x(d), glyph(d, bi, page, 'N').1));
    click(cx, at);
    assert_eq!(src(cx), before);
    assert!(cx.read(|cx| doc.read(cx).line_drag.is_none()));
    assert_eq!(caret_cell(cx).map(|c| c.0), Some(0), "{}", src(cx));
}

/// The first column's line of the table with its handles out (sp).
fn lines_x(d: &crate::ui::editor::Doc) -> f64 {
    d.table_lines().expect("the table's lines").1.cols[0].x
}

/// Typing in a table draws it from the fast path, moved to where the table is on the page; its
/// ⊕s stand at its lines, and a click in a cell of an empty row then, and typing: the text
/// goes into that cell. `cargo test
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
    // the ⊕ of each row's line on the rule drawn there, the columns' over the first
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
            let (_, y) = insert_spot(&lines, Insert::Row(l.row + 1), d.zoom).unwrap();
            assert!(
                drawn.iter().any(|r| (r - y).abs() <= 1.0),
                "row {}: {y} px, rules at {drawn:?}",
                l.row
            );
        }
        let first = drawn.iter().copied().fold(f32::MAX, f32::min);
        for c in &lines.cols {
            let (_, y) = insert_spot(&lines, Insert::Col(c.col + 1), d.zoom).unwrap();
            assert!(y < first, "column {}: {y} px, first rule {first}", c.col);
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

/// Henry's demo: in a ruled table in a float, at 175%, text typed into the last empty row, then
/// the ⊕ under that row clicked and more typed, through real mouse events: the new row is in
/// the source and on the page, under the rows there were (the table does not move up), the text
/// goes into its first cell, and each row line's ⊕ is on the rule drawn there. `cargo test
/// --release adding_a_row_after_typing_in_a_float -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn adding_a_row_after_typing_in_a_float(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, point, px};
    let tex = "\\documentclass{article}\n\\begin{document}\n\\section{Factors}\n\
Physical and human factors, side by side.\n\n\\begin{table}[h]\n\\centering\n\
\\begin{tabular}{|p{4cm}|p{4cm}|}\n\\hline\n\
\\textbf{Physical Factors} & \\textbf{Human Factors} \\\\\n\\hline\nClimate & Population \\\\\n\
\\hline\n & \\\\\n\\hline\n & \\\\\n\\hline\n\\end{tabular}\n\\caption{Table}\n\\end{table}\n\n\
\\end{document}\n";
    let (doc, cx) = open(cx, scratch("table-float-add-row", tex), "main.tex", 2);
    doc.update(cx, |d, cx| {
        d.zoom = 1.75;
        cx.notify();
    });
    cx.run_until_parked();
    let table = |d: &crate::ui::editor::Doc| {
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tabular"))
            .unwrap()
    };
    // the rules across the table, drawn on page 1 (px from its top)
    let drawn = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| {
            let d = doc.read(cx);
            d.rules_of(table(d), 1)
                .iter()
                .filter(|[_, _, w, h]| w > h)
                .map(|[_, top, _, h]| super::super::page_px(top + h / 2.0, d.zoom))
                .collect::<Vec<f32>>()
        })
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
    let before = drawn(cx);
    assert_eq!(before.len(), 5, "{before:?}");
    // in the first column, two rows under "Climate"
    let at = from_c(cx, 10.0 * PT, 22.0 * PT);
    cx.simulate_click(at, Modifiers::default());
    cx.simulate_input("Rainfall");
    wait(cx, &doc, "the table from the fast path", |d| {
        d.blocks[table(d)].rows.iter().any(|r| r.row.dy != 0.0)
    });
    calm(cx, &doc);
    click_plus(cx, &doc, Insert::Row(4));
    calm(cx, &doc);
    cx.simulate_input("Wind");
    calm(cx, &doc);
    let cells = cx.read(|cx| {
        let s = &doc.read(cx).source;
        let t = table::find(s, 0..s.len()).unwrap();
        t.rows
            .iter()
            .map(|r| r.cells.iter().map(|c| s[c.clone()].to_string()).collect())
            .collect::<Vec<Vec<String>>>()
    });
    let header = ["\\textbf{Physical Factors}", "\\textbf{Human Factors}"];
    assert_eq!(
        cells,
        [
            &header[..],
            &["Climate", "Population"],
            &["", ""],
            &["Rainfall", ""],
            &["Wind", ""]
        ],
        "the new row, with what was typed"
    );
    let after = drawn(cx);
    assert_eq!(
        after.len(),
        6,
        "a rule over each of 5 rows and one under: {after:?}"
    );
    for (was, now) in before.iter().zip(&after) {
        assert!(
            (was - now).abs() <= 1.0,
            "the rows there were stay put: {before:?} then {after:?}"
        );
    }
    cx.read(|cx| {
        let d = doc.read(cx);
        let (_, lines) = d.table_lines().expect("the table's lines");
        assert_eq!(lines.rows.len(), 5, "{lines:?}");
        for l in &lines.rows {
            let (_, y) = insert_spot(&lines, Insert::Row(l.row + 1), d.zoom).unwrap();
            assert!(
                after.iter().any(|r| (r - y).abs() <= 1.0),
                "row {}: {y} px, rules at {after:?}",
                l.row
            );
        }
    });
}

/// Henry's demo, as he left it.
const DEMO: &str = "\\documentclass{article}\n\\begin{document}\n\\section{Factors}\n\
Physical and human factors, side by side.\n\n\\begin{table}[h]\n\\centering\n\
\\begin{tabular}{|p{4cm}|p{4cm}|}\n\\hline\n\
\\textbf{Physical Factors} & \\textbf{Human Factors} \\\\\n\\hline\nClimate & Population \\\\\n\
\\hline\n & \\\\\n\\hline\n Rainfa& \\\\\n\\hline\n  Wind&  \\\\\n \\hline\n\\end{tabular}\n\
\\caption{Table}\n\\end{table}\n\n\\end{document}";

/// Henry's demo at 175%, nothing selected and no caret, through real mouse events: the pointer
/// just left of the table beside the line between its second and third rows shows that line's
/// ⊕ (nothing further out, inside the table or away from it), and a click on it puts an empty row
/// there, one undo step, with what is typed next in it; the same over the table for a column
/// between its two, and at the top and left edges for a row over the first and a column before
/// the first. `cargo test --release word_like_insert_controls -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn word_like_insert_controls(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("table-insert-controls", DEMO), "main.tex", 2);
    doc.update(cx, |d, cx| {
        d.zoom = 1.75;
        cx.notify();
    });
    cx.run_until_parked();
    calm(cx, &doc);
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    let typed = |cx: &mut gpui_kit::VisualTestContext, text: &str| {
        cx.simulate_input(text);
        calm(cx, &doc);
    };
    assert!(cx.read(|cx| doc.read(cx).caret.is_none() && doc.read(cx).selection().is_none()));
    let header = ["\\textbf{Physical Factors}", "\\textbf{Human Factors}"];

    // the ⊕ is 12 px out from the left edge; beside the line, 4 px under it, then 20 px out
    let near = near_plus(cx, &doc, Insert::Row(2), (0.0, 4.0));
    assert_eq!(hover(cx, &doc, near), Some(Insert::Row(2)));
    let out = near_plus(cx, &doc, Insert::Row(2), (-8.0, 0.0));
    assert_eq!(hover(cx, &doc, out), Some(Insert::Row(2)));
    for (dx, dy, place) in [
        (-20.0, 0.0, "32 px out"),
        (18.0, 0.0, "inside the table"),
        (-300.0, 0.0, "away"),
    ] {
        let at = near_plus(cx, &doc, Insert::Row(2), (dx, dy));
        assert_eq!(hover(cx, &doc, at), None, "{place}");
    }
    let before = src(cx);
    click_plus(cx, &doc, Insert::Row(2));
    let undo = cx.read(|cx| doc.read(cx).undo.last().cloned());
    assert_eq!(undo.as_ref(), Some(&before), "one undo step back to before");
    typed(cx, "New");
    assert_eq!(
        cells_of(cx, &doc),
        [
            &header[..],
            &["Climate", "Population"],
            &["New", ""],
            &["", ""],
            &["Rainfa", ""],
            &["Wind", ""]
        ],
        "{}",
        src(cx)
    );

    // over the table, by the line between the columns: a column there, typed into on the
    // caret's row
    let near = near_plus(cx, &doc, Insert::Col(1), (5.0, -4.0));
    assert_eq!(hover(cx, &doc, near), Some(Insert::Col(1)));
    click_plus(cx, &doc, Insert::Col(1));
    assert!(src(cx).contains("{|p{4cm}|l|p{4cm}|}"), "{}", src(cx));
    typed(cx, "yy");
    assert_eq!(cells_of(cx, &doc)[2], ["New", "yy", ""], "{}", src(cx));

    // the top edge: a row over the first; the left edge: a column before the first
    click_plus(cx, &doc, Insert::Row(0));
    typed(cx, "T");
    assert_eq!(cells_of(cx, &doc)[0], ["T", "", ""], "{}", src(cx));
    assert_eq!(cells_of(cx, &doc)[1][0], header[0], "{}", src(cx));
    click_plus(cx, &doc, Insert::Col(0));
    assert!(src(cx).contains("{|l|p{4cm}|l|p{4cm}|}"), "{}", src(cx));
    typed(cx, "L");
    let cells = cells_of(cx, &doc);
    assert_eq!(cells[0], ["L", "T", "", ""], "{}", src(cx));
    assert!(cells.iter().all(|r| r.len() == 4), "{cells:?}");
    // still a rule over and under every row
    let s = src(cx);
    assert_eq!(s.matches("\\hline").count(), cells.len() + 1, "{s}");
    let status = cx.read(|cx| doc.read(cx).status.clone());
    assert!(!status.contains("LaTeX"), "{status}");
}

/// Henry's demo at 175%, through real clicks and keys: from "Climate", Tab goes cell to cell, row
/// by row, to the end of each cell's text, and Shift-Tab back; Tab in the last cell adds a row,
/// one undo step, and goes into its first cell. `cargo test --release tab_goes_cell_to_cell --
/// --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn tab_goes_cell_to_cell(cx: &mut TestAppContext) {
    use gpui_kit::{Modifiers, point, px};
    let (doc, cx) = open(cx, scratch("table-tab", DEMO), "main.tex", 2);
    cx.update(|_, cx| crate::ui::editor::bind_keys(cx));
    doc.update(cx, |d, cx| {
        d.zoom = 1.75;
        cx.notify();
    });
    cx.run_until_parked();
    calm(cx, &doc);
    // the caret's row and cell, and whether it is at the end of the cell's text
    let caret = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let off = d.caret.as_ref()?.off;
            let t = table::find(&d.source, 0..d.source.len())?;
            let r = t.rows.iter().rposition(|r| r.start <= off)?;
            let c = t.rows[r].cells.iter().rposition(|c| c.start <= off)?;
            Some((r, c, t.rows[r].cells[c].end == off))
        })
    };
    let at = cx.read(|cx| {
        let d = doc.read(cx);
        let bounds = d.page_bounds.take();
        d.page_bounds.set(bounds.clone());
        let (page, pb) = bounds[0];
        let m = d.map_of(table_block(d), page).unwrap();
        let c = m
            .chars
            .iter()
            .find(|c| c.ch == 'C' && c.src.is_some())
            .unwrap();
        let p = |v: f64| px(crate::ui::editor::page_px(v, d.zoom));
        point(pb.origin.x + p(c.bbox[0] + PT), pb.origin.y + p(c.bbox[1]))
    });
    cx.simulate_click(at, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(caret(cx).map(|c| (c.0, c.1)), Some((1, 0)));
    let key = |cx: &mut gpui_kit::VisualTestContext, k: &str| {
        cx.simulate_keystrokes(k);
        cx.run_until_parked();
    };
    key(cx, "tab");
    assert_eq!(caret(cx), Some((1, 1, true)), "the end of \"Population\"");
    key(cx, "tab");
    assert_eq!(caret(cx), Some((2, 0, true)), "the next row's first cell");
    key(cx, "shift-tab");
    assert_eq!(caret(cx), Some((1, 1, true)), "back");
    for _ in 0..6 {
        key(cx, "tab");
    }
    assert_eq!(caret(cx), Some((4, 1, true)), "the last cell");
    let before = cx.read(|cx| doc.read(cx).source.clone());
    key(cx, "tab");
    let undo = cx.read(|cx| doc.read(cx).undo.last().cloned());
    assert_eq!(undo.as_ref(), Some(&before), "one undo step back to before");
    assert_eq!(caret(cx).map(|c| (c.0, c.1)), Some((5, 0)), "a new row");
    cx.simulate_input("Sun");
    calm(cx, &doc);
    let cells = cells_of(cx, &doc);
    assert_eq!(cells.len(), 6, "{cells:?}");
    assert_eq!(cells[4], ["Wind", ""]);
    assert_eq!(cells[5], ["Sun", ""]);
}

/// Henry's demo as on screen: the untouched document in its project window at 175%, a click into
/// the last empty row's first cell and "Rainfall" typed a key at a time, rtex answering between
/// keys: only that cell changes in the source, and the page shows it. `cargo test --release
/// typing_keys_into_the_last_empty_row -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn typing_keys_into_the_last_empty_row(cx: &mut TestAppContext) {
    use crate::ui::settings::AppSettings;
    use crate::ui::workspace::Workspace;
    use gpui_kit::{Modifiers, Window, point, px, size};
    let tex = "\\documentclass{article}\n\\begin{document}\n\\section{Factors}\n\
Physical and human factors, side by side.\n\n\\begin{table}[h]\n\\centering\n\
\\begin{tabular}{|p{4cm}|p{4cm}|}\n\\hline\n\
\\textbf{Physical Factors} & \\textbf{Human Factors} \\\\\n\\hline\nClimate & Population \\\\\n\
\\hline\n & \\\\\n\\hline\n & \\\\\n\\hline\n\\end{tabular}\n\\caption{Table}\n\\end{table}\n\n\
\\end{document}\n";
    let dir = scratch("table-keys-project", tex);
    cx.executor().allow_parking();
    cx.update(|cx| {
        crate::ui::init(cx);
        cx.set_global(AppSettings {
            tour_seen: true,
            autosave: false,
            ..AppSettings::default()
        });
    });
    crate::engine::configure("", "/Library/TeX/texbin");
    let (ws, cx) = cx.add_window_view(|window: &mut Window, cx| {
        Workspace::new(dir.clone(), Some("main.tex".into()), window, cx)
    });
    cx.simulate_resize(size(px(1460.0), px(900.0)));
    let doc = cx
        .read(|cx| ws.read(cx).active_doc())
        .expect("main.tex open");
    wait(cx, &doc, "the first layout", |d| {
        d.spans_pending == 0 && d.blocks.iter().filter(|b| !b.rows.is_empty()).count() > 2
    });
    calm(cx, &doc);
    doc.update_in(cx, |d, window, cx| d.set_zoom(1.75, None, window, cx));
    cx.run_until_parked();
    let table = |d: &crate::ui::editor::Doc| {
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("tabular"))
            .unwrap()
    };
    let at = cx.read(|cx| {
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
            pb.origin.x + p(c.bbox[0] + 10.0 * PT),
            pb.origin.y + p(c.bbox[1] + 22.0 * PT),
        )
    });
    cx.simulate_click(at, Modifiers::default());
    for k in ["R", "a", "i", "n", "f", "a", "l", "l"] {
        cx.simulate_keystrokes(k);
        std::thread::sleep(std::time::Duration::from_millis(30));
        cx.run_until_parked();
    }
    calm(cx, &doc);
    let s = cx.read(|cx| doc.read(cx).source.clone());
    assert_eq!(
        s,
        tex.replace(" & \\\\\n\\hline\n\\end", " Rainfall& \\\\\n\\hline\n\\end")
    );
    let shown = cx.read(|cx| {
        let d = doc.read(cx);
        let page = d.page_bounds.take();
        d.page_bounds.set(page.clone());
        let m = d.map_of(table(d), page[0].0).unwrap();
        m.chars.iter().map(|c| c.ch).collect::<String>()
    });
    assert!(shown.contains("Rainfall"), "{shown}");
    let _ = std::fs::remove_dir_all(&dir);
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

/// The block of the first table in `d`.
fn table_block(d: &crate::ui::editor::Doc) -> usize {
    d.blocks
        .iter()
        .position(|b| d.source[b.range.clone()].contains("tabular"))
        .expect("a table")
}

/// The window point (`dx`, `dy`) px from the ⊕ at grid line `at` of the first table, on the first
/// page that has its lines.
fn near_plus(
    cx: &mut gpui_kit::VisualTestContext,
    doc: &gpui_kit::Entity<crate::ui::editor::Doc>,
    at: Insert,
    (dx, dy): (f32, f32),
) -> gpui_kit::Point<gpui_kit::Pixels> {
    use gpui_kit::{point, px};
    cx.read(|cx| {
        let d = doc.read(cx);
        let bounds = d.page_bounds.take();
        d.page_bounds.set(bounds.clone());
        let bi = table_block(d);
        let (lines, pb) = bounds
            .iter()
            .find_map(|(n, b)| Some((d.lines_of(bi, *n)?, *b)))
            .expect("the table's lines");
        let (x, y) = insert_spot(&lines, at, d.zoom).expect("a ⊕");
        point(pb.origin.x + px(x + dx), pb.origin.y + px(y + dy))
    })
}

/// The pointer moved to `to`, as a real move: the grid line whose ⊕ it shows.
fn hover(
    cx: &mut gpui_kit::VisualTestContext,
    doc: &gpui_kit::Entity<crate::ui::editor::Doc>,
    to: gpui_kit::Point<gpui_kit::Pixels>,
) -> Option<Insert> {
    cx.simulate_mouse_move(to, None, gpui_kit::Modifiers::default());
    cx.run_until_parked();
    cx.read(|cx| doc.read(cx).table_insert.map(|t| t.2))
}

/// The pointer to the ⊕ at grid line `at`, where it shows, and a click on it.
fn click_plus(
    cx: &mut gpui_kit::VisualTestContext,
    doc: &gpui_kit::Entity<crate::ui::editor::Doc>,
    at: Insert,
) {
    let to = near_plus(cx, doc, at, (0.0, 0.0));
    assert_eq!(hover(cx, doc, to), Some(at), "the ⊕ shows");
    cx.simulate_click(to, gpui_kit::Modifiers::default());
    cx.run_until_parked();
}

/// The text of each cell of the first table in `doc`'s source.
fn cells_of(
    cx: &mut gpui_kit::VisualTestContext,
    doc: &gpui_kit::Entity<crate::ui::editor::Doc>,
) -> Vec<Vec<String>> {
    cx.read(|cx| {
        let s = &doc.read(cx).source;
        let t = table::find(s, 0..s.len()).expect("a table");
        t.rows
            .iter()
            .map(|r| r.cells.iter().map(|c| s[c.clone()].to_string()).collect())
            .collect()
    })
}

#[gpui_kit::test]
#[ignore]
fn spreadsheet_cells_typeset_and_undo_together(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("table-spreadsheet", DOC), "main.tex", 2);
    doc.update(cx, |d, cx| {
        let at = d.source.find("a & b").unwrap();
        d.set_caret(at, cx);
        d.paste_grid(table::Grid::parse("A&B\t50%\nX\tY").unwrap(), cx);
        assert!(d.source.contains(r"A\&B & 50\%"), "{}", d.status);
        assert!(d.source.contains("X & Y"));
    });
    super::typesets_and_undoes(cx, &doc, DOC, "spreadsheet cells");
}
