// Marked changes, as the `changes` package has them: `\added{text}`, `\deleted{text}` and
// `\replaced{new}{old}` (each with an optional `[id=…]`). Accepting every change keeps what was
// added and drops what was deleted; rejecting does the reverse. Comments and highlights are left.
use super::caret::{apart_from, defines, word_start};
use super::scan::{Groups, verbatim_regions};
use std::ops::Range;

/// Each mark, and how many texts it has.
const MARKS: [(&str, usize); 3] = [("added", 1), ("deleted", 1), ("replaced", 2)];

/// The source with every marked change accepted (`accept`) or rejected, or None when it has
/// none. A mark that is cut short (an unclosed brace) is left as it is.
pub fn resolve(src: &str, accept: bool) -> Option<String> {
    let start = body_start(src);
    let (head, body) = src.split_at(start);
    let out = settle(body, accept, None)?;
    Some(format!("{head}{out}"))
}

/// A text read once from its start to its end.
struct Text<'a> {
    body: &'a str,
    groups: Groups,
    /// Its braces that are in no comment, in order.
    braces: Vec<usize>,
    verbatim: std::iter::Peekable<std::vec::IntoIter<Range<usize>>>,
}

/// What a text has next.
enum Piece {
    /// Text to leave, to here.
    Same(usize),
    /// A mark: what it leaves when accepted and when rejected, and where it ends.
    Mark(Range<usize>, Range<usize>, usize),
}

impl<'a> Text<'a> {
    fn new(body: &'a str) -> Self {
        let mut braces = vec![];
        let mut comment = false;
        let mut bytes = body.bytes().enumerate();
        while let Some((i, b)) = bytes.next() {
            match b {
                b'\n' => comment = false,
                _ if comment => {}
                b'%' => comment = true,
                b'\\' => {
                    bytes.next();
                }
                b'{' | b'}' => braces.push(i),
                _ => {}
            }
        }
        Self {
            body,
            groups: Groups::new(body),
            braces,
            verbatim: verbatim_regions(body).into_iter().peekable(),
        }
    }

    /// What is at `i`, in the part of the text that ends at `limit`.
    fn piece(&mut self, i: usize, limit: usize) -> Piece {
        while self.verbatim.next_if(|v| v.start < i).is_some() {}
        let rest = &self.body[i..limit];
        if let Some(v) = self.verbatim.peek().filter(|v| v.start == i)
            && v.end <= limit
        {
            return Piece::Same(v.end);
        }
        let first = rest.chars().next().unwrap_or(' ');
        let len = match first {
            '%' => rest.find('\n'),
            '\\' => {
                let name = word(&rest[1..]);
                // a command's name, or the one character it is
                let len = match name.len() {
                    0 => rest[1..].chars().next().map(char::len_utf8),
                    n => Some(n),
                };
                // (a macro's own text is not the document's)
                if let Some(end) = self.definition(i, name).filter(|e| *e <= limit) {
                    return Piece::Same(end);
                }
                if let Some(m) = self.mark(i, name).filter(|m| m.2 <= limit) {
                    return Piece::Mark(m.0, m.1, m.2);
                }
                len.map(|l| 1 + l)
            }
            _ => rest.find(['\\', '%']),
        };
        Piece::Same(len.map_or(limit, |l| i + l))
    }

    /// Past the white space and the comments at `at`, but not past a blank line.
    fn blank(&self, at: usize) -> usize {
        let mut to = at;
        loop {
            let rest = &self.body[to..];
            let len = rest.len() - rest.trim_start().len();
            if rest[..len].matches('\n').count() > 1 {
                return at;
            }
            to += len;
            if !self.body[to..].starts_with('%') {
                return to;
            }
            match self.body[to..].find('\n') {
                // (a blank line after it is still one)
                Some(n)
                    if self.body[to + n + 1..]
                        .trim_start_matches([' ', '\t'])
                        .starts_with('\n') =>
                {
                    return at;
                }
                Some(n) => to += n + 1,
                None => return at,
            }
        }
    }

    /// Past the `[options]` at `at`, if there are any.
    fn options(&self, at: usize) -> Option<usize> {
        if !self.body[at..].starts_with('[') {
            return Some(at);
        }
        Some(self.groups.bracket(at)? + 1)
    }

    /// Where the group at `at` closes.
    fn group(&self, at: usize) -> Option<usize> {
        self.body[at..].starts_with('{').then_some(())?;
        self.groups.brace(at)
    }

    /// Where the definition of a macro or an environment by `\name` at `i` ends.
    fn definition(&self, i: usize, name: &str) -> Option<usize> {
        // (one that is only shown)
        if self.body[..i].ends_with("\\string") {
            return None;
        }
        let mut at = i + 1 + name.len();
        // `\def\name#1{…}`: what it takes, over lines and comments too, is all up to its brace
        if ["def", "edef", "gdef", "xdef"].contains(&name) {
            let to = self.blank(at);
            self.body[to..].starts_with('\\').then_some(())?;
            let open = *self.braces.get(self.braces.partition_point(|b| *b < to))?;
            return self.group(open).map(|c| c + 1);
        }
        let args = defines(name)?;
        let star = self.blank(at);
        if self.body[star..].starts_with('*') {
            at = star + 1;
        }
        let mut n = 0;
        while n < args {
            let mut to = self.blank(at);
            while self.body[to..].starts_with('[') {
                at = self.options(to)?;
                to = self.blank(at);
            }
            at = match self.group(to) {
                Some(close) => close + 1,
                None if n == 0 && self.body[to..].starts_with('\\') => {
                    to + 1 + word(&self.body[to + 1..]).len()
                }
                None => break,
            };
            n += 1;
        }
        (n > 0).then_some(at)
    }

    /// The mark `\name` at `i` is: what it leaves accepted, and rejected, and where it ends.
    fn mark(&self, i: usize, name: &str) -> Option<(Range<usize>, Range<usize>, usize)> {
        let (_, texts) = MARKS.iter().find(|m| m.0 == name)?;
        let mut at = self.options(i + 1 + name.len())?;
        let mut text = || {
            let rest = &self.body[at..];
            let open = at + rest.len() - rest.trim_start().len();
            let close = self.group(open)?;
            at = close + 1;
            Some(open + 1..close)
        };
        let first = text()?;
        let second = if *texts == 2 {
            text()?
        } else {
            first.end..first.end
        };
        let (accepted, rejected) = match name {
            "deleted" => (second, first),
            _ => (first, second),
        };
        Some((accepted, rejected, at))
    }
}

/// The command name `s` begins with.
fn word(s: &str) -> &str {
    &s[..s.len() - s.trim_start_matches(char::is_alphabetic).len()]
}

/// What has been written of a text, and its last line.
#[derive(Default)]
struct Out {
    text: String,
    /// Where the last line starts, once there has been a line end.
    line: Option<usize>,
    /// It has more than white space.
    shows: bool,
    /// Where the letters it ends in start.
    word: usize,
}

impl Out {
    fn push(&mut self, s: &str) {
        let word = word_start(s);
        if word > 0 {
            self.word = self.text.len() + word;
        }
        let last = match s.rfind('\n') {
            Some(i) => {
                self.line = Some(self.text.len() + i + 1);
                self.shows = false;
                &s[i + 1..]
            }
            None => s,
        };
        self.shows |= !last.trim().is_empty();
        self.text.push_str(s);
    }
}

/// `body` with its marks settled (those inside a kept text too), or None when it has none.
fn settle(body: &str, accept: bool, only: Option<usize>) -> Option<String> {
    let mut text = Text::new(body);
    let mut out = Out::default();
    let mut any = false;
    let mut i = 0;
    // the marks being read: where the text kept of each ends, where it ends itself, and how much
    // was written before it
    let mut inside: Vec<(usize, usize, usize)> = vec![];
    // a mark was just opened or settled: what follows it is now against what is before it
    let mut joined = false;
    loop {
        let limit = inside.last().map_or(body.len(), |m| m.0);
        if i < limit {
            match text.piece(i, limit) {
                Piece::Same(end) => {
                    let same = &body[i..end];
                    // (what keeps them apart goes after the spaces)
                    let spaces = same.len() - same.trim_start().len();
                    let (blank, same) = same.split_at(spaces);
                    for part in [blank, same] {
                        if joined && !part.is_empty() {
                            let glue = apart_from(&out.text, out.word, part);
                            out.push(glue);
                        }
                        out.push(part);
                    }
                    joined &= same.is_empty();
                    i = end;
                }
                Piece::Mark(..) if only.is_some_and(|at| at != i) => {
                    // Keep the wrapper but still visit any marks inside it.
                    out.push("\\");
                    i += 1;
                    joined = false;
                }
                Piece::Mark(accepted, rejected, end) => {
                    let kept = if accept { accepted } else { rejected };
                    any = true;
                    joined = true;
                    inside.push((kept.end, end, out.text.len()));
                    i = kept.start;
                }
            }
            continue;
        }
        let Some((_, end, before)) = inside.pop() else {
            break;
        };
        i = end;
        joined = true;
        if out.text.len() > before {
            continue;
        }
        let limit = inside.last().map_or(body.len(), |m| m.0);
        let rest = &body[end..limit];
        let spaces = rest.len() - rest.trim_start().len();
        let line_end = rest[..spaces].find('\n');
        // all its line had: the line goes too, as a blank one would end the paragraph
        if let (Some(line), Some(n), false) = (out.line, line_end, out.shows) {
            out.text.truncate(line);
            out.word = line;
            i = end + n + 1;
        } else if out.text.ends_with(' ') && rest.starts_with(' ') {
            // dropping a word between two spaces leaves one
            i = end + 1;
        }
    }
    any.then_some(out.text)
}

pub struct Change {
    pub at: usize,
    pub author: String,
    pub before: String,
    pub after: String,
}

pub fn changes(src: &str) -> Vec<Change> {
    let offset = body_start(src);
    let body = &src[offset..];
    let mut text = Text::new(body);
    let mut out = vec![];
    let mut i = 0;
    while i < body.len() {
        i = match text.piece(i, body.len()) {
            Piece::Same(end) => end,
            Piece::Mark(a, b, _) => {
                let start = i + 1 + word(&body[i + 1..]).len();
                let end = text.options(start).unwrap_or(start);
                let author = body[start..end]
                    .trim_matches(['[', ']'])
                    .split(',')
                    .filter_map(|opt| opt.split_once('='))
                    .find(|(key, _)| key.trim() == "id")
                    .map(|(_, id)| id.trim().trim_matches(['{', '}']))
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Anonymous");
                out.push(Change {
                    at: offset + i,
                    author: author.into(),
                    before: body[b].into(),
                    after: body[a].into(),
                });
                i + 1
            }
        };
    }
    out
}

pub fn resolve_one(src: &str, at: usize, accept: bool) -> Option<String> {
    let offset = body_start(src);
    let body = settle(&src[offset..], accept, Some(at.checked_sub(offset)?))?;
    Some(format!("{}{body}", &src[..offset]))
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
    let mut text = Text::new(body);
    let mut i = 0;
    while i < body.len() {
        i = match text.piece(i, body.len()) {
            Piece::Same(end) => end,
            // its texts are read on into: the marks in them count too
            Piece::Mark(..) => {
                *n += 1;
                i + 1
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\\documentclass{article}\n\\usepackage{changes}\n\\begin{document}\nA \\added{new} word, \\deleted{old} text and \\replaced[id=1]{fresh}{stale} ones.\n\\end{document}\n";

    #[test]
    fn review_one_keeps_other_marks_and_ids() {
        let src = "α \\added[id=Lin]{new \\deleted{old}} and \\replaced[id=B]{yes}{no} % \\deleted{ignored}";
        let marks = changes(src);
        assert_eq!(marks.len(), 3);
        assert_eq!(marks[0].author, "Lin");
        assert_eq!(marks[2].before, "no");
        assert_eq!(
            resolve_one(src, marks[1].at, true).unwrap(),
            src.replace("\\deleted{old}", "")
        );
        assert_eq!(
            resolve_one(src, marks[0].at, true).unwrap(),
            src.replace("\\added[id=Lin]{new \\deleted{old}}", "new \\deleted{old}")
        );
        assert_eq!(
            resolve_one(src, marks[2].at, false).unwrap(),
            src.replace("\\replaced[id=B]{yes}{no}", "no")
        );
        assert!(resolve_one(src, 1, true).is_none());
    }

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
            "\\DeclareDocumentCommand\\new{m}{\\added{#1}}",
            "\\newtcolorbox{e}[2][]{title=\\added{#2},#1}",
            "\\newtcolorbox[auto counter]{e}{title=\\deleted{z}}",
            "\\newrobustcmd{\\new}{\\added{z}}",
            "\\def\\new#1% {\n#2{\\added{z}}",
            "\\def\\new#1\\par#2{\\added{z}}",
            "\\def\\new\n  #1\n{\\added{z}}",
            "\\def\n  \\new#1{\\added{z}}",
            "\\def% {\n\\new{\\added{z}}",
            "\\newcommand *{\\new}[1]{\\added{#1}}",
            "\\newcommandx{\\new}[2][1=x]{\\added{#1}}",
            "\\newcommandtwoopt{\\new}[2][a][b]{\\added{#1}}",
            "\\newenvironmentx{new}[1][1=x]{\\added{#1}}{\\deleted{z}}",
            "\\newtotaltcbox[x]{\\new}[1][]{a}{\\added{z}}",
            "\\NewTotalTCBox{\\new}{m}{a}{\\added{#1}}",
            "\\providefontfamily\\new[A=\\added{z}]{\\added{z}}",
            "\\setfontfamily\\new[A=\\added{z}]{\\added{z}}",
            "\\CheckCommand*{\\new}[1]{\\added{#1}}",
            "\\CheckCommandx{\\new}[1][1=x]{\\added{#1}}",
            "\\newtcbinputlisting[x]{\\new}[2][]{\\added{z}}",
            "\\NewTCBInputListing{\\new}{m}{\\added{z}}",
            "\\RenewTCBListing{new}{m}{\\added{z}}",
            "\\NewTotalTCBoxFit{\\new}{m}{a}{\\added{z}}",
            "\\newtcboxfit{\\new}[1][]{\\added{z}}",
            "\\NewTcbTheorem{new}{a}{b}{\\added{z}}",
            "\\newfontfamily\\new[A=\\added{z}]{\\added{z}}",
            "\\newcommand % {\n  \\new [1]{\\added{z}}",
            "\\apptocmd{\\maketitle}{\\added{z}}{}{}",
            "\\xpatchcmd\\new{a}{\\added{z}}{}{}",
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
        assert_eq!(settled("a\\\\\\added{ [b]}", true), "a\\\\ {}[b]");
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
    fn escaped_braces_in_an_option_are_text() {
        assert_eq!(
            settled("a \\added[comment={set $\\{1,2\\}$}]{new} b", true),
            "a new b"
        );
        assert_eq!(
            settled("a \\deleted[id=x,comment={\\}]\\{}]{old} b", true),
            "a b"
        );
        assert_eq!(settled("a \\added{\\{x\\}} b", true), "a \\{x\\} b");
        assert_eq!(count("\\added[comment={set $\\{1,2\\}$}]{new}"), 1);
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
            "\\Verb|\\added{x}|",
            "\\Verb[a=b]{\\added{x}}",
            "\\path|\\added{x}|",
            "\\begin{luacode*}\n\\added{x}\n\\end{luacode*}",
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
        assert_eq!(count("x \\\\% \\added{y}"), 0);
        assert_eq!(count("x \\% \\added{y}"), 1);
    }

    #[test]
    fn the_space_after_a_command_that_prints_nothing_is_not_printed() {
        assert_eq!(
            settled("\\noindent\\deleted{Old.} New", true),
            "\\noindent New"
        );
        assert_eq!(settled("\\item\\deleted{a} b", true), "\\item b");
        assert_eq!(settled("{\\small\\added{x} y}", false), "{\\small y}");
        assert_eq!(settled("\\LaTeX\\deleted{s} is", true), "\\LaTeX{} is");
    }

    #[test]
    fn only_a_definitions_own_text_is_left() {
        for text in [
            "\\newacronym{x}{X}{\\added{y}}",
            "\\newglossaryentry{x}{description={\\added{y}}}",
            "\\newrefsection\n{\\added{y}}",
            "\\newton{\\added{y}}",
            "\\newcommand{\\x}{z}{\\added{y}}",
            "\\newtcolorbox{x}{z}\n{\\added{y}}",
            "\\newtheorem{x}{X}\n{\\added{y}}",
        ] {
            assert_eq!(count(text), 1, "{text}");
        }
    }

    #[test]
    fn a_long_option_or_command_is_read_whole() {
        let long = "x".repeat(50_000);
        let body = format!("a \\added[comment={{{long}]}}]{{new}} b");
        assert_eq!(count(&body), 1);
        assert_eq!(settled(&body, true), "a new b");
        let body = format!("\\newtcolorbox[a={long}]{{e}}{{\\added{{z}}}} \\added{{y}}");
        assert_eq!(count(&body), 1);
        let body = format!("\\{long}\\added{{y}}");
        assert_eq!(settled(&body, true), format!("\\{long} y"));
        for verbatim in [
            format!("\\verb|{long}\\added{{z}}|"),
            format!("\\lstinline[a={long}]{{\\added{{z}}}}"),
            format!("\\lstinline {{{long}\\added{{z}}}}"),
            format!("\\mintinline[a] {{{long}}} |\\added{{z}}|"),
        ] {
            assert_eq!(count(&verbatim), 0);
        }
    }

    #[test]
    fn tikzs_path_is_not_verbatim() {
        assert_eq!(count("\\path+(1,0) node {\\added{x}} +(2,0);"), 1);
        assert_eq!(count("\\path (1,0) node {\\added{x}} (2,0);"), 1);
    }

    #[test]
    fn a_def_that_is_text_hides_nothing() {
        for text in [
            "\\string\\def is a command: \\added{x}",
            "The \\texttt{\\string\\def} \\added{x}",
            "\\string\\def\\added{x}",
        ] {
            assert_eq!(count(text), 1, "{text}");
        }
        assert_eq!(
            settled("\\string\\def: \\added{x} y", true),
            "\\string\\def: x y"
        );
    }

    /// A very long line is settled in about the time its length takes, whatever it is made of.
    #[test]
    fn a_long_line_is_settled_in_time() {
        for unit in [
            "word \\added{new} and \\deleted{old} text ",
            "a\\added{b}",
            "\\deleted{x} [y] ",
            "\\added{[x]} ",
            "\\verb|a| \\added{x}",
            "\\added[",
            "\\added{",
            "\\newcommand{\\x}{y}\\added{z}",
            "\\def\\x ",
            "\\newtcolorbox[",
            "\\verb|",
            "\\verb|a| ",
            "\\lstinline[",
            "\\mintinline{",
            "\\Verb{",
            "\\begin{",
            "\\begin{verbatim} \\added{x}",
            "\\added{x} % ",
            "\\deleted{x}\\\\ ",
            "\\added{x}            ",
            "\\LaTeX\\deleted{x} ",
            "\\added[x{]}",
            "{\\added[",
            "\\added[}",
            "\\def\\x",
            "\\def\\x#1%\n",
            "\\newcommand\\x[",
            "\\verb\u{e9}a",
            "\\lstinline[a]",
            "ab",
        ] {
            let body = unit.repeat(1_000_000 / unit.len());
            let src = format!("\\begin{{document}}\n{body}\n\\end{{document}}");
            let since = std::time::Instant::now();
            resolve(&src, true);
            count(&src);
            assert!(
                since.elapsed().as_secs() < 5,
                "{unit}: {:?}",
                since.elapsed()
            );
        }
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
