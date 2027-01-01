// The settings of a picture, alone or in a figure: its file, its size (a width in percent of the
// line), its rotation, its crop on each side (in percent of the picture, which adjustbox does), and
// its alignment. How text goes around it is in wrap.rs, its place and its caption in float.rs and
// caption.rs.
use super::caption::{set_cmd_arg, text_of};
use super::float::{SPANS, env_head, set_placement, set_span, spans, two_columns};
use super::wrap::{set_wrap, wrap_side, wrappable};
use super::{Change, Element, Field, Input, Kind, change, field, fields};
use crate::document::command::{Cmd, edit_opts, find_cmd, opt_of, rewritten};
use std::ops::Range;

pub(super) fn picture_fields(src: &str, el: &Element) -> Vec<Field> {
    let g = graphics(src, el);
    let opt = |k: &str| {
        g.as_ref()
            .and_then(|g| opt_of(src, g, k))
            .map(|v| v.unwrap_or_else(|| "true".into()))
            .unwrap_or_default()
    };
    let width = opt("width");
    let width = width_percent(&width).unwrap_or(width);
    let file = g
        .as_ref()
        .and_then(|g| g.arg.clone())
        .map(|a| src[a].to_string())
        .unwrap_or_default();
    let align = if src[el.range.clone()].contains("\\raggedleft") {
        "right"
    } else if src[el.range.clone()].contains("\\raggedright") {
        "left"
    } else if src[el.range.clone()].contains("\\centering") {
        "center"
    } else {
        "left"
    };
    let mut out = vec![];
    if g.is_some() {
        out.push(field("file", "File", Input::Text, false, file));
        out.push(field(
            "width",
            "Width (% of line)",
            Input::Number,
            false,
            width,
        ));
    }
    let span = spans(src, el).filter(|s| *s == "both" || two_columns(src));
    if el.kind == Kind::Figure {
        if let Some(span) = span {
            let input = Input::Choice(SPANS.to_vec());
            out.push(field("span", "Across", input, false, span.into()));
        }
        out.push(field(
            "align",
            "Alignment",
            Input::Choice(vec![
                ("left", "Left"),
                ("center", "Center"),
                ("right", "Right"),
            ]),
            false,
            align.into(),
        ));
        out.push(field(
            "wrap",
            "Text around it",
            Input::Choice(if wrappable(src, el) || wrap_side(src, el) != "none" {
                vec![
                    ("none", "Above and below"),
                    ("right", "Wraps, picture on the right"),
                    ("left", "Wraps, picture on the left"),
                ]
            } else {
                vec![("none", "Above and below")]
            }),
            false,
            wrap_side(src, el).into(),
        ));
        out.push(field(
            "caption",
            "Caption",
            Input::Text,
            false,
            text_of(src, el, "caption"),
        ));
        out.push(field(
            "label",
            "Label",
            Input::Text,
            false,
            text_of(src, el, "label"),
        ));
    }
    out.extend([
        field("height", "Height", Input::Text, true, opt("height")),
        field("scale", "Scale", Input::Number, true, opt("scale")),
        field(
            "angle",
            "Rotation (degrees)",
            Input::Number,
            true,
            opt("angle"),
        ),
        field(
            "keepaspectratio",
            "Keep aspect ratio",
            Input::Toggle,
            true,
            opt("keepaspectratio"),
        ),
        field(
            "crop_l",
            "Crop left (% of the picture)",
            Input::Number,
            true,
            crop_value(src, el, 0),
        ),
        field(
            "crop_b",
            "Crop bottom (%)",
            Input::Number,
            true,
            crop_value(src, el, 1),
        ),
        field(
            "crop_r",
            "Crop right (%)",
            Input::Number,
            true,
            crop_value(src, el, 2),
        ),
        field(
            "crop_t",
            "Crop top (%)",
            Input::Number,
            true,
            crop_value(src, el, 3),
        ),
        field(
            "trim",
            "Trim (left bottom right top)",
            Input::Text,
            true,
            opt("trim"),
        ),
        field("clip", "Clip to the trim", Input::Toggle, true, opt("clip")),
        field("page", "PDF page", Input::Number, true, opt("page")),
    ]);
    if el.kind == Kind::Figure && !src[el.range.clone()].starts_with("\\begin{wrap") {
        let placement = env_head(src, el)
            .and_then(|(_, o, _)| o)
            .map(|o| src[o].to_string())
            .unwrap_or_default();
        let at = out.iter().position(|f| f.advanced).unwrap_or(out.len());
        out.insert(
            at,
            field("placement", "Placement", Input::Text, false, placement),
        );
    }
    out
}

pub(super) fn set_picture(src: &str, el: &Element, key: &str, v: &str) -> Option<Change> {
    // a float whose head is not finished is left alone
    if el.kind == Kind::Figure {
        env_head(src, el)?;
    }
    match key {
        "file" => {
            let g = graphics(src, el)?;
            change(g.arg?, v)
        }
        "width" => {
            let val = if v.is_empty() {
                None
            } else if let Ok(p) = v.trim_end_matches('%').trim().parse::<f64>() {
                // 33.3 is 0.333, not 0.33299999999999996, and 100 the line itself
                let part = Some(trim_zeros(p / 100.0)).filter(|p| p != "1");
                Some(format!("{}\\linewidth", part.unwrap_or_default()))
            } else {
                Some(v.to_string())
            };
            set_graphics_opt(src, el, "width", val)
        }
        "crop_l" | "crop_b" | "crop_r" | "crop_t" => set_crop(src, el, key, v),
        "keepaspectratio" | "clip" => {
            set_graphics_opt(src, el, key, (v == "true").then(String::new))
        }
        "height" | "scale" | "angle" | "trim" | "page" => {
            set_graphics_opt(src, el, key, (!v.is_empty()).then(|| v.to_string()))
        }
        // the rest is of the figure it is in
        _ if el.kind == Kind::Image => None,
        "wrap" => set_wrap(src, el, v),
        "align" => {
            let decl = match v {
                "center" => "\\centering",
                "right" => "\\raggedleft",
                _ => "\\raggedright",
            };
            let r = el.range.clone();
            for old in ["\\centering", "\\raggedleft", "\\raggedright"] {
                if let Some(i) = src[r.clone()].find(old) {
                    let at = r.start + i;
                    return change(at..at + old.len(), decl);
                }
            }
            let (_, _, end) = env_head(src, el)?;
            change(end..end, format!("\n  {decl}"))
        }
        "span" => set_span(src, el, v),
        "caption" | "label" => set_cmd_arg(src, el, key, v),
        "placement" => set_placement(src, el, v),
        _ => None,
    }
}

pub(super) fn graphics(src: &str, el: &Element) -> Option<Cmd> {
    graphics_in(src, el.range.clone())
}

/// The picture command in `r`: `\includegraphics`, or `\adjincludegraphics` (adjustbox's, which
/// a cropped picture uses), whichever comes first.
fn graphics_in(src: &str, r: Range<usize>) -> Option<Cmd> {
    let plain = find_cmd(src, r.clone(), "includegraphics");
    let adj = find_cmd(src, r, "adjincludegraphics");
    match (plain, adj) {
        (Some(a), Some(b)) => Some(if a.start <= b.start { a } else { b }),
        (a, b) => a.or(b),
    }
}

fn set_graphics_opt(src: &str, el: &Element, key: &str, value: Option<String>) -> Option<Change> {
    let g = graphics(src, el)?;
    edit_opts(src, g.opts, g.after_name, vec!["graphicx"], |opts| {
        let at = opts.iter().position(|(k, _)| k == key);
        match (at, value) {
            (Some(i), Some(v)) => opts[i].1 = (!v.is_empty()).then_some(v),
            (None, Some(v)) => opts.push((key.to_string(), (!v.is_empty()).then_some(v))),
            (Some(i), None) => {
                opts.remove(i);
            }
            (None, None) => {}
        }
    })
}

/// A width option as a percentage of the line: `0.8\linewidth` is 80.
pub(super) fn width_percent(v: &str) -> Option<String> {
    for unit in ["\\linewidth", "\\textwidth", "\\columnwidth"] {
        if let Some(f) = v.strip_suffix(unit) {
            let f: f64 = if f.trim().is_empty() {
                1.0
            } else {
                f.trim().parse().ok()?
            };
            return Some(format!("{}", (f * 100.0).round()));
        }
    }
    None
}

/// The width of the picture in figure `el` as a percent of the line, when that and a height size
/// it (no scale or trim, a width given as a part of the line, and a height that is not fitted
/// into a box with `keepaspectratio`). A turned picture (`angle`) has the width it is turned from.
pub fn image_width_percent(src: &str, el: &Element) -> Option<f64> {
    let fields = fields(src, el);
    let get = |k: &str| {
        fields
            .iter()
            .find(|f| f.key == k)
            .map_or("", |f| f.value.trim())
    };
    // (a crop of ours leaves the picture the width the source gives it; a trim in lengths does not)
    let cropped = crop_of(src, el).iter().any(|c| *c > 0.0);
    if !get("scale").is_empty() || (!get("trim").is_empty() && !cropped) {
        return None;
    }
    // (`keepaspectratio` with a height fits the picture in a box: its size is neither alone)
    if !get("height").is_empty()
        && fields
            .iter()
            .any(|f| f.key == "keepaspectratio" && f.value == "true")
    {
        return None;
    }
    get("width").parse::<f64>().ok().filter(|p| *p > 0.0)
}

/// The angle in degrees the picture in figure `el` is turned by, counter-clockwise as
/// `\includegraphics`'s `angle` takes it; 0 when it has none.
pub fn image_angle(src: &str, el: &Element) -> f64 {
    fields(src, el)
        .iter()
        .find(|f| f.key == "angle")
        .and_then(|f| f.value.trim().parse().ok())
        .unwrap_or(0.0)
}

/// The keys of the four crops, in the order `trim` takes them: left, bottom, right, top.
const CROPS: [&str; 4] = ["crop_l", "crop_b", "crop_r", "crop_t"];

/// The options `\includegraphics` has.
const GRAPHICX: [&str; 20] = [
    "width",
    "height",
    "totalheight",
    "keepaspectratio",
    "scale",
    "angle",
    "origin",
    "page",
    "pagebox",
    "viewport",
    "trim",
    "clip",
    "bb",
    "natwidth",
    "natheight",
    "draft",
    "final",
    "interpolate",
    "quiet",
    "type",
];

/// How much of the picture in `el` is cropped off each side, in percent (left, bottom, right,
/// top): the `trim={{0.1\width} …}` an `\adjincludegraphics` has, or one written without the
/// inner braces. Zeros for any other picture (a `trim` in lengths is the Trim field's).
fn crop_of(src: &str, el: &Element) -> [f64; 4] {
    let none = [0.0; 4];
    let Some(g) = graphics(src, el).filter(|g| src[g.start..].starts_with("\\adjincludegraphics"))
    else {
        return none;
    };
    let Some(Some(trim)) = opt_of(src, &g, "trim") else {
        return none;
    };
    let trim = trim.replace(['{', '}'], " ");
    let mut out = [0.0; 4];
    let parts: Vec<&str> = trim.split_whitespace().collect();
    if parts.len() != 4 {
        return none;
    }
    for (o, p) in out.iter_mut().zip(parts) {
        *o = match p.split_once('\\') {
            Some((n, unit)) if unit == "width" || unit == "height" => {
                let n = if n.is_empty() {
                    1.0
                } else {
                    n.parse::<f64>().unwrap_or(f64::NAN)
                };
                n * 100.0
            }
            None if p.parse::<f64>() == Ok(0.0) => 0.0,
            _ => return none,
        };
        if !o.is_finite() {
            return none;
        }
    }
    out
}

/// Crop `i` for the field: empty when nothing is cropped there.
fn crop_value(src: &str, el: &Element, i: usize) -> String {
    let c = crop_of(src, el)[i];
    if c > 0.0 {
        format!("{}", (c * 100.0).round() / 100.0)
    } else {
        String::new()
    }
}

/// A crop in percent as the fraction of the picture `trim` is given: `0.1`.
fn crop_fraction(percent: f64) -> String {
    trim_zeros(percent / 100.0)
}

/// One side of the picture cropped to `v` percent (empty: none), the other three kept: the
/// picture is `\adjincludegraphics` with `trim` and `clip` while anything is cropped, and
/// `\includegraphics` again when nothing is.
fn set_crop(src: &str, el: &Element, key: &str, v: &str) -> Option<Change> {
    let g = graphics(src, el)?;
    let mut crop = crop_of(src, el);
    let i = CROPS.iter().position(|k| *k == key)?;
    crop[i] = if v.is_empty() {
        0.0
    } else {
        // a share of the picture: not negative, not NaN, and some of it left
        v.parse::<f64>().ok().filter(|c| (0.0..=90.0).contains(c))?
    };
    // nothing would be left of the picture
    if crop[0] + crop[2] >= 100.0 || crop[1] + crop[3] >= 100.0 {
        return None;
    }
    let adj = src[g.start..].starts_with("\\adjincludegraphics");
    let cropped = crop.iter().any(|c| *c > 0.0);
    // a trim in lengths of the user's is theirs to keep until something is cropped
    if !cropped && !adj {
        return None;
    }
    let old = if adj {
        "adjincludegraphics"
    } else {
        "includegraphics"
    };
    // (\adjincludegraphics has no starred form: the star is the clip it is given)
    let star = if cropped {
        ""
    } else {
        &src[g.start + 1 + old.len()..g.after_name]
    };
    let mut own = false;
    let list = rewritten(g.opts.clone().map_or("", |o| &src[o]), |opts| {
        opts.retain(|(k, _)| k != "trim" && k != "clip");
        if cropped {
            let f = |p: f64| crop_fraction(p);
            // each in its own braces: TeX takes the space after `\width` as the end of the name,
            // and the four would run together
            opts.push((
                "trim".into(),
                Some(format!(
                    "{{{{{}\\width}} {{{}\\height}} {{{}\\width}} {{{}\\height}}}}",
                    f(crop[0]),
                    f(crop[1]),
                    f(crop[2]),
                    f(crop[3])
                )),
            ));
            opts.push(("clip".into(), None));
        }
        // (an option graphicx does not have is adjustbox's, and so is the command)
        own = opts.iter().any(|(k, _)| !GRAPHICX.contains(&k.as_str()));
    });
    let name = if cropped || own {
        "adjincludegraphics"
    } else {
        "includegraphics"
    };
    let list = if list.is_empty() {
        list
    } else {
        format!("[{list}]")
    };
    let text = format!("\\{name}{star}{list}");
    let range = g.start..g.opts.map_or(g.after_name, |o| o.end + 1);
    (src[range.clone()] != text).then_some(Change {
        range,
        text,
        packages: vec![if cropped { "adjustbox" } else { "graphicx" }],
    })
}

/// `0.3` for 0.3 and 0.30000000000000004.
pub(super) fn trim_zeros(f: f64) -> String {
    let f = format!("{f:.4}");
    f.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::super::{
        element_at, set,
        tests::{FIG, apply, value},
    };
    use super::*;

    #[test]
    fn a_figures_fields() {
        let el = element_at(FIG, Some(0..FIG.len()), 5);
        assert_eq!(el.kind, Kind::Figure);
        assert_eq!(value(FIG, &el, "width"), "80");
        assert_eq!(value(FIG, &el, "caption"), "A cat");
        assert_eq!(value(FIG, &el, "align"), "center");
        assert_eq!(value(FIG, &el, "placement"), "h");
        assert_eq!(value(FIG, &el, "file"), "cat.png");
        assert_eq!(value(FIG, &el, "label"), "");
    }

    #[test]
    fn setting_a_figures_fields_touches_only_their_part() {
        let el = element_at(FIG, Some(0..FIG.len()), 5);
        let s = apply(FIG, set(FIG, &el, "width", "50").unwrap());
        assert!(
            s.contains("\\includegraphics[width=0.5\\linewidth]{cat.png}"),
            "{s}"
        );
        let s = apply(FIG, set(FIG, &el, "angle", "90").unwrap());
        assert!(s.contains("[width=0.8\\linewidth, angle=90]"), "{s}");
        let s = apply(FIG, set(FIG, &el, "caption", "A dog").unwrap());
        assert!(s.contains("\\caption{A dog}"));
        let s = apply(FIG, set(FIG, &el, "label", "fig:cat").unwrap());
        assert!(s.contains("\\caption{A cat}\n  \\label{fig:cat}"), "{s}");
        let s = apply(FIG, set(FIG, &el, "align", "right").unwrap());
        assert!(s.contains("\\raggedleft") && !s.contains("\\centering"));
        let s = apply(FIG, set(FIG, &el, "placement", "tbp").unwrap());
        assert!(s.starts_with("\\begin{figure}[tbp]"));
        let s = apply(FIG, set(FIG, &el, "caption", "").unwrap());
        assert!(
            !s.contains("\\caption") && s.contains("cat.png}\n\\end{figure}"),
            "{s:?}"
        );
        let s = apply(FIG, set(FIG, &el, "keepaspectratio", "true").unwrap());
        assert!(s.contains("keepaspectratio]"));
    }

    #[test]
    fn a_width_of_dozens_of_lines_is_refused() {
        use super::super::hint;
        for ok in ["60.4", "1.2\\linewidth", "6cm"] {
            assert_eq!(hint(Kind::Figure, "width", ok), None, "{ok}");
        }
        assert!(hint(Kind::Figure, "width", "60.4\\linewidth").is_some());
    }

    #[test]
    fn a_figures_width_as_a_percent_of_the_line() {
        let fig = |opts: &str| {
            format!(
                "\\begin{{figure}}[h]\n\\centering\n\\includegraphics[{opts}]{{a.png}}\n\\caption{{A}}\n\\end{{figure}}"
            )
        };
        let pct = |opts: &str| {
            let f = fig(opts);
            let el = element_at(&f, Some(0..f.len()), 0);
            (el.kind, image_width_percent(&f, &el))
        };
        assert_eq!(pct("width=0.5\\linewidth"), (Kind::Figure, Some(50.0)));
        assert_eq!(pct("width=\\textwidth"), (Kind::Figure, Some(100.0)));
        assert_eq!(
            pct("width=6cm").1,
            None,
            "a length is not a part of the line"
        );
        assert_eq!(
            pct("width=0.5\\linewidth,angle=90").1,
            Some(50.0),
            "a turned picture keeps its width"
        );
        let turned = |opts: &str| {
            let f = fig(opts);
            let el = element_at(&f, Some(0..f.len()), 0);
            (image_width_percent(&f, &el), image_angle(&f, &el))
        };
        assert_eq!(turned("width=0.5\\linewidth,angle=30"), (Some(50.0), 30.0));
        assert_eq!(turned("width=0.5\\linewidth"), (Some(50.0), 0.0));
        assert_eq!(turned("width=0.5\\linewidth,angle=-45.5").1, -45.5);
        assert_eq!(turned("scale=2,angle=30").0, None);
        assert_eq!(pct("").1, None);
        // a stretched picture (width and height) is still sized by its width and height
        assert_eq!(pct("width=0.5\\linewidth,height=3cm").1, Some(50.0));
        assert_eq!(
            pct("width=0.5\\linewidth,height=3cm,keepaspectratio").1,
            None,
            "fitted in a box"
        );
    }

    #[test]
    fn a_picture_is_cropped_by_percent_and_uncropped() {
        let fig = "\\begin{figure}[h]\n  \\includegraphics[width=0.5\\linewidth]{a.png}\n  \\caption{A}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        assert_eq!(value(fig, &el, "crop_l"), "");
        let c = set(fig, &el, "crop_l", "10").unwrap();
        assert_eq!(c.packages, vec!["adjustbox"]);
        let s = apply(fig, c);
        assert!(
            s.contains("\\adjincludegraphics[width=0.5\\linewidth, trim={{0.1\\width} {0\\height} {0\\width} {0\\height}}, clip]{a.png}"),
            "{s}"
        );
        let el = element_at(&s, Some(0..s.len()), 0);
        assert_eq!(el.kind, Kind::Figure);
        assert_eq!(value(&s, &el, "crop_l"), "10");
        assert_eq!(value(&s, &el, "width"), "50");
        // the other sides add to it
        let s = apply(&s, set(&s, &el, "crop_t", "25.5").unwrap());
        assert!(
            s.contains("trim={{0.1\\width} {0\\height} {0\\width} {0.255\\height}}"),
            "{s}"
        );
        let el = element_at(&s, Some(0..s.len()), 0);
        assert_eq!(value(&s, &el, "crop_t"), "25.5");
        // the picture is still sized by its width alone
        assert_eq!(image_width_percent(&s, &el), Some(50.0));
        // a side taken out; and all of them: the plain command comes back
        let s = apply(&s, set(&s, &el, "crop_l", "").unwrap());
        assert!(
            s.contains("trim={{0\\width} {0\\height} {0\\width} {0.255\\height}}"),
            "{s}"
        );
        // (and an element that is not the text's any more is left alone)
        assert_eq!(set(&s, &el, "crop_t", ""), None);
        let el = element_at(&s, Some(0..s.len()), 0);
        let s = apply(&s, set(&s, &el, "crop_t", "").unwrap());
        assert_eq!(s, fig);
        // nothing left of the picture is refused; so is a crop that is not a number
        let el = element_at(fig, Some(0..fig.len()), 0);
        let s = apply(fig, set(fig, &el, "crop_l", "60").unwrap());
        let el = element_at(&s, Some(0..s.len()), 0);
        assert_eq!(set(&s, &el, "crop_r", "40"), None);
        assert_eq!(set(&s, &el, "crop_b", "x"), None);
        for bad in ["-5", "nan", "inf", "95"] {
            assert_eq!(set(&s, &el, "crop_b", bad), None, "{bad}");
        }
    }

    #[test]
    fn uncropping_keeps_adjustboxs_own_options() {
        let fig = "\\begin{figure}\n  \\adjincludegraphics[max width=5cm, trim={0.1\\width 0\\height 0\\width 0\\height}, clip]{a.png}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        let s = apply(fig, set(fig, &el, "crop_l", "").unwrap());
        assert!(
            s.contains("\\adjincludegraphics[max width=5cm]{a.png}"),
            "{s}"
        );
    }

    #[test]
    fn a_starred_picture_is_cropped_without_its_star() {
        let fig = "\\begin{figure}\n  \\includegraphics*[width=5cm]{a.png}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        let s = apply(fig, set(fig, &el, "crop_l", "10").unwrap());
        assert!(
            s.contains("\\adjincludegraphics[width=5cm, trim={{0.1\\width} {0\\height} {0\\width} {0\\height}}, clip]{a.png}"),
            "{s}"
        );
    }

    #[test]
    fn a_crop_written_without_inner_braces_is_read_and_rewritten() {
        // (what was written before: TeX runs those values together; the next edit braces them)
        let old = "\\begin{figure}\n  \\adjincludegraphics[trim={0.1\\width 0\\height 0\\width 0.255\\height}, clip]{a.png}\n\\end{figure}";
        let el = element_at(old, Some(0..old.len()), 0);
        assert_eq!(value(old, &el, "crop_l"), "10");
        assert_eq!(value(old, &el, "crop_t"), "25.5");
        let s = apply(old, set(old, &el, "crop_b", "5").unwrap());
        assert!(
            s.contains("trim={{0.1\\width} {0.05\\height} {0\\width} {0.255\\height}}"),
            "{s}"
        );
        let el = element_at(&s, Some(0..s.len()), 0);
        for (key, was) in [
            ("crop_l", "10"),
            ("crop_b", "5"),
            ("crop_r", ""),
            ("crop_t", "25.5"),
        ] {
            assert_eq!(value(&s, &el, key), was, "{key}");
        }
    }

    #[test]
    fn a_trim_in_lengths_is_left_alone() {
        let fig = "\\begin{figure}\n  \\includegraphics[trim=1cm 0 0 0, clip, width=5cm]{a.png}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        assert_eq!(value(fig, &el, "crop_l"), "");
        // setting no crop does not touch it
        assert_eq!(set(fig, &el, "crop_l", ""), None);
        // and a trim like that is not what the handles size from
        assert_eq!(image_width_percent(fig, &el), None);
    }

    /// A cropped picture is as big as what is left of it, by real TeX:
    /// `cargo test a_cropped_picture_measures_what_is_left -- --ignored`.
    #[test]
    #[ignore]
    fn a_cropped_picture_measures_what_is_left() {
        let dir = std::env::temp_dir().join(format!("rtd-crop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // (240 by 160 pixels at 72 to the inch: that many big points)
        let png = image::RgbaImage::from_pixel(240, 160, image::Rgba([9, 9, 9, 255]));
        png.save(dir.join("a.png")).unwrap();
        let (wide, high) = (240.0 * 72.27 / 72.0, 160.0 * 72.27 / 72.0);
        let crops: [[u32; 4]; 7] = [
            [30, 0, 0, 0],
            [0, 30, 0, 0],
            [0, 0, 30, 0],
            [0, 0, 0, 30],
            [20, 10, 5, 15],
            [60, 0, 0, 0],
            [0, 90, 0, 0],
        ];
        let mut body = String::new();
        let mut want = vec![];
        for width in [None, Some(4.0 * 72.27 / 2.54)] {
            for crop in crops {
                let opts = if width.is_some() { "[width=4cm]" } else { "" };
                let mut s =
                    format!("\\begin{{figure}}\n\\includegraphics{opts}{{a.png}}\n\\end{{figure}}");
                for (key, v) in CROPS.iter().zip(crop) {
                    if v > 0 {
                        let el = element_at(&s, Some(0..s.len()), 0);
                        s = apply(&s, set(&s, &el, key, &v.to_string()).unwrap());
                    }
                }
                let g = graphics_in(&s, 0..s.len()).unwrap();
                let picture = &s[g.start..g.end];
                body += &format!(
                    "\\setbox0=\\hbox{{{picture}}}\n\\typeout{{SIZE \\the\\wd0 \\space\\the\\ht0}}\n"
                );
                let part = |a: u32, b: u32| 1.0 - f64::from(a + b) / 100.0;
                let (w, h) = (wide * part(crop[0], crop[2]), high * part(crop[1], crop[3]));
                // a width the source gives is the width of what is left
                let by = width.map_or(1.0, |to| to / w);
                want.push((format!("{opts} {crop:?}"), w * by, h * by));
            }
        }
        std::fs::write(
            dir.join("m.tex"),
            format!("\\documentclass{{article}}\n\\usepackage{{graphicx,adjustbox}}\n\\begin{{document}}\n{body}\\end{{document}}\n"),
        )
        .unwrap();
        let out = std::process::Command::new("lualatex")
            .args(["-interaction=nonstopmode", "m.tex"])
            .current_dir(&dir)
            .env("PATH", crate::engine::tex_path())
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&out.stdout);
        let got: Vec<(f64, f64)> = log
            .lines()
            .filter_map(|l| l.strip_prefix("SIZE "))
            .map(|l| {
                let mut n = l
                    .split_whitespace()
                    .map(|v| v.trim_end_matches("pt").parse::<f64>().unwrap());
                (n.next().unwrap(), n.next().unwrap())
            })
            .collect();
        let mut wrong = vec![];
        for ((name, w, h), (gw, gh)) in want.iter().zip(&got) {
            if (w - gw).abs() > 0.5 || (h - gh).abs() > 0.5 {
                wrong.push(format!("{name}: {gw}x{gh}, not {w:.1}x{h:.1}"));
            }
        }
        let errors: Vec<&str> = log.lines().filter(|l| l.starts_with('!')).collect();
        assert!(
            errors.is_empty() && wrong.is_empty() && got.len() == want.len(),
            "{errors:?}\n{}",
            wrong.join("\n")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
