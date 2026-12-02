// Misspelled words are found once the pages are in, with the system's checker: `cargo test
// --release misspelled_words_are_found -- --ignored --nocapture`.
use super::{calm, open, scratch};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::time::{Duration, Instant};

const DOC: &str = "\\documentclass{article}\n\\begin{document}\nOne wrold of \\emph{texxt} and LaTeX.\n\\end{document}\n";

/// Run until the misspelled words are `want`, moving the test clock on past the check's pause.
fn found(cx: &mut VisualTestContext, doc: &gpui_kit::Entity<super::Doc>, want: &[&str]) {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        cx.executor().advance_clock(Duration::from_millis(1000));
        cx.run_until_parked();
        let now = cx.read(|cx| {
            let d = doc.read(cx);
            (d.spelling.of == d.source).then(|| {
                d.spelling
                    .found
                    .iter()
                    .map(|f| f.1.clone())
                    .collect::<Vec<_>>()
            })
        });
        if now.as_deref() == Some(&want.iter().map(|w| w.to_string()).collect::<Vec<_>>()[..]) {
            return;
        }
        assert!(Instant::now() < until, "found {now:?}, wanted {want:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[gpui_kit::test]
#[ignore]
fn misspelled_words_are_found(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("spell", DOC), "main.tex", 0);
    calm(cx, &doc);
    found(cx, &doc, &["wrold", "texxt"]);
    // the guesses include the right word
    let guesses = super::super::spell::suggestions("wrold");
    assert!(guesses.iter().any(|g| g == "world"), "{guesses:?}");
    // the next misspelled word is selected, and the one after it, and round again
    for want in ["wrold", "texxt", "wrold"] {
        doc.update(cx, |d, cx| d.next_misspelling(cx));
        let sel = cx.read(|cx| {
            let d = doc.read(cx);
            let c = d.caret.as_ref().unwrap();
            let (a, b) = (c.anchor.unwrap_or(c.off), c.off);
            d.source[a.min(b)..a.max(b)].to_string()
        });
        assert!(sel.contains(want), "{sel:?} for {want}");
    }
    // a corrected word is no longer flagged
    doc.update(cx, |d, cx| {
        let at = d.source.find("wrold").unwrap();
        d.replace(at..at + 5, "world", cx);
    });
    calm(cx, &doc);
    found(cx, &doc, &["texxt"]);
    // left alone, it goes
    doc.update(cx, |d, cx| d.ignore_word("texxt", cx));
    found(cx, &doc, &[]);
}
