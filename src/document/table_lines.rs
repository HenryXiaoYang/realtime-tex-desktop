// Where a typeset table's column and row lines are on its page, found from its glyphs: the text of
// each cell is where the cell is, so a column's line sits in the gap after its widest text and a
// row's under its lowest baseline. The editor draws a handle on each, to drag.
use super::caret::{Char, CharMap};
use super::table::Table;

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

/// The glyphs of `map` that are in a cell of `table`, each with its cell's row and place in it.
fn cell_glyphs<'a>(
    table: &'a Table,
    map: &'a CharMap,
) -> impl Iterator<Item = (usize, usize, &'a Char)> {
    let mut cells = vec![];
    for (ri, r) in table.rows.iter().enumerate() {
        cells.extend(r.cells.iter().enumerate().map(|(ci, c)| (c, ri, ci)));
    }
    map.chars.iter().filter(|c| c.glyph).filter_map(move |c| {
        let s = c.src.as_ref()?;
        // (the cells are in the source's order)
        let i = cells.partition_point(|(cell, ..)| cell.start <= s.start);
        let &(cell, ri, ci) = cells[..i].last()?;
        (s.end <= cell.end).then_some((ri, ci, c))
    })
}

/// Each cell's extent: left, right, its baseline and the size of its text.
fn grid(table: &Table, map: &CharMap) -> Vec<Vec<Option<[f64; 4]>>> {
    let mut out: Vec<Vec<Option<[f64; 4]>>> = table
        .rows
        .iter()
        .map(|r| vec![None; r.cells.len()])
        .collect();
    for (ri, ci, c) in cell_glyphs(table, map) {
        let [x, y, w, size] = c.bbox;
        let a = out[ri][ci].get_or_insert([x, x + w, y, size]);
        *a = [a[0].min(x), a[1].max(x + w), a[2].max(y), a[3].max(size)];
    }
    out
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

/// `spans` with each column that has no text placed: between its bars when there is one at each
/// column edge, else a column gap past the column before it (or before the column after it),
/// as wide as the source fixes it or empty.
fn fill_cols(
    table: &Table,
    src: &str,
    spans: &[Option<(f64, f64)>],
    bars: &Bars,
) -> Vec<Option<(f64, f64)>> {
    let mut out = spans.to_vec();
    let width = |c: usize| table.col_width(src, c).map_or(0.0, |w| w * PT);
    if bars.xs.len() == spans.len() + 1 {
        let xs = &bars.xs;
        for (c, s) in out.iter_mut().enumerate().filter(|(_, s)| s.is_none()) {
            *s = Some((xs[c] + bars.w + TABCOLSEP, xs[c + 1] - TABCOLSEP));
        }
        return out;
    }
    for c in 1..out.len() {
        if let (None, Some((l, r))) = (out[c], out[c - 1]) {
            // a fixed width is the column's, whatever its text fills
            let right = table.col_width(src, c - 1).map_or(r, |w| l + w * PT);
            let left = right + 2.0 * TABCOLSEP;
            out[c] = Some((left, left + width(c)));
        }
    }
    for c in (0..out.len().saturating_sub(1)).rev() {
        if let (None, Some((l, _))) = (out[c], out[c + 1]) {
            let right = l - 2.0 * TABCOLSEP;
            out[c] = Some((right - width(c), right));
        }
    }
    out
}

/// Each row's first and last baseline and the size of its text (sp), from its glyphs.
fn baselines(table: &Table, map: &CharMap) -> Vec<Option<[f64; 3]>> {
    let mut out = vec![None; table.rows.len()];
    for (ri, _, c) in cell_glyphs(table, map) {
        let [_, y, _, size] = c.bbox;
        let a = out[ri].get_or_insert([y, y, size]);
        *a = [a[0].min(y), a[1].max(y), a[2].max(size)];
    }
    out
}

/// `rows` (from `baselines`) with each row that has no text placed by the rows around it, `rules`
/// the page's rules: rows between two with text share the room between them; one past the last
/// is a row's pitch under the row before it, or a strut under a rule there (`\hline`,
/// `\bottomrule`); one before the first a pitch over the row after it. The pitch is the least
/// from one row's baseline to the next with no rule between, else a `\baselineskip`.
fn fill_rows(rows: &[Option<[f64; 3]>], rules: &[[f64; 4]]) -> Vec<Option<[f64; 3]>> {
    let known: Vec<(usize, [f64; 3])> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| Some((i, (*r)?)))
        .collect();
    let Some(&(_, first)) = known.first() else {
        return rows.to_vec();
    };
    // the rules across the table: top and bottom
    let hrules: Vec<(f64, f64)> = rules
        .iter()
        .filter(|r| r[2] > r[3])
        .map(|r| (r[1], r[1] + r[3]))
        .collect();
    let ruled = |a: f64, b: f64| hrules.iter().any(|&(t, _)| t > a && t < b);
    let pitch = known
        .windows(2)
        .filter(|w| !ruled(w[0].1[1], w[1].1[0]))
        .map(|w| (w[1].1[0] - w[0].1[1]) / (w[1].0 - w[0].0) as f64)
        .reduce(f64::min)
        .unwrap_or(1.2 * first[2]);
    let mut out = rows.to_vec();
    for ri in 0..out.len() {
        if out[ri].is_some() {
            continue;
        }
        let prev = (0..ri).rev().find_map(|i| Some((i, out[i]?)));
        let next = known.iter().find(|(i, _)| *i > ri);
        let (y, size) = match (prev, next) {
            (Some((p, b)), Some(&(n, nb))) => (b[1] + (nb[0] - b[1]) / (n - p) as f64, b[2]),
            (Some((_, b)), None) => {
                // shortcut: room set under a rule (booktabs' \belowrulesep under a \midrule,
                // about 3 pt) is not seen, so such a row stands that much high; measure it from
                // a row with text under the same rule if that is ever off by too much
                let y = hrules
                    .iter()
                    .filter(|&&(t, _)| t > b[1] && t < b[1] + pitch)
                    .map(|&(_, bottom)| bottom + STRUT * pitch)
                    .fold(b[1] + pitch, f64::max);
                (y, b[2])
            }
            (None, Some(&(n, nb))) => (nb[0] - pitch * (n - ri) as f64, nb[2]),
            (None, None) => continue,
        };
        out[ri] = Some([y, y, size]);
    }
    out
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
/// line where the bars put it, when there is a bar at each column edge, else where the columns
/// and rows around it put it (`fill_cols`, `fill_rows`); rows with a `\multicolumn` are left
/// out of the columns; None when no cell has text on this page.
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
    let bars = bars(rules);
    let spans = fill_cols(table, src, &spans(table, &grid), &bars);
    let bar_rows = (bars.rows.len() == table.rows.len()).then_some(&bars.rows);
    let text = baselines(table, map);
    let filled = fill_rows(&text, rules);
    let mut out = Lines {
        bbox: [0.0; 4],
        cols: vec![],
        rows: vec![],
    };
    for (c, s) in spans.iter().enumerate() {
        let fixed = table.col_width(src, c);
        let Some((left, right)) = *s else { continue };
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
    for ri in 0..table.rows.len() {
        let space = table.row_space(src, ri);
        // a ruled row's line is its rule; its text's descent stops short of it
        let (t, y) = match (text[ri], bar_rows, filled[ri]) {
            (_, Some(rows), _) => (rows[ri][0], rows[ri][1]),
            (Some(b), None, _) | (None, None, Some(b)) => {
                (b[1] - b[2] * 0.8, b[1] + b[2] * DESCENT + space * PT)
            }
            (None, None, None) => continue,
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
    let bars = bars(rules);
    let spans = fill_cols(table, src, &spans(table, &grid), &bars);
    // a row with more lines or room under it (`\\[4pt]`) is taller: the shortest is just a strut
    let strut = STRUT
        * bars
            .rows
            .iter()
            .map(|r| r[1] - r[0])
            .fold(f64::MAX, f64::min);
    let text = baselines(table, map);
    let filled = fill_rows(&text, rules);
    // its first line: a cell wrapped over several lines (`p{}`) starts at the row's top
    let baseline = |ri: usize| {
        text[ri]
            .map(|b| b[0])
            .or_else(|| (bars.rows.len() == table.rows.len()).then(|| bars.rows[ri][0] + strut))
            .or(filled[ri].map(|b| b[0]))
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
    use crate::document::table;

    /// A map with the glyphs of each cell's first source char, at the given x and baseline.
    fn map(src: &str, t: &Table, at: &[(usize, usize, f64, f64, f64)]) -> CharMap {
        let chars = at
            .iter()
            .map(|&(r, c, x, w, y)| {
                let cell = t.rows[r].cells[c].clone();
                assert!(cell.end > cell.start, "{}", &src[cell]);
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

    /// A caret in a table asks for its lines on every frame.
    #[test]
    fn a_large_tables_lines_take_as_much_longer_as_it_is_larger() {
        use std::time::{Duration, Instant};
        // `rows` × `cols` cells of eight letters, and how long the lines take
        let time = |rows: usize, cols: usize| {
            let row = vec!["abcdefgh"; cols].join(" & ") + " \\\\\n";
            let src = format!(
                "\\begin{{tabular}}{{{}}}\n{}\\end{{tabular}}",
                "l".repeat(cols),
                row.repeat(rows)
            );
            let t = table::find(&src, 0..src.len()).unwrap();
            let mut chars = vec![];
            for (ri, r) in t.rows.iter().enumerate() {
                for (ci, cell) in r.cells.iter().enumerate() {
                    chars.extend(cell.clone().enumerate().map(|(k, at)| Char {
                        ch: 'x',
                        src: Some(at..at + 1),
                        bbox: [
                            (100 * ci + 5 * k) as f64 * PT,
                            (12 * ri) as f64 * PT,
                            5.0 * PT,
                            10.0 * PT,
                        ],
                        glyph: true,
                        font: None,
                    }));
                }
            }
            let m = CharMap {
                chars,
                stops: vec![],
                range: 0..src.len(),
            };
            let took = (0..5).map(|_| {
                let from = Instant::now();
                let l = lines(&t, &src, &m, &[]).unwrap();
                let took = from.elapsed();
                assert_eq!((l.rows.len(), l.cols.len()), (rows, cols));
                // mid-way from the end of the eighth letter to the next column's first
                assert_eq!(l.cols[1].x, 170.0 * PT);
                assert_eq!(l.rows[rows - 1].y, (12 * (rows - 1) + 3) as f64 * PT);
                took
            });
            took.min().unwrap_or(Duration::MAX)
        };
        let (small, large) = (time(20, 5), time(200, 50));
        assert!(
            large < small * 1000,
            "{small:?}, {large:?} for 100 times it"
        );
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
        // the last row has no text and no bars: a row's pitch (20 pt) under the one before
        let r = &t.rows[2].cells;
        let want = [
            (t.rows[1].cells[1].start, 40.0, 40.0),
            (r[0].start, 10.0, 60.0),
            (r[1].start, 40.0, 60.0),
        ];
        assert!(near(&got, &want), "{got:?}");
    }

    /// A `{lll}` table after a row and a column were added: neither has text, nor bars.
    const ADDED: &str =
        "\\begin{tabular}{lll}\na & b & \\\\\nc & d & \\\\\n & & \\\\\n\\end{tabular}";

    fn added() -> (Table, CharMap) {
        let t = table::find(ADDED, 0..ADDED.len()).unwrap();
        let m = map(
            ADDED,
            &t,
            &[
                (0, 0, 10.0, 5.0, 20.0),
                (0, 1, 40.0, 5.0, 20.0),
                (1, 0, 10.0, 5.0, 40.0),
                (1, 1, 40.0, 5.0, 40.0),
            ],
        );
        (t, m)
    }

    #[test]
    fn a_row_or_column_with_no_text_or_bars_has_its_line_by_those_before_it() {
        let (t, m) = added();
        let l = lines(&t, ADDED, &m, &[]).unwrap();
        // the new column starts a gap (12 pt) past the text before it, and is empty
        let xs: Vec<(usize, f64, f64)> =
            l.cols.iter().map(|c| (c.col, c.x / PT, c.width)).collect();
        assert_eq!(xs.len(), 3, "{xs:?}");
        assert!((xs[1].1 - 51.0).abs() < 1e-6, "{xs:?}");
        assert!((xs[2].1 - 63.0).abs() < 1e-6 && xs[2].2 == 0.0, "{xs:?}");
        // the new row is a row's pitch (20 pt) under the one before, its line under its strut
        assert_eq!(l.rows.len(), 3, "{l:?}");
        assert!((l.rows[2].y / PT - 63.0).abs() < 1e-6, "{l:?}");
        assert!((l.bbox[3] / PT - 63.0).abs() < 1e-6, "{l:?}");
        // and each of their cells has a stop
        let got = empty_cells(&t, ADDED, &m, &[]);
        let at = |r: usize, c: usize| t.rows[r].cells[c].start;
        let want = [
            (at(0, 2), 57.0, 20.0),
            (at(1, 2), 57.0, 40.0),
            (at(2, 0), 10.0, 60.0),
            (at(2, 1), 40.0, 60.0),
            (at(2, 2), 57.0, 60.0),
        ];
        assert!(near(&got, &want), "{got:?}");
    }

    #[test]
    fn a_column_with_no_text_before_the_first_is_a_gap_before_it() {
        let (t, m) = added();
        // only the second and third columns have text
        let m = CharMap {
            chars: m
                .chars
                .into_iter()
                .filter(|c| c.bbox[0] > 20.0 * PT)
                .collect(),
            ..m
        };
        let spans = fill_cols(&t, ADDED, &spans(&t, &grid(&t, &m)), &bars(&[]));
        assert_eq!(spans[0], Some((28.0 * PT, 28.0 * PT)), "{spans:?}");
    }

    #[test]
    fn rows_with_no_text_share_the_room_between_or_stand_under_the_last() {
        let size = 10.0 * PT;
        let row = |y: f64| Some([y * PT, y * PT, size]);
        // booktabs: a row added under the header (with a copy of its \midrule) and one under the
        // last (with a copy of its \bottomrule)
        let rule = |top: f64, h: f64| [0.0, top * PT, 100.0 * PT, h * PT];
        let rules = [
            rule(10.0, 0.8),
            rule(24.0, 0.5),
            rule(37.0, 0.5),
            rule(54.0, 0.8),
            rule(68.0, 0.8),
        ];
        let got = fill_rows(&[row(20.0), None, row(50.0), None], &rules);
        let ys: Vec<f64> = got.iter().map(|r| r.unwrap()[0] / PT).collect();
        // midway between; and with a rule between each pair of rows, a 12 pt pitch, but a strut
        // (8.4 pt) under the \bottomrule
        assert!((ys[1] - 35.0).abs() < 1e-6, "{ys:?}");
        assert!((ys[3] - (54.8 + 8.4)).abs() < 1e-6, "{ys:?}");
        // with no rules the pitch is that of the rows with text, over them too
        let got = fill_rows(&[None, row(20.0), row(35.0), None, None], &[]);
        let ys: Vec<f64> = got.iter().map(|r| r.unwrap()[0] / PT).collect();
        assert_eq!(ys, [5.0, 20.0, 35.0, 50.0, 65.0]);
        // and a table with no text stays as it is
        assert_eq!(fill_rows(&[None, None], &[]), [None, None]);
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
