// What the Insert tab puts in: a figure for a picture, a table, a cross-reference, a
// citation, a link; and what it offers to point at — the labels in the document and the
// entries of its .bib files.
use super::caret::{Edit, GAP, MARK};
use super::classes::{self, Class, Tables};
use super::scan::{Tok, envs_at, group_close, tokens};
use std::ops::Range;
use std::path::Path;

/// Environments nothing new goes into: floats, tables, formulas, pictures, text taken as it is.
const CLOSED: &[&str] = &[
    "figure",
    "table",
    "wrapfigure",
    "wraptable",
    "sidewaysfigure",
    "sidewaystable",
    "algorithm",
    "tabular",
    "tabularx",
    "tabulary",
    "longtable",
    "tabu",
    "array",
    "tikzpicture",
    "axis",
    "thebibliography",
];

fn closed(env: &str) -> bool {
    let env = env.trim_end_matches('*');
    CLOSED.contains(&env) || super::scan::DISPLAYS.contains(&env) || super::scan::is_verbatim(env)
}

/// Where a block that is not written yet goes: it takes the place of `range` (blank space, or
/// nothing), between what sets it apart from the text around it.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub range: Range<usize>,
    pub before: String,
    pub after: String,
}

/// The line breaks missing to a blank line, or at an edge (`\begin{document}`, an environment's
/// end, the next item) to a line of its own.
fn missing(space: &str, edge: bool, file_edge: bool) -> String {
    let need = match (edge, file_edge) {
        (_, true) => 0,
        (true, _) => 1,
        _ => 2usize,
    };
    "\n".repeat(need.saturating_sub(space.matches('\n').count()))
}

impl Place {
    /// At `at`, a block's end (or with `above`, its start): out of what takes no block.
    pub fn at(src: &str, at: usize, above: bool) -> Self {
        let at = outside(src, at, above, closed);
        // (line breaks there make way for its blank lines)
        let start = src[..at].strip_suffix(GAP).filter(|_| above);
        let end = src[at..].starts_with(GAP) && !above;
        Self::over(
            src,
            start.map_or(at, str::len)..at + if end { GAP.len() } else { 0 },
        )
    }

    /// In the place of `range`, which is blank.
    fn over(src: &str, range: Range<usize>) -> Self {
        let (head, tail) = (&src[..range.start], &src[range.end..]);
        let (left, right) = (head.trim_end(), tail.trim_start());
        Self {
            before: missing(
                &head[left.len()..],
                left.ends_with("\\begin{document}"),
                left.is_empty() || left.ends_with("\\item"),
            ),
            after: missing(
                &tail[..tail.len() - right.len()],
                right.starts_with("\\end{") || right.starts_with("\\item"),
                right.is_empty(),
            ),
            range,
        }
    }

    /// Where the text of a document with none yet goes.
    pub fn first(src: &str) -> Self {
        let at = super::preamble::begin_document(src).map_or(0, |i| i + "\\begin{document}".len());
        let blank = src[at..].len() - src[at..].trim_start().len();
        Self::over(src, at..at + blank)
    }

    /// Whether a whole document has no text yet: LaTeX makes no page of it.
    pub fn none_yet(src: &str) -> bool {
        super::preamble::begin_document(src).is_some_and(|at| {
            let body = &src[at + "\\begin{document}".len()..];
            let body = body.split("\\end{document}").next().unwrap_or(body);
            body.lines()
                .all(|l| matches!(l.trim_start().chars().next(), None | Some('%')))
        })
    }

    /// The empty paragraph the caret at `off` is in, as Enter leaves one: nothing before it but a
    /// blank line or `\\\\`, nothing after it on its line. It takes the place of both.
    pub fn empty(src: &str, off: usize) -> Option<Self> {
        let (head, tail) = src.split_at_checked(off)?;
        let left = head.trim_end();
        let breaks = head[left.len()..].matches('\n').count();
        let broken = |s: &str| {
            let n = s.len() - s.trim_end_matches('\\').len();
            n > 0 && n.is_multiple_of(2)
        };
        let begin = left.ends_with("\\begin{document}");
        let own = breaks > 1 || breaks == 1 && (begin || broken(left));
        let next = tail.trim_start_matches([' ', '\t']);
        let blank = next.is_empty() || next.starts_with('\n');
        // (looked at last: they read the whole text)
        if !own || !blank || !envs_at(src, off).iter().all(|e| OPEN.contains(&e.as_str())) {
            return None;
        }
        let mut start = left;
        while broken(start) {
            start = start.trim_end_matches('\\').trim_end();
        }
        let gap = tail.len() - tail.trim_start().len();
        // (the indent of the text after it stays)
        let end = tail[..gap].rfind('\n').map_or(gap, |i| i + 1);
        let mut place = Self::over(src, start.len()..start.len());
        let rest = Self::over(src, off + end..off + end);
        (place.range.end, place.after) = (off + end, rest.after);
        Some(place)
    }

    /// `tex` there, the caret at its MARK or after it.
    pub fn edit(&self, tex: &str) -> Edit {
        let tex = format!(
            "{}{}{}",
            self.before,
            super::caret::mark_end(tex),
            self.after
        );
        Edit::marked(self.range.clone(), &tex)
    }

    /// Where `tex` goes: a float (a figure, a table) at the top level, where LaTeX lets it move.
    pub fn for_tex(&self, src: &str, tex: &str) -> Self {
        if !tex.starts_with("\\begin{figure") && !tex.starts_with("\\begin{table") {
            return self.clone();
        }
        let at = outside(src, self.range.start, false, |env| env != "document");
        match at == self.range.start {
            true => self.clone(),
            false => Self::over(src, at..at),
        }
    }

    /// Whether it lies in the text itself, not in a quote, a box or an environment: where a
    /// heading can go.
    pub fn top_level(&self, src: &str) -> bool {
        envs_at(src, self.range.start)
            .iter()
            .all(|e| e == "document")
    }
}

/// Environments whose empty paragraphs are the document's, in effect.
const OPEN: &[&str] = &["document", "abstract", "quote", "quotation"];

/// `at`, or if it is inside an environment `out` names, the end of the outermost one (`above`:
/// its start).
fn outside(src: &str, at: usize, above: bool, out: impl Fn(&str) -> bool) -> usize {
    let mut open: Vec<(usize, String)> = vec![];
    for (from, to, tok) in tokens(src) {
        if from >= at && !open.iter().any(|(_, name)| out(name)) {
            break;
        }
        match tok {
            Tok::Begin(name) => open.push((from, name)),
            Tok::End(name) => {
                let Some(i) = open.iter().rposition(|(_, n)| *n == name) else {
                    continue;
                };
                let first = open.iter().position(|(_, n)| out(n));
                if from >= at && first == Some(i) {
                    return if above { open[i].0 } else { to };
                }
                open.truncate(i);
            }
            Tok::Item => {}
        }
    }
    at
}

/// TikZ pictures to start from, for the Insert tab: a name and the TeX, its caret at MARK. Plain
/// TikZ, no libraries, so only `\usepackage{tikz}` is needed.
pub const TIKZ: &[(&str, &str)] = &[
    (
        "Shapes and arrows",
        "\\begin{center}\n\\begin{tikzpicture}\n  \\draw[thick] (0,0) rectangle (2,1);\n  \\draw[->, thick] (2,0.5) -- (3.5,0.5);\n  \\draw[thick] (4,0.5) circle (0.5);\u{E001}\n\\end{tikzpicture}\n\\end{center}",
    ),
    (
        "Axes and curve",
        "\\begin{center}\n\\begin{tikzpicture}\n  \\draw[->] (-0.2,0) -- (4,0) node[right] {$x$};\n  \\draw[->] (0,-0.2) -- (0,3) node[above] {$y$};\n  \\draw[thick, blue, domain=0:3.4, samples=60] plot (\\x, {0.25*\\x*\\x});\u{E001}\n\\end{tikzpicture}\n\\end{center}",
    ),
    (
        "Flowchart",
        "\\begin{center}\n\\begin{tikzpicture}\n  \\node[draw, rounded corners] (a) at (0,0) {Start};\n  \\node[draw] (b) at (3,0) {Step};\n  \\node[draw, rounded corners] (c) at (6,0) {End};\u{E001}\n  \\draw[->] (a) -- (b);\n  \\draw[->] (b) -- (c);\n\\end{tikzpicture}\n\\end{center}",
    ),
    (
        "Graph",
        "\\begin{center}\n\\begin{tikzpicture}\n  \\node[draw, circle] (1) at (0,0) {1};\n  \\node[draw, circle] (2) at (2,1) {2};\n  \\node[draw, circle] (3) at (2,-1) {3};\u{E001}\n  \\draw (1) -- (2) -- (3) -- (1);\n\\end{tikzpicture}\n\\end{center}",
    ),
    (
        "Grid",
        "\\begin{center}\n\\begin{tikzpicture}\n  \\draw[help lines] (0,0) grid (4,3);\n  \\draw[->] (0,0) -- (4,0);\n  \\draw[->] (0,0) -- (0,3);\u{E001}\n\\end{tikzpicture}\n\\end{center}",
    ),
];

/// A figure showing `file` (relative to the document), its caption the caret's place.
pub fn figure(file: &str, label: &str, caption: &str) -> String {
    format!(
        "\\begin{{figure}}[htbp]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{{{file}}}\n  \\caption{{{caption}{MARK}}}\n  \\label{{{label}}}\n\\end{{figure}}"
    )
}

/// An empty table of `rows` and `cols` as `class` has its own, the caret in its first cell.
pub fn table(rows: usize, cols: usize, label: &str, class: &Class) -> String {
    let cell = |r, c| match (r, c) {
        (0, 0) => format!("Column 1{MARK}"),
        (0, c) => format!("Column {}", c + 1),
        _ => String::new(),
    };
    let cells: Vec<Vec<String>> = (0..rows)
        .map(|r| (0..cols).map(|c| cell(r, c)).collect())
        .collect();
    table_of(&cells, "Table", label, class)
}

/// The rows `cells` as a table with its caption over it, as `class` has its own.
pub fn table_of(cells: &[Vec<String>], caption: &str, label: &str, class: &Class) -> String {
    let Tables {
        rules: [over, header, under],
        within,
        place,
        tight,
    } = class.tables;
    let place = match place {
        "" => String::new(),
        p => format!("[{p}]"),
    };
    let mut lines = vec![
        format!("\\begin{{table}}{place}"),
        "  \\centering".into(),
        format!("  \\caption{{{caption}}}"),
        format!("  \\label{{{label}}}"),
    ];
    lines.extend(tight.then(|| format!("  {ROOM}")));
    lines.extend(within.map(|env| format!("  \\begin{{{env}}}")));
    let cols = cells.first().map_or(0, Vec::len);
    lines.push(format!("  \\begin{{tabular}}{{{}}}", "l".repeat(cols)));
    let rule = |r: &str| (!r.is_empty()).then(|| format!("    {r}"));
    lines.extend(rule(over));
    for (i, row) in cells.iter().enumerate() {
        lines.push(format!("    {} \\\\", row.join(" & ")));
        lines.extend(rule(header).filter(|_| i == 0 && cells.len() > 1));
    }
    lines.extend(rule(under));
    lines.push("  \\end{tabular}".into());
    lines.extend(within.map(|env| format!("  \\end{{{env}}}")));
    lines.push("\\end{table}".into());
    lines.join("\n")
}

/// The room between a caption and the table under it, in a class that leaves none.
pub const ROOM: &str = "\\medskip";

/// A label `prefix:name` not yet in `src` (name from `stem`, kept to letters, digits, `-`).
pub fn new_label(src: &str, prefix: &str, stem: &str) -> String {
    let name: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let name = name.trim_matches('-');
    let name = if name.is_empty() { "1" } else { name };
    let taken = |l: &str| src.contains(&format!("\\label{{{l}}}"));
    let mut label = format!("{prefix}:{name}");
    let mut n = 2;
    while taken(&label) {
        label = format!("{prefix}:{name}-{n}");
        n += 1;
    }
    label
}

/// `\href` to `url` showing `text` (TeX already), or `\url` when there is no text.
pub fn link(url: &str, text: &str) -> String {
    // an address typed without its scheme (`example.com/a`) is a web one
    let url = url.trim();
    let url = if !url.contains(':') && !url.starts_with('#') && url.contains('.') {
        format!("https://{url}")
    } else {
        url.to_string()
    };
    // spaces as %20; a brace the URL cannot balance would end the argument
    let url: String = url
        .trim()
        .chars()
        .map(|c| match c {
            ' ' => "%20".to_string(),
            '{' => "%7B".into(),
            '}' => "%7D".into(),
            '\\' => "%5C".into(),
            c => c.to_string(),
        })
        .collect();
    let url = url.replace('%', "\\%").replace('#', "\\#");
    if text.trim().is_empty() {
        format!("\\url{{{url}}}")
    } else {
        format!("\\href{{{url}}}{{{text}}}")
    }
}

/// A label in the document, with what it names.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub key: String,
    /// Figure, Table, Equation, Section, Item or Label.
    pub kind: &'static str,
    /// Its caption or heading, for the picker.
    pub title: String,
}

impl Label {
    /// The cross-reference to it, as Word writes one: "Figure 2", "(3)".
    pub fn reference(&self) -> String {
        match self.kind {
            "Equation" => format!("(\\ref{{{}}})", self.key),
            "Item" | "Label" => format!("\\ref{{{}}}", self.key),
            k => format!("{k}~\\ref{{{}}}", self.key),
        }
    }
}

/// Find one label without computing the titles of every other label in the document.
pub fn label_at_key(src: &str, key: &str) -> Option<(usize, Label)> {
    let ignored = super::scan::verbatim_regions(src);
    src.match_indices("\\label{").find_map(|(at, _)| {
        if in_comment(src, at)
            || ignored.iter().any(|r| r.contains(&at))
            || !super::scan::is_cmd(src.as_bytes(), at)
        {
            return None;
        }
        let close = group_close(src, at + 6)?;
        if src[at + 7..close].trim() != key {
            return None;
        }
        let (kind, title) = what_is_labelled(src, at, Envs::new(src).open_at(at));
        Some((
            at,
            Label {
                key: key.into(),
                kind,
                title,
            },
        ))
    })
}

/// The labels in `src`, in order.
pub fn labels(src: &str) -> Vec<Label> {
    let mut out = vec![];
    let mut envs = Envs::new(src);
    let mut from = 0;
    while let Some(i) = src[from..].find("\\label{").map(|i| i + from) {
        from = i + 7;
        let Some(close) = group_close(src, i + 6) else {
            continue;
        };
        let key = src[i + 7..close].trim().to_string();
        if key.is_empty() || in_comment(src, i) {
            continue;
        }
        let (kind, title) = what_is_labelled(src, i, envs.open_at(i));
        out.push(Label { key, kind, title });
    }
    out
}

/// Whether `at` is on a line after a `%`.
fn in_comment(src: &str, at: usize) -> bool {
    super::preamble::commented(src, at)
}

/// The files `text` brings in with `\input`, `\include` and `\subfile`: where the command stands, to
/// its `}` or the last letter of a name without braces, and the name it gives.
pub(super) fn includes(text: &str) -> Vec<(std::ops::Range<usize>, String)> {
    scan_includes(text).0
}

/// A dynamic or unfinished filename is not proof that a file is absent.
fn scan_includes(text: &str) -> (Vec<(std::ops::Range<usize>, String)>, bool) {
    let mut out = vec![];
    let mut complete = true;
    let verbatim = super::scan::verbatim_regions(text);
    for cmd in ["\\input", "\\include", "\\subfile"] {
        for (i, _) in text.match_indices(cmd) {
            let open = i + cmd.len();
            // `\inputminted` is another command; a name in a comment is no file
            if text[open..].starts_with(|c: char| c.is_ascii_alphabetic())
                || in_comment(text, i)
                || verbatim.iter().any(|r| r.contains(&i))
            {
                continue;
            }
            let open = open + text[open..].len() - text[open..].trim_start_matches(' ').len();
            let (name, close) = if text[open..].starts_with('{') {
                let Some(close) = group_close(text, open) else {
                    complete = false;
                    continue;
                };
                (&text[open + 1..close], close)
            } else if cmd == "\\input" {
                // TeX's own `\input name`: up to a space, or another command
                let end = text[open..].find(|c: char| c.is_whitespace() || "\\{}%".contains(c));
                let end = end.map_or(text.len(), |end| open + end);
                if end == open || text[end..].starts_with('\\') {
                    complete = false;
                    continue;
                }
                (&text[open..end], end - 1)
            } else {
                complete = false;
                continue;
            };
            let name = name.trim();
            if !name.is_empty() && !name.contains(['\\', '#', '$', '%', '{', '}', '~']) {
                out.push((i..close + 1, name.to_string()));
            } else {
                complete = false;
            }
        }
    }
    out.sort_by_key(|(at, _)| at.start);
    (out, complete)
}

/// The file that `name` in a document whose names count from `dir` means, by the file itself and
/// not the way it was named; none for one that is not there, or by an absolute name.
pub(super) fn brought_in(dir: &Path, name: &str) -> Option<std::path::PathBuf> {
    let found = [format!("{name}.tex"), name.to_string()]
        .into_iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file())?;
    let found = Some(found).filter(|p| p.starts_with(dir))?;
    Some(found.canonicalize().unwrap_or(found))
}

/// `text` (the file `path`) and every .tex file it brings in, and those bring in, in the order
/// LaTeX reads them and each once: the path and the text. Names are relative to `dir`, the
/// folder of the main document, as LaTeX takes them; a file that is not there is left out.
/// `read` gives the text of the others: the disk's, or what is open.
pub fn tex_tree(
    path: &Path,
    text: &str,
    dir: &Path,
    read: &dyn Fn(&Path) -> Option<String>,
) -> Vec<(std::path::PathBuf, String)> {
    checked_tex_tree(path, text, dir, read, None).0
}

/// For new-file initialization, distinguish a complete walk from a partial one.
pub(super) fn checked_tex_tree(
    path: &Path,
    text: &str,
    dir: &Path,
    read: &dyn Fn(&Path) -> Option<String>,
    new_file: Option<&Path>,
) -> (Vec<(std::path::PathBuf, String)>, bool) {
    fn walk(
        path: &Path,
        text: &str,
        dir: &Path,
        read: &dyn Fn(&Path) -> Option<String>,
        new_file: Option<&Path>,
        out: &mut Vec<(std::path::PathBuf, String)>,
    ) -> bool {
        let path = path.canonicalize().unwrap_or(path.to_path_buf());
        if out.iter().any(|(p, _)| *p == path) {
            return true;
        }
        if out.len() >= 200 {
            return false;
        }
        out.push((path, text.to_string()));
        let (names, mut complete) = scan_includes(text);
        for (_, name) in names {
            let Some(p) = brought_in(dir, &name) else {
                // A missing literal cannot contain more inputs. It can still name
                // the file being created, which need not exist on disk yet.
                for candidate in [dir.join(format!("{name}.tex")), dir.join(&name)] {
                    if !candidate.starts_with(dir)
                        || !matches!(candidate.try_exists(), Ok(false))
                        || new_file.is_some_and(|target| {
                            candidate
                                .file_name()
                                .zip(target.file_name())
                                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                        })
                    {
                        complete = false;
                    }
                }
                continue;
            };
            if let Some(t) = read(&p) {
                complete &= walk(&p, &t, dir, read, new_file, out);
            } else {
                complete = false;
            }
        }
        complete
    }
    let mut out = vec![];
    let complete = walk(path, text, dir, read, new_file, &mut out);
    (out, complete)
}

/// The environments open at one place of a text after another, in one reading of it.
struct Envs<'a> {
    src: &'a str,
    /// The backslashes not read yet.
    ahead: std::iter::Peekable<std::str::MatchIndices<'a, char>>,
    /// The names of the open environments, without a star, outermost first.
    open: Vec<&'a str>,
}

impl<'a> Envs<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            ahead: src.match_indices('\\').peekable(),
            open: vec![],
        }
    }

    /// Those open at `at`, which is not before the last place asked about.
    fn open_at(&mut self, at: usize) -> &[&'a str] {
        while let Some((i, _)) = self.ahead.next_if(|(i, _)| *i < at) {
            let rest = &self.src[i + 1..];
            let begin = rest.strip_prefix("begin{");
            let Some(rest) = begin.or_else(|| rest.strip_prefix("end{")) else {
                continue;
            };
            if in_comment(self.src, i) {
                continue;
            }
            let name = rest.split('}').next().unwrap_or("").trim_end_matches('*');
            if begin.is_some() {
                self.open.push(name);
            } else if let Some(p) = self.open.iter().rposition(|n| *n == name) {
                self.open.truncate(p);
            }
        }
        &self.open
    }
}

/// The kind of thing the `\label` at `at` names, with the environments `open` there, and its title.
fn what_is_labelled(src: &str, at: usize, open: &[&str]) -> (&'static str, String) {
    let before = &src[..at];
    let env = open.iter().rev().find(|n| {
        matches!(
            **n,
            "figure"
                | "table"
                | "equation"
                | "align"
                | "gather"
                | "multline"
                | "eqnarray"
                | "enumerate"
        )
    });
    let caption = || {
        // a \caption in the same environment, before or after the label
        let start = open
            .last()
            .and_then(|n| before.rfind(&format!("\\begin{{{n}")))
            .unwrap_or(at);
        let end = src[at..].find("\\end{").map_or(src.len(), |j| at + j);
        // the caption just before the label (a subfigure's come earlier), else after it
        let found = src[start..at]
            .rfind("\\caption{")
            .map(|c| start + c)
            .or_else(|| src[at..end].find("\\caption{").map(|c| at + c));
        found
            .and_then(|c| group_close(src, c + 8).map(|e| plain(&src[c + 9..e])))
            .unwrap_or_default()
    };
    match env.copied() {
        Some("figure") => ("Figure", caption()),
        Some("table") => ("Table", caption()),
        Some("enumerate") => ("Item", String::new()),
        Some(_) => ("Equation", String::new()),
        None => {
            // a heading just before it
            let line_start = before.trim_end().rfind('\n').map_or(0, |i| i + 1);
            let prev = before[line_start..].trim_start();
            match prev.strip_prefix('\\').and_then(|p| {
                let name: String = p.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
                matches!(
                    name.as_str(),
                    "part" | "chapter" | "section" | "subsection" | "subsubsection" | "paragraph"
                )
                .then_some(name)
            }) {
                Some(name) => {
                    let open = before.len() - prev.len();
                    let brace = src[open..].find('{').map(|j| open + j);
                    let title = brace
                        .and_then(|b| group_close(src, b).map(|e| plain(&src[b + 1..e])))
                        .unwrap_or_default();
                    (
                        if name == "chapter" {
                            "Chapter"
                        } else {
                            "Section"
                        },
                        title,
                    )
                }
                None => ("Label", String::new()),
            }
        }
    }
}

/// TeX's accents by the command that puts each on the letter after it, as Unicode's combining marks.
const ACCENTS: &[(&str, char)] = &[
    ("`", '\u{300}'),
    ("'", '\u{301}'),
    ("^", '\u{302}'),
    ("~", '\u{303}'),
    ("=", '\u{304}'),
    ("u", '\u{306}'),
    (".", '\u{307}'),
    ("\"", '\u{308}'),
    ("r", '\u{30a}'),
    ("H", '\u{30b}'),
    ("v", '\u{30c}'),
    ("d", '\u{323}'),
    ("c", '\u{327}'),
    ("k", '\u{328}'),
];

/// The commands that print a letter, or their own name.
const LETTERS: &[(&str, &str)] = &[
    ("ss", "ß"),
    ("o", "ø"),
    ("O", "Ø"),
    ("l", "ł"),
    ("L", "Ł"),
    ("ae", "æ"),
    ("AE", "Æ"),
    ("oe", "œ"),
    ("OE", "Œ"),
    ("aa", "å"),
    ("AA", "Å"),
    ("i", "i"),
    ("j", "j"),
    ("TeX", "TeX"),
    ("LaTeX", "LaTeX"),
    ("LaTeXe", "LaTeXe"),
    ("BibTeX", "BibTeX"),
];

/// Text as a search compares it: in lower case, without accents (`Erdős` is found by `erdos`).
pub fn fold(text: &str) -> String {
    icu_normalizer::DecomposingNormalizer::new_nfkd()
        .normalize(&text.to_lowercase())
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'ø' => 'o',
            'ł' => 'l',
            'đ' => 'd',
            'ı' => 'i',
            c => c,
        })
        .collect()
}

/// TeX as readable text, roughly: commands and braces dropped, accented letters as they print.
pub(super) fn plain(tex: &str) -> String {
    let mut out = String::new();
    let mut chars = tex.chars().peekable();
    let mut accent = None;
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let mut name = String::new();
                while let Some(c) = chars.next_if(|c| c.is_ascii_alphabetic()) {
                    name.push(c);
                }
                if name.is_empty() {
                    name.extend(chars.next());
                } else {
                    // (the space that ends a command is not printed)
                    while chars.next_if_eq(&' ').is_some() {}
                }
                let find = |(n, _): &&(&str, char)| *n == name;
                if let Some((_, mark)) = ACCENTS.iter().find(find) {
                    accent = Some(*mark);
                } else if let Some((_, text)) = LETTERS.iter().find(|(n, _)| *n == name) {
                    out.push_str(text);
                    out.extend(accent.take());
                } else if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
                    out.push_str(&name);
                }
            }
            '{' | '}' | '$' => {}
            '~' => out.push(' '),
            c => {
                out.push(c);
                out.extend(accent.take());
            }
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    icu_normalizer::ComposingNormalizer::new_nfc()
        .normalize(&out)
        .into_owned()
}

/// The names of an `author` field as a citation gives them: "Knuth", "Knuth and Lamport",
/// "Knuth et al.".
fn cited(names: &str) -> String {
    // its words, a group being one: `{World Health Organization}`, `Erd{\H o}s`
    let mut words: Vec<String> = vec![];
    let mut depth = 0;
    for part in names.split_whitespace() {
        match words.last_mut().filter(|_| depth > 0) {
            Some(word) => *word += &format!(" {part}"),
            None => words.push(part.into()),
        }
        depth += super::scan::depth(part);
    }
    let people: Vec<String> = words
        .split(|w| w == "and")
        .map(|name| {
            // `Knuth, Donald` begins with the surname; in `Ludwig van Beethoven` it begins at the
            // first small letter, else it is the last word
            let comma = name.iter().position(|w| w.ends_with(','));
            let from = name.iter().position(|w| w.starts_with(char::is_lowercase));
            let surname = match comma {
                Some(end) => &name[..=end],
                None => &name[from.unwrap_or(name.len().saturating_sub(1))..],
            };
            plain(surname.join(" ").trim_end_matches(','))
        })
        .collect();
    match people.as_slice() {
        [one] => one.clone(),
        [one, two] if two != "others" => format!("{one} and {two}"),
        [one, ..] => format!("{one} et al."),
        [] => String::new(),
    }
}

/// Whether a document of these files says where its references come from.
pub fn has_bibliography(texts: &[&str]) -> bool {
    let commands = [
        "\\bibliography",
        "\\addbibresource",
        "\\nobibliography",
        "\\putbib",
        "\\begin{thebibliography}",
        ".bbl}",
    ];
    texts.iter().any(|t| commands.iter().any(|c| is_live(t, c)))
}

fn is_live(src: &str, token: &str) -> bool {
    super::scan::find_live_token(
        src,
        0..src.len(),
        token,
        &super::scan::verbatim_regions(src),
    )
    .is_some()
}

/// What makes a document whose main file is `main` (`others`: its other files) print what it
/// cites from `bibs` (their paths from its folder), in the way it is set up for: the text put in
/// at each place of `main`, and its commands. `house` is the text of its class and of its own
/// packages. None when it has a bibliography, or is no document.
#[allow(clippy::type_complexity)]
pub fn link_bibliography(
    main: &str,
    others: &[&str],
    bibs: &[String],
    house: &str,
) -> Option<(Vec<(usize, String)>, Vec<String>)> {
    let texts: Vec<&str> = [main].into_iter().chain(others.iter().copied()).collect();
    if bibs.is_empty() || has_bibliography(&texts) {
        return None;
    }
    let begin = super::preamble::begin_document(main)?;
    let verbatim = super::scan::verbatim_regions(main);
    let end = "\\end{document}";
    let end = super::scan::find_live_token(main, begin..main.len(), end, &verbatim)?;
    let class = super::command::find_cmd(main, 0..begin, "documentclass")?;
    let options = class.opts.map_or("", |o| &main[o]);
    let class = main[class.arg?].trim();
    let uses = super::preamble::uses(main);
    let package = |name: &str| {
        uses.iter()
            .find(|(_, names)| names.iter().any(|n| n == name))
    };
    let house: String = house
        .lines()
        .map(|l| &l[..super::scan::comment_start(l).unwrap_or(l.len())])
        .collect::<Vec<_>>()
        .join("\n");
    // (revtex sets its own, by its society's options)
    let set = house.contains("\\bibliographystyle{") || class.starts_with("revtex4");
    let biblatex = package("biblatex").is_some()
        || options.split(',').any(|o| o.trim() == "biblatex")
        || (house.contains("{biblatex}") && !set);
    let (mut edits, mut added) = (vec![], vec![]);
    if biblatex {
        for bib in bibs {
            added.push(format!("\\addbibresource{{{bib}}}"));
        }
        let after = package("biblatex").map_or(begin, |(c, _)| {
            let line = main[c.end..begin].find('\n');
            line.map_or(begin, |i| c.end + i + 1)
        });
        let own_line = main[..after].is_empty() || main[..after].ends_with('\n');
        let line = if own_line { "" } else { "\n" };
        edits.push((after, format!("{line}{}\n", added.join("\n"))));
        if texts.iter().any(|t| is_live(t, "\\printbibliography")) {
            return Some((edits, added));
        }
        added.push("\\printbibliography".into());
    } else {
        if !set && !texts.iter().any(|t| is_live(t, "\\bibliographystyle")) {
            let natbib = super::preamble::loads(main, "natbib")
                // (mnras loads it only when asked)
                || house.contains("{natbib}") && (class != "mnras" || options.contains("natbib"));
            let own = classes::named(class).bib;
            let style = match own {
                Some(_) if class == "elsarticle" && options.contains("authoryear") => {
                    "elsarticle-harv"
                }
                Some((_, style)) if natbib => style,
                Some((style, _)) => style,
                // (plain stops natbib, whose citations are by author and year)
                None if natbib => "plainnat",
                None => "plain",
            };
            added.push(format!("\\bibliographystyle{{{style}}}"));
        }
        let names = bibs.iter().map(|b| b.strip_suffix(".bib").unwrap_or(b));
        let names = names.collect::<Vec<_>>().join(",");
        added.push(format!("\\bibliography{{{names}}}"));
    }
    let from = if biblatex { bibs.len() } else { 0 };
    let mut print = added[from..].join("\n");
    if class == "beamer" {
        print =
            format!("\\begin{{frame}}[allowframebreaks]{{References}}\n{print}\n\\end{{frame}}");
    }
    let gap = match &main[..end] {
        text if text.ends_with("\n\n") => "",
        text if text.ends_with('\n') => "\n",
        _ => "\n\n",
    };
    edits.push((end, format!("{gap}{print}\n")));
    Some((edits, added))
}

/// The .bib files `src` (in `dir`) cites from: those `\bibliography` and `\addbibresource`
/// name, else every .bib in `dir`.
pub fn bib_files(src: &str, dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    for cmd in ["\\bibliography", "\\addbibresource"] {
        let mut from = 0;
        while let Some(i) = src[from..].find(cmd).map(|i| i + from) {
            from = i + cmd.len();
            // \addbibresource[options]{file}
            let mut open = from;
            if src[open..].starts_with('[') {
                match src[open..].find(']') {
                    Some(e) => open += e + 1,
                    None => continue,
                }
            }
            if !src[open..].starts_with('{') || in_comment(src, i) {
                continue;
            }
            let Some(close) = group_close(src, open) else {
                continue;
            };
            for name in src[open + 1..close].split(',') {
                let name = name.trim();
                let name = if name.ends_with(".bib") {
                    name.to_string()
                } else {
                    format!("{name}.bib")
                };
                out.push(dir.join(name));
            }
        }
    }
    if out.is_empty()
        && let Ok(rd) = std::fs::read_dir(dir)
    {
        out = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "bib"))
            .collect();
        out.sort();
    }
    out
}

/// An entry of a .bib file.
#[derive(Debug, Clone, PartialEq)]
pub struct BibEntry {
    pub key: String,
    pub kind: String,
    pub title: String,
    pub author: String,
    /// The authors as a citation names them.
    pub by: String,
    pub year: String,
}

/// The entries of a .bib file's text.
pub fn bib_entries(bib: &str) -> Vec<BibEntry> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(at) = bib[from..].find('@').map(|i| i + from) {
        from = at + 1;
        let Some(open) = bib[at..].find(['{', '(']).map(|i| at + i) else {
            break;
        };
        let kind = bib[at + 1..open].trim().to_ascii_lowercase();
        if kind.is_empty()
            || !kind.chars().all(|c| c.is_ascii_alphabetic())
            || ["comment", "string", "preamble"].contains(&kind.as_str())
        {
            continue;
        }
        // @article{…} or @article(…)
        let body_end = if bib[open..].starts_with('(') {
            bib[open..].find(")\n").map_or(bib.len(), |i| open + i)
        } else {
            group_close(bib, open).unwrap_or(bib.len())
        };
        let body = &bib[open + 1..body_end];
        let Some((key, fields)) = body.split_once(',') else {
            continue;
        };
        let field = |name: &str| {
            field_of(fields, name)
                .map(|v| plain(&v))
                .unwrap_or_default()
        };
        let names = ["author", "editor", "organization"];
        let names = names.iter().find_map(|n| field_of(fields, n));
        let names = names.unwrap_or_default();
        // biblatex's `date = {2019-05-01}`
        let year = field_of(fields, "year").or_else(|| {
            let date = field_of(fields, "date")?;
            Some(date.get(..4)?.to_string())
        });
        out.push(BibEntry {
            key: key.trim().to_string(),
            kind,
            title: field("title"),
            author: plain(&names),
            by: cited(&names),
            year: year.map(|y| plain(&y)).unwrap_or_default(),
        });
        from = body_end;
    }
    out
}

/// The value of field `name` in a .bib entry's fields: `{…}`, `"…"` or a bare word.
fn field_of(fields: &str, name: &str) -> Option<String> {
    let lower = fields.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name).map(|i| i + from) {
        from = i + name.len();
        let ok_before = i == 0 || !lower.as_bytes()[i - 1].is_ascii_alphanumeric();
        let rest = fields[from..].trim_start();
        if !ok_before || !rest.starts_with('=') {
            continue;
        }
        let v = rest[1..].trim_start();
        let start = fields.len() - v.len();
        return Some(match v.chars().next()? {
            '{' => fields[start + 1..group_close(fields, start)?].to_string(),
            '"' => v[1..].split('"').next()?.to_string(),
            _ => v.split([',', '\n']).next()?.trim().to_string(),
        });
    }
    None
}

impl BibEntry {
    /// Who and when, as the text cites it: "Knuth and Lamport (1984)".
    pub fn cited(&self) -> String {
        match (self.by.as_str(), self.year.as_str()) {
            ("", year) => year.into(),
            (by, "") => by.into(),
            (by, year) => format!("{by} ({year})"),
        }
    }
}

/// What a list shows for an entry: author, year and title.
pub fn bib_line(e: &BibEntry) -> String {
    let parts = [e.cited(), e.title.clone()];
    let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    parts.join(" — ")
}

/// The image formats LuaLaTeX's graphicx reads.
pub const IMAGE_TYPES: &[&str] = &["png", "jpg", "jpeg", "pdf"];

/// `bytes` saved as `figures/<name>` beside the document in `dir` (a name taken by another
/// file gets a number; the same picture again is the file already there), as the path the
/// document names it by.
pub fn save_into_figures(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<String> {
    let figures = dir.join("figures");
    std::fs::create_dir_all(&figures)?;
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_whitespace() || "%#{}\\~$&^\"".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, "png"));
    // one dot only: graphicx takes the first one for the extension's
    let stem = stem.replace('.', "-");
    let stem = if stem.is_empty() {
        "image".into()
    } else {
        stem
    };
    let mut file = format!("{stem}.{ext}");
    let mut n = 2;
    loop {
        let p = figures.join(&file);
        match std::fs::read(&p) {
            Ok(old) if old == bytes => break,
            Ok(_) => {
                file = format!("{stem}-{n}.{ext}");
                n += 1;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                use std::io::Write;
                let mut file = std::fs::File::create_new(&p)?;
                file.write_all(bytes)?;
                break;
            }
            Err(e) => return Err(e),
        }
    }
    Ok(format!("figures/{file}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_tikz_templates_are_whole_pictures_with_a_caret() {
        for (name, tex) in super::TIKZ {
            assert_eq!(tex.matches(super::MARK).count(), 1, "{name}");
            assert!(crate::document::scan::balanced(tex), "{name}");
            assert!(tex.contains("\\begin{tikzpicture}") && tex.contains("\\end{tikzpicture}"));
        }
    }

    use super::*;

    /// `src` with X put at the block edge marked |, over what is marked < or under what is not.
    fn put(src: &str) -> String {
        let above = src.contains('<');
        let at = src.find(['|', '<']).unwrap();
        let mut src = src.replace(['|', '<'], "");
        let e = Place::at(&src, at, above).edit("X");
        assert!(e.text[..e.caret - e.range.start].ends_with('X'));
        src.replace_range(e.range, &e.text);
        src
    }

    #[test]
    fn a_new_block_has_blank_lines_around_it_and_no_more() {
        // between paragraphs, from either side
        assert_eq!(put("a|\n\nb"), "a\n\nX\n\nb");
        assert_eq!(put("a\n\n<b"), "a\n\nX\n\nb");
        // at the text's edges
        let doc = |t: &str| format!("\\begin{{document}}\n{t}\n\\end{{document}}\n");
        assert_eq!(put(&doc("<a")), doc("X\n\na"));
        assert_eq!(put(&doc("a|")), doc("a\n\nX"));
        assert_eq!(put("a|"), "a\n\nX");
        assert_eq!(put("<a"), "X\n\na");
        // where text follows on the next line, or on the same one, it stays a paragraph of its own
        assert_eq!(put("\\[x\\]|\nso b"), "\\[x\\]\n\nX\n\nso b");
        assert_eq!(put("\\[x\\]| so b"), "\\[x\\]\n\nX\n\n so b");
        assert_eq!(put("a|\n\\section{B}"), "a\n\nX\n\n\\section{B}");
        // a quote's paragraphs take one in between them
        assert_eq!(
            put("\\begin{quote}\na|\n\nb\n\\end{quote}"),
            "\\begin{quote}\na\n\nX\n\nb\n\\end{quote}"
        );
    }

    #[test]
    fn a_new_block_never_goes_into_a_float_a_table_or_code() {
        let around = [
            "\\begin{figure}\n  \\caption{A@}\n\\end{figure}",
            "\\begin{table}\\begin{tabular}{l}a@ \\\\\\end{tabular}\\end{table}",
            "\\begin{verbatim}\na@\n\nb\n\\end{verbatim}",
            "\\begin{align*}\na@\n\\end{align*}",
        ];
        for inside in around {
            let whole = inside.replace('@', "");
            let at = |mark| format!("p\n\n{}\n\nq", inside.replace('@', mark));
            assert_eq!(put(&at("|")), format!("p\n\n{whole}\n\nX\n\nq"));
            assert_eq!(put(&at("<")), format!("p\n\nX\n\n{whole}\n\nq"));
        }
    }

    #[test]
    fn a_float_goes_after_the_environment_it_cannot_be_in() {
        let src = "\\begin{document}\n\\begin{quote}\na\n\nb\n\\end{quote}\n\\end{document}";
        let place = Place::at(src, src.find("a\n").unwrap() + 1, false);
        assert!(!place.top_level(src));
        assert_eq!(place.for_tex(src, "text"), place);
        let float = place.for_tex(src, "\\begin{figure}");
        assert_eq!(float.range.start, src.find("\n\\end{document}").unwrap());
        assert_eq!((&*float.before, &*float.after), ("\n\n", ""));
    }

    #[test]
    fn an_empty_paragraph_is_what_enter_leaves() {
        // (| is the caret; what is put there leaves nothing of the empty paragraph)
        let put = |src: &str| {
            let at = src.find('|').unwrap();
            let mut src = src.replace('|', "");
            let e = Place::empty(&src, at)?.edit("X");
            src.replace_range(e.range, &e.text);
            Some(src)
        };
        let some = |s: &str| Some(s.to_string());
        assert_eq!(put("a\n\n|\n\nb"), some("a\n\nX\n\nb"));
        assert_eq!(put("a\\\\\\\\\n|\n\nb"), some("a\n\nX\n\nb"));
        assert_eq!(put("a\\\\\n|"), some("a\n\nX"));
        assert_eq!(
            put("\\begin{document}\n|\n\\end{document}"),
            some("\\begin{document}\nX\n\\end{document}")
        );
        // text beside it, a list's item, a table's row, code: not one
        for src in [
            "a|",
            "|a",
            "a\n\n|b",
            "a b| c",
            "a\n|\nb",
            "\\begin{itemize}\n\\item a\n\n|\n\\end{itemize}",
            "\\begin{tabular}{l}\na \\\\\n|\n\\end{tabular}",
            "\\begin{verbatim}\na\n\n|\n\\end{verbatim}",
        ] {
            assert_eq!(put(src), None, "{src:?}");
        }
    }

    /// How each kind of document is made to print its references, exactly.
    #[test]
    fn a_bibliography_is_linked_as_the_document_is_set_up() {
        let link = |main: &str, others: &[&str], house: &str| {
            let (edits, added) = link_bibliography(main, others, &["refs.bib".into()], house)?;
            let mut out = main.to_string();
            for (at, text) in edits.iter().rev() {
                out.insert_str(*at, text);
            }
            // once is enough
            assert_eq!(
                link_bibliography(&out, others, &["b.bib".into()], house),
                None
            );
            assert!(added.iter().all(|a| out.contains(a.as_str())));
            Some(out)
        };
        let doc = |class: &str, pre: &str, body: &str| {
            format!("\\documentclass{class}\n{pre}\\begin{{document}}\n{body}\\end{{document}}\n")
        };
        let bibtex =
            |style: &str| format!("\\bibliographystyle{{{style}}}\n\\bibliography{{refs}}\n");
        for (class, pre, house, style) in [
            ("{article}", "", "", "plain"),
            (
                "[12pt]{report}",
                "\\usepackage[round]{natbib}\n",
                "",
                "plainnat",
            ),
            ("{book}", "% \\usepackage{biblatex}\n", "", "plain"),
            (
                "[conference]{IEEEtran}",
                "\\usepackage{cite}\n",
                "",
                "IEEEtran",
            ),
            (
                "{elsarticle}",
                "",
                "\\RequirePackage[\\@biboptions]{natbib}",
                "elsarticle-num",
            ),
            ("[authoryear]{elsarticle}", "", "", "elsarticle-harv"),
            // a conference's own package
            (
                "{article}",
                "\\usepackage{neurips}\n",
                "\\RequirePackage{natbib}",
                "plainnat",
            ),
        ] {
            assert_eq!(
                link(&doc(class, pre, "Text.\n"), &[], house).unwrap(),
                doc(class, pre, &format!("Text.\n\n{}", bibtex(style))),
                "{class}"
            );
        }
        // the class sets the style, or the document does, in any of its files
        let alone = "Text.\n\n\\bibliography{refs}\n";
        let revtex = doc("[prl]{revtex4-2}", "", "Text.\n");
        assert_eq!(
            link(&revtex, &[], "").unwrap(),
            doc("[prl]{revtex4-2}", "", alone)
        );
        let house = "  \\bibliographystyle{sn-basic}% as asked";
        assert_eq!(
            link(&doc("{sn-jnl}", "", "Text.\n"), &[], house).unwrap(),
            doc("{sn-jnl}", "", alone)
        );
        let styled = "\\bibliographystyle{unsrt}\n";
        assert_eq!(
            link(&doc("{article}", styled, "Text.\n"), &[], "").unwrap(),
            doc("{article}", styled, alone)
        );
        assert_eq!(
            link(&doc("{article}", "", "Text.\n"), &[styled], "").unwrap(),
            doc("{article}", "", alone)
        );
        // biblatex
        let pre = "\\usepackage[style=apa]{biblatex}\n\\usepackage{amsmath}\n";
        let with = "\\usepackage[style=apa]{biblatex}\n\\addbibresource{refs.bib}\n\\usepackage{amsmath}\n";
        assert_eq!(
            link(&doc("{article}", pre, "Text.\n\n"), &[], "").unwrap(),
            doc("{article}", with, "Text.\n\n\\printbibliography\n")
        );
        let print = "Text.\n\\printbibliography[heading=none]\n\\appendix\n";
        assert_eq!(
            link(&doc("{article}", pre, print), &[], "").unwrap(),
            doc("{article}", with, print)
        );
        // slides take it in a frame
        assert_eq!(
            link(&doc("{beamer}", "", "Text.\n\n"), &[], "").unwrap(),
            doc(
                "{beamer}",
                "",
                &format!(
                    "Text.\n\n\\begin{{frame}}[allowframebreaks]{{References}}\n{}\\end{{frame}}\n",
                    bibtex("plain")
                )
            )
        );
        // never a second one, whatever its form and file
        for own in [
            "\\bibliography{mine}\n",
            "\\begin{thebibliography}{9}\n\\end{thebibliography}\n",
            "\\input{main.bbl}\n",
        ] {
            assert_eq!(link(&doc("{article}", "", own), &[], ""), None, "{own}");
            assert_eq!(link(&doc("{article}", "", ""), &[own], ""), None, "{own}");
        }
        assert_eq!(link("\\section{A chapter}", &[], ""), None);
    }

    #[test]
    fn includes_are_the_files_a_text_brings_in_in_order() {
        let t = "\\input{a} text \\include{b/c}\n% \\input{no}\n\\inputminted{x}{y}\n\\subfile{d.e} \\input {f}\n\\input{\\jobname}";
        let names: Vec<_> = includes(t).into_iter().map(|(_, n)| n).collect();
        assert_eq!(names, ["a", "b/c", "d.e", "f"]);
        // TeX's own form, to the last byte of the name
        let t = "\\input ch/a % \\input no\n\\input\\x \\input ch/é";
        let found: Vec<_> = includes(t).into_iter().map(|(r, n)| (&t[r], n)).collect();
        let want = ["ch/a", "ch/é"].map(|n| (format!("\\input {n}"), n.to_string()));
        assert_eq!(found.len(), 2);
        assert!(
            found
                .iter()
                .zip(&want)
                .all(|(f, w)| f.0 == w.0 && f.1 == w.1)
        );
    }

    #[test]
    fn the_tree_is_each_file_once_in_reading_order_and_survives_a_loop() {
        let d = std::env::temp_dir().join(format!("rtd-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("ch")).unwrap();
        let w = |f: &str, t: &str| std::fs::write(d.join(f), t).unwrap();
        w(
            "main.tex",
            "\\input{ch/one}\\input{ch/two.tex}\\input{ch/one}\\input{gone}",
        );
        w("ch/one.tex", "one \\input{ch/three}");
        w("ch/two.tex", "two \\input{main}");
        w("ch/three.tex", "three");
        let main = std::fs::read_to_string(d.join("main.tex")).unwrap();
        let tree = tex_tree(&d.join("main.tex"), &main, &d, &|p| {
            std::fs::read_to_string(p).ok()
        });
        let names: Vec<_> = tree
            .iter()
            .map(|(p, _)| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, ["main.tex", "one.tex", "three.tex", "two.tex"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn labels_know_what_they_name() {
        let src = "\\section{Intro}\\label{sec:intro}\n\nText.\n\n\\begin{figure}\n  \\includegraphics{a}\n  \\caption{A \\emph{nice} plot}\n  \\label{fig:a}\n\\end{figure}\n\n\\begin{equation}\n  x\\label{eq:x}\n\\end{equation}\n% \\label{gone}\n";
        let l = labels(src);
        let got: Vec<_> = l
            .iter()
            .map(|l| (l.key.as_str(), l.kind, l.title.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("sec:intro", "Section", "Intro"),
                ("fig:a", "Figure", "A nice plot"),
                ("eq:x", "Equation", ""),
            ]
        );
        assert_eq!(l[1].reference(), "Figure~\\ref{fig:a}");
        assert_eq!(l[2].reference(), "(\\ref{eq:x})");
        // a commented-out figure is not one; a figure's own caption, not its subfigure's
        let s2 = "% \\begin{figure}\n\\section{A}\\label{a}\n\\begin{figure}\n\\begin{subfigure}{1in}\\caption{Sub}\\label{s}\\end{subfigure}\n\\caption{Whole}\\label{w}\n\\end{figure}";
        let l2 = labels(s2);
        let got: Vec<_> = l2
            .iter()
            .map(|l| (l.key.as_str(), l.kind, l.title.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("a", "Section", "A"),
                ("s", "Figure", "Sub"),
                ("w", "Figure", "Whole")
            ]
        );
        assert_eq!(new_label(src, "fig", "a"), "fig:a-2");
        assert_eq!(new_label(src, "fig", "My Plot.png"), "fig:my-plot-png");
    }

    #[test]
    fn bib_entries_are_read() {
        let bib = "@comment{x}\n@Article{knuth84,\n  author = {Knuth, Donald E. and Other, A.},\n  title = \"Literate {P}rogramming\",\n  year = 1984,\n}\n@book{lamport, title={\\LaTeX: A Document Preparation System}, author={Leslie Lamport}, year={1994}}";
        let e = bib_entries(bib);
        assert_eq!(e.len(), 2);
        let p = bib_entries("@book(lamport,\n  title = {A Book},\n  year = 1994\n)\n");
        assert_eq!(
            (p[0].key.as_str(), p[0].title.as_str()),
            ("lamport", "A Book")
        );
        assert_eq!(e[0].key, "knuth84");
        assert_eq!(e[0].title, "Literate Programming");
        assert_eq!(e[0].year, "1984");
        assert_eq!(
            bib_line(&e[0]),
            "Knuth and Other (1984) — Literate Programming"
        );
        assert_eq!(e[1].key, "lamport");
        assert_eq!(e[1].title, "LaTeX: A Document Preparation System");
    }

    #[test]
    fn sources_are_named_as_a_citation_names_them() {
        let by = |author: &str| {
            let bib = format!("@article{{k,\n author = {{{author}}},\n date = {{2019-05-01}}\n}}");
            bib_entries(&bib).remove(0).cited()
        };
        assert_eq!(by(r#"M{\"u}ller, Jane"#), "Müller (2019)");
        assert_eq!(
            by(r"Paul Erd{\H o}s and Alfr\'ed R\'{e}nyi"),
            "Erdős and Rényi (2019)"
        );
        assert_eq!(
            by("van der Waals, J. and B and C"),
            "van der Waals et al. (2019)"
        );
        assert_eq!(by("Ludwig van Beethoven"), "van Beethoven (2019)");
        assert_eq!(
            by("{World Health Organization and Others}"),
            "World Health Organization and Others (2019)"
        );
        assert_eq!(by("Vaswani, A. and others"), "Vaswani et al. (2019)");
        assert_eq!(by(r"S{\o}ren \v{S}ikic"), "Šikic (2019)");
        assert_eq!(fold("Erdős, Müller, Søren"), "erdos, muller, soren");
    }

    #[test]
    fn pictures_go_into_figures() {
        let dir = std::env::temp_dir().join(format!("rtd-fig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            save_into_figures(&dir, "my plot.png", b"a").unwrap(),
            "figures/my-plot.png"
        );
        assert_eq!(
            save_into_figures(&dir, "my plot.png", b"a").unwrap(),
            "figures/my-plot.png"
        );
        assert_eq!(
            save_into_figures(&dir, "my plot.png", b"b").unwrap(),
            "figures/my-plot-2.png"
        );
        assert_eq!(
            save_into_figures(&dir, "a.b.c.jpg", b"c").unwrap(),
            "figures/a-b-c.jpg"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snippets() {
        assert_eq!(
            link("https://x.org/#a", "site"),
            "\\href{https://x.org/\\#a}{site}"
        );
        assert_eq!(link("https://x.org", ""), "\\url{https://x.org}");
        assert_eq!(
            link("example.com/a", "t"),
            "\\href{https://example.com/a}{t}"
        );
        assert_eq!(link("mailto:a@b.org", "t"), "\\href{mailto:a@b.org}{t}");
        assert_eq!(
            link(" https://x.org/a b{c} ", "t"),
            "\\href{https://x.org/a\\%20b\\%7Bc\\%7D}{t}"
        );
    }

    /// A new table as the guide of each class has its own, to the byte.
    #[test]
    fn a_new_table_is_its_journals() {
        let new = |class: &str, rows| table(rows, 2, "tab:1", classes::named(class));
        assert_eq!(
            new("article", 2),
            format!(
                r"\begin{{table}}[htbp]
  \centering
  \caption{{Table}}
  \label{{tab:1}}
  \medskip
  \begin{{tabular}}{{ll}}
    \toprule
    Column 1{MARK} & Column 2 \\
    \midrule
     &  \\
    \bottomrule
  \end{{tabular}}
\end{{table}}"
            )
        );
        assert_eq!(
            new("IEEEtran", 3),
            format!(
                r"\begin{{table}}[!t]
  \centering
  \caption{{Table}}
  \label{{tab:1}}
  \begin{{tabular}}{{ll}}
    \hline
    Column 1{MARK} & Column 2 \\
    \hline
     &  \\
     &  \\
    \hline
  \end{{tabular}}
\end{{table}}"
            )
        );
        assert_eq!(
            new("revtex4-2", 2),
            format!(
                r"\begin{{table}}[htbp]
  \centering
  \caption{{Table}}
  \label{{tab:1}}
  \begin{{ruledtabular}}
  \begin{{tabular}}{{ll}}
    Column 1{MARK} & Column 2 \\
    \hline
     &  \\
  \end{{tabular}}
  \end{{ruledtabular}}
\end{{table}}"
            )
        );
        // a header with nothing under it has no line of its own; mnras prints a placement
        assert!(!new("article", 1).contains("midrule"));
        assert!(new("mnras", 2).starts_with("\\begin{table}\n"));
        // elsewhere the class leaves the room under the caption itself
        for (class, room) in [("elsarticle", true), ("acmart", false), ("llncs", false)] {
            assert_eq!(new(class, 2).contains(ROOM), room, "{class}");
        }
    }
}
