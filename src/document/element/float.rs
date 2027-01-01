// What a figure and a table have as floats: the `\begin` line they start with, whether they go over
// one column or both, and where on the page LaTeX may put them.
use super::wrap::wrapped;
use super::{Change, Element, change};
use crate::document::command::{find_cmd, parse_opts};
use crate::document::scan::{group_close, opts_close};
use crate::document::{classes, preamble};
use std::ops::Range;

/// A figure's or table's `\begin{env}` line: its end, and its [placement]. An alignat's runs past
/// its number of columns.
pub(super) fn env_head(src: &str, el: &Element) -> Option<(String, Option<Range<usize>>, usize)> {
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
        let close = opts_close(src, after)?;
        let float = name.starts_with("figure") || name.starts_with("table");
        if float && !of_head(&src[after + 1..close]) {
            return None;
        }
        (Some(after + 1..close), close + 1)
    } else {
        (None, after)
    };
    let columns = blanks(src, end..el.range.end.max(end));
    let columns = (name.trim_end_matches('*') == "alignat" && src[columns..].starts_with('{'))
        .then(|| group_close(src, columns));
    let end = columns.flatten().map_or(end, |close| close + 1);
    (end <= el.range.end).then_some((name, opts, end))
}

/// Whether `s`, read as an argument in a float's head, can be one, and is not the float's body
/// up to a bracket there, when its own is missing.
fn of_head(s: &str) -> bool {
    let body = ["graphics", "\\begin", "\\end{", "\\caption", "\\label"];
    !s.contains(['\n', '[', '%']) && !body.iter().any(|b| s.contains(b))
}

/// Past the spaces, comments and one line end at the start of `within`.
pub(super) fn blanks(src: &str, within: Range<usize>) -> usize {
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

/// Whether the paper is set in two columns, by its class and options.
pub fn two_columns(src: &str) -> bool {
    let head = preamble::begin_document(src).map_or("", |b| &src[..b]);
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

pub(super) const SPANS: &[(&str, &str)] = &[("one", "One column"), ("both", "Both columns")];

/// A figure's or a table's environment, when it can go over one column or both.
pub(super) fn spans(src: &str, el: &Element) -> Option<&'static str> {
    match env_head(src, el)?.0.as_str() {
        "figure" | "table" => Some("one"),
        "figure*" | "table*" => Some("both"),
        _ => None,
    }
}

/// A float over one column (`one`) or both.
pub(super) fn set_span(src: &str, el: &Element, v: &str) -> Option<Change> {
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

/// Where a float goes, as LaTeX takes it and in words; those for one over both columns.
const PLACES: &[(&str, &str)] = &[
    ("htbp", "Near here"),
    ("H", "Exactly here"),
    ("t", "Top of page"),
    ("b", "Bottom of page"),
    ("p", "Own page"),
    ("", "Set by the class"),
];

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

/// Where LaTeX may put a float: its `[placement]`.
pub(super) fn set_placement(src: &str, el: &Element, v: &str) -> Option<Change> {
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
        packages: match v == "H" && !preamble::loads(src, "floatrow") {
            true => vec!["float"],
            false => vec![],
        },
        ..c
    })
}

#[cfg(test)]
mod tests {
    use super::super::{
        Kind, element_at, fields, hint, set,
        tests::{FIG, apply},
    };
    use super::*;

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
}
