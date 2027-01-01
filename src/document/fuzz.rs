// Randomised tests of the source editors (table, format, TikZ): documents built from the awkward
// bits of real TeX (comments, escapes, multi-byte text, `\multicolumn`, nested groups, junk), every
// edit tried at every place, and what must hold afterwards checked: no panic, every range lands
// on a character boundary and edits do not overlap, braces stay balanced, and the words on the
// page are the words that were there, for LaTeX too, which reads no comments. The generator is
// seeded, so a failure replays.
use super::Preview;
use super::format::{self, Align, Font, Size, Style as Para};
use super::scan::{balanced, comment_start, group_close};
use super::table::{self, Change};
use super::tikz::{self, Shape, Style as Draw};
use crate::engine::{ByteRange, Fragment, Placement, Span};
use std::collections::BTreeMap;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};

struct Rng(u64);

/// How many random cases a test tries (`FUZZ_N`), and the seed they start from (`FUZZ_SEED`).
fn runs(default: usize) -> (usize, u64) {
    let get = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u64>().ok());
    (
        get("FUZZ_N").map_or(default, |n| n as usize),
        get("FUZZ_SEED").unwrap_or(0),
    )
}

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n.max(1)
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// The live bugs found here: how the failures they make start, and what must be in the input for it
/// to be them and not a new bug that looks the same. A usual run (of no bug) leaves these out; the
/// run of a bug, an ignored test until the bug is fixed, leaves out only the others'.
const KNOWN: &[(&str, &str, fn(&str) -> bool)] = &[
    ("A3", "style normal: a label is gone", a_heading),
    ("A3", "style quote: a label is gone", a_heading),
    ("A3", "style section: a label is gone", a_heading),
    ("A5", "deletion: a line goes into a comment", a_note),
    (
        "A6",
        "item backspace: a brace goes into a comment",
        a_note_above,
    ),
    (
        "A6",
        "item backspace: text goes into or out of a comment",
        a_note_above,
    ),
    (
        "A8",
        "delete range: one paragraph became two",
        whole_lines_selected,
    ),
    (
        "A8",
        "delete range: a paragraph ends in a command's argument",
        whole_lines_selected,
    ),
    (
        "A8",
        "replace: one paragraph became two",
        whole_lines_selected,
    ),
    (
        "A8",
        "replace: a paragraph ends in a command's argument",
        whole_lines_selected,
    ),
    (
        "A13",
        "style section: a brace goes into a comment",
        a_note_last,
    ),
    (
        "A35",
        "line break: a paragraph ends in a command's argument",
        at_a_line_end,
    ),
    ("A35", "line break: one paragraph became two", at_a_line_end),
    (
        "A35",
        "soft enter: a paragraph ends in a command's argument",
        at_a_line_end,
    ),
    (
        "A36",
        "item backspace: a list does not start with an item",
        with_options,
    ),
    (
        "A36",
        "item outdent: a list does not start with an item",
        with_options,
    ),
    ("A17", "set numbered: an alignat loses its columns", any),
    ("A34", "set label: an alignat loses its columns", any),
    (
        "A14",
        "set_lines all: LaTeX reads other cells",
        a_note_in_the_last_row,
    ),
    (
        "A14",
        "set_lines journal: LaTeX reads other cells",
        a_note_in_the_last_row,
    ),
    (
        "A18",
        "html_to_tex: a paragraph ends in a command's argument",
        a_block_in_a_format,
    ),
    (
        "A18",
        "html_to_tex: a paragraph starts with a line break",
        |h| h.contains("<br"),
    ),
    ("A20", "item backspace: a list loses its options", any),
    ("A20", "item enter: a list loses its options", any),
    ("A20", "item outdent: a list loses its options", any),
];

fn any(_: &str) -> bool {
    true
}

fn a_heading(src: &str) -> bool {
    src.trim_start_matches(OPEN).starts_with("\\section")
}

fn with_options(src: &str) -> bool {
    src.contains("\\begin{enumerate}[")
}

fn a_note(src: &str) -> bool {
    src.lines().any(|l| comment_start(l).is_some())
}

/// A comment ends what stands above an item that begins before the caret.
fn a_note_above(src: &str) -> bool {
    let head = src.split(OPEN).next().unwrap();
    let mut items = head.match_indices("\\item");
    items.any(|(i, _)| head[..i].trim_end().lines().last().is_some_and(a_note))
}

/// No words after the last comment; in a heading one anywhere, as its title may have it.
fn a_note_last(src: &str) -> bool {
    if a_heading(src) {
        return a_note(src);
    }
    let src = src.replace(CLOSE, "");
    let lines: Vec<&str> = src.lines().collect();
    let last = lines.iter().rposition(|l| comment_start(l).is_some());
    last.is_some_and(|i| words(&lines[i + 1..].concat()).is_empty())
}

fn a_note_in_the_last_row(src: &str) -> bool {
    a_note(src.rsplit("\\\\").next().unwrap())
}

/// Nothing else is printed on the lines the selection begins and ends in.
fn whole_lines_selected(src: &str) -> bool {
    let (head, tail) = (src.split(OPEN).next(), src.split(CLOSE).next_back());
    let line = [
        head.unwrap().rsplit('\n').next(),
        tail.unwrap().split('\n').next(),
    ];
    line.iter().all(|l| letters(l.unwrap()).is_empty())
}

fn at_a_line_end(src: &str) -> bool {
    let after = src.split(OPEN).next_back().unwrap();
    let line = after.split_once('\n');
    line.is_some_and(|(rest, _)| letters(&read(rest)).is_empty())
}

/// Something is opened that formats words, and a block or a break comes after it.
fn a_block_in_a_format(html: &str) -> bool {
    let formats = [
        "<h", "<pre", "<b>", "<strong", "<i>", "<em", "<u>", "<code", "<span", "<font",
    ];
    let blocks = [
        "<p", "</p", "<br", "<h", "</h", "<ul", "</ul", "<ol", "</ol", "<li", "</li", "<pre",
        "</pre", "<table", "<td", "</t", "<div", "</div", "<block", "</block",
    ];
    let first = formats.iter().filter_map(|t| html.find(t)).min();
    first.is_some_and(|i| blocks.iter().any(|t| html[i + 2..].contains(t)))
}

/// What went wrong, by kind: the shortest input that did it.
struct Failures {
    found: BTreeMap<String, String>,
    bug: &'static str,
}

impl Failures {
    fn of(bug: &'static str) -> Self {
        Failures {
            found: BTreeMap::new(),
            bug,
        }
    }

    fn known(&self, kind: &str, input: &str) -> bool {
        let src = input.split("\n=> ").next().unwrap();
        let mut others = KNOWN.iter().filter(|k| k.0 != self.bug);
        others.any(|(_, start, has)| kind.starts_with(start) && has(src))
    }

    fn note(&mut self, kind: impl Into<String>, input: &str) {
        let kind = kind.into();
        if self.known(&kind, input) {
            return;
        }
        let kept = self.found.entry(kind).or_insert_with(|| input.into());
        if input.len() < kept.len() {
            *kept = input.into();
        }
    }

    /// `f` run with a panic caught and noted.
    fn guard<T>(&mut self, what: &str, input: &str, f: impl FnOnce() -> T) -> Option<T> {
        if std::env::var("FUZZ_TRACE").is_ok() {
            eprintln!("TRACE {what}: {input:?}");
        }
        match catch_unwind(AssertUnwindSafe(f)) {
            Ok(v) => Some(v),
            Err(e) => {
                let msg = e
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                self.note(format!("panic in {what}: {msg}"), input);
                None
            }
        }
    }

    fn report(self) {
        if self.found.is_empty() {
            return;
        }
        let mut out = String::new();
        for (kind, input) in &self.found {
            out.push_str(&format!("\n- {kind}\n  input: {input:?}\n"));
        }
        panic!("{} kinds of failure:{out}", self.found.len());
    }
}

fn on_edges(src: &str, r: &Range<usize>) -> bool {
    r.start <= r.end
        && r.end <= src.len()
        && src.is_char_boundary(r.start)
        && src.is_char_boundary(r.end)
}

/// The changes fit the source, on character boundaries, and none overlaps another.
fn changes_fit(f: &mut Failures, what: &str, src: &str, ch: &[Change]) -> bool {
    let mut ok = true;
    for c in ch {
        if !on_edges(src, &c.range) {
            f.note(
                format!("{what}: a change range is off the text or inside a character"),
                src,
            );
            ok = false;
        }
    }
    if !ok {
        return false;
    }
    let mut spans: Vec<(Range<usize>, bool)> = ch
        .iter()
        .map(|c| (c.range.clone(), c.range.is_empty()))
        .collect();
    spans.sort_by_key(|(r, _)| (r.start, r.end));
    for w in spans.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if a.0.end > b.0.start {
            f.note(format!("{what}: two changes overlap"), src);
            ok = false;
        } else if a.0.start == b.0.start && a.1 != b.1 {
            f.note(
                format!("{what}: an insert and a replace start at one place (order decides)"),
                src,
            );
            ok = false;
        }
    }
    ok
}

/// What a reader sees of `s`: its capital letters and non-ASCII text, commands left out.
fn words(s: &str) -> String {
    shown(s, |c| c.is_ascii_uppercase() || !c.is_ascii())
}

/// All the letters and digits of `s`, commands left out.
fn letters(s: &str) -> String {
    shown(s, char::is_alphanumeric)
}

fn shown(s: &str, seen: fn(char) -> bool) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if chars.peek().is_some_and(|n| n.is_ascii_alphabetic()) {
                while chars.peek().is_some_and(|n| n.is_ascii_alphabetic()) {
                    chars.next();
                }
            } else {
                chars.next();
            }
        } else if seen(c) {
            out.push(c);
        }
    }
    out
}

/// `tex` as LaTeX reads it: a comment goes with its line end and the spaces that start the next
/// line, and a line with nothing on it ends the paragraph.
fn read(tex: &str) -> String {
    let (mut out, mut noted) = (String::new(), false);
    for line in tex.split_inclusive('\n') {
        if line.trim().is_empty() && line.ends_with('\n') {
            out.push_str("\n\n");
            noted = false;
            continue;
        }
        let line = if noted { line.trim_start() } else { line };
        let note = comment_start(line);
        out.push_str(&line[..note.unwrap_or(line.len())]);
        noted = note.is_some();
    }
    out
}

/// Whether a brace, a bracket or an environment of `tex`, as read, has no other half.
fn broken(tex: &str) -> bool {
    !balanced(tex) || tex.matches('[').count() != tex.matches(']').count()
}

/// Whether a comment of `src` has more in it in `out`.
fn swallows(src: &str, out: &str) -> bool {
    let notes = |t: &str| -> Vec<String> {
        let notes = t
            .lines()
            .filter_map(|l| Some(l[comment_start(l)?..].trim_end().to_string()));
        notes.collect()
    };
    let had = notes(src);
    let new = notes(out).into_iter().filter(|n| !had.contains(n));
    new.into_iter()
        .any(|n| had.iter().any(|h| n.starts_with(h)))
}

/// Whether a list of `tex`, as read, starts with something else than an item, or has nothing in it.
fn itemless(tex: &str) -> bool {
    ["\\begin{itemize}", "\\begin{enumerate}"]
        .iter()
        .any(|begin| {
            let mut lists = tex.split(begin).skip(1);
            lists.any(|l| {
                !l.trim_start_matches("[label=(\\alph*)]")
                    .trim_start()
                    .starts_with("\\item")
            })
        })
}

/// Whether a paragraph of `tex`, as read, ends in the argument of a command that takes one
/// paragraph only.
fn ends_in_argument(tex: &str) -> bool {
    let commands = [
        "\\textbf{",
        "\\textit{",
        "\\emph{",
        "\\texttt{",
        "\\underline{",
        "\\section{",
    ];
    commands.iter().any(|c| {
        let mut opens = tex.match_indices(c).map(|(i, _)| i + c.len() - 1);
        opens.any(|i| group_close(tex, i).is_some_and(|e| tex[i..e].contains("\n\n")))
    })
}

/// How many paragraphs of `tex`, as read, have words in them.
fn paragraphs(tex: &str) -> usize {
    let text = tex.split("\n\n").filter(|p| !words(p).is_empty());
    text.count()
}

/// Whether the words around `r` of `src` are still printed in `out`, where `r` was changed.
fn around_stays(src: &str, r: &Range<usize>, out: &str, words: fn(&str) -> String) -> bool {
    let [head, tail, all] = [&src[..r.start], &src[r.end..], out].map(|t| words(&read(t)));
    all.len() >= head.len() + tail.len() && all.starts_with(&head) && all.ends_with(&tail)
}

// ---------------------------------------------------------------- tables

const CELLS: &[&str] = &[
    "A",
    "B",
    "",
    " ",
    "AB",
    "é日",
    "😀",
    "{A & B}",
    "A \\& B",
    "\\multicolumn{2}{c}{M}",
    "$a_{1}$",
    "\\textbf{A}",
    "\\cellcolor{yellow}A",
    "\\textcolor{red}{A}",
    "\\begin{itemize}\\item A \\item B\\end{itemize}",
    "A % note\n",
    "100\\%",
];
const RULES_: &[&str] = &[
    "",
    "",
    "\\hline",
    "\\toprule",
    "\\midrule",
    "\\hline\\hline",
    "\\cline{1-2}",
    "\\cmidrule(lr){1-2}",
];
const ENDS: &[&str] = &["\\\\", "\\\\", "\\\\[3pt]", "\\\\*", "\\\\ "];
const COLS: &[&str] = &[
    "l",
    "c",
    "r",
    "p{3cm}",
    "m{20mm}",
    ">{\\raggedleft\\arraybackslash}p{30pt}",
    "p{1.5in}",
    "@{}l",
    "b{2cm}",
];
const JUNK: &[&str] = &[
    "{",
    "}",
    "&",
    "\\\\",
    "\\",
    "%",
    "\\hline",
    "A",
    "é",
    "\n",
    " ",
    "\\begin{x}",
    "\\end{x}",
    "[",
    "]",
    "$",
    "|",
    ">{",
];

/// Columns of more than a letter and its `{…}`, the last over two.
const WIDE: &[&str] = &["S[table-format=1.2]", "D{.}{.}{2}", "*{2}{c}"];

fn gen_table(r: &mut Rng, bug: &str) -> (String, bool) {
    let clean = r.chance(80);
    let cols = 1 + r.below(4);
    let mut spec = String::new();
    if clean {
        let bars = r.chance(30);
        if bars {
            spec.push('|');
        }
        let mut left = cols;
        while left > 0 {
            let wide = bug == "A15" && r.chance(40);
            let col = *r.pick(if wide { WIDE } else { COLS });
            let over = if col.starts_with('*') { 2 } else { 1 };
            if over > left {
                continue;
            }
            left -= over;
            spec.push_str(col);
            if bars {
                spec.push('|');
            }
        }
    } else {
        for _ in 0..r.below(8) {
            spec.push_str(r.pick(COLS));
            spec.push_str(r.pick(JUNK));
        }
    }
    let indent = *r.pick(&["", "  ", "\t"]);
    let mut body = String::new();
    for k in 0..1 + r.below(4) {
        body.push_str(&format!("\n{indent}{}", r.pick(RULES_)));
        body.push_str(&format!("\n{indent}"));
        for c in 0..cols {
            if c > 0 {
                body.push_str(" & ");
            }
            if clean {
                // a `\multicolumn` spans the row; the other cells are single
                let cell = loop {
                    let c = *r.pick(CELLS);
                    if !c.contains("multicolumn") {
                        break c;
                    }
                    if r.chance(10) && cols >= 2 {
                        break c;
                    }
                };
                body.push_str(cell);
                if cell.contains("multicolumn") {
                    break;
                }
            } else if r.chance(70) {
                body.push_str(r.pick(CELLS));
            } else {
                body.push_str(r.pick(JUNK));
            }
        }
        // the last row may leave out its `\\`
        if !(clean && k > 2 && r.chance(30)) {
            body.push(' ');
            body.push_str(r.pick(ENDS));
        }
    }
    if r.chance(60) {
        body.push_str(&format!("\n{indent}{}", r.pick(RULES_)));
    }
    body.push('\n');
    let src = format!("Intro é\n\\begin{{tabular}}{{{spec}}}{body}\\end{{tabular}}\nOutro 日\n");
    (src, clean)
}

fn uniform(t: &table::Table) -> bool {
    let n = t.cols();
    t.rows.iter().all(|r| r.cells.len() == n)
}

fn cell_texts(src: &str, t: &table::Table) -> Vec<Vec<String>> {
    t.rows
        .iter()
        .map(|r| {
            r.cells
                .iter()
                .map(|c| src[c.clone()].trim().to_string())
                .collect()
        })
        .collect()
}

/// The cells as LaTeX reads them.
fn cells_read(src: &str) -> Vec<Vec<String>> {
    let src = read(src);
    table::find(&src, 0..src.len()).map_or(vec![], |t| cell_texts(&src, &t))
}

/// The letters of the columns that LaTeX makes of the table's spec: None where it stops.
fn columns(spec: &str) -> Option<String> {
    let (mut out, mut at) = (String::new(), 0);
    let arg = |at: &mut usize| {
        let open = *at;
        *at += match spec[open..].starts_with('{') {
            true => group_close(spec, open)? + 1 - open,
            false => spec[open..].chars().next()?.len_utf8(),
        };
        Some(spec[open..*at].trim_matches(['{', '}']))
    };
    while let Some(c) = spec[at..].chars().next() {
        if c == '{' {
            out += &columns(arg(&mut at)?)?;
            continue;
        }
        at += c.len_utf8();
        // (what belongs to the letter: `p{3cm}`, `D{.}{.}{2}`, `S[table-format=1.2]`)
        let args = match c {
            'p' | 'm' | 'b' | '@' | '>' => 1,
            'D' => 3,
            _ => 0,
        };
        for _ in 0..args {
            arg(&mut at)?;
        }
        if c == 'S' && spec[at..].starts_with('[') {
            at += spec[at..].find(']')? + 1;
        }
        match c {
            '|' | ' ' | '@' | '>' => {}
            '*' => {
                let times = arg(&mut at)?.parse().ok()?;
                out += &columns(arg(&mut at)?)?.repeat(times);
            }
            'l' | 'c' | 'r' | 'p' | 'm' | 'b' | 'D' | 'S' => out.push(c),
            _ => return None,
        }
    }
    Some(out)
}

/// Whether the table of `out`, edited from `src`, has the cells `want` for LaTeX, and the columns it
/// had but for the one edited, `col`.
fn table_reads(
    f: &mut Failures,
    what: &str,
    src: &str,
    out: &str,
    mut want: Vec<Vec<String>>,
    col: Option<usize>,
) {
    let input = format!("{src}\n=> {out}");
    if !broken(&read(src)) && broken(&read(out)) {
        f.note(format!("{what}: a brace or bracket is lost"), &input);
    }
    // (an empty last row prints nothing)
    let mut cells = cells_read(out);
    for rows in [&mut want, &mut cells] {
        while rows.last().is_some_and(|r| r.iter().all(String::is_empty)) {
            rows.pop();
        }
    }
    if cells != want {
        f.note(format!("{what}: LaTeX reads other cells"), &input);
    }
    let others = |tex: &str, new: bool| {
        let t = table::find(tex, 0..tex.len())?;
        let mut all: Vec<char> = columns(&tex[t.spec])?.chars().collect();
        if let Some(col) = col.filter(|c| *c < all.len() && !new) {
            all.remove(col);
        }
        Some(all)
    };
    let had = others(src, what == "add_col");
    if had.is_some() && others(out, what == "del_col") != had {
        f.note(format!("{what}: the other columns change"), &input);
    }
}

fn table_ranges_fit(f: &mut Failures, src: &str, t: &table::Table) {
    let mut all: Vec<Range<usize>> = vec![t.spec.clone(), t.body.clone()];
    for r in &t.rows {
        all.extend(r.cells.iter().cloned());
        all.extend(r.end.clone());
        all.push(r.start..r.start);
    }
    for r in all {
        if !on_edges(src, &r) {
            f.note(
                "table: a parsed range is off the text or inside a character",
                src,
            );
        }
    }
}

fn after(src: &str, ch: Vec<Change>) -> String {
    table::apply(src, ch)
}

fn fuzz_table_one(f: &mut Failures, src: &str, clean: bool) {
    let Some(t) = f
        .guard("table::find", src, || table::find(src, 0..src.len()))
        .flatten()
    else {
        return;
    };
    table_ranges_fit(f, src, &t);
    let (rows, cols) = (t.rows.len(), t.cols());
    let sound = clean && uniform(&t) && rows > 0;
    let before = cell_texts(src, &t);

    // (LaTeX stops at a line after a row without its `\\`)
    let ruled = |c: &String| ["line", "rule"].iter().any(|r| c.contains(r));
    let plain = !src.contains("multicolumn") && !cells_read(src).iter().flatten().any(ruled);

    // reading things never panics, at any index
    f.guard("table reads", src, || {
        for i in 0..cols + 2 {
            let _ = (t.align(src, i), t.col_width(src, i));
        }
        for i in 0..rows + 2 {
            let _ = t.row_space(src, i);
        }
    });

    for row in 0..rows + 2 {
        for (what, res) in [
            (
                "add_row",
                f.guard("add_row", src, || t.insert_row(src, row).map(|c| vec![c]))
                    .flatten(),
            ),
            (
                "del_row",
                f.guard("del_row", src, || t.del_row(src, row).map(|c| vec![c]))
                    .flatten(),
            ),
            (
                "set_row_space",
                f.guard("set_row_space", src, || {
                    t.set_row_space(src, row, 7.0).map(|c| vec![c])
                })
                .flatten(),
            ),
        ] {
            let Some(ch) = res else { continue };
            if !changes_fit(f, what, src, &ch) {
                continue;
            }
            let out = after(src, ch);
            let Some(t2) = f
                .guard("find after edit", &out, || table::find(&out, 0..out.len()))
                .flatten()
            else {
                if sound && row < rows {
                    f.note(format!("{what}: the table is gone after the edit"), src);
                }
                continue;
            };
            if !(sound && row < rows) {
                continue;
            }
            match what {
                "add_row" if t2.rows.len() != rows + 1 => {
                    f.note("add_row: rows != before + 1", src)
                }
                "del_row" if t2.rows.len() + 1 != rows => {
                    f.note("del_row: rows != before - 1", src)
                }
                "set_row_space" if (t2.row_space(&out, row) - 7.0).abs() > 0.11 => {
                    f.note("set_row_space: the room is not what was set", src)
                }
                _ => {}
            }
            // the other cells keep their text
            if what == "add_row" && sound {
                let got = cell_texts(&out, &t2);
                let mut want = before.clone();
                want.insert(row, vec![String::new(); cols]);
                if got != want {
                    f.note("add_row: the other cells changed", src);
                }
            }
            if what == "del_row" && sound {
                let got = cell_texts(&out, &t2);
                let mut want = before.clone();
                want.remove(row);
                if got != want {
                    f.note("del_row: the other cells changed", src);
                }
            }
        }
    }

    for col in 0..cols + 2 {
        let ops: Vec<(&str, Option<Vec<Change>>)> = vec![
            (
                "add_col",
                f.guard("add_col", src, || t.insert_col(src, col)).flatten(),
            ),
            (
                "del_col",
                f.guard("del_col", src, || t.del_col(src, col)).flatten(),
            ),
            (
                "set_col_width",
                f.guard("set_col_width", src, || {
                    t.set_col_width(src, col, 72.0).map(|(c, _)| vec![c])
                })
                .flatten(),
            ),
            (
                "set_align",
                f.guard("set_align", src, || t.set_align(src, col..col + 1, 'r'))
                    .flatten()
                    .map(|(c, _)| vec![c]),
            ),
        ];
        for (what, res) in ops {
            let Some(ch) = res else { continue };
            if !changes_fit(f, what, src, &ch) {
                continue;
            }
            let out = after(src, ch);
            let Some(t2) = f
                .guard("find after edit", &out, || table::find(&out, 0..out.len()))
                .flatten()
            else {
                if sound && col < cols {
                    f.note(format!("{what}: the table is gone after the edit"), src);
                }
                continue;
            };
            if !(sound && col < cols) {
                continue;
            }
            if plain {
                let mut want = cells_read(src);
                for row in &mut want {
                    match what {
                        "add_col" => row.insert(col, String::new()),
                        "del_col" => drop(row.remove(col)),
                        _ => {}
                    }
                }
                table_reads(f, what, src, &out, want, Some(col));
            }
            match what {
                "add_col" if t2.width(&out) != t.width(src) + 1 => {
                    f.note("add_col: cols != before + 1", src)
                }
                "del_col" if t2.width(&out) + 1 != t.width(src) => {
                    f.note("del_col: cols != before - 1", src)
                }
                "set_col_width"
                    if t2
                        .col_width(&out, col)
                        .is_none_or(|w| (w - 72.0).abs() > 0.2) =>
                {
                    f.note("set_col_width: the width is not what was set", src)
                }
                _ => {}
            }
            if what == "set_col_width" && cell_texts(&out, &t2) != before {
                f.note(format!("{what}: a cell changed"), src);
            }
            if what == "set_col_width" {
                // the alignment of the column survives a width
                if let Some(a) = t.align(src, col)
                    && t2.align(&out, col) != Some(a)
                {
                    f.note("set_col_width: the alignment was lost", src);
                }
            }
        }
    }

    for style in ["all", "journal", "none"] {
        let rules = super::classes::BOOKTABS;
        let set = f.guard("set_lines", src, || t.set_lines(src, style, &rules));
        let Some(ch) = set
            .flatten()
            .filter(|ch| changes_fit(f, "set_lines", src, ch))
        else {
            continue;
        };
        if sound && plain {
            let what = format!("set_lines {style}");
            table_reads(f, &what, src, &after(src, ch), cells_read(src), None);
        }
    }
}

#[test]
fn fuzz_tables() {
    tables(4000, "");
}

#[test]
#[ignore = "bug A14: a row ending in a comment gets its `\\\\` in it"]
fn fuzz_lines_under_a_last_row_with_a_comment() {
    tables(4000, "A14");
}

#[test]
#[ignore = "bug A15: S[..], D{..}{..}{..} and *{n}{..} are misread"]
fn fuzz_columns_of_numbers_and_repeated_columns() {
    tables(4000, "A15");
}

fn tables(n: usize, bug: &'static str) {
    let mut f = Failures::of(bug);
    let (n, seed) = runs(n);
    let mut r = Rng(0x9E37_79B9_7F4A_7C15 ^ seed.wrapping_mul(0x9E37_79B9));
    for _ in 0..n {
        let (src, clean) = gen_table(&mut r, bug);
        fuzz_table_one(&mut f, &src, clean);
    }
    f.report();
}

// ---------------------------------------------------------------- formatting

const WORDS: &[&str] = &["AB", "CD", "E", "é日", "😀x", "ÉCOLE", "X Y"];

/// The source built so far, and the places in it a caret or selection edge can be: the page shows
/// only text, so they are the starts and ends of its words, never inside a command.
struct Gen {
    s: String,
    spots: Vec<usize>,
    bug: &'static str,
    /// With lone braces in its comments: few, as half of the edits are not tried on them (A31).
    lone: bool,
}

impl Gen {
    fn text(&mut self, w: &str) {
        self.spots.push(self.s.len());
        self.s.push_str(w);
        self.spots.push(self.s.len());
    }
}

fn gen_inline(r: &mut Rng, g: &mut Gen, depth: usize) {
    for _ in 0..1 + r.below(4) {
        let n = if depth >= 3 { 0 } else { r.below(14) };
        let wrap = |g: &mut Gen, r: &mut Rng, open: &str| {
            g.s.push_str(open);
            gen_inline(r, g, depth + 1);
            g.s.push('}');
        };
        match n {
            0..=3 => {
                // (at times at the end of its line)
                let line = r.chance(20);
                let w = format!("{}{}", r.pick(WORDS), if line { "" } else { " " });
                g.text(&w);
                g.s.push_str(if line { "\n" } else { "" });
            }
            4 => wrap(g, r, "\\textbf{"),
            5 => wrap(g, r, "\\emph{"),
            6 => wrap(g, r, "{\\large "),
            7 => wrap(g, r, "\\textcolor{red}{"),
            8 => wrap(g, r, "\\texttt{"),
            9 => g.text("$x_{1}$ "),
            10 => g.text("100\\% "),
            11 => g.s.push_str("% note ZZ\n"),
            12 if g.lone => g.s.push_str(r.pick(&["% note } ZZ\n", "% {note ZZ\n"])),
            _ => wrap(g, r, "\\uline{"),
        }
    }
}

fn gen_list(r: &mut Rng, g: &mut Gen, depth: usize) {
    let (env, options) = *r.pick(&[("itemize", ""), ("enumerate", "[label=(\\alph*)]")]);
    g.s.push_str(&format!("\\begin{{{env}}}{options}"));
    for k in 0..2 + r.below(2) {
        if g.bug == "A33" && k == 0 && r.chance(30) {
            g.s.push_str("\n% ZZ");
        }
        if g.bug == "A19" && k > 0 && r.chance(30) {
            g.s.push_str("\n% \\item ZZ");
        }
        g.s.push_str("\n\\item ");
        if !r.chance(5) {
            gen_inline(r, g, 1);
        }
        if depth == 0 && r.chance(30) {
            g.s.push('\n');
            gen_list(r, g, 1);
        }
    }
    g.s.push_str(&format!("\n\\end{{{env}}}"));
}

fn gen_block(r: &mut Rng, g: &mut Gen) {
    match r.below(8) {
        0 => gen_list(r, g, 0),
        1 => {
            g.s.push_str("\\begin{center}\n");
            gen_inline(r, g, 1);
            g.s.push_str("\n\\end{center}");
        }
        2 => {
            g.s.push_str("\\section{");
            gen_inline(r, g, 2);
            g.s.push('}');
            if r.chance(50) {
                g.s.push_str("\\label{s}");
            }
            if g.bug == "A3" && r.chance(50) {
                g.s.push(' ');
                gen_inline(r, g, 1);
            }
        }
        3 => {
            g.s.push_str("\\centering ");
            gen_inline(r, g, 1);
        }
        4 => {
            g.s.push_str("\\begin{flushright}\n");
            gen_inline(r, g, 1);
            g.s.push_str("\n\\end{flushright}");
        }
        _ => {
            gen_inline(r, g, 0);
            if r.chance(10) {
                g.s.push_str("\\label{s}");
            }
        }
    }
}

fn gen_doc(r: &mut Rng, bug: &'static str) -> (String, Vec<Range<usize>>, Vec<usize>) {
    let mut g = Gen {
        s: String::new(),
        spots: vec![],
        bug,
        lone: bug == "A31" || r.chance(10),
    };
    let mut blocks = vec![];
    for k in 0..1 + r.below(4) {
        if k > 0 {
            g.s.push_str("\n\n");
        }
        let start = g.s.len();
        gen_block(r, &mut g);
        let end = start + g.s[start..].trim_end().len();
        blocks.push(start..end);
    }
    (g.s, blocks, g.spots)
}

const OPEN: char = '⟦';
const CLOSE: char = '⟧';

/// One paragraph and the selection in it.
#[derive(Clone)]
struct Case {
    src: String,
    sel: Range<usize>,
}

impl Case {
    /// The paragraph with the selection's edges marked.
    fn marked(&self) -> String {
        format!(
            "{}{OPEN}{}{CLOSE}{}",
            &self.src[..self.sel.start],
            &self.src[self.sel.clone()],
            &self.src[self.sel.end..]
        )
    }

    fn parse(m: &str) -> Option<Case> {
        let a = m.find(OPEN)?;
        let b = m.find(CLOSE)?;
        if a > b {
            return None;
        }
        let src = m.replace([OPEN, CLOSE], "");
        let sel = a..b - OPEN.len_utf8();
        Some(Case { src, sel })
    }
}

type FmtFn = Box<dyn Fn(&str, Range<usize>, Range<usize>) -> Option<format::Fmt>>;

fn fmt_ops() -> Vec<(String, FmtFn)> {
    let mut v: Vec<(String, FmtFn)> = vec![];
    for cmd in [
        "textbf", "textit", "uline", "sout", "texttt", "added", "deleted", "keyterm",
    ] {
        v.push((
            format!("toggle {cmd}"),
            Box::new(move |s, b, sel| format::toggle_inline(s, b, sel, cmd)),
        ));
    }
    v.push((
        "size large".into(),
        Box::new(|s, b, sel| format::set_size(s, b, sel, Size::Named("large"))),
    ));
    v.push((
        "size normal".into(),
        Box::new(|s, b, sel| format::set_size(s, b, sel, Size::Named("normalsize"))),
    ));
    v.push((
        "size 13.5pt".into(),
        Box::new(|s, b, sel| format::set_size(s, b, sel, Size::Pt(13.5))),
    ));
    v.push((
        "size up".into(),
        Box::new(|s, b, sel| format::step_size(s, b, sel, 1)),
    ));
    v.push((
        "size down".into(),
        Box::new(|s, b, sel| format::step_size(s, b, sel, -2)),
    ));
    for (n, f) in [
        ("serif", Font::Serif),
        ("sans", Font::Sans),
        ("mono", Font::Mono),
        ("named", Font::Named("lato".into())),
    ] {
        v.push((
            format!("font {n}"),
            Box::new(move |s, b, sel| format::set_font(s, b, sel, &f)),
        ));
    }
    for c in ["red", "blue"] {
        v.push((
            format!("colour {c}"),
            Box::new(move |s, b, sel| format::set_color(s, b, sel, c)),
        ));
    }
    for env in ["itemize", "enumerate"] {
        v.push((
            format!("list {env}"),
            Box::new(move |s, b, sel| format::toggle_list(s, b, sel.start, env)),
        ));
    }
    for (n, a) in [
        ("left", Align::Left),
        ("centre", Align::Center),
        ("right", Align::Right),
        ("justify", Align::Justify),
    ] {
        v.push((
            format!("align {n}"),
            Box::new(move |s, b, _| format::align(s, b, a)),
        ));
    }
    for (n, st) in [
        ("normal", Para::Normal),
        ("section", Para::Heading("section")),
        ("quote", Para::Quote),
        ("title", Para::Title),
    ] {
        v.push((
            format!("style {n}"),
            Box::new(move |s, b, _| format::set_style(s, b, st)),
        ));
    }
    // the caret's edits, as the same kind of change (the selection after is where the caret goes)
    let fmt = |e: super::caret::Edit| format::Fmt {
        range: e.range,
        text: e.text,
        select: e.caret..e.caret,
        packages: vec![],
    };
    v.push((
        "delete range".into(),
        Box::new(move |s, _, sel| Some(fmt(super::caret::delete_range(s, sel.start, sel.end)))),
    ));
    v.push((
        "replace".into(),
        Box::new(move |s, _, sel| {
            let (range, text) = super::find::replace(s, sel, "");
            Some(fmt(super::caret::Edit::marked(range, &text)))
        }),
    ));
    v.push((
        "enter".into(),
        Box::new(move |s, b, sel| {
            super::caret::enter_in_paragraph(s, b, sel.start, false).map(fmt)
        }),
    ));
    v.push((
        "soft enter".into(),
        Box::new(move |s, b, sel| super::caret::enter_in_paragraph(s, b, sel.start, true).map(fmt)),
    ));
    v.push((
        "line break".into(),
        Box::new(move |s, b, sel| super::caret::line_break(s, b, sel.start).map(fmt)),
    ));
    v.push((
        "insert block".into(),
        Box::new(move |s, b, sel| {
            let place = super::caret::block_place(s, b, sel.start);
            Some(fmt(place.edit("\\begin{center}Q\\end{center}")))
        }),
    ));
    v.push((
        "item enter".into(),
        Box::new(move |s, _, sel| {
            super::caret::item_at(s, sel.start)
                .and_then(|it| super::caret::enter_in_item(s, &it, sel.start))
                .map(fmt)
        }),
    ));
    v.push((
        "item indent".into(),
        Box::new(move |s, _, sel| {
            super::caret::item_at(s, sel.start)
                .and_then(|it| super::caret::indent_item(s, &it, sel.start))
                .map(fmt)
        }),
    ));
    v.push((
        "item outdent".into(),
        Box::new(move |s, _, sel| {
            super::caret::item_at(s, sel.start)
                .and_then(|it| super::caret::outdent_item(s, &it, sel.start))
                .map(fmt)
        }),
    ));
    v.push((
        "item backspace".into(),
        Box::new(move |s, _, sel| {
            super::caret::item_at(s, sel.start)
                .and_then(|it| super::caret::backspace_item(s, &it, sel.start))
                .map(fmt)
        }),
    ));
    v
}

/// What the edit gets wrong: a short, stable name for each thing.
fn judge(c: &Case, name: &str, op: &FmtFn) -> Vec<String> {
    let block = 0..c.src.len();
    let res = match catch_unwind(AssertUnwindSafe(|| {
        op(&c.src, block.clone(), c.sel.clone())
    })) {
        Ok(r) => r,
        Err(_) => return vec![format!("{name}: panics")],
    };
    let Some(fm) = res else { return vec![] };
    if !on_edges(&c.src, &fm.range) {
        return vec![format!(
            "{name}: range is off the text or inside a character"
        )];
    }
    let out = format!(
        "{}{}{}",
        &c.src[..fm.range.start],
        fm.text,
        &c.src[fm.range.end..]
    );
    if !on_edges(&out, &fm.select) {
        return vec![format!(
            "{name}: the selection after is off the new text or inside a character"
        )];
    }
    let (was, now) = (read(&c.src), read(&out));
    let mut wrong = vec![];
    let mut wrong_if = |is: bool, what: &str| {
        if is {
            wrong.push(format!("{name}: {what}"));
        }
    };
    wrong_if(
        !broken(&was) && broken(&now),
        match swallows(&c.src, &out) {
            true => "a brace goes into a comment",
            false => "braces or environments no longer balance",
        },
    );
    wrong_if(
        !itemless(&was) && itemless(&now),
        "a list does not start with an item",
    );
    wrong_if(
        !ends_in_argument(&was) && ends_in_argument(&now),
        "a paragraph ends in a command's argument",
    );
    if ["delete range", "replace"].contains(&name) {
        // the text around the selection stays, in order
        let (head, tail) = (words(&c.src[..c.sel.start]), words(&c.src[c.sel.end..]));
        let w = words(&out);
        wrong_if(
            !(w.starts_with(&head) && w.ends_with(&tail) && w.len() >= head.len() + tail.len()),
            "the text around the selection changed",
        );
        wrong_if(
            !around_stays(&c.src, &c.sel, &out, words),
            "text goes into or out of a comment",
        );
        wrong_if(
            paragraphs(&now) > paragraphs(&was),
            "one paragraph became two",
        );
    } else if name != "insert block" {
        wrong_if(words(&c.src) != words(&out), "the words changed");
        wrong_if(
            words(&was) != words(&now),
            "text goes into or out of a comment",
        );
        let labels = |t: &str| t.matches("\\label{s}").count();
        wrong_if(labels(&now) != labels(&was), "a label is gone");
    }
    wrong_if(
        name == "line break" && paragraphs(&now) > paragraphs(&was),
        "one paragraph became two",
    );
    if ["item enter", "item outdent", "item backspace"].contains(&name) {
        let bare = |t: &str| {
            let begins = t.matches("\\begin{enumerate}").count();
            begins - t.matches("\\begin{enumerate}[").count()
        };
        wrong_if(
            bare(&out) > bare(&c.src),
            match bare(&out) > bare(&c.src) + 1 {
                true => "more than one list loses its options",
                false => "a list loses its options",
            },
        );
    }
    wrong
}

/// Where the group (`{…}`) opened at `open` ends.
fn group_to(m: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut chars = m[open..].char_indices();
    while let Some((i, ch)) = chars.next() {
        match ch {
            '\\' => {
                chars.next();
            }
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Smaller versions of a marked paragraph: a group unwrapped or gone, a word or a comment gone.
fn smaller(m: &str) -> Vec<String> {
    let mut out = vec![];
    let marks = |t: &str| t.contains(OPEN) || t.contains(CLOSE);
    for (i, ch) in m.char_indices() {
        if ch == '{' {
            // `\cmd{…}` or a bare `{…}`
            let head = m[..i].trim_end_matches(|c: char| {
                c != '\\' && c != '}' && c != '{' && c != ' ' && c != '\n'
            });
            let from = if head.ends_with('\\') {
                head.len() - 1
            } else {
                i
            };
            let from = if m[..i].ends_with(['}', ']']) {
                i
            } else {
                from
            };
            if let Some(j) = group_to(m, i) {
                let inner = &m[i + 1..j];
                if !marks(&m[from..=j]) {
                    out.push(format!("{}{}", &m[..from], &m[j + 1..]));
                }
                out.push(format!("{}{}{}", &m[..from], inner, &m[j + 1..]));
            }
        }
    }
    let words = WORDS
        .iter()
        .flat_map(|w| [format!("{w} "), format!("{w}\n")]);
    for w in words.chain([
        "$x_{1}$ ".into(),
        "100\\% ".into(),
        "% note ZZ\n".into(),
        "% note } ZZ\n".into(),
        "% {note ZZ\n".into(),
        "\\label{s}".into(),
    ]) {
        let mut at = 0;
        while let Some(k) = m[at..].find(&w) {
            let i = at + k;
            out.push(format!("{}{}", &m[..i], &m[i + w.len()..]));
            at = i + w.len();
        }
    }
    out.retain(|t| t.contains(OPEN) && t.contains(CLOSE) && t.len() < m.len());
    out
}

/// The smallest paragraph that still goes wrong the same way, and not by a bug known.
fn shrink(c: Case, name: &str, op: &FmtFn, kind: &str, f: &Failures) -> Case {
    let mut best = c;
    'again: loop {
        for t in smaller(&best.marked()) {
            let Some(cand) = Case::parse(&t) else {
                continue;
            };
            if broken(&read(&cand.src)) || f.known(kind, &cand.marked()) {
                continue;
            }
            if judge(&cand, name, op).iter().any(|k| k == kind) {
                best = cand;
                continue 'again;
            }
        }
        return best;
    }
}

#[test]
fn fuzz_formatting() {
    formatting(4300, "");
}

#[test]
#[ignore = "bug A3: a style drops the heading's label and run-in text"]
fn fuzz_headings_keep_their_label_and_text() {
    formatting(1000, "A3");
}

#[test]
#[ignore = "bug A6: an item joined to one that ends in a comment goes into it"]
fn fuzz_items_joined_after_a_comment() {
    formatting(1000, "A6");
}

#[test]
#[ignore = "bug A8: a line deleted leaves a blank line"]
fn fuzz_deleting_keeps_paragraphs_whole() {
    formatting(1000, "A8");
}

#[test]
#[ignore = "bug A13: the closing brace goes into the comment"]
fn fuzz_headings_made_of_text_with_a_comment() {
    formatting(1000, "A13");
}

#[test]
#[ignore = "bug A19: a list taken off prints its commented-out items"]
fn fuzz_lists_with_a_commented_item() {
    formatting(1000, "A19");
}

#[test]
#[ignore = "bug A20: the second half loses the options"]
fn fuzz_a_list_split_in_two_keeps_its_options() {
    formatting(1000, "A20");
}

#[test]
#[ignore = "bug A31: a brace in a comment is taken for a group's"]
fn fuzz_a_lone_brace_in_a_comment() {
    formatting(1000, "A31");
}

#[test]
#[ignore = "bug A33: what stands between `\\begin` and the first item is deleted"]
fn fuzz_leaving_a_list_keeps_what_stands_before_its_items() {
    formatting(1000, "A33");
}

#[test]
#[ignore = "bug A35: `\\\\` and a line end, before the line end, are a blank line"]
fn fuzz_a_line_break_at_the_end_of_a_line() {
    formatting(1000, "A35");
}

#[test]
#[ignore = "bug A36: a list with options left with no item stays"]
fn fuzz_an_item_that_leaves_its_list_alone() {
    formatting(1000, "A36");
}

/// The edits that take a lone brace in a comment for the end or the start of a group (A31).
const COUNTS_LONE: &[&str] = &[
    "toggle",
    "font",
    "enter",
    "soft enter",
    "line break",
    "style",
    "item enter",
];

fn formatting(n: usize, bug: &'static str) {
    let mut f = Failures::of(bug);
    let (n, seed) = runs(n);
    let mut r = Rng(0xD1B5_4A32_D192_ED03 ^ seed.wrapping_mul(0x9E37_79B9));
    let ops = fmt_ops();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..n {
        let (src, blocks, spots) = gen_doc(&mut r, bug);
        let block = blocks[r.below(blocks.len())].clone();
        let mine: Vec<usize> = spots
            .iter()
            .copied()
            .filter(|s| block.contains(s) || *s == block.end)
            .map(|s| s - block.start)
            .collect();
        if mine.is_empty() {
            continue;
        }
        let text = src[block].to_string();
        let (a, b) = (*r.pick(&mine), *r.pick(&mine));
        let sel = match r.below(4) {
            0 => a..a,
            1 => 0..text.len(),
            _ => a.min(b)..a.max(b),
        };
        let case = Case { src: text, sel };
        let lone = case.src.contains("% note }") || case.src.contains("% {note");
        for (name, op) in &ops {
            if lone && bug != "A31" && COUNTS_LONE.iter().any(|n| name.starts_with(n)) {
                continue;
            }
            let wrong = judge(&case, name, op);
            for kind in &wrong {
                if !f.known(kind, &case.marked()) && seen.insert(kind.clone()) {
                    let small = shrink(case.clone(), name, op, kind, &f);
                    let fm = op(&small.src, 0..small.src.len(), small.sel.clone());
                    let mut out = small.src.clone();
                    if let Some(fm) = fm {
                        out.replace_range(fm.range, &fm.text);
                    }
                    f.note(kind, &format!("{}\n=> {out}", small.marked()));
                }
            }
            if !wrong.is_empty() {
                continue;
            }
            // done again over what it left selected (a toggle turns off, a size moves on): the
            // paragraph must still be sound
            let Some(fm) = op(&case.src, 0..case.src.len(), case.sel.clone()) else {
                continue;
            };
            let out = format!(
                "{}{}{}",
                &case.src[..fm.range.start],
                fm.text,
                &case.src[fm.range.end..]
            );
            let next = Case {
                src: out,
                sel: fm.select,
            };
            let mut again = judge(&next, name, op);
            if let Some(cmd) = name.strip_prefix("toggle ")
                && let Some(off) = op(&next.src, 0..next.src.len(), next.sel.clone())
            {
                let new = |s: &str| !s.contains(&format!("\\{cmd}")) && !s.contains("\\emph");
                let mut back = next.src.clone();
                back.replace_range(off.range, &off.text);
                if !case.sel.is_empty() && new(&case.src) && back != case.src {
                    again.push(format!("{name}: is not taken off"));
                }
            }
            for kind in again {
                let kind = format!("{kind} (the second time)");
                if !f.known(&kind, &next.marked()) && seen.insert(kind.clone()) {
                    f.note(kind, &next.marked());
                }
            }
        }
        f.guard("reads", &case.src, || {
            let _ = format::formats_at(&case.src, 0..case.src.len(), case.sel.start);
            let _ = format::font_and_color_at(&case.src, 0..case.src.len(), case.sel.start);
            let _ = format::size_at(&case.src, 0..case.src.len(), case.sel.start);
            let _ = format::style_of(&case.src, 0..case.src.len());
        });
    }
    f.report();
}

// ---------------------------------------------------------------- TikZ

const STMTS: &[&str] = &[
    "\\draw (0,0) -- (1.5, -2);",
    "\\draw[red, thick] (0,0) rectangle (2,1);",
    "\\fill[blue] (1,1) circle (0.3);",
    "\\filldraw [draw=red] (3,3) circle [radius=1.5cm];",
    "\\node at (2,2) {label};",
    "\\node[above] (a) at (1,1) {f(0,1) é};",
    "\\node at (4,4) {50\\% (7,8)}; % (9,9)",
    "% a comment (3,3) \\node {no}",
    "\\draw (a) -- (b) node[midway] {t};",
    "\\draw[->, dashed] (0,0) -- (1,1) node {\\textbf{x}};",
    "\\draw (1,2,3) -- ({\\x},1) -- (30:2) -- ++(1,0) -- +(0,1);",
    "\\path[fill=green!20] (0,0) -- (0,1) -- (1,0) -- cycle;",
    "\\draw (0,0) -- (1,1) % c\n -- (2,2);",
    "\\foreach \\i in {1,2} { \\draw (\\i,0) circle (0.2); }",
    "\\node {éé} ;",
    "% é日 comment (5,5) \\node {gone}\n  \\draw (6,6) circle (0.5);",
    "\\draw (0,0) -- (1,1); % ünï (7,7)",
    "\\draw[red, % c\n  thick] (0,0) -- (1,1);",
];

fn gen_pic(r: &mut Rng, bug: &str) -> String {
    let mut s = String::from("\\begin{tikzpicture}[scale=1]\n");
    for _ in 0..1 + r.below(5) {
        s.push_str("  ");
        s.push_str(match bug == "A12" && r.chance(30) {
            true => "\\draw[red, % c\n  thick % d\n  ] (0,0) -- (1,1);",
            false => r.pick(STMTS),
        });
        s.push('\n');
    }
    if r.chance(10) {
        s.push_str(r.pick(&["(", ")", "{", "}", "\\node [", ";"]));
    }
    s.push_str("\\end{tikzpicture}");
    s
}

const LABELS: &[&str] = &[
    "", "Q", "a b", "é日", "😀", "x_{1}", "f(0,1)", "{", "}", "a}b", "\\", "50%", "a\\%b",
];

#[test]
fn fuzz_tikz() {
    pictures(4000, "");
}

#[test]
#[ignore = "bug A12: a style's `]` goes into the comment before it"]
fn fuzz_pictures_with_a_last_comment() {
    pictures(1000, "A12");
}

fn pictures(n: usize, bug: &'static str) {
    let mut f = Failures::of(bug);
    let (n, seed) = runs(n);
    let mut r = Rng(0xA5A5_1234_DEAD_BEEF ^ seed.wrapping_mul(0x9E37_79B9));
    for _ in 0..n {
        let src = gen_pic(&mut r, bug);
        let pts = f
            .guard("points", &src, || tikz::points(&src))
            .unwrap_or_default();
        for p in &pts {
            if !on_edges(&src, &p.x_at) || !on_edges(&src, &p.y_at) {
                f.note("points: a number's range is off the text", &src);
            }
        }
        let labels = f
            .guard("labels", &src, || tikz::labels(&src))
            .unwrap_or_default();
        let circles = f
            .guard("circles", &src, || tikz::circles(&src))
            .unwrap_or_default();
        f.guard("rects", &src, || tikz::rects(&src));
        let stmts = f
            .guard("statements", &src, || tikz::statements(&src))
            .unwrap_or_default();
        for st in &stmts {
            if !on_edges(&src, &st.range) || st.head > st.range.end {
                f.note("statements: a range is off the text", &src);
            }
        }
        for i in 0..pts.len() + 1 {
            f.guard("stmt_of", &src, || tikz::stmt_of(&src, i));
            if let Some(out) = f
                .guard("moved", &src, || tikz::moved(&src, i, 1.25, -3.5))
                .flatten()
            {
                let p2 = tikz::points(&out);
                if p2.len() != pts.len() {
                    f.note("moved: the number of points changed", &src);
                } else if (p2[i].x - 1.25).abs() > 1e-9 || (p2[i].y + 3.5).abs() > 1e-9 {
                    f.note("moved: the point is not where it was put", &src);
                }
            }
        }
        for i in 0..labels.len() + 1 {
            for text in LABELS {
                if let Some(out) = f
                    .guard("set_label", &src, || tikz::set_label(&src, i, text))
                    .flatten()
                {
                    // a label of any text keeps the picture's braces
                    if balanced(&src) && balanced(text) && !balanced(&out) {
                        f.note("set_label: braces no longer balance", &src);
                    }
                    if !balanced(text) && balanced(&src) && !balanced(&out) {
                        f.note(
                            "set_label: a label with a lone brace breaks the picture",
                            &src,
                        );
                    }
                    if balanced(text) && tikz::labels(&out).len() != labels.len() {
                        f.note(
                            format!("set_label {text:?}: the number of labels changed"),
                            &src,
                        );
                    }
                    if tikz::points(&out).len() != pts.len() && !text.contains('(') {
                        f.note("set_label: the number of points changed", &src);
                    }
                }
            }
        }
        for i in 0..circles.len() + 1 {
            for rad in [0.25, 1.0, 12.5] {
                if let Some(out) = f
                    .guard("set_radius", &src, || tikz::set_radius(&src, i, rad))
                    .flatten()
                {
                    let c2 = tikz::circles(&out);
                    if c2.len() != circles.len() || (c2[i].r - rad).abs() > 1e-9 {
                        f.note("set_radius: the radius is not what was set", &src);
                    }
                }
            }
        }
        for (k, st) in stmts.iter().enumerate() {
            let before = tikz::look(&src, st);
            let edits = [
                Draw::Stroke(Some("red")),
                Draw::Stroke(None),
                Draw::Fill(Some("blue!20")),
                Draw::Fill(None),
                Draw::Width(Some("thick")),
                Draw::Width(None),
                Draw::Dashed,
                Draw::Arrow,
            ];
            for e in &edits {
                let Some(out) = f
                    .guard("styled", &src, || tikz::styled(&src, st, e))
                    .flatten()
                else {
                    continue;
                };
                if balanced(&src) && !balanced(&out) {
                    f.note(format!("styled {e:?}: braces no longer balance"), &src);
                }
                if !broken(&read(&src)) && broken(&read(&out)) {
                    f.note(
                        format!("styled {e:?}: a brace or bracket is lost to a comment"),
                        &format!("{src}\n=> {out}"),
                    );
                }
                if tikz::points(&out).len() != pts.len() {
                    f.note(format!("styled {e:?}: the number of points changed"), &src);
                }
                let sts = tikz::statements(&out);
                if sts.len() != stmts.len() {
                    f.note(
                        format!("styled {e:?}: the number of statements changed"),
                        &src,
                    );
                    continue;
                }
                let now = tikz::look(&out, &sts[k]);
                let ok = match e {
                    Draw::Stroke(Some(c)) => now.stroke.as_deref() == Some(*c),
                    Draw::Stroke(None) => now.stroke.is_none(),
                    Draw::Fill(Some(c)) => now.fill.as_deref() == Some(*c),
                    Draw::Fill(None) => now.fill.is_none(),
                    Draw::Width(Some(w)) => now.width.as_deref() == Some(*w),
                    Draw::Width(None) => now.width.is_none(),
                    Draw::Dashed => now.dashed != before.dashed,
                    Draw::Arrow => now.arrow != before.arrow,
                };
                if !ok {
                    f.note(
                        format!("styled {e:?}: the look reads back as {now:?} (was {before:?})"),
                        &format!("{src}\n=> {out}"),
                    );
                }
            }
        }
        for shape in [Shape::Line, Shape::Rectangle, Shape::Circle, Shape::Text] {
            if let Some(out) = f
                .guard("added", &src, || tikz::added(&src, shape, 1.0, 2.0))
                .flatten()
                && tikz::statements(&out).len() != stmts.len() + 1
                && !stmts
                    .iter()
                    .any(|s| src[s.range.clone()].contains("\\end{tikzpicture}"))
            {
                f.note(format!("added {shape:?}: not one more statement"), &src);
            }
        }
    }
    f.report();
}

// ---------------------------------------------------------------- the sidebar's fields

const PIECES: &[&str] = &[
    "\\documentclass[11pt]{article}\n",
    "\\documentclass{article}\n",
    "\\usepackage[a4paper,margin=2cm]{geometry}\n",
    "\\usepackage{graphicx,amsmath}\n",
    "\\usepackage{booktabs}\n",
    "\\begin{document}\n",
    "\\section{Intro}\n",
    "\\section*{No number}\n\\label{sec:a}\n",
    "Some text with \\textbf{bold}, 50\\% and é日.\n\n",
    "Emoji 😀 and \\textit{😀😀} in text 𝒳.\n\n",
    "\\begin{figure}[ht]\n\\centering\n\\includegraphics[width=0.5\\linewidth]{pic.png}\n\\caption{A caption}\n\\label{fig:a}\n\\end{figure}\n\n",
    "\\includegraphics[width=3cm,angle=90]{pic.png}\n\n",
    "\\begin{wrapfigure}{r}{0.4\\textwidth}\n\\centering\n\\includegraphics[width=\\linewidth]{pic.png}\n\\caption{Wrapped}\n\\end{wrapfigure}\n\n",
    "\\begin{wrapfigure}[8]{L}{5cm}\n\\adjincludegraphics[width=5cm,trim={{0.1\\width} {0\\height} {0\\width} {0.2\\height}},clip]{pic.png}\n\\end{wrapfigure}\n\n",
    "\\begin{figure}[h]\n\\adjincludegraphics[trim={0.1\\width 0\\height 0\\width 0\\height}, clip]{é.png}\n\\end{figure}\n\n",
    "\\begin{figure}\n\\includegraphics[trim=1cm 0 0 0, clip, width=5cm]{pic.png}\n\\caption{Trimmed}\n\\end{figure}\n\n",
    "\\begin{figure}\n\\includegraphics{pic.png}\n\\end{figure}\n\n",
    "\\begin{table}[h]\n\\caption{T}\n\\begin{tabular}{ll}\nA & B \\\\\n\\end{tabular}\n\\end{table}\n\n",
    "\\begin{equation}\nx^2 % note\n\\end{equation}\n\n",
    "\\begin{align}\na &= b \\\\\nc &= d\n\\end{align}\n\n",
    "\\begin{itemize}\n\\item One\n\\item Two\n\\end{itemize}\n\n",
    "\\begin{enumerate}[label=\\alph*)]\n\\item One\n\\end{enumerate}\n\n",
    "\\end{document}\n",
    "% a comment \\caption{x}\n",
    "% a lone } and {{\n",
    "\\documentclass[11pt, % size\n  a4paper]{article}\n",
    "\\usepackage[a4paper, % paper }\n  margin=2cm]{geometry}\n",
    "\\includegraphics[width=3cm, % half {\n  angle=90]{pic.png}\n\n",
    "\\begin{enumerate}[label=\\alph*), % letters\n  start=2]\n\\item One\n\\end{enumerate}\n\n",
];

/// What only the run of a bug has.
const ALIGNAT: &[&str] = &["\\begin{alignat}{2}\na &= b &\\quad c &= d\n\\end{alignat}\n\n"];
const MORE: &[(&str, &[&str])] = &[
    ("A17", ALIGNAT),
    ("A34", ALIGNAT),
    (
        "A7",
        &[
            "\\begin{figure}\n\\includegraphics{pic.png}\n\\caption{As \\cite{k_1} in \\ref{fig:a_b}}\n\\end{figure}\n\n",
            "\\begin{figure}\n\\includegraphics{pic.png}\n\\caption{At \\(x_1\\)}\n\\end{figure}\n\n",
        ],
    ),
    (
        "A12",
        &[
            "\\documentclass[\n  11pt, % size\n  a4paper % paper\n]{article}\n",
            "\\usepackage[a4paper, % paper\n  margin=2cm % all\n]{geometry}\n",
            "\\includegraphics[width=3cm, % half\n  angle=90 % up\n]{pic.png}\n\n",
            "\\begin{enumerate}[label=\\alph*), % letters\n  start=2 % b\n]\n\\item One\n\\end{enumerate}\n\n",
        ],
    ),
    (
        "A32",
        &[
            "\\begin{enumerate}[label=\\alph*), % as in [3]\n  start=2]\n\\item One\n\\end{enumerate}\n\n",
        ],
    ),
    (
        "A21",
        &["\\begin{enumerate}[label={[\\arabic*]}]\n\\item One\n\\end{enumerate}\n\n"],
    ),
];

const VALUES: &[&str] = &[
    "",
    "0",
    "5",
    "50",
    "100",
    "1.5",
    "-3",
    "true",
    "false",
    "a4paper",
    "letterpaper",
    "2cm",
    "12mm",
    "left",
    "center",
    "x",
    "A new caption",
    "é日",
    "50%",
    "a_b",
    "a & b",
    "}",
    "{",
    "{x}",
    "\\",
    "\\textbf{x}",
    "fig:new",
    "[",
    "]",
    "[x]",
];

#[test]
fn fuzz_element_fields() {
    fields(1500, "");
}

#[test]
#[ignore = "bug A7: keys and formulas in a caption are escaped"]
fn fuzz_captions_with_keys_and_formulas() {
    fields(500, "A7");
}

#[test]
#[ignore = "bug A12: the options' `]` goes into the comment before it"]
fn fuzz_options_with_a_last_comment() {
    fields(500, "A12");
}

#[test]
#[ignore = "bug A17: numbered on or off drops the `{2}`"]
fn fuzz_alignat_keeps_its_columns() {
    fields(500, "A17");
}

#[test]
#[ignore = "bug A34: the label goes between `\\begin{alignat}` and its `{2}`"]
fn fuzz_a_label_on_an_alignat() {
    fields(500, "A34");
}

#[test]
#[ignore = "bug A21: the options are taken to end at the label's `]`"]
fn fuzz_a_list_label_with_a_bracket() {
    fields(500, "A21");
}

#[test]
#[ignore = "bug A32: the options are taken to end at the comment's `]`"]
fn fuzz_options_with_a_bracket_in_a_comment() {
    fields(500, "A32");
}

fn fields(n: usize, bug: &'static str) {
    use super::element;
    let mut f = Failures::of(bug);
    let own = MORE
        .iter()
        .find(|(b, _)| *b == bug)
        .map_or(&[][..], |m| m.1);
    let (n, seed) = runs(n);
    let mut r = Rng(0xFEED_FACE_CAFE_BEEF ^ seed.wrapping_mul(0x9E37_79B9));
    for _ in 0..n {
        let mut src = String::new();
        for _ in 0..3 + r.below(8) {
            let more = !own.is_empty() && r.chance(30);
            src.push_str(r.pick(if more { own } else { PIECES }));
        }
        let edges: Vec<usize> = src
            .char_indices()
            .map(|(i, _)| i)
            .chain([src.len()])
            .collect();
        // a block: from one line start to the next blank line (or the end), now and then none
        let at = *r.pick(&edges);
        let start = src[..at].rfind("\n\n").map_or(0, |i| i + 2);
        // a block ends at the first blank line after its start (a position inside a blank line
        // is no block's: it takes the one before)
        let end = src[start..].find("\n\n").map_or(src.len(), |i| start + i);
        let block = r.chance(70).then_some(start..end.max(start));
        let el = f.guard("element_at", &src, || {
            element::element_at(&src, block.clone(), at)
        });
        let Some(el) = el else { continue };
        if !on_edges(&src, &el.range) {
            f.note("element_at: the range is off the text", &src);
            continue;
        }
        let fields = f
            .guard("fields", &src, || element::fields(&src, &el))
            .unwrap_or_default();
        f.guard("image_width_percent", &src, || {
            element::image_width_percent(&src, &el)
        });
        for fld in &fields {
            // what each kind of field can be given: the sidebar offers a choice, a switch or a number
            // box only what it holds, and any text to a text box
            let longer = format!("{} more", fld.value);
            let values: Vec<String> = match &fld.input {
                element::Input::Text => {
                    let values = VALUES.iter().map(|v| v.to_string());
                    values.chain([longer.clone()]).collect()
                }
                element::Input::Number => ["0", "5", "50", "100", "1.5", "12"]
                    .map(String::from)
                    .to_vec(),
                element::Input::Toggle => ["true", "false"].map(String::from).to_vec(),
                element::Input::Choice(opts) => opts.iter().map(|(v, _)| v.to_string()).collect(),
            };
            for v in values.iter().map(String::as_str) {
                let Some(ch) = f
                    .guard("set", &src, || element::set(&src, &el, fld.key, v))
                    .flatten()
                else {
                    continue;
                };
                if !on_edges(&src, &ch.range) {
                    f.note(format!("set {}: the range is off the text", fld.key), &src);
                    continue;
                }
                for p in &ch.packages {
                    if !crate::engine::packages::is_package_name(p) {
                        f.note(format!("set {}: a bad package name {p:?}", fld.key), &src);
                    }
                }
                let out = format!(
                    "{}{}{}",
                    &src[..ch.range.start],
                    ch.text,
                    &src[ch.range.end..]
                );
                if balanced(&src) && balanced(v) && !balanced(&out) {
                    f.note(
                        format!(
                            "set {} to {v:?}: braces or environments no longer balance",
                            fld.key
                        ),
                        &format!("{src}\n=> {out}"),
                    );
                }
                if balanced(&src) && !balanced(v) && !balanced(&out) {
                    f.note(
                        format!("set {} to {v:?}: a lone brace breaks the document", fld.key),
                        &format!("{src}\n=> {out}"),
                    );
                }
                let bare = |t: &str| {
                    let heads = ["\\begin{alignat}", "\\begin{alignat*}"];
                    let after = heads.iter().flat_map(|h| t.split(h).skip(1));
                    after.filter(|rest| !rest.starts_with('{')).count()
                };
                let labels = |t: &str| t.matches("label={[\\arabic*]}").count();
                for (wrong, what) in [
                    (
                        !broken(&read(&src)) && !broken(&read(v)) && broken(&read(&out)),
                        "a brace or bracket is lost to a comment",
                    ),
                    (
                        v == longer && !fld.value.is_empty() && !out.contains(&fld.value),
                        "a word typed after it changes the rest",
                    ),
                    (bare(&out) > bare(&src), "an alignat loses its columns"),
                    (
                        !["label", "env"].contains(&fld.key) && labels(&out) != labels(&src),
                        "the items are labelled otherwise",
                    ),
                ] {
                    if wrong {
                        f.note(
                            format!("set {}: {what}", fld.key),
                            &format!("{src}\n{v:?} => {out}"),
                        );
                    }
                }
                // what was set reads back, for a value that is plain
                let plain =
                    !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
                if plain && !matches!(fld.input, element::Input::Text) {
                    let mut at2 = at.min(out.len());
                    while !out.is_char_boundary(at2) {
                        at2 -= 1;
                    }
                    let Some((el2, again)) = f.guard("read back", &out, || {
                        let el2 = element::element_at(&out, None, at2);
                        let again = element::fields(&out, &el2);
                        (el2, again)
                    }) else {
                        continue;
                    };
                    if let Some(g) = again.iter().find(|g| g.key == fld.key)
                        && g.value.trim() != v
                        && !(g.value.is_empty() && v == "false")
                        && fld.key != "width"
                        && el2.kind == el.kind
                    {
                        f.note(
                            format!(
                                "set {} ({:?}) to {v:?}: it reads back as {:?}",
                                fld.key, fld.input, g.value
                            ),
                            &format!("{src}\n=> {out}"),
                        );
                    }
                }
            }
        }
    }
    f.report();
}

// ---------------------------------------------------------------- parsers fed anything

const HTML: &[&str] = &[
    "AB",
    " CD ",
    "é日",
    "&amp;",
    "&lt;",
    "&gt;",
    "&nbsp;",
    "&#233;",
    "&#x65e5;",
    "&#99999999;",
    "&#;",
    "&bogus;",
    "&",
    "<b>",
    "</b>",
    "<i>",
    "</i>",
    "<u>",
    "</u>",
    "<p>",
    "</p>",
    "<br>",
    "<br/>",
    "<h1>",
    "</h1>",
    "<h3>",
    "</h3>",
    "<ul>",
    "</ul>",
    "<ol>",
    "</ol>",
    "<li>",
    "</li>",
    "<a href=\"http://x.y/a_b%20c#d\">",
    "<a href='{x}'>",
    "</a>",
    "<code>",
    "</code>",
    "<pre>",
    "</pre>",
    "<sup>",
    "</sup>",
    "<sub>",
    "</sub>",
    "<span style=\"font-weight:bold\">",
    "<span style=\"font-style: italic; text-decoration: underline\">",
    "</span>",
    "<table><tr><td>",
    "</td></tr></table>",
    "<!-- c -->",
    "<!--",
    "<script>x</script>",
    "<style>p{}</style>",
    "<img src=\"a.png\">",
    "<",
    ">",
    "\\",
    "{",
    "}",
    "%",
    "$",
    "#",
    "_",
    "^",
    "~",
    "<div>",
    "</div>",
    "<font color=red>",
    "</font>",
    "<blockquote>",
    "</blockquote>",
    "\n",
    "\r\n",
    "\t",
];

fn soup(r: &mut Rng, pool: &[&str], max: usize) -> String {
    (0..r.below(max)).map(|_| *r.pick(pool)).collect()
}

#[test]
fn fuzz_parsers() {
    parsers(6000, "");
}

#[test]
#[ignore = "bug A18: `\\textbf{}` over paragraphs, and a paragraph of only `\\\\`"]
fn fuzz_pasted_blocks_in_bold() {
    parsers(6000, "A18");
}

fn parsers(n: usize, bug: &'static str) {
    use super::{find as finder, html, insert, math, outline};
    let mut f = Failures::of(bug);
    let (n, seed) = runs(n);
    let mut r = Rng(0xBADC_0FFE_E0DD_F00D ^ seed.wrapping_mul(0x9E37_79B9));
    for _ in 0..n {
        // pasted HTML: no panic, TeX that holds together, and the words that were there
        let h = soup(&mut r, HTML, 40);
        if let Some((tex, pk)) = f.guard("html_to_tex", &h, || html::html_to_tex(&h)) {
            // (what stands in a verbatim block is shown as it is: braces, `%` and `#` are its own)
            let mut tex = tex;
            while let Some(a) = tex.find("\\begin{verbatim}") {
                let b = tex[a..]
                    .find("\\end{verbatim}")
                    .map_or(tex.len(), |e| a + e + "\\end{verbatim}".len());
                tex.replace_range(a..b, "");
            }
            if !balanced(&tex) {
                f.note(
                    "html_to_tex: the TeX does not balance",
                    &format!("{h}\n=> {tex}"),
                );
            }
            if ends_in_argument(&read(&tex)) {
                f.note(
                    "html_to_tex: a paragraph ends in a command's argument",
                    &format!("{h}\n=> {tex}"),
                );
            }
            if read(&tex)
                .split("\n\n")
                .skip(1)
                .any(|p| p.trim_start().starts_with("\\\\"))
            {
                f.note(
                    "html_to_tex: a paragraph starts with a line break",
                    &format!("{h}\n=> {tex}"),
                );
            }
            for p in pk {
                if !crate::engine::packages::is_package_name(p) {
                    f.note(format!("html_to_tex: a bad package name {p:?}"), &h);
                }
            }
            // a `%`, `#`, `&`, `_` or `^` typed in the page never reaches the TeX bare
            let bare = |c: char| {
                let cs: Vec<char> = tex.chars().collect();
                (0..cs.len()).any(|i| cs[i] == c && (i == 0 || cs[i - 1] != '\\'))
            };
            for c in ['%', '#'] {
                if h.contains(c) && !h.contains("<!--") && !h.contains("href") && bare(c) {
                    f.note(
                        format!("html_to_tex: a bare {c:?} in the TeX"),
                        &format!("{h}\n=> {tex}"),
                    );
                }
            }
        }

        // source soups: whatever the readers make of them, nothing panics
        let t = soup(
            &mut r,
            &[
                "\\section{",
                "\\subsection*{",
                "\\paragraph{",
                "}",
                "{",
                "AB ",
                "é日",
                "$",
                "\\[",
                "\\]",
                "$$",
                "\\(",
                "\\)",
                "\\begin{equation}",
                "\\end{equation}",
                "%",
                "\n",
                "% ZZ\nAB ",
                "\\label{a}",
                "\\label{",
                "@article{k,",
                "title = {T},",
                "}",
                "\\\\",
                "\\",
                "\\textbf{",
                "\\item ",
            ],
            40,
        );
        f.guard("outline", &t, || outline::outline(&t));
        f.guard("labels", &t, || insert::labels(&t));
        f.guard("bib_entries", &t, || insert::bib_entries(&t));
        f.guard("new_label", &t, || insert::new_label(&t, "fig", "a b"));
        f.guard("escape", &t, || super::scan::escape(&t));
        f.guard("parse_opts", &t, || super::command::parse_opts(&t));
        f.guard("visible_chars", &t, || {
            (
                super::glyphmap::visible_chars(&t),
                super::glyphmap::plain_text(&t),
                super::glyphmap::has_visible(&t),
            )
        });
        let edges: Vec<usize> = t.char_indices().map(|(i, _)| i).chain([t.len()]).collect();
        let at = *r.pick(&edges);
        if let Some(Some(range)) = f.guard("formula_at", &t, || math::formula_at(&t, at)) {
            if !on_edges(&t, &range) {
                f.note("formula_at: the range is off the text", &t);
            } else {
                f.guard("math::body", &t, || math::body(&t, range));
            }
        }
        f.guard("split_display_math", &t, || {
            super::blocks::split_display_math(&t, 0..t.len())
        });
        f.guard("is_display_math", &t, || super::blocks::is_display_math(&t));
        // find and replace: the matches are on the text, and replacing one keeps the TeX whole
        let q = *r.pick(&["AB", "ab", "é", "日", "x", " ", "}", "\\", "section"]);
        let whole = 0..t.len();
        let blocks = std::slice::from_ref(&whole);
        if let Some(ms) = f.guard("find", &t, || finder::find(&t, blocks, q, r.chance(50))) {
            for m in ms.iter().take(3) {
                if !on_edges(&t, m) {
                    f.note("find: a match is off the text", &t);
                    continue;
                }
                if let Some((range, text)) =
                    f.guard("replace", &t, || finder::replace(&t, m.clone(), "Z"))
                {
                    if !on_edges(&t, &range) {
                        f.note("replace: the range is off the text", &t);
                        continue;
                    }
                    let out = format!("{}{}{}", &t[..range.start], text, &t[range.end..]);
                    if balanced(&t) && !balanced(&out) || !broken(&read(&t)) && broken(&read(&out))
                    {
                        f.note(
                            "replace: the TeX no longer balances",
                            &format!("{t}\n=> {out}"),
                        );
                    }
                    // (a `%` in a key is no comment to the finder)
                    let before = &t[..m.start];
                    let key = before
                        .find("\\label{")
                        .is_some_and(|l| before[l..].contains('%'));
                    if !key && !around_stays(&t, m, &out, words) {
                        f.note(
                            "replace: text goes into or out of a comment",
                            &format!("{t}\n=> {out}"),
                        );
                    }
                }
            }
        }
    }
    f.report();
}

/// The change-marks, styles, title page and spelling readers on soups of the awkward bits: no
/// panic, and what must hold afterwards.
#[test]
fn fuzz_review_styles_layout() {
    review_styles_layout(6000, "");
}

#[test]
#[ignore = "bug A31: a brace in a comment is taken for the end of a change mark"]
fn fuzz_marks_with_a_lone_brace_in_a_comment() {
    review_styles_layout(6000, "A31");
}

fn review_styles_layout(n: usize, bug: &'static str) {
    use super::{pagelayout, review, spell, styles};
    let mut f = Failures::of(bug);
    let (n, seed) = runs(n);
    let mut r = Rng(0x5EED_CAFE_0001 ^ seed.wrapping_mul(0x9E37_79B9));
    let pool = [
        "\\begin{document}\n",
        "\\added{",
        "\\deleted{",
        "\\replaced{",
        "\\replaced[id=3]{",
        "\\added",
        "\\addedx{",
        "\\\\",
        "\\%",
        "%",
        "}",
        "{",
        "}{",
        " ",
        "\n",
        "word ",
        "é日 ",
        "\\title{",
        "\\author{",
        "\\authorrunning{",
        "\\date{}",
        "\\newcommand{\\key}[1]{\\textbf{#1}}\n",
        "\\renewcommand\\em[1]{",
        "#1",
        "\\textbf{",
        "$x$ ",
        "\\ref{a} ",
        "don't ",
        "NASA ",
        "r2d2 ",
    ];
    let sound = |t: &str| match bug {
        "" => balanced(t),
        _ => !broken(&read(t)),
    };
    for _ in 0..n {
        let mut t = soup(&mut r, &pool, 40);
        if bug == "A31" {
            t = t.replace('%', "% }\n");
        }
        if r.chance(80) && !t.contains("\\begin{document}") {
            t.insert_str(0, "\\documentclass{article}\n\\begin{document}\n");
        }
        let whole = sound(&t);
        for accept in [true, false] {
            if let Some(out) = f.guard("review::resolve", &t, || review::resolve(&t, accept)) {
                if let Some(out) = out {
                    if whole && !sound(&out) {
                        f.note(
                            "resolve: the TeX no longer balances",
                            &format!("{t}\n=> {out}"),
                        );
                    }
                    if review::resolve(&out, accept).is_some() && whole {
                        f.note(
                            "resolve: marks are left after resolving",
                            &format!("{t}\n=> {out}"),
                        );
                    }
                } else if whole && review::count(&t) > 0 {
                    f.note("resolve: None though count says marks", &t);
                }
            }
        }
        f.guard("review::count", &t, || review::count(&t));

        f.guard("styles::styles", &t, || styles::styles(&t));
        let name = *r.pick(&["keyterm", "ab", "key2", "", "emph", "Big"]);
        let looks = [*r.pick(&["bold", "italic", "nonsense"])];
        f.guard("styles::name_problem", &t, || {
            styles::name_problem(&t, name, |n| n == "emph")
        });
        if let Some(Some(c)) = f.guard("styles::define", &t, || styles::define(&t, name, &looks)) {
            if !on_edges(&t, &c.range) {
                f.note("define: the range is off the text", &t);
            } else {
                let out = format!("{}{}{}", &t[..c.range.start], c.text, &t[c.range.end..]);
                if whole && !sound(&out) {
                    f.note("define: the TeX no longer balances", &t);
                }
                if !styles::styles(&out).iter().any(|(n, _)| n == name)
                    && t.contains("\\begin{document}")
                {
                    f.note(
                        "define: the style is not listed after",
                        &format!("{t}\n=> {out}"),
                    );
                }
            }
        }

        for key in ["title", "author", "date"] {
            f.guard("pagelayout::meta", &t, || pagelayout::meta(&t, key));
            let v = *r.pick(&["Ann Lee", "none", "", "A } B", "x\ny", "é {日}", " pad "]);
            if let Some(Some(c)) = f.guard("pagelayout::set_meta", &t, || {
                pagelayout::set_meta(&t, key, v)
            }) {
                if !on_edges(&t, &c.range) {
                    f.note("set_meta: the range is off the text", &t);
                    continue;
                }
                let out = format!("{}{}{}", &t[..c.range.start], c.text, &t[c.range.end..]);
                if whole && !sound(&out) {
                    f.note(
                        "set_meta: the TeX no longer balances",
                        &format!("{t}\n=> {out}"),
                    );
                }
                let want = v.trim();
                let got = pagelayout::meta(&out, key);
                let want = if key == "date" && want == "none" {
                    "none"
                } else {
                    want
                };
                // (a field cleared shows the one before, when there were two)
                let several = want.is_empty() && t.matches(&format!("\\{key}")).count() > 1;
                if whole && super::preamble::begin_document(&t).is_some() && got != want && !several
                {
                    f.note(
                        format!("set_meta: {key} reads back {got:?}, not {want:?}"),
                        &format!("{t}\n=> {out}"),
                    );
                }
            }
        }

        // the words: on character edges, inside the blocks
        let whole = 0..t.len();
        if let Some(ws) = f.guard("spell::words", &t, || {
            spell::words(&t, std::slice::from_ref(&whole))
        }) {
            for (w, r) in ws {
                if !on_edges(&t, &r) || t[r].chars().filter(|c| c.is_alphabetic()).count() == 0 {
                    f.note(format!("words: {w:?} is not where the source has it"), &t);
                }
            }
        }
    }
    f.report();
}

// ------------------------------------------------- papers in one environment, and their pages

/// What a paper prints: a paragraph of the text, one that goes on after it on its line (a run-in
/// heading), a formula, a footnote, a float at the top of a page.
#[derive(Clone, Copy, PartialEq)]
enum Prints {
    Text,
    RunIn,
    Shown,
    Note,
    Float,
}

/// A paper as it is written: its source, the spans rtex tells, and what each prints.
#[derive(Default)]
struct Paper {
    src: String,
    spans: Vec<Span>,
    printed: Vec<(u64, Prints, String)>,
    words: usize,
    /// With TeX that is broken off, and lines in no order.
    odd: bool,
}

const BROKEN: &[&str] = &[
    "\\begin{spacing}",
    "\\begin{CJK*}{UTF8",
    "\\begin{table}",
    "\\begin{",
    "\\end{spacing}",
    "\\end{",
    "\\footnote{",
    "\\footnote{}",
    "\\section",
    "\\subsubsection{}",
    "\\verb|x",
    "\\begin{verbatim}",
    "\\[",
    "\\]",
    "$$",
    "[",
    "]",
    "{",
    "\\",
];

impl Paper {
    /// Words found nowhere else in the paper, or short ones that are everywhere.
    fn words(&mut self, r: &mut Rng, most: usize) -> String {
        let word = |r: &mut Rng, n: &mut usize| {
            if r.chance(30) {
                return r.pick(&["the", "of", "5", "日本"]).to_string();
            }
            *n += 1;
            let letters =
                (0..5).map(|k| (b'a' + (*n * 7_654_321 / 26usize.pow(k) % 26) as u8) as char);
            letters.collect::<String>() + r.pick(&["zq", "éq", "z."])
        };
        let all: Vec<_> = (0..1 + r.below(most))
            .map(|_| word(r, &mut self.words))
            .collect();
        all.join(" ")
    }

    fn text(&mut self, id: u64, r: &mut Rng, how: Prints) {
        let (mut line, mut notes) = (String::new(), vec![]);
        for _ in 0..1 + r.below(4) {
            let w = self.words(r, 14);
            let (open, close) = *r.pick(&[
                ("", ""),
                ("\\textbf{", "}"),
                ("{\\small ", "}"),
                ("\\verb|", "{|"),
            ]);
            self.src.push_str(&format!("{open}{w}{close}"));
            line.push_str(&w);
            line.push_str(if close == "{|" { "{ " } else { " " });
            if r.chance(12) {
                let note = self.words(r, 30);
                self.src.push_str(&format!("\\footnote{{{note}}}"));
                notes.push(note);
            }
            self.src.push_str(r.pick(&[" ", "\n", " % why {\n"]));
        }
        self.printed.push((id, how, line));
        let notes = notes.into_iter().map(|n| (id, Prints::Note, n));
        self.printed.extend(notes);
    }

    fn formula(&mut self, id: u64, r: &mut Rng) {
        let env = r.pick(&[
            "\\[ a = b \\]\n",
            "\\begin{align*}\na &= b\n\\end{align*}\n",
        ]);
        self.src.push_str(env);
        self.printed.push((id, Prints::Shown, "a = b".into()));
    }

    fn piece(&mut self, id: u64, r: &mut Rng, depth: usize) {
        match r.below(if depth > 0 { 13 } else { 11 }) {
            0 | 1 => {
                let title = self.words(r, 5);
                self.src
                    .push_str(&format!("\\section{{{title}}}\\label{{s}}\n"));
                self.printed.push((id, Prints::Text, format!("1 {title}")));
            }
            2 => {
                let title = self.words(r, 5);
                self.src.push_str(&format!("\\subsubsection{{{title}}}\n"));
                self.printed
                    .push((id, Prints::RunIn, format!("a) {title}: ")));
            }
            3 => {
                self.formula(id, r);
                self.text(id, r, Prints::Text);
            }
            4 => {
                self.text(id, r, Prints::Text);
                self.formula(id, r);
                self.text(id, r, Prints::Text);
            }
            5 => {
                self.src.push_str("\\begin{itemize}\n");
                for _ in 0..1 + r.below(3) {
                    self.src.push_str("\\item ");
                    self.text(id, r, Prints::Text);
                }
                self.src.push_str("\n\\end{itemize}");
            }
            6 => {
                self.words += 1;
                let w = format!("{} {1}xq {1}yq {1}zq", self.words(r, 6), self.words);
                let env = *r.pick(&["table", "verbatim", "center"]);
                self.src
                    .push_str(&format!("\\begin{{{env}}}\n{w}\n\\end{{{env}}}"));
                let how = if env == "table" {
                    Prints::Float
                } else {
                    Prints::Text
                };
                self.printed.push((id, how, w));
            }
            7 if self.odd => self.src.push_str(r.pick(BROKEN)),
            7 => self.src.push_str(r.pick(&[
                "\\newpage",
                "% nothing {\n",
                "{\\small",
                "}",
                "\\end{x}",
            ])),
            8..=10 => self.text(id, r, Prints::Text),
            _ => self.wrapper(id, r, depth - 1),
        }
        self.src.push_str(r.pick(&["\n\n", "\n\n", "\n", ""]));
    }

    fn wrapper(&mut self, id: u64, r: &mut Rng, depth: usize) {
        let (open, name) = *r.pick(&[
            ("\\begin{spacing}{1.5}", "spacing"),
            ("\\begin{multicols}{2}", "multicols"),
            ("\\begin{multicols}{2}[\\section{Notes}]", "multicols"),
            ("\\begin{CJK*}{UTF8}{gbsn}", "CJK*"),
            ("\\begin{mine}[a]", "mine"),
        ]);
        self.src
            .push_str(&format!("{open}{}", r.pick(&["\n", "\n\n", ""])));
        for _ in 0..r.below(9) {
            self.piece(id, r, depth);
        }
        // (a run-in heading at the end of the environment is alone on its line)
        if let Some(last) = self.printed.last_mut().filter(|l| l.1 == Prints::RunIn) {
            last.1 = Prints::Text;
        }
        self.src.push_str(&format!("\\end{{{name}}}\n"));
    }

    fn new(r: &mut Rng, odd: bool) -> Self {
        let mut p = Paper {
            odd,
            ..Default::default()
        };
        for id in 1..2 + r.below(5) as u64 {
            let start = p.src.len();
            let kind = match r.chance(50) {
                true => {
                    p.wrapper(id, r, 2);
                    "Env"
                }
                false => {
                    p.piece(id, r, 0);
                    "Body"
                }
            };
            let end = p.src.len();
            p.spans.push(Span {
                id,
                range: ByteRange { start, end },
                kind: kind.into(),
            });
            p.src.push('\n');
        }
        p
    }

    /// It typeset; at times with a paragraph typeset again since.
    fn typeset(&self, r: &mut Rng) -> Preview {
        let odd = self.odd;
        const PT: f64 = 65536.0;
        // the lines, each with its unit and paragraph
        let mut lines: Vec<(u64, usize, Prints, String)> = vec![];
        let mut join = false;
        for (par, (id, how, text)) in self.printed.iter().enumerate() {
            // (a note is known, as a float, by three words: here it has them on one line)
            let most = match how {
                Prints::Note | Prints::Float => 99,
                _ => 3 + r.below(7),
            };
            for words in text.split_whitespace().collect::<Vec<_>>().chunks(most) {
                let on = std::mem::take(&mut join);
                match lines
                    .last_mut()
                    .filter(|l| on && l.0 == *id && *how == Prints::Text)
                {
                    Some(l) => l.3 = format!("{} {}", l.3, words.join(" ")),
                    None => lines.push((*id, par + 1, *how, words.join(" "))),
                }
            }
            join = *how == Prints::RunIn;
        }
        if odd && !lines.is_empty() {
            for _ in 0..r.below(6) {
                let (a, b) = (r.below(lines.len()), r.below(lines.len()));
                lines.swap(a, b);
            }
        }
        let per_page = 3 + r.below(20);
        // a wrapper's lines are told as its own, or as nobody's; a page of its columns as one line
        let (placed, columns) = (r.chance(60), r.chance(30));
        let mut fragments: BTreeMap<u64, Vec<Fragment>> = BTreeMap::new();
        let mut pages = vec![];
        for (n, on_page) in lines.chunks(per_page).enumerate() {
            let page = n as u32 + 1;
            let (notes, text): (Vec<_>, Vec<_>) = on_page.iter().partition(|l| l.2 == Prints::Note);
            let (mut text, after): (Vec<_>, Vec<_>) =
                text.into_iter().partition(|l| l.2 == Prints::Float);
            text.extend(after);
            let mut json: Vec<serde_json::Value> = vec![];
            let rows = if columns {
                on_page.len().div_ceil(2)
            } else {
                on_page.len()
            };
            // (`multicols` sets the notes under its columns)
            let in_columns = text.len();
            for (k, (id, par, how, words)) in text.into_iter().chain(notes).enumerate() {
                let x = (72.0 + 250.0 * (k / rows) as f64) * PT;
                let y = (90.0 + 14.0 * (k % rows) as f64) * PT;
                let glyph = |(i, c): (usize, char)| {
                    let at = x + 5.0 * i as f64 * PT;
                    serde_json::json!(["g", 1, c as u32, 1, at, y, 5.0 * PT, 0])
                };
                let glyphs = words.chars().enumerate().filter(|(_, c)| *c != ' ');
                let mut line = serde_json::json!({"unit": id, "par": par, "x": x, "y": y,
                    "w": 400.0 * PT, "h": 7.0 * PT, "d": 2.0 * PT,
                    "gsign": i64::from(*how != Prints::Shown),
                    "items": glyphs.map(glyph).collect::<Vec<_>>()});
                if r.chance(10) {
                    let rule = serde_json::json!(["r", x, y, 9.0 * PT, PT]);
                    line["items"].as_array_mut().unwrap().insert(0, rule);
                }
                if odd && r.chance(20) {
                    let what = *r.pick(&["unit", "par", "items"]);
                    line[what] =
                        serde_json::json!(if what == "items" { Some([0; 0]) } else { None });
                }
                let wrapped = self.spans[*id as usize - 1].kind == "Env";
                if !wrapped && *how == Prints::Note {
                    // (rtex tells a note as nobody's, but for one in such an environment)
                    line["unit"] = serde_json::Value::Null;
                } else if placed || !wrapped {
                    let all = fragments.entry(*id).or_default();
                    if all.last().is_none_or(|f| f.page != page) {
                        all.push(Fragment {
                            page,
                            first_line: 1,
                            x,
                            xs: vec![],
                            baselines: vec![],
                        });
                    }
                    let last = all.last_mut().unwrap();
                    last.baselines.push(y);
                    last.xs.push(x);
                }
                json.push(line);
            }
            let one = json.iter().all(|l| l["unit"] == json[0]["unit"]);
            if columns && one && in_columns > 4 {
                let of = |l: &serde_json::Value| l["items"].as_array().unwrap().clone();
                let items: Vec<_> = json.drain(1..in_columns).flat_map(|l| of(&l)).collect();
                json.insert(
                    1,
                    serde_json::json!({"unit": json[0]["unit"], "par": 0, "gsign": 1,
                    "x": 72.0 * PT, "y": 600.0 * PT, "w": 400.0 * PT, "h": 550.0 * PT,
                    "d": 2.0 * PT, "items": items}),
                );
            }
            let dl = serde_json::json!({"fonts": {"1": {"id": 1, "size": 10.0 * PT}},
                "lines": json});
            pages
                .push(serde_json::from_value(serde_json::json!({"page": page, "dl": dl})).unwrap());
        }
        let total = pages.len() as u32;
        let placements = fragments.into_iter();
        let placements = placements.map(|(par_id, fragments)| Placement { par_id, fragments });
        let placements: Vec<Placement> = placements.collect();
        let again = placements
            .iter()
            .find(|p| r.chance(20) && !p.fragments.is_empty());
        let again = again.cloned().filter(|_| odd);
        let mut preview = Preview::default();
        preview.apply_layout(pages, total, placements, None);
        if let Some(p) = again {
            let dl = preview.pages[&p.fragments[0].page].as_ref().clone();
            preview.apply_paragraph(p.par_id, dl, p.fragments, 1);
        }
        preview
    }
}

/// Papers in one environment or several, laid out in all sorts of ways: finding their blocks never
/// fails, no block or caret is off the text, each word printed is that word of the source, and
/// after an edit the blocks are those found again.
#[test]
fn fuzz_wrapped_papers() {
    wrapped_papers(60, "");
}

#[test]
#[ignore = "bug A5: the line goes into the comment above it"]
fn fuzz_deleting_at_the_start_of_a_line_after_a_comment() {
    wrapped_papers(60, "A5");
}

fn wrapped_papers(n: usize, bug: &'static str) {
    use super::caret::sane_deletion;
    use super::{Block, blocks, shift_blocks};
    let mut f = Failures::of(bug);
    let (n, seed) = runs(n);
    let mut r = Rng(0x0DDB_A11A_D0BE_5EED ^ seed.wrapping_mul(0x9E37_79B9));
    let ranges = |bs: &[Block]| bs.iter().map(|b| b.range.clone()).collect::<Vec<_>>();
    let (mut seen, mut known, mut wrong) = (0, 0, 0);
    for case in 0..n {
        let odd = case % 3 == 0;
        let paper = Paper::new(&mut r, odd);
        let src = &paper.src;
        let preview = paper.typeset(&mut r);
        let Some(all) = f.guard("blocks", src, || blocks(&paper.spans, src, &preview)) else {
            continue;
        };
        if !all.iter().all(|b| on_edges(src, &b.range))
            || all.windows(2).any(|w| w[0].range.end > w[1].range.start)
        {
            f.note("a block is off the text or in another", src);
            continue;
        }
        for b in &all {
            let pages: std::collections::BTreeSet<u32> = b.rows.iter().map(|r| r.page).collect();
            for p in pages {
                let rows: Vec<_> = b.rows.iter().filter(|r| r.page == p).collect();
                let rows: Vec<_> = rows.iter().map(|r| &r.row).collect();
                let map = f.guard("char_map", src, || {
                    let printed = super::glyphmap::glyph_text_of(&rows);
                    super::caret::char_map(&printed, &src[b.range.clone()], b.range.start)
                });
                let Some(map) = map else { continue };
                let off = |o: &usize| !on_edges(src, &(b.range.start..*o)) || *o > b.range.end;
                if map.stops.iter().any(|s| off(&s.off)) {
                    f.note("a caret stop is off its block", src);
                }
                // Backspace and Delete at each caret place take what is beside it and no more
                for (i, stop) in map.stops.iter().enumerate().filter(|_| !odd) {
                    for back in [true, false] {
                        let gone = f.guard("deletion", src, || map.deletion(i, back, src));
                        let Some(gone) = gone.flatten() else { continue };
                        if !on_edges(src, &gone) {
                            f.note("deletion: the range is off the text", src);
                            continue;
                        }
                        if !sane_deletion(src, &gone, stop.off, back) {
                            continue;
                        }
                        // (the lines around it: a comment goes no further)
                        let from = src[..gone.start].rfind('\n').map_or(0, |i| i + 1);
                        let to = src[gone.end..]
                            .find('\n')
                            .map_or(src.len(), |i| gone.end + i);
                        let (near, at) = (&src[from..to], gone.start - from..gone.end - from);
                        let mut out = near.to_string();
                        out.replace_range(at.clone(), "");
                        if !around_stays(near, &at, &out, letters) {
                            let what = match swallows(near, &out) {
                                true => "a line goes into a comment",
                                false => "more goes than was beside the caret",
                            };
                            f.note(format!("deletion: {what}"), &format!("{near}\n=> {out}"));
                        }
                    }
                }
                // (a word that is in the paper once)
                for w in map.chars.split(|c| c.ch == ' ').filter(|w| w.len() >= 7) {
                    let word: String = w.iter().map(|c| c.ch).collect();
                    let at: Vec<_> = src.match_indices(&word).map(|m| m.0).collect();
                    let (1, Some(is)) = (at.len(), w[3].src.as_ref()) else {
                        seen += usize::from(at.len() == 1);
                        continue;
                    };
                    (seen, known) = (seen + 1, known + 1);
                    let third = word.char_indices().nth(3).unwrap().0;
                    // (an unknown environment without a section is one block, floats and all)
                    let whole = src[b.range.clone()].starts_with("\\begin{mine}");
                    if !odd && !whole && is.start != at[0] + third {
                        wrong += 1;
                    }
                }
            }
        }
        let none = Preview::default();
        let bare = blocks(&paper.spans, src, &none);
        let places: Vec<usize> = (0..=src.len())
            .filter(|&i| src.is_char_boundary(i))
            .collect();
        for _ in 0..12 {
            let k = r.below(places.len());
            let to = (k + r.below(3) * r.below(9)).min(places.len() - 1);
            let edit = places[k]..places[to];
            let text = *r.pick(&[
                "",
                "x",
                " ",
                "\n\n",
                "}",
                "\\",
                "%",
                "\\[",
                "\\end{spacing}",
                "é",
            ]);
            let mut now = src.clone();
            now.replace_range(edit.clone(), text);
            let near = &src[places[k.saturating_sub(40)]..places[(to + 40).min(places.len() - 1)]];
            let what = format!("{edit:?} {text:?} near {near:?} in {src}");
            // (the spans that rtex told before the edit are what there is until it answers)
            f.guard("blocks of old spans", &what, || {
                blocks(&paper.spans, &now, &preview)
            });
            // (with the lines of the pages, which are of the text before the edit, a paragraph can
            // be told from its formula one time and not the other)
            let laid_out = r.chance(50);
            let mut shifted = if laid_out { all.clone() } else { bare.clone() };
            let done = f.guard("shift_blocks", &what, || {
                shift_blocks(&mut shifted, &paper.spans, src, edit.clone(), text)
            });
            let inside = |s: &Span| s.range.start < edit.start && edit.end < s.range.end;
            if odd || done != Some(true) || !paper.spans.iter().any(inside) {
                continue;
            }
            let mut spans = paper.spans.clone();
            for s in &mut spans {
                for at in [&mut s.range.start, &mut s.range.end] {
                    if *at > edit.start {
                        *at = *at - edit.len() + text.len();
                    }
                }
            }
            let preview = if laid_out { &preview } else { &none };
            let again = f.guard("blocks", &what, || blocks(&spans, &now, preview));
            let again = again.map(|b| ranges(&b)).unwrap_or_default();
            if again != ranges(&shifted) && !(laid_out && again.len() != shifted.len()) {
                let what = format!("{:?} for {again:?} after {what}", ranges(&shifted));
                f.note("an edit leaves other blocks than are found again", &what);
            }
        }
    }
    f.report();
    // (a line known only by its place among others can go to the piece beside its own)
    assert!(wrong * 1000 < known, "{wrong} words of {known} are others");
    assert!(known * 10 > seen * 6, "{known} words of {seen} are known");
}
