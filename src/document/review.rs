// Marked changes, as the `changes` package has them: `\added{text}`, `\deleted{text}` and
// `\replaced{new}{old}` (each with an optional `[id=…]`). Accepting every change keeps what was
// added and drops what was deleted; rejecting does the reverse. Comments and highlights are left.
use super::caret::group_close;

const MARKS: [&str; 3] = ["added", "deleted", "replaced"];

/// The source with every marked change accepted (`accept`) or rejected, or None when it has none
/// or a mark is cut short (an unclosed brace).
pub fn resolve(src: &str, accept: bool) -> Option<String> {
    let start = src.find("\\begin{document}")?;
    let (head, body) = src.split_at(start);
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    let mut any = false;
    while i < body.len() {
        let rest = &body[i..];
        let Some(mark) = rest
            .starts_with('\\')
            .then(|| MARKS.iter().find(|m| is_command(rest, m)))
            .flatten()
            .filter(|_| !commented(&body[..i]))
        else {
            let c = rest.chars().next()?;
            out.push(c);
            i += c.len_utf8();
            continue;
        };
        let (kept, end) = take(body, i, mark, accept)?;
        any = true;
        // dropping a word between two spaces leaves one
        if kept.is_empty() && out.ends_with(' ') && body[end..].starts_with(' ') {
            i = end + 1;
        } else {
            i = end;
        }
        out.push_str(&kept);
    }
    any.then(|| format!("{head}{out}"))
}

/// Whether `s` begins with `\name` and the name ends there.
fn is_command(s: &str, name: &str) -> bool {
    s[1..].starts_with(name) && !s[1 + name.len()..].starts_with(|c: char| c.is_ascii_alphabetic())
}

/// Whether the line `before` ends in has a `%` that starts a comment.
fn commented(before: &str) -> bool {
    let line = before.rsplit('\n').next().unwrap_or("");
    let b = line.as_bytes();
    b.iter()
        .enumerate()
        .any(|(i, c)| *c == b'%' && (i == 0 || b[i - 1] != b'\\'))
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

/// How many marked changes the document has.
pub fn count(src: &str) -> usize {
    let Some(start) = src.find("\\begin{document}") else {
        return 0;
    };
    let body = &src[start..];
    body.match_indices('\\')
        .filter(|(i, _)| {
            MARKS.iter().any(|m| is_command(&body[*i..], m)) && !commented(&body[..*i])
        })
        .count()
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
