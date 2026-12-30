// What each frame costs: the ribbon's state, the sidebar's fields and a redraw of the pages, on a
// real document and on one ten times its length.
use super::{open, rtd_type, scratch};
use gpui_kit::TestAppContext;
use std::time::Instant;

/// `RTD_TYPE=/abs/main.tex cargo test --release frame_costs -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn frame_costs(cx: &mut TestAppContext) {
    let (root, main) = rtd_type();
    let big = ten_times(&root.join(&main));
    for (name, dir, file) in [
        ("document", root, main),
        (
            "10x document",
            scratch("perf", &big),
            "main.tex".to_string(),
        ),
    ] {
        let (doc, cx) = open(cx, dir, &file, 3);
        let off = cx.read(|cx| {
            let d = doc.read(cx);
            d.source
                .find("Used together")
                .or(d.source.find("\\section"))
                .unwrap()
                + 5
        });
        doc.update(cx, |d, cx| d.set_caret(off, cx));
        cx.run_until_parked();
        // Fit Width: the widest page as wide as the column, less the gap either side
        doc.update_in(cx, |d, window, cx| d.fit_width(window, cx));
        cx.run_until_parked();
        cx.read(|cx| {
            let d = doc.read(cx);
            let widest = d
                .preview
                .pages
                .values()
                .filter_map(|p| p.page_width)
                .fold(0.0, f64::max);
            let column =
                f32::from(d.scroll.bounds().size.width) - 2.0 * crate::ui::editor::PAGE_GAP;
            let page = crate::ui::editor::page_px(widest, d.zoom);
            assert!(
                (page - column).abs() < 2.0 || d.zoom <= 0.25 || d.zoom >= 4.0,
                "{page} vs {column}"
            );
        });
        let n = 200;
        let t = Instant::now();
        for _ in 0..n {
            cx.read(|cx| {
                let d = doc.read(cx);
                std::hint::black_box(d.ribbon_state());
                std::hint::black_box(d.element_fields());
            });
        }
        let state = t.elapsed() / n;
        // a redraw of the pages, as a caret blink asks for
        let t = Instant::now();
        for _ in 0..n {
            doc.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
        }
        let frame = t.elapsed() / n;
        let (pages, blocks, bytes) = cx.read(|cx| {
            let d = doc.read(cx);
            (d.preview.pages_total, d.blocks.len(), d.source.len())
        });
        println!(
            "{name}: {pages} pages, {blocks} blocks, {bytes} bytes: ribbon + sidebar {state:?}, redraw {frame:?}"
        );
    }
}

/// The document `file` with its body ten times over.
fn ten_times(file: &std::path::Path) -> String {
    let tex = std::fs::read_to_string(file).unwrap();
    let (head, rest) = tex.split_once("\\begin{document}").unwrap();
    let (body, _) = rest.rsplit_once("\\end{document}").unwrap();
    format!(
        "{head}\\begin{{document}}{}\\end{{document}}\n",
        body.replace("\\label{", "\\label{x").repeat(10)
    )
}

/// The process's resident memory, as `ps` reports it.
fn resident() -> String {
    std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok()?.trim().parse::<f64>().ok())
        .map_or("unknown".into(), |kib| format!("{:.0} MiB", kib / 1024.0))
}

/// Scrolled from the first page to the last, the pages keep only the images near the view.
/// `RTD_TYPE=/abs/copy/main.tex cargo test --release page_images_stay_near_the_view --
/// --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn page_images_stay_near_the_view(cx: &mut TestAppContext) {
    use crate::ui::editor::{PAGE_GAP, PAGES_TOP, page_px};
    let (root, main) = rtd_type();
    let big = ten_times(&root.join(&main));
    let (doc, cx) = open(cx, scratch("page-images", &big), "main.tex", 3);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1400.0), gpui_kit::px(900.0)));
    cx.run_until_parked();
    let (pages, bottom, step) = cx.read(|cx| {
        let d = doc.read(cx);
        let tall: f32 = d
            .preview
            .pages
            .values()
            .map(|p| page_px(p.page_height.unwrap_or(0.0), d.zoom) + PAGE_GAP)
            .sum();
        let view = f32::from(d.scroll.bounds().size.height);
        (d.preview.pages.len(), PAGES_TOP + tall - view, view)
    });
    let held = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| {
            let d = doc.read(cx);
            let bytes: usize = d
                .images
                .values()
                .map(|im| {
                    let s = im.img.size(0);
                    (s.width.0 * s.height.0 * 4) as usize
                })
                .sum();
            (d.images.len(), bytes)
        })
    };
    let (mut most, mut most_bytes, mut y) = (0, 0, 0.0);
    let t = Instant::now();
    while y <= bottom + step {
        doc.update(cx, |d, cx| {
            d.scroll
                .set_offset(gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(-y)));
            cx.notify();
        });
        cx.run_until_parked();
        let blank: Vec<u32> = cx.read(|cx| {
            let d = doc.read(cx);
            let mut top = PAGES_TOP;
            d.preview
                .pages
                .iter()
                .filter_map(|(&n, p)| {
                    let h = page_px(p.page_height.unwrap_or(0.0), d.zoom);
                    let shown = top < y + step && top + h > y;
                    top += h + PAGE_GAP;
                    (shown && !d.images.contains_key(&n)).then_some(n)
                })
                .collect()
        });
        assert!(blank.is_empty(), "pages in view with no image: {blank:?}");
        let (n, bytes) = held(cx);
        (most, most_bytes) = (most.max(n), most_bytes.max(bytes));
        y += step;
    }
    let (end, end_bytes) = held(cx);
    let mib = |b: usize| b as f64 / (1 << 20) as f64;
    println!(
        "{pages} pages, scrolled in {step}px steps in {:?}: images held at most {most} ({:.1} MiB), \
         at the end {end} ({:.1} MiB); resident {}",
        t.elapsed(),
        mib(most_bytes),
        mib(end_bytes),
        resident(),
    );
    assert!(pages > 20, "a long document: {pages} pages");
    assert!(end > 0, "the last pages are drawn");
    assert!(most <= 8, "{most} of {pages} page images held");
}

/// Where the caret is drawn at each step after an edit, until rtex has answered: it stays on its
/// line and moves by a few points at a time, never back to a word's or a line's start. `cargo test --release caret_follows_edits --
/// --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn caret_follows_edits(cx: &mut TestAppContext) {
    let words = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega ";
    let tex = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n{}\n\n\\end{{document}}\n",
        words.repeat(6)
    );
    let (doc, cx) = open(cx, scratch("caret", &tex), "main.tex", 0);
    let at = cx.read(|cx| doc.read(cx).source.find("kappa").unwrap() + 3);
    doc.update_in(cx, |d, window, cx| {
        d.set_caret(at, cx);
        d.focus.focus(window, cx);
    });
    // where the pages draw the caret: at the overlay holding it, else at its stop
    let spot = |cx: &mut gpui_kit::VisualTestContext| {
        cx.read(|cx| {
            let at = doc.read(cx).caret_spot();
            at.map(|(p, x, y, ..)| (p, (x / 65536.0).round(), (y / 65536.0).round()))
        })
    };
    let mut prev = spot(cx).unwrap();
    println!("start {prev:?}");
    for (what, edit) in [
        ("backspace", 0),
        ("backspace", 0),
        ("type a", 1),
        ("type b", 1),
        ("delete", 2),
    ] {
        doc.update_in(cx, |d, window, cx| match edit {
            0 => d.delete(true, cx),
            1 => {
                use gpui_kit::EntityInputHandler;
                d.replace_text_in_range(None, if what == "type a" { "a" } else { "b" }, window, cx)
            }
            _ => d.delete(false, cx),
        });
        let t = std::time::Instant::now();
        // (when, the caret's page and position then)
        type Seen = (u128, Option<(u32, f64, f64)>);
        let mut seen: Vec<Seen> = vec![];
        loop {
            let now = spot(cx);
            if seen.last().is_none_or(|l| l.1 != now) {
                seen.push((t.elapsed().as_millis(), now));
            }
            let settled = cx.read(|cx| doc.read(cx).spans_pending == 0);
            if (settled && t.elapsed().as_millis() > 150) || t.elapsed().as_secs() > 5 {
                break;
            }
            cx.run_until_parked();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        println!("{what}: {seen:?}");
        for (_, now) in seen {
            let now = now.unwrap();
            assert!(
                now.0 == prev.0 && now.2 == prev.2 && (now.1 - prev.1).abs() < 12.0,
                "{what}: the caret jumped from {prev:?} to {now:?}"
            );
            prev = now;
        }
    }
}

/// What each step of the app's own work costs on a big document, from the replies an rtex run
/// saved, so there is no rtex and nothing to wait for. `RTD_TYPE=/abs/copy/main.tex
/// RTD_REPLAY=/abs/replies RTD_PDF=/abs/build/bg/layout-1.pdf
/// cargo test --release heavy_costs -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn heavy_costs(cx: &mut TestAppContext) {
    use crate::ui::editor::{PAGE_GAP, PAGES_TOP, page_px};
    use crate::{document, engine, render};
    let (root, main) = rtd_type();
    let replies = std::path::PathBuf::from(std::env::var("RTD_REPLAY").expect("RTD_REPLAY"));
    let mut files: Vec<_> = std::fs::read_dir(replies)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let lines: Vec<(String, String)> = files
        .iter()
        .map(|f| {
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            (name, std::fs::read_to_string(f).unwrap())
        })
        .collect();
    let of = |label: &str, event: &str| {
        lines
            .iter()
            .filter(|(n, l)| n.contains(label) && l.contains(event))
            .map(|(_, l)| l.as_str())
            .collect::<Vec<_>>()
    };
    let layout = *of("open", "\"LayoutUpdate\"").last().expect("a layout");
    let spans = *of("spans", "\"spans\"").last().expect("spans");

    cx.update(|cx| {
        crate::ui::init(cx);
        cx.set_global(crate::ui::settings::AppSettings {
            autosave: false,
            ..Default::default()
        });
    });
    engine::configure("/nonexistent/rtex", "/Library/TeX/texbin");
    let (path, dir) = (main.clone(), root.clone());
    let (doc, cx) = cx.add_window_view(|window, cx| {
        crate::ui::editor::Doc::new(dir, path, Default::default(), window, cx)
    });
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1400.0), gpui_kit::px(900.0)));
    cx.run_until_parked();

    let t = Instant::now();
    let msg = engine::parse_line(layout).unwrap();
    println!(
        "parse layout ({} KiB): {:?}",
        layout.len() / 1024,
        t.elapsed()
    );
    let engine::Msg::Layout { layout_version, .. } = &msg else {
        panic!("not a layout")
    };
    let bg = engine::build_dir(&root, &main).join("bg");
    std::fs::create_dir_all(&bg).unwrap();
    std::fs::copy(
        std::env::var("RTD_PDF").expect("RTD_PDF"),
        bg.join(format!("layout-{layout_version}.pdf")),
    )
    .unwrap();
    let spans = engine::parse_line(spans).unwrap();
    doc.update_in(cx, |d, window, cx| d.on_msg(spans, window, cx));
    let t = Instant::now();
    doc.update_in(cx, |d, window, cx| d.on_msg(msg, window, cx));
    println!("apply layout: {:?}", t.elapsed());
    let t = Instant::now();
    cx.run_until_parked();
    cx.read(|cx| {
        let d = doc.read(cx);
        println!(
            "first pages drawn: {:?} ({} pages, {} from the PDF, {} blocks, {} images)",
            t.elapsed(),
            d.preview.pages.len(),
            d.preview.inexact.len(),
            d.blocks.len(),
            d.images.len()
        );
    });
    let n = 20;
    let t = Instant::now();
    for _ in 0..n {
        doc.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
    println!("redraw, nothing changed: {:?}", t.elapsed() / n);

    for label in ["prose", "tikz"] {
        for line in of(label, "\"ParagraphUpdate\"") {
            let t = Instant::now();
            let msg = engine::parse_line(line).unwrap();
            let parse = t.elapsed();
            let engine::Msg::Paragraph { fragments, .. } = &msg else {
                continue;
            };
            let Some(page) = fragments.first().map(|f| f.page) else {
                continue;
            };
            // that page in view, its image drawn
            doc.update(cx, |d, cx| {
                let above: f32 = d
                    .preview
                    .pages
                    .range(..page)
                    .map(|(_, p)| page_px(p.page_height.unwrap_or(0.0), d.zoom) + PAGE_GAP)
                    .sum();
                d.scroll.set_offset(gpui_kit::point(
                    gpui_kit::px(0.0),
                    gpui_kit::px(-(PAGES_TOP + above)),
                ));
                cx.notify();
            });
            cx.run_until_parked();
            let t = Instant::now();
            doc.update_in(cx, |d, window, cx| d.on_msg(msg, window, cx));
            let applied = t.elapsed();
            cx.run_until_parked();
            let inexact = cx.read(|cx| doc.read(cx).preview.inexact.contains(&page));
            println!(
                "{label} edit, page {page} (from the PDF: {inexact}): parse {parse:?}, apply {applied:?}, on screen after {:?}",
                t.elapsed()
            );
        }
    }

    // the keystroke's own work, before the engine has answered: what is typed is on screen
    // after this
    let at = cx.read(|cx| {
        let d = doc.read(cx);
        let (page, _) = d.page_position();
        d.blocks
            .iter()
            .filter(|b| b.rows.iter().any(|r| r.page == page))
            .max_by_key(|b| b.range.len())
            .map(|b| {
                let mid = b.range.start + b.range.len() / 2;
                d.source[..mid].rfind(' ').map_or(b.range.start, |i| i + 1)
            })
            .expect("a paragraph in view")
    });
    doc.update_in(cx, |d, window, cx| {
        d.set_caret(at, cx);
        d.focus.focus(window, cx);
    });
    cx.run_until_parked();
    for _ in 0..4 {
        let t = Instant::now();
        doc.update_in(cx, |d, window, cx| {
            use gpui_kit::EntityInputHandler;
            d.replace_text_in_range(None, "a", window, cx)
        });
        let typed = t.elapsed();
        cx.run_until_parked();
        println!(
            "keystroke: in the app {typed:?}, drawn after {:?}",
            t.elapsed()
        );
    }
    // to be profiled: keys typed for as many seconds as RTD_SPIN says
    if let Ok(secs) = std::env::var("RTD_SPIN") {
        println!("typing on: pid {}", std::process::id());
        let until = Instant::now() + std::time::Duration::from_secs(secs.parse().unwrap());
        while Instant::now() < until {
            doc.update_in(cx, |d, window, cx| {
                use gpui_kit::EntityInputHandler;
                d.replace_text_in_range(None, "a", window, cx)
            });
            cx.run_until_parked();
        }
    }

    cx.read(|cx| {
        let d = doc.read(cx);
        // the page with the most included pictures
        let pictured = d
            .preview
            .pages
            .iter()
            .max_by_key(|(_, dl)| {
                dl.images_info
                    .values()
                    .filter(|i| !i.cached_picture)
                    .count()
            })
            .map(|(&n, dl)| (n, dl.clone()))
            .unwrap();
        {
            let (n, dl) = pictured;
            let mut res = render::Resources::default();
            res.root = root.clone();
            let (rows, ..) = d.preview.page_parts(n);
            let job = render::Job {
                rows,
                other: Some(dl.clone()),
                region: [
                    0.0,
                    0.0,
                    dl.page_width.unwrap_or(40258437.0),
                    dl.page_height.unwrap_or(52099153.0),
                ],
                scale: 2.0 / crate::ui::editor::SP_PER_BP,
                clear: vec![],
                pdf: None,
                dark: None,
                other_reflow: vec![],
            };
            let files: Vec<_> = dl
                .images_info
                .values()
                .filter(|i| !i.cached_picture)
                .map(|i| {
                    let size = image::image_dimensions(root.join(&i.file)).unwrap_or_default();
                    format!("{} {}x{}", i.file, size.0, size.1)
                })
                .collect();
            println!("  page {n} holds {files:?}");
            for pass in ["first", "again", "and again"] {
                let t = Instant::now();
                std::hint::black_box(render::render(&mut res, &job));
                println!("  page {n} with its pictures, {pass}: {:?}", t.elapsed());
            }
        }
        let t = Instant::now();
        std::hint::black_box(document::outline(&d.source));
        println!("  outline(): {:?}", t.elapsed());
        let t = Instant::now();
        std::hint::black_box(document::blocks(d.blocks.spans(), &d.source, &d.preview));
        println!("  blocks(): {:?}", t.elapsed());
        d.blocks.forget_text();
        let t = Instant::now();
        for &n in d.preview.pages.keys() {
            std::hint::black_box(d.text_of_page(n));
        }
        println!("  text of every page: {:?}", t.elapsed());
        let t = Instant::now();
        let pdf = d.layout_pdf().unwrap();
        println!("  layout_pdf() (on the UI thread): {:?}", t.elapsed());
        let t = Instant::now();
        let parsed = hayro::hayro_syntax::Pdf::new(std::fs::read(&pdf).unwrap()).unwrap();
        println!("  read + parse the PDF: {:?}", t.elapsed());
        drop(parsed);
        // what the first line drawn on a page costs with no font loaded yet
        let t = Instant::now();
        std::hint::black_box(d.preview.unplaced_rows());
        println!("  unplaced_rows(): {:?}", t.elapsed());
        let mut fresh = render::Resources::default();
        fresh.root = root.clone();
        for &n in [1u32, 58, 80]
            .iter()
            .filter(|n| d.preview.pages.contains_key(n))
        {
            let dl = d.preview.pages[&n].clone();
            let (rows, ..) = d.preview.page_parts(n);
            let job = render::Job {
                rows,
                other: Some(dl.clone()),
                region: [
                    0.0,
                    0.0,
                    dl.page_width.unwrap_or(40258437.0),
                    dl.page_height.unwrap_or(52099153.0),
                ],
                scale: 2.0 / crate::ui::editor::SP_PER_BP,
                clear: vec![],
                pdf: None,
                dark: None,
                other_reflow: vec![],
            };
            for pass in ["first", "again"] {
                let t = Instant::now();
                std::hint::black_box(render::render(&mut fresh, &job));
                println!("  page {n} from its glyphs, {pass}: {:?}", t.elapsed());
            }
        }
        let exact = d
            .preview
            .pages
            .keys()
            .copied()
            .find(|n| !d.preview.inexact.contains(n));
        let inexact: Vec<u32> = d.preview.inexact.iter().copied().take(3).collect();
        for n in exact.into_iter().chain(inexact) {
            let dl = d.preview.pages[&n].clone();
            let (mut rows, live, clear) = d.preview.page_parts(n);
            let from_pdf = d.preview.inexact.contains(&n);
            if from_pdf {
                rows.clear();
            }
            rows.extend(live);
            let job = render::Job {
                rows,
                other: Some(dl.clone()),
                region: [
                    0.0,
                    0.0,
                    dl.page_width.unwrap_or(40258437.0),
                    dl.page_height.unwrap_or(52099153.0),
                ],
                scale: 2.0 * d.zoom as f64 / crate::ui::editor::SP_PER_BP,
                clear: if from_pdf { clear } else { vec![] },
                pdf: from_pdf.then(|| (pdf.clone(), n as usize - 1)),
                dark: None,
                other_reflow: vec![],
            };
            for pass in ["first", "again"] {
                let t = Instant::now();
                std::hint::black_box(render::render(&mut d.resources.lock().unwrap(), &job));
                println!(
                    "  draw page {n} (from the PDF: {from_pdf}), {pass}: {:?}",
                    t.elapsed()
                );
            }
        }
    });
    let _ = std::fs::remove_dir_all(engine::build_dir(&root, &main));
}

/// What a frame of pinch zoom costs on a long document, in Source mode and on the pages alone,
/// with the Mac's own text system so the code editor lays out real text; on a long made-up
/// document, or a copy of the one RTD_TYPE names. `cargo test --release zoom_frame_costs --
/// --ignored --nocapture`.
#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn zoom_frame_costs() {
    gpui_kit::run_test(
        1,
        &[],
        0,
        &mut |dispatcher, _| {
            let text = std::sync::Arc::new(gpui_platform_apple::AppleTextSystem::new());
            let mut cx = TestAppContext::build_with_text_system(dispatcher, None, text);
            zoom_frames(&mut cx);
            cx.update(|cx| cx.quit());
        },
        None,
    );
}

fn zoom_frames(cx: &mut TestAppContext) {
    use crate::ui::settings::{AppSettings, TexView};
    use crate::ui::workspace::Workspace;
    use gpui_kit::{AppContext, WindowBounds, WindowOptions, px, size};
    let mut tex = String::from("\\documentclass{article}\n\\begin{document}\n");
    for i in 0..400 {
        tex.push_str(&format!(
            "Paragraph {i}: the quick brown fox jumps over the lazy dog, $x^{{{i}}} + y = z$, \
             and then it runs over the hill and far away into the woods.\n\n"
        ));
    }
    tex.push_str("\\end{document}\n");
    let (dir, main) = match std::env::var("RTD_TYPE") {
        Ok(_) => rtd_type(),
        Err(_) => (scratch("zoom-frames", &tex), "main.tex".into()),
    };
    cx.executor().allow_parking();
    cx.update(|cx| {
        crate::ui::init(cx);
        cx.set_global(AppSettings {
            open_tex_in: TexView::Source,
            autosave: false,
            ..AppSettings::default()
        });
    });
    crate::engine::configure("", "/Library/TeX/texbin");
    let opening = cx.update(|cx| {
        let bounds = WindowBounds::centered(None, size(px(1600.0), px(1000.0)), cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| Workspace::new(dir, Some(main), window, cx)),
        )
    });
    let (window, ws) = cx.foreground_executor().block_test(opening).unwrap();
    let doc = cx.read(|cx| ws.read(cx).active_doc()).unwrap();
    let until = Instant::now() + std::time::Duration::from_secs(60);
    while cx.read(|cx| {
        let d = doc.read(cx);
        d.spans_pending > 0 || d.compiling || d.preview.pages.len() < 3
    }) {
        assert!(Instant::now() < until, "typeset in time");
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let pages = cx.read(|cx| doc.read(cx).preview.pages.len());
    // what drawing one page costs on a background thread at each zoom, on a Retina screen
    cx.read(|cx| {
        let d = doc.read(cx);
        let dl = d.preview.pages[&2].clone();
        let (rows, ..) = d.preview.page_parts(2);
        for z in [0.5, 1.0, 2.0, 4.0] {
            let job = crate::render::Job {
                rows: rows.clone(),
                other: Some(dl.clone()),
                region: [0.0, 0.0, dl.page_width.unwrap(), dl.page_height.unwrap()],
                scale: 2.0 * z / crate::ui::editor::SP_PER_BP,
                clear: vec![],
                pdf: None,
                dark: None,
                other_reflow: vec![],
            };
            let mut times = vec![];
            let mut px = (0, 0);
            for _ in 0..5 {
                let t = Instant::now();
                let (w, h, _) = crate::render::render(&mut d.resources.lock().unwrap(), &job);
                times.push(t.elapsed());
                px = (w, h);
            }
            times.sort();
            println!(
                "draw a page at {z}x: {}x{} px, median of 5 {:?}",
                px.0, px.1, times[2]
            );
        }
    });
    let zoom = |cx: &mut TestAppContext, f: &dyn Fn(f32) -> f32| {
        cx.update_window(window, |_, window, cx| {
            doc.update(cx, |d, cx| d.set_zoom(f(d.zoom), None, window, cx))
        })
        .unwrap();
    };
    for source in [true, false, true, false] {
        cx.update_window(window, |_, window, cx| {
            doc.update(cx, |d, cx| d.set_source_mode(source, window, cx))
        })
        .unwrap();
        zoom(cx, &|_| 1.0);
        std::thread::sleep(std::time::Duration::from_millis(200));
        cx.run_until_parked();
        // a pinch: 60 small steps in, 60 out, each one frame
        let mut frames = vec![];
        for i in 0..120 {
            let f = if i < 60 { 1.02f32 } else { 1.0 / 1.02 };
            let t = Instant::now();
            zoom(cx, &|z| z * f);
            cx.run_until_parked();
            frames.push(t.elapsed());
        }
        frames.sort();
        println!(
            "{}: {pages} pages: zoom frame median {:?}, p90 {:?}, max {:?}",
            if source { "Source mode" } else { "pages" },
            frames[60],
            frames[108],
            frames[119]
        );
    }
    gesture(cx, window, &doc);
}

/// A pinch as fingers make it in Source mode: four bursts of steps 8 ms apart, each followed by a
/// hesitation of 200 ms, from 100% to about 330%; then how long until every page near the view
/// is drawn at the zoom it ended on. Background work runs on the test's thread here, so the time
/// is all the drawing the gesture asked for, one page after another as the fonts' lock makes it.
fn gesture(
    cx: &mut TestAppContext,
    window: gpui_kit::AnyWindowHandle,
    doc: &gpui_kit::Entity<crate::ui::editor::Doc>,
) {
    use crate::ui::editor::{PAGE_GAP, PAGES_TOP, SP_PER_BP, page_px};
    use gpui_kit::AppContext;
    use std::time::Duration;
    let busy = std::cell::Cell::new(Duration::ZERO);
    let tick = |cx: &mut TestAppContext| {
        std::thread::sleep(Duration::from_millis(8));
        let t = Instant::now();
        cx.executor().advance_clock(Duration::from_millis(8));
        cx.run_until_parked();
        busy.set(busy.get() + t.elapsed());
    };
    // the pages near the view not yet drawn at the zoom now
    let blurry = |cx: &mut TestAppContext| -> usize {
        cx.update_window(window, |_, window, cx| {
            let d = doc.read(cx);
            let scale = d.zoom as f64 * window.scale_factor() as f64 / SP_PER_BP;
            let mut y = PAGES_TOP;
            let mut n = 0;
            for (p, dl) in &d.preview.pages {
                let h = page_px(dl.page_height.unwrap_or(0.0), d.zoom);
                let w = dl.page_width.map(|v| page_px(v, d.zoom)).unwrap_or(h);
                let near = d.page_window(y, h, w, window.scale_factor()).0;
                y += h + PAGE_GAP;
                let sharp = d
                    .images
                    .get(p)
                    .is_some_and(|im| im.key.1.0 == (scale * 1e6) as u32);
                n += (near && !sharp) as usize;
            }
            n
        })
        .unwrap()
    };
    cx.update_window(window, |_, window, cx| {
        doc.update(cx, |d, cx| {
            d.set_source_mode(true, window, cx);
            d.set_zoom(1.0, None, window, cx);
        })
    })
    .unwrap();
    let sharpen = |cx: &mut TestAppContext| {
        for _ in 0..500 {
            if blurry(cx) == 0 {
                return;
            }
            tick(cx);
        }
        panic!("the pages near the view are drawn at the zoom");
    };
    sharpen(cx);
    busy.set(Duration::ZERO);
    let t = Instant::now();
    for _ in 0..4 {
        for _ in 0..10 {
            cx.update_window(window, |_, window, cx| {
                doc.update(cx, |d, cx| d.set_zoom(d.zoom * 1.03, None, window, cx))
            })
            .unwrap();
            tick(cx);
        }
        for _ in 0..25 {
            tick(cx);
        }
    }
    let (pinch, worked) = (t.elapsed(), busy.get());
    let t = Instant::now();
    sharpen(cx);
    let zoom = cx.read(|cx| doc.read(cx).zoom);
    println!(
        "pinch to {:.0}% over 140 frames 8 ms apart: {pinch:?}, {worked:?} of it redrawing and \
         drawing pages between the pinch's steps; sharp {:?} after",
        zoom * 100.0,
        t.elapsed()
    );
}

/// What ⌘F costs on a long document, beside a redraw with no query: a query cleared and its last
/// letter typed, a redraw with its matches shown, a step to the next match, then Replace All and
/// one of the searches it makes after each replacement. `RTD_TYPE=/abs/copy/main.tex cargo test
/// --release find_costs -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn find_costs(cx: &mut TestAppContext) {
    let (root, main) = rtd_type();
    let (doc, cx) = open(cx, root, &main, 3);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1400.0), gpui_kit::px(900.0)));
    doc.update_in(cx, |d, window, cx| {
        // pages full of text in view, not the title and the contents
        let middle = d.blocks[d.blocks.len() / 2].range.start;
        d.set_caret(middle, cx);
        d.scroll_to(middle, false, cx);
        d.open_find(true, window, cx);
    });
    cx.run_until_parked();
    cx.read(|cx| {
        let d = doc.read(cx);
        println!(
            "{} pages, {} blocks, {} bytes",
            d.preview.pages_total,
            d.blocks.len(),
            d.source.len()
        );
    });
    let query = cx.read(|cx| doc.read(cx).find.as_ref().unwrap().query.clone());
    let timed = |cx: &mut gpui_kit::VisualTestContext,
                 what: &str,
                 act: &dyn Fn(&mut gpui_kit::VisualTestContext)| {
        let mut took: Vec<_> = (0..5)
            .map(|_| {
                let t = Instant::now();
                act(cx);
                cx.run_until_parked();
                t.elapsed()
            })
            .collect();
        took.sort();
        let n = cx.read(|cx| doc.read(cx).find.as_ref().unwrap().matches.len());
        println!(
            "{what}: {:?} ({:?} to {:?}), {n} matches",
            took[2], took[0], took[4]
        );
    };
    timed(cx, "redraw, no query", &|cx| {
        doc.update(cx, |_, cx| cx.notify())
    });
    for q in ["e", "en", "enz", "enzyme"] {
        timed(cx, &format!("type {q:?}"), &|cx| {
            query.update(cx, |s, cx| {
                s.select_all(cx);
                s.insert("", cx)
            });
            query.update(cx, |s, cx| {
                s.select_all(cx);
                s.insert(&q[..q.len() - 1], cx);
                s.insert(&q[q.len() - 1..], cx)
            });
        });
        timed(cx, "  redraw", &|cx| doc.update(cx, |_, cx| cx.notify()));
        timed(cx, "  next", &|cx| {
            doc.update_in(cx, |d, window, cx| d.find_step(1, window, cx))
        });
    }
    let t = Instant::now();
    doc.update(cx, |d, cx| d.replace_all(cx));
    let took = t.elapsed();
    cx.read(|cx| println!("replace all: {took:?}, {}", doc.read(cx).status));
    let t = Instant::now();
    doc.update(cx, |d, cx| d.refind(cx));
    println!("  one refind: {:?}", t.elapsed());
}

/// A repeatable editing workload without TeX, disk caches or a private document.
/// cargo test --release large_edit_costs -- --ignored --nocapture
#[gpui_kit::test]
#[ignore]
fn large_edit_costs(cx: &mut TestAppContext) {
    use crate::ui::{editor::Doc, settings::AppSettings};
    use crate::{document, engine::*};
    let mut source = String::new();
    let mut pages = vec![];
    let mut spans = vec![];
    let mut placements = vec![];
    for page in 1..=500 {
        let mut dl: DisplayList = serde_json::from_str("{}").unwrap();
        for para in 0..10 {
            let id = spans.len() as u64 + 1;
            let start = source.len();
            if para == 0 {
                source.push_str(&format!("\\section{{Chapter {page}}}\n"));
            }
            source.push_str(&"Some sample text with a \\textbf{bold} word and $x+y$. ".repeat(6));
            spans.push(Span {
                id,
                kind: "Body".into(),
                range: ByteRange {
                    start,
                    end: source.len(),
                },
            });
            source.push_str("\n\n");
            let mut baselines = vec![];
            for line in 1..=4 {
                let y = (para * 4 + line) as f64 * 800000.;
                baselines.push(y);
                dl.lines.push(Line {
                    unit: Some(id as i64),
                    par: None,
                    x: 0.,
                    y,
                    w: 12000000.,
                    h: 500000.,
                    d: 100000.,
                    gsign: 1,
                    items: vec![],
                });
            }
            placements.push(Placement {
                par_id: id,
                fragments: vec![Fragment {
                    page,
                    first_line: 1,
                    x: 0.,
                    xs: vec![],
                    baselines,
                }],
            });
        }
        pages.push(PageUpdate {
            page,
            exact: true,
            dl,
        });
    }
    let root = scratch("large-edit", &source);
    cx.update(|cx| {
        crate::ui::init(cx);
        cx.set_global(AppSettings {
            autosave: false,
            ..Default::default()
        });
    });
    configure("/nonexistent/rtex", "/nonexistent/tex");
    let (doc, cx) = cx.add_window_view(|w, cx| {
        Doc::new(root.clone(), "main.tex".into(), Default::default(), w, cx)
    });
    doc.update(cx, |d, cx| {
        d.preview.apply_layout(pages, 500, placements, None);
        let at = spans[4501].range.start + 10;
        d.blocks.take_spans(spans);
        d.blocks.rebuild(&d.source, &d.preview);
        let t = Instant::now();
        for _ in 0..10 {
            std::hint::black_box(document::blocks(d.blocks.spans(), &d.source, &d.preview));
        }
        println!("blocks {:?}", t.elapsed() / 10);
        let t = Instant::now();
        for _ in 0..10 {
            d.refresh_outline();
        }
        println!("outline {:?}", t.elapsed() / 10);
        for full in [false, true] {
            let t = Instant::now();
            for _ in 0..30 {
                if full {
                    let mut new = d.source.clone();
                    new.insert(at, 'a');
                    assert!(d.replace(0..d.source.len(), &new, cx));
                } else {
                    assert!(d.replace(at..at, "a", cx));
                }
            }
            println!(
                "500 pages, full source input {full}: {:?} per edit",
                t.elapsed() / 30
            );
        }
        let mut rope = gpui_kit::component::input::Rope::from_str(&d.source);
        let t = Instant::now();
        for _ in 0..30 {
            rope.insert(at, "a");
            let (region, new) = crate::ui::editor::editing::code_change(&d.source, &rope);
            assert!(d.replace(region, &new, cx));
        }
        println!(
            "500 pages, source editor chunks: {:?} per edit",
            t.elapsed() / 30
        );
        assert_eq!(d.source, rope.to_string());
        let rebuilt = document::blocks(d.blocks.spans(), &d.source, &d.preview);
        assert_eq!(d.blocks.len(), rebuilt.len());
        for (a, b) in d.blocks.iter().zip(rebuilt) {
            assert_eq!(
                (&a.range, a.span, a.rows.len()),
                (&b.range, b.span, b.rows.len())
            );
        }
        assert_eq!(
            d.outline.iter().map(|h| h.offset).collect::<Vec<_>>(),
            document::outline(&d.source)
                .iter()
                .map(|h| h.offset)
                .collect::<Vec<_>>()
        );
    });
    std::fs::remove_dir_all(root).unwrap();
}
