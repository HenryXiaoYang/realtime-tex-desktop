// The settings of the whole document: its class with the options, its title, and what the preamble
// says of the page. The margins are here; the rest of the page is in pagelayout.rs.
use super::{Change, Field, Input, change, field};
use crate::document::command::{edit_opts, find_cmd, parse_opts};
use crate::document::format::add_package;
use crate::document::{pagelayout, preamble};

pub(super) fn document_fields(src: &str) -> Vec<Field> {
    let class = src
        .find("\\documentclass")
        .and_then(|_| find_cmd(src, 0..src.len(), "documentclass"));
    let hf = pagelayout::head_foot(src);
    // (what a journal sets by itself is not known here, and not the document's to change)
    let journal = preamble::journal(src).is_some();
    let by_class = |mut choices: Vec<(&'static str, &'static str)>| {
        if journal {
            choices.insert(0, ("", "Set by the class"));
        }
        Input::Choice(choices)
    };
    let or_class = |default: &'static str| if journal { "" } else { default };
    let opts = class
        .as_ref()
        .and_then(|c| c.opts.clone())
        .map(|o| parse_opts(&src[o]))
        .unwrap_or_default();
    let has = |k: &str| opts.iter().any(|(o, _)| o == k);
    let size = ["10pt", "11pt", "12pt"]
        .into_iter()
        .find(|s| has(s))
        .unwrap_or(or_class("10pt"));
    let paper = ["a4paper", "letterpaper", "a5paper", "legalpaper"]
        .into_iter()
        .find(|s| has(s))
        .unwrap_or(or_class("letterpaper"));
    let side = |k: &str| geometry_opt(src, k).unwrap_or_default();
    let name = class
        .and_then(|c| c.arg)
        .map(|a| src[a].to_string())
        .unwrap_or_default();
    // LaTeX's own place for it says nothing of a journal's
    let number = match hf.number {
        "center" if journal && !preamble::loads(src, "fancyhdr") => "",
        n => n,
    };
    const NUMBERS: [(&str, &str); 4] = [
        ("center", "Bottom center"),
        ("right", "Bottom right"),
        ("headright", "Top right"),
        ("none", "None"),
    ];
    let mut out = vec![
        field(
            "class",
            "Class",
            Input::Choice(vec![
                ("article", "Article"),
                ("report", "Report"),
                ("book", "Book"),
                ("letter", "Letter"),
                ("beamer", "Slides (beamer)"),
            ]),
            false,
            name,
        ),
        field(
            "fontsize",
            "Font size",
            by_class(vec![
                ("10pt", "10 pt"),
                ("11pt", "11 pt"),
                ("12pt", "12 pt"),
            ]),
            false,
            size.into(),
        ),
        field(
            "paper",
            "Paper",
            by_class(vec![
                ("a4paper", "A4"),
                ("letterpaper", "Letter"),
                ("a5paper", "A5"),
                ("legalpaper", "Legal"),
            ]),
            false,
            paper.into(),
        ),
        field(
            "landscape",
            "Landscape",
            Input::Toggle,
            false,
            has("landscape").to_string(),
        ),
        field(
            "spacing",
            "Line spacing",
            Input::Choice(vec![
                (
                    "",
                    if journal {
                        "Set by the class"
                    } else {
                        "Single"
                    },
                ),
                ("onehalf", "1.5 lines"),
                ("double", "Double"),
            ]),
            false,
            pagelayout::spacing(src),
        ),
        field(
            "title",
            "Title",
            Input::Text,
            false,
            pagelayout::meta(src, "title"),
        ),
        field(
            "author",
            "Author",
            Input::Text,
            false,
            pagelayout::meta(src, "author"),
        ),
        field(
            "date",
            "Date (none for no date)",
            Input::Text,
            false,
            pagelayout::meta(src, "date"),
        ),
        field(
            "headings",
            "Headings",
            Input::Choice(vec![
                ("", "As the class sets them"),
                ("sans", "Sans-serif"),
                ("smallcaps", "Small capitals"),
                ("centered", "Centered"),
                ("sans-centered", "Sans-serif, centered"),
            ]),
            false,
            pagelayout::headings(src),
        ),
        field(
            "parskip",
            "Between paragraphs",
            Input::Text,
            false,
            pagelayout::parskip(src),
        ),
        field(
            "pagenumber",
            "Page number",
            match number {
                "" => by_class(NUMBERS.to_vec()),
                _ => Input::Choice(NUMBERS.to_vec()),
            },
            false,
            number.into(),
        ),
        field("header", "Header", Input::Text, false, hf.header),
        field("footer", "Footer", Input::Text, false, hf.footer),
        field(
            "margin",
            "All sides",
            Input::Text,
            false,
            geometry_opt(src, "margin").unwrap_or_default(),
        ),
        field("top", "Top", Input::Text, false, side("top")),
        field("bottom", "Bottom", Input::Text, false, side("bottom")),
        field("left", "Left", Input::Text, false, side("left")),
        field("right", "Right", Input::Text, false, side("right")),
        field(
            "twoside",
            "Two-sided",
            Input::Toggle,
            true,
            has("twoside").to_string(),
        ),
        field(
            "twocolumn",
            "Two columns",
            Input::Toggle,
            true,
            has("twocolumn").to_string(),
        ),
    ];
    let margins = preamble::sets_margins(src).is_none();
    // (a template's own class has no use for LaTeX's options, unless one is there already)
    let options = !journal || preamble::takes_options(src);
    out.retain(|f| match f.key {
        "margin" | "top" | "bottom" | "left" | "right" => margins,
        "fontsize" => options || !size.is_empty(),
        "paper" => options || !paper.is_empty(),
        "landscape" => !journal || has("landscape"),
        "twoside" => !journal || has("twoside") || has("oneside"),
        "twocolumn" => !journal || has("twocolumn") || has("onecolumn"),
        // (one field for several would change the last alone)
        "author" => pagelayout::authors(src) < 2,
        _ => true,
    });
    out
}

pub(super) fn set_document(src: &str, key: &str, v: &str) -> Option<Change> {
    match key {
        "class" => {
            let c = find_cmd(src, 0..src.len(), "documentclass")?;
            change(c.arg?, v)
        }
        "fontsize" | "paper" | "landscape" | "twoside" | "twocolumn" => {
            let c = find_cmd(src, 0..src.len(), "documentclass")?;
            let group: &[&str] = match key {
                "fontsize" => &["10pt", "11pt", "12pt"],
                "paper" => &["a4paper", "letterpaper", "a5paper", "legalpaper"],
                "landscape" => &["landscape"],
                "twoside" => &["twoside", "oneside"],
                _ => &["twocolumn", "onecolumn"],
            };
            edit_opts(src, c.opts, c.after_name, vec![], |opts| {
                opts.retain(|(k, _)| !group.contains(&k.as_str()));
                match key {
                    "landscape" | "twoside" | "twocolumn" if v == "true" => {
                        opts.push((key.to_string(), None))
                    }
                    "landscape" | "twoside" | "twocolumn" => {}
                    _ if v.is_empty() => {}
                    _ => opts.push((v.to_string(), None)),
                }
            })
        }
        "margin" | "top" | "bottom" | "left" | "right" => {
            if preamble::sets_margins(src).is_some() {
                return None;
            }
            set_geometry(src, key, v)
        }
        "spacing" => pagelayout::set_spacing(src, v),
        "headings" => pagelayout::set_headings(src, v),
        "title" | "author" | "date" => pagelayout::set_meta(src, key, v),
        "parskip" => pagelayout::set_parskip(src, v),
        "pagenumber" | "header" | "footer" => pagelayout::set_head_foot(src, key, v),
        _ => None,
    }
}

/// The value of option `key` of the `geometry` package, when the preamble loads it with one.
pub(super) fn geometry_opt(src: &str, key: &str) -> Option<String> {
    let begin = preamble::begin_document(src).unwrap_or(src.len());
    let mut from = 0;
    while let Some(c) = find_cmd(src, from..begin, "usepackage") {
        if c.arg
            .as_ref()
            .is_some_and(|a| src[a.clone()].trim() == "geometry")
        {
            let opts = parse_opts(&src[c.opts?]);
            return opts
                .into_iter()
                .find(|(k, _)| k == key)
                .and_then(|(_, v)| v);
        }
        from = c.end;
    }
    None
}

/// Option `key` (a margin, or one side's) of the `geometry` package made `v`: changing its option,
/// or adding the package when `v` is not empty.
fn set_geometry(src: &str, key: &str, v: &str) -> Option<Change> {
    let begin = preamble::begin_document(src)?;
    let mut from = 0;
    while let Some(c) = find_cmd(src, from..begin, "usepackage") {
        if c.arg
            .as_ref()
            .is_some_and(|a| src[a.clone()].trim() == "geometry")
        {
            return edit_opts(src, c.opts, c.after_name, vec![], |opts| {
                opts.retain(|(k, _)| k != key);
                // the margin of all sides before those of one, which it would set too
                let at = if key == "margin" { 0 } else { opts.len() };
                if !v.is_empty() {
                    opts.insert(at, (key.into(), Some(v.to_string())));
                }
            });
        }
        from = c.end;
    }
    if v.is_empty() {
        return None;
    }
    let (at, _) = add_package(src, "geometry")?;
    change(at..at, format!("\\usepackage[{key}={v}]{{geometry}}\n"))
}

#[cfg(test)]
mod tests {
    use super::super::{
        Kind, element_at, fields, set,
        tests::{apply, value},
    };

    #[test]
    fn the_document() {
        let d = "\\documentclass[12pt,a4paper]{article}\n\\usepackage{amsmath}\n\\begin{document}\nx\n\\end{document}";
        let el = element_at(d, None, 0);
        assert_eq!(el.kind, Kind::Document);
        assert_eq!(value(d, &el, "fontsize"), "12pt");
        assert_eq!(value(d, &el, "paper"), "a4paper");
        assert_eq!(value(d, &el, "class"), "article");
        let s = apply(d, set(d, &el, "fontsize", "11pt").unwrap());
        assert!(
            s.starts_with("\\documentclass[a4paper, 11pt]{article}"),
            "{s}"
        );
        let s = apply(d, set(d, &el, "margin", "2cm").unwrap());
        assert!(
            s.contains("\\usepackage{amsmath}\n\\usepackage[margin=2cm]{geometry}\n"),
            "{s}"
        );
        let s2 = apply(
            &s,
            set(&s, &element_at(&s, None, 0), "margin", "1in").unwrap(),
        );
        assert!(s2.contains("\\usepackage[margin=1in]{geometry}"));
        assert_eq!(value(&s2, &element_at(&s2, None, 0), "margin"), "1in");
    }

    #[test]
    fn a_class_toggled_off_in_a_comment_is_not_the_class() {
        let d = "%\\documentclass[12pt]{report}\n\\documentclass[a4paper]{article}\n\\begin{document}\nx\n\\end{document}";
        let el = element_at(d, None, 0);
        assert_eq!(el.kind, Kind::Document);
        assert_eq!(value(d, &el, "class"), "article");
        assert_eq!(value(d, &el, "fontsize"), "10pt");
        let s = apply(d, set(d, &el, "fontsize", "11pt").unwrap());
        assert!(
            s.starts_with(
                "%\\documentclass[12pt]{report}\n\\documentclass[a4paper, 11pt]{article}"
            ),
            "{s}"
        );
        assert!(!crate::document::format::heading_levels(d).contains(&"chapter"));
    }

    #[test]
    fn custom_documentclass_omits_unsupported_class_options() {
        let custom =
            "\\documentclass{mcmthesis}\n\\title{MCM}\n\\begin{document}\nx\n\\end{document}";
        let fs = fields(custom, &element_at(custom, None, 0));
        let keys: Vec<&str> = fs.iter().map(|f| f.key).collect();
        assert_eq!(fs[0].value, "mcmthesis");
        for unsupported in ["fontsize", "paper", "landscape", "twoside", "twocolumn"] {
            assert!(
                !keys.contains(&unsupported),
                "unexpected {unsupported} in {keys:?}"
            );
        }
        // (such a class loads geometry with options of its own: a second time is an error)
        assert!(keys.contains(&"title") && !keys.contains(&"margin"));

        let with_opt = "\\documentclass[12pt]{mcmthesis}\n\\begin{document}\nx\n\\end{document}";
        let fs2 = fields(with_opt, &element_at(with_opt, None, 0));
        assert_eq!(
            fs2.iter()
                .find(|f| f.key == "fontsize")
                .map(|f| f.value.as_str()),
            Some("12pt")
        );
    }

    #[test]
    fn a_journal_sets_its_page_by_itself() {
        let doc = |class: &str, front: &str| {
            format!(
                "\\documentclass{class}\n\\begin{{document}}\n{front}\\maketitle\nx\n\\end{{document}}"
            )
        };
        let front = "\\title{Heat}\n\\author{A}\n\\author{B}\n";
        let s = doc("[conference]{IEEEtran}", front);
        let el = element_at(&s, None, 0);
        for key in ["margin", "top", "landscape", "twocolumn", "author"] {
            assert!(!fields(&s, &el).iter().any(|f| f.key == key), "{key}");
        }
        for (key, now) in [
            ("fontsize", ""),
            ("paper", ""),
            ("pagenumber", ""),
            ("title", "Heat"),
        ] {
            assert_eq!(value(&s, &el, key), now, "{key}");
        }
        assert_eq!(set(&s, &el, "margin", "2cm"), None);
        // the title where it is, not another in the preamble
        let c = set(&s, &el, "title", "Cold").unwrap();
        assert_eq!(apply(&s, c), s.replace("Heat", "Cold"));
        // its own geometry is its own
        let g = s.replace(
            "\\begin{doc",
            "\\usepackage[margin=1in]{geometry}\n\\begin{doc",
        );
        assert_eq!(value(&g, &el, "margin"), "1in");
        let c = set(&g, &el, "margin", "2").unwrap();
        assert_eq!(apply(&g, c), g.replace("1in", "2in"));
    }

    #[test]
    fn the_margin_of_all_sides_leaves_those_of_one() {
        let doc = |opts: &str| {
            format!(
                "\\documentclass{{report}}\n\\usepackage[{opts}]{{geometry}}\n\\begin{{document}}\nx\n\\end{{document}}"
            )
        };
        for (was, key, v, now) in [
            (
                "a4paper, left=3cm",
                "margin",
                "1in",
                "margin=1in, a4paper, left=3cm",
            ),
            (
                "margin=2cm, left=3cm",
                "margin",
                "1in",
                "margin=1in, left=3cm",
            ),
            ("margin=1in", "left", "3cm", "margin=1in, left=3cm"),
        ] {
            let s = doc(was);
            let el = element_at(&s, None, 0);
            assert_eq!(apply(&s, set(&s, &el, key, v).unwrap()), doc(now));
        }
    }
}
