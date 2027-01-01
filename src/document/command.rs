// A LaTeX command in the source, with its [options] and its first {argument}: where they are, what
// the options say, and the edit that changes some of them.
use super::element::Change;
use super::preamble;
use super::scan::{self, group_close};
use std::ops::Range;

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
            || preamble::commented(src, i)
        {
            from = after;
            continue;
        }
        return cmd_at(src, i, after);
    }
}

/// The command at `start`, whose name ends at `after`, with its options and its argument.
pub(super) fn cmd_at(src: &str, start: usize, after: usize) -> Option<Cmd> {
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
        let close = scan::opts_close(src, k)?;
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

/// `key=value` options as parse_opts reads them.
type Opts = Vec<(String, Option<String>)>;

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

pub(super) fn render_opts(opts: &[(String, Option<String>)]) -> String {
    opts.iter()
        .map(|(k, v)| match v {
            Some(v) => format!("{k}={v}"),
            None => k.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn opt_of(src: &str, cmd: &Cmd, key: &str) -> Option<Option<String>> {
    let opts = parse_opts(&src[cmd.opts.clone()?]);
    opts.into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// Where the value of option `key` is in the options `opts` of `src`, the comments between them
/// looked past.
pub(super) fn opt_value(src: &str, opts: Range<usize>, key: &str) -> Option<Range<usize>> {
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
            let value = &value[..scan::comment_start(value).unwrap_or(value.len())];
            return Some(from..from + value.trim_end().len());
        }
        start = end + 1;
    }
    None
}

/// The `[options]` inside `opts` (the brackets' inside; None: there are none yet, and they
/// would go at `at`) rewritten by `f`, needing `packages`: the change, the brackets gone when
/// no option is left.
pub(super) fn edit_opts(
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

#[cfg(test)]
mod tests {
    use crate::document::element::{Change, element_at, set};
    use crate::document::scan::uncommented;
    use crate::document::{preamble, tikz};

    /// The options LaTeX reads in `tex` between `head` and `tail`, which must be as they were.
    fn read(tex: &str, head: &str, tail: &str) -> Option<Vec<String>> {
        let squeezed = |t: &str| -> String { uncommented(t).split_whitespace().collect() };
        let all = squeezed(tex);
        let list = all.strip_prefix(&squeezed(head))?;
        let list = list.strip_suffix(&squeezed(tail))?;
        let mut list: Vec<_> = list.split(',').map(str::to_string).collect();
        list.retain(|o| !o.is_empty());
        list.sort();
        Some(list)
    }

    fn apply(src: &str, c: Change) -> String {
        let mut out = src.to_string();
        out.replace_range(c.range, &c.text);
        out
    }

    /// Field `key` set to `v` in `src`: a document, or one block.
    fn field(src: &str, key: &str, v: &str) -> String {
        let block = (!src.starts_with("\\documentclass")).then_some(0..src.len());
        let el = element_at(src, block, src.find("two").unwrap_or(0));
        apply(src, set(src, &el, key, v).unwrap())
    }

    #[test]
    #[ignore = "bug A12: the bracket after options goes into the comment on the last one"]
    fn options_with_a_last_comment_stay_closed() {
        type Act = fn(&str) -> String;
        let class: Act = |s| field(s, "fontsize", "12pt");
        let geometry: Act = |s| field(s, "left", "4cm");
        let picture: Act = |s| field(s, "angle", "10");
        let list: Act = |s| field(s, "nosep", "true");
        let package: Act = |s| apply(s, preamble::remove_package(s, "amsmath").unwrap());
        let drawing: Act =
            |s| tikz::styled(s, &tikz::statements(s)[0], &tikz::Style::Dashed).unwrap();
        let cases = [
            (
                class,
                "\\documentclass[",
                "\n  11pt, % size\n  a4paper % last\n",
                "]{article}\n\\begin{document}\nx\n\\end{document}",
                ["12pt", "a4paper"].as_slice(),
            ),
            (
                geometry,
                "\\documentclass{article}\n\\usepackage[",
                "\n  left=2cm, % binding\n  right=3cm % last\n",
                "]{geometry}\n\\begin{document}\nx\n\\end{document}",
                &["left=4cm", "right=3cm"],
            ),
            (
                package,
                "\\documentclass{article}\n\\usepackage{",
                "\n  amsmath, % maths\n  amssymb % last\n",
                "}\n\\begin{document}\nx\n\\end{document}",
                &["amssymb"],
            ),
            (
                picture,
                "\\begin{figure}\n\\includegraphics[",
                "\n  height=2cm % last\n",
                "]{pic}\n\\end{figure}",
                &["angle=10", "height=2cm"],
            ),
            (
                list,
                "\\begin{enumerate}[",
                "\n  label=(\\alph*) % last\n",
                "]\n\\item one\n\\item two\n\\end{enumerate}",
                &["label=(\\alph*)", "nosep"],
            ),
            (
                drawing,
                "\\draw[",
                "thick, % line\n  blue % last\n",
                "] (0,0) -- (2,1);",
                &["blue", "dashed", "thick"],
            ),
        ];
        for commented in [false, true] {
            for (act, head, options, tail, want) in cases {
                let plain = uncommented(options);
                let options = if commented { options } else { &plain };
                let out = act(&format!("{head}{options}{tail}"));
                let got = read(&out, head, tail).unwrap_or_else(|| panic!("not closed: {out}"));
                assert_eq!(got, want, "{out}");
                assert_eq!(out.contains("% last"), commented, "{out}");
            }
        }
    }

    #[test]
    #[ignore = "bug A27: an option or a package after a comment is not known"]
    fn an_option_after_a_comment_is_known() {
        let end = "\n\\begin{document}\nx\n\\end{document}";
        for note in ["", " % paper"] {
            let (head, tail) = ("\\documentclass[", format!("]{{article}}{end}"));
            let src = format!("{head}a4paper,{note}\n  12pt{tail}");
            let out = field(&src, "fontsize", "11pt");
            assert_eq!(read(&out, head, &tail).unwrap(), ["11pt", "a4paper"]);
            let (head, tail) = (
                "\\documentclass{article}\n\\usepackage{",
                format!("}}{end}"),
            );
            let src = format!("{head}amsmath,{note}\n  graphicx{tail}");
            let removed = preamble::remove_package(&src, "graphicx").expect("it is loaded");
            assert_eq!(
                read(&apply(&src, removed), head, &tail).unwrap(),
                ["amsmath"]
            );
        }
    }
}
