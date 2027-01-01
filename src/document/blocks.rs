// The document as editable blocks: rtex spans, with display formulas split out of paragraphs so
// that only the formula under the cursor turns into source.
use super::scan::{DISPLAYS, is_cmd};
use super::{PlacedRow, Preview};
use crate::engine::Span;
use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range;

#[derive(Clone)]
pub struct Block {
    pub span: u64,
    /// Source bytes, without surrounding whitespace.
    pub range: Range<usize>,
    pub rows: Vec<PlacedRow>,
}

/// A block that is a display formula (`\[…\]`, `$$…$$`, an equation environment).
pub fn is_display_math(block: &str) -> bool {
    block.starts_with("\\[")
        || block.starts_with("$$")
        || block
            .strip_prefix("\\begin{")
            .and_then(|r| r.split('}').next())
            .is_some_and(|name| DISPLAYS.contains(&name.trim_end_matches('*')))
}

/// Split `r` of `src` into text and display-math pieces: (range, is_math), blank pieces dropped.
pub fn split_display_math(src: &str, r: Range<usize>) -> Vec<(Range<usize>, bool)> {
    let s = src.as_bytes();
    let mut out = vec![];
    let mut text_start = r.start;
    let mut i = r.start;
    let push = |out: &mut Vec<(Range<usize>, bool)>, a: usize, b: usize, math: bool| {
        let t = trim(src, a..b);
        if !t.is_empty() {
            out.push((t, math));
        }
    };
    while i < r.end {
        let close: Option<String> =
            if s[i] == b'$' && s.get(i + 1) == Some(&b'$') && (i == 0 || !is_cmd(s, i - 1)) {
                Some("$$".into())
            } else if is_cmd(s, i) && s.get(i + 1) == Some(&b'[') {
                Some("\\]".into())
            } else if is_cmd(s, i) && src[i..].starts_with("\\begin{") {
                let name = src[i + 7..].split('}').next().unwrap_or("");
                DISPLAYS
                    .contains(&name.trim_end_matches('*'))
                    .then(|| format!("\\end{{{name}}}"))
            } else {
                None
            };
        let Some(close) = close else {
            i += 1;
            continue;
        };
        let open_len = if close == "$$" || close == "\\]" {
            2
        } else {
            close.len() + 2
        };
        // The opener may straddle a stale span boundary while the user types.
        let Some(end) = src
            .get(i + open_len..r.end)
            .and_then(|tail| tail.find(&close))
            .map(|k| i + open_len + k + close.len())
        else {
            break;
        };
        push(&mut out, text_start, i, false);
        push(&mut out, i, end, true);
        i = end;
        text_start = end;
    }
    push(&mut out, text_start, r.end, false);
    out
}

pub fn trim(src: &str, r: Range<usize>) -> Range<usize> {
    // a stale range (an edit not yet re-spanned) can end inside a character: an empty block
    let Some(t) = src.get(r.clone()) else {
        let at = r.start.min(src.len());
        return at..at;
    };
    let start = r.start + (t.len() - t.trim_start().len());
    start..(start + t.trim().len()).max(start)
}

/// Whether `sp` can be split into balanced text and display-math pieces.
fn can_split_display_math(kind: &str, src: &str, r: Range<usize>) -> bool {
    if !matches!(kind, "Body" | "Env") {
        return false;
    }
    let segs = split_display_math(src, r);
    segs.len() > 1
        && (kind == "Body"
            || segs
                .iter()
                .all(|(piece, _)| super::scan::balanced(&src[piece.clone()])))
}

/// Where each offset of `old` is in `new`, which replaces it: the lines are matched, so that a
/// paragraph's ends stay its ends when an edit spans many (Replace All, its undo, a reload).
/// A later offset is never put before an earlier one.
pub fn moved_offsets<'a>(old: &'a str, new: &'a str) -> impl Fn(usize) -> usize + 'a {
    let lines = |s: &'a str| -> Vec<&'a str> { s.split_inclusive('\n').collect::<Vec<&'a str>>() };
    let (a, b) = (lines(old), lines(new));
    let mut parts = vec![];
    let anchors = anchors(&a, &b);
    // as many lines, and every line known again where it was: each line is itself, changed or not
    // (Replace All and its undo, even where it empties a line)
    if a.len() == b.len() && anchors.iter().all(|(i, j)| i == j) {
        let (mut at, mut new_at) = (0, 0);
        for (was, is) in a.iter().zip(&b) {
            parts.push((at, new_at, *was, *is));
            (at, new_at) = (at + was.len(), new_at + is.len());
        }
    } else {
        // what is between two anchors is matched on its own
        let (mut i, mut j, mut at, mut new_at) = (0, 0, 0, 0);
        for (to_i, to_j) in anchors.into_iter().chain([(a.len(), b.len())]) {
            let len: usize = a[i..to_i].iter().map(|l| l.len()).sum();
            let new_len: usize = b[j..to_j].iter().map(|l| l.len()).sum();
            matched(
                (at, &old[at..at + len]),
                (new_at, &new[new_at..new_at + new_len]),
                &mut parts,
            );
            (at, new_at) = (at + len, new_at + new_len);
            if let (Some(&was), Some(&is)) = (a.get(to_i), b.get(to_j)) {
                parts.push((at, new_at, was, is));
                (at, new_at) = (at + was.len(), new_at + is.len());
            }
            (i, j) = (to_i + 1, to_j + 1);
        }
    }
    move |o| {
        let i = parts.partition_point(|p: &Part| p.0 <= o);
        match parts.get(i.wrapping_sub(1)) {
            Some(&(start, now, was, is)) if o < old.len() => now + moved_column(was, is, o - start),
            _ => new.len(),
        }
    }
}

/// A piece of the old text: where it starts, where it starts now, what it read and what it reads.
type Part<'a> = (usize, usize, &'a str, &'a str);

/// Where each of what is once in `a` and once in `b` is in both.
pub(super) fn once_in_both<T: Eq + Hash>(
    a: impl Iterator<Item = T> + Clone,
    b: impl Iterator<Item = T>,
) -> Vec<(usize, usize)> {
    // (times in `a`, times in `b`, where in `b`)
    let mut seen: HashMap<T, (usize, usize, usize)> = HashMap::new();
    for x in a.clone() {
        seen.entry(x).or_default().0 += 1;
    }
    for (j, x) in b.enumerate() {
        if let Some(e) = seen.get_mut(&x) {
            (e.1, e.2) = (e.1 + 1, j);
        }
    }
    a.enumerate()
        .filter_map(|(i, x)| match seen[&x] {
            (1, 1, j) => Some((i, j)),
            _ => None,
        })
        .collect()
}

/// The paragraphs that are whole once in `a` and once in `b`, line by line, and the other lines that
/// are, as many of them as are in the same order in both: they are the same, whatever changed around
/// them. A blank line, or one that only opens or closes an environment, says too little to be one.
fn anchors(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    fn paragraphs<'a>(lines: &'a [&'a str]) -> impl Iterator<Item = &'a [&'a str]> + Clone {
        let edge = |line: &str| line == "\\begin{document}" || line == "\\end{document}";
        lines.split(move |line| line.trim().is_empty() || edge(line.trim()))
    }
    let starts = |lines: &[&str]| -> Vec<usize> {
        let next = |at: &mut usize, p: &[&str]| Some(std::mem::replace(at, *at + p.len() + 1));
        paragraphs(lines).scan(0, next).collect()
    };
    let (in_a, in_b) = (starts(a), starts(b));
    let mut whole = vec![false; a.len()];
    let mut pairs = vec![];
    for (p, q) in once_in_both(paragraphs(a), paragraphs(b)) {
        let blank = in_a.get(p + 1).map_or(a.len(), |next| next - 1);
        for k in 0..blank - in_a[p] {
            whole[in_a[p] + k] = true;
            pairs.push((in_a[p] + k, in_b[q] + k));
        }
    }
    let tells = |line: &str| {
        let line = line.trim_start();
        !line.is_empty() && !line.starts_with("\\begin{") && !line.starts_with("\\end{")
    };
    let mut lines = once_in_both(a.iter(), b.iter());
    lines.retain(|&(i, _)| !whole[i] && tells(a[i]));
    pairs.extend(lines);
    pairs.sort();
    // a whole paragraph outweighs any line of one that changed, which may be another's now
    // (`\[ a = 1 \]`), and one long line a short one that happens to be alone
    let all: usize = a.iter().map(|line| line.len()).sum();
    rising(&pairs, b.len(), |i| {
        a[i].len() * if whole[i] { all } else { 1 }
    })
}

/// Of `pairs`, in the order of their first, the heaviest run in which the second (under `width`)
/// rises too.
pub(super) fn rising(
    pairs: &[(usize, usize)],
    width: usize,
    weight: impl Fn(usize) -> usize,
) -> Vec<(usize, usize)> {
    // `most[n]` is a Fenwick tree over the seconds: (weight, pair + 1)
    let mut most = vec![(0, 0); width + 1];
    let mut before = vec![0; pairs.len()];
    let mut last = (0, 0);
    for (k, &(i, j)) in pairs.iter().enumerate() {
        let (mut n, mut under) = (j, (0, 0));
        while n > 0 {
            under = under.max(most[n]);
            n &= n - 1;
        }
        before[k] = under.1;
        let here = (under.0 + weight(i), k + 1);
        last = last.max(here);
        let mut n = j + 1;
        while n <= width {
            most[n] = most[n].max(here);
            n = (n | (n - 1)) + 1;
        }
    }
    let mut run = vec![];
    let mut k = last.1;
    while k > 0 {
        run.push(pairs[k - 1]);
        k = before[k - 1];
    }
    run.reverse();
    run
}

/// The lines of `old` and of `new` matched, each given with where it starts.
fn matched<'a>(
    (at, old): (usize, &'a str),
    (new_at, new): (usize, &'a str),
    parts: &mut Vec<Part<'a>>,
) {
    let lines = |s: &'a str| s.split_inclusive('\n').collect::<Vec<&'a str>>();
    let words = |s: &'a str| s.split_inclusive([' ', '\n']).collect::<Vec<&'a str>>();
    pieces((at, old), (new_at, new), &lines, &mut |was, is| {
        if was.1 == is.1 || is.1.is_empty() {
            parts.push((was.0, is.0, was.1, is.1));
        } else {
            pieces(was, is, &words, &mut |was, is| {
                parts.push((was.0, is.0, was.1, is.1))
            });
        }
    });
}

/// `old` and `new` cut by `cut`, and `each` given what stands for what. Where there are as many
/// pieces as there were, each gets its own; where more or fewer, they go together, so that no
/// offset moves back past another.
fn pieces<'a>(
    (at, old): (usize, &'a str),
    (new_at, new): (usize, &'a str),
    cut: &dyn Fn(&'a str) -> Vec<&'a str>,
    each: &mut dyn FnMut((usize, &'a str), (usize, &'a str)),
) {
    let (a, b) = (cut(old), cut(new));
    let starts = |pieces: &[&str]| {
        let mut all = vec![0];
        all.extend(pieces.iter().scan(0, |n, p| {
            *n += p.len();
            Some(*n)
        }));
        all
    };
    let (old_starts, new_starts) = (starts(&a), starts(&b));
    let mut part = |from: Range<usize>, to: Range<usize>| {
        let (i, j) = (old_starts[from.start], new_starts[to.start]);
        let was = (at + i, &old[i..old_starts[from.end]]);
        each(was, (new_at + j, &new[j..new_starts[to.end]]));
    };
    let mut next = 0;
    for op in similar::capture_diff_slices(similar::Algorithm::Myers, &a, &b) {
        let (from, mut to) = (op.old_range(), op.new_range());
        // (where `similar` says a removal lands is not to be trusted: it goes back and forth)
        if to.is_empty() {
            to = next..next;
        }
        next = to.end;
        if from.len() == to.len() {
            for (i, j) in from.zip(to) {
                part(i..i + 1, j..j + 1);
            }
        } else if !from.is_empty() {
            part(from, to);
        }
    }
}

/// Byte `c` of a line that read `was` and reads `is`.
fn moved_column(was: &str, is: &str, c: usize) -> usize {
    let same = |(a, b): &(u8, u8)| a == b;
    let head = was.bytes().zip(is.bytes()).take_while(same).count();
    if c <= head {
        return c;
    }
    let most = was.len().min(is.len()) - head;
    let tail = was.bytes().rev().zip(is.bytes().rev()).take(most);
    let tail = tail.take_while(same).count();
    if was.len() - c <= tail {
        return is.len() - (was.len() - c);
    }
    let mut c = c.min(is.len() - tail);
    while !is.is_char_boundary(c) {
        c -= 1;
    }
    c
}

/// Until the next layout, editing one paragraph leaves the placed lines unchanged.
/// Re-trim just that span and shift later offsets. Fall back to full placement for
/// multi-span edits, stale spans, input-only spans and an edit that cuts a block or joins two.
pub fn shift_blocks(
    blocks: &mut [Block],
    spans: &[Span],
    src: &str,
    edit: Range<usize>,
    text: &str,
) -> bool {
    let mut touched = None;
    for sp in spans {
        let r = sp.range;
        if r.end < edit.start || r.start > edit.end {
            continue;
        }
        if touched.is_some() || r.start > edit.start || r.end < edit.end {
            return false;
        }
        touched = Some(sp);
    }
    let Some(sp) = touched else { return false };
    let start = sp.range.start;
    let Some(old) = src.get(start..sp.range.end) else {
        return false;
    };
    let mut own = blocks.iter().enumerate().filter(|(_, b)| b.span == sp.id);
    let Some((mut ix, first)) = own.next() else {
        return false;
    };
    // (its formulas and what is in it are blocks of their own)
    let several = own.next().is_some();
    let mut start = start;
    let mut old = old;
    if several {
        // the block with the edit in it, or in the spaces after it on its line
        let holds = |b: &Block| {
            let after = src.get(b.range.end..edit.end);
            b.span == sp.id
                && b.range.start <= edit.start
                && (edit.end <= b.range.end
                    || after.is_some_and(|s| s.trim_matches([' ', '\t']).is_empty()))
        };
        let Some(k) = blocks.iter().position(holds) else {
            return false;
        };
        (ix, start) = (k, blocks[k].range.start);
        old = &src[start..blocks[k].range.end.max(edit.end)];
    } else if first.range != trim(src, start..sp.range.end) {
        return false;
    }
    if prints_nothing(old) {
        return false;
    }
    let mut new = old.to_owned();
    new.replace_range(edit.start - start..edit.end - start, text);
    let range = trim(&new, 0..new.len());
    let cut = match several {
        true => {
            let whole = |t: &str| {
                let parts = split_display_math(t, 0..t.len()).into_iter();
                let shown: Vec<bool> = parts.map(|p| p.1).collect();
                // (an opened formula goes on to the end of the next one, and a comment or a `\` at
                // the end over what is after the block on its line)
                let marks = ["\\[", "\\]", "$$"].map(|m| t.matches(m).count());
                let last = t.rsplit('\n').next().unwrap_or(t);
                let goes_on = t.ends_with('\\') || super::scan::comment_start(last).is_some();
                super::wrapped::one_piece(t).map(|is| (is, shown, marks, goes_on))
            };
            whole(old).is_none() || whole(old) != whole(&new)
        }
        false => {
            can_split_display_math(&sp.kind, &new, range.clone())
                || super::wrapped::is_cut(&sp.kind, &new)
        }
    };
    if prints_nothing(&new) || cut {
        return false;
    }
    for b in &mut *blocks {
        // (one may begin right where the other ends)
        if b.range.start >= edit.end {
            b.range.start = b.range.start - edit.len() + text.len();
            b.range.end = b.range.end - edit.len() + text.len();
        }
    }
    blocks[ix].range = start + range.start..start + range.end;
    true
}

pub fn blocks(spans: &[Span], src: &str, preview: &Preview) -> Vec<Block> {
    let mut spans: Vec<Cow<Span>> = spans
        .iter()
        .filter(|sp| {
            !matches!(sp.kind.as_str(), "Preamble" | "Trailer")
                && src.get(sp.range.start..sp.range.end).is_some()
        })
        .map(Cow::Borrowed)
        .collect();
    let mut rows: Vec<Vec<PlacedRow>> = spans.iter().map(|sp| preview.unit_rows(sp.id)).collect();
    let mut free = preview.unplaced_rows();
    super::wrapped::unwrap(&mut spans, src, &mut rows, &mut free, preview);
    give_front(&spans, src, &mut rows, &mut free, preview);
    give_unplaced_rows(&spans, src, &mut rows, free);
    give_unplaced_images(&spans, src, &mut rows, preview.unplaced_images());
    // a span that only \input's or breaks a page prints nothing itself, so unplaced lines are
    // not its own
    for (r, sp) in rows.iter_mut().zip(&spans) {
        if prints_nothing(&src[sp.range.start..sp.range.end]) {
            r.clear();
        }
    }
    let mut out = vec![];
    for (sp, rows) in spans.iter().zip(rows) {
        let whole = trim(src, sp.range.start..sp.range.end);
        if whole.is_empty() || sp.kind == super::wrapped::EDGE {
            continue;
        }
        if sp.kind == "Env"
            && let Some(parts) = split_environments(src, whole.clone(), sp.id, &rows)
        {
            out.extend(parts);
            continue;
        }
        let segs = if can_split_display_math(&sp.kind, src, whole.clone()) {
            split_display_math(src, whole.clone())
        } else {
            vec![]
        };
        // runs of rows with the same display flag, matched to the pieces in order (TeX sets an
        // empty line, of no height, over an equation that starts its paragraph)
        let mut runs: Vec<(bool, Vec<PlacedRow>)> = vec![];
        // (a footnote's are at the foot, after all of them)
        let mut notes = vec![None; rows.len()];
        if segs.len() > 1 && src[whole.clone()].contains("\\footnote") {
            let rows: Vec<_> = rows.iter().map(|r| &r.row).collect();
            notes = super::glyphmap::note_rows(&rows, &src[whole.clone()]);
        }
        if segs.len() > 1 {
            let text = rows.iter().zip(&notes).filter(|(_, note)| note.is_none());
            for r in text.map(|r| r.0).filter(|r| r.bbox[1] < r.bbox[3]).cloned() {
                match runs.last_mut() {
                    Some((d, v)) if *d == r.display => v.push(r),
                    _ => runs.push((r.display, vec![r])),
                }
            }
        }
        if segs.len() > 1
            && runs.len() == segs.len()
            && runs.iter().zip(&segs).all(|((d, _), (_, m))| d == m)
        {
            for ((_, mut lines), (range, _)) in runs.into_iter().zip(segs) {
                let here = |note: &Option<usize>| {
                    note.is_some_and(|at| range.contains(&(whole.start + at)))
                };
                let own = rows.iter().zip(&notes).filter(|(_, note)| here(note));
                lines.extend(own.map(|r| r.0.clone()));
                out.push(Block {
                    span: sp.id,
                    range,
                    rows: lines,
                });
            }
        } else {
            out.push(Block {
                span: sp.id,
                range: whole,
                rows,
            });
        }
    }
    out
}

/// rtex can group adjacent custom environments into one unit, or return a
/// whole appendices environment as a unit. Split only on complete source
/// boundaries with distinct, matching printed rows. A generated heading or
/// a theorem number may precede the text on its first row.
fn split_environments(
    src: &str,
    whole: Range<usize>,
    span: u64,
    rows: &[PlacedRow],
) -> Option<Vec<Block>> {
    use super::scan::{self, Tok};
    let text = &src[whole.clone()];
    if !text.starts_with("\\begin{") || rows.len() < 2 {
        return None;
    }
    let mut pieces = Vec::new();
    let mut prefix = None;
    let mut suffix = None;
    if let Some(inner) = text.strip_prefix("\\begin{appendices}") {
        let body = inner.strip_suffix("\\end{appendices}")?;
        let begin = text.len() - inner.len();
        let end = begin + body.len();
        let mut at = begin;
        while at < end {
            let rest = &text[at..end];
            let first = at + rest.len() - rest.trim_start().len();
            if first == end {
                break;
            }
            let rest = &text[first..end];
            let next = if let Some(title) = super::caret::heading_title(rest, 0) {
                first + title.end + 1
            } else {
                first + rest.find("\n\n").unwrap_or(rest.len())
            };
            let range = trim(text, first..next);
            if range.is_empty() || !scan::balanced(&text[range.clone()]) {
                return None;
            }
            pieces.push(range);
            at = next;
        }
        prefix = Some(0..begin);
        suffix = Some(end..text.len());
    } else {
        // These must be siblings, not a theorem nested inside a proof or
        // the individual rows of one table. Leave mixed macro blocks alone.
        if !text.contains("\\end{") || !scan::balanced(text) {
            return None;
        }
        let mut depth = 0;
        let mut start = 0;
        let mut last = 0;
        for (at, end, token) in scan::tokens(text) {
            match token {
                Tok::Begin(_) => {
                    if depth == 0 {
                        if !text[last..at].trim().is_empty() {
                            return None;
                        }
                        start = at;
                    }
                    depth += 1;
                }
                Tok::End(_) => {
                    depth -= 1;
                    if depth == 0 {
                        pieces.push(start..end);
                        last = end;
                    }
                }
                Tok::Item => (),
            }
        }
        if last != text.len() {
            return None;
        }
    }
    if pieces.len() < 2 || pieces.len() > rows.len() {
        return None;
    }
    let letters = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let printed: Vec<_> = rows
        .iter()
        .map(|r| letters(&super::glyphmap::plain_text_of(&[&r.row])))
        .collect();
    let block = |range: Range<usize>, lines: &[PlacedRow]| Block {
        span,
        range: whole.start + range.start..whole.start + range.end,
        rows: lines.to_vec(),
    };
    let mut out = Vec::new();
    let mut first = 0;
    for range in pieces {
        let source = &text[range.clone()];
        let wanted = letters(&super::glyphmap::plain_text(source));
        if wanted.is_empty() {
            return None;
        }
        // A separate 'Appendices' title belongs to the opening delimiter.
        if let Some(open) = prefix.take() {
            let title = printed
                .iter()
                .position(|line| line.ends_with(&wanted) || wanted.starts_with(line))?;
            out.push(block(open, &rows[..title]));
            first = title;
        }
        let mut said = String::new();
        let mut last = first;
        while last < rows.len() {
            said.push_str(&printed[last]);
            last += 1;
            if said.ends_with(&wanted) {
                break;
            }
            if said.len() > wanted.len() + 64 {
                return None;
            }
        }
        if !said.ends_with(&wanted) {
            return None;
        }
        out.push(block(range, &rows[first..last]));
        first = last;
    }
    if first != rows.len() {
        return None;
    }
    if let Some(close) = suffix {
        out.push(block(close, &[]));
    }
    Some(out)
}

/// Whether `text` is only `\input`/`\include` commands, bare or in `\IfFileExists`, and comments:
/// it typesets nothing of its own.
fn only_inputs(text: &str) -> bool {
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '{' || c == '}');
        if rest.is_empty() {
            return true;
        }
        let skip = if rest.starts_with('%') {
            rest.find('\n')
        } else if ["\\input{", "\\include{", "\\IfFileExists{"]
            .iter()
            .any(|c| rest.starts_with(c))
        {
            rest.find('}')
        } else {
            return false;
        };
        rest = skip.map_or("", |i| &rest[i + 1..]);
    }
}

/// Whether `text` typesets no lines of its own: `\input`s, comments, page breaks, matter switches
/// and counter/page-style declarations.
pub(super) fn prints_nothing(text: &str) -> bool {
    if only_inputs(text) {
        return true;
    }
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return true;
        }
        if rest.starts_with('%') {
            rest = rest.find('\n').map_or("", |i| &rest[i + 1..]);
            continue;
        }
        let Some(after_slash) = rest.strip_prefix('\\') else {
            return false;
        };
        let len = after_slash
            .bytes()
            .take_while(u8::is_ascii_alphabetic)
            .count();
        if len == 0 {
            return false;
        }
        let name = &after_slash[..len];
        let mut tail = &after_slash[len..];
        let starred = tail.starts_with('*');
        if starred {
            tail = &tail[1..];
        }
        tail = tail.trim_start_matches([' ', '\t']);
        match name {
            "newpage" | "clearpage" | "cleardoublepage" | "pagebreak" | "nopagebreak"
            | "allowbreak" | "FloatBarrier" | "appendix" | "frontmatter" | "mainmatter"
            | "backmatter" | "AImatter" | "bigskip" | "medskip" | "smallskip" | "noindent"
            | "par" | "relax" => {
                if matches!(name, "pagebreak" | "nopagebreak") && tail.starts_with('[') {
                    let Some(close) = tail.find(']') else {
                        return false;
                    };
                    tail = &tail[close + 1..];
                }
                rest = tail;
            }
            "label" | "pagestyle" | "thispagestyle" | "pagenumbering" | "vspace"
            | "bibliographystyle" => {
                let Some(close) =
                    super::scan::group_close(tail, 0).filter(|_| tail.starts_with('{'))
                else {
                    return false;
                };
                rest = &tail[close + 1..];
            }
            "setcounter" | "addtocounter" | "setlength" | "addtolength" => {
                let Some(c1) = super::scan::group_close(tail, 0).filter(|_| tail.starts_with('{'))
                else {
                    return false;
                };
                let tail2 = tail[c1 + 1..].trim_start_matches([' ', '\t']);
                let Some(c2) =
                    super::scan::group_close(tail2, 0).filter(|_| tail2.starts_with('{'))
                else {
                    return false;
                };
                rest = &tail2[c2 + 1..];
            }
            _ => return false,
        }
    }
}

/// The lines the abstract and the keywords print on, given to the span they are written in: a class
/// prints them with its title, as `\maketitle`'s lines or nobody's.
fn give_front(
    spans: &[Cow<Span>],
    src: &str,
    rows: &mut [Vec<PlacedRow>],
    free: &mut Vec<PlacedRow>,
    preview: &Preview,
) {
    use super::front::Part;
    for part in [Part::Abstract, Part::Keywords] {
        let Some(words) = super::front::inside(src, part) else {
            continue;
        };
        let holds = |sp: &Cow<Span>| sp.range.start <= words.start && words.end <= sp.range.end;
        let Some(own) = spans.iter().position(holds) else {
            continue;
        };
        let bare = rows[own].is_empty();
        let done = match part {
            Part::Abstract => !bare,
            // (in an abstract with no lines yet: they are given theirs with it)
            Part::Keywords => {
                let within = |a: Range<usize>| a.start <= words.start && words.end <= a.end;
                bare && super::front::inside(src, Part::Abstract).is_some_and(within)
            }
        };
        if done {
            continue;
        }
        let words = super::glyphmap::plain_text(&src[words]);
        // (what else reads the same, as a title may, is not theirs)
        if printed_in(&words, &rows[own]).is_some() {
            continue;
        }
        let mut pages = preview.pages.keys().take(3);
        let Some(found) = pages.find_map(|p| printed_in(&words, &preview.rows_of(*p))) else {
            continue;
        };
        let is = |r: &PlacedRow| {
            let same = |f: &PlacedRow| (f.page, f.row.line) == (r.page, r.row.line);
            found.iter().any(same)
        };
        if !rows[own].iter().any(is) {
            rows.iter_mut().for_each(|r| r.retain(|r| !is(r)));
            free.retain(|r| !is(r));
            rows[own].extend(found);
        }
    }
}

/// Those of `lines`, a page's, that print `words`, which begin a line or follow their name on it
/// (`Keywords: heat`) and end one. A long text is known by how it begins and ends.
fn printed_in(words: &str, lines: &[PlacedRow]) -> Option<Vec<PlacedRow>> {
    const KNOWN: usize = 20;
    let letters = |s: &str| -> Vec<char> { s.chars().filter(|c| c.is_alphanumeric()).collect() };
    let wanted = letters(words);
    let known = wanted.len().min(KNOWN);
    if known == 0 {
        return None;
    }
    let (begins, ends) = (&wanted[..known], &wanted[wanted.len() - known..]);
    let texts: Vec<String> = lines
        .iter()
        .map(|r| super::glyphmap::plain_text_of(&[&r.row]))
        .collect();
    (0..lines.len()).find_map(|first| {
        // where on the line they can begin: at its start, or after a name
        let line = &texts[first];
        let named = line.find([':', '.', '—', '–']).map(|i| &line[..i]);
        let starts = [Some(""), named].into_iter().flatten();
        let starts: Vec<usize> = starts.map(|s| letters(s).len()).collect();
        let mut said = vec![];
        for (last, text) in texts.iter().enumerate().skip(first) {
            said.extend(letters(text));
            let from = starts
                .iter()
                .find(|&&at| said.get(at..).is_some_and(|s| s.starts_with(begins)));
            let whole = |at: &usize| match wanted.len() <= KNOWN {
                true => said.len() == at + wanted.len(),
                false => said.len() >= at + 2 * KNOWN || said.len() >= at + wanted.len(),
            };
            if said.ends_with(ends) && from.is_some_and(whole) {
                return Some(lines[first..=last].to_vec());
            }
            if from.is_none() && said.len() > starts.iter().max()? + KNOWN {
                return None;
            }
        }
        None
    })
}

/// Lowercase alphanumeric words (length >= 3) in `text`.
fn word_set(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(|w| w.to_lowercase())
        .collect()
}

/// Spans without rows (not placed by the layout) get the unplaced page lines between their placed
/// neighbours: silent page-break/setup spans take none; deferred-body units (`environ`/`\sbox`
/// abstract expanded by `\maketitle`) match the span whose words they print, and remaining units
/// distribute across the unplaced macro/body spans in order.
fn give_unplaced_rows(
    spans: &[Cow<Span>],
    src: &str,
    rows: &mut [Vec<PlacedRow>],
    free: Vec<PlacedRow>,
) {
    let key = |r: &PlacedRow| (r.page, r.bbox[1]);
    let mut i = 0;
    while i < rows.len() {
        if !rows[i].is_empty() {
            i += 1;
            continue;
        }
        let end = (i..rows.len())
            .find(|&k| !rows[k].is_empty())
            .unwrap_or(rows.len());
        let after = rows[..i].iter().rev().find_map(|r| r.last()).map(key);
        let before = rows.get(end).and_then(|r| r.first()).map(key);
        let gap: Vec<&PlacedRow> = free
            .iter()
            .filter(|r| after.is_none_or(|a| key(r) > a) && before.is_none_or(|b| key(r) < b))
            .collect();
        let mut units: Vec<Vec<PlacedRow>> = vec![];
        for r in gap {
            match units.last_mut() {
                Some(u)
                    if u[0].row.dl.lines[u[0].row.line].unit == r.row.dl.lines[r.row.line].unit =>
                {
                    u.push(r.clone())
                }
                _ => units.push(vec![r.clone()]),
            }
        }
        let active: Vec<usize> = (i..end)
            .filter(|&k| {
                spans
                    .get(k)
                    .and_then(|sp| src.get(sp.range.start..sp.range.end))
                    .is_none_or(|t| !prints_nothing(t))
            })
            .collect();
        if active.is_empty() || units.is_empty() {
            i = end;
            continue;
        }
        if active.len() == 1 {
            rows[active[0]] = units.concat();
            i = end;
            continue;
        }
        let span_words: Vec<std::collections::HashSet<String>> = active
            .iter()
            .map(|&k| {
                spans
                    .get(k)
                    .and_then(|sp| src.get(sp.range.start..sp.range.end))
                    .map(|t| {
                        word_set(&super::glyphmap::plain_text(t))
                            .into_iter()
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect();
        let mut claimed = vec![false; units.len()];
        let mut matched_any = false;
        for (ui, u) in units.iter().enumerate() {
            let u_rows: Vec<&crate::render::Row> = u.iter().map(|r| &r.row).collect();
            let u_words = word_set(&super::glyphmap::plain_text_of(&u_rows));
            if u_words.is_empty() {
                continue;
            }
            let mut best: Option<(usize, usize, usize)> = None; // (active_ix, hits, runner_up)
            for (ai, sw) in span_words.iter().enumerate() {
                if sw.is_empty() {
                    continue;
                }
                let hits = u_words.iter().filter(|w| sw.contains(*w)).count();
                match best {
                    None => best = Some((ai, hits, 0)),
                    Some((_, bh, _)) if hits > bh => best = Some((ai, hits, bh)),
                    Some((bi, bh, ru)) if hits > ru => best = Some((bi, bh, hits)),
                    _ => {}
                }
            }
            if let Some((ai, hits, ru)) = best
                && hits > ru
                && (hits >= 2 || u_words.len() == 1)
                && hits * 3 >= u_words.len() * 2
            {
                rows[active[ai]].extend(u.iter().cloned());
                claimed[ui] = true;
                matched_any = true;
            }
        }
        let rest_units: Vec<Vec<PlacedRow>> = units
            .into_iter()
            .enumerate()
            .filter_map(|(ui, u)| (!claimed[ui]).then_some(u))
            .collect();
        let rest_spans: Vec<usize> = active
            .iter()
            .copied()
            .filter(|&k| rows[k].is_empty())
            .collect();
        if !rest_units.is_empty() {
            if rest_units.len() == rest_spans.len() {
                for (k, u) in rest_spans.into_iter().zip(rest_units) {
                    rows[k] = u;
                }
            } else if rest_spans.len() > 1 {
                let mut by_page: Vec<Vec<PlacedRow>> = vec![];
                for u in &rest_units {
                    match by_page.last_mut() {
                        Some(g) if g[0].page == u[0].page => g.extend(u.iter().cloned()),
                        _ => by_page.push(u.clone()),
                    }
                }
                if by_page.len() == rest_spans.len() {
                    for (k, g) in rest_spans.into_iter().zip(by_page) {
                        rows[k] = g;
                    }
                } else if let Some(&first) = rest_spans.first().or(active.first()) {
                    rows[first].extend(rest_units.concat());
                }
            } else if let Some(target) = rest_spans
                .first()
                .copied()
                .or_else(|| (!matched_any).then_some(active[0]))
            {
                rows[target].extend(rest_units.concat());
            }
        }
        i = end;
    }
}

/// Unplaced spans containing `\includegraphics` (such as `\centerline{\includegraphics{…}}`, which
/// ships in `dl.other` with no `dl.lines` entry) get the unowned image box between their placed
/// neighbours.
fn give_unplaced_images(
    spans: &[Cow<Span>],
    src: &str,
    rows: &mut [Vec<PlacedRow>],
    images: Vec<(u32, [f64; 4])>,
) {
    if images.is_empty() {
        return;
    }
    let top_key = |r: &PlacedRow| (r.page, r.bbox[1]);
    let bot_key = |r: &PlacedRow| (r.page, r.bbox[3]);
    let mut used = vec![false; images.len()];
    for i in 0..rows.len() {
        if !rows[i].is_empty() {
            continue;
        }
        let Some(text) = spans
            .get(i)
            .and_then(|sp| src.get(sp.range.start..sp.range.end))
        else {
            continue;
        };
        let has_gfx = text.lines().any(|l| {
            let clean = super::scan::comment_start(l).map_or(l, |c| &l[..c]);
            clean.contains("\\includegraphics") || clean.contains("\\adjincludegraphics")
        });
        if !has_gfx {
            continue;
        }
        let after = rows[..i].iter().rev().find_map(|r| r.last()).map(bot_key);
        let before = rows[i + 1..].iter().find_map(|r| r.first()).map(top_key);
        let Some((idx, &(page, bbox))) = images.iter().enumerate().find(|(k, (p, b))| {
            !used[*k]
                && after.is_none_or(|a| (*p, b[1]) >= (a.0, a.1 - 65536.0))
                && before.is_none_or(|bf| (*p, b[3]) <= (bf.0, bf.1 + 65536.0))
        }) else {
            continue;
        };
        used[idx] = true;
        let line = crate::engine::Line {
            unit: None,
            par: None,
            x: bbox[0],
            y: bbox[3],
            w: bbox[2] - bbox[0],
            h: bbox[3] - bbox[1],
            d: 0.0,
            gsign: 0,
            items: vec![],
        };
        let dl = std::sync::Arc::new(crate::engine::DisplayList {
            lines: vec![line],
            ..Default::default()
        });
        rows[i].push(PlacedRow {
            page,
            bbox,
            display: true,
            row: crate::render::Row {
                dl,
                line: 0,
                dx: 0.0,
                dy: 0.0,
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_edits_match_rebuilding_the_blocks() {
        use crate::engine::ByteRange;
        let preview = Preview::default();
        let src = "   abc é  \n\ndef";
        let offset = src.find("def").unwrap();
        let spans = [
            Span {
                id: 1,
                kind: "Body".into(),
                range: ByteRange {
                    start: 0,
                    end: offset - 2,
                },
            },
            Span {
                id: 2,
                kind: "Body".into(),
                range: ByteRange {
                    start: offset,
                    end: src.len(),
                },
            },
        ];
        for (edit, insert) in [
            (0..0, " "),
            (1..1, " "),
            (3..6, "界"),
            (6..9, ""),
            (9..9, "🌱"),
            (src.len()..src.len(), "!"),
        ] {
            let mut updated = blocks(&spans, src, &preview);
            assert!(shift_blocks(
                &mut updated,
                &spans,
                src,
                edit.clone(),
                insert
            ));
            let mut changed = src.to_owned();
            changed.replace_range(edit.clone(), insert);
            let mut next = spans.clone();
            for sp in &mut next {
                for at in [&mut sp.range.start, &mut sp.range.end] {
                    if *at > edit.start {
                        *at = *at - edit.len() + insert.len();
                    }
                }
            }
            next[1].range.end = changed.len();
            let expected = blocks(&next, &changed, &preview);
            let ranges = |bs: &[Block]| bs.iter().map(|b| b.range.clone()).collect::<Vec<_>>();
            assert_eq!(ranges(&updated), ranges(&expected));
        }
        let mut bs = blocks(&spans, src, &preview);
        assert!(!shift_blocks(&mut bs, &spans, src, 4..4, "$$x$$"));
        assert!(!shift_blocks(&mut bs, &spans, src, 3..offset + 1, ""));
    }

    /// A paper in one environment: its paragraphs, headings, lists and formulas are blocks, as they
    /// are without it, and an edit in one leaves the blocks that finding them again gives.
    #[test]
    fn a_body_in_one_environment_is_cut_into_its_blocks() {
        let parts = [
            "\\maketitle",
            "\\section{One \\emph{b}}\\label{a}",
            "First words, \\verb|{| 5\\% of them.\n% why\nand more.",
            "Text \\[ a = b \\] after it.",
            "\\begin{itemize}\n\\item one\n\n\\item two\n\\end{itemize}",
            "\\begin{verbatim}\n\\section{no}\n\n\\end{verbatim}",
            "{\\small In a group.",
            "And on.}",
            "\\begin{table}\nx & y\n\\end{table}",
            "Last é.",
        ];
        let body = parts.join("\n\n") + "\n";
        for (open, close) in [
            ("\\begin{spacing}{1.5}", "\\end{spacing}"),
            ("\\begin{CJK*}{UTF8}{gbsn}", "\\end{CJK*}"),
            ("\\begin{mine}[a]", "\\end{mine}"),
        ] {
            let src = format!("{open}\n{body}{close}\n");
            let all = |src: &str| {
                let range = crate::engine::ByteRange {
                    start: 0,
                    end: src.len(),
                };
                let kind = "Env".into();
                let span = [Span { id: 1, range, kind }];
                (blocks(&span, src, &Preview::default()), span)
            };
            let ranges = |bs: &[Block]| bs.iter().map(|b| b.range.clone()).collect::<Vec<_>>();
            let (whole, span) = all(&src);
            let texts: Vec<&str> = whole.iter().map(|b| &src[b.range.clone()]).collect();
            assert_eq!(texts, parts);
            let mut kept = 0;
            for (at, c) in src.char_indices() {
                for (len, text) in [
                    (0, "x"),
                    (0, " "),
                    (0, "\n"),
                    (0, "\n\n"),
                    (0, "%"),
                    (0, "\\"),
                    (0, "}"),
                    (0, "\\["),
                    (0, "\\begin{quote}"),
                    (0, "\\end{spacing}"),
                    (c.len_utf8(), ""),
                    (c.len_utf8(), "x y"),
                ] {
                    let edit = at..at + len;
                    let mut now = src.clone();
                    now.replace_range(edit.clone(), text);
                    let mut shifted = whole.clone();
                    if shift_blocks(&mut shifted, &span, &src, edit, text) {
                        kept += 1;
                        assert_eq!(
                            ranges(&shifted),
                            ranges(&all(&now).0),
                            "{at} {text:?} {now}"
                        );
                    }
                }
            }
            // typing in the text finds nothing again
            for word in ["words", "more", "after", "one", "two", "Last"] {
                let at = src.find(word).unwrap() + 1;
                assert!(
                    shift_blocks(&mut whole.clone(), &span, &src, at..at, "x"),
                    "{word}"
                );
            }
            assert!(kept > 500, "{kept}");
        }
    }

    /// The `n`th line of a page, a paragraph of its own.
    fn line(n: usize, h: f64, gsign: i64, text: &str) -> serde_json::Value {
        let y = n as f64 * 1e6;
        let glyphs = text.chars().enumerate().filter(|g| g.1 != ' ');
        let glyphs = glyphs
            .map(|(i, c)| serde_json::json!(["g", 1, c as u32, 1, i as f64 * 4e5, y, 3e5, 0]));
        serde_json::json!({"unit": 1, "par": n, "x": 0, "y": y, "w": 1e7, "h": h, "d": 0,
            "gsign": gsign, "items": glyphs.collect::<Vec<_>>()})
    }

    /// TeX sets an empty line over an equation that starts its paragraph: the text after the
    /// equation is a block of its own all the same, which takes the caret.
    #[test]
    fn text_after_an_equation_that_starts_its_paragraph_is_a_block() {
        use crate::engine::{ByteRange, PageUpdate};
        let (shown, after) = ("\\[ a = b \\]", "Text after it.");
        let body = format!("{shown}\n{after}");
        for (open, close) in [
            ("", ""),
            ("\\begin{spacing}{1.2}\nOne.\n\n", "\n\\end{spacing}"),
        ] {
            let src = format!("{open}{body}{close}");
            let mut lines = vec![
                line(2, 0.0, 1, ""),
                line(3, 5e5, 0, "a = b"),
                line(4, 5e5, 1, after),
            ];
            if !open.is_empty() {
                lines.insert(0, line(1, 5e5, 1, "One."));
            }
            let page: PageUpdate = serde_json::from_value(serde_json::json!({"page": 1,
                "dl": {"fonts": {"1": {"id": 1, "size": 655360.0}}, "lines": lines}}))
            .unwrap();
            let placed = serde_json::from_value(serde_json::json!({"par_id": 1, "fragments":
                [{"page": 1, "first_line": 1, "x": 0, "xs": [0], "baselines": [2e6]}]}));
            let mut preview = Preview::default();
            preview.apply_layout(vec![page], 1, vec![placed.unwrap()], None);
            let span = Span {
                id: 1,
                range: ByteRange {
                    start: 0,
                    end: src.len(),
                },
                kind: if open.is_empty() { "Body" } else { "Env" }.into(),
            };
            let all = blocks(&[span], &src, &preview);
            let told: Vec<_> = all
                .iter()
                .map(|b| {
                    let rows: Vec<_> = b.rows.iter().map(|r| &r.row).collect();
                    let printed = crate::document::glyphmap::plain_text_of(&rows);
                    (&src[b.range.clone()], printed)
                })
                .collect();
            let last: Vec<_> = told.iter().rev().take(2).rev().cloned().collect();
            assert_eq!(last, [(shown, "a = b".into()), (after, after.into())]);
        }
    }

    /// A short heading keeps its line where a float of further on is over it on the page, or one of
    /// before under it.
    #[test]
    fn a_heading_beside_a_float_has_its_line() {
        use crate::engine::{ByteRange, PageUpdate};
        let (heading, float) = (
            "\\section{Soil}",
            "\\begin{figure}[t]\n\\caption{Rates of heat in it}\n\\end{figure}",
        );
        let (one, two) = (
            "We kept every sample cold.",
            "Then they were all read twice.",
        );
        let caption = "Figure 1: Rates of heat in it";
        for (parts, printed) in [
            ([heading, one, float, two], [caption, "1 Soil", one, two]),
            ([one, float, two, heading], [one, two, "1 Soil", caption]),
        ] {
            let src = format!(
                "\\begin{{spacing}}{{1.2}}\n{}\n\\end{{spacing}}",
                parts.join("\n\n")
            );
            let lines = printed
                .iter()
                .zip(1..)
                .map(|(text, n)| line(n, 5e5, 1, text));
            let page: PageUpdate = serde_json::from_value(serde_json::json!({"page": 1,
                "dl": {"fonts": {"1": {"id": 1, "size": 655360.0}},
                    "lines": lines.collect::<Vec<_>>()}}))
            .unwrap();
            let mut preview = Preview::default();
            preview.apply_layout(vec![page], 1, vec![], None);
            let span = Span {
                id: 1,
                range: ByteRange {
                    start: 0,
                    end: src.len(),
                },
                kind: "Env".into(),
            };
            for b in blocks(&[span], &src, &preview) {
                let rows: Vec<_> = b.rows.iter().map(|r| &r.row).collect();
                let is = crate::document::glyphmap::plain_text_of(&rows);
                let want = match &src[b.range.clone()] {
                    t if t == heading => "1 Soil",
                    t if t == float => caption,
                    t => t,
                };
                assert_eq!(is, want, "{src}");
            }
        }
    }

    #[test]
    fn offsets_keep_their_line_through_a_large_edit() {
        let old = "a cat sat.\n\nthe cat ran to a cat.\n\nlast.";
        let new = "a horse sat.\n\nthe horse ran to a horse.\n\nlast.";
        let moved = moved_offsets(old, new);
        for para in ["a cat sat.", "the cat ran to a cat.", "last."] {
            let at = old.find(para).unwrap();
            let is = para.replace("cat", "horse");
            assert_eq!(&new[moved(at)..moved(at + para.len())], is);
        }
        // lines added around a paragraph, and one taken out
        let new = "\\begin{center}\na cat sat.\n\\end{center}\n\nlast.";
        let moved = moved_offsets(old, new);
        assert_eq!(&new[moved(0)..moved(10)], "a cat sat.");
        assert_eq!(
            &new[moved(old.find("last").unwrap())..moved(old.len())],
            "last."
        );
        let moved = moved_offsets("é cat", "éé horse");
        assert!(
            "é cat"
                .char_indices()
                .all(|(o, _)| "éé horse".is_char_boundary(moved(o)))
        );
    }

    #[test]
    fn only_inputs_prints_nothing_of_its_own() {
        assert!(only_inputs(
            "\\input{topic21}\n% next\n\\IfFileExists{topic22.tex}{\\input{topic22}}{}\n\\include{c}"
        ));
        assert!(!only_inputs("\\input{a}\nSome words."));
        assert!(!only_inputs("\\IfFileExists{a.tex}{\\input{a}}{Missing.}"));
        assert!(!only_inputs("\\section{Inputs}"));
    }

    #[test]
    fn incomplete_display_openers_at_span_edges_stay_text() {
        for src in ["x $$", "x \\[", "x \\begin{align}"] {
            let end = src.len() - 1;
            assert_eq!(split_display_math(src, 0..end), vec![(0..end, false)]);
        }
    }

    #[test]
    fn trim_survives_a_stale_range() {
        assert_eq!(trim("  ab  ", 0..6), 2..4);
        // "é" is two bytes: a range ending inside it gives an empty block, not a panic
        assert_eq!(trim("xé", 0..2), 0..0);
        assert_eq!(trim("ab", 1..9), 1..1);
    }

    #[test]
    fn splits_display_math_out_of_text() {
        let src = "text text text\n\\[\n  E = mc^2\n\\]\nafter \\\\[2pt] more";
        let segs = split_display_math(src, 0..src.len());
        let got: Vec<(&str, bool)> = segs.iter().map(|(r, m)| (&src[r.clone()], *m)).collect();
        assert_eq!(
            got,
            vec![
                ("text text text", false),
                ("\\[\n  E = mc^2\n\\]", true),
                ("after \\\\[2pt] more", false)
            ]
        );
        let src = "a \\begin{align}x\\end{align}";
        assert_eq!(split_display_math(src, 0..src.len()).len(), 2);
    }

    #[test]
    fn unplaced_spans_get_the_lines_between_their_neighbours() {
        use crate::render::Row;
        use std::sync::Arc;
        let line = |y: f64, unit: i64| serde_json::json!({"unit": unit, "x": 0, "y": y, "w": 10, "h": 1, "d": 0, "items": []});
        let dl: crate::engine::DisplayList =
            serde_json::from_value(serde_json::json!({"lines": [line(10.0, 1), line(20.0, 2), line(30.0, 3), line(40.0, 4)]})).unwrap();
        let dl = Arc::new(dl);
        let row = |i: usize| {
            let l = &dl.lines[i];
            PlacedRow {
                page: 1,
                bbox: [l.x, l.y - l.h, l.x + l.w, l.y],
                display: false,
                row: Row {
                    dl: dl.clone(),
                    line: i,
                    dx: 0.0,
                    dy: 0.0,
                },
            }
        };
        // spans: placed (line 0), unplaced, placed (line 3); lines 1 and 2 are free, two units for one span
        let mut rows = vec![vec![row(0)], vec![], vec![row(3)]];
        give_unplaced_rows(&[], "", &mut rows, vec![row(1), row(2)]);
        assert_eq!(
            rows[1].iter().map(|r| r.row.line).collect::<Vec<_>>(),
            vec![1, 2]
        );
        let mut rows = vec![vec![row(0)], vec![], vec![], vec![row(3)]];
        give_unplaced_rows(&[], "", &mut rows, vec![row(1), row(2)]);
        assert_eq!((rows[1][0].row.line, rows[2][0].row.line), (1, 2));
    }

    /// A page with these lines, each the text of a unit or nobody's.
    fn printed(lines: &[(String, Option<u64>)]) -> Preview {
        use crate::engine::{PageUpdate, Placement};
        let drawn = lines.iter().enumerate().map(|(n, (text, unit))| {
            let y = n as f64 * 1e6;
            let letters = text.chars().enumerate().filter(|g| g.1 != ' ');
            let glyphs: Vec<_> = letters
                .map(|(i, c)| serde_json::json!(["g", 1, c as u32, 1, i as f64 * 4e5, y, 3e5, 0]))
                .collect();
            serde_json::json!({"unit": unit, "x": 0, "y": y, "w": 1e7, "h": 5e5, "d": 0, "items": glyphs})
        });
        let page: PageUpdate = serde_json::from_value(serde_json::json!({
            "page": 1,
            "dl": {"fonts": {"1": {"id": 1, "size": 655360.0}}, "lines": drawn.collect::<Vec<_>>()}
        }))
        .unwrap();
        let placed = lines.iter().enumerate().filter_map(|(n, (_, unit))| {
            let placed: Placement = serde_json::from_value(serde_json::json!({
                "par_id": (*unit)?,
                "fragments": [{"page": 1, "first_line": n + 1, "x": 0, "xs": [0], "baselines": [n as f64 * 1e6]}]
            }))
            .unwrap();
            Some(placed)
        });
        let mut preview = Preview::default();
        preview.apply_layout(vec![page], 1, placed.collect(), None);
        preview
    }

    #[test]
    fn grouped_environments_split_only_when_their_rows_match() {
        use crate::engine::ByteRange;
        let src = "\\begin{Theorem}One.\\end{Theorem}\n\\begin{Lemma}Two.\\end{Lemma}";
        let span = Span {
            id: 1,
            kind: "Env".into(),
            range: ByteRange {
                start: 0,
                end: src.len(),
            },
        };
        let lines = [
            ("Theorem 1. One.".into(), Some(1)),
            ("Lemma 2. Two.".into(), Some(1)),
        ];
        let b = blocks(std::slice::from_ref(&span), src, &printed(&lines));
        assert_eq!(b.len(), 2);
        assert_eq!(&src[b[1].range.clone()], "\\begin{Lemma}Two.\\end{Lemma}");
        assert_eq!(b[1].rows[0].row.line, 1);
        let mixed = [("One. Two.".into(), Some(1)), ("More.".into(), Some(1))];
        assert_eq!(blocks(&[span], src, &printed(&mixed)).len(), 1);
    }

    /// A class that prints the abstract and the keywords with its title: their lines are theirs,
    /// whether rtex says they are the title's (REVTeX) or nobody's (elsarticle).
    #[test]
    fn an_abstract_and_keywords_have_the_lines_they_print_on() {
        use crate::engine::ByteRange;
        let long = "Heat moves along a rod and faster than was thought";
        let typed = "heat, copper, rods and plates";
        let src = format!(
            "\\begin{{abstract}}\n{long}\n\\end{{abstract}}\n\\keywords{{{typed}}}\n\\maketitle\n"
        );
        let ends: Vec<usize> = src.match_indices(['\n']).map(|(i, _)| i + 1).collect();
        let spans: Vec<Span> = [(0, ends[2]), (ends[2], ends[3]), (ends[3], ends[4])]
            .into_iter()
            .enumerate()
            .map(|(i, (start, end))| Span {
                id: i as u64 + 1,
                kind: "Body".into(),
                range: ByteRange { start, end },
            })
            .collect();
        for (keywords, own) in [(typed, true), (typed, false), ("Heat", true)] {
            let src = src.replace(typed, keywords);
            let cut = typed.len() - keywords.len();
            let mut spans = spans.clone();
            spans[1].range.end -= cut;
            (spans[2].range.start, spans[2].range.end) =
                (spans[2].range.start - cut, spans[2].range.end - cut);
            let (first, second) = match keywords.split_once(" and ") {
                Some((a, b)) => (format!("Keywords: {a}"), format!("and {b}")),
                None => (format!("Key words. {keywords}"), "Received in May".into()),
            };
            let lines = [
                "The Heat",
                "Heat moves along a rod and",
                "faster than was thought",
            ];
            let lines = lines.iter().map(|s| s.to_string()).chain([first, second]);
            let lines: Vec<_> = lines.map(|l| (l, own.then_some(3))).collect();
            let preview = printed(&lines);
            let blocks = blocks(&spans, &src, &preview);
            let lines = |b: &Block| b.rows.iter().map(|r| r.row.line).collect::<Vec<_>>();
            assert_eq!(lines(&blocks[0]), [1, 2], "{keywords} {own}");
            let both = keywords == typed;
            assert_eq!(lines(&blocks[1]), if both { vec![3, 4] } else { vec![3] });
            let rest = match (own, both) {
                (true, true) => vec![0],
                (true, false) => vec![0, 4],
                _ => vec![],
            };
            assert_eq!(lines(&blocks[2]), rest, "{keywords} {own}");
        }
    }

    /// Keywords whose own line prints them leave the title that reads the same its line.
    #[test]
    fn keywords_with_a_line_of_their_own_take_no_other() {
        use crate::engine::ByteRange;
        let title = "\\maketitle\n";
        let src = format!("{title}\\begin{{IEEEkeywords}}\nHeat\n\\end{{IEEEkeywords}}\n");
        let spans =
            [(1, 0, title.len()), (2, title.len(), src.len())].map(|(id, start, end)| Span {
                id,
                kind: "Body".into(),
                range: ByteRange { start, end },
            });
        let preview = printed(&[
            ("Heat".into(), Some(1)),
            ("Ada".into(), Some(1)),
            ("Index Terms—Heat".into(), Some(2)),
        ]);
        let blocks = blocks(&spans, &src, &preview);
        let lines = |b: &Block| b.rows.iter().map(|r| r.row.line).collect::<Vec<_>>();
        assert_eq!(lines(&blocks[0]), [0, 1]);
        assert_eq!(lines(&blocks[1]), [2]);
    }

    #[test]
    fn deferred_abstract_maketitle_and_toc_get_their_own_unplaced_units() {
        use crate::engine::{ByteRange, PageUpdate};
        let src = "\\begin{abstract}\nUse this template to begin typing the summary sheet.\n\\begin{keywords}\nkeyword1; keyword2\n\\end{keywords}\n\\end{abstract}\n\\maketitle\n\\tableofcontents\n\\newpage\n% comment\n\\section{Introduction}";
        let span_of = |id: u64, kind: &str, pat: &str, end_pat: Option<&str>| {
            let start = src.find(pat).unwrap();
            let end = end_pat.map_or(src.len(), |e| src.find(e).unwrap());
            Span {
                id,
                kind: kind.into(),
                range: ByteRange { start, end },
            }
        };
        let spans = [
            span_of(2, "Env", "\\begin{abstract}", Some("\\maketitle")),
            span_of(3, "Body", "\\maketitle", Some("\\tableofcontents")),
            span_of(4, "Heading", "\\tableofcontents", Some("\\newpage")),
            span_of(5, "Body", "\\newpage", Some("\\section{Introduction}")),
            span_of(6, "Heading", "\\section{Introduction}", None),
        ];
        let glyphs = |s: &str, y: f64| {
            s.chars()
                .enumerate()
                .filter(|(_, c)| *c != ' ')
                .map(|(i, c)| {
                    serde_json::json!(["g", 1, c as u32, 1, i as f64 * 400000.0, y, 300000.0, 0])
                })
                .collect::<Vec<_>>()
        };
        let line = |unit: i64, y: f64, text: &str| {
            serde_json::json!({
                "unit": unit, "x": 0.0, "y": y, "w": 10000000.0, "h": 500000.0, "d": 0.0,
                "items": glyphs(text, y)
            })
        };
        let fonts = serde_json::json!({"1": {"id": 1, "size": 655360.0}});
        let p1: PageUpdate = serde_json::from_value(serde_json::json!({
            "page": 1,
            "dl": {
                "fonts": fonts,
                "lines": [
                    line(2, 1000000.0, "Problem Chosen C 2026 MCM Summary Sheet Team Control Number 2705724"),
                    line(3, 2000000.0, "Use this template to begin typing the summary sheet."),
                    line(4, 3000000.0, "Keywords: keyword1; keyword2")
                ]
            }
        }))
        .unwrap();
        let p2: PageUpdate = serde_json::from_value(serde_json::json!({
            "page": 2,
            "dl": {
                "fonts": fonts,
                "lines": [
                    line(9, 1000000.0, "1 Introduction 3"),
                    line(10, 2000000.0, "2 Analysis 5")
                ]
            }
        }))
        .unwrap();
        let p3: PageUpdate = serde_json::from_value(serde_json::json!({
            "page": 3,
            "dl": {
                "fonts": fonts,
                "lines": [line(27, 1000000.0, "1 Introduction")]
            }
        }))
        .unwrap();
        let placed = serde_json::from_value(serde_json::json!({
            "par_id": 6,
            "fragments": [{"page": 3, "first_line": 1, "x": 0.0, "xs": [0.0], "baselines": [1000000.0]}]
        }))
        .unwrap();
        let mut preview = Preview::default();
        preview.apply_layout(vec![p1, p2, p3], 3, vec![placed], None);
        let bs = blocks(&spans, src, &preview);
        assert_eq!(bs.len(), 5);
        // span 2 (abstract) gets only units 3 & 4 on page 1
        assert_eq!(
            bs[0]
                .rows
                .iter()
                .map(|r| (r.page, r.row.line))
                .collect::<Vec<_>>(),
            vec![(1, 1), (1, 2)]
        );
        // span 3 (\maketitle) gets unit 2 (Summary Sheet header) on page 1
        assert_eq!(
            bs[1]
                .rows
                .iter()
                .map(|r| (r.page, r.row.line))
                .collect::<Vec<_>>(),
            vec![(1, 0)]
        );
        // span 4 (\tableofcontents) gets page 2 TOC lines
        assert_eq!(
            bs[2]
                .rows
                .iter()
                .map(|r| (r.page, r.row.line))
                .collect::<Vec<_>>(),
            vec![(2, 0), (2, 1)]
        );
        // span 5 (\newpage + comment) prints nothing
        assert!(bs[3].rows.is_empty());
    }

    #[test]
    fn env_span_with_display_equation_splits_and_other_image_is_placed() {
        use crate::engine::{ByteRange, PageUpdate};
        let src = "Before\n\n\\centerline{\\includegraphics[width=5cm]{qr}}\n\n\\lipsum[8]\n\\begin{equation}\na^2\n\\end{equation}";
        let i1 = src.find("\\centerline").unwrap();
        let i2 = src.find("\\lipsum").unwrap();
        let spans = [
            Span {
                id: 1,
                kind: "Body".into(),
                range: ByteRange { start: 0, end: 6 },
            },
            Span {
                id: 2,
                kind: "Body".into(),
                range: ByteRange {
                    start: i1,
                    end: i2 - 2,
                },
            },
            Span {
                id: 3,
                kind: "Env".into(),
                range: ByteRange {
                    start: i2,
                    end: src.len(),
                },
            },
        ];
        let p1: PageUpdate = serde_json::from_value(serde_json::json!({
            "page": 1,
            "dl": {
                "lines": [
                    {"unit": 1, "x": 0.0, "y": 1000.0, "w": 500.0, "h": 100.0, "d": 0.0, "gsign": 1, "items": []},
                    {"unit": 3, "x": 0.0, "y": 5000.0, "w": 500.0, "h": 100.0, "d": 0.0, "gsign": 1, "items": []},
                    {"unit": 3, "x": 100.0, "y": 6000.0, "w": 300.0, "h": 100.0, "d": 0.0, "gsign": 0, "items": []}
                ],
                "other": [
                    ["M", "save", 100.0, 3500.0, ""],
                    ["M", "set", 100.0, 3500.0, "0.5 0 0 0.5"],
                    ["i", 1, 100.0, 1500.0, 1000.0, 2000.0],
                    ["M", "restore", 100.0, 3500.0, ""]
                ]
            }
        }))
        .unwrap();
        let pl1 = serde_json::from_value(serde_json::json!({
            "par_id": 1,
            "fragments": [{"page": 1, "first_line": 1, "x": 0.0, "xs": [0.0], "baselines": [1000.0]}]
        }))
        .unwrap();
        let pl3 = serde_json::from_value(serde_json::json!({
            "par_id": 3,
            "fragments": [{"page": 1, "first_line": 1, "x": 0.0, "xs": [0.0, 100.0], "baselines": [5000.0, 6000.0]}]
        }))
        .unwrap();
        let mut preview = Preview::default();
        preview.apply_layout(vec![p1], 1, vec![pl1, pl3], None);
        let bs = blocks(&spans, src, &preview);
        // Before, \centerline{\includegraphics...}, \lipsum[8], \begin{equation}...\end{equation}
        assert_eq!(bs.len(), 4);
        assert_eq!(bs[1].rows.len(), 1);
        assert_eq!(bs[1].rows[0].bbox, [100.0, 2500.0, 600.0, 3500.0]);
        assert_eq!(&src[bs[2].range.clone()], "\\lipsum[8]");
        assert!(is_display_math(&src[bs[3].range.clone()]));
    }
}
