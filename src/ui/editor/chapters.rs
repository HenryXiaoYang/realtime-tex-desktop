// The other files of the document a tab's pages are typeset from. rtex has a copy of each, which it
// reads but once: it is given each that changed, in its tab or on disk, when the tab is shown, and
// before a run or an export asked for. A tab not shown costs nothing.
use super::*;

/// The files open in a tab, of any window.
#[derive(Default)]
struct Open(Vec<WeakEntity<Doc>>);

impl Global for Open {}

pub(super) fn now_open(cx: &mut Context<Doc>) {
    let this = cx.weak_entity();
    let open = &mut cx.default_global::<Open>().0;
    open.retain(|d| d.upgrade().is_some());
    open.push(this);
}

/// Chapter Only's document: the preamble of `main`, and the chapter.
pub(super) fn wrapper(main: &str) -> Option<String> {
    let preamble = &main[..document::preamble::begin_document(main)?];
    Some(format!(
        "{preamble}\\begin{{document}}\n\\input{{chapter.tex}}\n\\end{{document}}\n"
    ))
}

impl Doc {
    /// The document's files, those in other tabs with the text they have there, saved or not.
    fn files_now(&self, cx: &Context<Self>) -> inserting::Files {
        let this = cx.entity_id();
        let open = cx.try_global::<Open>().into_iter().flat_map(|o| &o.0);
        let others = open
            .filter_map(|d| d.upgrade())
            // (this one cannot be read while it is being updated)
            .filter(|d| d.entity_id() != this);
        let open = others.filter_map(|d| {
            let d = d.read(cx);
            let file = d.root.join(&d.path).canonicalize().ok()?;
            Some((file, d.source.clone()))
        });
        inserting::Files {
            open: open.collect(),
            ..self.files()
        }
    }

    /// The document's other files given to rtex as they are now.
    pub(super) fn give_files(&mut self, cx: &Context<Self>) {
        if self.rtex.is_some() {
            self.give(self.files_now(cx).tree());
        }
    }

    /// The same for the tab in view, now and then: the files are read off the UI thread.
    pub fn keep_up(&mut self, cx: &mut Context<Self>) {
        if self.rtex.is_none() || self.look.is_some() {
            return;
        }
        let files = self.files_now(cx);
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
        let real = |p: PathBuf| p.canonicalize().unwrap_or(p);
        let own = real(self.root.join(&self.path));
        // Chapter Only has the files as LaTeX names them, from the main file's folder
        let dir = real(if chapter {
            self.dir()
        } else {
            self.root.clone()
        });
        let Some(r) = self.rtex.as_mut() else { return };
        for (i, (path, text)) in tree.into_iter().enumerate() {
            let file = match path.strip_prefix(&dir) {
                _ if path == own => None,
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
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Marks {
    caret: Option<usize>,
    scroll: Point<Pixels>,
    undo: usize,
    /// Full LaTeX runs that came back.
    pub(crate) runs: u64,
}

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
