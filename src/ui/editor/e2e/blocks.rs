// Adding a block on the pages: the +, the space between blocks and under them, an empty document.
use super::*;
use crate::ui::editor::{SP_PER_BP, Spot, insert_menu::TEXT};
use gpui_kit::{Modifiers, MouseButton, Pixels, Point, point, px};

const DOC: &str = "\\documentclass{article}
\\begin{document}
One long paragraph, with enough words in it that it goes on over the end of its line and has a second one, or even a third one if the words are long.

Two is short.

\\begin{equation}
  a = b
\\end{equation}

Four is last.
\\end{document}
";

/// The middle of block `ix`'s first line on page 1, or its top or bottom edge (-1, 1), in the
/// window; `x` from the text's left edge (bp).
fn at(
    cx: &mut VisualTestContext,
    doc: &Entity<Doc>,
    ix: usize,
    x: f64,
    edge: i32,
) -> Point<Pixels> {
    cx.read(|cx| {
        let d = doc.read(cx);
        let pages = d.page_bounds.take();
        d.page_bounds.set(pages.clone());
        let origin = pages.iter().find(|p| p.0 == 1).unwrap().1.origin;
        let rows = &d.blocks[ix].rows;
        let (first, last) = (rows[0].bbox, rows[rows.len() - 1].bbox);
        let y = match edge {
            -1 => first[1],
            1 => last[3],
            _ => (first[1] + first[3]) / 2.0,
        };
        let zoomed = |bp: f64| px(bp as f32 * d.zoom);
        origin + point(zoomed(134.0 + x), zoomed(y / SP_PER_BP))
    })
}

/// The pointer moved to `to`, as a real move: the middle of the + it shows.
fn hover(
    cx: &mut VisualTestContext,
    doc: &Entity<Doc>,
    to: Point<Pixels>,
) -> Option<Point<Pixels>> {
    cx.simulate_mouse_move(to, None, Modifiers::default());
    cx.run_until_parked();
    cx.read(|cx| {
        let d = doc.read(cx);
        let (x, y) = d.plus_at(&d.hover?);
        let pages = d.page_bounds.take();
        d.page_bounds.set(pages.clone());
        let origin = pages.iter().find(|p| p.0 == 1)?.1.origin;
        Some(origin + point(px(x + 12.0), px(y + 12.0)))
    })
}

/// The + shows beside any line of a block, stays on the way to it, and adds under the block, or
/// over it with ⌥. A press between two blocks is still one on their text.
#[gpui_kit::test]
#[ignore]
fn the_plus_is_reached_and_steals_no_click(cx: &mut TestAppContext) {
    let (doc, cx) = open(cx, scratch("plus", DOC), "main.tex", 3);
    let base = src(cx, &doc);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let from = at(cx, &doc, 0, 100.0, 0);
    let plus = hover(cx, &doc, from).expect("beside the first line");
    let low = at(cx, &doc, 0, 100.0, 1) - point(px(0.0), px(5.0));
    assert_eq!(
        hover(cx, &doc, low),
        Some(plus),
        "beside its last line, the same"
    );
    // every point on the straight way there keeps it
    for i in 0..=20 {
        let f = i as f32 / 20.0;
        let on_way = point(low.x + (plus.x - low.x) * f, low.y + (plus.y - low.y) * f);
        assert_eq!(hover(cx, &doc, on_way), Some(plus), "{i} of 20 on the way");
    }
    for (keys, body) in [
        (Modifiers::default(), "long.\n\nNew\n\nTwo"),
        (Modifiers::alt(), "\\begin{document}\nNew\n\nOne"),
    ] {
        let from = at(cx, &doc, 0, 100.0, 0);
        let plus = hover(cx, &doc, from).unwrap();
        cx.simulate_click(plus, keys);
        cx.run_until_parked();
        assert_eq!(src(cx, &doc), base, "nothing yet");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("New");
        let now = src(cx, &doc);
        assert!(now.contains(body), "{now}");
        typesets_and_undoes(cx, &doc, &base, "a paragraph");
    }

    // between two paragraphs, on the line there: the text is pressed and dragged over as ever
    let gap = at(cx, &doc, 1, 20.0, -1);
    assert!(hover(cx, &doc, gap).is_some());
    let to = at(cx, &doc, 1, 40.0, 0);
    cx.simulate_mouse_down(gap, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    let (blank, selected) = cx.read(|cx| {
        let d = doc.read(cx);
        (d.in_blank(), d.selection_range())
    });
    assert!(!blank && selected.is_some(), "text selected: {selected:?}");
    assert_eq!(src(cx, &doc), base);

    // anywhere under the last block: a last paragraph
    let under = at(cx, &doc, 3, 200.0, 1) + point(px(0.0), px(120.0));
    cx.simulate_click(under, Modifiers::default());
    cx.run_until_parked();
    assert!(cx.read(|cx| doc.read(cx).in_blank()));
    cx.simulate_input("End");
    let now = src(cx, &doc);
    let end = "Four is last.\n\nEnd\n\\end{document}\n";
    assert!(now.ends_with(end), "{now}");
    typesets_and_undoes(cx, &doc, &base, "a last paragraph");
}

/// The + is at one place across for all blocks of a column and all spaces between them, narrow or wide,
/// whatever the zoom and whatever stands in the other column; and on the way to it from the middle of
/// a space, straight or a little up or down, it stays.
#[gpui_kit::test]
#[ignore]
fn the_plus_keeps_to_one_side(cx: &mut TestAppContext) {
    const BODY: &str = "One long paragraph, with enough words in it that it goes on over the end of its line and has a second one, or even a third.

\\section{Wide over it, narrow under it}
A line under a heading.

A line of its own.

\\begin{equation}
  a = b
\\end{equation}

\\subsection{Another}
\\begin{itemize}
  \\item One
  \\item Two
\\end{itemize}

The last line.
";
    let two = format!("{BODY}\\newpage\nMore of it.\n\n{BODY}");
    for (class, body, blocks) in [
        ("{article}", BODY, 7),
        ("[twocolumn]{article}", &two, 14),
        ("{article}\\usepackage[margin=0.5in]{geometry}", BODY, 7),
    ] {
        let tex = format!("\\documentclass{class}\n\\begin{{document}}\n{body}\\end{{document}}\n");
        let (doc, cx) = open(cx, scratch("one-side", &tex), "main.tex", blocks);
        cx.simulate_resize(gpui_kit::size(px(1500.0), px(1700.0)));
        for zoom in [0.5, 1.0, 2.0] {
            doc.update_in(cx, |d, window, cx| {
                d.set_zoom(zoom, None, window, cx);
                d.scroll.set_offset(Default::default());
            });
            cx.run_until_parked();
            let (rows, origin) = cx.read(|cx| {
                let d = doc.read(cx);
                let pages = d.page_bounds.take();
                d.page_bounds.set(pages.clone());
                (
                    d.blocks.rows_on(1),
                    pages.iter().find(|p| p.0 == 1).unwrap().1.origin,
                )
            });
            let place = |x: f64, y: f64| {
                let zoomed = |sp: f64| px((sp / SP_PER_BP) as f32 * zoom);
                origin + point(zoomed(x), zoomed(y))
            };
            let middle = 306.0 * SP_PER_BP;
            for right in [false, true] {
                let mut lines: Vec<_> = rows.iter().collect();
                lines.retain(|(_, r)| (class.starts_with('[') && r[0] > middle) == right);
                lines.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
                let mut side = None;
                for w in lines.windows(2) {
                    let ((a, over), (b, under)) = (w[0], w[1]);
                    let what = format!("{class} at {zoom}, blocks {a} and {b}, right {right}");
                    let beside = place((under[0] + under[2]) / 2.0, (under[1] + under[3]) / 2.0);
                    let plus = hover(cx, &doc, beside).expect(&what);
                    assert_eq!(*side.get_or_insert(plus.x), plus.x, "{what}: beside {b}");
                    // (or between two lines of one block)
                    let from = place((over[0] + over[2]) / 2.0, (over[3] + under[1]) / 2.0);
                    let plus = hover(cx, &doc, from).expect(&what);
                    assert_eq!(side, Some(plus.x), "{what}: between them");
                    if a == b {
                        continue;
                    }
                    for slant in [0.0, -6.0, 6.0] {
                        let way = plus + point(px(0.0), px(slant * zoom)) - from;
                        for i in 0..=40 {
                            let at = from + way * (i as f32 / 40.0);
                            let now = hover(cx, &doc, at);
                            assert_eq!(now, Some(plus), "{what}: {slant}, {i} of 40 on the way");
                        }
                    }
                }
            }
        }
    }
}

/// A new block asked for while an edit is on its way to the page waits, and goes where it was
/// asked for. A picture put in it lands selected, with its handles.
#[gpui_kit::test]
#[ignore]
fn a_picture_lands_selected(cx: &mut TestAppContext) {
    let dir = scratch("lands", DOC);
    let (doc, cx) = open(cx, dir.clone(), "main.tex", 3);
    doc.update_in(cx, |d, window, cx| {
        let one = d.blocks[0].range.start;
        d.set_caret(one, cx);
        d.type_text("A", false, cx);
        assert!(d.spans_pending > 0);
        d.insert_item(&TEXT, Spot::Below(1), window, cx);
        assert!(!d.in_blank(), "waits");
    });
    wait(cx, &doc, "the empty block", |d| d.in_blank());
    // (what the file chooser ends with)
    doc.update(cx, |d, cx| d.insert_pictures(&[dir.join("pic.png")], cx));
    wait(cx, &doc, "the picture selected", |d| {
        d.selection().is_some()
    });
    cx.read(|cx| {
        let d = doc.read(cx);
        let (lo, hi) = d.selection().unwrap();
        assert_eq!(lo, hi);
        let start = d.blocks[lo].range.start;
        let before = d.source[..start].trim_end();
        assert!(d.source[start..].starts_with("\\begin{figure}"));
        assert!(before.ends_with("Two is short."), "{before}");
    });
}

/// A document with no text is a sheet to type on, not a failure; emptied again, one again.
#[gpui_kit::test]
#[ignore]
fn an_empty_document_is_a_sheet(cx: &mut TestAppContext) {
    let tex = "\\documentclass{article}\n\\begin{document}\n\n\\end{document}\n";
    let (doc, cx) = start(cx, scratch("sheet", tex), "main.tex");
    let sheet = |d: &Doc| d.in_blank() && d.preview.pages.len() == 1;
    wait(cx, &doc, "the sheet", sheet);
    cx.read(|cx| {
        let d = doc.read(cx);
        assert!(!d.typeset_failed && d.status.is_empty(), "{}", d.status);
    });
    cx.update(|window, _| window.activate_window());
    doc.update_in(cx, |d, window, cx| d.focus.focus(window, cx));
    cx.simulate_input("Hello");
    assert_eq!(src(cx, &doc), tex.replace("\n\n", "\nHello\n"));
    wait(cx, &doc, "the text on its page", |d| {
        d.blocks.len() == 1 && !d.blocks[0].rows.is_empty()
    });
    calm(cx, &doc);
    doc.update_in(cx, |d, window, cx| d.undo(window, cx));
    assert_eq!(src(cx, &doc), tex);
    wait(cx, &doc, "the sheet again", sheet);
}

/// The menu of what can be added leaves the new line and the paragraph it is beside in view: over
/// them near the window's bottom, under them elsewhere, and under the paragraph below a new line over
/// it. Of a long paragraph it leaves the nearest line.
#[gpui_kit::test]
#[ignore]
fn the_menu_covers_neither_the_new_line_nor_its_paragraph(cx: &mut TestAppContext) {
    let paragraph = |i| match i {
        20 => format!("Paragraph {i}. {}\n\n", "Many more words. ".repeat(40)),
        _ => format!("Paragraph {i}.\n\n"),
    };
    let paragraphs: String = (1..=22).map(paragraph).collect();
    let tex =
        format!("\\documentclass{{article}}\n\\begin{{document}}\n{paragraphs}\\end{{document}}\n");
    let (doc, cx) = open(cx, scratch("menu-place", &tex), "main.tex", 21);
    cx.simulate_resize(gpui_kit::size(px(900.0), px(1000.0)));
    cx.run_until_parked();
    // the block, the room under it, over or under it, and whether the menu opens upwards
    for (ix, room, above, up) in [
        (21, 90.0, false, true),
        (19, 90.0, false, true),
        (3, 600.0, false, false),
        (3, 600.0, true, false),
        (21, 90.0, true, true),
    ] {
        let bottom = at(cx, &doc, ix, 0.0, 1).y;
        cx.simulate_resize(gpui_kit::size(px(900.0), bottom + px(room)));
        cx.run_until_parked();
        doc.update_in(cx, |d, window, cx| {
            let spot = match above {
                true => Spot::Above(ix),
                false => Spot::Below(ix),
            };
            d.add_at(spot, window, cx)
        });
        cx.run_until_parked();
        // (its size is known from the first frame on)
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        }
        let menu = cx.debug_bounds("insert-menu").expect("the menu");
        let (top, bottom) = (at(cx, &doc, ix, 0.0, -1).y, at(cx, &doc, ix, 0.0, 1).y);
        let (new, line, last) = cx.read(|cx| {
            let d = doc.read(cx);
            let room = d.blank_room().unwrap();
            let zoomed = |v: f64| px((v / SP_PER_BP) as f32 * d.zoom);
            let last = d.blocks[ix].rows.last().unwrap().bbox;
            let page = bottom - zoomed(last[3]);
            let new = page + zoomed(room.base - 0.8 * room.size);
            (new, zoomed(room.gap), page + zoomed(last[1]))
        });
        let what = format!("block {ix}, above {above}: {menu:?}, {top:?} to {bottom:?}, {new:?}");
        // (a paragraph under the new line is moved down by it)
        match (up, above) {
            (true, true) => assert!(menu.bottom() <= new, "{what}"),
            (true, false) if ix == 19 => assert!(menu.bottom() <= last, "{what}"),
            (true, false) => assert!(menu.bottom() <= top, "{what}"),
            (false, true) => assert!(menu.top() >= bottom + line, "{what}"),
            (false, false) => assert!(menu.top() >= bottom + line - px(2.0), "{what}"),
        }
        doc.update_in(cx, |d, window, cx| d.leave_insert_menu(window, cx));
        cx.run_until_parked();
    }
}

/// What is drawn on a page: each line's box (bp), whether it is a paragraph's, and its text.
type Lines = Vec<([f64; 4], bool, String)>;

fn lines(d: &Doc, page: u32) -> Lines {
    let (own, live, _) = d.preview.page_parts(page);
    let line = |(r, live): (&crate::render::Row, bool)| {
        let l = &r.dl.lines[r.line];
        let (x, y) = (l.x + r.dx, l.y + r.dy);
        (
            [x, y - l.h, x + l.w, y + l.d].map(|v| v / SP_PER_BP),
            live || l.unit.is_some(),
            crate::document::glyphmap::plain_text_of(&[r]),
        )
    };
    let own = own.iter().map(|r| (r, false));
    let all = own.chain(live.iter().map(|r| (r, true)));
    let mut lines: Lines = all.map(line).collect();
    lines.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
    lines
}

/// No line is drawn over another.
fn covers_nothing(lines: &Lines, what: &str) {
    for (i, (a, _, text)) in lines.iter().enumerate() {
        for (b, _, under) in &lines[i + 1..] {
            let beside = a[2] <= b[0] || b[2] <= a[0];
            assert!(
                beside || (b[3] - a[3]).abs() > 7.0,
                "{what}: {under:?} over {text:?}"
            );
        }
    }
}

/// A page with a TikZ picture is drawn from the PDF, so nothing on it moves: a new paragraph keeps
/// its room there, a line more for each it wraps to, until LaTeX has placed it.
#[gpui_kit::test]
#[ignore]
fn a_new_paragraph_by_a_drawing_keeps_its_room(cx: &mut TestAppContext) {
    let tex = "\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\nFirst words.\n\n\
        Last words.\n\n\\begin{tikzpicture}\n  \\draw (0,0) -- (2,1);\n\\end{tikzpicture}\n\\end{document}\n";
    let (doc, cx) = open(cx, scratch("by-a-drawing", tex), "main.tex", 1);
    cx.update(|window, _| window.activate_window());
    assert!(cx.read(|cx| doc.read(cx).preview.inexact.contains(&1)));
    doc.update_in(cx, |d, window, cx| {
        d.focus.focus(window, cx);
        d.at_spot(Spot::Below(0), window, cx, |_, _, _| {});
    });
    let words =
        "New words typed at once until the line is full and wraps to a second line of the page";
    let (mut open, mut more) = (0, 0.0);
    for (at, letter) in words.char_indices() {
        cx.simulate_input(letter.encode_utf8(&mut [0; 4]));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.read(|cx| {
            let d = doc.read(cx);
            match d.room.is_some() {
                true => (open, more) = (open + 1, d.wrapped),
                false => covers_nothing(&lines(d, 1), &words[..=at]),
            }
        });
    }
    assert!(open > 60, "the room was open for {open} letters");
    assert!(more > 10.0 * SP_PER_BP, "with a second line");
    // (its picture is drawn off the test's thread, and the room closes as the page is)
    let until = Instant::now() + Duration::from_secs(60);
    while cx.read(|cx| doc.read(cx).room.is_some()) {
        assert!(Instant::now() < until, "the room stays open");
        std::thread::sleep(Duration::from_millis(20));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
    cx.read(|cx| covers_nothing(&lines(doc.read(cx), 1), "at the end"));
}

/// How a new paragraph is written.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Written {
    Typed,
    /// By an input method, all at once after it was composed.
    Composed,
    /// With Track Changes on.
    Tracked,
}

/// A paragraph typed under a short one until its line wraps, and one after it: at no letter is a line
/// drawn over another, the footnote, the page number and the other column stay, and so does the next
/// page. Undone, all is as it was: `cargo test a_new_paragraph_wraps -- --ignored`.
#[gpui_kit::test]
#[ignore]
fn a_new_paragraph_wraps_and_covers_nothing(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler as _;
    const WORDS: &str =
        "New words typed at once until the line is full and wraps to a second line of the page";
    let par = "Plain words that run on for a few lines of the page. ".repeat(4);
    for (i, (columns, written)) in [
        ("", Written::Typed),
        ("[twocolumn]", Written::Typed),
        ("", Written::Composed),
        ("[twocolumn]", Written::Composed),
        ("", Written::Tracked),
        ("[twocolumn]", Written::Tracked),
    ]
    .into_iter()
    .enumerate()
    {
        let what = format!("{columns} {written:?}");
        // (the windows before still have their rtex)
        let dir = format!("new-wraps-{i}");
        let rest = format!("{par}\n\n").repeat(if columns.is_empty() { 3 } else { 14 });
        let tex = format!(
            "\\documentclass{columns}{{article}}\n\\usepackage{{changes}}\n\\begin{{document}}\n{par}\n\n\
             Short one.\\footnote{{A note at the foot.}}\n\n{rest}\\newpage\n\nThe next page.\n\\end{{document}}\n"
        );
        let (doc, cx) = open(cx, scratch(&dir, &tex), "main.tex", 4);
        cx.update(|window, _| window.activate_window());
        doc.update_in(cx, |d, window, cx| {
            if written == Written::Tracked {
                d.toggle_tracking("Alex", window, cx);
            }
            d.focus.focus(window, cx);
        });
        calm(cx, &doc);
        let base = src(cx, &doc);
        let shown =
            |cx: &mut VisualTestContext| cx.read(|cx| [1, 2, 3].map(|n| lines(doc.read(cx), n)));
        let before = shown(cx);
        let short = cx.read(|cx| {
            let d = doc.read(cx);
            let short = |b: &crate::document::Block| d.source[b.range.clone()].starts_with("Short");
            d.blocks.iter().position(short).unwrap()
        });
        // (LaTeX rounds places a little differently from run to run)
        let same = |now: &Lines, was: &Lines, at: &str| {
            let near =
                |a: &[f64; 4], b: &[f64; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.1);
            let mut lines = now.iter().zip(was);
            let same = now.len() == was.len() && lines.all(|(a, b)| near(&a.0, &b.0) && a.2 == b.2);
            assert!(same, "{what} at {at:?}: {now:?} was {was:?}");
        };
        let new_rows = |d: &Doc| -> Vec<usize> {
            let new = |b: &&crate::document::Block| d.source[b.range.clone()].contains("New words");
            let new = d.blocks.iter().filter(new);
            new.map(|b| b.rows.len()).collect()
        };
        let foot = |page: &Lines| -> Lines { page.iter().filter(|l| !l.1).cloned().collect() };
        let right = |page: &Lines| -> Lines {
            let middle = 306.0;
            page.iter().filter(|l| l.0[0] > middle).cloned().collect()
        };
        assert!(!foot(&before[0]).is_empty(), "{what}: a footnote");
        assert_eq!(right(&before[0]).is_empty(), columns.is_empty(), "{what}");
        let last = std::cell::RefCell::new((0, before.clone()));
        let check = |cx: &mut VisualTestContext, at: &str| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            // (until rtex has answered, the picture of the page is moved, not its lines)
            if cx.read(|cx| doc.read(cx).room.is_some()) {
                return;
            }
            let now = shown(cx);
            covers_nothing(&now[0], &format!("{what} at {at:?}"));
            same(&foot(&now[0]), &foot(&before[0]), at);
            // the other column and the next pages, but for a full run
            let run = cx.read(|cx| doc.read(cx).layout_version);
            let mut last = last.borrow_mut();
            if last.0 == run {
                same(&right(&now[0]), &right(&last.1[0]), at);
                same(&now[1], &last.1[1], at);
                same(&now[2], &last.1[2], at);
            }
            *last = (run, now);
        };
        doc.update_in(cx, |d, window, cx| {
            d.at_spot(Spot::Below(short), window, cx, |_, _, _| {})
        });
        check(cx, "the empty block");
        for (i, first) in ["", "And then "].into_iter().enumerate() {
            let words = format!("{first}{WORDS}");
            if i == 1 {
                doc.update(cx, |d, cx| d.enter(false, cx));
            }
            if written == Written::Composed {
                doc.update_in(cx, |d, window, cx| {
                    d.replace_and_mark_text_in_range(None, &words, None, window, cx)
                });
                check(cx, "composed");
                if i == 0 {
                    let more = cx.read(|cx| doc.read(cx).wrapped);
                    assert!(more > 10.0 * SP_PER_BP, "{what}: room for the second line");
                }
                doc.update_in(cx, |d, window, cx| {
                    d.replace_text_in_range(None, &words, window, cx)
                });
                assert_eq!(src(cx, &doc).matches(&words).count(), 1, "{what}");
            } else {
                for (at, letter) in words.char_indices() {
                    cx.simulate_input(letter.encode_utf8(&mut [0; 4]));
                    check(cx, &words[..=at]);
                }
            }
            // rtex has answered, no full run has: the lines are where they stay
            wait(cx, &doc, &format!("{what}: the lines"), |d| {
                d.spans_pending == 0 && new_rows(d) == vec![2; i + 1]
            });
            check(cx, "the end");
        }
        calm(cx, &doc);
        check(cx, "the full run");
        assert_eq!(cx.read(|cx| new_rows(doc.read(cx))), [2, 2], "{what}");
        for _ in 0..60 {
            if src(cx, &doc) == base {
                break;
            }
            doc.update_in(cx, |d, window, cx| d.undo(window, cx));
            check(cx, "undone");
        }
        assert_eq!(src(cx, &doc), base, "{what}: undone");
        calm(cx, &doc);
        for (now, was) in shown(cx).iter().zip(&before) {
            same(now, was, "undone");
        }
    }
}
