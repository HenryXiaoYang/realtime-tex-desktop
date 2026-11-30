// The design's motion: a hover in 200ms, a tab made, closed or swapped in 320ms, a pane opening
// out in 480ms, all on one curve. The kit's own components move on it too (`kit`). Every motion
// here snaps to its end under macOS's Reduce motion, which the kit reads into the app's flag.
use super::space;
use gpui_kit::base::animation::cubic_bezier;
use gpui_kit::base::motion::{Easing, Interpolate, Spring, Transition, TransitionId, transition};
use gpui_kit::component::MotionTokens;
use gpui_kit::{
    Animation, AnimationElement, AnimationExt, AnyElement, App, Bounds, Element, ElementId,
    GlobalElementId, InspectorElementId, InteractiveElement, Interactivity, IntoElement, LayoutId,
    ParentElement, Pixels, StatefulInteractiveElement, StyleRefinement, Styled, Window, px,
};
use std::time::Duration;

pub const HOVER: Duration = Duration::from_millis(200);
/// A tab made, closed or swapped.
pub const TAB: Duration = Duration::from_millis(320);
/// A window or pane opening out.
pub const EXPAND: Duration = Duration::from_millis(480);
/// How far the pages move as a tab swap blends them in: no scale change, a 1px shift.
pub const SHIFT: Pixels = px(1.);
/// How far a card or a pane rises into place as it opens.
pub const RISE: Pixels = space::S8;

/// CSS's cubic-bezier(0.32, 0.72, 0, 1).
const CURVE: [f32; 4] = [0.32, 0.72, 0., 1.];

/// The design's curve: `t`, the time gone, to the progress.
pub fn ease(t: f32) -> f32 {
    let [x1, y1, x2, y2] = CURVE;
    cubic_bezier(x1, y1, x2, y2)(t)
}

/// The kit's motion on the design's timings and curve: its ribbon tab underline, switches,
/// checkboxes, sliders, collapsibles, dialogs, progress bars and inputs' focus.
pub fn kit(m: &mut MotionTokens) {
    let [x1, y1, x2, y2] = CURVE;
    let curve = Easing::cubic_bezier(x1, y1, x2, y2).expect("the design's curve is a cubic-bezier");
    m.duration_fast = HOVER;
    m.duration_normal = TAB;
    m.duration_slow = EXPAND;
    m.easing_enter = curve.clone();
    m.easing_exit = curve.clone();
    m.easing_move = curve;
    // critically damped, as the curve never overshoots; a moving spring rests within the kit's
    // tolerance for one in px
    m.spring_control = Spring::new(HOVER);
    m.spring_move = Spring::new(TAB).with_epsilon(0.1);
}

/// The value to draw now on the way to `target`: from wherever it was when the target changed,
/// over `over` on the design's curve. The first value is taken as it is. Keyed by `id` in the
/// element being drawn.
pub fn tween<T: Interpolate + PartialEq + 'static>(
    id: impl Into<TransitionId>,
    target: T,
    over: Duration,
    window: &mut Window,
    cx: &mut App,
) -> T {
    transition(id, target, Transition::new(over).ease(ease), window, cx)
}

/// Once over `over` on the design's curve, for `with_animation`, which plays it from the frame
/// the element is first drawn in.
pub fn once(over: Duration) -> Animation {
    Animation::new(over).with_easing(ease)
}

pub trait Enter: IntoElement + Styled + 'static {
    /// Fading in over `over` as it is first drawn, risen `rise` into place: a card (TAB) or a
    /// pane (EXPAND) opening, the pages a tab swap shows (TAB, SHIFT).
    fn enter(
        self,
        id: impl Into<ElementId>,
        over: Duration,
        rise: Pixels,
    ) -> AnimationElement<Self> {
        self.with_animation(id, once(over), move |el, t| {
            el.opacity(t).mt(rise * (1. - t))
        })
    }
}

impl<E: IntoElement + Styled + 'static> Enter for E {}

pub trait Hover: StatefulInteractiveElement + IntoElement + Sized + 'static {
    /// Made by `paint` at how lit it is, 0 to 1: lit over HOVER as the pointer comes, unlit as it
    /// goes. For a surface the app paints, in place of `.hover()`, which is at once.
    fn hover_fade<R: IntoElement + 'static>(
        mut self,
        paint: impl FnOnce(Self, f32) -> R + 'static,
    ) -> HoverFade<Self, R> {
        let id = (self.interactivity().element_id.clone()).expect("a stateful element");
        HoverFade {
            id: ElementId::NamedChild(id.into(), "hover-fade".into()),
            element: Some((self, Box::new(paint))),
        }
    }
}

impl<E: StatefulInteractiveElement + IntoElement + 'static> Hover for E {}

type Paint<E, R> = Box<dyn FnOnce(E, f32) -> R>;

impl<E: StatefulInteractiveElement, R> HoverFade<E, R> {
    fn inner(&mut self) -> &mut E {
        &mut (self.element.as_mut().expect("not laid out yet")).0
    }
}

// built on as the element it holds, which `paint` then finishes
impl<E: StatefulInteractiveElement, R> InteractiveElement for HoverFade<E, R> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner().interactivity()
    }
}

impl<E: StatefulInteractiveElement, R> StatefulInteractiveElement for HoverFade<E, R> {}

impl<E: StatefulInteractiveElement + Styled, R> Styled for HoverFade<E, R> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner().style()
    }
}

impl<E: StatefulInteractiveElement + ParentElement, R> ParentElement for HoverFade<E, R> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner().extend(elements)
    }
}

/// An element lit as the pointer comes and goes (`Hover::hover_fade`). Where it is drawn, it
/// keeps whether the pointer is on it and how lit it is.
pub struct HoverFade<E, R> {
    id: ElementId,
    element: Option<(E, Paint<E, R>)>,
}

impl<E, R> IntoElement for HoverFade<E, R>
where
    E: StatefulInteractiveElement + IntoElement + 'static,
    R: IntoElement + 'static,
{
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl<E, R> Element for HoverFade<E, R>
where
    E: StatefulInteractiveElement + IntoElement + 'static,
    R: IntoElement + 'static,
{
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let (element, paint) = self.element.take().expect("laid out once");
        let on = window.use_keyed_state("on", cx, |_, _| false);
        let lit = tween("lit", if *on.read(cx) { 1. } else { 0. }, HOVER, window, cx);
        let element = element.on_hover(move |&hovered, _, cx| {
            on.update(cx, |on, cx| {
                if *on != hovered {
                    *on = hovered;
                    cx.notify();
                }
            })
        });
        let mut element = paint(element, lit).into_any_element();
        (element.request_layout(window, cx), element)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{EXPAND, HOVER, TAB, ease};
    use crate::ui::settings::AppSettings;
    use gpui_kit::TestAppContext;
    use gpui_kit::component::ActiveTheme;

    /// The curve as CSS draws cubic-bezier(0.32, 0.72, 0, 1): from 0 to 1, never back, and its
    /// points where an f64 bisection of the CSS definition puts them.
    #[test]
    fn ease_is_the_designs_curve() {
        assert_eq!(ease(0.), 0.);
        assert_eq!(ease(1.), 1.);
        let mut last = 0.;
        for step in 0..=1000 {
            let y = ease(step as f32 / 1000.);
            assert!(y >= last, "back at {step}: {y} < {last}");
            last = y;
        }
        for (t, y) in [
            (0.1, 0.269821),
            (0.25, 0.779131),
            (0.5, 0.954809),
            (0.75, 0.992349),
        ] {
            assert!((ease(t) - y).abs() < 1e-3, "{t}: {} not {y}", ease(t));
        }
    }

    /// The kit's components move on the design's timings and curve, and still do once the theme
    /// changes.
    #[gpui_kit::test]
    fn the_kit_moves_on_the_designs_motion(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::ui::start_app(AppSettings::default(), cx);
            AppSettings::set(cx, |s| s.theme = "dark".into());
            let m = cx.theme().motion_tokens();
            let timings = (m.duration_fast, m.duration_normal, m.duration_slow);
            assert_eq!(timings, (HOVER, TAB, EXPAND));
            for curve in [&m.easing_enter, &m.easing_exit, &m.easing_move] {
                for t in [0.1, 0.25, 0.5] {
                    assert!((curve.sample(t) - ease(t)).abs() < 1e-3, "{t}");
                }
            }
        });
    }
}
