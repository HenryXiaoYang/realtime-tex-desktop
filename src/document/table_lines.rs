// Where a typeset table's column and row lines are on its page, found from its glyphs: the text of
// each cell is where the cell is, so a column's line sits in the gap after its widest text and a
// row's under its lowest baseline. The editor draws a handle on each, to drag.
use super::caret::CharMap;
use super::table::Table;
use std::ops::Range;

/// TeX points in sp.
const PT: f64 = 65536.0;
/// LaTeX's `\tabcolsep`: the room on each side of a column's text.
const TABCOLSEP: f64 = 6.0 * PT;
/// How far below its baseline a row's text reaches, in font sizes.
const DESCENT: f64 = 0.3;
/// LaTeX's array strut: the part of a row's height above its baseline.
const STRUT: f64 = 0.7;

/// A line between column `col` and the next (or the table's right edge).
#[derive(Clone, Debug, PartialEq)]
pub struct ColLine {
    pub col: usize,
    /// Where it stands (sp).
    pub x: f64,
    /// The width the column has now (pt): its fixed one, else the width of its text.
    pub width: f64,
}

/// A line under row `row`.
#[derive(Clone, Debug, PartialEq)]
pub struct RowLine {
    pub row: usize,
    /// Where it stands (sp): under the row's text and the room the source gives it.
    pub y: f64,
    /// The room under the row now (pt); None for a last row with no `\\` to keep any.
    pub space: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lines {
    /// The table's text box (sp): left, top, right, bottom.
    pub bbox: [f64; 4],
    pub cols: Vec<ColLine>,
    pub rows: Vec<RowLine>,
}

/// The extent of what one cell shows: left, right, baseline, size.
fn cell_extent(map: &CharMap, cell: &Range<usize>) -> Option<[f64; 4]> {
    map.chars
        .iter()
        .filter(|c| c.glyph)
        .filter(|c| {
            c.src
                .as_ref()
                .is_some_and(|s| s.start >= cell.start && s.end <= cell.end)
        })
        .map(|c| [c.bbox[0], c.bbox[0] + c.bbox[2], c.bbox[1], c.bbox[3]])
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].max(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
}

/// Each cell's extent: its row's baseline and the size of its text.
fn grid(table: &Table, map: &CharMap) -> Vec<Vec<Option<[f64; 4]>>> {
    table
        .rows
        .iter()
        .map(|r| r.cells.iter().map(|c| cell_extent(map, c)).collect())
        .collect()
}

/// Each column's text: where it starts and ends in any of its cells (rows with a `\multicolumn`
/// left out).
fn spans(table: &Table, grid: &[Vec<Option<[f64; 4]>>]) -> Vec<Option<(f64, f64)>> {
    let cols = table.cols();
    let span = |c: usize| {
        (0..grid.len())
            .filter(|ri| table.rows[*ri].cells.len() == cols)
            .filter_map(|ri| grid[ri][c])
            .map(|e| (e[0], e[1]))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    };
    (0..cols).map(span).collect()
}

/// The grid the tabular's vertical rules draw on its page (sp): each column edge's x, and each
/// row's top and bottom, for the bars are set in a piece for each row.
struct Bars {
    xs: Vec<f64>,
    rows: Vec<[f64; 2]>,
    /// How wide a bar is.
    w: f64,
}

/// The bars among `rules` (x, top, width, height, sp): the rules taller than wide.
fn bars(rules: &[[f64; 4]]) -> Bars {
    let bars: Vec<&[f64; 4]> = rules.iter().filter(|r| r[3] > r[2]).collect();
    let distinct = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < PT / 2.0);
        v
    };
    let xs = distinct(bars.iter().map(|r| r[0]).collect());
    let rows = distinct(bars.iter().map(|r| r[1]).collect())
        .into_iter()
        .filter_map(|top| {
            let piece = bars.iter().find(|r| (r[1] - top).abs() < PT / 2.0)?;
            Some([top, top + piece[3]])
        })
        .collect();
    Bars {
        xs,
        rows,
        w: bars.first().map_or(0.0, |r| r[2]),
    }
}

/// The lines of `table` as `map` (its page's caret map) has it set, `src` the file's text and
/// `rules` the page's rules (x, top, width, height, sp). A column or row with no text has its
/// line where the bars put it, when there is a bar at each column edge; rows with a
/// `\multicolumn` are left out of the columns; None when no cell has text on this page.
pub fn lines(table: &Table, src: &str, map: &CharMap, rules: &[[f64; 4]]) -> Option<Lines> {
    let grid = grid(table, map);
    let bbox = grid.iter().flatten().flatten().copied().reduce(|a, b| {
        [
            a[0].min(b[0]),
            a[1].max(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    })?;
    let spans = spans(table, &grid);
    let bars = bars(rules);
    let xs = (bars.xs.len() == table.cols() + 1).then_some(&bars.xs);
    let bar_rows = (bars.rows.len() == table.rows.len()).then_some(&bars.rows);
    let mut out = Lines {
        bbox: [0.0; 4],
        cols: vec![],
        rows: vec![],
    };
    for (c, s) in spans.iter().enumerate() {
        let fixed = table.col_width(src, c);
        let Some((left, right)) = *s else {
            let Some(xs) = xs else { continue };
            let text = (xs[c + 1] - xs[c] - bars.w) / PT - 2.0 * TABCOLSEP / PT;
            out.cols.push(ColLine {
                col: c,
                x: xs[c + 1],
                width: fixed.unwrap_or(text),
            });
            continue;
        };
        let width = fixed.unwrap_or((right - left) / PT);
        // a fixed width is the column's, whatever its text fills; else the line is mid-gap
        let x = match (fixed, spans.get(c + 1).copied().flatten()) {
            (Some(w), _) => left + w * PT + TABCOLSEP,
            (None, Some((next, _))) => (right + next) / 2.0,
            (None, None) => right + TABCOLSEP,
        };
        out.cols.push(ColLine { col: c, x, width });
    }
    let (mut top, mut bottom) = (f64::MAX, f64::MIN);
    for (ri, row) in grid.iter().enumerate() {
        let space = table.row_space(src, ri);
        let text = row.iter().flatten().copied().reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].max(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        });
        let (t, y) = match (text, bar_rows) {
            (Some(e), _) => (e[2] - e[3] * 0.8, e[2] + e[3] * DESCENT + space * PT),
            (None, Some(rows)) => (rows[ri][0], rows[ri][1]),
            (None, None) => continue,
        };
        top = top.min(t);
        bottom = bottom.max(y);
        out.rows.push(RowLine {
            row: ri,
            y,
            space: table.rows[ri].end.is_some().then_some(space),
        });
    }
    let right = out.cols.iter().map(|c| c.x).fold(bbox[1], f64::max);
    out.bbox = [bbox[0] - TABCOLSEP, top, right, bottom];
    Some(out)
}

/// Where text typed into each empty cell of `table` goes on this page (`map` its caret map,
/// `rules` its rules: x, top, width, height, sp): the cell's offset, x and baseline (sp).
pub fn empty_cells(
    table: &Table,
    src: &str,
    map: &CharMap,
    rules: &[[f64; 4]],
) -> Vec<(usize, f64, f64)> {
    let grid = grid(table, map);
    let spans = spans(table, &grid);
    let bars = bars(rules);
    // a row with more lines or room under it (`\\[4pt]`) is taller: the shortest is just a strut
    let strut = STRUT
        * bars
            .rows
            .iter()
            .map(|r| r[1] - r[0])
            .fold(f64::MAX, f64::min);
    // shortcut: a row with no text, in a table whose bars do not give each row's top (none, a
    // `\rule` in a cell, or a row with no bars such as a `\multicolumn{2}{c}{…}` header without
    // `|`), gets no stops; place it by the rows around it if that comes up
    let baseline = |ri: usize| {
        // its first line: a cell wrapped over several lines (`p{}`) starts at the row's top
        let cells = &table.rows[ri].cells;
        map.chars
            .iter()
            .filter(|c| c.glyph)
            .filter(|c| {
                c.src.as_ref().is_some_and(|s| {
                    cells
                        .iter()
                        .any(|cell| s.start >= cell.start && s.end <= cell.end)
                })
            })
            .map(|c| c.bbox[1])
            .reduce(f64::min)
            .or_else(|| (bars.rows.len() == table.rows.len()).then(|| bars.rows[ri][0] + strut))
    };
    let col_x = |c: usize| {
        let xs = &bars.xs;
        let (left, right) = if xs.len() == table.cols() + 1 {
            (xs[c] + bars.w + TABCOLSEP, xs[c + 1] - TABCOLSEP)
        } else {
            (*spans.get(c)?)?
        };
        Some(match table.align(src, c) {
            Some('c') => (left + right) / 2.0,
            Some('r') => right,
            _ => left,
        })
    };
    let mut out = vec![];
    for (ri, row) in table.rows.iter().enumerate() {
        for (ci, cell) in row.cells.iter().enumerate().filter(|(_, c)| c.is_empty()) {
            if let (Some(y), Some(x)) = (baseline(ri), col_x(table.col_of(src, ri, ci))) {
                out.push((cell.start, x, y));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::caret::Char;
    use crate::document::table;

    /// A map with the glyphs of each cell's first source char, at the given x and baseline.
    fn map(src: &str, t: &Table, at: &[(usize, usize, f64, f64, f64)]) -> CharMap {
        let chars = at
            .iter()
            .map(|&(r, c, x, w, y)| {
                let cell = t.rows[r].cells[c].clone();
                assert!(cell.end > cell.start, "{}", &src[cell.clone()]);
                Char {
                    ch: 'x',
                    src: Some(cell.start..cell.start + 1),
                    bbox: [x * PT, y * PT, w * PT, 10.0 * PT],
                    glyph: true,
                    font: None,
                }
            })
            .collect();
        CharMap {
            chars,
            stops: vec![],
            range: 0..src.len(),
        }
    }

    const SRC: &str = "\\begin{tabular}{ll}\na & bb \\\\\ncc & d \\\\[4pt]\n\\end{tabular}";

    #[test]
    fn a_lines_stand_in_the_gap_after_a_columns_text() {
        let t = table::find(SRC, 0..SRC.len()).unwrap();
        let m = map(
            SRC,
            &t,
            &[
                (0, 0, 10.0, 5.0, 20.0),
                (0, 1, 40.0, 10.0, 20.0),
                (1, 0, 10.0, 10.0, 40.0),
                (1, 1, 40.0, 5.0, 40.0),
            ],
        );
        let l = lines(&t, SRC, &m, &[]).unwrap();
        // column 0's text ends at 20 pt and column 1's starts at 40: the line is between
        assert_eq!(l.cols[0].col, 0);
        assert!((l.cols[0].x / PT - 30.0).abs() < 1e-6);
        assert!((l.cols[0].width - 10.0).abs() < 1e-6);
        // the last column's line is a column gap after its text
        assert!((l.cols[1].x / PT - 56.0).abs() < 1e-6, "{:?}", l.cols[1]);
        // the rows' lines are under their baselines, the second further by its 4 pt
        assert_eq!(l.rows.len(), 2);
        assert!((l.rows[0].y / PT - 23.0).abs() < 1e-6);
        assert!((l.rows[1].y / PT - (43.0 + 4.0)).abs() < 1e-6);
        assert_eq!(l.rows[1].space, Some(4.0));
    }

    #[test]
    fn a_fixed_width_column_ends_where_the_source_says() {
        let src = "\\begin{tabular}{p{50pt}l}\na & b \\\\\n\\end{tabular}";
        let t = table::find(src, 0..src.len()).unwrap();
        let m = map(src, &t, &[(0, 0, 10.0, 5.0, 20.0), (0, 1, 80.0, 5.0, 20.0)]);
        let l = lines(&t, src, &m, &[]).unwrap();
        assert!((l.cols[0].width - 50.0).abs() < 1e-6);
        assert!((l.cols[0].x / PT - (10.0 + 50.0 + 6.0)).abs() < 1e-6);
    }

    #[test]
    fn a_row_or_column_with_no_text_has_its_line_where_the_bars_put_it() {
        let src = "\\begin{tabular}{|l|l|l|}\n\\hline\na & b & \\\\\n\\hline\n & & \\\\\n\\hline\n & & \\\\\n\\hline\n\\end{tabular}";
        let t = table::find(src, 0..src.len()).unwrap();
        let m = map(src, &t, &[(0, 0, 10.0, 5.0, 20.0), (0, 1, 40.0, 5.0, 20.0)]);
        let bar = |x: f64, top: f64| [x * PT, top * PT, 0.4 * PT, 12.0 * PT];
        let mut rules = vec![];
        for top in [11.6, 24.0, 36.4] {
            rules.extend([
                bar(0.0, top),
                bar(30.0, top),
                bar(60.0, top),
                bar(90.0, top),
            ]);
        }
        let l = lines(&t, src, &m, &rules).unwrap();
        // the empty rows' lines are their bars' bottoms
        let ys: Vec<f64> = l.rows.iter().map(|r| r.y / PT).collect();
        assert_eq!(l.rows.len(), 3, "{l:?}");
        assert!(
            (ys[1] - 36.0).abs() < 1e-6 && (ys[2] - 48.4).abs() < 1e-6,
            "{ys:?}"
        );
        // the empty column's line is its right bar, its width what is inside less the gaps
        let c = &l.cols[2];
        assert_eq!(c.col, 2);
        assert!((c.x / PT - 90.0).abs() < 1e-6, "{c:?}");
        assert!((c.width - (30.0 - 0.4 - 12.0)).abs() < 1e-6, "{c:?}");
        assert!((l.bbox[3] / PT - 48.4).abs() < 1e-6, "{l:?}");
    }

    fn near(got: &[(usize, f64, f64)], want: &[(usize, f64, f64)]) -> bool {
        got.len() == want.len()
            && got.iter().zip(want).all(|(g, w)| {
                g.0 == w.0 && (g.1 / PT - w.1).abs() < 1e-6 && (g.2 / PT - w.2).abs() < 1e-6
            })
    }

    #[test]
    fn an_empty_cell_of_a_ruled_table_is_inside_its_bars_on_its_rows_strut() {
        let src = "\\begin{tabular}{|p{4cm}|c|}\n\\hline\na & b \\\\\n\\hline\n & \\\\\n\\hline\n\\end{tabular}";
        let t = table::find(src, 0..src.len()).unwrap();
        let m = map(
            src,
            &t,
            &[(0, 0, 10.0, 5.0, 20.0), (0, 1, 140.0, 5.0, 20.0)],
        );
        // a bar at each column edge for each row (12 pt tall, its baseline 8.4 pt down), and the
        // \hline under the first
        let bar = |x: f64, top: f64| [x * PT, top * PT, 0.4 * PT, 12.0 * PT];
        let mut rules = vec![[0.0, 23.6 * PT, 240.0 * PT, 0.4 * PT]];
        for top in [11.6, 24.0] {
            rules.extend([bar(0.0, top), bar(120.0, top), bar(240.0, top)]);
        }
        let (a, b) = (t.rows[1].cells[0].start, t.rows[1].cells[1].start);
        let got = empty_cells(&t, src, &m, &rules);
        // the p column's text starts a column gap inside its bar; the c column's is centred
        let want = [(a, 6.4, 32.4), (b, (126.4 + 234.0) / 2.0, 32.4)];
        assert!(near(&got, &want), "{got:?}");
    }

    #[test]
    fn an_empty_cell_of_an_unruled_table_is_under_its_columns_text() {
        let src = "\\begin{tabular}{ll}\n\\hline\na & bb \\\\\ncc & \\\\\n & \\\\\n\\end{tabular}";
        let t = table::find(src, 0..src.len()).unwrap();
        let m = map(
            src,
            &t,
            &[
                (0, 0, 10.0, 5.0, 20.0),
                (0, 1, 40.0, 10.0, 20.0),
                (1, 0, 10.0, 10.0, 40.0),
            ],
        );
        let got = empty_cells(&t, src, &m, &[[0.0, 8.0 * PT, 60.0 * PT, 0.4 * PT]]);
        // the last row has no text and no bars: nowhere to put its cells
        assert!(
            near(&got, &[(t.rows[1].cells[1].start, 40.0, 40.0)]),
            "{got:?}"
        );
    }

    #[test]
    fn an_empty_cell_beside_a_wrapped_one_is_on_the_rows_first_line() {
        let src = "\\begin{tabular}{p{2cm}l}\nlong text & \\\\\nc & d \\\\\n\\end{tabular}";
        let t = table::find(src, 0..src.len()).unwrap();
        let m = map(
            src,
            &t,
            &[
                (0, 0, 10.0, 5.0, 20.0),
                (0, 0, 10.0, 5.0, 32.0),
                (1, 0, 10.0, 5.0, 50.0),
                (1, 1, 80.0, 5.0, 50.0),
            ],
        );
        let got = empty_cells(&t, src, &m, &[]);
        assert!(
            near(&got, &[(t.rows[0].cells[1].start, 80.0, 20.0)]),
            "{got:?}"
        );
    }

    #[test]
    fn a_table_with_no_text_has_no_lines() {
        let t = table::find(SRC, 0..SRC.len()).unwrap();
        let m = map(SRC, &t, &[]);
        assert!(lines(&t, SRC, &m, &[]).is_none());
    }
}
