// What a cross-reference can point at: every heading, figure, table and equation that prints a
// number, with a label or without one, and whatever else has a label. The numbers are those of
// LaTeX's last run (its .aux file); what the run says nothing about is counted in the source.
use super::element::{self, Change, Element, Kind};
use super::insert::{Label, labels, plain};
use super::outline::{Heading, outline, reconcile};
use super::{preamble, scan};
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// A document's files as one text, in the order LaTeX reads them.
pub struct Whole {
    pub text: String,
    /// Where each stretch begins: in `text`, which file it is of, and where in that file.
    parts: Vec<(usize, usize, usize)>,
}

impl Whole {
    /// `files` are the main file and what it brings in, by names relative to `dir`.
    pub fn new(files: &[(PathBuf, String)], dir: &Path) -> Self {
        let mut whole = Self {
            text: String::new(),
            parts: vec![],
        };
        let mut read = HashSet::new();
        whole.add(files, 0, dir, &mut read);
        // a file that the main one does not bring in
        for i in 0..files.len() {
            whole.add(files, i, dir, &mut read);
        }
        whole
    }

    fn add(
        &mut self,
        files: &[(PathBuf, String)],
        i: usize,
        dir: &Path,
        read: &mut HashSet<usize>,
    ) {
        if i >= files.len() || !read.insert(i) {
            return;
        }
        let text = &files[i].1;
        let end = preamble::find_live(text, "\\end{document}").unwrap_or(text.len());
        let mut from = 0;
        let stretch = |whole: &mut Self, r: Range<usize>| {
            whole.parts.push((whole.text.len(), i, r.start));
            whole.text.push_str(&text[r]);
        };
        for (command, name) in super::insert::includes(&text[..end]) {
            let path = [format!("{name}.tex"), name]
                .into_iter()
                .find_map(|n| dir.join(n).canonicalize().ok().filter(|p| p.is_file()));
            let Some(child) = files.iter().position(|(p, _)| Some(p) == path.as_ref()) else {
                continue;
            };
            stretch(self, from..command.start);
            self.add(files, child, dir, read);
            from = command.end;
        }
        stretch(self, from..end);
    }

    /// The file, and the place in it, of what comes after the character before `at`.
    pub fn place(&self, at: usize) -> (usize, usize) {
        let i = self.parts.partition_point(|p| p.0 < at).max(1) - 1;
        let (start, file, from) = self.parts[i];
        (file, from + at - start)
    }
}

/// Something a cross-reference can name.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// Figure, Table, Equation, Section, Chapter, Item or Label.
    pub kind: &'static str,
    /// Its caption, its heading or its formula.
    pub title: String,
    pub number: String,
    pub key: Option<String>,
    pub at: usize,
    /// What a label for it is written after, and before.
    spot: (usize, String),
}

impl Target {
    /// The text that gives it the label `key`.
    pub fn labelled(&self, key: &str) -> Change {
        Change {
            range: self.spot.0..self.spot.0,
            text: format!("{}\\label{{{key}}}", self.spot.1),
            packages: vec![],
        }
    }

    /// A label for it that `src` does not have: by the first words of its title, or for a formula
    /// of the heading it is under.
    pub fn new_key(&self, src: &str) -> String {
        let prefix = match self.kind {
            "Figure" => "fig",
            "Table" => "tab",
            "Equation" => "eq",
            "Chapter" => "chap",
            _ => "sec",
        };
        let title = match self.kind {
            "Equation" => outline(src)
                .into_iter()
                .take_while(|h| h.offset < self.at)
                .last()
                .map_or(String::new(), |h| h.title),
            _ => self.title.clone(),
        };
        let stem: Vec<_> = super::insert::fold(&title)
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .take(4)
            .map(String::from)
            .collect();
        super::insert::new_label(src, prefix, &stem.join("-"))
    }

    pub fn reference(&self, key: &str) -> String {
        let label = Label {
            key: key.into(),
            kind: self.kind,
            title: String::new(),
        };
        label.reference()
    }

    /// Its name as the text prints it: "Figure 2", "(3)", "2.1".
    pub fn name(&self) -> String {
        match self.kind {
            _ if self.number.is_empty() => String::new(),
            "Equation" => format!("({})", self.number),
            "Figure" | "Table" | "Item" => format!("{} {}", self.kind, self.number),
            _ => self.number.clone(),
        }
    }
}

/// The numbers `aux` gives the labels.
pub fn label_numbers(aux: &str) -> BTreeMap<String, String> {
    let mut numbers = BTreeMap::new();
    for line in aux.lines() {
        if let Some((key, rest)) = line
            .strip_prefix("\\newlabel{")
            .and_then(|s| s.split_once("}{"))
            && rest.starts_with('{')
            && let Some(end) = scan::group_close(rest, 0)
            && end > 1
        {
            numbers.insert(key.into(), rest[1..end].into());
        }
    }
    numbers
}

/// The kind of float an environment is, and whether it is one of the parts of another.
fn float(env: &str) -> Option<(&'static str, bool)> {
    let env = env.trim_end_matches('*');
    let env = ["wrap", "sideways", "margin", "SC", "floating"]
        .iter()
        .find_map(|p| env.strip_prefix(p))
        .unwrap_or(env);
    match env {
        "figure" => Some(("Figure", false)),
        "table" | "longtable" => Some(("Table", false)),
        "subfigure" => Some(("Figure", true)),
        "subtable" => Some(("Table", true)),
        _ => None,
    }
}

fn letter(n: usize) -> char {
    char::from(b'a' + (n.max(1) - 1).min(25) as u8)
}

/// How the numbers of a kind go: from 1, or from 1 in each chapter or section (`2.1`).
struct Counter {
    kind: &'static str,
    /// The level of heading (as [`Heading::level`] counts it) that begins them again.
    within: Option<usize>,
    prefix: String,
    n: usize,
}

impl Counter {
    fn new(kind: &'static str, src: &str, chapters: bool) -> Self {
        let name = kind.to_lowercase();
        let level = |l: &str| {
            let cmds = ["\\numberwithin", "\\counterwithin", "\\counterwithin*"];
            cmds.iter()
                .any(|c| preamble::find_live(src, &format!("{c}{{{name}}}{{{l}}}")).is_some())
        };
        Self {
            kind,
            within: match () {
                _ if level("section") => Some(usize::from(chapters)),
                _ if chapters => Some(0),
                _ => None,
            },
            prefix: String::new(),
            n: 0,
        }
    }

    /// The next number at `at`, under the `headings` before it.
    fn next(&mut self, headings: &[Heading], at: usize) -> String {
        if let Some(level) = self.within {
            let over = headings
                .iter()
                .take_while(|h| h.offset < at)
                .filter(|h| h.level <= level)
                .last()
                .and_then(|h| h.number.clone());
            let prefix = over.map_or(String::new(), |n| format!("{n}."));
            if prefix != self.prefix {
                (self.prefix, self.n) = (prefix, 0);
            }
        }
        self.n += 1;
        self.now()
    }

    fn now(&self) -> String {
        format!("{}{}", self.prefix, self.n)
    }

    /// Goes on from the number that LaTeX printed.
    fn sync(&mut self, printed: &str) {
        let (prefix, n) = printed.rsplit_once('.').unwrap_or(("", printed));
        if let Ok(n) = n.parse() {
            self.n = n;
            if !prefix.is_empty() {
                self.prefix = format!("{prefix}.");
            }
        }
    }
}

/// Everything in `src` a cross-reference can name, by kind and in order, with the numbers of the
/// last run as its .aux files have them.
pub fn targets(src: &str, aux: &str) -> Vec<Target> {
    let printed = label_numbers(aux);
    let list = |ext: &str| {
        let lines = aux
            .lines()
            .filter(|l| l.contains(&format!("@writefile{{{ext}}}")));
        lines.collect::<Vec<_>>().join("\n")
    };
    let mut headings = outline(src);
    reconcile(&mut headings, &list("toc"), true);
    let mut out = vec![];
    for h in &headings {
        let el = Element {
            kind: Kind::Heading,
            range: h.offset..src.len(),
        };
        let (key, at) = element::heading_label(src, &el);
        if let (Some(number), Some(at)) = (&h.number, at) {
            out.push(Target {
                kind: match src[h.offset..].starts_with("\\chapter") {
                    true => "Chapter",
                    false => "Section",
                },
                title: h.title.clone(),
                number: number.clone(),
                key,
                at: h.offset,
                spot: (at, String::new()),
            });
        }
    }
    let chapters = super::format::heading_levels(src).contains(&"chapter")
        || headings
            .iter()
            .any(|h| src[h.offset..].starts_with("\\chapter"));
    out.extend(captions(src, &list, &headings, chapters));
    out.extend(equations(src, &printed, &headings, chapters));
    for t in &mut out {
        if let Some(n) = t.key.as_ref().and_then(|k| printed.get(k)) {
            t.number.clone_from(n);
        }
    }
    let known: HashSet<_> = out.iter().filter_map(|t| t.key.clone()).collect();
    out.extend(
        labels(src)
            .into_iter()
            .filter(|l| !known.contains(&l.key))
            .map(|l| Target {
                kind: l.kind,
                title: l.title,
                number: printed.get(&l.key).cloned().unwrap_or_default(),
                key: Some(l.key),
                at: 0,
                spot: (0, String::new()),
            }),
    );
    let order = |t: &Target| match t.kind {
        "Chapter" | "Section" => 0,
        "Figure" => 1,
        "Table" => 2,
        "Equation" => 3,
        "Item" => 4,
        _ => 5,
    };
    out.sort_by_key(order);
    out
}

/// The live commands of `src`: where each starts, its name, and where that ends.
fn commands(src: &str) -> Vec<(usize, &str, usize)> {
    let verbatim = scan::verbatim_regions(src);
    let live = |at: usize| {
        scan::is_cmd(src.as_bytes(), at)
            && !verbatim.iter().any(|r| r.contains(&at))
            && !preamble::commented(src, at)
    };
    src.match_indices('\\')
        .filter(|(at, _)| live(*at))
        .map(|(at, _)| {
            let rest = &src[at + 1..];
            let after = rest.trim_start_matches(|c: char| c.is_ascii_alphabetic());
            let end = at + 1 + rest.len() - after.len();
            (at, &src[at + 1..end], end)
        })
        .collect()
}

/// The inside of the group that opens at `at`.
fn group(src: &str, at: usize) -> Option<Range<usize>> {
    src[at..].starts_with('{').then_some(())?;
    Some(at + 1..scan::group_close(src, at)?)
}

/// The figures and tables: each caption that is numbered.
fn captions(
    src: &str,
    list: &impl Fn(&str) -> String,
    headings: &[Heading],
    chapters: bool,
) -> Vec<Target> {
    let body = preamble::begin_document(src).unwrap_or(0);
    let commands = commands(src);
    let mut counters = ["Figure", "Table"].map(|k| Counter::new(k, src, chapters));
    // the environments that are open, by where each began
    let mut open: Vec<(&str, usize)> = vec![];
    // each caption, the float it is in and, for a part of one, its letter
    let mut out: Vec<(Target, usize, Option<usize>)> = vec![];
    for (i, &(at, name, end)) in commands.iter().enumerate() {
        match name {
            "begin" => {
                if let Some(env) = group(src, end) {
                    open.push((&src[env], at));
                }
                continue;
            }
            "end" => {
                let env = group(src, end).map(|r| &src[r]);
                if let Some(k) = open.iter().rposition(|(e, _)| Some(*e) == env) {
                    open.truncate(k);
                }
                continue;
            }
            "caption" | "captionof" if at >= body && !src[end..].starts_with('*') => {}
            _ => continue,
        }
        let floats = || {
            open.iter()
                .rev()
                .filter_map(|(e, at)| Some((float(e)?, *at)))
        };
        let (mut from, mut found) = (end, floats().next());
        if name == "captionof" {
            let Some(what) = group(src, end) else {
                continue;
            };
            from = what.end + 1;
            found = float(&src[what]).map(|f| (f, at));
        }
        if src[from..].starts_with('[') {
            let Some(close) = scan::opts_close(src, from) else {
                continue;
            };
            from = close + 1;
        }
        let (Some(((kind, part), float_at)), Some(text)) = (found, group(src, from)) else {
            continue;
        };
        let key = commands[i + 1..]
            .iter()
            .take_while(|c| c.0 < text.end || !["begin", "end", "caption"].contains(&c.1))
            .find(|c| c.1 == "label")
            .and_then(|c| group(src, c.2))
            .map(|r| src[r].trim().to_string());
        let (number, letter) = if part {
            let before = out.iter().filter(|(t, f, l)| {
                l.is_some() && t.kind == kind && floats().any(|(_, at)| at == *f)
            });
            (String::new(), Some(before.count() + 1))
        } else {
            let counter = counters.iter_mut().find(|c| c.kind == kind);
            let number = counter.map(|c| c.next(headings, at)).unwrap_or_default();
            (number, None)
        };
        // a line of its own under a caption that has one
        let line = src[..at].rfind('\n').map_or(0, |n| n + 1);
        let indent = &src[line..at];
        let own_line = indent.trim().is_empty();
        // (a part belongs to the float it is in)
        let whole = floats().find(|((_, part), _)| !part).map(|(_, at)| at);
        out.push((
            Target {
                kind,
                title: plain(&words(&src[text.clone()])),
                number,
                key,
                at,
                spot: (
                    text.end + 1,
                    if own_line {
                        format!("\n{indent}")
                    } else {
                        String::new()
                    },
                ),
            },
            whole.unwrap_or(float_at),
            letter,
        ));
    }
    // the numbers LaTeX gave them, by its lists of figures and tables
    for (kind, ext) in [("Figure", "lof"), ("Table", "lot")] {
        let mine = |(t, _, l): &&mut (Target, usize, Option<usize>)| t.kind == kind && l.is_none();
        let mut listed: Vec<Heading> = out
            .iter_mut()
            .filter(mine)
            .map(|(t, ..)| Heading {
                kind: 0,
                level: 0,
                depth: 0,
                number: Some(t.number.clone()),
                title: t.title.clone(),
                offset: t.at,
                text: 0..0,
            })
            .collect();
        reconcile(&mut listed, &list(ext), true);
        for ((t, ..), h) in out.iter_mut().filter(mine).zip(listed) {
            t.number = h.number.unwrap_or_default();
        }
    }
    let whole: Vec<_> = out
        .iter()
        .filter(|(.., l)| l.is_none())
        .map(|(t, f, _)| (*f, t.number.clone()))
        .collect();
    out.into_iter()
        .map(|(mut t, float, part)| {
            if let Some(n) = part {
                let of = whole.iter().find(|(f, _)| *f == float);
                t.number = format!("{}{}", of.map_or("", |o| &o.1), letter(n));
            }
            t
        })
        .collect()
}

/// `tex` without its labels and citations.
fn words(tex: &str) -> String {
    let hidden = |(at, _): &(usize, &str)| {
        let name = &tex[at + 1..];
        name.starts_with("label{") || name.starts_with("cite")
    };
    let (mut out, mut from) = (String::new(), 0);
    for (at, _) in tex.match_indices('\\').filter(hidden) {
        // (one in another, as in half-typed text, goes with it)
        if at < from {
            continue;
        }
        let open = tex[at..].find('{').map(|n| at + n);
        if let Some(close) = open.and_then(|o| scan::group_close(tex, o)) {
            out.push_str(&tex[from..at]);
            from = close + 1;
        }
    }
    out + &tex[from..]
}

/// The numbered equations: each line of an `align`, and the whole of an `equation`.
fn equations(
    src: &str,
    printed: &BTreeMap<String, String>,
    headings: &[Heading],
    chapters: bool,
) -> Vec<Target> {
    let mut counter = Counter::new("Equation", src, chapters);
    let mut group_at = None;
    let mut part = 0;
    let mut out = vec![];
    // where each `subequations` that is open began
    let mut parted: Vec<usize> = vec![];
    let commands = commands(src);
    for (i, &(at, name, end)) in commands.iter().enumerate() {
        let env = ["begin", "end"].contains(&name).then(|| group(src, end));
        let Some(env) = env.flatten() else {
            continue;
        };
        if &src[env.clone()] == "subequations" {
            match name {
                "begin" => parted.push(at),
                _ => drop(parted.pop()),
            }
        }
        if name == "end" {
            continue;
        }
        let (env, begin) = (&src[env.clone()], env.end + 1);
        // each of its lines has a number
        let lines = match env {
            "equation" | "multline" => false,
            "align" | "gather" | "eqnarray" | "flalign" | "alignat" => true,
            _ => continue,
        };
        let close = format!("\\end{{{env}}}");
        let stop = commands[i..]
            .iter()
            .find(|c| src[c.0..].starts_with(&close));
        let Some(stop) = stop.map(|c| c.0) else {
            continue;
        };
        let inside = commands[i + 1..].iter().take_while(|c| c.0 < stop);
        let begin = match env {
            "alignat" => group(src, begin).map_or(begin, |g| g.end + 1),
            _ => begin,
        };
        // where each line ends: a `\\` outside groups and environments
        let mut rows = vec![];
        let (mut from, mut depth) = (begin, 0);
        for &(c, name, end) in inside {
            match name {
                "begin" => depth += 1,
                "end" => depth -= 1,
                "" if lines
                    && depth == 0
                    && src[end..].starts_with('\\')
                    && c >= from
                    && scan::depth(&src[from..c]) == 0 =>
                {
                    rows.push(from..c);
                    from = end + 1;
                    from += usize::from(src[from..].starts_with('*'));
                    if src[from..].starts_with('[') {
                        from = scan::opts_close(src, from).map_or(from, |e| e + 1);
                    }
                }
                _ => {}
            }
        }
        // (a `\\` after the last line begins none)
        if rows.is_empty() || !scan::uncommented(&src[from..stop]).trim().is_empty() {
            rows.push(from..stop);
        }
        let subequations = parted.last().copied();
        for row in rows {
            let tex = scan::uncommented(&src[row.clone()]);
            let arg = |cmd: &str| {
                let at = tex.find(cmd)? + cmd.len() - 1;
                Some(tex[group(&tex, at)?].trim().to_string())
            };
            let tag = arg("\\tag{").or_else(|| arg("\\tag*{"));
            if tex.contains("\\nonumber") || tex.contains("\\notag") && tag.is_none() {
                continue;
            }
            let key = arg("\\label{");
            let number = match (tag, subequations) {
                (Some(tag), _) => tag,
                (None, Some(_)) => {
                    if group_at != subequations {
                        (group_at, part) = (subequations, 0);
                        counter.next(headings, at);
                    }
                    part += 1;
                    format!("{}{}", counter.now(), letter(part))
                }
                (None, None) => {
                    counter.next(headings, at);
                    if let Some(n) = key.as_ref().and_then(|k| printed.get(k)) {
                        counter.sync(n);
                    }
                    counter.now()
                }
            };
            // after the last of what it says (a comment ends the line), or under `\begin`
            let spot = match lines {
                true => (row.start + scan::last(&src[row.clone()]), " ".into()),
                false => (begin, "\n  ".into()),
            };
            let shown = words(&tex);
            let shown: Vec<_> = shown.split_whitespace().collect();
            out.push(Target {
                kind: "Equation",
                title: shown.join(" ").replace(" & ", " ").replace('&', ""),
                number,
                key,
                at,
                spot,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(src: &str, aux: &str) -> Vec<(String, String, Option<String>)> {
        targets(src, aux)
            .into_iter()
            .map(|t| (t.name(), t.title, t.key))
            .collect()
    }

    fn found(name: &str, title: &str, key: &str) -> (String, String, Option<String>) {
        let key = (!key.is_empty()).then(|| key.to_string());
        (name.into(), title.into(), key)
    }

    const PAPER: &str = r"\documentclass{article}
\begin{document}
\section{Introduction}\label{sec:intro}
\subsection{The Heat Equation}
\begin{equation}
  E = mc^2
\end{equation}
\begin{align}
  a &= b \label{eq:ab} \\ % first
  c &= d \nonumber \\
  e &= f % last
\end{align}
\begin{figure*}[t]
  \centering
  \begin{subfigure}{0.4\linewidth}
    \caption{Left}
  \end{subfigure}
  \begin{subfigure}{0.4\linewidth}
    \caption{Right}\label{fig:right}
  \end{subfigure}
  \caption[Short]{A \emph{nice} plot \cite{x}}
\end{figure*}
\begin{table}
  \caption{\label{tab:n}Numbers}
\end{table}
% \begin{equation} x \end{equation}
\begin{equation*} y \end{equation*}
\end{document}
";

    #[test]
    fn everything_with_a_number_is_listed_with_it() {
        assert_eq!(
            names(PAPER, ""),
            [
                found("1", "Introduction", "sec:intro"),
                found("1.1", "The Heat Equation", ""),
                found("Figure 1a", "Left", ""),
                found("Figure 1b", "Right", "fig:right"),
                found("Figure 1", "A nice plot", ""),
                found("Table 1", "Numbers", "tab:n"),
                found("(1)", "E = mc^2", ""),
                found("(2)", "a = b", "eq:ab"),
                found("(3)", "e = f", ""),
            ]
        );
    }

    #[test]
    fn the_last_run_says_what_was_printed() {
        // as IEEEtran numbers them, and a section added since
        let aux = r"\@writefile{toc}{\contentsline {section}{\numberline {I}Introduction}{1}{}}
\newlabel{sec:intro}{{I}{1}{}{}{}}
\@writefile{lof}{\contentsline {figure}{\numberline {4}{\ignorespaces Short}}{1}{}}
\@writefile{lot}{\contentsline {table}{\numberline {II}{\ignorespaces Numbers}}{1}{}}
\newlabel{tab:n}{{II}{1}{}{}{}}
\newlabel{eq:ab}{{7}{1}{}{}{}}
";
        let got = names(
            &PAPER.replace("[Short]{A \\emph{nice} plot \\cite{x}}", "{Short}"),
            aux,
        );
        let numbers: Vec<_> = got.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(
            numbers,
            [
                "I",
                "1.1",
                "Figure 4a",
                "Figure 4b",
                "Figure 4",
                "Table II",
                "(1)",
                "(7)",
                "(8)"
            ]
        );
    }

    #[test]
    fn chapters_and_sections_begin_the_numbers_again() {
        let src = r"\documentclass{report}
\numberwithin{equation}{section}
\begin{document}
\chapter{One}
\begin{figure}\caption{A}\end{figure}
\section{S}
\begin{equation}a\end{equation}
\chapter{Two}
\begin{figure}\caption{B}\end{figure}
\section{T}
\begin{subequations}
\begin{align}b\\c\end{align}
\end{subequations}
\begin{equation}d\tag{*}\end{equation}
\begin{equation}e\end{equation}
\end{document}";
        let got = names(src, "");
        let numbers: Vec<_> = got.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(
            numbers,
            [
                "1",
                "1.1",
                "2",
                "2.1",
                "Figure 1.1",
                "Figure 2.1",
                "(1.1.1)",
                "(2.1.1a)",
                "(2.1.1b)",
                "(*)",
                "(2.1.2)"
            ]
        );
    }

    #[test]
    fn a_book_of_equations_is_read_in_one_go() {
        let n = 20_000;
        let mut src = String::from("\\begin{document}\n");
        for i in 0..n / 2 {
            src += &format!(
                "\\begin{{equation}}a\\label{{a{i}}}\\end{{equation}}\n\\begin{{subequations}}\n\\begin{{equation}}b\\label{{b{i}}}\\end{{equation}}\n\\end{{subequations}}\n"
            );
        }
        let start = std::time::Instant::now();
        let got = targets(&src, "");
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
        assert_eq!(got.len(), n);
        let last = [&got[n - 2], &got[n - 1]].map(|t| (t.name(), t.key.clone().unwrap()));
        let want = [("(19999)", "a9999"), ("(20000a)", "b9999")];
        assert_eq!(last, want.map(|(a, b)| (a.to_string(), b.to_string())));
        // each of the labels by its own environment
        let labels = labels(&src);
        assert!(labels.len() == n && labels.iter().all(|l| l.kind == "Equation"));
    }

    /// Half-typed, a label can have another in it.
    #[test]
    fn a_label_in_a_label_is_read() {
        for title in [
            "Heat \\label{\\caption{a\\label{b}} c} rate",
            "Heat \\label{\\cite{a} b} rate",
            "Heat \\label{a rate",
        ] {
            let src = format!("\\begin{{document}}\n\\section{{{title}}}\n\\end{{document}}\n");
            let _ = targets(&src, "");
            let float = format!(
                "\\begin{{document}}\n\\begin{{figure}}\n\\caption{{{title}}}\n\\end{{figure}}\n\\end{{document}}\n"
            );
            let _ = targets(&float, "");
        }
        assert_eq!(words("Heat \\label{\\cite{a} b} rate"), "Heat  rate");
    }

    #[test]
    fn a_label_goes_where_a_co_author_writes_it() {
        let write = |title: &str| {
            let t = targets(PAPER, "").into_iter().find(|t| t.title == title);
            let t = t.unwrap();
            let key = t.new_key(PAPER);
            let c = t.labelled(&key);
            let mut out = PAPER.to_string();
            out.replace_range(c.range.clone(), &c.text);
            assert_eq!(out.replacen(&c.text, "", 1), PAPER);
            let again = targets(&out, "");
            assert!(
                again
                    .iter()
                    .any(|t| t.key.as_ref() == Some(&key) && t.title == title)
            );
            let from = out[..c.range.start].rfind('\n').unwrap() + 1;
            let line_ends = c.range.start + c.text.len();
            let to = out[line_ends..].find('\n').unwrap() + line_ends;
            (out[from..to].to_string(), t.reference(&key))
        };
        let wrote = |tex: &str, reference: &str| (tex.to_string(), reference.to_string());
        assert_eq!(
            write("The Heat Equation"),
            wrote(
                "\\subsection{The Heat Equation}\\label{sec:the-heat-equation}",
                "Section~\\ref{sec:the-heat-equation}"
            )
        );
        assert_eq!(
            write("Left"),
            wrote(
                "    \\caption{Left}\n    \\label{fig:left}",
                "Figure~\\ref{fig:left}"
            )
        );
        assert_eq!(
            write("E = mc^2"),
            wrote(
                "\\begin{equation}\n  \\label{eq:the-heat-equation}",
                "(\\ref{eq:the-heat-equation})"
            )
        );
        assert_eq!(
            write("e = f"),
            wrote(
                "  e &= f \\label{eq:the-heat-equation} % last",
                "(\\ref{eq:the-heat-equation})"
            )
        );
    }

    #[test]
    fn the_files_of_a_document_are_one_text() {
        let dir = std::env::temp_dir().join(format!("rtd-whole-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let main = "\\section{A}\\input{one}\\section{C}\n\\end{document}\\section{Gone}";
        let files = [
            ("main.tex", main),
            ("one.tex", "\\section{B}"),
            ("x.tex", "\\section{X}"),
        ];
        let files = files.map(|(name, text)| {
            std::fs::write(dir.join(name), text).unwrap();
            (dir.join(name), text.to_string())
        });
        let whole = Whole::new(&files, &dir);
        assert_eq!(
            whole.text,
            "\\section{A}\\section{B}\\section{C}\n\\section{X}"
        );
        let spots: Vec<_> = targets(&whole.text, "")
            .iter()
            .map(|t| (t.number.clone(), whole.place(t.spot.0)))
            .collect();
        let end = main.find("{C}").unwrap() + 3;
        assert_eq!(
            spots,
            [
                ("1".into(), (0, 11)),
                ("2".into(), (1, 11)),
                ("3".into(), (0, end)),
                ("4".into(), (2, 11)),
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
