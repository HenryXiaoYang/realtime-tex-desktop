// The blocks of the pages, with the spans they are made from and what was worked out from them: the
// caret maps, each page's text and its lines. They are read as a list anywhere and change only here,
// so nothing worked out outlives the blocks it is about.
use super::*;
use document::caret::CharMap;

/// The block lines of a page: the block's index and the line's box (sp).
type Rows = Rc<Vec<(usize, [f64; 4])>>;

#[derive(Default)]
pub(super) struct Blocks {
    list: Vec<document::Block>,
    spans: Vec<engine::Span>,
    /// By block start and page, until the blocks or the source change.
    maps: RefCell<HashMap<(usize, u32), Rc<CharMap>>>,
    /// Until the blocks are others, as `page_rows`; an edit in one keeps them.
    page_text: RefCell<HashMap<u32, SharedString>>,
    page_rows: RefCell<HashMap<u32, Rows>>,
}

impl std::ops::Deref for Blocks {
    type Target = Vec<document::Block>;
    fn deref(&self) -> &Self::Target {
        &self.list
    }
}

impl Blocks {
    pub(super) fn spans(&self) -> &[engine::Span] {
        &self.spans
    }

    /// The spans rtex tells; false when they are those there are.
    pub(super) fn take_spans(&mut self, spans: Vec<engine::Span>) -> bool {
        let new = self.spans != spans;
        if new {
            self.spans = spans;
        }
        new
    }

    /// The blocks found again in `src` and its layout.
    pub(super) fn rebuild(&mut self, src: &str, preview: &document::Preview) {
        self.list = document::blocks(&self.spans, src, preview);
        self.worked_out_anew();
    }

    /// `edit` of `src` is to become `text`: the spans and the blocks stay on their text until rtex
    /// tells its own, and new text at a block's start or end joins that block. False when the blocks
    /// are to be found again (`rebuild`) once the source has the edit.
    pub(super) fn follow(&mut self, src: &str, edit: Range<usize>, text: &str) -> bool {
        let (start, end) = (edit.start, edit.end);
        let shifted = document::shift_blocks(&mut self.list, &self.spans, src, edit, text);
        let mv = |o: usize| o + text.len() - (end - start);
        // Every end of a span moves by one rising function, so they stay in order and apart.
        // New text at the start of a span joins it, else it joins the one ending there.
        let stays = self.spans.iter().any(|s| {
            let r = s.range;
            r.start < r.end && r.end > start && r.start < end.max(start + 1)
        });
        // An edit over several spans: each end within it stays on its own paragraph, found by
        // matching the paragraphs it touches, whole (a piece of one reads like another).
        let inside = |o: usize| start < o && o < end;
        let across = self
            .spans
            .iter()
            .any(|s| inside(s.range.start) || inside(s.range.end));
        let lines = if across {
            src[..start].rfind("\n\n").map_or(0, |i| i + 2)
                ..src[end..].find("\n\n").map_or(src.len(), |i| end + i + 1)
        } else {
            start..end
        };
        let new;
        let moved = if across {
            new = [&src[lines.start..start], text, &src[end..lines.end]].concat();
            Some(document::moved_offsets(&src[lines.clone()], &new))
        } else {
            None
        };
        let to = |o: usize| match &moved {
            Some(_) if o <= lines.start => o,
            Some(_) if o >= lines.end => mv(o),
            Some(m) => lines.start + m(o - lines.start),
            None if o < start => o,
            None if o > end || (o == end && start < end) => mv(o),
            None if o == start && stays => start,
            None if o == start => mv(end),
            // (no end of a span is inside, so none gets here)
            None => start,
        };
        // whole paragraphs put before one: it starts where its first line went
        let first = moved.as_ref().map(|m| lines.start + m(0));
        for sp in &mut self.spans {
            let r = &mut sp.range;
            let leads = r.start == lines.start && r.start < r.end;
            (r.start, r.end) = (to(r.start), to(r.end));
            if let Some(first) = first.filter(|_| leads) {
                r.start = first.min(r.end);
            }
        }
        self.maps.get_mut().clear();
        shifted
    }

    /// No blocks on the pages; the spans stay.
    pub(super) fn forget(&mut self) {
        self.list.clear();
        self.worked_out_anew();
    }

    fn worked_out_anew(&mut self) {
        self.maps.get_mut().clear();
        self.page_text.get_mut().clear();
        self.page_rows.get_mut().clear();
    }

    /// The caret map of block `bi` on `page`, made by `make` the first time it is asked for.
    pub(super) fn map(
        &self,
        bi: usize,
        page: u32,
        make: impl FnOnce(&document::Block) -> Option<CharMap>,
    ) -> Option<Rc<CharMap>> {
        let b = self.list.get(bi)?;
        let key = (b.range.start, page);
        if let Some(m) = self.maps.borrow().get(&key) {
            return Some(m.clone());
        }
        let m = Rc::new(make(b)?);
        self.maps.borrow_mut().insert(key, m.clone());
        Some(m)
    }

    /// The lines of the blocks on `page`, found for all pages at once: the pointer asks at each
    /// move, and a long document has thousands.
    pub(super) fn rows_on(&self, page: u32) -> Rows {
        let mut pages = self.page_rows.borrow_mut();
        if pages.is_empty() {
            let mut all: HashMap<u32, Vec<(usize, [f64; 4])>> = HashMap::new();
            for (bi, b) in self.list.iter().enumerate() {
                for r in &b.rows {
                    all.entry(r.page).or_default().push((bi, r.bbox));
                }
            }
            pages.extend(all.into_iter().map(|(n, rows)| (n, Rc::new(rows))));
        }
        pages.get(&page).cloned().unwrap_or_default()
    }

    /// The text printed on page `n` of `pages`, block by block, for VoiceOver.
    pub(super) fn text_of_page(&self, n: u32, pages: impl Iterator<Item = u32>) -> SharedString {
        if let Some(t) = self.page_text.borrow().get(&n) {
            return t.clone();
        }
        let printed = pages::printed_pages(&self.list);
        let mut kept = self.page_text.borrow_mut();
        for page in pages.chain([n]) {
            let text = printed.get(&page).map_or(String::new(), |t| t.join("\n"));
            kept.insert(page, text.into());
        }
        kept[&n].clone()
    }
}

#[cfg(test)]
impl Blocks {
    pub(super) fn forget_text(&self) {
        self.page_text.borrow_mut().clear();
    }

    /// The blocks known, but nothing of them on the pages yet.
    pub(super) fn undrawn(&mut self) {
        self.list.iter_mut().for_each(|b| b.rows.clear());
        self.worked_out_anew();
    }
}

#[cfg(test)]
mod tests {
    use super::{Blocks, HashMap, Range, engine};

    fn rnd(n: usize, seed: &mut u64) -> usize {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 33) as usize) % n
    }

    /// A paragraph of some kind with `#tag ` in it, which no replacement here touches.
    fn para(tag: usize, seed: &mut u64) -> String {
        let words = ["cat", "dog", "é", "the", "a", "$x$", "Cat", "ran."];
        let line = |seed: &mut u64| {
            let n = 1 + rnd(5, seed);
            (0..n)
                .map(|_| words[rnd(words.len(), seed)])
                .collect::<Vec<_>>()
                .join(" ")
        };
        let l = line(seed);
        match rnd(6, seed) {
            0 => format!("\\section{{#{tag} {l}}}"),
            1 => format!(
                "\\begin{{itemize}}\n  \\item #{tag} {l}\n  \\item {}\n\\end{{itemize}}",
                line(seed)
            ),
            2 => format!("#{tag} {l}\n{}.", line(seed)),
            3 => format!("{l} #{tag} \n\\[ a = 1 \\]\n{}", line(seed)),
            _ => format!("#{tag} {l}."),
        }
    }

    fn file(paras: &[String]) -> String {
        format!(
            "\\begin{{document}}\n{}\n\\end{{document}}\n",
            paras.join("\n\n")
        )
    }

    /// Spans as rtex tells them: each unit with its newline, blank lines between.
    fn spans_of(src: &str) -> Vec<engine::Span> {
        let (mut spans, mut at, mut from, mut env) = (vec![], 0, None, 0i32);
        let mut push = |range: Range<usize>| {
            spans.push(engine::Span {
                id: spans.len() as u64,
                range: engine::ByteRange {
                    start: range.start,
                    end: range.end,
                },
                kind: "Body".into(),
            })
        };
        for line in src.split_inclusive('\n') {
            env += line.starts_with("\\begin{itemize}") as i32;
            env -= line.starts_with("\\end{itemize}") as i32;
            let alone = line.starts_with("\\section")
                || line.starts_with("\\begin{document}")
                || line.starts_with("\\end{document}");
            if alone || (line == "\n" && env == 0) {
                if let Some(f) = from.take() {
                    push(f..at);
                }
                if alone {
                    push(at..at + line.len());
                }
            } else {
                from.get_or_insert(at);
            }
            at += line.len();
        }
        if let Some(f) = from {
            push(f..at);
        }
        spans
    }

    /// The edit `Doc::replace` makes of the whole file becoming `new`.
    fn edit<'a>(old: &str, new: &'a str) -> (Range<usize>, &'a str) {
        let mut p = old
            .bytes()
            .zip(new.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        while !old.is_char_boundary(p) || !new.is_char_boundary(p) {
            p -= 1;
        }
        let most = (old.len() - p).min(new.len() - p);
        let mut s = old
            .bytes()
            .rev()
            .zip(new.bytes().rev())
            .take(most)
            .take_while(|(a, b)| a == b)
            .count();
        while !old.is_char_boundary(old.len() - s) || !new.is_char_boundary(new.len() - s) {
            s -= 1;
        }
        (p..old.len() - s, &new[p..new.len() - s])
    }

    fn tags(src: &str) -> impl Iterator<Item = (&str, usize)> {
        src.match_indices('#').filter_map(|(i, _)| {
            let n = 1 + src[i + 1..].find(|c: char| !c.is_ascii_digit())?;
            (src[i + n..].starts_with(' ')).then(|| (&src[i..i + n], i))
        })
    }

    /// The spans of `old`, followed through its change to `new`: still in order and apart, and
    /// each tag both files have is in the span it was in. Where lines came and went (`same_lines`
    /// false), only a paragraph left as it was can be told for certain.
    fn follows(old: &str, new: &str, same_lines: bool, what: &str) {
        let mut blocks = Blocks::default();
        blocks.take_spans(spans_of(old));
        let (range, text) = edit(old, new);
        blocks.follow(old, range, text);
        let shown = || format!("{what}\n{old:?}\n{new:?}\n{:?}", blocks.spans());
        let mut last = 0;
        for s in blocks.spans() {
            let r = s.range.start..s.range.end;
            assert!(
                last <= r.start && new.get(r.clone()).is_some(),
                "{}",
                shown()
            );
            last = r.end;
        }
        let now: HashMap<&str, usize> = tags(new).collect();
        for (tag, at) in tags(old) {
            let Some(&is) = now.get(tag) else { continue };
            let was = spans_of(old)
                .into_iter()
                .find(|s| s.range.start <= at && at < s.range.end)
                .unwrap();
            if !same_lines && !new.contains(&old[was.range.start..was.range.end]) {
                continue;
            }
            let r = blocks.spans()[was.id as usize].range;
            assert!(r.start <= is && is < r.end, "{tag} {}", shown());
        }
    }

    #[test]
    fn spans_stay_on_their_paragraphs_through_large_edits() {
        let given = std::env::var("SEED").ok().and_then(|s| s.parse().ok());
        // (a short paragraph beside a formula that is another's now is in the last two)
        for seed in given.map_or(vec![1, 5, 99], |seed| vec![seed]) {
            large_edits(seed);
        }
    }

    fn large_edits(mut seed: u64) {
        let seed = &mut seed;
        for case in 0..3000 {
            let mut tag = 0;
            let mut fresh = |seed: &mut u64| {
                tag += 1;
                para(tag, seed)
            };
            let paras: Vec<String> = (0..2 + rnd(7, seed)).map(|_| fresh(seed)).collect();
            let old = file(&paras);
            let kind = rnd(3, seed);
            let new = match kind {
                // Replace All
                0 => {
                    let (q, w) = [
                        ("cat", "cats"),
                        ("cat", ""),
                        ("cat", "horse"),
                        (" ran.", ""),
                        (".", ""),
                        ("a", "an"),
                        ("é", "éé"),
                        ("$x$", "$x^2$ and"),
                    ][rnd(8, seed)];
                    old.replace(q, w)
                        .replace("\\begin{documentcats}", "\\begin{document}")
                        .replace("\\begin{documentan}", "\\begin{document}")
                }
                // paragraphs pasted over a selection
                1 => {
                    let body = 17..old.len() - 16;
                    let mut at = || {
                        let mut o = body.start + rnd(body.len(), seed);
                        while !old.is_char_boundary(o) {
                            o -= 1;
                        }
                        o
                    };
                    let (a, b) = (at(), at());
                    let pasted: Vec<String> = (0..1 + rnd(3, seed)).map(|_| fresh(seed)).collect();
                    let mut new = old.clone();
                    new.replace_range(a.min(b)..a.max(b), &pasted.join("\n\n"));
                    new
                }
                // the file changed under us: paragraphs gone, new and reworded
                _ => {
                    let mut next = vec![];
                    for p in &paras {
                        match rnd(5, seed) {
                            0 => {}
                            1 => next.extend([fresh(seed), p.clone()]),
                            2 => next.push(p.replace("cat", "lion").replace("the", "one")),
                            _ => next.push(p.clone()),
                        }
                    }
                    file(&next)
                }
            };
            if new == old || !new.starts_with("\\begin{document}\n") {
                continue;
            }
            follows(&old, &new, kind == 0, &format!("case {case}"));
            // and back, as undo does
            if new.ends_with("\\end{document}\n") {
                follows(&new, &old, kind == 0, &format!("case {case} undone"));
            }
        }
    }
}
