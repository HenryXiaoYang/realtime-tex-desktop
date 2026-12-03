// Marked changes, as the `changes` package has them: `\added{text}`, `\deleted{text}` and
// `\replaced{new}{old}` (each with an optional `[id=…]`). Accepting every change keeps what was
// added and drops what was deleted; rejecting does the reverse. Comments and highlights are left.
use super::caret::{apart, group_close, opts_close, verbatim_regions};

const MARKS: [&str; 3] = ["added", "deleted", "replaced"];

/// The source with every marked change accepted (`accept`) or rejected, or None when it has
/// none. A mark that is cut short (an unclosed brace) is left as it is.
pub fn resolve(src: &str, accept: bool) -> Option<String> {
    let start = body_start(src);
    let (head, body) = src.split_at(start);
    let mut any = false;
    let out = walk(body, accept, &mut any);
    any.then(|| format!("{head}{out}"))
}

/// `body` with its marks settled (those inside a kept text too), noting in `any` when it did.
fn walk(body: &str, accept: bool, any: &mut bool) -> String {
    let verbatim = verbatim_regions(body);
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    // a mark was just settled: what follows it is now against what is before it
    let mut joined = false;
    while i < body.len() {
        let rest = &body[i..];
        let taken = match verbatim.iter().find(|v| v.start == i) {
            // `\\` is a line break: the second backslash starts nothing
            _ if rest.starts_with("\\\\") => Err(2),
            Some(v) => Err(v.len()),
            // (a macro's own text is not the document's)
            None => match definition(body, i) {
                Some(end) => Err(end - i),
                None => mark_at(body, i)
                    .and_then(|m| take(body, i, m, accept))
                    .ok_or_else(|| rest.chars().next().map_or(1, char::len_utf8)),
            },
        };
        let (kept, end) = match taken {
            Ok(t) => t,
            Err(len) => {
                let same = &rest[..len];
                if joined {
                    let glue = apart(&out, same);
                    out.push_str(glue);
                    joined = same.trim().is_empty();
                }
                out.push_str(same);
                i += len;
                continue;
            }
        };
        *any = true;
        let kept = walk(&kept, accept, any);
        i = end;
        if kept.is_empty() {
            let line = out.rfind('\n').map(|n| n + 1);
            let after = body[end..].find('\n').map(|n| end + n);
            // all its line had: the line goes too, as a blank one would end the paragraph
            if let (Some(line), Some(after)) = (line, after)
                && out[line..].trim().is_empty()
                && body[end..after].trim().is_empty()
            {
                out.truncate(line);
                i = after + 1;
            } else if out.ends_with(' ') && body[end..].starts_with(' ') {
                // dropping a word between two spaces leaves one
                i = end + 1;
            }
        }
        out.push_str(apart(&out, &kept));
        out.push_str(&kept);
        joined = true;
    }
    out
}

/// Where the definition of a macro or an environment that starts at `i` of `body` ends.
fn definition(body: &str, i: usize) -> Option<usize> {
    // each with how many arguments it has (a name may be one without braces)
    const DEFINE: [(&str, usize); 10] = [
        ("newcommand", 2),
        ("renewcommand", 2),
        ("providecommand", 2),
        ("DeclareRobustCommand", 2),
        ("newenvironment", 3),
        ("renewenvironment", 3),
        ("NewDocumentCommand", 3),
        ("RenewDocumentCommand", 3),
        ("ProvideDocumentCommand", 3),
        ("NewDocumentEnvironment", 4),
    ];
    let rest = &body[i..];
    if !rest.starts_with('\\') || commented(&body[..i]) {
        return None;
    }
    // `\def\name#1{…}`
    if ["def", "edef", "gdef", "xdef"]
        .iter()
        .any(|d| is_command(rest, d))
    {
        return group_close(body, i + rest.find('{')?).map(|c| c + 1);
    }
    let (name, args) = DEFINE.iter().find(|(d, _)| is_command(rest, d))?;
    let mut at = i + 1 + name.len();
    at += usize::from(body[at..].starts_with('*'));
    for _ in 0..*args {
        loop {
            at += body[at..].len() - body[at..].trim_start().len();
            if !body[at..].starts_with('[') {
                break;
            }
            at = opts_close(body, at)? + 1;
        }
        at = match body[at..].strip_prefix('\\') {
            Some(n) => at + 1 + n.len() - n.trim_start_matches(char::is_alphabetic).len(),
            None => group_close(body, body[at..].starts_with('{').then_some(at)?)? + 1,
        };
    }
    Some(at)
}

/// The mark whose command starts at `i` of `body` (not in a comment).
fn mark_at(body: &str, i: usize) -> Option<&'static str> {
    let rest = &body[i..];
    if !rest.starts_with('\\') {
        return None;
    }
    MARKS
        .iter()
        .find(|m| is_command(rest, m))
        .filter(|_| !commented(&body[..i]))
        .copied()
}

/// Whether `s` begins with `\name` and the name ends there.
fn is_command(s: &str, name: &str) -> bool {
    s[1..].starts_with(name) && !s[1 + name.len()..].starts_with(char::is_alphabetic)
}

/// Whether the line `before` ends in has a `%` that starts a comment (one not escaped by an
/// odd number of backslashes).
fn commented(before: &str) -> bool {
    let line = before.rsplit('\n').next().unwrap_or("");
    let b = line.as_bytes();
    b.iter().enumerate().any(|(i, c)| {
        *c == b'%' && b[..i].iter().rev().take_while(|x| **x == b'\\').count() % 2 == 0
    })
}

/// What the mark at `at` leaves, and where it ends.
fn take(body: &str, at: usize, mark: &str, accept: bool) -> Option<(String, usize)> {
    let mut j = at + 1 + mark.len();
    if body[j..].starts_with('[') {
        j = opts_close(body, j)? + 1;
    }
    let args = if mark == "replaced" { 2 } else { 1 };
    let mut groups = vec![];
    for _ in 0..args {
        let open = j + body[j..].len() - body[j..].trim_start().len();
        if !body[open..].starts_with('{') {
            return None;
        }
        let close = group_close(body, open)?;
        groups.push(body[open + 1..close].to_string());
        j = close + 1;
    }
    let kept = match (mark, accept) {
        ("added", true) | ("deleted", false) => groups.remove(0),
        ("added", false) | ("deleted", true) => String::new(),
        ("replaced", true) => groups.remove(0),
        _ => groups.remove(1),
    };
    Some((kept, j))
}

/// How many marked changes the document has (a cut-short mark is not one).
pub fn count(src: &str) -> usize {
    let mut n = 0;
    count_in(&src[body_start(src)..], &mut n);
    n
}

/// Where the text of `src` begins: after the preamble, if it has one (a chapter has none).
fn body_start(src: &str) -> usize {
    super::preamble::begin_document(src).unwrap_or(0)
}

/// How many marked changes the title, author and date in the preamble have.
pub fn count_in_title(src: &str) -> usize {
    let mut n = 0;
    for key in ["title", "author", "date"] {
        count_in(&super::pagelayout::meta(src, key), &mut n);
    }
    n
}

fn count_in(body: &str, n: &mut usize) {
    let verbatim = verbatim_regions(body);
    let mut i = 0;
    while i < body.len() {
        if let Some(v) = verbatim.iter().find(|v| v.start == i) {
            i = v.end;
            continue;
        }
        if let Some(end) = definition(body, i) {
            i = end;
            continue;
        }
        if body[i..].starts_with("\\\\") {
            i += 2;
            continue;
        }
        if let Some((kept, end)) = mark_at(body, i).and_then(|m| take(body, i, m, true)) {
            *n += 1;
            // every text in the mark: both ways of settling it
            count_in(&kept, n);
            if let Some((other, _)) = mark_at(body, i).and_then(|m| take(body, i, m, false)) {
                count_in(&other, n);
            }
            i = end;
        } else {
            i += body[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\\documentclass{article}\n\\usepackage{changes}\n\\begin{document}\nA \\added{new} word, \\deleted{old} text and \\replaced[id=1]{fresh}{stale} ones.\n\\end{document}\n";

    #[test]
    fn accepting_keeps_what_was_added() {
        let s = resolve(DOC, true).unwrap();
        assert!(s.contains("A new word, text and fresh ones."), "{s}");
        assert!(!s.contains("\\added") && !s.contains("old"), "{s}");
    }

    #[test]
    fn rejecting_keeps_what_was_deleted() {
        let s = resolve(DOC, false).unwrap();
        assert!(s.contains("A word, old text and stale ones."), "{s}");
    }

    /// `body` settled in a document, without the document.
    fn settled(body: &str, accept: bool) -> String {
        let s = resolve(
            &format!("\\begin{{document}}\n{body}\n\\end{{document}}"),
            accept,
        );
        let s = s.unwrap_or_else(|| panic!("no marks in {body}"));
        s["\\begin{document}\n".len()..s.len() - "\n\\end{document}".len()].to_string()
    }

    #[test]
    fn a_macros_own_text_is_left() {
        for def in [
            "\\newcommand{\\new}[1]{\\added{#1}}",
            "\\newcommand\\new[1][x]{\\added{#1}}",
            "\\renewcommand*{\\new}{\\added{y}}",
            "\\def\\new#1{\\deleted{#1}}",
            "\\NewDocumentCommand{\\new}{m}{\\added{#1}}",
            "\\newenvironment{e}[1]{\\added{#1}}{\\deleted{z}}",
        ] {
            let src = format!("{def}\nOne \\added{{two}}.");
            assert_eq!(resolve(&src, true).unwrap(), format!("{def}\nOne two."));
            assert_eq!(count(&src), 1, "{def}");
            assert_eq!(resolve(def, false), None);
        }
    }

    #[test]
    fn a_chapter_is_all_text_and_a_title_is_counted_apart() {
        assert_eq!(resolve("One \\added{two}.", true).unwrap(), "One two.");
        assert_eq!(count("One \\added{two}."), 1);
        let src = "\\documentclass{article}\n\\title{A \\added{b}}\n\\newcommand{\\x}{\\added{y}}\n\\begin{document}\n\\deleted{c}\n\\end{document}";
        assert_eq!((count(src), count_in_title(src)), (1, 1));
        assert!(
            resolve(src, true)
                .unwrap()
                .contains("\\title{A \\added{b}}")
        );
    }

    #[test]
    fn a_kept_text_is_not_read_into_the_command_before_it() {
        assert_eq!(settled("\\item\\added{New} x", true), "\\item New x");
        assert_eq!(settled("\\item\\added{[a] b}", true), "\\item{}[a] b");
        assert_eq!(settled("a\\\\\\added{[b]}", true), "a\\\\{}[b]");
        for (mark, kept) in [("é", "é"), ("中文", "中文"), ("ß", "ß")] {
            assert_eq!(
                settled(&format!("\\item\\added{{{mark}}}"), true),
                format!("\\item {kept}")
            );
        }
        // an option is looked for past a space, a line end and a comment
        for (before, kept) in [
            ("\\item ", "\\item {}"),
            ("\\item\n", "\\item\n{}"),
            ("a\\\\ ", "a\\\\ {}"),
            ("a\\\\\n  ", "a\\\\\n  {}"),
            ("a\\\\*", "a\\\\*{}"),
            ("a\\\\ % c\n", "a\\\\ % c\n{}"),
        ] {
            assert_eq!(
                settled(&format!("{before}\\added{{[1] x}} y"), true),
                format!("{kept}[1] x y")
            );
            assert_eq!(
                settled(&format!("{before}\\deleted{{z}}[1] x"), true),
                format!("{kept}[1] x")
            );
        }
        assert_eq!(settled("a\\\\\\deleted{z} [b]", true), "a\\\\ {}[b]");
        assert_eq!(settled("a\\\\\\added{ [b]}", true), "a\\\\{} [b]");
        // and the space after a command is the document's
        assert_eq!(settled("\\added{\\LaTeX} s", true), "\\LaTeX{} s");
        assert_eq!(settled("\\added{\\LaTeX}\ns", true), "\\LaTeX{}\ns");
        assert_eq!(settled("\\LaTeX\\deleted{x} y", true), "\\LaTeX{} y");
        // in an argument as anywhere
        assert_eq!(
            settled("\\section{A \\added{\\LaTeX} é}", true),
            "\\section{A \\LaTeX{} é}"
        );
        assert_eq!(
            settled("\\textbf{\\LaTeX\\added{é}}", true),
            "\\textbf{\\LaTeX é}"
        );
        assert_eq!(
            settled("\\textbf{a\\deleted{b}}\nc", true),
            "\\textbf{a}\nc"
        );
        // a blank line ends the looking, and ordinary text needs nothing
        assert_eq!(settled("a\\\\\n\n\\added{[b]}", true), "a\\\\\n\n[b]");
        assert_eq!(settled("a \\added{[b]} c", true), "a [b] c");
        // nor what follows it into what it leaves
        assert_eq!(settled("\\LaTeX\\deleted{x}y", true), "\\LaTeX y");
        assert_eq!(settled("\\added{\\LaTeX}s", true), "\\LaTeX s");
        assert_eq!(settled("a\\added{b}c", true), "abc");
    }

    #[test]
    fn an_option_is_read_whole() {
        assert_eq!(
            settled("\\added[comment={see [3] here}]{new} x", true),
            "new x"
        );
    }

    #[test]
    fn a_mark_alone_on_its_line_leaves_no_blank_line() {
        assert_eq!(settled("One\n  \\added{X}\ntwo", false), "One\ntwo");
        assert_eq!(
            settled("One\n\\added{X} \\added{Y}\ntwo", false),
            "One\ntwo"
        );
        // its own paragraph goes; a line it shares stays
        assert_eq!(settled("One\n\n\\added{X}\n\ntwo", false), "One\n\n\ntwo");
        assert_eq!(settled("One\n\\added{X}and\ntwo", false), "One\nand\ntwo");
        assert_eq!(settled("a\\deleted{\\added{y}\nz}", false), "a\nz");
    }

    #[test]
    fn marks_in_verbatim_are_left() {
        for v in [
            "\\begin{verbatim}\n\\added{x}\n\\end{verbatim}",
            "\\verb|\\added{x}|",
            "\\begin{lstlisting}[a=b]\n% \\deleted{x}\n\\end{lstlisting}",
            "\\begin{comment}\n\\added{x}\n\\end{comment}",
            "\\begin{Verbatim*}\n\\added{x}\n\\end{Verbatim*}",
            "\\begin{tcblisting}{}\n\\added{x}\n\\end{tcblisting}",
            "\\lstinline[a={]}]|\\added{x}|",
            "\\lstinline{\\added{x}}",
            "\\mintinline{tex}|\\added{x}|",
            "\\mintinline[a]{tex}{\\added{x}}",
        ] {
            let body = format!("{v}\n\\added{{y}}");
            assert_eq!(settled(&body, true), format!("{v}\ny"));
            assert_eq!(count(&format!("\\begin{{document}}{body}")), 1);
        }
    }

    #[test]
    fn a_line_break_before_a_name_is_not_a_mark() {
        let src = "\\begin{document}\nx\\\\added{y} \\added{z}\n\\end{document}";
        assert_eq!(count(src), 1);
        let s = resolve(src, true).unwrap();
        assert!(s.contains("x\\\\added{y} z"), "{s}");
    }

    #[test]
    fn a_cut_short_mark_is_left_and_the_rest_settled() {
        let src = "\\begin{document}\n\\added{a} \\deleted{oops\n";
        let s = resolve(src, true).unwrap();
        assert!(s.contains("a \\deleted{oops"), "{s}");
    }

    #[test]
    fn nested_marks_are_settled_too() {
        let src = "\\begin{document}\n\\added{a \\deleted{b}}\n";
        assert_eq!(resolve(src, true).unwrap(), "\\begin{document}\na \n");
    }

    #[test]
    fn an_escaped_backslash_before_a_percent_starts_a_comment() {
        assert!(commented("x \\\\% "));
        assert!(!commented("x \\% "));
    }

    #[test]
    fn nothing_marked_is_none() {
        let s = "\\documentclass{article}\n\\begin{document}\nPlain.\n\\end{document}\n";
        assert_eq!(resolve(s, true), None);
        assert_eq!(count(s), 0);
        assert_eq!(count(DOC), 3);
    }

    #[test]
    fn commented_marks_and_longer_names_are_left() {
        let s = "\\documentclass{article}\n\\begin{document}\n% \\added{x}\n\\addedly{y} \\added{z}\n\\end{document}\n";
        let r = resolve(s, false).unwrap();
        assert!(
            r.contains("% \\added{x}") && r.contains("\\addedly{y}"),
            "{r}"
        );
        assert_eq!(count(s), 1);
    }

    #[test]
    fn nested_braces_and_an_unclosed_mark() {
        let s = "\\documentclass{article}\n\\begin{document}\n\\added{a \\textbf{b} c}\n\\end{document}\n";
        assert!(resolve(s, true).unwrap().contains("a \\textbf{b} c"));
        let broken = "\\begin{document}\n\\added{a\n";
        assert_eq!(resolve(broken, true), None);
    }
}
