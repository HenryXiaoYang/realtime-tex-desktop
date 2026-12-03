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
