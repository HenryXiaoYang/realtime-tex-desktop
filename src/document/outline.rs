// The section outline of a TeX source, for the project panel: its headings as LaTeX numbers them,
// of one file or of a whole document, and the edits that a heading takes from there.
use super::{element, preamble, scan};
use std::ops::Range;

/// The commands of the headings, the largest first.
const CMDS: [&str; 5] = [
    "\\chapter",
    "\\section",
    "\\subsection",
    "\\subsubsection",
    "\\paragraph",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    /// Which of [`CMDS`] it is.
    pub kind: usize,
    /// From the top one: 0 is a chapter where there are chapters, else a section.
    pub level: usize,
    /// Below \section, whatever the class: 0 for a chapter or section, 1 a subsection.
    pub depth: usize,
    pub number: Option<String>,
    pub title: String,
    pub offset: usize,
    /// Where the TeX of its title stands: of the `[short]` one, when it has one.
    pub text: Range<usize>,
}

/// The signs that titles have in formulas, by their commands.
const SIGNS: &[(&str, &str)] = &[
    ("alpha", "α"),
    ("beta", "β"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("epsilon", "ϵ"),
    ("varepsilon", "ε"),
    ("zeta", "ζ"),
    ("eta", "η"),
    ("theta", "θ"),
    ("iota", "ι"),
    ("kappa", "κ"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("nu", "ν"),
    ("xi", "ξ"),
    ("pi", "π"),
    ("rho", "ρ"),
    ("sigma", "σ"),
    ("tau", "τ"),
    ("phi", "ϕ"),
    ("varphi", "φ"),
    ("chi", "χ"),
    ("psi", "ψ"),
    ("omega", "ω"),
    ("Gamma", "Γ"),
    ("Delta", "Δ"),
    ("Theta", "Θ"),
    ("Lambda", "Λ"),
    ("Xi", "Ξ"),
    ("Pi", "Π"),
    ("Sigma", "Σ"),
    ("Phi", "Φ"),
    ("Psi", "Ψ"),
    ("Omega", "Ω"),
    ("infty", "∞"),
    ("partial", "∂"),
    ("nabla", "∇"),
    ("sum", "∑"),
    ("int", "∫"),
    ("times", "×"),
    ("cdot", "·"),
    ("pm", "±"),
    ("to", "→"),
    ("rightarrow", "→"),
    ("leftrightarrow", "↔"),
    ("leq", "≤"),
    ("le", "≤"),
    ("geq", "≥"),
    ("ge", "≥"),
    ("neq", "≠"),
    ("approx", "≈"),
    ("sim", "∼"),
    ("in", "∈"),
    ("ell", "ℓ"),
    ("hbar", "ℏ"),
    ("circ", "°"),
    ("degree", "°"),
    ("ldots", "…"),
    ("dots", "…"),
    ("TeX", "TeX"),
    ("LaTeX", "LaTeX"),
    ("LaTeXe", "LaTeX2e"),
    ("BibTeX", "BibTeX"),
];

/// A title as it reads: the signs in its formulas as signs (`CO$_2$` as CO₂), no commands and no
/// braces.
fn readable(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find(['\\', '^', '_']) {
        text.push_str(&rest[..i]);
        let (mark, after) = rest[i..].split_at(1);
        if mark == "\\" {
            let len = after.bytes().take_while(u8::is_ascii_alphabetic).count();
            let sign = SIGNS.iter().find(|s| s.0 == &after[..len]);
            match sign {
                Some((_, sign)) => {
                    text.push_str(sign);
                    // (the space that only ends the command)
                    rest = after[len..].trim_start_matches(' ');
                }
                // (`\_` and the like: the sign after it goes with it)
                None => {
                    let end = after.chars().next().map_or(0, char::len_utf8).max(len);
                    text.push_str(&rest[i..i + 1 + end]);
                    rest = &after[end..];
                }
            }
            continue;
        }
        let group = after.strip_prefix('{').and_then(|g| g.split_once('}'));
        let digit = after.as_bytes().first().filter(|b| b.is_ascii_digit());
        let small = group.or(digit.map(|_| after.split_at(1)));
        let to = if mark == "^" {
            "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻"
        } else {
            "₀₁₂₃₄₅₆₇₈₉₊₋"
        };
        let sign = |c: char| to.chars().nth("0123456789+-".find(c)?);
        let small = small
            .and_then(|(g, end)| Some((g.chars().map(sign).collect::<Option<String>>()?, end)));
        match small {
            Some((small, end)) if !small.is_empty() => {
                text.push_str(&small);
                rest = end;
            }
            _ => {
                text.push_str(mark);
                rest = after;
            }
        }
    }
    text.push_str(rest);
    super::glyphmap::plain_text(&text)
}

/// The number a heading prints: `counters` are its own and those above it, the top one first
/// (chapter in a book, else section); after `\appendix` the top one counts in letters (A, A.1).
fn print_number(counters: &[usize], appendix: bool) -> String {
    let letter = |n: usize| match n {
        1..=26 => ((b'A' + n as u8 - 1) as char).to_string(),
        _ => n.to_string(),
    };
    counters
        .iter()
        .enumerate()
        .map(|(l, &c)| {
            if l == 0 && appendix {
                letter(c)
            } else {
                c.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// The `{counter}{number}` after a \setcounter or \addtocounter at `at`: the counter's index
/// (0 chapter, 1 section, 2 subsection, 3 subsubsection) and the number.
fn counter_arg(src: &str, at: usize) -> Option<(usize, i64)> {
    let group = |from: usize| -> Option<(&str, usize)> {
        let rest = src.get(from..)?;
        let open = from + rest.find('{').filter(|n| rest[..*n].trim().is_empty())?;
        let close = open + src[open..].find('}')?;
        Some((src[open + 1..close].trim(), close + 1))
    };
    let (name, after) = group(at)?;
    let (value, _) = group(after)?;
    let counter = ["chapter", "section", "subsection", "subsubsection"]
        .iter()
        .position(|c| *c == name)?;
    Some((counter, value.parse().ok()?))
}

/// \chapter, \section, \subsection, \subsubsection and \paragraph commands, numbered as LaTeX
/// prints them: in article.cls sections down to subsubsections; in a class with chapters (or a
/// file that has them) chapters down to subsections, sections as 1.1 (report.cls, book.cls).
/// Paragraphs are not numbered; `\appendix` switches the top level to letters; `\setcounter`
/// and `\addtocounter` on the counters are followed. Levels count from the top one: 0 is a
/// chapter where there are chapters, else a section. A title is the one
/// the contents page lists: the `[short]` one when a heading has it.
pub fn outline(src: &str) -> Vec<Heading> {
    let s = src.as_bytes();
    let mut counters = [0usize; 4];
    let mut appendix = false;
    // each heading, with its counters and whether it is in the appendix when it is numbered
    let mut found = vec![];
    // a preamble's `\appendix` is a definition (`\renewcommand{\appendix}`, `\let`), not the switch
    let body = preamble::begin_document(src).unwrap_or(0);
    let verbatim = scan::verbatim_regions(src);
    let mut i = 0;
    while let Some(k) = src[i..].find('\\') {
        i += k;
        if let Some(r) = verbatim.iter().find(|r| r.contains(&i)) {
            i = r.end;
            continue;
        }
        let line_start = src[..i].rfind('\n').map_or(0, |n| n + 1);
        let commented = scan::comment_start(&src[line_start..i]).is_some();
        let word_ends = |len: usize| !s.get(i + len).is_some_and(u8::is_ascii_alphabetic);
        if !commented {
            if i >= body && src[i..].starts_with("\\appendix") && word_ends("\\appendix".len())
                || i >= body && src[i..].starts_with("\\begin{appendices}")
            {
                appendix = true;
                counters = [0; 4];
            }
            for (cmd, add) in [("\\setcounter", false), ("\\addtocounter", true)] {
                if src[i..].starts_with(cmd)
                    && word_ends(cmd.len())
                    && let Some((c, n)) = counter_arg(src, i + cmd.len())
                {
                    let now = if add { counters[c] as i64 + n } else { n };
                    // (unlike a heading, LaTeX's \setcounter leaves the counters below alone)
                    counters[c] = now.max(0) as usize;
                }
            }
        }
        let Some(level) = (0..CMDS.len()).rev().find(|&l| {
            src[i..].starts_with(CMDS[l])
                && !s
                    .get(i + CMDS[l].len())
                    .is_some_and(u8::is_ascii_alphabetic)
        }) else {
            i += 1;
            continue;
        };
        let offset = i;
        let mut j = i + CMDS[level].len();
        let starred = s.get(j) == Some(&b'*');
        j += starred as usize;
        let mut short = None;
        if s.get(j) == Some(&b'[')
            && let Some(close) = scan::opts_close(src, j)
        {
            short = Some(j + 1..close).filter(|r| !src[r.clone()].trim().is_empty());
            j = close + 1;
        }
        let Some(open) = src[j..]
            .find('{')
            .filter(|n| src[j..j + n].trim().is_empty())
            .map(|n| j + n)
        else {
            i = j;
            continue;
        };
        let end = scan::group_close(src, open).unwrap_or(open);
        i = end.max(j) + 1;
        if commented || end == open {
            continue;
        }
        let text = short.unwrap_or(open + 1..end);
        let raw = &src[text.clone()];
        // the body of a \newcommand (`\section*{#1}`) is no heading of the document; `\#` is text
        if raw.match_indices('#').any(|(n, _)| {
            !raw[..n].ends_with('\\') && raw[n + 1..].starts_with(|c: char| c.is_ascii_digit())
        }) {
            continue;
        }
        let title = readable(raw);
        let number = (!starred && level < counters.len()).then(|| {
            counters[level] += 1;
            counters[level + 1..].iter_mut().for_each(|c| *c = 0);
            (counters, appendix)
        });
        found.push((level, number, title, offset, text));
    }
    let chapters = crate::document::format::heading_levels(src).contains(&"chapter")
        || found.iter().any(|h| h.0 == 0);
    // the top level, and the deepest one numbered (secnumdepth: 2 in report.cls, 3 in article.cls)
    let (top, deepest) = if chapters { (0, 2) } else { (1, 3) };
    found
        .into_iter()
        .map(|(level, number, title, offset, text)| Heading {
            kind: level,
            level: level - top,
            depth: level.saturating_sub(1),
            number: number
                .filter(|_| level <= deepest)
                .map(|(c, appendix)| print_number(&c[top..=level], appendix)),
            title,
            offset,
            text,
        })
        .collect()
}

/// One entry of a `.toc` file: the number LaTeX printed (none for an unnumbered one) and the
/// title as TeX has it.
struct TocEntry {
    number: Option<String>,
    title: String,
}

/// The text of the brace group that begins at or after `from` in `s` (only spaces before it),
/// and where it ends.
fn brace_group(s: &str, from: usize) -> Option<(&str, usize)> {
    let rest = s.get(from..)?;
    let open = from + rest.find('{').filter(|n| rest[..*n].trim().is_empty())?;
    let end = scan::group_close(s, open)?;
    Some((&s[open + 1..end], end + 1))
}

/// The entries of a `.toc` file, in order: `\contentsline {section}{\numberline {1}Title}{3}{..}`,
/// and the `0\hskip 1em\relax Title` that `\addcontentsline` makes of a number typed by hand.
fn toc_entries(toc: &str) -> Vec<TocEntry> {
    let mut out = vec![];
    for line in toc.lines() {
        let Some(at) = line.find("\\contentsline") else {
            continue;
        };
        let Some((_level, after)) = brace_group(line, at + "\\contentsline".len()) else {
            continue;
        };
        let Some((title, _)) = brace_group(line, after) else {
            continue;
        };
        let (number, title) = if let Some(rest) = title.strip_prefix("\\numberline") {
            match brace_group(rest, 0) {
                Some((n, end)) => (Some(n.trim()), &rest[end..]),
                None => (None, title),
            }
        } else if let Some((n, rest)) = title.split_once("\\hskip 1em\\relax") {
            (Some(n.trim()), rest)
        } else {
            (None, title)
        };
        // a number with TeX in it is not one to show
        let number = number
            .filter(|n| !n.is_empty() && !n.contains(['\\', '{', '}']))
            .map(str::to_string);
        out.push(TocEntry {
            number,
            title: title.trim().to_string(),
        });
    }
    out
}

/// A title as it is compared: the letters and digits it prints, in lower case.
fn title_key(title: &str) -> String {
    readable(title)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Take the numbers from the contents file LaTeX wrote (`toc`, the text of the `.toc`) where it
/// lists a heading: each of its entries, in order, is matched to the next heading with the same
/// title, and that heading gets the number the entry has (or none). A heading the file does not
/// list, or whose title has changed since, keeps the number worked out from the source.
/// Headings that are not the `whole` document's are matched where most of them stand together
/// (every chapter has its "Summary"); where that is not one place, they keep their own numbers.
pub fn reconcile(headings: &mut [Heading], toc: &str, whole: bool) {
    let keys: Vec<String> = headings.iter().map(|h| title_key(&h.title)).collect();
    let entries: Vec<(String, Option<String>)> = toc_entries(toc)
        .into_iter()
        .map(|e| (title_key(&e.title), e.number))
        .filter(|e| !e.0.is_empty())
        .collect();
    // the entries from `start` on, matched in order: (heading, entry) pairs
    let matched = |start: usize| {
        let (mut from, mut pairs) = (0, vec![]);
        for (i, (key, _)) in entries.iter().enumerate().skip(start) {
            if let Some(j) = (from..keys.len()).find(|&j| keys[j] == *key) {
                pairs.push((j, i));
                from = j + 1;
            }
        }
        pairs
    };
    let starts = (0..entries.len()).filter(|&i| keys.contains(&entries[i].0));
    let mut best: Vec<Vec<(usize, usize)>> = vec![];
    // the most headings matched, then (in a part of the document) the closest together
    let rank = |p: &[(usize, usize)]| {
        let span = p.last().map_or(0, |l| l.1) - p.first().map_or(0, |f| f.1);
        (p.len(), std::cmp::Reverse(if whole { 0 } else { span }))
    };
    for pairs in starts.map(matched) {
        match best.first().map(|b| rank(&pairs).cmp(&rank(b))) {
            None | Some(std::cmp::Ordering::Greater) => best = vec![pairs],
            Some(std::cmp::Ordering::Equal) => best.push(pairs),
            Some(std::cmp::Ordering::Less) => {}
        }
    }
    if !whole && best.len() > 1 {
        return;
    }
    for &(j, i) in best.first().into_iter().flatten() {
        headings[j].number = entries[i].1.clone();
    }
}

/// A heading as the last full run had it: its level, the number the source gave it, and the one
/// LaTeX printed.
pub type Printed = (usize, Option<String>, Option<String>);

/// The numbers LaTeX printed at the last full run, kept by the headings up to the first one added
/// or taken out since: those from there on have the ones the source gives them.
pub fn keep_printed(headings: &mut [Heading], run: &[Printed]) {
    for (h, (level, number, printed)) in headings.iter_mut().zip(run) {
        if (h.level, &h.number) != (*level, number) {
            break;
        }
        h.number = printed.clone();
    }
}

/// Where the headings under `hs[i]` end: at the next one that is not.
fn under(hs: &[Heading], i: usize) -> usize {
    let kind = hs[i].kind;
    let next = hs[i + 1..].iter().position(|h| h.kind <= kind);
    next.map_or(hs.len(), |n| i + 1 + n)
}

// Move the complete subtree before an earlier sibling or after a later one.
// Never cross a parent boundary, the appendix or the document terminator.
pub fn reorder_section(src: &str, from: usize, to: usize) -> Option<(String, usize)> {
    let hs = outline(src);
    let a = hs.iter().position(|h| h.offset == from)?;
    let b = hs.iter().position(|h| h.offset == to)?;
    let level = hs[a].level;
    if a == b || hs[b].level != level || hs[a.min(b)..a.max(b)].iter().any(|h| h.level < level) {
        return None;
    }
    let verbatim = scan::verbatim_regions(src);
    // The appendix package uses an environment, not just the \appendix switch.
    // Neither delimiter belongs to the adjacent section's movable text.
    let boundaries = [
        "\\end{document}",
        "\\appendix",
        "\\backmatter",
        "\\begin{appendices}",
        "\\end{appendices}",
    ];
    let end = |i: usize| {
        let next = hs[i + 1..]
            .iter()
            .find(|h| h.level <= level)
            .map_or(src.len(), |h| h.offset);
        let mut stop = next;
        for token in boundaries
            .into_iter()
            .chain(["\\bibliography{", "\\printbibliography"])
        {
            if let Some(at) = scan::find_live_token(src, hs[i].offset..stop, token, &verbatim) {
                stop = stop.min(at);
            }
        }
        stop
    };
    let cut = end(a);
    let place = if a < b { end(b) } else { to };
    let region_range = from.min(place)..cut.max(place);
    if boundaries
        .iter()
        .any(|tok| scan::find_live_token(src, region_range.clone(), tok, &verbatim).is_some())
    {
        return None;
    }
    let mut part = src[from..cut].to_owned();
    if !part.ends_with('\n') {
        part.push('\n');
    }
    let mut new = src.to_string();
    new.replace_range(from..cut, "");
    let mut at = if a < b { place - (cut - from) } else { place };
    if at > 0 && !new[..at].ends_with('\n') {
        new.insert(at, '\n');
        at += 1;
    }
    new.insert_str(at, &part);
    scan::balanced(&new).then_some((new, at))
}

/// `src` with the heading at `offset`, and every one under it, a level up or `deeper`: only their
/// commands change. `chapters`: the document has them.
pub fn shift(
    src: &str,
    offset: usize,
    deeper: bool,
    chapters: bool,
) -> Result<String, &'static str> {
    let hs = outline(src);
    let i = hs.iter().position(|h| h.offset == offset);
    let i = i.ok_or("The heading has changed meanwhile")?;
    let part = &hs[i..under(&hs, i)];
    if !deeper && hs[i].kind <= usize::from(!chapters) {
        return Err("It is at the highest level already");
    }
    if deeper && part.iter().any(|h| h.kind + 1 == CMDS.len()) {
        return Err("It, or a heading under it, is at the lowest level already");
    }
    let mut new = src.to_string();
    for h in part.iter().rev() {
        let to = if deeper { h.kind + 1 } else { h.kind - 1 };
        new.replace_range(h.offset..h.offset + CMDS[h.kind].len(), CMDS[to]);
    }
    Ok(new)
}

/// `src` with the title of the heading at `offset`, as the outline shows it, in the TeX `typed`.
pub fn retitle(src: &str, offset: usize, typed: &str) -> Result<String, &'static str> {
    let hs = outline(src);
    let h = hs.iter().find(|h| h.offset == offset);
    let h = h.ok_or("The heading has changed meanwhile")?;
    if typed.trim().is_empty() {
        return Err("A heading needs a title");
    }
    let mut text = element::tex_text(typed.trim()).ok_or("Its braces don’t match")?;
    let commands = typed.trim_end().match_indices('\\');
    let command = |(i, _): (usize, &str)| typed[i + 1..].starts_with(|c: char| c.is_alphabetic());
    if commands.into_iter().any(command) {
        // it is TeX (`\ref{fig_a}`): as typed, but for what would end the line
        text = typed.trim().to_string();
        while let Some(at) = scan::comment_start(&text) {
            text.insert(at, '\\');
        }
    }
    if src[..h.text.start].ends_with('[') && text.contains([']', '[']) {
        text = format!("{{{text}}}");
    }
    let mut new = src.to_string();
    new.replace_range(h.text.clone(), &text);
    Ok(new)
}

/// `src` with the command at `from` (an \input or \include, alone on its line) moved to before
/// the one at `to`, or after it when it stands below, the blank lines between them kept. None when
/// one shares its line, or when the appendix begins between them.
pub fn move_include(src: &str, from: usize, to: usize) -> Option<String> {
    let line = |at: usize| {
        let start = src[..at].rfind('\n').map_or(0, |n| n + 1);
        let end = src[at..].find('\n').map_or(src.len(), |n| at + n + 1);
        let text = src[start..end].trim();
        let one = src[start..at].trim().is_empty() && text.matches('\\').count() == 1;
        // (a comment after it goes with it)
        one.then_some(start..end)
    };
    let (a, b) = (line(from)?, line(to)?);
    let between = a.start.min(b.start)..a.end.max(b.end);
    let verbatim = scan::verbatim_regions(src);
    let parted = ["\\appendix", "\\backmatter", "\\part", "\\end{document}"];
    let parted = parted
        .iter()
        .any(|t| scan::find_live_token(src, between.clone(), t, &verbatim).is_some());
    if a == b || parted {
        return None;
    }
    // the blank lines between it and where it goes come along
    let blanks = |lines: &mut dyn Iterator<Item = &str>| {
        let blank = lines.take_while(|l| l.trim().is_empty());
        blank.map(str::len).sum::<usize>()
    };
    let mut line = src[a.clone()].to_string();
    if !line.ends_with('\n') {
        line.push('\n');
    }
    Some(if a.start < b.start {
        let gap = a.end + blanks(&mut src[a.end..b.start].split_inclusive('\n'));
        let whole = src[..b.end].ends_with('\n');
        [
            &src[..a.start],
            &src[gap..b.end],
            if whole { "" } else { "\n" },
            &src[a.end..gap],
            &line,
            &src[b.end..],
        ]
        .concat()
    } else {
        let gap = a.start - blanks(&mut src[b.end..a.start].split_inclusive('\n').rev());
        [
            &src[..b.start],
            &line,
            &src[gap..a.start],
            &src[b.start..gap],
            &src[a.end..],
        ]
        .concat()
    })
}

/// A figure, table or equation that the text can refer to.
#[derive(Clone, Debug, PartialEq)]
pub struct Float {
    /// Figure, Table or Equation.
    pub kind: &'static str,
    /// Its caption, or its label when it has none.
    pub title: String,
    pub offset: usize,
}

/// The figures, tables and equations of `src` that have a caption or a label, in order.
pub fn floats(src: &str) -> Vec<Float> {
    const ENVS: [(&str, &str); 13] = [
        ("figure", "Figure"),
        ("wrapfigure", "Figure"),
        ("sidewaysfigure", "Figure"),
        ("table", "Table"),
        ("wraptable", "Table"),
        ("sidewaystable", "Table"),
        ("longtable", "Table"),
        ("equation", "Equation"),
        ("align", "Equation"),
        ("gather", "Equation"),
        ("multline", "Equation"),
        ("flalign", "Equation"),
        ("eqnarray", "Equation"),
    ];
    let verbatim = scan::verbatim_regions(src);
    let live =
        |range: Range<usize>, token: &str| scan::find_live_token(src, range, token, &verbatim);
    let mut out = vec![];
    let mut from = 0;
    while let Some(at) = live(from..src.len(), "\\begin{") {
        from = at + 7;
        let Some(name) = src[from..].split('}').next() else {
            break;
        };
        let env = name.trim_end_matches('*');
        let Some((_, kind)) = ENVS.iter().find(|e| e.0 == env) else {
            continue;
        };
        let Some(end) = live(from..src.len(), &format!("\\end{{{name}}}")) else {
            continue;
        };
        // the last caption: those of the pictures side by side in it come first
        let mut caption = None;
        let mut next = from;
        while let Some(c) = live(next..end, "\\caption") {
            next = c + "\\caption".len();
            let mut open = next;
            if src[open..].starts_with('[') {
                open = scan::opts_close(src, open).map_or(open, |e| e + 1);
            }
            if src[open..].starts_with('{') {
                caption = scan::group_close(src, open).map(|e| readable(&src[open + 1..e]));
            }
        }
        let label = || {
            let open = live(from..end, "\\label{")? + "\\label".len();
            Some(
                src[open + 1..scan::group_close(src, open)?]
                    .trim()
                    .to_string(),
            )
        };
        let title = caption.filter(|c| !c.is_empty()).or_else(label);
        from = end;
        if let Some(title) = title {
            out.push(Float {
                kind,
                title: title.replace('\n', " "),
                offset: at,
            });
        }
    }
    out
}

/// A document's text as LaTeX reads it: each file where the one before brings it in.
pub struct Joined {
    pub text: String,
    parts: Vec<Part>,
}

/// A stretch of a file in the text.
struct Part {
    /// Where it stands in the text, and where in its file (by its place in the list).
    start: usize,
    file: usize,
    from: usize,
    /// The commands that brought it in, the outermost first: file and place.
    via: Vec<(usize, usize)>,
}

impl Joined {
    /// `files` are the document's, the main one first, with their text; `dir` is the folder that
    /// their names count from.
    pub fn new(files: &[(std::path::PathBuf, String)], dir: &std::path::Path) -> Self {
        let mut all = Self {
            text: String::new(),
            parts: vec![],
        };
        if !files.is_empty() {
            all.add(files, dir, 0, vec![], &mut vec![false; files.len()]);
        }
        all
    }

    fn add(
        &mut self,
        files: &[(std::path::PathBuf, String)],
        dir: &std::path::Path,
        file: usize,
        via: Vec<(usize, usize)>,
        read: &mut Vec<bool>,
    ) {
        read[file] = true;
        let text = &files[file].1;
        let part = |this: &mut Self, from: usize, to: usize| {
            this.parts.push(Part {
                start: this.text.len(),
                file,
                from,
                via: via.clone(),
            });
            this.text.push_str(&text[from..to]);
        };
        let mut from = 0;
        for (command, name) in super::insert::includes(text) {
            let found = super::insert::brought_in(dir, &name);
            let next = found.and_then(|p| files.iter().position(|f| f.0 == p));
            let Some(next) = next.filter(|&n| !read[n]) else {
                continue;
            };
            part(self, from, command.end);
            from = command.end;
            // (its text begins a line, and what comes after it another)
            self.text.push('\n');
            let via = via.iter().copied().chain([(file, command.start)]);
            self.add(files, dir, next, via.collect(), read);
            self.text.push('\n');
        }
        part(self, from, text.len());
    }

    /// Where the text has `at` of `file`.
    pub fn at(&self, file: usize, at: usize) -> Option<usize> {
        let parts = self.parts.iter().filter(|p| p.file == file);
        let part = parts.take_while(|p| p.from <= at).last()?;
        Some(part.start + at - part.from)
    }

    /// The file and place that `at` of the text comes from, and the commands that brought it in.
    pub fn place(&self, at: usize) -> (usize, usize, &[(usize, usize)]) {
        let i = self.parts.partition_point(|p| p.start <= at).max(1) - 1;
        let part = &self.parts[i];
        (part.file, part.from + (at - part.start), &part.via)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reordering_keeps_appendices_delimiters_in_place() {
        let src = r"\begin{document}
\section{Main}
\begin{appendices}
\section{Alpha}
Alpha text.
\section{Beta}
Beta text.
\end{appendices}
\end{document}";
        let [main, alpha, beta] = outline(src).try_into().unwrap();
        assert!(reorder_section(src, main.offset, alpha.offset).is_none());
        assert!(reorder_section(src, beta.offset, main.offset).is_none());
        let (moved, _) = reorder_section(src, alpha.offset, beta.offset).unwrap();
        assert_eq!(
            moved,
            r"\begin{document}
\section{Main}
\begin{appendices}
\section{Beta}
Beta text.
\section{Alpha}
Alpha text.
\end{appendices}
\end{document}"
        );
    }

    #[test]
    fn numbers_sections() {
        let o = outline(
            "\\section{A}\n%\\section{no}\n\\subsection*{B}\n\\subsection{C {x}}\n\\section[s]{D \\textcolor{red}{ab}}",
        );
        let got: Vec<(Option<&str>, &str)> = o
            .iter()
            .map(|h| (h.number.as_deref(), h.title.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                (Some("1"), "A"),
                (None, "B"),
                (Some("1.1"), "C x"),
                (Some("2"), "s")
            ]
        );
    }

    fn numbers(src: &str) -> Vec<(Option<String>, String)> {
        outline(src)
            .into_iter()
            .map(|h| (h.number, h.title))
            .collect()
    }

    #[test]
    fn the_appendix_numbers_in_letters() {
        let got = numbers(
            "\\section{A}\n\\section{B}\n\\appendix\n\\section{Constants}\n\\subsection{Units}\n\\section{More}",
        );
        let want = [
            (Some("1"), "A"),
            (Some("2"), "B"),
            (Some("A"), "Constants"),
            (Some("A.1"), "Units"),
            (Some("B"), "More"),
        ];
        assert_eq!(got, want.map(|(n, t)| (n.map(String::from), t.to_string())));
        // a commented \appendix changes nothing
        assert_eq!(
            numbers("%\\appendix\n\\section{A}")[0].0.as_deref(),
            Some("1")
        );
    }

    #[test]
    fn counters_set_in_the_source_are_followed() {
        let got = numbers(
            "\\setcounter{section}{4}\n\\section{A}\n\\addtocounter{section}{2}\n\\section{B}\n\\subsection{C}\n\\setcounter{subsection}{9}\n\\subsection{D}",
        );
        let nums: Vec<_> = got.iter().map(|g| g.0.as_deref().unwrap()).collect();
        assert_eq!(nums, ["5", "8", "8.1", "8.10"]);
    }

    #[test]
    fn a_title_is_as_the_contents_page_lists_it() {
        let got = numbers("\\section[Short]{A much longer title}\n\\section[]{Own}");
        assert_eq!(got[0].1, "Short");
        assert_eq!(got[1].1, "Own");
    }

    #[test]
    fn a_macros_own_section_is_not_listed() {
        let got = numbers("\\newcommand{\\note}[1]{\\section*{#1}}\n\\section{Real}");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].1, "Real");
    }

    #[test]
    fn a_hash_in_a_title_is_text() {
        let got =
            numbers("\\section{Using C\\# in practice}\n\\section{Ticket \\#42}\n\\section{Next}");
        let want = [
            (Some("1"), "Using C# in practice"),
            (Some("2"), "Ticket #42"),
            (Some("3"), "Next"),
        ];
        assert_eq!(got, want.map(|(n, t)| (n.map(String::from), t.to_string())));
    }

    #[test]
    fn an_appendix_in_the_preamble_is_a_definition() {
        let got = numbers(
            "\\let\\oldappendix\\appendix\n\\renewcommand{\\appendix}{\\oldappendix}\n\\begin{document}\n\\section{A}\n\\appendix\n\\section{B}",
        );
        let nums: Vec<_> = got.iter().map(|g| g.0.as_deref().unwrap()).collect();
        assert_eq!(nums, ["1", "A"]);
    }

    #[test]
    fn chapters_are_numbered_and_letters_after_the_appendix() {
        let got = numbers(
            "\\documentclass{report}\n\\begin{document}\n\\chapter{Intro}\n\\section{A}\n\\subsection{B}\n\\subsubsection{C}\n\\chapter{Next}\n\\section{D}\n\\appendix\n\\chapter{Data}\n\\section{E}\n\\section{F}",
        );
        let want = [
            (Some("1"), "Intro"),
            (Some("1.1"), "A"),
            (Some("1.1.1"), "B"),
            (None, "C"),
            (Some("2"), "Next"),
            (Some("2.1"), "D"),
            (Some("A"), "Data"),
            (Some("A.1"), "E"),
            (Some("A.2"), "F"),
        ];
        assert_eq!(got, want.map(|(n, t)| (n.map(String::from), t.to_string())));
        // a chapter is the top level; an article's sections stay so
        assert_eq!(outline("\\chapter{X}\n\\section{Y}")[1].level, 1);
        assert_eq!(outline("\\section{Y}")[0].level, 0);
    }

    #[test]
    fn a_set_counter_leaves_the_ones_below_alone() {
        let got = numbers(
            "\\section{A}\n\\subsection{B}\n\\setcounter{section}{4}\n\\subsection{C}\n\\addtocounter{section}{1}\n\\subsection{D}",
        );
        let nums: Vec<_> = got.iter().map(|g| g.0.as_deref().unwrap()).collect();
        assert_eq!(nums, ["1", "1.1", "4.2", "5.3"]);
    }

    #[test]
    fn paragraphs_are_listed_unnumbered() {
        let o = outline("\\section{A}\n\\paragraph{P}\n\\subparagraph{no}\n\\subsection{B}");
        let got: Vec<(usize, Option<&str>, &str)> = o
            .iter()
            .map(|h| (h.level, h.number.as_deref(), h.title.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![(0, Some("1"), "A"), (3, None, "P"), (1, Some("1.1"), "B")]
        );
    }

    #[test]
    fn the_contents_file_gives_the_numbers_it_printed() {
        let src = "\\section*{Experimental Premises}\n\\subsection{SI Units \\& Prefixes}\n\\subsection{Error}\n\\section{Next}";
        let toc = "\\babel@toc {nil}{}\\relax \n\\contentsline {section}{0\\hskip 1em\\relax Experimental Premises}{5}{section*.3}%\n\\contentsline {subsection}{\\numberline {0.1}SI Units \\& Prefixes}{5}{subsection.0.1}%\n\\contentsline {subsection}{\\numberline {0.2}Error}{5}{subsection.0.2}%\n\\contentsline {section}{\\numberline {1}Next}{7}{section.1}%\n";
        let mut o = outline(src);
        // from the source alone, the starred section has no number and the rest count from 1
        assert_eq!(o[0].number, None);
        reconcile(&mut o, toc, true);
        let nums: Vec<_> = o.iter().map(|h| h.number.as_deref()).collect();
        assert_eq!(nums, [Some("0"), Some("0.1"), Some("0.2"), Some("1")]);
    }

    #[test]
    fn a_heading_the_contents_file_does_not_list_keeps_its_number() {
        // renamed since the file was written; and one below the contents depth
        let src = "\\section{Renamed}\n\\subsubsection{Deep}\n\\section{Two}";
        let toc = "\\contentsline {section}{\\numberline {1}Old name}{1}{section.1}%\n\\contentsline {section}{\\numberline {2}Two}{2}{section.2}%\n";
        let mut o = outline(src);
        reconcile(&mut o, toc, true);
        let nums: Vec<_> = o.iter().map(|h| h.number.as_deref()).collect();
        assert_eq!(nums, [Some("1"), Some("1.0.1"), Some("2")]);
    }

    #[test]
    fn a_title_that_comes_twice_is_matched_in_order() {
        let src = "\\section{Intro}\n\\section{Middle}\n\\section{Intro}";
        let toc = "\\contentsline {section}{\\numberline {1}Intro}{1}{section.1}%\n\\contentsline {section}{\\numberline {7}Middle}{2}{section.2}%\n\\contentsline {section}{\\numberline {8}Intro}{3}{section.3}%\n";
        let mut o = outline(src);
        reconcile(&mut o, toc, true);
        let nums: Vec<_> = o.iter().map(|h| h.number.as_deref()).collect();
        assert_eq!(nums, [Some("1"), Some("7"), Some("8")]);
    }

    fn nums(o: &[Heading]) -> Vec<Option<&str>> {
        o.iter().map(|h| h.number.as_deref()).collect()
    }

    #[test]
    fn a_heading_added_since_the_run_does_not_have_anothers_number() {
        let was = "\\section{A}\n\\section{B}\n\\section{C}";
        let mut o = outline(was);
        let run: Vec<Printed> = o
            .iter()
            .map(|h| (h.level, h.number.clone(), h.number.clone()))
            .collect();
        // added above, below and as another level; a renamed one keeps its number
        for (now, want) in [
            (
                "\\section{A}\n\\section{New}\n\\section{B}\n\\section{C}",
                vec!["1", "2", "3", "4"],
            ),
            (
                "\\section{A}\n\\subsection{New}\n\\section{B}\n\\section{C}",
                vec!["1", "1.1", "2", "3"],
            ),
            ("\\section{B}\n\\section{C}", vec!["1", "2"]),
            (
                "\\section{A}\n\\section{Renamed}\n\\section{C}",
                vec!["1", "2", "3"],
            ),
        ] {
            o = outline(now);
            keep_printed(&mut o, &run);
            assert_eq!(
                nums(&o).into_iter().flatten().collect::<Vec<_>>(),
                want,
                "{now}"
            );
        }
        // the printed numbers stay up to the change
        let run: Vec<Printed> = vec![
            (0, Some("1".into()), Some("7".into())),
            (0, Some("2".into()), Some("8".into())),
        ];
        o = outline("\\section{A}\n\\subsection{N}\n\\section{B}");
        keep_printed(&mut o, &run);
        assert_eq!(nums(&o), [Some("7"), Some("1.1"), Some("2")]);
    }

    #[test]
    fn a_chapter_is_not_numbered_as_another() {
        let line = |n: &str, t: &str| {
            format!("\\contentsline {{section}}{{\\numberline {{{n}}}{t}}}{{1}}{{x}}%\n")
        };
        let toc: String = [
            ("1", "One"),
            ("1.1", "Summary"),
            ("2", "Two"),
            ("2.1", "Summary"),
            ("3", "Three"),
            ("3.1", "More"),
            ("3.2", "Summary"),
        ]
        .iter()
        .map(|(n, t)| line(n, t))
        .collect();
        let of = |src: &str| {
            let mut o = outline(src);
            reconcile(&mut o, &toc, false);
            o.into_iter().map(|h| h.number.unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(of("\\chapter{One}\n\\section{Summary}"), ["1", "1.1"]);
        assert_eq!(of("\\chapter{Two}\n\\section{Summary}"), ["2", "2.1"]);
        assert_eq!(
            of("\\chapter{Three}\n\\section{More}\n\\section{Summary}"),
            ["3", "3.1", "3.2"]
        );
        // which Summary it is cannot be told: none of the others' numbers
        assert_eq!(of("\\section{Summary}"), ["1"]);
    }

    #[test]
    fn titles_read_as_text() {
        for (tex, want) in [
            (r"Eigenvalues $\lambda_n$", "Eigenvalues λn"),
            (r"CO$_2$ at 10$^{-3}$\,m", "CO₂ at 10⁻³m"),
            (
                r"The \emph{heat} equation \& more",
                "The heat equation & more",
            ),
            (r"a\_b", "a_b"),
            (r"\texorpdfstring{$\alpha$}{alpha} decay", "αalpha decay"),
            (r"\LaTeX{} for theses", "LaTeX for theses"),
        ] {
            assert_eq!(readable(tex), want, "{tex}");
        }
    }

    #[test]
    fn verbatim_and_comments_have_no_headings() {
        let src = "\\section{A}\n\\begin{verbatim}\n\\section{no}\n\\end{verbatim}\n50\\% \\section{B} % \\section{no}\n";
        let titles: Vec<_> = outline(src).into_iter().map(|h| h.title).collect();
        assert_eq!(titles, ["A", "B"]);
    }

    /// With text that must stay as it is: headings in comments, in verbatim text and in a macro.
    const PAPER: &str = "\\newcommand{\\note}[1]{\\section*{#1}}\n\\section{Theory} % \\section{old}\nText.\n\\subsection*{Rods}\\label{s:rods}\n\\begin{verbatim}\n\\subsection{no}\n\\end{verbatim}\n%\\subsection{gone}\n\\subsubsection[Short]{A long one}\n\\section{Next}\n";

    fn place(title: &str) -> usize {
        let h = outline(PAPER).into_iter().find(|h| h.title == title);
        h.unwrap().offset
    }

    #[test]
    fn a_heading_goes_down_and_up_with_all_under_it() {
        let down = shift(PAPER, place("Theory"), true, false).unwrap();
        let want = PAPER
            .replace("\\section{Theory}", "\\subsection{Theory}")
            .replace("\\subsection*{Rods}", "\\subsubsection*{Rods}")
            .replace("\\subsubsection[Short]", "\\paragraph[Short]");
        assert_eq!(down, want);
        let theory = down.find("\\subsection{Theory}").unwrap();
        assert_eq!(shift(&down, theory, false, false).unwrap(), PAPER);
        // the lowest, the highest, and higher where there are chapters
        assert!(shift(&down, theory, true, false).is_err());
        assert!(shift(PAPER, place("Next"), false, false).is_err());
        let up = shift(PAPER, place("Next"), false, true).unwrap();
        assert_eq!(up, PAPER.replace("\\section{Next}", "\\chapter{Next}"));
        assert!(shift(PAPER, place("Next") + 1, true, false).is_err());
    }

    #[test]
    fn a_title_is_changed_where_it_is_shown() {
        let new = |title: &str, typed: &str| retitle(PAPER, place(title), typed);
        assert_eq!(
            new("Theory", " Heat & $T_0$ in 100% "),
            Ok(PAPER.replace("{Theory}", "{Heat \\& $T_0$ in 100\\%}"))
        );
        // the short one is what the outline shows
        assert_eq!(
            new("Short", "In [0, 1]"),
            Ok(PAPER.replace("[Short]", "[{In [0, 1]}]"))
        );
        assert_eq!(
            new("Rods", "See \\ref{s:a_b} % x"),
            Ok(PAPER.replace("{Rods}", "{See \\ref{s:a_b} \\% x}"))
        );
        assert!(new("Rods", "  ").is_err() && new("Rods", "a}").is_err());
        assert!(new("Rods", "a\\").is_err());
    }

    #[test]
    fn chapters_change_places_by_their_commands() {
        let main = "\\begin{document}\n\\include{one}\n% two is long\n  \\include{two} % draft\n\\include{three}\n\\appendix\n\\include{app}\n\\end{document}\n";
        let at = |name: &str| main.find(&format!("\\include{{{name}}}")).unwrap();
        assert_eq!(
            move_include(main, at("two"), at("one")).unwrap(),
            "\\begin{document}\n  \\include{two} % draft\n\\include{one}\n% two is long\n\\include{three}\n\\appendix\n\\include{app}\n\\end{document}\n"
        );
        assert_eq!(
            move_include(main, at("one"), at("three")).unwrap(),
            "\\begin{document}\n% two is long\n  \\include{two} % draft\n\\include{three}\n\\include{one}\n\\appendix\n\\include{app}\n\\end{document}\n"
        );
        assert_eq!(move_include(main, at("one"), at("app")), None);
        assert_eq!(move_include(main, at("one"), at("one")), None);
        // the blank lines between them stay as the file had them
        let paper =
            "\\maketitle\n\\input{a}\n\n\\input{b}\n\n% long\n\\input{c}\n\\end{document}\n";
        let at = |name: &str| paper.find(&format!("\\input{{{name}}}")).unwrap();
        for (from, to, want) in [
            ("a", "c", "\\input{b}\n\n% long\n\\input{c}\n\n\\input{a}\n"),
            ("a", "b", "\\input{b}\n\n\\input{a}\n\n% long\n\\input{c}\n"),
            ("b", "a", "\\input{b}\n\n\\input{a}\n\n% long\n\\input{c}\n"),
        ] {
            assert_eq!(
                move_include(paper, at(from), at(to)).unwrap(),
                format!("\\maketitle\n{want}\\end{{document}}\n"),
                "{from} to {to}"
            );
        }
        assert_eq!(
            move_include("\\input{a}\n\n\\input{c}", 0, 11).unwrap(),
            "\\input{c}\n\n\\input{a}\n"
        );
        let line = "\\input{a}\\input{b}\n\\input{c}";
        assert_eq!(
            move_include(line, 9, line.find("\\input{c}").unwrap()),
            None
        );
        let last = "\\input{a}\n\\input{c}";
        assert_eq!(
            move_include(last, 0, 10).unwrap(),
            "\\input{c}\n\\input{a}\n"
        );
    }

    #[test]
    fn floats_are_told_by_their_captions_or_labels() {
        let src = "\\begin{figure}[t]\n\\begin{subfigure}{1cm}\\caption{part}\\end{subfigure}\n\\caption[s]{The \\emph{rod}}\\label{f}\n\\end{figure}\n%\\begin{table}\\caption{no}\\end{table}\n\\begin{equation}\\label{eq:heat} x \\end{equation}\n\\begin{equation} y \\end{equation}\n\\begin{table*}\\caption{Runs}\\end{table*}";
        let got: Vec<_> = floats(src).into_iter().map(|f| (f.kind, f.title)).collect();
        let want = [
            ("Figure", "The rod"),
            ("Equation", "eq:heat"),
            ("Table", "Runs"),
        ];
        assert_eq!(got, want.map(|(k, t)| (k, t.to_string())));
    }

    #[test]
    fn a_document_is_read_through_its_files() {
        let d = std::env::temp_dir().join(format!("rtd-joined-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let d = d.canonicalize().unwrap();
        let main =
            "\\chapter{Zero}\n\\include{one} % x\n\\appendix\n\\input{two}\n\\section{Last}\n";
        let texts = [
            ("main.tex", main),
            ("one.tex", "\\chapter{One}\n\\section{In one}"),
            ("two.tex", "\\chapter{Two}"),
        ];
        let files: Vec<_> = texts
            .iter()
            .map(|(f, t)| {
                std::fs::write(d.join(f), t).unwrap();
                (d.join(f), t.to_string())
            })
            .collect();
        let all = Joined::new(&files, &d);
        let got: Vec<_> = outline(&all.text)
            .into_iter()
            .map(|h| {
                let (file, at, via) = all.place(h.offset);
                assert!(files[file].1[at..].starts_with(CMDS[h.kind]), "{}", h.title);
                assert_eq!(all.at(file, at), Some(h.offset));
                (h.number.unwrap(), h.title, file, via.len())
            })
            .collect();
        let want = [
            ("1", "Zero", 0, 0),
            ("2", "One", 1, 1),
            ("2.1", "In one", 1, 1),
            ("A", "Two", 2, 1),
            ("A.1", "Last", 0, 0),
        ];
        assert_eq!(got, want.map(|(n, t, f, v)| (n.into(), t.into(), f, v)));
        let _ = std::fs::remove_dir_all(&d);
    }
}
