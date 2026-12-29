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
        let to_next = start == end && self.spans.iter().any(|s| s.range.start == start);
        for sp in &mut self.spans {
            let r = &mut sp.range;
            if r.start > end || (r.start == end && start < end) {
                (r.start, r.end) = (mv(r.start), mv(r.end));
            } else if r.end > start || (r.end == start && !to_next) {
                (r.start, r.end) = (r.start.min(start), mv(r.end.max(end)));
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
