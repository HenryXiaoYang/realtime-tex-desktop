// The settings of a table: its lines (a journal's, all, or none) and, when it is a float and not
// cells alone, its caption, its label and its place. Its rows and columns are in document/table.rs.
use super::caption::{CAPTIONS, caption_place, move_caption, set_cmd_arg, text_of};
use super::float::{SPANS, env_head, set_placement, set_span, spans, two_columns};
use super::{Change, Element, Field, Input, field};
use crate::document::classes::{self, Class};
use crate::document::{preamble, table};

pub(super) fn table_fields(src: &str, el: &Element) -> Vec<Field> {
    let mut out = vec![];
    if is_float(src, el) {
        out.push(field(
            "caption",
            "Caption",
            Input::Text,
            false,
            text_of(src, el, "caption"),
        ));
        if let Some(c) = caption_place(src, el) {
            let input = Input::Choice(CAPTIONS.to_vec());
            let now = if c.above { "above" } else { "below" };
            out.push(field(
                "caption_at",
                "Caption position",
                input,
                false,
                now.into(),
            ));
        }
        out.push(field(
            "label",
            "Label",
            Input::Text,
            false,
            text_of(src, el, "label"),
        ));
    }
    if let Some(t) = table::find(src, el.range.clone())
        && t.set_lines(src, "none", &classes::BOOKTABS).is_some()
    {
        let mut lines = table::LINES.to_vec();
        let now = lines_now(src, &t);
        if now.is_empty() {
            lines.insert(0, ("", "Its own"));
        }
        out.push(field(
            "lines",
            "Lines",
            Input::Choice(lines),
            false,
            now.into(),
        ));
    }
    if is_float(src, el) {
        let head = env_head(src, el);
        if let Some(span) = spans(src, el).filter(|s| *s == "both" || two_columns(src)) {
            let input = Input::Choice(SPANS.to_vec());
            out.push(field("span", "Across", input, false, span.into()));
        }
        let placement = head.and_then(|(_, o, _)| o);
        let placement = placement.map(|o| src[o].to_string()).unwrap_or_default();
        out.push(field(
            "placement",
            "Placement",
            Input::Text,
            false,
            placement,
        ));
    }
    out
}

pub(super) fn set_table(src: &str, el: &Element, key: &str, v: &str) -> Option<Change> {
    // a float whose head is not finished is left alone, and cells alone have but their lines
    if key != "lines" || is_float(src, el) {
        env_head(src, el).filter(|_| is_float(src, el))?;
    }
    match key {
        "lines" => {
            let t = table::find(src, el.range.clone())?;
            let class = lines_class(src, &t);
            if lines_now(src, &t) == v || !table::LINES.iter().any(|(l, _)| *l == v) {
                return None;
            }
            let journal = v == "journal";
            let mut changes = t.set_lines(src, v, &class.tables.rules)?;
            if let Some(env) = class.tables.within {
                match t.within(src, env) {
                    Some(around) if !journal => changes.extend(around.map(|range| table::Change {
                        range,
                        text: String::new(),
                    })),
                    None if journal => {
                        let all = t.whole(src)?;
                        let put = |at, text| table::Change {
                            range: at..at,
                            text,
                        };
                        changes.push(put(all.start, format!("\\begin{{{env}}}\n  ")));
                        changes.push(put(all.end, format!("\n  \\end{{{env}}}")));
                    }
                    _ => {}
                }
            }
            let from = changes.iter().map(|c| c.range.start).min()?;
            let to = changes.iter().map(|c| c.range.end).max()?;
            let left = src.len() - to;
            let new = table::apply(src, changes);
            Some(Change {
                range: from..to,
                text: new[from..new.len() - left].to_string(),
                packages: match journal {
                    true => class.table_packages().to_vec(),
                    false => vec![],
                },
            })
        }
        "caption_at" => move_caption(src, el, v == "above"),
        "span" => set_span(src, el, v),
        "caption" | "label" => set_cmd_arg(src, el, key, v),
        "placement" => set_placement(src, el, v),
        _ => None,
    }
}

/// Whether `el`, a table, is in a `table` with a caption, not cells alone.
fn is_float(src: &str, el: &Element) -> bool {
    src[el.range.clone()].starts_with("\\begin{table")
}

/// The class that a table's lines go by: the document's, or in a chapter, which does not name it,
/// what the table shows of it.
fn lines_class(src: &str, t: &table::Table) -> &'static Class {
    match t.within(src, "ruledtabular") {
        Some(_) => classes::named("revtex4-2"),
        None => classes::of(src),
    }
}

/// Which of `table::LINES` a table has.
fn lines_now(src: &str, t: &table::Table) -> &'static str {
    let Class { tables, .. } = lines_class(src, t);
    let now = t.lines(src, &tables.rules);
    // (the environment draws the outer ones)
    match (now, tables.within.map(|env| t.within(src, env).is_some())) {
        ("none", Some(true)) => "journal",
        // booktabs is a journal's in any class, and so is \hline where the class is not named
        ("", _) | ("journal", Some(false)) => {
            let chapter = preamble::class(src).is_none();
            let hline = chapter.then_some(&["\\hline"; 3]);
            let mut others = [&classes::BOOKTABS].into_iter().chain(hline);
            match others.any(|rules| t.lines(src, rules) == "journal") {
                true => "journal",
                false => "",
            }
        }
        _ => now,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Kind, element_at, fields, set,
        tests::{apply, value},
    };

    /// The Lines and the caption's place of a new table in each class: read as the class has them,
    /// changed and put back to the byte.
    #[test]
    fn a_new_tables_lines_and_caption_go_there_and_back() {
        use crate::document::{caret::mark_end, classes, insert};
        for (class, package) in [
            ("article", "booktabs"),
            ("IEEEtran", ""),
            ("revtex4-2", ""),
            ("acmart", "booktabs"),
        ] {
            for rows in [1, 3] {
                let new = insert::table(rows, 2, "tab:1", classes::named(class));
                let new = mark_end(&new).replace(crate::document::caret::MARK, "");
                let head = format!("\\documentclass{{{class}}}\n\\begin{{document}}\n");
                // (an empty first cell, as a change of the lines leaves it)
                let new = new.replace("     &", "    &");
                let doc = format!("{head}{new}\n\\end{{document}}\n");
                let el = |s: &str| {
                    let end = s.find("\\end{table}").unwrap() + "\\end{table}".len();
                    element_at(s, Some(head.len()..end), head.len())
                };
                let go = |s: &str, key: &str, v: &str| {
                    let c = set(s, &el(s), key, v).unwrap();
                    (c.packages.clone(), apply(s, c))
                };
                assert_eq!(value(&doc, &el(&doc), "lines"), "journal", "{class}");
                assert_eq!(value(&doc, &el(&doc), "caption_at"), "above", "{class}");
                assert_eq!(set(&doc, &el(&doc), "caption_at", "above"), None);
                for style in ["all", "none"] {
                    let (_, other) = go(&doc, "lines", style);
                    assert!(!other.contains("ruled"), "{other}");
                    assert_eq!(value(&other, &el(&other), "lines"), style, "{other}");
                    let (packages, back) = go(&other, "lines", "journal");
                    assert_eq!(back, doc, "{class} {style}");
                    assert_eq!(packages.join(""), package, "{class}");
                }
                let (_, below) = go(&doc, "caption_at", "below");
                assert_eq!(value(&below, &el(&below), "caption_at"), "below");
                let under = "\n  \\caption{Table}\n  \\label{tab:1}\n\\end{table}";
                assert!(below.contains(under), "{below}");
                assert!(!below.contains("medskip"), "{below}");
                assert_eq!(go(&below, "caption_at", "above").1, doc, "{class}");
            }
        }
        // lines read as they are: another class's own, and in a chapter, which names none
        let rows = |over: &str, mid: &str, under: &str| {
            format!(
                "\\begin{{table}}\n\\begin{{tabular}}{{l}}{over}\na \\\\{mid}\nb \\\\{under}\n\\end{{tabular}}\n\\end{{table}}"
            )
        };
        let hlines = rows("\\hline", "\\hline", "\\hline");
        let booktabs = rows("\\toprule", "\\midrule", "\\bottomrule");
        let ruled = rows("", "\\hline", "")
            .replace("\\begin{tabular}", "\\begin{ruledtabular}\\begin{tabular}")
            .replace("\\end{tabular}", "\\end{tabular}\\end{ruledtabular}");
        for (head, table, now) in [
            (
                "\\documentclass{IEEEtran}\n\\begin{document}\n",
                &booktabs,
                "journal",
            ),
            (
                "\\documentclass{revtex4-2}\n\\begin{document}\n",
                &booktabs,
                "journal",
            ),
            ("\\documentclass{article}\n\\begin{document}\n", &hlines, ""),
            ("", &hlines, "journal"),
            ("", &ruled, "journal"),
        ] {
            let s = format!("{head}{table}");
            let el = element_at(&s, Some(head.len()..s.len()), head.len());
            assert_eq!(value(&s, &el, "lines"), now, "{s}");
        }
        // a comment beside it takes nothing of the table with it
        let cells = "\\begin{tabular}{l}a\\end{tabular}";
        for (v, from, to) in [
            (
                "below",
                format!("% note\n\\caption{{A}}{cells}\n"),
                format!("% note\n{cells}\n  \\caption{{A}}\n"),
            ),
            (
                "below",
                format!("% note\n\\caption{{A}}\n{cells}\n"),
                format!("% note\n{cells}\n  \\caption{{A}}\n"),
            ),
            (
                "above",
                format!("{cells} % note\n\\caption{{A}}"),
                format!("  \\caption{{A}}\n  \\medskip\n{cells} % note\n"),
            ),
        ] {
            let table = |body: &str| format!("\\begin{{table}}\n{body}\\end{{table}}");
            let s = table(&from);
            let el = element_at(&s, Some(0..s.len()), 0);
            let moved = apply(&s, set(&s, &el, "caption_at", v).unwrap());
            assert_eq!(moved, table(&to));
        }
        // one in a box of its own, or with no table to go by, has no side to choose
        for body in [
            "\\parbox{3cm}{\\caption{A}}\\begin{tabular}{l}a\\end{tabular}",
            "\\begin{minipage}{3cm}\\caption{A}\\end{minipage}\\begin{tabular}{l}a\\end{tabular}",
            "\\caption{A}\\includegraphics{a}",
        ] {
            let s = format!("\\begin{{table}}\n{body}\n\\end{{table}}");
            let el = element_at(&s, Some(0..s.len()), 0);
            assert!(
                !fields(&s, &el).iter().any(|f| f.key == "caption_at"),
                "{s}"
            );
        }
    }

    #[test]
    fn a_table_without_a_float_has_lines_too() {
        let s = "\\begin{center}\n\\begin{tabular}{|l|}\n\\hline\na \\\\\n\\hline\nb \\\\\n\\hline\n\\end{tabular}\n\\end{center}";
        let el = element_at(s, Some(0..s.len()), 40);
        let got: Vec<_> = fields(s, &el)
            .into_iter()
            .map(|f| (f.key, f.value))
            .collect();
        assert_eq!(
            (el.kind, got),
            (Kind::Table, vec![("lines", "all".to_string())])
        );
        let c = set(s, &el, "lines", "journal").unwrap();
        assert_eq!(c.packages, ["booktabs"]);
        assert_eq!(
            apply(s, c),
            "\\begin{center}\n\\begin{tabular}{l}\n\\toprule\na \\\\\n\\midrule\nb \\\\\n\\bottomrule\n\\end{tabular}\n\\end{center}"
        );
        assert_eq!(set(s, &el, "caption", "x"), None);
    }
}
