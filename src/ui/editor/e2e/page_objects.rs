//! Run with RTEX_BIN and LuaLaTeX available: cargo test --release page_objects -- --ignored
use super::{calm, menu::on_page, open, scratch, src, wait};
use crate::document::page_object::{self, Object};
use gpui_kit::{Modifiers, MouseButton, TestAppContext, point, px, size};

const SAMPLE: &str = r"\documentclass{article}
\usepackage{graphicx}
\begin{document}
\noindent Public transport may also be under-provided because some services have high fixed costs, for example maintenance of infrastructure. On routes with low passenger numbers, such as those in rural areas, ticket revenue may not cover the cost of providing the service. A firm may therefore decide not to operate the route, even if its total social benefits exceed its total social costs. This can leave some communities with less access.

The price is $x^2+y^2$ with the following result:
\[ E=mc^2 \]

\begin{figure}[htbp]
  \centering
  \includegraphics[width=0.16\linewidth]{pic.png}
  \caption{A test}
  \label{fig:cost}
\end{figure}

A final paragraph.
\end{document}
";

#[gpui_kit::test]
#[ignore]
fn page_objects_on_real_pages(cx: &mut TestAppContext) {
    let root = scratch("page-objects", SAMPLE);
    eprintln!("Page objects fixture: {}", root.display());
    let (doc, cx) = open(cx, root.clone(), "main.tex", 2);
    cx.simulate_resize(size(px(1000.), px(1250.)));
    cx.update(|_, cx| crate::ui::bind_keys(cx));
    calm(cx, &doc);
    let original_rows = cx.read(|cx| doc.read(cx).blocks[0].rows.len());
    let (a, b) = cx.read(|cx| {
        let d = doc.read(cx);
        let at = |x, y| on_page(d, x * 65781.76, y * 65781.76);
        (at(237., 220.), at(347., 120.))
    });
    let left = MouseButton::Left;
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    let plain = Modifiers::default();
    doc.update_in(cx, |d, w, c| d.arm_page_line(1, w, c));
    cx.run_until_parked();
    cx.simulate_mouse_down(a, left, plain);
    let mut times = vec![];
    for i in 0..32 {
        let start = std::time::Instant::now();
        cx.simulate_mouse_move(b + point(px((31 - i) as f32), px(0.)), Some(left), plain);
        cx.update(|w, c| w.draw(c).clear(c));
        times.push(start.elapsed());
        cx.read(|c| {
            let d = doc.read(c);
            assert!(
                d.wrap_preview(1, false).is_some(),
                "line must part the text before TeX"
            );
            assert_eq!(d.source.as_str(), SAMPLE);
        });
    }
    times.sort();
    eprintln!(
        "line wrap to draw: p95 {:?}, max {:?}",
        times[30], times[31]
    );
    assert!(times[31] < std::time::Duration::from_millis(50));
    cx.simulate_mouse_move(b, Some(left), plain);
    assert!(cx.read(|c| doc.read(c).dragging_object()));
    // Wait during the drag: the pages change, but autosave and undo still see the original.
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(320));
    cx.run_until_parked();
    calm(cx, &doc);
    cx.read(|c| {
        let d = doc.read(c);
        assert_eq!(d.to_write(), SAMPLE);
        assert_eq!(page_object::read(&d.source).len(), 1);
        assert!(d.blocks[0].rows.len() > original_rows);
    });
    let edits = cx.read(|c| doc.read(c).edits_sent);
    cx.simulate_mouse_up(b, left, plain);
    assert_eq!(
        cx.read(|c| doc.read(c).edits_sent),
        edits,
        "mouse-up must not roll back and reapply the preview"
    );
    calm(cx, &doc);
    let drawn = src(cx, &doc);
    std::fs::write(root.join("drawn.tex"), &drawn).unwrap();
    let objects = page_object::read(&drawn);
    assert_eq!(objects.len(), 1);
    assert!(objects[0].wrap && objects[0].tips == 1);
    cx.read(|cx| {
        let d = doc.read(cx);
        assert!(
            !d.typeset_failed && !d.status.contains("LaTeX"),
            "{} {}",
            d.status,
            d.log
        );
        assert!(d.printed().contains("transport"));
        assert!(
            d.blocks[0].rows.len() > original_rows,
            "The first page must actually reflow"
        );
        let job = d.page_job(1, 2. / 65781.76, None).unwrap();
        let (w, h, mut bytes) = crate::render::render(&mut d.resources.lock().unwrap(), &job);
        for p in bytes.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        image::save_buffer(
            root.join("preview.png"),
            &bytes,
            w,
            h,
            image::ColorType::Rgba8,
        )
        .unwrap();
    });
    let moved = b + point(px(47.), px(7.));
    cx.simulate_mouse_down(b, left, plain);
    cx.simulate_mouse_move(moved, Some(left), shift);
    cx.read(|c| {
        let d = doc.read(c);
        assert_eq!(d.visible_objects().count(), 1);
        assert_ne!(
            d.visible_objects().next().unwrap().points,
            objects[0].points
        );
    });
    cx.simulate_mouse_up(moved, left, shift);
    let changed = page_object::read(&src(cx, &doc));
    assert!(!changed[0].wrap);
    assert_eq!(changed[0].points[..2], objects[0].points[..2]);
    assert_ne!(changed[0].points[2..], objects[0].points[2..]);
    doc.update_in(cx, |d, w, c| d.undo(w, c));
    assert_eq!(src(cx, &doc), drawn);
    calm(cx, &doc);
    // A cancelled provisional drag must not leak into the source or next save.
    cx.simulate_mouse_down(a, left, plain);
    cx.simulate_mouse_move(a + point(px(54.), px(-9.)), Some(left), plain);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(320));
    cx.run_until_parked();
    assert_ne!(src(cx, &doc), drawn);
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(a, left, plain);
    assert_eq!(src(cx, &doc), drawn);
    calm(cx, &doc);
    // Select the shaft, then change thickness, colour, pattern and tips by pointer.
    let mid = point((a.x + b.x) / 2., (a.y + b.y) / 2.);
    let click = |cx: &mut gpui_kit::VisualTestContext, pos| {
        cx.simulate_mouse_down(pos, left, plain);
        cx.simulate_mouse_up(pos, left, plain);
        cx.run_until_parked();
    };
    click(cx, mid);
    click(cx, point(a.x + px(98.), b.y - px(24.)));
    let top = if f32::from(b.y - cx.read(|c| on_page(doc.read(c), 0., 0.)).y) > 162. {
        b.y - px(162.)
    } else {
        a.y + px(10.)
    };
    for (x, y) in [(210., 55.), (186., 81.), (126., 107.), (166., 133.)] {
        click(cx, point(a.x + px(x), top + px(y)));
    }
    let drawn = src(cx, &doc);
    let styled = page_object::read(&drawn);
    let o = &styled[0];
    assert_eq!(
        (o.style.width, o.style.color, o.style.pattern, o.tips),
        (30, 0x2563eb, 1, 2)
    );
    cx.simulate_keystrokes("escape");
    calm(cx, &doc);
    let ix = cx.read(|c| {
        let d = doc.read(c);
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].starts_with("\\begin{figure}"))
            .unwrap()
    });
    doc.update(cx, |d, c| d.set_selection(ix, ix, c));
    cx.run_until_parked();
    let button = cx.read(|c| {
        let d = doc.read(c);
        let [x, y, _, _] = d.image_box().unwrap().rect;
        on_page(d, x, y) + point(px(136.), px(-44.))
    });
    cx.simulate_mouse_down(button, left, plain);
    cx.simulate_mouse_up(button, left, plain);
    let free = src(cx, &doc);
    std::fs::write(root.join("free.tex"), &free).unwrap();
    let image = page_object::read(&free)
        .into_iter()
        .find(|o| o.picture.is_some())
        .expect("Free + wrap button");
    assert!(image.wrap);
    calm(cx, &doc);
    let center = |o: &Object| {
        let [x, y, u, v] = o.points.map(f64::from);
        ((x + u) / 2., (y + v) / 2.)
    };
    let (from, to) = cx.read(|cx| {
        let d = doc.read(cx);
        let (x, y) = center(&image);
        (
            on_page(d, x, y),
            on_page(d, 381. * 65781.76, 177. * 65781.76),
        )
    });
    cx.simulate_mouse_down(from, left, plain);
    let mut times = vec![];
    for i in 0..32 {
        let start = std::time::Instant::now();
        cx.simulate_mouse_move(to + point(px((31 - i) as f32), px(0.)), Some(left), plain);
        cx.update(|w, c| w.draw(c).clear(c));
        times.push(start.elapsed());
        assert!(
            cx.read(|c| doc.read(c).wrap_preview(1, false).is_some()),
            "picture must part the text before TeX"
        );
    }
    times.sort();
    eprintln!(
        "picture wrap to draw: p95 {:?}, max {:?}",
        times[30], times[31]
    );
    assert!(times[31] < std::time::Duration::from_millis(50));
    cx.simulate_mouse_move(to, Some(left), plain);
    cx.simulate_mouse_up(to, left, plain);
    let after = src(cx, &doc);
    std::fs::write(root.join("after.tex"), &after).unwrap();
    let moved = page_object::read(&after)
        .into_iter()
        .find(|o| o.picture.is_some())
        .unwrap();
    assert!((center(&moved).0 / 65781.76 - 381.).abs() < 1.);
    calm(cx, &doc);
    cx.read(|c| {
        let d = doc.read(c);
        assert!(
            !d.typeset_failed && !d.status.contains("LaTeX"),
            "{} {}",
            d.status,
            d.log
        );
    });
    cx.read(|cx| {
        let d = doc.read(cx);
        let job = d.page_job(1, 2. / 65781.76, None).unwrap();
        let (w, h, mut bytes) = crate::render::render(&mut d.resources.lock().unwrap(), &job);
        for p in bytes.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        assert!(d.object_ink(1, false).is_some());
        assert!(d.object_ink(1, true).is_some());
        assert_eq!(
            d.visible_objects().filter(|o| o.picture.is_none()).count(),
            1
        );
        assert!(
            !bytes
                .chunks_exact(4)
                .any(|p| p[2] > 180 && p[0] < 90 && p[1] < 150),
            "line must not be baked into the interactive page"
        );
        image::save_buffer(root.join("both.png"), &bytes, w, h, image::ColorType::Rgba8).unwrap();
        let at = (354 * w + 762) as usize * 4;
        assert!(
            bytes[at] > 200 && bytes[at + 1] < 50,
            "missing image at chosen point"
        );
    });
    let pdf = root.join("result.pdf");
    doc.update(cx, |d, c| {
        d.rtex.as_mut().unwrap().export_pdf(&pdf);
        d.export_started(&pdf, c);
    });
    wait(cx, &doc, "export", |d| d.exporting.is_none());
    assert!(pdf.is_file(), "{}", cx.read(|c| doc.read(c).log.clone()));
    let exported = crate::render::pdf_page(&pdf, 0, 1224, 1584, true).unwrap();
    let blue = exported
        .data()
        .chunks_exact(4)
        .filter(|p| p[2] > 180 && p[0] < 90 && p[1] < 150)
        .count();
    assert!(
        blue > 500,
        "missing styled TikZ line in clean export ({blue} blue pixels)"
    );
    doc.update(cx, |d, c| assert!(d.remove_object(true, c)));
    assert_eq!(src(cx, &doc), drawn);
    doc.update_in(cx, |d, w, c| d.undo(w, c));
    assert_eq!(src(cx, &doc), after);
}

// Check underlying words, not just a white background painted over them.
#[gpui_kit::test]
#[ignore]
fn wrap_button_reserves_a_band_between_paragraphs(cx: &mut TestAppContext) {
    for (kind, block) in [
        (
            "table",
            r"\begin{table}[ht]\centering\begin{tabular}{|c|c|}\hline A & B \\ \hline 1 & 2 \\ \hline\end{tabular}\end{table}",
        ),
        ("picture", r"\includegraphics{pic.png}"),
        (
            "graph",
            r"\begin{tikzpicture}\begin{axis}[width=5cm,height=3cm]\addplot coordinates {(0,1) (1,2) (2,0)};\end{axis}\end{tikzpicture}",
        ),
        (
            "diagram",
            r"\begin{tikzpicture}\draw (0,0) rectangle (3,1);\end{tikzpicture}",
        ),
    ] {
        let upper = if kind == "table" { 38 } else { 56 };
        let body = format!(
            r"\documentclass[11pt]{{article}}
\usepackage[letterpaper,margin=80bp]{{geometry}}
\usepackage{{graphicx,pgfplots}}
\pagestyle{{empty}}
\begin{{document}}
\noindent FirstStart {} FirstEnd.

\noindent NextStart {} NextEnd.

{block}

LastMarker.
\end{{document}}",
            "alpha ".repeat(upper),
            "bravo ".repeat(56)
        );
        let at = body.find(block).unwrap();
        let object = Object {
            id: 1,
            page: 1,
            points: [196., 110., 416., 196.].map(|v| (v * 65781.76_f64).round() as i32),
            tips: 0,
            style: Default::default(),
            wrap: true,
            picture: Some(block.into()),
        };
        let source =
            page_object::change(&body, 1, Some(object), Some(at..at + block.len()), false).unwrap();
        let root = scratch(&format!("between-{kind}"), &source);
        let (doc, cx) = open(cx, root.clone(), "main.tex", 1);
        cx.simulate_resize(size(px(1100.), px(1200.)));
        calm(cx, &doc);
        let click = |cx: &mut gpui_kit::VisualTestContext, pos| {
            cx.simulate_mouse_down(pos, MouseButton::Left, Modifiers::default());
            cx.simulate_mouse_up(pos, MouseButton::Left, Modifiers::default());
            cx.run_until_parked();
        };
        if kind == "table" {
            let pdf = cx.read(|c| doc.read(c).layout_pdf().unwrap());
            let extract = |x: &str, width: &str| {
                let out = std::process::Command::new("pdftotext")
                    .args(["-x", x, "-y", "110", "-W", width, "-H", "86"])
                    .arg(&pdf)
                    .arg("-")
                    .output()
                    .unwrap();
                assert!(out.status.success());
                String::from_utf8(out.stdout).unwrap()
            };
            for words in [extract("80", "116"), extract("416", "116")] {
                assert!(
                    words.contains("alpha") && words.contains("bravo"),
                    "both paragraphs must use the side slots: {words}"
                );
            }
            let under = extract("196", "220");
            assert!(
                !under.contains("alpha") && !under.contains("bravo"),
                "{under}"
            );
        }
        let corner = cx.read(|c| on_page(doc.read(c), 196. * 65781.76, 110. * 65781.76));
        click(cx, corner + point(px(12.), px(12.)));
        let start = std::time::Instant::now();
        click(cx, corner + point(px(25.), px(-25.)));
        cx.update(|w, c| w.draw(c).clear(c));
        eprintln!("{kind} Wrap off to scene: {:?}", start.elapsed());
        let off = src(cx, &doc);
        let o = &page_object::read(&off)[0];
        assert!(!o.wrap, "{kind}: toggle");
        let [_, top, _, bottom] = o.points.map(|x| x as f64 / 65781.76);
        assert!(
            cx.read(|c| doc.read(c).wrap_preview(1, false).is_some()),
            "{kind} first frame"
        );
        calm(cx, &doc);
        let pdf = root.join("export.pdf");
        let layout = root.join("layout.pdf");
        doc.update(cx, |d, c| {
            assert!(
                !d.typeset_failed && !d.log.contains("RTD wrap: no room"),
                "{kind}: {}",
                d.log
            );
            std::fs::copy(d.layout_pdf().unwrap(), &layout).unwrap();
            d.rtex.as_mut().unwrap().export_pdf(&pdf);
            d.export_started(&pdf, c);
        });
        wait(cx, &doc, "band PDF", |d| d.exporting.is_none());
        for file in [layout, pdf] {
            let result = std::process::Command::new("pdftotext")
                .arg("-bbox")
                .arg(&file)
                .arg("-")
                .output()
                .unwrap();
            assert!(result.status.success());
            let text = String::from_utf8(result.stdout).unwrap();
            for (word, above) in [("alpha", true), ("bravo", false)] {
                let mut count = 0;
                for line in text
                    .lines()
                    .filter(|line| line.contains(&format!(">{word}</word>")))
                {
                    let coord = |name: &str| {
                        line.split_once(name)
                            .unwrap()
                            .1
                            .split('"')
                            .next()
                            .unwrap()
                            .parse::<f64>()
                            .unwrap()
                    };
                    let y = coord("yMin=\"");
                    let v = coord("yMax=\"");
                    assert!(
                        if above {
                            v <= top + 1.
                        } else {
                            y >= bottom - 1.
                        },
                        "{kind}: band {top}..{bottom}: {line}"
                    );
                    count += 1;
                }
                assert_eq!(count, if above { upper } else { 56 }, "{kind} {word}");
            }
            assert!(text.contains("LastMarker"));
        }
        doc.update_in(cx, |d, w, c| d.undo(w, c));
        assert_eq!(src(cx, &doc), source);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[gpui_kit::test]
#[ignore]
fn wide_table_keeps_overflow_in_order(cx: &mut TestAppContext) {
    let table = r"\begin{tabular}{|l|r|}\hline TableMarker & Count \\ \hline Data & 42 \\ \hline\end{tabular}";
    for (top, tall, tail) in [(255, true, 500), (460, true, 0), (255, false, 500)] {
        let block = if tall {
            format!(
                r"\begin{{minipage}}{{\linewidth}}{}\end{{minipage}}",
                "extra word ".repeat(180)
            )
        } else {
            r"Here\footnote{A footnote.}".to_owned()
        };
        let source = format!(
            r"\documentclass[11pt]{{article}}
\usepackage[letterpaper,margin=80bp]{{geometry}}
\usepackage{{graphicx}}
\pagestyle{{empty}}
\begin{{document}}
\noindent {}

{block}

\noindent {}
\section{{Architecture Diagram}}
Description of the test.
\section{{Conclusion}}
{}

{table}

{} LastMarker.
\end{{document}}",
            "alpha ".repeat(54),
            "bravo ".repeat(54),
            "gamma ".repeat(62),
            "delta ".repeat(tail)
        );
        let at = source.find(table).unwrap();
        let o = Object {
            id: 1,
            page: 1,
            points: [72, top, 524, top + 152].map(|v| (v as f64 * 65781.76).round() as i32),
            tips: 0,
            style: Default::default(),
            wrap: true,
            picture: Some(table.into()),
        };
        let source =
            page_object::change(&source, 1, Some(o), Some(at..at + table.len()), false).unwrap();
        let root = scratch("wide-table", &source);
        let (doc, cx) = open(cx, root.clone(), "main.tex", 2);
        let pdf = root.join("export.pdf");
        let layout = root.join("layout.pdf");
        doc.update(cx, |d, c| {
            assert!(
                !d.typeset_failed && !d.log.contains("RTD wrap: no room"),
                "{}",
                d.log
            );
            std::fs::copy(d.layout_pdf().unwrap(), &layout).unwrap();
            d.rtex.as_mut().unwrap().export_pdf(&pdf);
            d.export_started(&pdf, c);
        });
        wait(cx, &doc, "wide table export", |d| d.exporting.is_none());
        for file in [layout, pdf] {
            let extract = |args: &[&str]| {
                let result = std::process::Command::new("pdftotext")
                    .args(args)
                    .arg(&file)
                    .arg("-")
                    .output()
                    .unwrap();
                assert!(result.status.success());
                String::from_utf8(result.stdout).unwrap()
            };
            let under = extract(&[
                "-f",
                "1",
                "-l",
                "1",
                "-x",
                "72",
                "-y",
                &top.to_string(),
                "-W",
                "452",
                "-H",
                "152",
            ]);
            assert_eq!(
                under.split_whitespace().collect::<Vec<_>>(),
                ["TableMarker", "Count", "Data", "42"],
                "{} at {top}",
                file.display()
            );
            let all = extract(&[]);
            for (marker, count) in [
                ("alpha", 54),
                ("bravo", 54),
                ("gamma", 62),
                ("delta", tail),
                ("extra", if tall { 180 } else { 0 }),
                ("footnote", usize::from(!tall)),
                ("TableMarker", 1),
                ("Conclusion", 1),
                ("LastMarker", 1),
            ] {
                assert_eq!(
                    all.matches(marker).count(),
                    count,
                    "{} {marker} at {top}: {all}",
                    file.display()
                );
            }
            assert!(
                all.find("alpha") < all.find("bravo")
                    && all.find("bravo") < all.find("Conclusion")
                    && all.find("Conclusion") < all.find("LastMarker")
            );
        }
        let _ = std::fs::remove_dir_all(root);
    }
}

// pdftotext reads the underlying text even when the foreground graphic hides it.
#[gpui_kit::test]
#[ignore]
fn crowded_picture_pages(cx: &mut TestAppContext) {
    let figure = r"\begin{figure}\centering\includegraphics{pic.png}\caption{Sample}\label{fig:sample}\end{figure}";
    let doc = r"\documentclass[11pt]{article}
\usepackage[letterpaper,left=80bp,right=80bp,top=65bp,bottom=65bp]{geometry}
\usepackage{graphicx}
\setlength{\parindent}{0pt}
\begin{document}
First page.\newpage
\section{Introduction}
A computer takes input, stores information, processes it and produces output. The CPU controls the main steps and uses memory. This report explains the CPU and GPU.
\section{The CPU}
The CPU is the main processor of a computer. It carries out instructions, performs arithmetic and logic operations, and controls the other parts of a computer. Registers hold small pieces of data temporarily. Cache is a small, fast memory close to the CPU.
\subsection{The Fetch--Decode--Execute Cycle}
The CPU repeats three steps:
\begin{enumerate}
\item \textbf{Fetch:} get the next instruction from memory.
\item \textbf{Decode:} work out what the instruction means.
\item \textbf{Execute:} carry out the instruction and store the result.
\end{enumerate}
\[\mathrm{Fetch}\to\mathrm{Decode}\to\mathrm{Execute}\to\mathrm{repeat}\]
\section{The Role of a GPU}
A GPU is a processor designed to do many similar calculations at the same time. This makes it useful for images, video, scientific models and artificial intelligence.
\subsection{GPU Features and Applications}
The main features are parallel processing, fast memory, and handling large amounts of data.
FIGURE
\begin{table}[htbp]\centering\caption{Applications}
\begin{tabular}{ll}\hline
ROWS
\hline\end{tabular}\end{table}
LastMarker
\end{document}".replace("FIGURE",figure).replace("ROWS", &(1..=14).map(|i|format!("Row{i:02} & Data \\\\\n")).collect::<String>());
    for (name, x, w, h) in [("small", 184, 174, 98), ("wide", 140, 362, 204)] {
        let o = Object {
            id: 1,
            page: 2,
            points: [x, 132, x + w, 132 + h].map(|v| (v as f64 * 65781.76).round() as i32),
            tips: 0,
            style: Default::default(),
            wrap: true,
            picture: Some(figure.into()),
        };
        let at = doc.find(figure).unwrap();
        let source =
            page_object::change(&doc, 1, Some(o), Some(at..at + figure.len()), false).unwrap();
        let root = scratch(&format!("crowded-{name}"), &source);
        eprintln!("crowded {name}: {}", root.display());
        let (doc, cx) = open(cx, root.clone(), "main.tex", 2);
        let pdf = root.join("export.pdf");
        let layout = root.join("layout.pdf");
        doc.update(cx, |d, c| {
            assert!(!d.log.contains("RTD wrap: no room"), "{}", d.log);
            std::fs::copy(d.layout_pdf().unwrap(), &layout).unwrap();
            d.rtex.as_mut().unwrap().export_pdf(&pdf);
            d.export_started(&pdf, c);
        });
        wait(cx, &doc, "PDF export", |d| d.exporting.is_none());
        for file in [layout, pdf] {
            let extract = |args: &[&str]| {
                let result = std::process::Command::new("pdftotext")
                    .args(args)
                    .arg(&file)
                    .arg("-")
                    .output()
                    .unwrap();
                assert!(result.status.success());
                String::from_utf8(result.stdout).unwrap()
            };
            let under = extract(&[
                "-f",
                "2",
                "-l",
                "2",
                "-x",
                &x.to_string(),
                "-y",
                "132",
                "-W",
                &w.to_string(),
                "-H",
                &(h + 27).to_string(),
            ]);
            assert_eq!(
                under.split_whitespace().collect::<Vec<_>>(),
                ["Figure", "1:", "Sample"],
                "{name}: {}",
                file.display()
            );
            let all = extract(&[]);
            for marker in ["Introduction", "LastMarker", "Row01", "Row14", "Sample"] {
                assert_eq!(all.matches(marker).count(), 1, "{marker}: {all}");
            }
            assert!(
                extract(&["-f", "3"]).contains("Row14"),
                "{name}: table did not move"
            );
            let img = crate::render::pdf_page(&file, 1, 612, 792, true).unwrap();
            let center = ((132 + h / 2) * 612 + x + w / 2) as usize * 4;
            assert_eq!(&img.data()[center..center + 3], &[255, 0, 0]);
        }
    }
}

#[gpui_kit::test]
#[ignore]
fn free_picture_reselects_before_and_after_reopening(app: &mut TestAppContext) {
    let root = scratch("repeated-picture", SAMPLE);
    let left = MouseButton::Left;
    let plain = Modifiers::default();
    let (doc, cx) = open(app, root, "main.tex", 2);
    cx.simulate_resize(size(px(1000.), px(1250.)));
    calm(cx, &doc);
    let ix = cx.read(|c| {
        let d = doc.read(c);
        d.blocks
            .iter()
            .position(|b| d.source[b.range.clone()].starts_with(r"\begin{figure}"))
            .unwrap()
    });
    doc.update(cx, |d, c| d.set_selection(ix, ix, c));
    cx.run_until_parked();
    let (origin, a, b, away) = cx.read(|c| {
        let d = doc.read(c);
        let [l, t, r, b] = d.image_box().unwrap().rect;
        let at = |x, y| on_page(d, x * 65781.76, y * 65781.76);
        (
            on_page(d, (l + r) / 2., (t + b) / 2.),
            at(405., 175.),
            at(214., 208.),
            at(125., 350.),
        )
    });
    cx.simulate_mouse_down(origin, left, plain);
    cx.simulate_mouse_up(origin, left, plain);
    assert_eq!(src(cx, &doc), SAMPLE);
    for (i, (from, to)) in [(origin, a), (a, b), (b, a)].into_iter().enumerate() {
        if i == 2 {
            calm(cx, &doc);
            cx.simulate_mouse_down(away, left, plain);
            cx.simulate_mouse_up(away, left, plain);
        }
        cx.simulate_mouse_down(from, left, plain);
        cx.simulate_mouse_move(to, Some(left), plain);
        cx.read(|c| {
            let d = doc.read(c);
            assert!(d.dragging_object(), "drag {i}");
            assert_eq!(d.visible_objects().count(), 1);
            assert_eq!(
                d.moving_pictures(1, 612. * d.zoom, 792. * d.zoom, false, &d.band_preview())
                    .len(),
                2 + usize::from(d.wrap_preview(1, false).is_some()),
                "one cover, the optional live text layer and one crop, drag {i}"
            );
        });
        cx.simulate_mouse_up(to, left, plain);
        let text = src(cx, &doc);
        let pictures = page_object::read(&text);
        assert_eq!(pictures.len(), 1);
        let p = &pictures[0];
        assert!(p.wrap && p.picture.is_some());
        let middle = (p.points[0] + p.points[2]) as f64 / 2. / 65781.76;
        let want = if i == 1 { 214. } else { 405. };
        assert!((middle - want).abs() < 1., "drag {i}: {middle}");
    }
    calm(cx, &doc);
    let saved = src(cx, &doc);
    let fresh = scratch("reopened-picture", &saved);
    let (doc, cx) = open(app, fresh, "main.tex", 1);
    cx.simulate_resize(size(px(1000.), px(1250.)));
    calm(cx, &doc);
    let a = cx.read(|c| on_page(doc.read(c), 405. * 65781.76, 175. * 65781.76));
    let next = a + point(px(-47.), px(20.));
    cx.simulate_mouse_down(a, left, plain);
    cx.simulate_mouse_move(next, Some(left), plain);
    cx.simulate_mouse_up(next, left, plain);
    let changed = src(cx, &doc);
    assert_ne!(
        page_object::read(&changed)[0].points,
        page_object::read(&saved)[0].points
    );
    doc.update_in(cx, |d, w, c| d.undo(w, c));
    assert_eq!(src(cx, &doc), saved);
}
