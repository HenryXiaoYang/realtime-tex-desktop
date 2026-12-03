// Files as they come: a document with Windows line endings, a chapter naming its document:
// `cargo test --release a_crlf_document -- --ignored --nocapture` (or `a_chapter_is_typeset`).
use super::{PNG, calm, open, scratch};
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

/// A chapter of the second of two documents names it in a `% !TEX root` comment: it is typeset
/// through that one (the first would not bring it in).
#[gpui_kit::test]
#[ignore]
fn a_chapter_is_typeset_through_the_document_its_root_comment_names(cx: &mut TestAppContext) {
    let dir = scratch(
        "tex-root",
        "\\documentclass{article}\n\\begin{document}\nPaper only.\n\\end{document}\n",
    );
    std::fs::rename(dir.join("main.tex"), dir.join("paper.tex")).unwrap();
    std::fs::write(
        dir.join("slides.tex"),
        "\\documentclass{article}\n\\begin{document}\n\\input{chapters/one}\n\\end{document}\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("chapters")).unwrap();
    std::fs::write(
        dir.join("chapters/one.tex"),
        "% !TEX root = ../slides.tex\nChapter words here.\n",
    )
    .unwrap();
    let (doc, cx) = open(cx, dir, "chapters/one.tex", 0);
    calm(cx, &doc);
    let page = cx.read(|cx| doc.read(cx).text_of_page(1).to_string());
    assert!(page.contains("Chapter words here."), "{page}");
    assert!(!page.contains("Paper only."), "{page}");
}

/// A picture put into a chapter is saved where the main document's paths start from, and
/// typesets: LaTeX looks for `figures/x.png` beside main.tex, not beside chapters/c.tex.
#[gpui_kit::test]
#[ignore]
fn a_picture_and_a_citation_in_a_chapter_go_by_the_main_document(cx: &mut TestAppContext) {
    let dir = scratch(
        "chapter-pic",
        "\\documentclass{article}\n\\begin{document}\n\\section{Top}\\label{sec:top}\n\\label{fig:rtd-chapter-pic}\n\\input{chapters/c}\n\\bibliography{refs}\n\\end{document}\n",
    );
    std::fs::write(
        dir.join("refs.bib"),
        "@book{knuth84,\n  title = {The TeXbook},\n  author = {Knuth},\n  year = {1984}\n}\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("chapters")).unwrap();
    std::fs::write(dir.join("chapters/c.tex"), "Chapter words here.\n").unwrap();
    let (doc, cx) = open(cx, dir.clone(), "chapters/c.tex", 0);
    let pic = std::env::temp_dir().join("rtd chapter pic.png");
    std::fs::write(&pic, PNG).unwrap();
    doc.update(cx, |d, cx| {
        d.set_caret(8, cx);
        d.insert_pictures(std::slice::from_ref(&pic), cx);
    });
    // the bibliography is the main document's, not found in the chapter or its folder
    let keys: Vec<String> = cx.read(|cx| {
        doc.read(cx)
            .bib_entries()
            .into_iter()
            .map(|e| e.key)
            .collect()
    });
    assert_eq!(keys, ["knuth84"]);
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(src.contains("{figures/rtd-chapter-pic.png}"), "{src}");
    // the main file has that label already: the figure's is another, and the cross-reference
    // list is of both files
    assert!(src.contains("\\label{fig:rtd-chapter-pic-2}"), "{src}");
    let keys: Vec<String> =
        cx.read(|cx| doc.read(cx).labels().into_iter().map(|l| l.key).collect());
    assert_eq!(
        keys,
        ["sec:top", "fig:rtd-chapter-pic", "fig:rtd-chapter-pic-2"]
    );
    assert!(dir.join("figures/rtd-chapter-pic.png").exists());
    assert!(!dir.join("chapters/figures").exists());
    calm(cx, &doc);
    let problems = cx.read(|cx| format!("{:?}", doc.read(cx).problems));
    assert!(!problems.contains("not found"), "{problems}");
    let _ = std::fs::remove_file(pic);
}
