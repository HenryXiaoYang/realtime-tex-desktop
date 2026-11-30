// No control's hover or hit box touches the edge of the bar, header or tab it sits in.
use super::Workspace;
use crate::ui::settings::AppSettings;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, Window, px, size};
use std::path::PathBuf;

/// The least room, in px, between a control's box and each edge of the box it sits in.
pub(crate) const MIN_INSET: f32 = 4.0;

/// How far `control` sits inside each edge of `container` (both `debug_selector`s), in px.
fn insets(
    cx: &mut VisualTestContext,
    control: &'static str,
    container: &'static str,
) -> [(&'static str, f32); 4] {
    let c = cx
        .debug_bounds(control)
        .unwrap_or_else(|| panic!("{control} not drawn"));
    let b = cx
        .debug_bounds(container)
        .unwrap_or_else(|| panic!("{container} not drawn"));
    [
        ("top", c.top() - b.top()),
        ("right", b.right() - c.right()),
        ("bottom", b.bottom() - c.bottom()),
        ("left", c.left() - b.left()),
    ]
    .map(|(side, inset)| (side, f32::from(inset)))
}

/// `control` at least `min` px inside each edge of `container`.
pub(crate) fn assert_inset(
    cx: &mut VisualTestContext,
    control: &'static str,
    container: &'static str,
    min: f32,
) {
    for (side, inset) in insets(cx, control, container) {
        assert!(
            inset >= min,
            "{control} is {inset}px from the {side} of {container}, under {min}px"
        );
    }
}

/// A .tex file and a text file open, the .tex one shown with both panels: the title bar, the
/// ribbon, the project panel, the sidebar and the status bar drawn; no rtex. For the window's
/// tests (`name` names its folder).
pub(super) fn workspace<'a>(
    name: &str,
    cx: &'a mut TestAppContext,
) -> (PathBuf, Entity<Workspace>, &'a mut VisualTestContext) {
    let dir = std::env::temp_dir().join(format!("rtd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let tex = "\\documentclass{article}\n\\begin{document}\nSome text.\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), tex).unwrap();
    std::fs::write(dir.join("notes.txt"), "notes").unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(AppSettings::default());
    });
    // no rtex: its reader thread would wake the test's scheduler from outside it
    crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
    let mut made = None;
    let (_, cx) = cx.add_window_view(|window: &mut Window, cx| {
        let ws = cx.new(|cx| Workspace::new(dir.clone(), Some("main.tex".into()), window, cx));
        made = Some(ws.clone());
        Root::new(ws, window, cx)
    });
    let ws = made.unwrap();
    cx.simulate_resize(size(px(1460.0), px(900.0)));
    ws.update_in(cx, |ws, window, cx| {
        ws.open("notes.txt".into(), window, cx);
        ws.open("main.tex".into(), window, cx);
    });
    frames(cx);
    (dir, ws, cx)
}

/// A few frames drawn: a panel measured on one is laid out on the next.
pub(super) fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.render_frame(cx));
    }
}

#[gpui_kit::test]
fn controls_keep_clear_of_their_edges(cx: &mut TestAppContext) {
    let (dir, _, cx) = workspace("insets", cx);
    assert_inset(cx, "tab-close-0", "tab-0", MIN_INSET);
    assert_inset(cx, "tab-0", "open-files", MIN_INSET);
    for segment in ["mode-visual", "mode-source"] {
        assert_inset(cx, segment, "mode-switch", MIN_INSET);
    }
    assert_inset(cx, "mode-switch", "title-tools", MIN_INSET);
    for button in ["fold-files", "new-file", "new-folder", "collapse"] {
        assert_inset(cx, button, "fold-files-header", MIN_INSET);
    }
    assert_inset(cx, "fold-outline", "fold-outline-header", MIN_INSET);
    assert_inset(cx, "inspector-close", "inspector-header", MIN_INSET);
    for button in [
        "toggle-sidebar",
        "toggle-problems",
        "zoom-out",
        "zoom",
        "zoom-in",
        "toggle-terminal",
        "toggle-logs",
        "settings",
        "toggle-inspector",
    ] {
        assert_inset(cx, button, "status-bar", MIN_INSET);
    }
    for tab in ["ribbon-tab-Home", "ribbon-tab-Insert"] {
        // an underline tab's line lies on the row's hairline: the bottom is the edge it meets
        for (side, inset) in insets(cx, tab, "ribbon-tabs-row") {
            assert!(
                side == "bottom" || inset >= MIN_INSET,
                "{tab} is {inset}px from the {side} of ribbon-tabs-row, under {MIN_INSET}px"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
