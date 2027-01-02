// The settings of a heading: its level, whether it is numbered, its short title for the contents,
// and its label.
use super::{Change, Element, Field, Input, change, field};
use crate::document::command::find_cmd;
use crate::document::format::heading_levels;
use crate::document::scan::group_close;
use std::ops::Range;

pub(super) const HEADINGS: &[(&str, &str)] = &[
    ("part", "Part"),
    ("chapter", "Chapter"),
    ("section", "Section"),
    ("subsection", "Subsection"),
    ("subsubsection", "Subsubsection"),
    ("paragraph", "Paragraph"),
];

pub(super) fn heading_fields(src: &str, el: &Element) -> Vec<Field> {
    let t = &src[el.range.clone()];
    let level = heading_level(src, el).unwrap_or("section");
    let cmd = find_cmd(src, el.range.clone(), level);
    let starred = t[1 + level.len()..].starts_with('*');
    let short = cmd
        .as_ref()
        .and_then(|c| c.opts.clone())
        .map_or("", |o| &src[o]);
    // (without the braces around one with a bracket, which set_heading puts there)
    let short = match short.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        Some(s) if s.contains(['[', ']']) && group_close(short, 0) == Some(s.len() + 1) => s,
        _ => short,
    };
    let mut out = vec![
        field(
            "level",
            "Level",
            Input::Choice({
                let levels = heading_levels(src);
                HEADINGS
                    .iter()
                    .filter(|(h, _)| *h == level || levels.contains(h))
                    .copied()
                    .collect()
            }),
            false,
            level.into(),
        ),
        field(
            "numbered",
            "Numbered",
            Input::Toggle,
            false,
            (!starred).to_string(),
        ),
        field(
            "label",
            "Label",
            Input::Text,
            true,
            label_after(src, el).map(|(_, l)| l).unwrap_or_default(),
        ),
    ];
    // an unnumbered heading is not in the contents: no short title for them
    if !starred {
        out.insert(
            2,
            field(
                "short",
                "Short title (for the contents)",
                Input::Text,
                true,
                short.into(),
            ),
        );
    }
    out
}

pub(super) fn set_heading(src: &str, el: &Element, key: &str, v: &str) -> Option<Change> {
    match key {
        "level" => {
            let old = heading_level(src, el)?;
            let at = el.range.start + 1;
            change(at..at + old.len(), v)
        }
        "numbered" => {
            let h = heading_level(src, el)?;
            let at = el.range.start + 1 + h.len();
            let starred = src[at..].starts_with('*');
            match (v == "true", starred) {
                (true, true) => change(at..at + 1, ""),
                // a starred heading takes no [short title]
                (false, false) => match find_cmd(src, el.range.clone(), h)?.opts {
                    Some(o) => change(at..o.end + 1, "*"),
                    None => change(at..at, "*"),
                },
                _ => None,
            }
        }
        "short" => {
            let h = heading_level(src, el)?;
            if src[el.range.start + 1 + h.len()..].starts_with('*') {
                return None;
            }
            let cmd = find_cmd(src, el.range.clone(), h)?;
            // (a `]` of its own would end it)
            let braced = format!("{{{v}}}");
            let v = if v.contains(['[', ']']) { &braced } else { v };
            match (cmd.opts, v.is_empty()) {
                (Some(o), true) => change(o.start - 1..o.end + 1, ""),
                (Some(o), false) => change(o, v),
                (None, false) => change(cmd.after_name..cmd.after_name, format!("[{v}]")),
                (None, true) => None,
            }
        }
        "label" => match (label_after(src, el), v.is_empty()) {
            (Some((r, _)), true) => {
                let start = src[..r.start].trim_end().len();
                change(start..r.end, "")
            }
            (Some((r, _)), false) => change(r, format!("\\label{{{v}}}")),
            (None, false) => {
                let at = heading_end(src, el)?;
                change(at..at, format!("\\label{{{v}}}"))
            }
            (None, true) => None,
        },
        _ => None,
    }
}

/// The heading command a heading element starts with (`section` for `\\section*{…}`).
fn heading_level(src: &str, el: &Element) -> Option<&'static str> {
    let t = src[el.range.clone()].strip_prefix('\\')?;
    HEADINGS.iter().map(|(h, _)| *h).find(|h| {
        t.strip_prefix(h)
            .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphabetic()))
    })
}

/// Where a heading's command ends (after its title's `}`).
fn heading_end(src: &str, el: &Element) -> Option<usize> {
    find_cmd(src, el.range.clone(), heading_level(src, el)?).map(|c| c.end)
}

/// A heading's `\label{…}` right after it (on its line or the next): its range and text.
fn label_after(src: &str, el: &Element) -> Option<(Range<usize>, String)> {
    let end = heading_end(src, el)?;
    let after = &src[end..];
    let ws = after.len() - after.trim_start().len();
    let at = end + ws;
    let line_end = src[at..].find('\n').map_or(src.len(), |i| at + i);
    let c = find_cmd(src, at..line_end, "label").filter(|c| c.start == at)?;
    Some((c.start..c.end, src[c.arg?].to_string()))
}

/// A heading's label, and where one would go.
pub(in crate::document) fn heading_label(
    src: &str,
    el: &Element,
) -> (Option<String>, Option<usize>) {
    (label_after(src, el).map(|l| l.1), heading_end(src, el))
}

#[cfg(test)]
mod tests {
    use super::super::{
        element_at, set,
        tests::{apply, value},
    };
    use crate::document::caret::heading_title;

    #[test]
    fn a_short_title_with_a_bracket_is_whole() {
        for src in ["\\section{Title here}", "\\section[Old]{Title here}"] {
            let el = element_at(src, Some(0..src.len()), 0);
            for (typed, want) in [("A 1 b", "[A 1 b]"), ("A [1] b", "[{A [1] b}]")] {
                let out = apply(src, set(src, &el, "short", typed).unwrap());
                assert_eq!(out, format!("\\section{want}{{Title here}}"));
                // (shown as typed, and the heading is still known for one)
                let el = element_at(&out, Some(0..out.len()), 0);
                assert_eq!(value(&out, &el, "short"), typed);
                let title = heading_title(&out, 0).map(|t| &out[t]);
                assert_eq!(title, Some("Title here"));
            }
        }
    }
}
