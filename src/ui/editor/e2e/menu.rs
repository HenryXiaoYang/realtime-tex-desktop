// The right-click menu on typeset pages: what a click is on, and what its rows do to the source.
// `cargo test --release menu:: -- --ignored --nocapture`.
use super::{Doc, PNG, calm, open, scratch, src};
use gpui_kit::{
    ClipboardItem, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext, point, px, size,
};
use std::path::PathBuf;

const TEX: &str = r"\documentclass{article}
\usepackage{graphicx}
\begin{document}
\section{Heat in rods}

Copper spreads heat with $k = 9$ in long rods.

Second words stay here.

\begin{figure}[h]
  \centering
  \includegraphics[width=0.2\linewidth]{pic.png}
  \caption{A rod}
  \label{fig:rod}
\end{figure}

\begin{table}[h]
  \centering
  \begin{tabular}{|l|r|}
    \hline
    Name & Value \\
    \hline
    alpha & beta \\
    \hline
  \end{tabular}
  \caption{Numbers}
\end{table}

\begin{equation}
  E = mc^2
\end{equation}

\begin{itemize}
  \item apples
  \item pears
\end{itemize}

Last paragraph.
\end{document}
";

type Cx<'a> = &'a mut VisualTestContext;

fn opened<'a>(
    name: &str,
    cx: &'a mut TestAppContext,
) -> (PathBuf, Entity<Doc>, &'a mut VisualTestContext) {
    let dir = scratch(&format!("menu-{name}"), TEX);
    let (doc, cx) = open(cx, dir.clone(), "main.tex", 6);
    cx.update(|_, cx| crate::ui::bind_keys(cx));
    cx.simulate_resize(size(px(1000.0), px(1400.0)));
    calm(cx, &doc);
    (dir, doc, cx)
}

/// The window point of (`x`, `y`) sp on page 1.
pub(super) fn on_page(d: &Doc, x: f64, y: f64) -> Point<Pixels> {
    let bounds = d.page_bounds.take();
    d.page_bounds.set(bounds.clone());
    let sp = |v| px(super::super::page_px(v, d.zoom));
    bounds[0].1.origin + point(sp(x), sp(y))
}

/// The middle of the printed `text`.
fn at(cx: Cx, doc: &Entity<Doc>, text: &str) -> Point<Pixels> {
    cx.read(|cx| {
        let d = doc.read(cx);
        let off = d.source.find("\\begin{document}").unwrap();
        let off = off
            + d.source[off..]
                .find(text)
                .unwrap_or_else(|| panic!("{text}"));
        let [l, t, r, b] = d.boxes_over(1, off..off + text.len(), true)[0];
        on_page(d, (l + r) / 2.0, (t + b) / 2.0)
    })
}

/// The middle of the block whose source has `text`, at `down` of its height.
fn block(cx: Cx, doc: &Entity<Doc>, text: &str, down: f64) -> Point<Pixels> {
    cx.read(|cx| {
        let d = doc.read(cx);
        let b = d
            .blocks
            .iter()
            .find(|b| d.source[b.range.clone()].contains(text));
        let [l, t, r, b] = super::super::union(b.unwrap().rows.iter().map(|r| r.bbox)).unwrap();
        on_page(d, (l + r) / 2.0, t + (b - t) * down)
    })
}

/// A right-click at `at`: the menu's first level.
pub(super) fn right_click(cx: Cx, doc: &Entity<Doc>, at: Point<Pixels>) -> String {
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    cx.run_until_parked();
    cx.read(|cx| doc.read(cx).menu_names())
}

/// The menu closed by Escape: the pages have the keys again.
fn escape(cx: Cx, doc: &Entity<Doc>) {
    cx.simulate_keystrokes("escape");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.update(|window, cx| doc.read(cx).focus.is_focused(window)));
}

fn choose(cx: Cx, doc: &Entity<Doc>, path: &[&str]) {
    if cx.read(|cx| doc.read(cx).menu_open()) {
        escape(cx, doc);
    }
    doc.update_in(cx, |d, window, cx| d.choose(path, window, cx));
    cx.run_until_parked();
}

fn select(cx: Cx, doc: &Entity<Doc>, text: &str) {
    doc.update(cx, |d, cx| {
        let off = d.source.find(text).unwrap();
        d.set_caret(off, cx);
        d.extending(cx, |d, cx| d.set_caret(off + text.len(), cx));
    });
    cx.run_until_parked();
}

fn selected(cx: Cx, doc: &Entity<Doc>) -> Option<String> {
    cx.read(|cx| {
        let d = doc.read(cx);
        d.selection_range().map(|r| d.source[r].to_string())
    })
}

fn copy(cx: Cx, text: &str) {
    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.into())));
}

fn copied(cx: Cx) -> String {
    cx.read(|cx| {
        cx.read_from_clipboard()
            .and_then(|c| c.text())
            .unwrap_or_default()
    })
}

#[track_caller]
/// The source is `want`, typesets, and one undo makes it `TEX` again.
fn wrote(cx: Cx, doc: &Entity<Doc>, want: &str) {
    assert_eq!(src(cx, doc), want);
    super::typesets_and_undoes(cx, doc, TEX, "the row");
}

#[gpui_kit::test]
#[ignore]
fn a_right_click_tells_what_it_is_on(cx: &mut TestAppContext) {
    let (dir, doc, cx) = opened("kinds", cx);
    let spots = [
        (at(cx, &doc, "Copper"), "Cut Paragraph | "),
        (at(cx, &doc, "Heat"), "Cut Heading | "),
        (at(cx, &doc, "apples"), "Cut List | "),
        (at(cx, &doc, "alpha"), "Edit Cells… | Add > | Delete > | "),
        (
            at(cx, &doc, "Numbers"),
            "Edit Cells… | Table Settings | - | Cut Table | ",
        ),
        (
            at(cx, &doc, "A rod"),
            "Picture Settings | Replace Picture… | - | Cut Picture | ",
        ),
        (
            block(cx, &doc, "pic.png", 0.3),
            "Picture Settings | Replace Picture… | - | Cut | ",
        ),
        (block(cx, &doc, "mc^2", 0.5), "Edit Formula | - | Cut | "),
    ];
    for (at, want) in spots {
        let rows = right_click(cx, &doc, at);
        assert!(rows.starts_with(want), "{rows}\nwanted {want}");
        // it is outlined, or its caret's block is
        cx.read(|cx| {
            let d = doc.read(cx);
            assert!(d.selection().or(d.outlined_by_menu()).is_some(), "{want}");
        });
        escape(cx, &doc);
        assert!(cx.read(|cx| doc.read(cx).outlined_by_menu().is_none()));
    }
    // a formula within text is selected, and is not the paragraph
    let k = cx.read(|cx| {
        let d = doc.read(cx);
        let bi = d
            .blocks
            .iter()
            .position(|b| d.source[b.range.clone()].contains("k = 9"));
        let m = d.map_of(bi.unwrap(), 1).unwrap();
        let nine = m.chars.iter().find(|c| c.ch == '9').unwrap().bbox;
        on_page(d, nine[0] + nine[2] / 2.0, nine[1] - 0.3 * nine[3])
    });
    let rows = right_click(cx, &doc, k);
    assert!(rows.starts_with("Edit Formula | "), "{rows}");
    assert_eq!(selected(cx, &doc).as_deref(), Some("$k = 9$"));
    choose(cx, &doc, &["Edit Formula"]);
    cx.read(|cx| {
        let d = doc.read(cx);
        assert_eq!(
            d.active.as_ref().unwrap().panel,
            Some(crate::ui::editor::Panel::Formula)
        );
        assert_eq!(d.input.read(cx).value().as_ref(), "k = 9");
    });
    doc.update_in(cx, |d, window, cx| d.finish_formula(window, cx));
    calm(cx, &doc);
    let at = k;
    right_click(cx, &doc, at);
    choose(cx, &doc, &["Delete Formula"]);
    wrote(cx, &doc, &TEX.replace("$k = 9$", ""));
    // several blocks stay selected, empty space is nothing
    doc.update(cx, |d, cx| d.set_selection(1, 2, cx));
    let second = self::at(cx, &doc, "Second");
    assert!(right_click(cx, &doc, second).starts_with("Cut | Copy | Paste | - | Duplicate | "));
    escape(cx, &doc);
    let under = self::at(cx, &doc, "Last") + point(px(0.0), px(60.0));
    assert_eq!(right_click(cx, &doc, under), "Add > | - | Paste");
    escape(cx, &doc);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
#[ignore]
fn selected_text_is_cut_copied_and_pasted_over_as_text(cx: &mut TestAppContext) {
    let (dir, doc, cx) = opened("text", cx);
    let words = at(cx, &doc, "spreads");
    select(cx, &doc, "spreads heat");
    let rows = right_click(cx, &doc, words);
    assert!(rows.starts_with("Cut | Copy | Paste | - | Bold"), "{rows}");
    assert_eq!(selected(cx, &doc).as_deref(), Some("spreads heat"), "kept");
    // (Escape gives the selection back with the keys)
    escape(cx, &doc);
    assert_eq!(selected(cx, &doc).as_deref(), Some("spreads heat"));
    choose(cx, &doc, &["Copy"]);
    assert_eq!(copied(cx), "spreads heat");
    assert_eq!(src(cx, &doc), TEX);
    choose(cx, &doc, &["Cut"]);
    assert_eq!(copied(cx), "spreads heat");
    wrote(cx, &doc, &TEX.replace("spreads heat", ""));

    select(cx, &doc, "spreads heat");
    right_click(cx, &doc, words);
    copy(cx, "50% & more");
    choose(cx, &doc, &["Paste"]);
    wrote(cx, &doc, &TEX.replace("spreads heat", r"50\% \& more"));

    select(cx, &doc, "spreads heat");
    right_click(cx, &doc, words);
    choose(cx, &doc, &["Bold"]);
    wrote(
        cx,
        &doc,
        &TEX.replace("spreads heat", r"\textbf{spreads heat}"),
    );

    // with nothing selected the caret goes where the click is, and what is pasted goes there
    let second = at(cx, &doc, "words");
    right_click(cx, &doc, second);
    let caret = cx.read(|cx| doc.read(cx).caret.as_ref().unwrap().off);
    let word = TEX.find("words").unwrap();
    assert!((word..=word + 5).contains(&caret));
    copy(cx, "50% & more");
    choose(cx, &doc, &["Paste"]);
    let mut want = TEX.to_string();
    want.insert_str(caret, r"50\% \& more");
    wrote(cx, &doc, &want);
    // and its paragraph is what is cut
    right_click(cx, &doc, second);
    choose(cx, &doc, &["Cut Paragraph"]);
    assert_eq!(copied(cx), "Second words stay here.");
    assert!(
        cx.read(|cx| doc.read(cx).caret.is_none()),
        "the next block is selected"
    );
    wrote(cx, &doc, &TEX.replace("Second words stay here.\n\n", ""));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
#[ignore]
fn a_paste_beside_a_block_is_text_and_tex_from_here_stays_tex(cx: &mut TestAppContext) {
    let (dir, doc, cx) = opened("paste", cx);
    let formula = block(cx, &doc, "mc^2", 0.5);
    let pasted = TEX.replace("\\end{equation}", "\\end{equation}\n\n50\\% \\& more");
    copy(cx, "50% & more");
    right_click(cx, &doc, formula);
    choose(cx, &doc, &["Paste"]);
    assert!(cx.read(|cx| doc.read(cx).active.is_none()), "no source box");
    wrote(cx, &doc, &pasted);
    // ⌘V does the same
    right_click(cx, &doc, formula);
    escape(cx, &doc);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-v"
    } else {
        "ctrl-v"
    });
    wrote(cx, &doc, &pasted);
    // in the empty space under the text
    let under = at(cx, &doc, "Last") + point(px(0.0), px(60.0));
    right_click(cx, &doc, under);
    choose(cx, &doc, &["Paste"]);
    let last = "Last paragraph.";
    wrote(
        cx,
        &doc,
        &TEX.replace(last, "Last paragraph.\n\n50\\% \\& more"),
    );

    // a block copied here goes in as TeX, on its own, after the paragraph from its middle too
    let equation = "\\begin{equation}\n  E = mc^2\n\\end{equation}";
    right_click(cx, &doc, formula);
    choose(cx, &doc, &["Copy"]);
    assert_eq!(copied(cx), equation);
    right_click(cx, &doc, under);
    choose(cx, &doc, &["Paste"]);
    wrote(
        cx,
        &doc,
        &TEX.replace(last, &format!("{last}\n\n{equation}")),
    );
    doc.update(cx, |d, cx| {
        d.set_caret(TEX.find("words stay").unwrap(), cx);
        d.paste_at_caret(false, cx)
    });
    wrote(
        cx,
        &doc,
        &TEX.replace("stay here.", &format!("stay here.\n\n{equation}")),
    );
    // over selected text, one step too
    select(cx, &doc, "words stay");
    doc.update(cx, |d, cx| d.paste_at_caret(false, cx));
    let want = format!("Second  here.\n\n{equation}");
    wrote(cx, &doc, &TEX.replace("Second words stay here.", &want));

    // a copied picture goes in as a figure
    cx.update(|_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_image(&gpui_kit::Image::from_bytes(
            gpui_kit::ImageFormat::Png,
            PNG.to_vec(),
        )))
    });
    // Undo must also close the gap from the pasted display above the table.
    let rows = right_click(cx, &doc, formula);
    assert!(rows.starts_with("Edit Formula | "), "{rows}");
    choose(cx, &doc, &["Paste"]);
    let s = src(cx, &doc);
    let after = s.split_once("\\end{equation}").unwrap().1;
    assert!(after.starts_with("\n\n\\begin{figure}"), "{s}");
    let picture = dir.join("figures/pasted.png").canonicalize().unwrap();
    let picture = super::super::inserting::absolute_picture_path(&picture).unwrap();
    assert!(after.contains(&format!("{{{picture}}}")), "{s}");
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    assert_eq!(src(cx, &doc), TEX);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
#[ignore]
fn a_picture_is_replaced_with_its_caption_and_size_kept(cx: &mut TestAppContext) {
    let (dir, doc, cx) = opened("picture", cx);
    let new = scratch("menu-new", "").join("steel bar.png");
    std::fs::write(&new, PNG).unwrap();
    let picture = block(cx, &doc, "pic.png", 0.3);
    right_click(cx, &doc, picture);
    choose(cx, &doc, &["Replace Picture…"]);
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.multiple);
        Some(vec![new.clone()])
    });
    cx.run_until_parked();
    let name = src(cx, &doc);
    let name = name
        .split_once("linewidth]{")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0;
    let expected = super::super::inserting::absolute_picture_path(
        &dir.join("figures/steel-bar.png").canonicalize().unwrap(),
    )
    .unwrap();
    assert_eq!(name, expected);
    assert!(std::path::Path::new(name).is_file());
    wrote(cx, &doc, &TEX.replace("pic.png", name));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
#[ignore]
fn a_row_finds_its_block_again_after_an_edit(cx: &mut TestAppContext) {
    let (dir, doc, cx) = opened("edit", cx);
    let above = "Copper spreads";
    let edited = TEX.replace(above, "Much pure copper spreads");
    let edit = |cx: Cx| {
        doc.update(cx, |d, cx| {
            let at = d.source.find(above).unwrap();
            d.checkpoint();
            d.replace(at..at + above.len(), "Much pure copper spreads", cx)
        });
        calm(cx, &doc);
    };
    let cell = at(cx, &doc, "alpha");
    right_click(cx, &doc, cell);
    edit(cx);
    choose(cx, &doc, &["Add", "Row Below"]);
    let row = "alpha & beta \\\\\n    \\hline\n";
    let want = edited.replace(row, &format!("{row}     &  \\\\\n    \\hline\n"));
    assert_eq!(src(cx, &doc), want);
    doc.update_in(cx, |d, window, cx| {
        d.undo(window, cx);
        d.undo(window, cx)
    });
    assert_eq!(src(cx, &doc), TEX);
    calm(cx, &doc);
    // the paragraph the caret was in, by the keys: M is More, then the first row, Duplicate
    let second = at(cx, &doc, "Second");
    right_click(cx, &doc, second);
    edit(cx);
    cx.simulate_keystrokes("m enter enter");
    cx.run_until_parked();
    let line = "Second words stay here.";
    assert_eq!(
        src(cx, &doc),
        edited.replace(line, &format!("{line}\n\n{line}"))
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The keyboard's own menu key opens it on what is selected, and what a row opens has the keys.
#[gpui_kit::test]
#[ignore]
fn the_menu_opens_by_key_and_gives_the_keys_on(cx: &mut TestAppContext) {
    let (dir, doc, cx) = opened("keys", cx);
    select(cx, &doc, "spreads heat");
    doc.update_in(cx, |d, window, cx| d.take_focus(window, cx));
    for key in ["shift-f10", "menu"] {
        cx.simulate_keystrokes(key);
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        assert!(!cx.update(|window, cx| doc.read(cx).focus.is_focused(window)));
        assert!(
            cx.read(|cx| doc.read(cx).menu_names())
                .starts_with("Cut | Copy | Paste")
        );
        assert_eq!(selected(cx, &doc).as_deref(), Some("spreads heat"));
        escape(cx, &doc);
        doc.update(cx, |d, _| d.menu = None);
    }
    let formula = block(cx, &doc, "mc^2", 0.5);
    right_click(cx, &doc, formula);
    // Edit Formula, the first row
    cx.simulate_keystrokes("enter");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    let keys = cx.update(|window, cx| {
        use gpui_kit::Focusable as _;
        doc.read(cx).input.focus_handle(cx).is_focused(window)
    });
    assert!(keys, "the formula's TeX has the keys");
    let panel = cx.read(|cx| doc.read(cx).active.as_ref().unwrap().panel);
    assert_eq!(panel, Some(crate::ui::editor::Panel::Formula));
    let _ = std::fs::remove_dir_all(dir);
}
