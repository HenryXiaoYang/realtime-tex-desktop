// How the window's width shapes the workspace: below some widths the project panel, then the
// sidebar, step aside for the pages (a toggle brings one back for as long as the window stays
// narrow), and the ribbon tabs drop button labels when they do not fit (it measures itself
// each frame); the Home tab scrolls instead.
use super::ribbon::RibbonTab;
use super::*;
use std::cell::Cell;

/// The window width from which the project panel shows (beside the pages and the sidebar).
const LEFT_FROM: f32 = 1100.0;
/// The window width from which the sidebar shows.
const RIGHT_FROM: f32 = 940.0;
/// The window width that holds both beside the pages.
const BOTH_FROM: f32 = 820.0;
/// The smallest window: half of a 1440 pt screen, a ribbon tab and a page at 75%.
pub const MIN_WINDOW: (f32, f32) = (720.0, 480.0);

/// What the window's width allows, worked out once a frame.
#[derive(Default)]
pub(super) struct Fit {
    /// The project panel, the sidebar, shown although the window is narrow (until it widens).
    pub(super) left_anyway: bool,
    pub(super) right_anyway: bool,
    pub(super) left: bool,
    pub(super) right: bool,
    /// The panel on the right was the terminal when it last showed.
    pub(super) last_right_terminal: bool,
    /// How the notices in the corner stand.
    pub(super) notices: Rc<super::notices::Stack>,
    /// The ribbon's width last frame.
    pub(super) ribbon_w: Rc<Cell<f32>>,
    /// Its tools' height last frame.
    pub(super) ribbon_h: Rc<Cell<f32>>,
    /// The ribbon's scroll: how far its groups run past it.
    pub(super) ribbon_scroll: ScrollHandle,
    /// The file tabs' scroll, when they are too many for the title bar.
    pub(super) tabs_scroll: ScrollHandle,
    /// Measured label widths belong to the current tab and editor mode.
    labels: Rc<Cell<Labels>>,
    /// The panel under the pages (height) and the sidebar (width) last frame: the
    /// notifications sit clear of both, in the pages' corner.
    pub(super) bottom_h: Rc<Cell<f32>>,
    pub(super) right_w: Rc<Cell<f32>>,
    /// The project panel's width last frame: the title bar's name spans it.
    pub(super) left_w: Rc<Cell<f32>>,
}

#[derive(Default, Clone, Copy)]
struct Labels {
    tab: RibbonTab,
    visual: bool,
    level: usize,
    thresholds: [f32; 2],
}

impl Workspace {
    /// Which panels show, for the window's width now.
    pub(super) fn fit_panels(&mut self, window: &Window, cx: &App) {
        let w = f32::from(window.viewport_size().width);
        let inspector = self.inspector_visible(cx);
        let fit = &mut self.fit;
        let left_first = fit.left;
        if w >= LEFT_FROM {
            fit.left_anyway = false;
        }
        if w >= RIGHT_FROM {
            fit.right_anyway = false;
        }
        fit.left = !self.focus_mode && self.sidebar && (w >= LEFT_FROM || fit.left_anyway);
        fit.right = !self.terminal_open
            && !self.focus_mode
            && inspector
            && (w >= RIGHT_FROM || fit.right_anyway);
        // no room for both: the one asked for last shows
        if fit.left && fit.right && w < BOTH_FROM {
            if left_first {
                (fit.left, fit.left_anyway) = (false, false);
            } else {
                (fit.right, fit.right_anyway) = (false, false);
            }
        }
    }

    /// The project panel shown or hidden: one the window's width hid comes back first.
    pub(super) fn toggle_left(&mut self, cx: &mut Context<Self>) {
        if self.focus_mode {
            self.focus_mode = false;
            self.sidebar = true;
            self.fit.left_anyway = true;
            cx.notify();
            return;
        }
        if self.sidebar && !self.fit.left {
            self.fit.left_anyway = true;
        } else {
            self.sidebar = !self.fit.left;
            self.fit.left_anyway = false;
        }
        cx.notify();
    }

    /// The sidebar shown or hidden, likewise (the choice to close it is remembered).
    pub(super) fn toggle_right(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.focus_mode = false;
        if self.terminal_open {
            self.close_terminal(w, cx);
            self.fit.right_anyway = true;
            if settings::AppSettings::get(cx).inspector_closed {
                settings::AppSettings::set(cx, |s| s.inspector_closed = false);
            }
            return;
        }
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

    pub(super) fn insert_compact(&self) -> bool {
        self.label_level(RibbonTab::Insert, true) > 0
    }

    pub(super) fn label_level(&self, tab: RibbonTab, visual: bool) -> usize {
        let l = self.fit.labels.get();
        if l.tab == tab && l.visual == visual {
            l.level
        } else {
            0
        }
    }

    // On Review and View first drop the names under tall icons, then those beside
    // stacked commands. Restore each set once its measured width is available.
    pub(super) fn watch_labels(&self, tab: RibbonTab, visual: bool) -> impl IntoElement {
        let scroll = self.fit.ribbon_scroll.clone();
        let labels = self.fit.labels.clone();
        canvas(
            move |b, window, _| {
                let mut l = labels.get();
                if l.tab != tab || l.visual != visual {
                    l = Labels {
                        tab,
                        visual,
                        ..Default::default()
                    };
                }
                let limit = match tab {
                    RibbonTab::Home => 0,
                    _ => 2,
                };
                let view = f32::from(b.size.width);
                let over = f32::from(scroll.max_offset().x);
                let old = l.level;
                if over > 1. && l.level < limit {
                    l.thresholds[l.level] = view + over;
                    l.level += 1;
                } else if l.level > 0 && view >= l.thresholds[l.level - 1] {
                    l.level -= 1;
                }
                labels.set(l);
                if old != l.level {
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

/// How far a side panel is open, 0 to 1, on its way there.
pub(super) fn slide(id: &'static str, open: bool, window: &mut Window, cx: &mut App) -> f32 {
    use beui::motion::{Ease, Transition, animated, reduced_motion};
    let glide = if reduced_motion(cx) {
        Transition::NONE
    } else {
        Transition::tween(0.22, Ease::OUT)
    };
    // one that opens is drawn from its first frame: a field in it may have been given the keys,
    // which would go back to the page
    let least = if open { 0.001 } else { 0.0 };
    animated(id, f32::from(u8::from(open)), glide, window, cx).clamp(least, 1.0)
}

/// Panels side by side on the backdrop: no line between them, a grip under the pointer.
pub fn bare_split(id: &'static str) -> base::ResizablePanelGroup {
    use base::ResizeHandleState::*;
    use beui::motion::{Transition, animated};
    base::h_resizable(id).with_handle_appearance(Rc::new(|handle, window, cx| {
        let shown = match handle.state() {
            Idle => 0.0,
            Hovered => 0.35,
            Pressed | Dragging => 0.7,
        };
        let shown = animated("grip", shown, Transition::CSS, window, cx);
        let grip = div()
            .flex_none()
            .ml(px(-1.0))
            .w(px(3.0))
            .h(px(32.0))
            .rounded_full()
            .bg(cx.theme().foreground.opacity(shown));
        Some(
            div()
                .flex_none()
                .w(px(1.0))
                .h_full()
                .flex()
                .items_center()
                .child(grip)
                .into_any_element(),
        )
    }))
}

/// Over a card's corners, what is drawn under them (a page scrolled into one) covered with the
/// backdrop, and the card's thin border. A layer that clips the card would cost a pass of the
/// whole window at each frame.
pub fn round_corners(backdrop: Hsla, border: Hsla) -> impl IntoElement {
    // a thick ring round each corner, of which only the corner's square shows
    const COVER: f32 = 8.0;
    let corner = |right: bool, bottom: bool| {
        let ring = div()
            .absolute()
            .size(px(2.0 * (CARD_RADIUS + COVER)))
            .border(px(COVER))
            .border_color(backdrop)
            .rounded(px(CARD_RADIUS + COVER));
        div()
            .absolute()
            .size(px(CARD_RADIUS))
            .overflow_hidden()
            .map(|d| if right { d.right_0() } else { d.left_0() })
            .map(|d| if bottom { d.bottom_0() } else { d.top_0() })
            .child(
                ring.map(|d| {
                    if right {
                        d.right(px(-COVER))
                    } else {
                        d.left(px(-COVER))
                    }
                })
                .map(|d| {
                    if bottom {
                        d.bottom(px(-COVER))
                    } else {
                        d.top(px(-COVER))
                    }
                }),
            )
    };
    div()
        .absolute()
        .inset_0()
        .children(
            [(false, false), (true, false), (false, true), (true, true)].map(|(r, b)| corner(r, b)),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .border_1()
                .border_color(border)
                .rounded(px(CARD_RADIUS)),
        )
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

    /// The workspace at three widths: the panels step aside, a toggle brings a
    /// hidden panel back until the window widens. `cargo test --release layout_follows_the_width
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
            crate::ui::init(cx);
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
        assert!(
            !middle.0 && middle.1,
            "the project panel steps aside at 1000"
        );
        assert!(!narrow.0 && !narrow.1, "both at 800");
        assert!(narrow.2 > middle.2 - 400.0, "the pages get the room");
        // a toggle while narrow brings the panel back; widening forgets that
        ws.update(cx, |ws, cx| ws.toggle_left(cx));
        assert!(at(800.0, cx).0, "shown on request");
        assert!(at(1460.0, cx).0);
        assert!(!at(800.0, cx).0, "narrow again: aside again");
        // of the two, a narrow window shows the one asked for last
        ws.update(cx, |ws, cx| ws.toggle_left(cx));
        assert!(at(MIN_WINDOW.0, cx).0);
        ws.update_in(cx, |ws, w, cx| ws.toggle_right(w, cx));
        let shown = at(MIN_WINDOW.0, cx);
        assert_eq!((shown.0, shown.1), (false, true));
        ws.update(cx, |ws, cx| ws.toggle_left(cx));
        let shown = at(MIN_WINDOW.0, cx);
        assert_eq!((shown.0, shown.1), (true, false));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
