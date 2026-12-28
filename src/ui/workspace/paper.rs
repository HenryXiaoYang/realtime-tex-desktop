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
    dir: PathBuf,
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
        let dir = project(name, &bytes);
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
        let src = article(&preamble);
        let mut p = Paper::new("cite", &[("main.tex", &src), ("refs.bib", BIB)], "Heat", cx);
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
