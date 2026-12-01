// The words on the pages are counted when a full run arrives: `cargo test --release
// the_words_are_counted -- --ignored --nocapture`.
use super::{calm, open, scratch};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::time::{Duration, Instant};

const DOC: &str = "\\documentclass{article}\n\\begin{document}\nOne two three.\n\nFour, five \\textbf{six}!\n\\end{document}\n";

/// Run until the count is `n`, moving the test clock on so the recount's pause passes.
fn counted(cx: &mut VisualTestContext, doc: &gpui_kit::Entity<super::Doc>, n: usize) {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        let now = cx.read(|cx| doc.read(cx).words);
        if now == n {
            return;
        }
        assert!(Instant::now() < until, "words: {now}, wanted {n}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[gpui_kit::test]
#[ignore]
fn the_words_are_counted(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("words", DOC), "main.tex", 1);
    calm(cx, &doc);
    counted(cx, &doc, 6);
    // a word more, counted once the full run has caught up
    doc.update(cx, |d, cx| {
        let end = d.source.find("three.").unwrap() + "three.".len();
        d.replace(end..end, " plus seven", cx);
    });
    counted(cx, &doc, 8);
}
