// Find and replace over the text a document prints, apart from any UI: matches are found in
// the printed characters (markup between them does not count, formulas and pictures are
// skipped) and come back as source ranges; a replacement keeps markup a match runs through.
use super::caret::{self, delete_range};
use super::glyphmap::visible_chars;
use super::scan::{self, atom_regions, display_math_regions};
use std::ops::Range;

/// What of `text` is not looked into: formulas, in the line or displayed, and pictures.
pub(super) fn unsearched(text: &str) -> Vec<Range<usize>> {
    let mut out = atom_regions(text);
    out.extend(display_math_regions(text));
    out
}

/// The source ranges where `query` is printed in `blocks` of `src`, in order. `case`: match
/// case exactly.
pub fn find(src: &str, blocks: &[Range<usize>], query: &str, case: bool) -> Vec<Range<usize>> {
    let fold = |c: char| {
        if case {
            c
        } else {
            c.to_lowercase().next().unwrap_or(c)
        }
    };
    let q: Vec<char> = query.chars().map(fold).collect();
    if q.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    for b in blocks {
        let Some(text) = src.get(b.clone()) else {
            continue;
        };
        let atoms = unsearched(text);
        let chars: Vec<(char, Range<usize>)> = visible_chars(text)
            .into_iter()
            .filter(|(_, r)| !atoms.iter().any(|a| a.start <= r.start && r.end <= a.end))
            .map(|(c, r)| (fold(c), r.start + b.start..r.end + b.start))
            .collect();
        let mut i = 0;
        while i + q.len() <= chars.len() {
            if chars[i..i + q.len()]
                .iter()
                .map(|c| c.0)
                .eq(q.iter().copied())
            {
                out.push(chars[i].1.start..chars[i + q.len() - 1].1.end);
                i += q.len();
            } else {
                i += 1;
            }
        }
    }
    out
}

/// Replacing match `m` of `src` with `with` (plain text, escaped): the range that changes and
/// its new text. Markup the match runs through stays whole around the new text, which a command
/// before it does not take for its own.
pub fn replace(src: &str, m: Range<usize>, with: &str) -> (Range<usize>, String) {
    let (range, mut text) = replaced(src, m, with);
    let rest = &src[range.end..];
    let next = if text.is_empty() { rest } else { &text };
    let glue = caret::apart(&src[..range.start], next);
    // (what was there already is the document's own business)
    if caret::apart(&src[..range.start], &src[range.start..]) != glue {
        text.insert_str(0, glue);
    }
    (range, text)
}

fn replaced(src: &str, m: Range<usize>, with: &str) -> (Range<usize>, String) {
    // the end of a comment's line is a space to the finder, but TeX prints nothing for it: the
    // newline stays, or the next line would become part of the comment
    let m = if src[m.clone()].starts_with('\n') && super::preamble::commented(src, m.start) {
        m.start + 1..m.end
    } else {
        m
    };
    if m.is_empty() {
        return (m, String::new());
    }
    let esc = scan::escape(with);
    // the comments the match runs over stay, after what replaces it
    let notes: Vec<&str> = {
        let mut lines: Vec<&str> = src[m.clone()].split('\n').collect();
        lines.pop();
        lines
            .iter()
            .filter_map(|l| Some(&l[scan::comment_start(l)?..]))
            .collect()
    };
    let printed: String = visible_chars(&src[m.clone()]).iter().map(|c| c.0).collect();
    let plain = src[m.clone()].chars().all(|c| {
        !matches!(
            c,
            '\\' | '{' | '}' | '$' | '%' | '&' | '~' | '^' | '_' | '#'
        )
    });
    if plain && printed.chars().count() == src[m.clone()].chars().count() {
        return (m, esc);
    }
    let e = delete_range(src, m.start, m.end);
    let at = e.caret - e.range.start;
    let mut text = e.text;
    text.insert_str(at.min(text.len()), &esc);
    if !notes.is_empty() && !text.contains(notes[0]) {
        // (a comment takes the line end after it, and the space at the start of the next line)
        let rest = &src[e.range.end..];
        if rest.starts_with(|c: char| c.is_ascii_whitespace()) {
            text.push(' ');
        }
        text.push_str(&notes.join("\n"));
        // (a line that ends here ends the comment; a second end would be a blank line)
        if !rest.trim_start_matches([' ', '\t']).starts_with('\n') {
            text.push('\n');
        }
    }
    (e.range, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All of `src` as the one block.
    fn whole(src: &str) -> Vec<Range<usize>> {
        std::iter::once(0..src.len()).collect()
    }

    #[test]
    fn a_displayed_formula_is_not_looked_into() {
        for src in [
            "\\[\n  gap\n\\]",
            "$$ gap $$",
            "\\begin{align*}\n  gap &= 1\n\\end{align*}",
        ] {
            let found = super::find(src, std::slice::from_ref(&(0..src.len())), "gap", false);
            assert!(found.is_empty(), "{src}: {found:?}");
        }
    }

    #[test]
    fn finds_printed_text_through_markup() {
        let src = "Some \\textbf{bo}ld text, then $bold$ math and Bold.";
        let all = whole(src);
        let m = find(src, &all, "bold", false);
        // through the \textbf, and the capital one; not in the formula
        assert_eq!(m.len(), 2);
        assert_eq!(&src[m[0].clone()], "bo}ld");
        assert_eq!(&src[m[1].clone()], "Bold");
        assert_eq!(find(src, &all, "bold", true).len(), 1);
        assert!(find(src, &all, "", false).is_empty());
    }

    #[test]
    fn replacing_across_a_comment_keeps_it() {
        let replaced = |src: &str, what: &str| {
            let m = find(src, &whole(src), what, false)[0].clone();
            let (range, text) = replace(src, m, "Z");
            format!("{}{}{}", &src[..range.start], text, &src[range.end..])
        };
        assert_eq!(
            replaced("One % note\ntwo three", "one two"),
            "Z % note\n three"
        );
        assert_eq!(replaced("One % note\ntwo.", "one two"), "Z% note\n.");
        assert_eq!(
            replaced("One % a\ntwo % b\nthree.", "one two three"),
            "Z% a\n% b\n."
        );
        assert_eq!(replaced("5\\% of it.", "of it"), "5\\% Z.");
    }

    /// What LaTeX reads: comments gone with their line ends, a run of spaces one space.
    fn read(src: &str) -> String {
        let mut out = String::new();
        let mut after_comment = false;
        for line in src.split_inclusive('\n') {
            let line = if after_comment {
                line.trim_start_matches([' ', '\t'])
            } else {
                line
            };
            match scan::comment_start(line) {
                Some(i) => out.push_str(&line[..i]),
                None => out.push_str(line),
            }
            after_comment = scan::comment_start(line).is_some();
        }
        let blank = |l: &&str| l.trim().is_empty();
        let lines: Vec<&str> = src.trim_end().split('\n').collect();
        let blank_lines = lines.iter().filter(|l| blank(l)).count();
        let words: Vec<&str> = out.split_whitespace().collect();
        format!("{blank_lines} {}", words.join(" "))
    }

    #[test]
    fn replacing_reads_as_the_document_with_the_other_words() {
        for (pre, post) in [
            ("", ""),
            ("", "\nnext"),
            ("", "  \nnext"),
            ("", " more"),
            ("", "."),
            ("", "% own\nnext"),
            ("\\textbf{", "}\nnext"),
            ("\\section{", "}\nnext"),
            ("\\section{A ", "\n}"),
            ("\\textbf{é ", " ü}"),
            ("\\item ", "\nnext"),
            ("\\item\n", "\n\\item b"),
            ("a\\\\ ", "\nnext"),
            ("a\\\\", "\nnext"),
            ("a\\\\\n", "\\\\\nb"),
        ] {
            for middle in [
                "one two",
                "one % né\ntwo",
                "one% n\n  two",
                "one % a\n% b\ntwo",
            ] {
                for with in ["Z", "éü"] {
                    let src = format!("{pre}{middle}{post}");
                    let m = find(&src, &whole(&src), "one two", false);
                    let Some(m) = m.first() else {
                        // (no space between them in this one)
                        continue;
                    };
                    let (range, text) = replace(&src, m.clone(), with);
                    let out = format!("{}{text}{}", &src[..range.start], &src[range.end..]);
                    let want = format!("{pre}{with}{post}");
                    assert_eq!(read(&out), read(&want), "{src:?} => {out:?}");
                    for note in ["% né", "% n", "% a", "% b", "% own"] {
                        assert_eq!(src.contains(note), out.contains(note), "{out:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_replacement_is_not_read_into_the_command_before_it() {
        let replaced = |src: &str, with: &str| {
            let m = find(src, &whole(src), "one", false)[0].clone();
            let (range, text) = replace(src, m, with);
            format!("{}{text}{}", &src[..range.start], &src[range.end..])
        };
        assert_eq!(replaced("\\item one x", "[1]"), "\\item {}[1] x");
        assert_eq!(replaced("a\\\\ one", "[1]"), "a\\\\ {}[1]");
        assert_eq!(replaced("a\\\\one", "[1]"), "a\\\\{}[1]");
        assert_eq!(replaced("a\\\\\none", "*"), "a\\\\\n{}*");
        assert_eq!(replaced("\\item one x", "é"), "\\item é x");
        assert_eq!(replaced("\\textbf{one}", "[1]"), "\\textbf{[1]}");
        assert_eq!(replaced("\\section{one é}", "ü"), "\\section{ü é}");
        // what follows a word taken out
        assert_eq!(replaced("a\\\\ one[b]", ""), "a\\\\ {}[b]");
        // an option that was there is not this edit's
        assert_eq!(replaced("\\item [one] x", "two"), "\\item [two] x");
    }

    #[test]
    fn replacing_the_end_of_a_comment_keeps_the_line_break() {
        let src = "a, % note\nb";
        // the finder takes the end of the comment's line for a space; replacing it must not
        // glue the next line onto the comment
        let m = src.find('\n').unwrap()..src.len();
        let (range, text) = replace(src, m, "Z");
        let out = format!("{}{}{}", &src[..range.start], text, &src[range.end..]);
        assert_eq!(out, "a, % note\nZ");
        let nl = src.find('\n').unwrap();
        assert_eq!(
            replace(src, nl..nl + 1, "Z"),
            (nl + 1..nl + 1, String::new())
        );
    }

    #[test]
    fn replacing_keeps_the_markup() {
        let src = "Some bold here";
        let m = find(src, &whole(src), "bold", false)[0].clone();
        assert_eq!(replace(src, m, "50%"), (5..9, "50\\%".to_string()));
        let src = "Some \\textbf{bo}ld text";
        let m = find(src, &whole(src), "bold", false)[0].clone();
        let (r, t) = replace(src, m, "strong");
        let mut out = src.to_string();
        out.replace_range(r, &t);
        assert_eq!(out, "Some \\textbf{strong} text");
    }

    #[test]
    #[ignore = "bug A8: words on a line of their own leave a blank line, a paragraph break, when deleted"]
    fn a_line_deleted_leaves_no_paragraph_break() {
        // the paragraphs TeX makes of `tex`
        let paragraphs = |tex: &str| -> Vec<String> {
            let lines: Vec<&str> = tex.lines().map(str::trim).collect();
            let all = lines.join("\n");
            let words = |p: &str| p.split_whitespace().collect::<Vec<_>>().join(" ");
            let paras = all.split("\n\n").map(words);
            paras.filter(|p| !p.is_empty()).collect()
        };
        for (src, want) in [
            ("One here. Gone. Two here.", &["One here. Two here."][..]),
            (
                "One here.\n\nGone.\n\nTwo here.",
                &["One here.", "Two here."],
            ),
            ("One here.\nGone.\n\nTwo here.", &["One here.", "Two here."]),
            ("One here.\nGone.\nTwo here.", &["One here. Two here."]),
            (
                "  One here.\n  Gone.\n  Two here.",
                &["One here. Two here."],
            ),
            (
                "One here.\nGone.\nGone.\nTwo here.",
                &["One here. Two here."],
            ),
            (
                "Start \\textbf{One here.\nGone.\nTwo here.} end.",
                &["Start \\textbf{One here. Two here.} end."],
            ),
        ] {
            let (mut deleted, mut replaced) = (src.to_string(), src.to_string());
            for m in find(src, &whole(src), "Gone.", true).into_iter().rev() {
                let e = delete_range(&deleted, m.start, m.end);
                deleted.replace_range(e.range, &e.text);
                let (range, text) = replace(src, m, "");
                replaced.replace_range(range, &text);
            }
            assert_eq!(paragraphs(&deleted), want, "deleted from {src:?}");
            assert_eq!(paragraphs(&replaced), want, "replaced in {src:?}");
        }
    }
}
