//! Cross-platform event dispatch through CPU composition of the document layers.
use super::{AppSettings, scratch};
use crate::ui::workspace::Workspace;
use gpui_kit::*;
use std::time::{Duration, Instant};

const SOURCE: &str = r"\documentclass{article}
\usepackage{pgfplots}
\begin{document}
\noindent A report about graphics and typesetting. The pointer should feel connected to each object on the page. Moving the shape to another position must not erase any of these words. Text flows around the moving object as soon as it touches the line. This test checks the first rendered frame, not just the time spent receiving an event. Small changes should be smooth, too. A longer paragraph tests several rows on both sides of the line. The main results are given in the next table and the diagram next to it.

\begin{tabular}{|l|r|}\hline
Name & Amount \\ \hline
Steel & 24 \\ Wood & 12 \\ \hline
\end{tabular}

\begin{tikzpicture}\node[draw] (a) at (0,0) {Input};\node[draw] (b) at (3,0) {Output};\draw[->] (a) -- (b);\end{tikzpicture}

\begin{tikzpicture}\begin{axis}[width=5cm,height=3cm]\addplot coordinates {(0,1) (1,2) (2,0)};\end{axis}\end{tikzpicture}

\includegraphics[width=50bp]{pic.png}

Final paragraph.
\end{document}
";

#[::core::prelude::v1::test]
#[ignore]
fn portable_drag_latency() {
    drag_frames(false);
}

#[::core::prelude::v1::test]
#[ignore]
fn wide_table_drag_frames() {
    drag_frames(true);
}

fn drag_frames(wide: bool) {
    let source = if wide {
        format!(
            r"\documentclass[11pt]{{article}}
\usepackage[letterpaper,margin=80bp]{{geometry}}
\usepackage{{graphicx,xcolor}}
\pagestyle{{empty}}
\setlength{{\parindent}}{{0pt}}
\definecolor{{heading}}{{RGB}}{{255,0,255}}
\begin{{document}}
\begin{{tabular}}{{@{{}}lr@{{}}}}
\textcolor{{red}}{{TableMarker}} & \textcolor{{red}}{{\rule{{365bp}}{{120bp}}}} \\
\end{{tabular}}

\noindent\textcolor{{blue}}{{{}}}

\noindent\textcolor{{blue}}{{{}}}
\section{{\textcolor{{heading}}{{Architecture Diagram}}}}
\textcolor{{blue}}{{{}}}
\section{{\textcolor{{heading}}{{Conclusion}}}}
\textcolor{{blue}}{{{}}}

\noindent\textcolor{{green}}{{NextPageMarker}} \textcolor{{blue}}{{{}}}
\end{{document}}",
            "alpha ".repeat(70),
            "bravo ".repeat(64),
            "gamma ".repeat(120),
            "delta ".repeat(300),
            "text ".repeat(150)
        )
    } else {
        SOURCE.to_owned()
    };
    let root = scratch(if wide { "wide-drag" } else { "portable-drag" }, &source);
    let mut app = super::page_cpu::context();
    app.allow_parking();
    app.update(|cx| {
        crate::ui::init(cx);
        cx.set_global(AppSettings {
            default_zoom: crate::ui::settings::Zoom::Percent(if wide { 80. } else { 100. }),
            autosave: false,
            ..Default::default()
        });
        crate::ui::bind_keys(cx);
        crate::ui::keymap::bind_all(cx);
    });
    crate::engine::configure("", "");
    let mut document = None;
    let win: AnyWindowHandle = app
        .open_window(
            size(px(1440.), px(if wide { 1540. } else { 960. })),
            |w, c| {
                let ws = c.new(|c| Workspace::new(root.clone(), Some("main.tex".into()), w, c));
                document = ws.read(c).active_doc();
                c.new(|c| gpui_kit::component::Root::new(ws, w, c))
            },
        )
        .unwrap()
        .into();
    let doc = document.unwrap();
    app.simulate_window_scale_factor_change(win, 2.);
    let draw = |app: &mut HeadlessAppContext| {
        app.update_window(win, |_, w, c| w.draw(c).clear(c))
            .unwrap();
        app.capture_screenshot(win).unwrap()
    };
    let until = Instant::now() + Duration::from_secs(45);
    loop {
        app.run_until_parked();
        app.update_window(win, |_, w, c| w.draw(c).clear(c))
            .unwrap();
        if app.update(|c| {
            let d = doc.read(c);
            d.images.contains_key(&1) && d.blocks.len() >= 5 && d.spans_pending == 0 && !d.compiling
        }) {
            break;
        }
        assert!(
            Instant::now() < until,
            "{}",
            app.update(|c| doc.read(c).status.clone())
        );
        std::thread::sleep(Duration::from_millis(15));
    }
    let event = |app: &mut HeadlessAppContext, ev| {
        app.update_window(win, |_, w, c| {
            w.dispatch_event(ev, c);
        })
        .unwrap();
    };
    let left = MouseButton::Left;
    let down = |p, n| {
        PlatformInput::MouseDown(MouseDownEvent {
            position: p,
            button: left,
            click_count: n,
            modifiers: Default::default(),
            first_mouse: false,
        })
    };
    let up = |p, n| {
        PlatformInput::MouseUp(MouseUpEvent {
            position: p,
            button: left,
            click_count: n,
            modifiers: Default::default(),
        })
    };
    let initial = draw(&mut app);
    eprintln!(
        "CPU document layers {:?} in {}",
        initial.dimensions(),
        root.display()
    );
    initial.save(root.join("initial.png")).unwrap();
    // Use page coordinates, independent of platform-specific sidebar and title bar sizes.
    let (origin, scale) = app
        .update_window(win, |_, w, c| {
            let d = doc.read(c);
            let p = super::menu::on_page(d, 0., 0.);
            (
                (
                    f32::from(p.x) * w.scale_factor(),
                    f32::from(p.y) * w.scale_factor(),
                ),
                d.zoom * w.scale_factor(),
            )
        })
        .unwrap();
    let x_px = |x: f32| (origin.0 + scale * x).round() as u32;
    let y_px = |y: f32| (origin.1 + scale * y).round() as u32;
    let paragraph = |im: &image::RgbaImage| {
        image::imageops::crop_imm(
            im,
            x_px(134.),
            y_px(126.),
            (330. * scale) as u32,
            (60. * scale) as u32,
        )
        .to_image()
    };
    let red = |(x, y, p): &(u32, u32, &image::Rgba<u8>)| {
        (x_px(50.)..x_px(560.)).contains(x)
            && *y > y_px(60.)
            && p[0] > 210
            && p[1] < 40
            && p[2] < 40
    };
    let picture_side = (50. * scale).round() as usize;
    let area = picture_side * picture_side;
    let kinds: &[&str] = if wide {
        &["table"]
    } else {
        &["diagram", "graph", "table", "line", "picture"]
    };
    for &kind in kinds {
        let (from, to) = app
            .update_window(win, |_, w, c| {
                if kind == "line" {
                    doc.update(c, |d, c| d.arm_page_line(1, w, c));
                }
                let d = doc.read(c);
                let at = |x, y| super::menu::on_page(d, x * 65781.76, y * 65781.76);
                let target = at(325., 155.);
                if kind == "line" {
                    return (at(220., 215.), target);
                }
                let i = d
                    .blocks
                    .iter()
                    .enumerate()
                    .position(|(i, b)| {
                        if kind == "picture" {
                            d.source[b.range.clone()].contains("includegraphics")
                        } else {
                            d.movable_kind(i) == Some(kind)
                        }
                    })
                    .expect(kind);
                let [x, y, u, v] = d.block_bounds(i, 1).unwrap();
                let center = if kind == "picture" {
                    x + 35. * 65781.76
                } else {
                    (x + u) * 0.5
                };
                let from = super::menu::on_page(d, center, (y + v) * 0.5);
                (
                    from,
                    if kind == "picture" {
                        target
                    } else {
                        from + point(px(48.), px(30.))
                    },
                )
            })
            .unwrap();
        if !matches!(kind, "line" | "picture") {
            for n in [1, 2] {
                event(&mut app, down(from, n));
                event(&mut app, up(from, n));
                draw(&mut app);
            }
            assert!(
                app.update(|c| doc.read(c).picked().is_some()),
                "{kind} at {from:?}"
            );
        }
        let check = |app: &mut HeadlessAppContext, frame: &image::RgbaImage, i: usize| {
            let [l, t, r, b] = app.update(|c| {
                doc.read(c)
                    .visible_objects()
                    .next()
                    .unwrap()
                    .points
                    .map(|v| v as f32 / 65781.76)
            });
            let (mut body, mut titles, mut second, mut covered, mut stale, mut table) =
                (0u32, 0u32, 0, 0, 0, 0);
            let (mut title_top, mut title_bottom) = (u32::MAX, 0);
            for (x, y, p) in frame.enumerate_pixels() {
                if x < x_px(60.) || x > x_px(550.) || y < y_px(65.) || y > y_px(1510.) {
                    continue;
                }
                let inside = x >= x_px(l) && x < x_px(r) && y >= y_px(t) && y < y_px(b);
                if p[0] > 180 && p[1] < 80 && p[2] < 80 {
                    if inside {
                        table += 1;
                    } else {
                        stale += 1;
                    }
                }
                if p[2] > 180 && p[1] < 85 {
                    if p[0] > 180 {
                        titles += 1;
                        title_top = title_top.min(y);
                        title_bottom = title_bottom.max(y);
                    } else if p[0] < 85 {
                        body += 1;
                        if y > y_px(792.) {
                            second += 1;
                        }
                    } else {
                        continue;
                    }
                    // Ignore the table's own hairline border. Check the entire
                    // remaining interior, including the transparent first cell.
                    if inside
                        && x < x_px(r - 2.)
                        && x > x_px(l + 2.)
                        && y > y_px(t + 2.)
                        && y < y_px(b - 2.)
                    {
                        covered += 1;
                    }
                }
            }
            let info = format!(
                "frame {i} [{l},{t},{r},{b}] text {body} second {second} titles {titles} at {title_top}..{title_bottom} table {table} stale {stale} covered {covered}"
            );
            if i == 0 || i == 23 {
                eprintln!("{info}");
            }
            if covered != 0
                || stale > 5
                || table < 50
                || titles < 100
                || body < 1000
                || second < 1000
            {
                frame.save(root.join("failed.png")).unwrap();
                panic!("{info}");
            }
            (body, titles, title_top, second)
        };
        let mut counts = vec![];
        let mut times = vec![];
        let mut worst_scene = Duration::ZERO;
        let mut worst_replay = Duration::ZERO;
        let press = Instant::now();
        event(&mut app, down(from, 1));
        for i in 0..24 {
            let start = if i == 0 { press } else { Instant::now() };
            let position = if wide {
                from + point(px(0.), px(75. + i as f32 * 16.))
            } else {
                to + point(px(i as f32 * 2.), px(0.))
            };
            event(
                &mut app,
                PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    pressed_button: Some(left),
                    modifiers: Default::default(),
                }),
            );
            app.update_window(win, |_, w, c| w.draw(c).clear(c))
                .unwrap();
            let scene = start.elapsed();
            let frame = app.capture_screenshot(win).unwrap();
            let total = start.elapsed();
            worst_scene = worst_scene.max(scene);
            worst_replay = worst_replay.max(total - scene);
            times.push(total);
            if wide {
                counts.push(check(&mut app, &frame, i));
            }
            if i == 0 {
                frame.save(root.join(format!("{kind}.png"))).unwrap();
            }
            app.update(|c| {
                let d = doc.read(c);
                if matches!(kind, "line" | "picture") {
                    assert!(
                        d.dragging_object() && d.wrap_preview(1, false).is_some(),
                        "{kind} at {from:?}"
                    );
                } else {
                    assert!(d.dragging_object(), "{kind} not picked up");
                    assert!(d.visible_objects().any(|o| o.picture.is_some()));
                }
            });
        }
        let first = times[0];
        times.sort();
        eprintln!(
            "{kind}: first {first:?} p95 {:?} max {:?}; event + scene max {worst_scene:?}, CPU replay max {worst_replay:?}",
            times[22], times[23]
        );
        assert!(times[23] < Duration::from_millis(50), "{kind}: {times:?}");
        if wide {
            let (body, titles, top, _) = counts[0];
            assert!(
                counts
                    .iter()
                    .all(|v| v.0.abs_diff(body) < body / 10 && v.1.abs_diff(titles) < titles / 5),
                "ink lost: {counts:?}"
            );
            assert!(
                counts.iter().any(|v| v.2.abs_diff(top) > 80),
                "the heading must move with the table: {counts:?}"
            );
            assert!(
                counts.iter().any(|v| v.3 > counts[0].3 + 50),
                "the next page must receive displaced text: {counts:?}"
            );
            let released = Instant::now();
            event(&mut app, up(from + point(px(0.), px(443.)), 1));
            let until = Instant::now() + Duration::from_secs(30);
            let mut n = 24;
            loop {
                let frame = draw(&mut app);
                if n == 24 {
                    let drop = released.elapsed();
                    eprintln!("wide table release: {drop:?}");
                    assert!(drop < Duration::from_millis(50));
                }
                let (ink, headings, _, _) = check(&mut app, &frame, n);
                assert!(
                    headings.abs_diff(titles) < titles / 5 && ink.abs_diff(body) < body / 4,
                    "changed ink on frame {n}: {ink} and {headings} (expected {body} and {titles})"
                );
                n += 1;
                if app.update(|c| {
                    let d = doc.read(c);
                    assert!(!d.typeset_failed, "{}", d.log);
                    d.wait_layout.is_none()
                        && !d.compiling
                        && d.spans_pending == 0
                        && [1, 2]
                            .iter()
                            .all(|p| d.images.get(p).is_some_and(|i| i.key.0 == d.versions[p]))
                }) {
                    break;
                }
                assert!(Instant::now() < until, "wide table final layout");
                app.run_until_parked();
            }
            eprintln!("{n} checked frames through final layout");
            break;
        }
        if kind == "table" {
            // Observe every sampled frame
            // through the final PDF. The untouched first paragraph must stay.
            let drop_at =
                app.update(|c| super::menu::on_page(doc.read(c), 375. * 65781.76, 390. * 65781.76));
            event(
                &mut app,
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: drop_at,
                    pressed_button: Some(left),
                    modifiers: Default::default(),
                }),
            );
            let before = Instant::now();
            event(&mut app, up(drop_at, 1));
            let dropped = draw(&mut app);
            let elapsed = before.elapsed();
            eprintln!("table drop to CPU page frame: {elapsed:?}");
            assert!(elapsed < Duration::from_millis(50));
            dropped.save(root.join("dropped.png")).unwrap();
            let mut frames = 0;
            let until = Instant::now() + Duration::from_secs(30);
            let original = paragraph(&initial);
            assert!(original.pixels().any(|p| p[0] < 100));
            let old_red = |im: &image::RgbaImage| im.enumerate_pixels().filter(red).count();
            assert!(paragraph(&dropped) == original && old_red(&dropped) > area * 85 / 100);
            loop {
                app.run_until_parked();
                let frame = draw(&mut app);
                frames += 1;
                assert!(
                    paragraph(&frame) == original,
                    "first paragraph changed in frame {frames}"
                );
                assert!(
                    old_red(&frame) > area * 85 / 100,
                    "picture lost in frame {frames}"
                );
                if app.update(|c| {
                    let d = doc.read(c);
                    d.wait_layout.is_none() && !d.compiling && d.images[&1].key.0 == d.versions[&1]
                }) {
                    break;
                }
                assert!(Instant::now() < until, "final table layout");
            }
            eprintln!("{frames} frames during drop: text and picture retained");
            app.update_window(win, |_, w, c| {
                doc.update(c, |d, c| {
                    assert_ne!(d.source.as_str(), SOURCE);
                    d.undo(w, c);
                    assert_eq!(d.source.as_str(), SOURCE);
                })
            })
            .unwrap();
            loop {
                app.run_until_parked();
                if app.update(|c| {
                    let d = doc.read(c);
                    d.spans_pending == 0 && !d.compiling && d.images[&1].key.0 == d.versions[&1]
                }) {
                    break;
                }
                assert!(Instant::now() < until, "undo table move");
                std::thread::sleep(Duration::from_millis(10));
            }
            draw(&mut app);
            continue;
        }
        if kind == "picture" {
            let last = to + point(px(46.), px(0.));
            let shift = Modifiers {
                shift: true,
                ..Default::default()
            };
            event(
                &mut app,
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: last,
                    pressed_button: Some(left),
                    modifiers: shift,
                }),
            );
            event(
                &mut app,
                PlatformInput::MouseUp(MouseUpEvent {
                    position: last,
                    button: left,
                    modifiers: shift,
                    click_count: 1,
                }),
            );
            let until = Instant::now() + Duration::from_secs(30);
            loop {
                app.run_until_parked();
                app.update_window(win, |_, w, c| w.draw(c).clear(c))
                    .unwrap();
                if app.update(|c| {
                    let d = doc.read(c);
                    d.wait_layout.is_none() && !d.compiling && d.images[&1].key.0 == d.versions[&1]
                }) {
                    break;
                }
                assert!(Instant::now() < until, "picture layout");
                std::thread::sleep(Duration::from_millis(10));
            }
            let button = app.update(|c| {
                let d = doc.read(c);
                let o = &d.source.objects()[0];
                assert!(!o.wrap);
                super::menu::on_page(d, o.points[0] as f64, o.points[1] as f64)
                    + point(px(25.), px(-25.))
            });
            let before_wrap = {
                let off = draw(&mut app);
                off.save(root.join("off.png")).unwrap();
                paragraph(&off)
            };
            let start = Instant::now();
            event(&mut app, down(button, 1));
            let frame = draw(&mut app);
            let elapsed = start.elapsed();
            eprintln!("Wrap button to CPU page frame: {elapsed:?}");
            frame.save(root.join("on.png")).unwrap();
            let reds = frame.enumerate_pixels().filter(red).collect::<Vec<_>>();
            assert!(
                reds.len() > area * 84 / 100 && reds.len() < area * 110 / 100,
                "lost picture, red pixels: {}",
                reds.len()
            );
            let left = reds.iter().map(|p| p.0).min().unwrap();
            let right = reds.iter().map(|p| p.0).max().unwrap();
            assert!(
                (right - left) < picture_side as u32 + 4,
                "picture fragments copied with the text"
            );
            assert!(
                paragraph(&frame) != before_wrap,
                "Wrap did not change the paragraph on the first frame"
            );
            assert!(elapsed < Duration::from_millis(50));
            assert!(app.update(|c| {
                let d = doc.read(c);
                assert!(d.source.contains("\\begin{luacode*}"));
                assert_eq!(
                    d.preamble_editor().1.unwrap(),
                    SOURCE.split("\\begin{document}").next().unwrap().trim_end()
                );
                d.source.objects()[0].wrap && d.wrap_preview(1, false).is_some()
            }));
            event(&mut app, up(button, 1));
            let settle = |app: &mut HeadlessAppContext| {
                let limit = Instant::now() + Duration::from_secs(30);
                loop {
                    app.run_until_parked();
                    app.update_window(win, |_, w, c| w.draw(c).clear(c))
                        .unwrap();
                    if app.update(|c| {
                        let d = doc.read(c);
                        assert!(!d.typeset_failed, "{}", d.log);
                        d.wait_layout.is_none()
                            && !d.compiling
                            && d.spans_pending == 0
                            && d.images[&1].key.0 == d.versions[&1]
                    }) {
                        break;
                    }
                    assert!(Instant::now() < limit, "picture history layout");
                    std::thread::sleep(Duration::from_millis(10));
                }
            };
            let key = |app: &mut HeadlessAppContext, name| {
                let start = Instant::now();
                app.update_window(win, |_, w, c| {
                    w.dispatch_keystroke(
                        Keystroke::parse(crate::ui::keymap::fixed_key(name)).unwrap(),
                        c,
                    );
                })
                .unwrap();
                let frame = draw(app);
                let elapsed = start.elapsed();
                eprintln!("{name} to CPU page frame: {elapsed:?}");
                assert!(elapsed < Duration::from_millis(50));
                frame
            };
            settle(&mut app);
            let saved = app.update(|c| doc.read(c).source.clone());
            // Compare unselected document pixels, not the floating toolbar and resize grips.
            doc.update(&mut app, |d, c| d.cancel_objects(c));
            let original = draw(&mut app);
            for wait_for_pdf in [false, true] {
                event(&mut app, down(last, 1));
                event(&mut app, up(last, 1));
                draw(&mut app);
                let deleted = key(&mut app, "delete");
                assert!(app.update(|c| doc.read(c).source.objects().is_empty()));
                assert_eq!(
                    deleted.enumerate_pixels().filter(red).count(),
                    0,
                    "stale graphic on deletion"
                );
                if wait_for_pdf {
                    settle(&mut app);
                    assert_eq!(draw(&mut app).enumerate_pixels().filter(red).count(), 0);
                }
                let restored = key(&mut app, "cmd-z");
                assert_eq!(app.update(|c| doc.read(c).source.clone()), saved);
                assert!(
                    restored.enumerate_pixels().filter(red).count() > area * 85 / 100,
                    "missing picture on Undo"
                );
                if paragraph(&restored) != paragraph(&original) {
                    original.save(root.join("before-delete.png")).unwrap();
                    restored.save(root.join("undo.png")).unwrap();
                    panic!("first frame mixed two layouts, wait_for_pdf={wait_for_pdf}");
                }
                settle(&mut app);
                assert!(draw(&mut app).enumerate_pixels().filter(red).count() > area * 85 / 100);
            }
            break;
        }
        doc.update(&mut app, |d, c| d.drag_over(c));
        event(&mut app, up(from, 1));
        draw(&mut app);
    }
    app.update(|c| c.quit());
}
