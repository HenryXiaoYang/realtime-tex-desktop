// Marked changes, as the `changes` package has them: `\added{text}`, `\deleted{text}` and
// `\replaced{new}{old}` (each with an optional `[id=…]`). Accepting every change keeps what was
// added and drops what was deleted; rejecting does the reverse. Comments and highlights are left.
use super::caret::group_close;

const MARKS: [&str; 3] = ["added", "deleted", "replaced"];

/// The source with every marked change accepted (`accept`) or rejected, or None when it has
/// none. A mark that is cut short (an unclosed brace) is left as it is.
pub fn resolve(src: &str, accept: bool) -> Option<String> {
    let start = super::preamble::begin_document(src)?;
    let (head, body) = src.split_at(start);
    let mut any = false;
    let out = walk(body, accept, &mut any);
    any.then(|| format!("{head}{out}"))
}

/// `body` with its marks settled (those inside a kept text too), noting in `any` when it did.
fn walk(body: &str, accept: bool, any: &mut bool) -> String {
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        let rest = &body[i..];
        // `\\` is a line break: the second backslash starts nothing
        if rest.starts_with("\\\\") {
            out.push_str("\\\\");
            i += 2;
            continue;
        }
        let taken = mark_at(body, i).and_then(|m| take(body, i, m, accept));
        let Some((kept, end)) = taken else {
            let Some(c) = rest.chars().next() else { break };
            out.push(c);
            i += c.len_utf8();
            continue;
        };
        *any = true;
        let kept = walk(&kept, accept, any);
        // dropping a word between two spaces leaves one
        if kept.is_empty() && out.ends_with(' ') && body[end..].starts_with(' ') {
            i = end + 1;
        } else {
            i = end;
        }
        out.push_str(&kept);
    }
    out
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
    s[1..].starts_with(name) && !s[1 + name.len()..].starts_with(|c: char| c.is_ascii_alphabetic())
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
        j += body[j..].find(']')? + 1;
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
    let Some(start) = super::preamble::begin_document(src) else {
        return 0;
    };
    let mut any = 0;
    count_in(&src[start..], &mut any);
    any
}

fn count_in(body: &str, n: &mut usize) {
    let mut i = 0;
    while i < body.len() {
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
