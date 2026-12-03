// The words a document prints, for a spell checker: runs of letters in the text of `blocks`
// (markup, formulas and pictures left out), each with the source range it comes from. Words a
// checker would only flag wrongly are left out: capitals only (NASA), a capital inside (LaTeX),
// digits against them (3rd), a single letter.
use super::caret::{atom_regions, display_math_regions, group_close, verbatim_regions};
use super::glyphmap::visible_chars;
use std::ops::Range;

/// Whether `c` is written one character to a word: Chinese characters and Japanese kana, which
/// no space separates (Korean has spaces, like the Latin alphabet).
fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF   // hiragana, katakana
        | 0x31F0..=0x31FF // katakana extensions
        | 0x3100..=0x312F // bopomofo
        | 0x3400..=0x4DBF // Han, extension A
        | 0x4E00..=0x9FFF // Han
        | 0xF900..=0xFAFF // Han compatibility
        | 0x20000..=0x2FA1F // Han, the other planes
    )
}

/// How many words `text` has, as a word processor counts them: each Chinese character or kana is
/// one, and so is each run of other letters or digits between spaces and those characters (a
/// hyphen or an apostrophe inside it does not end it). Punctuation alone is none.
pub fn count(text: &str) -> usize {
    let mut n = 0;
    for token in text.split_whitespace() {
        let mut in_word = false;
        for c in token.chars() {
            if is_cjk(c) {
                n += 1;
                in_word = false;
            } else if c.is_alphanumeric() && !in_word {
                n += 1;
                in_word = true;
            }
        }
    }
    n
}

/// Commands whose argument is an address or a name, not words.
const NAMES: &[&str] = &[
    "\\url",
    "\\nolinkurl",
    "\\path",
    "\\bibliography",
    "\\bibliographystyle",
    "\\addbibresource",
    "\\lstinputlisting",
];

/// The `{…}` of each command of NAMES in `text`.
fn names(text: &str) -> Vec<Range<usize>> {
    let of = |name: &'static str| {
        text.match_indices(name).filter_map(move |(i, _)| {
            let open = i + name.len();
            let rest = &text[open..];
            let open = open + rest.len() - rest.trim_start_matches(' ').len();
            let open = match text[open..].starts_with('[') {
                true => open + text[open..].find(']')? + 1,
                false => open,
            };
            let open = text[open..].starts_with('{').then_some(open)?;
            Some(open..group_close(text, open)? + 1)
        })
    };
    NAMES.iter().flat_map(|n| of(n)).collect()
}

/// The words printed in `blocks` of `src` and where each is in the source, in order.
pub fn words(src: &str, blocks: &[Range<usize>]) -> Vec<(String, Range<usize>)> {
    let mut out = vec![];
    for b in blocks {
        let Some(text) = src.get(b.clone()) else {
            continue;
        };
        let mut atoms = atom_regions(text);
        atoms.extend(display_math_regions(text));
        atoms.extend(verbatim_regions(text));
        atoms.extend(names(text));
        // (its commands are carried out, but its words are code)
        atoms.extend(text.match_indices("\\begin{alltt}").map(|(i, _)| {
            let end = "\\end{alltt}";
            i..text[i..]
                .find(end)
                .map_or(text.len(), |e| i + e + end.len())
        }));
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

    #[test]
    fn chinese_counts_by_character_and_the_rest_by_word() {
        assert_eq!(count(""), 0);
        assert_eq!(count("One two  three.\nFour"), 4);
        assert_eq!(count("state-of-the-art don't 3.5 --"), 3);
        assert_eq!(count("你好世界，今天天气很好。"), 10);
        assert_eq!(count("Hello你好world 世界!"), 6);
        assert_eq!(count("こんにちは、カタカナ"), 9);
        assert_eq!(count("한국어 텍스트"), 2);
        assert_eq!(count("，。！"), 0);
        assert_eq!(count("𠀀𠀁"), 2);
    }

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
        for code in [
            "\\[ xyz \\text{wher} \\]",
            "$$ xyz $$",
            "\\begin{align*}\n  xyz &= qwe \\\\\n\\end{align*}",
            "\\begin{verbatim}\nlett wrold\n\\end{verbatim}",
            "\\begin{lstlisting}\nlett wrold\n\\end{lstlisting}",
            "\\verb|wrold|",
            "\\begin{alltt}\nlett wrold\n\\end{alltt}",
            "\\begin{Verbatim*}\nlett wrold\n\\end{Verbatim*}",
            "\\lstinline[language=C]|wrold|",
            "\\mintinline{c}{wrold}",
            "\\url{exampel.com/wrold}",
            "\\bibliography{my-referenses}",
        ] {
            assert_eq!(
                found(&format!("Some {code} text")),
                ["Some", "text"],
                "{code}"
            );
        }
        // a line break with room after it is no formula
        assert_eq!(found("One \\\\[2pt] two"), ["One", "two"]);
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
