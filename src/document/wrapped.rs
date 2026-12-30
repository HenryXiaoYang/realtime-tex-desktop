// A paper whose body sits in one environment (`\begin{spacing}{1.5}`, `multicols`, `CJK*`): rtex
// tells it as one span, so the paragraphs, headings and floats in it are found here, and each is
// given the lines it prints.
use super::glyphmap;
use super::scan::{self, Tok, group_close, opts_close, tokens, verbatim_regions};
use super::{PlacedRow, Preview, trim};
use crate::engine::{ByteRange, Span};
use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// The kind of a span that is only a `\begin` or `\end` of such an environment: no block, like the
/// document's own.
pub(super) const EDGE: &str = "Edge";

/// Environments that set what is in them otherwise and are nothing themselves (starred too).
/// Others are when a section begins in them.
const WRAPPERS: &[&str] = &[
    "spacing",
    "singlespace",
    "onehalfspace",
    "doublespace",
    "multicols",
    "CJK",
    "sloppypar",
    "landscape",
    "adjustwidth",
    "linenumbers",
    "otherlanguage",
];

/// Environments that a paragraph ends with, as rtex has them (and theorems, which it reads in the
/// preamble).
const ENDS_PARAGRAPH: &[&str] = &[
    "itemize",
    "enumerate",
    "description",
    "quote",
    "quotation",
    "verse",
    "center",
    "flushleft",
    "flushright",
    "abstract",
    "figure",
    "table",
    "tabbing",
    "proof",
    "thebibliography",
    "tikzpicture",
    "circuitikz",
    "pgfpicture",
    "theorem",
    "lemma",
    "definition",
    "corollary",
    "proposition",
    "remark",
    "example",
];

const HEADINGS: &[&str] = &[
    "part",
    "chapter",
    "section",
    "subsection",
    "subsubsection",
    "tableofcontents",
];

pub(super) fn is_wrapper(env: &str) -> bool {
    WRAPPERS.contains(&env.trim_end_matches('*'))
}

/// Begins a part of a paper, which only an environment around its text has in it.
const SECTIONS: &[&str] = &["\\section", "\\chapter", "\\subsection"];

/// `spans` with each that wraps other text cut into what is in it, if there is one: then the lines
/// that are its (`rows`) and nobody's (`free`) are given to what prints them.
pub(super) fn unwrap(
    spans: &mut Vec<Cow<Span>>,
    src: &str,
    rows: &mut Vec<Vec<PlacedRow>>,
    free: &mut Vec<PlacedRow>,
    preview: &Preview,
) {
    let cut: Vec<_> = spans.iter().map(|sp| pieces(sp, src)).collect();
    if cut.iter().all(Option::is_none) {
        return;
    }
    // each line with where it comes in the pages, and the span it is of where rtex tells it
    let mut lines = vec![];
    let mut whole = vec![];
    let mut last = (0, 0);
    let place = |r: &PlacedRow| {
        let page = preview.pages.get(&r.page);
        let typeset = page.is_some_and(|dl| Arc::ptr_eq(dl, &r.row.dl));
        typeset.then_some((r.page, r.row.line))
    };
    for ((sp, cut), rows) in spans.drain(..).zip(cut).zip(rows.drain(..)) {
        let known = cut.is_none().then_some(sp.id);
        for r in rows {
            // (a live paragraph's follow those before it)
            last = place(&r).unwrap_or(last);
            lines.push((last, known, r));
        }
        match cut {
            Some(pieces) => whole.extend(pieces.into_iter().map(Cow::Owned)),
            None => whole.push(sp),
        }
    }
    let nobodys = free.drain(..);
    lines.extend(nobodys.filter_map(|r| Some((place(&r)?, None, r))));
    lines.sort_by_key(|l| l.0);
    // the lines of a paragraph go together
    let groups: Vec<&[Placed]> = lines.chunk_by(same_paragraph).collect();
    let printed: Vec<Vec<char>> = groups
        .iter()
        .map(|g| glyphmap::glyph_chars(&g.iter().map(|l| &l.2.row).collect::<Vec<_>>()))
        .collect();
    let at = loop {
        match share_out(&whole, src, &groups, &printed) {
            Ok(at) => break at,
            Err(joined) => {
                for (k, to) in joined.into_iter().enumerate().rev() {
                    if to < k {
                        let end = whole.remove(k).range.end;
                        whole[k - 1].to_mut().range.end = end;
                    }
                }
            }
        }
    };
    *rows = whole.iter().map(|_| vec![]).collect();
    for (g, at) in groups.iter().zip(at) {
        if let Some(k) = at {
            rows[k].extend(g.iter().map(|l| l.2.clone()));
        }
    }
    *spans = whole;
}

/// The paragraphs, headings and environments of `span`, as rtex would tell them were they not in
/// another environment. None when they are not.
fn pieces(span: &Span, src: &str) -> Option<Vec<Span>> {
    if span.kind != "Env" {
        return None;
    }
    let base = span.range.start;
    let text = &src[base..span.range.end];
    // (most are a list or a table, and this is asked at each change)
    let named = |(at, open): (usize, &str)| {
        let name = &text[at + open.len()..];
        WRAPPERS.iter().any(|w| name.starts_with(w))
    };
    if !SECTIONS.iter().any(|s| text.contains(s)) && !text.match_indices("\\begin{").any(named) {
        return None;
    }
    let cut = cut(text);
    // (around one paragraph or table alone it is edited with it)
    let edges = cut.iter().filter(|p| p.1 == EDGE).count();
    let piece = |(at, kind): (Range<usize>, &str)| Span {
        id: span.id,
        range: ByteRange {
            start: base + at.start,
            end: base + at.end,
        },
        kind: kind.into(),
    };
    (edges > 0 && cut.len() > edges + 1).then(|| cut.into_iter().map(piece).collect())
}

/// Whether `text` is one piece, or a part of one beside a formula, with no `\begin` or `\end` that
/// pairs with one outside it.
pub(super) fn one_piece(text: &str) -> bool {
    let ends = tokens(text).iter().filter(|t| t.2 != Tok::Item).count();
    ends == 2 * environments(text, &[]).len() && cut(text).len() == 1
}

/// The pieces of `text`, and what each is.
fn cut(text: &str) -> Vec<(Range<usize>, &'static str)> {
    let verbatim = verbatim_regions(text);
    let envs = environments(text, &verbatim);
    let verbatim: HashMap<_, _> = verbatim.into_iter().map(|v| (v.start, v.end)).collect();
    let wraps = |e: &Env| {
        let name = e.name.trim_end_matches('*');
        is_wrapper(name)
            || !ENDS_PARAGRAPH.contains(&name) && has_section(&text[e.open.end..e.close.start])
    };
    let mut cut = Cut {
        text,
        out: vec![],
        start: None,
        kind: "Body",
    };
    let s = text.as_bytes();
    // where the environments around `i` close, the last to open last
    let mut around: Vec<Range<usize>> = vec![];
    let (mut i, mut depth) = (0, 0);
    // the paragraph ends with the line
    let mut ends = false;
    while i < s.len() {
        if let Some(end) = verbatim.get(&i) {
            cut.begin(i);
            if text[i..].starts_with("\\begin") {
                cut.kind = "Env";
                ends = true;
            }
            i = *end;
            continue;
        }
        if around.last().is_some_and(|close| close.start == i) {
            let close = around.remove(around.len() - 1);
            cut.edge(close.clone());
            (i, depth, ends) = (close.end, 0, false);
            continue;
        }
        if s[i] != b'\n' && !s[i].is_ascii_whitespace() {
            cut.begin(i);
        }
        match s[i] {
            b'%' => i += text[i..].find('\n').unwrap_or(text.len() - i),
            b'\n' => {
                let next = &text[i + 1..];
                let line = &next[..next.find('\n').unwrap_or(next.len())];
                if ends || line.trim().is_empty() {
                    cut.end(i);
                    (ends, depth) = (false, 0);
                }
                i += 1;
            }
            b'{' => (i, depth) = (i + 1, depth + 1),
            b'}' => (i, depth) = (i + 1, 0.max(depth - 1)),
            b'\\' => {
                let len = s[i + 1..].iter().take_while(|c| c.is_ascii_alphabetic());
                let name = &text[i + 1..i + 1 + len.count()];
                if let Some(env) = envs.get(&i) {
                    if depth == 0 && wraps(env) {
                        cut.edge(env.open.clone());
                        around.push(env.close.clone());
                        (i, ends) = (env.open.end, false);
                    } else {
                        if cut.kind == "Body" {
                            cut.kind = "Env";
                        }
                        ends |= ENDS_PARAGRAPH.contains(&env.name.trim_end_matches('*'));
                        i = env.close.end;
                    }
                } else if depth == 0 && HEADINGS.contains(&name) {
                    cut.end(i);
                    cut.begin(i);
                    cut.kind = "Heading";
                    ends = true;
                    i = after_arguments(text, i + 1 + name.len());
                } else {
                    // (a control symbol: `\%`, `\{`; the end of a line still ends it)
                    let symbol = text[i + 1..].chars().next().filter(|c| *c != '\n');
                    let symbol = symbol.map_or(0, char::len_utf8);
                    i += 1 + if name.is_empty() { symbol } else { name.len() };
                }
            }
            _ => i += 1,
        }
    }
    cut.end(text.len());
    cut.out
}

/// The pieces so far, and the one being read.
struct Cut<'a> {
    text: &'a str,
    out: Vec<(Range<usize>, &'static str)>,
    start: Option<usize>,
    kind: &'static str,
}

impl Cut<'_> {
    fn begin(&mut self, at: usize) {
        if self.start.is_none() {
            (self.start, self.kind) = (Some(at), "Body");
        }
    }

    fn end(&mut self, at: usize) {
        if let Some(start) = self.start.take() {
            self.push(start..at, self.kind);
        }
    }

    fn edge(&mut self, at: Range<usize>) {
        self.end(at.start);
        // (`\begin{multicols}{2}[\section{Notes}]` prints that)
        let open = &self.text[at.clone()];
        let prints = open.starts_with("\\begin{multicols") && open.contains('[');
        self.push(at, if prints { "Env" } else { EDGE });
    }

    fn push(&mut self, at: Range<usize>, kind: &'static str) {
        let at = trim(self.text, at);
        if !at.is_empty() {
            self.out.push((at, kind));
        }
    }
}

struct Env<'a> {
    name: &'a str,
    /// Its `\begin` with the arguments, and its `\end`.
    open: Range<usize>,
    close: Range<usize>,
}

/// The environments of `text` that close, by where they begin.
fn environments<'a>(text: &'a str, verbatim: &[Range<usize>]) -> HashMap<usize, Env<'a>> {
    let mut open: Vec<(usize, usize, String)> = vec![];
    let mut out = HashMap::new();
    for (a, b, t) in tokens(text) {
        if verbatim.iter().any(|v| v.start <= a && a < v.end) {
            continue;
        }
        match t {
            Tok::Begin(name) => open.push((a, b, name)),
            Tok::End(name) => {
                let Some(k) = open.iter().rposition(|o| o.2 == name) else {
                    continue;
                };
                let (start, end, _) = open.swap_remove(k);
                open.truncate(k);
                let env = Env {
                    name: &text[start + "\\begin{".len()..end - 1],
                    open: start..after_arguments(text, end),
                    close: a..b,
                };
                out.insert(start, env);
            }
            Tok::Item => {}
        }
    }
    out
}

/// Where the arguments (and star) that follow at `at` end.
fn after_arguments(text: &str, at: usize) -> usize {
    let mut at = at + text[at..].starts_with('*') as usize;
    loop {
        let close = match text.as_bytes().get(at) {
            Some(b'[') => opts_close(text, at),
            Some(b'{') => group_close(text, at),
            _ => None,
        };
        let Some(close) = close else { return at };
        at = close + 1;
    }
}

fn has_section(text: &str) -> bool {
    SECTIONS
        .iter()
        .any(|s| scan::find_live_token(text, 0..text.len(), s, &[]).is_some())
}

/// A line: where it comes in the pages, the id of the span it is of if that is known (pieces are
/// joined as the lines are shared out, so no index of one is kept), and what is on it.
type Placed = ((u32, usize), Option<u64>, PlacedRow);

/// Which of `pieces` prints each of `groups`, the lines as they come in the pages. Where a line
/// prints several, they are one: then the first of those each piece is of.
fn share_out(
    pieces: &[Cow<Span>],
    src: &str,
    groups: &[&[Placed]],
    printed: &[Vec<char>],
) -> Result<Vec<Option<usize>>, Vec<usize>> {
    let read = |p: &Cow<Span>| glyphmap::visible_text(&src[p.range.start..p.range.end]);
    let written: Vec<Vec<char>> = pieces.iter().map(read).collect();
    let (printed, written) = (Words::of(printed), Words::of(&written));

    // known by three words in a row that are nowhere else, whatever the order (a float can be
    // pages from where it is written)
    let mut votes: Vec<HashMap<usize, usize>> = groups.iter().map(|_| HashMap::new()).collect();
    for (i, j) in glyphmap::shared_words(&printed.words, &written.words) {
        for (i, j) in (i..i + 3).zip(j..) {
            *votes[printed.of[i]].entry(written.of[j]).or_default() += 1;
        }
    }
    let mut first: Vec<usize> = (0..pieces.len()).collect();
    for v in &votes {
        // (a few can agree by chance)
        let sure = v.iter().filter(|e| *e.1 > 3).map(|e| *e.0);
        if let Some((a, b)) = sure.clone().min().zip(sure.max())
            && pieces[a].id == pieces[b].id
        {
            first[a..=b].iter_mut().for_each(|k| *k = a.min(*k));
        }
    }
    if first.iter().enumerate().any(|(k, &to)| to < k) {
        return Err(first);
    }
    let own: HashMap<u64, usize> = (0..pieces.len()).map(|k| (pieces[k].id, k)).collect();
    let mut at: Vec<Option<usize>> = votes
        .iter()
        .zip(groups)
        .map(|(v, g)| {
            let voted = v.iter().max_by_key(|e| (e.1, Reverse(e.0))).map(|e| *e.0);
            g[0].1.and_then(|id| own.get(&id).copied()).or(voted)
        })
        .collect();
    fill(&mut at, groups, pieces, src, (&printed, &written));
    Ok(at)
}

fn same_paragraph((at, known, a): &Placed, (next, next_known, b): &Placed) -> bool {
    let par = |r: &PlacedRow| r.row.dl.lines[r.row.line].par.filter(|p| *p > 0);
    match (known, next_known) {
        (None, None) => at.0 == next.0 && par(a).is_some() && par(a) == par(b),
        _ => known == next_known,
    }
}

/// The words of several texts, and which text each is of.
struct Words<'a> {
    words: Vec<&'a [char]>,
    of: Vec<usize>,
}

impl<'a> Words<'a> {
    fn of(texts: &'a [Vec<char>]) -> Self {
        let (mut words, mut of) = (vec![], vec![]);
        for (k, t) in texts.iter().enumerate() {
            words.extend(glyphmap::spelled(t, &glyphmap::words(t)));
            of.resize(words.len(), k);
        }
        Self { words, of }
    }

    fn sets(&self, texts: usize) -> Vec<HashSet<&'a [char]>> {
        let mut out = vec![HashSet::new(); texts];
        for (w, &k) in self.words.iter().zip(&self.of) {
            out[k].insert(*w);
        }
        out
    }
}

/// Lines known by nothing of their own (a formula, a short heading, a title) go to the pieces
/// between those of the lines around them, in order, by what they share.
fn fill(
    at: &mut [Option<usize>],
    groups: &[&[Placed]],
    pieces: &[Cow<Span>],
    src: &str,
    (printed, written): (&Words, &Words),
) {
    let said = printed.sets(groups.len());
    let mut has = written.sets(pieces.len());
    let text = |k: usize| &src[pieces[k].range.start..pieces[k].range.end];
    let takes: Vec<bool> = (0..pieces.len())
        .map(|k| pieces[k].kind != EDGE && !super::blocks::prints_nothing(text(k)))
        .collect();
    // what a contents list and a title print is written elsewhere
    let headings: HashSet<&[char]> = (0..pieces.len())
        .filter(|&k| pieces[k].kind == "Heading")
        .flat_map(|k| has[k].iter().copied())
        .collect();
    let preamble = glyphmap::visible_text(&src[..src.find("\\begin{document}").unwrap_or(0)]);
    let preamble = [preamble];
    let title = Words::of(&preamble).sets(1).remove(0);
    for (k, has) in has.iter_mut().enumerate() {
        if text(k).contains("\\tableofcontents") {
            has.extend(&headings);
        } else if text(k).contains("\\maketitle") {
            has.extend(&title);
        }
    }
    let shown: Vec<bool> = (0..pieces.len())
        .map(|k| super::split_display_math(src, pieces[k].range.start..pieces[k].range.end))
        .map(|parts| parts.iter().any(|p| p.1))
        .collect();
    let mut empty = vec![true; pieces.len()];
    at.iter().flatten().for_each(|&k| empty[k] = false);
    let mut from = 0;
    while from < at.len() {
        if at[from].is_some() {
            from += 1;
            continue;
        }
        let to = (from..at.len())
            .find(|&g| at[g].is_some())
            .unwrap_or(at.len());
        let before = from.checked_sub(1).and_then(|g| at[g]);
        let after = at.get(to).copied().flatten();
        let (lo, hi) = (before.unwrap_or(0), after.unwrap_or(pieces.len() - 1));
        // (a float between them is before the one or after the other)
        let between: Vec<usize> = match lo <= hi {
            true => (lo..=hi).filter(|&k| takes[k]).collect(),
            false => vec![lo, hi],
        };
        let like = |g: usize, k: usize| {
            let words = said[g].len();
            let same = said[g].iter().filter(|w| has[k].contains(*w)).count();
            let formula = shown[k] && groups[g][0].2.display;
            let or_none = |yes: bool, v: f64| if yes { v } else { 0.0 };
            same as f64 / words.max(1) as f64 + or_none(empty[k], 0.2) + or_none(formula, 0.5)
        };
        // shortcut: past a million pairs (no word of the pages is in the source) all go to the
        // first; a banded search if such a document turns up
        if between.is_empty() || between.len() * (to - from) > 1_000_000 {
            at[from..to].fill(between.first().copied().or(before).or(after));
            from = to;
            continue;
        }
        // the best way to give them out in order: `best[k]` with this line at `between[k]`
        let mut best = vec![0.0; between.len()];
        let mut came: Vec<Vec<usize>> = vec![];
        for g in from..to {
            let mut top = 0;
            let mut row = vec![];
            for k in 0..between.len() {
                if best[k] >= best[top] {
                    top = k;
                }
                row.push(top);
            }
            best = (0..between.len())
                .map(|k| best[row[k]] + like(g, between[k]))
                .collect();
            came.push(row);
        }
        let mut k = (0..best.len()).fold(0, |t, k| if best[k] >= best[t] { k } else { t });
        for g in (from..to).rev() {
            at[g] = Some(between[k]);
            k = came[g - from][k];
        }
        from = to;
    }
}
