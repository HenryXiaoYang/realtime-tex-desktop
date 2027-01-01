// Character-exact mapping from page glyphs to the source text of their block; a port of
// realtime-tex-vsc-plugin src/glyphMap.ts and webview/textLayer.ts. TeX keeps no column
// positions, so the glyph text is aligned with the source text with the markup that prints
// nothing taken out (longest common subsequence). Glyphs a macro printed (\ref, \cite) match
// nothing and map to the source just after the matched text before them.
use crate::engine::FontDesc;
use crate::render::Row;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// A glyph that has text, in sp.
struct Glyph {
    x: f64,
    y: f64,
    adv: f64,
    size: f64,
    font: Option<FontDesc>,
    /// Where its text starts in `GlyphText::text`, in chars.
    start: usize,
    len: usize,
}

pub struct GlyphText {
    pub text: Vec<char>,
    glyphs: Vec<Glyph>,
    /// Where each run of lines of one paragraph starts in `text`: a footnote's are its own.
    paragraphs: Vec<usize>,
}

// OT1/T1 slots of TFM fonts that are not their ASCII character (ligatures, quotes, dashes)
fn tfm_char(c: u32) -> Option<&'static str> {
    Some(match c {
        11 | 27 => "ff",
        12 | 28 => "fi",
        13 | 29 => "fl",
        14 | 30 => "ffi",
        15 | 31 => "ffl",
        16 | 92 => "“",
        17 | 34 => "”",
        21 | 123 => "–",
        22 | 124 => "—",
        96 => "‘",
        39 => "’",
        _ => return None,
    })
}

/// What a glyph prints.
enum Printed {
    Nothing,
    Char(char),
    Letters(&'static str),
}

/// The text of a glyph: TFM fonts (no glyph index) number their slots by encoding, OpenType
/// fonts by Unicode; private-use codes give nothing.
fn glyph_text(c: u32, has_index: bool) -> Printed {
    if !has_index {
        return match tfm_char(c) {
            Some(s) => Printed::Letters(s),
            None if (33..127).contains(&c) => Printed::Char(char::from(c as u8)),
            None => Printed::Nothing,
        };
    }
    if c <= 32 || (0xe000..=0xf8ff).contains(&c) || c >= 0xf0000 {
        return Printed::Nothing;
    }
    match char::from_u32(c) {
        Some('ﬀ') => Printed::Letters("ff"),
        Some('ﬁ') => Printed::Letters("fi"),
        Some('ﬂ') => Printed::Letters("fl"),
        Some('ﬃ') => Printed::Letters("ffi"),
        Some('ﬄ') => Printed::Letters("ffl"),
        Some(ch) => Printed::Char(ch),
        None => Printed::Nothing,
    }
}

/// The font most of the glyphs of `rows` are set in: what their source is shown in.
pub fn main_font(rows: &[&Row]) -> Option<FontDesc> {
    let mut count: HashMap<String, (usize, FontDesc)> = HashMap::new();
    for r in rows {
        for it in &r.dl.lines[r.line].items {
            let Some(a) = it.as_array().filter(|a| a.len() >= 7 && a[0] == "g") else {
                continue;
            };
            let Some(id) = a[1].as_i64().map(|f| f.to_string()) else {
                continue;
            };
            if let Some(d) = r.dl.fonts.get(&id) {
                count.entry(id).or_insert_with(|| (0, d.clone())).0 += 1;
            }
        }
    }
    count.into_values().max_by_key(|(n, _)| *n).map(|(_, d)| d)
}

/// The text of `rows`: glyphs in order, a space where rows change or a gap is wider than a
/// sixth of the font size.
pub fn glyph_text_of(rows: &[&Row]) -> GlyphText {
    let mut glyphs = vec![];
    let (mut paragraphs, mut last) = (vec![], None);
    let text = walk(rows, |g| {
        if last.replace(g.par) != Some(g.par) {
            paragraphs.push(g.at.start);
        }
        glyphs.push(Glyph {
            x: g.x,
            y: g.y,
            adv: g.adv,
            size: g.size,
            font: g.font.cloned(),
            start: g.at.start,
            len: g.at.len(),
        })
    });
    GlyphText {
        text,
        glyphs,
        paragraphs,
    }
}

/// The text `glyph_text_of` gives, for what only reads the words: nothing is kept about where
/// the glyphs are (a whole document's pages go through here after every change).
pub fn plain_text_of(rows: &[&Row]) -> String {
    glyph_chars(rows).into_iter().collect()
}

/// The same, char by char.
pub(super) fn glyph_chars(rows: &[&Row]) -> Vec<char> {
    walk(rows, |_| {})
}

/// A glyph as `walk` meets it: where it is (sp), its font, and where its text is.
struct Met<'a> {
    x: f64,
    y: f64,
    adv: f64,
    size: f64,
    font: Option<&'a FontDesc>,
    par: Option<i64>,
    at: Range<usize>,
}

fn walk<'a>(rows: &[&'a Row], mut on: impl FnMut(Met<'a>)) -> Vec<char> {
    let mut out: Vec<char> = vec![];
    for (ri, r) in rows.iter().enumerate() {
        let mut prev: Option<(f64, f64)> = None; // y, end x
        let line = &r.dl.lines[r.line];
        // glyphs come in runs of one font: its description looked up once a run
        let mut last: Option<(i64, Option<&'a FontDesc>)> = None;
        for it in &line.items {
            let Some(a) = it.as_array().filter(|a| a.len() >= 7 && a[0] == "g") else {
                continue;
            };
            let text = glyph_text(a[2].as_u64().unwrap_or(0) as u32, !a[3].is_null());
            if matches!(text, Printed::Nothing) {
                continue;
            }
            let font = a[1].as_i64().and_then(|f| {
                if let Some((id, d)) = last
                    && id == f
                {
                    return d;
                }
                let d = r.dl.fonts.get(&f.to_string());
                last = Some((f, d));
                d
            });
            let size = font.and_then(|d| d.size).unwrap_or(655360.0);
            let (x, y, adv) = (
                a[4].as_f64().unwrap_or(0.0) + r.dx,
                a[5].as_f64().unwrap_or(0.0) + r.dy,
                a[6].as_f64().unwrap_or(0.0),
            );
            // a list's label (bullet, number) hangs left of its line: LaTeX's, not the text's
            if x + adv <= line.x + r.dx + 32768.0 {
                continue;
            }
            let gap = match prev {
                None => ri > 0 && !out.is_empty(),
                Some((py, end)) => {
                    (y - py).abs() > size * 0.3 || x - end > size / 6.0 || x < end - size
                }
            };
            if gap && !out.is_empty() {
                out.push(' ');
            }
            let start = out.len();
            match text {
                Printed::Char(c) => out.push(c),
                Printed::Letters(s) => out.extend(s.chars()),
                Printed::Nothing => {}
            }
            on(Met {
                x,
                y,
                adv,
                size,
                font,
                par: line.par,
                at: start..out.len(),
            });
            prev = Some((y, x + adv));
        }
    }
    out
}

/// The character under a click at (`x`, `y`) sp: the glyph whose box holds it or is nearest,
/// and whether the click is on its right half (the caret goes after it).
pub fn char_at(gt: &GlyphText, x: f64, y: f64) -> Option<(usize, bool)> {
    // by each glyph's own baseline; the nearest across among those nearest the baseline
    let mut best: Option<(&Glyph, f64, f64)> = None;
    for g in &gt.glyphs {
        let (t, b) = (g.y - 0.75 * g.size, g.y + 0.25 * g.size);
        let v = if y < t {
            t - y
        } else if y > b {
            y - b
        } else {
            0.0
        };
        let dx = if x < g.x {
            g.x - x
        } else if x > g.x + g.adv {
            x - g.x - g.adv
        } else {
            0.0
        };
        if best.is_none_or(|(_, bv, bx)| v < bv || (v == bv && dx < bx)) {
            best = Some((g, v, dx));
        }
    }
    let (g, ..) = best?;
    // a ligature's glyph holds several characters: split its box evenly between them
    let f = if g.adv > 0.0 {
        ((x - g.x) / g.adv).clamp(0.0, 0.999) * g.len as f64
    } else {
        0.0
    };
    Some((g.start + f as usize, f.fract() >= 0.5))
}

/// Each char of `gt.text`: its box (x, baseline y, width, font size) in sp, None for a space
/// TeX drew as glue. A ligature's box is split evenly between its chars.
pub fn char_boxes(gt: &GlyphText) -> Vec<Option<[f64; 4]>> {
    let mut out = vec![None; gt.text.len()];
    for g in &gt.glyphs {
        let w = g.adv / g.len.max(1) as f64;
        for k in 0..g.len {
            out[g.start + k] = Some([g.x + w * k as f64, g.y, w, g.size]);
        }
    }
    out
}

/// Each char of `gt.text`: the font its glyph is set in (None for a space TeX set as glue).
pub fn char_fonts(gt: &GlyphText) -> Vec<Option<FontDesc>> {
    let mut out = vec![None; gt.text.len()];
    for g in &gt.glyphs {
        for slot in &mut out[g.start..g.start + g.len] {
            *slot = g.font.clone();
        }
    }
    out
}

/// Each char of `gt.text`: the bytes of `src` it shows, None for text a macro printed.
pub fn char_sources(gt: &GlyphText, src: &str) -> Vec<Option<Range<usize>>> {
    let vis = visible_source(src);
    char_map(gt, &vis)
        .iter()
        .map(|&v| usize::try_from(v).ok().map(|v| vis.start[v]..vis.end[v]))
        .collect()
}

/// Each char `src` prints, with the bytes of `src` it comes from.
pub fn visible_chars(src: &str) -> Vec<(char, Range<usize>)> {
    let v = visible_source(src);
    v.text
        .iter()
        .zip(v.start.iter().zip(&v.end))
        .map(|(&c, (&a, &b))| (c, a..b))
        .collect()
}

/// Known text-mode logo and ellipsis macros expanded for plain-text summaries and outlines.
fn expand_logos(src: &str) -> String {
    const LOGOS: &[(&str, &str)] = &[
        ("\\LaTeXe", "LaTeX2e"),
        ("\\LuaLaTeX", "LuaLaTeX"),
        ("\\XeLaTeX", "XeLaTeX"),
        ("\\pdfLaTeX", "pdfLaTeX"),
        ("\\BibTeX", "BibTeX"),
        ("\\LaTeX", "LaTeX"),
        ("\\TeX", "TeX"),
        ("\\textellipsis", "…"),
        ("\\ldots", "…"),
        ("\\dots", "…"),
    ];
    if !src.contains('\\') {
        return src.to_string();
    }
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    'outer: while let Some(pos) = rest.find('\\') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        for &(cmd, rep) in LOGOS {
            if let Some(after) = rest.strip_prefix(cmd)
                && !after.starts_with(|c: char| c.is_ascii_alphabetic() || c == '@')
            {
                out.push_str(rep);
                rest = after.strip_prefix("{}").unwrap_or(after);
                continue 'outer;
            }
        }
        let step = rest.char_indices().nth(1).map_or(rest.len(), |(i, _)| {
            i + rest[i..].chars().next().map_or(0, char::len_utf8)
        });
        out.push_str(&rest[..step]);
        rest = &rest[step..];
    }
    out.push_str(rest);
    out
}

/// The text `src` prints, as plain text: a line per paragraph.
pub fn plain_text(src: &str) -> String {
    let mut out: Vec<String> = vec![];
    let mut para = String::new();
    for line in src.split('\n') {
        if line.trim().is_empty() {
            out.push(std::mem::take(&mut para));
        } else {
            para.push_str(line);
            para.push('\n');
        }
    }
    out.push(para);
    out.iter()
        .map(|p| {
            visible_source(&expand_logos(p))
                .text
                .iter()
                .collect::<String>()
                .trim()
                .to_string()
        })
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text `src` prints, its paragraphs run together.
pub(super) fn visible_text(src: &str) -> Vec<char> {
    visible_source(src).text
}

/// The text `src` prints without its footnotes, then each footnote's.
pub(super) fn texts(src: &str) -> Vec<Vec<char>> {
    let vis = visible_source(src);
    if vis.notes.is_empty() {
        return vec![vis.text];
    }
    sides(&vis).into_iter().map(|s| s.text).collect()
}

/// Whether `src` prints any text (markup and spaces do not).
pub fn has_visible(src: &str) -> bool {
    visible_source(src).text.iter().any(|c| *c != ' ')
}

/// Source text with the markup that prints nothing removed; `start`/`end` give each character's
/// byte range in the source (a `--` is one character there, like the dash it prints).
struct Visible {
    pub text: Vec<char>,
    start: Vec<usize>,
    end: Vec<usize>,
    /// The bytes that print as footnotes.
    notes: Vec<Range<usize>>,
}

// commands whose arguments are not running text (a label, a key, a file, an environment name, or
// dummy-text / setup options)
const HIDDEN_ARG: &[&str] = &[
    "label",
    "ref",
    "eqref",
    "pageref",
    "autoref",
    "nameref",
    "cref",
    "Cref",
    "cite",
    "citep",
    "citet",
    "parencite",
    "textcite",
    "autocite",
    "footcite",
    "nocite",
    "bibitem",
    "begin",
    "end",
    "includegraphics",
    "adjincludegraphics",
    "includepdf",
    "lstinputlisting",
    "inputminted",
    "VerbatimInput",
    "input",
    "include",
    "hspace",
    "vspace",
    "color",
    "textcolor",
    "href",
    "index",
    "hyperref",
    "cline",
    "multicolumn",
    "multirow",
    "setlength",
    "addtolength",
    "setcounter",
    "addtocounter",
    "lipsum",
    "blindtext",
    "Blindtext",
    "kant",
    "bibliographystyle",
    "bibliography",
    "addbibresource",
    "pagestyle",
    "thispagestyle",
    "pagenumbering",
    "mcmsetup",
    "lstset",
    "captionsetup",
    "hypersetup",
];

fn is_hidden_cmd(name: &str) -> bool {
    HIDDEN_ARG.contains(&name)
        || (name.len() > 3
            && (name.ends_with("cite") || name.ends_with("cites") || name.ends_with("ref")))
}

/// Environments whose arguments print nothing.
const SILENT_ARGS: &[&str] = &[
    "minipage",
    "tabular",
    "tabular*",
    "tabularx",
    "tabulary",
    "array",
    "longtable",
    "wrapfigure",
    "figure",
    "table",
    "figure*",
    "table*",
    "center",
    "itemize",
    "enumerate",
    "description",
    "tikzpicture",
    "thebibliography",
    "ReportAiUse",
    "lstlisting",
    "minted",
    "verbatim",
    "verbatim*",
    "Verbatim",
    "BVerbatim",
    "LVerbatim",
    "SaveVerbatim",
    "tcblisting",
];

/// Inner body byte range of a `scan::verbatim_regions` slice `vr` (delimiters and options stripped).
fn verbatim_body(src: &str, vr: &Range<usize>) -> Range<usize> {
    let slice = &src[vr.clone()];
    if let Some(rest) = slice.strip_prefix("\\begin{")
        && let Some((env, _)) = rest.split_once('}')
    {
        let mut head = vr.start + "\\begin{".len() + env.len() + 1;
        let ws = src[head..vr.end]
            .bytes()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .count();
        if src[head + ws..vr.end].starts_with('[')
            && let Some(close) = super::scan::opts_close(src, head + ws)
            && close < vr.end
        {
            head = close + 1;
        }
        if src[head..vr.end].starts_with('\n') {
            head += 1;
        }
        let end_tag = format!("\\end{{{env}}}");
        let tail = if slice.ends_with(&end_tag) {
            vr.end - end_tag.len()
        } else {
            vr.end
        };
        return head.min(tail)..tail;
    }
    // inline \verb|...| or \lstinline[...]|...| / {…}
    let mut head = vr.start + 1;
    while head < vr.end && src.as_bytes()[head].is_ascii_alphabetic() {
        head += 1;
    }
    if head < vr.end && src.as_bytes()[head] == b'*' {
        head += 1;
    }
    while head < vr.end && matches!(src.as_bytes()[head], b' ' | b'\t') {
        head += 1;
    }
    if src[head..vr.end].starts_with('[')
        && let Some(close) = super::scan::opts_close(src, head)
        && close < vr.end
    {
        head = close + 1;
        while head < vr.end && matches!(src.as_bytes()[head], b' ' | b'\t') {
            head += 1;
        }
    }
    if slice.starts_with("\\mintinline")
        && src[head..vr.end].starts_with('{')
        && let Some(close) = super::scan::group_close(src, head)
        && close < vr.end
    {
        head = close + 1;
        while head < vr.end && matches!(src.as_bytes()[head], b' ' | b'\t') {
            head += 1;
        }
    }
    let open_len = src[head..vr.end].chars().next().map_or(0, char::len_utf8);
    let close_len = src[head + open_len..vr.end]
        .chars()
        .next_back()
        .map_or(0, char::len_utf8);
    let start = (head + open_len).min(vr.end);
    let end = vr.end.saturating_sub(close_len).max(start);
    start..end
}

fn visible_source(src: &str) -> Visible {
    let verbatim = super::scan::verbatim_regions(src);
    let last_entry = src.rfind("\\bibitem");
    let s: Vec<(usize, char)> = src.char_indices().collect();
    let at = |k: usize| s.get(k).map_or('\0', |c| c.1);
    let pos = |k: usize| s.get(k).map_or(src.len(), |c| c.0);
    let mut v = Visible {
        text: vec![],
        start: vec![],
        end: vec![],
        notes: vec![],
    };
    let emit = |v: &mut Visible, ch: char, a: usize, b: usize| {
        v.text.push(ch);
        v.start.push(pos(a));
        v.end.push(pos(b));
    };
    let letter = |c: char| c.is_ascii_alphabetic() || c == '@';
    // index after the balanced group opening at `i`, or `i` when none opens there
    let group = |i: usize, open: char, close: char| -> usize {
        if at(i) != open {
            return i;
        }
        let mut depth = 0;
        let mut k = i;
        while k < s.len() {
            match at(k) {
                '\\' => k += 1,
                c if c == open => depth += 1,
                c if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        return k + 1;
                    }
                }
                _ => {}
            }
            k += 1;
        }
        s.len()
    };
    let mut i = 0;
    let mut vi = 0;
    while i < s.len() {
        let space = |v: &Visible| v.text.last().is_some_and(|&l| l != ' ');
        while vi < verbatim.len() && verbatim[vi].end <= pos(i) {
            vi += 1;
        }
        if let Some(vr) = verbatim.get(vi).filter(|vr| vr.start == pos(i)) {
            let body = verbatim_body(src, vr);
            while i < s.len() && pos(i) < vr.end {
                let p = pos(i);
                if p >= body.start && p < body.end {
                    let ch = at(i);
                    if ch.is_whitespace() {
                        if space(&v) {
                            emit(&mut v, ' ', i, i + 1);
                        }
                    } else {
                        emit(&mut v, ch, i, i + 1);
                    }
                }
                i += 1;
            }
            continue;
        }
        let c = at(i);
        match c {
            '%' => {
                while i < s.len() && at(i) != '\n' {
                    i += 1;
                }
            }
            '\\' => {
                let n = at(i + 1);
                if letter(n) {
                    let mut k = i + 1;
                    while k < s.len() && letter(at(k)) {
                        k += 1;
                    }
                    let name: String = s[i + 1..k].iter().map(|c| c.1).collect();
                    if at(k) == '*' {
                        k += 1;
                    }
                    while at(k) == ' ' || at(k) == '\t' {
                        k += 1;
                    }
                    if at(k) == '\n' {
                        k += 1;
                    }
                    if name == "footnote" || name == "footnotetext" {
                        k = group(k, '[', ']');
                        v.notes.push(pos(k)..pos(group(k, '{', '}')));
                    }
                    if is_hidden_cmd(&name) {
                        loop {
                            let j = group(k, '[', ']');
                            if j == k {
                                break;
                            }
                            k = j;
                        }
                        let name_at = k;
                        k = group(k, '{', '}');
                        // the arguments of an environment that prints none of them (a
                        // minipage's width, a table's columns, a bibliography's widest label)
                        let env: String = s[name_at.min(k)..k]
                            .iter()
                            .map(|c| c.1)
                            .filter(|c| *c != '{' && *c != '}')
                            .collect();
                        let silent = SILENT_ARGS.contains(&env.as_str())
                            || last_entry.is_some_and(|at| at >= pos(k));
                        let takes = match silent {
                            true => Some(usize::MAX),
                            false => super::wrapped::wrapper_arguments(&env),
                        };
                        if name == "begin"
                            && let Some(takes) = takes
                        {
                            for _ in 0..takes {
                                let j = group(group(k, '[', ']'), '{', '}');
                                if j == k {
                                    break;
                                }
                                k = j;
                            }
                            k = group(k, '[', ']');
                        }
                        // a table cell's span and column spec: \multicolumn{2}{c}{text}
                        if name == "multicolumn" || name == "multirow" {
                            k = group(k, '{', '}');
                        }
                        // \setcounter{name}{value}
                        if name == "setcounter" || name == "addtocounter" {
                            k = group(k, '{', '}');
                        }
                    }
                    i = k;
                } else {
                    if "&%$#_{}".contains(n) && n != '\0' {
                        emit(&mut v, n, i, i + 2);
                    } else if (n == ' ' || n == '\\') && space(&v) {
                        emit(&mut v, ' ', i, i + 2);
                    }
                    i += 2;
                }
            }
            '{' | '}' | '$' | '&' | '^' | '_' | '#' => i += 1,
            ' ' | '\t' | '\n' | '\r' | '~' => {
                if space(&v) {
                    emit(&mut v, ' ', i, i + 1);
                }
                i += 1;
            }
            '`' | '\'' if at(i + 1) == c => {
                emit(&mut v, '"', i, i + 2);
                i += 2;
            }
            '`' => {
                emit(&mut v, '\'', i, i + 1);
                i += 1;
            }
            '-' => {
                let n = if at(i + 1) == '-' {
                    if at(i + 2) == '-' { 3 } else { 2 }
                } else {
                    1
                };
                emit(&mut v, '-', i, i + n);
                i += n;
            }
            _ => {
                emit(&mut v, c, i, i + 1);
                i += 1;
            }
        }
    }
    v
}

/// Glyph characters as the source spells them: curly quotes and dashes fold to ASCII.
fn fold(c: char) -> char {
    match c {
        '“' | '”' | '„' => '"',
        '‘' | '’' | '`' => '\'',
        '–' | '—' | '‐' | '−' => '-',
        '\u{a0}' => ' ',
        _ => c,
    }
}

/// Cells of an alignment table filled at once: beyond them a text is cut where it surely matches.
const MAX_CELLS: usize = 1 << 20;

/// For each char of `a`, the index of the char of `b` it matches (LCS, breaking
/// ties in favour of letters, as a space tells nothing, and of contiguous runs so macro-generated
/// paragraphs like `\lipsum` do not scatter characters of nearby prose across unrelated words), or -1.
fn align(a: &[char], b: &[char]) -> Vec<i64> {
    let (n, m) = (a.len(), b.len());
    let mut out = vec![-1; n];
    if n == 0 || m == 0 {
        return out;
    }
    const BASE: u32 = 1 << 16;
    let step = |i: usize, j: usize| -> u32 {
        let same_word =
            i > 1 && j > 1 && a[i - 1] != ' ' && a[i - 2] != ' ' && fold(a[i - 2]) == b[j - 2];
        BASE + u32::from(a[i - 1] != ' ') + u32::from(same_word)
    };
    let w = m + 1;
    let mut dp = vec![0u32; (n + 1) * w];
    for i in 1..=n {
        let ca = fold(a[i - 1]);
        for j in 1..=m {
            let skip = dp[(i - 1) * w + j].max(dp[i * w + j - 1]);
            dp[i * w + j] = if ca == b[j - 1] {
                skip.max(dp[(i - 1) * w + j - 1] + step(i, j))
            } else {
                skip
            };
        }
    }
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        if fold(a[i - 1]) == b[j - 1] && dp[i * w + j] == dp[(i - 1) * w + j - 1] + step(i, j) {
            out[i - 1] = (j - 1) as i64;
            i -= 1;
            j -= 1;
        } else if dp[(i - 1) * w + j] >= dp[i * w + j - 1] {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    out
}

/// `align`, but of two places as good it takes the first, not the last: the block can go on over the
/// next page.
fn align_after(a: &[char], b: &[char]) -> Vec<i64> {
    let turn = |s: &[char]| s.iter().rev().copied().collect::<Vec<_>>();
    let last = b.len() as i64 - 1;
    let out = align(&turn(a), &turn(b)).into_iter().rev();
    out.map(|v| if v < 0 { v } else { last - v }).collect()
}

/// `align` for a page's text and the source of a block that may go on over many pages: both are
/// cut at the words that are once in each, and what is between them aligned.
fn align_long(a: &[char], b: &[char]) -> Vec<i64> {
    let mut out = vec![-1; a.len()];
    let mut todo = vec![(0..a.len(), 0..b.len())];
    while let Some((x, y)) = todo.pop() {
        if x.is_empty() || y.is_empty() {
            continue;
        }
        let (pa, pb) = (&a[x.clone()], &b[y.clone()]);
        if x.len() * y.len() <= MAX_CELLS {
            let part = match x.start > 0 && x.end == a.len() {
                true => align_after(pa, pb),
                false => align(pa, pb),
            };
            for (slot, v) in out[x].iter_mut().zip(part).filter(|(_, v)| *v >= 0) {
                *slot = y.start as i64 + v;
            }
            continue;
        }
        let (wa, wb) = (words(pa), words(pb));
        let sure = shared_words(&spelled(pa, &wa), &spelled(pb, &wb));
        if sure.is_empty() {
            // nothing to cut at: as far through the source as through the page
            let len = x.len().min(600);
            let width = (MAX_CELLS / len).min(y.len());
            for from in x.clone().step_by(len) {
                let mid = y.start + y.len() * (from + len / 2 - x.start) / x.len();
                let start = mid.saturating_sub(width / 2).clamp(y.start, y.end - width);
                todo.push((from..(from + len).min(x.end), start..start + width));
            }
            continue;
        }
        // the page's text before the first of them and after the last is beside them in the source,
        // which goes on over the pages around
        let near = |len: usize| 2 * len + 400;
        let (mut i, mut j) = (x.start, y.start);
        for (p, q) in super::blocks::rising(&sure, wb.len(), |_| 1) {
            let (mut p, mut q) = (x.start + wa[p].start, y.start + wb[q].start);
            if p < i || q < j {
                continue;
            }
            let (from_p, from_q) = (p, q);
            while p > i && q > j && fold(a[p - 1]) == b[q - 1] {
                (p, q) = (p - 1, q - 1);
            }
            let start = match i {
                0 => j.max(q.saturating_sub(near(p))),
                _ => j,
            };
            todo.push((i..p, start..q));
            (i, j) = (from_p, from_q);
            while i < x.end && j < y.end && fold(a[i]) == b[j] {
                (i, j) = (i + 1, j + 1);
            }
            for (slot, k) in out[p..i].iter_mut().zip(q..) {
                *slot = k as i64;
            }
        }
        let end = match x.end == a.len() {
            true => y.end.min(j + near(x.end - i)),
            false => y.end,
        };
        todo.push((i..x.end, j..end));
    }
    out
}

/// Where the words of `text` are; in a script without spaces, its characters.
pub(super) fn words(text: &[char]) -> Vec<Range<usize>> {
    let one = |c: char| c.is_alphanumeric() && !super::caret::spaceless(c);
    let mut end = 0;
    text.chunk_by(|a, b| one(*a) && one(*b))
        .filter_map(|w| {
            end += w.len();
            w[0].is_alphanumeric().then_some(end - w.len()..end)
        })
        .collect()
}

pub(super) fn spelled<'a>(text: &'a [char], words: &[Range<usize>]) -> Vec<&'a [char]> {
    words.iter().map(|w| &text[w.clone()]).collect()
}

/// Where three words in a row are the same in `a` and `b` and nowhere else in either.
pub(super) fn shared_words(a: &[&[char]], b: &[&[char]]) -> Vec<(usize, usize)> {
    super::blocks::once_in_both(a.windows(3), b.windows(3))
}

/// Matches of `align` that tell nothing, taken out.
fn prune(a: &[char], out: &mut [i64]) {
    let a1 = a.len();
    // Prune a lone character torn off an adjacent source token across a wide unmapped macro span.
    let raw = out.to_vec();
    for idx in 0..a1 {
        if raw[idx] < 0 {
            continue;
        }
        let near_lo = idx.saturating_sub(16);
        let near_hi = (idx + 17).min(a1);
        let isolated = (near_lo..near_hi).all(|k| k == idx || raw[k] < 0 || a[k] == ' ');
        if !isolated {
            continue;
        }
        let prev = (0..idx).rev().find(|&k| raw[k] >= 0 && a[k] != ' ');
        let next = (idx + 1..a1).find(|&k| raw[k] >= 0 && a[k] != ' ');
        let torn = prev.is_some_and(|p| idx - p > 24 && (raw[idx] - raw[p]).abs() <= 2)
            || next.is_some_and(|nx| nx - idx > 24 && (raw[nx] - raw[idx]).abs() <= 2);
        if torn {
            out[idx] = -1;
        }
    }
    // A space floating inside unmatched macro text (touching no matched glyph on either side)
    // carries no position of its own.
    for idx in 0..a1 {
        if out[idx] >= 0
            && a[idx] == ' '
            && (idx == 0 || out[idx - 1] < 0)
            && (idx + 1 >= a1 || out[idx + 1] < 0)
        {
            out[idx] = -1;
        }
    }
}

/// The visible-source char each char of `gt.text` shows (-1 for none).
fn char_map(gt: &GlyphText, vis: &Visible) -> Vec<i64> {
    if vis.notes.is_empty() || gt.paragraphs.len() < 2 {
        return matches(&gt.text, &vis.text);
    }
    // a footnote is at the foot of the page and in the middle of its paragraph's source: it is
    // matched on its own, or one of the two would be with nothing
    let sides = sides(vis);
    let mut printed: Vec<Vec<usize>> = vec![vec![]; sides.len()];
    let ends = gt.paragraphs[1..].iter().copied().chain([gt.text.len()]);
    for (start, end) in gt.paragraphs.iter().copied().zip(ends) {
        printed[side_of(&sides, &gt.text[start..end])].extend(start..end);
    }
    let mut out = vec![-1; gt.text.len()];
    for (side, printed) in sides.iter().zip(printed) {
        let text: Vec<char> = printed.iter().map(|&k| gt.text[k]).collect();
        for (k, v) in printed.into_iter().zip(matches(&text, &side.text)) {
            out[k] = usize::try_from(v).map_or(-1, |v| side.at[v] as i64);
        }
    }
    out
}

/// The text of a source, or of a footnote in it: its chars, where they are in the whole, and its
/// words.
#[derive(Default)]
struct Side {
    text: Vec<char>,
    at: Vec<usize>,
    words: HashSet<Vec<char>>,
}

/// The text of `vis` without its footnotes, then each footnote.
fn sides(vis: &Visible) -> Vec<Side> {
    let mut out = vec![Side::default()];
    out.resize_with(1 + vis.notes.len(), Side::default);
    let mut note = 0;
    for (at, (&c, start)) in vis.text.iter().zip(&vis.start).enumerate() {
        while vis.notes.get(note).is_some_and(|n| n.end <= *start) {
            note += 1;
        }
        let inside = vis.notes.get(note).is_some_and(|n| n.start <= *start);
        let side = &mut out[if inside { note + 1 } else { 0 }];
        side.text.push(c);
        side.at.push(at);
    }
    for side in &mut out {
        side.words = word_set(&side.text);
    }
    out
}

fn word_set(text: &[char]) -> HashSet<Vec<char>> {
    words(text).into_iter().map(|w| text[w].to_vec()).collect()
}

/// Which of `sides` a printed paragraph is, by the words they share; the text when that is as near.
fn side_of(sides: &[Side], printed: &[char]) -> usize {
    let words = word_set(printed);
    let shared = |k: &usize| words.intersection(&sides[*k].words).count();
    (0..sides.len()).rev().max_by_key(shared).unwrap_or(0)
}

/// For each of `rows`, where in `src` the footnote it is a line of is written.
pub(super) fn note_rows(rows: &[&Row], src: &str) -> Vec<Option<usize>> {
    let vis = visible_source(src);
    let sides = sides(&vis);
    let par = |r: &&Row| r.dl.lines[r.line].par;
    let paragraphs = rows.chunk_by(|a, b| par(a) == par(b));
    let mut out = vec![];
    for lines in paragraphs {
        let note = side_of(&sides, &glyph_chars(lines)).checked_sub(1);
        let at = note.map(|n| vis.notes[n].start);
        out.resize(out.len() + lines.len(), at);
    }
    out
}

/// For each char of `printed` the char of `written` it shows (-1 for none).
fn matches(printed: &[char], written: &[char]) -> Vec<i64> {
    let (n, m) = (printed.len(), written.len());
    let mut matched = match n * m <= MAX_CELLS {
        true => {
            let mut all = align(printed, written);
            // the last words of a page whose block goes on over the next
            let sure = |w: &[i64]| w[0] >= 0 && w.windows(2).all(|p| p[1] == p[0] + 1);
            if let Some(i) = all.windows(12).rposition(sure).map(|i| i + 12)
                && let j = all[i - 1] as usize + 1
                && m - j > n - i
            {
                let rest = align_after(&printed[i..], &written[j..]).into_iter();
                let rest = rest.map(|v| if v < 0 { v } else { j as i64 + v });
                all.splice(i.., rest);
            }
            all
        }
        false => align_long(printed, written),
    };
    prune(printed, &mut matched);
    // ties can put a letter on the same letter in nearby markup (an option, a key): each word
    // that the alignment actually matched settles as a whole, at its whole-word occurrence in the
    // source nearest where the alignment points, keeping monotonic order.
    let mut at = matched.clone();
    let mut ws = 0;
    while ws < n {
        let mut we = ws;
        while we < n && printed[we] != ' ' {
            we += 1;
        }
        let word: Vec<char> = printed[ws..we].iter().map(|&c| fold(c)).collect();
        let matched_chars = matched[ws..we].iter().filter(|&&v| v >= 0).count();
        if !word.is_empty() && word.len() <= m && matched_chars * 2 >= word.len() {
            let near = nearest_match(&matched, ws);
            let lo_bound = (0..ws).rev().find_map(|i| (at[i] >= 0).then_some(at[i]));
            let hi_bound = (we..n).find_map(|i| (matched[i] >= 0).then_some(matched[i]));
            let whole_word = |k: usize| {
                let l_ok =
                    k == 0 || !written[k - 1].is_alphanumeric() || !word[0].is_alphanumeric();
                let end = k + word.len();
                let r_ok = end == m
                    || !written[end].is_alphanumeric()
                    || !word.last().unwrap().is_alphanumeric();
                l_ok && r_ok
            };
            let from = lo_bound.map_or(0, |lo| lo as usize + 1);
            let to = hi_bound.map_or(m, |hi| hi as usize);
            let mut occ: Option<usize> = None;
            for k in (from..(to + 1).saturating_sub(word.len()))
                .filter(|&k| written[k..k + word.len()] == word[..] && whole_word(k))
                .take(256)
            {
                if occ.is_none()
                    || near
                        .is_some_and(|nr| (k as i64 - nr).abs() < (occ.unwrap() as i64 - nr).abs())
                {
                    occ = Some(k);
                }
            }
            if let Some(o) = occ {
                for (k, slot) in at[ws..we].iter_mut().enumerate() {
                    *slot = (o + k) as i64;
                }
            }
        }
        ws = we + 1;
    }
    at
}

/// The source index the alignment gives the matched char nearest `index`, shifted to `index`.
fn nearest_match(m: &[i64], index: usize) -> Option<i64> {
    if m[index] >= 0 {
        return Some(m[index]);
    }
    for d in 1.. {
        if index < d && index + d >= m.len() {
            return None;
        }
        if index >= d && m[index - d] >= 0 {
            return Some(m[index - d] + d as i64);
        }
        if index + d < m.len() && m[index + d] >= 0 {
            return Some(m[index + d] - d as i64);
        }
    }
    None
}

/// Byte offset in `src` (the block's source) of char `index` of `gt.text`, or just after it
/// when `after`. None when nothing around it matches.
pub fn source_offset(gt: &GlyphText, index: usize, after: bool, src: &str) -> Option<usize> {
    let vis = visible_source(src);
    let at = char_map(gt, &vis);
    let hit = |k: usize| usize::try_from(at[k]).ok();
    if let Some(v) = hit(index) {
        return Some(if after { vis.end[v] } else { vis.start[v] });
    }
    // printed by a macro: just after the matched text before it, else before the text after it
    (0..index)
        .rev()
        .find_map(|k| hit(k).map(|v| vis.end[v]))
        .or_else(|| (index + 1..at.len()).find_map(|k| hit(k).map(|v| vis.start[v])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{DisplayList, Line};
    use std::sync::Arc;

    const PT: f64 = 65536.0;

    /// A line of `text` at baseline `y` pt: a space is a 3.3pt gap, every glyph 5pt wide.
    fn row(text: &str, y: f64) -> Row {
        let mut items = vec![];
        let mut x = 0.0;
        for ch in text.chars() {
            if ch == ' ' {
                x += 3.3 * PT;
                continue;
            }
            items.push(serde_json::json!([
                "g",
                1,
                ch as u32,
                1,
                x,
                y * PT,
                5.0 * PT,
                0
            ]));
            x += 5.0 * PT;
        }
        let dl: DisplayList = serde_json::from_value(serde_json::json!({"fonts": {"1": {"id": 1, "size": 10.0 * PT}}, "lines": [], "other": []})).unwrap();
        let line = Line {
            unit: None,
            par: None,
            x: 0.0,
            y: y * PT,
            w: x,
            h: 7.0 * PT,
            d: 2.0 * PT,
            gsign: 1,
            items,
        };
        Row {
            dl: Arc::new(DisplayList {
                lines: vec![line],
                ..dl
            }),
            line: 0,
            dx: 0.0,
            dy: 0.0,
        }
    }

    fn text(gt: &GlyphText) -> String {
        gt.text.iter().collect()
    }

    #[test]
    fn the_plain_text_is_the_glyph_text() {
        let rows = [row("office hours, 5 pm", 10.0), row("then home", 22.0)];
        let rows: Vec<&Row> = rows.iter().collect();
        let plain = plain_text_of(&rows);
        assert_eq!(plain, "office hours, 5 pm then home");
        assert_eq!(plain, glyph_text_of(&rows).text.iter().collect::<String>());
    }

    /// Where a page has the lines of a footnote after those of the paragraph it is in, each word of
    /// both is the source's.
    #[test]
    fn a_footnote_is_matched_apart_from_its_paragraph() {
        let note = "Read from the second table of the first report, not the later one.";
        let src = format!("We kept the rate\\footnote{{{note}}} at two heats for each sample.");
        let of = |mut row: Row, par: i64| {
            let mut dl = (*row.dl).clone();
            dl.lines[0].par = Some(par);
            row.dl = Arc::new(dl);
            row
        };
        let rows = [
            of(row("We kept the rate 1 at two", 10.0), 2),
            of(row("heats for each sample.", 22.0), 2),
            of(row(&format!("1 {note}"), 600.0), 1),
        ];
        let gt = glyph_text_of(&rows.iter().collect::<Vec<_>>());
        let from = char_sources(&gt, &src);
        let mut at = 0;
        for word in text(&gt).split(' ') {
            if word != "1" {
                let is = from[at].clone().unwrap().start;
                assert_eq!(src.get(is..is + word.len()), Some(word), "{at}");
                let noted = src.find(note).unwrap()..src.find(note).unwrap() + note.len();
                let in_note = at > "We kept the rate 1 at two heats for each sample.".len();
                assert_eq!(noted.contains(&is), in_note, "{word}");
            }
            at += word.chars().count() + 1;
        }
    }

    #[test]
    fn main_font_is_the_body_font() {
        let r = row("ab cd", 10.0);
        assert_eq!(main_font(&[&r]).and_then(|f| f.size), Some(10.0 * PT));
        assert!(main_font(&[]).is_none());
    }

    #[test]
    fn environment_arguments_that_print_nothing_are_markup() {
        let v = visible_source(
            "\\begin{minipage}[t]{0.52\\textwidth}x \\begin{tabular}{@{}cc@{}}a & b\\end{tabular}",
        );
        assert_eq!(v.text.iter().collect::<String>(), "x a b");
        let v = visible_source("\\begin{spacing}{1.5}x\\end{spacing}");
        assert_eq!(v.text.iter().collect::<String>(), "x");
        // a theorem-like environment's title prints
        let v = visible_source("\\begin{definition}{Flowchart} text");
        assert_eq!(v.text.iter().collect::<String>(), "Flowchart text");
    }

    #[test]
    fn plain_text_has_a_line_per_paragraph() {
        assert_eq!(
            plain_text("Some \\textbf{bold}\ntext.\n\n50\\% more"),
            "Some bold text.\n50% more"
        );
    }

    #[test]
    fn visible_source_drops_markup() {
        let v = visible_source(
            "Hello \\textbf{world} see~\\ref{sec:x} % note\nnext \\& \\cite[p.~2]{k} ``q'' a--b",
        );
        assert_eq!(
            v.text.iter().collect::<String>(),
            "Hello world see next & \"q\" a-b"
        );
        let dash = v.text.iter().position(|&c| c == '-').unwrap();
        assert_eq!(v.end[dash] - v.start[dash], 2);
    }

    /// The last word of a page is the one after the words before it, not the same word further on
    /// in a paragraph that goes on over the page.
    #[test]
    fn a_page_ends_where_its_words_do() {
        let src = "Rods carry heat to the end of the bench and from the bench to the wall.";
        let page = row("Rods carry heat to the", 700.0);
        let srcs = char_sources(&glyph_text_of(&[&page]), src);
        let whole: Vec<_> = (0..22).map(|i| Some(i..i + 1)).collect();
        assert_eq!(srcs, whole);
    }

    #[test]
    fn click_lands_on_the_source_character() {
        let src = "Hello \\textbf{world}\nsee  \\emph{next} line";
        let (a, b) = (row("Hello world", 100.0), row("see next line", 112.0));
        let gt = glyph_text_of(&[&a, &b]);
        assert_eq!(text(&gt), "Hello world see next line");
        let idx = |s: &str| text(&gt).find(s).unwrap();
        assert_eq!(source_offset(&gt, idx("w"), false, src), src.find("world"));
        assert_eq!(
            source_offset(&gt, idx("d"), true, src),
            Some(src.find("world").unwrap() + 5)
        );
        assert_eq!(
            source_offset(&gt, idx("next") + 1, false, src),
            Some(src.find("next").unwrap() + 1)
        );
        // a click inside the second glyph of "world"
        let (i, _) = char_at(&gt, 5.0 * 5.0 * PT + 3.3 * PT + 7.0 * PT, 98.0 * PT).unwrap();
        assert_eq!(gt.text[i], 'o');
    }

    #[test]
    fn a_long_block_maps_all_its_page_not_just_the_middle() {
        let words: Vec<String> = (0..3000).map(|i| format!("w{i}")).collect();
        let src = words.join(" ");
        // the page shows the block's first 2000 words, 20 to a line
        let lines: Vec<String> = words[..2000].chunks(20).map(|c| c.join(" ")).collect();
        let rows: Vec<Row> = (0..lines.len())
            .map(|i| row(&lines[i], 12.0 * i as f64))
            .collect();
        let gt = glyph_text_of(&rows.iter().collect::<Vec<_>>());
        assert!(gt.text.len() * src.len() > MAX_CELLS);
        let srcs = char_sources(&gt, &src);
        for (i, ch) in gt.text.iter().enumerate().filter(|(_, c)| **c != ' ') {
            let r = srcs[i]
                .clone()
                .unwrap_or_else(|| panic!("char {i} unmapped"));
            assert_eq!(src[r].chars().next(), Some(*ch), "char {i}");
        }
        let w = text(&gt).find("w1500").unwrap();
        assert_eq!(srcs[w].as_ref().map(|r| r.start), src.find("w1500 "));
    }

    #[test]
    fn the_caret_stands_beside_text_not_inside_macros_or_math() {
        use crate::document::caret::{CharMap, char_map};
        let src = "see $x$ and \\ref{s} more";
        let r = row("see x and 3 more", 100.0);
        let m = char_map(&glyph_text_of(&[&r]), src, 0);
        let offs: Vec<usize> = m.stops.iter().map(|s| s.off).collect();
        assert!(offs.contains(&src.find("and").unwrap()));
        assert!(offs.contains(&src.find("more").unwrap()));
        // nowhere inside the formula
        let x = src.find('x').unwrap();
        assert!(!offs.contains(&x) && !offs.contains(&(x + 1)));
        let stop = |m: &CharMap, off: usize| {
            m.stops
                .iter()
                .position(|s| s.off == off)
                .unwrap_or_else(|| {
                    panic!(
                        "no stop at {off}: {:?}",
                        m.stops.iter().map(|s| s.off).collect::<Vec<_>>()
                    )
                })
        };
        // a space goes as the source's whitespace beside the caret; a letter as itself
        let and = src.find("and").unwrap() + 3;
        assert_eq!(m.deletion(stop(&m, and), false, src), Some(and..and + 1));
        let more = src.find("more").unwrap();
        assert_eq!(m.deletion(stop(&m, more), true, src), Some(more - 1..more));
        assert_eq!(m.deletion(stop(&m, 3), true, src), Some(2..3));
        // a reference goes whole, from either side
        let src = "a\\ref{s}b";
        let r = row("a3b", 100.0);
        let m = char_map(&glyph_text_of(&[&r]), src, 0);
        assert_eq!(m.deletion(stop(&m, 1), false, src), Some(1..8));
        assert_eq!(m.deletion(stop(&m, 8), true, src), Some(1..8));
        // a click lands on the nearest stop
        let i = m.stop_near(0.0, 98.0 * PT).unwrap();
        assert_eq!(m.stops[i].off, 0);
        // at a block's edge a macro's text goes only as far as the block, and only whole
        let src = "\\section*{Title \\hl}";
        let r = row("Title [HL]", 100.0);
        let m = char_map(&glyph_text_of(&[&r]), src, 0);
        let end = src.find("\\hl").unwrap();
        assert_eq!(
            m.deletion(stop(&m, end - 1), false, src),
            Some(15..16),
            "the space first"
        );
        assert_eq!(
            m.deletion(stop(&m, end), false, src),
            Some(16..19),
            "then \\hl, not the brace"
        );
        // a numbered heading's number is LaTeX's: the first stop is before the title
        let src = "\\section{B1 Intro}";
        let r = row("1 B1 Intro", 100.0);
        let m = char_map(&glyph_text_of(&[&r]), src, 0);
        assert_eq!(m.stops[0].off, src.find('B').unwrap());
        // text an environment prints before the caret (its title) is no piece to delete
        let src = "\\begin{note}{Plan} text";
        let r = row("Note (Plan): text", 100.0);
        let m = char_map(&glyph_text_of(&[&r]), src, 0);
        let p = src.find("Plan").unwrap();
        assert_eq!(m.deletion(stop(&m, p), true, src), None);
    }

    /// What a Backspace (`back`) or Delete removes at source offset `off` of `src`, printed as `page`.
    fn deleted(page: &str, src: &str, off: usize, back: bool) -> Option<Range<usize>> {
        let m = crate::document::caret::char_map(&glyph_text_of(&[&row(page, 100.0)]), src, 0);
        let stop = m.stops.iter().position(|s| s.off == off).expect("a stop");
        m.deletion(stop, back, src)
    }

    #[test]
    fn backspace_never_joins_a_word_to_a_command() {
        // the one space ends `\small`, which goes with it
        let src = "a {\\small x} b";
        assert_eq!(deleted("a x b", src, 10, true), Some(3..10));
        // of two, the first stays
        let src = "a {\\small  x} b";
        assert_eq!(deleted("a x b", src, 11, true), Some(10..11));
    }

    #[test]
    fn backspace_after_a_comment_leaves_it_its_line() {
        let gone = |src: &str| {
            let mut s = src.to_string();
            s.replace_range(deleted("ab cd", src, src.len() - 2, true)?, "");
            Some(s)
        };
        let out = |s: &str| Some(s.to_string());
        assert_eq!(gone("ab % see \\x\ncd"), out("ab% see \\x\ncd"));
        assert_eq!(gone("ab\n% a\n  % b\ncd"), out("ab% a\n  % b\ncd"));
        // (two paragraphs of an item)
        assert_eq!(gone("ab % a\n\ncd"), out("ab % a\ncd"));
    }

    #[test]
    fn of_two_formulas_side_by_side_the_one_at_the_caret_goes() {
        assert_eq!(deleted("a m vb", "a $m$ $v$b", 9, true), Some(6..9));
        assert_eq!(deleted("am v b", "a$m$ $v$ b", 1, false), Some(1..4));
    }

    /// As in a list item, where the formula is no block of its own.
    #[test]
    fn a_display_formula_in_a_block_goes_whole() {
        let src = "So\n\\[ ab \\]\nend";
        assert_eq!(deleted("So ab end", src, 8, true), Some(3..11));
        assert_eq!(deleted("So ab end", src, 6, false), Some(3..11));
    }

    #[test]
    fn a_ligature_is_its_letters_in_the_source() {
        let (page, src) = (
            "ﬁrst ﬂow oﬃce aﬀect baﬄe",
            "first flow office affect baffle",
        );
        let gt = glyph_text_of(&[&row(page, 100.0)]);
        assert_eq!(text(&gt), src);
        let each: Vec<_> = (0..src.len()).map(|i| Some(i..i + 1)).collect();
        assert_eq!(char_sources(&gt, src), each);
        // a click in its left half and in its right half
        for (x, letter) in [(1.25, 0), (3.75, 1)] {
            assert_eq!(char_at(&gt, x * PT, 98.0 * PT).unwrap().0, letter);
        }
        let m = crate::document::caret::char_map(&gt, src, 0);
        assert!(
            [0, 1, 2]
                .iter()
                .all(|at| m.stops.iter().any(|s| s.off == *at))
        );
    }

    #[test]
    fn macro_text_maps_after_the_text_before_it() {
        let src = "see Section~\\ref{sec:intro} for more";
        let r = row("see Section 3 for more", 100.0);
        let gt = glyph_text_of(&[&r]);
        assert_eq!(
            source_offset(&gt, text(&gt).find('3').unwrap(), false, src),
            src.find("~\\ref")
        );
        assert_eq!(
            source_offset(&gt, text(&gt).find("for").unwrap(), false, src),
            src.find("for")
        );
    }

    #[test]
    fn lipsum_and_verbatim_do_not_scatter_prose_matches() {
        let src = "\\lipsum[4]\n\\emph{center of percussion} [Brody 1986], \\lipsum[5]";
        let r1 = row(
            "Quisque ullamcorper placerat ipsum in at on a et nonummy.",
            100.0,
        );
        let r2 = row(
            "center of percussion [Brody 1986], Fusce mauris in at on.",
            112.0,
        );
        let gt = glyph_text_of(&[&r1, &r2]);
        let srcs = char_sources(&gt, src);
        let full = text(&gt);
        let prose_start = full.find("center of percussion").unwrap();
        let prose_end = prose_start + "center of percussion [Brody 1986],".len();
        assert!(
            srcs[..prose_start].iter().all(Option::is_none),
            "leading \\lipsum must remain unmapped: {:?}",
            &srcs[..prose_start]
        );
        assert!(
            srcs[prose_end..].iter().all(|s| s.is_none()),
            "trailing \\lipsum must remain unmapped: {:?}",
            &srcs[prose_end..]
        );
        assert_eq!(
            srcs[prose_start].as_ref().map(|r| r.start),
            src.find("center")
        );

        let report = "\\begin{ReportAiUse}{9}\n\\bibitem{AI1}\nBing AI\n\\begin{lstlisting}[language=python]\ndef selection_sort(arr):\n    min_idx = i\n\\end{lstlisting}\nAfter listing.\n\\end{ReportAiUse}";
        let lr1 = row("Bing AI", 100.0);
        let lr2 = row("def selection_sort(arr):", 112.0);
        let lr3 = row("min_idx = i", 124.0);
        let lr4 = row("After listing.", 136.0);
        let lgt = glyph_text_of(&[&lr1, &lr2, &lr3, &lr4]);
        let m = crate::document::caret::char_map(&lgt, report, 0);
        // prose before and after lstlisting has caret stops; lstlisting code itself is an atom
        let code_range = (report.find("\\begin{lstlisting}").unwrap() + 1)
            ..report.find("\\end{lstlisting}").unwrap();
        assert!(
            m.stops
                .iter()
                .any(|s| s.off == report.find("Bing").unwrap())
        );
        assert!(
            m.stops
                .iter()
                .any(|s| s.off == report.find("After").unwrap())
        );
        assert!(
            m.stops.iter().all(|s| !code_range.contains(&s.off)),
            "no prose caret stop inside lstlisting: {:?}",
            m.stops
        );

        assert_eq!(
            plain_text("What's \\LaTeX? The \\TeX{}book\\ldots"),
            "What's LaTeX? The TeXbook…"
        );
    }
}
