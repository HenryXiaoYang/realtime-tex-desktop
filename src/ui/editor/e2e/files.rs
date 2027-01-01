// Files as they come: a document with Windows line endings, a chapter naming its document:
// `cargo test --release a_crlf_document -- --ignored --nocapture` (or `a_chapter_is_typeset`).
use super::{PNG, calm, open, scratch};
use gpui_kit::{EntityInputHandler, TestAppContext};

const DOC: &str = "\\documentclass{article}\r\n\\begin{document}\r\nFirst one.\r\n\r\nSecond one.\r\n\r\nThird one.\r\n\\end{document}\r\n";

#[gpui_kit::test]
#[ignore]
fn a_crlf_document_is_edited_like_any_other(cx: &mut TestAppContext) {
    let dir = scratch("crlf", DOC);
    let (doc, cx) = open(cx, dir.clone(), "main.tex", 1);
    // opened with Unix line endings, the file left as it was
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(!src.contains('\r'), "{src:?}");
    let on_disk = || std::fs::read_to_string(dir.join("main.tex")).unwrap();
    assert_eq!(on_disk(), DOC);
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
    // saved with its own line endings, and typeset again from what is open here
    doc.update(cx, |d, cx| d.save(cx));
    assert_eq!(on_disk(), src.replace('\n', "\r\n"));
    doc.update_in(cx, |d, window, cx| d.recompile(window, cx));
    calm(cx, &doc);
    let page = cx.read(|cx| doc.read(cx).text_of_page(1).to_string());
    assert!(page.contains("Third one."), "{page}");
    // and through an rtex started on the saved file
    doc.update_in(cx, |d, window, cx| d.restart_engine(window, cx));
    calm(cx, &doc);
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
            .files(cx)
            .bib_entries()
            .into_iter()
            .map(|e| e.key)
            .collect()
    });
    assert_eq!(keys, ["knuth84"]);
    let src = cx.read(|cx| doc.read(cx).source.clone());
    let picture = super::super::inserting::absolute_picture_path(
        &dir.join("figures/rtd-chapter-pic.png")
            .canonicalize()
            .unwrap(),
    )
    .unwrap();
    assert!(src.contains(&format!("{{{picture}}}")), "{src}");
    // the main file has that label already: the figure's is another, and the cross-reference
    // list is of both files
    assert!(src.contains("\\label{fig:rtd-chapter-pic-2}"), "{src}");
    let keys: Vec<String> =
        cx.read(|cx| doc.read(cx).labels(cx).into_iter().map(|l| l.key).collect());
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

/// Imported images use absolute paths, including in a nested, Unicode project folder.
#[gpui_kit::test]
#[ignore]
fn imported_picture_uses_an_absolute_path_and_typesets(cx: &mut TestAppContext) {
    let dir = scratch(
        "absolute-picture",
        "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nBefore.\n\\end{document}\n",
    );
    let project = dir.join("资料 4.5");
    let photos = project.join("4.5照片");
    std::fs::create_dir_all(&photos).unwrap();
    std::fs::rename(dir.join("main.tex"), project.join("main.tex")).unwrap();
    let file = photos.join("20250405212319.png");
    std::fs::write(&file, PNG).unwrap();
    let (doc, cx) = open(cx, project, "main.tex", 0);
    doc.update(cx, |d, cx| {
        let at = d.source.find("Before.").unwrap();
        d.set_caret(at, cx);
        d.insert_pictures(std::slice::from_ref(&file), cx);
    });
    let expected =
        super::super::inserting::absolute_picture_path(&file.canonicalize().unwrap()).unwrap();
    let source = cx.read(|c| doc.read(c).source.clone());
    assert!(source.contains(&format!("{{{expected}}}")), "{source}");
    calm(cx, &doc);
    cx.read(|c| {
        let d = doc.read(c);
        assert!(!d.status.contains("LaTeX"), "{}", d.status);
        assert!(!d.log.contains("not found"), "{}", d.log);
        assert!(!format!("{:?}", d.problems).contains("not found"));
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// TeX converts ^^ escapes before it looks up a filename. Import a safe copy instead.
#[gpui_kit::test]
#[ignore]
fn imported_picture_with_tex_escape_uses_a_safe_copy(cx: &mut TestAppContext) {
    let dir = scratch(
        "escaped-picture",
        "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nBefore.\n\\end{document}\n",
    );
    let file = dir.join("pic^^61a.png");
    std::fs::write(&file, PNG).unwrap();
    let (doc, cx) = open(cx, dir.clone(), "main.tex", 0);
    doc.update(cx, |d, cx| {
        d.set_caret(d.source.find("Before.").unwrap(), cx);
        d.insert_pictures(std::slice::from_ref(&file), cx);
        assert!(d.source.contains("/figures/pic--61a.png}"), "{}", d.source);
        assert!(!d.source.contains("^^"));
    });
    calm(cx, &doc);
    cx.read(|c| {
        let d = doc.read(c);
        assert!(!d.status.contains("LaTeX"), "{}", d.status);
        assert!(!d.log.contains("not found"), "{}", d.log);
    });
    assert_eq!(std::fs::read(&file).unwrap(), PNG);
    assert_eq!(
        std::fs::read(dir.join("figures/pic--61a.png")).unwrap(),
        PNG
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Existing relative image references resolve from a nested main document's folder.
#[gpui_kit::test]
#[ignore]
fn relative_picture_by_nested_main_typesets(cx: &mut TestAppContext) {
    let root = scratch("relative-picture", "unused");
    let nested = root.join("书稿 4.5");
    let images = nested.join("4.5照片");
    std::fs::create_dir_all(&images).unwrap();
    std::fs::write(images.join("20250405212319.png"), PNG).unwrap();
    std::fs::write(
        nested.join("main.tex"),
        "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nBefore.\n\\includegraphics{4.5照片/20250405212319.png}\n\\end{document}\n",
    )
    .unwrap();
    let (doc, cx) = open(cx, root.clone(), "书稿 4.5/main.tex", 0);
    doc.update_in(cx, |d, w, c| d.recompile(w, c));
    calm(cx, &doc);
    cx.read(|c| {
        let d = doc.read(c);
        assert!(!d.status.contains("LaTeX"), "{}", d.status);
        assert!(!d.log.contains("not found"), "{}", d.log);
        assert!(!format!("{:?}", d.problems).contains("not found"));
    });
    let _ = std::fs::remove_dir_all(root);
}

/// Typing Chinese, an accent and an emoji, then moving over and deleting them: the caret always
/// on a character boundary of the source, whatever the width of the characters.
#[gpui_kit::test]
#[ignore]
fn wide_characters_are_typed_moved_over_and_deleted(cx: &mut TestAppContext) {
    // ctex brings a Chinese font (the ones TeX Live ships); none has the emoji, which LaTeX leaves out
    let tex = "\\documentclass[fontset=fandol]{ctexart}\n\\begin{document}\nHello world.\n\\end{document}\n";
    let (doc, cx) = open(cx, scratch("wide", tex), "main.tex", 0);
    let at = cx.read(|cx| doc.read(cx).source.find("Hello").unwrap()) + "Hello".len();
    doc.update(cx, |d, cx| d.set_caret(at, cx));
    // an input method's word, a character at a time, an accent and an emoji
    for piece in ["你", "好", "世", "界", "é", "😀", "𝒳"] {
        doc.update_in(cx, |d, window, cx| {
            d.replace_text_in_range(None, piece, window, cx)
        });
        let (src, caret) = cx.read(|cx| {
            let d = doc.read(cx);
            (d.source.clone(), d.caret.as_ref().map(|c| c.off))
        });
        assert!(src.is_char_boundary(caret.unwrap()), "{piece}: {caret:?}");
    }
    assert!(cx.read(|cx| doc.read(cx).source.contains("Hello你好世界é😀𝒳 world.")));
    // Backspace takes the last two off whole: no half a character is left
    for gone in ["𝒳", "😀"] {
        doc.update(cx, |d, cx| d.delete(true, cx));
        let src = cx.read(|cx| doc.read(cx).source.clone());
        assert!(!src.contains(gone), "{gone} still there: {src:?}");
        assert!(src.contains("Hello你好世界é"), "{src:?}");
    }
    // the pages catch up; the caret goes left over each character, one a step
    calm(cx, &doc);
    for back in ["é", "界", "世", "好", "你"] {
        doc.update(cx, |d, cx| d.move_h(-1, cx));
        let (src, off) = cx.read(|cx| {
            let d = doc.read(cx);
            (d.source.clone(), d.caret.as_ref().unwrap().off)
        });
        assert!(src.is_char_boundary(off), "left over {back}: {off}");
        assert!(
            src[off..].starts_with(back),
            "left over {back}: {:?}",
            &src[off..]
        );
    }
    // right again over two
    for over in ["你", "好"] {
        let before = cx.read(|cx| doc.read(cx).caret.as_ref().unwrap().off);
        doc.update(cx, |d, cx| d.move_h(1, cx));
        let after = cx.read(|cx| doc.read(cx).caret.as_ref().unwrap().off);
        assert_eq!(after - before, over.len(), "right over {over}");
    }
    // Delete takes the character after the caret, Backspace the one before it
    doc.update(cx, |d, cx| d.delete(false, cx));
    assert!(cx.read(|cx| doc.read(cx).source.contains("Hello你好界é world.")));
    doc.update(cx, |d, cx| d.delete(true, cx));
    assert!(cx.read(|cx| doc.read(cx).source.contains("Hello你界é world.")));
    calm(cx, &doc);
    let src = cx.read(|cx| doc.read(cx).source.clone());
    assert!(src.is_char_boundary(cx.read(|cx| doc.read(cx).caret.as_ref().unwrap().off)));
}

/// A chapter's outline has the numbers LaTeX printed for it in the whole document: its first
/// section is the second one of the document, as the main file's contents list says.
#[gpui_kit::test]
#[ignore]
fn a_chapters_outline_is_numbered_as_the_whole_document_is(cx: &mut TestAppContext) {
    let dir = scratch(
        "chapter-toc",
        "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\section{One}\nA.\n\\input{chapters/c}\n\\end{document}\n",
    );
    std::fs::create_dir_all(dir.join("chapters")).unwrap();
    std::fs::write(dir.join("chapters/c.tex"), "\\section{Two}\nB.\n").unwrap();
    let (doc, cx) = open(cx, dir, "chapters/c.tex", 0);
    let numbers = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| {
            doc.read(cx)
                .outline
                .iter()
                .map(|h| h.number.clone())
                .collect::<Vec<_>>()
        })
    };
    // by its own text alone it would be the first
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while numbers(cx) != [Some("2".to_string())] {
        assert!(std::time::Instant::now() < until, "{:?}", numbers(cx));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(600));
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Backspace pressed right after Enter, before the new paragraph is drawn, joins the two
/// again: the words either side of the break stay apart.
#[gpui_kit::test]
#[ignore]
fn backspace_before_the_new_paragraph_is_drawn_keeps_the_words_apart(cx: &mut TestAppContext) {
    let dir = scratch(
        "undrawn-join",
        "\\documentclass{article}\n\\begin{document}\nSome opening words of a paragraph.\n\\end{document}\n",
    );
    let (doc, cx) = open(cx, dir, "main.tex", 0);
    calm(cx, &doc);
    let before = cx.read(|cx| doc.read(cx).source.clone());
    let off = before.find("opening").unwrap();
    doc.update(cx, |d, cx| {
        d.set_caret(off, cx);
        d.enter(false, cx);
    });
    calm(cx, &doc);
    // as it is while TeX has not drawn them: the blocks known, nothing on the page for either
    doc.update(cx, |d, cx| {
        d.blocks.undrawn();
        d.delete(true, cx);
    });
    let joined = cx.read(|cx| doc.read(cx).source.clone());
    assert_eq!(joined.replace("  ", " "), before);
}
