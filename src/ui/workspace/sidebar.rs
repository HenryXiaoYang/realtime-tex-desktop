// The sidebar: the open files as the design's sidebar tabs, above the project panel; as wide as
// its edge is dragged, or folded to a rail of the tabs' icons.
use super::*;
use crate::ui::Tip;
use crate::ui::design::motion;
use crate::ui::design::{shadow, sidebar};
use gpui_kit::TestSupportExt;
use gpui_kit::component::resizable::HandleEdge;
use gpui_kit::component::{Theme, resize_handle};

const NARROWEST: Pixels = px(160.0);
const WIDEST: Pixels = px(640.0);
const ICON: Pixels = px(16.0);

#[derive(Clone)]
pub(super) struct ResizeSidebar;

impl Render for ResizeSidebar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl Workspace {
    pub(super) fn drag_sidebar(&mut self, x: Pixels, cx: &mut Context<Self>) {
        self.sidebar_w = x.max(NARROWEST).min(WIDEST);
        cx.notify();
    }

    pub(super) fn render_sidebar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        // 1 unfolded, 0 on the rail: the width drawn between the two (a drag moves it at once)
        let target = if self.fit.left { 1. } else { 0. };
        let open = motion::tween("sidebar-open", target, motion::EXPAND, window, cx);
        let rail = open == 0.;
        let width = sidebar::RAIL + (self.sidebar_w - sidebar::RAIL) * open;
        div()
            .flex_none()
            .h_full()
            .w(width)
            .debug_selector(|| "sidebar".into())
            .bg(crate::ui::palette::panel(&theme))
            .text_color(theme.sidebar_foreground)
            // folding, the panel keeps its width under the edge moving over it
            .when(open > 0. && open < 1., |d| d.overflow_hidden())
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .h_full()
                    .w(if rail { sidebar::RAIL } else { self.sidebar_w })
                    .children(self.render_open_files(open, window, cx))
                    .when(!rail, |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .opacity(open)
                                .child(self.render_project_panel(cx)),
                        )
                        .child(
                            resize_handle("sidebar-edge", Axis::Horizontal)
                                .inside(HandleEdge::Trailing)
                                .with_appearance(design::handle())
                                .debug_selector(|| "sidebar-edge".into())
                                .on_drag(ResizeSidebar, |drag, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.new(|_| drag.clone())
                                }),
                        )
                    }),
            )
    }

    /// The tabs, their names `open` of the way in (none on the rail, 0); a new one grows in, a
    /// closed one collapses out, and the shown one's glass blends from the last.
    fn render_open_files(
        &self,
        open: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let theme = cx.theme().clone();
        let rail = open == 0.;
        let height = self.tab_motion.height.clone();
        let mut rows: Vec<AnyElement> = (self.tabs.iter().enumerate())
            .map(|(ix, d)| {
                let id = d.entity_id();
                let (name, lead) = {
                    let d = d.read(cx);
                    (
                        SharedString::from(d.name().to_string()),
                        lead(d.dirty, d.tex, &theme),
                    )
                };
                let shown = ix == self.active;
                let glass = if shown { 1. } else { 0. };
                let key = ElementId::from(("tab-glass", id));
                let glass = motion::tween(key, glass, motion::TAB, window, cx);
                let close = Button::new(("close", ix))
                    .icon(Icon::default().path("icons/x.svg"))
                    .ghost()
                    .xsmall()
                    .tip("Close Tab (⌘W)")
                    .debug_selector(move || format!("tab-close-{ix}"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close(ix, window, cx)
                    }));
                let wash = theme.sidebar_accent;
                tab_face(lead, name.clone(), glass, rail, &theme)
                    .id(("tab", ix))
                    .debug_selector(move || format!("tab-{ix}"))
                    .role(Role::Tab)
                    .aria_label(name.clone())
                    .aria_selected(shown)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.activate(ix, cx)))
                    .child(layout::measure_height(height.clone()))
                    .test_support()
                    // the wash under the pointer, and the close button with it (the shown tab's
                    // always), lit and unlit over HOVER
                    .hover_fade(move |t, lit| {
                        let t = t.bg(wash.opacity(lit * (1. - glass)));
                        if rail {
                            return t.tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(name.clone())
                                    .build(window, cx)
                            });
                        }
                        let close_shown = lit.max(glass);
                        t.child(
                            div()
                                .flex_none()
                                .opacity(open * close_shown)
                                .when(close_shown == 0., |d| d.invisible())
                                .child(close),
                        )
                    })
                    .with_tab_motion(("tab-in", id), self.tab_motion.height.get(), false)
                    .into_any_element()
            })
            .collect();
        for c in &self.tab_motion.closing {
            let glass = if c.shown { 1. } else { 0. };
            let face = tab_face(
                lead(false, c.tex, &theme),
                c.name.clone(),
                glass,
                rail,
                &theme,
            );
            let row = face.with_tab_motion(("tab-out", c.id), self.tab_motion.height.get(), true);
            rows.insert(c.slot.min(rows.len()), row.into_any_element());
        }
        (!rows.is_empty()).then(|| {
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
                .pt(space::S8 - TAB_GAP)
                .pb(space::S8)
                .px(space::S8)
                .children(rows)
        })
    }

    /// Tab `ix`, of `doc`, just closed: drawn collapsing out for TAB.
    pub(super) fn tab_closed(&mut self, ix: usize, doc: &Entity<Doc>, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        let id = doc.entity_id();
        let d = doc.read(cx);
        let done = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::TAB).await;
            let _ = this.update(cx, |this, cx| {
                this.tab_motion.closing.retain(|c| c.id != id);
                cx.notify();
            });
        });
        self.tab_motion.closing.push(Closing {
            id,
            slot: ix,
            name: d.name().to_string().into(),
            tex: d.tex,
            shown: ix == self.active,
            _done: done,
        });
    }
}

const TAB_GAP: Pixels = space::S4;

/// The tabs in motion.
#[derive(Default)]
pub(super) struct TabMotion {
    /// A tab's height, measured: what a new one grows to and a closed one collapses from.
    height: Rc<std::cell::Cell<f32>>,
    closing: Vec<Closing>,
}

/// A closed tab, drawn while it collapses out: what it showed, and where.
struct Closing {
    id: EntityId,
    slot: usize,
    name: SharedString,
    tex: bool,
    shown: bool,
    _done: Task<()>,
}

/// A tab's look: its icon (or the dot of unsaved edits) and name, on the rail its icon alone;
/// `glass` of the way to the shown tab's glass, shadow and ink.
fn tab_face(lead: AnyElement, name: SharedString, glass: f32, rail: bool, theme: &Theme) -> Div {
    use gpui_kit::base::animation::Lerp;
    div()
        .relative()
        .flex()
        .items_center()
        .gap(space::S8)
        .py(space::S8)
        .px(space::S12)
        .rounded(radius::TAB)
        .text_role(TextRole::TabTitle)
        .text_color(
            theme
                .tab_foreground
                .lerp(&theme.tab_active_foreground, glass),
        )
        .when(glass > 0., |t| {
            t.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius::TAB)
                    .bg(theme.tab_active)
                    .shadow(vec![shadow::tab()])
                    .opacity(glass),
            )
        })
        .child(
            div()
                .flex()
                .flex_none()
                .size(ICON)
                .items_center()
                .justify_center()
                .child(lead),
        )
        .map(|t| match rail {
            true => t.justify_center(),
            false => t.child(div().flex_1().min_w_0().truncate().child(name)),
        })
}

fn lead(dirty: bool, tex: bool, theme: &Theme) -> AnyElement {
    if dirty {
        return div()
            .size(px(6.0))
            .rounded(radius::PILL)
            .bg(theme.blue)
            .into_any_element();
    }
    let icon = if tex {
        "icons/file-text.svg"
    } else {
        "icons/file.svg"
    };
    Icon::default().path(icon).size(ICON).into_any_element()
}

trait TabMotionExt: IntoElement + Sized + 'static {
    /// A tab growing in (or, `out`, collapsing out) over TAB: its height to `h` (when one has
    /// been measured) with the gap above it, which it holds, and its opacity.
    fn with_tab_motion(self, id: impl Into<ElementId>, h: f32, out: bool) -> AnimationElement<Div> {
        // the gap above it a block of its own: a padding would not let it close up
        let row = div().child(div().h(TAB_GAP)).child(self);
        row.with_animation(id, motion::once(motion::TAB), move |row, t| {
            if !out && t >= 1. {
                return row;
            }
            // a closed one as tall as the tabs, its close button gone
            let t = if out { 1. - t } else { t };
            let tall = h + f32::from(TAB_GAP);
            (row.overflow_hidden().when(h > 0., |r| r.h(px(tall * t)))).opacity(t)
        })
    }
}

impl<E: IntoElement + 'static> TabMotionExt for E {}

// it finds elements by `debug_selector`, which gpui records in debug builds only
#[cfg(all(test, debug_assertions))]
mod tests {
    use super::super::insets::{frames, workspace};
    use crate::ui::design::motion::{EXPAND, HOVER, TAB, ease};
    use gpui_kit::test::{TestEventExt, TestQueryExt};
    use gpui_kit::{Bounds, MouseButton, Pixels, Role, TestAppContext, VisualTestContext, px};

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

    #[gpui_kit::test]
    fn the_sidebar_folds_to_a_rail_and_back(cx: &mut TestAppContext) {
        let (dir, _, cx) = workspace("sidebar-rail", cx);
        let width = |cx: &mut VisualTestContext| cx.debug_bounds("sidebar").unwrap().size.width;
        assert_eq!(width(cx), px(240.0), "the design's width");
        let edge = cx.debug_bounds("sidebar-edge").unwrap().center();
        cx.update(|window, cx| {
            window.pointer_move(edge, None, cx);
            window.pointer_down(edge, MouseButton::Left, cx);
            for x in [edge.x + px(10.0), px(300.0)] {
                window.pointer_move(gpui_kit::point(x, edge.y), Some(MouseButton::Left), cx);
            }
            window.pointer_up(gpui_kit::point(px(300.0), edge.y), MouseButton::Left, cx);
        });
        frames(cx);
        assert_eq!(width(cx), px(300.0), "dragged");
        let toggle = cx.debug_bounds("toggle-sidebar").unwrap().center();
        click(cx, toggle);
        assert_eq!(width(cx), px(56.0), "the rail");
        let rail = cx.debug_bounds("sidebar").unwrap();
        for name in ["main.tex", "notes.txt"] {
            let t = tab(cx, name);
            assert!(
                t.left() >= rail.left() && t.right() <= rail.right(),
                "{name} {t:?} on the rail {rail:?}"
            );
        }
        assert!(
            cx.debug_bounds("fold-files-header").is_none(),
            "no files on the rail"
        );
        click(cx, toggle);
        assert_eq!(width(cx), px(300.0), "unfolded to its width");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The platform's next frame; how many asked for it.
    fn next(cx: &mut VisualTestContext) -> usize {
        let n = cx.update(|window, cx| window.simulate_next_frame(cx));
        frames(cx);
        n
    }

    /// Folded and unfolded, the sidebar's drawn width moves between the panel's and the rail's
    /// over EXPAND on the design's curve, lands on the other, and then no frame is asked for.
    #[gpui_kit::test]
    fn the_sidebar_folds_on_the_designs_curve(cx: &mut TestAppContext) {
        let (dir, _, cx) = workspace("sidebar-fold", cx);
        in_motion(cx);
        let width =
            |cx: &mut VisualTestContext| f32::from(cx.debug_bounds("sidebar").unwrap().size.width);
        let toggle = cx.debug_bounds("toggle-sidebar").unwrap().center();
        for (from, to) in [(240., 56.), (56., 240.)] {
            click(cx, toggle);
            assert_eq!(width(cx), from, "nothing moved yet");
            cx.executor().advance_clock(EXPAND / 2);
            frames(cx);
            let mid = from + (to - from) * ease(0.5);
            assert!(
                (width(cx) - mid).abs() < 0.5,
                "{} half-way, not {mid}",
                width(cx)
            );
            assert!(next(cx) > 0, "moving, it asks for frames");
            cx.executor().advance_clock(EXPAND / 2);
            frames(cx);
            assert_eq!(width(cx), to, "landed");
            next(cx);
            assert_eq!(next(cx), 0, "and at rest");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn list_height(cx: &mut VisualTestContext) -> f32 {
        f32::from(cx.debug_bounds("open-files").unwrap().size.height)
    }

    /// Motion on, as on a Mac without Reduce motion: what the clock sets off (a panel shown once
    /// a timer fires) at rest first, and what comes in as motion comes on past its end (GPUI
    /// ends an animation once its time is past, not at it).
    fn in_motion(cx: &mut VisualTestContext) {
        cx.executor().advance_clock(EXPAND * 2);
        frames(cx);
        cx.update(|_, cx| cx.set_reduce_motion(false));
        cx.executor().advance_clock(EXPAND * 2);
        frames(cx);
    }

    /// A closed tab collapses out over TAB and an opened one grows in, the tabs under them
    /// moving with them; once TAB is gone, the closed one is gone and nothing asks for frames.
    #[gpui_kit::test]
    fn tabs_grow_in_and_collapse_out(cx: &mut TestAppContext) {
        let (dir, ws, cx) = workspace("tab-motion", cx);
        in_motion(cx);
        let two = list_height(cx);
        let mut one = None;
        for closing in [true, false, true, false] {
            ws.update_in(cx, |ws, window, cx| match closing {
                true => ws.close(1, window, cx),
                false => ws.open("notes.txt".into(), window, cx),
            });
            frames(cx);
            let from = if closing { two } else { one.unwrap() };
            assert_eq!(list_height(cx), from, "nothing moved yet");
            cx.executor().advance_clock(TAB / 2);
            frames(cx);
            let half = list_height(cx);
            cx.executor().advance_clock(TAB / 2);
            frames(cx);
            let to = list_height(cx);
            one = one.or(Some(to));
            assert_eq!(to, if closing { one.unwrap() } else { two }, "landed");
            assert!(to < two || !closing, "the closed tab gone");
            let mid = from + (to - from) * ease(0.5);
            assert!((half - mid).abs() < 0.5, "{half} half-way, not {mid}");
            // past the inspector's coming and going with the file shown, and a frame on: GPUI
            // ends an animation once its time is past, not at it
            cx.executor().advance_clock(EXPAND);
            next(cx);
            assert_eq!(next(cx), 0, "and at rest");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Under Reduce motion (the tests' own setting) each motion is at its end on the frame it
    /// starts, and none asks for a frame.
    #[gpui_kit::test]
    fn reduce_motion_snaps_to_the_end(cx: &mut TestAppContext) {
        let (dir, ws, cx) = workspace("reduce-motion", cx);
        assert!(cx.update(|_, cx| cx.reduce_motion()));
        let two = list_height(cx);
        ws.update_in(cx, |ws, window, cx| ws.close(1, window, cx));
        frames(cx);
        assert!(list_height(cx) < two, "closed at once");
        let toggle = cx.debug_bounds("toggle-sidebar").unwrap().center();
        click(cx, toggle);
        assert_eq!(
            cx.debug_bounds("sidebar").unwrap().size.width,
            px(56.0),
            "folded at once"
        );
        ws.update_in(cx, |ws, window, cx| ws.open("notes.txt".into(), window, cx));
        click(cx, toggle);
        assert_eq!(list_height(cx), two, "opened at once");
        next(cx);
        assert_eq!(next(cx), 0, "nothing moving");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A tab not shown lights up under the pointer over HOVER on the design's curve, and goes
    /// out as the pointer leaves.
    #[gpui_kit::test]
    fn a_tab_lights_up_under_the_pointer(cx: &mut TestAppContext) {
        use gpui_kit::component::ActiveTheme;
        let (dir, _, cx) = workspace("tab-hover", cx);
        in_motion(cx);
        let tab = cx.debug_bounds("tab-1").unwrap();
        let wash = cx.update(|_, cx| cx.theme().sidebar_accent);
        // how lit the tab's own fill is, 0 to 1
        let lit = |cx: &mut VisualTestContext| {
            let (quads, scale) =
                cx.update(|window, _| (window.painted_quads(), window.scale_factor()));
            (quads.iter().filter(|q| q.bounds == tab.scale(scale)))
                .filter_map(|q| q.background.as_solid())
                .fold(0., |lit: f32, c| lit.max(c.a / wash.a))
        };
        let away = gpui_kit::point(px(1000.0), px(800.0));
        for (at, from, to) in [(tab.center(), 0., 1.), (away, 1., 0.)] {
            cx.update(|window, cx| window.pointer_move(at, None, cx));
            frames(cx);
            assert!(
                (lit(cx) - from).abs() < 1e-3,
                "{} before the clock",
                lit(cx)
            );
            cx.executor().advance_clock(HOVER / 2);
            frames(cx);
            let mid = from + (to - from) * ease(0.5);
            assert!(
                (lit(cx) - mid).abs() < 1e-2,
                "{} half-way, not {mid}",
                lit(cx)
            );
            cx.executor().advance_clock(HOVER / 2);
            frames(cx);
            assert!((lit(cx) - to).abs() < 1e-3, "{} at the end", lit(cx));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
