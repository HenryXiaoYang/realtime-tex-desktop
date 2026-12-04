// What a change LaTeX cannot typeset shows: `cargo test --release a_failed_typeset_names_the_error
// -- --ignored --nocapture`.
use super::{calm, open, scratch, wait};
use gpui_kit::TestAppContext;

const DOC: &str = "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n";

#[gpui_kit::test]
#[ignore]
fn a_failed_typeset_names_the_error(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("typeset-fails", DOC), "main.tex", 0);
    calm(cx, &doc);
    assert!(cx.read(|cx| doc.read(cx).first_error()).is_none());
    // a package that is not there: no PDF at all, so the pages stay as they were
    doc.update(cx, |d, cx| {
        let at = d.source.find('\n').unwrap() + 1;
        d.replace(at..at, "\\usepackage{nosuchpackage}\n", cx);
    });
    wait(cx, &doc, "the error named", |d| d.first_error().is_some());
    let why = cx.read(|cx| doc.read(cx).first_error()).unwrap();
    assert!(why.contains("nosuchpackage"), "{why}");
    assert!(why.len() < 200 && !why.contains('\n'), "{why}");
    // taken out again, the pages typeset again
    assert!(cx.read(|cx| doc.read(cx).typeset_failed));
    doc.update(cx, |d, cx| {
        let from = d.source.find("\\usepackage{nosuchpackage}\n").unwrap();
        d.replace(from..from + "\\usepackage{nosuchpackage}\n".len(), "", cx);
    });
    wait(cx, &doc, "the pages typeset again", |d| {
        !d.typeset_failed && !d.compiling
    });
}
