// The other files of the document a tab's pages are typeset from. rtex has a copy of each, which it
// reads but once: it is given each that changed, in its tab or on disk, when the tab is shown, and
// before a run or an export asked for. A tab not shown costs nothing.
use super::*;

/// The files open in a tab, of any window.
#[derive(Default)]
struct Open(Vec<(PathBuf, WeakEntity<Doc>)>);

impl Global for Open {}

/// Chapter Only's document: the preamble of `main`, and the chapter.
pub(super) fn wrapper(main: &str) -> Option<String> {
    let preamble = &main[..document::preamble::begin_document(main)?];
    Some(format!(
        "{preamble}\\begin{{document}}\n\\input{{chapter.tex}}\n\\end{{document}}\n"
    ))
}

impl Doc {
    pub(super) fn now_open(&self, cx: &mut Context<Self>) {
        let this = (self.file.clone(), cx.weak_entity());
        let open = &mut cx.default_global::<Open>().0;
        open.retain(|(_, d)| d.upgrade().is_some());
        open.push(this);
    }

    /// The other open files, as they are in their tabs.
    pub(super) fn open_elsewhere(&self, cx: &App) -> HashMap<PathBuf, String> {
        let open = cx.try_global::<Open>().into_iter().flat_map(|o| &o.0);
        // (its own cannot be read while it is being updated)
        open.filter(|(file, _)| *file != self.file)
            .filter_map(|(file, d)| Some((file.clone(), d.upgrade()?.read(cx).source.clone())))
            .collect()
    }

    /// The document's other files given to rtex as they are now, saved or not.
    pub fn give_files(&mut self, cx: &App) {
        if self.rtex.is_some() {
            self.give(self.files(cx).tree());
        }
    }

    /// The same for the tab in view, now and then: the files are read off the UI thread.
    pub fn keep_up(&mut self, cx: &mut Context<Self>) {
        if self.rtex.is_none() || self.look.is_some() {
            return;
        }
        let files = self.files(cx);
        let read = cx.background_executor().spawn(async move { files.tree() });
        self.look = Some(cx.spawn(async move |this, cx| {
            let tree = read.await;
            let _ = this.update(cx, |d, _| d.give(tree));
        }));
    }

    fn give(&mut self, tree: Vec<(PathBuf, String)>) {
        // (one still reading may have older text)
        self.look = None;
        let chapter = self.chapter_only();
        let dir = if chapter {
            self.dir()
        } else {
            self.root.clone()
        };
        let dir = dir.canonicalize().unwrap_or(dir);
        let Some(r) = self.rtex.as_mut() else { return };
        for (i, (path, text)) in tree.into_iter().enumerate() {
            let file = match path.strip_prefix(&dir) {
                _ if path == self.file => None,
                _ if chapter && i == 0 => wrapper(&text).map(|t| ("preview.tex".into(), t)),
                Ok(path) => Some((crate::ui::slashed(path), text)),
                Err(_) => None,
            };
            if file.is_some_and(|(path, text)| r.give(path, text)) {
                self.unanswered += 1;
            }
        }
    }
}

/// What the tests of a document in several files look at.
#[cfg(test)]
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

    /// The middle of the printed `text`, in the window.
    pub(crate) fn spot(&self, text: &str) -> Point<Pixels> {
        let at = self.source.find(text).expect(text);
        let over = |page| self.boxes_over(page, at..at + text.len(), true);
        let mut pages = self.preview.pages.keys();
        let (page, [l, t, r, b]) = pages
            .find_map(|&p| Some((p, *over(p).first()?)))
            .expect(text);
        let sp = |v: f64| px(page_px(v, self.zoom));
        self.page_origin(page) + point(sp((l + r) / 2.0), sp((t + b) / 2.0))
    }

    /// The middle of the + beside what the pointer is over.
    pub(crate) fn plus(&self) -> Point<Pixels> {
        let over = self.hover.as_ref().expect("a + shows");
        let (x, y) = self.plus_at(over);
        self.page_origin(over.page) + point(px(x + 12.0), px(y + 12.0))
    }

    /// Where the caret was drawn, in the window.
    pub(crate) fn caret_drawn(&self) -> Option<Bounds<Pixels>> {
        self.caret_bounds.get()
    }

    fn page_origin(&self, page: u32) -> Point<Pixels> {
        let bounds = self.page_bounds.take();
        self.page_bounds.set(bounds.clone());
        let page = bounds.iter().find(|p| p.0 == page);
        page.expect("the page is in view").1.origin
    }

    /// One undo step: `from` made `to`.
    pub(crate) fn swap(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        let at = self.source.find(from).expect(from);
        self.checkpoint();
        self.replace(at..at + from.len(), to, cx);
    }

    pub(crate) fn typeset(&self) -> bool {
        self.rtex.is_some() && self.spans_pending == 0 && !self.compiling
    }

    /// The caret, the scroll and the undo steps.
    pub(crate) fn marks(&self) -> (Option<usize>, Point<Pixels>, usize) {
        let caret = self.caret.as_ref().map(|c| c.off);
        (caret, self.scroll.offset(), self.source.steps().len())
    }

    /// The LaTeX box, or Source mode, with the caret at `at` of the source.
    pub(crate) fn type_in(
        &mut self,
        at: usize,
        source_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if source_mode {
            self.set_source_mode(true, window, cx);
            return self
                .code
                .update(cx, |s, cx| s.set_selected_range(at..at, cx));
        }
        let block = self
            .blocks
            .iter()
            .rposition(|b| b.range.start <= at)
            .unwrap();
        let from = self.blocks[block].range.start;
        self.activate(block, at - from, window, cx);
    }

    /// The LaTeX box open at the end of the file, with text that is not in the source yet.
    pub(crate) fn box_past_the_end(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let end = self.source.len();
        self.active = Some(Active::new(0, end..end, false, None));
        self.edit_in_box(text.into(), text.len(), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::inserting::Files;

    #[test]
    fn the_files_have_their_text_in_a_tab_and_one_not_read_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("rtd-files-now-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ch")).unwrap();
        let root = dir.canonicalize().unwrap();
        let write = |file: &str, text: &[u8]| std::fs::write(root.join(file), text).unwrap();
        write(
            "main.tex",
            b"\\documentclass{article}\\input{ch/one}\\input{ch/two}",
        );
        write("ch/one.tex", b"one");
        write("ch/two.tex", b"two");
        let files = |open: &str| Files {
            root: root.clone(),
            path: "ch/one.tex".into(),
            source: "typed here".into(),
            file: root.join("ch/one.tex"),
            open: [(root.join(open), "typed there \\input{ch/new}".into())].into(),
        };
        let texts = |f: Files| f.tree().into_iter().map(|(_, t)| t).collect::<Vec<_>>();
        write("ch/new.tex", b"new");
        let two = "typed there \\input{ch/new}";
        assert_eq!(texts(files("ch/two.tex"))[1..], ["typed here", two, "new"]);
        // (a tab whose file is not in the document, a chapter gone)
        std::fs::remove_file(root.join("ch/two.tex")).unwrap();
        assert_eq!(texts(files("ch/other.tex"))[1..], ["typed here"]);
        // not text: never taken for an empty main file
        write("main.tex", b"\xff\xfe");
        assert_eq!(texts(files("ch/two.tex")), ["typed here"]);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
