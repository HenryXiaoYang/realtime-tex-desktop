// Moving a figure by dragging its picture: where the pointer is up and down says between which
// two blocks the figure goes (a line shows the place), and where it is left and right says which
// way it is aligned (left, centre or right thirds of the line; for a figure the text wraps around,
// the side it is on). Nothing is typeset while dragging; the release writes the new order and
// alignment as one undo step. LaTeX places a float in the flow of the text, so there is no
// free position to drag to: the figure's place is its place among the blocks.
use super::*;
use crate::document::element::{self, Kind};
use image_resize::ImageBox;

/// A drag of a picture under way.
pub(super) struct Moving {
    pub(super) img: ImageBox,
    /// The figure's block.
    ix: usize,
    /// Where the button went down (window px): the drag begins once the pointer is a few px away.
    from: Point<Pixels>,
    began: bool,
    /// What the pointer asks for now.
    pub(super) drop: Option<Drop>,
}

/// Where a drop would put the figure.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Drop {
    /// Before the block with this index (the blocks count: after the last one).
    pub(super) slot: usize,
    /// "left", "center" or "right".
    pub(super) align: &'static str,
    /// The page and place (sp) the line showing the slot is drawn at; none when the slot is where
    /// the figure already is.
    pub(super) line: Option<(u32, f64)>,
}

/// How far the pointer must go before a press on a picture is a drag, in px.
const SLACK: f32 = 5.0;

/// The block a figure at `ix` goes before when dropped at `y` (sp) on `page`: the first other
/// block whose middle is below `y`; `blocks.len()` when there is none. `rows` has each block's
/// rows as (page, top, bottom).
pub(super) fn drop_slot(rows: &[Vec<(u32, f64, f64)>], ix: usize, page: u32, y: f64) -> usize {
    for (i, r) in rows.iter().enumerate().filter(|(i, _)| *i != ix) {
        let on: Vec<_> = r.iter().filter(|r| r.0 == page).collect();
        let below = match (on.first(), on.last()) {
            (Some(first), Some(last)) => (first.1 + last.2) / 2.0 > y,
            // a block that is wholly on a page after this one is below it; before, above
            _ => r.first().is_some_and(|r| r.0 > page),
        };
        if below {
            return i;
        }
    }
    rows.len()
}

/// Where the line showing slot `slot` is drawn: the page and the place (sp) between the block
/// before it and the one after, or None when the slot is no move (right where the figure is).
pub(super) fn slot_line(
    rows: &[Vec<(u32, f64, f64)>],
    ix: usize,
    slot: usize,
) -> Option<(u32, f64)> {
    if slot == ix || slot == ix + 1 {
        return None;
    }
    let next = rows.get(slot).and_then(|r| r.first());
    let prev = slot
        .checked_sub(1)
        .and_then(|p| rows.get(p))
        .and_then(|r| r.last());
    match (prev, next) {
        (Some(p), Some(n)) if p.0 == n.0 => Some((n.0, (p.2 + n.1) / 2.0)),
        (_, Some(n)) => Some((n.0, n.1)),
        (Some(p), None) => Some((p.0, p.2)),
        (None, None) => None,
    }
}

/// "left", "center" or "right" for a pointer at `x` on a line from `left` that is `width` wide
/// (all sp): its left third, middle third and right third.
pub(super) fn align_at(left: f64, width: f64, x: f64) -> &'static str {
    let t = (x - left) / width;
    if t < 1.0 / 3.0 {
        "left"
    } else if t > 2.0 / 3.0 {
        "right"
    } else {
        "center"
    }
}

/// `src` with the block `cut` (text and the blank space after it, or before it for the last
/// block) moved to `to`, where `text` is the block as it is to be written: before the block that
/// starts at `before`, or after the last block (`before` is then its end, `last`). The range of
/// `src` that changes, what it becomes, and where the moved block starts afterwards. None when
/// the block would stay where it is.
pub(super) fn moved(
    src: &str,
    cut: Range<usize>,
    cut_is_last: bool,
    text: &str,
    before: usize,
    at_end: bool,
) -> Option<(Range<usize>, String, usize)> {
    let space = |from: usize| {
        src[from..]
            .bytes()
            .take_while(|c| c.is_ascii_whitespace())
            .count()
    };
    let gone = if cut_is_last {
        let back = src[..cut.start]
            .bytes()
            .rev()
            .take_while(|c| c.is_ascii_whitespace())
            .count();
        cut.start - back..cut.end
    } else {
        cut.start..cut.end + space(cut.end)
    };
    if before >= gone.start && before <= gone.end {
        return None;
    }
    const SEP: &str = "\n\n";
    let put = if at_end {
        format!("{SEP}{text}")
    } else {
        format!("{text}{SEP}")
    };
    let (lo, hi) = (gone.start.min(before), gone.end.max(before));
    let mut region = src[lo..hi].to_string();
    // the later edit first, so the earlier offsets stay true
    if before > gone.start {
        region.insert_str(before - lo, &put);
        region.replace_range(gone.start - lo..gone.end - lo, "");
    } else {
        region.replace_range(gone.start - lo..gone.end - lo, "");
        region.insert_str(before - lo, &put);
    }
    let start = if before > gone.start {
        before - (gone.end - gone.start) + if at_end { SEP.len() } else { 0 }
    } else {
        before
    };
    Some((lo..hi, region, start))
}

impl Doc {
    /// The rows of each block as (page, top, bottom), for `drop_slot`.
    fn block_rows(&self) -> Vec<Vec<(u32, f64, f64)>> {
        self.blocks
            .iter()
            .map(|b| {
                b.rows
                    .iter()
                    .map(|r| (r.page, r.bbox[1], r.bbox[3]))
                    .collect()
            })
            .collect()
    }

    /// The button went down on the selected figure's picture.
    pub(super) fn move_start(&mut self, img: ImageBox, from: Point<Pixels>) {
        let Some((ix, _)) = self.selection() else {
            return;
        };
        self.moving = Some(Moving {
            img,
            ix,
            from,
            began: false,
            drop: None,
        });
    }

    /// The pointer is at `pos` on page `page` with the button down: where a drop would go.
    pub(super) fn move_to(&mut self, page: u32, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(m) = self.moving.as_ref() else {
            return;
        };
        let far = (pos.x - m.from.x).abs().max((pos.y - m.from.y).abs());
        if !m.began && f32::from(far) < SLACK {
            return;
        }
        let (ix, line) = (m.ix, m.img.line());
        let Some((x, y, _)) = self.hit(page, pos) else {
            return;
        };
        let rows = self.block_rows();
        let slot = drop_slot(&rows, ix, page, y);
        let drop = Drop {
            slot,
            align: align_at(line.0, line.1, x),
            line: slot_line(&rows, ix, slot),
        };
        if let Some(m) = self.moving.as_mut() {
            m.began = true;
            if m.drop.as_ref() != Some(&drop) {
                m.drop = Some(drop);
                cx.notify();
            }
        }
    }

    /// The button let go: the figure goes where the drop says, as one undo step.
    pub(super) fn move_end(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.moving.take() else {
            return;
        };
        cx.notify();
        let Some(drop) = m.drop.filter(|_| m.began) else {
            return;
        };
        if self.spans_pending > 0
            || self.blocks.get(m.ix).map(|b| b.range.start) != Some(m.img.start)
        {
            return;
        }
        let range = self.blocks[m.ix].range.clone();
        let mut text = self.source[range.clone()].to_string();
        // the alignment first, on the figure's own text
        let el = element::element_at(&text, Some(0..text.len()), 0);
        if el.kind == Kind::Figure {
            let wrapped = element::fields(&text, &el)
                .iter()
                .any(|f| f.key == "wrap" && f.value != "none");
            // a figure the text wraps around goes to a side (the middle leaves it be)
            let change = match (wrapped, drop.align) {
                (true, "center") => None,
                (true, side) => element::set(&text, &el, "wrap", side),
                (false, side) => element::set(&text, &el, "align", side),
            };
            if let Some(c) = change {
                text.replace_range(c.range, &c.text);
            }
        }
        let last = self.blocks.len() - 1;
        let (before, at_end) = match self.blocks.get(drop.slot) {
            Some(b) => (b.range.start, false),
            None => (self.blocks[last].range.end, true),
        };
        let slot_is_here = drop.slot == m.ix || drop.slot == m.ix + 1;
        let moving = if slot_is_here {
            None
        } else {
            moved(
                &self.source,
                range.clone(),
                m.ix == last,
                &text,
                before,
                at_end,
            )
        };
        self.checkpoint();
        match moving {
            Some((region, new, start)) => {
                if self.replace(region, &new, cx) {
                    self.selected = Some((start, start));
                }
            }
            // in the same place: only the alignment may have changed
            None => {
                if text != self.source[range.clone()] {
                    self.replace(range, &text, cx);
                }
            }
        }
    }

    /// The line showing where the figure would go, and the outline of what is dragged, on page `n`.
    pub(super) fn render_image_move(&self, n: u32, cx: &App) -> Vec<AnyElement> {
        let Some(m) = self.moving.as_ref().filter(|m| m.began) else {
            return vec![];
        };
        let Some(d) = m.drop.as_ref() else {
            return vec![];
        };
        let accent = palette::marks(self.dark_pages(cx), cx).accent;
        let mut out = vec![];
        let (line_left, line_w) = m.img.line();
        // the line between two blocks
        if let Some((page, y)) = d.line.filter(|l| l.0 == n) {
            out.push(
                div()
                    .absolute()
                    .left(px(page_px(line_left, self.zoom)))
                    .top(px(page_px(y, self.zoom) - 1.0))
                    .w(px(page_px(line_w, self.zoom)))
                    .h(px(2.0))
                    .bg(accent)
                    .into_any_element(),
            );
            let _ = page;
        }
        // the picture's outline where it would sit
        let (page, top) = match d.line {
            Some((page, y)) => (page, y),
            None => (m.img.page, m.img.rect[1]),
        };
        if page == n {
            let [l, t, r, b] = m.img.rect;
            let (w, h) = (r - l, b - t);
            let left = match d.align {
                "left" => line_left,
                "right" => line_left + line_w - w,
                _ => line_left + (line_w - w) / 2.0,
            };
            out.push(
                div()
                    .absolute()
                    .left(px(page_px(left, self.zoom)))
                    .top(px(page_px(top, self.zoom)))
                    .w(px(page_px(w, self.zoom)))
                    .h(px(page_px(h, self.zoom)))
                    .border_1()
                    .border_dashed()
                    .border_color(accent)
                    .into_any_element(),
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{align_at, drop_slot, moved, slot_line};
    use std::ops::Range;

    // three blocks: a paragraph, a figure and a paragraph, on one page
    fn rows() -> Vec<Vec<(u32, f64, f64)>> {
        vec![
            vec![(1, 100.0, 200.0)],
            vec![(1, 300.0, 600.0)],
            vec![(1, 700.0, 800.0)],
        ]
    }

    #[test]
    fn a_figure_dropped_above_a_blocks_middle_goes_before_it() {
        let r = rows();
        // the figure is block 1: above the first paragraph's middle puts it first
        assert_eq!(drop_slot(&r, 1, 1, 120.0), 0);
        // between the two paragraphs: where it is
        assert_eq!(drop_slot(&r, 1, 1, 400.0), 2);
        // below the last paragraph's middle: the end
        assert_eq!(drop_slot(&r, 1, 1, 790.0), 3);
    }

    #[test]
    fn a_block_wholly_on_a_later_page_is_below() {
        let r = vec![vec![(1, 100.0, 200.0)], vec![(2, 100.0, 200.0)]];
        assert_eq!(drop_slot(&r, 9, 1, 150.0), 1);
        assert_eq!(drop_slot(&r, 9, 2, 50.0), 1);
        assert_eq!(drop_slot(&r, 9, 2, 190.0), 2);
    }

    #[test]
    fn staying_put_draws_no_line() {
        let r = rows();
        assert_eq!(slot_line(&r, 1, 1), None);
        assert_eq!(slot_line(&r, 1, 2), None);
        assert_eq!(slot_line(&r, 1, 0), Some((1, 100.0)));
        assert_eq!(slot_line(&r, 1, 3), Some((1, 800.0)));
        // between two blocks: halfway
        assert_eq!(slot_line(&r, 0, 2), Some((1, 650.0)));
    }

    #[test]
    fn the_thirds_of_the_line_give_the_alignment() {
        assert_eq!(align_at(1000.0, 900.0, 1100.0), "left");
        assert_eq!(align_at(1000.0, 900.0, 1450.0), "center");
        assert_eq!(align_at(1000.0, 900.0, 1800.0), "right");
    }

    const SRC: &str = "A para.\n\n\\begin{figure}\nF\n\\end{figure}\n\nLast para.";

    fn block(s: &str) -> Range<usize> {
        let i = SRC.find(s).unwrap();
        i..i + s.len()
    }

    #[test]
    fn a_block_moves_up_past_another() {
        let fig = "\\begin{figure}\nF\n\\end{figure}";
        let (region, new, start) = moved(SRC, block(fig), false, fig, 0, false).unwrap();
        let mut s = SRC.to_string();
        s.replace_range(region, &new);
        assert_eq!(s, format!("{fig}\n\nA para.\n\nLast para."));
        assert_eq!(&s[start..start + fig.len()], fig);
    }

    #[test]
    fn a_block_moves_down_to_the_end() {
        let fig = "\\begin{figure}\nF\n\\end{figure}";
        let end = SRC.len();
        let (region, new, start) = moved(SRC, block(fig), false, fig, end, true).unwrap();
        let mut s = SRC.to_string();
        s.replace_range(region, &new);
        assert_eq!(s, format!("A para.\n\nLast para.\n\n{fig}"));
        assert_eq!(&s[start..start + fig.len()], fig);
    }

    #[test]
    fn the_last_block_moves_up_and_takes_its_space_with_it() {
        let last = "Last para.";
        let at = SRC.find("\\begin{figure}").unwrap();
        let (region, new, start) = moved(SRC, block(last), true, last, at, false).unwrap();
        let mut s = SRC.to_string();
        s.replace_range(region, &new);
        assert_eq!(
            s,
            "A para.\n\nLast para.\n\n\\begin{figure}\nF\n\\end{figure}"
        );
        assert_eq!(&s[start..start + last.len()], last);
    }

    #[test]
    fn a_block_dropped_where_it_is_stays() {
        let fig = "\\begin{figure}\nF\n\\end{figure}";
        let r = block(fig);
        assert!(moved(SRC, r.clone(), false, fig, r.start, false).is_none());
        let next = SRC.find("Last para.").unwrap();
        assert!(moved(SRC, r, false, fig, next, false).is_none());
    }
}
