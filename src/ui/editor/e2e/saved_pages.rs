// A typeset document opened again: its saved pages until rtex's first layout, which replaces them.
use super::{Doc, calm, open, scratch, wait};
use crate::engine;
use crate::ui::editor::saved_pages::{DIR, REFRESH_AFTER, Shown};
use crate::ui::editor::{PAGES_TOP, page_px};
use gpui_kit::{Modifiers, TestAppContext, Window};
use std::time::{Duration, Instant};

/// `cargo test --release reopening_shows_the_saved_pages -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn reopening_shows_the_saved_pages(cx: &mut TestAppContext) {
    let tex = "\\documentclass{article}\n\\begin{document}\nOne.\n\\end{document}\n";
    let dir = scratch("saved", tex);
    let note = engine::build_dir(&dir, "main.tex")
        .join(DIR)
        .join("pages.json");
    let _ = std::fs::remove_file(&note);
    let (_, first) = open(cx, dir.clone(), "main.tex", 0);
    let until = Instant::now() + Duration::from_secs(30);
    while !note.is_file() {
        first.run_until_parked();
        assert!(Instant::now() < until, "the layout was not kept");
        std::thread::sleep(Duration::from_millis(20));
    }
    first.update(|window, _| window.remove_window());

    // opened again with an rtex that does not run, so the saved pages stay to be looked at
    engine::configure("/no/such/rtex", "/Library/TeX/texbin");
    let (doc, cx) = cx.add_window_view(|window: &mut Window, cx| {
        Doc::new(
            dir.clone(),
            "main.tex".into(),
            Default::default(),
            window,
            cx,
        )
    });
    // a window the page fits in, so the click below lands on it
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1000.0), gpui_kit::px(800.0)));
    wait(cx, &doc, "the saved pages", |d| d.saved.is_some());
    // pictures wait for a new zoom to settle, on a timer the test's clock does not run
    std::thread::sleep(Duration::from_millis(200));
    doc.update(cx, |_, cx| cx.notify());
    wait(cx, &doc, "the saved pages drawn", |d| !d.images.is_empty());
    cx.read(|cx| {
        let d = doc.read(cx);
        assert!(d.preview.pages.is_empty(), "the live preview is left empty");
        assert_eq!(d.shown(), Shown::Failed);
        assert_eq!(d.status_position(), (1, 1));
    });
    // (a release build records no element bounds: `debug_bounds` is None there, so the first
    // page's middle is worked out from the layout: the column is centred, the page at its top)
    let width = cx.update(|window, _| f32::from(window.viewport_size().width));
    let on_page = cx.read(|cx| {
        let d = doc.read(cx);
        let (_, h) = d.saved_up().expect("the saved pages are up").sizes()[0];
        let page_h = page_px(h, d.zoom);
        assert!(page_h > 80.0, "the page is {page_h}px tall");
        let column = width.max(d.column_min_width());
        gpui_kit::point(gpui_kit::px(column / 2.0), gpui_kit::px(PAGES_TOP + 40.0))
    });
    cx.simulate_click(on_page, Modifiers::default());
    cx.simulate_keystrokes("x");
    cx.run_until_parked();
    cx.read(|cx| {
        let d = doc.read(cx);
        assert_eq!(d.source, tex, "nothing is edited on a saved page");
        assert!(d.active.is_none() && d.caret.is_none() && d.selected.is_none());
    });

    engine::configure("", "/Library/TeX/texbin");
    doc.update_in(cx, |d, window, cx| d.restart_engine(window, cx));
    wait(cx, &doc, "the live pages", |d| {
        !d.preview.pages.is_empty() && d.saved.is_none()
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let d = doc.read(cx);
        assert_eq!(d.shown(), Shown::Live);
        assert!(d.shown().label().is_none(), "no label over the live pages");
        assert!(d.saved_up().is_none());
    });

    // a full run that has an edit replaces the copy (one that only the fast path has seen does not)
    calm(cx, &doc);
    let kept = std::fs::read(&note).unwrap();
    doc.update_in(cx, |d, window, cx| {
        let at = d.source.find("One.").unwrap();
        d.replace(at..at + 4, "Two.", cx);
        d.recompile(window, cx);
    });
    let until = Instant::now() + Duration::from_secs(30);
    while std::fs::read(&note).ok().is_none_or(|now| now == kept) {
        cx.run_until_parked();
        assert!(Instant::now() < until, "the newer layout was not kept");
        std::thread::sleep(Duration::from_millis(20));
    }

    // an edit only the fast path took: rtex sends no full layout of its own, so once typing
    // pauses one is asked for, and kept
    calm(cx, &doc);
    let kept = std::fs::read(&note).unwrap();
    doc.update(cx, |d, cx| {
        let at = d.source.find("Two.").unwrap();
        d.replace(at..at + 4, "Three.", cx);
    });
    calm(cx, &doc);
    assert_eq!(
        std::fs::read(&note).unwrap(),
        kept,
        "not before typing pauses"
    );
    cx.executor().advance_clock(REFRESH_AFTER);
    let until = Instant::now() + Duration::from_secs(30);
    while std::fs::read(&note).ok().is_none_or(|now| now == kept) {
        cx.run_until_parked();
        assert!(
            Instant::now() < until,
            "the copy was not brought up to date"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let (source, now) = cx.read(|cx| {
        let d = doc.read(cx);
        (d.source.clone(), d.kept_revision)
    });
    assert_eq!(
        now,
        cx.read(|cx| Some(doc.read(cx).expected_revision())),
        "the layout kept has the last edit"
    );
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&note).unwrap()).unwrap();
    let r = crate::ui::editor::saved_pages::record(&dir, "main.tex", &source);
    assert_eq!(saved, serde_json::to_value(r).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A tab restored in the background shows its saved pages once it is shown, as opening it does.
#[gpui_kit::test]
#[ignore]
fn a_restored_tab_shows_its_saved_pages(cx: &mut TestAppContext) {
    let tex = "\\documentclass{article}\n\\begin{document}\nOne.\n\\end{document}\n";
    let dir = scratch("saved-restored", tex);
    let note = engine::build_dir(&dir, "main.tex")
        .join(DIR)
        .join("pages.json");
    let _ = std::fs::remove_file(&note);
    let (doc, first) = open(cx, dir.clone(), "main.tex", 0);
    wait(first, &doc, "the layout kept", |_| note.is_file());
    first.update(|window, _| window.remove_window());
    // an rtex that does not run, so the saved pages stay to be looked at
    engine::configure("/no/such/rtex", "/Library/TeX/texbin");
    let (doc, cx) = cx.add_window_view(|window: &mut Window, cx| {
        Doc::load(
            dir.clone(),
            "main.tex".into(),
            Default::default(),
            true,
            window,
            cx,
        )
    });
    wait(cx, &doc, "the saved pages", |d| d.saved_up().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
