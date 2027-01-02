// What a field of the sidebar takes: the values it can be set to, the unit a number alone gets, the
// step of an arrow key, and what to say of a value that will not do.
use super::document::geometry_opt;
use super::picture::{graphics, width_percent};
use super::{Element, Kind};
use crate::document::command::{find_cmd, opt_of};
use crate::document::format::SIZES;
use crate::document::{academic, caret, pagelayout, scan};

/// What field `key` may be set to from what was typed (`v`, trimmed); None: it cannot.
pub(super) fn checked(key: &str, v: &str) -> Option<String> {
    if v.is_empty() {
        return Some(String::new());
    }
    let number = |v: &str| v.parse::<f64>().is_ok_and(f64::is_finite);
    let ok = match key {
        // (`60\linewidth` is sixty lines wide: the percentage was meant)
        "width" => {
            number(v.trim_end_matches('%').trim())
                || is_length(v)
                    && width_percent(v).is_none_or(|p| p.parse::<f64>().is_ok_and(|p| p <= 500.0))
        }
        "scale" | "angle" => number(v),
        "crop_l" | "crop_b" | "crop_r" | "crop_t" => {
            v.parse::<f64>().is_ok_and(|n| (0.0..=90.0).contains(&n))
        }
        "page" | "start" => v.parse::<u32>().is_ok(),
        // (a number alone gets a unit)
        _ if LENGTHS.contains(&key) => number(v) || is_length(v),
        "trim" => {
            let parts: Vec<&str> = v.split_whitespace().collect();
            parts.len() == 4 && parts.iter().all(|p| number(p) || is_length(p))
        }
        // (H is no hint to LaTeX like the others: it stands alone)
        "placement" => v == "H" || v.chars().all(|c| "htbp!".contains(c)),
        "label" => academic::valid_key(v),
        "file" => !v.contains(['{', '}', '%', '#', '\\']),
        "caption" | "short" | "label-format" | "header" | "footer" | "title" | "author"
        | "date" => {
            return tex_text(v);
        }
        _ => true,
    };
    ok.then(|| v.to_string())
}

/// Why `value` cannot go into field `key` of an element of `kind`, for the sidebar to say; None
/// when it can.
pub fn hint(kind: Kind, key: &str, value: &str) -> Option<&'static str> {
    let key = if kind == Kind::List && key == "label" {
        "label-format"
    } else {
        key
    };
    checked(key, value.trim()).is_none().then_some(match key {
        "width" => "A percentage of the line, or a length like 6cm",
        "scale" | "angle" => "A number",
        "crop_l" | "crop_b" | "crop_r" | "crop_t" => {
            "A number from 0 to 90 (percent of the picture)"
        }
        "page" | "start" => "A whole number",
        _ if LENGTHS.contains(&key) => "A length like 2cm, 1in or 0.5\\textheight",
        "trim" => "Four lengths: left bottom right top",
        "placement" => "Letters from h t b p !, or H alone",
        "label" => "No \\ { } # % ~ $ & ^ or commas",
        "file" => "No { } % # or \\",
        _ => "Braces { } must pair up, and no \\ at the end",
    })
}

/// What an arrow key makes of the number or length `v` in field `key`: a step of what one sets it
/// by, up or down, or ten.
pub fn step(key: &str, v: &str, steps: f64) -> Option<String> {
    let v = v.trim();
    let end = v.find(|c: char| !(c.is_ascii_digit() || "+-.".contains(c)));
    let (number, unit) = v.split_at(end.unwrap_or(v.len()));
    let by = match (key, unit.trim()) {
        ("width", "" | "%") => 5.0,
        ("scale", "") => 0.1,
        ("angle" | "page" | "start", "") => 1.0,
        (_, "") if key.starts_with("crop_") => 1.0,
        (_, "cm") => 0.1,
        (_, "in") => 0.05,
        (_, "mm" | "pt" | "bp") => 1.0,
        (_, "em" | "ex") => 0.1,
        (_, u) if u.starts_with('\\') => 0.05,
        _ => return None,
    };
    let least = if matches!(key, "angle" | "parskip") {
        f64::MIN
    } else {
        0.0
    };
    let now = number.parse::<f64>().ok()?;
    let next = ((now + by * steps).max(least) * 1000.0).round() / 1000.0;
    let next = format!("{next}{unit}");
    checked(key, &next).filter(|_| next != v)
}

/// The fields that take a length.
const LENGTHS: [&str; 7] = [
    "height", "margin", "top", "bottom", "left", "right", "parskip",
];

/// `v` with the unit in use when it is a number for a field that takes a length: that of the
/// field, of another margin, or the paper's.
pub(super) fn with_unit(src: &str, el: &Element, key: &str, v: &str) -> String {
    if !LENGTHS.contains(&key) || v.parse::<f64>().is_err() {
        return v.into();
    }
    let unit = |v: String| {
        let at = v.find(|c: char| c.is_ascii_alphabetic() || c == '\\')?;
        Some(v[at..].to_string())
    };
    let used = match key {
        "height" => graphics(src, el)
            .and_then(|g| opt_of(src, &g, key))
            .flatten(),
        "parskip" => Some(pagelayout::parskip(src)),
        _ => [key, "margin", "left", "right", "top", "bottom"]
            .iter()
            .find_map(|k| geometry_opt(src, k)),
    };
    let american = || {
        let class = find_cmd(src, 0..src.len(), "documentclass").and_then(|c| c.opts);
        class.is_some_and(|o| {
            ["letterpaper", "legalpaper"]
                .iter()
                .any(|p| src[o.clone()].contains(p))
        })
    };
    let unit = used.and_then(unit).unwrap_or_else(|| match key {
        "parskip" => "pt".into(),
        "height" => "cm".into(),
        _ if american() => "in".into(),
        _ => "cm".into(),
    });
    format!("{v}{unit}")
}

/// A TeX length: `2cm`, `.5in`, `0.8\linewidth`, `\textwidth`.
fn is_length(s: &str) -> bool {
    let s = s.trim();
    let num_end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(s.len());
    let (num, unit) = s.split_at(num_end);
    let num_ok = num.is_empty() || num.parse::<f64>().is_ok();
    let unit = unit.trim();
    num_ok
        && ([
            "pt", "mm", "cm", "in", "em", "ex", "bp", "pc", "dd", "cc", "sp",
        ]
        .contains(&unit)
            && !num.is_empty()
            || unit.starts_with('\\')
                && unit.len() > 1
                && unit[1..].chars().all(|c| c.is_ascii_alphabetic()))
}

/// Text typed for TeX (a caption, a short title): its braces must balance; `%`, `#` and `&`
/// (which would end or break the argument) are escaped, and so are `$` when they do not pair
/// up and `_`/`^` outside a formula and what a command reads for itself (`\ref{fig:my_plot}`).
pub fn tex_text(v: &str) -> Option<String> {
    let escaped = |at: usize| (at - v[..at].trim_end_matches('\\').len()) % 2 == 1;
    // a backslash at the end would escape the brace that closes the argument
    if escaped(v.len()) {
        return None;
    }
    let dollars = v.match_indices('$').filter(|(at, _)| !escaped(*at));
    let paired = dollars.count() % 2 == 0;
    let mut out = String::new();
    let mut math = false;
    // where a formula or what a command reads for itself ends
    let mut own = 0;
    for (at, c) in v.char_indices() {
        let plain = !escaped(at);
        let text = plain && !math && at >= own;
        match c {
            '(' if !plain => own = v[at..].find("\\)").map_or(own, |n| at + n),
            '{' if text && !holds_text(v, at) => own = scan::group_close(v, at).unwrap_or(own),
            '[' if text && v[..at].ends_with("\\hyperref") => {
                own = scan::opts_close(v, at).unwrap_or(own)
            }
            '%' | '#' | '&' if plain => out.push('\\'),
            '$' if plain && paired => math = !math,
            '$' if plain => out.push('\\'),
            '_' | '^' if text => out.push('\\'),
            _ => {}
        }
        out.push(c);
        // \^ takes an argument: give it an empty one
        if c == '^' && text {
            out.push_str("{}");
        }
    }
    // (only now is a `%` typed no comment, which would hide a brace after it)
    scan::balanced(&out).then_some(out)
}

/// Whether the group opening at `open` of `tex` prints as text: one of no command, or the argument
/// of a command known to take text. (Any other may take a key, a formula or a file's name.)
fn holds_text(tex: &str, open: usize) -> bool {
    const TEXT: &[&str] = &[
        "text",
        "textnormal",
        "textsuperscript",
        "textsubscript",
        "mbox",
        "fbox",
        "makebox",
        "framebox",
        "parbox",
        "raisebox",
        "colorbox",
        "fcolorbox",
        "textcolor",
        "href",
        "hyperref",
        "hyperlink",
        "hypertarget",
        "footnote",
        "footnotetext",
        "thanks",
        "enquote",
        "textquote",
        "uwave",
        "ul",
        "st",
        "so",
        "MakeUppercase",
        "MakeLowercase",
        "uppercase",
        "lowercase",
        "texorpdfstring",
        "bf",
        "it",
        "em",
        "tt",
        "added",
        "deleted",
        "replaced",
        "todo",
    ];
    let (start, name) = caret::group_command(tex, open);
    let name = name.as_str();
    let text = caret::takes_one(name) || SIZES.contains(&name) || TEXT.contains(&name);
    // (a colour, a width or an address comes before the text)
    name.is_empty() || text && tex[start..open].matches('{').count() >= caret::extra_arguments(name)
}

#[cfg(test)]
mod tests {
    use super::super::{
        element_at, set,
        tests::{apply, value},
    };
    use super::*;

    #[test]
    fn a_number_alone_is_a_length() {
        let doc = |opts: &str| {
            format!("\\documentclass[{opts}]{{article}}\n\\begin{{document}}\nx\n\\end{{document}}")
        };
        for (opts, key, v, now) in [
            ("a4paper", "margin", "2", "2cm"),
            ("letterpaper", "left", "1.5", "1.5in"),
            ("", "parskip", "6", "6pt"),
            ("", "top", "30mm", "30mm"),
        ] {
            let s = doc(opts);
            let el = element_at(&s, None, 0);
            assert_eq!(hint(Kind::Document, key, v), None);
            let new = apply(&s, set(&s, &el, key, v).unwrap());
            assert_eq!(value(&new, &element_at(&new, None, 0), key), now);
        }
        for (key, v, steps, next) in [
            ("margin", "2cm", 1.0, Some("2.1cm")),
            ("margin", "1in", -1.0, Some("0.95in")),
            ("height", "0.5\\textheight", 1.0, Some("0.55\\textheight")),
            ("width", "80", 1.0, Some("85")),
            ("width", "2", -1.0, Some("0")),
            ("angle", "-1", -10.0, Some("-11")),
            ("caption", "2", 1.0, None),
            ("margin", "", 1.0, None),
        ] {
            assert_eq!(step(key, v, steps).as_deref(), next, "{key} {v}");
        }
    }

    #[test]
    fn what_cannot_go_in_stays_out() {
        let fig = "\\begin{figure}[h]\n  \\includegraphics[width=0.5\\linewidth]{a.png}\n  \\caption{A}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        // numbers and lengths
        assert_eq!(set(fig, &el, "width", "abc"), None);
        assert_eq!(set(fig, &el, "height", "Sweep text"), None);
        assert_eq!(set(fig, &el, "scale", "x"), None);
        assert_eq!(set(fig, &el, "trim", "1 2 3"), None);
        assert!(set(fig, &el, "trim", "1 2 3cm 4").is_some());
        assert!(apply(fig, set(fig, &el, "height", "2cm").unwrap()).contains("height=2cm"));
        assert!(
            apply(fig, set(fig, &el, "width", "33.3").unwrap()).contains("width=0.333\\linewidth")
        );
        assert_eq!(set(fig, &el, "placement", "here"), None);
        assert_eq!(set(fig, &el, "label", "a#b"), None);
        // TeX text: braces must balance; specials are escaped
        assert_eq!(set(fig, &el, "caption", "\\textbf{x"), None);
        assert_eq!(set(fig, &el, "caption", "50% \\textbf{x"), None);
        assert_eq!(tex_text("a\\\\% b").unwrap(), "a\\\\\\% b");
        // a backslash ending it would escape the brace that closes the caption
        assert_eq!(set(fig, &el, "caption", "ends with \\"), None);
        assert!(set(fig, &el, "caption", "a line\\\\ break").is_some());
        assert!(
            apply(
                fig,
                set(fig, &el, "caption", "50% & #1 {x} $y_2$ a_b").unwrap()
            )
            .contains("\\caption{50\\% \\& \\#1 {x} $y_2$ a\\_b}")
        );
    }

    #[test]
    fn a_caption_keeps_the_keys_in_it() {
        for (typed, want) in [
            ("a_b at $x_1^2$", "a\\_b at $x_1^2$"),
            (
                "As in \\ref{fig:my_plot}, after \\cite{smith_2020}",
                "As in \\ref{fig:my_plot}, after \\cite{smith_2020}",
            ),
            (
                "a_b \\citep[see][p.~5]{smith_2020,lee_21}",
                "a\\_b \\citep[see][p.~5]{smith_2020,lee_21}",
            ),
            ("a_b at \\(x_1^2\\)", "a\\_b at \\(x_1^2\\)"),
            (
                "\\ce{SO4^2-} and \\textbf{a_b}",
                "\\ce{SO4^2-} and \\textbf{a\\_b}",
            ),
            (
                "\\textcolor{my_red}{a_b}, \\hyperref[fig:a_b]{c_d}",
                "\\textcolor{my_red}{a\\_b}, \\hyperref[fig:a_b]{c\\_d}",
            ),
            (
                "\\fcolorbox{my_red}{my_blue}{a_b} \\parbox[t]{5cm}{a_b} \\href{u_v}{a_b}",
                "\\fcolorbox{my_red}{my_blue}{a\\_b} \\parbox[t]{5cm}{a\\_b} \\href{u_v}{a\\_b}",
            ),
        ] {
            assert_eq!(tex_text(typed).as_deref(), Some(want));
        }
    }

    #[test]
    fn a_caption_s_text_is_text_in_its_boxes_quotes_and_sizes_too() {
        for name in [
            "enquote",
            "enquote*",
            "fbox",
            "framebox[2cm]",
            "makebox[2cm][l]",
            "parbox{5cm}",
            "raisebox{2pt}",
            "mbox",
            "footnotesize",
            "em",
            "uwave",
            "MakeUppercase",
            "added[id=me]",
            "todo",
        ] {
            let typed = format!("a_b \\{name}{{c_d \\textbf{{e_f}} \\ref{{g_h}}}}");
            let want = format!("a\\_b \\{name}{{c\\_d \\textbf{{e\\_f}} \\ref{{g_h}}}}");
            assert_eq!(tex_text(&typed), Some(want));
        }
    }
}
