// The Insert tab's edits typeset: at one place each, and everywhere in a document.
use super::{DOC, PNG, calm, open, rtd_type, scratch, src, typesets_and_undoes};
use crate::document::element::Kind;
use crate::document::insert;
use crate::ui::editor::Doc;
use gpui_kit::{EntityInputHandler, TestAppContext, Window};

/// Everything the Insert tab puts in, typeset by rtex: `RTD_TYPE=/abs/main.tex cargo test
/// --release insert_on_pages -- --ignored --nocapture` (a copy: it writes figures/ there).
#[gpui_kit::test]
#[ignore]
fn insert_on_pages(cx: &mut TestAppContext) {
    let (root, main) = rtd_type();
    let (doc, cx) = open(cx, root.clone(), &main, 3);
    calm(cx, &doc);
    let base = src(cx, &doc);
    let off = base.find("Used together").expect("the paragraph") + "Used ".len();
    let at = |d: &mut Doc, cx: &mut gpui_kit::Context<Doc>| d.set_caret(off, cx);

    // a page break goes after the caret's paragraph, whole
    doc.update(cx, |d, cx| {
        at(d, cx);
        d.insert_block("\\newpage", &[], cx);
    });
    let s = src(cx, &doc);
    let at_break = s.find("\n\n\\newpage\n").expect("the page break");
    assert!(s[off..at_break].starts_with("together") && !s[off..at_break].contains("\n\n"));
    typesets_and_undoes(cx, &doc, &base, "page break");

    // a picture: copied into figures/, a figure with graphicx, the sidebar on it
    let pic = std::env::temp_dir().join("rtd test pic.png");
    std::fs::write(&pic, PNG).unwrap();
    doc.update(cx, |d, cx| {
        at(d, cx);
        d.insert_pictures(std::slice::from_ref(&pic), cx);
    });
    let s = src(cx, &doc);
    let picture = super::super::inserting::absolute_picture_path(
        &root
            .join("figures/rtd-test-pic.png")
            .canonicalize()
            .unwrap(),
    )
    .unwrap();
    assert!(
        s.contains(&format!(
            "\\includegraphics[width=0.8\\linewidth]{{{picture}}}"
        )),
        "{s}"
    );
    assert!(s.contains("\\label{fig:rtd-test-pic}"));
    assert!(s.contains("graphicx"));
    assert!(root.join("figures/rtd-test-pic.png").exists());
    calm(cx, &doc);
    assert_eq!(
        cx.read(|cx| doc.read(cx).element().kind),
        Kind::Figure,
        "the caret is in the new figure"
    );
    // a cross-reference to it
    doc.update(cx, |d, cx| {
        let l = d
            .labels(cx)
            .into_iter()
            .find(|l| l.key == "fig:rtd-test-pic");
        let l = l.expect("its label");
        assert_eq!(l.kind, "Figure");
        // (graphicx went into the preamble, above it)
        let off = d.source.find("Used together").expect("the text") + 5;
        d.set_caret(off, cx);
        d.insert_inline(&l.reference(), &[], cx);
    });
    assert!(src(cx, &doc).contains("Used Figure~\\ref{fig:rtd-test-pic}together"));
    calm(cx, &doc);
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    typesets_and_undoes(cx, &doc, &base, "picture");
    let _ = std::fs::remove_dir_all(root.join("figures"));

    // a table
    doc.update(cx, |d, cx| {
        at(d, cx);
        d.insert_table(3, 3, cx);
    });
    assert!(src(cx, &doc).contains("\\begin{tabular}{lll}\n    \\toprule"));
    typesets_and_undoes(cx, &doc, &base, "table");

    // a link over the selected word
    doc.update(cx, |d, cx| {
        at(d, cx);
        d.extending(cx, |d, cx| d.move_word(1, cx));
        assert_eq!(d.selected_text(), "together");
        // the dialog's text field starts as the selection's text
        d.insert_link("https://example.com/#x", "together", cx);
    });
    let s = src(cx, &doc);
    assert!(
        s.contains("\\href{https://example.com/\\#x}{together}"),
        "link"
    );
    assert!(s.contains("hyperref"));
    typesets_and_undoes(cx, &doc, &base, "link");
    // text typed over the selection's: the link shows it instead
    doc.update(cx, |d, cx| {
        at(d, cx);
        d.extending(cx, |d, cx| d.move_word(1, cx));
        d.insert_link("https://example.com", "a site", cx);
    });
    assert!(src(cx, &doc).contains("Used \\href{https://example.com}{a site}"));
    typesets_and_undoes(cx, &doc, &base, "link with its own text");

    // a footnote opens the source box at the caret
    doc.update_in(cx, |d, window, cx| {
        at(d, cx);
        d.insert_footnote(window, cx);
    });
    cx.run_until_parked();
    doc.update_in(cx, |d, window, cx| {
        assert!(d.active.is_some(), "footnote box");
        let v = d.input.read(cx).value().to_string();
        let cur = d.input.read(cx).cursor();
        assert!(
            v[..cur].ends_with("\\footnote{"),
            "the caret in the footnote"
        );
        d.leave(window, cx);
    });
    calm(cx, &doc);
    let s = src(cx, &doc);
    let i = s.find("Used ").unwrap();
    assert!(
        s.contains("Used \\footnote{}together"),
        "{:?}",
        &s[i..i + 40]
    );
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    calm(cx, &doc);
    assert_eq!(src(cx, &doc), base, "footnote undone");
    // a display formula: the formula editor, nothing in the source until something is in it
    doc.update_in(cx, |d, window, cx| {
        at(d, cx);
        d.insert_display_math(window, cx);
    });
    cx.run_until_parked();
    doc.update_in(cx, |d, window, cx| {
        assert!(d.active.as_ref().is_some_and(|a| a.in_panel()));
        assert_eq!(d.input.read(cx).value().as_ref(), "");
        assert_eq!(d.source, base);
        d.input.update(cx, |s, cx| {
            s.replace_text_in_range(None, "E=mc^2", window, cx)
        });
    });
    cx.run_until_parked();
    doc.update_in(cx, |d, window, cx| d.leave(window, cx));
    calm(cx, &doc);
    let s = src(cx, &doc);
    assert!(
        s.contains("\\begin{equation}\n  E=mc^2\n\\end{equation}"),
        "equation"
    );
    let status = cx.read(|cx| doc.read(cx).status.clone());
    assert!(!status.contains("LaTeX"), "equation: {status}");
}

/// Every Insert-tab action at the start, middle and end of every text block of a document
/// with lists, tables, a minipage, formulas (or RTD_TYPE's): each typesets without a LaTeX
/// error and one undo restores the source. `cargo test --release insert_everywhere --
/// --ignored --nocapture` (RTD_SWEEP_ONLY=3:figure runs that one).
#[gpui_kit::test]
#[ignore]
fn insert_everywhere(cx: &mut TestAppContext) {
    // RTD_TYPE=/abs/main.tex sweeps that document instead (copied: it writes beside it)
    let fixture = std::env::var("RTD_TYPE")
        .map(|p| std::fs::read_to_string(p).unwrap())
        .unwrap_or_else(|_| DOC.into());
    let dir = scratch("insert", &fixture);
    let (doc, cx) = open(cx, dir.clone(), "main.tex", 3);
    calm(cx, &doc);
    let base = src(cx, &doc);
    let spots: Vec<(usize, String, [usize; 3])> = cx.read(|cx| {
        let d = doc.read(cx);
        (0..d.blocks.len())
            .filter(|&b| d.is_text_block(b))
            .filter_map(|b| {
                let page = d.blocks[b].rows.first()?.page;
                let st: Vec<usize> = d.map_of(b, page)?.stops.iter().map(|s| s.off).collect();
                let name: String = d.source[d.blocks[b].range.clone()]
                    .chars()
                    .take(30)
                    .collect();
                Some((b, name, [st[0], st[st.len() / 2], *st.last()?]))
            })
            .collect()
    });
    type Op = (
        &'static str,
        usize,
        fn(&mut Doc, &mut Window, &mut gpui_kit::Context<Doc>),
    );
    let ops: [Op; 9] = [
        ("pagebreak", 0, |d, _, cx| {
            d.insert_block("\\newpage", &[], cx)
        }),
        ("figure", 1, |d, _, cx| {
            d.insert_block(
                &insert::figure("pic.png", "fig:sweep", "Sweep"),
                &["graphicx"],
                cx,
            )
        }),
        ("table", 2, |d, _, cx| d.insert_table(2, 2, cx)),
        ("contents", 1, |d, _, cx| {
            d.insert_block("\\tableofcontents", &[], cx)
        }),
        ("ref", 1, |d, _, cx| {
            d.insert_inline("Figure~\\ref{fig:a}", &[], cx)
        }),
        ("cite-merge", 1, |d, _, cx| {
            d.insert_citation("k", "cite", cx)
        }),
        ("link", 1, |d, _, cx| {
            d.insert_link("https://example.com/a b", "site", cx)
        }),
        ("footnote", 1, |d, w, cx| d.insert_footnote(w, cx)),
        ("equation", 1, |d, w, cx| d.insert_display_math(w, cx)),
    ];
    let only = std::env::var("RTD_SWEEP_ONLY").ok();
    let (mut failures, mut n, t0) = (vec![], 0, std::time::Instant::now());
    for (bi, name, at) in &spots {
        for (op, pos, f) in &ops {
            if only
                .as_ref()
                .is_some_and(|o| !format!("{bi}:{op}").starts_with(o.as_str()))
            {
                continue;
            }
            n += 1;
            let what = format!("block {bi} {name:?}: {op}");
            doc.update_in(cx, |d, window, cx| {
                d.status.clear();
                d.set_caret(at[*pos], cx);
                f(d, window, cx);
            });
            cx.run_until_parked();
            // a box opened (footnote, equation): write in it and leave
            doc.update_in(cx, |d, window, cx| {
                if d.active.is_some() {
                    d.input
                        .update(cx, |s, cx| s.replace_text_in_range(None, "x", window, cx));
                }
            });
            cx.run_until_parked();
            doc.update_in(cx, |d, window, cx| {
                if d.active.is_some() {
                    d.leave(window, cx);
                }
            });
            calm(cx, &doc);
            let (s, status) = cx.read(|cx| {
                let d = doc.read(cx);
                (d.source.clone(), d.status.clone())
            });
            // a citation of a key no .bib has warns, it does not fail
            if status.contains("LaTeX") {
                let r = cx.read(|cx| doc.read(cx).source.last_edit());
                let around = &s[r.start.saturating_sub(40).min(s.len())..(r.end + 40).min(s.len())];
                failures.push(format!("{what} → {status} (around {around:?})"));
            }
            if s == base {
                failures.push(format!("{what} → nothing went in"));
                continue;
            }
            doc.update_in(cx, |d, window, cx| d.undo(window, cx));
            calm(cx, &doc);
            if src(cx, &doc) != base {
                failures.push(format!("{what} → undo did not restore the source"));
                let b = base.clone();
                doc.update(cx, |d, cx| {
                    d.replace(0..d.source.len(), &b, cx);
                });
                calm(cx, &doc);
            }
        }
    }
    println!(
        "{n} insertions at {} spots in {:?}",
        spots.len(),
        t0.elapsed()
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// With no caret, what goes into the text goes to the end of the block selected, of the text
/// before a picture or a formula, or else of the first text in view, whatever the class.
/// `cargo test without_a_caret -- --ignored`.
#[gpui_kit::test]
#[ignore]
fn without_a_caret_it_goes_after_the_text(cx: &mut TestAppContext) {
    let tex = "\\documentclass{report}\n\\usepackage[numbers]{natbib}\n\\begin{document}\n\\section{Heat}\n\nFirst words.\n\nSecond words.\n\n\\[ a = b \\]\n\nThird words.\n\\end{document}\n";
    let dir = scratch("no-caret", tex);
    let (doc, cx) = open(cx, dir.clone(), "main.tex", 3);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1000.0), gpui_kit::px(800.0)));
    calm(cx, &doc);
    // what is selected, and what text it goes after
    for (selected, after) in [
        (None, "First words."),
        (Some("a = b"), "Second words."),
        (Some("Third"), "Third words."),
        (Some("Heat"), "Heat"),
    ] {
        doc.update_in(cx, |d, window, cx| {
            d.caret = None;
            d.selected = selected.map(|text| {
                let bi = d.block_of(d.source.find(text).unwrap()).unwrap();
                (d.blocks[bi].range.start, d.blocks[bi].range.start)
            });
            assert!(d.ready_caret(window, cx), "{after}: {}", d.status);
            d.insert_citation("k", "cite", cx);
            assert_eq!(
                d.source,
                tex.replace(after, &format!("{after}\\cite{{k}}")),
                "{after}"
            );
            d.undo(window, cx);
            assert_eq!(d.source, tex);
        });
        calm(cx, &doc);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
