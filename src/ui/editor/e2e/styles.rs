// A text style is defined in the preamble and applied to text, and typesets: `cargo test --release
// a_style_is_defined_and_applied -- --ignored --nocapture`.
use super::{calm, open, scratch};
use crate::ui::editor::FormatOp;
use gpui_kit::TestAppContext;

const DOC: &str = "\\documentclass{article}\n\\begin{document}\nOne two three.\n\\end{document}\n";

#[gpui_kit::test]
#[ignore]
fn a_style_is_defined_and_applied(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("styles", DOC), "main.tex", 0);
    // a LaTeX command's name is refused; a free one is taken
    let (bad, good) = cx.read(|cx| {
        let d = doc.read(cx);
        (
            d.style_name_problem("emph"),
            d.style_name_problem("keyterm"),
        )
    });
    assert!(bad.is_some() && good.is_none(), "{bad:?} {good:?}");
    assert!(doc.update(cx, |d, cx| d.define_style(
        "keyterm",
        &["bold", "italic"],
        cx
    )));
    assert_eq!(
        cx.read(|cx| doc.read(cx).styles()),
        vec![("keyterm".to_string(), "\\textbf{\\textit{#1}}".to_string())]
    );
    // applied to a selected word
    let at = cx.read(|cx| doc.read(cx).source.find("two").unwrap());
    doc.update_in(cx, |d, window, cx| {
        d.set_caret(at + 1, cx);
        d.format(FormatOp::Inline("keyterm"), window, cx);
    });
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(src.contains("\\keyterm{two}"), "{src}");
    calm(cx, &doc);
    let status = cx.read(|cx| doc.read(cx).status.clone());
    assert!(!status.contains("LaTeX"), "{status}");
    let page = cx.read(|cx| doc.read(cx).text_of_page(1).to_string());
    assert!(page.contains("One two three."), "{page}");
    // the name is taken now
    assert!(
        cx.read(|cx| doc.read(cx).style_name_problem("keyterm"))
            .is_some()
    );
}
