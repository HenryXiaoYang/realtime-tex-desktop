// A document split into files, each in a tab of its own, with rtex: what is typed in one is on the
// pages of the others. `cargo test chapters:: -- --ignored`.
use super::paper::Paper;
use crate::ui::editor::Doc;
use crate::ui::settings::AppSettings;
use gpui_kit::{Entity, MouseButton, TestAppContext};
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

    /// The PDF that Export PDF makes now has `text`.
    fn exports(&mut self, text: &str, when: &str) {
        self.exported();
        self.in_pdf("out.pdf", text, when);
    }

    fn in_pdf(&mut self, pdf: &str, text: &str, when: &str) {
        let has = pdf_text(&self.p.dir.join(pdf));
        if !has.contains(text) {
            self.missing
                .push(format!("{when}: no {text:?} in the PDF {has:?}"));
        }
    }

    /// The middle of the printed `text`, in the window.
    fn point(&mut self, text: &str) -> gpui_kit::Point<gpui_kit::Pixels> {
        let doc = self.doc();
        self.p.cx.read(|cx| doc.read(cx).spot(text))
    }

    /// The + beside the block of `text` pressed and `what` chosen in its menu.
    fn add_after(&mut self, text: &str, what: &str) {
        let (none, doc) = (gpui_kit::Modifiers::default(), self.doc());
        let at = self.point(text);
        self.p.cx.simulate_mouse_move(at, None, none);
        self.p.settle();
        let plus = self.p.cx.read(|cx| doc.read(cx).plus());
        self.p.cx.simulate_mouse_move(plus, None, none);
        self.p.cx.simulate_click(plus, none);
        self.p.settle();
        self.p.type_text(what);
        self.p.press("enter");
    }

    /// The question that comes is answered with Return.
    fn answered(&mut self) {
        for _ in 0..200 {
            self.p.settle();
            if self.p.dialog() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.p.press("enter");
    }

    fn end(self) {
        assert!(self.missing.is_empty(), "\n{}", self.missing.join("\n"));
    }
}

/// A run that loops is never ended by rtex: once the TeX is put right, Recompile still gets it on
/// the pages, keeps the edits and their undo, and leaves no LaTeX looping.
/// `cargo test recompile_ends_a_looping_run -- --ignored --nocapture`.
#[cfg(unix)]
#[gpui_kit::test]
#[ignore]
fn recompile_ends_a_looping_run(cx: &mut TestAppContext) {
    const DOC: &str = "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n";
    let _reaper = reaper("loop");
    let mut t = Thesis::new("loop", &[("main.tex", DOC)], cx);
    let groups = engine_groups(&t.p.dir);
    const LOOP: &str = "Looping \\def\\x{\\x}\\x";
    // a second page, which only a full run makes: one paragraph is still typeset live
    const RIGHT: &str = "Corrected.\n\\newpage\nOverleaf.";
    t.calm();
    t.edit("Hello.", LOOP);
    // the full run of it: asked for here, as a pause in typing does by itself after a while
    let recompile = crate::ui::keymap::platform_key("cmd-shift-r");
    t.p.press(&recompile);
    t.run(Duration::from_secs(3), |_| false);
    t.edit(LOOP, RIGHT);
    let right = DOC.replace("Hello.", RIGHT);
    assert!(
        !t.run(Duration::from_secs(5), |d| d
            .printed()
            .contains("Overleaf.")),
        "rtex ended the loop itself: this test no longer tests anything"
    );
    let stuck = groups();
    assert!(!stuck.is_empty(), "no rtex found");
    t.p.press(&recompile);
    t.prints("Overleaf.", "after Recompile");
    assert!(t.missing.is_empty(), "{}", t.missing.join("\n"));
    assert_eq!(t.p.source(), right);
    t.calm();
    assert!(groups().is_disjoint(&stuck), "the looping run goes on");
    // the undo steps are still there, back to a document that does not loop
    t.p.undoes_to(&DOC.replace("Hello.", LOOP));
    t.p.undoes_to(DOC);
    t.prints("Hello.", "undone");
    t.calm();
    t.end();
}

/// The first run of all loops, with no pages yet and nothing typed: one press of Recompile, once
/// it has gone on longer than a cold start, starts the engine again.
/// `cargo test recompile_ends_a_looping_first_run -- --ignored --nocapture`.
#[cfg(unix)]
#[gpui_kit::test]
#[ignore]
fn recompile_ends_a_looping_first_run(cx: &mut TestAppContext) {
    const DOC: &str =
        "\\documentclass{article}\n\\begin{document}\nLooping \\def\\x{\\x}\\x\n\\end{document}\n";
    let _reaper = reaper("first-loop");
    let mut t = Thesis::new("first-loop", &[("main.tex", DOC)], cx);
    let groups = engine_groups(&t.p.dir);
    let doc = t.doc();
    assert!(t.p.cx.read(|cx| doc.read(cx).first_run()));
    assert!(
        !t.run(Duration::from_secs(16), |d| !d.printed().is_empty()),
        "rtex ended the loop itself: this test no longer tests anything"
    );
    let stuck = groups();
    assert!(!stuck.is_empty(), "no rtex found");
    t.p.press(&crate::ui::keymap::platform_key("cmd-shift-r"));
    t.run(Duration::from_secs(3), |_| false);
    assert!(groups().is_disjoint(&stuck), "the looping run goes on");
    // and what is then typed gets on the pages
    t.edit("Looping \\def\\x{\\x}\\x", "Corrected.");
    t.p.press(&crate::ui::keymap::platform_key("cmd-shift-r"));
    t.prints("Corrected.", "after the fix");
    assert!(t.missing.is_empty(), "{}", t.missing.join("\n"));
    t.calm();
    t.end();
}

/// Ends the rtex on `main.tex` of the project `name` and its LaTeX runs once dropped, or once this
/// process is gone, however it ended: a looping LaTeX outlives its rtex, and goes on for hours.
#[cfg(unix)]
fn reaper(name: &str) -> std::process::ChildStdin {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let build = crate::engine::build_dir(&super::search::tests::project_dir(name), "main.tex");
    // `read` ends when the pipe closes; more than once, as a restart under way may still start one
    Command::new("sh")
        .args([
            "-c",
            "read _; for i in 1 2 3 4 5 6 7 8 9 10; do pkill -KILL -f \"$BUILD\"; sleep .5; done",
        ])
        // (the folder's name is a hash of the project and this process: no other run has it)
        .env("BUILD", build.file_name().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Ctrl-C ends the test, not this
        .process_group(0)
        .spawn()
        .unwrap()
        .stdin
        .unwrap()
}

/// The process groups of the rtex on `main.tex` in `dir`, its LaTeX runs in them.
#[cfg(unix)]
fn engine_groups(dir: &std::path::Path) -> impl Fn() -> std::collections::BTreeSet<String> + use<> {
    let build = crate::engine::build_dir(dir, "main.tex")
        .to_string_lossy()
        .to_string();
    move || {
        let ps = std::process::Command::new("ps")
            .args(["-axo", "pgid=,stat=,command="])
            .output()
            .unwrap();
        String::from_utf8_lossy(&ps.stdout)
            .lines()
            .filter(|l| l.contains(&build))
            .filter_map(|l| {
                let mut words = l.split_whitespace();
                let group = words.next()?.to_string();
                (!words.next()?.starts_with('Z')).then_some(group)
            })
            .collect()
    }
}

/// The text of a PDF, as the Mac reads it.
fn pdf_text(pdf: &std::path::Path) -> String {
    let read = "ObjC.import('Quartz'); function run(a) { \
        return $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(a[0])).string.js }";
    let out = std::process::Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", read])
        .arg(pdf)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// An afternoon with a paper of two chapters, each step undone: a paragraph and an equation by the
/// +, a row by the right-click menu, a section renamed and a chapter moved in the outline, a chapter
/// moved to a folder. Then a word is changed in a chapter and is in the PDF exported from main.tex.
#[gpui_kit::test]
#[ignore]
fn a_writer_goes_through_a_paper(cx: &mut TestAppContext) {
    const MAIN: &str = "\\documentclass{article}\n\\begin{document}\nOpening words.\n\n\\input{ch/one}\n\n\\input{ch/two}\n\\end{document}\n";
    const ONE: &str = "\\section{Rods}\n\nCopper spreads heat.\n\n\\begin{tabular}{lr}\n  alpha & beta \\\\\n  gamma & delta \\\\\n\\end{tabular}\n\nIt cools.\n";
    const TWO: &str = "\\section{Plates}\n\nThe other chapter ends.\n";
    let files = [
        ("main.tex", MAIN),
        ("ch/one.tex", ONE),
        ("ch/two.tex", TWO),
        ("parts/a.txt", ""),
    ];
    let mut t = Thesis::new("writer", &files, cx);
    t.p.cx.update(|w, _| w.activate_window());
    t.prints("Copper spreads", "main.tex opened");
    t.show("ch/one.tex");
    t.prints("Copper spreads", "chapter opened");
    t.calm();
    fn undone(t: &mut Thesis, source: &str, what: &str) {
        // (typing goes back a word at a time)
        for _ in 0..9 {
            let doc = t.doc();
            doc.update_in(t.p.cx, |d, w, cx| d.undo(w, cx));
            t.p.settle();
            if t.p.source() == source {
                break;
            }
        }
        assert_eq!(t.p.source(), source, "{what}");
        t.calm();
        t.prints("It cools", what);
    }

    t.add_after("Copper spreads", "paragraph");
    t.p.type_text("Words of my own.");
    let added = ONE.replace("heat.\n", "heat.\n\nWords of my own.\n");
    assert_eq!(t.p.source(), added);
    t.prints("Words of my own", "a paragraph added");
    undone(&mut t, ONE, "the paragraph undone");

    t.add_after("Copper spreads", "equation");
    t.p.type_text("a=b");
    t.p.press("escape");
    let source = t.p.source();
    assert!(source.contains("heat.\n\\begin{equation}\n"), "{source}");
    assert!(source.contains("a=b"), "{source}");
    t.prints("(1)", "an equation added");
    undone(&mut t, ONE, "the equation undone");

    let cell = t.point("alpha");
    let none = gpui_kit::Modifiers::default();
    t.p.cx.simulate_mouse_move(cell, None, none);
    t.p.cx.simulate_mouse_down(cell, MouseButton::Right, none);
    t.p.cx.simulate_mouse_up(cell, MouseButton::Right, none);
    t.p.settle();
    let doc = t.doc();
    doc.update_in(t.p.cx, |d, w, cx| d.choose(&["Add", "Row Below"], w, cx));
    t.p.settle();
    t.p.press("escape");
    let rows = t.p.source().matches("\\\\").count();
    assert_eq!(rows, 3, "{}", t.p.source());
    undone(&mut t, ONE, "the row undone");

    t.show("main.tex");
    t.prints("1 Rods", "main.tex again");
    let list = |t: &mut Thesis| {
        t.p.ws
            .update_in(t.p.cx, |s, w, cx| s.headings.list.focus.focus(w, cx));
        t.p.settle();
    };
    list(&mut t);
    t.p.press(
        "home f2 secondary-a B a r s enter"
            .replace(
                "secondary",
                if cfg!(target_os = "macos") {
                    "cmd"
                } else {
                    "ctrl"
                },
            )
            .as_str(),
    );
    let one = t.p.text_of("ch/one.tex").1;
    assert_eq!(one, ONE.replace("{Rods}", "{Bars}"));
    t.show("main.tex");
    t.prints("1 Bars", "a section renamed");
    t.p.undo_in("ch/one.tex");
    assert_eq!(t.p.text_of("ch/one.tex").1, ONE);
    t.prints("1 Rods", "the name undone");

    // (the sections are in files of their own: their commands change places)
    list(&mut t);
    t.p.press("home alt-shift-down");
    t.show("main.tex");
    let source = t.p.source();
    assert!(
        source.find("{ch/two}") < source.find("{ch/one}"),
        "{source}"
    );
    t.prints("1 Plates", "a chapter moved in the outline");
    undone(&mut t, MAIN, "the move undone");
    t.prints("1 Rods", "the move undone");

    t.p.ws.update_in(t.p.cx, |s, w, cx| {
        s.move_into(vec!["ch/two.tex".into()], "parts".into(), w, cx)
    });
    t.answered();
    t.show("main.tex");
    t.run(Duration::from_secs(5), |d| d.source.contains("{parts/two}"));
    assert_eq!(t.p.source(), MAIN.replace("ch/two", "parts/two"));
    t.calm();
    t.prints("other chapter ends", "a chapter moved to a folder");
    t.p.ws.update_in(t.p.cx, |s, w, cx| s.undo_files(w, cx));
    t.run(Duration::from_secs(5), |d| d.source.contains("{ch/two}"));
    assert_eq!(t.p.source(), MAIN);
    assert_eq!(t.on_disk("ch/two.tex"), TWO);
    t.calm();
    t.prints("other chapter ends", "the folder undone");

    t.show("ch/two.tex");
    t.edit("ends", "hums");
    t.show("main.tex");
    t.prints("chapter hums", "a word changed");
    assert_eq!(t.exported(), 1);
    #[cfg(target_os = "macos")]
    t.in_pdf("out.pdf", "The other chapter hums.", "exported");
    t.end();
}

/// In a chapter, by the menu bar's commands: a block goes before or after the caret's paragraph and a
/// citation or a footnote after the word, with no LaTeX error, and one undo takes each back.
#[gpui_kit::test]
#[ignore]
fn what_is_added_in_a_chapter_splits_nothing(cx: &mut TestAppContext) {
    use super::{InsertPageBreak, InsertTable};
    const ONE: &str = "Copper spreads heat.\n\nIt cools.\n";
    let files = [FILES[0], ("ch/one.tex", ONE), FILES[2]];
    let mut t = Thesis::new("adds", &files, cx);
    t.p.cx.update(|w, _| w.activate_window());
    t.show("ch/one.tex");
    t.prints("Copper spreads", "chapter opened");
    t.calm();
    for before in ["", "Copper spre", "Copper spreads heat."] {
        for table in [false, true] {
            let doc = t.doc();
            doc.update_in(t.p.cx, |d, w, cx| d.visit_offset(before.len(), w, cx));
            match table {
                true => t.p.cx.dispatch_action(InsertTable),
                false => t.p.cx.dispatch_action(InsertPageBreak),
            }
            t.p.settle();
            let source = t.p.source();
            let tex = match table {
                true => crate::document::insert::table(
                    3,
                    3,
                    "tab:1",
                    crate::document::classes::named("article"),
                )
                .replace('\u{E001}', ""),
                false => "\\newpage".into(),
            };
            let want = match before {
                "" => format!("{tex}\n\n{ONE}"),
                _ => ONE.replace("heat.", &format!("heat.\n\n{tex}")),
            };
            assert_eq!(source, want, "at {before:?}");
            t.calm();
            let status = t.p.cx.read(|cx| doc.read(cx).status.clone());
            assert!(!status.contains("LaTeX"), "at {before:?}: {status}");
            t.p.undoes_to(ONE);
            t.calm();
        }
        // a footnote is written in the box, a citation is there at once
        let end = if before.ends_with("spre") {
            "Copper spreads"
        } else {
            before
        };
        for tex in ["\\cite{k}", "\\footnote{n}"] {
            let doc = t.doc();
            doc.update_in(t.p.cx, |d, w, cx| {
                d.visit_offset(before.len(), w, cx);
                match tex {
                    "\\cite{k}" => d.insert_citation("k", "cite", cx),
                    _ => d.insert_footnote(w, cx),
                }
            });
            t.p.settle();
            if tex.contains("foot") {
                t.p.type_text("n");
                t.p.press("escape");
            }
            assert_eq!(t.p.source(), ONE.replacen(end, &format!("{end}{tex}"), 1));
            t.calm();
            let status = t.p.cx.read(|cx| doc.read(cx).status.clone());
            assert!(!status.contains("LaTeX"), "{tex} at {before:?}: {status}");
            t.p.undoes_to(ONE);
            t.calm();
        }
    }
    t.end();
}

/// From a chapter, the abstract and the keywords are typed on the main file's page, the tab opened for
/// them; a table in the chapter has its lines there and in the main file.
#[gpui_kit::test]
#[ignore]
fn the_abstract_is_added_from_a_chapter(cx: &mut TestAppContext) {
    const MAIN: &str = "\\documentclass[conference]{IEEEtran}\n\\title{Heat in Rods}\n\\author{Ada}\n\\begin{document}\n\\maketitle\n\\input{ch/one}\n\\end{document}\n";
    const ONE: &str = "\\section{Heat}\n\nIt spreads.\n";
    let files = [("main.tex", MAIN), ("ch/one.tex", ONE)];
    let mut t = Thesis::new("ch-front", &files, cx);
    t.p.cx.update(|w, _| w.activate_window());
    t.show("ch/one.tex");
    // (the main file has no tab: one is opened for it)
    t.p.ws.update_in(t.p.cx, |s, w, cx| s.close(0, w, cx));
    t.prints("Heat in Rods", "opened");
    let mut want = MAIN.to_string();
    for (menu, typed, tex) in [
        (
            "InsertAbstract",
            "Warmed",
            "\\maketitle\n\n\\begin{abstract}\n@\n\\end{abstract}\n\n",
        ),
        (
            "InsertKeywords",
            "heat",
            "\\end{abstract}\n\n\\begin{IEEEkeywords}\n@\n\\end{IEEEkeywords}\n\n",
        ),
    ] {
        t.show("ch/one.tex");
        match menu {
            "InsertAbstract" => t.p.cx.dispatch_action(super::InsertAbstract),
            _ => t.p.cx.dispatch_action(super::InsertKeywords),
        }
        assert!(t.run(Duration::from_secs(20), |d| d.in_blank()), "{menu}");
        t.p.type_text(typed);
        let before = want.clone();
        let place = tex.split('@').next().unwrap().split("\n\n").next().unwrap();
        want = want
            .replacen(&format!("{place}\n"), &tex.replace('@', typed), 1)
            .replace("\n\n\n", "\n\n");
        assert_eq!(t.p.text_of("main.tex").1, want);
        t.prints(typed, "typed");
        t.calm();
        t.p.undoes_to(&before);
        let doc = t.doc();
        doc.update_in(t.p.cx, |d, w, cx| d.redo(w, cx));
        t.p.settle();
        assert_eq!(t.p.source(), want);
        t.calm();
        t.prints(typed, "again");
    }
    let doc = t.show("ch/one.tex");
    t.p.caret("It spreads");
    doc.update(t.p.cx, |d, cx| d.insert_table(2, 2, cx));
    t.p.settle();
    assert!(
        t.p.source()
            .contains("\\begin{table}[!t]\n  \\centering\n  \\caption{Table}")
    );
    t.prints("Column 2", "a table");
    let errors = doc.read_with(t.p.cx, |d, _| {
        d.problems.iter().filter(|p| p.severity == "error").count()
    });
    assert_eq!(errors, 0);
    assert_eq!(t.p.text_of("main.tex").1, want);
    t.end();
}

/// The words of the whole document with its main file open, as its tabs have them, and a chapter's
/// own with that open.
#[gpui_kit::test]
#[ignore]
fn the_words_are_those_of_the_whole_document(cx: &mut TestAppContext) {
    let mut t = Thesis::new("word-count", &FILES, cx);
    let counted = |t: &mut Thesis, words: (usize, &str), what: &str| {
        t.run(Duration::from_secs(20), |d| d.words == words);
        let doc = t.doc();
        assert_eq!(t.p.cx.read(|cx| doc.read(cx).words), words, "{what}");
    };
    // 2 in main.tex, 4 and 3 in one.tex (\model{} is in no file's text), 4 in two.tex
    counted(&mut t, (13, " in all"), "main.tex");
    t.show("ch/one.tex");
    counted(&mut t, (7, " in this chapter"), "a chapter");
    t.edit("second", "second and third");
    counted(&mut t, (9, " in this chapter"), "a chapter typed in");
    t.show("main.tex");
    counted(
        &mut t,
        (15, " in all"),
        "main.tex, with what is typed in the tab",
    );
    t.end();
}

/// What a chapter needs of the main file, put there by the side panel, comes to the pages of both
/// without a full run asked for: a package its table takes, and the title.
#[gpui_kit::test]
#[ignore]
fn the_main_files_setup_is_changed_from_a_chapter(cx: &mut TestAppContext) {
    const MAIN: &str = "\\documentclass{article}\n\\title{Heat in Rods}\n\\begin{document}\n\\maketitle\n\\input{ch/one}\n\\end{document}\n";
    const ONE: &str = "\\section{Heat}\n\nIt spreads.\n\n\\begin{tabular}{l}\n  alpha \\\\\n  beta \\\\\n\\end{tabular}\n";
    let files = [("main.tex", MAIN), ("ch/one.tex", ONE)];
    let mut t = Thesis::new("ch-setup", &files, cx);
    t.p.cx.update(|w, _| w.activate_window());
    t.prints("Heat in Rods", "opened");
    t.show("ch/one.tex");
    t.prints("Heat in Rods", "chapter opened");
    t.p.caret("alpha");
    t.p.field("lines", "space|up|up|enter");
    assert!(t.p.source().contains("\\toprule"), "{}", t.p.source());
    let loaded = MAIN.replace(
        "\\begin{document}",
        "\\usepackage{booktabs}\n\\begin{document}",
    );
    assert_eq!(t.p.text_of("main.tex").1, loaded);
    for file in ["ch/one.tex", "main.tex"] {
        let doc = t.show(file);
        t.calm();
        t.prints("alpha", "the table with its lines");
        let (page, problems) =
            t.p.cx
                .read(|cx| (doc.read(cx).printed(), doc.read(cx).problems.clone()));
        assert!(
            !page.contains("rule") && problems.iter().all(|p| p.severity != "error"),
            "{file}: {page:?} {problems:?}"
        );
    }
    t.show("ch/one.tex");
    t.p.ws
        .update_in(t.p.cx, |s, w, cx| s.set_page("title", "Cold Bars", w, cx));
    assert_eq!(
        t.p.text_of("main.tex").1,
        loaded.replace("Heat in Rods", "Cold Bars")
    );
    t.prints("Cold Bars", "a new title in the chapter's tab");
    t.show("main.tex");
    t.prints("Cold Bars", "a new title in the main file's tab");
    t.p.undoes_to(&loaded);
    t.prints("Heat in Rods", "undone in the main file's tab");
    t.show("ch/one.tex");
    t.prints("Heat in Rods", "undone in the chapter's tab");
    t.end();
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
    t.answered();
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

#[gpui_kit::test]
#[ignore]
fn an_exported_pdf_has_the_latest_text(cx: &mut TestAppContext) {
    let mut t = Thesis::new("ch-pdf", &FILES, cx);
    t.prints("study begins", "opened");
    t.exports("study begins", "as opened");
    let one = t.show("ch/one.tex");
    t.prints("study begins", "chapter opened");
    t.edit("begins", "starts");
    one.update(t.p.cx, |d, cx| d.save(cx));
    t.show("main.tex");
    t.exports("study starts", "saved in the chapter");
    t.p.ws.update_in(t.p.cx, |s, w, cx| s.recompile(w, cx));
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
    t.prints("study begins", "opened");
    for (runs, was, word) in [(0, "begins", "starts"), (1, "starts", "resumes")] {
        t.show("ch/one.tex");
        t.prints("study", "chapter opened");
        t.calm();
        t.p.ws.update_in(t.p.cx, |s, w, cx| {
            s.tabs[0].update(cx, |d, cx| d.park(false, w, cx));
            assert!(!s.tabs[0].read(cx).engine_live());
        });
        t.edit(was, word);
        t.write("ch/two.tex", &format!("The other chapter {word} too.\n"));
        let going =
            t.p.ws
                .update_in(t.p.cx, |s, w, cx| s.prepare_quit(runs, true, w, cx));
        assert!(going);
        let until = Instant::now() + Duration::from_secs(40);
        while t.p.cx.read(|cx| t.p.ws.read(cx).quit_compiling(cx)) {
            assert!(Instant::now() < until, "quitting goes on and on");
            t.run(Duration::from_millis(30), |_| false);
        }
        t.in_pdf("main.pdf", &format!("study {word}"), "typed, then quit");
        t.in_pdf("main.pdf", &format!("chapter {word}"), "on disk, then quit");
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
    // the run that each edit gets once typing has paused
    t.p.cx.executor().advance_clock(Duration::from_secs(90));
    t.calm();
    let count = |t: &mut Thesis| t.p.cx.read(|cx| (runs(main.read(cx)), runs(one.read(cx))));
    let before = count(&mut t);
    for letter in "quite new and rather long ".chars() {
        t.p.type_text(&letter.to_string());
        t.run(Duration::from_millis(60), |_| false);
    }
    t.calm();
    let typed = count(&mut t);
    assert_eq!(typed.0, before.0, "a tab not shown makes no run");
    assert!(typed.1 <= before.1 + 1, "{before:?} {typed:?}");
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

/// A click on text of another file names it, and Return or the button goes to the word there, as far
/// down the view: from the main file to a chapter, to another, back, and to the .bib file; also with
/// text not saved. Escape, a click elsewhere, scrolling away and the keys going elsewhere close it.
#[gpui_kit::test]
#[ignore]
fn a_click_on_another_files_text_leads_there(cx: &mut TestAppContext) {
    const MAIN: &str = "\\documentclass{article}\n\\begin{document}\nOpening words of the paper.\n\n\\input{ch/one}\n\n\\input{ch/two}\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    const ONE: &str = "\\section{Rods}\n\nCopper spreads heat faster than steel does.\n\n\\newpage\nIt cools in the end~\\cite{fourier}.\n";
    const TWO: &str = "\\section{Plates}\n\nThe other chapter is about thin plates.\n";
    const BIB: &str = "@book{fourier,\n  author = {Fourier, Joseph},\n  title = {The Analytical Theory of Heat},\n  publisher = {Dover},\n  year = 1822,\n}\n";
    let files = [
        ("main.tex", MAIN),
        ("ch/one.tex", ONE),
        ("ch/two.tex", TWO),
        ("refs.bib", BIB),
    ];
    let mut t = Thesis::new("elsewhere", &files, cx);
    t.p.cx.update(|w, _| w.activate_window());
    t.prints("Analytical Theory", "main.tex opened");
    t.calm();
    let none = gpui_kit::Modifiers::default();
    fn click(t: &mut Thesis, text: &str) -> gpui_kit::Point<gpui_kit::Pixels> {
        let doc = t.doc();
        doc.update(t.p.cx, |d, cx| d.bring(text, cx));
        t.p.settle();
        let at = t.p.cx.read(|cx| doc.read(cx).printed_at(text));
        t.p.cx.simulate_click(at, gpui_kit::Modifiers::default());
        t.p.settle();
        at
    }
    let noted = |t: &mut Thesis| {
        let doc = t.doc();
        t.p.cx.read(|cx| doc.read(cx).noted().map(|n| n.0))
    };
    let at = |t: &mut Thesis, file: &str, before: &str| {
        let doc = t.doc();
        let (path, source, caret) = t.p.cx.read(|cx| {
            let d = doc.read(cx);
            (d.path.clone(), d.source.clone(), d.location(cx).1)
        });
        assert_eq!(path, file);
        let caret = caret.expect("a caret");
        assert!(source[..caret].ends_with(before), "{:?}", &source[..caret]);
    };

    // unsaved in both, and nothing typed goes in while the note is there
    t.show("ch/two.tex");
    t.edit("thin", "very thin");
    t.show("main.tex");
    t.edit("Opening", "The opening");
    t.prints("very thin plates", "typed in a chapter");
    t.calm();
    let main = t.p.source();
    let clicked = click(&mut t, "plates");
    assert_eq!(noted(&mut t).as_deref(), Some("two.tex"));
    t.p.type_text("xyz");
    assert_eq!(t.p.source(), main);
    assert_eq!(noted(&mut t).as_deref(), Some("two.tex"));
    t.p.press("enter");
    t.calm();
    at(&mut t, "ch/two.tex", "very thin pla");
    let doc = t.doc();
    let drawn = t.p.cx.read(|cx| doc.read(cx).caret_drawn()).unwrap();
    let off = f32::from(drawn.center().y - clicked.y).abs();
    assert!(off < 6.0, "the line moved by {off}");
    t.p.type_text("x");
    assert!(t.p.source().contains("very thin plaxtes"));
    t.p.press("backspace");
    t.calm();

    // to the main file, and between chapters, by the button
    click(&mut t, "opening");
    assert_eq!(noted(&mut t).as_deref(), Some("main.tex"));
    t.p.click("edit-there");
    t.calm();
    at(&mut t, "main.tex", "The ope");
    t.show("ch/two.tex");
    click(&mut t, "Copper");
    assert_eq!(noted(&mut t).as_deref(), Some("one.tex"));
    t.p.press("enter");
    t.calm();
    at(&mut t, "ch/one.tex", "Cop");

    // what closes it
    for how in ["escape", "its own text", "scrolled", "another tab"] {
        click(&mut t, "plates");
        assert_eq!(noted(&mut t).as_deref(), Some("two.tex"), "{how}");
        match how {
            "escape" => t.p.press("escape"),
            "its own text" => {
                // (over the note)
                click(&mut t, "cools");
            }
            "scrolled" => {
                let doc = t.doc();
                doc.update(t.p.cx, |d, cx| d.scroll_by(500.0, cx));
                t.p.settle();
                assert_eq!(noted(&mut t), None, "{how}");
                doc.update(t.p.cx, |d, cx| d.scroll_by(-500.0, cx));
                t.p.settle();
            }
            _ => {
                t.show("ch/two.tex");
                t.show("ch/one.tex");
            }
        }
        assert_eq!(noted(&mut t), None, "{how}");
    }

    // the right-click menu has it first, and nothing that changes the text
    let doc = t.doc();
    doc.update(t.p.cx, |d, cx| d.bring("opening", cx));
    t.p.settle();
    let place = t.p.cx.read(|cx| doc.read(cx).printed_at("opening"));
    t.p.cx.simulate_mouse_down(place, MouseButton::Right, none);
    t.p.cx.simulate_mouse_up(place, MouseButton::Right, none);
    t.p.settle();
    let names = t.p.cx.read(|cx| doc.read(cx).menu_names());
    assert_eq!(names, "Edit in main.tex | Copy");
    doc.update_in(t.p.cx, |d, w, cx| d.choose(&["Copy"], w, cx));
    let copied = t.p.cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
    assert_eq!(copied.text().unwrap(), "The opening words of the paper.");
    doc.update_in(t.p.cx, |d, w, cx| d.choose(&["Edit in main.tex"], w, cx));
    t.p.settle();
    t.calm();
    at(&mut t, "main.tex", "The ope");

    // a source, from the file that prints the list
    click(&mut t, "Analytical");
    assert_eq!(noted(&mut t).as_deref(), Some("refs.bib"));
    t.p.press("enter");
    at(&mut t, "refs.bib", "The Analy");
    t.end();
}
