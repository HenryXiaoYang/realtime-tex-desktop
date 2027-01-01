// What each feature costs in the whole window, with the Mac's own text system, on the document
// RTD_TYPE names (a copy). For each: `ui` is from the key or action until the app is idle again
// (its handler, the frames it draws and its background work, which a test runs on one thread),
// `frame` one redraw of the state it leaves, `settle` until rtex has typeset it.
// `RTD_TYPE=/abs/copy/main.tex RTD_CSV=/abs/out.csv cargo test --release feature_costs --
// --ignored --nocapture`; RTD_REPS (5), RTD_ONLY=find,insert to run some groups. Groups:
// typing move tabs find search format insert blocks go view file session.
use super::{Doc, rtd_type};
use crate::engine;
use crate::ui::editor::*;
use crate::ui::settings::AppSettings;
use crate::ui::workspace::*;
use gpui_kit::component::input::Undo;
use gpui_kit::{
    Action, AppContext, Entity, Modifiers, MouseButton, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, WindowBounds, WindowOptions, point, px, size,
};
use std::io::Write;
use std::time::{Duration, Instant};

struct Bench {
    cx: VisualTestContext,
    ws: Entity<Workspace>,
    doc: Entity<Doc>,
    label: String,
    reps: usize,
    only: Vec<String>,
    csv: Option<std::fs::File>,
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

impl Bench {
    fn record(&mut self, feature: &str, metric: &str, v: f64) {
        println!("{} | {feature} | {metric} | {v:.1}", self.label);
        if let Some(f) = self.csv.as_mut() {
            let feature = feature.replace(',', " -");
            writeln!(f, "{},{feature},{metric},{v:.3}", self.label).unwrap();
        }
    }

    /// Until the pages are up to date; ms from `from` to when they became so, None after 90 s.
    fn settle(&mut self, from: Instant) -> Option<f64> {
        let mut at = None;
        loop {
            self.cx.run_until_parked();
            let settled = self.cx.read(|cx| {
                let d = self.doc.read(cx);
                d.spans_pending == 0 && !d.compiling
            });
            match (settled, at) {
                (false, _) => at = None,
                (true, None) => at = Some(Instant::now()),
                (true, Some(t)) if t.elapsed() > Duration::from_millis(400) => {
                    return Some(t.duration_since(from).as_secs_f64() * 1000.0);
                }
                _ => {}
            }
            if from.elapsed() > Duration::from_secs(90) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
            self.cx.executor().advance_clock(Duration::from_millis(5));
        }
    }

    fn frame(&mut self) -> f64 {
        let t = Instant::now();
        self.doc.update(&mut self.cx, |_, cx| cx.notify());
        self.cx.run_until_parked();
        ms(t)
    }

    /// One timed action: its `ui`, then a `frame` and, when it edits, its `settle`.
    fn time(&mut self, feature: &str, edits: bool, act: impl FnOnce(&mut Self)) {
        let t = Instant::now();
        act(self);
        self.cx.run_until_parked();
        let ui = ms(t);
        self.record(feature, "ui", ui);
        let frame = self.frame();
        self.record(feature, "frame", frame);
        if edits {
            let s = self.settle(t).unwrap_or(-1.0);
            self.record(feature, "settle", s);
        }
    }

    fn wants(&self, group: &str) -> bool {
        self.only.is_empty() || self.only.iter().any(|o| o == group)
    }

    fn act(&mut self, a: impl Action) {
        self.cx.dispatch_action(a);
    }

    fn keys(&mut self, k: &str) {
        self.cx.simulate_keystrokes(k);
    }

    fn source(&mut self) -> String {
        self.cx.read(|cx| self.doc.read(cx).source.clone())
    }

    /// The caret in the middle paragraph of the file (`word` selected when asked), in view.
    fn place(&mut self, select: bool) {
        let src = self.source();
        let from = src[..src.len() / 2].rfind("Enzyme ").unwrap_or(0);
        let at = from + src[from..].find(' ').unwrap() + 1;
        let end = at + src[at..].find(' ').unwrap();
        let doc = self.doc.clone();
        doc.update_in(&mut self.cx, |d, window, cx| {
            d.leave(window, cx);
            d.take_focus(window, cx);
            d.set_caret(at, cx);
            if select {
                d.extending(cx, |d, cx| d.set_caret(end, cx));
            }
            d.scroll_to(at, false, cx);
        });
        self.cx.run_until_parked();
    }

    /// An edit, then its undo, each timed, `reps` times; the source must change and come back.
    fn edit(&mut self, feature: &str, select: bool, act: impl Fn(&mut Self)) {
        for _ in 0..self.reps {
            self.place(select);
            let before = self.source();
            self.time(feature, true, |b| act(b));
            if self.source() == before {
                self.record(feature, "nochange", 1.0);
                self.keys("escape");
                return;
            }
            self.time(&format!("undo {feature}"), true, |b| {
                let doc = b.doc.clone();
                doc.update_in(&mut b.cx, |d, w, cx| d.undo(w, cx));
            });
            for _ in 0..5 {
                if self.source() == before {
                    break;
                }
                self.act(Undo);
                self.settle(Instant::now());
            }
            assert_eq!(self.source(), before, "{feature}: undone");
            self.keys("escape");
            self.cx.run_until_parked();
        }
    }

    /// Something opened and closed again with Escape.
    fn popup(&mut self, feature: &str, typed: &str, open: impl Fn(&mut Self)) {
        for _ in 0..self.reps {
            self.place(false);
            self.time(feature, false, |b| open(b));
            if !typed.is_empty() {
                // the next frames, which hand the keys to its field
                for _ in 0..3 {
                    self.cx.run_until_parked();
                    self.cx.update(|window, cx| {
                        window.simulate_next_frame(cx);
                        window.draw(cx).clear(cx);
                    });
                }
                let before = self.source().len();
                self.time(&format!("{feature}, type a letter"), false, |b| {
                    b.cx.simulate_input(&typed[..1])
                });
                // (an equation goes in as it is typed)
                let grown = self.source().len() == before + 1;
                assert!(!grown, "{feature}: the letter went into the text");
            }
            self.time(&format!("{feature}, close"), false, |b| b.keys("escape"));
        }
    }
}

#[cfg(target_os = "macos")]
#[::core::prelude::v1::test]
#[ignore]
fn feature_costs() {
    gpui_kit::run_test(
        1,
        &[],
        0,
        &mut |dispatcher, _| {
            let text = std::sync::Arc::new(gpui_platform_apple::AppleTextSystem::new());
            let mut cx = TestAppContext::build_with_text_system(dispatcher, None, text);
            run(&mut cx);
            cx.update(|cx| cx.quit());
        },
        None,
    );
}

fn run(cx: &mut TestAppContext) {
    let (dir, mut main) = rtd_type();
    // a chapter to open, relative to the project (RTD_TYPE names its main file)
    if let Ok(chapter) = std::env::var("RTD_MAIN") {
        main = chapter;
    }
    cx.executor().allow_parking();
    cx.update(|cx| {
        crate::ui::init(cx);
        cx.set_global(AppSettings {
            autosave: false,
            ..AppSettings::default()
        });
        crate::ui::editor::bind_keys(cx);
        crate::ui::keymap::bind_all(cx);
    });
    engine::configure("", "/Library/TeX/texbin");
    let started = Instant::now();
    let opening = cx.update(|cx| {
        let bounds = WindowBounds::centered(None, size(px(1600.0), px(1000.0)), cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Workspace::new(dir, Some(main), window, cx)),
        )
    });
    let (window, ws) = cx.foreground_executor().block_test(opening).unwrap();
    let opened = ms(started);
    let doc = cx.read(|cx| ws.read(cx).active_doc()).unwrap();
    let mut b = Bench {
        cx: VisualTestContext::from_window(window, cx),
        ws,
        doc,
        label: std::env::var("RTD_LABEL").unwrap_or_else(|_| "doc".into()),
        reps: std::env::var("RTD_REPS").map_or(5, |r| r.parse().unwrap()),
        only: std::env::var("RTD_ONLY")
            .map(|o| {
                o.split(',')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        csv: std::env::var("RTD_CSV").ok().map(|p| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .unwrap()
        }),
    };
    b.cx.update(|window, _| window.activate_window());
    b.record("open the project", "ui", opened);
    while b.cx.read(|cx| b.doc.read(cx).preview.pages.is_empty()) {
        assert!(started.elapsed() < Duration::from_secs(120), "no pages");
        b.cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
    b.record("open: first pages", "settle", ms(started));
    let s = b.settle(started).unwrap_or(-1.0);
    b.record("open: typeset", "settle", s);
    b.cx.read(|cx| {
        let d = b.doc.read(cx);
        println!(
            "{}: {} pages, {} blocks, {} bytes",
            b.label,
            d.preview.pages_total,
            d.blocks.len(),
            d.source.len()
        );
    });
    b.place(false);

    if b.wants("typing") {
        for _ in 0..b.reps * 4 {
            b.time("BASELINE type a letter", false, |b| {
                b.cx.simulate_input("a")
            });
        }
        b.settle(Instant::now());
        for _ in 0..b.reps * 4 {
            b.time("BASELINE backspace", false, |b| b.keys("backspace"));
        }
        b.settle(Instant::now());
    }
    if b.wants("move") {
        b.place(false);
        for _ in 0..b.reps {
            b.time("idle redraw", false, |_| {});
            b.time("caret right", false, |b| b.keys("right"));
            b.time("caret down", false, |b| b.keys("down"));
            b.time("select word right", false, |b| b.keys("alt-shift-right"));
            b.time("select all", false, |b| b.keys("secondary-a"));
            b.time("clear selection", false, |b| b.keys("escape"));
            b.place(false);
        }
        for i in 0..b.reps * 4 {
            b.time("scroll one notch", false, |b| {
                let dy = if i < b.reps * 2 { -120.0 } else { 120.0 };
                b.cx.simulate_event(ScrollEvent {
                    position: point(px(700.0), px(600.0)),
                    delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
                    ..Default::default()
                });
            });
        }
        for _ in 0..b.reps {
            b.time("click in the page", false, |b| {
                let at = point(px(700.0), px(600.0));
                b.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
                b.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
            });
            b.keys("escape");
            b.time("right-click menu", false, |b| {
                let at = point(px(700.0), px(600.0));
                b.cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
                b.cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
            });
            b.keys("escape");
        }
        for _ in 0..b.reps {
            b.time("jump to document end", false, |b| b.keys("secondary-down"));
            b.time("jump to document start", false, |b| b.keys("secondary-up"));
        }
    }
    if b.wants("tabs") {
        b.place(false);
        for _ in 0..b.reps {
            for (i, name) in ["Insert", "Layout", "References", "Review", "View", "Home"]
                .into_iter()
                .enumerate()
            {
                b.time(&format!("ribbon tab {name}"), false, |b| {
                    b.ws.update(&mut b.cx, |w, cx| w.bench_tab(i, cx));
                });
            }
        }
    }
    if b.wants("find") {
        for _ in 0..b.reps {
            b.place(false);
            b.time("find: open (cmd-f)", false, |b| b.act(OpenFind));
            for (i, c) in "enzyme".char_indices() {
                let what = match i {
                    0 => "find: type 1st letter (e)",
                    1 => "find: type 2nd letter",
                    _ => "find: type later letter",
                };
                b.time(what, false, |b| {
                    b.cx.simulate_input(&"enzyme"[i..i + c.len_utf8()])
                });
            }
            b.time("find: next match", false, |b| b.act(FindNext));
            b.time("find: previous match", false, |b| b.act(FindPrev));
            b.time("find: scroll with matches", false, |b| {
                b.cx.simulate_event(ScrollEvent {
                    position: point(px(700.0), px(600.0)),
                    delta: ScrollDelta::Pixels(point(px(0.0), px(-120.0))),
                    ..Default::default()
                });
            });
            b.time("find: close", false, |b| b.act(CloseFind));
        }
        for _ in 0..b.reps {
            b.place(false);
            b.act(OpenFind);
            b.cx.simulate_input("e");
            b.cx.run_until_parked();
            b.time("find 'e' (many matches): redraw", false, |_| {});
            b.time("find 'e': next match", false, |b| b.act(FindNext));
            b.act(CloseFind);
            b.cx.run_until_parked();
        }
        let before = b.source();
        for _ in 0..b.reps {
            b.place(false);
            b.act(OpenReplace);
            b.cx.run_until_parked();
            let doc = b.doc.clone();
            doc.update_in(&mut b.cx, |d, _, cx| {
                let f = d.find.as_ref().unwrap();
                let (q, w) = (f.query.clone(), f.with.clone());
                q.update(cx, |s, cx| s.set_text("enzyme", cx));
                w.update(cx, |s, cx| s.set_text("protein", cx));
                d.refind(cx);
            });
            b.cx.run_until_parked();
            b.time("replace one", true, |b| {
                let doc = b.doc.clone();
                doc.update_in(&mut b.cx, |d, w, cx| {
                    d.replace_current(w, cx);
                    d.replace_current(w, cx);
                });
            });
            b.time("replace all", true, |b| {
                let doc = b.doc.clone();
                let huge = doc.update(&mut b.cx, |d, cx| {
                    d.replace_all(cx);
                    let half = d.source.len() / 2;
                    d.blocks.iter().filter(|b| b.range.len() > half).count()
                });
                // should be 0: each block is a paragraph or so
                b.record(
                    "replace all: blocks over half the file",
                    "count",
                    huge as f64,
                );
            });
            b.act(CloseFind);
            b.cx.run_until_parked();
            b.time("undo replace all", true, |b| {
                let doc = b.doc.clone();
                doc.update_in(&mut b.cx, |d, w, cx| d.undo(w, cx));
            });
            for _ in 0..5 {
                if b.source() == before {
                    break;
                }
                let doc = b.doc.clone();
                doc.update_in(&mut b.cx, |d, w, cx| d.undo(w, cx));
                b.settle(Instant::now());
            }
            assert_eq!(b.source(), before);
        }
    }
    if b.wants("search") {
        for _ in 0..b.reps {
            b.place(false);
            b.time("project search: open", false, |b| b.act(SearchProject));
            b.time("project search: type 'e' and results", false, |b| {
                b.cx.simulate_input("e");
                b.cx.executor().advance_clock(Duration::from_millis(200));
            });
            b.time("project search: redraw with results", false, |_| {});
            b.time(
                "project search: type a letter with results shown",
                false,
                |b| {
                    b.cx.simulate_input("n");
                },
            );
            b.time("project search: close", false, |b| b.keys("escape"));
        }
    }
    if b.wants("format") {
        b.edit("format: bold", true, |b| b.act(FormatBold));
        b.edit("format: italic", true, |b| b.act(FormatItalic));
        b.edit("format: underline", true, |b| b.act(FormatUnderline));
        b.edit("format: bigger text", true, |b| b.act(FontBigger));
        b.edit("format: center", false, |b| b.act(AlignCenter));
        b.edit("format: Section heading", false, |b| b.act(Heading1));
    }
    if b.wants("insert") {
        b.edit("insert: formula (cmd-m)", false, |b| b.act(InsertMath));
        b.popup("insert: equation", "a", |b| b.act(InsertEquation));
        b.edit("insert: table 3x3", false, |b| b.act(InsertTable));
        b.edit("insert: footnote", false, |b| b.act(InsertFootnote));
        b.edit("insert: page break", false, |b| b.act(InsertPageBreak));
        b.edit("insert: paragraph (Enter)", false, |b| b.keys("enter"));
        b.popup("insert: link dialog", "a", |b| b.act(InsertLink));
        b.popup("insert: citation picker", "r", |b| b.act(InsertCitation));
        b.popup("insert: cross-reference picker", "s", |b| {
            b.act(InsertCrossReference)
        });
        b.popup("insert: + menu (cmd-enter)", "t", |b| b.act(AddBlock));
    }
    if b.wants("blocks") {
        b.edit("duplicate block", false, |b| {
            b.act(SelectCaretBlock);
            b.cx.run_until_parked();
            b.act(DuplicateBlock);
        });
        b.edit("move paragraph down", false, |b| b.act(MoveParagraphDown));
    }
    if b.wants("go") {
        b.popup("command palette", "f", |b| b.act(CommandPalette));
        b.popup("quick open", "m", |b| b.act(QuickOpen));
        b.popup("go to page", "3", |b| b.act(GoToPage));
        b.popup("page thumbnails", "", |b| b.act(PageThumbnails));
        b.popup("document health", "", |b| b.act(DocumentHealth));
        b.popup("version history", "", |b| b.act(VersionHistory));
        b.popup("content library", "", |b| b.act(ContentLibrary));
        b.popup("review changes", "", |b| b.act(ReviewChanges));
        for i in 0..b.reps {
            b.time("outline: go to heading", false, |b| {
                b.ws.update(&mut b.cx, |w, cx| w.bench_heading(i * 3, cx));
            });
        }
    }
    if b.wants("view") {
        b.place(false);
        for _ in 0..b.reps {
            b.time("switch to Source", false, |b| b.act(ToggleSource));
            b.time("Source: type a letter", false, |b| b.cx.simulate_input("a"));
            b.time("Source: scroll", false, |b| {
                b.cx.simulate_event(ScrollEvent {
                    position: point(px(700.0), px(600.0)),
                    delta: ScrollDelta::Pixels(point(px(0.0), px(-120.0))),
                    ..Default::default()
                });
            });
            b.keys("backspace");
            b.settle(Instant::now());
            b.time("switch to Visual", true, |b| b.act(ToggleSource));
            b.time("hide project panel", false, |b| b.act(ToggleSidebar));
            b.time("show project panel", false, |b| b.act(ToggleSidebar));
            b.time("zoom in", false, |b| b.act(ZoomIn));
            b.time("zoom out", false, |b| b.act(ZoomOut));
            b.time("fit width", false, |b| b.act(FitWidth));
            b.time("zoom 100%", false, |b| b.act(ZoomReset));
        }
    }
    if b.wants("file") {
        for _ in 0..b.reps {
            b.place(false);
            b.cx.simulate_input("a");
            b.settle(Instant::now());
            b.time("save", true, |b| b.act(Save));
            b.keys("backspace");
            b.settle(Instant::now());
            b.act(Save);
            b.time("save checkpoint dialog", false, |b| b.act(SaveCheckpoint));
            b.keys("escape");
        }
        let out = b.cx.read(|cx| b.doc.read(cx).root.clone());
        b.time("export PDF (handler)", false, |b| {
            let doc = b.doc.clone();
            doc.update(&mut b.cx, |d, cx| d.export(Some(out.clone()), cx));
        });
        // the save panel's answer
        let to = out.join("main.pdf");
        b.cx.simulate_new_path_selection(|_| Some(to.clone()));
        b.cx.run_until_parked();
        let t = Instant::now();
        while !to.exists()
            || b.cx.read(|cx| b.doc.read(cx).exporting.is_some()) && t.elapsed().as_secs() < 90
        {
            b.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
            b.cx.executor().advance_clock(Duration::from_millis(10));
        }
        b.record("export PDF (done)", "settle", ms(t));
    }
    if b.wants("session") {
        b.place(false);
        let mut first = vec![];
        let mut last = vec![];
        const N: usize = 300;
        for i in 0..N {
            let t = Instant::now();
            b.cx.simulate_input("word ");
            if i % 20 == 19 {
                b.keys("enter");
            }
            b.cx.run_until_parked();
            if i < 20 {
                first.push(ms(t));
            } else if i >= N - 20 {
                last.push(ms(t));
            }
        }
        for v in first {
            b.record("long session: first 20 words typed", "ui", v);
        }
        for v in last {
            b.record("long session: last 20 of 300 words", "ui", v);
        }
        b.settle(Instant::now());
        for _ in 0..b.reps * 4 {
            b.time("long session: undo", false, |b| {
                let doc = b.doc.clone();
                doc.update_in(&mut b.cx, |d, w, cx| d.undo(w, cx));
            });
        }
        for _ in 0..b.reps * 4 {
            b.time("long session: redo", false, |b| {
                let doc = b.doc.clone();
                doc.update_in(&mut b.cx, |d, w, cx| d.redo(w, cx));
            });
        }
        let rss = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        let kib: f64 = String::from_utf8_lossy(&rss.stdout).trim().parse().unwrap();
        b.record("long session: resident memory", "MiB", kib / 1024.0);
    }
    b.cx.update(|window, _| window.remove_window());
    b.cx.run_until_parked();
    engine::stop_all();
}
