// The sidebar's page setup on a real document: `cargo test --release the_page_setup -- --ignored
// --nocapture`.
use super::{open, scratch, wait};
use gpui_kit::TestAppContext;

const DOC: &str = "\\documentclass[a4paper]{article}\n\\usepackage{amsmath}\n\\newcommand{\\R}{\\mathbb{R}}\n\\begin{document}\nHello $\\R$.\n\\end{document}\n";

#[gpui_kit::test]
#[ignore]
fn the_page_setup(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("page-setup", DOC), "main.tex", 0);
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    let status = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).status.clone());
    wait(cx, &doc, "the page typeset", |d| d.spans_pending == 0);
    // a package added and one removed; each typesets, one undo takes each back
    doc.update(cx, |d, cx| d.add_package("booktabs", cx));
    assert_eq!(
        cx.read(|cx| doc.read(cx).packages()),
        ["amsmath", "booktabs"]
    );
    doc.update(cx, |d, cx| d.remove_package("amsmath", cx));
    assert_eq!(cx.read(|cx| doc.read(cx).packages()), ["booktabs"]);
    assert!(src(cx).contains("\\newcommand{\\R}"), "macros stay");
    // margins and orientation through the document's fields
    doc.update(cx, |d, cx| {
        d.set_element_field("margin", "3cm", cx);
        d.set_element_field("top", "1in", cx);
        d.set_element_field("landscape", "true", cx);
    });
    wait(cx, &doc, "the page typeset", |d| d.spans_pending == 0);
    let s = src(cx);
    assert!(s.contains("[margin=3cm, top=1in]{geometry}"), "{s}");
    assert!(
        s.contains("\\documentclass[a4paper, landscape]{article}"),
        "{s}"
    );
    assert!(!status(cx).contains("LaTeX"), "{}", status(cx));
    for _ in 0..5 {
        doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    }
    assert_eq!(src(cx), DOC);
}

/// The preamble is edited in the Document panel, as text: what is typed goes into the source as
/// one undo step, what the controls (and undo) change shows in the editor again, and the pages
/// have no strip for it. `cargo test --release the_preamble_editor -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn the_preamble_editor(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler;
    let (doc, cx) = open(cx, scratch("preamble-editor", DOC), "main.tex", 0);
    let src = |cx: &mut gpui_kit::VisualTestContext| cx.read(|cx| doc.read(cx).source.clone());
    wait(cx, &doc, "the page typeset", |d| d.spans_pending == 0);
    let preamble =
        "\\documentclass[a4paper]{article}\n\\usepackage{amsmath}\n\\newcommand{\\R}{\\mathbb{R}}";
    let (editor, text) = cx.read(|cx| doc.read(cx).preamble_editor());
    assert_eq!(text.as_deref(), Some(preamble));
    // the first page has the desk's padding above it, and no strip
    let top = cx.read(|cx| doc.read(cx).page_y(1));
    assert_eq!(top, 32.0, "no preamble strip above page 1");
    // the panel gives the editor the preamble; a change typed in it goes into the source
    doc.update_in(cx, |_, window, cx| {
        editor.update(cx, |s, cx| s.set_value(preamble.to_string(), window, cx));
    });
    doc.update_in(cx, |_, window, cx| {
        editor.update(cx, |s, cx| {
            let end = s.value().len();
            s.replace_text_in_range(None, "", window, cx);
            s.set_selected_range(end..end, cx);
            s.replace_text_in_range(None, "\n\\newcommand{\\C}{\\mathbb{C}}", window, cx);
        });
    });
    cx.run_until_parked();
    let s = src(cx);
    assert!(
        s.contains(
            "\\newcommand{\\R}{\\mathbb{R}}\n\\newcommand{\\C}{\\mathbb{C}}\n\\begin{document}"
        ),
        "{s}"
    );
    wait(cx, &doc, "the page typeset", |d| d.spans_pending == 0);
    // a control changes the preamble: the editor's text follows when the panel gives it again
    doc.update(cx, |d, cx| d.set_element_field("landscape", "true", cx));
    let (_, text) = cx.read(|cx| doc.read(cx).preamble_editor());
    assert!(
        text.as_deref()
            .is_some_and(|t| t.contains("landscape") && t.contains("\\newcommand{\\C}")),
        "{text:?}"
    );
    // undo takes the changes back: the typed lines were one step, the control's another
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    assert_eq!(src(cx), DOC);
    // the source changes while the editor is typed in (a control that takes no focus, undo from
    // the menu): the editor takes it, so its next keystroke does not write the old preamble back
    doc.update_in(cx, |d, window, cx| {
        d.refresh_preamble_editor(window, cx);
        editor.update(cx, |s, cx| s.focus(window, cx));
    });
    doc.update(cx, |d, cx| d.set_element_field("landscape", "true", cx));
    doc.update_in(cx, |d, window, cx| d.refresh_preamble_editor(window, cx));
    doc.update_in(cx, |_, window, cx| {
        editor.update(cx, |s, cx| {
            let end = s.value().len();
            s.set_selected_range(end..end, cx);
            s.replace_text_in_range(None, "\n\\newcommand{\\N}{\\mathbb{N}}", window, cx);
        });
    });
    cx.run_until_parked();
    let s = src(cx);
    assert!(
        s.contains("landscape") && s.contains("\\newcommand{\\N}"),
        "{s}"
    );
}
