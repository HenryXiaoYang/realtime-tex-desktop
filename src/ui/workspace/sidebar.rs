// The sidebar: the open files as the design's sidebar tabs, above the project panel.
use super::*;
use crate::ui::Tip;
use crate::ui::design::{TextRole, Typography, shadow};
use gpui_kit::TestSupportExt;

impl Workspace {
    /// The open files, the design's sidebar tabs: each its file's icon (a dot while it has unsaved
    /// edits) and name, and its close button while it is hovered or shown.
    pub(super) fn render_open_files(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let theme = cx.theme().clone();
        let tabs = self.tabs.iter().enumerate().map(|(ix, d)| {
            let d = d.read(cx);
            let shown = ix == self.active;
            let name = d.name().to_string();
            let lead = if d.dirty {
                div()
                    .size(px(6.0))
                    .rounded(radius::PILL)
                    .bg(theme.blue)
                    .into_any_element()
            } else {
                Icon::default()
                    .path(if d.tex {
                        "icons/file-text.svg"
                    } else {
                        "icons/file.svg"
                    })
                    .size(px(16.0))
                    .into_any_element()
            };
            let group = SharedString::from(format!("tab-{ix}"));
            div()
                .id(("tab", ix))
                .debug_selector(move || format!("tab-{ix}"))
                .group(group.clone())
                .role(Role::Tab)
                .aria_label(name.clone())
                .aria_selected(shown)
                .flex()
                .items_center()
                .gap(space::S8)
                .py(space::S8)
                .px(space::S12)
                .rounded(radius::TAB)
                .text_role(TextRole::TabTitle)
                .cursor_pointer()
                .map(|t| {
                    if shown {
                        (t.bg(theme.tab_active).shadow(vec![shadow::tab()]))
                            .text_color(theme.tab_active_foreground)
                    } else {
                        (t.text_color(theme.tab_foreground)).hover(|s| s.bg(theme.sidebar_accent))
                    }
                })
                .on_click(cx.listener(move |this, _, _, cx| this.activate(ix, cx)))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .size(px(16.0))
                        .items_center()
                        .justify_center()
                        .child(lead),
                )
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(
                    div()
                        .flex_none()
                        .when(!shown, |d| {
                            d.invisible().group_hover(group, |s| s.visible())
                        })
                        .child(
                            Button::new(("close", ix))
                                .icon(Icon::default().path("icons/x.svg"))
                                .ghost()
                                .xsmall()
                                .tip("Close Tab (⌘W)")
                                .debug_selector(move || format!("tab-close-{ix}"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.close(ix, window, cx)
                                })),
                        ),
                )
                .test_support()
        });
        (!self.tabs.is_empty()).then(|| {
            div()
                .id("open-files")
                .debug_selector(|| "open-files".into())
                .role(Role::TabList)
                .aria_label("Open files")
                .flex()
                .flex_col()
                .flex_none()
                .max_h(relative(0.5))
                .overflow_y_scroll()
                .gap(space::S4)
                .p(space::S8)
                .children(tabs)
        })
    }
}

// it finds elements by `debug_selector`, which gpui records in debug builds only
#[cfg(all(test, debug_assertions))]
mod tests {
    use super::super::Workspace;
    use crate::ui::settings::AppSettings;
    use gpui_kit::component::Root;
    use gpui_kit::test::{TestEventExt, TestQueryExt, TestWindowExt};
    use gpui_kit::{
        AppContext, Bounds, Entity, MouseButton, Pixels, Role, TestAppContext, VisualTestContext,
        Window, px, size,
    };
    use std::path::PathBuf;

    /// A project of a .tex file and a text file, both open, the first one shown; no rtex.
    fn workspace<'a>(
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
            ws.activate(0, cx);
        });
        frames(cx);
        (dir, ws, cx)
    }

    fn frames(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.render_frame(cx));
        }
    }

    /// Where the tab named `name` is drawn.
    fn tab(cx: &mut VisualTestContext, name: &str) -> Bounds<Pixels> {
        cx.update(|window, _| {
            let tabs: Vec<_> = (window.find_all_by_label(name).into_iter())
                .filter(|e| e.role() == Some(Role::Tab))
                .collect();
            assert_eq!(tabs.len(), 1, "one tab for {name}");
            tabs[0].bounds()
        })
    }

    fn click(cx: &mut VisualTestContext, at: gpui_kit::Point<Pixels>) {
        cx.update(|window, cx| {
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            window.pointer_up(at, MouseButton::Left, cx);
        });
        frames(cx);
    }

    /// The open files are tabs in the project panel, one under the other above its files, none
    /// in the title bar; a click on one shows its file, and its close button closes it.
    #[gpui_kit::test]
    fn open_files_are_tabs_in_the_sidebar(cx: &mut TestAppContext) {
        let (dir, ws, cx) = workspace("sidebar-tabs", cx);
        let (main, notes) = (tab(cx, "main.tex"), tab(cx, "notes.txt"));
        let bar = cx.debug_bounds("title-tools").unwrap();
        let files = cx.debug_bounds("fold-files-header").unwrap();
        for t in [main, notes] {
            assert!(t.top() >= bar.bottom(), "{t:?} under the title bar");
            assert!(t.bottom() <= files.top(), "{t:?} above the files");
            assert!(t.right() <= files.right(), "{t:?} in the project panel");
        }
        assert!(notes.top() >= main.bottom(), "one under the other");
        click(cx, notes.center());
        let shown = cx.read(|cx| ws.read(cx).shown_file(cx));
        assert_eq!(
            shown.as_deref(),
            Some("notes.txt"),
            "the clicked tab's file shown"
        );
        let close = cx.debug_bounds("tab-close-1").unwrap();
        click(cx, close.center());
        let open: Vec<String> = cx.read(|cx| {
            (ws.read(cx).tabs.iter())
                .map(|d| d.read(cx).path.clone())
                .collect()
        });
        assert_eq!(open, ["main.tex"], "closed");
        assert_eq!(
            cx.read(|cx| ws.read(cx).shown_file(cx)).as_deref(),
            Some("main.tex")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
