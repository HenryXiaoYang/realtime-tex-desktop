// A page of `multicols` that its columns fill: LaTeX sets them side by side as one line, and rtex
// tells it as one. Here it is the lines of the text again, which the caret, a click and the
// blocks go by.
use crate::engine::{DisplayList, Line};
use serde_json::Value;

const PT: f64 = 65536.0;

pub(super) fn cut_columns(dl: &mut DisplayList) {
    // (a display formula is set at its natural width, and a paragraph's line is of one)
    let columns = |l: &Line| l.par == Some(0) && l.gsign != 0 && l.h + l.d > 40.0 * PT;
    if !dl.lines.iter().any(columns) {
        return;
    }
    for line in std::mem::take(&mut dl.lines) {
        if columns(&line) {
            let size = |font: &Value| dl.fonts.get(&font.to_string())?.size;
            dl.lines.extend(lines_of(line, size));
        } else {
            dl.lines.push(line);
        }
    }
}

/// The lines in `all`, one after another as they are drawn: what they draw is in the same order.
fn lines_of(mut all: Line, size: impl Fn(&Value) -> Option<f64>) -> Vec<Line> {
    let items = std::mem::take(&mut all.items);
    // each with the size of its first letter
    let mut out: Vec<(Line, f64)> = vec![];
    let mut before = vec![];
    for it in items {
        let num = |i: usize| it[i].as_f64().unwrap_or(0.0);
        if it[0] != "g" {
            match out.last_mut() {
                Some((line, _)) => line.items.push(it),
                None => before.push(it),
            }
            continue;
        }
        let (x, y, end) = (num(4), num(5), num(4) + num(6));
        let size = size(&it[1]).unwrap_or(10.0 * PT);
        // (a fraction or a limit is nearer)
        let on = |(l, first): &(Line, f64)| (y - l.y).abs() <= 1.1 * size.max(*first);
        if !out.last().is_some_and(on) {
            let line = Line {
                x,
                y,
                w: 0.0,
                h: 0.0,
                d: 0.0,
                items: std::mem::take(&mut before),
                ..all.clone()
            };
            out.push((line, size));
        }
        let Some((line, _)) = out.last_mut() else {
            continue;
        };
        let right = end.max(line.x + line.w);
        line.x = x.min(line.x);
        line.w = right - line.x;
        line.h = line.h.max(line.y - y + 0.7 * size);
        line.d = line.d.max(y - line.y + 0.2 * size);
        line.items.push(it);
    }
    if out.is_empty() {
        all.items = before;
        return vec![all];
    }
    // set in from the column's edge further than a paragraph or an item is: a formula
    for column in out.chunk_by_mut(|a, b| a.0.y < b.0.y) {
        let left = column.iter().map(|l| l.0.x).fold(f64::INFINITY, f64::min);
        for (line, size) in column {
            line.gsign = i64::from(line.x - left <= 2.5 * *size);
        }
    }
    out.into_iter().map(|(line, _)| line).collect()
}
