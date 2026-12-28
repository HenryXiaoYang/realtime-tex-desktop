// No control's hover or hit box touches the edge of the bar, header or tab it sits in.
use super::Workspace;
use crate::ui::settings::AppSettings;
use gpui_kit::component::Root;
use gpui_kit::{AppContext, TestAppContext, VisualTestContext, Window, px, size};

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

/// A .tex file open with both panels shown: the title bar, the ribbon, the project panel, the
/// sidebar and the status bar drawn.
fn workspace<'a>(
    name: &str,
    cx: &'a mut TestAppContext,
) -> (std::path::PathBuf, &'a mut VisualTestContext) {
    // (a folder for each test: they run side by side)
    let dir = std::env::temp_dir().join(format!("rtd-insets-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\nSome text.\n\\end{document}\n",
    )
    .unwrap();
    cx.update(|cx| {
        crate::ui::init(cx);
        cx.set_global(AppSettings::default());
    });
    // no rtex: its reader thread would wake the test's scheduler from outside it
    crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
    let (_, cx) = cx.add_window_view(|window: &mut Window, cx| {
        let ws = cx.new(|cx| Workspace::new(dir.clone(), Some("main.tex".into()), window, cx));
        Root::new(ws, window, cx)
    });
    cx.simulate_resize(size(px(1460.0), px(900.0)));
    // the title measures the project panel on one frame and spans it on the next
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
    (dir, cx)
}

#[gpui_kit::test]
fn controls_keep_clear_of_their_edges(cx: &mut TestAppContext) {
    let (dir, cx) = workspace("edges", cx);
    assert_inset(cx, "tab-close-0", "tab-0", MIN_INSET);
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
    for tab in [
        "ribbon-tab-Home",
        "ribbon-tab-Insert",
        "ribbon-tab-Review",
        "ribbon-tab-View",
    ] {
        // an underline tab's line lies on the row's hairline: the bottom is the edge it meets
        for (side, inset) in insets(cx, tab, "ribbon-tabs-row") {
            assert!(
                side == "bottom" || inset >= MIN_INSET,
                "{tab} is {inset}px from the {side} of ribbon-tabs-row, under {MIN_INSET}px"
            );
        }
    }
    // the active first tab's left border on the project panel's divider, not a second line
    // beside it
    let divider = cx.debug_bounds("title-divider").unwrap();
    let tab = cx.debug_bounds("tab-0").unwrap();
    assert_eq!(tab.left(), divider.left(), "the first tab on the divider");
    // the tabs' fill from the divider to the bar's end, where this frame's layout puts it
    let tabs = cx.debug_bounds("title-tabs").unwrap();
    let bar = cx.debug_bounds("title-drag").unwrap();
    assert_eq!(
        tabs.left(),
        divider.right(),
        "the tabs' fill after the divider"
    );
    assert_eq!(tabs.right(), bar.right(), "the tabs' fill to the bar's end");
    assert_eq!((tabs.top(), tabs.bottom()), (bar.top(), bar.bottom()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn ribbon_tools_are_visible_and_operable(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt;
    let (dir, cx) = workspace("ribbon", cx);
    let click = |cx: &mut VisualTestContext, id: &'static str| {
        let b = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("Missing {id}"));
        cx.simulate_mouse_move(b.center(), None, Default::default());
        cx.run_until_parked();
        cx.simulate_click(b.center(), Default::default());
        cx.run_until_parked();
    };
    let check = |cx: &mut VisualTestContext, tools: &[&'static str]| {
        for width in [1460., 1000., 720., 1460.] {
            cx.simulate_resize(size(px(width), px(850.)));
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update(|w, cx| w.draw(cx).clear(cx));
            }
            let bar = cx.debug_bounds("ribbon-body").unwrap();
            for id in tools {
                let b = cx
                    .debug_bounds(id)
                    .unwrap_or_else(|| panic!("Missing {id} at {width}"));
                assert!(
                    b.left() >= bar.left()
                        && b.right() <= bar.right()
                        && b.bottom() <= bar.bottom(),
                    "{id} at {width}: {b:?} outside {bar:?}"
                );
            }
        }
    };
    click(cx, "ribbon-tab-Review");
    check(
        cx,
        &[
            "review-edits",
            "review-id",
            "review-new",
            "review-threads",
            "review-health",
            "review-checkpoint",
            "review-versions",
            "review-diff",
            "review-history",
            "review-conflicts",
            "review-stage",
        ],
    );
    click(cx, "review-new");
    assert!(cx.update(|w, cx| w.has_active_dialog(cx)));
    cx.update(|w, cx| w.close_dialog(cx));
    cx.run_until_parked();
    click(cx, "ribbon-tab-View");
    check(
        cx,
        &[
            "view-panel",
            "view-thumbnails",
            "view-inspector",
            "view-search",
            "view-back",
            "view-forward",
            "view-page",
            "view-marks",
            "view-fit",
            "view-reset",
            "view-zoom-out",
        ],
    );
    click(cx, "view-page");
    assert!(cx.update(|w, cx| w.has_active_dialog(cx)));
    cx.update(|w, cx| w.close_dialog(cx));
    cx.run_until_parked();
    click(cx, "ribbon-tab-Insert");
    check(
        cx,
        &[
            "design-plot",
            "design-tikz",
            "ins-spreadsheet",
            "ins-library",
            "ins-save-content",
            "ins-cite",
        ],
    );
    click(cx, "ins-save-content");
    assert!(cx.update(|w, cx| w.has_active_dialog(cx)));
    cx.update(|w, cx| w.close_dialog(cx));
    std::fs::remove_dir_all(dir).unwrap();
}
