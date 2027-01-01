// A `tabular` in its source: where each cell's TeX is, and the edits that add and remove rows and
// columns and size them. Cells are kept as the TeX they are (a `\multicolumn`, a nested
// environment), so nothing is lost by editing the one beside it.
use super::scan::{comment_start, is_cmd, opts_close, uncommented};
use std::ops::Range;

pub struct Table {
    /// The column spec, inside its braces.
    pub spec: Range<usize>,
    /// From after the spec's `}` to the `\end{tabular}`.
    pub body: Range<usize>,
    pub rows: Vec<Row>,
}

pub struct Row {
    /// Each cell's TeX, without the space around it (an empty cell: where text goes).
    pub cells: Vec<Range<usize>>,
    /// Where its first cell's text starts, after the rules (`\hline`) above it.
    pub start: usize,
    /// Its `\\` (and `[2pt]`), if it has one.
    pub end: Option<Range<usize>>,
}

/// A source change: `range` becomes `text`.
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
}

const RULES: &[&str] = &[
    "\\hline",
    "\\toprule",
    "\\midrule",
    "\\bottomrule",
    "\\cline",
    "\\cmidrule",
];

/// The first `\begin{tabular}{…}` in `block` (a range of `src`), parsed.
pub fn find(src: &str, block: Range<usize>) -> Option<Table> {
    // (in `\\end{tabular}` the backslash is a row's end, and `end{tabular}` a cell's text)
    let live = |r: Range<usize>, command: &str| {
        let mut places = src.get(r.clone())?.match_indices(command);
        places.find_map(|(i, _)| is_cmd(src.as_bytes(), r.start + i).then_some(r.start + i))
    };
    let begin = live(block.clone(), "\\begin{tabular}")? + "\\begin{tabular}".len();
    let open = begin + src[begin..].find(|c: char| !c.is_whitespace())?;
    if !src[open..].starts_with('{') {
        return None;
    }
    let close = group_end(src, open)?;
    let end = live(close + 1..block.end, "\\end{tabular}")?;
    parse(src, open + 1..close, close + 1..end)
}

/// The `}` closing the `{` at `open`.
fn group_end(src: &str, open: usize) -> Option<usize> {
    src.get(open..)?;
    super::scan::group_close(src, open)
}

/// Where the rules at the start of `s` (`\\hline`…, white space between them) end; 0 with none.
fn rules_len(s: &str) -> usize {
    let mut at = 0;
    loop {
        let rest = &s[at..];
        let trimmed = rest.trim_start();
        let skipped = rest.len() - trimmed.len();
        let Some(rule) = RULES.iter().find(|r| trimmed.starts_with(**r)) else {
            return at;
        };
        at += skipped + rule.len();
        // a `\cline{2-3}` or `\cmidrule(lr){2-3}` has its arguments
        while let Some(c) = s[at..].chars().next().filter(|c| matches!(c, '(' | '{')) {
            let close = if c == '(' {
                s[at..].find(')').map(|i| at + i)
            } else {
                group_end(s, at)
            };
            match close {
                Some(i) => at = i + 1,
                None => return at,
            }
        }
    }
}

fn parse(src: &str, spec: Range<usize>, body: Range<usize>) -> Option<Table> {
    let b = src.as_bytes();
    let (mut i, mut depth, mut envs) = (body.start, 0i32, 0i32);
    let (mut amps, mut breaks): (Vec<usize>, Vec<Range<usize>>) = (vec![], vec![]);
    while i < body.end {
        match b[i] {
            b'\\' if b.get(i + 1) == Some(&b'\\') => {
                if depth == 0 && envs == 0 {
                    let mut e = i + 2;
                    if b.get(e) == Some(&b'*') {
                        e += 1;
                    }
                    if b.get(e) == Some(&b'[')
                        && let Some(k) = src[e..body.end].find(']')
                    {
                        e += k + 1;
                    }
                    breaks.push(i..e);
                    i = e;
                    continue;
                }
                i += 2;
            }
            b'\\' if src[i..].starts_with("\\begin{") => {
                envs += 1;
                i += 7;
            }
            b'\\' if src[i..].starts_with("\\end{") => {
                envs -= 1;
                i += 5;
            }
            b'\\' => i += 2,
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                i += 1;
            }
            b'&' if depth == 0 && envs == 0 => {
                amps.push(i);
                i += 1;
            }
            b'%' => {
                while i < body.end && b[i] != b'\n' {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    if depth != 0 || envs != 0 {
        return None;
    }
    let mut rows = vec![];
    let mut from = body.start;
    for k in 0..=breaks.len() {
        let to = breaks.get(k).map_or(body.end, |r| r.start);
        let after_rules = from + rules_len(&src[from..to]);
        let rest = &src[after_rules..to];
        let start = after_rules + rest.len() - rest.trim_start().len();
        // what follows the last `\\` is only the rules under the table, and comments
        if k == breaks.len() && uncommented(&src[start..to]).trim().is_empty() {
            break;
        }
        let mut cells = vec![];
        let mut cell_from = start;
        let seps = amps.iter().copied().filter(|a| (start..to).contains(a));
        for end in seps.chain([to]) {
            cells.push(trimmed(src, cell_from..end));
            cell_from = end + 1;
        }
        rows.push(Row {
            cells,
            start,
            end: breaks.get(k).cloned(),
        });
        from = breaks.get(k).map_or(to, |r| r.end);
    }
    Some(Table { spec, body, rows })
}

/// `r` without the white space at its ends; an empty cell is a spot inside it.
fn trimmed(src: &str, r: Range<usize>) -> Range<usize> {
    let t = &src[r.clone()];
    let start = r.start + (t.len() - t.trim_start().len());
    let end = start + t.trim().len();
    if start == end {
        // (after its first white space char, which may be more than a byte: a no-break space)
        let first = t.chars().next().map_or(0, char::len_utf8);
        let at = r.start + if r.len() >= 2 { first } else { 0 };
        return at..at;
    }
    start..end
}

impl Table {
    pub fn cols(&self) -> usize {
        self.rows.iter().map(|r| r.cells.len()).max().unwrap_or(0)
    }

    /// The columns each cell of row `row` is over (a `\multicolumn` more than one).
    fn spans(&self, src: &str, row: usize) -> Vec<Range<usize>> {
        let mut at = 0;
        let cells = self.rows.get(row).map_or(&[][..], |r| &r.cells);
        cells
            .iter()
            .map(|c| {
                let n = span(&src[c.clone()]).map_or(1, |(n, _)| n);
                at += n;
                at - n..at
            })
            .collect()
    }

    /// How many columns the widest row is over.
    pub fn width(&self, src: &str) -> usize {
        let ends = (0..self.rows.len()).filter_map(|r| Some(self.spans(src, r).last()?.end));
        ends.max().unwrap_or(0)
    }

    /// The first column cell `cell` of row `row` is over.
    pub fn col_of(&self, src: &str, row: usize, cell: usize) -> usize {
        self.spans(src, row).get(cell).map_or(cell, |s| s.start)
    }

    /// The cell of row `row` over column `col`, and the columns it is over.
    fn cell_over(&self, src: &str, row: usize, col: usize) -> Option<(usize, Range<usize>)> {
        self.spans(src, row)
            .into_iter()
            .enumerate()
            .find(|(_, s)| s.contains(&col))
    }

    /// The `\multicolumn` cell `cell` of row `row` made `n` columns wide (one: a plain cell).
    fn set_span(&self, src: &str, row: usize, cell: usize, n: usize) -> Option<Change> {
        let c = self.rows[row].cells[cell].clone();
        let (text, note) = split_comment(&src[c.clone()]);
        if n == 1
            && let Some((_, text)) = multicolumn(text.trim())
        {
            return Some(Change {
                range: c,
                text: with_comment(text, note),
            });
        }
        let (_, at) = span(&src[c.clone()])?;
        Some(Change {
            range: c.start + at.start..c.start + at.end,
            text: n.to_string(),
        })
    }

    /// A row of empty cells at line `at` of the grid: before row `at`, past the last for the
    /// count. Past a row it goes after the rules under it, with a copy of them under it; before
    /// the first, after the rules over it, with a copy of them under it when the same are under
    /// the first (a grid of `\hline`s, not booktabs' `\toprule` and `\midrule`).
    pub fn insert_row(&self, src: &str, at: usize) -> Option<Change> {
        let cols = self.cols();
        let empty = vec![""; cols].join(" & ");
        let Some(row) = at.checked_sub(1) else {
            let r = self.rows.first()?;
            let indent = indent_of(src, r.start);
            let over = src[self.body.start..r.start].trim();
            let under = r.end.as_ref().map_or("", |e| {
                src[e.end..e.end + rules_len(&src[e.end..self.body.end])].trim()
            });
            let mut text = format!("{empty} \\\\\n{indent}");
            if !over.is_empty() && over == under {
                text.push_str(&format!("{over}\n{indent}"));
            }
            return Some(Change {
                range: r.start..r.start,
                text,
            });
        };
        let r = self.rows.get(row)?;
        let indent = indent_of(src, r.start);
        match &r.end {
            Some(end) => {
                // after the rules under the row, with a copy of them under the new one
                let at = end.end + rules_len(&src[end.end..self.body.end]);
                let under = src[end.end..at].trim();
                let mut text = format!("\n{indent}{empty} \\\\");
                if !under.is_empty() {
                    text.push_str(&format!("\n{indent}{under}"));
                }
                Some(Change {
                    range: at..at,
                    text,
                })
            }
            // the last row has no `\\`: it gets one, and the new row follows it
            None => {
                let at = past_comment(src, r.cells.last()?.end);
                Some(Change {
                    range: at..at,
                    text: format!(" \\\\\n{indent}{empty} \\\\"),
                })
            }
        }
    }

    /// Row `row` removed (never the only one).
    pub fn del_row(&self, src: &str, row: usize) -> Option<Change> {
        if self.rows.len() < 2 {
            return None;
        }
        let r = self.rows.get(row)?;
        let last = r.cells.last()?.end;
        let to = match &r.end {
            // the rules under it too when the same are over it, as insert_row copies them
            Some(e) => {
                let under = e.end + rules_len(&src[e.end..self.body.end]);
                let over = match row.checked_sub(1) {
                    Some(p) => self.rows[p].end.as_ref().map_or(r.start, |e| e.end),
                    None => self.body.start,
                };
                if src[over..r.start].trim() == src[e.end..under].trim() {
                    under
                } else {
                    e.end
                }
            }
            None => last,
        };
        // the row and the line break after it; the last row takes the `\\` before it
        if r.end.is_none() {
            let before = &self.rows[row - 1];
            let prev = before.end.clone()?;
            // (a blank row keeps its `\\`: a last row with nothing in it is no row at all)
            let blank = before
                .cells
                .iter()
                .all(|c| src[c.clone()].trim().is_empty());
            return Some(Change {
                range: if blank { prev.end } else { prev.start }..to,
                text: String::new(),
            });
        }
        // the whole line when the row has it to itself
        let ls = line_start(src, r.start);
        let from = if src[ls..r.start].trim().is_empty() {
            ls
        } else {
            r.start
        };
        let spaces = src[to..self.body.end]
            .find(|c: char| c != ' ' && c != '\t')
            .unwrap_or(0);
        let after = if src[to + spaces..].starts_with('\n') {
            to + spaces + 1
        } else {
            to
        };
        Some(Change {
            range: from..after,
            text: String::new(),
        })
    }

    /// The `\cline{2-3}` and `\cmidrule(lr){2-3}` between the rows made over the columns `to`
    /// says of theirs (None: taken out).
    fn clines(
        &self,
        src: &str,
        to: impl Fn(usize, usize) -> Option<(usize, usize)>,
    ) -> Vec<Change> {
        let mut out = vec![];
        for slot in self.rule_slots(src) {
            let text = &src[slot.clone()];
            for rule in ["\\cline", "\\cmidrule"] {
                for (i, _) in text.match_indices(rule) {
                    let args = &text[i + rule.len()..];
                    let Some((open, close)) = args.find('{').zip(args.find('}')) else {
                        continue;
                    };
                    let ends = args.get(open + 1..close).and_then(|r| r.split_once('-'));
                    let number = |s: &str| s.trim().parse::<usize>().ok();
                    let Some((a, b)) = ends.and_then(|(a, b)| number(a).zip(number(b))) else {
                        continue;
                    };
                    let at = slot.start + i;
                    let args = at + rule.len();
                    out.push(match to(a, b) {
                        Some((a, b)) => Change {
                            range: args + open + 1..args + close,
                            text: format!("{a}-{b}"),
                        },
                        None => Change {
                            range: at..args + close + 1,
                            text: String::new(),
                        },
                    });
                }
            }
        }
        out
    }

    /// An empty column at line `at` of the grid: before column `at`, past the last for the
    /// count; in the spec and every row.
    pub fn insert_col(&self, src: &str, at: usize) -> Option<Vec<Change>> {
        let Some(col) = at.checked_sub(1) else {
            // a cell first in every row, and a column first in the spec, with a bar after it when
            // the old first has one
            let mut out: Vec<Change> = self
                .rows
                .iter()
                .map(|r| Change {
                    range: r.start..r.start,
                    text: "& ".into(),
                })
                .collect();
            out.extend(self.clines(src, |a, b| Some((a + 1, b + 1))));
            let mut spec = self.spelled(src);
            let (prefix, first) = spec_cols(&spec).into_iter().next()?;
            let bar = spec[col_end(&spec, first.end)..].starts_with('|');
            let at = prefix.map_or(first.start, |p| p.start);
            spec.insert_str(at, if bar { "l|" } else { "l" });
            out.push(self.set_spec(spec));
            return Some(out);
        };
        if col >= self.width(src) {
            return None;
        }
        let mut out = vec![];
        for (row, r) in self.rows.iter().enumerate() {
            // (a row that ends before the column stays as it is)
            let Some((i, over)) = self.cell_over(src, row, col) else {
                continue;
            };
            if col + 1 < over.end {
                out.push(self.set_span(src, row, i, over.len() + 1)?);
                continue;
            }
            let at = past_comment(src, r.cells[i].end);
            out.push(Change {
                range: at..at,
                text: " &".into(),
            });
        }
        // (counted from 1, the new one is col + 2)
        out.extend(self.clines(src, |a, b| {
            let moved = |n: usize| if n > col + 1 { n + 1 } else { n };
            Some((moved(a), moved(b)))
        }));
        let mut spec = self.spelled(src);
        let at = match spec_tokens(&spec).get(col) {
            Some(t) => col_end(&spec, t.end),
            None => spec.len(),
        };
        let bar = spec[at..].starts_with('|');
        spec.insert_str(at + usize::from(bar), if bar { "l|" } else { "l" });
        out.push(self.set_spec(spec));
        Some(out)
    }

    /// Column `col` removed from the spec and every row (never the only one).
    pub fn del_col(&self, src: &str, col: usize) -> Option<Vec<Change>> {
        let cols = self.width(src);
        if cols < 2 || col >= cols {
            return None;
        }
        let mut out = vec![];
        for (row, r) in self.rows.iter().enumerate() {
            let Some((col, over)) = self.cell_over(src, row, col) else {
                continue;
            };
            // one over more columns is over one less
            if over.len() > 1 {
                out.push(self.set_span(src, row, col, over.len() - 1)?);
                continue;
            }
            // from this cell to the next one's start, or (the last) from the one before's end
            let range = if col + 1 < r.cells.len() {
                r.cells[col].start..r.cells[col + 1].start
            } else if col == 0 {
                r.cells[0].clone()
            } else {
                // a comment ending the one before would swallow what follows it: the `&` goes too
                let prev = r.cells[col - 1].end;
                let gap = &src[prev..r.cells[col].start];
                let from = match gap.rfind('&') {
                    Some(amp) if comment_start(&src[line_start(src, prev)..prev]).is_some() => {
                        prev + amp
                    }
                    _ => prev,
                };
                from..r.cells[col].end
            };
            out.push(Change {
                range,
                text: String::new(),
            });
        }
        out.extend(self.clines(src, |a, b| {
            let a = if a > col + 1 { a - 1 } else { a };
            let b = if b > col { b - 1 } else { b };
            (a <= b).then_some((a, b))
        }));
        let mut spec = self.spelled(src);
        let t = spec_tokens(&spec).get(col)?.clone();
        let end = col_end(&spec, t.end);
        let end = end + usize::from(spec[end..].starts_with('|'));
        spec.replace_range(t.start..end, "");
        out.push(self.set_spec(spec));
        Some(out)
    }

    /// The column spec with each column written out: what `*{3}{c}` says for three is changed
    /// for one.
    fn spelled(&self, src: &str) -> String {
        spelled_out(&src[self.spec.clone()])
    }

    fn set_spec(&self, text: String) -> Change {
        let range = self.spec.clone();
        Change { range, text }
    }
}

impl Table {
    /// Column `col`'s alignment: `l`, `c` or `r` (a plain `p{3cm}` column has none; one set in
    /// `>{\\centering\\arraybackslash}p{3cm}` has it).
    pub fn align(&self, src: &str, col: usize) -> Option<char> {
        let spec = self.spelled(src);
        let (prefix, t) = spec_cols(&spec).into_iter().nth(col)?;
        let text = &spec[t];
        if text.len() == 1 {
            return text.chars().next().filter(|c| "lcr".contains(*c));
        }
        prefix_align(&spec[prefix?])
    }

    /// Column `col`'s fixed width in points, when it has one in a unit TeX counts in.
    pub fn col_width(&self, src: &str, col: usize) -> Option<f64> {
        let spec = self.spelled(src);
        let (_, t) = spec_cols(&spec).into_iter().nth(col)?;
        let width = spec[t].strip_prefix(['p', 'm', 'b'])?.trim_start();
        length_pt(width.strip_prefix('{')?.strip_suffix('}')?)
    }

    /// Column `col` made `pt` wide (a fixed width keeps its alignment); the packages it needs.
    pub fn set_col_width(
        &self,
        src: &str,
        col: usize,
        pt: f64,
    ) -> Option<(Change, Vec<&'static str>)> {
        let mut spec = self.spelled(src);
        let (prefix, t) = spec_cols(&spec).into_iter().nth(col)?;
        let w = show_pt(pt.max(10.0));
        let text = &spec[t.clone()];
        if text.starts_with(['p', 'm', 'b']) && text.len() >= 3 {
            let new = format!("{}{{{w}}}", &text[..1]);
            spec.replace_range(t, &new);
            return Some((self.set_spec(spec), vec![]));
        }
        let letter = text.chars().next().filter(|c| "lcr".contains(*c))?;
        let from = prefix.map_or(t.start, |p| p.start);
        spec.replace_range(from..t.end, &format!("{}p{{{w}}}", align_prefix(letter)));
        Some((self.set_spec(spec), vec!["array"]))
    }

    /// Room kept under row `row` beyond its text, in points (`\\[6pt]`).
    pub fn row_space(&self, src: &str, row: usize) -> f64 {
        let Some(e) = self.rows.get(row).and_then(|r| r.end.clone()) else {
            return 0.0;
        };
        let t = &src[e];
        t.find('[')
            .and_then(|i| length_pt(t[i + 1..].trim_end_matches(']')))
            .unwrap_or(0.0)
    }

    /// Row `row` given `pt` of room under it; none for the last row when it has no `\\`.
    pub fn set_row_space(&self, src: &str, row: usize, pt: f64) -> Option<Change> {
        let e = self.rows.get(row)?.end.clone()?;
        let star = if src[e.clone()].starts_with("\\\\*") {
            "*"
        } else {
            ""
        };
        let text = if pt < 0.5 {
            format!("\\\\{star}")
        } else {
            format!("\\\\{star}[{}]", show_pt(pt))
        };
        Some(Change { range: e, text })
    }

    /// Where the rules go: above each row, then under the last (when it has a `\\`).
    fn rule_slots(&self, src: &str) -> Vec<Range<usize>> {
        let mut out = vec![];
        let mut from = self.body.start;
        for r in &self.rows {
            out.push(from..r.start);
            match &r.end {
                Some(e) => from = e.end,
                None => return out,
            }
        }
        out.push(from..self.body.end.max(from).min(src.len()));
        out
    }
}

/// The lines of a table: every one, those of journals (over it, under its header and under it) or
/// none.
pub const LINES: &[(&str, &str)] = &[
    ("journal", "Journal style"),
    ("all", "All"),
    ("none", "None"),
];

impl Table {
    /// Which of LINES the table has, `rules` being a journal's; "" for lines of its own.
    pub fn lines(&self, src: &str, rules: &[&str; 3]) -> &'static str {
        let slots: Vec<&str> = self.rule_slots(src).into_iter().map(|r| &src[r]).collect();
        let spec = self.spelled(src);
        let bars = spec.matches('|').count();
        let drawn = slots.iter().filter(|s| s.contains("\\")).count();
        let mid = slots.get(1..slots.len() - 1).unwrap_or_default();
        let full = slots.len() > self.rows.len() && slots.iter().all(|s| s.contains("\\hline"));
        let ends = |s: Option<&&str>, rule| s.is_some_and(|s| s.contains(rule));
        match () {
            _ if drawn == 0 && bars == 0 => "none",
            _ if full && bars > spec_tokens(&spec).len() => "all",
            _ if bars == 0
                && ends(slots.first(), rules[0])
                && ends(slots.last(), rules[2])
                && mid.iter().filter(|s| s.contains(rules[1])).count() <= 1 =>
            {
                "journal"
            }
            _ => "",
        }
    }

    /// The edit that gives it `style` of LINES, `rules` being a journal's. A line under some columns
    /// only (`\cline`, or booktabs' `\cmidrule`) stays, but in a table without any. None for a table
    /// with lines where this does not see them: after a comment, of a thickness of their own, or in a
    /// table inside.
    pub fn set_lines(&self, src: &str, style: &str, rules: &[&str; 3]) -> Option<Vec<Change>> {
        let [over, header_rule, under] = *rules;
        let hidden = |r: &Range<usize>| {
            let t = &src[r.clone()];
            t.starts_with('[') || RULES.iter().any(|rule| t.contains(rule))
        };
        let slots = self.rule_slots(src);
        let after = slots.last().filter(|_| slots.len() > self.rows.len());
        let rest = after.map_or("", |r| {
            src[r.start + rules_len(&src[r.clone()])..r.end].trim()
        });
        if !uncommented(rest).trim().is_empty()
            || self.rows.iter().flat_map(|r| &r.cells).any(hidden)
        {
            return None;
        }
        let mut out = vec![];
        let spec = &self.spelled(src);
        let mut bare = String::new();
        let mut at = 0;
        for (prefix, t) in spec_cols(spec) {
            let from = prefix.map_or(t.start, |p| p.start);
            bare += &without_bars(&spec[at..from]);
            bare += if style == "all" { "|" } else { "" };
            bare += &spec[from..t.end];
            at = t.end;
        }
        bare += &without_bars(&spec[at..]);
        bare += if style == "all" { "|" } else { "" };
        out.push(self.set_spec(bare));
        let own_lines = src[self.body.clone()].contains('\n');
        let indent = match self.rows.first() {
            Some(r) if own_lines => indent_of(src, r.start),
            _ => String::new(),
        };
        let gap = match own_lines {
            true => format!("\n{indent}"),
            false => " ".into(),
        };
        let partial = |slot: &str| -> Vec<String> {
            let cmds = slot.match_indices(['\\']).filter_map(|(i, _)| {
                let rest = &slot[i..];
                let name = ["\\cline", "\\cmidrule"]
                    .iter()
                    .find(|c| rest.starts_with(**c))?;
                let open = rest.find('{')?;
                let cols = &rest[open..=rest[open..].find('}')? + open];
                Some(match style {
                    _ if style == "all" || header_rule == "\\hline" => format!("\\cline{cols}"),
                    _ if *name == "\\cmidrule" => rest[..open + cols.len()].to_string(),
                    _ => format!("\\cmidrule(lr){cols}"),
                })
            });
            cmds.collect()
        };
        // under the header: where a line is that the others have not, else under the first row (or
        // the second, when a line under some of its columns groups those of the next)
        let rows = self.rows.len();
        let inner = 1..rows;
        let full = |s: &Range<usize>| {
            let s = &src[s.clone()];
            s.contains("\\hline") || s.contains("\\midrule")
        };
        let lined: Vec<usize> = inner
            .clone()
            .filter(|i| slots.get(*i).is_some_and(full))
            .collect();
        let grouped = |i: &usize| {
            slots
                .get(*i)
                .is_some_and(|s| !partial(&src[s.clone()]).is_empty())
        };
        let header = match lined.as_slice() {
            [only] => *only,
            _ => inner.clone().find(|i| !grouped(i)).unwrap_or(rows),
        };
        for i in 0..=rows {
            let last = i == rows;
            let rule = match (style, i) {
                ("all", _) => "\\hline",
                ("journal", 0) => over,
                ("journal", _) if last => under,
                ("journal", i) if i == header => header_rule,
                _ => "",
            };
            // the last row has no `\\` to put a line after
            let Some(slot) = slots.get(i).cloned() else {
                let end = self.rows.last().and_then(|r| r.cells.last()).map(|c| c.end);
                if let (Some(end), false) = (end, rule.is_empty()) {
                    let at = past_comment(src, end);
                    let line_end = if at > end { "\n" } else { "" };
                    out.push(Change {
                        range: at..at,
                        text: format!(" \\\\{gap}{rule}{line_end}"),
                    });
                }
                continue;
            };
            let old = &src[slot.clone()];
            let mut rules = match style {
                "none" => vec![],
                _ => partial(old),
            };
            if !rule.is_empty() {
                // (over the lines that group columns there is one of its own above the table only)
                rules.insert(if i == 0 { 0 } else { rules.len() }, rule.into());
            }
            if style == "all" {
                // (a full line covers those under some columns)
                rules.retain(|r| r == "\\hline");
            }
            let tail = match last {
                // (a comment there stays)
                true if old.contains('%') => &old[rules_len(old)..],
                // up to `\end{tabular}`, on the line it is on
                true if own_lines => &old[old.rfind('\n').unwrap_or(old.len())..],
                true => " ",
                false => gap.as_str(),
            };
            let mut text = String::new();
            for r in rules {
                text += &gap;
                text += &r;
            }
            text += tail;
            // `\hline` ends at what is no letter
            if text != old {
                out.push(Change { range: slot, text });
            }
        }
        // a cell over several columns has its own bars
        if style != "all" {
            for cell in self.rows.iter().flat_map(|r| &r.cells) {
                let tex = &src[cell.clone()];
                if let Some((_, n)) = span(tex)
                    && let Some(open) = tex[n.end + 1..].find('{').map(|i| n.end + 1 + i)
                    && let Some(close) = group_end(tex, open)
                    && tex[open..close].contains('|')
                {
                    out.push(Change {
                        range: cell.start + open + 1..cell.start + close,
                        text: without_bars(&tex[open + 1..close]),
                    });
                }
            }
        }
        out.retain(|c| src[c.range.clone()] != c.text);
        Some(out)
    }

    /// The `\begin{env}` and the `\end{env}` right around it, with what is between them and it.
    pub fn within(&self, src: &str, env: &str) -> Option<[Range<usize>; 2]> {
        let all = self.whole(src)?;
        let open = src[..all.start].trim_end();
        let start = open.strip_suffix(&format!("\\begin{{{env}}}"))?.len();
        let close = format!("\\end{{{env}}}");
        let gap = src[all.end..].len() - src[all.end..].trim_start().len();
        src[all.end + gap..]
            .starts_with(&close)
            .then_some([start..all.start, all.end..all.end + gap + close.len()])
    }

    /// From its `\begin{tabular}` to its `\end{tabular}`.
    pub fn whole(&self, src: &str) -> Option<Range<usize>> {
        let start = src[..self.spec.start].rfind("\\begin{tabular}")?;
        Some(start..self.body.end + "\\end{tabular}".len())
    }

    /// The columns in `cols` aligned `a` (`l`, `c` or `r`), a fixed width kept; whether that takes
    /// the `array` package. None where one cannot be.
    pub fn set_align(&self, src: &str, cols: Range<usize>, a: char) -> Option<(Change, bool)> {
        let mut spec = self.spelled(src);
        let mut array = false;
        // from the last, so that the places of the others stay
        for (prefix, t) in spec_cols(&spec).get(cols)?.iter().rev() {
            let text = &spec[t.clone()];
            if matches!(text, "l" | "c" | "r") {
                spec.replace_range(t.clone(), &a.to_string());
            } else if text.starts_with(['p', 'm', 'b', 'X']) {
                array = true;
                let new = align_prefix(a);
                let Some(p) = prefix else {
                    spec.insert_str(t.start, new);
                    continue;
                };
                // (what else the `>{…}` does stays)
                let mut inside = spec[p.start + 2..p.end - 1].to_string();
                for cmd in [
                    "\\centering",
                    "\\raggedleft",
                    "\\raggedright",
                    "\\arraybackslash",
                ] {
                    inside = inside.replace(cmd, "");
                }
                spec.replace_range(p.clone(), &format!("{}{inside}}}", &new[..new.len() - 1]));
            } else {
                return None;
            }
        }
        Some((self.set_spec(spec), array))
    }
}

/// A spec with `*{3}{c}` written out as `ccc`.
fn spelled_out(spec: &str) -> String {
    let mut spec = spec.to_string();
    while let Some(at) = spec.find("*{")
        && let Some(n) = group_end(&spec, at + 1)
        && spec[n + 1..].starts_with('{')
        && let Some(end) = group_end(&spec, n + 1)
        && let Ok(times) = spec[at + 2..n].trim().parse::<usize>()
        && times <= 100
    {
        let cols = spec[n + 2..end].repeat(times);
        spec.replace_range(at..=end, &cols);
    }
    spec
}

/// `spec`, or a part of one, without its lines; what a group in it says stays.
fn without_bars(spec: &str) -> String {
    let mut depth = 0;
    let mut kept = String::new();
    for c in spec.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            '|' if depth == 0 => continue,
            _ => {}
        }
        kept.push(c);
    }
    kept
}

/// How many columns a cell that starts with `\multicolumn{n}` is over, and where its `n` is.
fn span(cell: &str) -> Option<(usize, Range<usize>)> {
    // (comments before it are no part of it)
    let mut at = 0;
    loop {
        at += cell[at..].len() - cell[at..].trim_start().len();
        if !cell[at..].starts_with('%') {
            break;
        }
        at += cell[at..].find('\n')?;
    }
    let rest = cell[at..].strip_prefix("\\multicolumn")?;
    let open = at + "\\multicolumn".len() + rest.len() - rest.trim_start().len();
    let close = group_end(cell, cell[open..].starts_with('{').then_some(open)?)?;
    let n = cell[open + 1..close]
        .trim()
        .parse()
        .ok()
        .filter(|n| *n >= 1)?;
    Some((n, open + 1..close))
}

/// The cell count and text of a cell that is nothing but `\multicolumn{n}{spec}{text}`.
pub fn multicolumn(cell: &str) -> Option<(usize, String)> {
    let mut rest = cell.strip_prefix("\\multicolumn")?.trim_start();
    let mut groups = vec![];
    for _ in 0..3 {
        if !rest.starts_with('{') {
            return None;
        }
        let mut depth = 0;
        let mut end = None;
        for (i, ch) in rest.char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let end = end?;
        groups.push(&rest[1..end]);
        rest = rest[end + 1..].trim_start();
    }
    if !rest.is_empty() {
        return None;
    }
    let n: usize = groups[0].trim().parse().ok().filter(|n| *n >= 2)?;
    Some((n, groups[2].trim().to_string()))
}

/// The column letters of a spec (`|l|p{3cm}|c|`: three), each with its arguments.
fn spec_tokens(spec: &str) -> Vec<Range<usize>> {
    spec_cols(spec).into_iter().map(|(_, t)| t).collect()
}

/// Each column of a spec: the `>{…}` before it, if it has one, and its letter with arguments.
fn spec_cols(spec: &str) -> Vec<(Option<Range<usize>>, Range<usize>)> {
    let mut out = vec![];
    let mut prefix = None;
    let mut i = 0;
    while i < spec.len() {
        let c = spec[i..].chars().next().unwrap_or(' ');
        let mut end = i + c.len_utf8();
        if c == '|' || c.is_whitespace() {
            i = end;
            continue;
        }
        if c == '%' {
            i = spec[i..].find('\n').map_or(spec.len(), |n| i + n);
            continue;
        }
        // `p{3cm}`, `D{.}{.}{2}`, `S[table-format=1.2]`: what follows belongs to the letter
        loop {
            let open = spec.len() - spec[end..].trim_start().len();
            let close = match spec.as_bytes().get(open) {
                Some(b'{') => group_end(spec, open),
                Some(b'[') => opts_close(spec, open),
                _ => None,
            };
            let Some(close) = close else { break };
            end = close + 1;
            // (these take one)
            if matches!(c, '>' | '<' | '@' | '!') {
                break;
            }
        }
        match c {
            '>' => prefix = Some(i..end),
            // `@{…}` and `!{…}` are not columns
            '@' | '!' | '<' => {}
            _ => out.push((prefix.take(), i..end)),
        }
        i = end;
    }
    out
}

/// Where the column of a spec whose letter and arguments end at `at` does, with the `<{…}` after it.
fn col_end(spec: &str, at: usize) -> usize {
    let group = spec[at..]
        .starts_with("<{")
        .then(|| group_end(spec, at + 1));
    group.flatten().map_or(at, |close| col_end(spec, close + 1))
}

/// The alignment a `>{…}` prefix sets: `l`, `c` or `r`.
fn prefix_align(prefix: &str) -> Option<char> {
    [
        ("\\centering", 'c'),
        ("\\raggedleft", 'r'),
        ("\\raggedright", 'l'),
    ]
    .into_iter()
    .find(|(cmd, _)| prefix.contains(cmd))
    .map(|(_, a)| a)
}

/// The `>{…}` that sets alignment `a` (and ends the cell's lines properly).
fn align_prefix(a: char) -> &'static str {
    match a {
        'c' => ">{\\centering\\arraybackslash}",
        'r' => ">{\\raggedleft\\arraybackslash}",
        _ => ">{\\raggedright\\arraybackslash}",
    }
}

/// A TeX length in points: `3cm`, `72pt`, `1.5 in`.
fn length_pt(s: &str) -> Option<f64> {
    let s = s.trim();
    let split = s.find(|c: char| c.is_alphabetic())?;
    let (num, unit) = s.split_at(split);
    let k = match unit.trim() {
        "pt" => 1.0,
        "bp" => 1.00375,
        "cm" => 28.452_756,
        "mm" => 2.845_275_6,
        "in" => 72.27,
        _ => return None,
    };
    Some(num.trim().parse::<f64>().ok()? * k)
}

/// A length in points as TeX writes it: no zero decimals.
fn show_pt(v: f64) -> String {
    let v = (v * 10.0).round() / 10.0;
    if v.fract() == 0.0 {
        format!("{v:.0}pt")
    } else {
        format!("{v:.1}pt")
    }
}

fn line_start(src: &str, at: usize) -> usize {
    src[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// Where text may go after a cell that ends at `at`: there, or, when a comment ends its line, past
/// the line break (anything put inside the comment is lost with it).
fn past_comment(src: &str, at: usize) -> usize {
    if comment_start(&src[line_start(src, at)..at]).is_some() {
        return src[at..].find('\n').map_or(at, |i| at + i + 1);
    }
    at
}

/// A cell without the comment that ends it, and that comment (`A % note` is `A` and `% note`).
fn split_comment(cell: &str) -> (&str, &str) {
    let ls = cell.rfind('\n').map_or(0, |i| i + 1);
    match comment_start(&cell[ls..]) {
        Some(i) => (cell[..ls + i].trim_end(), &cell[ls + i..]),
        None => (cell, ""),
    }
}

/// `text` and, after a space, the comment that ended the cell.
fn with_comment(text: String, comment: &str) -> String {
    if comment.is_empty() {
        text
    } else {
        format!("{text} {comment}")
    }
}

/// The white space the line at `at` starts with.
fn indent_of(src: &str, at: usize) -> String {
    let s = &src[line_start(src, at)..at];
    s.chars().take_while(|c| c.is_whitespace()).collect()
}

/// `src` with `changes` made, last first so each range stays where it was.
pub fn apply(src: &str, mut changes: Vec<Change>) -> String {
    changes.sort_by_key(|c| std::cmp::Reverse(c.range.start));
    let mut out = src.to_string();
    for c in changes {
        out.replace_range(c.range, &c.text);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::classes::BOOKTABS;
    use crate::document::scan::uncommented;

    #[test]
    fn a_rows_end_is_not_the_backslash_of_a_command() {
        let find = |src: &str| {
            let cells = |t: Table| t.rows.iter().map(|r| r.cells.len()).collect::<Vec<_>>();
            find(src, 0..src.len()).map(cells)
        };
        assert_eq!(find(r"\begin{tabular}{ll}a & b \\end{tabular}"), None);
        assert_eq!(find(r"\\begin{tabular}{ll}a & b \end{tabular}"), None);
        let both =
            r"x \\begin{tabular}{l} \begin{tabular}{ll}a & b \\end{tabular} & c \\\end{tabular}";
        assert_eq!(find(both), Some(vec![2, 2]));
    }

    #[test]
    fn a_table_takes_the_lines_of_a_journal_of_a_grid_or_none() {
        let grid = "\\begin{tabular}{|l|r|}\n    \\hline\n    A & B \\\\\n    \\hline\n    1 & 2 \\\\\n    \\hline\n    3 & 4 \\\\\n    \\hline\n  \\end{tabular}";
        let journal = "\\begin{tabular}{lr}\n    \\toprule\n    A & B \\\\\n    \\midrule\n    1 & 2 \\\\\n    3 & 4 \\\\\n    \\bottomrule\n  \\end{tabular}";
        let none = "\\begin{tabular}{lr}\n    A & B \\\\\n    1 & 2 \\\\\n    3 & 4 \\\\\n  \\end{tabular}";
        let all = [("all", grid), ("journal", journal), ("none", none)];
        for (style, src) in all {
            assert_eq!(table(src).lines(src, &BOOKTABS), style);
            for (to, want) in all {
                assert_eq!(
                    apply(src, table(src).set_lines(src, to, &BOOKTABS).unwrap()),
                    want,
                    "{style} to {to}"
                );
            }
        }
        let set = |src: &str, style: &str| {
            apply(src, table(src).set_lines(src, style, &BOOKTABS).unwrap())
        };
        // the last row without its end, on one line, a cell over two columns, a grouped header
        assert_eq!(
            set(
                "\\begin{tabular}{ll} a & b \\\\ c & d \\end{tabular}",
                "journal"
            ),
            "\\begin{tabular}{ll} \\toprule a & b \\\\ \\midrule c & d \\\\ \\bottomrule \\end{tabular}"
        );
        assert_eq!(
            set(
                "\\begin{tabular}{*{2}{l|}}\na & b \\\\\n\\end{tabular}",
                "none"
            ),
            "\\begin{tabular}{ll}\na & b \\\\\n\\end{tabular}"
        );
        for lines in ["% note\n\\hline\n", "\\midrule[1pt]\n"] {
            let src = format!("\\begin{{tabular}}{{l}}\na \\\\ {lines}b \\\\\n\\end{{tabular}}");
            assert!(table(&src).set_lines(&src, "none", &BOOKTABS).is_none());
        }
        let grouped = "\\begin{tabular}{|l|p{3cm}|@{|}c|}\n\\hline\n\\multicolumn{2}{|c|}{A} & B \\\\\n\\cline{1-2}\na & b & c \\\\\n\\hline\n1 & 2 & 3 \\\\\n4 & 5 & 6 \\\\\n\\hline\n\\end{tabular}";
        assert_eq!(table(grouped).lines(grouped, &BOOKTABS), "");
        assert_eq!(
            set(grouped, "journal"),
            "\\begin{tabular}{lp{3cm}@{|}c}\n\\toprule\n\\multicolumn{2}{c}{A} & B \\\\\n\\cmidrule(lr){1-2}\na & b & c \\\\\n\\midrule\n1 & 2 & 3 \\\\\n4 & 5 & 6 \\\\\n\\bottomrule\n\\end{tabular}"
        );
    }

    #[test]
    fn columns_are_aligned_and_keep_their_width() {
        let set = |spec: &str, cols, a| {
            let src = format!("\\begin{{tabular}}{{{spec}}} a & b & c \\end{{tabular}}");
            let (change, array) = table(&src).set_align(&src, cols, a)?;
            let out = apply(&src, vec![change]);
            Some((out[16..out.find("} a").unwrap()].to_string(), array))
        };
        let got = |spec: &str, array| Some((spec.to_string(), array));
        assert_eq!(set("|l|l|r|", 1..2, 'c'), got("|l|c|r|", false));
        assert_eq!(set("lcr", 0..3, 'r'), got("rrr", false));
        assert_eq!(
            set("lp{3cm}c", 1..2, 'c'),
            got("l>{\\centering\\arraybackslash}p{3cm}c", true)
        );
        assert_eq!(
            set(
                "l>{\\raggedright\\arraybackslash\\itshape}p{3cm}c",
                1..2,
                'r'
            ),
            got("l>{\\raggedleft\\arraybackslash\\itshape}p{3cm}c", true)
        );
        assert_eq!(set("*{2}{l}c", 1..2, 'r'), got("lrc", false));
        assert_eq!(set("lSc", 1..2, 'c'), None);
        assert_eq!(set("ll", 5..6, 'c'), None);
    }

    const COMMENTED: &str =
        "\\begin{tabular}{ll}\n  A % one\n  & B % two\n  \\\\\n  C & D % last\n\\end{tabular}";

    #[test]
    fn an_empty_cell_of_a_no_break_space_is_a_spot_on_a_char() {
        let src = "\\begin{tabular}{lll}\nA &\u{a0}& B \\\\\n\\end{tabular}";
        let t = table(src);
        let c = t.rows[0].cells[1].clone();
        assert!(c.is_empty() && src.is_char_boundary(c.start), "{c:?}");
    }

    #[test]
    fn a_comment_ending_a_cell_does_not_swallow_what_follows_it() {
        let t = table(COMMENTED);
        let n = t.rows.len();
        // a column: its `&` goes after the line break, not into the comment
        let out = apply(COMMENTED, t.insert_col(COMMENTED, 2).unwrap());
        let t2 = table(&out);
        assert_eq!((t2.cols(), t2.rows.len()), (3, n), "{out}");
        // a row after the last, which has no `\\`
        let out = apply(COMMENTED, vec![t.insert_row(COMMENTED, 2).unwrap()]);
        assert_eq!(table(&out).rows.len(), n + 1, "{out}");
        // the last column out: the `\\` after the comment stays out of it
        let out = apply(COMMENTED, t.del_col(COMMENTED, 1).unwrap());
        assert_eq!(
            (table(&out).cols(), table(&out).rows.len()),
            (1, n),
            "{out}"
        );
    }

    #[test]
    fn lines_go_on_a_table_that_ends_in_a_comment() {
        for (style, want) in [
            (
                "all",
                "\\begin{tabular}{|l|l|}\\hlineA&B\\\\\\hlineC&D\\\\\\hline\\end{tabular}",
            ),
            (
                "journal",
                "\\begin{tabular}{ll}\\topruleA&B\\\\\\midruleC&D\\\\\\bottomrule\\end{tabular}",
            ),
        ] {
            for src in [&uncommented(COMMENTED), COMMENTED] {
                let t = table(src);
                let out = apply(src, t.set_lines(src, style, &BOOKTABS).unwrap());
                let read: String = uncommented(&out).split_whitespace().collect();
                assert_eq!(read, want, "{out}");
                assert_eq!(out.contains("% last"), src.contains("% last"), "{out}");
            }
        }
    }

    #[test]
    fn a_comment_under_a_table_is_no_row() {
        let src = "\\begin{tabular}{l}\n  A \\\\\n  B \\\\ % last\n\\end{tabular}";
        let t = table(src);
        assert_eq!(t.rows.len(), 2);
        let all = apply(src, t.set_lines(src, "all", &BOOKTABS).unwrap());
        assert_eq!(
            all,
            "\\begin{tabular}{|l|}\n  \\hline\n  A \\\\\n  \\hline\n  B \\\\\n  \\hline % last\n\\end{tabular}"
        );
        assert_eq!(table(&all).lines(&all, &BOOKTABS), "all");
        let none = apply(
            &all,
            table(&all).set_lines(&all, "none", &BOOKTABS).unwrap(),
        );
        assert_eq!(none, src);
    }

    #[test]
    fn a_column_goes_beside_one_with_arguments() {
        let (s, d) = ("S[table-format=1.2]", "D{.}{.}{2}");
        let (add, cut) = (Table::insert_col, Table::del_col);
        for (spec, act, col, want) in [
            ("lp{2cm}", add as fn(&_, &_, _) -> _, 2, "lp{2cm}l"),
            ("lp{2cm}", cut, 1, "l"),
            (&format!("l{s}"), add, 1, &format!("ll{s}")),
            (&format!("l{s}"), add, 2, &format!("l{s}l")),
            (&format!("l{s}"), cut, 1, "l"),
            (&format!("{s}l"), cut, 1, s),
            (&format!("l{d}"), add, 2, &format!("l{d}l")),
            (&format!("l{d}"), cut, 1, "l"),
            ("*{2}{c}", add, 1, "clc"),
            ("*{2}{c}", add, 2, "ccl"),
            ("*{2}{c}", cut, 0, "c"),
        ] {
            let src = format!("\\begin{{tabular}}{{{spec}}}\n  1 & 2 \\\\\n\\end{{tabular}}");
            let out = apply(&src, act(&table(&src), &src, col).unwrap());
            assert_eq!(spelled_out(&out[table(&out).spec]), want, "{spec}");
        }
        // (nor does a grid go through it)
        for (spec, want) in [
            ("lp{2cm}", "|l|p{2cm}|"),
            (&format!("l{s}"), &format!("|l|{s}|")),
            (&format!("l{d}"), &format!("|l|{d}|")),
        ] {
            let src = format!("\\begin{{tabular}}{{{spec}}}\n  1 & 2 \\\\\n\\end{{tabular}}");
            let out = apply(&src, table(&src).set_lines(&src, "all", &BOOKTABS).unwrap());
            assert_eq!(out[table(&out).spec], *want);
        }
    }

    #[test]
    fn a_column_goes_beside_one_with_a_comment_or_an_ending() {
        let (add, cut) = (Table::insert_col, Table::del_col);
        let lines = "\n  l % name, text\n  S[table-format=1.2] % value\n";
        for (spec, act, col, want) in [
            (
                lines,
                add as fn(&_, &_, _) -> _,
                1,
                "\n  ll % name, text\n  S[table-format=1.2] % value\n",
            ),
            (lines, cut, 1, "\n  l % name, text\n   % value\n"),
            ("l<{\\%}|w{c}{2cm}|", add, 1, "l<{\\%}|l|w{c}{2cm}|"),
            ("l<{\\%}|w{c}{2cm}|", cut, 0, "w{c}{2cm}|"),
        ] {
            let src = format!("\\begin{{tabular}}{{{spec}}}\n  1 & 2 \\\\\n\\end{{tabular}}");
            let out = apply(&src, act(&table(&src), &src, col).unwrap());
            assert_eq!(out[table(&out).spec], *want, "{spec}");
        }
        let (mut src, wide) = (
            format!("\\begin{{tabular}}{{{lines}}} 1 & 2 \\end{{tabular}}"),
            "p {3cm}",
        );
        src = src.replace("S[table-format=1.2]", wide);
        assert!((table(&src).col_width(&src, 1).unwrap() - 85.36).abs() < 0.01);
    }

    #[test]
    fn a_column_or_row_that_is_not_there_is_left_alone() {
        let t = table(T);
        assert!(t.del_col(T, 2).is_none() && t.del_col(T, 9).is_none());
        assert!(t.insert_col(T, 10).is_none() && t.del_row(T, 9).is_none());
    }

    const T: &str = "\\begin{tabular}{|l|c|}\n  \\hline\n  A & B \\\\\n  \\hline\n  c & {d \\& e} \\\\\n  \\hline\n\\end{tabular}";

    fn table(src: &str) -> Table {
        find(src, 0..src.len()).expect("a table")
    }

    fn cells(src: &str, t: &Table) -> Vec<Vec<String>> {
        t.rows
            .iter()
            .map(|r| r.cells.iter().map(|c| src[c.clone()].to_string()).collect())
            .collect()
    }

    #[test]
    fn reads_the_cells_between_the_rules() {
        let t = table(T);
        assert_eq!(
            cells(T, &t),
            vec![vec!["A", "B"], vec!["c", "{d \\& e}"]],
            "the last `\\hline` is no row"
        );
        assert_eq!(&T[t.spec.clone()], "|l|c|");
        assert_eq!(t.cols(), 2);
    }

    #[test]
    fn keeps_a_multicolumn_and_a_last_row_without_a_break_whole() {
        let s = "\\begin{tabular}{ll}\n\\multicolumn{2}{c}{Head} \\\\\na & b\n\\end{tabular}";
        let t = table(s);
        assert_eq!(
            cells(s, &t),
            vec![vec!["\\multicolumn{2}{c}{Head}"], vec!["a", "b"]]
        );
        assert!(t.rows[1].end.is_none());
    }

    #[test]
    fn adds_and_removes_rows() {
        let t = table(T);
        let more = apply(T, vec![t.insert_row(T, 1).unwrap()]);
        let t2 = table(&more);
        assert_eq!(
            cells(&more, &t2),
            vec![vec!["A", "B"], vec!["", ""], vec!["c", "{d \\& e}"]]
        );
        assert_eq!(more.matches("\\hline").count(), 4, "{more}");
        assert_eq!(
            apply(&more, vec![t2.del_row(&more, 1).unwrap()]),
            T,
            "the rule copied goes"
        );
        let fewer = apply(T, vec![t.del_row(T, 0).unwrap()]);
        assert_eq!(cells(&fewer, &table(&fewer)), vec![vec!["c", "{d \\& e}"]]);
        // the last row without `\\` gives one up, the one before becomes the last
        let s = "\\begin{tabular}{l}\na \\\\\nb\n\\end{tabular}";
        let t = table(s);
        let more = apply(s, vec![t.insert_row(s, 2).unwrap()]);
        assert_eq!(
            cells(&more, &table(&more)),
            vec![vec!["a"], vec!["b"], vec![""]]
        );
        let fewer = apply(s, vec![t.del_row(s, 1).unwrap()]);
        assert_eq!(cells(&fewer, &table(&fewer)), vec![vec!["a"]]);
        assert!(
            table(&fewer).del_row(&fewer, 0).is_none(),
            "never the only row"
        );
    }

    #[test]
    fn inserts_a_row_over_the_first() {
        let t = table(T);
        let more = apply(T, vec![t.insert_row(T, 0).unwrap()]);
        assert_eq!(
            cells(&more, &table(&more)),
            vec![vec!["", ""], vec!["A", "B"], vec!["c", "{d \\& e}"]]
        );
        assert_eq!(
            more.matches("\\hline").count(),
            4,
            "a rule under it: {more}"
        );
        assert!(
            more.contains("  \\hline\n   &  \\\\\n  \\hline\n  A & B"),
            "{more}"
        );
        // booktabs: the top rule stays the only one over the table, none is copied
        let s = "\\begin{tabular}{ll}\n\\toprule\nA & B \\\\\n\\midrule\nc & d \\\\\n\\bottomrule\n\\end{tabular}";
        let more = apply(s, vec![table(s).insert_row(s, 0).unwrap()]);
        assert_eq!(
            cells(&more, &table(&more)),
            vec![vec!["", ""], vec!["A", "B"], vec!["c", "d"]]
        );
        assert_eq!(more.matches("rule").count(), 3, "{more}");
        // past the last is after the last row
        let more = apply(T, vec![t.insert_row(T, 2).unwrap()]);
        assert_eq!(cells(&more, &table(&more))[2], vec!["", ""]);
        assert!(t.insert_row(T, 3).is_none());
    }

    #[test]
    fn inserts_a_column_before_the_first() {
        let t = table(T);
        let wide = apply(T, t.insert_col(T, 0).unwrap());
        let t2 = table(&wide);
        assert_eq!(&wide[t2.spec.clone()], "|l|l|c|");
        assert_eq!(
            cells(&wide, &t2),
            vec![vec!["", "A", "B"], vec!["", "c", "{d \\& e}"]]
        );
        // a `>{…}` stays with the column it was on; a column with no bar after it gets none;
        // the rules under some columns move with them
        let s = "\\begin{tabular}{>{\\bfseries}ll}\nA & B \\\\\n\\cline{2-2}\n\
\\multicolumn{2}{c}{C} \\\\\n\\end{tabular}";
        let wide = apply(s, table(s).insert_col(s, 0).unwrap());
        let t2 = table(&wide);
        assert_eq!(&wide[t2.spec.clone()], "l>{\\bfseries}ll");
        assert_eq!(
            cells(&wide, &t2),
            vec![vec!["", "A", "B"], vec!["", "\\multicolumn{2}{c}{C}"]]
        );
        assert!(wide.contains("\\cline{3-3}"), "{wide}");
        // past the last is after the last column
        let wide = apply(T, t.insert_col(T, 2).unwrap());
        assert_eq!(&wide[table(&wide).spec], "|l|c|l|");
    }

    #[test]
    fn adds_and_removes_columns() {
        let t = table(T);
        let wide = apply(T, t.insert_col(T, 1).unwrap());
        let t2 = table(&wide);
        assert_eq!(&wide[t2.spec.clone()], "|l|l|c|");
        assert_eq!(
            cells(&wide, &t2),
            vec![vec!["A", "", "B"], vec!["c", "", "{d \\& e}"]]
        );
        let narrow = apply(T, t.del_col(T, 1).unwrap());
        let t3 = table(&narrow);
        assert_eq!(&narrow[t3.spec.clone()], "|l|");
        assert_eq!(cells(&narrow, &t3), vec![vec!["A"], vec!["c"]]);
        let narrow = apply(T, t.del_col(T, 0).unwrap());
        assert_eq!(&narrow[table(&narrow).spec], "|c|");
        assert_eq!(
            cells(&narrow, &table(&narrow)),
            vec![vec!["B"], vec!["{d \\& e}"]]
        );
    }

    #[test]
    fn reads_a_columns_alignment_letter() {
        let s = "\\begin{tabular}{|l|p{3cm}|c|}\na & b & c\n\\end{tabular}";
        let t = table(s);
        assert_eq!(
            (t.align(s, 0), t.align(s, 1), t.align(s, 2)),
            (Some('l'), None, Some('c'))
        );
    }

    #[test]
    fn spec_tokens_skip_bars_and_keep_arguments() {
        let s = "|l|p{3cm}|@{}c|";
        let got: Vec<&str> = spec_tokens(s).into_iter().map(|r| &s[r]).collect();
        assert_eq!(got, vec!["l", "p{3cm}", "c"]);
    }

    #[test]
    fn a_column_gets_a_width_and_keeps_its_alignment() {
        let s = "\\begin{tabular}{|l|c|}\nA & B \\\\\n\\end{tabular}";
        let t = table(s);
        let (c, pk) = t.set_col_width(s, 1, 72.0).unwrap();
        assert_eq!(pk, vec!["array"]);
        let w = apply(s, vec![c]);
        assert!(
            w.contains("{|l|>{\\centering\\arraybackslash}p{72pt}|}"),
            "{w}"
        );
        let t = table(&w);
        assert_eq!(t.col_width(&w, 1), Some(72.0));
        assert_eq!(t.align(&w, 1), Some('c'));
        let (c, pk) = t.set_col_width(&w, 1, 40.5).unwrap();
        assert!(pk.is_empty());
        let w = apply(&w, vec![c]);
        assert!(w.contains("p{40.5pt}"), "{w}");
    }

    #[test]
    fn rows_keep_room_under_them() {
        let t = table(T);
        assert_eq!(t.row_space(T, 0), 0.0);
        let w = apply(T, vec![t.set_row_space(T, 0, 6.0).unwrap()]);
        assert!(w.contains("A & B \\\\[6pt]"), "{w}");
        let t = table(&w);
        assert_eq!(t.row_space(&w, 0), 6.0);
        let w = apply(&w, vec![t.set_row_space(&w, 0, 0.0).unwrap()]);
        assert_eq!(w, T);
        // the last row has no `\\` to carry it
        assert!(table(T).set_row_space(T, 5, 3.0).is_none());
    }

    #[test]
    fn rules_under_some_columns_follow_them() {
        let src = "\\begin{tabular}{lcr}\na & b & c \\\\\n\\cline{1-2} \\cmidrule(lr){2-3}\\cline{3-3}\nd & e & f \\\\\n\\end{tabular}";
        let rules = |out: &str| {
            out.lines()
                .find(|l| l.contains("cline"))
                .unwrap()
                .to_string()
        };
        let del = |c| rules(&apply(src, table(src).del_col(src, c).unwrap()));
        assert_eq!(del(0), "\\cline{1-1} \\cmidrule(lr){1-2}\\cline{2-2}");
        assert_eq!(del(1), "\\cline{1-1} \\cmidrule(lr){2-2}\\cline{2-2}");
        assert_eq!(del(2), "\\cline{1-2} \\cmidrule(lr){2-2}");
        let add = |c: usize| rules(&apply(src, table(src).insert_col(src, c + 1).unwrap()));
        assert_eq!(add(0), "\\cline{1-3} \\cmidrule(lr){3-4}\\cline{4-4}");
        assert_eq!(add(2), "\\cline{1-2} \\cmidrule(lr){2-3}\\cline{3-3}");
    }

    #[test]
    fn a_column_taken_or_added_under_a_merge_keeps_its_width_right() {
        let src = "\\begin{tabular}{lcr}\n\\multicolumn{2}{l}{ab} & c \\\\\nd & e & f \\\\\ng \\\\\n\\end{tabular}";
        let tb = table(src);
        // the cell after the merge is over the third column
        assert_eq!(tb.col_of(src, 0, 1), 2);
        let out = apply(src, tb.del_col(src, 2).unwrap());
        assert!(
            out.contains("{lc}\n\\multicolumn{2}{l}{ab} \\\\\nd & e \\\\\ng \\\\"),
            "{out}"
        );
        let out = apply(src, tb.del_col(src, 1).unwrap());
        assert!(
            out.contains("{lr}\nab & c \\\\\nd & f \\\\\ng \\\\"),
            "{out}"
        );
        let out = apply(src, tb.insert_col(src, 1).unwrap());
        assert!(
            out.contains("{llcr}\n\\multicolumn{3}{l}{ab} & c \\\\\nd & & e & f"),
            "{out}"
        );
        // every row merged: the columns are still counted
        let src = "\\begin{tabular}{lc}\n\\multicolumn{2}{l}{ab} \\\\\n\\end{tabular}";
        let out = apply(src, table(src).del_col(src, 0).unwrap());
        assert!(out.contains("{c}\nab \\\\"), "{out}");
    }

    #[test]
    fn a_multicolumn_is_read_whole_or_not_at_all() {
        assert_eq!(
            multicolumn("\\multicolumn{3}{|c|}{A {b} c}"),
            Some((3, "A {b} c".to_string()))
        );
        assert_eq!(multicolumn("\\multicolumn{3}{c}{A} x"), None);
        assert_eq!(multicolumn("\\multicolumn{1}{c}{A}"), None);
        assert_eq!(multicolumn("text"), None);
    }
}
/// Tab-separated spreadsheet data. Quoted cells may contain literal separators,
/// doubled quotes and line breaks. Reject incomplete rows before making any edit.
pub struct Grid(pub Vec<Vec<String>>);

impl Grid {
    pub fn parse(input: &str) -> Result<Self, &'static str> {
        if input.trim().is_empty() {
            return Err("Copy spreadsheet cells first");
        }
        let input = input.replace("\r\n", "\n").replace('\r', "\n");
        let mut rows = vec![];
        let mut row = vec![];
        let mut chars = input.chars().peekable();
        loop {
            let mut cell = String::new();
            if chars.peek() == Some(&'"') {
                chars.next();
                loop {
                    match chars.next() {
                        Some('"') if chars.peek() == Some(&'"') => {
                            chars.next();
                            cell.push('"');
                        }
                        Some('"') => break,
                        Some(c) => cell.push(c),
                        None => return Err("Incomplete quoted spreadsheet cell"),
                    }
                }
            } else {
                while chars.peek().is_some_and(|c| !matches!(c, '\t' | '\n')) {
                    cell.push(chars.next().unwrap());
                }
            }
            row.push(super::scan::escape(&cell.replace(['\n', '\t'], " ")));
            match chars.next() {
                Some('\t') => continue,
                None | Some('\n') => {
                    rows.push(std::mem::take(&mut row));
                    if chars.peek().is_none() {
                        break;
                    }
                }
                _ => return Err("Unexpected text after a quoted cell"),
            }
        }
        if rows.iter().any(|r| r.len() != rows[0].len()) {
            return Err("Copy a rectangular range of cells");
        }
        Ok(Self(rows))
    }

    pub fn paste(&self, t: &Table, src: &str, row: usize, col: usize) -> Option<Vec<Change>> {
        let mut changes = vec![];
        for (i, values) in self.0.iter().enumerate() {
            let cells = &t.rows.get(row + i)?.cells;
            let first = (0..cells.len()).find(|&j| t.col_of(src, row + i, j) == col)?;
            for (range, value) in cells.get(first..first + values.len())?.iter().zip(values) {
                let old = &src[range.clone()];
                if old.contains("\\multicolumn")
                    || old.contains("\\multirow")
                    || old.contains("\\begin{")
                {
                    return None;
                }
                changes.push(Change {
                    range: range.clone(),
                    text: value.clone(),
                });
            }
        }
        Some(changes)
    }
}

#[cfg(test)]
mod grid_tests {
    use super::{Grid, apply, find};
    use crate::document::{classes, insert};
    #[test]
    fn spreadsheet_paste_keeps_rules_and_escapes_tex() {
        let g = Grid::parse("A&B\t50%\r\n\"one\nline\"\t\r\n").unwrap();
        let src = insert::table_of(&g.0, "Table", "tab:1", classes::of(""));
        assert!(src.contains(r"A\&B & 50\%"));
        assert!(src.contains("one line"));
        let t = find(&src, 0..src.len()).unwrap();
        assert_eq!(t.rows.len(), 2);
        assert!(g.paste(&t, &src, 0, 1).is_none());
        assert!(Grid::parse("1\t2\n3").is_err());
        let src = r"\begin{tabular}{lll}\hline A & B & C \\ D & E & F \\ \hline\end{tabular}";
        let t = find(src, 0..src.len()).unwrap();
        let result = apply(src, g.paste(&t, src, 0, 1).unwrap());
        assert!(result.contains(r"\hline A & A\&B & 50\%"));
        let merged = r"\begin{tabular}{ll}\multicolumn{2}{c}{Title}\\\end{tabular}";
        let t = find(merged, 0..merged.len()).unwrap();
        assert!(Grid::parse("x").unwrap().paste(&t, merged, 0, 0).is_none());
    }
}
