// Line spacing, the space between paragraphs, and the page header and footer, as the Document
// panel sets them: each is a few lines of the preamble (`\onehalfspacing`, `\setlength{\parskip}{…}`,
// `fancyhdr`'s `\fancyhead`), found by the line they begin with and rewritten as a whole.
use super::element::{Change, change};
use super::preamble;

/// The preamble: what comes before `\begin{document}`.
fn preamble_end(src: &str) -> Option<usize> {
    super::preamble::begin_document(src)
}

/// Where the first command of the preamble that begins with `prefix` is: the offset of its line,
/// the offset after its last line (a `{…}` can run over several), and its `{…}` argument ("" when
/// it has none, as `\doublespacing`). A longer name (`\authorrunning` for `\author`) is another
/// command.
fn find_cmd(pre: &str, prefix: &str) -> Option<(usize, usize, String)> {
    let word = prefix.ends_with(|c: char| c.is_ascii_alphabetic());
    let mut start = 0;
    for line in pre.split_inclusive('\n') {
        let t = line.trim_start();
        let rest = t
            .strip_prefix(prefix)
            .filter(|r| !word || !r.starts_with(|c: char| c.is_ascii_alphabetic()));
        if let Some(rest) = rest {
            let rest = rest.trim();
            let mut end = start + line.len();
            let arg = match rest.strip_prefix('{') {
                Some(inner) => {
                    // the group may close on a later line
                    let open = start + line.len() - line.trim_start().len() + prefix.len();
                    let open = open + pre[open..].find('{').unwrap_or(0);
                    match super::caret::group_close(pre, open) {
                        Some(close) => {
                            end = pre[close..].find('\n').map_or(pre.len(), |n| close + n + 1);
                            pre[open + 1..close].trim().to_string()
                        }
                        None => inner
                            .rfind('}')
                            .map_or(inner, |i| &inner[..i])
                            .trim()
                            .to_string(),
                    }
                }
                None => String::new(),
            };
            return Some((start, end.max(start + line.len()), arg));
        }
        start += line.len();
    }
    None
}

/// The `{…}` after the first preamble command that begins with `prefix`.
fn line_arg(src: &str, prefix: &str) -> Option<String> {
    find_cmd(&src[..preamble_end(src)?], prefix).map(|c| c.2)
}

/// The preamble rewritten by `edit`, as one change; None when it comes out the same.
pub(super) fn rewrite(
    src: &str,
    packages: Vec<&'static str>,
    edit: impl FnOnce(&mut String),
) -> Option<Change> {
    let end = preamble_end(src)?;
    let mut pre = src[..end].to_string();
    edit(&mut pre);
    if pre == src[..end] {
        return None;
    }
    let mut c = change(0..end, pre)?;
    c.packages = packages;
    Some(c)
}

/// `pre` without the lines that begin with any of `prefixes`.
pub(super) fn drop_lines(pre: &mut String, prefixes: &[&str]) {
    let kept: Vec<&str> = pre
        .split_inclusive('\n')
        .filter(|l| !prefixes.iter().any(|p| l.trim_start().starts_with(p)))
        .collect();
    *pre = kept.concat();
}

pub(super) fn append(pre: &mut String, line: &str) {
    if !pre.is_empty() && !pre.ends_with('\n') {
        pre.push('\n');
    }
    pre.push_str(line);
    pre.push('\n');
}

const SPACING: &[&str] = &[
    "\\singlespacing",
    "\\onehalfspacing",
    "\\doublespacing",
    "\\setstretch",
];

/// `""` (single), `"onehalf"` or `"double"`.
pub fn spacing(src: &str) -> String {
    if line_arg(src, "\\doublespacing").is_some() {
        "double".into()
    } else if line_arg(src, "\\onehalfspacing").is_some() {
        "onehalf".into()
    } else {
        String::new()
    }
}

pub fn set_spacing(src: &str, v: &str) -> Option<Change> {
    let cmd = match v {
        "onehalf" => "\\onehalfspacing",
        "double" => "\\doublespacing",
        "" => "",
        _ => return None,
    };
    let packages = if cmd.is_empty() {
        vec![]
    } else {
        vec!["setspace"]
    };
    rewrite(src, packages, |pre| {
        drop_lines(pre, SPACING);
        if !cmd.is_empty() {
            append(pre, cmd);
        }
    })
}

/// The title page's `key` (`title`, `author` or `date`) as the preamble has it. A `\date{}` reads
/// as "none" (no date printed); no `\date` at all as "" (LaTeX prints today's).
pub fn meta(src: &str, key: &str) -> String {
    let prefix = format!("\\{key}");
    match line_arg(src, &prefix) {
        Some(v) if v.is_empty() && key == "date" => "none".into(),
        Some(v) => v,
        None => String::new(),
    }
}

/// `\title{…}`, `\author{…}` or `\date{…}` in the preamble made to say `v`; "" takes it out, and
/// for the date "none" is `\date{}`.
pub fn set_meta(src: &str, key: &str, v: &str) -> Option<Change> {
    // a value must be one balanced group, or the rest of the preamble is swallowed
    let v = v.trim();
    if v.contains('\n') || super::caret::group_close(&format!("{{{v}}}"), 0) != Some(v.len() + 1) {
        return None;
    }
    let line = match (key, v) {
        (_, "") => String::new(),
        ("date", "none") => "\\date{}".to_string(),
        _ => format!("\\{key}{{{v}}}"),
    };
    let prefix = format!("\\{key}");
    rewrite(src, vec![], |pre| {
        // replaced where it stands (all its lines), else added at the end of the preamble
        let at = find_cmd(pre, &prefix).map(|(start, end, _)| (start, end));
        match (at, line.is_empty()) {
            (Some((start, end)), true) => pre.replace_range(start..end, ""),
            (Some((start, end)), false) => pre.replace_range(start..end, &format!("{line}\n")),
            (None, false) => append(pre, &line),
            (None, true) => {}
        }
    })
}

const HEADINGS: &[(&str, &str)] = &[
    ("sans", "\\sffamily"),
    ("smallcaps", "\\scshape"),
    ("centered", "\\centering"),
    ("sans-centered", "\\sffamily\\centering"),
];

/// How headings are set (`sectsty`'s `\allsectionsfont`): "" for the class's own, or a name from
/// HEADINGS.
pub fn headings(src: &str) -> String {
    let Some(arg) = line_arg(src, "\\allsectionsfont") else {
        return String::new();
    };
    HEADINGS
        .iter()
        .find(|(_, d)| *d == arg)
        .map(|(n, _)| (*n).to_string())
        .unwrap_or_default()
}

pub fn set_headings(src: &str, v: &str) -> Option<Change> {
    let decl = HEADINGS.iter().find(|(n, _)| *n == v).map(|(_, d)| *d);
    if !v.is_empty() && decl.is_none() {
        return None;
    }
    let packages = if decl.is_some() {
        vec!["sectsty"]
    } else {
        vec![]
    };
    rewrite(src, packages, |pre| {
        drop_lines(pre, &["\\allsectionsfont"]);
        if let Some(d) = decl {
            append(pre, &format!("\\allsectionsfont{{{d}}}"));
        }
    })
}

/// The space between paragraphs, as set (`6pt`), or empty.
pub fn parskip(src: &str) -> String {
    line_arg(src, "\\setlength{\\parskip}").unwrap_or_default()
}

pub fn set_parskip(src: &str, v: &str) -> Option<Change> {
    rewrite(src, vec![], |pre| {
        drop_lines(pre, &["\\setlength{\\parskip}"]);
        if !v.is_empty() {
            append(pre, &format!("\\setlength{{\\parskip}}{{{v}}}"));
        }
    })
}

/// What the page header and footer are: the header's text, the footer's, and where the page
/// number goes (`center` is LaTeX's own, `right`, `headright`, `none`).
pub struct HeadFoot {
    pub header: String,
    pub footer: String,
    pub number: &'static str,
}

const PAGE: &str = "\\thepage";

pub fn head_foot(src: &str) -> HeadFoot {
    let arg = |p: &str| line_arg(src, p);
    let header = arg("\\fancyhead[C]").unwrap_or_default();
    let footer = arg("\\fancyfoot[L]").unwrap_or_default();
    let number = if arg("\\pagestyle{empty}").is_some() {
        "none"
    } else if arg("\\pagestyle{fancy}").is_none() {
        "center"
    } else if arg("\\fancyfoot[R]").as_deref() == Some(PAGE) {
        "right"
    } else if arg("\\fancyhead[R]").as_deref() == Some(PAGE) {
        "headright"
    } else if arg("\\fancyfoot[C]").as_deref() == Some(PAGE) {
        "center"
    } else {
        "none"
    };
    HeadFoot {
        header,
        footer,
        number,
    }
}

/// One of the header's text, the footer's, or the page number's place made `v`.
pub fn set_head_foot(src: &str, key: &str, v: &str) -> Option<Change> {
    let mut now = head_foot(src);
    match key {
        "header" => now.header = v.to_string(),
        "footer" => now.footer = v.to_string(),
        "pagenumber" if ["center", "right", "headright", "none"].contains(&v) => {
            now.number = ["center", "right", "headright", "none"]
                .into_iter()
                .find(|n| *n == v)?
        }
        _ => return None,
    }
    // LaTeX's own (the number at the bottom centre, no text) needs none of it
    let plain = now.header.is_empty() && now.footer.is_empty();
    let packages = if plain && now.number != "right" && now.number != "headright" {
        vec![]
    } else {
        vec!["fancyhdr"]
    };
    rewrite(src, packages, |pre| {
        drop_lines(
            pre,
            &[
                "\\pagestyle{",
                "\\fancyhf{}",
                "\\fancyhead",
                "\\fancyfoot",
                "\\renewcommand{\\headrulewidth}",
            ],
        );
        if plain && now.number == "center" {
            return;
        }
        if plain && now.number == "none" {
            append(pre, "\\pagestyle{empty}");
            return;
        }
        append(pre, "\\pagestyle{fancy}");
        append(pre, "\\fancyhf{}");
        if !now.header.is_empty() {
            append(pre, &format!("\\fancyhead[C]{{{}}}", now.header));
        }
        if !now.footer.is_empty() {
            append(pre, &format!("\\fancyfoot[L]{{{}}}", now.footer));
        }
        match now.number {
            "center" => append(pre, &format!("\\fancyfoot[C]{{{PAGE}}}")),
            "right" => append(pre, &format!("\\fancyfoot[R]{{{PAGE}}}")),
            "headright" => append(pre, &format!("\\fancyhead[R]{{{PAGE}}}")),
            _ => {}
        }
        append(pre, "\\renewcommand{\\headrulewidth}{0pt}");
    })
}

/// Whether the packages of `src` already load `name`.
#[allow(dead_code)]
pub fn loads(src: &str, name: &str) -> bool {
    preamble::packages(src).iter().any(|p| p == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\nText.\n\\end{document}\n";

    fn apply(src: &str, c: Change) -> String {
        let mut s = src.to_string();
        s.replace_range(c.range, &c.text);
        s
    }

    #[test]
    fn spacing_is_written_read_and_taken_out() {
        assert_eq!(spacing(DOC), "");
        let c = set_spacing(DOC, "double").unwrap();
        assert_eq!(c.packages, ["setspace"]);
        let s = apply(DOC, c);
        assert!(s.contains("\\doublespacing\n\\begin{document}"), "{s}");
        assert_eq!(spacing(&s), "double");
        // changed to another, then back: nothing of it is left
        let s2 = apply(&s, set_spacing(&s, "onehalf").unwrap());
        assert!(s2.contains("\\onehalfspacing") && !s2.contains("\\doublespacing"));
        let s3 = apply(&s2, set_spacing(&s2, "").unwrap());
        assert_eq!(s3, DOC);
        assert!(set_spacing(DOC, "").is_none());
        assert!(set_spacing(DOC, "triple").is_none());
    }

    #[test]
    fn the_title_author_and_date_are_read_and_written() {
        let src = "\\documentclass{article}\n\\title{A Title}\n\\begin{document}\nText.\n\\end{document}\n";
        assert_eq!(meta(src, "title"), "A Title");
        assert_eq!(meta(src, "author"), "");
        assert_eq!(meta(src, "date"), "");
        // added at the end of the preamble
        let s = apply(src, set_meta(src, "author", "Ann Lee").unwrap());
        assert!(
            s.contains("\\title{A Title}\n\\author{Ann Lee}\n\\begin{document}"),
            "{s}"
        );
        // changed where it stands
        let s = apply(&s, set_meta(&s, "title", "Other").unwrap());
        assert_eq!(meta(&s, "title"), "Other");
        assert_eq!(s.matches("\\title").count(), 1);
        // no date is `\date{}`
        let s = apply(&s, set_meta(&s, "date", "none").unwrap());
        assert!(s.contains("\\date{}"), "{s}");
        assert_eq!(meta(&s, "date"), "none");
        // and taken out again
        let s = apply(&s, set_meta(&s, "date", "").unwrap());
        assert_eq!(meta(&s, "date"), "");
        assert!(set_meta(&s, "date", "").is_none());
        // `\authors` is not `\author`
        let other = "\\documentclass{article}\n\\authors{x}\n\\begin{document}\n\\end{document}\n";
        assert!(set_meta(other, "author", "").is_none());
    }

    #[test]
    fn headings_are_styled_and_set_back() {
        assert_eq!(headings(DOC), "");
        let c = set_headings(DOC, "sans-centered").unwrap();
        assert_eq!(c.packages, ["sectsty"]);
        let s = apply(DOC, c);
        assert!(
            s.contains("\\allsectionsfont{\\sffamily\\centering}\n\\begin{document}"),
            "{s}"
        );
        assert_eq!(headings(&s), "sans-centered");
        let s2 = apply(&s, set_headings(&s, "smallcaps").unwrap());
        assert_eq!(headings(&s2), "smallcaps");
        assert_eq!(s2.matches("allsectionsfont").count(), 1);
        assert_eq!(apply(&s2, set_headings(&s2, "").unwrap()), DOC);
        assert!(set_headings(DOC, "huge").is_none());
    }

    #[test]
    fn a_line_of_the_body_is_not_the_preambles() {
        let src = "\\documentclass{article}\n\\begin{document}\n\\doublespacing\n\\end{document}\n";
        assert_eq!(spacing(src), "");
    }

    #[test]
    fn the_space_between_paragraphs() {
        let s = apply(DOC, set_parskip(DOC, "6pt").unwrap());
        assert_eq!(parskip(&s), "6pt");
        let s2 = apply(&s, set_parskip(&s, "1em").unwrap());
        assert_eq!(parskip(&s2), "1em");
        assert_eq!(s2.matches("parskip").count(), 1);
        assert_eq!(apply(&s2, set_parskip(&s2, "").unwrap()), DOC);
    }

    #[test]
    fn header_footer_and_the_page_number() {
        let h = head_foot(DOC);
        assert_eq!(
            (h.header.as_str(), h.footer.as_str(), h.number),
            ("", "", "center")
        );
        // text in the header turns fancyhdr on and keeps the number at the bottom
        let c = set_head_foot(DOC, "header", "My notes").unwrap();
        assert_eq!(c.packages, ["fancyhdr"]);
        let s = apply(DOC, c);
        assert!(s.contains("\\fancyhead[C]{My notes}") && s.contains("\\fancyfoot[C]{\\thepage}"));
        let h = head_foot(&s);
        assert_eq!((h.header.as_str(), h.number), ("My notes", "center"));
        // the number moved to the right, then taken off; the header stays
        let s = apply(&s, set_head_foot(&s, "pagenumber", "right").unwrap());
        assert_eq!(head_foot(&s).number, "right");
        let s = apply(&s, set_head_foot(&s, "pagenumber", "none").unwrap());
        assert_eq!(head_foot(&s).number, "none");
        assert_eq!(head_foot(&s).header, "My notes");
        assert_eq!(s.matches("\\pagestyle").count(), 1);
        // everything back to LaTeX's own leaves the preamble as it was
        let s = apply(&s, set_head_foot(&s, "header", "").unwrap());
        let s = apply(&s, set_head_foot(&s, "pagenumber", "center").unwrap());
        assert_eq!(s, DOC);
    }

    #[test]
    fn no_number_and_no_text_is_an_empty_page_style() {
        let s = apply(DOC, set_head_foot(DOC, "pagenumber", "none").unwrap());
        assert!(s.contains("\\pagestyle{empty}"), "{s}");
        assert_eq!(head_foot(&s).number, "none");
    }

    #[test]
    fn a_title_over_several_lines_is_replaced_whole() {
        let src = "\\documentclass{article}\n\\author{Ann \\and\n  Bob}\n\\begin{document}\n\\end{document}\n";
        assert_eq!(meta(src, "author"), "Ann \\and\n  Bob");
        let s = apply(src, set_meta(src, "author", "Cy").unwrap());
        assert_eq!(
            s,
            "\\documentclass{article}\n\\author{Cy}\n\\begin{document}\n\\end{document}\n"
        );
    }

    #[test]
    fn a_longer_command_is_not_the_title_or_author() {
        let src = "\\documentclass{article}\n\\authorrunning{Lee}\n\\titlerunning{Short}\n\\begin{document}\n\\end{document}\n";
        assert_eq!(meta(src, "author"), "");
        assert_eq!(meta(src, "title"), "");
        let s = apply(src, set_meta(src, "author", "Ann").unwrap());
        assert!(
            s.contains("\\authorrunning{Lee}\n") && s.contains("\\author{Ann}\n"),
            "{s}"
        );
    }

    #[test]
    fn an_unbalanced_value_is_refused() {
        let src = "\\documentclass{article}\n\\begin{document}\n\\end{document}\n";
        assert!(set_meta(src, "title", "A } B").is_none());
        assert!(set_meta(src, "title", "A { B").is_none());
        assert!(set_meta(src, "title", "A\nB").is_none());
        assert!(set_meta(src, "title", "A {B} C").is_some());
    }
}
