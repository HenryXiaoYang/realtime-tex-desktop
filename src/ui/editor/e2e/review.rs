// Tracked changes: marked text typesets with the `changes` package, and accepting or rejecting
// all leaves plain text: `cargo test --release changes_are_marked_and_resolved -- --ignored
// --nocapture`.
use super::{calm, open, scratch};
use crate::ui::editor::FormatOp;
use gpui_kit::TestAppContext;

const DOC: &str = "\\documentclass{article}\n\\usepackage{comment}\n\\begin{document}\nOne two three.\n\\end{document}\n";

#[gpui_kit::test]
#[ignore]
fn changes_are_marked_and_resolved(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("review", DOC), "main.tex", 0);
    let at = cx.read(|cx| doc.read(cx).source.find("two").unwrap());
    doc.update_in(cx, |d, window, cx| {
        d.set_caret(at + 1, cx);
        d.format(FormatOp::Inline("added"), window, cx);
    });
    let at = cx.read(|cx| doc.read(cx).source.find("three").unwrap());
    doc.update_in(cx, |d, window, cx| {
        d.set_caret(at + 1, cx);
        d.format(FormatOp::Inline("deleted"), window, cx);
    });
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(src.contains("\\added{two}"), "{src}");
    assert!(src.contains("\\deleted{three}"), "{src}");
    assert!(src.contains("{changes}"), "{src}");
    assert_eq!(cx.read(|cx| doc.read(cx).marked_changes()), 2);
    calm(cx, &doc);
    let status = cx.read(|cx| doc.read(cx).status.clone());
    assert!(!status.contains("LaTeX"), "{status}");
    let page = cx.read(|cx| doc.read(cx).text_of_page(1).to_string());
    assert!(page.contains("two") && page.contains("three"), "{page}");
    // accepting keeps the added word and drops the deleted one
    assert!(doc.update(cx, |d, cx| d.resolve_changes(true, cx)));
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(src.contains("One two ."), "{src}");
    assert!(
        !src.contains("\\added") && !src.contains("\\deleted"),
        "{src}"
    );
    assert_eq!(cx.read(|cx| doc.read(cx).marked_changes()), 0);
    // undo brings the marks back, and rejecting keeps the deleted word instead
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    assert_eq!(cx.read(|cx| doc.read(cx).marked_changes()), 2);
    assert!(doc.update(cx, |d, cx| d.resolve_changes(false, cx)));
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(src.contains("One three."), "{src}");
    calm(cx, &doc);
    let page = cx.read(|cx| doc.read(cx).text_of_page(1).to_string());
    assert!(page.contains("three") && !page.contains("two"), "{page}");
}

#[gpui_kit::test]
#[ignore]
fn reviewer_ids_typeset_and_one_decision_undoes(cx: &mut TestAppContext) {
    use crate::document::review;
    let (doc, cx) = open(cx, scratch("individual-review", DOC), "main.tex", 0);
    doc.update_in(cx, |d, w, cx| {
        for (word, cmd) in [("two", "added"), ("three", "deleted")] {
            d.set_caret(d.source.find(word).unwrap() + 1, cx);
            d.format_with_author(FormatOp::Inline(cmd), "Lin", w, cx);
        }
        assert_eq!(d.source.matches(r"\definechangesauthor{Lin}").count(), 1);
        assert_eq!(review::changes(&d.source).len(), 2);
        d.recompile(w, cx);
    });
    calm(cx, &doc);
    doc.update_in(cx, |d, w, cx| {
        assert!(!d.status.contains("LaTeX"), "{} {:?}", d.status, d.problems);
        let src = d.source.clone();
        let m = &review::changes(&src)[0];
        assert_eq!(m.author, "Lin");
        let after = review::resolve_one(&src, m.at, true).unwrap();
        d.review_edit(&src, &after, w, cx);
        assert_eq!(review::changes(&d.source).len(), 1);
        assert!(d.source.contains(r"\deleted[id=Lin]{three}"));
        d.review_edit(&src, "stale", w, cx);
        assert_eq!(d.source, after);
        d.undo(w, cx);
        assert_eq!(d.source, src);
    });
}

#[gpui_kit::test]
#[ignore]
fn track_visual_typing(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("tracking", DOC), "main.tex", 0);
    doc.update_in(cx, |d, w, c| {
        d.toggle_tracking("Alex", w, c);
        let at = d.source.find("two").unwrap();
        d.set_caret(at, c);
        d.type_text("a", false, c);
        d.type_text("b", false, c);
        assert!(d.source.contains("\\added[id=Alex]{ab}two"), "{}", d.source);
        assert!(
            crate::document::review::resolve(&d.source, false)
                .unwrap()
                .contains("One two three")
        );
    });
    calm(cx, &doc);
}

#[gpui_kit::test]
#[ignore]
fn chapter_round_trip(cx: &mut TestAppContext) {
    let dir = scratch(
        "chapter",
        "\\documentclass{article}\n\\begin{document}\n\\input{part}\n\\newpage\nOther page.\n\\end{document}\n",
    );
    std::fs::write(dir.join("part.tex"), "One two three.\n").unwrap();
    let (doc, cx) = open(cx, dir, "part.tex", 0);
    for pages in [1, 2] {
        doc.update_in(cx, |d, w, c| d.toggle_chapter(w, c));
        super::wait(cx, &doc, "chapter preview", |d| {
            d.preview.pages.len() == pages && !d.blocks.is_empty()
        });
        calm(cx, &doc);
        assert_eq!(cx.read(|c| doc.read(c).preview.pages.len()), pages);
    }
}

/// A deletion Track Changes refuses (the selection holds markup) stops what was to replace it.
#[gpui_kit::test]
#[ignore]
fn track_visual_typing_refused_changes_nothing(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler;
    let tex = DOC.replace("One two three.", "One \\textbf{two} three.");
    let (doc, cx) = open(cx, scratch("tracking-refused", &tex), "main.tex", 0);
    doc.update_in(cx, |d, w, c| d.toggle_tracking("Alex", w, c));
    calm(cx, &doc);
    for key in ["enter", "shift-enter", "\\", "$"] {
        doc.update_in(cx, |d, w, c| {
            let before = d.source.clone();
            d.status.clear();
            d.set_caret(before.find("three").unwrap(), c);
            d.caret.as_mut().unwrap().anchor = before.find("One");
            let steps = d.source.steps().len();
            match key {
                "enter" => d.enter(false, c),
                "shift-enter" => d.enter(true, c),
                text => d.replace_text_in_range(None, text, w, c),
            }
            assert!(d.status.contains("Track Changes"), "{key}: {}", d.status);
            assert_eq!(d.source, before, "{key}");
            assert_eq!(d.source.steps().len(), steps, "{key}");
            assert!(d.active.is_none(), "{key} opened a box");
        });
    }
}
