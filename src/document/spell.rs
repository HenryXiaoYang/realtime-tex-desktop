// The words a document prints, for a spell checker: runs of letters in the text of `blocks`
// (markup, formulas and pictures left out), each with the source range it comes from. Words a
// checker would only flag wrongly are left out: capitals only (NASA), a capital inside (LaTeX),
// digits against them (3rd), a single letter.
use super::caret::atom_regions;
use super::glyphmap::visible_chars;
use std::ops::Range;

/// The words printed in `blocks` of `src` and where each is in the source, in order.
pub fn words(src: &str, blocks: &[Range<usize>]) -> Vec<(String, Range<usize>)> {
    let mut out = vec![];
    for b in blocks {
        let Some(text) = src.get(b.clone()) else {
            continue;
        };
        let atoms = atom_regions(text);
        let chars: Vec<(char, Range<usize>)> = visible_chars(text)
            .into_iter()
            .filter(|(_, r)| !atoms.iter().any(|a| a.start <= r.start && r.end <= a.end))
            .map(|(c, r)| (c, r.start + b.start..r.end + b.start))
            .collect();
        let is_apostrophe = |c: char| c == '\'' || c == '\u{2019}';
        let letter = |i: usize| chars.get(i).is_some_and(|c| c.0.is_alphabetic());
        let mut i = 0;
        while i < chars.len() {
            if !letter(i) {
                i += 1;
                continue;
            }
            let start = i;
            while letter(i) || (chars.get(i).is_some_and(|c| is_apostrophe(c.0)) && letter(i + 1)) {
                i += 1;
            }
            let word: String = chars[start..i].iter().map(|c| c.0).collect();
            // a space (or the edge) is what a word ends at; a digit touching it makes it a code
            let digit = |j: Option<usize>| {
                j.and_then(|j| chars.get(j))
                    .is_some_and(|c| c.0.is_ascii_digit())
            };
            let skip = word.chars().filter(|c| c.is_alphabetic()).count() < 2
                || !word.chars().any(char::is_lowercase)
                || word.chars().skip(1).any(|c| c.is_uppercase())
                || digit(start.checked_sub(1))
                || digit(Some(i));
            if !skip {
                out.push((word, chars[start].1.start..chars[i - 1].1.end));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(src: &str) -> Vec<String> {
        words(src, std::slice::from_ref(&(0..src.len())))
            .into_iter()
            .map(|w| w.0)
            .collect()
    }

    #[test]
    fn the_printed_words_are_found() {
        assert_eq!(
            found("Hello wrold \\textbf{bold} and don't."),
            ["Hello", "wrold", "bold", "and", "don't"]
        );
    }

    #[test]
    fn markup_formulas_and_codes_are_not_words() {
        assert_eq!(
            found("A $x + yz$ \\ref{sec:intro} \\label{abc} b"),
            Vec::<String>::new()
        );
        assert_eq!(found("NASA LaTeX iPhone 3rd x2 ok"), ["ok"]);
        assert_eq!(found("The e-mail"), ["The", "mail"]);
    }

    #[test]
    fn a_word_is_where_the_source_has_it() {
        let src = "One \\emph{twoo} three";
        let w = words(src, std::slice::from_ref(&(0..src.len())));
        let two = w.iter().find(|w| w.0 == "twoo").unwrap();
        assert_eq!(&src[two.1.clone()], "twoo");
    }
}
