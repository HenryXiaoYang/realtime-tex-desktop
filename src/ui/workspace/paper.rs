// What the tools of a paper write, and how the keys go through them: opened, typed into and undone
// in a window of their own, without rtex.
use super::Workspace;
use super::search::tests::{project, untouched};
use crate::ui::dialog::WindowExt;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{Context, Entity, TestAppContext, VisualTestContext, Window};
use std::path::PathBuf;

pub(super) struct Paper<'a> {
    pub(super) ws: Entity<Workspace>,
    pub(super) cx: &'a mut VisualTestContext,
    pub(super) dir: PathBuf,
}

type Open = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

impl<'a> Paper<'a> {
    /// `files`, the first of them open with the caret before `caret`.
    pub(super) fn new(
        name: &str,
        files: &[(&str, &str)],
        caret: &str,
        cx: &'a mut TestAppContext,
    ) -> Self {
        let bytes: Vec<_> = files.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        let dir = project(&format!("paper-{name}"), &bytes);
        let (ws, cx) = untouched(&dir, Some(files[0].0), cx);
        let mut paper = Self { ws, cx, dir };
        paper.caret(caret);
        paper
    }

    pub(super) fn caret(&mut self, before: &str) {
        self.ws.update_in(self.cx, |s, w, c| {
            let doc = s.doc().unwrap().clone();
            doc.update(c, |d, c| {
                let at = d.source.find(before).unwrap();
                d.visit_offset(at, w, c)
            });
        });
        self.settle();
    }

    pub(super) fn settle(&mut self) {
        for _ in 0..3 {
            self.cx.run_until_parked();
            self.cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        self.cx.run_until_parked();
    }

    pub(super) fn open(&mut self, open: Open) {
        self.ws.update_in(self.cx, open);
        self.settle();
    }

    pub(super) fn press(&mut self, keys: &str) {
        for key in keys.split(' ') {
            self.cx.update(|window, cx| window.press(key, cx));
            self.settle();
        }
    }

    pub(super) fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.settle();
    }

    /// Text to type and keys to press, with a `|` between them.
    pub(super) fn keys(&mut self, steps: &str) {
        const KEYS: [&str; 9] = [
            "down",
            "space",
            "tab",
            "right",
            "enter",
            "escape",
            "left",
            "up",
            "backspace",
        ];
        for step in steps.split('|').filter(|s| !s.is_empty()) {
            match KEYS.contains(&step) || step.starts_with("secondary-") {
                true => self.press(&crate::ui::keymap::platform_key(
                    &step.replace("secondary", "cmd"),
                )),
                false => self.type_text(step),
            }
        }
    }

    pub(super) fn click(&mut self, id: &'static str) {
        let at = self
            .cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("no {id}"));
        self.cx.simulate_click(at.center(), Default::default());
        self.settle();
    }

    pub(super) fn dialog(&mut self) -> bool {
        self.cx.update(|window, cx| window.has_active_dialog(cx))
    }

    pub(super) fn source(&mut self) -> String {
        self.cx
            .read(|cx| self.ws.read(cx).doc().unwrap().read(cx).source.clone())
    }

    /// One undo goes back to `before`.
    pub(super) fn undoes_to(&mut self, before: &str) {
        self.ws.update_in(self.cx, |s, w, c| {
            let doc = s.doc().unwrap().clone();
            doc.update(c, |d, c| d.undo(w, c))
        });
        self.settle();
        assert_eq!(self.source(), before, "one undo step");
    }
}

impl Drop for Paper<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const BIB: &str = r#"@book{fourier,author={Fourier, Joseph},title={Heat},year=1822}
@article{crank,author={Crank, John and Nicolson, Phyllis},title={A method},year={1947}}
@article{muller,author={M{\"u}ller, Jana and Li, Wei and Ito, K.},title={Tapered rods},date={2019-05}}
"#;

fn article(preamble: &str) -> String {
    format!(
        "\\documentclass[twocolumn]{{article}}\n{preamble}\\begin{{document}}\nHeat spreads.\n\\end{{document}}\n"
    )
}

#[gpui_kit::test]
fn a_citation_by_the_keyboard(cx: &mut TestAppContext) {
    // the package, the keys, what they write
    let cases = [
        ("", "mull|enter", "\\cite{muller}"),
        ("", "1947 nicol|enter", "\\cite{crank}"),
        ("", "heat|down|space|MULL|enter", "\\cite{fourier,muller}"),
        ("", "|down|space|down|space|enter", "\\cite{crank,muller}"),
        // a tick taken off again
        ("", "|down|space|space|enter", "\\cite{crank}"),
        ("natbib", "fourier|enter", "\\citep{fourier}"),
        ("natbib", "fourier|tab|right|enter", "\\citet{fourier}"),
        ("biblatex", "tapered|enter", "\\parencite{muller}"),
        ("biblatex", "tapered|tab|right|enter", "\\textcite{muller}"),
        ("", "nothing|enter|escape", ""),
    ];
    for (package, keys, tex) in cases {
        let preamble = match package {
            "" => String::new(),
            p => format!("\\usepackage{{{p}}}\n"),
        };
        let end = "\\end{document}";
        let src = article(&preamble).replace(end, &format!("\\bibliography{{refs}}\n{end}"));
        let files = [("main.tex", &*src), ("refs.bib", BIB)];
        let mut p = Paper::new("cite-keys", &files, "Heat", cx);
        p.open(Workspace::open_citation_picker);
        p.keys(keys);
        assert!(!p.dialog(), "{package} {keys}");
        assert_eq!(
            p.source(),
            src.replace("Heat", &format!("{tex}Heat")),
            "{keys}"
        );
        if !tex.is_empty() {
            // another beside it goes into it
            p.open(Workspace::open_citation_picker);
            p.type_text("crank");
            if keys.contains("right") {
                p.press("tab right");
            }
            p.press("enter");
            let both = tex.replace('}', ",crank}");
            assert_eq!(p.source(), src.replace("Heat", &format!("{both}Heat")));
            p.undoes_to(&src.replace("Heat", &format!("{tex}Heat")));
            p.undoes_to(&src);
        }
    }
}

/// Opened with the caret inside a word, both dialogs write at the word's end, a new label too.
#[gpui_kit::test]
fn a_reference_goes_after_the_word_the_caret_is_in(cx: &mut TestAppContext) {
    let end = "\\end{document}";
    let parts = "\\section{Rods}\\label{rods}\nA.\n\n\\section{Plates}\nB.\n\\bibliography{refs}\n";
    let src = article("").replace(end, &format!("{parts}{end}"));
    let files = [("main.tex", &*src), ("refs.bib", BIB)];
    for (open, keys, tex) in [
        (
            Workspace::open_citation_picker as Open,
            "fourier|enter",
            "\\cite{fourier}",
        ),
        (
            Workspace::open_reference_picker,
            "rods|enter",
            "Section~\\ref{rods}",
        ),
        (
            Workspace::open_reference_picker,
            "plates|enter",
            "Section~\\ref{sec:plates}",
        ),
    ] {
        let mut p = Paper::new("whole-words", &files, "reads.", cx);
        p.open(open);
        p.keys(keys);
        let want = src.replace("spreads", &format!("spreads{tex}"));
        let label = "\\section{Plates}";
        let want = match tex.contains("plates") {
            true => want.replace(label, &format!("{label}\\label{{sec:plates}}")),
            false => want,
        };
        assert_eq!(p.source(), want, "{keys}");
        p.undoes_to(&src);
    }
}

/// The first citation, of two sources too, links the .bib file once, as the document is set up, and
/// one undo takes both back.
#[gpui_kit::test]
fn a_first_citation_links_its_sources(cx: &mut TestAppContext) {
    let bibtex =
        |style: &str| format!("\n\\bibliographystyle{{{style}}}\n\\bibliography{{refs}}\n");
    let (natbib, biblatex) = ("\\usepackage{natbib}\n", "\\usepackage{biblatex}\n");
    let resource = format!("{biblatex}\\addbibresource{{refs.bib}}\n");
    let print = "\n\\printbibliography\n".to_string();
    for (preamble, after, command, end) in [
        ("", "", "cite", bibtex("plain")),
        (natbib, natbib, "citep", bibtex("plainnat")),
        (biblatex, &*resource, "parencite", print),
    ] {
        let src = article(preamble);
        let files = [("main.tex", &*src), ("refs.bib", BIB)];
        let mut p = Paper::new("cite-first", &files, "Heat", cx);
        p.open(Workspace::open_citation_picker);
        p.keys("heat|down|space|MULL|enter");
        let cited = format!("\\{command}{{fourier,muller}}Heat");
        let linked = article(after)
            .replace("Heat", &cited)
            .replace("\\end{document}", &format!("{end}\\end{{document}}"));
        assert_eq!(p.source(), linked);
        p.open(Workspace::open_citation_picker);
        p.keys("nicol|enter");
        assert_eq!(p.source(), linked.replace("muller}", "muller,crank}"));
        p.undoes_to(&linked);
        p.undoes_to(&src);
    }
}

/// From a chapter the main file is given the sources, a step of its own to undo there.
#[gpui_kit::test]
fn a_first_citation_in_a_chapter(cx: &mut TestAppContext) {
    let main = article("").replace("Heat", "\\input{ch/one}");
    let files = [
        ("ch/one.tex", CHAPTER),
        ("main.tex", &main),
        ("refs.bib", BIB),
    ];
    let mut p = Paper::new("cite-chapter", &files, "It spreads", cx);
    p.open(Workspace::open_citation_picker);
    p.keys("heat|down|space|MULL|enter");
    let cited = CHAPTER.replace("It spreads", "\\cite{fourier,muller}It spreads");
    assert_eq!((p.source(), p.dialog()), (cited, false));
    let end = "\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}";
    let linked = main.replace("\\end{document}", end);
    assert_eq!(p.text_of("main.tex"), (true, linked));
    p.undoes_to(CHAPTER);
    p.undo_in("main.tex");
    assert_eq!(p.text_of("main.tex").1, main);
}

#[gpui_kit::test]
fn a_reference_to_anything_labels_it_too(cx: &mut TestAppContext) {
    let src = "\\documentclass[twocolumn]{article}\n\\begin{document}\n\\section{Heat Flow}\nHeat spreads.\n\n\\begin{equation}\n  q = -k T\n\\end{equation}\n\n\\begin{figure*}\n  \\caption{A rod}\n\\end{figure*}\n\\begin{table}\n  \\caption{Metals}\\label{t}\n\\end{table}\n\\end{document}\n";
    let label = |after: &str, label: &str| (after.to_string(), format!("{after}{label}"));
    let cases = [
        ("metals|enter", "Table~\\ref{t}", label("", "")),
        (
            "heat fl|enter",
            "Section~\\ref{sec:heat-flow}",
            label("{Heat Flow}", "\\label{sec:heat-flow}"),
        ),
        (
            "fig 1|down|space",
            "Figure~\\ref{fig:a-rod}",
            label("{A rod}", "\n  \\label{fig:a-rod}"),
        ),
        (
            "equation|enter",
            "(\\ref{eq:heat-flow})",
            label("\\begin{equation}", "\n  \\label{eq:heat-flow}"),
        ),
        ("|escape", "", label("", "")),
    ];
    for (keys, tex, (from, to)) in cases {
        let mut p = Paper::new("refer", &[("main.tex", src)], "Heat spreads", cx);
        p.open(Workspace::open_reference_picker);
        p.keys(keys);
        assert!(!p.dialog(), "{keys}");
        let want = src.replacen("Heat spreads", &format!("{tex}Heat spreads"), 1);
        assert_eq!(p.source(), want.replacen(&from, &to, 1), "{keys}");
        if !tex.is_empty() {
            p.undoes_to(src);
        }
    }
}

/// A chapter's figure, which has no label: the label goes into the chapter, in a tab of its own,
/// and the reference where the caret is.
#[gpui_kit::test]
fn a_reference_into_another_file(cx: &mut TestAppContext) {
    let main = "\\documentclass{article}\n\\begin{document}\nSee here.\n\\input{ch/one}\n\\end{document}\n";
    let one = "\\begin{figure}\n  \\caption{Rod}\n\\end{figure}\n";
    let files = [("main.tex", main), ("ch/one.tex", one)];
    let mut p = Paper::new("refer-file", &files, "here", cx);
    p.open(Workspace::open_reference_picker);
    p.keys("rod|enter");
    assert_eq!(
        p.source(),
        main.replace("here", "Figure~\\ref{fig:rod}here")
    );
    let chapter =
        p.cx.read(|cx| p.ws.read(cx).tabs[1].read(cx).source.clone());
    assert_eq!(chapter, one.replace("{Rod}", "{Rod}\n  \\label{fig:rod}"));
    p.undoes_to(main);
}

#[gpui_kit::test]
fn a_graph_by_the_keyboard(cx: &mut TestAppContext) {
    let src = article("");
    let mut p = Paper::new("graph", &[("main.tex", &src)], "Heat", cx);
    let graph: Open = |s, w, c| s.designer(true, w, c);

    // a table: Enter goes to the cell below, two copied columns go in where the caret is
    p.open(graph);
    p.click("point-0-1");
    p.keys("secondary-a|7.5|enter|secondary-a|-|enter");
    p.click("drawing-save");
    assert!(p.dialog(), "a cell that holds no number");
    p.click("point-1-1");
    p.keys("secondary-a|-1.5|tab|secondary-a|2.5");
    p.click("point-5-0");
    p.cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
        "x\ty\n5\t6\n6\t1,25\n".into(),
    ));
    p.keys("secondary-v");
    p.click("drawing-save");
    assert!(!p.dialog());
    let points = "{\n  (0,7.5)\n  (1,-1.5)\n  (2.5,2)\n  (3,5)\n  (4,4)\n  (5,6)\n  (6,1.25)\n};";
    let made = p.source();
    assert!(made.contains(points), "{made}");

    // open again it is the same drawing, now of a function
    p.caret("\\addplot");
    p.open(graph);
    // (from the first cell back past Remove, Grid and the kind of line)
    p.press("shift-tab shift-tab shift-tab shift-tab right");
    p.keys("exp(-x)sin(x|enter");
    assert!(p.dialog(), "a formula that is not whole");
    p.keys(")|enter");
    assert!(!p.dialog());
    let source = p.source();
    assert!(
        source.contains(
            "xmin=-6,xmax=6,ymin=-30,ymax=200,trig format plots=rad]\n\\addplot[blue,thick,domain=-6:6,samples=101] {exp(-x)*sin(x)};\n"
        ),
        "{source}"
    );
    assert_eq!(source.matches("RTD drawing").count(), 1);
    p.undoes_to(&made);

    // and a function opens as one
    let mut p = {
        drop(p);
        Paper::new("graph", &[("main.tex", &source)], "\\addplot", cx)
    };
    p.open(graph);
    p.click("drawing-save");
    assert_eq!(p.source(), source);
}

impl Paper<'_> {
    /// Runs rtex until page 1 has `text`; what was drawn over it on the way.
    fn page_has(&mut self, text: &str) -> Vec<bool> {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let mut covered = vec![];
        loop {
            self.settle();
            let page = self.cx.read(|cx| {
                let doc = self.ws.read(cx).doc().unwrap().read(cx);
                doc.text_of_page(1).to_string()
            });
            if page.contains(text) {
                return covered;
            }
            if page.contains("??") {
                covered.push(self.cx.debug_bounds("awaited").is_some());
            }
            assert!(std::time::Instant::now() < until, "no {text:?} in {page:?}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

/// A new label's number, and a source not cited before, come to the page by themselves, in the
/// file and in another one: `cargo test numbers_come -- --ignored`.
#[gpui_kit::test]
#[ignore]
fn numbers_come_to_the_page(cx: &mut TestAppContext) {
    crate::engine::configure("", "/Library/TeX/texbin");
    let figure = "\\begin{figure}[h]\n  A drawing.\n  \\caption{Rod}\n\\end{figure}\n";
    let text = |preamble: &str, end: &str| {
        format!(
            "\\documentclass[twocolumn]{{article}}\n{preamble}\\begin{{document}}\nSee it here.\n\n{end}\\end{{document}}\n"
        )
    };
    let here = text("", figure);
    let there = text("", "\\input{ch/one}\n");
    // (a folder each: the windows before still have their rtex)
    for (name, main, chapter) in [("numbers", &here, ""), ("numbers-in", &there, figure)] {
        let files = [("main.tex", main.as_str()), ("ch/one.tex", chapter)];
        let mut p = Paper::new(name, &files, "See", cx);
        p.page_has("See it here");
        p.caret("here");
        p.open(Workspace::open_reference_picker);
        p.keys("rod|enter");
        let covered = p.page_has("See it Figure 1here");
        // (the page's text is a frame ahead of what is drawn; rtex may bring the number at once)
        assert!(covered.iter().skip(1).all(|c| *c), "{covered:?}");
        p.settle();
        assert!(p.cx.debug_bounds("awaited").is_none());
        let source = p.source();
        assert!(source.contains("it Figure~\\ref{fig:rod}here"), "{source}");
        assert_eq!(chapter.is_empty(), source.contains("\\label{fig:rod}"));
    }
    let bib = "\\bibliographystyle{plainnat}\n\\bibliography{refs}\n";
    let cited = text("\\usepackage{natbib}\n", bib);
    let mut p = Paper::new(
        "numbers-cited",
        &[("main.tex", &cited), ("refs.bib", BIB)],
        "See",
        cx,
    );
    p.page_has("See it here");
    p.caret("here");
    p.open(Workspace::open_citation_picker);
    p.keys("crank|enter");
    p.page_has("Crank and Nicolson");
    p.open(Workspace::open_citation_picker);
    p.keys("fourier|enter");
    p.page_has("Fourier");
}

/// What is typed on right after a number that is still awaited goes on after it, over the end of the
/// line too: `cargo test typing_goes_on_after -- --ignored`.
#[gpui_kit::test]
#[ignore]
fn typing_goes_on_after_an_awaited_number(cx: &mut TestAppContext) {
    crate::engine::configure("", "/Library/TeX/texbin");
    let text = "\\documentclass[twocolumn]{article}\n\\begin{document}\nSee it here.\n\nThe next one.\n\n\\begin{figure}[h]\n  A drawing.\n  \\caption{Rod}\n\\end{figure}\n\\end{document}\n";
    let mut p = Paper::new("awaited", &[("main.tex", text)], "See", cx);
    p.page_has("See it here");
    p.caret(" here");
    p.type_text(" ");
    p.open(Workspace::open_reference_picker);
    p.keys("rod|enter");
    let words = " and what it shows, which is a good deal more than fits on a line";
    let mut awaited = 0;
    for letter in words.chars() {
        p.type_text(&letter.to_string());
        p.settle();
        let doc = p.cx.read(|cx| p.ws.read(cx).doc().unwrap().clone());
        let caret = p.cx.read(|cx| doc.read(cx).caret_drawn());
        if let Some((number, caret)) = p.cx.debug_bounds("awaited").zip(caret) {
            awaited += 1;
            // (after a space the caret is at the tie until a letter follows)
            if letter == ' ' {
                continue;
            }
            let before = caret.origin.y < number.bottom() && caret.origin.x < number.origin.x;
            assert!(!before, "{caret:?} is before the number {number:?}");
        }
    }
    assert!(awaited > 0, "the number was awaited");
    let source = p.source();
    let want = format!("See it Figure~\\ref{{fig:rod}}{words} here.");
    assert!(source.contains(&want), "{source}");
    p.page_has("See it Figure 1 and what it shows");
}

/// The same typed letter by letter, in the LaTeX box and in Source mode, and no run for a key half
/// typed: `cargo test numbers_typed -- --ignored`.
#[gpui_kit::test]
#[ignore]
fn numbers_typed_by_hand_come_to_the_page(cx: &mut TestAppContext) {
    const TICK: std::time::Duration = std::time::Duration::from_millis(50);
    crate::engine::configure("", "/Library/TeX/texbin");
    let text = "\\documentclass{article}\n\\usepackage{natbib}\n\\begin{document}\nSee \\ref{fig:rod} here.\n\n\\begin{figure}[h]\n  A drawing.\n  \\caption{Rod}\n\\end{figure}\n\n\\begin{equation}\n  q = 1\n\\end{equation}\n\nAfter \\ref{eq:q} it.\n\n\\bibliographystyle{plainnat}\n\\bibliography{refs}\n\\end{document}\n";
    let files = [("main.tex", text), ("refs.bib", BIB)];
    let cases = [
        ("Rod}", "\\label{fig:rod}", "See 1 here"),
        ("1\n\\end{eq", "\\label{eq:q}", "After 1 it"),
        ("here.", "\\citep{crank}", "Crank and Nicolson"),
    ];
    let mut wrong = vec![];
    for source_mode in [false, true] {
        for (i, (at, typed, printed)) in cases.into_iter().enumerate() {
            let name = format!("typed-{source_mode}-{i}");
            let mut p = Paper::new(&name, &files, "here", cx);
            p.page_has("See ?? here");
            let doc = p.cx.read(|cx| p.ws.read(cx).doc().unwrap().clone());
            let from = text.find(at).unwrap()
                + at.find(['}', '\n'])
                    .map_or(0, |i| i + usize::from(at.ends_with('}')));
            doc.update_in(p.cx, |d, w, c| d.type_in(from, source_mode, w, c));
            p.settle();
            let mut runs = vec![];
            for letter in typed.chars() {
                p.type_text(&letter.to_string());
                for _ in 0..6 {
                    std::thread::sleep(TICK);
                    p.cx.executor().advance_clock(TICK);
                    p.settle();
                }
                runs.push(p.cx.read(|cx| {
                    doc.read(cx)
                        .log
                        .matches("\"event\":\"LayoutUpdate\"")
                        .count()
                }));
            }
            let how = format!("{typed} source mode {source_mode}, runs {runs:?}");
            assert!(p.source().contains(typed), "{how}: {}", p.source());
            let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                p.settle();
                let page = p.cx.read(|cx| doc.read(cx).text_of_page(1).to_string());
                if page.contains(printed) {
                    eprintln!("{how}");
                    break;
                }
                if std::time::Instant::now() > until {
                    eprintln!("WRONG {how}: {page:?}");
                    wrong.push(format!("{how}: no {printed:?} in {page:?}"));
                    break;
                }
                std::thread::sleep(TICK);
                p.cx.executor().advance_clock(TICK);
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// A number is due while the LaTeX box holds back a command half typed: its caret is past the text.
#[gpui_kit::test]
fn a_number_due_waits_out_a_half_typed_command(cx: &mut TestAppContext) {
    let src = "\\documentclass{article}\n\\begin{document}\nHeat.\n\\end{document}";
    let mut p = Paper::new("due", &[("main.tex", src)], "Heat", cx);
    let doc = p.cx.read(|cx| p.ws.read(cx).doc().unwrap().clone());
    doc.update_in(p.cx, |d, w, c| {
        d.box_past_the_end("é \\label{a} é\\textbf", w, c);
        d.await_number("a", "1", c);
    });
    p.settle();
    p.cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    p.settle();
}

/// A `\label` half typed has all up to the next `}` for its key: LaTeX writes that in the `.aux`,
/// and no run after it works.
#[gpui_kit::test]
fn a_label_being_typed_starts_no_run(cx: &mut TestAppContext) {
    let src = "\\documentclass{article}\n\\begin{document}\n\\begin{figure}\n\\caption{Rod}\n\\end{figure}\n\\end{document}\n";
    let mut p = Paper::new("label-typed", &[("main.tex", src)], "Rod", cx);
    let doc = p.cx.read(|cx| p.ws.read(cx).doc().unwrap().clone());
    doc.update_in(p.cx, |d, w, c| {
        d.start_held(w, c);
        d.type_in(src.find("\n\\end{figure}").unwrap(), true, w, c);
    });
    p.settle();
    let mut runs = |typed: &str| {
        p.type_text(typed);
        p.cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        p.settle();
        let sent = doc.update(p.cx, |d, _| d.sent());
        let runs = sent.iter().filter(|v| v["cmd"] == "request_layout");
        runs.count()
    };
    for letter in "\\label{fig:rod".chars() {
        assert_eq!(runs(&letter.to_string()), 0, "{letter}");
    }
    assert_eq!(runs("}"), 1);
    let now = src.replace("{Rod}", "{Rod}\\label{fig:rod}");
    assert_eq!(p.source(), now);
}

const FLOATS: &str = r"\begin{figure}[htbp]
  \centering
  \includegraphics[width=0.5\linewidth]{rod.png}
  \caption{A rod}
\end{figure}

\begin{table}[htbp]
  \caption{Metals}
  \begin{tabular}{|l|l|}
    \hline
    Metal & k \\
    \hline
    Copper & 401 \\
    \hline
  \end{tabular}
\end{table}
";

impl Paper<'_> {
    /// The caret in the figure or table that has `at`.
    fn on(&mut self, at: &str) {
        self.ws.update_in(self.cx, |s, w, c| {
            let doc = s.doc().unwrap().clone();
            doc.update(c, |d, c| {
                d.lay_paragraphs();
                d.visit_offset(d.source.find(at).unwrap() + 1, w, c)
            });
        });
        self.settle();
    }

    /// From the ribbon to field `key`, `keys` there, and time for what is typed to go in.
    pub(super) fn field(&mut self, key: &'static str, keys: &str) {
        self.ws
            .update_in(self.cx, |s, w, c| s.show_field(key, w, c));
        self.settle();
        self.keys(keys);
        self.cx
            .executor()
            .advance_clock(std::time::Duration::from_secs(1));
        self.settle();
    }
}

/// The ribbon's Picture and Table tools put the keys into their field in the sidebar, where each
/// choice is one undo step.
#[gpui_kit::test]
fn a_figure_and_a_table_by_the_keyboard(cx: &mut TestAppContext) {
    let doc = |class: &str, package: &str, floats: &str| {
        let package = match package {
            "" => String::new(),
            p => format!("\\usepackage{{{p}}}\n"),
        };
        format!(
            "\\documentclass{class}\n\\usepackage{{graphicx}}\n{package}\\begin{{document}}\nHeat spreads.\n\n{floats}\\end{{document}}\n"
        )
    };
    let (one, two) = ("{article}", "[twocolumn]{article}");
    let journal = "{ll}\n    \\toprule\n    Metal & k \\\\\n    \\midrule\n    Copper & 401 \\\\\n    \\bottomrule\n";
    let grid = "{|l|l|}\n    \\hline\n    Metal & k \\\\\n    \\hline\n    Copper & 401 \\\\\n    \\hline\n";
    let figure = "\\begin{figure}[htbp]";
    // the class, where the caret is, the field, the keys; what changes, and the package it takes
    let cases = [
        (
            one,
            "rod.png",
            "placement",
            "space|down|down|enter",
            (figure, "\\begin{figure}[t]"),
            "",
        ),
        (
            one,
            "rod.png",
            "placement",
            "space|down|enter",
            (figure, "\\begin{figure}[H]"),
            "float",
        ),
        (
            one,
            "rod.png",
            "width",
            "80|enter",
            ("0.5\\line", "0.8\\line"),
            "",
        ),
        (
            one,
            "rod.png",
            "width",
            "6cm|enter",
            ("0.5\\linewidth", "6cm"),
            "",
        ),
        (
            one,
            "rod.png",
            "width",
            "tab|space|down|enter",
            ("0.5\\line", "0.75\\line"),
            "",
        ),
        (
            one,
            "rod.png",
            "caption",
            "A bar|enter",
            ("{A rod}", "{A bar}"),
            "",
        ),
        (
            one,
            "rod.png",
            "angle",
            "90|enter",
            ("linewidth]", "linewidth, angle=90]"),
            "",
        ),
        (
            one,
            "rod.png",
            "file",
            "bar|enter",
            ("rod.png", "figures/bar.pdf"),
            "",
        ),
        (
            one,
            "401",
            "lines",
            "space|up|enter",
            (grid, journal),
            "booktabs",
        ),
        (one, "401", "columns", "right", ("{|l|l|}", "{|l|c|}"), ""),
        (two, "401", "span", "space|down|enter", ("", ""), ""),
        (
            two,
            "rod.png",
            "width",
            "tab|space|down|enter",
            ("", ""),
            "",
        ),
    ];
    let files = |main: &str| {
        vec![
            ("main.tex", main.to_string()),
            ("rod.png", String::new()),
            ("figures/bar.pdf", String::new()),
        ]
    };
    for (class, at, field, keys, (from, to), package) in cases {
        let src = doc(class, "", FLOATS);
        let files = files(&src);
        let files: Vec<_> = files.iter().map(|(n, t)| (*n, t.as_str())).collect();
        let mut p = Paper::new("floats", &files, "Heat", cx);
        p.cx.update(|w, _| w.activate_window());
        p.on(at);
        p.field(field, keys);
        let want = match field {
            "span" => FLOATS
                .replace("{table}[htbp]", "{table*}[tbp]")
                .replace("end{table}", "end{table*}"),
            "width" if from.is_empty() => FLOATS
                .replace("{figure}[htbp]", "{figure*}[tbp]")
                .replace("end{figure}", "end{figure*}")
                .replace("0.5", ""),
            _ => FLOATS.replacen(from, to, 1),
        };
        assert_eq!(p.source(), doc(class, package, &want), "{field} {keys}");
        p.undoes_to(&src);
    }
}

/// A picture that is not there says so, and one saved later does not.
#[gpui_kit::test]
fn a_missing_picture_is_named(cx: &mut TestAppContext) {
    let main = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\nHeat.\n\n{FLOATS}\\end{{document}}\n"
    );
    let mut p = Paper::new("missing", &[("main.tex", &main)], "Heat", cx);
    p.on("rod.png");
    p.settle();
    assert!(p.cx.debug_bounds("file-missing").is_some());
    std::fs::write(p.dir.join("rod.png"), "").unwrap();
    p.field("file", "down|escape");
    assert!(p.cx.debug_bounds("file-missing").is_none());
    assert_eq!(p.source(), main);
}

const CHAPTER: &str =
    "\\section{Heat}\n\nIt spreads.\n\n\\begin{tabular}{l}\n  a \\\\\n  b \\\\\n\\end{tabular}\n";

impl Paper<'_> {
    /// The text of `path`: its tab's, else the file's.
    pub(super) fn text_of(&mut self, path: &str) -> (bool, String) {
        let tab = self.cx.read(|cx| {
            let tabs = self.ws.read(cx).tabs.iter().map(|t| t.read(cx));
            tabs.filter(|t| t.path == path)
                .map(|t| t.source.clone())
                .next()
        });
        let file = || std::fs::read_to_string(self.dir.join(path)).unwrap();
        (tab.is_some(), tab.unwrap_or_else(file))
    }

    pub(super) fn undo_in(&mut self, path: &str) {
        self.ws.update_in(self.cx, |s, w, c| {
            let doc = s
                .tabs
                .iter()
                .find(|t| t.read(c).path == path)
                .unwrap()
                .clone();
            doc.update(c, |d, c| d.undo(w, c));
        });
        self.settle();
    }

    fn shown(&mut self, key: &str) -> Option<String> {
        self.cx.read(|cx| {
            let ws = self.ws.read(cx);
            let (_, src) = ws.setup(cx)?;
            let el = crate::document::element::element_at(src, None, 0);
            let fields = crate::document::element::fields(src, &el);
            fields.into_iter().find(|f| f.key == key).map(|f| f.value)
        })
    }
}

/// With a chapter open the sidebar shows the main file's setup, and a change goes there, as one
/// undo step, whether a tab has it or not. The chapter itself stays as it is.
#[gpui_kit::test]
fn a_chapter_has_its_main_files_setup(cx: &mut TestAppContext) {
    let main = "\\documentclass[a4paper, 12pt]{article}\n\\title{Heat in Rods}\n\\begin{document}\n\\maketitle\n\\input{ch/one}\n\\end{document}\n";
    let files = [("ch/one.tex", CHAPTER), ("main.tex", main)];
    for open in [false, true] {
        let mut p = Paper::new("chapter", &files, "It spreads", cx);
        p.cx.update(|w, _| w.activate_window());
        if open {
            p.ws.update_in(p.cx, |s, w, c| {
                s.open("main.tex".into(), w, c);
                s.activate(0, c);
            });
        }
        p.on("It spreads");
        for (key, value) in [
            ("class", "article"),
            ("fontsize", "12pt"),
            ("paper", "a4paper"),
            ("title", "Heat in Rods"),
        ] {
            assert_eq!(p.shown(key).as_deref(), Some(value), "{key}");
        }
        let typed = p.cx.read(|cx| {
            p.ws.read(cx).inspector.inputs["title"]
                .read(cx)
                .text()
                .to_string()
        });
        assert_eq!(typed, "Heat in Rods");
        // (its beginning shows)
        let at =
            p.cx.read(|cx| p.ws.read(cx).inspector.inputs["title"].read(cx).selection());
        assert_eq!(at, 0..0);
        // typed, with the keys kept in the field
        p.field("title", "Cold Rods");
        let (tab, text) = p.text_of("main.tex");
        assert_eq!((tab, text), (true, main.replace("Heat in", "Cold")));
        assert_eq!(p.source(), CHAPTER);
        let said = p.cx.read(|cx| p.ws.read(cx).status.clone());
        assert_eq!(said, "Changed main.tex. Undo it in its tab");
        p.cx.update(|w, cx| {
            let input = p.ws.read(cx).inspector.inputs["title"].clone();
            assert!(input.read(cx).is_focused(w));
        });
        p.undo_in("main.tex");
        assert_eq!(p.text_of("main.tex").1, main);
        // a length, by its arrow key and Enter
        p.field("margin", "1.9cm|up|enter");
        assert_eq!(p.shown("margin").as_deref(), Some("2cm"));
        p.undo_in("main.tex");
        // a switch, a choice
        p.ws.update_in(p.cx, |s, w, c| s.set_page("landscape", "true", w, c));
        assert_eq!(
            p.text_of("main.tex").1,
            main.replace("12pt]", "12pt, landscape]")
        );
        p.undo_in("main.tex");
        // what the chapter's own table needs is loaded there too
        p.on("a \\\\");
        p.field("lines", "space|up|up|enter");
        assert!(p.source().contains("\\toprule"), "{}", p.source());
        let booktabs = "\\usepackage{booktabs}\n\\begin{document}";
        assert_eq!(
            p.text_of("main.tex").1,
            main.replace("\\begin{document}", booktabs)
        );
    }
    // a file of no document
    let mut p = Paper::new("chapter", &files[..1], "It spreads", cx);
    p.on("It spreads");
    assert_eq!(p.shown("class"), None);
    p.ws.update_in(p.cx, |s, w, c| s.set_page("landscape", "true", w, c));
    assert_eq!(p.source(), CHAPTER);
}

/// The Layout tab's menus: the choice there is checked, one is taken by the arrow keys, and a
/// journal's page is left to its class.
#[gpui_kit::test]
fn the_page_is_set_from_menus(cx: &mut TestAppContext) {
    let doc = |head: &str| {
        format!("\\documentclass{head}\\begin{{document}}\nHeat.\n\\end{{document}}\n")
    };
    let plain = doc("{article}\n");
    let cases = [
        (
            "layout-margin",
            "down|down|enter",
            "{article}\n\\usepackage[margin=20mm]{geometry}\n",
        ),
        ("layout-orient", "down|down|enter", "[landscape]{article}\n"),
        ("layout-size", "down|enter", "[a4paper]{article}\n"),
        (
            "layout-columns",
            "down|down|enter",
            "[twocolumn]{article}\n",
        ),
        (
            "layout-spacing",
            "down|down|down|enter",
            "{article}\n\\usepackage{setspace}\n\\doublespacing\n",
        ),
    ];
    for (button, keys, head) in cases {
        let mut p = Paper::new("menus", &[("main.tex", &plain)], "Heat", cx);
        p.ws.update(p.cx, |s, c| {
            s.ribbon_tab = super::ribbon::RibbonTab::Layout;
            c.notify();
        });
        p.settle();
        p.click(button);
        p.keys(keys);
        assert_eq!(p.source(), doc(head), "{button}");
        p.undoes_to(&plain);
    }
    let journal = doc("[conference]{IEEEtran}\n");
    let mut p = Paper::new("menus", &[("main.tex", &journal)], "Heat", cx);
    p.ws.update_in(p.cx, |s, w, c| s.set_page("margin", "2cm", w, c));
    assert_eq!(p.source(), journal);
}

/// A package from the list, or any other by its name.
#[gpui_kit::test]
fn a_package_from_the_list_or_typed(cx: &mut TestAppContext) {
    let main = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\nHeat.\n\\end{document}\n";
    for (typed, name) in [("siu", "siunitx"), ("mhchem", "mhchem")] {
        let mut p = Paper::new("packages", &[("main.tex", main)], "Heat", cx);
        p.ws.update(p.cx, |s, c| {
            let package = Some(("insp-package", c.focus_handle()));
            s.inspector.wanted = package;
            c.notify();
        });
        p.settle();
        p.keys(&format!("{typed}|enter"));
        let with = main.replace("\\begin", &format!("\\usepackage{{{name}}}\n\\begin"));
        assert_eq!(p.source(), with);
        p.undoes_to(main);
    }
}

/// A colour of the paper's by its name, one by its code, which is offered again, and one chosen by
/// the keys and applied: each one undo step.
#[gpui_kit::test]
fn a_colour_by_the_keyboard(cx: &mut TestAppContext) {
    let main = "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{accent}{HTML}{1F77B4}\n\\begin{document}\nHeat spreads.\n\\end{document}\n";
    let mut p = Paper::new("colour", &[("main.tex", main)], "Heat", cx);
    p.cx.update(|w, _| w.activate_window());
    let with = |color: &str| {
        main.replace(
            "Heat spreads.",
            &format!("\\textcolor{color}{{Heat spreads.}}"),
        )
    };
    let select = |p: &mut Paper| {
        p.ws.update_in(p.cx, |s, _, c| {
            let doc = s.doc().unwrap().clone();
            doc.update(c, |d, c| {
                d.lay_paragraphs();
                d.select_block(0, c)
            });
        });
        p.settle();
        p.click("rb-color-more");
    };
    select(&mut p);
    p.click("used-0");
    assert_eq!(p.source(), with("{accent}"));
    p.undoes_to(main);
    for code in ["d62728", "#D62728"] {
        select(&mut p);
        p.click("color-hex");
        p.keys("secondary-a");
        p.keys(&format!("{code}|enter"));
        assert_eq!(p.source(), with("[HTML]{D62728}"), "{code}");
        p.undoes_to(main);
    }
    select(&mut p);
    p.click("used-0");
    assert_eq!(p.source(), with("[HTML]{D62728}"));
    p.undoes_to(main);
    // chosen, then Apply
    select(&mut p);
    p.click("color-hex");
    p.keys("secondary-a");
    p.keys("00ff00");
    p.click("color-apply");
    assert_eq!(p.source(), with("{green}"));
    p.undoes_to(main);
}

/// A list's numbers chosen as they print, and one of its own typed.
#[gpui_kit::test]
fn a_list_is_numbered_as_it_prints(cx: &mut TestAppContext) {
    let doc = |package: &str, opts: &str| {
        format!(
            "\\documentclass{{article}}\n{package}\\begin{{document}}\nHeat.\n\n\\begin{{enumerate}}{opts}\n  \\item one\n\\end{{enumerate}}\n\\end{{document}}\n"
        )
    };
    let main = doc("", "");
    for (keys, opts) in [
        ("tab|space|down|down|down|enter", "[label=(\\alph*)]"),
        ("Q\\arabic*|enter", "[label=Q\\arabic*]"),
    ] {
        let mut p = Paper::new("list", &[("main.tex", &main)], "Heat", cx);
        p.cx.update(|w, _| w.activate_window());
        p.on("one");
        p.field("label", keys);
        assert_eq!(p.source(), doc("\\usepackage{enumitem}\n", opts));
        p.undoes_to(&main);
    }
}

impl Paper<'_> {
    /// The blocks of the file shown, which rtex would tell, and what waited for them.
    fn laid(&mut self) {
        self.ws.update_in(self.cx, |s, w, c| {
            let doc = s.doc().unwrap().clone();
            doc.update(c, |d, c| {
                d.lay_paragraphs();
                d.go_on(w, c)
            });
        });
        self.settle();
    }

    fn said(&mut self) -> String {
        self.cx.read(|cx| self.ws.read(cx).status.clone())
    }
}

/// An rtex on this machine would have blocks of its own to tell.
fn without_rtex() {
    crate::engine::configure("/no-rtex", "");
}

const REPORT: &str = "\\documentclass{article}\n\\title{Heat}\n\\begin{document}\n\\maketitle\n\n\\section{Rods}\n\nHeat spreads.\n\\end{document}\n";

/// The abstract and the keywords by the ribbon: nothing before the first letter,
/// one undo step with it, and the second time the caret in the one there is.
#[gpui_kit::test]
fn an_abstract_and_keywords_are_typed_on_the_page(cx: &mut TestAppContext) {
    without_rtex();
    let elsevier = REPORT.replace("{article}", "[5p]{elsarticle}").replace(
        "\\maketitle",
        "\\begin{frontmatter}\n\\author{Ada}\n\\end{frontmatter}",
    );
    let journal = REPORT.replace("{article}", "[aps]{revtex4-2}");
    for (src, at, abstracted, keywords) in [
        (
            REPORT.to_string(),
            "\\maketitle\n",
            "\\maketitle\n\n\\begin{abstract}\n@\n\\end{abstract}\n",
            "\\end{abstract}\n\n\\noindent\\textbf{Keywords:} a, b\n",
        ),
        (
            elsevier,
            "Ada}\n",
            "Ada}\n\n\\begin{abstract}\n@\n\\end{abstract}\n",
            "\\end{abstract}\n\n\\begin{keyword}\na \\sep b\n\\end{keyword}\n",
        ),
        (
            journal,
            "\\maketitle\n",
            "\\begin{abstract}\n@\n\\end{abstract}\n\n\\maketitle\n",
            "\\end{abstract}\n\n\\keywords{a, b}\n",
        ),
    ] {
        let mut p = Paper::new("front", &[("main.tex", &src)], "Heat spreads", cx);
        p.cx.update(|w, _| w.activate_window());
        p.laid();
        let with = |text: &str| src.replace(at, &abstracted.replace('@', text));
        // left as it is, it leaves nothing: Escape, Backspace, an undo
        for key in ["escape", "backspace", "secondary-z"] {
            p.open(Workspace::add_abstract);
            assert_eq!(p.source(), src, "nothing yet");
            let blank =
                p.cx.read(|cx| p.ws.read(cx).doc().unwrap().read(cx).in_blank());
            assert!(blank, "{key}");
            p.keys(key);
            assert_eq!(p.source(), src, "{key}");
            let blank =
                p.cx.read(|cx| p.ws.read(cx).doc().unwrap().read(cx).in_blank());
            assert!(!blank, "{key}");
        }
        p.open(Workspace::add_abstract);
        p.keys("H");
        assert_eq!(p.source(), with("H"));
        p.undoes_to(&src);
        p.open(Workspace::add_abstract);
        p.keys("Heat & rods");
        let whole = with("Heat \\& rods");
        assert_eq!(p.source(), whole);
        p.laid();
        // again: the one there is
        p.caret("spreads");
        p.open(Workspace::add_abstract);
        p.keys("Hot. ");
        assert_eq!(p.source(), with("Hot. Heat \\& rods"));
        for _ in 0..9 {
            if p.source() == whole {
                break;
            }
            p.ws.update_in(p.cx, |s, w, c| {
                let doc = s.doc().unwrap().clone();
                doc.update(c, |d, c| d.undo(w, c))
            });
        }
        p.laid();
        p.open(Workspace::add_keywords);
        assert_eq!(p.source(), whole);
        for key in ["a", ",", " ", "b"] {
            p.type_text(key);
        }
        let mut want = whole.replacen("\\end{abstract}\n", keywords, 1);
        if src.contains("revtex") {
            want = want.replace("[aps]", "[aps,showkeys]");
        }
        assert_eq!(p.source(), want);
    }
}

/// With Track Changes on, a comma between keywords is what the class has there, and Backspace takes
/// it back as one: just typed, or there before.
#[gpui_kit::test]
fn tracked_keywords_are_kept_apart(cx: &mut TestAppContext) {
    without_rtex();
    for (class, sep) in [("elsarticle", " \\sep"), ("mnras", " --")] {
        let keywords = match class {
            "mnras" => "keywords",
            _ => "keyword",
        };
        let front = format!("\\maketitle\n\\begin{{{keywords}}}\nrods@\n\\end{{{keywords}}}\n");
        let paper = REPORT.replace("{article}", &format!("{{{class}}}"));
        let paper = paper.replace("\\maketitle\n", &front);
        let src = paper.replace('@', "");
        let mut p = Paper::new("tracked", &[("main.tex", &src)], "\n\\end{key", cx);
        p.cx.update(|w, _| w.activate_window());
        p.laid();
        p.ws.update_in(p.cx, |s, _, c| {
            let doc = s.doc().unwrap().clone();
            doc.update(c, |d, _| d.tracking = Some("Al".into()));
        });
        let with = |t: &str| match t {
            "" => src.clone(),
            t => paper.replace('@', &format!("\\added[id=Al]{{{t}}}")),
        };
        for (key, now) in [
            (",", sep.to_string()),
            (" ", format!("{sep} ")),
            ("a", format!("{sep} a")),
            (",", format!("{sep} a{sep}")),
            ("b", format!("{sep} a{sep} b")),
            ("backspace", format!("{sep} a{sep} ")),
            ("backspace", format!("{sep} a")),
            ("backspace", format!("{sep} ")),
            ("backspace", String::new()),
        ] {
            match key {
                "backspace" => p.keys(key),
                _ => p.type_text(key),
            }
            // (`--` takes no space to be told from a letter)
            let now = match class {
                "mnras" => now.replace("a -- b", "a --b").replace("a -- ", "a --"),
                _ => now,
            };
            assert_eq!(p.source(), with(&now), "{class} {key}");
        }
        // one there before is marked whole
        let there = paper.replace('@', &format!("{sep} heat"));
        let mut p = Paper::new("tracked-there", &[("main.tex", &there)], "heat\n", p.cx);
        p.cx.update(|w, _| w.activate_window());
        p.laid();
        p.ws.update_in(p.cx, |s, _, c| {
            let doc = s.doc().unwrap().clone();
            doc.update(c, |d, _| d.tracking = Some("Al".into()));
        });
        p.keys("backspace");
        let gone = paper.replace('@', &format!("\\deleted[id=Al]{{{sep} }}heat"));
        assert_eq!(p.source(), gone, "{class}");
    }
}

/// What waits for the pages is not done once the writer has gone on elsewhere.
#[gpui_kit::test]
fn a_writer_gone_on_is_not_taken_to_the_abstract(cx: &mut TestAppContext) {
    without_rtex();
    let files = [("main.tex", REPORT), ("other.tex", CHAPTER)];
    let mut p = Paper::new("front-late", &files, "Heat spreads", cx);
    p.cx.update(|w, _| w.activate_window());
    let blank = |p: &mut Paper| p.cx.read(|cx| p.ws.read(cx).tabs[0].read(cx).in_blank());
    // (the pages have no blocks yet)
    p.open(Workspace::add_abstract);
    p.caret("Rods");
    p.laid();
    assert!(!blank(&mut p), "clicked elsewhere");
    p.keys("H");
    assert_eq!(p.source(), REPORT.replace("Rods", "HRods"));
    drop(p);
    // to another file
    let mut p = Paper::new("front-left", &files, "Heat spreads", cx);
    p.open(Workspace::add_abstract);
    p.ws.update_in(p.cx, |s, w, c| s.open("other.tex".into(), w, c));
    p.settle();
    p.ws.update_in(p.cx, |s, w, c| {
        s.tabs[0].clone().update(c, |d, c| {
            d.lay_paragraphs();
            d.go_on(w, c)
        })
    });
    assert!(!blank(&mut p), "another file");
}

/// From a chapter both go to the main file, or to the file that has them; a class with no place for
/// them is named, and nothing opens.
#[gpui_kit::test]
fn a_chapter_leads_to_the_papers_abstract(cx: &mut TestAppContext) {
    without_rtex();
    let main = REPORT.replace("Heat spreads.", "\\input{ch/one}");
    let files = [("ch/one.tex", CHAPTER), ("main.tex", main.as_str())];
    let mut p = Paper::new("front-ch", &files, "It spreads", cx);
    p.open(Workspace::add_abstract);
    p.laid();
    p.keys("H");
    let shown = |p: &mut Paper| p.cx.read(|cx| p.ws.read(cx).shown_file(cx).unwrap());
    assert_eq!(shown(&mut p), "main.tex");
    let with = "\\maketitle\n\n\\begin{abstract}\nH\n\\end{abstract}\n";
    assert_eq!(p.source(), main.replace("\\maketitle\n", with));
    assert_eq!(p.text_of("ch/one.tex").1, CHAPTER);
    p.undoes_to(&main);
    drop(p);
    // in a file of its own
    let main = main.replace("\\maketitle\n", "\\maketitle\n\\input{abs}\n");
    let own = "\\begin{abstract}\nHeat.\n\\end{abstract}\n";
    let files = [files[0], ("main.tex", main.as_str()), ("abs.tex", own)];
    let mut p = Paper::new("front-own", &files, "It spreads", cx);
    p.open(Workspace::add_abstract);
    assert_eq!(shown(&mut p), "abs.tex");
    drop(p);
    let main = main.replace("{article}", "{book}").replace("abs", "none");
    let files = [files[0], ("main.tex", main.as_str())];
    let mut p = Paper::new("front-no", &files, "It spreads", cx);
    p.open(Workspace::add_keywords);
    assert_eq!(p.said(), "The book class has no place for keywords");
    assert_eq!(shown(&mut p), "ch/one.tex");
}

/// Spreadsheet cells become a table as the class has its own, with a caption to type and what it
/// needs loaded; in a table that is there they fill its cells and it stays as it is.
#[gpui_kit::test]
fn pasted_cells_are_a_journals_table(cx: &mut TestAppContext) {
    without_rtex();
    for (class, loads, rules) in [
        (
            "article",
            "\\usepackage{booktabs}\n",
            ["\\toprule", "\\midrule", "\\bottomrule"],
        ),
        ("IEEEtran", "", ["\\hline"; 3]),
    ] {
        let src = REPORT.replace("article", class);
        let mut p = Paper::new("cells", &[("main.tex", &src)], "Heat spreads", cx);
        p.laid();
        p.cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            "Metal\tk\nCopper\t50%\n".into(),
        ));
        p.caret("Heat spreads");
        p.open(Workspace::paste_spreadsheet);
        let [over, mid, under] = rules;
        let (place, room) = match class {
            "article" => ("htbp", "  \\medskip\n"),
            _ => ("!t", ""),
        };
        let table = format!(
            "\\begin{{table}}[{place}]\n  \\centering\n  \\caption{{Table}}\n  \\label{{tab:1}}\n{room}  \\begin{{tabular}}{{ll}}\n    {over}\n    Metal & k \\\\\n    {mid}\n    Copper & 50\\% \\\\\n    {under}\n  \\end{{tabular}}\n\\end{{table}}\n\nHeat spreads."
        );
        let want = src
            .replace("\\begin{document}", &format!("{loads}\\begin{{document}}"))
            .replace("Heat spreads.", &table);
        assert_eq!(p.source(), want);
        // the caret is after the caption's name
        p.keys("s");
        assert_eq!(p.source(), want.replace("{Table}", "{Tables}"));
        p.undoes_to(&want);
        p.undoes_to(&src);
    }
}

/// A table's caption goes under it and back by the side panel's keys, one undo step each, and its
/// field is named between those beside it.
#[gpui_kit::test]
fn a_tables_caption_changes_sides(cx: &mut TestAppContext) {
    without_rtex();
    let table = "\\begin{table}[htbp]\n  \\centering\n  \\caption{Metals}\n  \\label{tab:m}\n  \\medskip\n  \\begin{tabular}{l}\n    \\toprule\n    Copper \\\\\n    \\bottomrule\n  \\end{tabular}\n\\end{table}";
    let below = "\\begin{table}[htbp]\n  \\centering\n  \\begin{tabular}{l}\n    \\toprule\n    Copper \\\\\n    \\bottomrule\n  \\end{tabular}\n  \\caption{Metals}\n  \\label{tab:m}\n\\end{table}";
    let src = REPORT.replace("Heat spreads.", table);
    let mut p = Paper::new("sides", &[("main.tex", &src)], "Metals", cx);
    p.cx.update(|w, _| w.activate_window());
    p.on("Copper");
    p.field("caption", "tab");
    #[cfg(debug_assertions)]
    {
        let stops = crate::ui::tab::walk::walk(p.cx).unwrap();
        let at = stops.iter().position(|s| s == "Caption").unwrap();
        let next = |i: usize| stops[(at + i) % stops.len()].as_str();
        assert_eq!([next(1), next(2)], ["Caption position", "Label"]);
    }
    p.field("caption_at", "space|down|enter");
    let moved = src.replace(table, below);
    assert_eq!(p.source(), moved);
    p.on("Copper");
    p.field("caption_at", "space|up|enter");
    assert_eq!(p.source(), src);
    p.undoes_to(&moved);
    p.undoes_to(&src);
}

/// What is half typed in the LaTeX box, or in the preamble's panel, is kept as its tab, its window
/// or the app closes: saved with Auto-save on, asked about with it off.
#[gpui_kit::test]
fn what_is_half_typed_in_a_box_is_kept_however_its_tab_goes(cx: &mut TestAppContext) {
    use crate::ui::{dialog, projects, settings::AppSettings};
    without_rtex();
    let mut lost = vec![];
    for (typed, before) in [
        // (whole, which is not held back)
        ("\\footnote{Measured twice}", " spreads"),
        ("\\footnote{Measured twice", " spreads"),
        ("\n\\newcommand{\\N}{\\mathbb{N}", "\n\\begin{document}"),
    ] {
        for way in ["tab", "window", "quit"] {
            for autosave in [true, false] {
                let cx = &mut cx.clone();
                let mut p = Paper::new("half-typed", &[("main.tex", REPORT)], "Heat spreads", cx);
                p.cx.update(|w, cx| {
                    w.activate_window();
                    AppSettings::set(cx, |s| s.autosave = autosave);
                    cx.set_global(projects::Projects::default());
                    projects::track(p.dir.clone(), w.window_handle(), p.ws.downgrade(), cx);
                });
                let doc = p.cx.read(|cx| p.ws.read(cx).doc().unwrap().clone());
                doc.update_in(p.cx, |d, w, c| {
                    d.lay_paragraphs();
                    if before == " spreads" {
                        d.type_in(d.source.find(before).unwrap(), false, w, c);
                        d.type_in_box(typed, w, c);
                    } else {
                        d.type_in_preamble(typed, w, c);
                    }
                });
                p.settle();
                match way {
                    "tab" => p.open(|s, w, c| s.close(0, w, c)),
                    "window" => p.cx.update(|w, cx| {
                        projects::should_close(&p.dir, &p.ws.downgrade(), w, cx);
                    }),
                    _ => p.cx.update(|_, cx| projects::quit(cx)),
                }
                p.settle();
                let how = format!("{typed:?}, {way}, Auto-save {autosave}");
                if !autosave {
                    if !p.cx.update(|w, cx| dialog::asking(w, cx)) {
                        lost.push(format!("{how}: nothing asked"));
                        continue;
                    }
                    // Save, which the window may not outlive
                    p.cx.update(|w, cx| w.press("enter", cx));
                    p.cx.run_until_parked();
                }
                if way == "quit" {
                    p.cx.update(|_, cx| projects::at_quit(cx));
                }
                let saved = std::fs::read_to_string(p.dir.join("main.tex")).unwrap();
                if saved != REPORT.replace(before, &format!("{typed}{before}")) {
                    lost.push(format!("{how}: not in the file"));
                }
            }
        }
    }
    assert!(lost.is_empty(), "lost: {lost:#?}");
}

/// Save writes what is half typed too, once, and the box stays open to finish it in; Don’t Save
/// drops it, and another program's write is asked about rather than taken in its place.
#[gpui_kit::test]
fn what_is_half_typed_is_saved_once_or_dropped_as_asked(cx: &mut TestAppContext) {
    use crate::ui::settings::AppSettings;
    without_rtex();
    for (typed, before) in [
        ("\\footnote{Measured twice", " spreads"),
        ("\n\\newcommand{\\N}{n}\n\n", "\n\\begin{document}"),
        ("\n\\newcommand{\\N}{\\mathbb{N}", "\n\\begin{document}"),
    ] {
        let cx = &mut cx.clone();
        let mut p = Paper::new("half-saved", &[("main.tex", REPORT)], "Heat spreads", cx);
        p.cx.update(|w, cx| {
            w.activate_window();
            AppSettings::set(cx, |s| s.autosave = false);
        });
        let doc = p.cx.read(|cx| p.ws.read(cx).doc().unwrap().clone());
        let file = p.dir.join("main.tex");
        let read = || std::fs::read_to_string(&file).unwrap();
        let type_in = |text: &str, p: &mut Paper| {
            doc.update_in(p.cx, |d, w, c| {
                if before == " spreads" {
                    d.lay_paragraphs();
                    d.type_in(d.source.find(before).unwrap(), false, w, c);
                    d.type_in_box(text, w, c);
                } else {
                    d.type_in_preamble(text, w, c);
                }
            });
            p.settle();
        };
        type_in(typed, &mut p);
        let saved = REPORT.replace(before, &format!("{typed}{before}"));
        for _ in 0..3 {
            p.keys("secondary-s");
            assert_eq!(read(), saved);
            assert!(!p.cx.read(|cx| doc.read(cx).dirty));
        }

        type_in("\\emph{half", &mut p);
        p.open(|s, w, c| s.close(0, w, c));
        p.press("tab enter");
        assert_eq!(read(), saved, "not saved, as asked");
        assert!(p.cx.read(|cx| p.ws.read(cx).tabs.is_empty()));

        p.open(|s, w, c| s.open("main.tex".into(), w, c));
        let doc = p.cx.read(|cx| p.ws.read(cx).doc().unwrap().clone());
        doc.update_in(p.cx, |d, w, c| d.type_in_preamble("\n\\def\\x{", w, c));
        std::fs::write(&file, format!("{saved}% theirs\n")).unwrap();
        doc.update_in(p.cx, |d, w, c| {
            d.check_disk(w, c);
            assert!(d.conflict.is_some() && d.source.contains("\\def\\x{"));
        });
    }
}
