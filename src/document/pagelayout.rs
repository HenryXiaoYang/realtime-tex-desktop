// Line spacing, the space between paragraphs, and the page header and footer, as the Document
// panel sets them: each is a few lines of the preamble (`\onehalfspacing`, `\setlength{\parskip}{…}`,
// `fancyhdr`'s `\fancyhead`), found by the line they begin with and rewritten as a whole.
use super::caret::{defines, looked_past};
use super::element::{Change, change};
use super::format::add_package;
use super::scan::{group_close, opts_close, verbatim_regions};
use std::ops::Range;

/// The preamble: what comes before `\begin{document}`.
fn preamble_end(src: &str) -> Option<usize> {
    super::preamble::begin_document(src)
}

/// A command of the preamble: all of it, and the inside of its `{…}` argument.
struct Cmd {
    range: Range<usize>,
    arg: Range<usize>,
}

/// Declarations with no argument.
const BARE: [&str; 3] = ["\\singlespacing", "\\onehalfspacing", "\\doublespacing"];

/// The commands of the preamble that begin with `prefix`, with the `[options]` and the argument
/// each has (over several lines, too), outside comments and other commands' arguments. A longer
/// name (`\authorrunning` for `\author`) is another command.
fn find_cmds(pre: &str, prefix: &str) -> Vec<Cmd> {
    let b = pre.as_bytes();
    let word = prefix.ends_with(|c: char| c.is_ascii_alphabetic());
    let verbatim = verbatim_regions(pre);
    let blank = |i: usize| i + pre[i..].len() - pre[i..].trim_start_matches([' ', '\t']).len();
    let (mut out, mut i, mut depth) = (vec![], 0, 0usize);
    while i < b.len() {
        if let Some(v) = verbatim.iter().find(|v| v.start == i) {
            i = v.end;
            continue;
        }
        match b[i] {
            b'%' => i += pre[i..].find('\n').unwrap_or(pre.len() - i),
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'\\' => {
                let after = i + prefix.len();
                let is = depth == 0
                    && pre[i..].starts_with(prefix)
                    && !(word && pre[after..].starts_with(|c: char| c.is_ascii_alphabetic()));
                let found = (is && !taken(&pre[..i])).then(|| {
                    if BARE.contains(&prefix) {
                        return Some((after..after, after));
                    }
                    let mut j = blank(after);
                    if pre[j..].starts_with('[') {
                        j = blank(opts_close(pre, j)? + 1);
                    }
                    let close = group_close(pre, pre[j..].starts_with('{').then_some(j)?)?;
                    Some((j + 1..close, close + 1))
                });
                match found.flatten() {
                    Some((arg, end)) => {
                        out.push(Cmd { range: i..end, arg });
                        i = end;
                    }
                    None => i += 2,
                }
            }
            _ => i += 1,
        }
    }
    out
}

/// Whether the command that comes after `before` is an argument of the one there (`\\let\\old\\title`,
/// `\\renewcommand\\title[1]{…}`, `\\ifx\\title\\undefined`), not one carried out.
fn taken(before: &str) -> bool {
    // the control word `s` ends in, and what comes before it
    fn last(s: &str) -> Option<(&str, &str)> {
        let s = looked_past(s)?.trim_end_matches(['*', '=', ' ']);
        let stem = s.trim_end_matches(|c: char| c.is_alphabetic() || c == '@');
        Some((s[stem.len()..].trim(), stem.strip_suffix('\\')?)).filter(|w| !w.0.is_empty())
    }
    const ONE: [&str; 14] = [
        "let",
        "futurelet",
        "def",
        "edef",
        "gdef",
        "xdef",
        "expandafter",
        "noexpand",
        "string",
        "meaning",
        "show",
        "ifx",
        "ifdefined",
        "AtBeginDocument",
    ];
    const TWO: [&str; 3] = ["let", "futurelet", "ifx"];
    let Some((word, rest)) = last(before) else {
        return false;
    };
    ONE.contains(&word)
        || defines(word).is_some()
        || last(rest).is_some_and(|(w, _)| TWO.contains(&w))
}

/// The `{…}` of the preamble's last command that begins with `prefix` (the one that counts).
fn line_arg(src: &str, prefix: &str) -> Option<String> {
    let pre = &src[..preamble_end(src)?];
    let c = find_cmds(pre, prefix).pop()?;
    Some(pre[c.arg].trim().to_string())
}

/// The preamble rewritten by `edit`, with `packages` loaded before what it adds, as one change;
/// None when `edit` leaves it as it is.
pub(super) fn rewrite(
    src: &str,
    packages: Vec<&'static str>,
    edit: impl FnOnce(&mut String),
) -> Option<Change> {
    let end = preamble_end(src)?;
    let mut pre = src[..end].to_string();
    for p in &packages {
        if let Some((at, text)) = add_package(&format!("{pre}\\begin{{document}}"), p) {
            pre.insert_str(at, &text);
        }
    }
    let before = pre.clone();
    edit(&mut pre);
    if pre == before {
        return None;
    }
    let mut c = change(0..end, pre)?;
    c.packages = packages;
    Some(c)
}

/// `range` of `pre` taken out, with its line when nothing else is on it.
fn cut(pre: &mut String, range: Range<usize>) {
    let line = pre[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let end = pre[range.end..]
        .find('\n')
        .map_or(pre.len(), |i| range.end + i + 1);
    let alone = pre[line..range.start].trim().is_empty() && pre[range.end..end].trim().is_empty();
    pre.replace_range(if alone { line..end } else { range }, "");
}

/// `pre` without the commands that begin with `prefix` whose argument `which` takes.
fn drop_cmds(pre: &mut String, prefix: &str, which: impl Fn(&str) -> bool) {
    for c in find_cmds(pre, prefix).into_iter().rev() {
        if which(pre[c.arg].trim()) {
            cut(pre, c.range);
        }
    }
}

/// The command that begins with `prefix` given the argument `v` where it last stands, else added
/// at the end of the preamble; `v` empty takes that one out.
fn put(pre: &mut String, prefix: &str, v: &str) {
    match find_cmds(pre, prefix).pop() {
        // (the others, `authblk`'s or a conditional's, are not the one the field shows)
        Some(c) if v.is_empty() => cut(pre, c.range),
        Some(c) => pre.replace_range(c.arg, v),
        None if v.is_empty() => {}
        None => append(pre, &format!("{prefix}{{{v}}}")),
    }
}

pub(super) fn append(pre: &mut String, line: &str) {
    if !pre.is_empty() && !pre.ends_with('\n') {
        pre.push('\n');
    }
    pre.push_str(line);
    pre.push('\n');
}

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
        for c in BARE.into_iter().chain(["\\setstretch"]) {
            drop_cmds(pre, c, |_| true);
        }
        if !cmd.is_empty() {
            append(pre, cmd);
        }
    })
}

/// Where the title page's commands end: with the preamble, or as many journals have them, after it
/// and before the text.
fn front_end(src: &str) -> Option<usize> {
    let begin = preamble_end(src)?;
    let ends = [
        "\\maketitle",
        "\\end{frontmatter}",
        "\\section",
        "\\chapter",
    ];
    // one pass, which the first of them stops: a long paper's text is not searched to its end
    // for each one it does not have
    let text = &src[begin..];
    let end = text.match_indices('\\').map(|(i, _)| i).find(|&i| {
        ends.iter().any(|e| text[i..].starts_with(e)) && !super::preamble::commented(text, i)
    });
    Some(end.map_or(begin, |e| begin + e))
}

/// How many `\author` commands the title page has: a journal's may have one for each.
pub fn authors(src: &str) -> usize {
    front_end(src).map_or(0, |end| find_cmds(&src[..end], "\\author").len())
}

/// The title page's `key` (`title`, `author` or `date`) as the document has it. A `\date{}` reads
/// as "none" (no date printed); no `\date` at all as "" (LaTeX prints today's).
pub fn meta(src: &str, key: &str) -> String {
    let prefix = format!("\\{key}");
    let front = &src[..front_end(src).unwrap_or(0)];
    let last = find_cmds(front, &prefix).pop();
    match last.map(|c| front[c.arg].trim().to_string()) {
        Some(v) if v.is_empty() && key == "date" => "none".into(),
        Some(v) => v,
        None => String::new(),
    }
}

/// `\title{…}`, `\author{…}` or `\date{…}` made to say `v`, where it is or else in the preamble; "" takes it out, and
/// for the date "none" is `\date{}`.
pub fn set_meta(src: &str, key: &str, v: &str) -> Option<Change> {
    // a value must be one balanced group, or the rest of the preamble is swallowed
    let v = v.trim();
    if v.contains('\n') || super::scan::group_close(&format!("{{{v}}}"), 0) != Some(v.len() + 1) {
        return None;
    }
    let prefix = format!("\\{key}");
    // (after the preamble: the one that counts)
    let last = find_cmds(&src[..front_end(src)?], &prefix).pop();
    if let Some(c) = last.filter(|c| Some(c.range.start) >= preamble_end(src)) {
        return match (key, v) {
            ("date", "none") => change(c.arg, ""),
            (_, "") => change(c.range, ""),
            _ => change(c.arg, v),
        };
    }
    rewrite(src, vec![], |pre| match (key, v) {
        // (no date at all is an argument like any other)
        ("date", "none") => match find_cmds(pre, &prefix).pop() {
            Some(c) => pre.replace_range(c.arg, ""),
            None => append(pre, "\\date{}"),
        },
        _ => put(pre, &prefix, v),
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
        drop_cmds(pre, "\\allsectionsfont", |_| true);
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
        put(pre, "\\setlength{\\parskip}", v);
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
/// Where the page number goes, and what puts it there.
const NUMBERS: [(&str, &str); 3] = [
    ("center", "\\fancyfoot[C]"),
    ("right", "\\fancyfoot[R]"),
    ("headright", "\\fancyhead[R]"),
];
const RULE: &str = "\\renewcommand{\\headrulewidth}";

/// Whether the preamble empties fancyhdr's own header and footer.
fn cleared(pre: &str) -> bool {
    ["\\fancyhf", "\\fancyfoot"].iter().any(|p| {
        find_cmds(pre, p)
            .iter()
            .any(|c| c.arg.is_empty() && !pre[c.range.clone()].contains('['))
    })
}

/// Whether the preamble has any header or footer of fancyhdr's.
fn has_fancy(pre: &str) -> bool {
    [
        "\\fancyhf",
        "\\fancyhead",
        "\\fancyfoot",
        "\\lhead",
        "\\chead",
        "\\rhead",
        "\\lfoot",
        "\\cfoot",
        "\\rfoot",
    ]
    .iter()
    .any(|p| !find_cmds(pre, p).is_empty())
}

pub fn head_foot(src: &str) -> HeadFoot {
    let arg = |p: &str| line_arg(src, p);
    let header = arg("\\fancyhead[C]").unwrap_or_default();
    let footer = arg("\\fancyfoot[L]").unwrap_or_default();
    let pre = &src[..preamble_end(src).unwrap_or(0)];
    let number = match arg("\\pagestyle").as_deref() {
        Some("empty") => "none",
        Some("fancy") => ["right", "headright", "center"]
            .into_iter()
            .find(|n| {
                NUMBERS
                    .iter()
                    .any(|(k, p)| k == n && arg(p).as_deref() == Some(PAGE))
            })
            .unwrap_or_else(|| {
                // fancyhdr's own has it at the bottom centre
                if cleared(pre) || arg("\\fancyfoot[C]").is_some() {
                    "none"
                } else {
                    "center"
                }
            }),
        _ => "center",
    };
    HeadFoot {
        header,
        footer,
        number,
    }
}

/// One of the header's text, the footer's, or the page number's place made `v`. Only what the
/// panel writes is touched: a header or footer of the user's own stays.
pub fn set_head_foot(src: &str, key: &str, v: &str) -> Option<Change> {
    let was = head_foot(src);
    let mut now = head_foot(src);
    match key {
        "header" => now.header = v.to_string(),
        "footer" => now.footer = v.to_string(),
        "pagenumber" => {
            now.number = ["center", "right", "headright", "none"]
                .into_iter()
                .find(|n| *n == v)?;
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
        put(pre, "\\fancyhead[C]", &now.header);
        put(pre, "\\fancyfoot[L]", &now.footer);
        if was.number != now.number {
            for (_, p) in NUMBERS {
                drop_cmds(pre, p, |a| {
                    a == PAGE || (a.is_empty() && p == "\\fancyfoot[C]")
                });
            }
        }
        // is there anything left but the panel's own setting up?
        let mut rest = pre.clone();
        for (p, arg) in NUMBERS
            .map(|(_, p)| (p, PAGE))
            .into_iter()
            .chain([("\\fancyhf", "")])
        {
            drop_cmds(&mut rest, p, |a| a == arg);
        }
        let style = |pre: &str| {
            let c = find_cmds(pre, "\\pagestyle").pop()?;
            Some((pre[c.arg].trim().to_string(), c.range))
        };
        // (the panel empties fancyhdr's own when it turns it on: a \pagestyle{fancy} without that
        // is the user's)
        let ours = cleared(pre) || style(pre).is_none_or(|s| s.0 != "fancy");
        if plain && ["center", "none"].contains(&now.number) && !has_fancy(&rest) && ours {
            if cleared(pre) {
                drop_cmds(&mut rest, RULE, |a| a == "0pt");
            }
            *pre = rest;
            // the style the panel set goes, and the user's own under it is the page's again
            while let Some((s, at)) = style(pre)
                && (s == "fancy" || s == "empty" && now.number == "center")
            {
                cut(pre, at);
            }
            if now.number == "none" && style(pre).is_none_or(|s| s.0 != "empty") {
                append(pre, "\\pagestyle{empty}");
            }
            return;
        }
        if style(pre).is_none_or(|s| s.0 != "fancy") {
            // (the header's text just put is taken out again: it goes after what empties them)
            append(pre, "\\pagestyle{fancy}");
            let mut own = pre.clone();
            put(&mut own, "\\fancyhead[C]", "");
            put(&mut own, "\\fancyfoot[L]", "");
            if !has_fancy(&own) {
                *pre = own;
                append(pre, "\\fancyhf{}");
                put(pre, "\\fancyhead[C]", &now.header);
                put(pre, "\\fancyfoot[L]", &now.footer);
                if find_cmds(pre, RULE).is_empty() {
                    append(pre, &format!("{RULE}{{0pt}}"));
                }
            }
        }
        let there = |pre: &str| head_foot(&format!("{pre}\\begin{{document}}")).number;
        if there(pre) != now.number {
            match NUMBERS.iter().find(|(k, _)| *k == now.number) {
                Some((_, p)) => {
                    if now.number != "center" && !cleared(pre) {
                        append(pre, "\\fancyfoot[C]{}");
                    }
                    append(pre, &format!("{p}{{{PAGE}}}"));
                }
                None => append(pre, "\\fancyfoot[C]{}"),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_page_ends_at_the_first_command_that_is_not_commented_out() {
        let src =
            "\\begin{document}\n% \\maketitle\n\\author{A}\n\\maketitle\n\\author{B}\n\\section{S}";
        assert_eq!(authors(src), 1);
        assert_eq!(meta(src, "author"), "A");
    }

    const DOC: &str = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\nText.\n\\end{document}\n";

    fn apply(src: &str, c: Change) -> String {
        let mut s = src.to_string();
        s.replace_range(c.range, &c.text);
        s
    }

    fn loading(package: &str) -> String {
        DOC.replace(
            "{amsmath}\n",
            &format!("{{amsmath}}\n\\usepackage{{{package}}}\n"),
        )
    }

    /// `set` applied to a document with the preamble `pre`: the preamble after it.
    fn preamble_after(pre: &str, set: impl Fn(&str) -> Option<Change>) -> String {
        let src = format!("{pre}\\begin{{document}}\nx\n\\end{{document}}\n");
        let s = apply(&src, set(&src).unwrap());
        s[..s.find("\\begin{document}").unwrap()].to_string()
    }

    #[test]
    fn the_package_is_loaded_before_what_needs_it() {
        for (package, cmd, set) in [
            (
                "setspace",
                "\\doublespacing",
                set_spacing as fn(&str, &str) -> Option<Change>,
            ),
            ("sectsty", "\\allsectionsfont", set_headings),
            ("fancyhdr", "\\pagestyle", |s, v| {
                set_head_foot(s, "header", v)
            }),
        ] {
            let v = match package {
                "setspace" => "double",
                "sectsty" => "sans",
                _ => "Hi",
            };
            // with no package at all, with one over several lines, and after the body's own
            for pre in [
                "\\documentclass{article}\n",
                "\\documentclass{article}\n\\usepackage{amsmath,\n  amssymb}\n",
                "\\documentclass{article}\n\\newcommand{\\x}{y}\n",
            ] {
                let s = preamble_after(pre, |s| set(s, v));
                let load = s.find(&format!("\\usepackage{{{package}}}")).unwrap();
                assert!(load < s.find(cmd).unwrap(), "{s}");
                assert!(!pre.contains("amssymb") || s.contains("{amsmath,\n  amssymb}\n"));
            }
        }
    }

    #[test]
    fn what_stands_beside_a_field_stays() {
        let pre = "\\documentclass{article}\n\\setlength{\\parindent}{0pt}\\setlength{\\parskip}{6pt} % gap\n\\title{T}\\author{A}\\date{D}\n";
        assert_eq!(
            preamble_after(pre, |s| set_parskip(s, "1em")),
            pre.replace("6pt", "1em")
        );
        assert_eq!(
            preamble_after(pre, |s| set_parskip(s, "")),
            pre.replace("\\setlength{\\parskip}{6pt}", "")
        );
        assert_eq!(
            preamble_after(pre, |s| set_meta(s, "title", "")),
            pre.replace("\\title{T}", "")
        );
        assert_eq!(
            preamble_after(pre, |s| set_meta(s, "author", "Bo")),
            pre.replace("{A}", "{Bo}")
        );
        assert_eq!(
            preamble_after(pre, |s| set_meta(s, "date", "none")),
            pre.replace("{D}", "{}")
        );
        let pre = "\\documentclass{article}\n\\usepackage{setspace,sectsty}\n\\doublespacing\\sloppy\n\\allsectionsfont{\\sffamily}\\raggedbottom\n";
        let s = preamble_after(pre, |s| set_spacing(s, ""));
        assert_eq!(s, pre.replace("\\doublespacing", ""));
        let s = preamble_after(pre, |s| set_headings(s, ""));
        assert_eq!(s, pre.replace("\\allsectionsfont{\\sffamily}", ""));
    }

    #[test]
    fn clearing_a_field_takes_out_the_one_it_shows() {
        let pre = "\\documentclass{article}\n\\author{Ann}\n\\author{Bo}\n";
        let s = preamble_after(pre, |s| set_meta(s, "author", ""));
        assert_eq!(s, "\\documentclass{article}\n\\author{Ann}\n");
        let pre =
            "\\documentclass{article}\n\\ifdraft\n\\title{Draft}\n\\else\n\\title{Final}\n\\fi\n";
        let s = preamble_after(pre, |s| set_meta(s, "title", ""));
        assert_eq!(s, pre.replace("\\title{Final}\n", ""));
        let s = preamble_after(pre, |s| set_meta(s, "title", "New"));
        assert_eq!(s, pre.replace("{Final}", "{New}"));
    }

    #[test]
    fn a_title_with_a_short_one_or_over_lines_is_whole() {
        let pre = "\\documentclass{article}\n\\title[Short {]} one]{Long\n title}\n";
        assert_eq!(
            preamble_after(pre, |s| set_meta(s, "title", "New")),
            pre.replace("Long\n title", "New")
        );
        assert_eq!(
            preamble_after(pre, |s| set_meta(s, "title", "")),
            "\\documentclass{article}\n"
        );
        // one that only a macro, a comment or a file written out holds is not the title
        let pre = "\\documentclass{article}\n\\newcommand{\\mk}{%\n\\title{In}}\n%\\title{Off}\n\\begin{filecontents}{a}\n\\title{File}\n\\end{filecontents}\n";
        assert_eq!(
            preamble_after(pre, |s| set_meta(s, "title", "New")),
            format!("{pre}\\title{{New}}\n")
        );
    }

    #[test]
    fn the_users_own_header_stays_when_the_footer_is_set() {
        let own = "\\documentclass{article}\n\\usepackage{fancyhdr}\n\\pagestyle{fancy}\n\\fancyhead[L]{%\n  \\leftmark}\n\\fancyheadoffset{1cm}\n\\renewcommand{\\headrulewidth}{1pt}\n";
        let s = preamble_after(own, |s| set_head_foot(s, "footer", "Foot"));
        assert_eq!(s, format!("{own}\\fancyfoot[L]{{Foot}}\n"));
        let s = preamble_after(&s, |s| set_head_foot(s, "footer", ""));
        assert_eq!(s, own);
        // fancyhdr's own number, at the bottom centre, moves
        let s = preamble_after(own, |s| set_head_foot(s, "pagenumber", "right"));
        assert_eq!(
            s,
            format!("{own}\\fancyfoot[C]{{}}\n\\fancyfoot[R]{{\\thepage}}\n")
        );
        let s = preamble_after(&s, |s| set_head_foot(s, "pagenumber", "center"));
        assert_eq!(s, own);
    }

    #[test]
    fn the_users_own_page_style_comes_back() {
        for own in [
            "\\documentclass{article}\n\\usepackage{fancyhdr}\n\\pagestyle{headings}\n",
            "\\documentclass{article}\n\\usepackage{fancyhdr}\n\\pagestyle{fancy}\n",
            "\\documentclass{article}\n\\usepackage{fancyhdr}\n\\pagestyle{fancy}\n\\fancyheadoffset{1cm}\n\\renewcommand{\\headrulewidth}{0pt}\n",
        ] {
            for key in ["header", "footer"] {
                let s = preamble_after(own, |s| set_head_foot(s, key, "Hi"));
                assert!(s.contains("{Hi}") && s.starts_with(own), "{s}");
                assert_eq!(preamble_after(&s, |s| set_head_foot(s, key, "")), own);
            }
        }
        let own = "\\documentclass{article}\n\\pagestyle{headings}\n";
        let s = preamble_after(own, |s| set_head_foot(s, "pagenumber", "none"));
        assert_eq!(s, format!("{own}\\pagestyle{{empty}}\n"));
        assert_eq!(
            preamble_after(&s, |s| set_head_foot(s, "pagenumber", "center")),
            own
        );
    }

    #[test]
    fn a_command_given_to_another_is_not_the_field() {
        for used in [
            "\\let\\oldtitle\\title\n",
            "\\renewcommand\\title[2][]{x#2}\n",
            "\\renewcommand*\\title[1]{x}\n",
            "\\def\\title{x}\n",
            "\\let\\title=\\relax\n",
            "\\ifx\\title\\undefined\\fi\n",
            "\\apptocmd\\title{x}{}{}\n",
            "\\xapptocmd\\title{x}{}{}\n",
            "\\DeclareDocumentCommand\\title{m}{x#1}\n",
            "\\newrobustcmd*\\title[1]{x}\n",
            "\\robustify\\title\n",
            "\\newcommand\n\\title[1]{x}\n",
            "\\newcommand* % its own\n  \\title[1]{x}\n",
            "\\let\n\\oldtitle\n\\title\n",
            "\\expandafter\\def\\expandafter\\title\\expandafter{x}\n",
        ] {
            let pre = format!("\\documentclass{{article}}\n{used}");
            let s = preamble_after(&pre, |s| set_meta(s, "title", "New"));
            assert_eq!(s, format!("{pre}\\title{{New}}\n"));
            assert_eq!(preamble_after(&s, |s| set_meta(s, "title", "")), pre);
        }
        let pre = "\\documentclass{article}\n\\usepackage{setspace}\n\\let\\doublespacing\\onehalfspacing\n\\sloppy\\onehalfspacing\n";
        let s = preamble_after(pre, |s| set_spacing(s, ""));
        assert_eq!(s, pre.replace("\\sloppy\\onehalfspacing", "\\sloppy"));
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
        assert_eq!(s3, loading("setspace"));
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
        assert_eq!(
            apply(&s2, set_headings(&s2, "").unwrap()),
            loading("sectsty")
        );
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
        assert_eq!(s, loading("fancyhdr"));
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
