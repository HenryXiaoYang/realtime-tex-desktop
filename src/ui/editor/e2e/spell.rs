// Misspelled words are found once the pages are in, with the system's checker: `cargo test
// --release misspelled_words_are_found -- --ignored --nocapture`.
use super::{calm, open, scratch};
use crate::ui::settings::AppSettings;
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
            (d.source == d.spelling.of).then(|| {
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
    let guesses = super::super::spell::suggestions("wrold", Some("en_US"));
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
    // a right-click on a word finds it, wherever it is in its block; one on another does not
    let boxes = |cx: &mut VisualTestContext, word: &str| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let at = d.source.find(word).unwrap();
            let [l, t, r, b] = d.boxes_over(1, at..at + word.len(), true)[0];
            let under = d.misspelled_under(1, (l + r) / 2.0, (t + b) / 2.0);
            under.and_then(|o| d.misspelled_at(o)).map(|w| w.1)
        })
    };
    assert_eq!(boxes(cx, "texxt").as_deref(), Some("texxt"));
    assert_eq!(boxes(cx, "wrold").as_deref(), Some("wrold"));
    assert_eq!(boxes(cx, "One"), None);
    // a right-click on one selects it and has the guesses; the one chosen is one undo step
    let at = cx.read(|cx| {
        let d = doc.read(cx);
        let at = d.source.find("wrold").unwrap();
        let [l, t, r, b] = d.boxes_over(1, at..at + 5, true)[0];
        super::menu::on_page(d, (l + r) / 2.0, (t + b) / 2.0)
    });
    let rows = super::menu::right_click(cx, &doc, at);
    assert!(
        rows.ends_with(" | Add to Dictionary | - | Cut | Copy | Paste | - | More >"),
        "{rows}"
    );
    doc.update_in(cx, |d, window, cx| {
        let r = d.selection_range().unwrap();
        assert_eq!(&d.source[r], "wrold");
        d.choose(&["world"], window, cx);
        assert_eq!(d.source, DOC.replace("wrold", "world"));
        d.undo(window, cx);
        assert_eq!(d.source, DOC);
    });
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
    // and stays so when the checking is turned off and on
    for on in [false, true] {
        cx.update(|_, cx| AppSettings::set(cx, |s| s.spell_check = on));
        doc.update(cx, |d, cx| d.spell_changed(cx));
    }
    found(cx, &doc, &[]);
}

/// What has no source of its own (a formula's signs, a reference, a footnote's mark) beside a
/// flagged word is not underlined with it: only the word's own glyphs are. `cargo test --release
/// only_the_word -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn only_the_word_is_underlined(cx: &mut TestAppContext) {
    let tex = "\\documentclass{article}\n\\begin{document}\nSee \\ref{a}\\kern0pt wrold\\footnotemark{} more.\n\\end{document}\n";
    let (doc, cx) = open(cx, scratch("spell-own", tex), "main.tex", 0);
    cx.read(|cx| {
        let d = doc.read(cx);
        let at = d.source.find("wrold").unwrap();
        let width = |own| -> f64 {
            let boxes = d.boxes_over(1, at..at + 5, own);
            boxes.iter().map(|r| r[2] - r[0]).sum()
        };
        // (a selection there takes them in)
        assert!(width(true) > 0.0 && width(true) < 0.8 * width(false));
        // which is what the underlines are drawn with
        assert_eq!(
            d.underlines(1, at..at + 5, gpui_kit::red()).len(),
            d.boxes_over(1, at..at + 5, true).len()
        );
    });
}
