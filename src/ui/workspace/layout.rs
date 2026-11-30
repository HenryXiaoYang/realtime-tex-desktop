// How the window's width shapes the workspace: below some widths the project panel folds to its
// rail, then the sidebar steps aside, for the pages (a toggle brings one back for as long as the
// window stays narrow), and the Insert tab drops its buttons' names when they do not fit (it measures itself
// each frame); the Home tab scrolls instead.
use super::*;
use std::cell::Cell;

/// The window width from which the project panel is unfolded (beside the pages and the sidebar).
const LEFT_FROM: f32 = 1100.0;
/// The window width from which the sidebar shows.
const RIGHT_FROM: f32 = 940.0;
/// The smallest window: half of a 1440 pt screen, a ribbon tab and a page at 75%.
pub const MIN_WINDOW: (f32, f32) = (720.0, 480.0);

/// What the window's width allows, worked out once a frame.
#[derive(Default)]
pub(super) struct Fit {
    /// The project panel unfolded, the sidebar shown, although the window is narrow (until it
    /// widens).
    pub(super) left_anyway: bool,
    pub(super) right_anyway: bool,
    pub(super) left: bool,
    pub(super) right: bool,
    /// The ribbon's width last frame.
    pub(super) ribbon_w: Rc<Cell<f32>>,
    /// The ribbon's scroll: how far its groups run past it.
    pub(super) ribbon_scroll: ScrollHandle,
    /// The Insert tab shows its buttons' names no more (they ran past the ribbon), and how wide
    /// they made it then.
    insert_compact: Rc<Cell<bool>>,
    insert_full_w: Rc<Cell<f32>>,
    /// The panel under the pages (height) and the sidebar (width) last frame: the
    /// notifications sit clear of both, in the pages' corner.
    pub(super) bottom_h: Rc<Cell<f32>>,
    pub(super) right_w: Rc<Cell<f32>>,
}

impl Workspace {
    /// Which panels show, for the window's width now.
    pub(super) fn fit_panels(&mut self, window: &Window, cx: &App) {
        let w = f32::from(window.viewport_size().width);
        let inspector = self.inspector_visible(cx);
        let fit = &mut self.fit;
        if w >= LEFT_FROM {
            fit.left_anyway = false;
        }
        if w >= RIGHT_FROM {
            fit.right_anyway = false;
        }
        fit.left = self.sidebar && (w >= LEFT_FROM || fit.left_anyway);
        fit.right = inspector && (w >= RIGHT_FROM || fit.right_anyway);
    }

    /// The project panel unfolded or folded to its rail: one the window's width folded unfolds
    /// first.
    pub(super) fn toggle_left(&mut self, cx: &mut Context<Self>) {
        if self.sidebar && !self.fit.left {
            self.fit.left_anyway = true;
        } else {
            self.sidebar = !self.fit.left;
            self.fit.left_anyway = false;
        }
        cx.notify();
    }

    /// The sidebar shown or hidden, likewise (the choice to close it is remembered).
    pub(super) fn toggle_right(&mut self, cx: &mut Context<Self>) {
        let closed = settings::AppSettings::get(cx).inspector_closed;
        if !closed && !self.fit.right {
            self.fit.right_anyway = true;
        } else if self.fit.right_anyway {
            self.fit.right_anyway = false;
        } else {
            settings::AppSettings::set(cx, |s| s.inspector_closed = !closed);
        }
        cx.notify();
    }

    /// Whether the Insert tab shows its buttons as icons alone.
    pub(super) fn insert_compact(&self) -> bool {
        self.fit.insert_compact.get()
    }

    /// A canvas over the ribbon that, on the Insert tab (`on`), drops its buttons' names when
    /// they ran past the ribbon last frame and gives them back once it is as wide as they made
    /// it: measured, not guessed.
    pub(super) fn watch_insert(&self, on: bool) -> impl IntoElement {
        let (scroll, compact, full) = (
            self.fit.ribbon_scroll.clone(),
            self.fit.insert_compact.clone(),
            self.fit.insert_full_w.clone(),
        );
        canvas(
            move |b, window, _| {
                let view = f32::from(b.size.width);
                let over = f32::from(scroll.max_offset().x);
                if !on {
                } else if !compact.get() && over > 1.0 {
                    full.set(view + over);
                    compact.set(true);
                    window.refresh();
                } else if compact.get() && view >= full.get() {
                    compact.set(false);
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// A canvas that keeps the ribbon's width for the next frame, redrawing when it changed.
    pub(super) fn measure_ribbon(&self) -> impl IntoElement {
        measure(self.fit.ribbon_w.clone())
    }
}

/// A canvas over an element (absolute, its size) that keeps the element's width in `w` for
/// the next frame, redrawing when it changed.
pub(super) fn measure(w: Rc<Cell<f32>>) -> impl IntoElement {
    measure_by(w, |s| s.width)
}

/// The same for the element's height.
pub(super) fn measure_height(h: Rc<Cell<f32>>) -> impl IntoElement {
    measure_by(h, |s| s.height)
}

fn measure_by(v: Rc<Cell<f32>>, of: fn(Size<Pixels>) -> Pixels) -> impl IntoElement {
    canvas(
        move |b, window, _| {
            let now = f32::from(of(b.size));
            if (now - v.get()).abs() > 1.0 {
                v.set(now);
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod e2e {
    use super::super::Workspace;
    use super::MIN_WINDOW;
    use crate::engine;
    use crate::ui::settings::AppSettings;
    use gpui_kit::{TestAppContext, Window, px, size};

    /// The workspace at three widths: the project panel folds and the sidebar steps aside, a
    /// toggle brings a panel back until the window widens. `cargo test --release layout_follows_the_width
    /// -- --ignored --nocapture` (opens a document with rtex).
    #[gpui_kit::test]
    #[ignore]
    fn layout_follows_the_width(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-layout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("main.tex"),
            "\\documentclass{article}\n\\begin{document}\nSome text.\n\\end{document}\n",
        )
        .unwrap();
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(AppSettings::default());
        });
        engine::configure("", "/Library/TeX/texbin");
        let (ws, cx) = cx.add_window_view(|window: &mut Window, cx| {
            Workspace::new(dir.clone(), Some("main.tex".into()), window, cx)
        });
        let at = |w: f32, cx: &mut gpui_kit::VisualTestContext| {
            cx.simulate_resize(size(px(w), px(900.0)));
            // a few frames: the ribbon measures itself on one and fits on the next
            for _ in 0..3 {
                cx.run_until_parked();
            }
            cx.read(|cx| {
                let ws = ws.read(cx);
                (ws.fit.left, ws.fit.right, ws.fit.ribbon_w.get())
            })
        };
        let wide = at(1460.0, cx);
        let middle = at(1000.0, cx);
        let narrow = at(800.0, cx);
        let least = at(MIN_WINDOW.0, cx);
        println!("1460: {wide:?}\n1000: {middle:?}\n 800: {narrow:?}\n 720: {least:?}");
        assert!(wide.0 && wide.1, "both panels at 1460");
        assert!(!middle.0 && middle.1, "the project panel folds at 1000");
        assert!(!narrow.0 && !narrow.1, "both at 800");
        assert!(narrow.2 > middle.2 - 400.0, "the pages get the room");
        // a toggle while narrow brings the panel back; widening forgets that
        ws.update(cx, |ws, cx| ws.toggle_left(cx));
        assert!(at(800.0, cx).0, "unfolded on request");
        assert!(at(1460.0, cx).0);
        assert!(!at(800.0, cx).0, "narrow again: folded again");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// it finds elements by `debug_selector`, which gpui records in debug builds only
#[cfg(all(test, debug_assertions))]
mod tests {
    use super::super::insets::workspace;
    use crate::ui::design::{radius, space};
    use gpui_kit::{Corners, TestAppContext};

    /// The pages lie in a pane of the design's radius, the frame's gap from the project panel,
    /// the ribbon, the sidebar and the status bar; the sidebar is the gap from the window's edge.
    #[gpui_kit::test]
    fn the_pages_are_a_pane_in_the_frame(cx: &mut TestAppContext) {
        let (dir, _, cx) = workspace("frame", cx);
        let at = |cx: &mut gpui_kit::VisualTestContext, s: &'static str| {
            cx.debug_bounds(s)
                .unwrap_or_else(|| panic!("{s} not drawn"))
        };
        let pages = at(cx, "pages");
        let gap = space::FRAME;
        let inspector = at(cx, "inspector");
        assert_eq!(
            pages.left() - at(cx, "sidebar").right(),
            gap,
            "from the project panel"
        );
        assert_eq!(
            pages.top() - at(cx, "ribbon").bottom(),
            gap,
            "from the ribbon"
        );
        assert_eq!(inspector.left() - pages.right(), gap, "from the sidebar");
        assert_eq!(
            at(cx, "status-bar").top() - pages.bottom(),
            gap,
            "from the status bar"
        );
        let width = cx.update(|window, _| window.viewport_size().width);
        assert_eq!(
            width - inspector.right(),
            gap,
            "the sidebar from the window's edge"
        );
        let (quads, scale) = cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
        let pane = pages.scale(scale);
        let drawn = (quads.iter())
            .find(|q| q.bounds == pane)
            .expect("the pages' pane painted");
        assert_eq!(drawn.corner_radii, Corners::all(radius::PANE.scale(scale)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
