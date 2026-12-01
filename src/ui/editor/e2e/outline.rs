// The outline takes its numbers from the contents file of the last full run: `cargo test --release
// the_outline_follows_the_contents_page -- --ignored --nocapture`.
use super::{calm, open, scratch, wait};
use gpui_kit::TestAppContext;

// a heading listed in the contents with a number typed by hand, which the source alone does not give
const DOC: &str = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\section*{Premises}\n\\addcontentsline{toc}{section}{0\\hskip 1em\\relax Premises}\nText.\n\\section{Real}\nMore.\n\\end{document}\n";

#[gpui_kit::test]
#[ignore]
fn the_outline_follows_the_contents_page(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("outline-toc", DOC), "main.tex", 1);
    let numbers = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| {
            doc.read(cx)
                .outline
                .iter()
                .map(|h| h.number.clone())
                .collect::<Vec<_>>()
        })
    };
    calm(cx, &doc);
    // the contents file of the full run lists the first heading as 0; the source alone says none
    wait(cx, &doc, "the contents file's numbers", |d| {
        d.outline
            .first()
            .is_some_and(|h| h.number.as_deref() == Some("0"))
    });
    assert_eq!(numbers(cx), [Some("0".to_string()), Some("1".to_string())]);
    // a heading typed since keeps the number the source gives it, and the rest still follow the file
    doc.update(cx, |d, cx| {
        let end = d.source.find("More.").unwrap();
        d.replace(end..end, "\\subsection{New}\n", cx);
    });
    let n = numbers(cx);
    assert_eq!(n.len(), 3);
    assert_eq!(n[0].as_deref(), Some("0"));
}
