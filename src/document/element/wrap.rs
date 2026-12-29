// The text around a figure: a `wrapfigure` on one side, made from a `figure` and turned back into
// the figure it was, with the picture the size it was where that leaves the text room.
use super::float::env_head;
use super::picture::{graphics, trim_zeros};
use super::{Change, Element, change};
use crate::document::command::opt_value;
use crate::document::preamble;
use crate::document::scan::group_close;
use std::ops::Range;

/// Which side of the text a figure sits on: "none" for a plain `figure`, else the side its
/// `wrapfigure` takes (`r`, `R`, `o`, `O` the right, `l`, `L`, `i`, `I` the left).
pub(super) fn wrap_side(src: &str, el: &Element) -> &'static str {
    match wrap_head(src, el) {
        Some((side, _)) => match src.as_bytes()[side].to_ascii_lowercase() {
            b'l' | b'i' => "left",
            _ => "right",
        },
        None => "none",
    }
}

/// Where the side letter of a `wrapfigure`'s `{r}` is, and where its head ends.
fn wrap_head(src: &str, el: &Element) -> Option<(usize, usize)> {
    let t = &src[el.range.clone()];
    let name = "\\begin{wrapfigure}";
    if !t.starts_with(name) {
        return None;
    }
    let mut at = el.range.start + name.len();
    if src[at..].starts_with('[') {
        at = src[at..].find(']').map(|e| at + e + 1)?;
    }
    let side = at + 1;
    let (_, _, end) = env_head(src, el)?;
    (src[at..].starts_with('{') && side < end).then_some((side, end))
}

/// Whether text can go around figure `el`: it has no more than one picture, and not in parts.
pub(super) fn wrappable(src: &str, el: &Element) -> bool {
    let body = &src[el.range.clone()];
    let pictures = body.matches("includegraphics").count();
    let parts = [
        "{subfigure}",
        "{minipage}",
        "\\subfloat",
        "\\subcaptionbox",
        "{tabular",
    ];
    pictures <= 1 && !parts.iter().any(|p| body.contains(p))
}

/// What a figure was before it was wrapped, kept in a comment at the end of the `wrapfigure`'s
/// head: `% figure[tbp] 0.8\linewidth`, or `% figure[tbp] fit`.
const WRAPPED: &str = "% figure";
/// In the note: the picture was put in FIT.
const FITTED: &str = "fit";
/// What keeps a picture whose size is not a share of the line inside the wrap.
const FIT: &str = "\\adjustbox{max width=\\linewidth}{";

/// What a wrapped figure's note says it was.
#[derive(Clone, Copy)]
pub(super) struct Note<'a> {
    /// `[tbp]`, or "" for none.
    placement: &'a str,
    /// The width of its picture, when it was too wide to keep, or FITTED.
    width: Option<&'a str>,
    /// Its head's line went on: the line end after the note is the note's (`% figure[!ht]%`).
    went_on: bool,
}

/// The note at the start of `s`; None when none is there (a comment of the user's is not one).
pub(super) fn wrapped(s: &str) -> Option<Note<'_>> {
    let was = s.split('\n').next()?.strip_prefix(WRAPPED)?;
    let (was, went_on) = match was.strip_suffix('%') {
        Some(w) => (w, true),
        None => (was, false),
    };
    let (placement, width) = match was.split_once(' ') {
        Some((p, w)) => (p, Some(w)),
        None => (was, None),
    };
    let fine = (placement.is_empty() || placement.starts_with('[') && placement.ends_with(']'))
        && width.is_none_or(|w| w == FITTED || share(w).is_some());
    fine.then_some(Note {
        placement,
        width,
        went_on,
    })
}

/// The most of the line a wrapped picture takes: more leaves the text no room beside it.
const WRAP_MOST: f64 = 0.6;
/// The same for a picture as wide as a length, which is about that much of a line.
const WRAP_MOST_MM: f32 = 70.0;

/// A figure as a `wrapfigure` on a side, or back as a plain figure. The picture stays the size
/// it is where that leaves the text room: a share of the line becomes the wrap's width, which it
/// then fills; what is wider, or not known, is kept inside the wrap. It is given back its size,
/// and the rest of its command is the user's.
pub(super) fn set_wrap(src: &str, el: &Element, v: &str) -> Option<Change> {
    let letter = match v {
        "right" => "r",
        "left" => "l",
        _ => "",
    };
    if v == wrap_side(src, el) {
        return None;
    }
    let r = el.range.clone();
    let g = graphics(src, el);
    let width = g
        .as_ref()
        .and_then(|g| opt_value(src, g.opts.clone()?, "width"));
    // the figure's body from `from` on, with the edits made (in order)
    let body = |from: usize, end: &str, edits: Vec<(Range<usize>, String)>| {
        let mut body = src.get(from..r.end)?.strip_suffix(end)?.to_string();
        for (at, text) in edits.into_iter().rev() {
            body.replace_range(at.start - from..at.end - from, &text);
        }
        Some(body)
    };
    if let Some((side, head_end)) = wrap_head(src, el) {
        if !letter.is_empty() {
            return change(side..side + 1, letter);
        }
        let open = src[side..].find('{').map(|i| side + i)?;
        let close = group_close(src, open)?;
        // (a head that is not finished has no width)
        let note = wrapped(src.get(close + 1..head_end)?);
        let mut edits = vec![];
        if note.and_then(|n| n.width) == Some(FITTED)
            && let Some(g) =
                g.filter(|g| src[..g.start].ends_with(FIT) && src[g.end..].starts_with('}'))
        {
            edits.push((g.start - FIT.len()..g.start, String::new()));
            edits.push((g.end..g.end + 1, String::new()));
        }
        if let Some(at) = width
            && let Some((n, _)) = share(&src[at.clone()])
        {
            // a share of the wrap's width is that share of the width the wrap has
            let was = match note
                .and_then(|n| n.width)
                .filter(|w| n == 1.0 && *w != FITTED)
            {
                Some(full) => Some(full.to_string()),
                None => times(&src[open + 1..close], n),
            };
            edits.extend(was.map(|w| (at, w)));
        }
        edits.sort_by_key(|e| e.0.start);
        // (past the text when that ends there)
        let from = head_end + usize::from(note.is_some_and(|n| n.went_on));
        let body = body(from, "\\end{wrapfigure}", edits)?;
        let placement = note.map_or("[h]", |n| n.placement);
        return change(
            r.clone(),
            format!("\\begin{{figure}}{placement}{body}\\end{{figure}}"),
        );
    }
    if letter.is_empty() || !src[r.clone()].starts_with("\\begin{figure}") || !wrappable(src, el) {
        return None;
    }
    let (_, opts, head_end) = env_head(src, el)?;
    let mut edits = vec![];
    let mut kept = String::new();
    let mut packages = vec!["wrapfig"];
    let part = width.clone().and_then(|w| share(&src[w]));
    let length = width.clone().map(|w| src[w].to_string());
    let wide = match (part, width, length) {
        (Some((n, unit)), Some(at), Some(w)) if n > 0.0 => {
            if n > WRAP_MOST {
                kept = format!(" {w}");
            }
            edits.push((at, "\\linewidth".to_string()));
            format!("{}{unit}", trim_zeros(n.min(WRAP_MOST)))
        }
        (_, _, Some(w)) if preamble::length_mm(&w).is_some_and(|l| l <= WRAP_MOST_MM) => w,
        (_, _, w) => {
            if let Some(g) = g {
                edits.push((g.start..g.start, FIT.to_string()));
                edits.push((g.end..g.end, "}".to_string()));
                kept = format!(" {FITTED}");
                packages.push("adjustbox");
            }
            w.map_or("0.4\\textwidth".into(), |_| {
                format!("{WRAP_MOST}\\linewidth")
            })
        }
    };
    let body = body(head_end, "\\end{figure}", edits)?;
    let was = opts.map_or(String::new(), |o| format!("[{}]", &src[o]));
    // (the note is a comment, which ends its line: where the head's went on, it says so)
    let nl = if body.starts_with('\n') { "" } else { "%\n" };
    Some(Change {
        range: r.clone(),
        text: format!(
            "\\begin{{wrapfigure}}{{{letter}}}{{{wide}}}{WRAPPED}{was}{kept}{nl}{body}\\end{{wrapfigure}}"
        ),
        packages,
    })
}

/// A width that is a share of a line as the share and its unit: `0.8\linewidth`.
fn share(v: &str) -> Option<(f64, &str)> {
    let v = v.trim();
    let (n, unit) = v.split_at(v.find('\\')?);
    let n = if n.trim().is_empty() {
        1.0
    } else {
        n.trim().parse().ok()?
    };
    ["\\linewidth", "\\textwidth", "\\columnwidth"]
        .contains(&unit)
        .then_some((n, unit))
}

/// Length `v` times `by`: `0.3\linewidth` halved is `0.15\linewidth`.
fn times(v: &str, by: f64) -> Option<String> {
    let v = v.trim();
    let (n, unit) = v.split_at(v.find(|c: char| !(c.is_ascii_digit() || c == '.'))?);
    let n: f64 = if n.is_empty() { 1.0 } else { n.parse().ok()? };
    Some(format!("{}{unit}", trim_zeros(n * by)))
}

#[cfg(test)]
mod tests {
    use super::super::{
        Input, element_at, fields, set,
        tests::{apply, value},
    };

    #[test]
    fn a_figure_wraps_the_text_and_stops() {
        let fig = "\\begin{figure}[tbp]\n  \\includegraphics[width=0.3\\linewidth, height=2cm]{a}\n  \\caption{A}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        assert_eq!(value(fig, &el, "wrap"), "none");
        let c = set(fig, &el, "wrap", "right").unwrap();
        assert_eq!(c.packages, vec!["wrapfig"]);
        // the picture fills a wrap as wide as it was: it keeps its size
        let w = apply(fig, c);
        assert!(
            w.starts_with("\\begin{wrapfigure}{r}{0.3\\linewidth}% figure[tbp]\n  \\includegraphics[width=\\linewidth, height=2cm]"),
            "{w}"
        );
        assert!(w.ends_with("\\end{wrapfigure}"), "{w}");
        let el = element_at(&w, Some(0..w.len()), 0);
        assert_eq!(value(&w, &el, "wrap"), "right");
        // the other side changes only the letter
        let l = apply(&w, set(&w, &el, "wrap", "left").unwrap());
        assert_eq!(l, w.replace("{r}", "{l}"));
        // nothing to do when it is already so
        let el = element_at(&l, Some(0..l.len()), 0);
        assert_eq!(set(&l, &el, "wrap", "left"), None);
        // and back to the figure it was
        assert_eq!(apply(&l, set(&l, &el, "wrap", "none").unwrap()), fig);
        // a line put in the head does not lose what the figure was
        let a = apply(&l, set(&l, &el, "align", "center").unwrap());
        let el = element_at(&a, Some(0..a.len()), 0);
        let b = apply(&a, set(&a, &el, "wrap", "none").unwrap());
        assert!(
            b.starts_with("\\begin{figure}[tbp]\n  \\centering\n"),
            "{b}"
        );
    }

    #[test]
    fn a_wrapped_picture_keeps_its_size() {
        let wrap = |opts: &str, head: &str| {
            let fig =
                format!("\\begin{{figure}}{head}\\includegraphics{opts}{{a}}\n\\end{{figure}}");
            let el = element_at(&fig, Some(0..fig.len()), 0);
            let w = apply(&fig, set(&fig, &el, "wrap", "left").unwrap());
            let el = element_at(&w, Some(0..w.len()), 0);
            let back = apply(&w, set(&w, &el, "wrap", "none").unwrap());
            (w, back, fig)
        };
        // no placement, the picture on the same line
        let (w, back, _) = wrap("[width=0.5\\textwidth]", "");
        assert_eq!(
            w,
            "\\begin{wrapfigure}{l}{0.5\\textwidth}% figure%\n\\includegraphics[width=\\linewidth]{a}\n\\end{wrapfigure}"
        );
        assert_eq!(
            back,
            "\\begin{figure}\\includegraphics[width=0.5\\textwidth]{a}\n\\end{figure}"
        );
        for head in [
            "[!ht]%\n",
            "[!ht] % note\n  ",
            "% figure\n",
            "[t]\\centering\n",
        ] {
            for opts in [
                "[width=0.3\\linewidth]",
                "[scale=2]",
                "[width=0.8\\linewidth]",
            ] {
                let (w, back, fig) = wrap(opts, head);
                assert_eq!(back, fig, "{w}");
            }
        }
        // a length is the wrap's too
        let (w, back, fig) = wrap("[width=6cm]", "[b]\n");
        assert!(w.contains("{6cm}% figure[b]\n\\includegraphics[width=6cm]"));
        assert_eq!(back, fig);
        // too wide to leave the text room: as wide as leaves it some, and given back
        let (w, back, fig) = wrap("[width=0.8\\linewidth]", "\n");
        assert!(
            w.contains("{0.6\\linewidth}% figure 0.8\\linewidth\n")
                && w.contains("[width=\\linewidth]"),
            "{w}"
        );
        assert_eq!(back, fig);
        let (w, back, fig) = wrap("[width=0.8\\textwidth]", "[tbp]\n");
        assert!(
            w.contains("{0.6\\textwidth}% figure[tbp] 0.8\\textwidth\n"),
            "{w}"
        );
        assert_eq!(back, fig);
        // a size that is not a share of the line is kept inside the wrap, and given back
        for (opts, want) in [
            ("[width=15cm]", "{0.6\\linewidth}% figure fit\n"),
            ("[scale=0.5]", "{0.4\\textwidth}% figure fit\n"),
            ("", "{0.4\\textwidth}% figure fit\n"),
            ("[height=3cm]", "{0.4\\textwidth}% figure fit\n"),
            // with all of it the user's own
            ("[max width=\\textwidth]", "% figure fit\n"),
            ("*[scale=2]", "% figure fit\n"),
            (
                "[scale=2,% as it was\n  angle=3 % turned\n]",
                "% figure fit\n",
            ),
        ] {
            let (w, back, fig) = wrap(opts, "\n");
            assert!(w.contains(want), "{w}");
            let inner =
                format!("\\adjustbox{{max width=\\linewidth}}{{\\includegraphics{opts}{{a}}}}");
            assert!(w.contains(&inner), "{w}");
            assert_eq!(back, fig);
        }
        for opts in [
            "[width=0.8\\linewidth, max width=5cm]",
            "*[width=0.5\\linewidth,clip]",
            "[% wide\n  angle=3,% turned\n  width = 0.8\\linewidth % most\n]",
        ] {
            let (w, back, fig) = wrap(opts, "[t]\n");
            let now = opts
                .replace("0.8\\linewidth", "\\linewidth")
                .replace("0.5\\linewidth", "\\linewidth");
            assert!(w.contains(&format!("\\includegraphics{now}{{a}}")), "{w}");
            assert_eq!(back, fig);
        }
        // a share of the line given it while it is wrapped is one of the wrap's
        for (now, then) in [
            ("0.5\\linewidth", "0.2\\textwidth"),
            ("\\linewidth", "0.4\\textwidth"),
        ] {
            let (w, ..) = wrap("[scale=2]", "\n");
            let w = w.replace("[scale=2]", &format!("[scale=2, width={now}]"));
            let el = element_at(&w, Some(0..w.len()), 0);
            let back = apply(&w, set(&w, &el, "wrap", "none").unwrap());
            let want = format!("\n\\includegraphics[scale=2, width={then}]{{a}}\n");
            assert!(back.contains(&want), "{back}");
        }
        // an adjustbox of the user's, and adjustbox's own command, stay theirs
        for body in [
            "\\adjustbox{max width=\\linewidth}{\\includegraphics[width=0.3\\linewidth]{a}}",
            "\\adjustbox{max width=\\linewidth}{\\includegraphics{a}}",
            "\\adjincludegraphics[frame, max height=3cm]{a}",
            "\\adjincludegraphics[valign=t, width=0.9\\textwidth]{a}",
        ] {
            let fig = format!("\\begin{{figure}}\n{body}\n\\end{{figure}}");
            let el = element_at(&fig, Some(0..fig.len()), 0);
            let w = apply(&fig, set(&fig, &el, "wrap", "left").unwrap());
            let el = element_at(&w, Some(0..w.len()), 0);
            assert_eq!(apply(&w, set(&w, &el, "wrap", "none").unwrap()), fig);
        }
        let fig = "\\begin{figure}\n\\includegraphics[scale=2]{a}\n\\end{figure}";
        let el = element_at(fig, Some(0..fig.len()), 0);
        let c = set(fig, &el, "wrap", "right").unwrap();
        assert_eq!(c.packages, ["wrapfig", "adjustbox"]);
        // a figure of several pictures, or of parts, is not wrapped: they would all change size
        for body in [
            "\\includegraphics[width=0.4\\linewidth]{a}\\includegraphics[width=0.4\\linewidth]{b}",
            "\\begin{subfigure}{0.4\\linewidth}\\includegraphics{a}\\end{subfigure}",
        ] {
            let fig = format!("\\begin{{figure}}\n{body}\n\\end{{figure}}");
            let el = element_at(&fig, Some(0..fig.len()), 0);
            assert_eq!(set(&fig, &el, "wrap", "left"), None);
            let f = fields(&fig, &el)
                .into_iter()
                .find(|f| f.key == "wrap")
                .unwrap();
            assert_eq!(f.input, Input::Choice(vec![("none", "Above and below")]));
        }
        // a comment of the user's there stays, and is no note
        let own = "\\begin{wrapfigure}{r}{3cm}% figure of a cat\n\\includegraphics[width=2cm]{a}\n\\end{wrapfigure}";
        let el = element_at(own, Some(0..own.len()), 0);
        assert_eq!(
            apply(own, set(own, &el, "wrap", "none").unwrap()),
            "\\begin{figure}[h]% figure of a cat\n\\includegraphics[width=2cm]{a}\n\\end{figure}"
        );
        // a share of a wrap of the user's own is that share of its width
        let own = "\\begin{wrapfigure}[8]{R}{0.4\\textwidth}\n\\includegraphics[width=0.5\\linewidth]{a}\n\\end{wrapfigure}";
        let el = element_at(own, Some(0..own.len()), 0);
        assert_eq!(
            apply(own, set(own, &el, "wrap", "none").unwrap()),
            "\\begin{figure}[h]\n\\includegraphics[width=0.2\\textwidth]{a}\n\\end{figure}"
        );
    }
}
