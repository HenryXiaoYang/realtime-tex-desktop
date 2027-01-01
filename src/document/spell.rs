// The words a document prints, for a spell checker: runs of letters in the text of `blocks`
// (markup, formulas and pictures left out), each with the source range it comes from. Words a
// checker would only flag wrongly are left out: capitals only (NASA), a capital inside (LaTeX),
// digits against them (3rd), a single letter.
use super::command::find_cmd;
use super::glyphmap::visible_chars;
use super::preamble;
use super::scan::{atom_regions, display_math_regions, group_close, verbatim_regions};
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

/// What of `text` has no words of its own: formulas, pictures, code, addresses.
fn silent(text: &str) -> Vec<Range<usize>> {
    let mut found = atom_regions(text);
    found.extend(display_math_regions(text));
    found.extend(verbatim_regions(text));
    found.extend(names(text));
    // (its commands are carried out, but its words are code)
    found.extend(text.match_indices("\\begin{alltt}").map(|(i, _)| {
        let end = "\\end{alltt}";
        i..text[i..]
            .find(end)
            .map_or(text.len(), |e| i + e + end.len())
    }));
    found
}

/// How many words the text of the file `src` has, as `count` does: its preamble, markup, formulas
/// and code are none, and nor are the numbers LaTeX puts in.
pub fn count_in(src: &str) -> usize {
    let begin = super::preamble::begin_document(src);
    let text = begin.map_or(src, |at| &src[at + "\\begin{document}".len()..]);
    let text = text.split("\\end{document}").next().unwrap_or(text);
    let mut silent = silent(text);
    silent.sort_by_key(|r| r.start);
    let (mut next, mut until) = (silent.into_iter().peekable(), 0);
    let printed = visible_chars(text).into_iter().filter(|(_, r)| {
        while let Some(s) = next.next_if(|s| s.start <= r.start) {
            until = until.max(s.end);
        }
        r.start >= until
    });
    count(&printed.map(|(c, _)| c).collect::<String>())
}

/// babel's and polyglossia's names of languages, and the system checker's for them.
const LANGUAGES: &[(&str, &str)] = &[
    ("english american usenglish", "en_US"),
    ("british ukenglish", "en_GB"),
    ("canadian", "en_CA"),
    ("australian", "en_AU"),
    ("newzealand", "en_NZ"),
    (
        "german germanb ngerman austrian naustrian swissgerman nswissgerman",
        "de",
    ),
    ("french francais frenchb acadian", "fr"),
    ("spanish", "es"),
    ("italian", "it"),
    ("portuguese portuges", "pt_PT"),
    ("brazil brazilian", "pt_BR"),
    ("dutch", "nl"),
    ("swedish", "sv"),
    ("danish", "da"),
    ("norsk bokmal", "nb"),
    ("nynorsk", "nn"),
    ("finnish", "fi"),
    ("polish polski", "pl"),
    ("russian", "ru"),
    ("ukrainian", "uk"),
    ("czech", "cs"),
    ("hungarian magyar", "hu"),
    ("romanian", "ro"),
    ("turkish", "tr"),
    ("greek", "el"),
];

fn code(name: &str) -> Option<&'static str> {
    let name = name.trim().to_ascii_lowercase();
    let names = |(names, _): &&(&str, &str)| names.split(' ').any(|n| n == name);
    LANGUAGES.iter().find(names).map(|l| l.1)
}

/// The languages the preamble of `src` says it is written in, the main one first. None when it
/// says nothing; empty when what it says has no dictionary here (Chinese, Japanese).
pub fn languages(src: &str) -> Option<Vec<&'static str>> {
    let preamble = 0..preamble::begin_document(src)?;
    let items = |r: Option<Range<usize>>| {
        let text = r.map_or("", |r| &src[r]);
        text.split(',').map(str::trim).filter(|i| !i.is_empty())
    };
    let class = find_cmd(src, preamble.clone(), "documentclass");
    let class_options = class.as_ref().and_then(|c| c.opts.clone());
    let mut named: Vec<&str> = vec![];
    // polyglossia
    for cmd in [
        "setmainlanguage",
        "setdefaultlanguage",
        "setotherlanguage",
        "setotherlanguages",
    ] {
        if let Some(c) = find_cmd(src, preamble.clone(), cmd) {
            let british = c.opts.clone().is_some_and(|o| src[o].contains("british"));
            for name in items(c.arg) {
                named.push(if british && name == "english" {
                    "british"
                } else {
                    name
                });
            }
        }
    }
    // babel, given its languages or taking the class's: the last is the main one
    let uses = preamble::uses(src);
    let babel = uses
        .iter()
        .find(|(_, names)| names.iter().any(|n| n == "babel"));
    if let Some((c, _)) = babel {
        let mut given: Vec<&str> = items(c.opts.clone()).collect();
        if given.is_empty() {
            given = items(class_options.clone())
                .filter(|o| code(o).is_some())
                .collect();
        }
        given.reverse();
        if let Some(main) = given.iter().position(|o| o.starts_with("main=")) {
            given[..=main].rotate_right(1);
        }
        named.extend(given.iter().map(|o| o.trim_start_matches("main=")));
    }
    // a language among the class's options is for every package
    if named.is_empty() && babel.is_none() {
        named.extend(items(class_options).filter(|o| code(o).is_some()));
    }
    let cjk = class.and_then(|c| c.arg).is_some_and(|c| {
        let c = &src[c];
        c.starts_with("ctex")
            || c.starts_with("ltj")
            || c.ends_with("jarticle")
            || c.starts_with("js")
    }) || uses
        .iter()
        .flat_map(|(_, names)| names)
        .any(|n| ["ctex", "xeCJK", "luatexja"].contains(&n.as_str()));
    if named.is_empty() && babel.is_none() && !cjk {
        return None;
    }
    let mut codes: Vec<&str> = named.into_iter().filter_map(code).collect();
    codes.dedup();
    Some(codes)
}

/// The words printed in `blocks` of `src` and where each is in the source, in order.
pub fn words(src: &str, blocks: &[Range<usize>]) -> Vec<(String, Range<usize>)> {
    let mut out = vec![];
    for b in blocks {
        let Some(text) = src.get(b.clone()) else {
            continue;
        };
        let mut atoms = silent(text);
        atoms.sort_by_key(|a| a.start);
        let (mut next, mut until) = (atoms.into_iter().peekable(), 0);
        let chars: Vec<(char, Range<usize>)> = visible_chars(text)
            .into_iter()
            .filter(|(_, r)| {
                while let Some(a) = next.next_if(|a| a.start <= r.start) {
                    until = until.max(a.end);
                }
                r.end > until
            })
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

    #[test]
    fn a_files_words_are_those_of_its_text() {
        let body = "\\section{Heat in \\emph{rods}}\\label{s:a b}\nCopper cools % not this\nfaster\\cite{k} than\n\nstate-of-the-art steel, $x = 1$ and \\url{a.b/c d}.\n\\[ y z \\]\n\\begin{verbatim}\nno words\n\\end{verbatim}\n\\begin{figure}[htbp]\\includegraphics[width=1cm]{a b}\\caption{Two rods}\\end{figure}\n\\input{ch/one}\n热扩散\n";
        assert_eq!(count_in(body), 15);
        let whole = format!(
            "\\documentclass{{article}}\n\\title{{Not here}}\n\\begin{{document}}\n{body}\\end{{document}}\nnor here"
        );
        assert_eq!(count_in(&whole), 15);
        assert_eq!(count_in(""), 0);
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

#[cfg(test)]
mod language_tests {
    use super::languages;

    #[test]
    fn the_preamble_says_the_language() {
        let doc = |p: &str| format!("{p}\n\\begin{{document}}\nx\n\\end{{document}}");
        for (preamble, want) in [
            ("\\documentclass{article}", None),
            (
                "\\documentclass[11pt]{article}\n% \\usepackage[french]{babel}",
                None,
            ),
            (
                "\\documentclass{article}\\usepackage[ngerman]{babel}",
                Some(vec!["de"]),
            ),
            (
                "\\documentclass{article}\\usepackage[french,british]{babel}",
                Some(vec!["en_GB", "fr"]),
            ),
            (
                "\\documentclass{article}\\usepackage[main=french,english]{babel}",
                Some(vec!["fr", "en_US"]),
            ),
            (
                "\\documentclass[spanish]{article}\\usepackage{babel}",
                Some(vec!["es"]),
            ),
            (
                "\\documentclass[a4paper,ngerman]{scrartcl}",
                Some(vec!["de"]),
            ),
            (
                "\\documentclass{article}\\setmainlanguage[variant=british]{english}",
                Some(vec!["en_GB"]),
            ),
            (
                "\\documentclass{article}\\setdefaultlanguage{russian}\\setotherlanguage{english}",
                Some(vec!["ru", "en_US"]),
            ),
            ("\\documentclass{ctexart}", Some(vec![])),
            (
                "\\documentclass{article}\\usepackage[esperanto]{babel}",
                Some(vec![]),
            ),
        ] {
            assert_eq!(languages(&doc(preamble)), want, "{preamble}");
        }
    }
}
