// The settings of a list: its kind (bullets, numbers, descriptions), what its items start with, the
// number it starts at, and whether it is compact.
use super::float::env_head;
use super::{Change, Element, Field, Input, change, field};
use crate::document::command::{edit_opts, parse_opts, render_opts};

/// What a list's items can start with, as enumitem takes it and as it prints: numbers, bullets.
pub const NUMBERS: &[(&str, &str)] = &[
    ("\\arabic*.", "1. 2. 3."),
    ("\\arabic*)", "1) 2) 3)"),
    ("(\\alph*)", "(a) (b) (c)"),
    ("\\alph*)", "a) b) c)"),
    ("(\\roman*)", "(i) (ii) (iii)"),
    ("\\Alph*.", "A. B. C."),
];
pub const BULLETS: &[(&str, &str)] = &[
    ("$\\bullet$", "•"),
    ("--", "–"),
    ("$\\circ$", "◦"),
    ("$\\ast$", "∗"),
];

pub(super) fn list_fields(src: &str, el: &Element) -> Vec<Field> {
    let (env, opts, _) = env_head(src, el).unwrap_or(("itemize".into(), None, 0));
    let opts = opts.map(|o| parse_opts(&src[o])).unwrap_or_default();
    let get = |k: &str| {
        opts.iter()
            .find(|(o, _)| o == k)
            .map(|(_, v)| v.clone().unwrap_or_else(|| "true".into()))
            .unwrap_or_default()
    };
    let described = env == "description";
    let mut out = vec![
        field(
            "env",
            "Kind",
            Input::Choice(vec![
                ("itemize", "Bullets"),
                ("enumerate", "Numbers"),
                ("description", "Descriptions"),
            ]),
            false,
            env,
        ),
        field("label", "Item label", Input::Text, false, get("label")),
        field("start", "Start at", Input::Number, true, get("start")),
        field("nosep", "Compact", Input::Toggle, true, get("nosep")),
    ];
    // (its items have their own words for labels)
    out.retain(|f| !described || f.key != "label");
    out
}

pub(super) fn set_list(src: &str, el: &Element, key: &str, v: &str) -> Option<Change> {
    match key {
        "env" => change(el.range.clone(), list_as(src, el, v)?),
        "label" | "start" | "nosep" => {
            let (_, opts, end) = env_head(src, el)?;
            edit_opts(src, opts, end, vec!["enumitem"], |list| {
                list.retain(|(k, _)| k != key);
                match key {
                    "nosep" if v == "true" => list.push(("nosep".into(), None)),
                    "nosep" => {}
                    _ if !v.is_empty() => list.push((key.to_string(), Some(v.to_string()))),
                    _ => {}
                }
            })
        }
        _ => None,
    }
}

/// The list `el` as one of kind `v`.
pub(in crate::document) fn list_as(src: &str, el: &Element, v: &str) -> Option<String> {
    let (env, opts, _) = env_head(src, el)?;
    let t = &src[el.range.clone()];
    let body_start = "\\begin{".len() + env.len() + 1;
    let close = format!("\\end{{{env}}}");
    let body_end = t.rfind(&close)?;
    // what numbers or marks the items does not go with another kind of list: \alph* in
    // bullets is an error, and a bullet in place of the numbers hides them
    let (from, options) = match opts {
        Some(o) if env != v && (env == "enumerate" || v == "enumerate") => {
            let all = parse_opts(&src[o.clone()]);
            let kept = |(k, value): &&(String, Option<String>)| {
                let short = value.is_none()
                    && (k.len() == 1 || !k.chars().all(|c| c.is_ascii_alphabetic()));
                let its = ["label", "label*", "start", "ref", "resume", "widest"];
                !short && !its.contains(&k.as_str())
            };
            let kept: Vec<_> = all.iter().filter(kept).cloned().collect();
            let text = match kept.len() {
                0 => String::new(),
                n if n == all.len() => src[o.start - 1..=o.end].to_string(),
                _ => format!("[{}]", render_opts(&kept)),
            };
            (o.end + 1 - el.range.start, text)
        }
        _ => (body_start, String::new()),
    };
    let body = &t[from..body_end];
    let text = format!("\\begin{{{v}}}{options}{body}\\end{{{v}}}");
    let rest = &t[body_end + close.len()..];
    Some(format!("{text}{rest}"))
}

#[cfg(test)]
mod tests {
    use super::super::{element_at, set, tests::apply};

    #[test]
    fn a_list_of_another_kind_leaves_its_numbering() {
        let list =
            |head: &str, env: &str| format!("\\begin{{{env}}}{head}\n  \\item one\n\\end{{{env}}}");
        for (from, head, to, kept) in [
            (
                "enumerate",
                "[label=(\\alph*), start=3, nosep]",
                "itemize",
                "[nosep]",
            ),
            ("enumerate", "[label=\\roman*]", "description", ""),
            ("enumerate", "[(a)]", "itemize", ""),
            (
                "enumerate",
                "[nosep,leftmargin=1em]",
                "itemize",
                "[nosep,leftmargin=1em]",
            ),
            ("itemize", "[label=--, nosep]", "enumerate", "[nosep]"),
            ("itemize", "[label=--]", "description", "[label=--]"),
            ("itemize", "", "enumerate", ""),
        ] {
            let s = list(head, from);
            let el = element_at(&s, Some(0..s.len()), 5);
            assert_eq!(apply(&s, set(&s, &el, "env", to).unwrap()), list(kept, to));
        }
    }

    #[test]
    #[ignore = "bug A21: a list's options end at the first bracket of its label"]
    fn a_label_with_a_bracket_is_read_whole() {
        for label in ["(\\alph*)", "{[\\arabic*]}"] {
            let s = format!("\\begin{{enumerate}}[label={label}]\n\\item one\n\\end{{enumerate}}");
            let el = element_at(&s, Some(0..s.len()), s.find("one").unwrap());
            for (key, v, want) in [
                ("nosep", "true", s.replacen("]\n", ", nosep]\n", 1)),
                (
                    "env",
                    "itemize",
                    "\\begin{itemize}\n\\item one\n\\end{itemize}".into(),
                ),
            ] {
                assert_eq!(apply(&s, set(&s, &el, key, v).unwrap()), want);
            }
        }
    }
}
