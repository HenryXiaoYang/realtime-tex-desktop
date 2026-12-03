// Editing typeset text with a caret, apart from any UI: where the caret can stand among a block's
// glyphs (and the source offset each spot is), and the source edits that typing, Enter, Tab and
// Backspace make: escaped text, list items, paragraph breaks that close and reopen formatting.
use super::glyphmap::{self, GlyphText};
use crate::engine::FontDesc;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Where the caret goes in an edit's text (removed before it is applied).
pub const MARK: char = '\u{E001}';

/// A char of a block's typeset text.
pub struct Char {
    pub ch: char,
    /// The source bytes it shows (absolute); None for text a macro printed, or inline math.
    pub src: Option<Range<usize>>,
    /// x, baseline y, width, font size (sp); a space TeX set as glue gets the gap it fills.
    pub bbox: [f64; 4],
    /// It is a glyph, not such a gap.
    pub glyph: bool,
    /// The font the glyph is set in.
    pub font: Option<FontDesc>,
}

/// A spot the caret can stand at: between chars `k - 1` and `k`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub k: usize,
    pub off: usize,
    pub x: f64,
    pub y: f64,
    pub size: f64,
}

pub struct CharMap {
    pub chars: Vec<Char>,
    pub stops: Vec<Stop>,
    /// The block's source bytes.
    pub range: Range<usize>,
}

/// The caret map of a block's rows on one page: `gt` their glyphs, `src` the block's source,
/// which starts at byte `base` of the file.
pub fn char_map(gt: &GlyphText, src: &str, base: usize) -> CharMap {
    let boxes = glyphmap::char_boxes(gt);
    let fonts = glyphmap::char_fonts(gt);
    let srcs = glyphmap::char_sources(gt, src);
    let math = atom_regions(src);
    // a numbered heading starts with LaTeX's number, which could match a digit of its title
    let numbered = HEADINGS.iter().any(|h| {
        src.strip_prefix('\\')
            .and_then(|r| r.strip_prefix(h))
            .is_some_and(|r| r.starts_with(['{', '[']))
    });
    let number = if numbered {
        gt.text.iter().position(|c| *c == ' ').unwrap_or(0)
    } else {
        0
    };
    let n = gt.text.len();
    let mut chars = Vec::with_capacity(n);
    for i in 0..n {
        let prev = boxes[..i].iter().rev().find_map(|b| *b);
        let next = boxes[i + 1..].iter().find_map(|b| *b);
        let bbox = match (boxes[i], prev, next) {
            (Some(b), ..) => b,
            // a gap on one line spans to the next glyph; at a line end it has no width
            (None, Some(p), Some(q)) if (p[1] - q[1]).abs() < 0.3 * p[3] => {
                [p[0] + p[2], p[1], (q[0] - p[0] - p[2]).max(0.0), p[3]]
            }
            (None, Some(p), _) => [p[0] + p[2], p[1], 0.0, p[3]],
            (None, None, Some(q)) => [q[0], q[1], 0.0, q[3]],
            (None, None, None) => continue,
        };
        // math and TikZ are edited as source: their chars stand for the whole, like a macro's
        let src = srcs[i]
            .clone()
            .filter(|_| i >= number)
            .filter(|r| !math.iter().any(|m| m.start < r.start && r.end <= m.end))
            .map(|r| r.start + base..r.end + base);
        chars.push(Char {
            ch: gt.text[i],
            src,
            bbox,
            glyph: boxes[i].is_some(),
            font: fonts[i].clone(),
        });
    }
    let mut stops: Vec<Stop> = vec![];
    for k in 0..=chars.len() {
        let (l, r) = (k.checked_sub(1).map(|i| &chars[i]), chars.get(k));
        // inside a macro's text or a formula there is no spot; after one, only before a glyph
        if l.is_some_and(|c| c.src.is_none()) && r.is_none_or(|c| !c.glyph) {
            continue;
        }
        // after a char (typing there takes its formatting), but a space TeX set as glue maps
        // loosely: before a glyph it is that glyph's start
        let after = l
            .filter(|c| c.glyph || r.is_none_or(|r| r.src.is_none()))
            .and_then(|c| c.src.as_ref().map(|s| s.end));
        let Some(off) = after.or_else(|| r.and_then(|c| c.src.as_ref().map(|s| s.start))) else {
            continue;
        };
        // before a glyph at its left edge (the start of a wrapped line), else after the char
        let (x, y, size) = match (l, r) {
            (_, Some(c)) if c.glyph => (c.bbox[0], c.bbox[1], c.bbox[3]),
            (Some(c), _) => (c.bbox[0] + c.bbox[2], c.bbox[1], c.bbox[3]),
            (None, Some(c)) => (c.bbox[0], c.bbox[1], c.bbox[3]),
            (None, None) => continue,
        };
        if stops.iter().all(|s| s.off != off) {
            stops.push(Stop { k, off, x, y, size });
        }
    }
    CharMap {
        chars,
        stops,
        range: base..base + src.len(),
    }
}

impl CharMap {
    /// The stop for source offset `off` of `src`: the one at it, else the last one before it
    /// (text typed there, not typeset yet), but the next one when only markup comes before that
    /// and a line ends before the caret (`\\item |\\textbf{text}`, a new paragraph).
    pub fn stop_for(&self, off: usize, src: &str) -> Option<usize> {
        if let Some(i) = self.stops.iter().position(|s| s.off == off) {
            return Some(i);
        }
        let at = |pick: Option<(usize, &Stop)>| pick.map(|(i, _)| i);
        let prev = at(self
            .stops
            .iter()
            .enumerate()
            .filter(|(_, s)| s.off <= off)
            .max_by_key(|(_, s)| s.off));
        let next = at(self
            .stops
            .iter()
            .enumerate()
            .filter(|(_, s)| s.off > off)
            .min_by_key(|(_, s)| s.off));
        let breaks = |t: &str| t.contains("\\item") || t.contains("\n\n") || t.contains("\\\\");
        if let Some(n) = next
            && src
                .get(off..self.stops[n].off)
                .is_some_and(|t| !glyphmap::has_visible(t))
            && prev.is_none_or(|p| src.get(self.stops[p].off..off).is_some_and(breaks))
        {
            return Some(n);
        }
        prev
    }

    /// The stop nearest (`x`, `y`) sp: on the nearest line, then the nearest across.
    pub fn stop_near(&self, x: f64, y: f64) -> Option<usize> {
        nearest_stop(&self.stops, x, y)
    }

    /// The source a Backspace (`back`) or Delete at stop `i` removes: the char beside it, or the
    /// whole macro or formula it is part of. None at the block's edge.
    pub fn deletion(&self, i: usize, back: bool, src: &str) -> Option<Range<usize>> {
        let r = self.deletion_at(i, back, src)?;
        // a display formula goes whole, as an inline one does: Backspace through its TeX piece by
        // piece would leave `\frac{^}{dt^2}`, which no longer typesets
        let shown = super::blocks::split_display_math(src, self.range.clone());
        let hit = shown
            .into_iter()
            .find(|(m, math)| *math && r.start < m.end && r.end > m.start);
        Some(hit.map_or(r, |(m, _)| m))
    }

    fn deletion_at(&self, i: usize, back: bool, src: &str) -> Option<Range<usize>> {
        let Stop { k, off, .. } = *self.stops.get(i)?;
        let at = if back { k.checked_sub(1)? } else { k };
        let c = self.chars.get(at)?;
        // a space TeX set as glue maps loosely: the source's whitespace beside the caret
        if !c.glyph {
            let ws = if back {
                off - src.get(..off)?.trim_end().len()
            } else {
                src.get(off..)?.len() - src.get(off..)?.trim_start().len()
            };
            if ws > 0 {
                let (a, b) = if back {
                    (off - ws, off)
                } else {
                    (off, off + ws)
                };
                // the space that ends a control word (`{\small x`): with it gone the word would
                // read `\smallx`, so one space stays, or the whole declaration goes
                if let Some(word) = control_word_before(src, a)
                    && src[b..].starts_with(|c: char| c.is_alphabetic())
                {
                    return if ws > 1 {
                        Some(a + 1..b)
                    } else if back && word.len() > 1 && !src[word.clone()].ends_with("selectfont") {
                        Some(word.start..b)
                    } else {
                        None
                    };
                }
                return Some(a..b);
            }
        }
        if let Some(r) = &c.src {
            return Some(r.clone());
        }
        // an atom: from the end of the glyph before it to the start of the glyph after it
        let mapped = |c: &Char| c.src.clone().filter(|_| c.glyph);
        let lo = self.chars[..at]
            .iter()
            .rev()
            .find_map(|c| mapped(c).map(|s| s.end));
        let hi = self.chars[at..]
            .iter()
            .find_map(|c| mapped(c).map(|s| s.start));
        // at the block's edge, up to its edge: never past it
        let (lo, hi) = match (lo, hi) {
            (Some(a), Some(b)) if a < b => (a, b),
            (Some(a), None) => (a, self.range.end),
            (None, Some(b)) => (self.range.start, b),
            _ => return None,
        };
        let t = src.get(lo..hi)?;
        let mut start = lo + (t.len() - t.trim_start().len());
        let mut end = (start + t.trim().len()).max(start);
        // the closing braces of the groups it sits in (a heading's) are not its own
        while depth(&src[start..end]) < 0 && src[..end].ends_with('}') {
            end = src[start..end - 1].trim_end().len() + start;
        }
        while depth(&src[start..end]) > 0 && src[start..].starts_with('{') {
            start += 1;
        }
        // only a whole piece of TeX goes: no half group, environment or item
        let piece = &src[start..end];
        let whole = depth(piece) == 0
            && min_depth(piece) >= 0
            && !piece.contains("\\begin")
            && !piece.contains("\\end")
            && !piece.contains("\\item")
            && !piece.is_empty();
        if !whole {
            return None;
        }
        // formulas side by side (what was between them deleted): the one beside the caret goes
        let parts = inline_formulas(piece);
        if parts.len() > 1 {
            let p = if back { parts.last() } else { parts.first() }?;
            return Some(start + p.start..start + p.end);
        }
        Some(start..end)
    }
}

/// Whether the range `r` a Backspace (`back`) or Delete at `off` is about to remove is what was
/// beside the caret: touching it (only markup between), and no more than one visible character
/// besides formulas. A page's map of the text can lag behind the source while TeX catches up,
/// and a range from it may then be elsewhere, or far longer than a character.
pub fn sane_deletion(src: &str, r: &Range<usize>, off: usize, back: bool) -> bool {
    let Some(gone) = src.get(r.clone()) else {
        return false;
    };
    let gap = if back {
        src.get(r.end..off)
    } else {
        src.get(off..r.start)
    };
    if !gap.is_some_and(|g| !glyphmap::has_visible(g)) {
        return false;
    }
    // formulas go whole; of the rest, a character
    let (mut rest, mut chars) = (0, gone.chars().peekable());
    let (mut in_math, mut display) = (false, 0);
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let mut name = String::new();
                while let Some(&n) = chars.peek() {
                    if n.is_ascii_alphabetic() {
                        name.push(n);
                        chars.next();
                    } else {
                        break;
                    }
                }
                match name.as_str() {
                    "begin" | "end" => display += 1,
                    "" => {
                        // `\$`, `\%`, `\&`…: one visible character; `\'e`, `\"o`: an accent
                        if let Some(n) = chars.next()
                            && !in_math
                            && !"'`^\"~=.".contains(n)
                        {
                            rest += 1;
                        }
                    }
                    _ => {}
                }
            }
            '$' => in_math = !in_math,
            '{' | '}' | '[' | ']' => {}
            c if c.is_whitespace() => {}
            _ if in_math || display > 0 => {}
            _ => rest += 1,
        }
    }
    rest <= 1
}

/// What a Backspace (`back`) or Delete at `off` removes judged by the source alone: the plain
/// character beside the caret, or the `$…$` formula there. None where that is not plain
/// (a command, a brace): nothing is removed rather than guessed at.
pub fn source_deletion(src: &str, off: usize, back: bool) -> Option<Range<usize>> {
    let plain = |c: char| {
        !matches!(
            c,
            '\\' | '{' | '}' | '$' | '%' | '&' | '#' | '_' | '^' | '~'
        )
    };
    // a letter of a command's name (`\alp|ha`) is not a char of the text: cutting it leaves
    // `\alpa`, a command nobody wrote
    let in_name = |at: usize| {
        let head = &src[..at];
        let run = head.len()
            - head
                .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                .len();
        let before = &head[..head.len() - run];
        before.bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1
    };
    // a char right after a backslash is part of a control symbol (`\ `, `\,`, `\)`): cutting it
    // leaves a lone `\` that takes whatever follows
    let escaped = |at: usize| src[..at].bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1;
    // inside a formula (an equation's TeX, `$…$`): never char by char
    if super::math::formula_at(src, off).is_some_and(|f| f.start < off && off < f.end) {
        return None;
    }
    if back {
        let c = src.get(..off)?.chars().next_back()?;
        let start = off - c.len_utf8();
        // (nor one sign of a `$$`, which would leave a display formula open)
        if escaped(start) || (c == '$' && src[..start].ends_with('$')) {
            return None;
        }
        if c == '$' {
            // the formula that ends here: back to its opening sign, in this paragraph
            let para = src[..start].rfind("\n\n").map_or(0, |i| i + 2);
            let open = src[para..start].rfind('$').map(|i| para + i)?;
            return (!src[open..start].contains('\n')).then_some(open..off);
        }
        // (nor the space that ends a command's name: `\alpha y` would read `\alphay`)
        let glues = c.is_whitespace()
            && control_word_before(src, start).is_some()
            && src[off..].starts_with(|n: char| n.is_alphabetic());
        (plain(c) && c != '\n' && !glues && !(c.is_ascii_alphabetic() && in_name(off)))
            .then_some(start..off)
    } else {
        let c = src.get(off..)?.chars().next()?;
        if escaped(off) || (c == '$' && src[off + 1..].starts_with('$')) {
            return None;
        }
        if c == '$' {
            let end = src[off + 1..].find('$').map(|i| off + 1 + i + 1)?;
            return (!src[off..end].contains('\n')).then_some(off..end);
        }
        let glues = c.is_whitespace()
            && control_word_before(src, off).is_some()
            && src[off + c.len_utf8()..].starts_with(|n: char| n.is_alphabetic());
        (plain(c) && c != '\n' && !glues && !(c.is_ascii_alphabetic() && in_name(off + 1)))
            .then_some(off..off + c.len_utf8())
    }
}

/// `piece` as the `$…$` formulas it is made of, when it is nothing else (spaces between them
/// aside): their ranges. Empty for anything but such a run.
fn inline_formulas(piece: &str) -> Vec<Range<usize>> {
    let (mut out, mut open) = (vec![], None);
    let mut chars = piece.char_indices();
    while let Some((i, c)) = chars.next() {
        match (c, open) {
            ('\\', Some(_)) => {
                chars.next();
            }
            ('$', None) => open = Some(i),
            ('$', Some(a)) => {
                out.push(a..i + 1);
                open = None;
            }
            (c, None) if c.is_whitespace() => {}
            (_, None) => return vec![],
            _ => {}
        }
    }
    if open.is_some() { vec![] } else { out }
}

/// The control word (`\\small`) that ends right at `end` in `src`, if one does (not `\\\\x`, a line
/// break and a letter).
fn control_word_before(src: &str, end: usize) -> Option<Range<usize>> {
    let head = src.get(..end)?;
    let name = head.len()
        - head
            .trim_end_matches(|c: char| c.is_ascii_alphabetic())
            .len();
    let slashes = head[..head.len() - name]
        .bytes()
        .rev()
        .take_while(|&b| b == b'\\')
        .count();
    (name > 0 && slashes % 2 == 1).then(|| end - name - 1..end)
}

/// TeX still being typed, which would only make LaTeX choke (or, `\\` alone, print a space): a
/// command name at `at` (the caret, in bytes), or a brace left open.
pub fn unfinished(tex: &str, at: usize) -> bool {
    let at = (0..=at.min(tex.len()))
        .rev()
        .find(|&i| tex.is_char_boundary(i))
        .unwrap_or(0);
    let name = tex[..at].trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '@');
    let slashes = name.len() - name.trim_end_matches('\\').len();
    slashes % 2 == 1 || depth(tex) > 0
}

/// The brace depth `s` ends at (escaped braces aside).
fn depth(s: &str) -> i64 {
    brace_depths(s).last().copied().unwrap_or(0)
}

/// The lowest brace depth `s` reaches.
fn min_depth(s: &str) -> i64 {
    brace_depths(s).into_iter().min().unwrap_or(0)
}

fn brace_depths(s: &str) -> Vec<i64> {
    let b = s.as_bytes();
    let (mut d, mut out, mut i) = (0, vec![], 0);
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'{' => d += 1,
            b'}' => d -= 1,
            _ => {}
        }
        out.push(d);
        i += 1;
    }
    out
}

/// What the caret does not go into, as it is edited as source: inline math, TikZ pictures
/// (`\begin{tikzpicture}…`, `\tikz…;`), delimiters included.
pub fn atom_regions(src: &str) -> Vec<Range<usize>> {
    let mut out = math_regions(src);
    out.extend(picture_regions(src));
    out
}

/// TikZ and other pictures in `src`: `\begin{tikzpicture}…`, `\tikz…;`.
fn picture_regions(src: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    let toks = tokens(src);
    for (k, (a, _, t)) in toks.iter().enumerate() {
        if let Tok::Begin(n) = t
            && PICTURES.contains(&n.as_str())
            && let Some((_, b, _)) = toks[k..].iter().find(|(_, _, e)| *e == Tok::End(n.clone()))
        {
            out.push(*a..*b);
        }
    }
    // \tikz… up to its ; outside braces
    let mut from = 0;
    while let Some(i) = src[from..].find("\\tikz").map(|i| i + from) {
        let rest = &src[i + 5..];
        if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            from = i + 5;
            continue;
        }
        let mut depth = 0i64;
        let mut end = src.len();
        for (j, c) in rest.char_indices() {
            match c {
                '{' | '[' => depth += 1,
                '}' | ']' => depth -= 1,
                ';' if depth <= 0 => {
                    end = i + 5 + j + 1;
                    break;
                }
                _ => {}
            }
        }
        out.push(i..end);
        from = end;
    }
    out
}

const PICTURES: &[&str] = &[
    "tikzpicture",
    "pgfpicture",
    "picture",
    "circuitikz",
    "forest",
];

/// The stop of `stops` nearest (`x`, `y`) sp: on the nearest line, then the nearest across.
pub fn nearest_stop(stops: &[Stop], x: f64, y: f64) -> Option<usize> {
    let dist = |s: &Stop| {
        let (t, b) = (s.y - 0.75 * s.size, s.y + 0.25 * s.size);
        let v = if y < t {
            t - y
        } else if y > b {
            y - b
        } else {
            0.0
        };
        (v, (s.x - x).abs())
    };
    stops
        .iter()
        .enumerate()
        .min_by(|a, b| {
            dist(a.1)
                .partial_cmp(&dist(b.1))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i)
}

/// `$…$` and `\(…\)` in `src`, delimiters included.
pub fn math_regions(src: &str) -> Vec<Range<usize>> {
    let s = src.as_bytes();
    let mut out = vec![];
    let mut open: Option<(usize, &str)> = None;
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'\\' if s.get(i + 1) == Some(&b'(') && open.is_none() => {
                open = Some((i, "\\)"));
                i += 2;
            }
            b'\\' if s.get(i + 1) == Some(&b')') && open.is_some_and(|o| o.1 == "\\)") => {
                out.push(open.take().unwrap().0..i + 2);
                i += 2;
            }
            b'\\' => i += 2,
            b'%' => {
                while i < s.len() && s[i] != b'\n' {
                    i += 1;
                }
            }
            b'$' if s.get(i + 1) == Some(&b'$') => i += 2,
            b'$' => {
                match open {
                    Some((a, "$")) => {
                        out.push(a..i + 1);
                        open = None;
                    }
                    None => open = Some((i, "$")),
                    _ => {}
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    out
}

/// Environments that are display formulas.
const DISPLAYS: &[&str] = &[
    "equation",
    "align",
    "gather",
    "multline",
    "eqnarray",
    "displaymath",
    "flalign",
    "alignat",
    "math",
];

/// Display formulas in `src` (`\[…\]`, `$$…$$`, `\begin{align}…`), delimiters included.
pub fn display_math_regions(src: &str) -> Vec<Range<usize>> {
    let toks = tokens(src);
    let mut out = vec![];
    for (k, (a, _, t)) in toks.iter().enumerate() {
        if let Tok::Begin(n) = t
            && DISPLAYS.contains(&n.trim_end_matches('*'))
            && let Some((_, b, _)) = toks[k..].iter().find(|(_, _, e)| *e == Tok::End(n.clone()))
        {
            out.push(*a..*b);
        }
    }
    let s = src.as_bytes();
    let mut i = 0;
    while i < s.len() {
        let close = match (s[i], s.get(i + 1)) {
            (b'%', _) => {
                i += src[i..].find('\n').unwrap_or(src.len() - i);
                continue;
            }
            (b'\\', Some(b'[')) => "\\]",
            (b'$', Some(b'$')) => "$$",
            (b'\\', _) => {
                i += 2;
                continue;
            }
            _ => {
                i += 1;
                continue;
            }
        };
        let end = src[i + 2..]
            .find(close)
            .map_or(src.len(), |e| i + 2 + e + 2);
        out.push(i..end);
        i = end;
    }
    out
}

/// Text as TeX source that prints it: the special characters escaped.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\textbackslash{}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            '{' | '}' | '$' | '&' | '#' | '%' | '_' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Scripts written without spaces between words: each input-method commit is a word.
pub fn spaceless(c: char) -> bool {
    matches!(c as u32,
        0x0E00..=0x0EFF   // Thai, Lao
        | 0x1000..=0x109F // Myanmar
        | 0x1780..=0x17FF // Khmer
        | 0x3040..=0x30FF // Hiragana, Katakana
        | 0x3400..=0x4DBF // CJK Extension A
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xF900..=0xFAFF
        | 0x20000..=0x3FFFF)
}

/// Whether typing `new` right after `before` (what was typed so far) begins a new undo step:
/// a new word by Unicode word boundaries (UAX #29), or any text in a script without spaces.
pub fn new_step(before: &str, new: &str) -> bool {
    let Some(last) = before.chars().last() else {
        return true;
    };
    if new.chars().chain([last]).any(spaceless) {
        return true;
    }
    let tail: String = before
        .chars()
        .rev()
        .take(24)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let joined = format!("{tail}{new}");
    let words: Vec<(usize, &str)> = joined.split_word_bound_indices().collect();
    let Some(ix) = words.iter().position(|(i, _)| *i == tail.len()) else {
        return false; // the new text continues the word before it ("can" + "'t")
    };
    let wordy = |s: &str| s.chars().any(char::is_alphanumeric);
    wordy(words[ix].1) && (ix == 0 || !wordy(words[ix - 1].1))
}

/// Byte at `i` starts a command `\x` (not an escaped backslash `\\x`).
fn is_cmd(s: &[u8], i: usize) -> bool {
    s[i] == b'\\' && s[..i].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 0
}

const LISTS: &[&str] = &["itemize", "enumerate", "description"];

/// Inline formatting a paragraph break closes and reopens.
const FORMAT: &[&str] = &[
    "textbf",
    "textit",
    "textsl",
    "textsc",
    "textsf",
    "texttt",
    "textrm",
    "textup",
    "textmd",
    "emph",
    "underline",
    "textcolor",
    "colorbox",
    "uline",
    "sout",
    "hl",
];

#[derive(Debug, PartialEq)]
enum Tok {
    Begin(String),
    End(String),
    Item,
}

/// `\begin{x}`, `\end{x}` and `\item` in `src`, outside comments: (start, end, token).
fn tokens(src: &str) -> Vec<(usize, usize, Tok)> {
    let s = src.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'%' && (i == 0 || !is_cmd(s, i - 1)) {
            while i < s.len() && s[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if !is_cmd(s, i) {
            i += 1;
            continue;
        }
        let rest = &src[i..];
        let env = |p: &str| {
            let name = rest[p.len()..].split('}').next()?;
            Some((name.to_string(), p.len() + name.len() + 1))
        };
        if rest.starts_with("\\begin{")
            && let Some((name, len)) = env("\\begin{")
        {
            out.push((i, i + len, Tok::Begin(name)));
            i += len;
        } else if rest.starts_with("\\end{")
            && let Some((name, len)) = env("\\end{")
        {
            out.push((i, i + len, Tok::End(name)));
            i += len;
        } else if rest.starts_with("\\item")
            && !rest[5..].starts_with(|c: char| c.is_ascii_alphabetic())
        {
            out.push((i, i + 5, Tok::Item));
            i += 5;
        } else {
            i += 2;
        }
    }
    out
}

/// The list item the caret at `off` is in.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub env: String,
    /// The list: `\begin{env}` to the end of `\end{env}`.
    pub list: Range<usize>,
    /// Start of the item's line (its indent), `\item`, and its text (after `\item` and any
    /// `[label]`) up to the next item or the list's end, trailing space trimmed.
    pub line: usize,
    pub item: usize,
    pub text: Range<usize>,
    pub first: bool,
    pub last: bool,
    pub indent: String,
    /// The list it is nested in, if any.
    pub parent: Option<Range<usize>>,
}

/// The innermost list item holding `off`.
pub fn item_at(src: &str, off: usize) -> Option<Item> {
    let toks = tokens(src);
    // open lists: env, \begin start, current item start, items so far
    let mut stack: Vec<(String, usize, Option<usize>, usize)> = vec![];
    let mut k = 0;
    while k < toks.len() && toks[k].0 < off {
        match &toks[k].2 {
            Tok::Begin(n) if LISTS.contains(&n.as_str()) => {
                stack.push((n.clone(), toks[k].0, None, 0))
            }
            Tok::End(n) if stack.last().is_some_and(|t| &t.0 == n) => {
                stack.pop();
            }
            Tok::Item => {
                if let Some(t) = stack.last_mut() {
                    t.2 = Some(toks[k].0);
                    t.3 += 1;
                }
            }
            _ => {}
        }
        k += 1;
    }
    let (env, begin, item, count) = stack.last().cloned()?;
    let item = item?;
    // the item's end and the list's: the next item or \end at this depth
    let (mut depth, mut next, mut end) = (0, None, None);
    for (a, b, t) in &toks[k..] {
        match t {
            Tok::Begin(n) if LISTS.contains(&n.as_str()) => depth += 1,
            Tok::End(n) if LISTS.contains(&n.as_str()) => {
                if depth == 0 {
                    end = Some((*a, *b));
                    break;
                }
                depth -= 1;
            }
            Tok::Item if depth == 0 && next.is_none() => next = Some(*a),
            _ => {}
        }
    }
    let (end_start, end) = end?;
    let s = src.as_bytes();
    let mut t = item + 5;
    if s.get(t) == Some(&b'[') {
        t = src[t..].find(']').map_or(t, |j| t + j + 1);
    }
    while s.get(t).is_some_and(|c| *c == b' ' || *c == b'\t') {
        t += 1;
    }
    let stop = next.unwrap_or(end_start);
    let text_end = (t + src[t..stop].trim_end().len()).max(t);
    let line = src[..item].rfind('\n').map_or(0, |i| i + 1);
    let indent: String = src[line..item]
        .chars()
        .take_while(|c| c.is_whitespace())
        .collect();
    let parent = (stack.len() > 1).then(|| {
        let (_, pb, ..) = &stack[stack.len() - 2];
        *pb..list_end(&toks, *pb).unwrap_or(src.len())
    });
    Some(Item {
        env,
        list: begin..end,
        line,
        item,
        text: t..text_end,
        first: count == 1,
        last: next.is_none(),
        indent,
        parent,
    })
}

/// The end of the list whose `\\begin` is at `begin`.
fn list_end(toks: &[(usize, usize, Tok)], begin: usize) -> Option<usize> {
    let mut depth = 0;
    for (_, b, t) in toks.iter().filter(|t| t.0 >= begin) {
        match t {
            Tok::Begin(n) if LISTS.contains(&n.as_str()) => depth += 1,
            Tok::End(n) if LISTS.contains(&n.as_str()) => {
                depth -= 1;
                if depth == 0 {
                    return Some(*b);
                }
            }
            _ => {}
        }
    }
    None
}

/// A change to the source: `range` becomes `text`, the caret goes to `caret`.
#[derive(Debug, PartialEq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
    pub caret: usize,
}

impl Edit {
    /// `range` becomes `text`, the caret at its MARK (or its end).
    pub fn marked(range: Range<usize>, text: &str) -> Self {
        let caret = range.start + text.find(MARK).unwrap_or(text.len());
        Self {
            text: text.replace(MARK, ""),
            range,
            caret,
        }
    }
}

/// Lists left with no items dropped, along with their line.
fn drop_empty_lists(text: &str) -> String {
    let mut t = text.to_string();
    'again: loop {
        for env in LISTS {
            let (b, e) = (format!("\\begin{{{env}}}"), format!("\\end{{{env}}}"));
            let mut from = 0;
            while let Some(i) = t[from..].find(&b).map(|i| i + from) {
                let after = i + b.len();
                let ws = t[after..].len() - t[after..].trim_start().len();
                if t[after + ws..].starts_with(&e) {
                    let line_start = t[..i].trim_end_matches([' ', '\t']).len();
                    let mut end = after + ws + e.len();
                    if t[end..].starts_with('\n') {
                        end += 1;
                    }
                    t.replace_range(line_start..end, "");
                    continue 'again;
                }
                from = after;
            }
        }
        return t;
    }
}

/// Enter at `off` in list item `it`: a new item; on an empty item, leave the list there.
pub fn enter_in_item(src: &str, it: &Item, off: usize) -> Option<Edit> {
    let indent = &it.indent;
    if glyphmap::has_visible(&src[it.text.clone()]) {
        let off = off.clamp(it.text.start, it.text.end);
        return Some(match split_at(src, it.text.clone(), off)? {
            // before its text: a new empty item above, the caret staying with the text
            Split::Start => {
                let text = format!("{indent}\\item\n");
                Edit {
                    range: it.line..it.line,
                    caret: off + text.len(),
                    text,
                }
            }
            Split::End => {
                let at = it.text.end;
                Edit::marked(at..at, &format!("\n{indent}\\item {MARK}"))
            }
            Split::Mid(at, close, reopen) => {
                Edit::marked(at..at, &format!("{close}\n{indent}\\item {reopen}{MARK}"))
            }
        });
    }
    // split the list around the empty item: what is left of either half stays a list
    let (start, li, head, tail) = list_parts(src, it);
    let env = &it.env;
    let text = format!("{head}\n{li}\\end{{{env}}}\n\n{MARK}\n\n{li}\\begin{{{env}}}{tail}");
    Some(Edit::marked(start..it.list.end, &tidy(&text)))
}

/// Item `it`'s list split around it: where its `\\begin` line starts, that line's indent, the
/// list before the item and after its text.
fn list_parts<'a>(src: &'a str, it: &Item) -> (usize, &'a str, &'a str, &'a str) {
    let start = src[..it.list.start].rfind('\n').map_or(0, |i| i + 1);
    let start = if src[start..it.list.start].trim().is_empty() {
        start
    } else {
        it.list.start
    };
    (
        start,
        &src[start..it.list.start],
        src[start..it.line].trim_end(),
        &src[it.text.end..it.list.end],
    )
}

/// Paragraph breaks and empty lists cleaned up after an edit that split or joined lists.
fn tidy(text: &str) -> String {
    let mut t = drop_empty_lists(text);
    while t.contains("\n\n\n") {
        t = t.replace("\n\n\n", "\n\n");
    }
    // a list that became empty at an end leaves its paragraph break dangling
    t.trim_start_matches('\n').trim_end().to_string()
}

/// Tab: item `it` becomes a sub-item of the one before it (joining that one's sub-list if it
/// ends with one). None on a list's first item.
pub fn indent_item(src: &str, it: &Item, off: usize) -> Option<Edit> {
    if it.first {
        return None;
    }
    let caret = off.saturating_sub(it.text.start);
    let body = format!(
        "{}\\item {}",
        it.indent.clone() + "  ",
        insert_mark(&src[it.text.clone()], caret)
    );
    let before = src[..it.line].trim_end();
    for env in LISTS {
        let end = format!("\\end{{{env}}}");
        if before.ends_with(&end) && before.len() >= it.list.start {
            let at = before.len() - end.len();
            let line = src[..at].rfind('\n').map_or(0, |i| i + 1);
            return Some(Edit::marked(
                line..it.text.end,
                &format!("{body}\n{}\\end{{{env}}}", &src[line..at]),
            ));
        }
    }
    let env = &it.env;
    Some(Edit::marked(
        it.line..it.text.end,
        &format!(
            "{}\\begin{{{env}}}\n{body}\n{}\\end{{{env}}}",
            it.indent, it.indent
        ),
    ))
}

/// Shift-Tab: sub-item `it` moves out to the list its list is nested in. None at the top level.
pub fn outdent_item(src: &str, it: &Item, off: usize) -> Option<Edit> {
    it.parent.as_ref()?;
    let env = &it.env;
    let caret = off.saturating_sub(it.text.start);
    // the sub-list's indent is its parent item's
    let (start, li, head, tail) = list_parts(src, it);
    let text = format!(
        "{head}\n{li}\\end{{{env}}}\n{li}\\item {}\n{li}\\begin{{{env}}}{tail}",
        insert_mark(&src[it.text.clone()], caret),
    );
    Some(Edit::marked(start..it.list.end, &tidy(&text)))
}

/// Backspace at the start of item `it`: join it to the item before; a sub-list's first item
/// moves out a level, a list's first item leaves the list.
pub fn backspace_item(src: &str, it: &Item, off: usize) -> Option<Edit> {
    if !it.first {
        let prev_end = src[..it.line].trim_end().len();
        let sep = if it.text.is_empty() { "" } else { " " };
        return Some(Edit::marked(
            prev_end..it.text.start,
            &format!("{MARK}{sep}"),
        ));
    }
    if it.parent.is_some() {
        return outdent_item(src, it, off);
    }
    let env = &it.env;
    let (start, li, _, tail) = list_parts(src, it);
    let text = format!(
        "{MARK}{}\n\n{li}\\begin{{{env}}}{tail}",
        &src[it.text.clone()]
    );
    Some(Edit::marked(start..it.list.end, &tidy(&text)))
}

fn insert_mark(s: &str, at: usize) -> String {
    let at = at.min(s.len());
    let at = (0..=at).rev().find(|&i| s.is_char_boundary(i)).unwrap_or(0);
    format!("{}{MARK}{}", &s[..at], &s[at..])
}

/// For each brace group open at `off` in `block` (source starting at `base`), outermost first:
/// the command it is the argument of, its start, and where its `{` is. A bare `{` has no name.
pub fn open_groups(block: &str, base: usize, off: usize) -> Vec<(String, usize, usize)> {
    let s = block.as_bytes();
    let end = off.saturating_sub(base).min(s.len());
    let mut stack: Vec<usize> = vec![];
    let mut i = 0;
    while i < end {
        match s[i] {
            b'\\' => i += 1,
            b'%' => {
                while i < end && s[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' => stack.push(i),
            b'}' => {
                stack.pop();
            }
            _ => {}
        }
        i += 1;
    }
    stack
        .into_iter()
        .map(|open| {
            let (start, name) = group_command(block, open);
            (name, base + start, base + open)
        })
        .collect()
}

/// The command whose argument the group opening at `open` is: its start and name (past any
/// earlier arguments, `\textcolor{red}{`); the group itself and "" when there is none.
pub fn group_command(src: &str, open: usize) -> (usize, String) {
    let s = src.as_bytes();
    let mut i = open;
    // the `{…}` groups stepped over: a command takes only so many, and a group after one of a
    // command that takes none (`\textbf{a}{\large b}`) is a group of its own
    let mut braced = 0;
    // step back over earlier {…} and […] arguments
    loop {
        let j = src[..i].trim_end().len();
        let Some(&close) = j.checked_sub(1).map(|k| &s[k]) else {
            break;
        };
        let opener = match close {
            b'}' => b'{',
            b']' => b'[',
            _ => break,
        };
        let mut depth = 0;
        let mut k = j;
        let mut found = None;
        while k > 0 {
            k -= 1;
            if s[k] == close {
                depth += 1;
            } else if s[k] == opener {
                depth -= 1;
                if depth == 0 {
                    found = Some(k);
                    break;
                }
            }
        }
        match found {
            Some(k) => {
                if close == b'}' {
                    braced += 1;
                }
                i = k;
            }
            None => break,
        }
    }
    // a starred command: \section*{
    let name_end = if i > 0 && s[i - 1] == b'*' { i - 1 } else { i };
    let name_start = src[..name_end]
        .trim_end_matches(|c: char| c.is_ascii_alphabetic())
        .len();
    if name_start < name_end && name_start > 0 && s[name_start - 1] == b'\\' {
        let name = &src[name_start..name_end];
        if braced > extra_arguments(name) {
            return (open, String::new());
        }
        (name_start - 1, name.to_string())
    } else {
        (open, String::new())
    }
}

/// How many `{…}` arguments `name` takes before the one that holds text (`\textcolor{red}{…}`: one).
fn extra_arguments(name: &str) -> usize {
    match name {
        "textcolor" | "colorbox" | "href" | "parbox" | "raisebox" | "setlength" | "addtolength"
        | "newcommand" | "renewcommand" | "hyperlink" | "hypertarget" | "color" => 1,
        "fcolorbox" | "newenvironment" => 2,
        _ => 0,
    }
}

/// Deleting the selection `lo..hi` of `src` (offsets of caret stops): everything in it goes
/// except the markup it only partly holds, which stays whole — the `}` of a group opened
/// before it, the `\\textbf{` of one closed after it, an environment's `\\begin` or `\\end` whose
/// partner is outside. Paragraphs and items it spans join. The caret stays where it began.
pub fn delete_range(src: &str, lo: usize, hi: usize) -> Edit {
    let (lo, hi) = (lo.min(hi), lo.max(hi).min(src.len()));
    let s = src.as_bytes();
    // what stays: byte ranges in lo..hi
    let mut keep: Vec<Range<usize>> = vec![];
    // groups and environments opened inside, not closed yet: where their opening markup is
    let mut open: Vec<(usize, usize, Option<String>)> = vec![];
    // the last `\item` inside, by the start of the environment it is in: a list whose `\begin`
    // stays (its `\end` is outside) keeps it, or text would stand before its first item
    let mut last_item: std::collections::HashMap<usize, Range<usize>> = Default::default();
    let mut i = lo;
    while i < hi {
        if s[i] == b'%' && (i == 0 || !is_cmd(s, i - 1)) {
            while i < hi && s[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if is_cmd(s, i) {
            let rest = &src[i..hi];
            let env = |p: &str| {
                rest.strip_prefix(p)
                    .and_then(|r| r.split_once('}'))
                    .map(|(n, _)| n.to_string())
            };
            if let Some(name) = env("\\begin{") {
                let mut j = i + "\\begin{".len() + name.len() + 1;
                // its arguments belong to its opening
                loop {
                    let k = match s.get(j) {
                        Some(b'[') => src[j..hi].find(']').map(|e| j + e + 1),
                        Some(b'{') => group_close(src, j).filter(|&e| e < hi).map(|e| e + 1),
                        _ => None,
                    };
                    match k {
                        Some(k) => j = k,
                        None => break,
                    }
                }
                open.push((i, j, Some(name)));
                i = j;
                continue;
            }
            if let Some(name) = env("\\end{") {
                let j = i + "\\end{".len() + name.len() + 1;
                match open
                    .iter()
                    .rposition(|o| o.2.as_deref() == Some(name.as_str()))
                {
                    // its \begin is inside too: the whole environment goes
                    Some(k) => open.truncate(k),
                    None => keep.push(i..j),
                }
                i = j;
                continue;
            }
            if rest.starts_with("\\item")
                && !rest[5..].starts_with(|c: char| c.is_ascii_alphabetic())
                && let Some(k) = open.iter().rposition(|o| o.2.is_some())
            {
                last_item.insert(open[k].0, i..i + 5);
            }
            i += 2;
            while i < hi && (s[i].is_ascii_alphabetic() || s[i] == b'@') {
                i += 1;
            }
            continue;
        }
        match s[i] {
            b'{' => {
                let (start, _) = group_command(src, i);
                open.push((start.max(lo), i + 1, None));
            }
            b'}' => match open.iter().rposition(|o| o.2.is_none()) {
                Some(k) => open.truncate(k),
                // closes a group opened before the selection
                None => keep.push(i..i + 1),
            },
            _ => {}
        }
        i += 1;
    }
    for (begin, _, name) in &open {
        if name.is_some()
            && let Some(item) = last_item.get(begin)
        {
            keep.push(item.clone());
        }
    }
    keep.extend(open.into_iter().map(|(a, b, _)| a..b));
    keep.sort_by_key(|r| r.start);
    // (a kept `\item` has a space after it, or the text that follows would join its name)
    // (a kept `\begin` or `\end` stands on a line of its own: run into the text beside it, the
    // paragraph would no longer end where its environment does)
    let mut text = String::new();
    let own_line = src[..lo].is_empty() || src[..lo].ends_with('\n');
    let line_after = src[hi..].is_empty() || src[hi..].starts_with('\n');
    for (n, r) in keep.iter().enumerate() {
        let part = &src[r.clone()];
        let env = part.starts_with("\\begin{") || part.starts_with("\\end{");
        if env && !(text.is_empty() && own_line) && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(part);
        if part == "\\item" {
            text.push(' ');
        }
        if env && !(n + 1 == keep.len() && line_after) {
            text.push('\n');
        }
    }
    Edit {
        range: lo..hi,
        // where the selection began: typing goes on in the formatting there, as in Word
        caret: lo,
        text,
    }
}

/// Whether `tex` stands on its own: its groups and environments all close in it.
pub fn balanced(tex: &str) -> bool {
    if depth(tex) != 0 || min_depth(tex) < 0 {
        return false;
    }
    let mut envs: Vec<String> = vec![];
    for (_, _, t) in tokens(tex) {
        match t {
            Tok::Begin(n) => envs.push(n),
            Tok::End(n) if envs.last() == Some(&n) => {
                envs.pop();
            }
            Tok::End(_) => return false,
            Tok::Item => {}
        }
    }
    envs.is_empty()
}

/// Where the comment in `line` starts: its first `%` that is not escaped (`\\%` is a percent sign,
/// `\\\\%` a line break and a comment).
pub fn comment_start(line: &str) -> Option<usize> {
    let mut chars = line.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '%' => return Some(i),
            _ => {}
        }
    }
    None
}

/// Headings: Enter inside one splits it in two, as it splits formatting.
const HEADINGS: &[&str] = &[
    "part",
    "chapter",
    "section",
    "subsection",
    "subsubsection",
    "paragraph",
    "subparagraph",
];

/// Environments whose lines are rows (`&`, `\\`): Enter waits for table editing there.
const TABLES: &[&str] = &[
    "tabular",
    "tabular*",
    "tabularx",
    "tabulary",
    "longtable",
    "array",
    "tabu",
];

/// The environments open at `off`, outermost first.
pub fn envs_at(src: &str, off: usize) -> Vec<String> {
    let mut open: Vec<String> = vec![];
    for (a, _, t) in tokens(src) {
        if a >= off {
            break;
        }
        match t {
            Tok::Begin(n) => open.push(n),
            Tok::End(n) => {
                if let Some(i) = open.iter().rposition(|o| *o == n) {
                    open.truncate(i);
                }
            }
            Tok::Item => {}
        }
    }
    open
}

/// Whether `off` is in a table's cells.
pub fn in_table(src: &str, off: usize) -> bool {
    envs_at(src, off)
        .iter()
        .any(|e| TABLES.contains(&e.as_str()))
}

/// Where a break at `off` in `text` (a paragraph's or an item's) falls.
#[derive(Debug, PartialEq)]
enum Split {
    /// No text before it, or none after.
    Start,
    End,
    /// Between text: at this offset, closing and reopening the groups open there.
    Mid(usize, String, String),
}

/// Where a break at `off` in `text` falls; None inside a group that cannot be split (a
/// command's argument other than formatting or a heading). A caret at the edge of a group
/// (`\textbf{word|} more`) breaks outside it rather than leaving it empty on one side.
fn split_at(src: &str, text: Range<usize>, off: usize) -> Option<Split> {
    // (a caret after the space that ends an item is past its trimmed text)
    let off = off.clamp(text.start, text.end);
    if !shows_text(src, text.start..off) {
        return Some(Split::Start);
    }
    if !shows_text(src, off..text.end) {
        return Some(Split::End);
    }
    let mut off = off;
    let mut groups = open_groups(&src[text.clone()], text.start, off);
    while let Some(&(_, start, open)) = groups.last() {
        let close = group_close(src, open).unwrap_or(text.end);
        if !glyphmap::has_visible(&src[off..close]) {
            off = close + 1;
        } else if !glyphmap::has_visible(&src[open + 1..off]) {
            off = start;
        } else {
            break;
        }
        groups.pop();
    }
    // the new line starts at its text, not with the space after the break
    off = src[..text.end]
        .len()
        .min(off + src[off..].len() - src[off..].trim_start_matches([' ', '\t']).len());
    let split = |n: &str| FORMAT.contains(&n) || HEADINGS.contains(&n);
    if !groups.iter().all(|(n, ..)| split(n)) {
        return None;
    }
    let close = "}".repeat(groups.len());
    let reopen = groups.iter().map(|(_, s, o)| &src[*s..=*o]).collect();
    Some(Split::Mid(off, close, reopen))
}

/// A heading's title, inside its braces, when `block` is a heading (`\\section*[short]{…}`).
pub fn heading_title(block: &str, base: usize) -> Option<Range<usize>> {
    let rest = block.strip_prefix('\\')?;
    let name = HEADINGS.iter().find(|h| {
        rest.strip_prefix(**h)
            .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphabetic()))
    })?;
    let mut i = 1 + name.len();
    if block[i..].starts_with('*') {
        i += 1;
    }
    if block[i..].starts_with('[') {
        i += block[i..].find(']')? + 1;
    }
    if !block[i..].starts_with('{') {
        return None;
    }
    let close = group_close(block, i)?;
    Some(base + i + 1..base + close)
}

/// What goes when the title of the heading that is `block` has been emptied: the heading alone,
/// with the blank line after it, never the text that follows it in the same block (a heading
/// is often followed by its text on the next line, and no blank line ends the block there).
pub fn empty_heading_cut(src: &str, block: Range<usize>) -> Option<Range<usize>> {
    let title = heading_title(&src[block.clone()], block.start)?;
    if glyphmap::has_visible(&src[title.clone()]) {
        return None;
    }
    // the heading ends at its closing brace
    let head_end = title.end + 1;
    let after = &src[head_end..];
    // (what is left of the block after it, or the blank line after the block)
    let ws = after.len() - after.trim_start().len();
    let end = if head_end + ws >= block.end {
        block.end + (src[block.end..].len() - src[block.end..].trim_start().len())
    } else {
        head_end + ws
    };
    Some(block.start..end)
}

/// Whether `src[r]` prints text, a picture's labels aside (a TikZ flowchart beside the text
/// is not text the caret is after).
fn shows_text(src: &str, r: Range<usize>) -> bool {
    if r.start >= r.end {
        return false;
    }
    let mut t = String::new();
    let mut at = r.start;
    let mut pics = picture_regions(src);
    pics.sort_by_key(|p| p.start);
    for p in pics
        .into_iter()
        .filter(|p| p.end > r.start && p.start < r.end)
    {
        t.push_str(&src[at..p.start.max(at)]);
        at = p.end.min(r.end).max(at);
    }
    t.push_str(&src[at..r.end]);
    glyphmap::has_visible(&t)
}

/// Where the group opening at `open` closes.
pub fn group_close(src: &str, open: usize) -> Option<usize> {
    let s = src.as_bytes();
    let mut depth = 0;
    let mut i = open;
    while i < s.len() {
        match s[i] {
            b'\\' => i += 1,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Where the `[options]` opening at `open` close: at the first `]` outside braces, as LaTeX
/// reads it (`[comment={see [3]}]`).
pub fn opts_close(src: &str, open: usize) -> Option<usize> {
    let s = src.as_bytes();
    let mut depth = 0;
    let mut i = open + 1;
    while i < s.len() {
        match s[i] {
            b'\\' => i += 1,
            b'{' => depth += 1,
            b'}' if depth == 0 => return None,
            b'}' => depth -= 1,
            b']' if depth == 0 => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Commands that print nothing where they stand: the space after one was never to be seen.
const SILENT: &[&str] = &[
    "noindent",
    "indent",
    "item",
    "par",
    "centering",
    "raggedright",
    "raggedleft",
    "maketitle",
    "newline",
    "linebreak",
    "newpage",
    "clearpage",
    "pagebreak",
    "smallskip",
    "medskip",
    "bigskip",
    "hfill",
    "vfill",
    "quad",
    "qquad",
    "bfseries",
    "itshape",
    "scshape",
    "ttfamily",
    "sffamily",
    "rmfamily",
    "normalfont",
    "em",
    "bf",
    "it",
    "tiny",
    "scriptsize",
    "footnotesize",
    "small",
    "normalsize",
    "large",
    "Large",
    "LARGE",
    "huge",
    "Huge",
];

/// Where the letters `s` ends in start.
pub fn word_start(s: &str) -> usize {
    s.trim_end_matches(char::is_alphabetic).len()
}

/// What keeps `next` from being read as part of the command `before` ends in, when it would be:
/// `\item` and a letter are another command, `\LaTeX` takes the space after it, and `\item` or
/// `\\` and a `[` (a space or a comment between them or not) take it as an option.
pub fn apart(before: &str, next: &str) -> &'static str {
    apart_from(before, word_start(before), next)
}

/// `apart`, with where the letters `before` ends in start already known.
pub fn apart_from(before: &str, start: usize, next: &str) -> &'static str {
    // the command at the end of `s`: a word (`\item`), or a line break
    fn command(s: &str, start: usize) -> (Option<&str>, bool) {
        let stem = &s[..start];
        let slashes = stem.len() - stem.trim_end_matches('\\').len();
        let word = start < s.len();
        (
            (word && slashes % 2 == 1).then(|| &s[start..]),
            !word && slashes > 0 && slashes.is_multiple_of(2),
        )
    }
    let blank = |c: char| c.is_ascii_whitespace();
    if next.starts_with(|c: char| c.is_alphabetic() || blank(c))
        && let (Some(word), _) = command(before, start)
    {
        if next.starts_with(char::is_alphabetic) {
            return " ";
        }
        if !SILENT.contains(&word) {
            return "{}";
        }
    }
    if !next.trim_start_matches(blank).starts_with(['[', '*']) {
        return "";
    }
    let Some(end) = looked_past(before) else {
        return "";
    };
    let takes = |s: &str| {
        let (word, line_break) = command(s, word_start(s));
        word.is_some() || line_break
    };
    if takes(end) || end.strip_suffix('*').is_some_and(takes) {
        return "{}";
    }
    ""
}

/// `before` without the spaces, line ends and comments LaTeX looks past for an argument; None when
/// a blank line is among them, past which it does not look.
pub fn looked_past(before: &str) -> Option<&str> {
    let mut end = before;
    loop {
        let cut = end.trim_end_matches(|c: char| c.is_ascii_whitespace());
        let lines = end[cut.len()..].matches('\n').count();
        end = cut;
        if lines > 1 {
            return None;
        }
        // (a comment ends at a line end: on one line there is none between)
        if lines == 0 {
            return Some(end);
        }
        let line = end.rfind('\n').map_or(0, |i| i + 1);
        match comment_start(&end[line..]) {
            Some(i) => end = &end[..line + i],
            None => return Some(end),
        }
    }
}

/// How many arguments a command has that defines or changes the command or environment it is
/// given (`\newtcolorbox`, `\DeclareDocumentCommand`, `\xapptocmd`); None for any other.
pub fn defines(word: &str) -> Option<usize> {
    const DEFINE: &[(&str, usize)] = &[
        ("newcommand", 2),
        ("renewcommand", 2),
        ("providecommand", 2),
        ("DeclareRobustCommand", 2),
        ("newrobustcmd", 2),
        ("renewrobustcmd", 2),
        ("providerobustcmd", 2),
        ("CheckCommand", 2),
        ("CheckCommandx", 2),
        ("newcommandx", 2),
        ("renewcommandx", 2),
        ("providecommandx", 2),
        ("DeclareRobustCommandx", 2),
        ("newcommandtwoopt", 2),
        ("renewcommandtwoopt", 2),
        ("providecommandtwoopt", 2),
        ("newenvironment", 3),
        ("newenvironmentx", 3),
        ("renewenvironmentx", 3),
        ("renewenvironment", 3),
        ("provideenvironment", 3),
        ("NewDocumentCommand", 3),
        ("RenewDocumentCommand", 3),
        ("ProvideDocumentCommand", 3),
        ("DeclareDocumentCommand", 3),
        ("NewExpandableDocumentCommand", 3),
        ("RenewExpandableDocumentCommand", 3),
        ("ProvideExpandableDocumentCommand", 3),
        ("DeclareExpandableDocumentCommand", 3),
        ("NewDocumentEnvironment", 4),
        ("RenewDocumentEnvironment", 4),
        ("ProvideDocumentEnvironment", 4),
        ("DeclareDocumentEnvironment", 4),
        ("NewEnviron", 2),
        ("RenewEnviron", 2),
        ("newtheorem", 2),
        ("newtheoremstyle", 9),
        ("declaretheorem", 1),
        ("declaretheoremstyle", 1),
        ("newtcolorbox", 2),
        ("renewtcolorbox", 2),
        ("newtcbox", 2),
        ("renewtcbox", 2),
        ("newtotaltcbox", 3),
        ("renewtotaltcbox", 3),
        ("newtcblisting", 2),
        ("renewtcblisting", 2),
        ("newtcbtheorem", 4),
        ("renewtcbtheorem", 4),
        ("NewTColorBox", 3),
        ("RenewTColorBox", 3),
        ("ProvideTColorBox", 3),
        ("DeclareTColorBox", 3),
        ("NewTotalTColorBox", 4),
        ("DeclareTotalTColorBox", 4),
        ("RenewTotalTColorBox", 4),
        ("ProvideTotalTColorBox", 4),
        ("NewTotalTCBox", 4),
        ("RenewTotalTCBox", 4),
        ("ProvideTotalTCBox", 4),
        ("DeclareTotalTCBox", 4),
        ("NewTCBox", 3),
        ("RenewTCBox", 3),
        ("ProvideTCBox", 3),
        ("DeclareTCBox", 3),
        ("NewTCBListing", 3),
        ("DeclareTCBListing", 3),
        ("RenewTCBListing", 3),
        ("ProvideTCBListing", 3),
        ("NewTCBInputListing", 3),
        ("RenewTCBInputListing", 3),
        ("ProvideTCBInputListing", 3),
        ("DeclareTCBInputListing", 3),
        ("NewTCBoxFit", 3),
        ("RenewTCBoxFit", 3),
        ("ProvideTCBoxFit", 3),
        ("DeclareTCBoxFit", 3),
        ("NewTotalTCBoxFit", 4),
        ("RenewTotalTCBoxFit", 4),
        ("ProvideTotalTCBoxFit", 4),
        ("DeclareTotalTCBoxFit", 4),
        ("NewTcbTheorem", 4),
        ("RenewTcbTheorem", 4),
        ("ProvideTcbTheorem", 4),
        ("DeclareTcbTheorem", 4),
        ("newtcbinputlisting", 2),
        ("renewtcbinputlisting", 2),
        ("newtcboxfit", 2),
        ("renewtcboxfit", 2),
        ("newmdenv", 1),
        ("renewmdenv", 1),
        ("newmdtheoremenv", 2),
        ("lstnewenvironment", 3),
        ("newminted", 2),
        ("newmintinline", 2),
        ("newmintedfile", 2),
        ("DefineVerbatimEnvironment", 3),
        ("newfloat", 3),
        ("DeclareFloatingEnvironment", 1),
        ("newcolumntype", 2),
        ("newlist", 3),
        ("newunicodechar", 2),
        ("DeclareUnicodeCharacter", 2),
        ("DeclareMathOperator", 2),
        ("DeclarePairedDelimiter", 3),
        ("DeclarePairedDelimiterX", 4),
        ("DeclarePairedDelimiterXPP", 6),
        ("DeclareTextFontCommand", 2),
        ("newfontfamily", 2),
        ("renewfontfamily", 2),
        ("providefontfamily", 2),
        ("setfontfamily", 2),
        ("providefontface", 2),
        ("setfontface", 2),
        ("newfontface", 2),
        ("renewfontface", 2),
        ("DeclareMathAlphabet", 5),
        ("DeclareCaptionFormat", 2),
        ("DeclareCaptionLabelFormat", 2),
        ("DeclareCaptionLabelSeparator", 2),
        ("DeclareCaptionFont", 2),
        ("DeclareFieldFormat", 2),
        ("DeclareNameFormat", 2),
        ("DeclareListFormat", 2),
        ("DeclareBibliographyDriver", 2),
        ("newbibmacro", 2),
        ("renewbibmacro", 2),
        ("providebibmacro", 2),
        ("titleformat", 5),
        ("patchcmd", 5),
        ("xpatchcmd", 5),
        ("apptocmd", 4),
        ("xapptocmd", 4),
        ("pretocmd", 4),
        ("xpretocmd", 4),
        ("csdef", 2),
        ("csgdef", 2),
        ("csedef", 2),
        ("robustify", 1),
        ("MakeRobust", 1),
    ];
    DEFINE.iter().find(|d| d.0 == word).map(|d| d.1)
}

/// Where the groups of a text close, worked out in one reading of it.
pub struct Groups {
    braces: Vec<u32>,
    brackets: Vec<u32>,
}

impl Groups {
    pub fn new(src: &str) -> Self {
        const NONE: u32 = u32::MAX;
        let s = src.as_bytes();
        let (mut braces, mut brackets) = (vec![NONE; s.len()], vec![NONE; s.len()]);
        // the brackets and braces that are not escaped
        let (mut marks, mut open) = (vec![], vec![]);
        let mut i = 0;
        while i < s.len() {
            match s[i] {
                b'\\' => {
                    i += 2;
                    continue;
                }
                b'{' => open.push(i),
                b'}' => {
                    if let Some(o) = open.pop() {
                        braces[o] = i as u32;
                    }
                }
                b'[' | b']' => {}
                _ => {
                    i += 1;
                    continue;
                }
            }
            marks.push(i);
            i += 1;
        }
        // from the end: the next `]` in each group open there
        let mut next = vec![NONE];
        for &i in marks.iter().rev() {
            let Some(top) = next.last_mut() else { break };
            match s.get(i) {
                Some(b']') => *top = i as u32,
                Some(b'[') => brackets[i] = *top,
                Some(b'}') => next.push(NONE),
                // (one that does not close holds all that follows)
                Some(b'{') if braces[i] == NONE => *top = NONE,
                Some(b'{') if next.len() > 1 => {
                    next.pop();
                }
                _ => {}
            }
        }
        Self { braces, brackets }
    }

    /// Where the `{` at `at` closes (as `group_close`).
    pub fn brace(&self, at: usize) -> Option<usize> {
        let close = *self.braces.get(at)?;
        (close != u32::MAX).then_some(close as usize)
    }

    /// Where the `[` at `at` closes (as `opts_close`).
    pub fn bracket(&self, at: usize) -> Option<usize> {
        let close = *self.brackets.get(at)?;
        (close != u32::MAX).then_some(close as usize)
    }
}

/// Environments whose text is taken as it is, markup and all (with and without a star).
const VERBATIM: &[&str] = &[
    "verbatim",
    "Verbatim",
    "BVerbatim",
    "LVerbatim",
    "SaveVerbatim",
    "VerbatimOut",
    "spverbatim",
    "lstlisting",
    "minted",
    "tcblisting",
    "luacode",
    "comment",
    "filecontents",
];

/// Where `src` is taken as it is: verbatim environments (from `\begin` to `\end`) and
/// `\verb|…|`, outside comments.
pub fn verbatim_regions(src: &str) -> Vec<Range<usize>> {
    let s = src.as_bytes();
    let mut out = vec![];
    let mut inline = Inline::new(src);
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'%' => i += src[i..].find('\n').unwrap_or(src.len() - i),
            b'\\' => {
                let rest = &src[i..];
                // (a name that is none of them may be as long as it likes)
                let env = rest
                    .strip_prefix("\\begin{")
                    .and_then(|r| r[..r.floor_char_boundary(40)].split_once('}'))
                    .map(|(n, _)| n)
                    .filter(|n| VERBATIM.contains(&n.strip_suffix('*').unwrap_or(n)));
                let end = match env {
                    Some(n) => {
                        let end = format!("\\end{{{n}}}");
                        Some(rest.find(&end).map_or(src.len(), |e| i + e + end.len()))
                    }
                    None => inline.end(i),
                };
                let Some(end) = end else {
                    i += 2;
                    continue;
                };
                out.push(i..end);
                i = end;
            }
            _ => i += 1,
        }
    }
    out
}

/// Finds the ends of a text's `\verb|…|`s and the like, each without looking through it again.
struct Inline<'a> {
    src: &'a str,
    /// Worked out when the first one needs it.
    groups: Option<Groups>,
    /// Where each character is on one line, and where that line is.
    line: Range<usize>,
    chars: std::collections::HashMap<char, Vec<usize>>,
}

impl<'a> Inline<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            groups: None,
            line: 0..0,
            chars: Default::default(),
        }
    }

    /// Where the `\verb|…|`, `\Verb|…|`, `\lstinline[…]|…|`, `\mintinline[…]{…}|…|` or `\path|…|`
    /// at `at` ends.
    fn end(&mut self, at: usize) -> Option<usize> {
        let src = self.src;
        let name = ["\\verb", "\\Verb", "\\lstinline", "\\mintinline", "\\path"]
            .into_iter()
            .find(|c| src[at..].starts_with(c))?;
        let mut at = at + name.len();
        at += usize::from(src[at..].starts_with('*'));
        let spaces =
            |at: usize| at + src[at..].len() - src[at..].trim_start_matches([' ', '\t']).len();
        at = spaces(at);
        if src[at..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            return None;
        }
        if name != "\\verb" && src[at..].starts_with('[') {
            at = spaces(self.groups().bracket(at)? + 1);
        }
        if name == "\\mintinline" {
            src[at..].starts_with('{').then_some(())?;
            at = spaces(self.groups().brace(at)? + 1);
        }
        let open = src[at..]
            .chars()
            .next()
            .filter(|d| !d.is_ascii_alphabetic() && !d.is_whitespace())?;
        // (TikZ's `\path (0,0)`, `\path[draw]` and `\path+(1,0)` are another command)
        if name == "\\path" && !"|!".contains(open) {
            return None;
        }
        if open == '{' && name != "\\verb" {
            return Some(self.groups().brace(at)? + 1);
        }
        let from = at + open.len_utf8();
        Some(self.next_on_line(open, from)? + open.len_utf8())
    }

    fn groups(&mut self) -> &Groups {
        self.groups.get_or_insert_with(|| Groups::new(self.src))
    }

    /// Where `c` next is from `from` on, on the same line.
    fn next_on_line(&mut self, c: char, from: usize) -> Option<usize> {
        if !self.line.contains(&from) {
            let start = self.src[..from].rfind('\n').map_or(0, |i| i + 1);
            let end = self.src[from..]
                .find('\n')
                .map_or(self.src.len(), |i| from + i);
            self.line = start..end + 1;
            self.chars.clear();
            for (i, c) in self.src[start..end].char_indices() {
                self.chars.entry(c).or_default().push(start + i);
            }
        }
        let at = self.chars.get(&c)?;
        at.get(at.partition_point(|i| *i < from)).copied()
    }
}

/// Enter at `off` in a paragraph, `block` its range: before its text, a new paragraph above
/// it (the caret in it); after its text, one below; between, a paragraph break that closes the
/// formatting or heading open there and reopens it after. None where a break cannot go.
/// `soft`: in running text, after or between its text, two line breaks (`\\\\`) in the same
/// paragraph instead: a gap with no first-line indent and no blank line in the source.
pub fn enter_in_paragraph(src: &str, block: Range<usize>, off: usize, soft: bool) -> Option<Edit> {
    // a format picked for what is typed next (its group still empty): the new paragraph has it,
    // as Word's does, and this one is left without the empty group
    if let Some((group, open, close)) = pending_format(src, block.clone(), off)
        && matches!(split_at(src, block.clone(), off), Some(Split::End))
    {
        let rest = &src[group.end..block.end];
        return Some(Edit::marked(
            group.start..block.end,
            &format!("{rest}\n\n{open}{MARK}{close}"),
        ));
    }
    let split = split_at(src, block.clone(), off)?;
    if soft && is_prose(&src[block.clone()]) {
        match split {
            Split::End => return Some(break_edit(block.end, 2)),
            Split::Mid(..) => {
                if let Some(e) = breaks(src, block.clone(), off, 2) {
                    return Some(e);
                }
            }
            Split::Start => {}
        }
    }
    Some(match split {
        Split::Start => Edit::marked(block.start..block.start, &format!("{MARK}\n\n")),
        Split::End => Edit::marked(block.end..block.end, &format!("\n\n{MARK}")),
        Split::Mid(at, close, reopen) => {
            Edit::marked(at..at, &format!("{close}\n\n{reopen}{MARK}"))
        }
    })
}

/// The format groups around `off` in `block` with nothing in them yet (`\\textcolor{red}{|}`,
/// nested ones too): their range, their opening and their closing.
fn pending_format(
    src: &str,
    block: Range<usize>,
    off: usize,
) -> Option<(Range<usize>, String, String)> {
    let groups = open_groups(&src[block.clone()], block.start, off);
    let (mut from, mut to, mut n) = (off, off, 0);
    for (name, start, open) in groups.iter().rev() {
        // empty: its `{` right before what is inside, its `}` right after
        if !FORMAT.contains(&name.as_str()) || open + 1 != from || !src[to..].starts_with('}') {
            break;
        }
        (from, to, n) = (*start, to + 1, n + 1);
    }
    (n > 0).then(|| {
        let inner_open = groups[groups.len() - 1].2;
        (from..to, src[from..=inner_open].to_string(), "}".repeat(n))
    })
}

/// Environments a block that is not a float may go inside: plain alignment, quotes, lists.
const BLOCKS_INSIDE: &[&str] = &[
    "document",
    "center",
    "flushleft",
    "flushright",
    "quote",
    "quotation",
    "itemize",
    "enumerate",
    "description",
];

/// Whether a block (`float`: a figure or table) can go in at `off`: not inside a minipage, a
/// table, a float, a box or an environment of the document's own; a float only at the top
/// (LaTeX takes one in a list or a center, but rtex's fast path for that paragraph does not).
fn block_fits(src: &str, off: usize, float: bool) -> bool {
    envs_at(src, off)
        .iter()
        .all(|e| e == "document" || !float && BLOCKS_INSIDE.contains(&e.as_str()))
}

/// Where a footnote or a display formula typed at `off` in `block` can go: there in running
/// text (formatting around it is fine), else after the block — out of a caption, a heading, a
/// table's cell, a float.
pub fn box_spot(src: &str, block: Range<usize>, off: usize) -> usize {
    let prose = heading_title(&src[block.clone()], block.start).is_none()
        && block_fits(src, off, false)
        && open_groups(&src[block.clone()], block.start, off)
            .iter()
            .all(|(n, ..)| FORMAT.contains(&n.as_str()));
    if prose { off } else { block.end }
}

/// `tex` (its caret at MARK, else after it) as a block of its own at `off` in `block`: before
/// the block with the caret at its start, after it at its end, in a heading, in an environment
/// it cannot go into or an argument that cannot be split; else splitting the paragraph (or
/// item) there.
pub fn insert_block(src: &str, block: Range<usize>, off: usize, tex: &str) -> Edit {
    let after = || Edit::marked(block.end..block.end, &format!("\n\n{}", mark_end(tex)));
    let float = tex.starts_with("\\begin{figure") || tex.starts_with("\\begin{table");
    if !block_fits(src, off, float) {
        return after();
    }
    let text = item_at(src, off)
        .filter(|it| off >= it.text.start)
        .map_or(block.clone(), |it| it.text);
    let heading = heading_title(&src[block.clone()], block.start).is_some();
    match split_at(src, text.clone(), off) {
        Some(Split::Start) if text == block => {
            Edit::marked(block.start..block.start, &format!("{}\n\n", mark_end(tex)))
        }
        Some(Split::Mid(at, close, reopen)) if !heading => {
            Edit::marked(at..at, &format!("{close}\n\n{}\n\n{reopen}", mark_end(tex)))
        }
        Some(Split::Start) => {
            Edit::marked(text.start..text.start, &format!("{}\n\n", mark_end(tex)))
        }
        Some(Split::End) if text != block => {
            Edit::marked(text.end..text.end, &format!("\n\n{}", mark_end(tex)))
        }
        _ => after(),
    }
}

/// `tex` with a MARK at its end when it has none.
fn mark_end(tex: &str) -> String {
    if tex.contains(MARK) {
        tex.to_string()
    } else {
        format!("{tex}{MARK}")
    }
}

/// Shift-Enter: a line break between text, in formatting but not in a heading or a command's
/// argument (where `\\` breaks the TeX).
pub fn line_break(src: &str, block: Range<usize>, off: usize) -> Option<Edit> {
    breaks(src, block, off, 1)
}

/// `n` line breaks at `at`, the caret on the line after them.
fn break_edit(at: usize, n: usize) -> Edit {
    Edit::marked(at..at, &format!("{}\n{MARK}", "\\\\".repeat(n)))
}

fn breaks(src: &str, block: Range<usize>, off: usize, n: usize) -> Option<Edit> {
    // (an item's text can begin with the line break after its `\item`)
    let lead = src[block.clone()].len() - src[block.clone()].trim_start().len();
    let title = heading_title(&src[block.start + lead..block.end], block.start + lead);
    match split_at(src, block.clone(), off)? {
        // a heading's title may break inside; after its closing brace the break is TeX's "no
        // line here to end"
        Split::Mid(at, _, _) if title.is_some_and(|t| at < t.start || at >= t.end) => None,
        Split::Mid(at, _, _) => {
            let groups = open_groups(&src[block.clone()], block.start, at);
            groups
                .iter()
                .all(|(name, ..)| FORMAT.contains(&name.as_str()))
                .then(|| break_edit(at, n))
        }
        _ => None,
    }
}

/// After `range` of `src` was deleted (now at `at`): an empty `\cmd{}` left around `at`.
pub fn empty_group(src: &str, at: usize) -> Option<Range<usize>> {
    if !src.get(at..)?.starts_with('}') || !src.get(..at)?.ends_with('{') {
        return None;
    }
    let (start, name) = group_command(src, at - 1);
    (!name.is_empty() && FORMAT.contains(&name.as_str())).then_some(start..at + 1)
}

/// A block that is running text (not a heading, environment or display).
pub fn is_prose(block: &str) -> bool {
    !block.starts_with('\\')
        || FORMAT.iter().any(|f| {
            block[1..].starts_with(f) && !block[1 + f.len()..].starts_with(char::is_alphabetic)
        })
        || block.starts_with("\\noindent")
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_stop_at_nan_does_not_stop_the_search() {
        let at = |k, x, y| Stop {
            k,
            off: k,
            x,
            y,
            size: 10.0,
        };
        let stops = [at(0, f64::NAN, f64::NAN), at(1, 5.0, 0.0), at(2, 50.0, 0.0)];
        assert!(nearest_stop(&stops, 4.0, 0.0).is_some());
        assert!(nearest_stop(&stops, f64::NAN, 0.0).is_some());
        assert_eq!(nearest_stop(&[], 1.0, 1.0), None);
    }

    use super::*;

    /// The groups worked out at once are those found one by one, whatever the text is.
    #[test]
    fn groups_close_where_each_one_does() {
        let pieces = [
            "\\\\", "\\{", "\\}", "\\[", "\\]", "\\", "{", "}", "[", "]", "a", "é", "%", "\n",
        ];
        let mut seed = 7u64;
        for _ in 0..20_000 {
            let mut src = String::new();
            for _ in 0..10 {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                src.push_str(pieces[(seed >> 33) as usize % pieces.len()]);
            }
            let groups = Groups::new(&src);
            let mut escaped = false;
            for (i, c) in src.char_indices() {
                match c {
                    _ if escaped => {}
                    '{' => assert_eq!(groups.brace(i), group_close(&src, i), "{src:?} {i}"),
                    '[' => assert_eq!(groups.bracket(i), opts_close(&src, i), "{src:?} {i}"),
                    _ => {}
                }
                escaped = c == '\\' && !escaped;
            }
        }
    }

    #[test]
    fn a_kept_item_is_not_joined_to_the_text_after_it() {
        let src = "Some text here\n\n\\begin{itemize}\n\\item Two with it\n\\end{itemize}";
        let lo = src.find("text").unwrap();
        let hi = src.find("Two with ").unwrap() + "Two with ".len();
        let out = apply(src, &delete_range(src, lo, hi));
        assert!(
            !out.contains("\\itemit") && out.contains("\\item it"),
            "{out}"
        );
    }

    #[test]
    fn a_list_cut_into_from_above_keeps_an_item_to_start_it() {
        let src = "First para\\textbf{h with x}\n\\textbf{Second}\n\\begin{itemize}\n\\item \\textbf{One}\n\\item Two\n\\end{itemize}";
        let lo = src.find("h with").unwrap();
        let hi = src.find("One").unwrap() + 3;
        let out = apply(src, &delete_range(src, lo, hi));
        assert!(balanced(&out), "{out}");
        let list = &out[out.find("\\begin{itemize}").unwrap() + "\\begin{itemize}".len()..];
        assert!(list.trim_start().starts_with("\\item"), "{out}");
    }

    #[test]
    fn a_block_goes_in_when_the_caret_is_past_the_space_ending_an_item() {
        let src = "\\begin{itemize}\n\\item CD \n\\item \n\\end{itemize}";
        let at = src.find("CD ").unwrap() + 3;
        let e = insert_block(src, 0..src.len(), at, "\\begin{center}Q\\end{center}");
        assert!(e.range.end <= src.len() && balanced(&apply(src, &e)));
        // the same for a break and a new paragraph there
        assert!(
            enter_in_paragraph(src, 0..src.len(), at, false)
                .is_none_or(|e| e.range.end <= src.len())
        );
    }

    #[test]
    fn deleting_between_two_groups_keeps_the_braces_even() {
        let src = "\\begin{flushright}\n{\\large AB }{\\large CD }\n\\end{flushright}";
        let lo = src.find("}{").unwrap();
        let hi = src.find("CD").unwrap();
        let out = apply(src, &delete_range(src, lo, hi));
        assert!(balanced(&out), "{out}");
    }

    #[test]
    fn a_group_after_a_command_group_is_its_own() {
        // `\textbf{a}{\large b}`: two groups side by side, not a command with two arguments
        let src = "\\textbf{a}{\\large b}";
        assert_eq!(group_command(src, 10), (10, String::new()));
        // …but `\textcolor{red}{x}` has its colour first, and an optional argument is skipped
        let src = "\\textcolor{red}{x}";
        assert_eq!(group_command(src, 15), (0, "textcolor".to_string()));
        let src = "\\section[short]{Long}";
        assert_eq!(group_command(src, 15), (0, "section".to_string()));
    }

    #[test]
    fn a_comment_starts_at_the_first_percent_that_is_not_escaped() {
        assert_eq!(comment_start("50\\% off % note"), Some(9));
        assert_eq!(comment_start("a \\\\% b"), Some(4));
        assert_eq!(comment_start("no comment"), None);
        assert_eq!(comment_start("é日 % x"), Some("é日 ".len()));
    }

    fn apply(src: &str, e: &Edit) -> String {
        let mut s = src.to_string();
        s.replace_range(e.range.clone(), &e.text);
        s.insert(e.caret, '|');
        s
    }

    #[test]
    fn escapes_specials() {
        assert_eq!(
            escape("50% & $5 #1 a_b {x}"),
            "50\\% \\& \\$5 \\#1 a\\_b \\{x\\}"
        );
        assert_eq!(
            escape("\\~^"),
            "\\textbackslash{}\\textasciitilde{}\\textasciicircum{}"
        );
        assert!(!glyphmap::has_visible("\\label{x} % c\n"));
        assert!(glyphmap::has_visible(&escape("%")));
    }

    #[test]
    fn undo_steps_follow_words() {
        assert!(new_step("", "a"));
        assert!(!new_step("hel", "l"));
        assert!(!new_step("hello", " "));
        assert!(new_step("hello ", "w"));
        assert!(new_step("end.", "N") || new_step("end. ", "N"));
        assert!(!new_step("can", "'"));
        // every commit of an input method in a spaceless script is a step
        assert!(new_step("你好", "世界"));
        assert!(new_step("x", "日本"));
        // Cyrillic and Greek words follow spaces like Latin ones
        assert!(!new_step("приве", "т"));
        assert!(new_step("привет ", "м"));
    }

    #[test]
    fn finds_inline_math() {
        let s = "a $x^2$ b \\(y\\) c \\$ d $$z$$";
        let m: Vec<&str> = math_regions(s).into_iter().map(|r| &s[r]).collect();
        assert_eq!(m, vec!["$x^2$", "\\(y\\)"]);
    }

    const LIST: &str = "\\begin{itemize}\n  \\item one\n  \\item two\n\\end{itemize}";

    #[test]
    fn finds_the_item() {
        let off = LIST.find("two").unwrap() + 1;
        let it = item_at(LIST, off).unwrap();
        assert_eq!(&LIST[it.text.clone()], "two");
        assert!(!it.first && it.last);
        assert_eq!(it.indent, "  ");
        assert_eq!(it.list, 0..LIST.len());
        assert!(item_at("plain text", 3).is_none());
        // \itemsep is no item
        assert!(item_at("\\begin{itemize}\\itemsep0pt x", 20).is_none());
    }

    #[test]
    fn enter_adds_an_item_and_leaves_on_an_empty_one() {
        let off = LIST.find("one").unwrap() + 3;
        let it = item_at(LIST, off).unwrap();
        let e = enter_in_item(LIST, &it, off).unwrap();
        assert_eq!(
            apply(LIST, &e),
            "\\begin{itemize}\n  \\item one\n  \\item |\n  \\item two\n\\end{itemize}"
        );
        // an empty last item ends the list
        let src = "\\begin{itemize}\n  \\item one\n  \\item \n\\end{itemize}";
        let off = src.rfind("\\item").unwrap() + 6;
        let it = item_at(src, off).unwrap();
        assert_eq!(
            apply(src, &enter_in_item(src, &it, off).unwrap()),
            "\\begin{itemize}\n  \\item one\n\\end{itemize}\n\n|"
        );
    }

    #[test]
    fn tab_nests_and_shift_tab_unnests() {
        let off = LIST.find("two").unwrap();
        let it = item_at(LIST, off).unwrap();
        let e = indent_item(LIST, &it, off).unwrap();
        let nested = apply(LIST, &e);
        assert_eq!(
            nested,
            "\\begin{itemize}\n  \\item one\n  \\begin{itemize}\n    \\item |two\n  \\end{itemize}\n\\end{itemize}"
        );
        let src = nested.replace('|', "");
        let off = src.find("two").unwrap();
        let it = item_at(&src, off).unwrap();
        assert!(it.parent.is_some());
        let back = apply(&src, &outdent_item(&src, &it, off).unwrap());
        assert_eq!(
            back,
            "\\begin{itemize}\n  \\item one\n  \\item |two\n\\end{itemize}"
        );
        // the first item cannot nest
        let it = item_at(LIST, LIST.find("one").unwrap()).unwrap();
        assert!(indent_item(LIST, &it, 0).is_none());
    }

    #[test]
    fn backspace_joins_items_and_unlists_the_first() {
        let off = LIST.find("two").unwrap();
        let it = item_at(LIST, off).unwrap();
        assert_eq!(
            apply(LIST, &backspace_item(LIST, &it, off).unwrap()),
            "\\begin{itemize}\n  \\item one| two\n\\end{itemize}"
        );
        let off = LIST.find("one").unwrap();
        let it = item_at(LIST, off).unwrap();
        assert_eq!(
            apply(LIST, &backspace_item(LIST, &it, off).unwrap()),
            "|one\n\n\\begin{itemize}\n  \\item two\n\\end{itemize}"
        );
    }

    /// Enter at the `|` of `src` (a whole paragraph), as the source after it with the caret `|`.
    fn enter(src: &str) -> Option<String> {
        let off = src.find('|').unwrap();
        let s = src.replace('|', "");
        let e = enter_in_paragraph(&s, 0..s.len(), off, false)?;
        Some(apply(&s, &e))
    }

    #[test]
    fn enter_carries_a_format_picked_for_what_comes_next() {
        assert_eq!(
            enter("some words\\textcolor{red}{|}").unwrap(),
            "some words\n\n\\textcolor{red}{|}"
        );
        assert_eq!(
            enter("end \\textbf{\\textcolor{red}{|}}").unwrap(),
            "end \n\n\\textbf{\\textcolor{red}{|}}"
        );
        assert_eq!(
            enter("\\subsection{Title\\textcolor{red}{|}}").unwrap(),
            "\\subsection{Title}\n\n\\textcolor{red}{|}"
        );
    }

    #[test]
    fn enter_closes_and_reopens_formatting() {
        assert_eq!(
            enter("Some \\textbf{bold \\emph{and} mo|re} text").unwrap(),
            "Some \\textbf{bold \\emph{and} mo}\n\n\\textbf{|re} text"
        );
        assert_eq!(
            enter("\\textcolor{red}{a|b}").unwrap(),
            "\\textcolor{red}{a}\n\n\\textcolor{red}{|b}"
        );
        // at a group's edge the break goes outside it, leaving no empty \textbf{}
        assert_eq!(
            enter("\\textbf{Note:|} more").unwrap(),
            "\\textbf{Note:} \n\n|more"
        );
        assert_eq!(
            enter("some \\textbf{|bold} text").unwrap(),
            "some \n\n|\\textbf{bold} text"
        );
    }

    #[test]
    fn a_block_goes_in_at_the_caret() {
        let ins = |src: &str| {
            let off = src.find('|').unwrap();
            let s = src.replace('|', "");
            apply(&s, &insert_block(&s, 0..s.len(), off, "\\newpage"))
        };
        assert_eq!(ins("|Text."), "\\newpage|\n\nText.");
        assert_eq!(ins("Text.|"), "Text.\n\n\\newpage|");
        assert_eq!(
            ins("Some \\textbf{bold |text} here"),
            "Some \\textbf{bold }\n\n\\newpage|\n\n\\textbf{text} here"
        );
        // a heading is not split: after it
        assert_eq!(
            ins("\\section{A |title}"),
            "\\section{A title}\n\n\\newpage|"
        );
        // in an item: a paragraph of the item
        let s = "\\begin{itemize}\n\\item one two\n\\end{itemize}";
        let off = s.find("two").unwrap();
        let e = insert_block(s, 0..s.len(), off, "X");
        let mut t = s.to_string();
        t.replace_range(e.range, &e.text);
        assert_eq!(
            t,
            "\\begin{itemize}\n\\item one \n\nX\n\ntwo\n\\end{itemize}"
        );
        // in a minipage, a table or an environment of the document's own: after the block
        for s in [
            "\\begin{minipage}{3cm}\none |two\n\\end{minipage}",
            "\\begin{tabular}{ll}\na |b & c \\\\\n\\end{tabular}",
            "\\begin{definition}{x}\none |two\n\\end{definition}",
        ] {
            let got = ins(s);
            assert!(got.ends_with("\n\n\\newpage|"), "{got}");
        }
        // a float leaves a list; a footnote leaves a caption, not formatting
        let l = "\\begin{itemize}\n\\item one two\n\\end{itemize}";
        let e = insert_block(
            l,
            0..l.len(),
            l.find("two").unwrap(),
            "\\begin{figure}x\\end{figure}",
        );
        assert_eq!(e.range, l.len()..l.len());
        let f = "\\begin{figure}\n\\caption{A pic}\n\\end{figure}";
        assert_eq!(box_spot(f, 0..f.len(), f.find("pic").unwrap()), f.len());
        let p = "Some \\textbf{bold} text";
        let at = p.find("old").unwrap();
        assert_eq!(box_spot(p, 0..p.len(), at), at);
    }

    #[test]
    fn enter_at_a_paragraphs_edges_adds_one_there() {
        // before the text (a heading's too): a new paragraph above, the caret in it
        assert_eq!(
            enter("\\subsection*{|Which one?}").unwrap(),
            "|\n\n\\subsection*{Which one?}"
        );
        assert_eq!(enter("|Plain text.").unwrap(), "|\n\nPlain text.");
        // after it: one below
        assert_eq!(enter("\\section{Intro|}").unwrap(), "\\section{Intro}\n\n|");
        assert_eq!(enter("Text \\emph{end|}").unwrap(), "Text \\emph{end}\n\n|");
        // in a heading: two headings
        assert_eq!(
            enter("\\subsection*{Which |one?}").unwrap(),
            "\\subsection*{Which }\n\n\\subsection*{|one?}"
        );
        // a command's argument that cannot split: nothing
        assert_eq!(enter("\\fbox{in a |box} after"), None);
        // a line break only between text, and not in a heading
        let lb = |src: &str| {
            let off = src.find('|').unwrap();
            let s = src.replace('|', "");
            line_break(&s, 0..s.len(), off).map(|e| apply(&s, &e))
        };
        assert_eq!(lb("one |two").unwrap(), "one \\\\\n|two");
        assert_eq!(lb("|two"), None);
        assert_eq!(lb("\\section{A |B}"), None);
        // nor behind its closing brace, where TeX has no line to end
        assert_eq!(lb("\\section{{\\large IZ{}\\{}|}"), None);
        assert_eq!(lb("\\section{{\\large IZ{}\\{}}|"), None);
        assert_eq!(lb("\\section{{\\large IZ|{}\\{}}"), None);
        // (also as an item's text, which starts with the line break after `\item`)
        let s = "\\item \n\\section{T}{5} x";
        assert_eq!(
            line_break(s, 5..s.len(), s.find("x").unwrap()).map(|e| apply(s, &e)),
            None
        );
        assert_eq!(
            line_break(s, 5..s.len(), s.find("}{").unwrap() + 1).map(|e| apply(s, &e)),
            None
        );
    }

    #[test]
    fn a_soft_enter_breaks_the_line_twice_not_the_paragraph() {
        let soft = |src: &str| {
            let off = src.find('|').unwrap();
            let s = src.replace('|', "");
            enter_in_paragraph(&s, 0..s.len(), off, true).map(|e| apply(&s, &e))
        };
        assert_eq!(soft("one |two").unwrap(), "one \\\\\\\\\n|two");
        assert_eq!(
            soft("Text \\emph{end|}").unwrap(),
            "Text \\emph{end}\\\\\\\\\n|"
        );
        // before the text, in a heading, in a command's argument: as without it
        assert_eq!(soft("|Plain text.").unwrap(), "|\n\nPlain text.");
        assert_eq!(soft("\\section{Intro|}").unwrap(), "\\section{Intro}\n\n|");
        assert_eq!(soft("\\fbox{in a |box} after"), None);
    }

    #[test]
    fn enter_in_an_item_adds_one_above_below_or_splits() {
        let src = "\\begin{itemize}\n  \\item \\textbf{Rapid dev} text\n\\end{itemize}";
        let at = |s: &str| src.find(s).unwrap();
        let go = |off: usize| {
            let it = item_at(src, off).unwrap();
            apply(src, &enter_in_item(src, &it, off).unwrap())
        };
        // before its text: an empty item above, the caret staying with the text
        assert_eq!(
            go(at("Rapid")),
            "\\begin{itemize}\n  \\item\n  \\item \\textbf{|Rapid dev} text\n\\end{itemize}"
        );
        // inside bold: the bold closes and reopens around the new item
        assert_eq!(
            go(at("dev")),
            "\\begin{itemize}\n  \\item \\textbf{Rapid }\n  \\item \\textbf{|dev} text\n\\end{itemize}"
        );
        assert_eq!(
            go(at(" text") + 5),
            "\\begin{itemize}\n  \\item \\textbf{Rapid dev} text\n  \\item |\n\\end{itemize}"
        );
    }

    #[test]
    fn a_break_skips_the_space_after_it() {
        let src = "\\begin{itemize}\n  \\item \\textbf{Speed:} fast\n\\end{itemize}";
        let off = src.find(':').unwrap() + 2;
        let it = item_at(src, off).unwrap();
        assert_eq!(
            apply(src, &enter_in_item(src, &it, off).unwrap()),
            "\\begin{itemize}\n  \\item \\textbf{Speed:} \n  \\item |fast\n\\end{itemize}"
        );
    }

    #[test]
    fn tikz_is_an_atom() {
        let s = "a \\tikz\\node[x]{Start}; b \\begin{tikzpicture}\\draw (0,0)--(1,1);\\end{tikzpicture} c";
        let r: Vec<&str> = atom_regions(s).into_iter().map(|r| &s[r]).collect();
        assert_eq!(
            r,
            vec![
                "\\begin{tikzpicture}\\draw (0,0)--(1,1);\\end{tikzpicture}",
                "\\tikz\\node[x]{Start};"
            ]
        );
    }

    #[test]
    fn a_picture_beside_text_is_not_text_before_it() {
        let s = "\\begin{minipage}{.5\\textwidth}\\begin{tikzpicture}\\node{Start};\\end{tikzpicture}\\end{minipage}\nlimit = 7";
        let e = enter_in_paragraph(s, 0..s.len(), s.find("limit").unwrap(), false).unwrap();
        assert_eq!(
            (e.range.start, e.caret),
            (0, 0),
            "a new paragraph before the block"
        );
    }

    #[test]
    fn half_typed_tex_waits() {
        let at_end = |s: &str| unfinished(s, s.len());
        assert!(at_end("\\"));
        assert!(at_end("text \\tit"));
        assert!(at_end("\\title{AA"));
        assert!(!at_end("\\title{AAA}"));
        assert!(!at_end("\\maketitle "));
        assert!(!at_end("a line\\\\"), "a line break is no command");
        assert!(!at_end("50\\% off"));
        // a command name being typed in the middle of the text
        assert!(unfinished("see \\re and more", 7));
    }

    #[test]
    fn finds_a_headings_title() {
        let s = "\\subsection*[short]{Which one?} more";
        assert_eq!(heading_title(s, 10), Some(10 + 20..10 + 30));
        assert_eq!(heading_title("\\subsection{}", 0), Some(12..12));
        assert_eq!(heading_title("\\sectionmark{x}", 0), None);
        assert_eq!(heading_title("plain", 0), None);
    }

    /// Delete between the two `|` of `src`, as the source after with the caret `|`.
    fn del(src: &str) -> String {
        let lo = src.find('|').unwrap();
        let hi = src.rfind('|').unwrap() - 1;
        let s = src.replacen('|', "", 2);
        apply(&s, &delete_range(&s, lo, hi))
    }

    #[test]
    fn deleting_a_selection_keeps_markup_it_only_partly_holds() {
        assert_eq!(del("plain te|xt and mo|re"), "plain te|re");
        // all of a command inside goes; a group's end outside stays
        assert_eq!(del("a |\\textbf{b} c|d"), "a |d");
        assert_eq!(del("\\textbf{bo|ld} te|xt"), "\\textbf{bo|}xt");
        assert_eq!(del("te|xt \\textbf{bo|ld}"), "te|\\textbf{ld}");
        // paragraphs and items join
        assert_eq!(del("one tw|o\n\nthree fo|ur"), "one tw|ur");
        assert_eq!(
            del("\\begin{itemize}\n  \\item on|e\n  \\item tw|o\n\\end{itemize}"),
            "\\begin{itemize}\n  \\item on|o\n\\end{itemize}"
        );
        // out of a list into the text after: the list's end stays
        assert_eq!(
            del("\\begin{itemize}\n  \\item on|e\n\\end{itemize}\n\nAft|er"),
            "\\begin{itemize}\n  \\item on|\n\\end{itemize}\ner"
        );
        // into a list from before: its beginning stays, with its options
        assert_eq!(
            del("Bef|ore\n\\begin{itemize}[nosep]\n  \\item on|e\n\\end{itemize}"),
            "Bef|\n\\begin{itemize}[nosep]\n\\item e\n\\end{itemize}"
        );
        // across an alignment and into a list: what stays is on lines of its own, so each
        // paragraph still ends where its environment does
        let out = del(
            "\\begin{flushright}\nFirst |one\n\\end{flushright}\n\nSecond\n\n\\begin{itemize}\n\\item One\n\\item Tw|o\n\\end{itemize}",
        );
        assert_eq!(
            out,
            "\\begin{flushright}\nFirst |\n\\end{flushright}\n\\begin{itemize}\n\\item o\n\\end{itemize}"
        );
        // a whole environment inside goes
        assert_eq!(del("a |b \\begin{center}x\\end{center} c| d"), "a | d");
        assert!(balanced("\\textbf{a} \\begin{center}b\\end{center}"));
        assert!(!balanced("bo} x \\textbf{y"));
    }

    #[test]
    fn an_emptied_heading_goes_alone_not_the_text_after_it() {
        let cut = |src: &str, blk: Range<usize>| {
            empty_heading_cut(src, blk.clone())
                .map(|r| format!("{}{}", &src[..r.start], &src[r.end..]))
        };
        // the heading is the block: it goes with the blank line after it
        let a = "\\section{}\n\nText.";
        assert_eq!(cut(a, 0..10).unwrap(), "Text.");
        // its text on the next line is in the block: that stays
        let b = "\\section{}\nSnell's law $x$ holds.\n\nNext.";
        assert_eq!(
            cut(b, 0..b.find("\n\n").unwrap()).unwrap(),
            "Snell's law $x$ holds.\n\nNext."
        );
        // a title with something in it is not empty
        assert_eq!(cut("\\section{A}\nB", 0..13), None);
    }

    #[test]
    fn a_deletion_is_what_was_beside_the_caret() {
        let s = "The work is $W = \\int F$ and so on.";
        let w = s.find("$W").unwrap();
        let e = s.find(" and").unwrap();
        // the char before the caret, and the formula before it
        assert!(sane_deletion(s, &(e - 1..e), e, true));
        assert!(sane_deletion(s, &(w..e), e, true));
        // a range elsewhere, or with words in it: refused
        assert!(!sane_deletion(s, &(0..3), e, true));
        assert!(!sane_deletion(s, &(w..s.len()), e, true));
        assert!(!sane_deletion(s, &(e..e + 4), e, true));
        assert!(sane_deletion(s, &(e..e + 1), e, false));
        // an escaped sign is one character; a whole equation goes whole
        assert!(sane_deletion("a \\% b", &(2..4), 4, true));
        let q = "x \\begin{equation}\nF = m a\n\\end{equation}";
        assert!(sane_deletion(q, &(2..q.len()), q.len(), true));
    }

    #[test]
    fn the_source_alone_gives_the_plain_char_or_the_formula() {
        let s = "ab $x$ c";
        assert_eq!(source_deletion(s, 2, true), Some(1..2));
        assert_eq!(source_deletion(s, 6, true), Some(3..6));
        assert_eq!(source_deletion(s, 3, false), Some(3..6));
        // a command or brace is not guessed at
        assert_eq!(source_deletion("a\\textbf{b}", 1, false), None);
        assert_eq!(source_deletion("a}", 2, true), None);
        // never across a line
        assert_eq!(source_deletion("a\nb", 2, true), None);
        // never from inside a formula, `$…$` or an equation
        assert_eq!(source_deletion("a $x^2 y$ b", 6, true), None);
        let q = "t\n\\begin{equation}\nF = m a\n\\end{equation}";
        assert_eq!(source_deletion(q, q.find("m a").unwrap() + 1, true), None);
        // never a letter of a command's name
        assert_eq!(source_deletion("x \\alpha y", 6, true), None);
        assert_eq!(source_deletion("x \\alpha y", 4, false), None);
        assert_eq!(source_deletion("x \\\\alpha y", 7, true), Some(6..7));
        assert_eq!(source_deletion("x \\alpha y", 9, true), None);
        assert_eq!(source_deletion("x \\alpha y", 8, false), None);
        assert_eq!(source_deletion("x \\alpha  y", 10, true), Some(9..10));
        assert_eq!(source_deletion("x \\alpha 5", 9, true), Some(8..9));
        // never one char of a control symbol, nor one sign of a `$$`
        assert_eq!(source_deletion("Mr.\\ Smith", 5, true), None);
        assert_eq!(source_deletion("10\\,km", 4, true), None);
        assert_eq!(source_deletion("a \\(x\\) b", 7, true), None);
        assert_eq!(source_deletion("a $$x$$ b", 7, true), None);
        assert_eq!(source_deletion("a $$x$$ b", 2, false), None);
        assert_eq!(source_deletion("a\\\\b", 3, false), Some(3..4));
    }

    #[test]
    fn formulas_side_by_side_are_told_apart() {
        let p = "$m$$v = \\frac{dx}{dt}$ $E$";
        let parts: Vec<&str> = inline_formulas(p).into_iter().map(|r| &p[r]).collect();
        assert_eq!(parts, ["$m$", "$v = \\frac{dx}{dt}$", "$E$"]);
        // anything else in it: not a run of formulas
        assert!(inline_formulas("$a$ and $b$").is_empty());
        assert!(inline_formulas("$a$ \\$ $b$").is_empty());
        assert_eq!(inline_formulas("$a\\$b$").len(), 1);
    }

    #[test]
    fn a_control_word_is_found_where_a_space_ends_it() {
        let s = "{\\footnotesize x \\\\y";
        assert_eq!(control_word_before(s, 13), Some(1..13));
        // a line break and a letter is no control word
        assert_eq!(control_word_before(s, s.len()), None);
        assert_eq!(control_word_before("plain ", 5), None);
    }

    #[test]
    fn tables_are_known() {
        let s = "a \\begin{tabular}{ll} x & y \\end{tabular} b";
        assert!(in_table(s, s.find('x').unwrap()));
        assert!(!in_table(s, 1));
        assert!(!in_table(s, s.len() - 1));
    }

    #[test]
    fn empty_formatting_is_dropped() {
        let s = "a \\textbf{} b";
        assert_eq!(empty_group(s, 10), Some(2..11));
        assert_eq!(empty_group("a {} b", 3), None);
        assert!(is_prose("\\textbf{Note:} text"));
        assert!(!is_prose("\\section{A}"));
        assert!(!is_prose("\\textbfx"));
    }
}
