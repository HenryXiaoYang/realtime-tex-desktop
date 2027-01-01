// Resizing and turning a figure's picture by dragging: eight handles on the selected figure's
// image, and a round one above it. A corner scales the picture, its shape kept; a side stretches
// it, the width alone (left, right) or the height alone (top, bottom); the round handle turns it
// about its middle. The page knows the image's line, not its own box, so the box is worked
// out from the width the source gives it (a percent of the line, centred when the figure is).
// Nothing is typeset while dragging: a ghost shows the new size, and the release writes it as
// the figure's width and, where the shape changed, its height.
use super::*;
use crate::document::element::{self, Kind};

/// The selected figure's picture, where the page has it.
#[derive(Clone)]
pub(super) struct ImageBox {
    pub(super) page: u32,
    /// Where its figure starts in the source: which picture it is.
    pub(super) start: usize,
    /// The picture's box (sp): left, top, right, bottom.
    pub(super) rect: [f64; 4],
    /// The line it sits in: where it starts and how wide it is (sp).
    line: (f64, f64),
    centered: bool,
    /// Its width now, in percent of the line.
    pub(super) percent: f64,
    /// The source gives its height too (a stretched picture).
    pub(super) height_set: bool,
    /// How far it is turned, in degrees counter-clockwise (0: not turned).
    pub(super) angle: f64,
}

impl ImageBox {
    /// The line the picture sits in: where it starts and how wide it is (sp).
    pub(super) fn line(&self) -> (f64, f64) {
        self.line
    }

    /// The box at `percent` of the line wide, its top where it is and its shape kept.
    #[cfg(test)]
    pub(super) fn at(&self, percent: f64) -> [f64; 4] {
        self.sized(percent, self.height() * percent / self.percent)
    }

    /// The box at `percent` of the line wide and `height` (sp) tall, its top where it is.
    pub(super) fn sized(&self, percent: f64, height: f64) -> [f64; 4] {
        let (x, line) = self.line;
        let w = line * percent / 100.0;
        let left = if self.centered {
            x + (line - w) / 2.0
        } else {
            x
        };
        [left, self.rect[1], left + w, self.rect[1] + height]
    }

    /// Its height now (sp).
    pub(super) fn height(&self) -> f64 {
        self.rect[3] - self.rect[1]
    }
}

/// A centimetre, in sp (65536 sp to the TeX point, 72.27 points to the inch).
const CM: f64 = 65536.0 * 72.27 / 2.54;
/// The least and the most a picture is stretched to in height.
const LEAST_HEIGHT: f64 = 0.2 * CM;
const MOST_HEIGHT: f64 = 40.0 * CM;

/// `height` (sp) as a length for the source: `3.2cm`.
fn centimetres(height: f64) -> String {
    let v = format!("{:.2}", height / CM);
    format!("{}cm", v.trim_end_matches('0').trim_end_matches('.'))
}

/// Which of the eight handles is held: the side of the picture it is on, -1 left or top, 1 right
/// or bottom, 0 in the middle of an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Grip {
    dx: i8,
    dy: i8,
}

impl Grip {
    /// The corner at the bottom right: what the picture had alone before the other seven.
    pub(super) const SE: Grip = Grip { dx: 1, dy: 1 };
    #[cfg(test)]
    pub(super) fn new(dx: i8, dy: i8) -> Grip {
        Grip { dx, dy }
    }
    const ALL: [Grip; 8] = [
        Grip { dx: -1, dy: -1 },
        Grip { dx: 0, dy: -1 },
        Grip { dx: 1, dy: -1 },
        Grip { dx: 1, dy: 0 },
        Self::SE,
        Grip { dx: 0, dy: 1 },
        Grip { dx: -1, dy: 1 },
        Grip { dx: -1, dy: 0 },
    ];

    /// Where on `rect` (left, top, right, bottom) the handle sits.
    fn at(self, rect: [f32; 4]) -> (f32, f32) {
        let [l, t, r, b] = rect;
        let at = |d: i8, lo: f32, hi: f32| match d {
            -1 => lo,
            1 => hi,
            _ => (lo + hi) / 2.0,
        };
        (at(self.dx, l, r), at(self.dy, t, b))
    }
}

/// A drag of a handle under way.
pub(super) struct Resizing {
    img: ImageBox,
    percent: f64,
    /// The height it asks for (sp).
    height: f64,
    grip: Grip,
}

/// The round handle held, turning the picture: the angle it asks for.
pub(super) struct Turning {
    img: ImageBox,
    angle: f64,
}

impl Turning {
    #[cfg(test)]
    pub(super) fn new(img: ImageBox) -> Self {
        Self {
            angle: img.angle,
            img,
        }
    }
}

/// A size just written, while the page has not been typeset with it yet: where the picture will
/// be, shown until the pages come back typeset from that source.
pub(super) struct Pending {
    /// The picture's figure, by where it starts in the source (another on the page has none).
    start: usize,
    rect: [f64; 4],
    /// The source revision the size is in.
    need: u64,
}

/// How far the round handle stands from the picture's edge, in px.
const TURN_REACH: f32 = 28.0;

/// The angle, in degrees counter-clockwise as `angle=` takes it, that a picture centred on `c`
/// is turned to when the pointer is at `p` (both in sp): straight above is 0, to the right -90.
/// Whole degrees, and the straight positions (0, 90, 180) catch within 3 degrees.
pub(super) fn turn_angle(c: (f64, f64), p: (f64, f64)) -> f64 {
    let (dx, dy) = (p.0 - c.0, p.1 - c.1);
    if dx.hypot(dy) < 1.0 {
        return 0.0;
    }
    let mut a = -dx.atan2(-dy).to_degrees();
    a = a.round();
    for straight in [0.0, 90.0, -90.0, 180.0, -180.0] {
        if (a - straight).abs() <= 3.0 {
            a = straight;
        }
    }
    if a <= -180.0 { 180.0 } else { a }
}

/// The smallest a picture is dragged to, in percent of the line.
const LEAST: f64 = 5.0;

impl Resizing {
    #[cfg(test)]
    pub(super) fn new(img: ImageBox) -> Self {
        Self::held(img, Grip::SE)
    }

    #[cfg(test)]
    pub(super) fn held(img: ImageBox, grip: Grip) -> Self {
        Self {
            percent: img.percent,
            height: img.height(),
            img,
            grip,
        }
    }
}

fn grip_id(g: Grip) -> usize {
    ((g.dx + 1) * 3 + g.dy + 1) as usize
}

impl Doc {
    /// The picture of the one figure selected, when its width is all that sizes it.
    pub(super) fn image_box(&self) -> Option<ImageBox> {
        if self.active.is_some() {
            return None;
        }
        let (lo, hi) = self.selection()?;
        let b = self.blocks.get(lo).filter(|_| lo == hi)?;
        let el = self.element();
        if el.kind != Kind::Figure {
            return None;
        }
        let percent = element::image_width_percent(&self.source, &el)?;
        let angle = element::image_angle(&self.source, &el);
        let height_set = element::fields(&self.source, &el)
            .iter()
            .any(|f| f.key == "height" && !f.value.trim().is_empty());
        // its line is the tallest (a caption is one text line)
        let height = |r: &document::PlacedRow| r.bbox[3] - r.bbox[1];
        let row = b
            .rows
            .iter()
            .max_by(|a, b| height(a).total_cmp(&height(b)))?;
        let [x, top, right, bottom] = row.bbox;
        let line = right - x;
        let text = &self.source[b.range.clone()];
        let centered = text.contains("\\centering") || text.contains("\\begin{center}");
        let w = line * percent / 100.0;
        let left = if centered { x + (line - w) / 2.0 } else { x };
        Some(ImageBox {
            page: row.page,
            start: b.range.start,
            rect: [left, top, left + w, bottom],
            line: (x, line),
            centered,
            percent,
            height_set,
            angle,
        })
    }

    /// Whether a size was written and the page has not come back typeset with it.
    #[cfg(test)]
    pub(super) fn size_pending(&self) -> bool {
        self.image_pending.is_some()
    }

    /// The pages came back typeset from source revision `rev`: a size it has is on them.
    pub(super) fn image_typeset(&mut self, rev: u64) {
        if self.image_pending.as_ref().is_some_and(|p| rev >= p.need) {
            self.image_pending = None;
        }
    }

    /// Where the size written for `img` puts it, while the page has not come back typeset with it.
    pub(super) fn pending_rect(&self, img: &ImageBox) -> Option<[f64; 4]> {
        self.image_pending
            .as_ref()
            .filter(|p| p.start == img.start)
            .map(|p| p.rect)
    }

    /// The handle on page `n` (and, while dragging, the new size outlined).
    pub(super) fn render_image_handle(&self, n: u32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (img, percent, height) = match (&self.resizing, &self.turning) {
            (Some(r), _) => (r.img.clone(), r.percent, r.height),
            (None, Some(t)) => (t.img.clone(), t.img.percent, t.img.height()),
            (None, None) => {
                let img = self.image_box()?;
                let (p, h) = (img.percent, img.height());
                (img, p, h)
            }
        };
        if img.page != n {
            return None;
        }
        // a size written and not typeset yet: its outline, and the handles wait for the page
        let waiting = self.pending_rect(&img);
        let [l, t, r, b] = match waiting {
            Some(rect) => rect,
            None => img.sized(percent, height),
        }
        .map(|v| page_px(v, self.zoom));
        let accent = palette::marks(self.dark_pages(cx), cx).accent;
        let size = 10.0;
        let dragging = self.resizing.is_some() || waiting.is_some();
        let turning = self.turning.as_ref().map(|t| t.angle);
        // a turned picture has its round handle only: its box is no longer the one the source sizes
        let grips = img.angle == 0.0 && turning.is_none() && waiting.is_none();
        let start = img.clone();
        let angle = turning.unwrap_or(img.angle);
        // the round handle, on the line from the middle through the picture's top, turned
        let (mx, my) = ((l + r) / 2.0, (t + b) / 2.0);
        let reach = (b - t) / 2.0 + TURN_REACH;
        let cw = (-angle).to_radians() as f32;
        let (hx, hy) = (mx + reach * cw.sin(), my - reach * cw.cos());
        let turn_start = img.clone();
        let wait = waiting.is_some();
        Some(
            div()
                .absolute()
                .inset_0()
                // the picture itself: held to move the figure among the blocks
                .when(grips && self.moving.is_none(), |d| {
                    let moved = img.clone();
                    d.child(
                        div()
                            .id("image-move")
                            .role(Role::Button)
                            .aria_label("Move the picture")
                            .absolute()
                            .left(px(l))
                            .top(px(t))
                            .w(px(r - l))
                            .h(px(b - t))
                            .cursor_grab()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.move_start(moved.clone(), ev.position);
                                    cx.notify();
                                }),
                            ),
                    )
                })
                .when(dragging, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(l))
                            .top(px(t))
                            .w(px(r - l))
                            .h(px(b - t))
                            .border_1()
                            .border_dashed()
                            .border_color(accent),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(l))
                            .top(px(b + 4.0))
                            .text_xs()
                            .text_color(accent)
                            .child(match waiting {
                                Some(_) => "Typesetting the new size…".to_string(),
                                None => format!("{percent:.0}% × {:.1} cm", height / CM),
                            }),
                    )
                })
                .when(grips, |d| {
                    d.children(Grip::ALL.into_iter().map(|grip| {
                        let (x, y) = grip.at([l, t, r, b]);
                        let start = start.clone();
                        let d = div()
                            .id(("image-handle", grip_id(grip)))
                            .role(Role::Button)
                            .aria_label("Resize the picture")
                            .absolute()
                            .left(px(x - size / 2.0))
                            .top(px(y - size / 2.0))
                            .size(px(size))
                            .bg(accent)
                            .border_1()
                            .border_color(gpui::white());
                        let d = match (grip.dx, grip.dy) {
                            (0, _) => d.cursor_ns_resize(),
                            (_, 0) => d.cursor_ew_resize(),
                            (a, b) if a == b => d.cursor_nwse_resize(),
                            _ => d.cursor_nesw_resize(),
                        };
                        d.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.resizing = Some(Resizing {
                                    percent: start.percent,
                                    height: start.height(),
                                    img: start.clone(),
                                    grip,
                                });
                                cx.notify();
                            }),
                        )
                    }))
                })
                .child(
                    div()
                        .id("image-turn")
                        .role(Role::Button)
                        .aria_label("Turn the picture")
                        .absolute()
                        .left(px(hx - 9.0))
                        .top(px(hy - 9.0))
                        .size(px(18.0))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(gpui::white())
                        .border_1()
                        .border_color(accent)
                        .text_color(accent)
                        .text_xs()
                        .cursor_pointer()
                        .child("↻")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if wait {
                                    return;
                                }
                                this.turning = Some(Turning {
                                    angle: turn_start.angle,
                                    img: turn_start.clone(),
                                });
                                cx.notify();
                            }),
                        ),
                )
                .when_some(turning, |d, a| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(hx + 14.0))
                            .top(px(hy - 8.0))
                            .text_xs()
                            .text_color(accent)
                            .child(format!("{a:.0}°")),
                    )
                })
                .into_any_element(),
        )
    }

    /// The pointer is at `pos` on page `page` while the round handle is held: the picture's angle
    /// follows it.
    pub(super) fn turn_to(&mut self, page: u32, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(img) = self.turning.as_ref().map(|t| t.img.clone()) else {
            return;
        };
        let Some((x, y, _)) = self.hit(page, pos).filter(|_| page == img.page) else {
            return;
        };
        let [l, t, r, b] = img.rect;
        let angle = turn_angle(((l + r) / 2.0, (t + b) / 2.0), (x, y));
        if let Some(t) = self.turning.as_mut()
            && t.angle != angle
        {
            t.angle = angle;
            cx.notify();
        }
    }

    /// The round handle let go: the figure gets the angle, as one undo step (none for a picture
    /// turned back to nothing: its `angle` is taken out).
    pub(super) fn turn_end(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.turning.take() else {
            return;
        };
        if t.angle != t.img.angle {
            let value = if t.angle == 0.0 {
                String::new()
            } else {
                format!("{}", t.angle)
            };
            self.set_element_fields(&[("angle", value)], cx);
        }
        cx.notify();
    }

    /// The pointer is at `pos` on page `page` during a drag: the size it asks for. A corner asks
    /// for a width (the shape kept), a side for a width or a height alone.
    pub(super) fn resize_to(&mut self, page: u32, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(img) = self.resizing.as_ref().map(|r| r.img.clone()) else {
            return;
        };
        let Some((x, y, _)) = self.hit(page, pos).filter(|_| page == img.page) else {
            return;
        };
        let grip = self.resizing.as_ref().map_or(Grip::SE, |r| r.grip);
        let (left, line) = img.line;
        let [_, top, right, bottom] = img.rect;
        // the width the pointer asks for, in percent of the line
        let wide = |x: f64| {
            let w = match (grip.dx, img.centered) {
                (1, true) => 2.0 * (x - (left + line / 2.0)),
                (1, false) => x - left,
                (_, true) => 2.0 * ((left + line / 2.0) - x),
                (_, false) => right - x,
            };
            w / line * 100.0
        };
        let tall = |y: f64| if grip.dy == 1 { y - top } else { bottom - y };
        let h0 = img.height();
        let (percent, height) = match (grip.dx, grip.dy) {
            // the top or bottom side: the height alone
            (0, _) => (img.percent, tall(y).clamp(LEAST_HEIGHT, MOST_HEIGHT)),
            // the left or right side: the width alone
            (_, 0) => (wide(x).round().clamp(LEAST, 100.0), h0),
            // a corner follows whichever of the two the pointer has moved further, the shape kept
            _ => {
                let (a, b) = (wide(x), img.percent * tall(y) / h0);
                let far = |p: f64| (p - img.percent).abs();
                let want = if far(a) >= far(b) { a } else { b };
                let p = want.round().clamp(LEAST, 100.0);
                (p, h0 * p / img.percent)
            }
        };
        if let Some(r) = self.resizing.as_mut()
            && (r.percent != percent || r.height != height)
        {
            r.percent = percent;
            r.height = height;
            cx.notify();
        }
    }

    /// The drag ended: the figure gets the size, as one undo step. A corner writes the width (and
    /// the height where the source already gave one); a side that changes the shape writes what
    /// it changed, the width with the height held where it was.
    pub(super) fn resize_end(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.resizing.take() else {
            return;
        };
        let (wider, taller) = (
            r.percent != r.img.percent,
            (r.height - r.img.height()).abs() > CM / 100.0,
        );
        let corner = r.grip.dx != 0 && r.grip.dy != 0;
        let mut fields: Vec<(&str, String)> = vec![];
        if wider {
            fields.push(("width", format!("{}%", r.percent)));
        }
        let height = if corner {
            r.img.height_set && (wider || taller)
        } else if r.grip.dy == 0 {
            // the width alone: the height is held where it is, written unless it already is
            wider && !r.img.height_set
        } else {
            taller
        };
        if height {
            fields.push(("height", centimetres(r.height)));
        }
        if !fields.is_empty() {
            self.set_element_fields(&fields, cx);
            self.image_pending = Some(Pending {
                start: r.img.start,
                rect: r.img.sized(r.percent, r.height),
                need: self.expected_revision(),
            });
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::super::insert_menu::tests::{TAIL, doc};
    use super::{Doc, Grip, ImageBox, Resizing, SP_PER_BP, Turning, page_px, turn_angle};
    use gpui_kit::{Bounds, TestAppContext, point, px};

    const C: (f64, f64) = (1000.0, 1000.0);

    #[test]
    fn the_pointer_above_the_middle_is_no_turn() {
        assert_eq!(turn_angle(C, (1000.0, 200.0)), 0.0);
        // a little off the vertical still catches
        assert_eq!(turn_angle(C, (1020.0, 200.0)), 0.0);
    }

    #[test]
    fn a_pointer_to_the_right_turns_clockwise_which_is_a_negative_angle() {
        assert_eq!(turn_angle(C, (1800.0, 1000.0)), -90.0);
        // 45 degrees to the upper right
        assert_eq!(turn_angle(C, (1500.0, 500.0)), -45.0);
    }

    #[test]
    fn a_pointer_to_the_left_turns_counter_clockwise() {
        assert_eq!(turn_angle(C, (200.0, 1000.0)), 90.0);
        assert_eq!(turn_angle(C, (500.0, 500.0)), 45.0);
    }

    #[test]
    fn straight_down_is_a_half_turn_either_way() {
        assert_eq!(turn_angle(C, (1000.0, 1800.0)), 180.0);
        assert_eq!(turn_angle(C, (1001.0, 1800.0)), 180.0);
        assert_eq!(turn_angle(C, (999.0, 1800.0)), 180.0);
    }

    #[test]
    fn at_the_middle_itself_there_is_no_turn() {
        assert_eq!(turn_angle(C, C), 0.0);
    }

    #[test]
    fn other_angles_come_in_whole_degrees() {
        let a = turn_angle(C, (1000.0 + 800.0 * 0.2588, 1000.0 - 800.0 * 0.9659));
        assert_eq!(a, -15.0);
    }

    /// A picture's handle dragged writes what it changed, as one undo step; a click on it writes
    /// nothing. Turned back to straight, the angle goes.
    #[gpui_kit::test]
    fn a_resize_is_written_once(cx: &mut TestAppContext) {
        let figure = |opts: &str| {
            format!("\\begin{{figure}}\n  \\includegraphics[{opts}]{{my pic.png}}\n\\end{{figure}}")
        };
        let bp = |v: f64| v * SP_PER_BP;
        let (doc, cx) = doc("resize", &figure(r"width=0.5\linewidth, angle=30"), cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            d.page_bounds.set(vec![(1, Bounds::default())]);
            let pos = |d: &Doc, x: f64, y: f64| {
                let at = |v| px(page_px(bp(v), d.zoom));
                point(at(x), at(y))
            };
            // (a size loads graphicx, if need be)
            let body = |d: &Doc| {
                let (_, body) = d.source.split_once("\\begin{document}\n").unwrap();
                body.strip_suffix(TAIL).unwrap().to_string()
            };
            // 50 by 40 on a line 100 wide (bp)
            let img = ImageBox {
                page: 1,
                start: d.blocks[0].range.start,
                rect: [0.0, 0.0, bp(50.0), bp(40.0)],
                line: (0.0, bp(100.0)),
                centered: false,
                percent: 50.0,
                height_set: false,
                angle: 30.0,
            };
            for (grip, to, want) in [
                (Grip::SE, (50.0, 40.0), r"width=0.5\linewidth, angle=30"),
                (Grip::SE, (60.0, 48.0), r"width=0.6\linewidth, angle=30"),
                // (40 bp are 1.41 cm)
                (
                    Grip::new(1, 0),
                    (60.0, 20.0),
                    r"width=0.6\linewidth, angle=30, height=1.41cm",
                ),
            ] {
                d.select_block(0, cx);
                d.resizing = Some(Resizing::held(img.clone(), grip));
                // (on the way it goes further)
                d.resize_to(1, pos(d, 80.0, 64.0), cx);
                d.resize_to(1, pos(d, to.0, to.1), cx);
                d.resize_end(cx);
                assert_eq!(body(d), figure(want), "{grip:?} {to:?}");
                let steps = usize::from(d.source != base);
                assert_eq!(d.source.steps().len(), steps, "{grip:?} {to:?}");
                d.undo(window, cx);
                assert_eq!(d.source, base);
            }
            d.select_block(0, cx);
            d.turning = Some(Turning::new(img.clone()));
            d.turn_end(cx);
            assert_eq!(d.source, base, "a click on the round handle");
            assert!(d.source.steps().is_empty());
            d.turning = Some(Turning::new(img));
            d.turn_to(1, pos(d, 25.0, -60.0), cx);
            d.turn_end(cx);
            assert_eq!(body(d), figure(r"width=0.5\linewidth"));
            d.undo(window, cx);
            assert_eq!(d.source, base);
        });
    }
}
