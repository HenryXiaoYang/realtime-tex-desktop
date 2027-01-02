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

/// Where each option of `s` is: between its commas outside braces and comments.
fn pieces(s: &str) -> Vec<Range<usize>> {
    let b = s.as_bytes();
    let (mut out, mut depth, mut start, mut i) = (vec![], 0, 0, 0);
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'%' => i += s[i..].find('\n').unwrap_or(s.len() - i),
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b',' if depth == 0 => {
                out.push(start..i);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    out.push(start..s.len());
    out
}

/// The options of `s`, each with the comments on it, a line for each: those in it, and the one
/// after its comma. An option that is not there has comments too.
fn noted_opts(s: &str) -> Vec<((String, Option<String>), String)> {
    let mut out: Vec<((String, Option<String>), String)> = vec![];
    for piece in pieces(s) {
        let (mut text, mut notes, mut noted) = (String::new(), String::new(), false);
        for (n, line) in s[piece].split_inclusive('\n').enumerate() {
            let note = scan::comment_start(line);
            let own = &line[..note.unwrap_or(line.len())];
            // (a comment goes with its line end and the spaces after it)
            text += if noted { own.trim_start() } else { own };
            noted = note.is_some();
            if let Some(at) = note {
                let on = match out.last_mut() {
                    Some((_, before)) if n == 0 && own.trim().is_empty() => before,
                    _ => &mut notes,
                };
                *on += line[at..].trim_end();
                on.push('\n');
            }
        }
        let t = text.trim();
        // (not that of `-{Stealth[length=2mm]}`)
        let mut equals = t.match_indices('=').map(|(i, _)| i);
        let opt = match equals.find(|i| scan::depth(&t[..*i]) == 0) {
            Some(i) => (
                t[..i].trim().to_string(),
                Some(t[i + 1..].trim().to_string()),
            ),
            None => (t.to_string(), None),
        };
        out.push((opt, notes));
    }
    out
}

/// `key=value` options, split at top-level commas, without their comments.
pub fn parse_opts(s: &str) -> Vec<(String, Option<String>)> {
    let opts = noted_opts(s).into_iter().map(|(opt, _)| opt);
    opts.filter(|(k, v)| !k.is_empty() || v.is_some()).collect()
}

/// The options `s` rewritten by `f`, their comments where they were; "" when no option is left.
pub(super) fn rewritten(s: &str, f: impl FnOnce(&mut Opts)) -> String {
    let had = noted_opts(s);
    let mut list = parse_opts(s);
    f(&mut list);
    let Some(last) = list.len().checked_sub(1) else {
        return String::new();
    };
    // (a line after a comment starts as the options' lines did)
    let indent = s.split_once('\n').map_or("", |(_, line)| {
        &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
    });
    let put = |out: &mut String, text: &str| {
        *out += match out.chars().next_back() {
            None => "",
            Some('\n') => indent,
            Some(_) => " ",
        };
        *out += text;
    };
    let put_notes = |out: &mut String, notes: &str| {
        for note in notes.lines() {
            put(out, note);
            out.push('\n');
        }
    };
    let (mut out, mut from) = (String::new(), 0);
    for (n, (key, value)) in list.iter().enumerate() {
        let same = had[from..].iter().position(|((k, _), _)| k == key);
        // those on an option that is gone stay where it was
        for (_, notes) in &had[from..from + same.unwrap_or(0)] {
            put_notes(&mut out, notes);
        }
        put(&mut out, key);
        if let Some(value) = value {
            // (a comma or a bracket of its own would end it)
            let whole = pieces(value).len() == 1
                && scan::opts_close(&format!("[{value}]"), 0) == Some(value.len() + 1);
            out += &if whole {
                format!("={value}")
            } else {
                format!("={{{value}}}")
            };
        }
        if n < last {
            out.push(',');
        }
        if let Some(same) = same {
            put_notes(&mut out, &had[from + same].1);
            from += same + 1;
        }
    }
    for (_, notes) in &had[from..] {
        put_notes(&mut out, notes);
    }
    out
}

pub(super) fn opt_of(src: &str, cmd: &Cmd, key: &str) -> Option<Option<String>> {
    let opts = parse_opts(&src[cmd.opts.clone()?]);
    opts.into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// Where the value of option `key` is in the options `opts` of `src`, the comments between them
/// looked past.
pub(super) fn opt_value(src: &str, opts: Range<usize>, key: &str) -> Option<Range<usize>> {
    for piece in pieces(&src[opts.clone()]) {
        let (mut at, end) = (opts.start + piece.start, opts.start + piece.end);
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
    let list = rewritten(opts.clone().map_or("", |o| &src[o]), f);
    let text = if list.is_empty() {
        String::new()
    } else {
        format!("[{list}]")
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
    fn rewritten_options_keep_their_comments_and_their_ends() {
        let src = "\\documentclass[\n  % the size, for us\n  11pt, % was 10pt\n  a4paper % last\n]{article}\n\\begin{document}\nx\n\\end{document}";
        assert!(field(src, "fontsize", "12pt").starts_with(
            "\\documentclass[% the size, for us\n  % was 10pt\n  a4paper, % last\n  12pt]{article}"
        ));
        let arrow = "\\draw[-{Stealth[length=2mm]}, % tip\n  red] (0,0) -- (1,1);";
        assert_eq!(
            tikz::styled(arrow, &tikz::statements(arrow)[0], &tikz::Style::Dashed).unwrap(),
            arrow.replace("red", "red, dashed")
        );
        // (a bracket or a comma of a label's own would end it)
        let list = "\\begin{enumerate}\n\\item one\n\\item two\n\\end{enumerate}";
        for (label, want) in [
            ("(\\arabic*)", "(\\arabic*)"),
            ("[\\arabic*],", "{[\\arabic*],}"),
        ] {
            let out = field(list, "label", label);
            assert!(out.contains(&format!("[label={want}]\n")), "{out}");
        }
    }

    #[test]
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
