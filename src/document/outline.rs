// The section outline of a TeX source, for the project panel.

pub struct Heading {
    /// From the top one: 0 is a chapter where there are chapters, else a section.
    pub level: usize,
    /// Below \section, whatever the class: 0 for a chapter or section, 1 a subsection.
    pub depth: usize,
    pub number: Option<String>,
    pub title: String,
    pub offset: usize,
}

/// The number a heading prints: `counters` are its own and those above it, the top one first
/// (chapter in a book, else section); after `\appendix` the top one counts in letters (A, A.1).
fn print_number(counters: &[usize], appendix: bool) -> String {
    let letter = |n: usize| match n {
        1..=26 => ((b'A' + n as u8 - 1) as char).to_string(),
        _ => n.to_string(),
    };
    counters
        .iter()
        .enumerate()
        .map(|(l, &c)| {
            if l == 0 && appendix {
                letter(c)
            } else {
                c.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// The `{counter}{number}` after a \setcounter or \addtocounter at `at`: the counter's index
/// (0 chapter, 1 section, 2 subsection, 3 subsubsection) and the number.
fn counter_arg(src: &str, at: usize) -> Option<(usize, i64)> {
    let group = |from: usize| -> Option<(&str, usize)> {
        let rest = src.get(from..)?;
        let open = from + rest.find('{').filter(|n| rest[..*n].trim().is_empty())?;
        let close = open + src[open..].find('}')?;
        Some((src[open + 1..close].trim(), close + 1))
    };
    let (name, after) = group(at)?;
    let (value, _) = group(after)?;
    let counter = ["chapter", "section", "subsection", "subsubsection"]
        .iter()
        .position(|c| *c == name)?;
    Some((counter, value.parse().ok()?))
}

/// \chapter, \section, \subsection, \subsubsection and \paragraph commands, numbered as LaTeX
/// prints them: in article.cls sections down to subsubsections; in a class with chapters (or a
/// file that has them) chapters down to subsections, sections as 1.1 (report.cls, book.cls).
/// Paragraphs are not numbered; `\appendix` switches the top level to letters; `\setcounter`
/// and `\addtocounter` on the counters are followed. Levels count from the top one: 0 is a
/// chapter where there are chapters, else a section. A title is the one
/// the contents page lists: the `[short]` one when a heading has it.
pub fn outline(src: &str) -> Vec<Heading> {
    const CMDS: [&str; 5] = [
        "\\chapter",
        "\\section",
        "\\subsection",
        "\\subsubsection",
        "\\paragraph",
    ];
    let s = src.as_bytes();
    let mut counters = [0usize; 4];
    let mut appendix = false;
    // each heading, with its counters and whether it is in the appendix when it is numbered
    let mut found = vec![];
    // a preamble's `\appendix` is a definition (`\renewcommand{\appendix}`, `\let`), not the switch
    let body = src.find("\\begin{document}").unwrap_or(0);
    let mut i = 0;
    while let Some(k) = src[i..].find('\\') {
        i += k;
        let line_start = src[..i].rfind('\n').map_or(0, |n| n + 1);
        let commented = src[line_start..i].contains('%');
        let word_ends = |len: usize| !s.get(i + len).is_some_and(u8::is_ascii_alphabetic);
        if !commented {
            if i >= body && src[i..].starts_with("\\appendix") && word_ends("\\appendix".len())
                || i >= body && src[i..].starts_with("\\begin{appendices}")
            {
                appendix = true;
                counters = [0; 4];
            }
            for (cmd, add) in [("\\setcounter", false), ("\\addtocounter", true)] {
                if src[i..].starts_with(cmd)
                    && word_ends(cmd.len())
                    && let Some((c, n)) = counter_arg(src, i + cmd.len())
                {
                    let now = if add { counters[c] as i64 + n } else { n };
                    // (unlike a heading, LaTeX's \setcounter leaves the counters below alone)
                    counters[c] = now.max(0) as usize;
                }
            }
        }
        let Some(level) = (0..CMDS.len()).rev().find(|&l| {
            src[i..].starts_with(CMDS[l])
                && !s
                    .get(i + CMDS[l].len())
                    .is_some_and(u8::is_ascii_alphabetic)
        }) else {
            i += 1;
            continue;
        };
        let offset = i;
        let mut j = i + CMDS[level].len();
        let starred = s.get(j) == Some(&b'*');
        j += starred as usize;
        let mut short = None;
        if s.get(j) == Some(&b'[') {
            let close = src[j..].find(']').map_or(0, |n| n + 1);
            short = src
                .get(j + 1..j + close.max(1) - 1)
                .filter(|t| !t.trim().is_empty());
            j += close;
        }
        let Some(open) = src[j..]
            .find('{')
            .filter(|n| src[j..j + n].trim().is_empty())
            .map(|n| j + n)
        else {
            i = j;
            continue;
        };
        let mut depth = 0;
        let mut end = open;
        for (n, b) in s[open..].iter().enumerate() {
            match b {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = open + n;
                        break;
                    }
                }
                _ => {}
            }
        }
        i = end.max(j) + 1;
        if commented || end == open {
            continue;
        }
        let raw = short.unwrap_or(&src[open + 1..end]);
        // the body of a \newcommand (`\section*{#1}`) is no heading of the document; `\#` is text
        if raw.match_indices('#').any(|(n, _)| {
            !raw[..n].ends_with('\\') && raw[n + 1..].starts_with(|c: char| c.is_ascii_digit())
        }) {
            continue;
        }
        // as it prints: no \textcolor or braces in the panel
        let title = crate::document::glyphmap::plain_text(raw);
        let number = (!starred && level < counters.len()).then(|| {
            counters[level] += 1;
            counters[level + 1..].iter_mut().for_each(|c| *c = 0);
            (counters, appendix)
        });
        found.push((level, number, title, offset));
    }
    let chapters = crate::document::format::heading_levels(src).contains(&"chapter")
        || found.iter().any(|h| h.0 == 0);
    // the top level, and the deepest one numbered (secnumdepth: 2 in report.cls, 3 in article.cls)
    let (top, deepest) = if chapters { (0, 2) } else { (1, 3) };
    found
        .into_iter()
        .map(|(level, number, title, offset)| Heading {
            level: level - top,
            depth: level.saturating_sub(1),
            number: number
                .filter(|_| level <= deepest)
                .map(|(c, appendix)| print_number(&c[top..=level], appendix)),
            title,
            offset,
        })
        .collect()
}

/// The heading the reader is under: the last of `headings` (their offsets, in order) at or
/// before `at`.
pub fn heading_at(headings: impl IntoIterator<Item = usize>, at: usize) -> Option<usize> {
    headings.into_iter().take_while(|&h| h <= at).last()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reader_is_under_the_last_heading_before_them() {
        let hs = [10, 50, 90];
        assert_eq!(heading_at(hs, 5), None);
        assert_eq!(heading_at(hs, 10), Some(10));
        assert_eq!(heading_at(hs, 89), Some(50));
        assert_eq!(heading_at(hs, 500), Some(90));
        assert_eq!(heading_at([], 5), None);
    }

    #[test]
    fn numbers_sections() {
        let o = outline(
            "\\section{A}\n%\\section{no}\n\\subsection*{B}\n\\subsection{C {x}}\n\\section[s]{D \\textcolor{red}{ab}}",
        );
        let got: Vec<(Option<&str>, &str)> = o
            .iter()
            .map(|h| (h.number.as_deref(), h.title.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![
                (Some("1"), "A"),
                (None, "B"),
                (Some("1.1"), "C x"),
                (Some("2"), "s")
            ]
        );
    }

    fn numbers(src: &str) -> Vec<(Option<String>, String)> {
        outline(src)
            .into_iter()
            .map(|h| (h.number, h.title))
            .collect()
    }

    #[test]
    fn the_appendix_numbers_in_letters() {
        let got = numbers(
            "\\section{A}\n\\section{B}\n\\appendix\n\\section{Constants}\n\\subsection{Units}\n\\section{More}",
        );
        let want = [
            (Some("1"), "A"),
            (Some("2"), "B"),
            (Some("A"), "Constants"),
            (Some("A.1"), "Units"),
            (Some("B"), "More"),
        ];
        assert_eq!(got, want.map(|(n, t)| (n.map(String::from), t.to_string())));
        // a commented \appendix changes nothing
        assert_eq!(
            numbers("%\\appendix\n\\section{A}")[0].0.as_deref(),
            Some("1")
        );
    }

    #[test]
    fn counters_set_in_the_source_are_followed() {
        let got = numbers(
            "\\setcounter{section}{4}\n\\section{A}\n\\addtocounter{section}{2}\n\\section{B}\n\\subsection{C}\n\\setcounter{subsection}{9}\n\\subsection{D}",
        );
        let nums: Vec<_> = got.iter().map(|g| g.0.as_deref().unwrap()).collect();
        assert_eq!(nums, ["5", "8", "8.1", "8.10"]);
    }

    #[test]
    fn a_title_is_as_the_contents_page_lists_it() {
        let got = numbers("\\section[Short]{A much longer title}\n\\section[]{Own}");
        assert_eq!(got[0].1, "Short");
        assert_eq!(got[1].1, "Own");
    }

    #[test]
    fn a_macros_own_section_is_not_listed() {
        let got = numbers("\\newcommand{\\note}[1]{\\section*{#1}}\n\\section{Real}");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].1, "Real");
    }

    #[test]
    fn a_hash_in_a_title_is_text() {
        let got =
            numbers("\\section{Using C\\# in practice}\n\\section{Ticket \\#42}\n\\section{Next}");
        let want = [
            (Some("1"), "Using C# in practice"),
            (Some("2"), "Ticket #42"),
            (Some("3"), "Next"),
        ];
        assert_eq!(got, want.map(|(n, t)| (n.map(String::from), t.to_string())));
    }

    #[test]
    fn an_appendix_in_the_preamble_is_a_definition() {
        let got = numbers(
            "\\let\\oldappendix\\appendix\n\\renewcommand{\\appendix}{\\oldappendix}\n\\begin{document}\n\\section{A}\n\\appendix\n\\section{B}",
        );
        let nums: Vec<_> = got.iter().map(|g| g.0.as_deref().unwrap()).collect();
        assert_eq!(nums, ["1", "A"]);
    }

    #[test]
    fn chapters_are_numbered_and_letters_after_the_appendix() {
        let got = numbers(
            "\\documentclass{report}\n\\begin{document}\n\\chapter{Intro}\n\\section{A}\n\\subsection{B}\n\\subsubsection{C}\n\\chapter{Next}\n\\section{D}\n\\appendix\n\\chapter{Data}\n\\section{E}\n\\section{F}",
        );
        let want = [
            (Some("1"), "Intro"),
            (Some("1.1"), "A"),
            (Some("1.1.1"), "B"),
            (None, "C"),
            (Some("2"), "Next"),
            (Some("2.1"), "D"),
            (Some("A"), "Data"),
            (Some("A.1"), "E"),
            (Some("A.2"), "F"),
        ];
        assert_eq!(got, want.map(|(n, t)| (n.map(String::from), t.to_string())));
        // a chapter is the top level; an article's sections stay so
        assert_eq!(outline("\\chapter{X}\n\\section{Y}")[1].level, 1);
        assert_eq!(outline("\\section{Y}")[0].level, 0);
    }

    #[test]
    fn a_set_counter_leaves_the_ones_below_alone() {
        let got = numbers(
            "\\section{A}\n\\subsection{B}\n\\setcounter{section}{4}\n\\subsection{C}\n\\addtocounter{section}{1}\n\\subsection{D}",
        );
        let nums: Vec<_> = got.iter().map(|g| g.0.as_deref().unwrap()).collect();
        assert_eq!(nums, ["1", "1.1", "4.2", "5.3"]);
    }

    #[test]
    fn paragraphs_are_listed_unnumbered() {
        let o = outline("\\section{A}\n\\paragraph{P}\n\\subparagraph{no}\n\\subsection{B}");
        let got: Vec<(usize, Option<&str>, &str)> = o
            .iter()
            .map(|h| (h.level, h.number.as_deref(), h.title.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![(0, Some("1"), "A"), (3, None, "P"), (1, Some("1.1"), "B")]
        );
    }
}
