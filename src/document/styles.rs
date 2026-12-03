// Named text styles: a one-argument macro in the preamble, `\newcommand{\keyterm}[1]{\textbf{\textit{#1}}}`,
// that the Insert tab's Styles menu lists, applies to the selected text (`\keyterm{text}`), and
// writes from a few looks chosen in a dialog. Changing a style's definition in the preamble
// changes every use of it.
use super::element::Change;
use super::pagelayout::{append, rewrite};

/// A look a style can have, with the command that gives it and the package that command needs.
pub const LOOKS: &[(&str, &str, &str)] = &[
    ("bold", "\\textbf", ""),
    ("italic", "\\textit", ""),
    ("small capitals", "\\textsc", ""),
    ("underlined", "\\underline", ""),
    ("sans-serif", "\\textsf", ""),
    ("typewriter", "\\texttt", ""),
];

/// The styles the preamble defines: each one's name (without the backslash) and what it does to
/// its argument (the macro's body).
pub fn styles(src: &str) -> Vec<(String, String)> {
    let Some(end) = super::preamble::begin_document(src) else {
        return vec![];
    };
    src[..end]
        .lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let rest = ["\\newcommand", "\\renewcommand", "\\providecommand"]
                .iter()
                .find_map(|c| l.strip_prefix(c))?;
            let rest = rest.strip_prefix('*').unwrap_or(rest);
            let (name, rest) = macro_name(rest)?;
            let rest = rest.strip_prefix("[1]")?;
            let body = rest.trim().strip_prefix('{')?;
            let body = body.rfind('}').map_or(body, |i| &body[..i]);
            // a style acts on its argument, and only that
            body.contains("#1")
                .then(|| (name.to_string(), body.to_string()))
        })
        .collect()
}

/// `{\name}` or `\name` at the start of `s`: the name, and what follows it.
fn macro_name(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    let (inner, rest) = match s.strip_prefix('{') {
        Some(r) => {
            let (n, rest) = r.split_once('}')?;
            (n, rest)
        }
        None => {
            let n = s.strip_prefix('\\')?;
            let len = n
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(n.len());
            (&s[..len + 1], &n[len..])
        }
    };
    let name = inner.strip_prefix('\\')?;
    (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphabetic())).then_some((name, rest))
}

/// Whether the preamble names `\name` (a macro with any number of arguments, a length, …) or
/// `{name}`: what makes an environment or a box is given its name so (`\newtcolorbox[…]{name}`),
/// and its beginning is that command.
fn in_preamble(src: &str, name: &str) -> bool {
    let pre = &src[..super::preamble::begin_document(src).unwrap_or(0)];
    let live = |pat: &str, ends: &dyn Fn(&str) -> bool| {
        pre.match_indices(pat)
            .any(|(i, _)| ends(&pre[i + pat.len()..]) && !super::preamble::commented(pre, i))
    };
    live(&format!("\\{name}"), &|rest| {
        !rest.starts_with(|c: char| c.is_ascii_alphabetic())
    }) || live(&format!("{{{name}}}"), &|_| true)
}

/// Why `name` cannot be a new style's name, for the dialog to say; None when it can.
pub fn name_problem(src: &str, name: &str, taken: impl Fn(&str) -> bool) -> Option<&'static str> {
    if name.len() < 3 || !name.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some("Three or more letters, nothing else");
    }
    if taken(name) || in_preamble(src, name) {
        return Some("That name is already a LaTeX command or a style");
    }
    None
}

/// A style `name` in the preamble with `looks` (names from LOOKS), the first outermost: the
/// change, or None when it has no look or the name is no good.
pub fn define(src: &str, name: &str, looks: &[&str]) -> Option<Change> {
    let cmds: Vec<&str> = looks
        .iter()
        .filter_map(|l| LOOKS.iter().find(|(n, _, _)| n == l).map(|(_, c, _)| *c))
        .collect();
    if cmds.is_empty() || !name.chars().all(|c| c.is_ascii_alphabetic()) || name.is_empty() {
        return None;
    }
    let mut body = "#1".to_string();
    for c in cmds.iter().rev() {
        body = format!("{c}{{{body}}}");
    }
    rewrite(src, vec![], |pre| {
        append(pre, &format!("\\newcommand{{\\{name}}}[1]{{{body}}}"));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\\documentclass{article}\n\\newcommand{\\todoitem}[2]{x}\n\\begin{document}\nText.\n\\end{document}\n";

    fn apply(src: &str, c: Change) -> String {
        let mut s = src.to_string();
        s.replace_range(c.range, &c.text);
        s
    }

    #[test]
    fn a_style_is_written_and_listed() {
        assert!(styles(DOC).is_empty(), "two arguments is not a style");
        let s = apply(DOC, define(DOC, "keyterm", &["bold", "italic"]).unwrap());
        assert!(
            s.contains("\\newcommand{\\keyterm}[1]{\\textbf{\\textit{#1}}}\n\\begin{document}"),
            "{s}"
        );
        assert_eq!(
            styles(&s),
            vec![("keyterm".to_string(), "\\textbf{\\textit{#1}}".to_string())]
        );
    }

    #[test]
    fn a_style_needs_a_name_and_a_look() {
        assert!(define(DOC, "keyterm", &[]).is_none());
        assert!(define(DOC, "key term", &["bold"]).is_none());
        assert!(define(DOC, "", &["bold"]).is_none());
        assert!(define(DOC, "k", &["nonsense"]).is_none());
    }

    #[test]
    fn names_are_checked() {
        let taken = |n: &str| n == "textbf";
        assert!(name_problem(DOC, "ab", taken).is_some());
        assert!(name_problem(DOC, "key2", taken).is_some());
        assert!(name_problem(DOC, "textbf", taken).is_some());
        assert!(name_problem(DOC, "keyterm", taken).is_none());
        let s = apply(DOC, define(DOC, "keyterm", &["bold"]).unwrap());
        assert!(name_problem(&s, "keyterm", taken).is_some());
        // a macro of two arguments is no style, and its name is taken all the same
        assert!(name_problem(DOC, "todoitem", taken).is_some());
        assert!(name_problem(DOC, "todo", taken).is_none());
        let own = DOC.replace(
            "\\begin",
            "\\newenvironment{boxed}{}{}\n% \\newcommand{\\oldone}{}\n\\begin",
        );
        assert!(name_problem(&own, "boxed", taken).is_some());
        for def in [
            "\\newtcolorbox[auto counter]{boxed}[2][]{}",
            "\\newenvironment*{boxed}{}{}",
            "\\declaretheorem[name=Box]{boxed}",
            "\\DefineVerbatimEnvironment{boxed}{Verbatim}{}",
        ] {
            let own = DOC.replace("\\begin", &format!("{def}\n\\begin"));
            assert!(name_problem(&own, "boxed", taken).is_some(), "{def}");
        }
        assert!(name_problem(&own, "oldone", taken).is_none());
    }

    #[test]
    fn other_forms_of_the_definition_are_read() {
        let src = "\\documentclass{article}\n\\newcommand\\em[1]{\\emph{#1}}\n\\renewcommand*{\\foo}[1]{\\textsc{#1}}\n\\begin{document}\n\\end{document}\n";
        let names: Vec<String> = styles(src).into_iter().map(|s| s.0).collect();
        assert_eq!(names, ["em", "foo"]);
    }
}
