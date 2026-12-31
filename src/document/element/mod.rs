// The element the sidebar edits, apart from any UI: what is at the caret or selected (a figure,
// an image, a table, a heading, an equation, a list, else the document), its fields as the
// sidebar shows them (common first, then Advanced), their values read from the source, and the
// edit that sets one. Edits touch only the part of the source a field lives in (an
// \includegraphics option, the \caption, a [placement]), never the rest of what the user wrote.
// Each kind has a file with its fields, what sets them, and their tests.
mod caption;
mod document;
mod equation;
mod float;
mod heading;
mod list;
mod picture;
mod table;
mod value;
mod wrap;

use super::caret::{Item, item_at};
use super::scan;
use document::{document_fields, set_document};
use equation::{equation_fields, set_equation};
pub use float::places;
pub(super) use heading::heading_label;
use heading::{HEADINGS, heading_fields, set_heading};
pub(super) use list::list_as;
pub use list::{BULLETS, NUMBERS};
use list::{list_fields, set_list};
pub use picture::{image_angle, image_width_percent};
use picture::{picture_fields, set_picture};
use std::ops::Range;
use table::{set_table, table_fields};
use value::{checked, with_unit};
pub use value::{hint, step, tex_text};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Figure,
    Image,
    Table,
    Heading,
    Equation,
    List,
    Document,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Kind::Figure | Kind::Image => "Picture",
            Kind::Table => "Table",
            Kind::Heading => "Heading",
            Kind::Equation => "Formula",
            Kind::List => "List",
            Kind::Document => "Document",
        }
    }
}

/// How a field is edited.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Text,
    Number,
    Toggle,
    /// (value, label)
    Choice(Vec<(&'static str, &'static str)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub input: Input,
    pub advanced: bool,
    pub value: String,
}

/// The element at hand: its kind and its source.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub kind: Kind,
    pub range: Range<usize>,
}

/// A change to the source, with the packages it needs.
#[derive(Debug, PartialEq)]
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
    pub packages: Vec<&'static str>,
}

pub(super) fn change(range: Range<usize>, text: impl Into<String>) -> Option<Change> {
    Some(Change {
        range,
        text: text.into(),
        packages: vec![],
    })
}

/// The element for `block` (a block's source range), with the caret at `at`.
pub fn element_at(src: &str, block: Option<Range<usize>>, at: usize) -> Element {
    element_in(src, block, at, item_at(src, at))
}

/// `element_at`, with the list's `item` that `at` is in already known.
pub fn element_in(
    src: &str,
    block: Option<Range<usize>>,
    at: usize,
    item: Option<Item>,
) -> Element {
    let doc = Element {
        kind: Kind::Document,
        range: 0..src.len(),
    };
    // in a figure, a table or a formula inside a list's item: that
    if let Some(el) = item.as_ref().and_then(|it| inner_element(src, at, it)) {
        return el;
    }
    // in a list item: the list (the innermost one)
    if let Some(it) = item
        && block
            .as_ref()
            .is_none_or(|b| b.start <= it.list.start || it.list.contains(&b.start))
    {
        return Element {
            kind: Kind::List,
            range: it.list,
        };
    }
    let Some(b) = block else { return doc };
    let t = &src[b.clone()];
    let begins = |env: &str| t.starts_with(&format!("\\begin{{{env}"));
    let kind = if begins("figure") || begins("wrapfigure") {
        Kind::Figure
    } else if begins("table") {
        Kind::Table
    } else if t.starts_with("\\[")
        || t.starts_with("$$")
        || [
            "equation",
            "align",
            "gather",
            "multline",
            "eqnarray",
            "displaymath",
        ]
        .iter()
        .any(|e| begins(e))
    {
        Kind::Equation
    } else if HEADINGS.iter().any(|(h, _)| {
        t.strip_prefix('\\')
            .and_then(|r| r.strip_prefix(h))
            .is_some_and(|r| r.starts_with(['{', '*', '[']))
    }) {
        Kind::Heading
    } else if begins("itemize") || begins("enumerate") || begins("description") {
        Kind::List
    } else if (t.contains("\\includegraphics") || t.contains("\\adjincludegraphics"))
        && !t.contains("\\begin{tabular")
    {
        Kind::Image
    } else if t.contains("\\begin{tabular}") {
        Kind::Table
    } else {
        return doc;
    };
    Element { kind, range: b }
}

/// The figure, table or display formula `at` is in when it sits inside a list, in its item `it`.
fn inner_element(src: &str, at: usize, it: &Item) -> Option<Element> {
    let envs = scan::envs_at(&src[it.list.start..at], at);
    let env = envs.last()?;
    // a table's cells: the float around them, which has the caption
    let float = envs
        .iter()
        .rfind(|e| env == "tabular" && e.starts_with("table"));
    let env = float.unwrap_or(env);
    let kind = match env.trim_end_matches('*') {
        "figure" | "wrapfigure" => Kind::Figure,
        "table" | "tabular" => Kind::Table,
        "equation" | "align" | "gather" | "multline" | "displaymath" => Kind::Equation,
        _ => return None,
    };
    let begin = src[..at].rfind(&format!("\\begin{{{env}}}"))?;
    let close = format!("\\end{{{env}}}");
    let end = src[at..].find(&close)? + at + close.len();
    (begin > it.list.start).then_some(Element {
        kind,
        range: begin..end,
    })
}

/// The fields of `el`, with their values now.
pub fn fields(src: &str, el: &Element) -> Vec<Field> {
    match el.kind {
        Kind::Figure | Kind::Image => picture_fields(src, el),
        Kind::Table => table_fields(src, el),
        Kind::Heading => heading_fields(src, el),
        Kind::Equation => equation_fields(src, el),
        Kind::List => list_fields(src, el),
        Kind::Document => document_fields(src),
    }
}

/// Field `key`, with its value now.
fn field(
    key: &'static str,
    label: &'static str,
    input: Input,
    advanced: bool,
    value: String,
) -> Field {
    Field {
        key,
        label,
        input,
        advanced,
        value,
    }
}

/// The edit that gives field `key` of `el` the value `value` (empty: none / off), or None when
/// there is nothing to change or the value cannot go into the TeX.
pub fn set(src: &str, el: &Element, key: &str, value: &str) -> Option<Change> {
    let checked_key = if el.kind == Kind::List && key == "label" {
        "label-format"
    } else {
        key
    };
    let v = &checked(checked_key, value.trim())?;
    let v = &with_unit(src, el, key, v);
    let v = v.as_str();
    match el.kind {
        Kind::Figure | Kind::Image => set_picture(src, el, key, v),
        Kind::Table => set_table(src, el, key, v),
        Kind::Heading => set_heading(src, el, key, v),
        Kind::Equation => set_equation(src, el, key, v),
        Kind::List => set_list(src, el, key, v),
        Kind::Document => set_document(src, key, v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn apply(src: &str, c: Change) -> String {
        let mut s = src.to_string();
        s.replace_range(c.range, &c.text);
        s
    }

    pub(super) fn value(src: &str, el: &Element, key: &str) -> String {
        fields(src, el)
            .into_iter()
            .find(|f| f.key == key)
            .unwrap()
            .value
    }

    pub(super) const FIG: &str = "\\begin{figure}[h]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{cat.png}\n  \\caption{A cat}\n\\end{figure}";

    #[test]
    fn headings_equations_lists() {
        let h = "\\section{Intro}";
        let el = element_at(h, Some(0..h.len()), 3);
        assert_eq!(el.kind, Kind::Heading);
        assert_eq!(value(h, &el, "level"), "section");
        assert_eq!(
            apply(h, set(h, &el, "level", "subsection").unwrap()),
            "\\subsection{Intro}"
        );
        assert_eq!(
            apply(h, set(h, &el, "numbered", "false").unwrap()),
            "\\section*{Intro}"
        );
        assert_eq!(
            apply(h, set(h, &el, "short", "In").unwrap()),
            "\\section[In]{Intro}"
        );
        assert_eq!(
            apply(h, set(h, &el, "label", "sec:intro").unwrap()),
            "\\section{Intro}\\label{sec:intro}"
        );
        // its label is found after the title, inside the block too; non-ASCII after it is fine
        let h2 = "\\section{Intro}\\label{a}\n中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中中";
        let el2 = element_at(h2, Some(0..h2.len()), 0);
        let label = fields(h2, &el2)
            .into_iter()
            .find(|f| f.key == "label")
            .unwrap();
        assert_eq!(label.value, "a");
        // unnumbered: its [short title] goes, and none is offered
        let hs = "\\section[In]{Intro}";
        let els = element_at(hs, Some(0..hs.len()), 0);
        assert_eq!(
            apply(hs, set(hs, &els, "numbered", "false").unwrap()),
            "\\section*{Intro}"
        );
        let star = "\\section*{Intro}";
        let elx = element_at(star, Some(0..star.len()), 0);
        assert!(fields(star, &elx).iter().all(|f| f.key != "short"));
        assert_eq!(set(star, &elx, "short", "In"), None);
        let eq = "\\[ E = mc^2 \\]";
        let el = element_at(eq, Some(0..eq.len()), 0);
        assert_eq!(el.kind, Kind::Equation);
        assert_eq!(value(eq, &el, "numbered"), "false");
        assert_eq!(
            apply(eq, set(eq, &el, "numbered", "true").unwrap()),
            "\\begin{equation} E = mc^2 \\end{equation}"
        );
        let al = "\\begin{equation}\nx\n\\end{equation}";
        let el = element_at(al, Some(0..al.len()), 0);
        let c = set(al, &el, "env", "align").unwrap();
        assert_eq!(c.packages, vec!["amsmath"]);
        assert_eq!(apply(al, c), "\\begin{align}\nx\n\\end{align}");
        let l = "\\begin{itemize}\n  \\item a\n\\end{itemize}";
        let el = element_at(l, Some(0..l.len()), l.find('a').unwrap());
        assert_eq!(el.kind, Kind::List);
        assert_eq!(
            apply(l, set(l, &el, "env", "enumerate").unwrap()),
            "\\begin{enumerate}\n  \\item a\n\\end{enumerate}"
        );
        let c = set(l, &el, "nosep", "true").unwrap();
        assert_eq!(c.packages, vec!["enumitem"]);
        assert_eq!(
            apply(l, c),
            "\\begin{itemize}[nosep]\n  \\item a\n\\end{itemize}"
        );
    }

    #[test]
    fn the_odd_elements() {
        // wrapfigure: its arguments are not a placement
        let w = "\\begin{wrapfigure}{r}{0.4\\textwidth}\n  \\includegraphics{a}\n\\end{wrapfigure}";
        let el = element_at(w, Some(0..w.len()), 0);
        assert!(fields(w, &el).iter().all(|f| f.key != "placement"));
        let c = apply(w, set(w, &el, "align", "center").unwrap());
        assert!(
            c.starts_with("\\begin{wrapfigure}{r}{0.4\\textwidth}\n  \\centering"),
            "{c}"
        );
        // align's & keeps it from equation and gather
        let a = "\\begin{align}\n  x &= 1 \\\\\n  y &= 2\n\\end{align}";
        let el = element_at(a, Some(0..a.len()), 0);
        let env = fields(a, &el).into_iter().find(|f| f.key == "env").unwrap();
        let Input::Choice(opts) = env.input else {
            panic!()
        };
        assert_eq!(
            opts.iter().map(|(e, _)| *e).collect::<Vec<_>>(),
            vec!["align"]
        );
        assert_eq!(set(a, &el, "env", "equation"), None);
        // displaymath is unnumbered already
        let d = "\\begin{displaymath}\n  x\n\\end{displaymath}";
        let el = element_at(d, Some(0..d.len()), 0);
        assert_eq!(set(d, &el, "numbered", "false"), None);
        // equation* needs amsmath
        let e = "\\begin{equation}\n  x\n\\end{equation}";
        let el = element_at(e, Some(0..e.len()), 0);
        assert_eq!(
            set(e, &el, "numbered", "false").unwrap().packages,
            vec!["amsmath"]
        );
        // a label added before a caption still ends up after it
        let f = "\\begin{figure}\n  \\includegraphics{a}\n\\end{figure}";
        let el = element_at(f, Some(0..f.len()), 0);
        let f1 = apply(f, set(f, &el, "label", "fig:a").unwrap());
        let el = element_at(&f1, Some(0..f1.len()), 0);
        let f2 = apply(&f1, set(&f1, &el, "caption", "Cap").unwrap());
        assert!(
            f2.find("\\caption").unwrap() < f2.find("\\label").unwrap(),
            "{f2}"
        );
        assert!(
            f2.find("\\includegraphics").unwrap() < f2.find("\\caption").unwrap(),
            "{f2}"
        );
        // a list block with text after its \end
        let l = "\\begin{itemize}\n  \\item a\n\\end{itemize}\nAfter";
        let el = Element {
            kind: Kind::List,
            range: 0..l.len(),
        };
        assert_eq!(
            apply(l, set(l, &el, "env", "enumerate").unwrap()),
            "\\begin{enumerate}\n  \\item a\n\\end{enumerate}\nAfter"
        );
        // an equation in a list's item is the equation
        let li = "\\begin{itemize}\n  \\item see\n  \\begin{equation}\n    x\n  \\end{equation}\n\\end{itemize}";
        let at = li.find("x\n").unwrap();
        assert_eq!(element_at(li, Some(0..li.len()), at).kind, Kind::Equation);
    }
}
