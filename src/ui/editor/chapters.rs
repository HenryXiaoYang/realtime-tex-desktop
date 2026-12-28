use super::*;

/// What the tests of a document in several files look at.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Marks {
    caret: Option<usize>,
    scroll: Point<Pixels>,
    undo: usize,
    /// Full LaTeX runs that came back.
    pub(crate) runs: u64,
}

impl Doc {
    /// The text on every page, from whichever file it is.
    pub(crate) fn printed(&self) -> String {
        let mut text = String::new();
        for &page in self.preview.pages.keys() {
            let (own, live, _) = self.preview.page_parts(page);
            let rows: Vec<&render::Row> = own.iter().chain(&live).collect();
            text.push_str(&glyphmap::plain_text_of(&rows));
            text.push('\n');
        }
        text
    }

    /// One undo step: `from` made `to`.
    pub(crate) fn swap(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        let at = self.source.find(from).expect(from);
        self.checkpoint();
        self.replace(at..at + from.len(), to, cx);
    }

    pub(crate) fn idle(&self) -> bool {
        self.spans_pending == 0 && !self.compiling
    }

    pub(crate) fn marks(&self) -> Marks {
        Marks {
            caret: self.caret.as_ref().map(|c| c.off),
            scroll: self.scroll.offset(),
            undo: self.undo.len(),
            runs: self.layout_version,
        }
    }
}
