// The pages scroll by themselves while something is dragged (a figure, a text selection) with the
// pointer near the top or bottom edge of the view, faster the nearer the edge, and the drag keeps
// following the pointer as the pages move under it.
use super::*;
use std::time::Duration;

/// How far from an edge of the view the pointer starts to scroll it, in px.
const ZONE: f32 = 48.0;
/// The most it scrolls in one step, in px.
const FASTEST: f32 = 24.0;
const STEP: Duration = Duration::from_millis(16);

/// How far to move the pages' offset for a pointer `y` px down a view `height` px tall: positive
/// (the pages come down, scrolling up) near the top, negative near the bottom, 0 elsewhere.
pub(super) fn edge_speed(y: f32, height: f32) -> f32 {
    if height < 2.0 * ZONE {
        return 0.0;
    }
    if y < ZONE {
        (ZONE - y.max(-ZONE)) / ZONE * FASTEST
    } else if y > height - ZONE {
        -((y.min(height + ZONE) - (height - ZONE)) / ZONE * FASTEST)
    } else {
        0.0
    }
}

impl Doc {
    /// Something is being dragged on the pages.
    fn drag_goes_on(&self) -> bool {
        self.dragging_object() || self.dragging || self.moving.as_ref().is_some_and(|m| m.began())
    }

    /// The page the pointer at `pos` is over (or the nearest above it).
    fn page_under(&self, pos: Point<Pixels>) -> Option<u32> {
        let bounds = self.page_bounds.take();
        let found = bounds
            .iter()
            .find(|(_, b)| b.contains(&pos))
            .or_else(|| bounds.iter().rev().find(|(_, b)| b.origin.y <= pos.y))
            .or_else(|| bounds.first())
            .map(|(n, _)| *n);
        self.page_bounds.set(bounds);
        found
    }

    /// The button was let go off the pages (or where it was not seen): whatever is dragged is
    /// over. A figure or block goes back where it was; a size shown is taken.
    pub(super) fn drag_over(&mut self, cx: &mut Context<Self>) {
        self.hold = None;
        self.object_end(false, cx);
        self.dragging = false;
        self.drag_pos = None;
        self.scroll_task = None;
        if self.moving.take().is_some() {
            cx.notify();
        }
        self.resize_end(cx);
        self.turn_end(cx);
        self.line_drag_end(cx);
    }

    /// The pointer moved with the button down: remember where, and scroll if it is at an edge
    /// (once it has gone far enough to be a drag and no click).
    pub(super) fn drag_pointer(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag_pos = Some(pos);
        let click = self
            .drag_from
            .is_some_and(|from| !image_move::far(from, pos));
        if click || self.scroll_task.is_some() || !self.drag_goes_on() {
            return;
        }
        let view = self.scroll.bounds();
        if edge_speed(
            f32::from(pos.y - view.origin.y),
            f32::from(view.size.height),
        ) == 0.0
        {
            return;
        }
        self.scroll_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STEP).await;
                let go = this.update(cx, |d, cx| d.scroll_step(cx)).unwrap_or(false);
                if !go {
                    let _ = this.update(cx, |d, _| d.scroll_task = None);
                    return;
                }
            }
        }));
    }

    /// One step of the scrolling: the pages move, and the drag is told the pointer is over
    /// something new. False when it is time to stop.
    fn scroll_step(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pos) = self.drag_pos.filter(|_| self.drag_goes_on()) else {
            return false;
        };
        let view = self.scroll.bounds();
        let speed = edge_speed(
            f32::from(pos.y - view.origin.y),
            f32::from(view.size.height),
        );
        if speed == 0.0 {
            return false;
        }
        let off = self.scroll.offset();
        let most = self.scroll.max_offset().y;
        let y = (f32::from(off.y) + speed).clamp(-f32::from(most), 0.0);
        if y == f32::from(off.y) {
            return false;
        }
        self.scroll.set_offset(point(off.x, px(y)));
        if let Some(page) = self.page_under(pos) {
            if self.dragging_object() {
                self.object_scrolled(page, pos, cx);
            } else if self.moving.is_some() {
                self.move_to(page, pos, cx);
            } else {
                self.drag_to(page, pos, cx);
            }
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::edge_speed;

    #[test]
    fn the_middle_of_the_view_does_not_scroll() {
        assert_eq!(edge_speed(400.0, 800.0), 0.0);
        assert_eq!(edge_speed(48.0, 800.0), 0.0);
    }

    #[test]
    fn near_the_top_scrolls_up_faster_the_nearer_the_edge() {
        let near = edge_speed(10.0, 800.0);
        let at = edge_speed(0.0, 800.0);
        assert!(near > 0.0 && at > near, "{near} {at}");
        assert_eq!(edge_speed(-500.0, 800.0), edge_speed(-48.0, 800.0));
    }

    #[test]
    fn near_the_bottom_scrolls_down() {
        assert!(edge_speed(790.0, 800.0) < 0.0);
        assert!(edge_speed(2000.0, 800.0) <= edge_speed(800.0, 800.0));
    }

    #[test]
    fn a_tiny_view_never_scrolls() {
        assert_eq!(edge_speed(10.0, 60.0), 0.0);
    }
}
