// A document with Windows line endings: paragraphs are still found and edited as such:
// `cargo test --release a_crlf_document_is_edited_like_any_other -- --ignored --nocapture`.
use super::{calm, open, scratch};
use gpui_kit::TestAppContext;

const DOC: &str = "\\documentclass{article}\r\n\\begin{document}\r\nFirst one.\r\n\r\nSecond one.\r\n\r\nThird one.\r\n\\end{document}\r\n";

#[gpui_kit::test]
#[ignore]
fn a_crlf_document_is_edited_like_any_other(cx: &mut TestAppContext) {
    let dir = scratch("crlf", DOC);
    let (doc, cx) = open(cx, dir.clone(), "main.tex", 1);
    // opened with Unix line endings, the file too (rtex counts what is on disk)
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(!src.contains('\r'), "{src:?}");
    assert_eq!(std::fs::read_to_string(dir.join("main.tex")).unwrap(), src);
    let shown: Vec<String> = cx.read(|cx| {
        let d = doc.read(cx);
        d.blocks
            .iter()
            .map(|b| format!("{:?}", &d.source[b.range.clone()]))
            .collect()
    });
    assert_eq!(shown.len(), 3, "three paragraphs");
    let at = cx.read(|cx| doc.read(cx).source.find("Second one.").unwrap()) + "Second one.".len();
    doc.update(cx, |d, cx| {
        d.set_caret(at, cx);
        d.enter(false, cx)
    });
    calm(cx, &doc);
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(!src.contains('\r'), "{src:?}");
    // what an Enter there does in any document: the paragraph ends and an empty one starts
    assert!(src.contains("Second one.\n\n\n\nThird one."), "{src:?}");
    assert_eq!(cx.read(|cx| doc.read(cx).blocks.len()), 3, "{src:?}");
}
