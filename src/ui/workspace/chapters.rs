// A document split into files, each in a tab of its own, with rtex: the pages and the PDF of each
// tab have the text of all of them as it is now. `cargo test chapters:: -- --ignored`.
use super::Workspace;
use super::search::tests::{project, untouched};
use crate::ui::editor::Doc;
use crate::ui::settings::AppSettings;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MAIN: &str = "\\documentclass{article}\n\\newcommand{\\model}{Alpha}\n\\begin{document}\nOpening words.\n\n\\input{ch/one}\n\n\\include{ch/two}\n\\end{document}\n";
const ONE: &str = "The \\model{} study begins here.\n\nA second paragraph.\n";
const TWO: &str = "The other chapter ends.\n";
const FILES: [(&str, &str); 3] = [("main.tex", MAIN), ("ch/one.tex", ONE), ("ch/two.tex", TWO)];

struct Thesis<'a> {
    ws: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    dir: PathBuf,
    /// What was not on the pages, or in the PDF.
    missing: Vec<String>,
}

impl<'a> Thesis<'a> {
    fn new(name: &str, files: &[(&str, &str)], cx: &'a mut TestAppContext) -> Self {
        crate::engine::configure("", "/Library/TeX/texbin");
        let bytes: Vec<_> = files.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let dir = project(name, &bytes);
        let (ws, cx) = untouched(&dir, Some(files[0].0), cx);
        cx.update(|_, cx| AppSettings::set(cx, |s| s.autosave = false));
        let missing = vec![];
        let mut thesis = Self {
            ws,
            cx,
            dir,
            missing,
        };
        thesis.prints("study begins", "opened");
        thesis
    }

    fn doc(&mut self) -> Entity<Doc> {
        self.cx.read(|cx| self.ws.read(cx).doc().unwrap().clone())
    }

    /// `file` in the tab shown.
    fn show(&mut self, file: &str) -> Entity<Doc> {
        self.ws
            .update_in(self.cx, |s, w, cx| s.open(file.into(), w, cx));
        self.settle();
        self.doc()
    }

    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.draw(cx).clear(cx));
        self.cx.run_until_parked();
    }

    /// Time goes on for `most` or until `done`.
    fn run(&mut self, most: Duration, done: impl Fn(&Workspace, &gpui_kit::App) -> bool) -> bool {
        let until = Instant::now() + most;
        while Instant::now() < until {
            self.cx.executor().advance_clock(Duration::from_millis(50));
            self.settle();
            if self.cx.read(|cx| done(self.ws.read(cx), cx)) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// The pages shown come to print `text`.
    fn prints(&mut self, text: &str, when: &str) {
        let doc = self.doc();
        let done = |_: &Workspace, cx: &gpui_kit::App| doc.read(cx).printed().contains(text);
        if !self.run(Duration::from_secs(30), done) {
            let page = self.cx.read(|cx| doc.read(cx).printed());
            self.missing
                .push(format!("{when}: no {text:?} on the pages {page:?}"));
        }
    }

    /// No tab's rtex has anything left to do.
    fn calm(&mut self) {
        let mut since = Instant::now();
        let until = since + Duration::from_secs(40);
        while since.elapsed() < Duration::from_millis(700) {
            assert!(Instant::now() < until, "rtex goes on and on");
            let idle = |s: &Workspace, cx: &gpui_kit::App| s.tabs.iter().all(|d| d.read(cx).idle());
            if !self.run(Duration::from_millis(30), idle) {
                since = Instant::now();
            }
        }
    }

    fn edit(&mut self, from: &str, to: &str) {
        let doc = self.doc();
        doc.update(self.cx, |d, cx| d.swap(from, to, cx));
        self.settle();
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.dir.join(file), text).unwrap();
    }

    fn on_disk(&self, file: &str) -> String {
        std::fs::read_to_string(self.dir.join(file)).unwrap()
    }

    fn recompile(&mut self) {
        self.ws.update_in(self.cx, |s, w, cx| s.recompile(w, cx));
    }

    /// The PDF that Export PDF makes now has `text`.
    fn exports(&mut self, text: &str, when: &str) {
        let pdf = self.dir.join("out.pdf");
        let _ = std::fs::remove_file(&pdf);
        self.ws.update(self.cx, |s, cx| s.export(cx));
        let to = pdf.clone();
        self.cx.simulate_new_path_selection(move |_| Some(to));
        self.settle();
        let doc = self.doc();
        let ended = self.run(Duration::from_secs(40), |_, cx| {
            let d = doc.read(cx);
            d.export_progress().is_none() && !d.status.contains("Validating")
        });
        assert!(ended && pdf.exists(), "{when}: no PDF");
        self.in_pdf(&pdf, text, when);
    }

    fn in_pdf(&mut self, pdf: &std::path::Path, text: &str, when: &str) {
        let has = pdf_text(pdf);
        if !has.contains(text) {
            self.missing
                .push(format!("{when}: no {text:?} in the PDF {has:?}"));
        }
    }

    fn end(self) {
        let _ = std::fs::remove_dir_all(&self.dir);
        assert!(self.missing.is_empty(), "\n{}", self.missing.join("\n"));
    }
}

/// The text of a PDF, as the Mac reads it.
fn pdf_text(pdf: &std::path::Path) -> String {
    let script = "function run(a) { ObjC.import('Quartz'); \
        return $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(a[0])).string.js }";
    let out = std::process::Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", script])
        .arg(pdf)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

#[gpui_kit::test]
#[ignore]
fn an_exported_pdf_has_the_latest_text(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-export", &FILES, cx);
    t.exports("study begins", "as opened");
    let one = t.show("ch/one.tex");
    t.prints("study begins", "chapter opened");
    t.edit("begins", "starts");
    one.update(t.cx, |d, cx| d.save(cx));
    t.show("main.tex");
    t.exports("study starts", "saved in the chapter");
    t.recompile();
    t.exports("study starts", "saved in the chapter, then Recompile");
    t.show("ch/one.tex");
    t.edit("starts", "goes on");
    t.show("main.tex");
    t.exports("study goes on", "unsaved in the chapter");
    assert_eq!(t.on_disk("ch/one.tex"), ONE.replace("begins", "starts"));
    // at once, with no time for a look at the disk in between
    t.write("ch/two.tex", "The other chapter was pulled.\n");
    t.exports("chapter was pulled", "changed on disk");
    // the chapter's own tab exports the whole document too
    t.edit("Opening", "First");
    t.show("ch/one.tex");
    t.exports("First words", "unsaved in the main file");
    assert_eq!(t.on_disk("main.tex"), MAIN);
    t.end();
}

/// Quitting with a PDF to export: the main file's tab paused, an edit not saved in the chapter's.
#[gpui_kit::test]
#[ignore]
fn quitting_exports_the_latest_text(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-quit", &FILES, cx);
    for (runs, word) in [(0, "starts"), (1, "resumes")] {
        t.show("ch/one.tex");
        t.prints("study", "chapter opened");
        t.calm();
        t.ws.update_in(t.cx, |s, w, cx| {
            s.tabs[0].update(cx, |d, cx| d.park(false, w, cx));
            assert!(!s.tabs[0].read(cx).engine_live());
        });
        let was = if runs == 0 { "begins" } else { "starts" };
        t.edit(was, word);
        t.write("ch/two.tex", &format!("The other chapter {word} too.\n"));
        assert!(t.ws.update_in(t.cx, |s, w, cx| s.prepare_quit(runs, true, w, cx)));
        assert!(t.run(Duration::from_secs(40), |s, cx| !s.quit_compiling(cx)));
        let pdf = t.dir.join("main.pdf");
        t.in_pdf(&pdf, &format!("study {word}"), "typed, then quit");
        t.in_pdf(&pdf, &format!("chapter {word}"), "on disk, then quit");
    }
    t.end();
}

#[gpui_kit::test]
#[ignore]
fn an_edit_in_one_tab_is_on_the_pages_of_the_others(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-edit", &FILES, cx);
    let one = t.show("ch/one.tex");
    t.prints("Alpha study begins", "chapter opened");
    t.edit("begins", "starts");
    t.prints("study starts", "its own pages");
    t.show("main.tex");
    t.prints("study starts", "unsaved");
    assert_eq!(t.on_disk("ch/one.tex"), ONE, "not written");

    t.show("ch/one.tex");
    one.update_in(t.cx, |d, w, cx| d.undo(w, cx));
    t.show("main.tex");
    t.prints("study begins", "undone");

    t.show("ch/one.tex");
    t.edit("begins", "resumes");
    one.update(t.cx, |d, cx| d.save(cx));
    t.show("main.tex");
    t.prints("study resumes", "saved");
    t.recompile();
    t.prints("study resumes", "saved, then Recompile");

    t.show("ch/two.tex");
    t.prints("study resumes", "in the other chapter's tab");
    t.edit("ends", "closes");
    t.show("main.tex");
    t.prints("chapter closes", "the second chapter");
    t.edit("Opening", "First");
    t.edit("{Alpha}", "{Beta}");
    t.show("ch/one.tex");
    t.prints("First words", "main's words in the chapter's tab");
    t.prints("Beta study", "main's command in the chapter's tab");
    t.prints("chapter closes", "one chapter's in the other's tab");
    t.edit("resumes", "goes on");
    t.prints("Beta study goes on", "typed after that");
    t.end();
}

#[gpui_kit::test]
#[ignore]
fn a_chapter_changed_on_disk_is_on_the_pages(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-disk", &FILES, cx);
    t.write("ch/two.tex", "The other chapter was pulled.\n");
    t.prints("was pulled", "not open");
    t.recompile();
    t.prints("was pulled", "not open, then Recompile");
    t.show("ch/one.tex");
    t.prints("study begins", "chapter opened");
    t.show("main.tex");
    t.write("ch/one.tex", &ONE.replace("begins", "merged"));
    t.prints("study merged", "open in a tab");
    // unsaved in a tab before the engine of the other starts
    t.show("ch/one.tex");
    t.edit("merged", "drafted");
    let main = t.show("main.tex");
    main.update_in(t.cx, |d, w, cx| d.restart_engine(w, cx));
    t.prints("study drafted", "engine started after an unsaved edit");
    t.end();
}

/// A sentence typed in a chapter starts no run in the main file's tab, which is brought up to date
/// once it is shown, with its caret, its place on the page and its undo steps as they were.
#[gpui_kit::test]
#[ignore]
fn typing_in_a_chapter_costs_the_other_tabs_nothing(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-cost", &FILES, cx);
    let main = t.doc();
    t.edit("Opening", "First");
    main.update_in(t.cx, |d, w, cx| {
        d.visit_offset(MAIN.find("words.").unwrap(), w, cx)
    });
    let one = t.show("ch/one.tex");
    t.prints("study begins", "chapter opened");
    one.update_in(t.cx, |d, w, cx| {
        d.visit_offset(ONE.find("begins").unwrap(), w, cx)
    });
    t.calm();
    // the run that each edit gets once typing has paused
    t.cx.executor().advance_clock(Duration::from_secs(90));
    t.calm();
    let main_was = t.cx.read(|cx| main.read(cx).marks());
    let one_was = t.cx.read(|cx| one.read(cx).marks());
    for letter in "quite new and rather long ".chars() {
        t.cx.simulate_input(&letter.to_string());
        t.run(Duration::from_millis(60), |_, _| false);
    }
    t.calm();
    let one_is = t.cx.read(|cx| one.read(cx).marks());
    let runs = one_is.runs - one_was.runs;
    assert!(runs <= 1, "{runs} full runs for a sentence");
    assert_eq!(t.cx.read(|cx| main.read(cx).marks()), main_was);

    t.show("main.tex");
    t.prints("rather long begins", "a sentence");
    t.calm();
    let shown = t.cx.read(|cx| main.read(cx).marks());
    eprintln!(
        "full runs: {runs} for the sentence, {} when main is shown",
        shown.runs - main_was.runs
    );
    let mut same = main_was.clone();
    same.runs = shown.runs;
    assert_eq!(shown, same, "the caret, the scroll and the undo steps");
    t.show("ch/one.tex");
    t.show("main.tex");
    t.calm();
    assert_eq!(
        t.cx.read(|cx| main.read(cx).marks()),
        shown,
        "nothing new, no run"
    );
    t.end();
}

/// Chapter Only has the main file's preamble as it is now, and what the chapter itself brings in.
#[gpui_kit::test]
#[ignore]
fn chapter_only_keeps_up_with_the_other_files(cx: &mut TestAppContext) {
    let one = format!("{ONE}\n\\input ch/deep\n");
    let mut files = FILES.to_vec();
    files[1].1 = &one;
    files.push(("ch/deep.tex", "Deep words.\n"));
    let mut t = Thesis::new("ch-only", &files, cx);
    let one = t.show("ch/one.tex");
    one.update_in(t.cx, |d, w, cx| d.toggle_chapter(w, cx));
    t.prints("Deep words", "Chapter Only");
    t.show("main.tex");
    t.edit("{Alpha}", "{Beta}");
    t.show("ch/deep.tex");
    t.edit("Deep", "Deeper");
    t.show("ch/one.tex");
    t.prints("Beta study", "main's command");
    t.prints("Deeper words", "a file the chapter brings in");
    t.edit("begins", "starts");
    t.prints("study starts", "typed after them");
    let printed = t.cx.read(|cx| one.read(cx).printed());
    assert!(!printed.contains("other chapter"), "{printed}");
    t.end();
}
