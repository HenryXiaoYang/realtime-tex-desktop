// Clipboard edits can retire a paragraph before its replacement has a page.
use super::{Doc, calm, open, scratch};
use gpui_kit::{TestAppContext, px, size};
use std::time::{Duration, Instant};

const SOURCE: &str = r"\documentclass{article}
\begin{document}
Copy amber from here. Anchor stays.

First ambertext.

Second rosewood.

\begin{itemize}
\item Apples targetOne endOne
\item Pears siblingOne
\end{itemize}

\begin{enumerate}
\item Number targetTwo endTwo
\item Plums siblingTwo
\end{enumerate}

\begin{description}
\item[Key] Entry targetThree endThree
\item[Else] siblingThree
\end{description}

\begin{quote}
Quote targetFour endFour
\end{quote}

\section{Title targetFive endFive}

\begin{tabular}{ll}Table & targetSix \\ siblingSix & endSix\end{tabular}

Plain targetSeven endSeven

Math $x^2$ targetEight endEight

Bold \textbf{targetNine} endNine

Last stop.
\end{document}
";

fn printed(d: &Doc) -> String {
    // Live rows are painted after the base page, not necessarily below it.
    let mut text = String::new();
    for &page in d.preview.pages.keys() {
        let (base, live, _) = d.preview.page_parts(page);
        let mut rows: Vec<_> = base.iter().chain(&live).collect();
        rows.sort_by(|a, b| {
            let first = &a.dl.lines[a.line];
            let second = &b.dl.lines[b.line];
            (first.y + a.dy)
                .total_cmp(&(second.y + b.dy))
                .then_with(|| (first.x + a.dx).total_cmp(&(second.x + b.dx)))
        });
        text.push_str(&crate::document::glyphmap::plain_text_of(&rows));
    }
    text.split_whitespace().collect()
}

#[gpui_kit::test]
#[ignore]
fn clipboard_frames_keep_structured_text(cx: &mut TestAppContext) {
    let dir = scratch("paste-frames", SOURCE);
    let (doc, cx) = open(cx, dir.clone(), "main.tex", 5);
    cx.simulate_resize(size(px(1100.), px(1300.)));
    cx.update(|_, c| {
        crate::ui::bind_keys(c);
        crate::ui::keymap::bind_all(c);
    });
    calm(cx, &doc);
    let command = |key| crate::ui::keymap::fixed_key(key);
    let mut failed = Vec::new();
    for (suffix, copied) in [
        ("Whole", "amber"),
        ("Insert", "amber"),
        ("Repeat", "amber"),
        ("One", "ambertext.\n\nSecond rosewood"),
        ("Two", "ambertext.\n\nSecond rosewood"),
        ("Three", "ambertext.\n\nSecond rosewood"),
        ("Four", "ambertext.\n\nSecond rosewood"),
        ("Seven", "ambertext.\n\nSecond rosewood"),
        ("One", "Number targetTwo endTwo\n\\item Plums"),
        ("Two", "Apples targetOne endOne\n\\item Pears"),
        ("One", "amber"),
        ("Two", "amber"),
        ("Three", "amber"),
        ("Four", "amber"),
        ("Five", "amber"),
        ("Six", "amber"),
        ("Seven", "amber"),
        ("Eight", "amber"),
        ("Nine", "amber"),
    ] {
        let (target, guard) = match suffix {
            "Whole" => ("Plain targetSeven endSeven".to_owned(), "endSix".to_owned()),
            "Insert" | "Repeat" => ("targetOne".to_owned(), "endOne".to_owned()),
            _ => (format!("target{suffix}"), format!("end{suffix}")),
        };
        let select = |d: &mut Doc, needle: &str, c: &mut gpui_kit::Context<Doc>| {
            let off = d.source.find(needle).unwrap();
            d.set_caret(off, c);
            d.extending(c, |d, c| d.set_caret(off + needle.len(), c));
        };
        doc.update_in(cx, |d, w, c| {
            d.take_focus(w, c);
            select(d, copied, c);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes(command("cmd-c"));
        assert_eq!(super::src(cx, &doc), SOURCE);
        doc.update(cx, |d, c| {
            if suffix == "Insert" {
                d.set_caret(d.source.find(&target).unwrap(), c);
            } else {
                select(d, &target, c);
            }
        });
        cx.run_until_parked();
        let before = cx.read(|c| printed(doc.read(c)));
        assert!(before.contains(&guard), "{before}");
        let (span, old_image) = cx.read(|c| {
            let d = doc.read(c);
            let i = d.block_at(d.source.find(&target).unwrap()).unwrap();
            (d.blocks[i].span, d.images[&1].img.id.0)
        });
        cx.simulate_keystrokes(command("cmd-v"));
        let repeats = if suffix == "Repeat" {
            cx.simulate_keystrokes(command("cmd-v"));
            2
        } else {
            1
        };
        if matches!(suffix, "One" | "Whole" | "Repeat" | "Insert") {
            // Make the race deterministic: the deletion arrives a frame before
            // the replacement, irrespective of how quickly the local engine runs.
            doc.update_in(cx, |d, w, c| {
                let revision = d.expected_revision();
                assert_eq!(d.wait_layout, Some(revision));
                d.on_msg(
                    crate::engine::Msg::Paragraph {
                        par_id: span,
                        removed: true,
                        dl: Default::default(),
                        fragments: vec![],
                        source_revision: revision - 1,
                    },
                    w,
                    c,
                );
                assert_eq!(printed(d), before);
            });
        }
        let changed = super::src(cx, &doc);
        assert_eq!(
            changed.matches(copied).count(),
            SOURCE.matches(copied).count() + repeats,
            "{target}: {changed}"
        );
        let word = copied.split_whitespace().last().unwrap();
        let want = before.matches(word).count() + repeats;
        assert_eq!(changed.contains(&target), suffix == "Insert");
        assert!(changed.contains(&guard));
        let deadline = Instant::now() + Duration::from_secs(18);
        let mut missing = false;
        let mut frames = 0;
        loop {
            cx.run_until_parked();
            cx.update(|w, c| w.draw(c).clear(c));
            frames += 1;
            let ready = cx.read(|c| {
                let d = doc.read(c);
                let text = printed(d);
                if d.wait_layout.is_some() {
                    assert_eq!(d.images[&1].img.id.0, old_image);
                }
                missing |= !text.contains(&guard)
                    || !text.contains("Anchor")
                    || !text.contains("Laststop")
                    || !text.contains("siblingOne");
                d.spans_pending == 0
                    && !d.compiling
                    && d.wait_layout.is_none()
                    && d.images
                        .get(&1)
                        .is_some_and(|im| Some(&im.key.0) == d.versions.get(&1))
                    && text.matches(word).count() == want
            });
            if ready {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "{target}: {}",
                cx.read(|c| printed(doc.read(c)))
            );
            std::thread::sleep(Duration::from_millis(4));
        }
        eprintln!("{target}: {word}, {frames} frames, missing={missing}");
        if missing {
            failed.push(target);
        }
        for _ in 0..repeats {
            doc.update_in(cx, |d, w, c| d.undo(w, c));
        }
        assert_eq!(super::src(cx, &doc), SOURCE);
        calm(cx, &doc);
        if suffix == "One" && copied.contains("\n\n") {
            doc.update_in(cx, |d, w, c| d.redo(w, c));
            assert_eq!(super::src(cx, &doc), changed);
            calm(cx, &doc);
            assert_eq!(
                cx.read(|c| printed(doc.read(c))).matches(word).count(),
                want
            );
            doc.update_in(cx, |d, w, c| d.undo(w, c));
            calm(cx, &doc);
            assert_eq!(cx.read(|c| printed(doc.read(c))), before);
        }
    }
    let _ = std::fs::remove_dir_all(dir);
    assert!(failed.is_empty(), "missing text during paste: {failed:?}");
}
