// Moving a figure by dragging its picture: where the pointer is up and down says between which
// two blocks the figure goes (a line shows the place), and how far it went left or right says which
// way it is aligned (left, centre or right thirds of the line; for a figure the text wraps around,
// the side it is on). Nothing is typeset while dragging; the release writes the new order and
// alignment as one undo step. LaTeX places a float in the flow of the text, so there is no
// free position to drag to: the figure's place is its place among the blocks.
use super::*;
use crate::document::element::{self, Kind};
use image_resize::ImageBox;

/// A drag of a picture under way.
pub(super) struct Moving {
    /// Where the block is now: its page, box (sp), the line it sits in and where it starts in the
    /// source.
    pub(super) page: u32,
    pub(super) rect: [f64; 4],
    pub(super) line: (f64, f64),
    start: usize,
    /// It is a figure, which the thirds of the line align (any other block only changes place).
    figure: bool,
    /// How the figure is aligned now, or the side the text leaves it.
    align: &'static str,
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

/// How far the pointer must go before a press is a drag, in px.
pub(super) const SLACK: f32 = 5.0;

/// Whether the pointer at `pos` is far enough from where the button went down to be dragging.
pub(super) fn far(from: Point<Pixels>, pos: Point<Pixels>) -> bool {
    f32::from((pos.x - from.x).abs().max((pos.y - from.y).abs())) >= SLACK
}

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

/// "left", "center" or "right" for a figure aligned `now` that was dragged `dx` across a line
/// `width` wide (both sp): the third of the line it is moved to. Straight down, it stays as it is.
pub(super) fn align_after(now: &str, width: f64, dx: f64) -> &'static str {
    let middle = match now {
        "left" => 1.0 / 6.0,
        "right" => 5.0 / 6.0,
        _ => 0.5,
    };
    let t = middle + dx / width;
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

impl Moving {
    /// The pointer has gone far enough for this to be a drag.
    pub(super) fn began(&self) -> bool {
        self.began
    }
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

    /// The button went down on the grip of the selected block (any kind): it can be moved among
    /// the others, though not aligned.
    pub(super) fn move_block_start(&mut self, from: Point<Pixels>) {
        let Some((ix, _)) = self.selection().filter(|(lo, hi)| lo == hi) else {
            return;
        };
        let Some(first) = self.blocks.get(ix).and_then(|b| b.rows.first()) else {
            return;
        };
        let page = first.page;
        let rect = self.blocks[ix].rows.iter().filter(|r| r.page == page).fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |a, r| {
                [
                    a[0].min(r.bbox[0]),
                    a[1].min(r.bbox[1]),
                    a[2].max(r.bbox[2]),
                    a[3].max(r.bbox[3]),
                ]
            },
        );
        // the line is as wide as any block on the page
        let (lo, hi) = self
            .blocks
            .iter()
            .flat_map(|b| b.rows.iter().filter(|r| r.page == page))
            .fold((f64::MAX, f64::MIN), |a, r| {
                (a.0.min(r.bbox[0]), a.1.max(r.bbox[2]))
            });
        self.moving = Some(Moving {
            page,
            rect,
            line: (lo, hi - lo),
            start: self.blocks[ix].range.start,
            figure: false,
            align: "center",
            ix,
            from,
            began: false,
            drop: None,
        });
    }

    /// The button went down on the selected figure's picture.
    pub(super) fn move_start(&mut self, img: ImageBox, from: Point<Pixels>) {
        let Some((ix, _)) = self.selection() else {
            return;
        };
        let el = self.element();
        let fields = element::fields(&self.source, &el);
        let get = |k: &str| fields.iter().find(|f| f.key == k).map(|f| f.value.as_str());
        let align = match get("wrap")
            .filter(|w| *w != "none")
            .or_else(|| get("align"))
        {
            Some("left") => "left",
            Some("right") => "right",
            _ => "center",
        };
        self.moving = Some(Moving {
            page: img.page,
            rect: img.rect,
            line: img.line(),
            start: img.start,
            figure: true,
            align,
            ix,
            from,
            began: false,
            drop: None,
        });
    }

    /// The button went down at `pos` on page `page`, and a figure is selected with its picture
    /// there: the press goes on as a drag of it (a first click selects the figure, and moves it if
    /// the pointer then moves).
    pub(super) fn grab_picture_at(&mut self, page: u32, pos: Point<Pixels>) {
        if self.moving.is_some() {
            return;
        }
        let Some(img) = self
            .image_box()
            .filter(|i| i.page == page && i.angle == 0.0)
        else {
            return;
        };
        let Some((x, y, _)) = self.hit(page, pos) else {
            return;
        };
        let [l, t, r, b] = img.rect;
        if (l..=r).contains(&x) && (t..=b).contains(&y) {
            self.dragging = false;
            self.move_start(img, pos);
        }
    }

    /// The pointer is at `pos` on page `page` with the button down: where a drop would go.
    pub(super) fn move_to(&mut self, page: u32, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(m) = self.moving.as_ref() else {
            return;
        };
        if !m.began && !far(m.from, pos) {
            return;
        }
        let (ix, line) = (m.ix, m.line);
        let dx = f32::from(pos.x - m.from.x) as f64 / self.zoom as f64 * SP_PER_BP;
        let align = align_after(m.align, line.1, dx);
        let Some((_, y, _)) = self.hit(page, pos) else {
            return;
        };
        let rows = self.block_rows();
        let slot = drop_slot(&rows, ix, page, y);
        let drop = Drop {
            slot,
            align,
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
        if self.spans_pending > 0 || self.blocks.get(m.ix).map(|b| b.range.start) != Some(m.start) {
            return;
        }
        let range = self.blocks[m.ix].range.clone();
        let mut text = self.source[range.clone()].to_string();
        // the alignment first, on the figure's own text
        let el = element::element_at(&text, Some(0..text.len()), 0);
        if m.figure && el.kind == Kind::Figure && drop.align != m.align {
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
        if let Some((region, new, _)) = &moving
            && !document::caret::same_unpaired(&self.source[region.clone()], new)
        {
            self.status = selection::IN_ONE_GROUP.into();
            return;
        }
        // nothing changes when it is let go where it was: no undo step for that
        if moving.is_none() && text == self.source[range.clone()] {
            return;
        }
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

    /// A grip in the left margin by the selected block's first line: held and dragged, it moves
    /// the block among the others.
    pub(super) fn render_block_grip(&self, n: u32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.active.is_some() || self.moving.is_some() || self.resizing.is_some() {
            return None;
        }
        let (lo, hi) = self.selection()?;
        let row = self
            .blocks
            .get(lo)
            .filter(|_| lo == hi)?
            .rows
            .iter()
            .find(|r| r.page == n)?;
        let accent = palette::marks(self.dark_pages(cx), cx).accent;
        let x = (page_px(row.bbox[0], self.zoom) - 24.0).max(2.0);
        Some(
            div()
                .id("block-grip")
                .role(Role::Button)
                .aria_label("Move the block")
                .absolute()
                .left(px(x))
                .top(px(page_px(row.bbox[1], self.zoom)))
                .w(px(18.0))
                .h(px(24.0))
                .rounded_sm()
                .flex()
                .items_center()
                .justify_center()
                .text_color(accent)
                .text_sm()
                .cursor_grab()
                .hover(|s| s.bg(accent.opacity(0.15)))
                .child("⋮⋮")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.move_block_start(ev.position);
                        cx.notify();
                    }),
                )
                .into_any_element(),
        )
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
        let (line_left, line_w) = m.line;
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
            None => (m.page, m.rect[1]),
        };
        if page == n {
            let [l, t, r, b] = m.rect;
            let (w, h) = (r - l, b - t);
            let left = match d.align {
                _ if !m.figure => l,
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
    use super::super::insert_menu::tests::{HEAD, TAIL, doc};
    use super::super::typing::tests::typeset;
    use super::{Context, Doc, align_after, drop_slot, moved, page_px, slot_line};
    use gpui_kit::{Bounds, TestAppContext, point, px};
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
        // straight down, whatever it is, and about: it stays
        for now in ["left", "center", "right"] {
            for dx in [0.0, 100.0, -100.0] {
                assert_eq!(align_after(now, 900.0, dx), now);
            }
        }
        assert_eq!(align_after("center", 900.0, -200.0), "left");
        assert_eq!(align_after("center", 900.0, 200.0), "right");
        assert_eq!(align_after("left", 900.0, 300.0), "center");
        assert_eq!(align_after("left", 900.0, 600.0), "right");
        assert_eq!(align_after("right", 900.0, -600.0), "left");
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

    /// Every block to every slot, in documents with different gaps between blocks, a trailing
    /// newline or none, and multi-byte text: the blocks come out in the order asked for, whole.
    #[test]
    fn any_block_to_any_slot_keeps_every_block() {
        let words = [
            "alpha",
            "é日 beta",
            "\\begin{figure}\nF\n\\end{figure}",
            "gamma",
        ];
        for gaps in [["\n\n"; 4], ["\n\n\n", "\n \n", "\n\n", "\n\n"]] {
            for tail in ["", "\n"] {
                for n in 1..=4 {
                    let mut src = String::new();
                    let mut blocks = vec![];
                    for (i, w) in words.iter().take(n).enumerate() {
                        let start = src.len();
                        src.push_str(w);
                        blocks.push(start..src.len());
                        if i + 1 < n {
                            src.push_str(gaps[i]);
                        }
                    }
                    src.push_str(tail);
                    for ix in 0..n {
                        for slot in 0..=n {
                            let last = n - 1;
                            let (before, at_end) = match blocks.get(slot) {
                                Some(b) => (b.start, false),
                                None => (blocks[last].end, true),
                            };
                            let text = &src[blocks[ix].clone()];
                            let got =
                                moved(&src, blocks[ix].clone(), ix == last, text, before, at_end);
                            if slot == ix || slot == ix + 1 {
                                assert!(got.is_none(), "{src:?} {ix} {slot}");
                                continue;
                            }
                            let (region, new, start) =
                                got.unwrap_or_else(|| panic!("{src:?} {ix}->{slot}"));
                            let mut out = src.clone();
                            out.replace_range(region, &new);
                            let mut order: Vec<usize> = (0..n).filter(|i| *i != ix).collect();
                            order.insert(if slot > ix { slot - 1 } else { slot }, ix);
                            let want: Vec<&str> =
                                order.iter().map(|i| &src[blocks[*i].clone()]).collect();
                            let found: Vec<&str> = out
                                .split("\n\n")
                                .map(str::trim)
                                .filter(|b| !b.is_empty())
                                .collect();
                            // blocks that held a blank line apart ("\n \n") are still one to a word
                            let found: Vec<String> = found
                                .iter()
                                .flat_map(|b| b.split("\n \n").map(|x| x.trim().to_string()))
                                .collect();
                            assert_eq!(found, want, "{src:?} {ix}->{slot}: {out:?}");
                            assert!(out[start..].starts_with(text), "{src:?} {ix}->{slot}");
                        }
                    }
                }
            }
        }
    }

    /// On a page with `parts`, a line each 20pt apart from 100pt on, the one that is `held` dragged
    /// by its grip to `y` points down.
    fn drag(d: &mut Doc, parts: &[&str], held: &str, y: f64, cx: &mut Context<Doc>) {
        let line = |(i, p)| [(p, 100.0 + 20.0 * f64::from(i))];
        let lines: Vec<_> = (0..).zip(parts.iter().copied()).map(line).collect();
        typeset(
            d,
            &lines.iter().map(|l| (l[0].0, &l[..])).collect::<Vec<_>>(),
        );
        d.page_bounds.set(vec![(1, Bounds::default())]);
        d.select_block(parts.iter().position(|p| *p == held).unwrap(), cx);
        d.move_block_start(point(px(0.0), px(0.0)));
        d.move_to(1, point(px(0.0), px(page_px(y * 65536.0, d.zoom))), cx);
    }

    /// A paragraph dragged to the end stays before `\end{document}`, where LaTeX reads it, in one
    /// undo step; let go where it was, or held while the text changed, it changes nothing.
    #[gpui_kit::test]
    fn a_dragged_block_stays_in_the_document(cx: &mut TestAppContext) {
        let parts = ["One.", "Two.", "Three."];
        let (doc, cx) = doc("drag", &parts.join("\n\n"), cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            for (held, y, want) in [
                ("One.", 300.0, "Two.\n\nThree.\n\nOne."),
                ("Three.", 50.0, "Three.\n\nOne.\n\nTwo."),
                ("One.", 130.0, "Two.\n\nOne.\n\nThree."),
            ] {
                drag(d, &parts, held, y, cx);
                d.move_end(cx);
                assert_eq!(d.source, format!("{HEAD}{want}{TAIL}"));
                let at = d.selected.unwrap().0;
                assert!(d.source[at..].starts_with(held), "{held} selected");
                assert_eq!(d.source.steps().len(), 1, "{want:?}");
                d.undo(window, cx);
                assert_eq!(d.source, base);
            }
            drag(d, &parts, "Two.", 122.0, cx);
            d.move_end(cx);
            assert_eq!(d.source, base, "let go where it was");
            drag(d, &parts, "One.", 300.0, cx);
            d.spans_pending = 1;
            d.move_end(cx);
            assert_eq!(d.source, base, "the blocks are not known yet");
            assert!(d.source.steps().is_empty());
            d.spans_pending = 0;
            drag(d, &parts, "Two.", 300.0, cx);
            d.replace(HEAD.len()..HEAD.len(), "Now: ", cx);
            d.move_end(cx);
            assert_eq!(d.source, base.replace("One.", "Now: One."));
        });
    }

    /// A paragraph that opens or closes a group with another is not dragged out of it, as Move
    /// Down does not take it out: the braces would cross, and LaTeX stops.
    #[gpui_kit::test]
    fn a_drag_keeps_a_group_whole(cx: &mut TestAppContext) {
        let parts = [r"{\large One.", "Two.}", "Three."];
        let (doc, cx) = doc("group", &parts.join("\n\n"), cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            drag(d, &parts, "Three.", 50.0, cx);
            d.move_end(cx);
            let want = "Three.\n\n{\\large One.\n\nTwo.}";
            assert_eq!(d.source, format!("{HEAD}{want}{TAIL}"), "past the group");
            d.undo(window, cx);
            drag(d, &parts, parts[0], 300.0, cx);
            d.move_end(cx);
            assert_eq!(d.source, base, "out of the group");
            assert!(d.source.steps().is_empty());
        });
    }
}
