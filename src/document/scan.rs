// Reading TeX source without typesetting it: where verbatim text, formulas, pictures and
// comments are, where groups and environments open and close, and text escaped as TeX.
use super::preamble::{commented, literal_end};
use std::ops::Range;

/// The brace depth `s` ends at (escaped braces and comments aside).
pub(super) fn depth(s: &str) -> i64 {
    depths(s).last().unwrap_or(0)
}

/// The lowest brace depth `s` reaches.
pub(super) fn min_depth(s: &str) -> i64 {
    depths(s).min().unwrap_or(0)
}

/// The brace depth after each brace of `s`.
fn depths(s: &str) -> impl Iterator<Item = i64> {
    marks(s, 0).scan(0, |d, (_, c)| {
        *d += i64::from(c == b'{') - i64::from(c == b'}');
        Some(*d)
    })
}

/// The braces and brackets of `src` from `from` on that hold something together, not the escaped
/// ones nor those in a comment, and the `%` that each comment starts with.
pub(super) fn marks(src: &str, from: usize) -> impl Iterator<Item = (usize, u8)> {
    let s = src.as_bytes();
    // up to where a `%` is itself: in an address, `\verb` or verbatim text
    let mut own = None;
    let (mut looked, mut i) = (0, from);
    std::iter::from_fn(move || {
        while i < s.len() {
            let at = i;
            i += 1;
            let in_own = own.is_some_and(|end| at < end);
            match s[at] {
                b'\\' => {
                    if !in_own && at >= looked {
                        own = match literal_end(src, at) {
                            Some(None) => {
                                // (the rest of the line has been read for its end)
                                looked = line_end(src, at);
                                None
                            }
                            Some(end) => end,
                            None => verbatim_end(src, at),
                        };
                    }
                    i += 1;
                }
                b'%' if in_own || own.is_none() && in_address(src, from, at) => {}
                b'%' => {
                    i = line_end(src, at);
                    return Some((at, b'%'));
                }
                c @ (b'{' | b'}' | b'[' | b']') => return Some((at, c)),
                _ => {}
            }
        }
        None
    })
}

/// Whether `from` and the `%` at `at`, with no command between them, are in one address.
fn in_address(src: &str, from: usize, at: usize) -> bool {
    let line = src[..from].rfind('\n').map_or(0, |i| i + 1);
    let command = src[line..from].rfind('\\');
    let end = command.and_then(|i| literal_end(src, line + i)?);
    end.is_some_and(|end| at < end)
}

fn line_end(src: &str, at: usize) -> usize {
    src[at..].find('\n').map_or(src.len(), |n| at + n)
}

/// What the caret does not go into, as it is edited as source: inline math, TikZ pictures
/// (`\begin{tikzpicture}…`, `\tikz…;`), delimiters included.
pub fn atom_regions(src: &str) -> Vec<Range<usize>> {
    let mut out = math_regions(src);
    out.extend(picture_regions(src));
    out
}

/// The environments of `src` that `is` accepts the name of, each to the first `\end` of its name.
pub(super) fn env_regions(src: &str, is: impl Fn(&str) -> bool) -> Vec<Range<usize>> {
    let toks = tokens(src);
    let mut out = vec![];
    for (k, (a, _, t)) in toks.iter().enumerate() {
        if let Tok::Begin(n) = t
            && is(n)
            && let Some((_, b, _)) = toks[k..].iter().find(|(_, _, e)| *e == Tok::End(n.clone()))
        {
            out.push(*a..*b);
        }
    }
    out
}

/// TikZ and other pictures in `src`: `\begin{tikzpicture}…`, `\tikz…;`.
pub(super) fn picture_regions(src: &str) -> Vec<Range<usize>> {
    let mut out = env_regions(src, |n| PICTURES.contains(&n));
    // \tikz… up to its ; outside braces
    let mut from = 0;
    while let Some(i) = src[from..].find("\\tikz").map(|i| i + from) {
        let rest = &src[i + 5..];
        if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            from = i + 5;
            continue;
        }
        let mut depth = 0i64;
        let mut end = src.len();
        for (j, c) in rest.char_indices() {
            match c {
                '{' | '[' => depth += 1,
                '}' | ']' => depth -= 1,
                ';' if depth <= 0 => {
                    end = i + 5 + j + 1;
                    break;
                }
                _ => {}
            }
        }
        out.push(i..end);
        from = end;
    }
    out
}

const PICTURES: &[&str] = &[
    "tikzpicture",
    "pgfpicture",
    "picture",
    "circuitikz",
    "forest",
];

/// `$…$` and `\(…\)` in `src`, delimiters included.
pub fn math_regions(src: &str) -> Vec<Range<usize>> {
    let s = src.as_bytes();
    let mut out = vec![];
    let mut open: Option<(usize, &str)> = None;
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'\\' if s.get(i + 1) == Some(&b'(') && open.is_none() => {
                open = Some((i, "\\)"));
                i += 2;
            }
            b'\\' if s.get(i + 1) == Some(&b')') && open.is_some_and(|o| o.1 == "\\)") => {
                out.push(open.take().unwrap().0..i + 2);
                i += 2;
            }
            b'\\' => i += 2,
            b'%' => {
                while i < s.len() && s[i] != b'\n' {
                    i += 1;
                }
            }
            b'$' if s.get(i + 1) == Some(&b'$') => i += 2,
            b'$' => {
                match open {
                    Some((a, "$")) => {
                        out.push(a..i + 1);
                        open = None;
                    }
                    None => open = Some((i, "$")),
                    _ => {}
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    out
}

/// Environments that are display formulas.
pub(super) const DISPLAYS: &[&str] = &[
    "equation",
    "align",
    "gather",
    "multline",
    "eqnarray",
    "displaymath",
    "flalign",
    "alignat",
    "math",
];

/// Display formulas in `src` (`\[…\]`, `$$…$$`, `\begin{align}…`), delimiters included.
pub fn display_math_regions(src: &str) -> Vec<Range<usize>> {
    let mut out = env_regions(src, |n| DISPLAYS.contains(&n.trim_end_matches('*')));
    let s = src.as_bytes();
    let mut i = 0;
    while i < s.len() {
        let close = match (s[i], s.get(i + 1)) {
            (b'%', _) => {
                i += src[i..].find('\n').unwrap_or(src.len() - i);
                continue;
            }
            (b'\\', Some(b'[')) => "\\]",
            (b'$', Some(b'$')) => "$$",
            (b'\\', _) => {
                i += 2;
                continue;
            }
            _ => {
                i += 1;
                continue;
            }
        };
        let end = src[i + 2..]
            .find(close)
            .map_or(src.len(), |e| i + 2 + e + 2);
        out.push(i..end);
        i = end;
    }
    out
}

/// Text as TeX source that prints it: the special characters escaped.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\textbackslash{}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            '{' | '}' | '$' | '&' | '#' | '%' | '_' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Byte at `i` starts a command `\x` (not an escaped backslash `\\x`).
pub(super) fn is_cmd(s: &[u8], i: usize) -> bool {
    s[i] == b'\\' && s[..i].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 0
}

#[derive(Debug, PartialEq)]
pub(super) enum Tok {
    Begin(String),
    End(String),
    Item,
}

/// `\begin{x}`, `\end{x}` and `\item` in `src`, outside comments: (start, end, token).
pub(super) fn tokens(src: &str) -> Vec<(usize, usize, Tok)> {
    let s = src.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' && (i == 0 || !is_cmd(s, i - 1)) {
            while i < s.len() && s[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if !is_cmd(s, i) {
            i += 1;
            continue;
        }
        let rest = &src[i..];
        let env = |p: &str| {
            let (name, _) = rest[p.len()..].split_once('}')?;
            Some((name.to_string(), p.len() + name.len() + 1))
        };
        if rest.starts_with("\\begin{")
            && let Some((name, len)) = env("\\begin{")
        {
            out.push((i, i + len, Tok::Begin(name)));
            i += len;
        } else if rest.starts_with("\\end{")
            && let Some((name, len)) = env("\\end{")
        {
            out.push((i, i + len, Tok::End(name)));
            i += len;
        } else if rest.starts_with("\\item")
            && !rest[5..].starts_with(|c: char| c.is_ascii_alphabetic())
        {
            out.push((i, i + 5, Tok::Item));
            i += 5;
        } else {
            i += 2;
        }
    }
    out
}

/// Whether `tex` stands on its own: its groups and environments all close in it.
pub fn balanced(tex: &str) -> bool {
    if depth(tex) != 0 || min_depth(tex) < 0 {
        return false;
    }
    let mut envs: Vec<String> = vec![];
    for (_, _, t) in tokens(tex) {
        match t {
            Tok::Begin(n) => envs.push(n),
            Tok::End(n) if envs.last() == Some(&n) => {
                envs.pop();
            }
            Tok::End(_) => return false,
            Tok::Item => {}
        }
    }
    envs.is_empty()
}

/// Where the comment in `line` starts: its first `%` that is not escaped (`\\%` is a percent sign,
/// `\\\\%` a line break and a comment).
pub fn comment_start(line: &str) -> Option<usize> {
    let mut chars = line.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '%' => return Some(i),
            _ => {}
        }
    }
    None
}

/// `tex` without its comments.
pub(super) fn uncommented(tex: &str) -> String {
    let lines = tex
        .lines()
        .map(|l| &l[..comment_start(l).unwrap_or(l.len())]);
    lines.collect::<Vec<_>>().join("\n")
}

/// Where what `tex` prints ends: before the space and the comments at its end.
pub(super) fn last(tex: &str) -> usize {
    let (mut at, mut end) = (0, 0);
    for line in tex.split_inclusive('\n') {
        let shown = line[..comment_start(line).unwrap_or(line.len())].trim_end();
        if !shown.is_empty() {
            end = at + shown.len();
        }
        at += line.len();
    }
    end
}

/// The environments open at `off`, outermost first.
pub fn envs_at(src: &str, off: usize) -> Vec<String> {
    let mut open: Vec<String> = vec![];
    for (a, _, t) in tokens(src) {
        if a >= off {
            break;
        }
        match t {
            Tok::Begin(n) => open.push(n),
            Tok::End(n) => {
                if let Some(i) = open.iter().rposition(|o| *o == n) {
                    open.truncate(i);
                }
            }
            Tok::Item => {}
        }
    }
    open
}

/// Where the group opening at `open` closes; None for one in a comment that does not close there.
pub fn group_close(src: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    let close = marks(src, open).find(|(_, c)| {
        depth += i64::from(*c == b'{') - i64::from(*c == b'}');
        *c == b'}' && depth == 0
    });
    out_of_comment(src, open, close?.0)
}

/// Where the `[options]` opening at `open` close: at the first `]` outside braces, as LaTeX
/// reads it (`[comment={see [3]}]`).
pub fn opts_close(src: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in marks(src, open).skip(1) {
        match c {
            b'{' => depth += 1,
            b'}' if depth == 0 => return None,
            b'}' => depth -= 1,
            b']' if depth == 0 => return out_of_comment(src, open, i),
            _ => {}
        }
    }
    None
}

/// `close`, unless `open` is in a comment that ends before it.
fn out_of_comment(src: &str, open: usize, close: usize) -> Option<usize> {
    let out = src[open..close].contains('\n') && commented(src, open);
    (!out).then_some(close)
}

const NONE: u32 = u32::MAX;

/// Where the groups of a text close, worked out in one reading of it.
pub struct Groups {
    braces: Vec<u32>,
    brackets: Vec<u32>,
}

impl Groups {
    pub fn new(src: &str) -> Self {
        let (braces, brackets) = (vec![NONE; src.len()], vec![NONE; src.len()]);
        let mut groups = Self { braces, brackets };
        let live: Vec<_> = marks(src, 0).collect();
        groups.close(&live);
        // those in a comment are its own
        for (percent, _) in live.into_iter().filter(|m| m.1 == b'%') {
            let (mut from, end) = (percent + 1, line_end(src, percent));
            while from < end {
                let to = comment_start(&src[from..end]).map_or(end, |n| from + n);
                groups.close(&marks(&src[..to], from).collect::<Vec<_>>());
                from = to + 1;
            }
        }
        groups
    }

    fn close(&mut self, marks: &[(usize, u8)]) {
        let mut open = vec![];
        for &(i, c) in marks {
            match c {
                b'{' => open.push(i),
                b'}' => {
                    if let Some(o) = open.pop() {
                        self.braces[o] = i as u32;
                    }
                }
                _ => {}
            }
        }
        // from the end: the next `]` in each group open there
        let mut next = vec![NONE];
        for &(i, c) in marks.iter().rev() {
            let Some(top) = next.last_mut() else { break };
            match c {
                b']' => *top = i as u32,
                b'[' => self.brackets[i] = *top,
                b'}' => next.push(NONE),
                // (one that does not close holds all that follows)
                b'{' if self.braces[i] == NONE => *top = NONE,
                b'{' if next.len() > 1 => {
                    next.pop();
                }
                _ => {}
            }
        }
    }

    /// Where the `{` at `at` closes (as `group_close`).
    pub fn brace(&self, at: usize) -> Option<usize> {
        let close = *self.braces.get(at)?;
        (close != NONE).then_some(close as usize)
    }

    /// Where the `[` at `at` closes (as `opts_close`).
    pub fn bracket(&self, at: usize) -> Option<usize> {
        let close = *self.brackets.get(at)?;
        (close != NONE).then_some(close as usize)
    }
}

/// Environments whose text is taken as it is, markup and all (with and without a star).
const VERBATIM: &[&str] = &[
    "verbatim",
    "Verbatim",
    "BVerbatim",
    "LVerbatim",
    "SaveVerbatim",
    "VerbatimOut",
    "spverbatim",
    "lstlisting",
    "minted",
    "tcblisting",
    "luacode",
    "comment",
    "filecontents",
];

/// Whether environment `name` (without its star) is one of them.
pub(super) fn is_verbatim(name: &str) -> bool {
    VERBATIM.contains(&name)
}

/// Where the verbatim environment that begins at `at` ends, if one does.
fn verbatim_end(src: &str, at: usize) -> Option<usize> {
    let rest = &src[at..];
    // (a name that is none of them may be as long as it likes)
    let name = rest.strip_prefix("\\begin{")?;
    let (name, _) = name[..name.floor_char_boundary(40)].split_once('}')?;
    is_verbatim(name.strip_suffix('*').unwrap_or(name)).then_some(())?;
    let end = format!("\\end{{{name}}}");
    Some(rest.find(&end).map_or(src.len(), |e| at + e + end.len()))
}

/// Where `src` is taken as it is: verbatim environments (from `\begin` to `\end`) and
/// `\verb|…|`, outside comments.
pub fn verbatim_regions(src: &str) -> Vec<Range<usize>> {
    let s = src.as_bytes();
    let mut out = vec![];
    let mut inline = Inline::new(src);
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'%' => i += src[i..].find('\n').unwrap_or(src.len() - i),
            b'\\' => {
                let Some(end) = verbatim_end(src, i).or_else(|| inline.end(i)) else {
                    i += 2;
                    continue;
                };
                out.push(i..end);
                i = end;
            }
            _ => i += 1,
        }
    }
    out
}

/// First occurrence of `token` in `range` that is outside comments and `verbatim` regions.
/// When `token` ends with an ASCII letter, also requires a non-letter boundary so `\appendix`
/// does not match `\appendixname`.
pub fn find_live_token(
    src: &str,
    range: Range<usize>,
    token: &str,
    verbatim: &[Range<usize>],
) -> Option<usize> {
    if token.is_empty() || range.start >= range.end {
        return None;
    }
    let word_boundary = token.as_bytes().last().is_some_and(u8::is_ascii_alphabetic);
    let mut from = range.start;
    while from < range.end {
        let rel = src[from..range.end].find(token)?;
        let abs = from + rel;
        let after = abs + token.len();
        from = src.ceil_char_boundary(abs + 1);
        if word_boundary
            && src
                .as_bytes()
                .get(after)
                .is_some_and(u8::is_ascii_alphabetic)
        {
            continue;
        }
        if verbatim.iter().any(|r| r.start <= abs && abs < r.end) {
            continue;
        }
        let line_start = src[..abs].rfind('\n').map_or(0, |n| n + 1);
        let line_end = src[abs..].find('\n').map_or(src.len(), |n| abs + n);
        if comment_start(&src[line_start..line_end]).is_some_and(|c| line_start + c <= abs) {
            continue;
        }
        return Some(abs);
    }
    None
}

/// Finds the ends of a text's `\verb|…|`s and the like, each without looking through it again.
struct Inline<'a> {
    src: &'a str,
    /// Worked out when the first one needs it.
    groups: Option<Groups>,
    /// Where each character is on one line, and where that line is.
    line: Range<usize>,
    chars: std::collections::HashMap<char, Vec<usize>>,
}

impl<'a> Inline<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            groups: None,
            line: 0..0,
            chars: Default::default(),
        }
    }

    /// Where the `\verb|…|`, `\Verb|…|`, `\lstinline[…]|…|`, `\mintinline[…]{…}|…|` or `\path|…|`
    /// at `at` ends.
    fn end(&mut self, at: usize) -> Option<usize> {
        let src = self.src;
        let name = ["\\verb", "\\Verb", "\\lstinline", "\\mintinline", "\\path"]
            .into_iter()
            .find(|c| src[at..].starts_with(c))?;
        let mut at = at + name.len();
        at += usize::from(src[at..].starts_with('*'));
        let spaces =
            |at: usize| at + src[at..].len() - src[at..].trim_start_matches([' ', '\t']).len();
        at = spaces(at);
        if src[at..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            return None;
        }
        if name != "\\verb" && src[at..].starts_with('[') {
            at = spaces(self.groups().bracket(at)? + 1);
        }
        if name == "\\mintinline" {
            src[at..].starts_with('{').then_some(())?;
            at = spaces(self.groups().brace(at)? + 1);
        }
        let open = src[at..]
            .chars()
            .next()
            .filter(|d| !d.is_ascii_alphabetic() && !d.is_whitespace())?;
        // (TikZ's `\path (0,0)`, `\path[draw]` and `\path+(1,0)` are another command)
        if name == "\\path" && !"|!".contains(open) {
            return None;
        }
        if open == '{' && name != "\\verb" {
            return Some(self.groups().brace(at)? + 1);
        }
        let from = at + open.len_utf8();
        Some(self.next_on_line(open, from)? + open.len_utf8())
    }

    fn groups(&mut self) -> &Groups {
        self.groups.get_or_insert_with(|| Groups::new(self.src))
    }

    /// Where `c` next is from `from` on, on the same line.
    fn next_on_line(&mut self, c: char, from: usize) -> Option<usize> {
        if !self.line.contains(&from) {
            let start = self.src[..from].rfind('\n').map_or(0, |i| i + 1);
            let end = self.src[from..]
                .find('\n')
                .map_or(self.src.len(), |i| from + i);
            self.line = start..end + 1;
            self.chars.clear();
            for (i, c) in self.src[start..end].char_indices() {
                self.chars.entry(c).or_default().push(start + i);
            }
        }
        let at = self.chars.get(&c)?;
        at.get(at.partition_point(|i| *i < from)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::glyphmap;

    /// The groups worked out at once are those found one by one, whatever the text is.
    #[test]
    fn groups_close_where_each_one_does() {
        let pieces = [
            "\\\\", "\\{", "\\}", "\\[", "\\]", "\\", "{", "}", "[", "]", "a", "é", "%", "\n",
        ];
        let mut seed = 7u64;
        for _ in 0..20_000 {
            let mut src = String::new();
            for _ in 0..10 {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                src.push_str(pieces[(seed >> 33) as usize % pieces.len()]);
            }
            let groups = Groups::new(&src);
            let mut escaped = false;
            for (i, c) in src.char_indices() {
                match c {
                    _ if escaped => {}
                    '{' => assert_eq!(groups.brace(i), group_close(&src, i), "{src:?} {i}"),
                    '[' => assert_eq!(groups.bracket(i), opts_close(&src, i), "{src:?} {i}"),
                    _ => {}
                }
                escaped = c == '\\' && !escaped;
            }
        }
    }

    /// Each text is a group that closes at its end.
    #[test]
    fn a_percent_in_an_address_or_code_hides_no_brace() {
        for src in [
            "{a % }\n}",
            "{\\url{https://a.org/b%20c}}",
            "{\\href{https://a.org/b%20c}{x}}",
            "{\\verb|%|}",
            "{\n\\begin{lstlisting}\nif (x) { printf(\"%d\"); }\n\\end{lstlisting}}",
        ] {
            assert_eq!(group_close(src, 0), Some(src.len() - 1), "{src}");
            assert_eq!(Groups::new(src).brace(0), Some(src.len() - 1), "{src}");
        }
        let (src, opts) = ("\\url{b%20c} x", "[a, % ]\n b]");
        assert_eq!(group_close(src, 4), src.find('}'));
        assert_eq!(opts_close(opts, 0), Some(opts.len() - 1));
    }

    #[test]
    fn a_comment_starts_at_the_first_percent_that_is_not_escaped() {
        assert_eq!(comment_start("50\\% off % note"), Some(9));
        assert_eq!(comment_start("a \\\\% b"), Some(4));
        assert_eq!(comment_start("no comment"), None);
        assert_eq!(comment_start("é日 % x"), Some("é日 ".len()));
    }

    #[test]
    fn escapes_specials() {
        assert_eq!(
            escape("50% & $5 #1 a_b {x}"),
            "50\\% \\& \\$5 \\#1 a\\_b \\{x\\}"
        );
        assert_eq!(
            escape("\\~^"),
            "\\textbackslash{}\\textasciitilde{}\\textasciicircum{}"
        );
        assert!(!glyphmap::has_visible("\\label{x} % c\n"));
        assert!(glyphmap::has_visible(&escape("%")));
    }

    #[test]
    fn finds_inline_math() {
        let s = "a $x^2$ b \\(y\\) c \\$ d $$z$$";
        let m: Vec<&str> = math_regions(s).into_iter().map(|r| &s[r]).collect();
        assert_eq!(m, vec!["$x^2$", "\\(y\\)"]);
    }

    #[test]
    fn tikz_is_an_atom() {
        let s = "a \\tikz\\node[x]{Start}; b \\begin{tikzpicture}\\draw (0,0)--(1,1);\\end{tikzpicture} c";
        let r: Vec<&str> = atom_regions(s).into_iter().map(|r| &s[r]).collect();
        assert_eq!(
            r,
            vec![
                "\\begin{tikzpicture}\\draw (0,0)--(1,1);\\end{tikzpicture}",
                "\\tikz\\node[x]{Start};"
            ]
        );
    }
}
