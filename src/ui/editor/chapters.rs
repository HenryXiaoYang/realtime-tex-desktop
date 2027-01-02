// The files of the document a tab's pages are typeset from: `Files` reads them, those open in a tab
// as they are there. rtex has a copy of each, which it reads but once: it is given each that
// changed, in its tab or on disk, when the tab is shown, and before a run or an export asked for. A
// tab not shown costs nothing.
use super::*;
use document::insert::{self, BibEntry, Label};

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

/// A document's files: those open in a tab with the text they have there, unsaved edits too, and
/// the others as they are on disk.
pub struct Files {
    pub(super) root: PathBuf,
    pub(super) path: String,
    pub(super) source: String,
    /// The file it is of.
    pub(super) file: PathBuf,
    /// The other open files.
    pub(super) open: HashMap<PathBuf, String>,
}

impl Files {
    /// The text of each file of the document, in the order LaTeX reads them: the main file and
    /// the files it brings in. A file the main one does not bring in is the document of its own.
    fn texts(&self) -> Vec<String> {
        self.each().into_iter().map(|(_, t)| t).collect()
    }

    /// The texts of the files that are not the one open here.
    pub fn others(&self) -> Vec<String> {
        let others = self.each().into_iter().filter(|(own, _)| !own);
        others.map(|(_, t)| t).collect()
    }

    /// Each file's text, and whether it is the one open here.
    fn each(&self) -> Vec<(bool, String)> {
        self.tree()
            .into_iter()
            .map(|(p, t)| (p == self.file, t))
            .collect()
    }

    /// The text of the file at `path`, which is not the one open here.
    fn text(&self, path: &Path) -> Option<String> {
        let open = path.canonicalize().ok().and_then(|p| self.open.get(&p));
        open.cloned().or_else(|| std::fs::read_to_string(path).ok())
    }

    pub(crate) fn tree(&self) -> Vec<(PathBuf, String)> {
        let main = crate::document::main_for(&self.root, &self.path);
        let main_path = self.root.join(&main);
        let main_text = if main == self.path {
            self.source.clone()
        } else if let Some(text) = self.text(&main_path) {
            text
        } else {
            return vec![(self.file.clone(), self.source.clone())];
        };
        let dir = self.dir();
        let mut files = insert::tex_tree(&main_path, &main_text, &dir, &|p| self.text(p));
        if !files.iter().any(|(p, _)| *p == self.file) {
            files.push((self.file.clone(), self.source.clone()));
        }
        for (p, t) in &mut files {
            if *p == self.file {
                t.clone_from(&self.source);
            }
        }
        files
    }

    /// How many words the file open here has with those it brings in, and of what that is, said
    /// after it: the main file's are the whole document's.
    pub(super) fn words(&self) -> (usize, &'static str) {
        let dir = crate::document::main_dir(&self.root, &self.path);
        let texts = insert::tex_tree(&self.file, &self.source, &dir, &|p| self.text(p));
        let words = texts.iter().map(|(_, t)| document::spell::count_in(t));
        let main = crate::document::main_for(&self.root, &self.path) == self.path;
        let of = match (main, texts.len()) {
            (false, _) => " in this chapter",
            (true, 0 | 1) => "",
            (true, _) => " in all",
        };
        (words.sum(), of)
    }

    /// The labels in the document (all its files), for a cross-reference.
    pub fn labels(&self) -> Vec<Label> {
        let mut seen = std::collections::HashSet::new();
        self.texts()
            .iter()
            .flat_map(|t| insert::labels(t))
            .filter(|l| seen.insert(l.key.clone()))
            .collect()
    }

    /// The entries of the .bib files the document cites from.
    pub fn bib_entries(&self) -> Vec<BibEntry> {
        self.bib_files()
            .iter()
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .flat_map(|t| insert::bib_entries(&t))
            .collect()
    }

    /// The same files with their texts.
    pub(super) fn bibs(&self) -> Vec<(PathBuf, String)> {
        let files = self.bib_files().into_iter();
        files
            .filter_map(|p| Some((p.canonicalize().ok()?, self.text(&p)?)))
            .collect()
    }

    /// The folder LaTeX runs in, from which the names in the document count.
    pub(super) fn dir(&self) -> PathBuf {
        crate::document::main_dir(&self.root, &self.path)
    }

    /// The .bib files the document names, else those beside its main file.
    pub fn bib_files(&self) -> Vec<PathBuf> {
        // a chapter has its bibliography named in the document it is part of
        let main = crate::document::main_for(&self.root, &self.path);
        let named = if main == self.path {
            self.source.clone()
        } else {
            let text = self.text(&self.root.join(&main)).unwrap_or_default();
            format!("{text}\n{}", self.source)
        };
        insert::bib_files(&named, &self.dir())
    }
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

    /// What the document's files are read with, off the UI thread too.
    pub fn files(&self, cx: &App) -> Files {
        Files {
            root: self.root.clone(),
            path: self.path.clone(),
            source: self.source.clone(),
            file: self.file.clone(),
            open: self.open_elsewhere(cx),
        }
    }

    pub(super) fn document_texts(&self, cx: &App) -> Vec<String> {
        self.files(cx).texts()
    }

    /// The labels in the document (all its files).
    pub fn labels(&self, cx: &App) -> Vec<Label> {
        self.files(cx).labels()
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

    /// `text` typed in the open LaTeX box, as its own keys do.
    pub(crate) fn type_in_box(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |s, cx| s.replace_text_in_range(None, text, window, cx));
    }

    /// `text` typed at the end of the preamble in the Document panel, as its own keys do.
    pub(crate) fn type_in_preamble(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        const BEGIN: &str = "\\begin{document}";
        let end = self.source.find(BEGIN).unwrap() + BEGIN.len();
        self.blocks.take_spans(vec![engine::Span {
            id: 1,
            range: engine::ByteRange { start: 0, end },
            kind: "Preamble".into(),
        }]);
        // (as the panel does each time it is drawn)
        self.refresh_preamble_editor(window, cx);
        self.preamble.update(cx, |s, cx| {
            let end = s.value().len();
            s.set_selected_range(end..end, cx);
            s.replace_text_in_range(None, text, window, cx);
        });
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
    use super::{Doc, Files};
    use crate::engine::{self, Msg};
    use crate::ui::settings::AppSettings;
    use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext};
    use serde_json::{Value, json};
    use std::path::{Path, PathBuf};

    const MAIN: &str =
        "\\documentclass{article}\n\\begin{document}\nOne.\n\\input{ch}\n\\end{document}\n";

    /// `files` in a folder of their own, and a window for their tabs.
    fn project<'a>(
        name: &str,
        files: &[(&str, &str)],
        cx: &'a mut TestAppContext,
    ) -> (PathBuf, &'a mut VisualTestContext) {
        let root = std::env::temp_dir().join(format!("rtd-told-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (file, text) in files {
            std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            std::fs::write(root.join(file), text).unwrap();
        }
        engine::configure("/nonexistent/rtex", "");
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings {
                autosave: false,
                ..AppSettings::default()
            });
        });
        (root, cx.add_empty_window())
    }

    /// `file` in a tab, with an rtex that only takes what it is sent.
    fn open(root: &Path, file: &str, cx: &mut VisualTestContext) -> Entity<Doc> {
        cx.update(|window, cx| {
            cx.new(|cx| {
                let mut d = Doc::new(root.into(), file.into(), Default::default(), window, cx);
                d.start_held(window, cx);
                d
            })
        })
    }

    fn set(path: &str, text: &str) -> Value {
        json!({"cmd": "set_document", "path": path, "text": text})
    }

    /// The PDF sent to the journal has every correction, those typed in another tab and not saved
    /// too, and is never one chapter in the place of the whole.
    #[gpui_kit::test]
    fn an_export_is_of_the_whole_paper_as_it_is_now(cx: &mut TestAppContext) {
        let (root, cx) = project("export", &[("main.tex", MAIN), ("ch.tex", "Old.\n")], cx);
        let (main, ch) = (open(&root, "main.tex", cx), open(&root, "ch.tex", cx));
        let out = root.join("out.pdf");
        let sent = |cx: &mut VisualTestContext| main.update(cx, |d, _| d.sent());
        let export = |cx: &mut VisualTestContext| main.update(cx, |d, cx| d.export(None, cx));
        let choose = |cx: &mut VisualTestContext| {
            cx.simulate_new_path_selection(|_| Some(out.clone()));
            cx.run_until_parked();
        };
        // (rtex may be told another place than the one the PDF ends up in)
        let exported = |ch: &str, to: &Path, cx: &mut VisualTestContext| {
            let sent = sent(cx);
            assert_eq!(sent[0], set("ch.tex", ch));
            assert_eq!((sent.len(), &sent[1]["cmd"]), (2, &json!("export_pdf")));
            let path = sent[1]["out"].as_str().map(str::to_string);
            std::fs::write(path.as_ref().unwrap(), crate::ui::editor::blank_pdf(1)).unwrap();
            let done = Msg::Exported { path, ok: true };
            main.update_in(cx, |d, window, cx| d.on_msg(done, window, cx));
            cx.run_until_parked();
            assert!(to.exists());
        };
        sent(cx);

        ch.update(cx, |d, cx| d.swap("Old", "New", cx));
        export(cx);
        choose(cx);
        exported("New.\n", &out, cx);

        ch.update(cx, |d, cx| d.swap("New", "Last", cx));
        assert!(main.update_in(cx, |d, window, cx| d.export_for_quit(window, cx)));
        exported("Last.\n", &root.join("main.pdf"), cx);

        // Chapter Only switched on while the dialog is up, and before
        export(cx);
        main.update(cx, |d, _| {
            d.performance.chapter = Some(d.root.join("alone"))
        });
        choose(cx);
        export(cx);
        assert!(!cx.did_prompt_for_new_path());
        assert!(!main.update_in(cx, |d, window, cx| d.export_for_quit(window, cx)));
        assert!(sent(cx).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// rtex writes the PDF where it is told to, one with LaTeX's errors in it too.
    #[gpui_kit::test]
    fn an_export_with_errors_leaves_the_good_pdf(cx: &mut TestAppContext) {
        let (root, cx) = project("export-bad", &[("main.tex", MAIN)], cx);
        let main = open(&root, "main.tex", cx);
        let pdf = root.join("main.pdf");
        let mut good = crate::ui::editor::blank_pdf(1);
        std::fs::write(&pdf, &good).unwrap();
        for (pages, ok, quit) in [
            (2, true, false),
            (3, true, true),
            (4, false, false),
            (5, false, true),
        ] {
            main.update_in(cx, |d, window, cx| {
                d.sent();
                match quit {
                    true => assert!(d.export_for_quit(window, cx)),
                    false => d.export(None, cx),
                }
            });
            if !quit {
                cx.simulate_new_path_selection(|_| Some(pdf.clone()));
                cx.run_until_parked();
            }
            let made = crate::ui::editor::blank_pdf(pages);
            if ok {
                good.clone_from(&made);
            }
            let kept = || std::fs::read(&pdf).unwrap() == good;
            main.update_in(cx, |d, window, cx| {
                let sent = d.sent();
                let out = sent.iter().find_map(|v| v["out"].as_str()).unwrap();
                std::fs::write(out, &made).unwrap();
                let path = Some(out.to_string());
                d.on_msg(Msg::Exported { path, ok }, window, cx);
                // (the app is gone as soon as nothing holds up the quit)
                let gone = quit && !d.quit_compiling();
                assert!(!gone || kept(), "ok {ok}, as the app quits");
            });
            cx.run_until_parked();
            assert!(kept(), "ok {ok}, quit {quit}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// One of two exports asked for at once is not taken for the other, and a damaged PDF stays out
    /// of the way of the good one. With none there yet, one with errors is better than none.
    #[gpui_kit::test]
    fn each_export_goes_to_its_place_or_says_why_not(cx: &mut TestAppContext) {
        use crate::ui::editor::Notice;
        let (root, cx) = project("exports", &[("main.tex", MAIN)], cx);
        let main = open(&root, "main.tex", cx);
        let pages = |name: &str| std::fs::read(root.join(name)).ok();
        // what rtex hands out as new when LaTeX makes none
        let left = main.read_with(cx, |d, _| d.build().join("export/main.pdf"));
        std::fs::create_dir_all(left.parent().unwrap()).unwrap();
        std::fs::write(&left, "the last one").unwrap();
        let made = main.update(cx, |d, cx| {
            d.sent();
            assert!(d.ask_export(&root.join("a.pdf"), cx));
            assert!(d.ask_export(&root.join("b.pdf"), cx));
            let sent = d.sent().into_iter();
            sent.map(|v| v["out"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        });
        assert!(!left.exists());
        let blank = crate::ui::editor::blank_pdf;
        let answer = |made: &str, pdf: &[u8], ok, cx: &mut VisualTestContext| {
            std::fs::write(made, pdf).unwrap();
            let path = Some(made.to_string());
            main.update_in(cx, |d, window, cx| {
                d.on_msg(Msg::Exported { path, ok }, window, cx)
            });
        };
        answer(&made[0], &blank(1), false, cx);
        let bar = cx.read(|cx| main.read(cx).export_progress());
        assert!(bar.unwrap().1.contains("b.pdf"));
        answer(&made[1], &blank(2), true, cx);
        cx.run_until_parked();
        assert_eq!(pages("a.pdf"), Some(blank(1)));
        assert_eq!(pages("b.pdf"), Some(blank(2)));
        assert!(!made.iter().any(|m| Path::new(m).exists()), "left behind");

        for (pdf, ok, said) in [
            (&blank(3)[..], false, "Kept the old b.pdf"),
            (&blank(3)[..40], true, "Couldn’t export b.pdf"),
        ] {
            let made = main.update(cx, |d, cx| {
                d.notices.clear();
                d.ask_export(&root.join("b.pdf"), cx);
                d.sent()[0]["out"].as_str().unwrap().to_string()
            });
            answer(&made, pdf, ok, cx);
            cx.run_until_parked();
            assert_eq!(pages("b.pdf"), Some(blank(2)));
            main.read_with(cx, |d, _| {
                assert!(d.status.starts_with(said), "{}", d.status);
                match &d.notices[..] {
                    [Notice::PdfKept(path)] => assert!(!ok && path.ends_with("b.pdf")),
                    [Notice::Failed { why, .. }] => {
                        assert!(ok && why.ends_with(". The old b.pdf was kept"), "{why}")
                    }
                    _ => panic!("{said}"),
                }
            });
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// LaTeX's good PDF is the writer's, also when the app's own reader fails on it.
    #[gpui_kit::test]
    fn a_whole_pdf_the_app_cannot_read_is_exported(cx: &mut TestAppContext) {
        use crate::ui::editor::Notice;
        let (root, cx) = project("export-unread", &[("main.tex", MAIN)], cx);
        let main = open(&root, "main.tex", cx);
        let pdf = root.join("main.pdf");
        std::fs::write(&pdf, "old").unwrap();
        let new = b"%PDF-1.5\nnot for this reader\n%%EOF\n";
        main.update_in(cx, |d, window, cx| {
            d.sent();
            d.notices.clear();
            d.ask_export(&pdf, cx);
            let out = d.sent()[0]["out"].as_str().unwrap().to_string();
            std::fs::write(&out, new).unwrap();
            let path = Some(out);
            d.on_msg(Msg::Exported { path, ok: true }, window, cx);
        });
        cx.run_until_parked();
        assert_eq!(std::fs::read(&pdf).unwrap(), new);
        main.read_with(cx, |d, _| {
            assert_eq!(d.status, "Couldn’t validate main.pdf");
            assert!(matches!(&d.notices[..], [Notice::Failed { what, .. }] if *what == d.status));
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The app quits without a word of a PDF it did not replace: the next window tells of it.
    #[gpui_kit::test]
    fn a_pdf_the_quit_did_not_replace_is_told_of(cx: &mut TestAppContext) {
        let (root, cx) = project("export-told", &[("main.tex", MAIN)], cx);
        let main = open(&root, "main.tex", cx);
        let pdf = root.join("main.pdf");
        let told = || crate::ui::editor::take_told();
        told();
        for (there, msg) in [
            (
                false,
                Msg::Exported {
                    path: None,
                    ok: false,
                },
            ),
            (
                true,
                Msg::Exported {
                    path: None,
                    ok: false,
                },
            ),
            (true, Msg::Failed),
        ] {
            if there {
                std::fs::write(&pdf, "old").unwrap();
            }
            main.update_in(cx, |d, window, cx| {
                assert!(d.export_for_quit(window, cx));
                d.on_msg(msg, window, cx);
                assert!(!d.quit_compiling());
            });
            cx.run_until_parked();
            let told = told();
            assert_eq!(told.len(), usize::from(there));
            assert!(told.iter().all(|k| k.path.as_ref() == Some(&pdf)));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// rtex cuts its copy at the bytes it is given: once that is not the source, each later edit
    /// lands in the wrong place on the pages and in the PDF.
    #[gpui_kit::test]
    fn what_rtex_is_told_is_the_source(cx: &mut TestAppContext) {
        let text = MAIN.replace("One.", "Un été gris.\n\n© 温度 et été.");
        let (root, cx) = project("edits", &[("main.tex", &text)], cx);
        let main = open(&root, "main.tex", cx);
        let mut copy = String::new();
        let mut told = |d: &mut Doc, when: &str| {
            let sent = d.sent();
            assert!(!sent.is_empty(), "{when}");
            for v in sent {
                let text = v["text"].as_str().unwrap();
                if v["cmd"] == "set_document" {
                    copy = text.into();
                } else {
                    let [start, end] = ["start", "end"].map(|k| v[k].as_u64().unwrap() as usize);
                    copy.replace_range(start..end, text);
                }
            }
            assert_eq!(copy, *d.source, "{when}");
        };
        main.update_in(cx, |d, window, cx| {
            told(d, "opened");
            // (é and è begin with the same byte, 温 and 湿 too; © and é end with the same one)
            for (from, to) in [
                ("été", "étés"),
                ("é", "è"),
                ("©", "é"),
                ("温度", "湿度"),
                ("Un ètés gris.\n\n", ""),
                ("", "% é\n"),
            ] {
                d.swap(from, to, cx);
                told(d, to);
            }
            let typed = d.source.clone();
            for step in 0..6 {
                d.undo(window, cx);
                told(d, &format!("undo {step}"));
            }
            assert_eq!(*d.source, text);
            for step in 0..6 {
                d.redo(window, cx);
                told(d, &format!("redo {step}"));
            }
            assert_eq!(*d.source, typed);
            d.save(cx);
            let theirs = d.source.replace("été", "l’hiver");
            std::fs::write(d.root.join("main.tex"), theirs).unwrap();
            d.check_disk(window, cx);
            told(d, "another program's write");
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    /// rtex reads the file itself, where a line can end in two bytes: its places would be others.
    #[gpui_kit::test]
    fn a_started_engine_is_told_the_text_as_it_is_here(cx: &mut TestAppContext) {
        let disk = MAIN.replace('\n', "\r\n");
        let (root, cx) = project("crlf", &[("main.tex", &disk)], cx);
        let main = open(&root, "main.tex", cx);
        main.update_in(cx, |d, window, cx| {
            assert_eq!(d.sent(), [set("main.tex", MAIN)]);
            // started anew with an edit not saved
            d.swap("One", "Only", cx);
            d.apply_profile(0, true, window, cx);
            assert_eq!(d.sent(), [set("main.tex", &MAIN.replace("One", "Only"))]);
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The blocks' places in rtex's answer are those of the text it had: with an edit made since,
    /// Bold or Delete would cut inside another word.
    #[gpui_kit::test]
    fn spans_from_before_the_last_edit_are_left(cx: &mut TestAppContext) {
        let (root, cx) = project("spans", &[("main.tex", MAIN)], cx);
        let main = open(&root, "main.tex", cx);
        // rtex's answer, of `src`
        let places = |src: &str| {
            let place = |(id, text): (u64, &str)| {
                let start = src.find(text).unwrap();
                let end = start + text.len();
                let (range, kind) = (engine::ByteRange { start, end }, "Body".into());
                engine::Span { id, range, kind }
            };
            let one = &src[src.find('O').unwrap()..src.find("\n\\input").unwrap()];
            Msg::Spans([(1, one), (2, "\\input{ch}")].map(place).into())
        };
        let blocks = |d: &Doc| {
            let text = |b: &crate::document::Block| d.source[b.range.clone()].to_string();
            d.blocks.iter().map(text).collect::<Vec<_>>()
        };
        main.update_in(cx, |d, window, cx| {
            d.on_msg(places(MAIN), window, cx);
            assert_eq!(blocks(d), ["One.", "\\input{ch}"]);
            d.swap("One", "Once", cx);
            let after_one = places(&d.source);
            d.swap("Once", "Once more", cx);
            d.rtex.as_mut().unwrap().sent();
            d.on_msg(after_one, window, cx);
            assert_eq!(blocks(d), ["Once more.", "\\input{ch}"]);
            let asked = d.rtex.as_mut().unwrap().sent();
            assert_eq!(asked, [json!({"cmd": "spans", "path": "main.tex"})]);
            d.on_msg(places(&d.source), window, cx);
            assert_eq!(blocks(d), ["Once more.", "\\input{ch}"]);
            assert_eq!(d.spans_pending, 0);
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Recompile, or Restart once rtex has died, is how the writer gets the pages moving again.
    #[gpui_kit::test]
    fn recompile_replaces_a_stuck_or_dead_engine_and_keeps_the_edits(cx: &mut TestAppContext) {
        let (root, cx) = project("recompile", &[("main.tex", MAIN)], cx);
        let main = open(&root, "main.tex", cx);
        let run = [json!({"cmd": "request_layout"})];
        main.update_in(cx, |d, window, cx| {
            let started_on = |d: &mut Doc, text: &str| {
                assert_eq!(d.sent(), [set("main.tex", text)]);
                let disk = std::fs::read_to_string(root.join("main.tex")).unwrap();
                assert_eq!((disk.as_str(), d.source.as_str()), (text, text));
            };
            d.sent();
            // the first run of the text as it is may only be slow
            d.recompile_by_hand(window, cx);
            assert_eq!(d.sent(), run);
            d.swap("One", "Two", cx);
            d.sent();
            // (another engine would never answer the quit)
            d.quit_runs = 1;
            d.recompile_by_hand(window, cx);
            assert_eq!(d.sent(), run);
            d.quit_runs = 0;
            d.recompile_by_hand(window, cx);
            started_on(d, &MAIN.replace("One", "Two"));

            d.run_now();
            d.export_started(&root.join("main.pdf"), cx);
            d.on_msg(Msg::Exited("gone".into()), window, cx);
            assert!(!d.engine_live() && !d.compiling && d.export_progress().is_none());
            d.swap("Two", "Three", cx);
            d.recompile(window, cx);
            started_on(d, &MAIN.replace("One", "Three"));

            d.undo(window, cx);
            d.undo(window, cx);
            assert_eq!(*d.source, MAIN);
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    /// rtex knows each file by its place in the project, and LaTeX writes the `.aux` of one that is
    /// \include'd by its place beside the main file.
    #[gpui_kit::test]
    fn a_main_file_in_a_folder_has_its_chapters(cx: &mut TestAppContext) {
        let text = MAIN.replace("\\input{ch}", "\\input{ch/one}\n\\include{ch/two}");
        let one = "% !TEX root = ../main.tex\nFirst.\n";
        let files = [
            ("paper/main.tex", text.as_str()),
            ("paper/ch/one.tex", one),
            ("paper/ch/two.tex", "Second.\n"),
        ];
        let (root, cx) = project("folder", &files, cx);
        let main = open(&root, "paper/main.tex", cx);
        assert_eq!(
            main.update(cx, |d, _| d.sent()),
            files.map(|(file, text)| set(file, text))
        );
        let build = engine::build_dir(&root, "paper/main.tex");
        for out in ["bg/pass-0", "bg/pass-1", "export"] {
            assert!(build.join(out).join("ch").is_dir(), "{out}");
        }

        let tab = open(&root, "paper/ch/one.tex", cx);
        tab.update(cx, |d, cx| d.swap("First", "Only", cx));
        let given = |cx: &mut VisualTestContext| {
            main.update(cx, |d, cx| {
                d.give_files(cx);
                d.sent()
            })
        };
        let only = one.replace("First", "Only");
        assert_eq!(given(cx), [set("paper/ch/one.tex", &only)]);
        assert!(given(cx).is_empty(), "nothing changed");
        std::fs::write(root.join("paper/ch/two.tex"), "Changed.\n").unwrap();
        assert_eq!(given(cx), [set("paper/ch/two.tex", "Changed.\n")]);

        // the numbers and pages need a run with it, which rtex does not start by itself
        main.update_in(cx, |d, window, cx| {
            for given in [false, true] {
                let (revision, background) = (2, false);
                let answer = Msg::Taken {
                    revision,
                    background,
                    given,
                };
                d.on_msg(answer, window, cx);
                let runs = d.sent().len();
                assert_eq!(runs, usize::from(given));
            }
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    #[gpui_kit::test]
    fn a_chapter_alone_has_the_main_preamble(cx: &mut TestAppContext) {
        let preamble =
            "\\documentclass{article}\n% \\begin{document}\n\\newcommand{\\model}{Alpha}\n";
        let text = format!(
            "{preamble}\\begin{{document}}\nOpening.\n\\input{{ch/one}}\n\\end{{document}}\n"
        );
        let files = [
            ("paper/main.tex", text.as_str()),
            (
                "paper/ch/one.tex",
                "% !TEX root = ../main.tex\nOld \\model{}.\n\\input{ch/deep}\n",
            ),
            ("paper/ch/deep.tex", "Deep.\n"),
        ];
        let (root, cx) = project("alone", &files, cx);
        let main = open(&root, "paper/main.tex", cx);
        main.update_in(cx, |d, window, cx| {
            d.toggle_chapter(window, cx);
            assert!(!d.chapter_only() && d.engine_live(), "not a chapter");
        });
        let one = open(&root, "paper/ch/one.tex", cx);
        one.update_in(cx, |d, window, cx| {
            d.swap("Old", "New", cx);
            d.toggle_chapter(window, cx);
            let dir = d.performance.chapter.clone().unwrap();
            let on_disk = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
            let wrapper = on_disk("preview.tex");
            let body = wrapper.strip_prefix(preamble).expect(&wrapper);
            let lines = [
                "\\begin{document}",
                "\\input{chapter.tex}",
                "\\end{document}",
            ];
            assert!(body.lines().eq(lines), "{body}");
            assert_eq!(on_disk("chapter.tex"), *d.source);

            d.start_held(window, cx);
            let sent = [
                set("chapter.tex", &d.source),
                set("preview.tex", &wrapper),
                set("ch/deep.tex", "Deep.\n"),
            ];
            assert_eq!(d.sent(), sent);
            // a command changed in the main file's tab, not saved
            main.update(cx, |d, cx| d.swap("Alpha", "Beta", cx));
            d.give_files(cx);
            let wrapper = wrapper.replace("Alpha", "Beta");
            assert_eq!(d.sent(), [set("preview.tex", &wrapper)]);
        });
        std::fs::remove_dir_all(root).unwrap();
    }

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

    /// The main file's words are the whole paper's, a chapter's its own; unsaved text counts.
    #[test]
    fn words_are_of_the_document_or_the_chapter() {
        let dir = std::env::temp_dir().join(format!("rtd-words-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ch")).unwrap();
        let root = dir.canonicalize().unwrap();
        let doc = |body: &str| {
            format!("\\documentclass{{book}}\\begin{{document}}{body}\\end{{document}}")
        };
        let main = doc("Three words here. \\input{ch/one} \\input{ch/two}");
        for (file, text) in [
            ("main.tex", main.as_str()),
            ("ch/one.tex", "Two words."),
            ("ch/two.tex", "One"),
        ] {
            std::fs::write(root.join(file), text).unwrap();
        }
        let words = |path: &str, source: &str, open: &[(&str, &str)]| {
            Files {
                root: root.clone(),
                path: path.into(),
                source: source.into(),
                file: root.join(path),
                open: open
                    .iter()
                    .map(|(f, t)| (root.join(f), t.to_string()))
                    .collect(),
            }
            .words()
        };
        assert_eq!(words("main.tex", &main, &[]), (6, " in all"));
        assert_eq!(
            words("ch/one.tex", "Two words.", &[]),
            (2, " in this chapter")
        );
        let typed = [("ch/one.tex", "Two words and two more.")];
        assert_eq!(words("main.tex", &main, &typed), (9, " in all"));
        assert_eq!(words("main.tex", &doc("Alone."), &[]), (1, ""));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
