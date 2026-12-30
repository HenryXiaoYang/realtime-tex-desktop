// The abstract, the keywords and a new table of a paper in the class of each journal: typed on the
// page, printed there with the caret after them, and taken back by one undo each.
use super::*;
use crate::document::classes;
use crate::document::front::Part;

const TITLE: &str = "\\title{Copper Rods}\n\\author{Ada Lovelace}\n";
const REST: &str = "\n\\section{Method}\nWe warm one end of the rod.\n\nIt cools when the lamp is off.\n\\end{document}\n";
const ABSTRACT: &str = "Heat moves along a rod, and faster than was thought. We measure how fast, in copper and in brass, and compare it with the old theory of it.";

/// The class, what is before `\begin{document}` and what opens the text.
const PAPERS: &[(&str, &str, &str)] = &[
    ("{article}", TITLE, "\\maketitle\n"),
    ("[twocolumn]{article}", TITLE, "\\maketitle\n"),
    ("{report}", TITLE, "\\maketitle\n"),
    ("[conference]{IEEEtran}", TITLE, "\\maketitle\n"),
    ("[journal,onecolumn]{IEEEtran}", TITLE, "\\maketitle\n"),
    (
        "[preprint,12pt]{elsarticle}",
        "",
        "\\begin{frontmatter}\n\\title{Copper Rods}\n\\author{Ada Lovelace}\n\\end{frontmatter}\n",
    ),
    (
        "[5p,twocolumn]{elsarticle}",
        "",
        "\\begin{frontmatter}\n\\title{Copper Rods}\n\\author{Ada Lovelace}\n\\end{frontmatter}\n",
    ),
    (
        "[aps,prl,reprint]{revtex4-2}",
        "",
        "\\title{Copper Rods}\n\\author{Ada Lovelace}\n\\affiliation{London}\n\\maketitle\n",
    ),
    (
        "[aps,pra,preprint]{revtex4-2}",
        "",
        "\\title{Copper Rods}\n\\author{Ada Lovelace}\n\\affiliation{London}\n\\maketitle\n",
    ),
    (
        "[sigconf]{acmart}",
        "",
        "\\title{Copper Rods}\n\\author{Ada Lovelace}\n\\affiliation{\\institution{UCL}\\city{London}\\country{UK}}\n\\maketitle\n",
    ),
    (
        "[acmsmall]{acmart}",
        "",
        "\\title{Copper Rods}\n\\author{Ada Lovelace}\n\\affiliation{\\institution{UCL}\\city{London}\\country{UK}}\n\\maketitle\n",
    ),
    (
        "{llncs}",
        "\\title{Copper Rods}\n\\author{Ada Lovelace}\n\\institute{UCL}\n",
        "\\maketitle\n",
    ),
    (
        "{amsart}",
        "\\title{Copper Rods}\n\\author{Ada Lovelace}\n\\address{London}\n",
        "\\maketitle\n",
    ),
    ("{mnras}", TITLE, "\\maketitle\n"),
    ("[twocolumn]{ltjsarticle}", TITLE, "\\maketitle\n"),
    (
        "[man]{apa7}",
        "",
        "\\title{Copper Rods}\n\\shorttitle{Rods}\n\\authorsnames{Ada Lovelace}\n\\authorsaffiliations{UCL}\n\\maketitle\n",
    ),
];

/// Whether the caret stands right after the printed letter it is after in the source.
fn on_text(d: &Doc) -> bool {
    let off = d.caret.as_ref().unwrap().off;
    let stop = d.caret_stop().map(|(_, page, m, i)| (page, m.stops[i]));
    stop.zip(d.caret_spot())
        .is_some_and(|((page, stop), spot)| {
            (stop.off, page, stop.x, stop.y) == (off, spot.0, spot.1, spot.2)
        })
}

#[gpui_kit::test]
#[ignore]
fn a_papers_front_and_table_in_each_class(cx: &mut TestAppContext) {
    let only = std::env::var("RTD_ONLY").unwrap_or_default();
    let mut wrong = vec![];
    let papers = PAPERS.iter().filter(|p| p.0.contains(&only));
    for (n, (class, preamble, front)) in papers.enumerate() {
        let tex = format!("\\documentclass{class}\n{preamble}\\begin{{document}}\n{front}{REST}");
        // (a folder each: the papers before stay open, and two rtex in one build folder, which the app
        // never has, read each other's class)
        let dir = scratch(&format!("front-{n}"), &tex);
        let (doc, cx) = open(cx, dir, "main.tex", 1);
        cx.update(|w, _| w.activate_window());
        let errors = |cx: &mut VisualTestContext| {
            cx.read(|cx| {
                let d = doc.read(cx);
                // (rtex takes over the headings, which acmart reports in any paper)
                let ours = |m: &str| !m.contains("attempt to redefine");
                let mut errors = d.problems.iter().filter(|p| p.severity == "error");
                let error = errors.find(|p| ours(&p.message));
                error.map(|p| format!("{p:?}"))
            })
        };
        let before = src(cx, &doc);
        if let Some(e) = errors(cx) {
            wrong.push(format!("{class}: before: {e}"));
        }
        for (part, typed, prints) in [
            (Part::Abstract, ABSTRACT, "old theory of it"),
            (Part::Keywords, "heat, copper, rods", "rods"),
        ] {
            let was = src(cx, &doc);
            doc.update_in(cx, |d, w, cx| d.go_front(part, classes::of(&was), w, cx));
            wait(cx, &doc, "the empty one", |d| d.in_blank());
            let room = cx.read(|cx| doc.read(cx).blank_room());
            let title = cx.read(|cx| {
                let d = doc.read(cx);
                let (own, ..) = d.preview.page_parts(1);
                let line = own.iter().find(|r| {
                    let text = crate::document::glyphmap::plain_text_of(&[*r]);
                    text.to_lowercase().contains("copper rods")
                });
                line.map(|r| r.dl.lines[r.line].y)
            });
            match room.zip(title) {
                Some((r, title)) if (r.page, r.base) > (1, title) => {}
                r => {
                    let at = r.map(|(r, title)| (r.page, r.base, title));
                    wrong.push(format!("{class} {part:?}: opens at {at:?}"));
                }
            }
            for c in typed.chars() {
                cx.simulate_input(&c.to_string());
                cx.run_until_parked();
                std::thread::sleep(Duration::from_millis(5));
            }
            // (the page may have it a run later)
            let there = |d: &Doc| d.printed().contains(prints) && on_text(d);
            let until = Instant::now() + Duration::from_secs(8);
            while Instant::now() < until && !cx.read(|cx| there(doc.read(cx))) {
                calm(cx, &doc);
            }
            let printed = cx.read(|cx| doc.read(cx).printed());
            if !printed.contains(prints) || errors(cx).is_some() {
                wrong.push(format!("{class} {part:?}: {:?} {printed}", errors(cx)));
            }
            if !cx.read(|cx| on_text(doc.read(cx))) {
                wrong.push(format!("{class} {part:?}: the caret is off the text"));
            }
            // a letter too many is taken back at once, wherever the page is with it
            let was = src(cx, &doc);
            cx.simulate_input("z");
            doc.update(cx, |d, cx| d.delete(true, cx));
            assert_eq!(src(cx, &doc), was, "{class}: the letter back");
            let until = Instant::now() + Duration::from_secs(8);
            while Instant::now() < until && !cx.read(|cx| there(doc.read(cx))) {
                calm(cx, &doc);
            }
            if part == Part::Keywords {
                // a comma too many goes as one, and Enter breaks nothing
                cx.simulate_input(",");
                doc.update(cx, |d, cx| d.delete(true, cx));
                assert_eq!(src(cx, &doc), was, "{class}: the comma back");
                doc.update(cx, |d, cx| d.enter(false, cx));
                calm(cx, &doc);
                if let Some(e) = errors(cx) {
                    wrong.push(format!("{class}: Enter in the keywords: {e}"));
                }
                while src(cx, &doc) != was {
                    doc.update_in(cx, |d, w, cx| d.undo(w, cx));
                }
                doc.update(cx, |d, cx| {
                    let at = d.source.find("rods").unwrap() + 4;
                    d.set_caret(at, cx)
                });
                calm(cx, &doc);
            }
        }
        let with_front = src(cx, &doc);
        let at = with_front.find("We warm").unwrap();
        doc.update(cx, |d, cx| {
            d.set_caret(at, cx);
            d.insert_table(3, 3, cx);
        });
        calm(cx, &doc);
        let table = src(cx, &doc);
        let printed = cx.read(|cx| doc.read(cx).printed());
        if !printed.contains("Column 3") || errors(cx).is_some() || printed.contains("htbp") {
            wrong.push(format!("{class} table: {:?} {printed}", errors(cx)));
        }
        doc.update_in(cx, |d, w, cx| d.undo(w, cx));
        assert_eq!(src(cx, &doc), with_front, "one undo takes the table");
        if let Ok(out) = std::env::var("RTD_OUT") {
            let name: String = class.chars().filter(char::is_ascii_alphanumeric).collect();
            std::fs::write(format!("{out}/{name}.tex"), &table).unwrap();
            std::fs::write(format!("{out}/{name}.before.tex"), &before).unwrap();
        }
        for _ in 0..60 {
            if src(cx, &doc) == before {
                break;
            }
            doc.update_in(cx, |d, w, cx| d.undo(w, cx));
        }
        assert_eq!(src(cx, &doc), before, "{class}: all undone");
        println!("{class}: done, {} wrong so far", wrong.len());
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
