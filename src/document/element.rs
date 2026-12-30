// The element the sidebar edits, apart from any UI: what is at the caret or selected (a figure,
// an image, a table, a heading, an equation, a list, else the document), its fields as the
// sidebar shows them (common first, then Advanced), their values read from the source, and the
// edit that sets one. Edits touch only the part of the source a field lives in (an
// \includegraphics option, the \caption, a [placement]), never the rest of what the user wrote.
use super::caret::item_at;
use super::classes::{self, Class};
use super::format::{add_package, heading_levels};
use super::pagelayout;
use super::scan::group_close;
use super::table;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Figure,
    Image,
    Table,
    Heading,
    Equation,
    List,
    Document,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Kind::Figure | Kind::Image => "Picture",
            Kind::Table => "Table",
            Kind::Heading => "Heading",
            Kind::Equation => "Formula",
            Kind::List => "List",
            Kind::Document => "Document",
        }
    }
}

/// How a field is edited.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Text,
    Number,
    Toggle,
    /// (value, label)
    Choice(Vec<(&'static str, &'static str)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub input: Input,
    pub advanced: bool,
    pub value: String,
}

/// The element at hand: its kind and its source.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub kind: Kind,
    pub range: Range<usize>,
}

/// A change to the source, with the packages it needs.
#[derive(Debug, PartialEq)]
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
    pub packages: Vec<&'static str>,
}

pub(super) fn change(range: Range<usize>, text: impl Into<String>) -> Option<Change> {
    Some(Change {
        range,
        text: text.into(),
        packages: vec![],
    })
}

const HEADINGS: &[(&str, &str)] = &[
    ("part", "Part"),
    ("chapter", "Chapter"),
    ("section", "Section"),
    ("subsection", "Subsection"),
    ("subsubsection", "Subsubsection"),
    ("paragraph", "Paragraph"),
];

const EQUATIONS: &[(&str, &str)] = &[
    ("equation", "Equation"),
    ("align", "Aligned (align)"),
    ("gather", "Centered lines (gather)"),
    ("multline", "Long equation (multline)"),
];

/// The element for `block` (a block's source range), with the caret at `at`.
pub fn element_at(src: &str, block: Option<Range<usize>>, at: usize) -> Element {
    let doc = Element {
        kind: Kind::Document,
        range: 0..src.len(),
    };
    // in a figure, a table or a formula inside a list's item: that
    if let Some(el) = inner_element(src, at) {
        return el;
    }
    // in a list item: the list (the innermost one)
    if let Some(it) = item_at(src, at)
        && block
            .as_ref()
            .is_none_or(|b| b.start <= it.list.start || it.list.contains(&b.start))
    {
        return Element {
            kind: Kind::List,
            range: it.list,
        };
    }
    let Some(b) = block else { return doc };
    let t = &src[b.clone()];
    let begins = |env: &str| t.starts_with(&format!("\\begin{{{env}"));
    let kind = if begins("figure") || begins("wrapfigure") {
        Kind::Figure
    } else if begins("table") {
        Kind::Table
    } else if t.starts_with("\\[")
        || t.starts_with("$$")
        || [
            "equation",
            "align",
            "gather",
            "multline",
            "eqnarray",
            "displaymath",
        ]
        .iter()
        .any(|e| begins(e))
    {
        Kind::Equation
    } else if HEADINGS.iter().any(|(h, _)| {
        t.strip_prefix('\\')
            .and_then(|r| r.strip_prefix(h))
            .is_some_and(|r| r.starts_with(['{', '*', '[']))
    }) {
        Kind::Heading
    } else if begins("itemize") || begins("enumerate") || begins("description") {
        Kind::List
    } else if (t.contains("\\includegraphics") || t.contains("\\adjincludegraphics"))
        && !t.contains("\\begin{tabular")
    {
        Kind::Image
    } else if t.contains("\\begin{tabular}") {
        Kind::Table
    } else {
        return doc;
    };
    Element { kind, range: b }
}

/// The figure, table or display formula `at` is in when it sits inside a list.
fn inner_element(src: &str, at: usize) -> Option<Element> {
    let it = item_at(src, at)?;
    let envs = super::scan::envs_at(src, at);
    let env = envs.last()?;
    // a table's cells: the float around them, which has the caption
    let float = envs
        .iter()
        .rfind(|e| env == "tabular" && e.starts_with("table"));
    let env = float.unwrap_or(env);
    let kind = match env.trim_end_matches('*') {
        "figure" | "wrapfigure" => Kind::Figure,
        "table" | "tabular" => Kind::Table,
        "equation" | "align" | "gather" | "multline" | "displaymath" => Kind::Equation,
        _ => return None,
    };
    let begin = src[..at].rfind(&format!("\\begin{{{env}}}"))?;
    let close = format!("\\end{{{env}}}");
    let end = src[at..].find(&close)? + at + close.len();
    (begin > it.list.start).then_some(Element {
        kind,
        range: begin..end,
    })
}

// --- reading the source ---

/// `key=value` options, split at top-level commas.
pub fn parse_opts(s: &str) -> Vec<(String, Option<String>)> {
    let mut out = vec![];
    let mut depth = 0;
    let mut cur = String::new();
    let mut push = |cur: &mut String| {
        let t = cur.trim();
        if !t.is_empty() {
            match t.split_once('=') {
                Some((k, v)) => out.push((k.trim().to_string(), Some(v.trim().to_string()))),
                None => out.push((t.to_string(), None)),
            }
        }
        cur.clear();
    };
    for c in s.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                push(&mut cur);
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    push(&mut cur);
    out
}

/// `key=value` options as parse_opts reads them.
type Opts = Vec<(String, Option<String>)>;

/// The `[options]` inside `opts` (the brackets' inside; None: there are none yet, and they
/// would go at `at`) rewritten by `f`, needing `packages`: the change, the brackets gone when
/// no option is left.
fn edit_opts(
    src: &str,
    opts: Option<Range<usize>>,
    at: usize,
    packages: Vec<&'static str>,
    f: impl FnOnce(&mut Opts),
) -> Option<Change> {
    let mut list = opts
        .clone()
        .map(|o| parse_opts(&src[o]))
        .unwrap_or_default();
    f(&mut list);
    let text = if list.is_empty() {
        String::new()
    } else {
        format!("[{}]", render_opts(&list))
    };
    let range = match opts {
        Some(o) => o.start - 1..o.end + 1,
        None => at..at,
    };
    (src[range.clone()] != text).then_some(Change {
        range,
        text,
        packages,
    })
}

fn render_opts(opts: &[(String, Option<String>)]) -> String {
    opts.iter()
        .map(|(k, v)| match v {
            Some(v) => format!("{k}={v}"),
            None => k.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A command `\name` in `r` of `src` (at depth 0 of its own text): where it starts, its
/// `[options]` (inside the brackets, if any) and its first `{argument}` (inside the braces).
pub(super) struct Cmd {
    pub(super) start: usize,
    pub(super) opts: Option<Range<usize>>,
    /// Where options would go: just after the name.
    pub(super) after_name: usize,
    pub(super) arg: Option<Range<usize>>,
    pub(super) end: usize,
}

pub(super) fn find_cmd(src: &str, r: Range<usize>, name: &str) -> Option<Cmd> {
    let pat = format!("\\{name}");
    let end = src.floor_char_boundary(r.end.min(src.len()));
    let mut from = src.floor_char_boundary(r.start.min(end));
    loop {
        let i = src[from..end].find(&pat)? + from;
        let after = i + pat.len();
        // a longer name, or one in a comment (`%\\documentclass[12pt]{report}` toggled off)
        if src[after..].starts_with(|c: char| c.is_ascii_alphabetic())
            || super::preamble::commented(src, i)
        {
            from = after;
            continue;
        }
        return cmd_at(src, i, after);
    }
}

/// The command at `start`, whose name ends at `after`, with its options and its argument.
fn cmd_at(src: &str, start: usize, after: usize) -> Option<Cmd> {
    let mut j = after;
    if src[j..].starts_with('*') {
        j += 1;
    }
    let after_name = j;
    let mut opts = None;
    // (past spaces, a comment and a line end, as LaTeX looks)
    let ws = |k: usize| {
        let spaces = |k: usize| k + src[k..].len() - src[k..].trim_start_matches([' ', '\t']).len();
        let mut k = spaces(k);
        while src[k..].starts_with('%') {
            let Some(n) = src[k..].find('\n') else { break };
            k = spaces(k + n + 1);
        }
        let next = src[k..].strip_prefix('\n').map_or(k, |_| spaces(k + 1));
        if src[next..].starts_with(['[', '{']) {
            next
        } else {
            k
        }
    };
    let k = ws(j);
    if src[k..].starts_with('[') {
        let close = super::scan::opts_close(src, k)?;
        opts = Some(k + 1..close);
        j = close + 1;
    }
    let k = ws(j);
    let mut arg = None;
    let mut end = j;
    if src[k..].starts_with('{') {
        let close = group_close(src, k)?;
        arg = Some(k + 1..close);
        end = close + 1;
    }
    Some(Cmd {
        start,
        opts,
        after_name,
        arg,
        end,
    })
}

/// A figure's or table's `\begin{env}` line: its end, and its [placement].
fn env_head(src: &str, el: &Element) -> Option<(String, Option<Range<usize>>, usize)> {
    let t = src.get(el.range.clone())?;
    let rest = t.strip_prefix("\\begin{")?;
    let name = rest.split_once('}')?.0.to_string();
    if !name.chars().all(|c| c.is_alphanumeric() || c == '*') {
        return None;
    }
    let after = el.range.start + "\\begin{".len() + name.len() + 1;
    // \begin{wrapfigure}[lines]{r}{width}: no placement, the head runs past its arguments
    if name.starts_with("wrap") {
        let option = |at: usize| match src[at..].starts_with('[') {
            true => src[at..]
                .find(']')
                .filter(|e| of_head(&src[at + 1..at + e]))
                .map(|e| at + e + 1),
            false => Some(at),
        };
        let arg = |at: usize| {
            src[at..].starts_with('{').then_some(())?;
            let close = group_close(src, at)?;
            of_head(&src[at + 1..close]).then_some(close + 1)
        };
        // (past spaces, comments and a line end, as LaTeX looks)
        let spaces = |at: usize| blanks(src, at..el.range.end);
        let place = arg(spaces(option(spaces(after))?))?;
        let mut end = arg(spaces(option(spaces(place))?))?;
        // (and past the note of what the figure was)
        // (a head that ends after the figure does is not finished)
        if wrapped(src.get(end..el.range.end)?).is_some() {
            let rest = &src[end..el.range.end];
            end += rest.find('\n').unwrap_or(rest.len());
        }
        return Some((name, None, end));
    }
    let (opts, end) = if src[after..].starts_with('[') {
        let close = src[after..].find(']').map(|e| after + e)?;
        let float = name.starts_with("figure") || name.starts_with("table");
        if float && !of_head(&src[after + 1..close]) {
            return None;
        }
        (Some(after + 1..close), close + 1)
    } else {
        (None, after)
    };
    (end <= el.range.end).then_some((name, opts, end))
}

/// Whether `s`, read as an argument in a float's head, can be one, and is not the float's body
/// up to a bracket there, when its own is missing.
fn of_head(s: &str) -> bool {
    let body = ["graphics", "\\begin", "\\end{", "\\caption", "\\label"];
    !s.contains(['\n', '[', '%']) && !body.iter().any(|b| s.contains(b))
}

/// Past the spaces, comments and one line end at the start of `within`.
fn blanks(src: &str, within: Range<usize>) -> usize {
    let s = src.as_bytes();
    let (mut at, mut line_ends) = (within.start, 0);
    while at < within.end {
        match s[at] {
            b' ' | b'\t' => at += 1,
            b'\n' if line_ends == 0 => (at, line_ends) = (at + 1, 1),
            b'%' => match src[at..within.end].find('\n') {
                Some(n) => (at, line_ends) = (at + n + 1, 1),
                None => break,
            },
            _ => break,
        }
    }
    at
}

/// Which side of the text a figure sits on: "none" for a plain `figure`, else the side its
/// `wrapfigure` takes (`r`, `R`, `o`, `O` the right, `l`, `L`, `i`, `I` the left).
fn wrap_side(src: &str, el: &Element) -> &'static str {
    match wrap_head(src, el) {
        Some((side, _)) => match src.as_bytes()[side].to_ascii_lowercase() {
            b'l' | b'i' => "left",
            _ => "right",
        },
        None => "none",
    }
}

/// Where the side letter of a `wrapfigure`'s `{r}` is, and where its head ends.
fn wrap_head(src: &str, el: &Element) -> Option<(usize, usize)> {
    let t = &src[el.range.clone()];
    let name = "\\begin{wrapfigure}";
    if !t.starts_with(name) {
        return None;
    }
    let mut at = el.range.start + name.len();
    if src[at..].starts_with('[') {
        at = src[at..].find(']').map(|e| at + e + 1)?;
    }
    let side = at + 1;
    let (_, _, end) = env_head(src, el)?;
    (src[at..].starts_with('{') && side < end).then_some((side, end))
}

/// What a figure was before it was wrapped, kept in a comment at the end of the `wrapfigure`'s
/// head: `% figure[tbp] 0.8\linewidth`, or `% figure[tbp] fit`.
const WRAPPED: &str = "% figure";
/// In the note: the picture was put in FIT.
const FITTED: &str = "fit";
/// What keeps a picture whose size is not a share of the line inside the wrap.
const FIT: &str = "\\adjustbox{max width=\\linewidth}{";

/// What a wrapped figure's note says it was.
#[derive(Clone, Copy)]
struct Note<'a> {
    /// `[tbp]`, or "" for none.
    placement: &'a str,
    /// The width of its picture, when it was too wide to keep, or FITTED.
    width: Option<&'a str>,
    /// Its head's line went on: the line end after the note is the note's (`% figure[!ht]%`).
    went_on: bool,
}

/// The note at the start of `s`; None when none is there (a comment of the user's is not one).
fn wrapped(s: &str) -> Option<Note<'_>> {
    let was = s.split('\n').next()?.strip_prefix(WRAPPED)?;
    let (was, went_on) = match was.strip_suffix('%') {
        Some(w) => (w, true),
        None => (was, false),
    };
    let (placement, width) = match was.split_once(' ') {
        Some((p, w)) => (p, Some(w)),
        None => (was, None),
    };
    let fine = (placement.is_empty() || placement.starts_with('[') && placement.ends_with(']'))
        && width.is_none_or(|w| w == FITTED || share(w).is_some());
    fine.then_some(Note {
        placement,
        width,
        went_on,
    })
}

/// The most of the line a wrapped picture takes: more leaves the text no room beside it.
const WRAP_MOST: f64 = 0.6;
/// The same for a picture as wide as a length, which is about that much of a line.
const WRAP_MOST_MM: f32 = 70.0;

/// Where the value of option `key` is in the options `opts` of `src`, the comments between them
/// looked past.
fn opt_value(src: &str, opts: Range<usize>, key: &str) -> Option<Range<usize>> {
    let (mut depth, mut start) = (0, opts.start);
    let ends = src[opts.clone()].char_indices().filter_map(|(i, c)| {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => return Some(opts.start + i),
            _ => {}
        }
        None
    });
    for end in ends.chain([opts.end]).collect::<Vec<_>>() {
        let mut at = start;
        loop {
            let rest = &src[at..end];
            at += rest.len() - rest.trim_start().len();
            if !src[at..end].starts_with('%') {
                break;
            }
            at = src[at..end].find('\n').map_or(end, |n| at + n + 1);
        }
        if let Some(v) = src[at..end].strip_prefix(key)
            && let Some(v) = v.trim_start().strip_prefix('=')
        {
            let from = end - v.trim_start().len();
            let value = v.trim_start();
            let value = &value[..super::scan::comment_start(value).unwrap_or(value.len())];
            return Some(from..from + value.trim_end().len());
        }
        start = end + 1;
    }
    None
}

/// A width that is a share of a line as the share and its unit: `0.8\linewidth`.
fn share(v: &str) -> Option<(f64, &str)> {
    let v = v.trim();
    let (n, unit) = v.split_at(v.find('\\')?);
    let n = if n.trim().is_empty() {
        1.0
    } else {
        n.trim().parse().ok()?
    };
    ["\\linewidth", "\\textwidth", "\\columnwidth"]
        .contains(&unit)
        .then_some((n, unit))
}

/// Length `v` times `by`: `0.3\linewidth` halved is `0.15\linewidth`.
fn times(v: &str, by: f64) -> Option<String> {
    let v = v.trim();
    let (n, unit) = v.split_at(v.find(|c: char| !(c.is_ascii_digit() || c == '.'))?);
    let n: f64 = if n.is_empty() { 1.0 } else { n.parse().ok()? };
    Some(format!("{}{unit}", trim_zeros(n * by)))
}

/// `0.3` for 0.3 and 0.30000000000000004.
fn trim_zeros(f: f64) -> String {
    let f = format!("{f:.4}");
    f.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Whether text can go around figure `el`: it has no more than one picture, and not in parts.
fn wrappable(src: &str, el: &Element) -> bool {
    let body = &src[el.range.clone()];
    let pictures = body.matches("includegraphics").count();
    let parts = [
        "{subfigure}",
        "{minipage}",
        "\\subfloat",
        "\\subcaptionbox",
        "{tabular",
    ];
    pictures <= 1 && !parts.iter().any(|p| body.contains(p))
}

/// A figure as a `wrapfigure` on a side, or back as a plain figure. The picture stays the size
/// it is where that leaves the text room: a share of the line becomes the wrap's width, which it
/// then fills; what is wider, or not known, is kept inside the wrap. It is given back its size,
/// and the rest of its command is the user's.
fn set_wrap(src: &str, el: &Element, v: &str) -> Option<Change> {
    let letter = match v {
        "right" => "r",
        "left" => "l",
        _ => "",
    };
    if v == wrap_side(src, el) {
        return None;
    }
    let r = el.range.clone();
    let g = graphics(src, el);
    let width = g
        .as_ref()
        .and_then(|g| opt_value(src, g.opts.clone()?, "width"));
    // the figure's body from `from` on, with the edits made (in order)
    let body = |from: usize, end: &str, edits: Vec<(Range<usize>, String)>| {
        let mut body = src.get(from..r.end)?.strip_suffix(end)?.to_string();
        for (at, text) in edits.into_iter().rev() {
            body.replace_range(at.start - from..at.end - from, &text);
        }
        Some(body)
    };
    if let Some((side, head_end)) = wrap_head(src, el) {
        if !letter.is_empty() {
            return change(side..side + 1, letter);
        }
        let open = src[side..].find('{').map(|i| side + i)?;
        let close = group_close(src, open)?;
        // (a head that is not finished has no width)
        let note = wrapped(src.get(close + 1..head_end)?);
        let mut edits = vec![];
        if note.and_then(|n| n.width) == Some(FITTED)
            && let Some(g) =
                g.filter(|g| src[..g.start].ends_with(FIT) && src[g.end..].starts_with('}'))
        {
            edits.push((g.start - FIT.len()..g.start, String::new()));
            edits.push((g.end..g.end + 1, String::new()));
        }
        if let Some(at) = width
            && let Some((n, _)) = share(&src[at.clone()])
        {
            // a share of the wrap's width is that share of the width the wrap has
            let was = match note
                .and_then(|n| n.width)
                .filter(|w| n == 1.0 && *w != FITTED)
            {
                Some(full) => Some(full.to_string()),
                None => times(&src[open + 1..close], n),
            };
            edits.extend(was.map(|w| (at, w)));
        }
        edits.sort_by_key(|e| e.0.start);
        // (past the text when that ends there)
        let from = head_end + usize::from(note.is_some_and(|n| n.went_on));
        let body = body(from, "\\end{wrapfigure}", edits)?;
        let placement = note.map_or("[h]", |n| n.placement);
        return change(
            r.clone(),
            format!("\\begin{{figure}}{placement}{body}\\end{{figure}}"),
        );
    }
    if letter.is_empty() || !src[r.clone()].starts_with("\\begin{figure}") || !wrappable(src, el) {
        return None;
    }
    let (_, opts, head_end) = env_head(src, el)?;
    let mut edits = vec![];
    let mut kept = String::new();
    let mut packages = vec!["wrapfig"];
    let part = width.clone().and_then(|w| share(&src[w]));
    let length = width.clone().map(|w| src[w].to_string());
    let wide = match (part, width, length) {
        (Some((n, unit)), Some(at), Some(w)) if n > 0.0 => {
            if n > WRAP_MOST {
                kept = format!(" {w}");
            }
            edits.push((at, "\\linewidth".to_string()));
            format!("{}{unit}", trim_zeros(n.min(WRAP_MOST)))
        }
        (_, _, Some(w)) if super::preamble::length_mm(&w).is_some_and(|l| l <= WRAP_MOST_MM) => w,
        (_, _, w) => {
            if let Some(g) = g {
                edits.push((g.start..g.start, FIT.to_string()));
                edits.push((g.end..g.end, "}".to_string()));
                kept = format!(" {FITTED}");
                packages.push("adjustbox");
            }
            w.map_or("0.4\\textwidth".into(), |_| {
                format!("{WRAP_MOST}\\linewidth")
            })
        }
    };
    let body = body(head_end, "\\end{figure}", edits)?;
    let was = opts.map_or(String::new(), |o| format!("[{}]", &src[o]));
    // (the note is a comment, which ends its line: where the head's went on, it says so)
    let nl = if body.starts_with('\n') { "" } else { "%\n" };
    Some(Change {
        range: r.clone(),
        text: format!(
            "\\begin{{wrapfigure}}{{{letter}}}{{{wide}}}{WRAPPED}{was}{kept}{nl}{body}\\end{{wrapfigure}}"
        ),
        packages,
    })
}

fn graphics(src: &str, el: &Element) -> Option<Cmd> {
    graphics_in(src, el.range.clone())
}

/// The picture command in `r`: `\includegraphics`, or `\adjincludegraphics` (adjustbox's, which
/// a cropped picture uses), whichever comes first.
fn graphics_in(src: &str, r: Range<usize>) -> Option<Cmd> {
    let plain = find_cmd(src, r.clone(), "includegraphics");
    let adj = find_cmd(src, r, "adjincludegraphics");
    match (plain, adj) {
        (Some(a), Some(b)) => Some(if a.start <= b.start { a } else { b }),
        (a, b) => a.or(b),
    }
}

/// The keys of the four crops, in the order `trim` takes them: left, bottom, right, top.
const CROPS: [&str; 4] = ["crop_l", "crop_b", "crop_r", "crop_t"];

/// The options `\includegraphics` has.
const GRAPHICX: [&str; 20] = [
    "width",
    "height",
    "totalheight",
    "keepaspectratio",
    "scale",
    "angle",
    "origin",
    "page",
    "pagebox",
    "viewport",
    "trim",
    "clip",
    "bb",
    "natwidth",
    "natheight",
    "draft",
    "final",
    "interpolate",
    "quiet",
    "type",
];

/// How much of the picture in `el` is cropped off each side, in percent (left, bottom, right,
/// top): the `trim={{0.1\width} …}` an `\adjincludegraphics` has, or one written without the
/// inner braces. Zeros for any other picture (a `trim` in lengths is the Trim field's).
fn crop_of(src: &str, el: &Element) -> [f64; 4] {
    let none = [0.0; 4];
    let Some(g) = graphics(src, el).filter(|g| src[g.start..].starts_with("\\adjincludegraphics"))
    else {
        return none;
    };
    let Some(Some(trim)) = opt_of(src, &g, "trim") else {
        return none;
    };
    let trim = trim.replace(['{', '}'], " ");
    let mut out = [0.0; 4];
    let parts: Vec<&str> = trim.split_whitespace().collect();
    if parts.len() != 4 {
        return none;
    }
    for (o, p) in out.iter_mut().zip(parts) {
        *o = match p.split_once('\\') {
            Some((n, unit)) if unit == "width" || unit == "height" => {
                let n = if n.is_empty() {
                    1.0
                } else {
                    n.parse::<f64>().unwrap_or(f64::NAN)
                };
                n * 100.0
            }
            None if p.parse::<f64>() == Ok(0.0) => 0.0,
            _ => return none,
        };
        if !o.is_finite() {
            return none;
        }
    }
    out
}

/// Crop `i` for the field: empty when nothing is cropped there.
fn crop_value(src: &str, el: &Element, i: usize) -> String {
    let c = crop_of(src, el)[i];
    if c > 0.0 {
        format!("{}", (c * 100.0).round() / 100.0)
    } else {
        String::new()
    }
}

/// A crop in percent as the fraction of the picture `trim` is given: `0.1`.
fn crop_fraction(percent: f64) -> String {
    trim_zeros(percent / 100.0)
}

/// One side of the picture cropped to `v` percent (empty: none), the other three kept: the
/// picture is `\adjincludegraphics` with `trim` and `clip` while anything is cropped, and
/// `\includegraphics` again when nothing is.
fn set_crop(src: &str, el: &Element, key: &str, v: &str) -> Option<Change> {
    let g = graphics(src, el)?;
    let mut crop = crop_of(src, el);
    let i = CROPS.iter().position(|k| *k == key)?;
    crop[i] = if v.is_empty() {
        0.0
    } else {
        // a share of the picture: not negative, not NaN, and some of it left
        v.parse::<f64>().ok().filter(|c| (0.0..=90.0).contains(c))?
    };
    // nothing would be left of the picture
    if crop[0] + crop[2] >= 100.0 || crop[1] + crop[3] >= 100.0 {
        return None;
    }
    let adj = src[g.start..].starts_with("\\adjincludegraphics");
    let cropped = crop.iter().any(|c| *c > 0.0);
    // a trim in lengths of the user's is theirs to keep until something is cropped
    if !cropped && !adj {
        return None;
    }
    let old = if adj {
        "adjincludegraphics"
    } else {
        "includegraphics"
    };
    // (\adjincludegraphics has no starred form: the star is the clip it is given)
    let star = if cropped {
        ""
    } else {
        &src[g.start + 1 + old.len()..g.after_name]
    };
    let mut opts = g
        .opts
        .clone()
        .map(|o| parse_opts(&src[o]))
        .unwrap_or_default();
    opts.retain(|(k, _)| k != "trim" && k != "clip");
    if cropped {
        let f = |p: f64| crop_fraction(p);
        // each in its own braces: TeX takes the space after `\width` as the end of the name,
        // and the four would run together
        opts.push((
            "trim".into(),
            Some(format!(
                "{{{{{}\\width}} {{{}\\height}} {{{}\\width}} {{{}\\height}}}}",
                f(crop[0]),
                f(crop[1]),
                f(crop[2]),
                f(crop[3])
            )),
        ));
        opts.push(("clip".into(), None));
    }
    // (an option graphicx does not have is adjustbox's, and so is the command)
    let own = opts.iter().any(|(k, _)| !GRAPHICX.contains(&k.as_str()));
    let name = if cropped || own {
        "adjincludegraphics"
    } else {
        "includegraphics"
    };
    let list = if opts.is_empty() {
        String::new()
    } else {
        format!("[{}]", render_opts(&opts))
    };
    let text = format!("\\{name}{star}{list}");
    let range = g.start..g.opts.map_or(g.after_name, |o| o.end + 1);
    (src[range.clone()] != text).then_some(Change {
        range,
        text,
        packages: vec![if cropped { "adjustbox" } else { "graphicx" }],
    })
}

/// Whether the paper is set in two columns, by its class and options.
pub fn two_columns(src: &str) -> bool {
    let head = super::preamble::begin_document(src).map_or("", |b| &src[..b]);
    let Some(c) = find_cmd(head, 0..head.len(), "documentclass") else {
        return false;
    };
    let opts = c.opts.map(|o| parse_opts(&head[o])).unwrap_or_default();
    let has = |names: &[&str]| opts.iter().any(|(k, _)| names.contains(&k.as_str()));
    if has(&["onecolumn", "draftclsnofoot", "manuscript"]) {
        return false;
    }
    let by_option = [
        "twocolumn",
        "reprint",
        "5p",
        "iicol",
        "sigconf",
        "sigplan",
        "siggraph",
        "acmtog",
        "sigchi-a",
    ];
    has(&by_option) || classes::of(src).columns || head.contains("\\twocolumn")
}

/// A figure's or a table's environment, when it can go over one column or both.
fn spans(src: &str, el: &Element) -> Option<&'static str> {
    match env_head(src, el)?.0.as_str() {
        "figure" | "table" => Some("one"),
        "figure*" | "table*" => Some("both"),
        _ => None,
    }
}

const SPANS: &[(&str, &str)] = &[("one", "One column"), ("both", "Both columns")];

const CAPTIONS: &[(&str, &str)] = &[("above", "Above"), ("below", "Below")];

/// The class that a table's lines go by: the document's, or in a chapter, which does not name it,
/// what the table shows of it.
fn lines_class(src: &str, t: &table::Table) -> &'static Class {
    match t.within(src, "ruledtabular") {
        Some(_) => classes::named("revtex4-2"),
        None => classes::of(src),
    }
}

/// Which of `table::LINES` a table has.
fn lines_now(src: &str, t: &table::Table) -> &'static str {
    let Class { tables, .. } = lines_class(src, t);
    let now = t.lines(src, &tables.rules);
    // (the environment draws the outer ones)
    match (now, tables.within.map(|env| t.within(src, env).is_some())) {
        ("none", Some(true)) => "journal",
        // booktabs is a journal's in any class, and so is \hline where the class is not named
        ("", _) | ("journal", Some(false)) => {
            let chapter = super::preamble::class(src).is_none();
            let hline = chapter.then_some(&["\\hline"; 3]);
            let mut others = [&classes::BOOKTABS].into_iter().chain(hline);
            match others.any(|rules| t.lines(src, rules) == "journal") {
                true => "journal",
                false => "",
            }
        }
        _ => now,
    }
}

/// A table's caption, with the label right after it: where they are, the head they go under when
/// over the table, and where that ends.
struct CaptionPlace {
    range: Range<usize>,
    above: bool,
    top: usize,
    bottom: usize,
}

/// None where they cannot change sides: in a box of their own, or with no table to go by.
fn caption_place(src: &str, el: &Element) -> Option<CaptionPlace> {
    let (_, _, head) = env_head(src, el)?;
    let c = find_cmd(src, el.range.clone(), "caption")?;
    let label = find_cmd(src, c.end..el.range.end, "label");
    let label = label.filter(|l| src[c.end..l.start].trim().is_empty());
    let range = c.start..label.map_or(c.end, |l| l.end);
    let t = table::find(src, el.range.clone())?;
    let above = range.end <= t.spec.start;
    if !super::scan::balanced(src.get(head..range.start)?) {
        return None;
    }
    let gap = src[head..].len() - src[head..].trim_start().len();
    let centering = src[head + gap..].starts_with("\\centering");
    let top = head
        + if centering {
            gap + "\\centering".len()
        } else {
            0
        };
    let from = if above { range.end } else { head };
    let bottom = shown_end(src, from..el.range.end)?;
    Some(CaptionPlace {
        range,
        above,
        top,
        bottom,
    })
}

fn move_caption(src: &str, el: &Element, above: bool) -> Option<Change> {
    use super::insert::ROOM;
    let c = caption_place(src, el).filter(|c| c.above != above)?;
    let text = &src[c.range.clone()];
    // the lines they are on, and the room under them
    let mut cut = src[..c.range.start].trim_end().len()..c.range.end;
    let rest = src[cut.end..].trim_start();
    if c.above && rest.starts_with(ROOM) {
        cut.end = src.len() - rest.len() + ROOM.len();
    }
    // (a comment before them keeps its line end, or it would go on over what comes next)
    if super::preamble::commented(src, cut.start)
        && !src[cut.end..]
            .trim_start_matches([' ', '\t'])
            .starts_with(['\n', '\r'])
    {
        cut.start += src[cut.start..].find('\n')? + 1;
    }
    match above {
        true => {
            let room = match classes::of(src).tables.tight {
                true => format!("\n  {ROOM}"),
                false => String::new(),
            };
            let between = &src[c.top..cut.start];
            change(c.top..cut.end, format!("\n  {text}{room}{between}"))
        }
        false => {
            let between = &src[cut.end..c.bottom];
            change(cut.start..c.bottom, format!("{between}\n  {text}"))
        }
    }
}

/// Where a float goes, as LaTeX takes it and in words; those for one over both columns.
const PLACES: &[(&str, &str)] = &[
    ("htbp", "Near here"),
    ("H", "Exactly here"),
    ("t", "Top of page"),
    ("b", "Bottom of page"),
    ("p", "Own page"),
    ("", "Set by the class"),
];

/// Whether `el`, a table, is in a `table` with a caption, not cells alone.
fn is_float(src: &str, el: &Element) -> bool {
    src[el.range.clone()].starts_with("\\begin{table")
}

/// The placements to choose from (what is there now, `v`, too), with their names.
pub fn places(v: &str, both_columns: bool) -> Vec<(String, String)> {
    let known = PLACES
        .iter()
        .filter(|(p, _)| !both_columns || matches!(*p, "t" | "p" | ""));
    let mut out: Vec<(String, String)> =
        known.map(|(p, n)| (p.to_string(), n.to_string())).collect();
    if !out.iter().any(|(p, _)| p == v) {
        let name = match () {
            _ if v.contains(['h', 'H']) => "Near here".into(),
            _ => {
                let of = |c, name| v.contains(c).then_some(name);
                let names = [of('t', "top"), of('b', "bottom"), of('p', "own page")];
                let names: Vec<&str> = names.into_iter().flatten().collect();
                let mut name = names.join(" or ");
                name.get_mut(..1)
                    .into_iter()
                    .for_each(str::make_ascii_uppercase);
                name
            }
        };
        let name = format!("{name} ({v})").trim_start().to_string();
        out.insert(0, (v.to_string(), name));
    }
    out
}

/// What a list's items can start with, as enumitem takes it and as it prints: numbers, bullets.
pub const NUMBERS: &[(&str, &str)] = &[
    ("\\arabic*.", "1. 2. 3."),
    ("\\arabic*)", "1) 2) 3)"),
    ("(\\alph*)", "(a) (b) (c)"),
    ("\\alph*)", "a) b) c)"),
    ("(\\roman*)", "(i) (ii) (iii)"),
    ("\\Alph*.", "A. B. C."),
];
pub const BULLETS: &[(&str, &str)] = &[
    ("$\\bullet$", "•"),
    ("--", "–"),
    ("$\\circ$", "◦"),
    ("$\\ast$", "∗"),
];

fn opt_of(src: &str, cmd: &Cmd, key: &str) -> Option<Option<String>> {
    let opts = parse_opts(&src[cmd.opts.clone()?]);
    opts.into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// A width option as a percentage of the line: `0.8\linewidth` is 80.
fn width_percent(v: &str) -> Option<String> {
    for unit in ["\\linewidth", "\\textwidth", "\\columnwidth"] {
        if let Some(f) = v.strip_suffix(unit) {
            let f: f64 = if f.trim().is_empty() {
                1.0
            } else {
                f.trim().parse().ok()?
            };
            return Some(format!("{}", (f * 100.0).round()));
        }
    }
    None
}

/// The width of the picture in figure `el` as a percent of the line, when that and a height size
/// it (no scale or trim, a width given as a part of the line, and a height that is not fitted
/// into a box with `keepaspectratio`). A turned picture (`angle`) has the width it is turned from.
pub fn image_width_percent(src: &str, el: &Element) -> Option<f64> {
    let fields = fields(src, el);
    let get = |k: &str| {
        fields
            .iter()
            .find(|f| f.key == k)
            .map_or("", |f| f.value.trim())
    };
    // (a crop of ours leaves the picture the width the source gives it; a trim in lengths does not)
    let cropped = crop_of(src, el).iter().any(|c| *c > 0.0);
    if !get("scale").is_empty() || (!get("trim").is_empty() && !cropped) {
        return None;
    }
    // (`keepaspectratio` with a height fits the picture in a box: its size is neither alone)
    if !get("height").is_empty()
        && fields
            .iter()
            .any(|f| f.key == "keepaspectratio" && f.value == "true")
    {
        return None;
    }
    get("width").parse::<f64>().ok().filter(|p| *p > 0.0)
}

/// The angle in degrees the picture in figure `el` is turned by, counter-clockwise as
/// `\includegraphics`'s `angle` takes it; 0 when it has none.
pub fn image_angle(src: &str, el: &Element) -> f64 {
    fields(src, el)
        .iter()
        .find(|f| f.key == "angle")
        .and_then(|f| f.value.trim().parse().ok())
        .unwrap_or(0.0)
}

/// The fields of `el`, with their values now.
pub fn fields(src: &str, el: &Element) -> Vec<Field> {
    let f = |key, label, input, advanced, value: String| Field {
        key,
        label,
        input,
        advanced,
        value,
    };
    let text_of = |name: &str| {
        find_cmd(src, el.range.clone(), name)
            .and_then(|c| c.arg)
            .map(|a| src[a].to_string())
            .unwrap_or_default()
    };
    match el.kind {
        Kind::Figure | Kind::Image => {
            let g = graphics(src, el);
            let opt = |k: &str| {
                g.as_ref()
                    .and_then(|g| opt_of(src, g, k))
                    .map(|v| v.unwrap_or_else(|| "true".into()))
                    .unwrap_or_default()
            };
            let width = opt("width");
            let width = width_percent(&width).unwrap_or(width);
            let file = g
                .as_ref()
                .and_then(|g| g.arg.clone())
                .map(|a| src[a].to_string())
                .unwrap_or_default();
            let align = if src[el.range.clone()].contains("\\raggedleft") {
                "right"
            } else if src[el.range.clone()].contains("\\raggedright") {
                "left"
            } else if src[el.range.clone()].contains("\\centering") {
                "center"
            } else {
                "left"
            };
            let mut out = vec![];
            if g.is_some() {
                out.push(f("file", "File", Input::Text, false, file));
                out.push(f("width", "Width (% of line)", Input::Number, false, width));
            }
            let span = spans(src, el).filter(|s| *s == "both" || two_columns(src));
            if el.kind == Kind::Figure {
                if let Some(span) = span {
                    let input = Input::Choice(SPANS.to_vec());
                    out.push(f("span", "Across", input, false, span.into()));
                }
                out.push(f(
                    "align",
                    "Alignment",
                    Input::Choice(vec![
                        ("left", "Left"),
                        ("center", "Center"),
                        ("right", "Right"),
                    ]),
                    false,
                    align.into(),
                ));
                out.push(f(
                    "wrap",
                    "Text around it",
                    Input::Choice(if wrappable(src, el) || wrap_side(src, el) != "none" {
                        vec![
                            ("none", "Above and below"),
                            ("right", "Wraps, picture on the right"),
                            ("left", "Wraps, picture on the left"),
                        ]
                    } else {
                        vec![("none", "Above and below")]
                    }),
                    false,
                    wrap_side(src, el).into(),
                ));
                out.push(f(
                    "caption",
                    "Caption",
                    Input::Text,
                    false,
                    text_of("caption"),
                ));
                out.push(f("label", "Label", Input::Text, false, text_of("label")));
            }
            out.extend([
                f("height", "Height", Input::Text, true, opt("height")),
                f("scale", "Scale", Input::Number, true, opt("scale")),
                f(
                    "angle",
                    "Rotation (degrees)",
                    Input::Number,
                    true,
                    opt("angle"),
                ),
                f(
                    "keepaspectratio",
                    "Keep aspect ratio",
                    Input::Toggle,
                    true,
                    opt("keepaspectratio"),
                ),
                f(
                    "crop_l",
                    "Crop left (% of the picture)",
                    Input::Number,
                    true,
                    crop_value(src, el, 0),
                ),
                f(
                    "crop_b",
                    "Crop bottom (%)",
                    Input::Number,
                    true,
                    crop_value(src, el, 1),
                ),
                f(
                    "crop_r",
                    "Crop right (%)",
                    Input::Number,
                    true,
                    crop_value(src, el, 2),
                ),
                f(
                    "crop_t",
                    "Crop top (%)",
                    Input::Number,
                    true,
                    crop_value(src, el, 3),
                ),
                f(
                    "trim",
                    "Trim (left bottom right top)",
                    Input::Text,
                    true,
                    opt("trim"),
                ),
                f("clip", "Clip to the trim", Input::Toggle, true, opt("clip")),
                f("page", "PDF page", Input::Number, true, opt("page")),
            ]);
            if el.kind == Kind::Figure && !src[el.range.clone()].starts_with("\\begin{wrap") {
                let placement = env_head(src, el)
                    .and_then(|(_, o, _)| o)
                    .map(|o| src[o].to_string())
                    .unwrap_or_default();
                let at = out.iter().position(|f| f.advanced).unwrap_or(out.len());
                out.insert(
                    at,
                    f("placement", "Placement", Input::Text, false, placement),
                );
            }
            out
        }
        Kind::Table => {
            let mut out = vec![];
            if is_float(src, el) {
                out.push(f(
                    "caption",
                    "Caption",
                    Input::Text,
                    false,
                    text_of("caption"),
                ));
                if let Some(c) = caption_place(src, el) {
                    let input = Input::Choice(CAPTIONS.to_vec());
                    let now = if c.above { "above" } else { "below" };
                    out.push(f(
                        "caption_at",
                        "Caption position",
                        input,
                        false,
                        now.into(),
                    ));
                }
                out.push(f("label", "Label", Input::Text, false, text_of("label")));
            }
            if let Some(t) = table::find(src, el.range.clone())
                && t.set_lines(src, "none", &classes::BOOKTABS).is_some()
            {
                let mut lines = table::LINES.to_vec();
                let now = lines_now(src, &t);
                if now.is_empty() {
                    lines.insert(0, ("", "Its own"));
                }
                out.push(f("lines", "Lines", Input::Choice(lines), false, now.into()));
            }
            if is_float(src, el) {
                let head = env_head(src, el);
                if let Some(span) = spans(src, el).filter(|s| *s == "both" || two_columns(src)) {
                    let input = Input::Choice(SPANS.to_vec());
                    out.push(f("span", "Across", input, false, span.into()));
                }
                let placement = head.and_then(|(_, o, _)| o);
                let placement = placement.map(|o| src[o].to_string()).unwrap_or_default();
                out.push(f("placement", "Placement", Input::Text, false, placement));
            }
            out
        }
        Kind::Heading => {
            let t = &src[el.range.clone()];
            let level = heading_level(src, el).unwrap_or("section");
            let cmd = find_cmd(src, el.range.clone(), level);
            let starred = t[1 + level.len()..].starts_with('*');
            let short = cmd
                .as_ref()
                .and_then(|c| c.opts.clone())
                .map(|o| src[o].to_string())
                .unwrap_or_default();
            let mut out = vec![
                f(
                    "level",
                    "Level",
                    Input::Choice({
                        let levels = heading_levels(src);
                        HEADINGS
                            .iter()
                            .filter(|(h, _)| *h == level || levels.contains(h))
                            .copied()
                            .collect()
                    }),
                    false,
                    level.into(),
                ),
                f(
                    "numbered",
                    "Numbered",
                    Input::Toggle,
                    false,
                    (!starred).to_string(),
                ),
                f(
                    "label",
                    "Label",
                    Input::Text,
                    true,
                    label_after(src, el).map(|(_, l)| l).unwrap_or_default(),
                ),
            ];
            // an unnumbered heading is not in the contents: no short title for them
            if !starred {
                out.insert(
                    2,
                    f(
                        "short",
                        "Short title (for the contents)",
                        Input::Text,
                        true,
                        short,
                    ),
                );
            }
            out
        }
        Kind::Equation => {
            let (env, starred) = equation_env(src, el);
            vec![
                f(
                    "numbered",
                    "Numbered",
                    Input::Toggle,
                    false,
                    (!starred).to_string(),
                ),
                f("label", "Label", Input::Text, false, text_of("label")),
                f(
                    "env",
                    "Environment",
                    Input::Choice(equation_choices(src, el, &env)),
                    true,
                    env,
                ),
            ]
        }
        Kind::List => {
            let (env, opts, _) = env_head(src, el).unwrap_or(("itemize".into(), None, 0));
            let opts = opts.map(|o| parse_opts(&src[o])).unwrap_or_default();
            let get = |k: &str| {
                opts.iter()
                    .find(|(o, _)| o == k)
                    .map(|(_, v)| v.clone().unwrap_or_else(|| "true".into()))
                    .unwrap_or_default()
            };
            let described = env == "description";
            let mut out = vec![
                f(
                    "env",
                    "Kind",
                    Input::Choice(vec![
                        ("itemize", "Bullets"),
                        ("enumerate", "Numbers"),
                        ("description", "Descriptions"),
                    ]),
                    false,
                    env,
                ),
                f("label", "Item label", Input::Text, false, get("label")),
                f("start", "Start at", Input::Number, true, get("start")),
                f("nosep", "Compact", Input::Toggle, true, get("nosep")),
            ];
            // (its items have their own words for labels)
            out.retain(|f| !described || f.key != "label");
            out
        }
        Kind::Document => {
            let class = src
                .find("\\documentclass")
                .and_then(|_| find_cmd(src, 0..src.len(), "documentclass"));
            let hf = pagelayout::head_foot(src);
            // (what a journal sets by itself is not known here, and not the document's to change)
            let journal = super::preamble::journal(src).is_some();
            let by_class = |mut choices: Vec<(&'static str, &'static str)>| {
                if journal {
                    choices.insert(0, ("", "Set by the class"));
                }
                Input::Choice(choices)
            };
            let or_class = |default: &'static str| if journal { "" } else { default };
            let opts = class
                .as_ref()
                .and_then(|c| c.opts.clone())
                .map(|o| parse_opts(&src[o]))
                .unwrap_or_default();
            let has = |k: &str| opts.iter().any(|(o, _)| o == k);
            let size = ["10pt", "11pt", "12pt"]
                .into_iter()
                .find(|s| has(s))
                .unwrap_or(or_class("10pt"));
            let paper = ["a4paper", "letterpaper", "a5paper", "legalpaper"]
                .into_iter()
                .find(|s| has(s))
                .unwrap_or(or_class("letterpaper"));
            let side = |k: &str| geometry_opt(src, k).unwrap_or_default();
            let name = class
                .and_then(|c| c.arg)
                .map(|a| src[a].to_string())
                .unwrap_or_default();
            // LaTeX's own place for it says nothing of a journal's
            let number = match hf.number {
                "center" if journal && !super::preamble::loads(src, "fancyhdr") => "",
                n => n,
            };
            const NUMBERS: [(&str, &str); 4] = [
                ("center", "Bottom center"),
                ("right", "Bottom right"),
                ("headright", "Top right"),
                ("none", "None"),
            ];
            let mut out = vec![
                f(
                    "class",
                    "Class",
                    Input::Choice(vec![
                        ("article", "Article"),
                        ("report", "Report"),
                        ("book", "Book"),
                        ("letter", "Letter"),
                        ("beamer", "Slides (beamer)"),
                    ]),
                    false,
                    name,
                ),
                f(
                    "fontsize",
                    "Font size",
                    by_class(vec![
                        ("10pt", "10 pt"),
                        ("11pt", "11 pt"),
                        ("12pt", "12 pt"),
                    ]),
                    false,
                    size.into(),
                ),
                f(
                    "paper",
                    "Paper",
                    by_class(vec![
                        ("a4paper", "A4"),
                        ("letterpaper", "Letter"),
                        ("a5paper", "A5"),
                        ("legalpaper", "Legal"),
                    ]),
                    false,
                    paper.into(),
                ),
                f(
                    "landscape",
                    "Landscape",
                    Input::Toggle,
                    false,
                    has("landscape").to_string(),
                ),
                f(
                    "spacing",
                    "Line spacing",
                    Input::Choice(vec![
                        (
                            "",
                            if journal {
                                "Set by the class"
                            } else {
                                "Single"
                            },
                        ),
                        ("onehalf", "1.5 lines"),
                        ("double", "Double"),
                    ]),
                    false,
                    pagelayout::spacing(src),
                ),
                f(
                    "title",
                    "Title",
                    Input::Text,
                    false,
                    pagelayout::meta(src, "title"),
                ),
                f(
                    "author",
                    "Author",
                    Input::Text,
                    false,
                    pagelayout::meta(src, "author"),
                ),
                f(
                    "date",
                    "Date (none for no date)",
                    Input::Text,
                    false,
                    pagelayout::meta(src, "date"),
                ),
                f(
                    "headings",
                    "Headings",
                    Input::Choice(vec![
                        ("", "As the class sets them"),
                        ("sans", "Sans-serif"),
                        ("smallcaps", "Small capitals"),
                        ("centered", "Centered"),
                        ("sans-centered", "Sans-serif, centered"),
                    ]),
                    false,
                    pagelayout::headings(src),
                ),
                f(
                    "parskip",
                    "Between paragraphs",
                    Input::Text,
                    false,
                    pagelayout::parskip(src),
                ),
                f(
                    "pagenumber",
                    "Page number",
                    match number {
                        "" => by_class(NUMBERS.to_vec()),
                        _ => Input::Choice(NUMBERS.to_vec()),
                    },
                    false,
                    number.into(),
                ),
                f("header", "Header", Input::Text, false, hf.header),
                f("footer", "Footer", Input::Text, false, hf.footer),
                f(
                    "margin",
                    "All sides",
                    Input::Text,
                    false,
                    geometry_opt(src, "margin").unwrap_or_default(),
                ),
                f("top", "Top", Input::Text, false, side("top")),
                f("bottom", "Bottom", Input::Text, false, side("bottom")),
                f("left", "Left", Input::Text, false, side("left")),
                f("right", "Right", Input::Text, false, side("right")),
                f(
                    "twoside",
                    "Two-sided",
                    Input::Toggle,
                    true,
                    has("twoside").to_string(),
                ),
                f(
                    "twocolumn",
                    "Two columns",
                    Input::Toggle,
                    true,
                    has("twocolumn").to_string(),
                ),
            ];
            let margins = super::preamble::sets_margins(src).is_none();
            // (a template's own class has no use for LaTeX's options, unless one is there already)
            let options = !journal || super::preamble::takes_options(src);
            out.retain(|f| match f.key {
                "margin" | "top" | "bottom" | "left" | "right" => margins,
                "fontsize" => options || !size.is_empty(),
                "paper" => options || !paper.is_empty(),
                "landscape" => !journal || has("landscape"),
                "twoside" => !journal || has("twoside") || has("oneside"),
                "twocolumn" => !journal || has("twocolumn") || has("onecolumn"),
                // (one field for several would change the last alone)
                "author" => pagelayout::authors(src) < 2,
                _ => true,
            });
            out
        }
    }
}

fn equation_env(src: &str, el: &Element) -> (String, bool) {
    let t = &src[el.range.clone()];
    if t.starts_with("\\[") || t.starts_with("$$") {
        return ("equation".into(), true);
    }
    let name = t
        .strip_prefix("\\begin{")
        .and_then(|r| r.split('}').next())
        .unwrap_or("equation");
    if name == "displaymath" {
        return ("equation".into(), true);
    }
    (name.trim_end_matches('*').to_string(), name.ends_with('*'))
}

/// The environments an equation's body can be in: `&` needs align, `\\\\` more than one line.
fn equation_choices(src: &str, el: &Element, now: &str) -> Vec<(&'static str, &'static str)> {
    let t = &src[el.range.clone()];
    let amp = t.match_indices('&').any(|(i, _)| !t[..i].ends_with('\\'));
    let lines = t.contains("\\\\");
    EQUATIONS
        .iter()
        .filter(|(e, _)| {
            *e == now
                || match *e {
                    "align" => true,
                    "equation" => !amp && !lines,
                    _ => !amp,
                }
        })
        .copied()
        .collect()
}

/// The heading command a heading element starts with (`section` for `\\section*{…}`).
fn heading_level(src: &str, el: &Element) -> Option<&'static str> {
    let t = src[el.range.clone()].strip_prefix('\\')?;
    HEADINGS.iter().map(|(h, _)| *h).find(|h| {
        t.strip_prefix(h)
            .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphabetic()))
    })
}

/// Where a heading's command ends (after its title's `}`).
fn heading_end(src: &str, el: &Element) -> Option<usize> {
    find_cmd(src, el.range.clone(), heading_level(src, el)?).map(|c| c.end)
}

/// A heading's `\label{…}` right after it (on its line or the next): its range and text.
fn label_after(src: &str, el: &Element) -> Option<(Range<usize>, String)> {
    let end = heading_end(src, el)?;
    let after = &src[end..];
    let ws = after.len() - after.trim_start().len();
    let at = end + ws;
    let line_end = src[at..].find('\n').map_or(src.len(), |i| at + i);
    let c = find_cmd(src, at..line_end, "label").filter(|c| c.start == at)?;
    Some((c.start..c.end, src[c.arg?].to_string()))
}

/// A heading's label, and where one would go.
pub(super) fn heading_label(src: &str, el: &Element) -> (Option<String>, Option<usize>) {
    (label_after(src, el).map(|l| l.1), heading_end(src, el))
}

/// The value of option `key` of the `geometry` package, when the preamble loads it with one.
fn geometry_opt(src: &str, key: &str) -> Option<String> {
    let begin = super::preamble::begin_document(src).unwrap_or(src.len());
    let mut from = 0;
    while let Some(c) = find_cmd(src, from..begin, "usepackage") {
        if c.arg
            .as_ref()
            .is_some_and(|a| src[a.clone()].trim() == "geometry")
        {
            let opts = parse_opts(&src[c.opts?]);
            return opts
                .into_iter()
                .find(|(k, _)| k == key)
                .and_then(|(_, v)| v);
        }
        from = c.end;
    }
    None
}

// --- setting a field ---

/// A TeX length: `2cm`, `.5in`, `0.8\linewidth`, `\textwidth`.
/// The fields that take a length.
const LENGTHS: [&str; 7] = [
    "height", "margin", "top", "bottom", "left", "right", "parskip",
];

/// `v` with the unit in use when it is a number for a field that takes a length: that of the
/// field, of another margin, or the paper's.
fn with_unit(src: &str, el: &Element, key: &str, v: &str) -> String {
    if !LENGTHS.contains(&key) || v.parse::<f64>().is_err() {
        return v.into();
    }
    let unit = |v: String| {
        let at = v.find(|c: char| c.is_ascii_alphabetic() || c == '\\')?;
        Some(v[at..].to_string())
    };
    let used = match key {
        "height" => graphics(src, el)
            .and_then(|g| opt_of(src, &g, key))
            .flatten(),
        "parskip" => Some(pagelayout::parskip(src)),
        _ => [key, "margin", "left", "right", "top", "bottom"]
            .iter()
            .find_map(|k| geometry_opt(src, k)),
    };
    let american = || {
        let class = find_cmd(src, 0..src.len(), "documentclass").and_then(|c| c.opts);
        class.is_some_and(|o| {
            ["letterpaper", "legalpaper"]
                .iter()
                .any(|p| src[o.clone()].contains(p))
        })
    };
    let unit = used.and_then(unit).unwrap_or_else(|| match key {
        "parskip" => "pt".into(),
        "height" => "cm".into(),
        _ if american() => "in".into(),
        _ => "cm".into(),
    });
    format!("{v}{unit}")
}

/// What an arrow key makes of the number or length `v` in field `key`: a step of what one sets it
/// by, up or down, or ten.
pub fn step(key: &str, v: &str, steps: f64) -> Option<String> {
    let v = v.trim();
    let end = v.find(|c: char| !(c.is_ascii_digit() || "+-.".contains(c)));
    let (number, unit) = v.split_at(end.unwrap_or(v.len()));
    let by = match (key, unit.trim()) {
        ("width", "" | "%") => 5.0,
        ("scale", "") => 0.1,
        ("angle" | "page" | "start", "") => 1.0,
        (_, "") if key.starts_with("crop_") => 1.0,
        (_, "cm") => 0.1,
        (_, "in") => 0.05,
        (_, "mm" | "pt" | "bp") => 1.0,
        (_, "em" | "ex") => 0.1,
        (_, u) if u.starts_with('\\') => 0.05,
        _ => return None,
    };
    let least = if matches!(key, "angle" | "parskip") {
        f64::MIN
    } else {
        0.0
    };
    let now = number.parse::<f64>().ok()?;
    let next = ((now + by * steps).max(least) * 1000.0).round() / 1000.0;
    let next = format!("{next}{unit}");
    checked(key, &next).filter(|_| next != v)
}

fn is_length(s: &str) -> bool {
    let s = s.trim();
    let num_end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(s.len());
    let (num, unit) = s.split_at(num_end);
    let num_ok = num.is_empty() || num.parse::<f64>().is_ok();
    let unit = unit.trim();
    num_ok
        && ([
            "pt", "mm", "cm", "in", "em", "ex", "bp", "pc", "dd", "cc", "sp",
        ]
        .contains(&unit)
            && !num.is_empty()
            || unit.starts_with('\\')
                && unit.len() > 1
                && unit[1..].chars().all(|c| c.is_ascii_alphabetic()))
}

/// Text typed for TeX (a caption, a short title): its braces must balance; `%`, `#` and `&`
/// (which would end or break the argument) are escaped, and so are `$` when they do not pair
/// up and `_`/`^` outside a formula.
pub fn tex_text(v: &str) -> Option<String> {
    // a backslash at the end would escape the brace that closes the argument
    let trailing = v.chars().rev().take_while(|&c| c == '\\').count();
    if !super::scan::balanced(v) || trailing % 2 == 1 {
        return None;
    }
    let chars: Vec<char> = v.chars().collect();
    let escaped = |i: usize| i > 0 && chars[i - 1] == '\\';
    let dollars = (0..chars.len())
        .filter(|&i| chars[i] == '$' && !escaped(i))
        .count();
    let mut out = String::new();
    let mut math = false;
    for (i, &c) in chars.iter().enumerate() {
        let plain = !escaped(i);
        match c {
            '%' | '#' | '&' if plain => out.push('\\'),
            '$' if plain && dollars % 2 == 1 => out.push('\\'),
            '$' if plain => math = !math,
            '_' | '^' if plain && !math => out.push('\\'),
            _ => {}
        }
        out.push(c);
        if (c == '_' || c == '^') && plain && !math {
            // \^ takes an argument: give it an empty one
            if c == '^' {
                out.push_str("{}");
            }
        }
    }
    Some(out)
}

/// What field `key` may be set to from what was typed (`v`, trimmed); None: it cannot.
fn checked(key: &str, v: &str) -> Option<String> {
    if v.is_empty() {
        return Some(String::new());
    }
    let number = |v: &str| v.parse::<f64>().is_ok_and(f64::is_finite);
    let ok = match key {
        "width" => number(v.trim_end_matches('%').trim()) || is_length(v),
        "scale" | "angle" => number(v),
        "crop_l" | "crop_b" | "crop_r" | "crop_t" => {
            v.parse::<f64>().is_ok_and(|n| (0.0..=90.0).contains(&n))
        }
        "page" | "start" => v.parse::<u32>().is_ok(),
        // (a number alone gets a unit)
        _ if LENGTHS.contains(&key) => number(v) || is_length(v),
        "trim" => {
            let parts: Vec<&str> = v.split_whitespace().collect();
            parts.len() == 4 && parts.iter().all(|p| number(p) || is_length(p))
        }
        // (H is no hint to LaTeX like the others: it stands alone)
        "placement" => v == "H" || v.chars().all(|c| "htbp!".contains(c)),
        "label" => super::academic::valid_key(v),
        "file" => !v.contains(['{', '}', '%', '#', '\\']),
        "caption" | "short" | "label-format" | "header" | "footer" | "title" | "author"
        | "date" => {
            return tex_text(v);
        }
        _ => true,
    };
    ok.then(|| v.to_string())
}

/// Why `value` cannot go into field `key` of an element of `kind`, for the sidebar to say; None
/// when it can.
pub fn hint(kind: Kind, key: &str, value: &str) -> Option<&'static str> {
    let key = if kind == Kind::List && key == "label" {
        "label-format"
    } else {
        key
    };
    checked(key, value.trim()).is_none().then_some(match key {
        "width" => "A percentage of the line, or a length like 6cm",
        "scale" | "angle" => "A number",
        "crop_l" | "crop_b" | "crop_r" | "crop_t" => {
            "A number from 0 to 90 (percent of the picture)"
        }
        "page" | "start" => "A whole number",
        _ if LENGTHS.contains(&key) => "A length like 2cm, 1in or 0.5\\textheight",
        "trim" => "Four lengths: left bottom right top",
        "placement" => "Letters from h t b p !, or H alone",
        "label" => "No \\ { } # % ~ $ & ^ or commas",
        "file" => "No { } % # or \\",
        _ => "Braces { } must pair up, and no \\ at the end",
    })
}

/// The edit that gives field `key` of `el` the value `value` (empty: none / off), or None when
/// there is nothing to change or the value cannot go into the TeX.
pub fn set(src: &str, el: &Element, key: &str, value: &str) -> Option<Change> {
    let checked_key = if el.kind == Kind::List && key == "label" {
        "label-format"
    } else {
        key
    };
    let v = &checked(checked_key, value.trim())?;
    let v = &with_unit(src, el, key, v);
    let v = v.as_str();
    // a float whose head is not finished is left alone
    if matches!(el.kind, Kind::Figure | Kind::Table) && (key != "lines" || is_float(src, el)) {
        env_head(src, el).filter(|_| el.kind == Kind::Figure || is_float(src, el))?;
    }
    match (el.kind, key) {
        (Kind::Figure | Kind::Image, "file") => {
            let g = graphics(src, el)?;
            change(g.arg?, v)
        }
        (Kind::Figure | Kind::Image, "width") => {
            let val = if v.is_empty() {
                None
            } else if let Ok(p) = v.trim_end_matches('%').trim().parse::<f64>() {
                // 33.3 is 0.333, not 0.33299999999999996, and 100 the line itself
                let part = Some(trim_zeros(p / 100.0)).filter(|p| p != "1");
                Some(format!("{}\\linewidth", part.unwrap_or_default()))
            } else {
                Some(v.to_string())
            };
            set_graphics_opt(src, el, "width", val)
        }
        (Kind::Figure | Kind::Image, "crop_l" | "crop_b" | "crop_r" | "crop_t") => {
            set_crop(src, el, key, v)
        }
        (Kind::Figure | Kind::Image, "keepaspectratio" | "clip") => {
            set_graphics_opt(src, el, key, (v == "true").then(String::new))
        }
        (Kind::Figure | Kind::Image, "height" | "scale" | "angle" | "trim" | "page") => {
            set_graphics_opt(src, el, key, (!v.is_empty()).then(|| v.to_string()))
        }
        (Kind::Figure, "wrap") => set_wrap(src, el, v),
        (Kind::Figure, "align") => {
            let decl = match v {
                "center" => "\\centering",
                "right" => "\\raggedleft",
                _ => "\\raggedright",
            };
            let r = el.range.clone();
            for old in ["\\centering", "\\raggedleft", "\\raggedright"] {
                if let Some(i) = src[r.clone()].find(old) {
                    let at = r.start + i;
                    return change(at..at + old.len(), decl);
                }
            }
            let (_, _, end) = env_head(src, el)?;
            change(end..end, format!("\n  {decl}"))
        }
        (Kind::Figure | Kind::Table, "span") => {
            let (env, opts, end) = env_head(src, el)?;
            let now = spans(src, el)?;
            if now == v || !SPANS.iter().any(|(s, _)| *s == v) {
                return None;
            }
            let name = env.trim_end_matches('*');
            let star = if v == "both" { "*" } else { "" };
            // (one over both columns cannot go where it is in the text)
            let place = opts.map(|o| match v {
                "both" => src[o].replace(['h', 'H'], ""),
                _ => src[o].to_string(),
            });
            let place = place.filter(|p| !p.trim_matches('!').is_empty());
            let place = place.map_or(String::new(), |p| format!("[{p}]"));
            let t = &src[el.range.clone()];
            let close = t.rfind(&format!("\\end{{{env}}}"))?;
            let body = &src[end..el.range.start + close];
            let rest = &t[close + "\\end{}".len() + env.len()..];
            let text = format!("\\begin{{{name}{star}}}{place}{body}\\end{{{name}{star}}}{rest}");
            change(el.range.clone(), text)
        }
        (Kind::Table, "lines") => {
            let t = table::find(src, el.range.clone())?;
            let class = lines_class(src, &t);
            if lines_now(src, &t) == v || !table::LINES.iter().any(|(l, _)| *l == v) {
                return None;
            }
            let journal = v == "journal";
            let mut changes = t.set_lines(src, v, &class.tables.rules)?;
            if let Some(env) = class.tables.within {
                match t.within(src, env) {
                    Some(around) if !journal => changes.extend(around.map(|range| table::Change {
                        range,
                        text: String::new(),
                    })),
                    None if journal => {
                        let all = t.whole(src)?;
                        let put = |at, text| table::Change {
                            range: at..at,
                            text,
                        };
                        changes.push(put(all.start, format!("\\begin{{{env}}}\n  ")));
                        changes.push(put(all.end, format!("\n  \\end{{{env}}}")));
                    }
                    _ => {}
                }
            }
            let from = changes.iter().map(|c| c.range.start).min()?;
            let to = changes.iter().map(|c| c.range.end).max()?;
            let left = src.len() - to;
            let new = table::apply(src, changes);
            Some(Change {
                range: from..to,
                text: new[from..new.len() - left].to_string(),
                packages: match journal {
                    true => class.table_packages().to_vec(),
                    false => vec![],
                },
            })
        }
        (Kind::Table, "caption_at") => move_caption(src, el, v == "above"),
        (Kind::Figure | Kind::Table, "caption") => set_cmd_arg(src, el, "caption", v),
        (Kind::Figure | Kind::Table | Kind::Equation, "label") => set_cmd_arg(src, el, "label", v),
        (Kind::Figure | Kind::Table, "placement") => {
            let (_, opts, end) = env_head(src, el)?;
            match (opts, v.is_empty()) {
                (Some(o), true) => change(o.start - 1..o.end + 1, ""),
                (Some(o), false) => change(o, v),
                (None, false) => {
                    let name_end = end;
                    change(name_end..name_end, format!("[{v}]"))
                }
                (None, true) => None,
            }
            .map(|c| Change {
                // floatrow has an H of its own, and does not go with float
                packages: match v == "H" && !super::preamble::loads(src, "floatrow") {
                    true => vec!["float"],
                    false => vec![],
                },
                ..c
            })
        }
        (Kind::Heading, "level") => {
            let old = heading_level(src, el)?;
            let at = el.range.start + 1;
            change(at..at + old.len(), v)
        }
        (Kind::Heading, "numbered") => {
            let h = heading_level(src, el)?;
            let at = el.range.start + 1 + h.len();
            let starred = src[at..].starts_with('*');
            match (v == "true", starred) {
                (true, true) => change(at..at + 1, ""),
                // a starred heading takes no [short title]
                (false, false) => match find_cmd(src, el.range.clone(), h)?.opts {
                    Some(o) => change(at..o.end + 1, "*"),
                    None => change(at..at, "*"),
                },
                _ => None,
            }
        }
        (Kind::Heading, "short") => {
            let h = heading_level(src, el)?;
            if src[el.range.start + 1 + h.len()..].starts_with('*') {
                return None;
            }
            let cmd = find_cmd(src, el.range.clone(), h)?;
            match (cmd.opts, v.is_empty()) {
                (Some(o), true) => change(o.start - 1..o.end + 1, ""),
                (Some(o), false) => change(o, v),
                (None, false) => change(cmd.after_name..cmd.after_name, format!("[{v}]")),
                (None, true) => None,
            }
        }
        (Kind::Heading, "label") => match (label_after(src, el), v.is_empty()) {
            (Some((r, _)), true) => {
                let start = src[..r.start].trim_end().len();
                change(start..r.end, "")
            }
            (Some((r, _)), false) => change(r, format!("\\label{{{v}}}")),
            (None, false) => {
                let at = heading_end(src, el)?;
                change(at..at, format!("\\label{{{v}}}"))
            }
            (None, true) => None,
        },
        (Kind::Equation, "numbered") => {
            let (env, starred) = equation_env(src, el);
            set_equation_env(src, el, &env, v != "true" || (v.is_empty() && starred))
        }
        (Kind::Equation, "env") => {
            let (_, starred) = equation_env(src, el);
            set_equation_env(src, el, v, starred)
        }
        (Kind::List, "env") => change(el.range.clone(), list_as(src, el, v)?),
        (Kind::List, "label" | "start" | "nosep") => {
            let (_, opts, end) = env_head(src, el)?;
            edit_opts(src, opts, end, vec!["enumitem"], |list| {
                list.retain(|(k, _)| k != key);
                match key {
                    "nosep" if v == "true" => list.push(("nosep".into(), None)),
                    "nosep" => {}
                    _ if !v.is_empty() => list.push((key.to_string(), Some(v.to_string()))),
                    _ => {}
                }
            })
        }
        (Kind::Document, "class") => {
            let c = find_cmd(src, 0..src.len(), "documentclass")?;
            change(c.arg?, v)
        }
        (Kind::Document, "fontsize" | "paper" | "landscape" | "twoside" | "twocolumn") => {
            let c = find_cmd(src, 0..src.len(), "documentclass")?;
            let group: &[&str] = match key {
                "fontsize" => &["10pt", "11pt", "12pt"],
                "paper" => &["a4paper", "letterpaper", "a5paper", "legalpaper"],
                "landscape" => &["landscape"],
                "twoside" => &["twoside", "oneside"],
                _ => &["twocolumn", "onecolumn"],
            };
            edit_opts(src, c.opts, c.after_name, vec![], |opts| {
                opts.retain(|(k, _)| !group.contains(&k.as_str()));
                match key {
                    "landscape" | "twoside" | "twocolumn" if v == "true" => {
                        opts.push((key.to_string(), None))
                    }
                    "landscape" | "twoside" | "twocolumn" => {}
                    _ if v.is_empty() => {}
                    _ => opts.push((v.to_string(), None)),
                }
            })
        }
        (Kind::Document, "margin" | "top" | "bottom" | "left" | "right") => {
            if super::preamble::sets_margins(src).is_some() {
                return None;
            }
            set_geometry(src, key, v)
        }
        (Kind::Document, "spacing") => pagelayout::set_spacing(src, v),
        (Kind::Document, "headings") => pagelayout::set_headings(src, v),
        (Kind::Document, "title" | "author" | "date") => pagelayout::set_meta(src, key, v),
        (Kind::Document, "parskip") => pagelayout::set_parskip(src, v),
        (Kind::Document, "pagenumber" | "header" | "footer") => {
            pagelayout::set_head_foot(src, key, v)
        }
        _ => None,
    }
}

/// The list `el` as one of kind `v`.
pub(super) fn list_as(src: &str, el: &Element, v: &str) -> Option<String> {
    let (env, opts, _) = env_head(src, el)?;
    let t = &src[el.range.clone()];
    let body_start = "\\begin{".len() + env.len() + 1;
    let close = format!("\\end{{{env}}}");
    let body_end = t.rfind(&close)?;
    // what numbers or marks the items does not go with another kind of list: \alph* in
    // bullets is an error, and a bullet in place of the numbers hides them
    let (from, options) = match opts {
        Some(o) if env != v && (env == "enumerate" || v == "enumerate") => {
            let all = parse_opts(&src[o.clone()]);
            let kept = |(k, value): &&(String, Option<String>)| {
                let short = value.is_none()
                    && (k.len() == 1 || !k.chars().all(|c| c.is_ascii_alphabetic()));
                let its = ["label", "label*", "start", "ref", "resume", "widest"];
                !short && !its.contains(&k.as_str())
            };
            let kept: Vec<_> = all.iter().filter(kept).cloned().collect();
            let text = match kept.len() {
                0 => String::new(),
                n if n == all.len() => src[o.start - 1..=o.end].to_string(),
                _ => format!("[{}]", render_opts(&kept)),
            };
            (o.end + 1 - el.range.start, text)
        }
        _ => (body_start, String::new()),
    };
    let body = &t[from..body_end];
    let text = format!("\\begin{{{v}}}{options}{body}\\end{{{v}}}");
    let rest = &t[body_end + close.len()..];
    Some(format!("{text}{rest}"))
}

/// `\name{…}` in `el` made to hold `v`: inserted after the figure's graphics (or the
/// environment's first line) when missing; removed when `v` is empty.
fn set_cmd_arg(src: &str, el: &Element, name: &str, v: &str) -> Option<Change> {
    match (find_cmd(src, el.range.clone(), name), v.is_empty()) {
        (Some(c), true) => {
            // the whole line it is on, when it is alone there
            let line = src[..c.start].rfind('\n').map_or(0, |i| i + 1);
            let rest = src[c.end..].split('\n').next().unwrap_or("");
            if line > 0 && src[line..c.start].trim().is_empty() && rest.trim().is_empty() {
                return change(line - 1..c.end, "");
            }
            // as it was before this put it there
            const PUT: &str = "\n  ";
            if src[..c.start].ends_with(PUT)
                && let Some(arg) = c.arg.clone()
            {
                let put = c.start - PUT.len()..c.end;
                let was = format!("{}{}", &src[..put.start], &src[put.end..]);
                let el = Element {
                    kind: el.kind,
                    range: el.range.start..el.range.end - put.len(),
                };
                let again = set_cmd_arg(&was, &el, name, &src[arg]);
                if again.is_some_and(|a| {
                    a.range == (put.start..put.start) && a.text == src[put.clone()]
                }) {
                    return change(put, "");
                }
            }
            let apart = super::caret::apart(&src[..c.start], &src[c.end..]);
            change(c.start..c.end, apart)
        }
        (Some(c), false) => change(c.arg?, v),
        (None, false) => {
            let r = el.range.clone();
            let head = || env_head(src, el).map(|(_, _, e)| e);
            let content = shown_end(src, head().unwrap_or(r.start)..r.end);
            // a label follows the caption (\ref numbers what came before it); a caption goes in
            // before a label already there
            let label = find_cmd(src, r.clone(), "label");
            let after = match (name, label) {
                ("label", _) => find_cmd(src, r.clone(), "caption")
                    .map(|c| c.end)
                    .or(content)
                    .or_else(head),
                (_, Some(l)) => {
                    // (in the float, whose head the label may be on the line of)
                    let line = src[..l.start].rfind('\n').unwrap_or(l.start);
                    let line = line.max(head().unwrap_or(r.start));
                    return change(line..line, format!("\n  \\{name}{{{v}}}"));
                }
                _ => content.or_else(head),
            }
            .or_else(|| src[r.clone()].find('\n').map(|i| r.start + i))?;
            change(after..after, format!("\n  \\{name}{{{v}}}"))
        }
        (None, true) => None,
    }
}

/// Environments a caption may be in as it may be outside them.
const OPEN_ENVS: [&str; 6] = [
    "center",
    "flushleft",
    "flushright",
    "threeparttable",
    "ThreePartTable",
    "measuredfigure",
];
/// Environments of text as it stands.
const VERBATIM: [&str; 6] = [
    "verbatim",
    "verbatim*",
    "Verbatim",
    "lstlisting",
    "minted",
    "comment",
];

/// Where the line ends (`\\*[2pt]`, `\newline`) that `within` begins with end; None when it begins
/// with none.
fn line_ends(src: &str, within: Range<usize>) -> Option<usize> {
    let mut end = None;
    loop {
        let at = blanks(src, end.unwrap_or(within.start)..within.end);
        let rest = &src[at..within.end];
        let name = ["\\\\", "\\newline", "\\linebreak"]
            .into_iter()
            .find(|n| rest.starts_with(n));
        let Some(name) = name else { return end };
        let after = &rest[name.len()..];
        if name != "\\\\" && after.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return end;
        }
        let mut to = at + name.len();
        to += usize::from(name == "\\\\" && after.starts_with('*'));
        // (its option is a length or a number)
        if name != "\\newline" {
            let option = blanks(src, to..within.end);
            let close = src[option..within.end].strip_prefix('[').and_then(|o| {
                o.find(|c: char| !c.is_ascii_alphanumeric() && !" .-+\\".contains(c))
                    .filter(|n| o[*n..].starts_with(']'))
            });
            to = close.map_or(to, |n| option + n + 2);
        }
        end = Some(to);
    }
}

/// Where what an `\iffalse` before `within` leaves out ends: its `\else` or its `\fi`.
fn false_end(src: &str, within: Range<usize>) -> usize {
    let s = src.as_bytes();
    let (mut depth, mut i) = (0, within.start);
    while i < within.end {
        match s[i] {
            b'%' => i += src[i..within.end].find('\n').unwrap_or(within.end - i),
            b'\\' => {
                let rest = &src[i + 1..within.end];
                let after = rest.trim_start_matches(|c: char| c.is_ascii_alphabetic());
                let name = &rest[..rest.len() - after.len()];
                i += 1 + name.len().max(1);
                match name {
                    "fi" | "else" if depth == 0 => return i,
                    "fi" => depth -= 1,
                    // (\iff is a sign)
                    _ if name.starts_with("if") && name != "iff" => depth += 1,
                    _ => {}
                }
            }
            _ => i += 1,
        }
    }
    within.end
}

/// Where what the float's text `within` shows ends: its pictures and tables, the groups and
/// environments they are in, and the boxes after them in their row. None when it shows none.
/// Read once, however long it is.
fn shown_end(src: &str, within: Range<usize>) -> Option<usize> {
    let s = src.as_bytes();
    // the groups (true) and environments that are open
    let mut open: Vec<bool> = vec![];
    // where it ends, and where the last picture does, which may be in what is never closed
    let (mut end, mut last) = (None, None);
    // what is open shows something; what comes is in the row of what was shown
    let (mut shows, mut row) = (false, false);
    let (mut i, mut line_is_blank, mut literal_from) = (within.start, false, 0);
    let mut unfinished = false;
    while i < within.end {
        let c = s[i];
        let at = i;
        i += 1;
        match c {
            b'\n' => {
                row &= !line_is_blank;
                line_is_blank = true;
                continue;
            }
            b' ' | b'\t' => continue,
            b'%' => {
                i = src[at..].find('\n').map_or(within.end, |n| at + n + 1);
                line_is_blank = true;
                continue;
            }
            b'{' => open.push(true),
            b'}' if open.last() == Some(&true) => {
                open.pop();
            }
            b'\\' => {
                let rest = &src[i..within.end];
                let name = rest.len()
                    - rest
                        .trim_start_matches(|c: char| c.is_ascii_alphabetic())
                        .len();
                let name = &rest[..name];
                i += name.len().max(usize::from(!rest.is_empty()));
                if at >= literal_from {
                    match super::preamble::literal_end(src, at) {
                        Some(Some(to)) => i = to,
                        Some(None) => {
                            literal_from = src[at..].find('\n').map_or(src.len(), |n| at + n)
                        }
                        None => {}
                    }
                }
                let env = || {
                    let env = rest[name.len()..].strip_prefix('{')?;
                    let n = env.find(|c: char| !c.is_alphanumeric() && c != '*')?;
                    env[n..].starts_with('}').then_some(&env[..n])
                };
                match name {
                    "includegraphics" | "adjincludegraphics" => {
                        // (one that is not finished is read for its end but once)
                        let whole = if unfinished { None } else { cmd_at(src, at, i) };
                        unfinished |= whole.is_none();
                        shows = true;
                        i = whole.as_ref().map_or(i, |c| c.end).min(within.end);
                        last = Some(i);
                        if open.is_empty() && whole.is_some() {
                            (end, shows, row) = (last, false, true);
                        }
                    }
                    "parbox" if row && open.is_empty() => shows = true,
                    "par" | "caption" | "label" if open.is_empty() => row = false,
                    // (a row's end is in it: after a caption there is no line to end)
                    "" | "newline" | "linebreak" if row && open.is_empty() => {
                        if let Some(to) = line_ends(src, at..within.end) {
                            (i, end, row) = (to, Some(to), false);
                        }
                    }
                    "iffalse" => i = false_end(src, i..within.end),
                    "begin" | "end" => {
                        let Some(env) = env() else { continue };
                        i += env.len() + 2;
                        if OPEN_ENVS.contains(&env) {
                            row = false;
                        } else if name == "end" {
                            // (the float's own)
                            if open.is_empty() {
                                break;
                            }
                            if open.last() == Some(&false) {
                                open.pop();
                            }
                        } else if VERBATIM.contains(&env) {
                            let close = format!("\\end{{{env}}}");
                            i = src[i..within.end]
                                .find(&close)
                                .map_or(within.end, |n| i + n + close.len());
                        } else {
                            let box_ = row && open.is_empty() && env == "minipage";
                            shows |=
                                box_ || env.starts_with("tabular") || env.starts_with("longtable");
                            open.push(false);
                        }
                    }
                    _ => {}
                }
                line_is_blank = false;
                if name != "end" {
                    continue;
                }
            }
            _ => {}
        }
        line_is_blank = false;
        if matches!(c, b'}' | b'\\') && shows && open.is_empty() {
            // (`\parbox{3cm}{…}`, `\stackunder{…}{…}`: another group is the same command's)
            let next = blanks(src, i.min(within.end)..within.end);
            if s.get(next) == Some(&b'{') && next < within.end {
                continue;
            }
            (end, shows, row) = (Some(i.min(within.end)), false, true);
        }
    }
    end.or(last)
}

fn set_graphics_opt(src: &str, el: &Element, key: &str, value: Option<String>) -> Option<Change> {
    let g = graphics(src, el)?;
    edit_opts(src, g.opts, g.after_name, vec!["graphicx"], |opts| {
        let at = opts.iter().position(|(k, _)| k == key);
        match (at, value) {
            (Some(i), Some(v)) => opts[i].1 = (!v.is_empty()).then_some(v),
            (None, Some(v)) => opts.push((key.to_string(), (!v.is_empty()).then_some(v))),
            (Some(i), None) => {
                opts.remove(i);
            }
            (None, None) => {}
        }
    })
}

/// An equation as `env` (numbered unless `starred`), keeping its body; `\[…\]` and `$$…$$` turn
/// into an environment when numbered or given a name.
fn set_equation_env(src: &str, el: &Element, env: &str, starred: bool) -> Option<Change> {
    let t = &src[el.range.clone()];
    let body = if let Some(b) = t.strip_prefix("\\[").and_then(|r| r.strip_suffix("\\]")) {
        b
    } else if let Some(b) = t.strip_prefix("$$").and_then(|r| r.strip_suffix("$$")) {
        b
    } else {
        let name = t.strip_prefix("\\begin{")?.split('}').next()?;
        let inner = &t["\\begin{".len() + name.len() + 1..];
        let inner = inner.strip_suffix(&format!("\\end{{{name}}}"))?;
        // alignat's {columns} belongs to it alone
        match inner
            .strip_prefix('{')
            .filter(|_| name.starts_with("alignat"))
        {
            Some(r) => r.split_once('}').map_or(inner, |(_, b)| b),
            None => inner,
        }
    };
    if !equation_choices(src, el, "").iter().any(|(e, _)| *e == env)
        && !t.contains(&format!("{{{env}"))
    {
        return None;
    }
    let name = if starred {
        format!("{env}*")
    } else {
        env.to_string()
    };
    // equation* is amsmath's too
    let packages = if env == "equation" && !starred {
        vec![]
    } else {
        vec!["amsmath"]
    };
    let display =
        t.starts_with("\\[") || t.starts_with("$$") || t.starts_with("\\begin{displaymath}");
    let text = if env == "equation" && starred && display {
        // unnumbered and already a display: keep it
        return None;
    } else {
        format!("\\begin{{{name}}}{body}\\end{{{name}}}")
    };
    Some(Change {
        range: el.range.clone(),
        text,
        packages,
    })
}

/// Option `key` (a margin, or one side's) of the `geometry` package made `v`: changing its option,
/// or adding the package when `v` is not empty.
fn set_geometry(src: &str, key: &str, v: &str) -> Option<Change> {
    let begin = super::preamble::begin_document(src)?;
    let mut from = 0;
    while let Some(c) = find_cmd(src, from..begin, "usepackage") {
        if c.arg
            .as_ref()
            .is_some_and(|a| src[a.clone()].trim() == "geometry")
        {
            return edit_opts(src, c.opts, c.after_name, vec![], |opts| {
                opts.retain(|(k, _)| k != key);
                // the margin of all sides before those of one, which it would set too
                let at = if key == "margin" { 0 } else { opts.len() };
                if !v.is_empty() {
                    opts.insert(at, (key.into(), Some(v.to_string())));
                }
            });
        }
        from = c.end;
    }
    if v.is_empty() {
        return None;
    }
    let (at, _) = add_package(src, "geometry")?;
    change(at..at, format!("\\usepackage[{key}={v}]{{geometry}}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(src: &str, c: Change) -> String {
        let mut s = src.to_string();
        s.replace_range(c.range, &c.text);
        s
    }

    fn value(src: &str, el: &Element, key: &str) -> String {
        fields(src, el)
            .into_iter()
            .find(|f| f.key == key)
            .unwrap()
            .value
    }

    const FIG: &str = "\\begin{figure}[h]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{cat.png}\n  \\caption{A cat}\n\\end{figure}";

    #[test]
    fn a_journal_sets_its_page_by_itself() {
        let doc = |class: &str, front: &str| {
            format!(
                "\\documentclass{class}\n\\begin{{document}}\n{front}\\maketitle\nx\n\\end{{document}}"
            )
        };
        let front = "\\title{Heat}\n\\author{A}\n\\author{B}\n";
        let s = doc("[conference]{IEEEtran}", front);
        let el = element_at(&s, None, 0);
        for key in ["margin", "top", "landscape", "twocolumn", "author"] {
            assert!(!fields(&s, &el).iter().any(|f| f.key == key), "{key}");
        }
        for (key, now) in [
            ("fontsize", ""),
            ("paper", ""),
            ("pagenumber", ""),
            ("title", "Heat"),
        ] {
            assert_eq!(value(&s, &el, key), now, "{key}");
        }
        assert_eq!(set(&s, &el, "margin", "2cm"), None);
        // the title where it is, not another in the preamble
        let c = set(&s, &el, "title", "Cold").unwrap();
        assert_eq!(apply(&s, c), s.replace("Heat", "Cold"));
        // its own geometry is its own
        let g = s.replace(
            "\\begin{doc",
            "\\usepackage[margin=1in]{geometry}\n\\begin{doc",
        );
        assert_eq!(value(&g, &el, "margin"), "1in");
        let c = set(&g, &el, "margin", "2").unwrap();
        assert_eq!(apply(&g, c), g.replace("1in", "2in"));
    }

    /// The Lines and the caption's place of a new table in each class: read as the class has them,
    /// changed and put back to the byte.
    #[test]
    fn a_new_tables_lines_and_caption_go_there_and_back() {
        use crate::document::{caret::mark_end, classes, insert};
        for (class, package) in [
            ("article", "booktabs"),
            ("IEEEtran", ""),
            ("revtex4-2", ""),
            ("acmart", "booktabs"),
        ] {
            for rows in [1, 3] {
                let new = insert::table(rows, 2, "tab:1", classes::named(class));
                let new = mark_end(&new).replace(crate::document::caret::MARK, "");
                let head = format!("\\documentclass{{{class}}}\n\\begin{{document}}\n");
                // (an empty first cell, as a change of the lines leaves it)
                let new = new.replace("     &", "    &");
                let doc = format!("{head}{new}\n\\end{{document}}\n");
                let el = |s: &str| {
                    let end = s.find("\\end{table}").unwrap() + "\\end{table}".len();
                    element_at(s, Some(head.len()..end), head.len())
                };
                let go = |s: &str, key: &str, v: &str| {
                    let c = set(s, &el(s), key, v).unwrap();
                    (c.packages.clone(), apply(s, c))
                };
                assert_eq!(value(&doc, &el(&doc), "lines"), "journal", "{class}");
                assert_eq!(value(&doc, &el(&doc), "caption_at"), "above", "{class}");
                assert_eq!(set(&doc, &el(&doc), "caption_at", "above"), None);
                for style in ["all", "none"] {
                    let (_, other) = go(&doc, "lines", style);
                    assert!(!other.contains("ruled"), "{other}");
                    assert_eq!(value(&other, &el(&other), "lines"), style, "{other}");
                    let (packages, back) = go(&other, "lines", "journal");
                    assert_eq!(back, doc, "{class} {style}");
                    assert_eq!(packages.join(""), package, "{class}");
                }
                let (_, below) = go(&doc, "caption_at", "below");
                assert_eq!(value(&below, &el(&below), "caption_at"), "below");
                let under = "\n  \\caption{Table}\n  \\label{tab:1}\n\\end{table}";
                assert!(below.contains(under), "{below}");
                assert!(!below.contains("medskip"), "{below}");
                assert_eq!(go(&below, "caption_at", "above").1, doc, "{class}");
            }
        }
        // lines read as they are: another class's own, and in a chapter, which names none
        let rows = |over: &str, mid: &str, under: &str| {
            format!(
                "\\begin{{table}}\n\\begin{{tabular}}{{l}}{over}\na \\\\{mid}\nb \\\\{under}\n\\end{{tabular}}\n\\end{{table}}"
            )
        };
        let hlines = rows("\\hline", "\\hline", "\\hline");
        let booktabs = rows("\\toprule", "\\midrule", "\\bottomrule");
        let ruled = rows("", "\\hline", "")
            .replace("\\begin{tabular}", "\\begin{ruledtabular}\\begin{tabular}")
            .replace("\\end{tabular}", "\\end{tabular}\\end{ruledtabular}");
        for (head, table, now) in [
            (
                "\\documentclass{IEEEtran}\n\\begin{document}\n",
                &booktabs,
                "journal",
            ),
            (
                "\\documentclass{revtex4-2}\n\\begin{document}\n",
                &booktabs,
                "journal",
            ),
            ("\\documentclass{article}\n\\begin{document}\n", &hlines, ""),
            ("", &hlines, "journal"),
            ("", &ruled, "journal"),
        ] {
            let s = format!("{head}{table}");
            let el = element_at(&s, Some(head.len()..s.len()), head.len());
            assert_eq!(value(&s, &el, "lines"), now, "{s}");
        }
        // a comment beside it takes nothing of the table with it
        let cells = "\\begin{tabular}{l}a\\end{tabular}";
        for (v, from, to) in [
            (
                "below",
                format!("% note\n\\caption{{A}}{cells}\n"),
                format!("% note\n{cells}\n  \\caption{{A}}\n"),
            ),
            (
                "below",
                format!("% note\n\\caption{{A}}\n{cells}\n"),
                format!("% note\n{cells}\n  \\caption{{A}}\n"),
            ),
            (
                "above",
                format!("{cells} % note\n\\caption{{A}}"),
                format!("  \\caption{{A}}\n  \\medskip\n{cells} % note\n"),
            ),
        ] {
            let table = |body: &str| format!("\\begin{{table}}\n{body}\\end{{table}}");
            let s = table(&from);
            let el = element_at(&s, Some(0..s.len()), 0);
            let moved = apply(&s, set(&s, &el, "caption_at", v).unwrap());
            assert_eq!(moved, table(&to));
        }
        // one in a box of its own, or with no table to go by, has no side to choose
        for body in [
            "\\parbox{3cm}{\\caption{A}}\\begin{tabular}{l}a\\end{tabular}",
            "\\begin{minipage}{3cm}\\caption{A}\\end{minipage}\\begin{tabular}{l}a\\end{tabular}",
            "\\caption{A}\\includegraphics{a}",
        ] {
            let s = format!("\\begin{{table}}\n{body}\n\\end{{table}}");
            let el = element_at(&s, Some(0..s.len()), 0);
            assert!(
                !fields(&s, &el).iter().any(|f| f.key == "caption_at"),
                "{s}"
            );
        }
    }

    #[test]
    fn a_number_alone_is_a_length() {
        let doc = |opts: &str| {
            format!("\\documentclass[{opts}]{{article}}\n\\begin{{document}}\nx\n\\end{{document}}")
        };
        for (opts, key, v, now) in [
            ("a4paper", "margin", "2", "2cm"),
            ("letterpaper", "left", "1.5", "1.5in"),
            ("", "parskip", "6", "6pt"),
            ("", "top", "30mm", "30mm"),
        ] {
            let s = doc(opts);
            let el = element_at(&s, None, 0);
            assert_eq!(hint(Kind::Document, key, v), None);
            let new = apply(&s, set(&s, &el, key, v).unwrap());
            assert_eq!(value(&new, &element_at(&new, None, 0), key), now);
        }
        for (key, v, steps, next) in [
            ("margin", "2cm", 1.0, Some("2.1cm")),
            ("margin", "1in", -1.0, Some("0.95in")),
            ("height", "0.5\\textheight", 1.0, Some("0.55\\textheight")),
            ("width", "80", 1.0, Some("85")),
            ("width", "2", -1.0, Some("0")),
            ("angle", "-1", -10.0, Some("-11")),
            ("caption", "2", 1.0, None),
            ("margin", "", 1.0, None),
        ] {
            assert_eq!(step(key, v, steps).as_deref(), next, "{key} {v}");
        }
    }

    #[test]
    fn a_float_goes_over_one_column_or_both() {
        let doc = |class: &str, body: &str| {
            format!("\\documentclass{class}\n\\begin{{document}}\n{body}\n\\end{{document}}")
        };
        for (class, two) in [
            ("{article}", false),
            ("[twocolumn]{article}", true),
            ("[conference]{IEEEtran}", true),
            ("[onecolumn]{IEEEtran}", false),
            ("[aps, reprint]{revtex4-2}", true),
            ("[aps, preprint]{revtex4-2}", false),
            ("[sigconf]{acmart}", true),
        ] {
            assert_eq!(two_columns(&doc(class, "x")), two, "{class}");
        }
        let one = "\\begin{figure}[htbp]\n  \\includegraphics{a}\n\\end{figure}";
        let both = "\\begin{figure*}[tbp]\n  \\includegraphics{a}\n\\end{figure*}";
        let set = |body: &str, key: &str, v: &str| {
            let el = element_at(body, Some(0..body.len()), 5);
            set(body, &el, key, v).map(|c| apply(body, c))
        };
        assert_eq!(set(one, "span", "both").unwrap(), both);
        assert_eq!(set(both, "span", "one").unwrap(), one.replace("[h", "["));
        assert_eq!(set(both, "span", "both"), None);
        let here = "\\begin{table}[H]\nx\n\\end{table}";
        assert_eq!(
            set(here, "span", "both").unwrap(),
            "\\begin{table*}\nx\n\\end{table*}"
        );
        assert_eq!(
            set(one, "width", "100").unwrap(),
            one.replace("cs{", "cs[width=\\linewidth]{")
        );
        assert_eq!(places("htbp", false)[0].1, "Near here");
        assert_eq!(
            places("ht", false)[0],
            ("ht".into(), "Near here (ht)".into())
        );
        assert_eq!(places("tb", false)[0].1, "Top or bottom (tb)");
        assert_eq!(places("t", true).len(), 3);
    }

    #[test]
    fn a_table_without_a_float_has_lines_too() {
        let s = "\\begin{center}\n\\begin{tabular}{|l|}\n\\hline\na \\\\\n\\hline\nb \\\\\n\\hline\n\\end{tabular}\n\\end{center}";
        let el = element_at(s, Some(0..s.len()), 40);
        let got: Vec<_> = fields(s, &el)
            .into_iter()
            .map(|f| (f.key, f.value))
            .collect();
        assert_eq!(
            (el.kind, got),
            (Kind::Table, vec![("lines", "all".to_string())])
        );
        let c = set(s, &el, "lines", "journal").unwrap();
        assert_eq!(c.packages, ["booktabs"]);
        assert_eq!(
            apply(s, c),
            "\\begin{center}\n\\begin{tabular}{l}\n\\toprule\na \\\\\n\\midrule\nb \\\\\n\\bottomrule\n\\end{tabular}\n\\end{center}"
        );
        assert_eq!(set(s, &el, "caption", "x"), None);
    }
    #[test]
    fn a_list_of_another_kind_leaves_its_numbering() {
        let list =
            |head: &str, env: &str| format!("\\begin{{{env}}}{head}\n  \\item one\n\\end{{{env}}}");
        for (from, head, to, kept) in [
            (
                "enumerate",
                "[label=(\\alph*), start=3, nosep]",
                "itemize",
                "[nosep]",
            ),
            ("enumerate", "[label=\\roman*]", "description", ""),
            ("enumerate", "[(a)]", "itemize", ""),
            (
                "enumerate",
                "[nosep,leftmargin=1em]",
                "itemize",
                "[nosep,leftmargin=1em]",
            ),
            ("itemize", "[label=--, nosep]", "enumerate", "[nosep]"),
            ("itemize", "[label=--]", "description", "[label=--]"),
            ("itemize", "", "enumerate", ""),
        ] {
            let s = list(head, from);
            let el = element_at(&s, Some(0..s.len()), 5);
            assert_eq!(apply(&s, set(&s, &el, "env", to).unwrap()), list(kept, to));
        }
    }

    #[test]
    fn exactly_here_brings_its_package() {
        let el = element_at(FIG, Some(0..FIG.len()), 5);
        let c = set(FIG, &el, "placement", "H").unwrap();
        assert_eq!((&*c.text, c.packages), ("H", vec!["float"]));
        assert!(
            set(FIG, &el, "placement", "htb")
                .unwrap()
                .packages
                .is_empty()
        );
        assert!(hint(Kind::Figure, "placement", "Hh").is_some());
        let pre = "\\documentclass{book}\n\\usepackage{floatrow}\n\\begin{document}\n";
        let s = format!("{pre}{FIG}\n\\end{{document}}");
        let el = element_at(&s, Some(pre.len()..pre.len() + FIG.len()), pre.len() + 5);
        assert!(set(&s, &el, "placement", "H").unwrap().packages.is_empty());
    }

    #[test]
    fn the_margin_of_all_sides_leaves_those_of_one() {
        let doc = |opts: &str| {
            format!(
                "\\documentclass{{report}}\n\\usepackage[{opts}]{{geometry}}\n\\begin{{document}}\nx\n\\end{{document}}"
            )
        };
        for (was, key, v, now) in [
            (
                "a4paper, left=3cm",
                "margin",
                "1in",
                "margin=1in, a4paper, left=3cm",
            ),
            (
                "margin=2cm, left=3cm",
                "margin",
                "1in",
                "margin=1in, left=3cm",
            ),
            ("margin=1in", "left", "3cm", "margin=1in, left=3cm"),
        ] {
            let s = doc(was);
            let el = element_at(&s, None, 0);
            assert_eq!(apply(&s, set(&s, &el, key, v).unwrap()), doc(now));
        }
    }

    #[test]
    fn a_figures_fields() {
        let el = element_at(FIG, Some(0..FIG.len()), 5);
        assert_eq!(el.kind, Kind::Figure);
        assert_eq!(value(FIG, &el, "width"), "80");
        assert_eq!(value(FIG, &el, "caption"), "A cat");
        assert_eq!(value(FIG, &el, "align"), "center");
        assert_eq!(value(FIG, &el, "placement"), "h");
        assert_eq!(value(FIG, &el, "file"), "cat.png");
        assert_eq!(value(FIG, &el, "label"), "");
    }

    #[test]
    fn setting_a_figures_fields_touches_only_their_part() {
        let el = element_at(FIG, Some(0..FIG.len()), 5);
        let s = apply(FIG, set(FIG, &el, "width", "50").unwrap());
        assert!(
            s.contains("\\includegraphics[width=0.5\\linewidth]{cat.png}"),
            "{s}"
        );
        let s = apply(FIG, set(FIG, &el, "angle", "90").unwrap());
        assert!(s.contains("[width=0.8\\linewidth, angle=90]"), "{s}");
        let s = apply(FIG, set(FIG, &el, "caption", "A dog").unwrap());
        assert!(s.contains("\\caption{A dog}"));
        let s = apply(FIG, set(FIG, &el, "label", "fig:cat").unwrap());
        assert!(s.contains("\\caption{A cat}\n  \\label{fig:cat}"), "{s}");
        let s = apply(FIG, set(FIG, &el, "align", "right").unwrap());
        assert!(s.contains("\\raggedleft") && !s.contains("\\centering"));
        let s = apply(FIG, set(FIG, &el, "placement", "tbp").unwrap());
        assert!(s.starts_with("\\begin{figure}[tbp]"));
        let s = apply(FIG, set(FIG, &el, "caption", "").unwrap());
        assert!(
            !s.contains("\\caption") && s.contains("cat.png}\n\\end{figure}"),
            "{s:?}"
        );
        let s = apply(FIG, set(FIG, &el, "keepaspectratio", "true").unwrap());
        assert!(s.contains("keepaspectratio]"));
    }

    #[test]
    fn headings_equations_lists() {
        let h = "\\section{Intro}";
        let el = element_at(h, Some(0..h.len()), 3);
        assert_eq!(el.kind, Kind::Heading);
        assert_eq!(value(h, &el, "level"), "section");
        assert_eq!(
            apply(h, set(h, &el, "level", "subsection").unwrap()),
            "\\subsection{Intro}"
        );
        assert_eq!(
            apply(h, set(h, &el, "numbered", "false").unwrap()),
            "\\section*{Intro}"
        );
        assert_eq!(
            apply(h, set(h, &el, "short", "In").unwrap()),
            "\\section[In]{Intro}"
        );
        assert_eq!(
            apply(h, set(h, &el, "label", "sec:intro").unwrap()),
            "\\section{Intro}\\label{sec:intro}"
        );
        // its label is found after the title, inside the block too; non-ASCII after it is fine
        let h2 = "\\section{Intro}\\label{a}\n中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中";
        let el2 = element_at(h2, Some(0..h2.len()), 0);
        let label = fields(h2, &el2)
            .into_iter()
            .find(|f| f.key == "label")
            .unwrap();
        assert_eq!(label.value, "a");
        // unnumbered: its [short title] goes, and none is offered
        let hs = "\\section[In]{Intro}";
        let els = element_at(hs, Some(0..hs.len()), 0);
        assert_eq!(
            apply(hs, set(hs, &els, "numbered", "false").unwrap()),
            "\\section*{Intro}"
        );
        let star = "\\section*{Intro}";
        let elx = element_at(star, Some(0..star.len()), 0);
        assert!(fields(star, &elx).iter().all(|f| f.key != "short"));
        assert_eq!(set(star, &elx, "short", "In"), None);
        let eq = "\\[ E = mc^2 \\]";
        let el = element_at(eq, Some(0..eq.len()), 0);
        assert_eq!(el.kind, Kind::Equation);
        assert_eq!(value(eq, &el, "numbered"), "false");
        assert_eq!(
            apply(eq, set(eq, &el, "numbered", "true").unwrap()),
            "\\begin{equation} E = mc^2 \\end{equation}"
        );
        let al = "\\begin{equation}\nx\n\\end{equation}";
        let el = element_at(al, Some(0..al.len()), 0);
        let c = set(al, &el, "env", "align").unwrap();
        assert_eq!(c.packages, vec!["amsmath"]);
        assert_eq!(apply(al, c), "\\begin{align}\nx\n\\end{align}");
        let l = "\\begin{itemize}\n  \\item a\n\\end{itemize}";
        let el = element_at(l, Some(0..l.len()), l.find('a').unwrap());
        assert_eq!(el.kind, Kind::List);
        assert_eq!(
            apply(l, set(l, &el, "env", "enumerate").unwrap()),
            "\\begin{enumerate}\n  \\item a\n\\end{enumerate}"
        );
        let c = set(l, &el, "nosep", "true").unwrap();
        assert_eq!(c.packages, vec!["enumitem"]);
        assert_eq!(
            apply(l, c),
            "\\begin{itemize}[nosep]\n  \\item a\n\\end{itemize}"
        );
    }

    #[test]
    fn a_class_toggled_off_in_a_comment_is_not_the_class() {
        let d = "%\\documentclass[12pt]{report}\n\\documentclass[a4paper]{article}\n\\begin{document}\nx\n\\end{document}";
        let el = element_at(d, None, 0);
        assert_eq!(el.kind, Kind::Document);
        assert_eq!(value(d, &el, "class"), "article");
        assert_eq!(value(d, &el, "fontsize"), "10pt");
        let s = apply(d, set(d, &el, "fontsize", "11pt").unwrap());
        assert!(
            s.starts_with(
                "%\\documentclass[12pt]{report}\n\\documentclass[a4paper, 11pt]{article}"
            ),
            "{s}"
        );
        assert!(!crate::document::format::heading_levels(d).contains(&"chapter"));
    }

    #[test]
    fn the_document() {
        let d = "\\documentclass[12pt,a4paper]{article}\n\\usepackage{amsmath}\n\\begin{document}\nx\n\\end{document}";
        let el = element_at(d, None, 0);
        assert_eq!(el.kind, Kind::Document);
        assert_eq!(value(d, &el, "fontsize"), "12pt");
        assert_eq!(value(d, &el, "paper"), "a4paper");
        assert_eq!(value(d, &el, "class"), "article");
        let s = apply(d, set(d, &el, "fontsize", "11pt").unwrap());
        assert!(
            s.starts_with("\\documentclass[a4paper, 11pt]{article}"),
            "{s}"
        );
        let s = apply(d, set(d, &el, "margin", "2cm").unwrap());
        assert!(
            s.contains("\\usepackage{amsmath}\n\\usepackage[margin=2cm]{geometry}\n"),
            "{s}"
        );
        let s2 = apply(
            &s,
            set(&s, &element_at(&s, None, 0), "margin", "1in").unwrap(),
        );
        assert!(s2.contains("\\usepackage[margin=1in]{geometry}"));
        assert_eq!(value(&s2, &element_at(&s2, None, 0), "margin"), "1in");
    }

    #[test]
    fn what_cannot_go_in_stays_out() {
        let fig = "\\begin{figure}[h]\n  \\includegraphics[width=0.5\\linewidth]{a.png}\n  \\caption{A}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        // numbers and lengths
        assert_eq!(set(fig, &el, "width", "abc"), None);
        assert_eq!(set(fig, &el, "height", "Sweep text"), None);
        assert_eq!(set(fig, &el, "scale", "x"), None);
        assert_eq!(set(fig, &el, "trim", "1 2 3"), None);
        assert!(set(fig, &el, "trim", "1 2 3cm 4").is_some());
        assert!(apply(fig, set(fig, &el, "height", "2cm").unwrap()).contains("height=2cm"));
        assert!(
            apply(fig, set(fig, &el, "width", "33.3").unwrap()).contains("width=0.333\\linewidth")
        );
        assert_eq!(set(fig, &el, "placement", "here"), None);
        assert_eq!(set(fig, &el, "label", "a#b"), None);
        // TeX text: braces must balance; specials are escaped
        assert_eq!(set(fig, &el, "caption", "\\textbf{x"), None);
        // a backslash ending it would escape the brace that closes the caption
        assert_eq!(set(fig, &el, "caption", "ends with \\"), None);
        assert!(set(fig, &el, "caption", "a line\\\\ break").is_some());
        assert!(
            apply(
                fig,
                set(fig, &el, "caption", "50% & #1 {x} $y_2$ a_b").unwrap()
            )
            .contains("\\caption{50\\% \\& \\#1 {x} $y_2$ a\\_b}")
        );
    }

    #[test]
    fn a_picture_is_cropped_by_percent_and_uncropped() {
        let fig = "\\begin{figure}[h]\n  \\includegraphics[width=0.5\\linewidth]{a.png}\n  \\caption{A}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        assert_eq!(value(fig, &el, "crop_l"), "");
        let c = set(fig, &el, "crop_l", "10").unwrap();
        assert_eq!(c.packages, vec!["adjustbox"]);
        let s = apply(fig, c);
        assert!(
            s.contains("\\adjincludegraphics[width=0.5\\linewidth, trim={{0.1\\width} {0\\height} {0\\width} {0\\height}}, clip]{a.png}"),
            "{s}"
        );
        let el = element_at(&s, Some(0..s.len()), 0);
        assert_eq!(el.kind, Kind::Figure);
        assert_eq!(value(&s, &el, "crop_l"), "10");
        assert_eq!(value(&s, &el, "width"), "50");
        // the other sides add to it
        let s = apply(&s, set(&s, &el, "crop_t", "25.5").unwrap());
        assert!(
            s.contains("trim={{0.1\\width} {0\\height} {0\\width} {0.255\\height}}"),
            "{s}"
        );
        let el = element_at(&s, Some(0..s.len()), 0);
        assert_eq!(value(&s, &el, "crop_t"), "25.5");
        // the picture is still sized by its width alone
        assert_eq!(image_width_percent(&s, &el), Some(50.0));
        // a side taken out; and all of them: the plain command comes back
        let s = apply(&s, set(&s, &el, "crop_l", "").unwrap());
        assert!(
            s.contains("trim={{0\\width} {0\\height} {0\\width} {0.255\\height}}"),
            "{s}"
        );
        // (and an element that is not the text's any more is left alone)
        assert_eq!(set(&s, &el, "crop_t", ""), None);
        let el = element_at(&s, Some(0..s.len()), 0);
        let s = apply(&s, set(&s, &el, "crop_t", "").unwrap());
        assert_eq!(s, fig);
        // nothing left of the picture is refused; so is a crop that is not a number
        let el = element_at(fig, Some(0..fig.len()), 0);
        let s = apply(fig, set(fig, &el, "crop_l", "60").unwrap());
        let el = element_at(&s, Some(0..s.len()), 0);
        assert_eq!(set(&s, &el, "crop_r", "40"), None);
        assert_eq!(set(&s, &el, "crop_b", "x"), None);
        for bad in ["-5", "nan", "inf", "95"] {
            assert_eq!(set(&s, &el, "crop_b", bad), None, "{bad}");
        }
    }

    #[test]
    fn uncropping_keeps_adjustboxs_own_options() {
        let fig = "\\begin{figure}\n  \\adjincludegraphics[max width=5cm, trim={0.1\\width 0\\height 0\\width 0\\height}, clip]{a.png}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        let s = apply(fig, set(fig, &el, "crop_l", "").unwrap());
        assert!(
            s.contains("\\adjincludegraphics[max width=5cm]{a.png}"),
            "{s}"
        );
    }

    #[test]
    fn a_starred_picture_is_cropped_without_its_star() {
        let fig = "\\begin{figure}\n  \\includegraphics*[width=5cm]{a.png}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        let s = apply(fig, set(fig, &el, "crop_l", "10").unwrap());
        assert!(
            s.contains("\\adjincludegraphics[width=5cm, trim={{0.1\\width} {0\\height} {0\\width} {0\\height}}, clip]{a.png}"),
            "{s}"
        );
    }

    #[test]
    fn a_crop_written_without_inner_braces_is_read_and_rewritten() {
        // (what was written before: TeX runs those values together; the next edit braces them)
        let old = "\\begin{figure}\n  \\adjincludegraphics[trim={0.1\\width 0\\height 0\\width 0.255\\height}, clip]{a.png}\n\\end{figure}";
        let el = element_at(old, Some(0..old.len()), 0);
        assert_eq!(value(old, &el, "crop_l"), "10");
        assert_eq!(value(old, &el, "crop_t"), "25.5");
        let s = apply(old, set(old, &el, "crop_b", "5").unwrap());
        assert!(
            s.contains("trim={{0.1\\width} {0.05\\height} {0\\width} {0.255\\height}}"),
            "{s}"
        );
        let el = element_at(&s, Some(0..s.len()), 0);
        for (key, was) in [
            ("crop_l", "10"),
            ("crop_b", "5"),
            ("crop_r", ""),
            ("crop_t", "25.5"),
        ] {
            assert_eq!(value(&s, &el, key), was, "{key}");
        }
    }

    #[test]
    fn a_trim_in_lengths_is_left_alone() {
        let fig = "\\begin{figure}\n  \\includegraphics[trim=1cm 0 0 0, clip, width=5cm]{a.png}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        assert_eq!(value(fig, &el, "crop_l"), "");
        // setting no crop does not touch it
        assert_eq!(set(fig, &el, "crop_l", ""), None);
        // and a trim like that is not what the handles size from
        assert_eq!(image_width_percent(fig, &el), None);
    }

    #[test]
    fn a_figure_wraps_the_text_and_stops() {
        let fig = "\\begin{figure}[tbp]\n  \\includegraphics[width=0.3\\linewidth, height=2cm]{a}\n  \\caption{A}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        assert_eq!(value(fig, &el, "wrap"), "none");
        let c = set(fig, &el, "wrap", "right").unwrap();
        assert_eq!(c.packages, vec!["wrapfig"]);
        // the picture fills a wrap as wide as it was: it keeps its size
        let w = apply(fig, c);
        assert!(
            w.starts_with("\\begin{wrapfigure}{r}{0.3\\linewidth}% figure[tbp]\n  \\includegraphics[width=\\linewidth, height=2cm]"),
            "{w}"
        );
        assert!(w.ends_with("\\end{wrapfigure}"), "{w}");
        let el = element_at(&w, Some(0..w.len()), 0);
        assert_eq!(value(&w, &el, "wrap"), "right");
        // the other side changes only the letter
        let l = apply(&w, set(&w, &el, "wrap", "left").unwrap());
        assert_eq!(l, w.replace("{r}", "{l}"));
        // nothing to do when it is already so
        let el = element_at(&l, Some(0..l.len()), 0);
        assert_eq!(set(&l, &el, "wrap", "left"), None);
        // and back to the figure it was
        assert_eq!(apply(&l, set(&l, &el, "wrap", "none").unwrap()), fig);
        // a line put in the head does not lose what the figure was
        let a = apply(&l, set(&l, &el, "align", "center").unwrap());
        let el = element_at(&a, Some(0..a.len()), 0);
        let b = apply(&a, set(&a, &el, "wrap", "none").unwrap());
        assert!(
            b.starts_with("\\begin{figure}[tbp]\n  \\centering\n"),
            "{b}"
        );
    }

    /// A figure with the picture `pic`, and what each of `steps` (a field and its value) makes of it.
    fn after(pic: &str, steps: &[(&str, &str)]) -> Vec<String> {
        let mut s = format!("\\begin{{figure}}\n  {pic}\n\\end{{figure}}");
        steps
            .iter()
            .map(|(key, v)| {
                let el = element_at(&s, Some(0..s.len()), 0);
                s = apply(
                    &s,
                    set(&s, &el, key, v).unwrap_or_else(|| panic!("{key}: {s}")),
                );
                s.clone()
            })
            .collect()
    }

    const PICTURES: [&str; 6] = [
        "\\includegraphics[scale=2]{a}",
        "\\includegraphics{a}",
        "\\includegraphics[width=15cm]{a}",
        "\\includegraphics[width=0.8\\linewidth]{a}",
        "\\centerline{\\includegraphics{a}}",
        "\\includegraphics[scale=2]% half\n  {a}",
    ];
    const ORDERS: [&[(&str, &str)]; 7] = [
        &[
            ("wrap", "right"),
            ("caption", "C"),
            ("label", "l"),
            ("wrap", "none"),
        ],
        &[
            ("wrap", "right"),
            ("label", "l"),
            ("caption", "C"),
            ("wrap", "none"),
        ],
        &[
            ("caption", "C"),
            ("wrap", "left"),
            ("label", "l"),
            ("wrap", "none"),
        ],
        &[
            ("label", "l"),
            ("wrap", "left"),
            ("caption", "C"),
            ("wrap", "none"),
        ],
        &[
            ("caption", "C"),
            ("label", "l"),
            ("wrap", "left"),
            ("wrap", "none"),
        ],
        &[
            ("wrap", "left"),
            ("wrap", "none"),
            ("caption", "C"),
            ("label", "l"),
        ],
        &[
            ("wrap", "right"),
            ("caption", "C"),
            ("wrap", "none"),
            ("label", "l"),
        ],
    ];

    #[test]
    fn a_caption_and_a_label_go_after_the_pictures_box_in_every_order() {
        for pic in PICTURES {
            for steps in ORDERS {
                for s in after(pic, steps) {
                    // outside every group: the picture's box, a comment's line
                    for cmd in ["\\caption", "\\label"] {
                        let Some(at) = s.find(cmd) else { continue };
                        let head = s.find('\n').unwrap();
                        let open = s[head..at].matches('{').count();
                        assert_eq!(open, s[head..at].matches('}').count(), "{s}");
                    }
                }
                let last = after(pic, steps).pop().unwrap();
                assert_eq!(
                    last,
                    format!("\\begin{{figure}}\n  {pic}\n  \\caption{{C}}\n  \\label{{l}}\n\\end{{figure}}")
                        .replace("\\begin{figure}\n", if last.contains("[h]") { "\\begin{figure}[h]\n" } else { "\\begin{figure}\n" }),
                    "{steps:?}"
                );
            }
        }
    }

    #[test]
    fn a_caption_goes_by_what_is_not_in_comments() {
        let captioned = |body: &str| {
            let s = format!("\\begin{{figure}}\n{body}\n\\end{{figure}}");
            let el = element_at(&s, Some(0..s.len()), 0);
            apply(&s, set(&s, &el, "caption", "C").unwrap())
        };
        for (body, want) in [
            (
                "% \\resizebox{3cm}{!}{\n\\includegraphics{a}",
                "\\includegraphics{a}\n  \\caption{C}\n\\end",
            ),
            (
                "% \\resizebox{3cm}{!}{%\n\\includegraphics{a}\n% }",
                "\\includegraphics{a}\n  \\caption{C}\n% }\n\\end",
            ),
            (
                "\\fbox{% {\n\\includegraphics{a}% }\n}",
                "% }\n}\n  \\caption{C}\n\\end",
            ),
            (
                "\\fbox{100\\% \\{\\includegraphics{a}}",
                "{a}}\n  \\caption{C}\n\\end",
            ),
            // a group that is never closed holds the rest
            ("{\\includegraphics{a}", "{a}\n  \\caption{C}\n\\end"),
        ] {
            let s = captioned(body);
            assert!(s.contains(want), "{s}");
        }
    }

    const TABLES: [(&str, &str); 21] = [
        (
            "\\includegraphics{a}\\hfill\\includegraphics{a}\\\\\nwords",
            "{a}\\\\\n  \\caption{C}\nwords",
        ),
        (
            "\\includegraphics{a}\\includegraphics{a}\\\\*%\n [2pt]words",
            " [2pt]\n  \\caption{C}words",
        ),
        (
            "\\begin{tabular}{l}a\\end{tabular}\n\\newline\\\\",
            "\\newline\\\\\n  \\caption{C}\n",
        ),
        (
            "\\begin{tabular}{l}a\\end{tabular}\\vspace{1pt}\\linebreak[4]",
            "[4]\n  \\caption{C}\n",
        ),
        (
            "\\begin{center}\\fbox{\\includegraphics{a}}\\\\\\end{center}",
            "\\\\\n  \\caption{C}\\end{center}",
        ),
        (
            "\\includegraphics{a}\n\\iffalse\n\\ifx\\a\\b\\fi % \\fi\n\\includegraphics{a}\\fi",
            "\\includegraphics{a}\n  \\caption{C}\n\\iffalse",
        ),
        (
            "\\iffalse\\fbox{\\else\\includegraphics{a}\\fi",
            "\\includegraphics{a}\n  \\caption{C}\\fi",
        ),
        (
            "\\iffalse\\begin{tabular}{\\fi\\includegraphics{a}",
            "\\fi\\includegraphics{a}\n  \\caption{C}\n",
        ),
        (
            "\\begin{adjustbox}{max width=3cm}\n\\begin{tabular}{l}a\\end{tabular}\n\\end{adjustbox}",
            "\\end{adjustbox}\n  \\caption{C}\n",
        ),
        (
            "\\begin{tabular}{l}\\begin{tabular}{l}a\\end{tabular}\\\\b\\end{tabular}",
            "b\\end{tabular}\n  \\caption{C}\n",
        ),
        (
            "\\begin{tabular}{l}\\includegraphics{a}\\\\b\\end{tabular}",
            "b\\end{tabular}\n  \\caption{C}\n",
        ),
        (
            "\\begin{center}\n\\begin{tabular}{l}a\\end{tabular}\n\\end{center}",
            "\\end{tabular}\n  \\caption{C}\n\\end{center}",
        ),
        (
            "\\parbox{2cm}{\\includegraphics{a}}\n\\parbox{2cm}{words}",
            "{words}\n  \\caption{C}\n",
        ),
        (
            "\\parbox{2cm}{words}%\n\\parbox{2cm}%\n{\\includegraphics{a}}",
            "{a}}\n  \\caption{C}\n",
        ),
        (
            "\\parbox{2cm}{\\includegraphics{a}}\n\n\\parbox{2cm}{a note}",
            "{a}}\n  \\caption{C}\n\n\\parbox",
        ),
        (
            "\\stackunder{\\includegraphics{a}}{words}",
            "{a}}{words}\n  \\caption{C}\n",
        ),
        (
            "\\url{x%y}\\fbox{%\n\\includegraphics{a}}",
            "{a}}\n  \\caption{C}\n",
        ),
        (
            "\\url{x%y} \\verb|%{| \\begin{tabular}{l}a\\end{tabular}",
            "\\end{tabular}\n  \\caption{C}\n",
        ),
        (
            "\\resizebox{\\textwidth}{!}{%\n\\begin{tabular}{l}a\\end{tabular}%\n}",
            "%\n}\n  \\caption{C}\n",
        ),
        (
            "\\begin{tabular}{l}a\\end{tabular}",
            "\\end{tabular}\n  \\caption{C}\n",
        ),
        (
            "% \\begin{tabular}{l}\\end{tabular}\n\\scalebox{2}{\\begin{tabular}{l}\\textbf{a}\\end{tabular}}",
            "\\end{tabular}}\n  \\caption{C}\n",
        ),
    ];

    #[test]
    fn a_tables_caption_goes_after_the_box_it_is_in() {
        for (body, want) in TABLES {
            let s = format!("\\begin{{table}}\n{body}\n\\end{{table}}");
            let el = element_at(&s, Some(0..s.len()), 0);
            let s = apply(&s, set(&s, &el, "caption", "C").unwrap());
            assert!(s.contains(want), "{s}");
            let el = element_at(&s, Some(0..s.len()), 0);
            let s = apply(&s, set(&s, &el, "label", "l").unwrap());
            assert!(s.contains("\\caption{C}\n  \\label{l}"), "{s}");
        }
    }

    #[test]
    fn clearing_a_caption_leaves_what_is_on_its_line() {
        let cleared = |s: &str, key: &str| {
            let el = element_at(s, Some(0..s.len()), 0);
            apply(s, set(s, &el, key, "").unwrap())
        };
        let fig = |body: &str| format!("\\begin{{figure}}\n{body}\\end{{figure}}");
        for (body, want) in [
            (
                "\\includegraphics{a}%\n\\caption{X}\\label{f}\n",
                "\\includegraphics{a}%\n\\label{f}\n",
            ),
            (
                "\\includegraphics{a}%\n  \\caption{X}",
                "\\includegraphics{a}%\n  ",
            ),
            (
                "\\includegraphics{a}%\n\\caption{X} % note\n",
                "\\includegraphics{a}%\n % note\n",
            ),
            // alone on its line: the line goes
            (
                "\\includegraphics{a}%\n\\caption{X}  \n",
                "\\includegraphics{a}%  \n",
            ),
            ("\\centering\\caption{X}words\n", "\\centering words\n"),
        ] {
            assert_eq!(cleared(&fig(body), "caption"), fig(want));
        }
        // above a wrapped picture
        for (head, want) in [
            (
                "\n\\caption{X}\\label{f}\n\\includegraphics{a}\n",
                "\n\\label{f}\n",
            ),
            (
                "\\caption{X}\\includegraphics{a}\n",
                "%\n\\adjustbox{max width=\\linewidth}{\\includegraphics{a}}\n",
            ),
        ] {
            let s = format!("\\begin{{figure}}{head}\\end{{figure}}");
            let el = element_at(&s, Some(0..s.len()), 0);
            let w = apply(&s, set(&s, &el, "wrap", "left").unwrap());
            let w = cleared(&w, "caption");
            assert!(w.contains(want), "{w}");
            let el = element_at(&w, Some(0..w.len()), 0);
            let back = apply(&w, set(&w, &el, "wrap", "none").unwrap());
            assert!(
                back.contains("\\includegraphics{a}") && !back.contains('%'),
                "{back}"
            );
        }
        let eq = "\\begin{equation}% one\n\\label{e}x=1\n\\end{equation}";
        assert_eq!(
            cleared(eq, "label"),
            "\\begin{equation}% one\nx=1\n\\end{equation}"
        );
    }

    #[test]
    fn a_caption_or_a_label_set_and_cleared_leaves_the_text_it_was() {
        for body in [
            "\n\\includegraphics{a} % note\n",
            "\n\\includegraphics{a}words\n",
            "\n\\includegraphics{a}\\label{f}\n",
            "\n\\includegraphics{a}",
            "\n\\includegraphics{a}\\\\[2pt] words\n",
            "\\includegraphics{a}\\label{f}",
            "\n\\includegraphics{a}\n\\caption{Own}words\n",
            "[h]\\centering words\n",
            "% figure\n\\includegraphics{a}\n",
        ] {
            for env in ["figure", "wrapfigure}{l}{3cm"] {
                let name = env.split('}').next().unwrap();
                let s = format!("\\begin{{{env}}}{body}\\end{{{name}}}");
                if env != name && body.starts_with('[') {
                    continue;
                }
                for key in ["caption", "label"] {
                    let el = element_at(&s, Some(0..s.len()), 0);
                    if find_cmd(&s, 0..s.len(), key).is_some() {
                        continue;
                    }
                    let set_ = apply(&s, set(&s, &el, key, "C").unwrap());
                    let el = element_at(&set_, Some(0..set_.len()), 0);
                    assert_eq!(apply(&set_, set(&set_, &el, key, "").unwrap()), s, "{set_}");
                }
            }
        }
    }

    /// A head cut off anywhere, with the body after it: no field changes a float whose head is
    /// not whole.
    #[test]
    fn a_float_whose_head_is_cut_is_left_alone() {
        let keys = [
            ("wrap", "left"),
            ("wrap", "none"),
            ("caption", "C"),
            ("label", "l"),
            ("crop_l", "10"),
            ("placement", "t"),
            ("placement", ""),
            ("align", "right"),
            ("width", "30"),
        ];
        let bodies = [
            "\n\\includegraphics[width=0.5\\linewidth]{a}\n",
            "\\includegraphics[width=0.5\\linewidth]{a}",
            "\n\\centering\n{\\includegraphics{a}}\n\\caption[s]{X}\\label{f}\n",
            "\\caption[s]{X}\\label{f}\\begin{tabular}[t]{l}a\\end{tabular}",
            "{\\includegraphics{a}}",
            "\\includegraphics{a}} as in 1]\n",
            " % [x] {y}\n\\begin{tabular}[t]{l}a\\end{tabular}\n",
            "",
        ];
        let heads = [
            ("figure", "", "[h!tbp]"),
            ("figure*", "", "[t]"),
            ("table", "", "[h]"),
            ("wrapfigure", "[12]", "{l}{0.4\\textwidth}"),
            ("wrapfigure", "", "{r}[1cm] {3cm}"),
        ];
        let mut whole = 0;
        for (env, option, rest) in heads {
            let begin = format!("\\begin{{{env}}}");
            let head = format!("{begin}{option}{rest}");
            for cut in 0..=head.len() {
                let finished =
                    cut == head.len() || (cut == begin.len() && !env.starts_with("wrap"));
                for body in bodies {
                    for tail in ["", "\nAnd [1] {x}."] {
                        let text = format!("{}{body}\\end{{{env}}}{tail}", &head[..cut]);
                        let range = 0..text.len() - tail.len();
                        let el = element_at(&text, Some(range), 0);
                        if !matches!(el.kind, Kind::Figure | Kind::Table) {
                            continue;
                        }
                        for (key, v) in keys {
                            let set = set(&text, &el, key, v);
                            assert!(finished || set.is_none(), "{key} {v}: {text} {set:?}");
                            whole += usize::from(set.is_some());
                        }
                    }
                }
            }
        }
        // (and one that is whole is set)
        assert!(whole > 200, "{whole}");
    }

    #[test]
    fn a_caption_after_an_address_is_found() {
        for before in ["\\url{a%20b}", "\\href{a%b}{x}", "\\verb|%|", "\\url{{%}a}"] {
            let s = format!("\\begin{{figure}}\n{before} \\caption{{X}}\n\\end{{figure}}");
            let el = element_at(&s, Some(0..s.len()), 0);
            let set = apply(&s, set(&s, &el, "caption", "C").unwrap());
            assert_eq!(set, s.replace("{X}", "{C}"));
        }
        // a comment is one, and a command that is not finished takes nothing
        for before in [
            "% \\url{a}",
            "\\url{a% b",
            "\\\\url{a%b}",
            "\\urlx{a%b}",
            "\\path (a%b)",
        ] {
            let s = format!("{before} \\caption{{X}}");
            assert!(super::super::preamble::commented(&s, s.len() - 11), "{s}");
        }
    }

    #[test]
    fn a_caption_for_a_label_on_the_heads_line_stays_in_the_float() {
        for s in [
            "\\begin{figure}[h]\\label{f}\n\\includegraphics{a}\n\\end{figure}",
            "Text.\n\\begin{figure}\\includegraphics{a}\\label{f}\\end{figure}",
        ] {
            let at = s.find("\\begin").unwrap();
            let el = element_at(s, Some(at..s.len()), at);
            let s = apply(s, set(s, &el, "caption", "C").unwrap());
            let i = s.find("\\caption").unwrap();
            assert!(
                s.find("\\begin").unwrap() < i && i < s.find("\\label").unwrap(),
                "{s}"
            );
        }
    }

    /// Every field of a float cut off anywhere, and in a text that goes on, is set or not, and
    /// the app goes on.
    #[test]
    fn a_float_that_is_not_finished_is_no_fault() {
        let whole = [
            "\\begin{wrapfigure}[3]{l}{3cm}% figure[h] fit%\n\\adjustbox{max width=\\linewidth}{\\includegraphics[width=0.5\\linewidth]{é}}\\caption{\\url{a%b}}\n\\label{f}\n\\end{wrapfigure}",
            "\\begin{wrapfigure}{l}{3cm}% figure%\n\\includegraphics{a}\n\\end{wrapfigure}",
            "\\begin{figure}[!ht]%\n\\parbox{é}{\\includegraphics{é}}\\parbox{é}{\\verb|é%|}\n\\end{figure}",
            "\\begin{table}\\href[é]{a%}{é}\\begin{tabular}{l}é\\end{tabular}\n\\end{table}",
        ];
        let mut sets = 0;
        for s in whole {
            for (cut, _) in s.char_indices().chain([(s.len(), ' ')]) {
                for tail in ["", "\\end{wrapfigure}", "\n\n{x} [y] é% z\n\\end{figure}"] {
                    let text = format!("{}{tail}", &s[..cut]);
                    for range in [0..cut, 0..text.len()] {
                        let el = element_at(&text, Some(range), 0);
                        for f in fields(&text, &el) {
                            for v in ["", "none", "left", "right", "C", "10", "center"] {
                                sets += usize::from(set(&text, &el, f.key, v).is_some());
                            }
                        }
                    }
                }
            }
        }
        assert!(sets > 1000, "{sets}");
        // an unfinished head's options are not taken from the text after it
        let s = "\\begin{figure}[h\n\nSee [1].";
        let el = element_at(s, Some(0..s.find("\n\n").unwrap()), 0);
        assert_eq!(env_head(s, &el), None);
    }

    #[test]
    fn a_long_floats_caption_is_set_in_time() {
        for unit in [
            "\\end{tabular}",
            "\\begin{tabular}",
            "\\begin{",
            "{",
            "\\url{",
            "\\url{%}",
            "\\verb",
            "\\includegraphics[",
            "\\includegraphics{",
            "\\includegraphics{a}",
            "{\\includegraphics{a}}\n",
            "\\parbox{",
            "%",
            "\\begin{verbatim}",
            "\\href[",
            "\\\\ ",
            "\\includegraphics{a}\\\\",
            "\\includegraphics{a}\\\\[",
            "\\iffalse",
            "\\iffalse\\fi",
        ] {
            let s = format!(
                "\\begin{{table}}\n{}\n\\end{{table}}",
                unit.repeat(500_000 / unit.len())
            );
            let el = element_at(&s, Some(0..s.len()), 0);
            let start = std::time::Instant::now();
            let _ = set(&s, &el, "caption", "C");
            // and with one at the end of a line as long
            let s = format!(
                "\\begin{{table}}\n{}\\caption{{X}}\n\\end{{table}}",
                unit.repeat(500_000 / unit.len())
            );
            let el = element_at(&s, Some(0..s.len()), 0);
            let _ = set(&s, &el, "caption", "C");
            let took = start.elapsed();
            assert!(took < std::time::Duration::from_secs(1), "{unit}: {took:?}");
        }
    }

    /// Every step of every order compiles: `cargo test every_order_compiles -- --ignored`.
    #[test]
    #[ignore]
    fn every_order_compiles() {
        let dir = std::env::temp_dir().join(format!("rtd-orders-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = image::RgbaImage::from_pixel(30, 20, image::Rgba([9, 9, 9, 255]));
        png.save(dir.join("a.png")).unwrap();
        let mut body = String::new();
        for pic in PICTURES {
            for steps in ORDERS {
                for (i, s) in after(pic, steps).into_iter().enumerate() {
                    let own = format!("\\label{{l{i}{}}}", body.len());
                    body += &s.replace("\\label{l}", &own);
                    body += "\n\nSome words of text beside it.\\clearpage\n\n";
                }
            }
        }
        for (table, _) in TABLES {
            let s = format!("\\begin{{table}}\n{table}\n\\end{{table}}");
            let el = element_at(&s, Some(0..s.len()), 0);
            body += &apply(&s, set(&s, &el, "caption", "C").unwrap());
            body += "\n\n";
        }
        std::fs::write(
            dir.join("m.tex"),
            format!("\\documentclass{{article}}\n\\usepackage{{graphicx,wrapfig,adjustbox,url,stackengine}}\n\\begin{{document}}\n{body}\\end{{document}}\n"),
        )
        .unwrap();
        let out = std::process::Command::new("lualatex")
            .args(["-interaction=nonstopmode", "m.tex"])
            .current_dir(&dir)
            .env("PATH", crate::engine::tex_path())
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&out.stdout);
        let errors: Vec<&str> = log.lines().filter(|l| l.starts_with('!')).collect();
        assert!(out.status.success() && errors.is_empty(), "{errors:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A cropped picture is as big as what is left of it, by real TeX:
    /// `cargo test a_cropped_picture_measures_what_is_left -- --ignored`.
    #[test]
    #[ignore]
    fn a_cropped_picture_measures_what_is_left() {
        let dir = std::env::temp_dir().join(format!("rtd-crop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // (240 by 160 pixels at 72 to the inch: that many big points)
        let png = image::RgbaImage::from_pixel(240, 160, image::Rgba([9, 9, 9, 255]));
        png.save(dir.join("a.png")).unwrap();
        let (wide, high) = (240.0 * 72.27 / 72.0, 160.0 * 72.27 / 72.0);
        let crops: [[u32; 4]; 7] = [
            [30, 0, 0, 0],
            [0, 30, 0, 0],
            [0, 0, 30, 0],
            [0, 0, 0, 30],
            [20, 10, 5, 15],
            [60, 0, 0, 0],
            [0, 90, 0, 0],
        ];
        let mut body = String::new();
        let mut want = vec![];
        for width in [None, Some(4.0 * 72.27 / 2.54)] {
            for crop in crops {
                let opts = if width.is_some() { "[width=4cm]" } else { "" };
                let mut s =
                    format!("\\begin{{figure}}\n\\includegraphics{opts}{{a.png}}\n\\end{{figure}}");
                for (key, v) in CROPS.iter().zip(crop) {
                    if v > 0 {
                        let el = element_at(&s, Some(0..s.len()), 0);
                        s = apply(&s, set(&s, &el, key, &v.to_string()).unwrap());
                    }
                }
                let g = graphics_in(&s, 0..s.len()).unwrap();
                let picture = &s[g.start..g.end];
                body += &format!(
                    "\\setbox0=\\hbox{{{picture}}}\n\\typeout{{SIZE \\the\\wd0 \\space\\the\\ht0}}\n"
                );
                let part = |a: u32, b: u32| 1.0 - f64::from(a + b) / 100.0;
                let (w, h) = (wide * part(crop[0], crop[2]), high * part(crop[1], crop[3]));
                // a width the source gives is the width of what is left
                let by = width.map_or(1.0, |to| to / w);
                want.push((format!("{opts} {crop:?}"), w * by, h * by));
            }
        }
        std::fs::write(
            dir.join("m.tex"),
            format!("\\documentclass{{article}}\n\\usepackage{{graphicx,adjustbox}}\n\\begin{{document}}\n{body}\\end{{document}}\n"),
        )
        .unwrap();
        let out = std::process::Command::new("lualatex")
            .args(["-interaction=nonstopmode", "m.tex"])
            .current_dir(&dir)
            .env("PATH", crate::engine::tex_path())
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&out.stdout);
        let got: Vec<(f64, f64)> = log
            .lines()
            .filter_map(|l| l.strip_prefix("SIZE "))
            .map(|l| {
                let mut n = l
                    .split_whitespace()
                    .map(|v| v.trim_end_matches("pt").parse::<f64>().unwrap());
                (n.next().unwrap(), n.next().unwrap())
            })
            .collect();
        let mut wrong = vec![];
        for ((name, w, h), (gw, gh)) in want.iter().zip(&got) {
            if (w - gw).abs() > 0.5 || (h - gh).abs() > 0.5 {
                wrong.push(format!("{name}: {gw}x{gh}, not {w:.1}x{h:.1}"));
            }
        }
        let errors: Vec<&str> = log.lines().filter(|l| l.starts_with('!')).collect();
        assert!(
            errors.is_empty() && wrong.is_empty() && got.len() == want.len(),
            "{errors:?}\n{}",
            wrong.join("\n")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wrapped_picture_keeps_its_size() {
        let wrap = |opts: &str, head: &str| {
            let fig =
                format!("\\begin{{figure}}{head}\\includegraphics{opts}{{a}}\n\\end{{figure}}");
            let el = element_at(&fig, Some(0..fig.len()), 0);
            let w = apply(&fig, set(&fig, &el, "wrap", "left").unwrap());
            let el = element_at(&w, Some(0..w.len()), 0);
            let back = apply(&w, set(&w, &el, "wrap", "none").unwrap());
            (w, back, fig)
        };
        // no placement, the picture on the same line
        let (w, back, _) = wrap("[width=0.5\\textwidth]", "");
        assert_eq!(
            w,
            "\\begin{wrapfigure}{l}{0.5\\textwidth}% figure%\n\\includegraphics[width=\\linewidth]{a}\n\\end{wrapfigure}"
        );
        assert_eq!(
            back,
            "\\begin{figure}\\includegraphics[width=0.5\\textwidth]{a}\n\\end{figure}"
        );
        for head in [
            "[!ht]%\n",
            "[!ht] % note\n  ",
            "% figure\n",
            "[t]\\centering\n",
        ] {
            for opts in [
                "[width=0.3\\linewidth]",
                "[scale=2]",
                "[width=0.8\\linewidth]",
            ] {
                let (w, back, fig) = wrap(opts, head);
                assert_eq!(back, fig, "{w}");
            }
        }
        // a length is the wrap's too
        let (w, back, fig) = wrap("[width=6cm]", "[b]\n");
        assert!(w.contains("{6cm}% figure[b]\n\\includegraphics[width=6cm]"));
        assert_eq!(back, fig);
        // too wide to leave the text room: as wide as leaves it some, and given back
        let (w, back, fig) = wrap("[width=0.8\\linewidth]", "\n");
        assert!(
            w.contains("{0.6\\linewidth}% figure 0.8\\linewidth\n")
                && w.contains("[width=\\linewidth]"),
            "{w}"
        );
        assert_eq!(back, fig);
        let (w, back, fig) = wrap("[width=0.8\\textwidth]", "[tbp]\n");
        assert!(
            w.contains("{0.6\\textwidth}% figure[tbp] 0.8\\textwidth\n"),
            "{w}"
        );
        assert_eq!(back, fig);
        // a size that is not a share of the line is kept inside the wrap, and given back
        for (opts, want) in [
            ("[width=15cm]", "{0.6\\linewidth}% figure fit\n"),
            ("[scale=0.5]", "{0.4\\textwidth}% figure fit\n"),
            ("", "{0.4\\textwidth}% figure fit\n"),
            ("[height=3cm]", "{0.4\\textwidth}% figure fit\n"),
            // with all of it the user's own
            ("[max width=\\textwidth]", "% figure fit\n"),
            ("*[scale=2]", "% figure fit\n"),
            (
                "[scale=2,% as it was\n  angle=3 % turned\n]",
                "% figure fit\n",
            ),
        ] {
            let (w, back, fig) = wrap(opts, "\n");
            assert!(w.contains(want), "{w}");
            let inner =
                format!("\\adjustbox{{max width=\\linewidth}}{{\\includegraphics{opts}{{a}}}}");
            assert!(w.contains(&inner), "{w}");
            assert_eq!(back, fig);
        }
        for opts in [
            "[width=0.8\\linewidth, max width=5cm]",
            "*[width=0.5\\linewidth,clip]",
            "[% wide\n  angle=3,% turned\n  width = 0.8\\linewidth % most\n]",
        ] {
            let (w, back, fig) = wrap(opts, "[t]\n");
            let now = opts
                .replace("0.8\\linewidth", "\\linewidth")
                .replace("0.5\\linewidth", "\\linewidth");
            assert!(w.contains(&format!("\\includegraphics{now}{{a}}")), "{w}");
            assert_eq!(back, fig);
        }
        // a share of the line given it while it is wrapped is one of the wrap's
        for (now, then) in [
            ("0.5\\linewidth", "0.2\\textwidth"),
            ("\\linewidth", "0.4\\textwidth"),
        ] {
            let (w, ..) = wrap("[scale=2]", "\n");
            let w = w.replace("[scale=2]", &format!("[scale=2, width={now}]"));
            let el = element_at(&w, Some(0..w.len()), 0);
            let back = apply(&w, set(&w, &el, "wrap", "none").unwrap());
            let want = format!("\n\\includegraphics[scale=2, width={then}]{{a}}\n");
            assert!(back.contains(&want), "{back}");
        }
        // an adjustbox of the user's, and adjustbox's own command, stay theirs
        for body in [
            "\\adjustbox{max width=\\linewidth}{\\includegraphics[width=0.3\\linewidth]{a}}",
            "\\adjustbox{max width=\\linewidth}{\\includegraphics{a}}",
            "\\adjincludegraphics[frame, max height=3cm]{a}",
            "\\adjincludegraphics[valign=t, width=0.9\\textwidth]{a}",
        ] {
            let fig = format!("\\begin{{figure}}\n{body}\n\\end{{figure}}");
            let el = element_at(&fig, Some(0..fig.len()), 0);
            let w = apply(&fig, set(&fig, &el, "wrap", "left").unwrap());
            let el = element_at(&w, Some(0..w.len()), 0);
            assert_eq!(apply(&w, set(&w, &el, "wrap", "none").unwrap()), fig);
        }
        let fig = "\\begin{figure}\n\\includegraphics[scale=2]{a}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        let c = set(fig, &el, "wrap", "right").unwrap();
        assert_eq!(c.packages, ["wrapfig", "adjustbox"]);
        // a figure of several pictures, or of parts, is not wrapped: they would all change size
        for body in [
            "\\includegraphics[width=0.4\\linewidth]{a}\\includegraphics[width=0.4\\linewidth]{b}",
            "\\begin{subfigure}{0.4\\linewidth}\\includegraphics{a}\\end{subfigure}",
        ] {
            let fig = format!("\\begin{{figure}}\n{body}\n\\end{{figure}}");
            let el = element_at(&fig, Some(0..fig.len()), 0);
            assert_eq!(set(&fig, &el, "wrap", "left"), None);
            let f = fields(&fig, &el)
                .into_iter()
                .find(|f| f.key == "wrap")
                .unwrap();
            assert_eq!(f.input, Input::Choice(vec![("none", "Above and below")]));
        }
        // a comment of the user's there stays, and is no note
        let own = "\\begin{wrapfigure}{r}{3cm}% figure of a cat\n\\includegraphics[width=2cm]{a}\n\\end{wrapfigure}";
        let el = element_at(own, Some(0..own.len()), 0);
        assert_eq!(
            apply(own, set(own, &el, "wrap", "none").unwrap()),
            "\\begin{figure}[h]% figure of a cat\n\\includegraphics[width=2cm]{a}\n\\end{figure}"
        );
        // a share of a wrap of the user's own is that share of its width
        let own = "\\begin{wrapfigure}[8]{R}{0.4\\textwidth}\n\\includegraphics[width=0.5\\linewidth]{a}\n\\end{wrapfigure}";
        let el = element_at(own, Some(0..own.len()), 0);
        assert_eq!(
            apply(own, set(own, &el, "wrap", "none").unwrap()),
            "\\begin{figure}[h]\n\\includegraphics[width=0.2\\textwidth]{a}\n\\end{figure}"
        );
    }

    #[test]
    fn the_odd_elements() {
        // wrapfigure: its arguments are not a placement
        let w = "\\begin{wrapfigure}{r}{0.4\\textwidth}\n  \\includegraphics{a}\n\\end{wrapfigure}";
        let el = element_at(w, Some(0..w.len()), 0);
        assert!(fields(w, &el).iter().all(|f| f.key != "placement"));
        let c = apply(w, set(w, &el, "align", "center").unwrap());
        assert!(
            c.starts_with("\\begin{wrapfigure}{r}{0.4\\textwidth}\n  \\centering"),
            "{c}"
        );
        // align's & keeps it from equation and gather
        let a = "\\begin{align}\n  x &= 1 \\\\\n  y &= 2\n\\end{align}";
        let el = element_at(a, Some(0..a.len()), 0);
        let env = fields(a, &el).into_iter().find(|f| f.key == "env").unwrap();
        let Input::Choice(opts) = env.input else {
            panic!()
        };
        assert_eq!(
            opts.iter().map(|(e, _)| *e).collect::<Vec<_>>(),
            vec!["align"]
        );
        assert_eq!(set(a, &el, "env", "equation"), None);
        // displaymath is unnumbered already
        let d = "\\begin{displaymath}\n  x\n\\end{displaymath}";
        let el = element_at(d, Some(0..d.len()), 0);
        assert_eq!(set(d, &el, "numbered", "false"), None);
        // equation* needs amsmath
        let e = "\\begin{equation}\n  x\n\\end{equation}";
        let el = element_at(e, Some(0..e.len()), 0);
        assert_eq!(
            set(e, &el, "numbered", "false").unwrap().packages,
            vec!["amsmath"]
        );
        // a label added before a caption still ends up after it
        let f = "\\begin{figure}\n  \\includegraphics{a}\n\\end{figure}";
        let el = element_at(f, Some(0..f.len()), 0);
        let f1 = apply(f, set(f, &el, "label", "fig:a").unwrap());
        let el = element_at(&f1, Some(0..f1.len()), 0);
        let f2 = apply(&f1, set(&f1, &el, "caption", "Cap").unwrap());
        assert!(
            f2.find("\\caption").unwrap() < f2.find("\\label").unwrap(),
            "{f2}"
        );
        assert!(
            f2.find("\\includegraphics").unwrap() < f2.find("\\caption").unwrap(),
            "{f2}"
        );
        // a list block with text after its \end
        let l = "\\begin{itemize}\n  \\item a\n\\end{itemize}\nAfter";
        let el = Element {
            kind: Kind::List,
            range: 0..l.len(),
        };
        assert_eq!(
            apply(l, set(l, &el, "env", "enumerate").unwrap()),
            "\\begin{enumerate}\n  \\item a\n\\end{enumerate}\nAfter"
        );
        // an equation in a list's item is the equation
        let li = "\\begin{itemize}\n  \\item see\n  \\begin{equation}\n    x\n  \\end{equation}\n\\end{itemize}";
        let at = li.find("x\n").unwrap();
        assert_eq!(element_at(li, Some(0..li.len()), at).kind, Kind::Equation);
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn a_figures_width_as_a_percent_of_the_line() {
        let fig = |opts: &str| {
            format!(
                "\\begin{{figure}}[h]\n\\centering\n\\includegraphics[{opts}]{{a.png}}\n\\caption{{A}}\n\\end{{figure}}"
            )
        };
        let pct = |opts: &str| {
            let f = fig(opts);
            let el = element_at(&f, Some(0..f.len()), 0);
            (el.kind, image_width_percent(&f, &el))
        };
        assert_eq!(pct("width=0.5\\linewidth"), (Kind::Figure, Some(50.0)));
        assert_eq!(pct("width=\\textwidth"), (Kind::Figure, Some(100.0)));
        assert_eq!(
            pct("width=6cm").1,
            None,
            "a length is not a part of the line"
        );
        assert_eq!(
            pct("width=0.5\\linewidth,angle=90").1,
            Some(50.0),
            "a turned picture keeps its width"
        );
        let turned = |opts: &str| {
            let f = fig(opts);
            let el = element_at(&f, Some(0..f.len()), 0);
            (image_width_percent(&f, &el), image_angle(&f, &el))
        };
        assert_eq!(turned("width=0.5\\linewidth,angle=30"), (Some(50.0), 30.0));
        assert_eq!(turned("width=0.5\\linewidth"), (Some(50.0), 0.0));
        assert_eq!(turned("width=0.5\\linewidth,angle=-45.5").1, -45.5);
        assert_eq!(turned("scale=2,angle=30").0, None);
        assert_eq!(pct("").1, None);
        // a stretched picture (width and height) is still sized by its width and height
        assert_eq!(pct("width=0.5\\linewidth,height=3cm").1, Some(50.0));
        assert_eq!(
            pct("width=0.5\\linewidth,height=3cm,keepaspectratio").1,
            None,
            "fitted in a box"
        );
    }

    #[test]
    fn custom_documentclass_omits_unsupported_class_options() {
        let custom =
            "\\documentclass{mcmthesis}\n\\title{MCM}\n\\begin{document}\nx\n\\end{document}";
        let fs = fields(custom, &element_at(custom, None, 0));
        let keys: Vec<&str> = fs.iter().map(|f| f.key).collect();
        assert_eq!(fs[0].value, "mcmthesis");
        for unsupported in ["fontsize", "paper", "landscape", "twoside", "twocolumn"] {
            assert!(
                !keys.contains(&unsupported),
                "unexpected {unsupported} in {keys:?}"
            );
        }
        // (such a class loads geometry with options of its own: a second time is an error)
        assert!(keys.contains(&"title") && !keys.contains(&"margin"));

        let with_opt = "\\documentclass[12pt]{mcmthesis}\n\\begin{document}\nx\n\\end{document}";
        let fs2 = fields(with_opt, &element_at(with_opt, None, 0));
        assert_eq!(
            fs2.iter()
                .find(|f| f.key == "fontsize")
                .map(|f| f.value.as_str()),
            Some("12pt")
        );
    }
}
