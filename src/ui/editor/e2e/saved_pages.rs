// A typeset document opened again: its saved pages until rtex's first layout, which replaces them.
use super::{Doc, calm, open, scratch, wait};
use crate::engine;
use crate::ui::editor::saved_pages::{DIR, Shown};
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
    assert!(cx.debug_bounds("saved-label").is_some());
    let page = cx.debug_bounds("saved-page-1").expect("the saved page");
    cx.simulate_click(page.center(), Modifiers::default());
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
    assert!(cx.debug_bounds("saved-label").is_none());
    assert!(cx.debug_bounds("saved-page-1").is_none());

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
    let _ = std::fs::remove_dir_all(&dir);
}
