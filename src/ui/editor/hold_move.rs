//! Selected objects and long-pressed headings share the block grip's drop indicator, autoscroll and undo path.
use super::*;

pub(super) struct Pending {
    pub(super) from: Point<Pixels>,
    offset: usize,
    _timer: Task<()>,
}

pub(super) enum Held {
    Block(&'static str),
    Section(Section),
}
struct Peer {
    offset: usize,
    number: Option<String>,
    page: u32,
    top: f64,
    bottom: f64,
}
pub(super) struct Section {
    peers: Vec<Peer>,
    index: usize,
    title: String,
    end: (u32, f64),
}
impl Section {
    // Inserting below a later heading means after its entire subtree.
    fn target(&self, slot: usize) -> usize {
        if slot > self.index { slot - 1 } else { slot }
    }
    pub(super) fn destination(&self, page: u32, y: f64) -> image_move::Drop {
        let slot = self.peers.partition_point(|p| {
            // Landing anywhere on a neighbour means crossing that heading.
            let edge = if p.offset < self.peers[self.index].offset {
                p.bottom
            } else {
                p.top
            };
            (p.page, edge) <= (page, y)
        });
        let line = (self.target(slot) != self.index).then(|| {
            self.peers
                .get(slot)
                .map_or(self.end, |p| (p.page, p.top - 3. * SP_PER_BP))
        });
        image_move::Drop {
            slot,
            align: "center",
            line,
        }
    }
}
impl Held {
    pub(super) fn label(&self, slot: Option<usize>) -> String {
        match self {
            Self::Block(name) => format!("Move {name}"),
            Self::Section(s) => {
                let target = slot.map_or(s.index, |i| s.target(i));
                let number = if s.peers[s.index].number.is_some() {
                    s.peers[target].number.as_deref()
                } else {
                    None
                };
                match number {
                    Some(n) => format!("{n}  {}", s.title),
                    None => s.title.clone(),
                }
            }
        }
    }
}

/// rtex can end the span at the end of the TikZ environment. Its following
/// comment belongs to the drawing, not the next paragraph.
pub(super) fn with_drawing_record(src: &str, end: usize) -> usize {
    if src[..end].trim_end().ends_with(r"\end{tikzpicture}")
        && src[end..].starts_with("\n% RTD drawing ")
    {
        let tail = &src[end + 1..];
        end + 1 + tail.find('\n').unwrap_or(tail.len())
    } else {
        end
    }
}

impl Doc {
    fn held_section(&self, index: usize) -> Option<Section> {
        let h = &self.outline[index];
        let begin = self.outline[..index]
            .iter()
            .rposition(|p| p.kind < h.kind)
            .map_or(0, |i| i + 1);
        let stop = self.outline[index + 1..]
            .iter()
            .find(|p| p.kind < h.kind)
            .map_or(self.source.len(), |p| p.offset);
        let mut peers = Vec::new();
        for peer in self.outline[begin..]
            .iter()
            .take_while(|p| p.offset < stop)
            .filter(|p| p.kind == h.kind)
        {
            let i = self.blocks.partition_point(|b| b.range.end <= peer.offset);
            let Some(row) = self
                .blocks
                .get(i)
                .filter(|b| b.range.contains(&peer.offset))
                .and_then(|b| b.rows.first())
            else {
                continue;
            };
            peers.push(Peer {
                offset: peer.offset,
                number: peer.number.clone(),
                page: row.page,
                top: row.bbox[1],
                bottom: row.bbox[3],
            });
        }
        if peers.len() < 2 {
            return None;
        }
        let index = peers.iter().position(|p| p.offset == h.offset)?;
        let last = self
            .blocks
            .iter()
            .rev()
            .filter(|b| b.range.start < stop)
            .find_map(|b| b.rows.last())?;
        Some(Section {
            peers,
            index,
            title: h.title.chars().take(45).collect(),
            end: (last.page, last.bbox[3] + 3. * SP_PER_BP),
        })
    }

    pub(super) fn movable_kind(&self, i: usize) -> Option<&'static str> {
        let text = self
            .source
            .get(self.blocks.get(i)?.range.clone())?
            .trim_start();
        if text.starts_with(r"\begin{tikzpicture}")
            || (text.starts_with(r"\begin{figure") && text.contains(r"\begin{tikzpicture}"))
        {
            Some(if text.contains(r"\begin{axis}") {
                "graph"
            } else {
                "diagram"
            })
        } else if text.starts_with(r"\begin{table")
            || text.starts_with(r"\begin{tabular")
            || text.starts_with(r"\begin{longtable}")
        {
            Some("table")
        } else {
            None
        }
    }

    pub(super) fn picked(&self) -> Option<usize> {
        let start = self.picked_block?;
        let (lo, hi) = self.selection()?;
        (lo == hi && self.blocks[lo].range.start == start && self.active.is_none()).then_some(lo)
    }

    /// A drawing's empty interior and the spaces between table rows are part of the object.
    pub(super) fn block_bounds(&self, i: usize, page: u32) -> Option<[f64; 4]> {
        let b = self.blocks.get(i)?;
        let mut bounds = union(b.rows.iter().filter(|r| r.page == page).map(|r| r.bbox))?;
        if self.movable_kind(i).is_some()
            && let Some(im) = self.images.get(&page)
        {
            im.wrap.trim(&mut bounds);
        }
        if self.movable_kind(i) == Some("table")
            && let Some(lines) = self.lines_of(i, page)
        {
            bounds = union([bounds, lines.bbox].into_iter())?;
        }
        Some(bounds)
    }
    fn block_under(&self, page: u32, x: f64, y: f64, hit: Option<usize>) -> Option<usize> {
        let contains = |i: usize| {
            // Keep the generous hit area (including the column's blank part)
            // even though the outline and drag texture now fit just the ink.
            let original = self.blocks[i]
                .rows
                .iter()
                .filter(|r| r.page == page)
                .map(|r| r.bbox);
            let [l, t, r, b] = union(original.chain(self.block_bounds(i, page)))?;
            let margin = 4. * SP_PER_BP;
            (x >= l - margin && x <= r + margin && y >= t - margin && y <= b + margin).then_some(i)
        };
        if let Some(i) = hit
            && self.movable_kind(i).is_some()
        {
            return contains(i);
        }
        let rows = self.blocks.rows_on(page);
        let mut previous = None;
        for &(i, _) in rows.iter() {
            if previous == Some(i) {
                continue;
            }
            previous = Some(i);
            if self.movable_kind(i).is_some() && contains(i).is_some() {
                return Some(i);
            }
        }
        None
    }
    pub(super) fn pick_block(
        &mut self,
        page: u32,
        x: f64,
        y: f64,
        hit: Option<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(i) = self.block_under(page, x, y, hit) else {
            return false;
        };
        let start = self.blocks[i].range.start;
        self.take_blank();
        self.select_blocks(start, start);
        self.picked_block = Some(start);
        self.dragging = false;
        self.hover = None;
        self.table_insert = None;
        self.first_click = None;
        cx.notify();
        true
    }

    // A second down can itself continue into a drag. A later press on the
    // selection (including click three on macOS) takes it with no timer.
    pub(super) fn grab_selected(
        &mut self,
        page: u32,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if ev.modifiers.shift
            || ev.modifiers.control
            || ev.modifiers.platform
            || self.active.is_some()
            || self.moving.is_some()
            || self.dragging_object()
            || self.spans_pending != 0
            || (ev.click_count != 2 && self.picked().is_none())
        {
            return false;
        }
        let Some((x, y, hit)) = self.hit(page, ev.position) else {
            return false;
        };
        if ev.click_count == 2 && self.line_elsewhere(page, x, y).is_none() {
            if !self.pick_block(page, x, y, hit, cx) {
                return false;
            }
        } else if self.picked().is_none() || self.block_under(page, x, y, hit) != self.picked() {
            return false;
        }
        let Some(name) = self.picked().and_then(|i| self.movable_kind(i)) else {
            return false;
        };
        self.hold = None;
        self.dragging = false;
        self.first_click = None;
        self.drag_from = Some(ev.position);
        if !ev.modifiers.alt && self.grab_positioned_block(page, ev.position) {
            return true;
        }
        self.move_block_start(ev.position);
        if let Some(m) = &mut self.moving {
            m.held = Some(Held::Block(name));
            return true;
        }
        false
    }

    pub(super) fn schedule_heading(
        &mut self,
        page: u32,
        ev: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        if ev.click_count != 1
            || ev.modifiers != Modifiers::default()
            || self.active.is_some()
            || self.dragging_object()
            || self.moving.is_some()
            || self.in_blank()
        {
            return;
        }
        let from = ev.position;
        let Some((x, _, Some(i))) = self.hit(page, from) else {
            return;
        };
        let b = &self.blocks[i];
        if !b.rows.iter().any(|r| {
            r.page == page && x >= r.bbox[0] - 4. * SP_PER_BP && x <= r.bbox[2] + 4. * SP_PER_BP
        }) {
            return;
        }
        let Some(index) = self
            .outline
            .iter()
            .position(|h| b.range.contains(&h.offset))
        else {
            return;
        };
        let offset = self.outline[index].offset;
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(240))
                .await;
            let _ = this.update(cx, |d, cx| d.take_heading(cx));
        });
        self.hold = Some(Pending {
            from,
            offset,
            _timer: timer,
        });
    }

    pub(super) fn take_heading(&mut self, cx: &mut Context<Self>) {
        if let Some(pending) = self.hold.take() {
            self.start_section(pending.offset, pending.from, cx);
        }
    }

    fn start_section(&mut self, offset: usize, from: Point<Pixels>, cx: &mut Context<Self>) {
        if self.source_mode
            || self.reading.is_some()
            || self.active.is_some()
            || self.moving.is_some()
            || self.dragging_object()
        {
            return;
        }
        let Some(i) = self.block_at(offset) else {
            return;
        };
        let Some(index) = self.outline.iter().position(|h| h.offset == offset) else {
            return;
        };
        let Some(section) = self.held_section(index) else {
            self.status = "Move a heading beside another heading of the same level".into();
            return cx.notify();
        };
        self.dragging = false;
        self.first_click = None;
        self.hover = None;
        self.drag_from = Some(from);
        let start = self.blocks[i].range.start;
        self.select_blocks(start, start);
        self.move_block_start(from);
        if let Some(m) = &mut self.moving {
            m.held = Some(Held::Section(section));
        }
        cx.notify();
    }

    pub(super) fn section_grips(&self, page: u32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if self.active.is_some()
            || self.moving.is_some()
            || self.dragging_object()
            || self.drawing_object()
            || self.in_blank()
            || self.outline.len() < 2
        {
            return out;
        }
        let accent = palette::marks(self.dark_pages(cx), cx).accent;
        let mut last = None;
        for &(i, _) in self.blocks.rows_on(page).iter() {
            if last == Some(i) {
                continue;
            }
            last = Some(i);
            let b = &self.blocks[i];
            let index = self.outline.partition_point(|h| h.offset < b.range.start);
            let Some(h) = self
                .outline
                .get(index)
                .filter(|h| b.range.contains(&h.offset))
            else {
                continue;
            };
            let Some(r) = b.rows.first().filter(|r| r.page == page) else {
                continue;
            };
            let offset = h.offset;
            let x = page_px(r.bbox[0], self.zoom) - 24.;
            if x < 0. {
                continue;
            }
            let y = page_px((r.bbox[1] + r.bbox[3]) * 0.5, self.zoom) - 10.;
            out.push(
                div()
                    .id(("section-grip", offset))
                    .role(Role::Button)
                    .aria_label("Drag section with its subsections")
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(20.))
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .cursor_grab()
                    .text_sm()
                    .text_color(accent.opacity(0.65))
                    .hover(|d| d.bg(accent.opacity(0.14)))
                    .child("⋮⋮")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |d, ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            d.hold = None;
                            d.focus.focus(window, cx);
                            d.start_section(offset, ev.position, cx);
                        }),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    pub(super) fn cancel_hold(&mut self, cx: &mut Context<Self>) -> bool {
        self.hold = None;
        if self.moving.as_ref().is_some_and(|m| m.held.is_some()) {
            self.moving = None;
            self.drag_pos = None;
            self.scroll_task = None;
            self.selected = None;
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn drop_section(&mut self, s: Section, slot: usize, cx: &mut Context<Self>) {
        let target = s.target(slot);
        if target == s.index {
            return;
        }
        let Some((text, at)) = document::reorder_section(
            &self.source,
            s.peers[s.index].offset,
            s.peers[target].offset,
        ) else {
            self.status =
                "Move a section within its parent and on the same side of the appendix".into();
            return;
        };
        self.new_step();
        if self.replace(0..self.source.len(), &text, cx) {
            self.present_together();
            self.select_blocks(at, at);
            self.run_now();
        }
    }
}
