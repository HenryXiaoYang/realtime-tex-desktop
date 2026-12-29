// The caption and the label of a figure or a table (and a formula's label): where a new one goes,
// after what the float shows and outside its boxes, and a table's caption moved over or under it.
use super::float::{blanks, env_head};
use super::{Change, Element, change};
use crate::document::command::{cmd_at, find_cmd};
use crate::document::insert::ROOM;
use crate::document::{caret, classes, preamble, scan, table};
use std::ops::Range;

/// The argument of `\name{…}` in `el`, "" when there is none.
pub(super) fn text_of(src: &str, el: &Element, name: &str) -> String {
    find_cmd(src, el.range.clone(), name)
        .and_then(|c| c.arg)
        .map(|a| src[a].to_string())
        .unwrap_or_default()
}

/// `\name{…}` in `el` made to hold `v`: inserted after the figure's graphics (or the
/// environment's first line) when missing; removed when `v` is empty.
pub(super) fn set_cmd_arg(src: &str, el: &Element, name: &str, v: &str) -> Option<Change> {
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
            let apart = caret::apart(&src[..c.start], &src[c.end..]);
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

pub(super) const CAPTIONS: &[(&str, &str)] = &[("above", "Above"), ("below", "Below")];

/// A table's caption, with the label right after it: where they are, the head they go under when
/// over the table, and where that ends.
pub(super) struct CaptionPlace {
    range: Range<usize>,
    pub(super) above: bool,
    top: usize,
    bottom: usize,
}

/// None where they cannot change sides: in a box of their own, or with no table to go by.
pub(super) fn caption_place(src: &str, el: &Element) -> Option<CaptionPlace> {
    let (_, _, head) = env_head(src, el)?;
    let c = find_cmd(src, el.range.clone(), "caption")?;
    let label = find_cmd(src, c.end..el.range.end, "label");
    let label = label.filter(|l| src[c.end..l.start].trim().is_empty());
    let range = c.start..label.map_or(c.end, |l| l.end);
    let t = table::find(src, el.range.clone())?;
    let above = range.end <= t.spec.start;
    if !scan::balanced(src.get(head..range.start)?) {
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

pub(super) fn move_caption(src: &str, el: &Element, above: bool) -> Option<Change> {
    let c = caption_place(src, el).filter(|c| c.above != above)?;
    let text = &src[c.range.clone()];
    // the lines they are on, and the room under them
    let mut cut = src[..c.range.start].trim_end().len()..c.range.end;
    let rest = src[cut.end..].trim_start();
    if c.above && rest.starts_with(ROOM) {
        cut.end = src.len() - rest.len() + ROOM.len();
    }
    // (a comment before them keeps its line end, or it would go on over what comes next)
    if preamble::commented(src, cut.start)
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
                    match preamble::literal_end(src, at) {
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

#[cfg(test)]
mod tests {
    use super::super::{element_at, set, tests::apply};
    use super::*;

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
            assert!(preamble::commented(&s, s.len() - 11), "{s}");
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
}
