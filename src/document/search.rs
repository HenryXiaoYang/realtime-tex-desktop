// Search over the text a TeX file prints, with no pages needed: what Find would match in it,
// with the line each match is on and the words around it, for the project's search.
use super::find::unsearched;
use super::glyphmap::visible_chars;
use super::preamble;
use std::ops::Range;

/// How much of the printed text is kept before a match, and after it, in characters.
const BEFORE: usize = 16;
const AFTER: usize = 60;

/// A match in a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// Where it is in the source.
    pub range: Range<usize>,
    /// The line it starts on, from 1.
    pub line: usize,
    /// The printed text before it (in its paragraph), it, and the text after it.
    pub before: String,
    pub found: String,
    pub after: String,
}

/// The matches of `query` in what `src` prints, in order: after `\begin{document}` and before
/// `\end{document}` when it has them (a chapter has neither), a paragraph at a time. A query of
/// spaces only matches nothing.
pub fn search(src: &str, query: &str, case: bool) -> Vec<Hit> {
    Index::default().search(src, query, case)
}

type Printed = Vec<(char, Range<usize>)>;
/// Paragraph-local offsets let a changed paragraph move all following text
/// without invalidating its index. Exact source keys also cover unsaved tabs.
#[derive(Default)]
pub struct Index {
    entries: std::collections::HashMap<String, Printed>,
    bytes: usize,
}
// How many paragraphs this test had read through, which is what the index saves.
#[cfg(test)]
thread_local! {
    pub static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Index {
    fn print(text: &str) -> Printed {
        #[cfg(test)]
        READ.set(READ.get() + 1);
        let atoms = unsearched(text);
        visible_chars(text)
            .into_iter()
            .filter(|(_, r)| !atoms.iter().any(|a| a.start <= r.start && r.end <= a.end))
            .collect()
    }
    fn paragraph(&mut self, text: &str) -> &Printed {
        if self.bytes > 32 * 1024 * 1024 {
            self.entries.clear();
            self.bytes = 0;
        }
        if !self.entries.contains_key(text) {
            let chars = Self::print(text);
            self.bytes +=
                text.len() + chars.capacity() * std::mem::size_of::<(char, Range<usize>)>() + 96;
            self.entries.insert(text.to_string(), chars);
        }
        &self.entries[text]
    }
    pub fn search(&mut self, src: &str, query: &str, case: bool) -> Vec<Hit> {
        let fold = |c: char| {
            if case {
                c
            } else {
                c.to_lowercase().next().unwrap_or(c)
            }
        };
        let q: Vec<_> = query.chars().map(fold).collect();
        if query.trim().is_empty() {
            return vec![];
        }
        let mut out = vec![];
        // (the lines counted so far, up to `at`)
        let (mut at, mut line) = (0, 1);
        for block in paragraphs(src, body(src)) {
            let printed = self.paragraph(&src[block.clone()]);
            let mut i = 0;
            while i + q.len() <= printed.len() {
                let from = i;
                let to = i + q.len();
                if !printed[from..to]
                    .iter()
                    .map(|x| fold(x.0))
                    .eq(q.iter().copied())
                {
                    i += 1;
                    continue;
                }
                i = to;
                let m = block.start + printed[from].1.start..block.start + printed[to - 1].1.end;
                let some = |r: Range<usize>| -> String {
                    printed[r]
                        .iter()
                        .map(|(c, _)| if c.is_whitespace() { ' ' } else { *c })
                        .collect()
                };
                let before = some(from.saturating_sub(BEFORE)..from);
                let before = match from > BEFORE {
                    true => {
                        // (a word cut in two is left out)
                        let in_word = !printed[from - BEFORE - 1].0.is_whitespace();
                        let kept = match before.split_once(' ') {
                            Some((_, rest)) if in_word => rest,
                            _ => before.trim_start(),
                        };
                        format!("…{kept}")
                    }
                    false => before.trim_start().to_string(),
                };
                let after = some(to..printed.len().min(to + AFTER));
                let after = match printed.len() > to + AFTER {
                    true => format!("{after}…"),
                    false => after.trim_end().to_string(),
                };
                line += src[at..m.start].matches('\n').count();
                at = m.start;
                out.push(Hit {
                    line,
                    before,
                    found: some(from..to),
                    after,
                    range: m,
                });
            }
        }
        out
    }
}

/// What of `src` is the document's text.
fn body(src: &str) -> Range<usize> {
    const END: &str = "\\end{document}";
    let start = preamble::begin_document(src).map_or(0, |i| i + "\\begin{document}".len());
    let end = preamble::find_live(&src[start..], END).map_or(src.len(), |i| start + i);
    start..end
}

/// The paragraphs of `r`: it is cut at its blank lines, but not at one inside a formula or a
/// picture, which stays whole (and unsearched).
fn paragraphs(src: &str, r: Range<usize>) -> Vec<Range<usize>> {
    let text = &src[r.clone()];
    let mut atoms = unsearched(text);
    atoms.sort_by_key(|a| a.start);
    let mut atoms = atoms.into_iter().peekable();
    let mut out = vec![];
    // where the last of the atoms begun before `at` ends
    let mut inside = 0;
    let (mut start, mut at) = (0, 0);
    for line in text.split_inclusive('\n') {
        while let Some(a) = atoms.next_if(|a| a.start < at) {
            inside = inside.max(a.end);
        }
        if line.trim().is_empty() && inside <= at {
            if start < at {
                out.push(r.start + start..r.start + at);
            }
            start = at + line.len();
        }
        at += line.len();
    }
    if start < at {
        out.push(r.start + start..r.start + at);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::search;

    fn found(src: &str, query: &str) -> Vec<(usize, String)> {
        search(src, query, false)
            .into_iter()
            .map(|h| (h.line, src[h.range].to_string()))
            .collect()
    }

    #[test]
    fn only_what_the_file_prints_is_matched() {
        let src = "\\documentclass{article}\n\\title{gap}\n% \\begin{document}\n\\begin{document}\n% a gap in a comment\n\\section{Intro}\\label{sec:gap} \\cite{gap}\nThe $gap$ closes.\n\\[\n  gap\n\\]\n\\begin{tikzpicture}\n\n\\node{gap};\n\\end{tikzpicture}\nA gap here.\n\\end{document}\nthe gap after the end\n";
        assert_eq!(found(src, "gap"), [(15, "gap".into())]);
    }

    #[test]
    fn a_phrase_is_found_through_commands_and_over_a_line_break_but_not_a_blank_line() {
        let src = "a \\emph{very} good day\nA very\ngood night\n\nvery\n\ngood\n";
        assert_eq!(
            found(src, "very good"),
            [(1, "very} good".into()), (2, "very\ngood".into())]
        );
    }

    #[test]
    fn a_chapter_with_no_document_is_searched_whole_and_case_can_matter() {
        let src = "\\chapter{Gaps}\nOne gap.";
        assert_eq!(found(src, "gap").len(), 2);
        assert_eq!(search(src, "gap", true).len(), 1);
        assert_eq!(found(src, ""), []);
        assert_eq!(found("two  spaces", " "), []);
    }

    #[test]
    fn a_match_comes_with_the_printed_words_around_it() {
        let src = "Here we bound the \\textbf{spectral} gap of every graph that is connected, as was said before, and then some more words.";
        let h = &search(src, "spectral", false)[0];
        // little enough that the match shows in a narrow sidebar, from the start of a word
        assert_eq!(h.before, "…we bound the ");
        assert_eq!(h.found, "spectral");
        assert_eq!(
            h.after,
            " gap of every graph that is connected, as was said before, a…"
        );
        let h = &search(src, "words", false)[0];
        assert!(
            h.before.starts_with('…') && h.before.ends_with("some more "),
            "{h:?}"
        );
        assert_eq!(h.after, ".");
    }
}

#[test]
fn index_reuses_moved_paragraphs_but_replaces_edits() {
    let mut i = Index::default();
    i.search("Body\n\nκόσμος", "Body", true);
    let n = i.entries.len();
    let s = "Extended body\n\nκόσμος";
    assert_eq!(
        i.search(s, "κόσ", true)[0].range.start,
        s.find("κόσ").unwrap()
    );
    assert_eq!(i.entries.len(), n + 1);
    assert!(i.search(s, "Body", true).is_empty());
}
