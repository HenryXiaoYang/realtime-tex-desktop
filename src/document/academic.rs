// Source-aware project edits. All offsets are UTF-8 byte positions in the
// file displayed in the preview. Never expand commands or follow macro aliases.
use super::{find, insert, preamble, scan, search};
use std::ops::Range;

#[derive(Clone, Debug)]
pub struct Revision {
    pub path: String,
    pub before: String,
    pub after: String,
    pub count: usize,
}

pub enum Operation {
    Rename(String, String),
    Replace(String, String),
}

/// Whether `\label` takes `k` as it is, and a comma does not split it in `\cref`.
pub fn valid_key(k: &str) -> bool {
    !k.is_empty() && !k.contains(['\\', '{', '}', '#', '%', '~', '$', '&', '^', ','])
}

pub(super) fn live(src: &str, at: usize, verbatim: &[Range<usize>]) -> bool {
    !verbatim.iter().any(|r| r.contains(&at))
        && !preamble::commented(src, at)
        && src[..at]
            .bytes()
            .rev()
            .take_while(|&b| b == b'\\')
            .count()
            .is_multiple_of(2)
}

pub(super) fn skip(s: &str, i: usize) -> usize {
    s.len() - s[i..].trim_start().len()
}

pub(super) fn command(src: &str, at: usize) -> (&str, usize) {
    let word = &src[at + 1..];
    let end = word.bytes().take_while(|c| c.is_ascii_alphabetic()).count();
    (&word[..end], at + 1 + end)
}

pub fn label_keys(src: &str) -> Vec<(bool, Range<usize>)> {
    let mut out = vec![];
    let verbatim = scan::verbatim_regions(src);
    for (at, _) in src.match_indices('\\') {
        let (cmd, end) = command(src, at);
        if !matches!(
            cmd,
            "label"
                | "ref"
                | "eqref"
                | "pageref"
                | "autoref"
                | "cref"
                | "Cref"
                | "cpageref"
                | "Cpageref"
                | "nameref"
                | "namecref"
                | "nameCref"
                | "lcnamecref"
                | "labelcref"
                | "labelcpageref"
                | "autopageref"
                | "vpageref"
                | "zcref"
                | "vref"
                | "Vref"
                | "crefrange"
                | "Crefrange"
                | "subref"
                | "hyperref"
        ) || !live(src, at, &verbatim)
        {
            continue;
        }
        let mut arg = skip(src, end + usize::from(src[end..].starts_with('*')));
        if cmd != "hyperref"
            && src[arg..].starts_with('[')
            && let Some(opt_end) = scan::opts_close(src, arg)
        {
            arg = skip(src, opt_end + 1);
        }
        for _ in 0..if cmd.ends_with("range") { 2 } else { 1 } {
            let Some(close) = (if cmd == "hyperref" {
                src[arg..]
                    .starts_with('[')
                    .then(|| scan::opts_close(src, arg))
                    .flatten()
            } else if src[arg..].starts_with('{') {
                scan::group_close(src, arg)
            } else {
                None
            }) else {
                break;
            };
            let mut i = arg + 1;
            for key in src[i..close].split(',') {
                let start = i + key.len() - key.trim_start().len();
                if valid_key(key.trim()) {
                    out.push((cmd == "label", start..start + key.trim().len()))
                }
                i += key.len() + 1;
            }
            arg = skip(src, close + 1);
        }
    }
    out
}

impl Operation {
    pub fn plan(&self, files: Vec<(String, String)>) -> Result<Vec<Revision>, String> {
        let mut changes = vec![];
        let mut definitions = 0;
        for (path, before) in files {
            let mut edits = vec![];
            match self {
                Self::Rename(old, new) => {
                    if !valid_key(old) || !valid_key(new) || old == new {
                        return Err("Choose two different, valid label keys".into());
                    }
                    for (definition, r) in label_keys(&before) {
                        if definition && &before[r.clone()] == new {
                            return Err(format!("{new} already exists in {path}"));
                        }
                        if &before[r.clone()] == old {
                            definitions += usize::from(definition);
                            edits.push((r, new.clone()));
                        }
                    }
                }
                Self::Replace(query, value) => {
                    if query.trim().is_empty() {
                        return Err("Enter text to find".into());
                    }
                    for hit in search::search(&before, query, true) {
                        edits.push(find::replace(&before, hit.range, value));
                    }
                }
            }
            if edits.is_empty() {
                continue;
            }
            let mut after = before.clone();
            let mut right = before.len();
            for (range, text) in edits.iter().rev() {
                if range.end > right || before.get(range.clone()).is_none() {
                    return Err(format!(
                        "Overlapping TeX edits in {path}. Narrow the search."
                    ));
                }
                right = range.start;
                after.replace_range(range.clone(), text);
            }
            if after != before {
                if scan::balanced(&before) && !scan::balanced(&after) {
                    return Err(format!("Unbalanced markup in {path}"));
                }
                changes.push(Revision {
                    path,
                    before,
                    after,
                    count: edits.len(),
                });
            }
        }
        if matches!(self, Self::Rename(..)) && definitions != 1 {
            return Err(format!(
                "Expected one label definition. Found {definitions}."
            ));
        }
        if changes.is_empty() {
            Err("No matching text to change".into())
        } else {
            Ok(changes)
        }
    }
}

pub fn macros(src: &str) -> Vec<(String, Range<usize>)> {
    let mut out = vec![];
    let verb = scan::verbatim_regions(src);
    for (at, _) in src.match_indices('\\') {
        let (cmd, end) = command(src, at);
        if !matches!(
            cmd,
            "newcommand" | "renewcommand" | "providecommand" | "DeclareRobustCommand"
        ) || !live(src, at, &verb)
        {
            continue;
        }
        let mut i = skip(src, end + usize::from(src[end..].starts_with('*')));
        let name = if src[i..].starts_with('{') {
            let Some(close) = scan::group_close(src, i) else {
                continue;
            };
            let name = src[i + 1..close].trim();
            i = skip(src, close + 1);
            name
        } else if src[i..].starts_with('\\') {
            let start = i;
            let (_, end) = command(src, i);
            i = skip(src, end);
            &src[start..end]
        } else {
            continue;
        };
        for _ in 0..2 {
            if src[i..].starts_with('[')
                && let Some(end) = scan::opts_close(src, i)
            {
                i = skip(src, end + 1);
            }
        }
        if name.starts_with('\\')
            && src[i..].starts_with('{')
            && let Some(end) = scan::group_close(src, i)
        {
            out.push((name.to_owned(), at..end + 1))
        }
    }
    out
}

/// Keep the complete original BibTeX, including fields the citation picker
/// doesn't display. Quoted strings can contain parentheses and nested braces.
pub fn entries(src: &str) -> Vec<(insert::BibEntry, Range<usize>)> {
    let mut out = vec![];
    let mut pos = 0;
    while let Some(p) = src[pos..].find('@') {
        let i = pos + p;
        pos = i + 1;
        if preamble::commented(src, i) {
            continue;
        }
        let (_, end) = command(src, i);
        let open = skip(src, end);
        let Some(delim @ ('{' | '(')) = src[open..].chars().next() else {
            continue;
        };
        let mut depth = 0usize;
        let mut quoted = false;
        let mut escaped = false;
        for (off, c) in src[open + 1..].char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            match c {
                '\\' => escaped = true,
                '"' if depth == 0 => quoted = !quoted,
                '{' => depth += 1,
                '}' if depth > 0 => depth -= 1,
                _ if depth == 0
                    && !quoted
                    && ((delim == '{' && c == '}') || (delim == '(' && c == ')')) =>
                {
                    pos = open + off + 2;
                    if let Some(e) = insert::bib_entries(&src[i..pos]).into_iter().next() {
                        out.push((e, i..pos))
                    }
                    break;
                }
                _ => {}
            }
        }
    }
    out
}

pub fn doi_url(input: &str) -> Option<String> {
    let mut doi = input.trim();
    for prefix in [
        "https://doi.org/",
        "http://doi.org/",
        "https://dx.doi.org/",
        "doi:",
    ] {
        if let Some(rest) = doi.strip_prefix(prefix) {
            doi = rest.trim();
            break;
        }
    }
    let (prefix, suffix) = doi.strip_prefix("10.")?.split_once('/')?;
    if !(4..=9).contains(&prefix.len())
        || !prefix.bytes().all(|b| b.is_ascii_digit())
        || suffix.is_empty()
        || doi.len() > 512
        || doi.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let mut url = String::from("https://doi.org/");
    for byte in doi.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_./".contains(&byte) {
            url.push(byte as char)
        } else {
            url.push_str(&format!("%{byte:02X}"))
        }
    }
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_keys_and_ranges_preserve_other_content() {
        let src = "\\label{eq:a} % \\ref{eq:a}\n\\cref{eq:a, eq:b} \\ref*{eq:a} \\hyperref[eq:a]{here} \\crefrange{b}{eq:a}\n\\begin{verbatim}\n\\ref{eq:a}\n\\end{verbatim}";
        let rename = Operation::Rename("eq:a".into(), "new".into());
        let plan = rename.plan(vec![("file".into(), src.into())]).unwrap();
        assert_eq!(plan[0].count, 5);
        assert!(plan[0].after.contains("\\cref{new, eq:b}"));
        assert!(
            rename
                .plan(vec![("file".into(), format!("{src}\\label{{new}}"))])
                .is_err()
        );
    }
    #[test]
    fn prose_replacement_is_case_sensitive_and_escaped() {
        let p = Operation::Replace("text".into(), "5%".into())
            .plan(vec![("a".into(), "text Text $text$".into())])
            .unwrap();
        assert_eq!(p[0].after, "5\\% Text $text$");
    }
    #[test]
    fn preserves_nested_macros_and_bib_entries() {
        let s = "% \\newcommand{\\skip}{x}\n\\newcommand*{\\hello}[2][x]{a{#1}#2}";
        let m = macros(s);
        assert_eq!(m.len(), 1);
        assert_eq!(&s[m[0].1.clone()], s.lines().nth(1).unwrap());
        let bib = "@article{a,title={A {title}},author={X}}\n@book(b,title=\"A (B)\")";
        let e = entries(bib);
        assert_eq!(e.len(), 2);
        assert_eq!(e[1].0.key, "b");
    }
    #[test]
    fn doi_cannot_change_origin() {
        assert_eq!(
            doi_url("doi:10.1234/a#b").unwrap(),
            "https://doi.org/10.1234/a%23b"
        );
        assert!(doi_url("https://example.org/a").is_none());
    }
    #[test]
    fn optional_label_type_and_url_hyperref_are_handled() {
        let src = "\\label[lemma]{lem:main} \\cref{lem:main} \\hyperref{https://example.com}{cat}{name}{text}";
        let keys = label_keys(src);
        let found: Vec<_> = keys
            .iter()
            .map(|(def, r)| (*def, &src[r.clone()]))
            .collect();
        assert_eq!(found, vec![(true, "lem:main"), (false, "lem:main")]);
    }
}
