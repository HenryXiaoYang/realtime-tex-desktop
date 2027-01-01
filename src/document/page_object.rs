//! Page-fixed drawings. The .tex is self contained: the same shipout hooks run in
//! the editor, on export and under plain lualatex. Physical pages are one-based,
//! independent of roman numerals, title pages and page-number resets.
use super::{command::find_cmd, preamble};
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::ops::Range;

const START: &str = "% <rtd-page-objects v1>\n";
const END: &str = "% </rtd-page-objects>\n";
const ENTRY: &str = "% rtd-object ";
const BP: f64 = 65781.76;
const LUA: &str = include_str!("page_wrap.lua");
const PICTURES: &str = include_str!("page_pictures.lua");

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Original,
    NativeInk,
    Overlay,
    FixedColumn,
    Paginated,
}

/// Integral units keep successive UI edits and source round trips exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stroke {
    pub width: u8, // tenths of a PostScript point
    pub color: u32,
    pub pattern: u8,
}
impl Default for Stroke {
    fn default() -> Self {
        Self {
            width: 13,
            color: 0,
            pattern: 0,
        }
    }
}
impl Stroke {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Object {
    pub id: u32,
    pub page: u32,
    /// Line endpoints or image corners, in scaled points from the paper's top left.
    pub points: [i32; 4],
    pub tips: u8,
    #[serde(default, skip_serializing_if = "Stroke::is_default")]
    pub style: Stroke,
    pub wrap: bool,
    /// Keep the exact original source for returning a figure to the flow.
    pub picture: Option<String>,
}

impl Object {
    pub fn anchor(&self) -> String {
        format!("\\ifvmode\\kern0pt\\fi% rtd-picture-{}\n", self.id)
    }

    fn valid(&self) -> bool {
        let [x, y, u, v] = self.points;
        self.page > 0
            && self.id > 0
            && self.tips <= 3
            && (3..=100).contains(&self.style.width)
            && self.style.pattern <= 3
            && self.style.color <= 0xffffff
            && self.points.iter().all(|n| (0..=1_073_741_823).contains(n))
            && if let Some(src) = &self.picture {
                x < u && y < v && (picture_parts(src).is_some() || block_parts(src).is_some())
            } else {
                x != u || y != v
            }
    }
}

/// Only lift a single graphic. Don't inadvertently move adjacent prose, a
/// subfigure, a second picture, a macro definition, or arbitrary environments.
fn picture_parts(src: &str) -> Option<(&str, &str)> {
    let body = src.trim();
    let body = if let Some((rest, end)) = body
        .strip_prefix("\\begin{figure}")
        .map(|r| (r, "\\end{figure}"))
        .or_else(|| {
            body.strip_prefix("\\begin{figure*}")
                .map(|r| (r, "\\end{figure*}"))
        }) {
        let mut rest = rest.strip_suffix(end)?.trim();
        if rest.starts_with('[') {
            rest = rest[super::scan::opts_close(rest, 0)? + 1..].trim_start();
        }
        rest
    } else {
        body
    };
    let body = ["\\centering", "\\raggedright", "\\raggedleft"]
        .iter()
        .find_map(|p| body.strip_prefix(p))
        .unwrap_or(body)
        .trim_start();
    let cmd = find_cmd(body, 0..body.len(), "includegraphics")
        .or_else(|| find_cmd(body, 0..body.len(), "adjincludegraphics"))?;
    if cmd.start != 0 || cmd.arg.is_none() {
        return None;
    }
    let caption = body[cmd.end..].trim();
    let mut rest = caption;
    while !rest.is_empty() {
        let c = ["caption", "label"].into_iter().find_map(|key| {
            find_cmd(rest, 0..rest.len(), key).filter(|c| c.start == 0 && c.arg.is_some())
        })?;
        rest = rest[c.end..].trim_start();
    }
    Some((&body[..cmd.end], caption))
}

// Only one self-contained box can be lifted. Keep the original float and
// designer comment in the record, but never nest a float in a shipout box.
fn block_parts(src: &str) -> Option<(&str, &'static str)> {
    use super::scan::{Tok, balanced, tokens};
    let mut body = src.trim();
    if let Some((drawing, meta)) = body.split_once("\n% RTD drawing ") {
        if meta.contains('\n') {
            return None;
        }
        body = drawing.trim_end();
    }
    if !body.starts_with("\\begin{") || !balanced(body) {
        return None;
    }
    let tokens = tokens(body);
    let (0, open, Tok::Begin(name)) = tokens.first()? else {
        return None;
    };
    let (close, end, Tok::End(_)) = tokens.last()? else {
        return None;
    };
    if *end != body.len() {
        return None;
    }
    let mut depth = 0;
    for (_, end, token) in &tokens {
        match token {
            Tok::Begin(_) => depth += 1,
            Tok::End(_) => depth -= 1,
            _ => (),
        }
        if depth == 0 && *end != body.len() {
            return None;
        }
    }
    let kind = match name.as_str() {
        "tikzpicture" => return Some((body, "figure")),
        "tabular" | "tabular*" | "tabularx" => return Some((body, "table")),
        "table" | "table*" if body.contains("\\begin{tabular") => "table",
        "figure" | "figure*" if body.contains("\\begin{tikzpicture}") => "figure",
        _ => return None,
    };
    let mut inner = body[*open..*close].trim();
    if inner.starts_with('[') {
        inner = inner[super::scan::opts_close(inner, 0)? + 1..].trim_start();
    }
    Some((inner, kind))
}

pub fn can_position_block(src: &str) -> bool {
    block_parts(src).is_some()
}

pub fn can_lift(src: &str) -> bool {
    picture_parts(src).is_some()
}

pub fn read(src: &str) -> Vec<Object> {
    let Some((_, tail)) = src.split_once(START) else {
        return vec![];
    };
    let Some((region, _)) = tail.split_once(END) else {
        return vec![];
    };
    region
        .lines()
        .filter_map(|s| s.strip_prefix(ENTRY))
        .filter_map(|s| serde_json::from_str::<Object>(s).ok())
        .filter(Object::valid)
        .collect()
}

fn unique_ids(objects: &[Object]) -> bool {
    let mut ids = std::collections::HashSet::new();
    objects.iter().all(|o| ids.insert(o.id))
}

/// A pasted example or a comment is not the live placeholder. Never choose
/// between two live placeholders, or restore into text after the document.
fn anchor_position(src: &str, begin: usize, anchor: &str) -> Result<usize, &'static str> {
    let verbatim = super::scan::verbatim_regions(src);
    let end = super::scan::find_live_token(src, begin..src.len(), "\\end{document}", &verbatim)
        .unwrap_or(src.len());
    let mut matches = src[begin..end]
        .match_indices(anchor)
        .map(|(at, _)| begin + at)
        .filter(|&at| super::academic::live(src, at, &verbatim));
    let first = matches
        .next()
        .ok_or("The picture's original anchor is missing")?;
    if matches.next().is_some() {
        return Err("The picture has more than one anchor; remove the duplicate first");
    }
    Ok(first)
}

/// Don't overwrite a hand-edited hook or silently discard an unknown record.
/// The original picture has a source anchor, so moving back to Flow restores
/// the caption, options and label rather than approximating them from the UI.
pub fn change(
    src: &str,
    id: u32,
    put: Option<Object>,
    lift: Option<Range<usize>>,
    restore: bool,
) -> Result<String, &'static str> {
    let mut objects = read(src);
    if !unique_ids(&objects) || put.as_ref().is_some_and(|o| o.id != id) {
        return Err("The drawing section has conflicting object IDs");
    }
    let mut out = src.to_owned();
    let begin = preamble::begin_document(src)
        .ok_or("Open the main .tex file to place objects on a page")?;
    if let Some(r) = lift {
        let item = put.as_ref().ok_or("No picture selected")?;
        if r.start < begin || src.get(r.clone()) != item.picture.as_deref() || !item.valid() {
            return Err("Choose a single picture in a standard figure");
        }
        out.replace_range(r, &item.anchor());
    }
    if let Some(i) = objects.iter().position(|obj| obj.id == id) {
        if let Some(item) = put {
            objects[i] = item;
        } else {
            let old = objects.remove(i);
            if let Some(original) = &old.picture {
                let anchor = old.anchor();
                let pos = anchor_position(&out, begin, &anchor)?;
                out.replace_range(pos..pos + anchor.len(), if restore { original } else { "" });
            }
        }
    } else if let Some(item) = put {
        objects.push(item);
    } else {
        return Err("Object no longer exists");
    }
    if objects.iter().any(|o| !o.valid()) {
        return Err("Invalid page position");
    }
    let mut at = begin;
    if src.contains(START) || src.contains(END) {
        let err =
            "The generated drawing section has been edited; undo that edit before moving objects";
        let start = src.find(START).ok_or(err)?;
        let end = src.find(END).ok_or(err)? + END.len();
        if end > begin
            || start >= end
            || src.matches(START).count() != 1
            || src.matches(END).count() != 1
        {
            return Err(err);
        }
        out.replace_range(start..end, "");
        let previous = read(src);
        if section(&previous, Format::Paginated) != src[start..end]
            && !previous_format(&previous, &src[start..end])
        {
            return Err(err);
        }
        at = start;
    }
    let mut generated = section(&objects, Format::Paginated);
    if !generated.is_empty() && !out[..at].ends_with('\n') {
        generated.insert(0, '\n');
    }
    out.insert_str(at, &generated);
    Ok(out)
}

fn previous_format(objects: &[Object], region: &str) -> bool {
    section(objects, Format::FixedColumn) == region
        || section(objects, Format::Overlay) == region
        || section(objects, Format::NativeInk) == region
        || (objects.iter().all(|o| o.tips != 3 && o.style.is_default())
            && section(objects, Format::Original) == region)
}

/// A file rename must update the saved original as well as the typeset copy.
/// Never edit the generated TeX in isolation or overwrite hand-edited hooks.
pub(super) fn rename_pictures(
    src: &str,
    mut rewrite: impl FnMut(&str) -> (String, usize),
) -> Option<(Range<usize>, String, usize)> {
    let start = src.find(START)?;
    let end = src.find(END)? + END.len();
    let region = src.get(start..end)?;
    let mut objects = read(src);
    if !unique_ids(&objects)
        || src.matches(START).count() != 1
        || src.matches(END).count() != 1
        || end > preamble::begin_document(src)?
        || (section(&objects, Format::Paginated) != region && !previous_format(&objects, region))
    {
        return None;
    }
    let mut count = 0;
    for picture in objects.iter_mut().filter_map(|o| o.picture.as_mut()) {
        let (next, n) = rewrite(picture);
        *picture = next;
        count += n;
    }
    if count == 0 || objects.iter().any(|o| !o.valid()) {
        return None;
    }
    Some((start..end, section(&objects, Format::Paginated), count))
}

/// The generated suffix has no editable preamble fields. Keep custom code,
/// including anything a user has added around or inside the hooks, visible.
pub fn managed_suffix(src: &str) -> Option<usize> {
    let start = src.find(START)?;
    let tail = src[start..].trim_end();
    if !tail.ends_with(END.trim_end()) {
        return None;
    }
    let objects = read(src);
    (section(&objects, Format::Paginated).trim_end() == tail).then_some(start)
}

/// Only upgrade intact generated preambles. Opening a document doesn't save it.
pub fn upgrade_section(src: &str) -> Option<String> {
    let start = src.find(START)?;
    let stop = src.find(END)? + END.len();
    let region = src.get(start..stop)?;
    if src.matches(START).count() != 1
        || src.matches(END).count() != 1
        || stop > preamble::begin_document(src)?
    {
        return None;
    }
    let objects = read(src);
    let new = section(&objects, Format::Paginated);
    if !unique_ids(&objects) || new == region || !previous_format(&objects, region) {
        return None;
    }
    let mut updated = src.to_owned();
    updated.replace_range(start..stop, &new);
    Some(updated)
}

fn stroke_options(o: &Object) -> String {
    let w = f64::from(o.style.width) / 10.;
    let (r, g, b) = (
        o.style.color >> 16,
        (o.style.color >> 8) & 255,
        o.style.color & 255,
    );
    let pattern = match o.style.pattern {
        1 => format!(",dash pattern=on {:.2}bp off {:.2}bp", 5. * w, 3. * w),
        2 => format!(",dash pattern=on {:.2}bp off {:.2}bp", 0.1 * w, 2.5 * w),
        3 => format!(
            ",dash pattern=on {:.2}bp off {:.2}bp on {:.2}bp off {:.2}bp",
            5. * w,
            2.5 * w,
            0.1 * w,
            2.5 * w
        ),
        _ => String::new(),
    };
    let tip = ["-", "->", "<->", "<-"][o.tips as usize];
    let [x, y, u, v] = o.points.map(f64::from);
    let length = (4.5 * w + 2.).min((u - x).hypot(v - y) / BP * 0.45);
    format!(
        "{tip},>={{Triangle[length={length:.2}bp,width={:.2}bp]}},line width={w:.1}bp,line cap=round,draw={{rgb,255:red,{r};green,{g};blue,{b}}}{pattern}",
        3. * w + 2.
    )
}

fn section(objects: &[Object], format: Format) -> String {
    let legacy = format == Format::Original;
    let between = |o: &Object| {
        matches!(format, Format::Paginated | Format::FixedColumn) && o.picture.is_some() && !o.wrap
    };
    let excludes = |o: &Object| o.wrap || between(o);
    let paginate = matches!(
        format,
        Format::Paginated | Format::FixedColumn | Format::Overlay
    ) && objects.iter().any(|o| o.picture.is_some() && excludes(o));
    if objects.is_empty() {
        return String::new();
    }
    let mut tex = START.to_string();
    let wrap = objects.iter().any(excludes);
    for (pkg, need) in [
        ("tikz", objects.iter().any(|o| o.picture.is_none())),
        ("graphicx", objects.iter().any(|o| o.picture.is_some())),
        ("luacode", wrap),
    ] {
        // Keep normal usepackage edits out of the generated region. Requiring
        // an already-loaded package without extra options is a no-op in LaTeX.
        if need {
            writeln!(tex, "\\RequirePackage{{{pkg}}}").unwrap();
        }
    }
    if !legacy && objects.iter().any(|o| o.picture.is_none()) {
        tex.push_str("\\usetikzlibrary{arrows.meta}\n");
    }
    for item in objects {
        writeln!(tex, "{ENTRY}{}", serde_json::to_string(item).unwrap()).unwrap();
    }
    if wrap {
        let mut lua = std::borrow::Cow::Borrowed(LUA);
        if format != Format::Paginated {
            lua = std::borrow::Cow::Owned(
                LUA.replace("not g.first and g.box.shift then", "not g.first then"),
            );
        }
        if legacy {
            lua = std::borrow::Cow::Owned(lua.replace(" + (o[6] or 0)", ""));
        }
        let extra = if paginate { PICTURES } else { "" };
        let bands = if objects.iter().any(between) {
            include_str!("page_bands.lua")
        } else {
            ""
        };
        let overflow = if paginate && format == Format::Paginated {
            include_str!("page_overflow.lua")
        } else {
            ""
        };
        writeln!(
            tex,
            "\\begin{{luacode*}}\n{lua}{extra}{bands}{overflow}\n\\end{{luacode*}}"
        )
        .unwrap();
    }
    // Even a document with only a drawing must ship its first sheet.
    tex.push_str("\\AtEndDocument{\\par\\ifnum\\ReadonlyShipoutCounter=0\\relax\\ifdim\\pagetotal=0pt\\relax\\null\\fi\\fi}\n");
    // Prepare each picture before wrapping: its actual caption height is part of the exclusion.
    tex.push_str("\\makeatletter\n");
    if paginate {
        tex.push_str("\\NewHook{rtd/prepare}\n");
    }
    for o in objects {
        let id = o.id;
        let [x, y, u, v] = o.points;
        let (x0, y0, x1, y1) = (x as f64 / BP, y as f64 / BP, u as f64 / BP, v as f64 / BP);
        let gate = format!("\\ifnum\\ReadonlyShipoutCounter={}\\relax", o.page);
        if let Some(pic) = &o.picture {
            // LaTeX increments the physical counter *after* shipout/before,
            // just before building the foreground and background.
            let before_page = o.page - 1;
            let hook = if paginate && excludes(o) {
                "rtd/prepare"
            } else {
                "shipout/before"
            };
            let (w, h) = (u - x, v - y);
            let boxed;
            let (graphic, caption) = if let Some(parts) = picture_parts(pic) {
                parts
            } else {
                let (inner, kind) = block_parts(pic).expect("validated page block");
                // The selection already includes the caption. Scale the whole
                // float once, not the tabular and a second copy of the caption.
                boxed = if pic.trim_start().starts_with("\\begin{table")
                    || pic.trim_start().starts_with("\\begin{figure")
                {
                    format!(
                        r"\begin{{minipage}}{{{w}sp}}\def\@captype{{{kind}}}\centering
{inner}
\end{{minipage}}"
                    )
                } else {
                    inner.to_owned()
                };
                (boxed.as_str(), "")
            };
            writeln!(
                tex,
                r"\expandafter\newsavebox\csname rtdpic{id}\endcsname
\AddToHook{{{hook}}}{{\ifnum\ReadonlyShipoutCounter={before_page}\relax%
\global\setbox\csname rtdpic{id}\endcsname=\hbox{{\begin{{minipage}}{{{w}sp}}%
\def\@captype{{figure}}\centering\resizebox*{{{w}sp}}{{{h}sp}}{{{graphic}}}%
{caption}
\end{{minipage}}}}\fi}}
\AddToHook{{shipout/foreground}}{{{gate}%
\put({x0:.4}bp,-{y0:.4}bp){{\raisebox{{-\height}}{{\usebox{{\csname rtdpic{id}\endcsname}}}}}}\fi}}"
            )
            .unwrap();
        } else {
            // In an instrumented pass the editor paints the live vector layer.
            // Ordinary LuaLaTeX and clean export still draw real TikZ paths.
            let options = if legacy {
                format!(
                    "{},line width=1.3bp,line cap=round",
                    ["-", "->", "<->", "<-"][o.tips as usize]
                )
            } else {
                tex.push_str("\\ifdefined\\rtex@outbegin\\else\n");
                stroke_options(o)
            };
            writeln!(tex,r"\AddToHook{{shipout/foreground}}{{{gate}%
\put(0,0){{\tikz[overlay,x=1bp,y=-1bp]{{\draw[{options}] ({x0:.4},{y0:.4}) -- ({x1:.4},{y1:.4});}}}}\fi}}").unwrap();
            if !legacy {
                tex.push_str("\\fi\n");
            }
        }
    }
    if wrap {
        if paginate {
            tex.push_str("\\def\\rtd@objects{{%\n");
        } else {
            tex.push_str("\\AddToHook{shipout/before}{\\directlua{rtd_wrap(tex.box[\\number\\ShipoutBox],{\n");
        }
        for o in objects.iter().filter(|o| excludes(o)) {
            let [x, y, u, v] = o.points;
            // Only the exclusion spans the page. The foreground box keeps its x and width.
            let (x, u) = if between(o) {
                (0, 1_073_741_823)
            } else {
                (x, u)
            };
            let bottom = if o.picture.is_some() {
                format!(
                    r"{y}+\number\ht\csname rtdpic{0}\endcsname+\number\dp\csname rtdpic{0}\endcsname",
                    o.id
                )
            } else {
                v.to_string()
            };
            let extra = if between(o) {
                ",0,true".to_owned()
            } else if !legacy && o.picture.is_none() {
                let half = f64::from(o.style.width) / 20.;
                format!(",{}", (half * BP).round() as i32)
            } else {
                String::new()
            };
            writeln!(
                tex,
                r"\ifnum\ReadonlyShipoutCounter={} {{{x},{y},{u},{bottom},{}{extra}}},\fi",
                o.page - 1,
                o.picture.is_some()
            )
            .unwrap();
        }
        if paginate {
            tex.push_str("}}\n");
            tex.push_str(include_str!("page_pictures.tex"));
            if format == Format::Paginated {
                tex.push_str(
                    r"\newbox\rtd@carry
\AddToHook{cmd/@outputpage/after}{\ifvoid\rtd@carry\else\unvbox\rtd@carry\fi}
",
                );
            }
        } else {
            tex.push_str("})}}\n");
        }
    }
    tex.push_str("\\makeatother\n");
    tex.push_str(END);
    tex
}

#[cfg(test)]
mod tests {
    use super::*;
    const DOC: &str = "\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n";
    fn line() -> Object {
        Object {
            id: 1,
            page: 2,
            tips: 2,
            style: Default::default(),
            points: [110000, 8400000, 2700000, 1200000],
            wrap: false,
            picture: None,
        }
    }
    #[test]
    fn arrows_are_editable_after_reopening_and_leave_no_unused_hooks() {
        let mut o = line();
        let first = change(DOC, 1, Some(o.clone()), None, false).unwrap();
        assert_eq!(read(&first), vec![o.clone()]);
        assert!(first.contains("\\draw[<->"));
        assert!(!first.contains("luacode"));
        o.wrap = true;
        o.points[0] = 650000;
        let second = change(&first, 1, Some(o.clone()), None, false).unwrap();
        assert_eq!(read(&second), vec![o]);
        assert!(second.contains("\\ifnum\\ReadonlyShipoutCounter=1 {650000,"));
        assert!(second.contains("\\ifnum\\ReadonlyShipoutCounter=2\\relax"));
        assert_eq!(change(&second, 1, None, None, false).unwrap(), DOC);
        let custom = first.replace("1.3bp", "3bp");
        assert!(change(&custom, 1, None, None, false).is_err());
        assert!(change(&first.replace(END, ""), 1, None, None, false).is_err());
    }
    #[test]
    fn legacy_ink_upgrades_only_intact_sections_and_preserves_wrap() {
        let mut o = line();
        o.wrap = true;
        let generated = section(&[o.clone()], Format::Original);
        assert!(!generated.contains("o[6]"));
        let original = DOC.replace(
            r"\begin{document}",
            &format!("{generated}\\begin{{document}}"),
        );
        let upgraded = upgrade_section(&original).unwrap();
        assert_eq!(read(&upgraded), [o.clone()]);
        assert!(upgrade_section(&original.replace("line width=1.3bp", "line width=2bp")).is_none());
        assert!(upgrade_section(&upgraded).is_none());
        o.tips = 3;
        o.style = Stroke {
            width: 30,
            color: 0x2563eb,
            pattern: 3,
        };
        let styled = change(&upgraded, 1, Some(o.clone()), None, false).unwrap();
        assert_eq!(read(&styled), [o]);
        assert!(styled.contains("dash pattern=on 15.00bp"));
        assert!(styled.contains("red,37;green,99;blue,235"));
        assert_eq!(change(&styled, 1, None, None, false).unwrap(), DOC);
    }
    #[test]
    fn positioned_blocks_keep_source_and_reject_partial_or_multiple_environments() {
        let drawing =
            "\\begin{tikzpicture}\\node {A};\\end{tikzpicture}\n% RTD drawing {\"plot\":false}";
        let float = r"\begin{table}[ht]\centering\begin{tabular}{c}A\\B\end{tabular}\caption{Data}\label{t:a}\end{table}";
        for body in [drawing, float] {
            let doc = DOC.replace("Text.", body);
            let start = doc.find(body).unwrap();
            let mut o = line();
            o.points = [100, 200, 1_000_000, 2_000_000];
            o.picture = Some(body.to_owned());
            o.wrap = true;
            let free = change(
                &doc,
                o.id,
                Some(o.clone()),
                Some(start..start + body.len()),
                false,
            )
            .unwrap();
            assert_eq!(read(&free), [o]);
            assert_eq!(change(&free, 1, None, None, true).unwrap(), doc);
        }
        for invalid in [
            format!("{float}{float}"),
            format!("{float} prose"),
            "\\begin{tabular}{l}A".to_owned(),
            r"\begin{longtable}{c}A\end{longtable}".to_owned(),
        ] {
            assert!(!can_position_block(&invalid));
        }
    }

    #[test]
    fn flow_ignores_examples_and_refuses_ambiguous_anchors_and_ids() {
        let figure = r"\begin{figure*}[t]\includegraphics{pic.png}\label{fig:a}\end{figure*}";
        let doc = DOC.replace("Text.", figure);
        let start = doc.find(figure).unwrap();
        let mut o = line();
        o.points = [100, 100, 1300000, 1100000];
        o.picture = Some(figure.into());
        let anchor = o.anchor();
        let free = change(
            &doc,
            1,
            Some(o.clone()),
            Some(start..start + figure.len()),
            false,
        )
        .unwrap();
        let examples = format!("% {anchor}\\begin{{verbatim}}\n{anchor}\\end{{verbatim}}\n");
        let with_examples = free.replace(&anchor, &format!("{examples}{anchor}"));
        assert_eq!(
            change(&with_examples, 1, None, None, true).unwrap(),
            doc.replace(figure, &format!("{examples}{figure}"))
        );
        for restore in [true, false] {
            assert!(
                change(
                    &free.replace(&anchor, &format!("{anchor}{anchor}")),
                    1,
                    None,
                    None,
                    restore
                )
                .is_err()
            );
            assert!(change(&free.replace(&anchor, &examples), 1, None, None, restore).is_err());
        }
        let duplicate = section(&[o.clone(), o], Format::Paginated);
        let broken = free.replace(&section(&read(&free), Format::Paginated), &duplicate);
        assert!(change(&broken, 1, None, None, true).is_err());
    }

    #[test]
    fn returning_to_flow_restores_the_original_picture_not_a_new_figure() {
        let figure = r"\begin{figure}[htbp]
  \centering
  \includegraphics[width=0.4\linewidth]{pic.png}
  \caption{A {nested} caption} \label{fig:a}
\end{figure}";
        let doc = DOC.replace("Text.", figure);
        let start = doc.find(figure).unwrap();
        let o = Object {
            id: 2,
            page: 1,
            tips: 0,
            style: Default::default(),
            points: [100, 100, 1300000, 1100000],
            wrap: true,
            picture: Some(figure.into()),
        };
        let changed = change(
            &doc,
            2,
            Some(o.clone()),
            Some(start..start + figure.len()),
            false,
        )
        .unwrap();
        for format in [Format::Original, Format::NativeInk, Format::FixedColumn] {
            let old = changed.replace(
                &section(std::slice::from_ref(&o), Format::Paginated),
                &section(std::slice::from_ref(&o), format),
            );
            assert_ne!(old, changed);
            assert_eq!(upgrade_section(&old), Some(changed.clone()));
            let manual = old.replace("\\centering\\resizebox*", "\\raggedright\\resizebox*");
            assert!(upgrade_section(&manual).is_none());
            assert!(change(&manual, 2, None, None, true).is_err());
        }
        assert!(upgrade_section(&changed).is_none());
        let mut off = o.clone();
        off.wrap = false;
        let unwrapped = change(&changed, 2, Some(off), None, false).unwrap();
        assert!(unwrapped.contains("rtd@reserve"));
        assert!(unwrapped.contains("true,0,true}"));
        let items = read(&unwrapped);
        let old = unwrapped.replace(
            &section(&items, Format::Paginated),
            &section(&items, Format::Overlay),
        );
        assert!(!old.contains("rtd@reserve"));
        assert_eq!(upgrade_section(&old), Some(unwrapped.clone()));
        assert_eq!(change(&unwrapped, 2, None, None, true).unwrap(), doc);
        let both = change(&changed, 1, Some(line()), None, false).unwrap();
        assert_eq!(read(&both), vec![o, line()]);
        let flow = change(&both, 2, None, None, true).unwrap();
        assert_eq!(change(&flow, 1, None, None, false).unwrap(), doc);
        assert!(!can_lift(&format!("{figure} Extra paragraph")));
        assert!(!can_lift(r"\includegraphics{a}\includegraphics{b}"));
        assert!(can_lift(r"\includegraphics[width=4cm]{a}"));
    }
}
