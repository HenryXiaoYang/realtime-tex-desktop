// What the Insert tab puts in: a figure for a picture, a table, a cross-reference, a
// citation, a link; and what it offers to point at — the labels in the document and the
// entries of its .bib files.
use super::caret::MARK;
use super::scan::group_close;
use std::path::Path;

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

/// A `rows` × `cols` table with lines, its header row named, the caret in its first cell.
pub fn table(rows: usize, cols: usize, label: &str) -> String {
    let mut t = format!(
        "\\begin{{table}}[htbp]\n  \\centering\n  \\begin{{tabular}}{{|{}}}\n    \\hline\n",
        "l|".repeat(cols)
    );
    for r in 0..rows {
        let cells: Vec<String> = (0..cols)
            .map(|c| match (r, c) {
                (0, 0) => format!("Column 1{MARK}"),
                (0, c) => format!("Column {}", c + 1),
                _ => String::new(),
            })
            .collect();
        t.push_str(&format!("    {} \\\\\n    \\hline\n", cells.join(" & ")));
    }
    t.push_str(&format!(
        "  \\end{{tabular}}\n  \\caption{{Table}}\n  \\label{{{label}}}\n\\end{{table}}"
    ));
    t
}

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
        let (kind, title) = what_is_labelled(src, at);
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
        let (kind, title) = what_is_labelled(src, i);
        out.push(Label { key, kind, title });
    }
    out
}

/// Whether `at` is on a line after a `%`.
fn in_comment(src: &str, at: usize) -> bool {
    super::preamble::commented(src, at)
}

/// The files `text` brings in with `\input`, `\include` and `\subfile`, by the names it gives.
fn includes(text: &str) -> Vec<String> {
    let mut out = vec![];
    for cmd in ["\\input", "\\include", "\\subfile"] {
        for (i, _) in text.match_indices(cmd) {
            let open = i + cmd.len();
            // `\inputminted` is another command; a name in a comment is no file
            if text[open..].starts_with(|c: char| c.is_ascii_alphabetic()) || in_comment(text, i) {
                continue;
            }
            let open = open + text[open..].len() - text[open..].trim_start_matches(' ').len();
            if text[open..].starts_with('{')
                && let Some(close) = group_close(text, open)
            {
                let name = text[open + 1..close].trim();
                if !name.is_empty() && !name.contains(['\\', '#', '$']) {
                    out.push((i, name.to_string()));
                }
            }
        }
    }
    out.sort();
    out.into_iter().map(|(_, n)| n).collect()
}

/// `text` (the file `path`) and every .tex file it brings in, and those bring in, in the order
/// LaTeX reads them and each once: the path and the text. Names are relative to `dir`, the
/// folder of the main document, as LaTeX takes them; a file that is not there is left out.
pub fn tex_tree(path: &Path, text: &str, dir: &Path) -> Vec<(std::path::PathBuf, String)> {
    fn walk(path: &Path, text: &str, dir: &Path, out: &mut Vec<(std::path::PathBuf, String)>) {
        // by the file itself, not the way it was named (`./a`, `b/../a`); a cap against a very
        // large project, or names that go round in a loop
        let path = path.canonicalize().unwrap_or(path.to_path_buf());
        if out.len() >= 200 || out.iter().any(|(p, _)| *p == path) {
            return;
        }
        out.push((path, text.to_string()));
        for name in includes(text) {
            // an absolute name is not one of the project's
            let named = dir.join(&name);
            let found = [format!("{name}.tex"), name]
                .into_iter()
                .map(|n| dir.join(n))
                .find(|p| p.is_file());
            let Some(p) = found.filter(|_| named.starts_with(dir)) else {
                continue;
            };
            if let Ok(t) = std::fs::read_to_string(&p) {
                walk(&p, &t, dir, out);
            }
        }
    }
    let mut out = vec![];
    walk(path, text, dir, &mut out);
    out
}

/// The kind of thing the `\label` at `at` names, and its title.
fn what_is_labelled(src: &str, at: usize) -> (&'static str, String) {
    // the innermost environment open at `at`
    let before = &src[..at];
    let mut depth: Vec<&str> = vec![];
    let mut pos = 0;
    while pos < before.len() {
        let b = before[pos..].find("\\begin{").map(|j| j + pos);
        let e = before[pos..].find("\\end{").map(|j| j + pos);
        let (k, open) = match (b, e) {
            (Some(b), Some(e)) if b < e => (b, true),
            (Some(b), None) => (b, true),
            (_, Some(e)) => (e, false),
            (None, None) => break,
        };
        let name_at = k + if open { 7 } else { 5 };
        if in_comment(src, k) {
            pos = name_at;
            continue;
        }
        let name = before[name_at..]
            .split('}')
            .next()
            .unwrap_or("")
            .trim_end_matches('*');
        if open {
            depth.push(name);
        } else if let Some(p) = depth.iter().rposition(|n| *n == name) {
            depth.truncate(p);
        }
        pos = name_at;
    }
    let env = depth.iter().rev().find(|n| {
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
        let start = depth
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

/// TeX as readable text, roughly: commands and braces dropped.
fn plain(tex: &str) -> String {
    let mut out = String::new();
    let mut chars = tex.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if chars.peek().is_some_and(|c| !c.is_ascii_alphabetic()) {
                    out.extend(chars.next());
                } else {
                    let mut name = String::new();
                    while let Some(c) = chars.next_if(|c| c.is_ascii_alphabetic()) {
                        name.push(c);
                    }
                    // logos print their name
                    if ["TeX", "LaTeX", "LaTeXe", "BibTeX"].contains(&name.as_str()) {
                        out.push_str(&name);
                    }
                }
            }
            '{' | '}' | '$' => {}
            '~' => out.push(' '),
            c => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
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

/// The style a class' own instructions name, and the one that goes with natbib.
const BIB_STYLES: &[(&str, &str, &str)] = &[
    ("IEEEtran", "IEEEtran", "IEEEtranN"),
    ("acmart", "ACM-Reference-Format", "ACM-Reference-Format"),
    ("amsart", "amsplain", "plainnat"),
    ("amsbook", "amsplain", "plainnat"),
    ("amsproc", "amsplain", "plainnat"),
    ("elsarticle", "elsarticle-num", "elsarticle-num"),
    ("llncs", "splncs04", "plainnat"),
    ("mnras", "plain", "mnras"),
    ("aastex631", "aasjournal", "aasjournal"),
    ("aastex701", "aasjournalv7", "aasjournalv7"),
];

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
    let class = super::element::find_cmd(main, 0..begin, "documentclass")?;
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
            let own = BIB_STYLES.iter().find(|(name, ..)| *name == class);
            let style = match own {
                Some(("elsarticle", ..)) if options.contains("authoryear") => "elsarticle-harv",
                Some((_, _, style)) if natbib => style,
                Some((_, style, _)) => style,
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
        out.push(BibEntry {
            key: key.trim().to_string(),
            kind,
            title: field("title"),
            author: field("author"),
            year: field("year"),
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

/// What a picker row shows for an entry: author, year and title.
pub fn bib_line(e: &BibEntry) -> String {
    let who = e
        .author
        .split(" and ")
        .next()
        .map(|a| a.split(',').next().unwrap_or(a).trim())
        .unwrap_or("");
    let etal = if e.author.contains(" and ") {
        " et al."
    } else {
        ""
    };
    let mut s = String::new();
    if !who.is_empty() {
        s.push_str(&format!("{who}{etal}"));
    }
    if !e.year.is_empty() {
        s.push_str(&format!(" ({})", e.year));
    }
    if !e.title.is_empty() {
        if !s.is_empty() {
            s.push_str(" — ");
        }
        s.push_str(&e.title);
    }
    s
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
            if c.is_whitespace() || "%#{}\\~$&^".contains(c) {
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
            Err(_) => {
                std::fs::write(&p, bytes)?;
                break;
            }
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
        assert_eq!(includes(t), ["a", "b/c", "d.e", "f"]);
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
        let tree = tex_tree(&d.join("main.tex"), &main, &d);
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
            "Knuth et al. (1984) — Literate Programming"
        );
        assert_eq!(e[1].key, "lamport");
        assert_eq!(e[1].title, "LaTeX: A Document Preparation System");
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
        let t = table(2, 2, "tab:1");
        assert!(t.contains("{|l|l|}"));
        assert!(t.contains(&format!("Column 1{MARK} & Column 2 \\\\")));
        assert!(t.contains("     &  \\\\"));
    }
}
