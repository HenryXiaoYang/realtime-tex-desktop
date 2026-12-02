// A comment typesets: `cargo test --release a_comment_typesets -- --ignored --nocapture`.
use super::{calm, open, scratch};
use gpui_kit::{TestAppContext, Window};

const DOC: &str = "\\documentclass{article}\n\\begin{document}\nOne two three.\n\\end{document}\n";

#[gpui_kit::test]
#[ignore]
fn a_comment_typesets(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("comment", DOC), "main.tex", 0);
    let at = cx.read(|cx| doc.read(cx).source.find("two").unwrap());
    doc.update_in(cx, |d: &mut super::Doc, window: &mut Window, cx| {
        d.set_caret(at, cx);
        d.insert_comment(window, cx);
    });
    cx.run_until_parked();
    doc.update_in(cx, |d, window, cx| {
        assert!(d.active.is_some(), "the box opens");
        d.leave(window, cx);
    });
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(src.contains("\\todo[inline]{}"), "{src}");
    assert!(src.contains("\\usepackage{todonotes}"), "{src}");
    // given a text, the pages come with the note in them
    doc.update(cx, |d, cx| {
        let i = d.source.find("\\todo[inline]{").unwrap() + "\\todo[inline]{".len();
        d.replace(i..i, "check this", cx);
    });
    calm(cx, &doc);
    let status = cx.read(|cx| doc.read(cx).status.clone());
    assert!(!status.contains("LaTeX"), "{status}");
    let page = cx.read(|cx| doc.read(cx).text_of_page(1).to_string());
    assert!(page.contains("check this"), "{page}");
}
