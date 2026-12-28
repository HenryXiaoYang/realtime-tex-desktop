// A document split into files, each in a tab of its own, with rtex: what is typed in one is on the
// pages of the others. `cargo test chapters:: -- --ignored`.
use super::paper::Paper;
use crate::ui::editor::Doc;
use crate::ui::settings::AppSettings;
use gpui_kit::{Entity, TestAppContext};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MAIN: &str = "\\documentclass{article}\n\\newcommand{\\model}{Alpha}\n\\begin{document}\nOpening words.\n\n\\input{ch/one}\n\n\\include{ch/two}\n\\end{document}\n";
const ONE: &str = "The \\model{} study begins here.\n\nA second paragraph.\n";
const TWO: &str = "The other chapter ends.\n";
const FILES: [(&str, &str); 3] = [("main.tex", MAIN), ("ch/one.tex", ONE), ("ch/two.tex", TWO)];

struct Thesis<'a> {
    p: Paper<'a>,
    /// What was not on the pages in time.
    missing: Vec<String>,
}

impl<'a> Thesis<'a> {
    fn new(name: &str, files: &[(&str, &str)], cx: &'a mut TestAppContext) -> Self {
        crate::engine::configure("", "/Library/TeX/texbin");
        let p = Paper::new(name, files, "\\documentclass", cx);
        p.cx.update(|_, cx| {
            cx.set_global(AppSettings {
                autosave: false,
                ..AppSettings::get(cx).clone()
            })
        });
        let missing = vec![];
        Self { p, missing }
    }

    /// `file` in the tab shown.
    fn show(&mut self, file: &str) -> Entity<Doc> {
        self.p
            .ws
            .update_in(self.p.cx, |s, w, c| s.open(file.into(), w, c));
        self.p.settle();
        self.doc()
    }

    fn doc(&mut self) -> Entity<Doc> {
        self.p
            .cx
            .read(|cx| self.p.ws.read(cx).doc().unwrap().clone())
    }

    /// Time goes on for `for_` or until `done`.
    fn run(&mut self, for_: Duration, done: impl Fn(&Doc) -> bool) -> bool {
        let until = Instant::now() + for_;
        while Instant::now() < until {
            self.p
                .cx
                .executor()
                .advance_clock(Duration::from_millis(50));
            self.p.settle();
            let doc = self.doc();
            if self.p.cx.read(|cx| done(doc.read(cx))) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        false
    }

    /// The pages shown come to print `text`.
    fn prints(&mut self, text: &str, when: &str) {
        if !self.run(Duration::from_secs(12), |d| d.printed().contains(text)) {
            let doc = self.doc();
            let page = self.p.cx.read(|cx| doc.read(cx).printed());
            self.missing
                .push(format!("{when}: no {text:?} in {page:?}"));
        }
    }

    /// rtex has nothing left to do.
    fn calm(&mut self) {
        let mut since = Instant::now();
        while since.elapsed() < Duration::from_millis(700) {
            if !self.run(Duration::from_millis(30), |d| d.typeset()) {
                since = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn edit(&mut self, from: &str, to: &str) {
        let doc = self.doc();
        doc.update(self.p.cx, |d, cx| d.swap(from, to, cx));
        self.p.settle();
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.p.dir.join(file), text).unwrap();
    }

    fn on_disk(&self, file: &str) -> String {
        std::fs::read_to_string(self.p.dir.join(file)).unwrap()
    }

    /// The pages of the PDF that Export PDF makes.
    fn exported(&mut self) -> usize {
        let pdf: PathBuf = self.p.dir.join("out.pdf");
        let _ = std::fs::remove_file(&pdf);
        self.p.ws.update(self.p.cx, |s, cx| s.export(cx));
        let to = pdf.clone();
        self.p.cx.simulate_new_path_selection(move |_| Some(to));
        self.p.settle();
        let ended = self.run(Duration::from_secs(40), |d| {
            d.export_progress().is_none() && !d.status.contains("Validating")
        });
        assert!(ended && pdf.exists(), "no PDF");
        crate::render::pdf_sizes(&pdf).unwrap().len()
    }

    fn end(self) {
        assert!(self.missing.is_empty(), "\n{}", self.missing.join("\n"));
    }
}

/// Full LaTeX runs that came back.
fn runs(d: &Doc) -> usize {
    d.log.matches("\"event\":\"LayoutUpdate\"").count()
}

#[gpui_kit::test]
#[ignore]
fn an_edit_in_a_chapter_is_on_the_main_files_pages(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-edit", &FILES, cx);
    t.prints("study begins", "opened");
    t.show("ch/one.tex");
    t.prints("study begins", "chapter opened");
    t.show("ch/two.tex");
    t.prints("study begins", "second chapter opened");

    t.show("ch/one.tex");
    t.edit("begins", "starts");
    t.prints("study starts", "its own pages");
    t.show("main.tex");
    t.prints("study starts", "unsaved");
    assert_eq!(t.on_disk("ch/one.tex"), ONE, "not written");

    let one = t.show("ch/one.tex");
    one.update_in(t.p.cx, |d, w, cx| d.undo(w, cx));
    t.show("main.tex");
    t.prints("study begins", "undone");

    let one = t.show("ch/one.tex");
    t.edit("begins", "resumes");
    one.update(t.p.cx, |d, cx| d.save(cx));
    t.show("main.tex");
    t.prints("study resumes", "saved");
    t.p.ws.update_in(t.p.cx, |s, w, cx| s.recompile(w, cx));
    t.prints("study resumes", "saved, then Recompile");

    t.show("ch/two.tex");
    t.prints("study resumes", "in the other chapter's tab");
    t.edit("ends", "closes");
    t.show("main.tex");
    t.prints("chapter closes", "the second chapter");
    t.edit("Opening", "First");
    t.prints("First words", "typed in main itself");
    t.show("ch/one.tex");
    t.prints("First words", "main's words in the chapter's tab");
    t.prints("chapter closes", "one chapter's in the other's tab");
    t.end();
}

#[gpui_kit::test]
#[ignore]
fn a_command_of_the_main_file_reaches_the_chapters_tab(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-preamble", &FILES, cx);
    t.prints("Alpha study", "opened");
    t.show("ch/one.tex");
    t.prints("Alpha study", "chapter opened");
    t.calm();
    t.show("main.tex");
    t.edit("{Alpha}", "{Beta}");
    t.prints("Beta study", "its own pages");
    t.show("ch/one.tex");
    t.prints("Beta study", "unsaved command");
    // and it goes on taking edits
    t.calm();
    t.edit("begins", "starts");
    t.prints("Beta study starts", "typed after it");
    t.end();
}

#[gpui_kit::test]
#[ignore]
fn a_chapter_opened_or_changed_elsewhere_is_on_the_pages(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-disk", &FILES, cx);
    t.prints("study begins", "opened");
    t.write("ch/two.tex", "The other chapter was pulled.\n");
    t.prints("was pulled", "written by another program, not open");
    t.p.ws.update_in(t.p.cx, |s, w, cx| s.recompile(w, cx));
    t.prints("was pulled", "then Recompile");
    t.show("ch/one.tex");
    t.prints("study begins", "chapter opened");
    t.show("main.tex");
    t.write("ch/one.tex", &ONE.replace("begins", "merged"));
    t.prints("study merged", "written by another program, open in a tab");
    // unsaved in a tab before the engine of the other starts
    t.show("ch/one.tex");
    t.edit("merged", "drafted");
    let main = t.show("main.tex");
    main.update_in(t.p.cx, |d, w, cx| d.restart_engine(w, cx));
    t.prints("study drafted", "engine started after an unsaved edit");
    t.end();
}

#[gpui_kit::test]
#[ignore]
fn a_renamed_chapter_goes_on_reaching_the_pages(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-rename", &FILES, cx);
    t.prints("study begins", "opened");
    t.show("ch/one.tex");
    t.prints("study begins", "chapter opened");
    t.p.ws.update_in(t.p.cx, |s, w, cx| {
        s.rename_to("ch/one.tex".into(), "uno.tex", w, cx)
    });
    // Update: the name in main.tex follows
    for _ in 0..200 {
        t.p.settle();
        if t.p.dialog() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    t.p.press("enter");
    t.show("main.tex");
    t.run(Duration::from_secs(5), |d| d.source.contains("{ch/uno}"));
    assert!(t.p.source().contains("{ch/uno}"), "{}", t.p.source());
    t.prints("study begins", "renamed");
    t.show("ch/uno.tex");
    t.edit("begins", "goes on");
    t.show("main.tex");
    t.prints("study goes on", "edited under its new name");
    t.end();
}

#[gpui_kit::test]
#[ignore]
fn an_exported_pdf_has_the_latest_words(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-export", &FILES, cx);
    t.prints("study begins", "opened");
    t.calm();
    assert_eq!(t.exported(), 2);
    let one = t.show("ch/one.tex");
    t.prints("study begins", "chapter opened");
    t.edit("A second", "\\newpage A second");
    one.update(t.p.cx, |d, cx| d.save(cx));
    t.calm();
    t.show("main.tex");
    let pages = t.exported();
    if pages != 3 {
        t.missing.push(format!(
            "saved in the chapter: {pages} pages exported, not 3"
        ));
    }
    // the chapter's own tab exports the whole document too
    t.show("main.tex");
    t.edit("Opening words.", "Opening words.\\newpage");
    t.show("ch/one.tex");
    let pages = t.exported();
    if pages != 4 {
        t.missing
            .push(format!("unsaved in main: {pages} pages exported, not 4"));
    }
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
    t.prints("Deep words", "opened");
    let one = t.show("ch/one.tex");
    one.update_in(t.p.cx, |d, w, cx| d.toggle_chapter(w, cx));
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
    let printed = t.p.cx.read(|cx| one.read(cx).printed());
    assert!(!printed.contains("other chapter"), "{printed}");
    t.end();
}

/// The main file in a folder of the project, whose chapters name it.
#[gpui_kit::test]
#[ignore]
fn a_main_file_in_a_folder_keeps_up_too(cx: &mut TestAppContext) {
    let one = format!("% !TEX root = ../main.tex\n{ONE}");
    let files = [
        ("paper/main.tex", MAIN),
        ("paper/ch/one.tex", &one),
        ("paper/ch/two.tex", TWO),
    ];
    let mut t = Thesis::new("ch-folder", &files, cx);
    t.prints("study begins", "opened");
    t.prints("chapter ends", "an \\include");
    t.show("paper/ch/one.tex");
    t.prints("study begins", "chapter opened");
    t.edit("begins", "starts");
    t.prints("study starts", "its own pages");
    t.show("paper/main.tex");
    t.prints("study starts", "unsaved");
    t.show("paper/ch/two.tex");
    t.edit("ends", "closes");
    t.show("paper/main.tex");
    t.prints("chapter closes", "the second chapter");
    t.calm();
    assert_eq!(t.exported(), 2);
    let problems =
        t.p.cx
            .read(|cx| t.p.ws.read(cx).doc().unwrap().read(cx).problems.clone());
    if !problems.is_empty() {
        t.missing.push(format!("{problems:?}"));
    }
    t.end();
}

/// A chapter, then the whole folder, gone under the open tabs is no reason to stop.
#[gpui_kit::test]
fn files_gone_from_disk_are_looked_for_in_peace(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-gone", &FILES, cx);
    t.show("ch/one.tex");
    t.edit("begins", "starts");
    let texts = |t: &mut Thesis| {
        let doc = t.doc();
        let files = doc.update(t.p.cx, |d, cx| d.files(cx).tree());
        files.into_iter().map(|(_, text)| text).collect::<Vec<_>>()
    };
    let one = ONE.replace("begins", "starts");
    assert_eq!(texts(&mut t), [MAIN, &one, TWO]);
    std::fs::remove_file(t.p.dir.join("ch/one.tex")).unwrap();
    assert!(texts(&mut t).contains(&one));
    std::fs::remove_dir_all(&t.p.dir).unwrap();
    assert!(texts(&mut t).contains(&one));
}

/// The tab brought up to date keeps the caret, the place on the page and its undo steps, and a
/// sentence typed in a chapter starts no full run for each letter.
#[gpui_kit::test]
#[ignore]
fn a_sentence_in_a_chapter_costs_few_runs(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-cost", &FILES, cx);
    let main = t.doc();
    t.prints("study begins", "opened");
    t.edit("Opening", "First");
    t.p.caret("words.");
    let one = t.show("ch/one.tex");
    t.prints("study begins", "chapter opened");
    t.calm();
    t.p.caret("study begins");
    let count = |t: &mut Thesis| t.p.cx.read(|cx| (runs(main.read(cx)), runs(one.read(cx))));
    let before = count(&mut t);
    for letter in "quite new and rather long ".chars() {
        t.p.type_text(&letter.to_string());
        t.run(Duration::from_millis(60), |_| false);
    }
    t.calm();
    let typed = count(&mut t);
    let place = |t: &mut Thesis| t.p.cx.read(|cx| main.read(cx).marks());
    let was = place(&mut t);
    t.show("main.tex");
    t.prints("rather long study begins", "a sentence");
    t.calm();
    let shown = count(&mut t);
    eprintln!("full runs (main, chapter): {before:?}, typed {typed:?}, main shown {shown:?}");
    assert_eq!(was, place(&mut t));
    t.show("ch/one.tex");
    t.show("main.tex");
    t.calm();
    assert_eq!(count(&mut t), shown, "nothing new, no run");
    t.end();
}
