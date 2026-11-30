// Every window drawn off screen by the Metal renderer, in four of the app's themes, as PNGs: a
// look at the interface with no window on screen. `RTD_SHOTS=dir cargo test shots -- --ignored`
// writes dir/<theme>-<window>.png; no rtex, so the workspaces have no pages.
#![cfg(test)]
use crate::ui::projects::{Projects, Recent};
use crate::ui::settings::AppSettings;
use crate::ui::workspace::{LEFT_FROM, Workspace, open_settings};
use crate::ui::{about, tex_setup, themes, welcome};
use gpui_kit::{AppContext, HeadlessAppContext, WindowBounds, WindowOptions, px, size};
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn shots() {
    let out = PathBuf::from(std::env::var("RTD_SHOTS").expect("RTD_SHOTS=dir"));
    std::fs::create_dir_all(&out).unwrap();
    let project = out.join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(
        project.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\nSome text.\n\\end{document}\n",
    )
    .unwrap();
    std::fs::write(project.join("notes.txt"), "Notes on the draft.\n").unwrap();
    for (mode, theme) in [
        ("light", themes::DEFAULT_LIGHT),
        ("dark", themes::DEFAULT_DARK),
        ("light", "Twilight Light"),
        ("dark", "Dracula"),
    ] {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_apple::AppleTextSystem::new()),
            Arc::new(gpui_kit::assets::AllAssets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(|cx| {
            crate::ui::start_app(
                AppSettings {
                    theme: mode.into(),
                    light_theme: theme.into(),
                    dark_theme: theme.into(),
                    ..AppSettings::default()
                },
                cx,
            );
            crate::engine::configure(project.join("no-rtex").to_str().unwrap(), "");
            cx.set_global(Projects::default());
            let recent = |name: &str| Recent {
                root: out.join(name),
                file: None,
                open: false,
            };
            cx.global_mut::<Projects>().list = vec![recent("project"), recent("thesis")];
            welcome::open_window(cx);
            about::open_about(cx);
            tex_setup::open_tex_setup(cx);
            open_settings(cx);
            for (shown, width) in [("main.tex", 1460.0), ("notes.txt", LEFT_FROM - 100.0)] {
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::centered(size(px(width), px(900.0)), cx)),
                    ..Default::default()
                };
                let dir = project.clone();
                gpui_kit::open_window(options, cx, move |window, cx| {
                    cx.new(|cx| {
                        let mut ws = Workspace::new(dir, Some("main.tex".into()), window, cx);
                        ws.open("notes.txt".into(), window, cx);
                        ws.open(shown.into(), window, cx);
                        ws
                    })
                })
                .unwrap();
            }
        });
        let names = [
            "welcome",
            "about",
            "tex-setup",
            "settings",
            "workspace",
            "workspace-folded",
        ];
        let windows = cx.update(|cx| cx.windows());
        assert_eq!(windows.len(), names.len());
        for _ in 0..3 {
            cx.run_until_parked();
            for &w in &windows {
                cx.update_window(w, |_, window, cx| window.draw(cx).clear(cx))
                    .unwrap();
            }
        }
        let slug = theme.to_lowercase().replace(' ', "-");
        for (w, name) in windows.into_iter().zip(names) {
            let shot = cx.capture_screenshot(w).unwrap();
            let path = out.join(format!("{slug}-{name}.png"));
            shot.save(&path).unwrap();
            println!("{}", path.display());
        }
    }
}

/// The workspace caught half-way through its motion, on the test clock: the sidebar folding,
/// then a tab closing (the next one's glass and its pages blending in), then the sidebar
/// unfolding. `RTD_SHOTS=dir cargo test motion_shots -- --ignored` writes dir/motion-<n>.png.
#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn motion_shots() {
    use crate::ui::design::motion::{EXPAND, TAB};
    let out = PathBuf::from(std::env::var("RTD_SHOTS").expect("RTD_SHOTS=dir"));
    let project = out.join("motion");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("main.tex"), "\\documentclass{article}\n").unwrap();
    std::fs::write(project.join("notes.txt"), "Notes on the draft.\n").unwrap();
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(gpui_apple::AppleTextSystem::new()),
        Arc::new(gpui_kit::assets::AllAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    let (window, ws) = cx.update(|cx| {
        crate::ui::start_app(AppSettings::default(), cx);
        cx.set_reduce_motion(false);
        crate::engine::configure(project.join("no-rtex").to_str().unwrap(), "");
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(size(px(1460.0), px(900.0)), cx)),
            ..Default::default()
        };
        let dir = project.clone();
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| {
                let mut ws = Workspace::new(dir, Some("notes.txt".into()), window, cx);
                ws.open("main.tex".into(), window, cx);
                ws
            })
        })
        .unwrap()
    });
    let shot = |cx: &mut HeadlessAppContext, name: &str| {
        for _ in 0..3 {
            cx.run_until_parked();
            (window.update(cx, |_, window, cx| window.draw(cx).clear(cx))).unwrap();
        }
        let path = out.join(format!("motion-{name}.png"));
        cx.capture_screenshot(window).unwrap().save(&path).unwrap();
        println!("{}", path.display());
    };
    cx.background_executor.advance_clock(EXPAND);
    shot(&mut cx, "0-rest");
    type Step = fn(&mut Workspace, &mut gpui_kit::Window, &mut gpui_kit::Context<Workspace>);
    let steps: [(Step, _); 3] = [
        (|ws, _, cx| ws.toggle_left(cx), EXPAND / 2),
        (|ws, window, cx| ws.close(1, window, cx), TAB / 2),
        (|ws, _, cx| ws.toggle_left(cx), EXPAND / 2),
    ];
    for (n, (step, half)) in steps.into_iter().enumerate() {
        let ws = ws.clone();
        (window.update(&mut cx, |_, window, cx| {
            ws.update(cx, |ws, cx| step(ws, window, cx))
        }))
        .unwrap();
        shot(&mut cx, &format!("{}-start", n + 1));
        cx.background_executor.advance_clock(half);
        shot(&mut cx, &format!("{}-half", n + 1));
        cx.background_executor.advance_clock(EXPAND);
        shot(&mut cx, &format!("{}-end", n + 1));
    }
}
