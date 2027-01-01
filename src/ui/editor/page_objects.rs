//! Direct manipulation in physical page coordinates. A drag has one fixed
//! origin: no rounding drift at fractional zoom, even after a layout pass.
use super::*;
use document::page_object::{self, Object};

pub(super) mod bands;
mod ink;
mod style_panel;
pub(super) mod wrap_preview;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Placement {
    id: u32,
    page: u32,
    points: [i32; 4],
    picture: bool,
    wrap: bool,
    width: u8,
}
impl From<&Object> for Placement {
    fn from(o: &Object) -> Self {
        Self {
            id: o.id,
            page: o.page,
            points: o.points,
            picture: o.picture.is_some(),
            wrap: o.wrap,
            width: o.style.width,
        }
    }
}

/// A raster job can finish several source revisions behind the pointer.
/// Only retain geometry changes, not documents or extra page textures.
#[derive(Default)]
pub(super) struct PictureLayout {
    live: Vec<Placement>,
    pending: std::collections::VecDeque<(u64, Vec<Placement>)>,
}
impl PictureLayout {
    pub(super) fn is_empty(&self) -> bool {
        self.live.is_empty() && self.pending.is_empty()
    }
    pub(super) fn record(&mut self, rev: u64, objects: &[Object]) {
        let placements: Vec<_> = objects
            .iter()
            .filter(|o| o.picture.is_some() || o.wrap)
            .map(Placement::from)
            .collect();
        if self.pending.back().map_or(&self.live, |(_, p)| p) != &placements {
            self.pending.push_back((rev, placements));
        }
    }
    pub(super) fn layout(&mut self, rev: u64) {
        while self.pending.front().is_some_and(|(n, _)| *n <= rev) {
            self.live = self.pending.pop_front().unwrap().1;
        }
    }
    pub(super) fn has_page(&self, n: u32) -> bool {
        self.live.iter().any(|p| p.page == n && p.picture)
    }
    pub(super) fn page(&self, n: u32) -> Vec<Placement> {
        self.live
            .iter()
            .copied()
            .filter(|p| p.page == n && p.picture)
            .collect()
    }
    pub(super) fn wraps(&self, n: u32) -> Vec<Placement> {
        self.live
            .iter()
            .copied()
            .filter(|p| p.page == n && (p.picture || p.wrap))
            .collect()
    }
}

#[derive(Default)]
pub(super) struct State {
    armed: Option<u8>,
    style_open: bool,
    selected: Option<u32>,
    drag: Option<Drag>,
    timer: Option<Task<()>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Grip {
    Start,
    End,
    Move,
    Size,
}
struct Drag {
    base: Object,
    now: Object,
    grip: Grip,
    from: [i32; 2],
    drawing: bool,
    shift: bool,
    raw: [i32; 4],
    // The preview is one provisional edit, never a stream of undo steps.
    preview: Option<text::PreviewEdit>,
    lift: Option<Range<usize>>,
    motion: u64,
}

fn pick(o: &Object, at: [i32; 2], radius: f64) -> Option<Grip> {
    let [x, y, u, v] = o.points.map(f64::from);
    let [a, b] = at.map(f64::from);
    let close = |x: f64, y: f64| (x - a).hypot(y - b) <= radius;
    if o.picture.is_some() {
        if close(u, v) {
            return Some(Grip::Size);
        }
        return ((x..=u).contains(&a) && (y..=v).contains(&b)).then_some(Grip::Move);
    }
    if close(x, y) {
        return Some(Grip::Start);
    }
    if close(u, v) {
        return Some(Grip::End);
    }
    let (dx, dy) = (u - x, v - y);
    let t = (((a - x) * dx + (b - y) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
    close(x + t * dx, y + t * dy).then_some(Grip::Move)
}

impl Drag {
    fn update(&mut self, at: [i32; 2], bounds: [i32; 2], shift: bool) {
        let [x, y, u, v] = self.base.points;
        let [w, h] = bounds;
        let [a, b] = at;
        let dx = a - self.from[0];
        let dy = b - self.from[1];
        self.shift = shift;
        self.now.wrap = self.base.wrap ^ shift;
        self.now.points = match self.grip {
            Grip::Start => [(x + dx).clamp(0, w), (y + dy).clamp(0, h), u, v],
            Grip::End => [x, y, (u + dx).clamp(0, w), (v + dy).clamp(0, h)],
            Grip::Move => {
                let dx = dx.clamp(-x.min(u), (w - x.max(u)).max(-x.min(u)));
                let dy = dy.clamp(-y.min(v), (h - y.max(v)).max(-y.min(v)));
                [x + dx, y + dy, u + dx, v + dy]
            }
            Grip::Size => {
                let (width, height) = ((u - x) as f64, (v - y) as f64);
                let scale = 1.0
                    + (dx as f64 * width + dy as f64 * height) / (width * width + height * height);
                let scale = scale
                    .max(12. * SP_PER_BP / width.min(height))
                    .min((w - x) as f64 / width)
                    .min((h - y) as f64 / height);
                [
                    x,
                    y,
                    x + (width * scale).round() as i32,
                    y + (height * scale).round() as i32,
                ]
            }
        };
    }
    fn meaningful(&self) -> bool {
        let [x, y, u, v] = self.now.points;
        self.now != self.base
            && (self.now.picture.is_some()
                || ((u - x) as f64).hypot((v - y) as f64) >= 3. * SP_PER_BP)
    }
}

impl Doc {
    fn object_at(&self, page: u32, pos: Point<Pixels>) -> Option<[i32; 2]> {
        let at = self.on_page(page, pos)?;
        Some([at.x, at.y].map(|p| {
            (f64::from(f32::from(p)) * SP_PER_BP / f64::from(self.zoom))
                .round()
                .max(0.) as i32
        }))
    }
    pub(super) fn visible_objects(&self) -> impl Iterator<Item = &Object> {
        let moving = self
            .objects
            .drag
            .as_ref()
            .filter(|d| d.lift.is_none() || d.motion > 0)
            .map(|d| &d.now);
        self.source
            .objects()
            .iter()
            .filter(move |o| moving.is_none_or(|m| m.id != o.id))
            .chain(moving)
    }
    pub(super) fn object_ink(&self, page: u32, dark: bool) -> Option<AnyElement> {
        ink::lines(self.visible_objects(), page, self.zoom, dark)
    }
    pub(crate) fn arm_page_line(&mut self, tips: u8, window: &mut Window, cx: &mut Context<Self>) {
        if self.source_mode
            || self.reading.is_some()
            || document::preamble::begin_document(&self.source).is_none()
        {
            self.status = "Draw in the main document's Visual view".into();
            return cx.notify();
        }
        self.leave(window, cx);
        self.cancel_objects(cx);
        self.take_blank();
        self.caret = None;
        self.selected = None;
        self.hover = None;
        self.objects.armed = Some(tips.min(2));
        self.focus.focus(window, cx);
        self.status =
            "Drag on the page to draw · Wrap on · Hold Shift to turn off · Esc to cancel".into();
        cx.notify();
    }
    pub(super) fn drawing_object(&self) -> bool {
        self.objects.armed.is_some()
    }
    pub(super) fn dragging_object(&self) -> bool {
        self.objects.drag.is_some()
    }
    /// Autosave may have been scheduled by typing just before a drag began.
    pub(super) fn committed_source(&self) -> &str {
        self.objects
            .drag
            .as_ref()
            .and_then(|d| d.preview.as_ref())
            .map_or(self.source.as_str(), |p| p.original.as_str())
    }
    fn next_object(&self) -> u32 {
        self.source
            .objects()
            .iter()
            .map(|o| o.id)
            .chain(
                self.images
                    .values()
                    .flat_map(|im| im.pictures.iter().map(|p| p.id)),
            )
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }
    pub(super) fn object_down(
        &mut self,
        page: u32,
        pos: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.active.is_some() || self.resizing.is_some() || self.moving.is_some() {
            return false;
        }
        if !self.drawing_object()
            && self.objects.selected.is_none()
            && self.source.objects().is_empty()
        {
            return false;
        }
        let Some(at) = self.object_at(page, pos) else {
            return false;
        };
        let drawing = self.drawing_object();
        let (base, grip) = if let Some(tips) = self.objects.armed.take() {
            (
                Object {
                    id: self.next_object(),
                    page,
                    points: [at[0], at[1], at[0], at[1]],
                    tips,
                    wrap: true,
                    style: Default::default(),
                    picture: None,
                },
                Grip::End,
            )
        } else {
            let objects = self.source.objects();
            let Some(pair) = objects
                .iter()
                .filter(|o| o.page == page)
                .filter_map(|o| {
                    let g = pick(
                        o,
                        at,
                        (7. / self.zoom as f64).max(o.style.width as f64 / 20.) * SP_PER_BP,
                    )?;
                    Some((o, g))
                })
                .max_by_key(|(o, _)| self.objects.selected == Some(o.id))
            else {
                self.objects.selected = None;
                self.objects.style_open = false;
                return false;
            };
            (pair.0.clone(), pair.1)
        };
        self.objects.style_open = false;
        self.take_blank();
        self.focus.focus(window, cx);
        self.dragging = false;
        self.hover = None;
        self.selected = None;
        self.caret = None;
        self.first_click = None;
        self.objects.selected = Some(base.id);
        self.objects.drag = Some(Drag {
            raw: base.points,
            now: base.clone(),
            base,
            grip,
            from: at,
            drawing,
            shift: false,
            preview: None,
            lift: None,
            motion: 0,
        });
        cx.notify();
        true
    }
    // Work in page coordinates, not source order: TeX floats can move. A
    // paragraph boundary is a candidate only if the entire box fits below it.
    fn snap_between(
        blocks: &Blocks,
        image: Option<&PageImage>,
        o: &mut Object,
        height: f64,
        lift: Option<&Range<usize>>,
    ) {
        if o.wrap || o.picture.is_none() {
            return;
        }
        let [_, y, _, v] = o.points;
        let middle = (y as f64 + v as f64) * 0.5;
        let pad = 7. * SP_PER_BP;
        let mut first = f64::INFINITY;
        let mut best = None;
        let rows = blocks.rows_on(o.page);
        let mut last = None;
        for &(i, _) in rows.iter() {
            if last == Some(i) {
                continue;
            }
            last = Some(i);
            let b = &blocks[i];
            if lift.is_some_and(|r| r.contains(&b.range.start)) {
                continue;
            }
            let Some([_, top, _, bottom]) =
                union(b.rows.iter().filter(|r| r.page == o.page).map(|r| r.bbox))
            else {
                continue;
            };
            first = first.min(top);
            let at = bottom + pad;
            if at + (v - y) as f64 > height - pad {
                continue;
            }
            let distance = (middle - bottom).abs();
            if best.is_none_or(|(d, _)| distance < d) {
                best = Some((distance, at));
            }
        }
        if !first.is_finite() {
            return;
        }
        let top = match best.filter(|(d, _)| *d <= (middle - first).abs()) {
            Some((_, at)) => at - image.map_or(0., |im| im.wrap.released_space(o.id, at - pad)),
            None => first,
        };
        let top = top.round().clamp(0., (height - (v - y) as f64).max(0.)) as i32;
        o.points[1] = top;
        o.points[3] = top + (v - y);
    }

    fn snap_picture(&self, o: &mut Object, lift: Option<&Range<usize>>) {
        if let Some(page) = self.preview.pages.get(&o.page) {
            Self::snap_between(
                &self.blocks,
                self.images.get(&o.page),
                o,
                page.page_height.unwrap_or(52099153.),
                lift,
            );
        }
    }

    pub(super) fn object_to(
        &mut self,
        page: u32,
        pos: Point<Pixels>,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self.object_at(page, pos) else {
            return;
        };
        let Some(d) = self
            .objects
            .drag
            .as_mut()
            .filter(|d| d.grip == Grip::Move || d.base.page == page)
        else {
            return;
        };
        let Some(dl) = self.preview.pages.get(&page) else {
            return;
        };
        let bounds = [
            dl.page_width.unwrap_or(40258437.) as i32,
            dl.page_height.unwrap_or(52099153.) as i32,
        ];
        let lifting = d.lift.is_some() && d.motion == 0;
        if lifting {
            let delta = (at[0] - d.from[0]) as f64;
            if page == d.base.page
                && delta.hypot((at[1] - d.from[1]) as f64) * (self.zoom as f64) < 5. * SP_PER_BP
            {
                return;
            }
        }
        let was = (d.now.page, d.now.points, d.now.wrap);
        d.now.page = page;
        d.update(at, bounds, shift);
        d.raw = d.now.points;
        if d.grip == Grip::Move
            && (d.now.page != d.base.page
                || d.raw[1] != d.base.points[1]
                || d.now.wrap != d.base.wrap)
        {
            Self::snap_between(
                &self.blocks,
                self.images.get(&page),
                &mut d.now,
                bounds[1] as f64,
                d.lift.as_ref(),
            );
        }
        if (d.now.page, d.now.points, d.now.wrap) == was {
            return;
        }
        d.motion += 1;
        let base = lifting.then(|| d.base.clone());
        if self.objects.timer.is_none()
            && (d.now.picture.is_some() || d.now.wrap || d.base.wrap || d.preview.is_some())
            && self.rtex.is_some()
        {
            let mut motion = d.motion;
            self.objects.timer = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        // Only settle the exact TeX when the pointer pauses.
                        .timer(Duration::from_millis(90))
                        .await;
                    let Ok(Some(next)) = this.update(cx, |doc, cx| {
                        let drag = doc.objects.drag.as_ref()?;
                        if drag.motion != motion {
                            return Some(drag.motion);
                        }
                        if drag.meaningful() {
                            doc.preview_object(cx);
                        }
                        doc.objects.timer = None;
                        None
                    }) else {
                        break;
                    };
                    motion = next;
                }
            }));
        }
        if let Some(base) = base {
            self.selected = None;
            self.picked_block = None;
            self.objects.selected = Some(base.id);
            self.tag_flow_image(&base);
        }
        cx.notify();
    }
    pub(super) fn object_shift(&mut self, shift: bool, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.objects.drag
            && (d.lift.is_none() || d.motion > 0)
            && d.shift != shift
        {
            d.shift = shift;
            d.now.wrap = d.base.wrap ^ shift;
            d.now.points = d.raw;
            if d.grip == Grip::Move
                && let Some(dl) = self.preview.pages.get(&d.now.page)
            {
                Self::snap_between(
                    &self.blocks,
                    self.images.get(&d.now.page),
                    &mut d.now,
                    dl.page_height.unwrap_or(52099153.),
                    d.lift.as_ref(),
                );
            }
            cx.notify();
        }
    }
    pub(super) fn object_scrolled(
        &mut self,
        page: u32,
        pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(d) = &self.objects.drag {
            self.object_to(page, pos, d.shift, cx);
        }
    }
    fn source_before_drag<'a>(&'a self, drag: &'a Drag) -> &'a str {
        drag.preview
            .as_ref()
            .map_or(self.source.as_str(), |edit| edit.original.as_str())
    }
    fn preview_object(&mut self, cx: &mut Context<Self>) {
        let Some(mut drag) = self.objects.drag.take() else {
            return;
        };
        if let Ok(next) = page_object::change(
            self.source_before_drag(&drag),
            drag.now.id,
            Some(drag.now.clone()),
            drag.lift.clone(),
            false,
        ) {
            let edit = drag
                .preview
                .get_or_insert_with(|| self.begin_preview_edit());
            self.preview_edit(edit, &next, cx);
        }
        self.objects.drag = Some(drag);
    }
    pub(super) fn object_end(&mut self, commit: bool, cx: &mut Context<Self>) {
        self.objects.timer = None;
        let Some(mut drag) = self.objects.drag.take() else {
            return;
        };
        if commit && drag.meaningful() {
            if let Some(edit) = drag.preview.take() {
                match page_object::change(
                    &edit.original,
                    drag.now.id,
                    Some(drag.now),
                    drag.lift,
                    false,
                ) {
                    Ok(next) => {
                        self.commit_preview(edit, &next, cx);
                        self.status.clear();
                    }
                    Err(msg) => {
                        self.revert_preview(edit, cx);
                        self.status = msg.into();
                    }
                }
            } else {
                self.write_object(drag.now, drag.lift, cx);
            }
        } else {
            if let Some(edit) = drag.preview.take() {
                self.revert_preview(edit, cx);
            }
            if drag.lift.is_some()
                && let Some(im) = self.images.get_mut(&drag.base.page)
            {
                im.pictures.retain(|p| p.id != drag.base.id);
            }
            if drag.drawing || drag.lift.is_some() {
                self.objects.selected = None;
                self.objects.armed = (commit && drag.drawing).then_some(drag.base.tips);
            }
        }
        cx.notify();
    }
    pub(super) fn cancel_objects(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.drawing_object() && !self.dragging_object() && self.objects.selected.is_none() {
            return false;
        }
        self.object_end(false, cx);
        self.objects = State::default();
        self.status.clear();
        cx.notify();
        true
    }
    fn write_object(&mut self, o: Object, lift: Option<Range<usize>>, cx: &mut Context<Self>) {
        let id = o.id;
        let edit = page_object::change(&self.source, id, Some(o), lift, false);
        self.apply_object(edit, Some(id), cx);
    }
    fn apply_object(
        &mut self,
        edit: Result<String, &'static str>,
        selection: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        match edit {
            Ok(text) if self.source != text => {
                self.new_step();
                self.selected = None;
                self.caret = None;
                let keep_style = self.objects.style_open && selection == self.objects.selected;
                self.replace(0..self.source.len(), &text, cx);
                self.present_together();
                self.objects.style_open = keep_style && selection.is_some();
                self.objects.selected = selection;
                self.status.clear();
                self.run_after_edits(cx);
            }
            Err(message) => self.status = message.into(),
            _ => (),
        }
        cx.notify();
    }
    pub(super) fn remove_object(&mut self, restore: bool, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.objects.selected else {
            return false;
        };
        self.object_end(false, cx);
        if let Some(o) = self
            .source
            .objects()
            .iter()
            .find(|o| o.id == id && o.picture.is_some())
        {
            self.remember_picture_page(o.page);
        }
        let edit = page_object::change(&self.source, id, None, None, restore);
        self.apply_object(edit, None, cx);
        true
    }
    /// Figure handles usually know the size. For a standalone graphic with an
    /// absolute or natural width use the actual image item on its typeset line.
    fn liftable(&self) -> Option<(u32, [f64; 4])> {
        let (lo, hi) = self.selection()?;
        if lo != hi
            || self.active.is_some()
            || self.spans_pending != 0
            || self.resizing.is_some()
            || self.turning.is_some()
            || self.moving.is_some()
            || self.image_pending.is_some()
        {
            return None;
        }
        let block = self.blocks.get(lo)?;
        let src = self.source.get(block.range.clone())?;
        if !page_object::can_lift(src) || document::preamble::begin_document(&self.source).is_none()
        {
            return None;
        }
        if let Some(img) = self.image_box() {
            return (img.angle == 0.).then_some((img.page, img.rect));
        }
        if src.contains("angle=") {
            return None;
        }
        for r in &block.rows {
            let row = &r.row;
            let line = row.dl.lines.get(row.line)?;
            for a in &line.items {
                if a[0] != "i" {
                    continue;
                }
                let [l, t, right, b] = r.bbox;
                let h = b - t;
                let w = h * a[4].as_f64()? / a[5].as_f64()?;
                if w.is_finite() && w > 0. && h > 0. {
                    let mut left = if src.contains("\\centering") {
                        (l + right - w) / 2.
                    } else if src.contains("\\raggedleft") {
                        right - w
                    } else {
                        l
                    };
                    // Inline graphics often start after a paragraph indent.
                    // Trust the raster origin only if the ink spans the picture.
                    if let Some(im) = self.images.get(&r.page) {
                        let mut ink = r.bbox;
                        im.wrap.trim(&mut ink);
                        if ((ink[2] - ink[0]) - w).abs() < 4. * SP_PER_BP {
                            left = ((ink[0] + ink[2] - w) * 0.5).max(l).min((right - w).max(l));
                        }
                    }
                    return Some((r.page, [left, t, left + w, b]));
                }
            }
        }
        None
    }
    fn picture_to_lift(&self, wrap: bool) -> Option<(Object, Range<usize>)> {
        let (page, rect) = self.liftable()?;
        let (lo, hi) = self.selection()?;
        let (range, picture) = self.blocks_source(lo, hi)?;
        Some((
            Object {
                id: self.next_object(),
                page,
                points: rect.map(|v| v.round() as i32),
                tips: 0,
                style: Default::default(),
                wrap,
                picture: Some(picture),
            },
            range,
        ))
    }
    fn tag_flow_image(&mut self, o: &Object) {
        self.remember_picture_page(o.page);
        if let Some(im) = self.images.get_mut(&o.page) {
            im.pictures.retain(|p| p.id != o.id);
            im.pictures.push(o.into());
        }
    }
    pub(super) fn remember_flow_deletion(&mut self, i: usize) -> bool {
        let Some(b) = self.blocks.get(i) else {
            return false;
        };
        let Some(row) = b.rows.first() else {
            return false;
        };
        let page = row.page;
        if !self
            .source
            .get(b.range.clone())
            .is_some_and(page_object::can_lift)
        {
            return false;
        }
        let Some(rect) = self.block_bounds(i, page) else {
            return false;
        };
        self.remember_picture_page(page);
        if let Some(im) = self.images.get_mut(&page) {
            // Zero cannot be a page-object ID.
            im.pictures.push(Placement {
                id: 0,
                page,
                points: rect.map(|v| v.round() as i32),
                picture: true,
                wrap: false,
                width: 0,
            });
        }
        true
    }
    fn lift_picture(&mut self, wrap: bool, cx: &mut Context<Self>) {
        if let Some((mut o, range)) = self.picture_to_lift(wrap) {
            self.tag_flow_image(&o);
            self.snap_picture(&mut o, Some(&range));
            self.write_object(o, Some(range), cx);
        }
    }
    pub(super) fn grab_free_picture(&mut self, page: u32, pos: Point<Pixels>) -> bool {
        let Some((base, lift)) = self.picture_to_lift(true) else {
            return false;
        };
        let Some(from) = self.object_at(page, pos) else {
            return false;
        };
        if base.page != page || pick(&base, from, 0.).is_none() {
            return false;
        }
        self.start_lift(base, lift, from);
        true
    }
    pub(super) fn grab_positioned_block(&mut self, page: u32, pos: Point<Pixels>) -> bool {
        let Some(i) = self.picked() else { return false };
        let b = &self.blocks[i];
        if b.rows.iter().any(|r| r.page != page)
            || document::preamble::begin_document(&self.source).is_none()
        {
            return false;
        }
        let mut range = b.range.clone();
        range.end = hold_move::with_drawing_record(&self.source, range.end);
        let Some(src) = self
            .source
            .get(range.clone())
            .filter(|s| page_object::can_position_block(s))
        else {
            return false;
        };
        let Some(rect) = self.block_bounds(i, page) else {
            return false;
        };
        let Some(from) = self.object_at(page, pos) else {
            return false;
        };
        let points = rect.map(|v| v.round().max(0.) as i32);
        if points[0] >= points[2] || points[1] >= points[3] {
            return false;
        }
        self.start_lift(
            Object {
                id: self.next_object(),
                page,
                points,
                tips: 0,
                style: Default::default(),
                wrap: true,
                picture: Some(src.to_owned()),
            },
            range,
            from,
        );
        true
    }
    fn start_lift(&mut self, base: Object, lift: Range<usize>, from: [i32; 2]) {
        self.dragging = false;
        self.objects.drag = Some(Drag {
            raw: base.points,
            now: base.clone(),
            base,
            grip: Grip::Move,
            from,
            drawing: false,
            shift: false,
            preview: None,
            lift: Some(lift),
            motion: 0,
        });
    }
    pub(super) fn clicked_selected_table(&self) -> bool {
        self.objects
            .drag
            .as_ref()
            .is_some_and(|d| d.lift.is_some() && d.motion == 0)
            && self
                .picked()
                .is_some_and(|i| self.movable_kind(i) == Some("table"))
    }
    /// Reuse the current page texture until the new PDF takes its place. The
    /// source rect belongs to the texture, not to the last mouse-down.
    fn preview_layer(&self, page: u32, dark: bool, bands: &bands::Bands) -> Option<AnyElement> {
        bands
            .layer(page, self.zoom, dark)
            .or_else(|| self.word_layer(page, dark, bands.words.get(&page)?.clone()))
    }
    #[cfg(test)]
    pub(super) fn wrap_preview(&self, page: u32, dark: bool) -> Option<AnyElement> {
        self.preview_layer(page, dark, &self.band_preview())
    }
    pub(super) fn moving_pictures(
        &self,
        page: u32,
        w: f32,
        h: f32,
        dark: bool,
        bands: &bands::Bands,
    ) -> Vec<AnyElement> {
        let mut masks = Vec::new();
        let mut crops = Vec::new();
        let preview = self.preview_layer(page, dark, bands);
        let pixels = |coords: [i32; 4]| coords.map(|v| page_px(v as f64, self.zoom));
        // The old page can still contain a deleted object. Erase it before
        // repacking the paragraph, even when there is no destination crop.
        if let Some(im) = self.images.get(&page) {
            for old in &im.pictures {
                if self.visible_objects().any(|o| {
                    o.picture.is_some()
                        && o.id == old.id
                        && o.page == page
                        && o.points == old.points
                }) {
                    continue;
                }
                let [l, t, r, b] = pixels(old.points);
                masks.push(
                    div()
                        .absolute()
                        .left(px(l - 0.75))
                        .top(px(t - 0.75))
                        .w(px(r - l + 1.5))
                        .h(px(b - t + 1.5))
                        .bg(palette::paper(dark))
                        .into_any_element(),
                );
            }
        }
        for o in self.visible_objects().filter(|o| o.picture.is_some()) {
            let target = Placement::from(o);
            let baked = |n: u32| {
                self.images
                    .get(&n)
                    .and_then(|im| im.pictures.iter().find(|p| p.id == o.id).map(|p| (im, *p)))
            };
            if o.page != page {
                continue;
            }
            let Some((im, old)) =
                baked(page).or_else(|| self.images.keys().find_map(|n| baked(*n)))
            else {
                continue;
            };
            if preview.is_none() && old.page == target.page && old.points == target.points {
                continue;
            }
            let [x, y, u, v] = pixels(o.points);
            let [l, t, r, b] = pixels(old.points);
            let (sx, sy) = ((u - x) / (r - l).max(0.1), (v - y) / (b - t).max(0.1));
            let (sw, sh) = self.preview.pages.get(&old.page).map_or((w, h), |dl| {
                (
                    page_px(dl.page_width.unwrap_or(40258437.), self.zoom),
                    page_px(dl.page_height.unwrap_or(52099153.), self.zoom),
                )
            });
            crops.push(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(u - x))
                    .h(px(v - y))
                    .overflow_hidden()
                    .child(
                        img(im.img.clone())
                            .absolute()
                            .left(px(-l * sx))
                            .top(px(-t * sy))
                            .w(px(sw * sx))
                            .h(px(sh * sy)),
                    )
                    .into_any_element(),
            );
        }
        masks.extend(preview);
        masks.extend(crops);
        masks
    }
    pub(super) fn render_objects(
        &self,
        page: u32,
        w: f32,
        h: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let accent = palette::marks(self.dark_pages(cx), cx).accent;
        let paper = palette::paper(self.dark_pages(cx));
        let mut bar = div()
            .absolute()
            .flex()
            .items_center()
            .gap_1()
            .p_1()
            .rounded_md()
            .shadow_md()
            .bg(cx.theme().background)
            .text_xs()
            .text_color(cx.theme().foreground);
        let button = |name: &'static str, on: bool| {
            div()
                .id(name)
                .role(Role::Button)
                .aria_label(name)
                .cursor_pointer()
                .px_2()
                .py_1()
                .rounded_sm()
                .when(on, |s| s.bg(accent.opacity(0.18)).text_color(accent))
                .hover(move |s| s.bg(accent.opacity(0.24)))
                .child(name)
        };
        let place = |bar: Div, x: f32, y: f32, bottom: f32| {
            bar.left(px(x.clamp(3., (w - 226.).max(3.))))
                .top(px(if y >= 42. {
                    y - 40.
                } else {
                    (bottom + 10.).min(h - 34.)
                }))
                .into_any_element()
        };
        if self.objects.drag.is_none()
            && let Some((_, rect)) = self.liftable().filter(|(n, _)| *n == page)
        {
            let [x, y, _, b] = rect.map(|v| page_px(v, self.zoom));
            for (label, wrap) in [("Free position", false), ("Free + wrap", true)] {
                bar = bar.child(button(label, false).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |doc, _, _, cx| {
                        cx.stop_propagation();
                        doc.lift_picture(wrap, cx);
                    }),
                ));
            }
            out.push(place(bar, x, y - 20., b));
            return out;
        }
        let drag = self.objects.drag.as_ref();
        let Some(id) = self.objects.selected else {
            return out;
        };
        let Some(o) = self
            .visible_objects()
            .find(|o| o.id == id && o.page == page)
        else {
            return out;
        };
        let [x, y, u, v] = o.points.map(|v| page_px(v as f64, self.zoom));
        let picture = o.picture.is_some();
        if picture {
            out.push(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(u - x))
                    .h(px(v - y))
                    .border_1()
                    .border_color(accent)
                    .bg(accent.opacity(0.06))
                    .cursor_grab()
                    .into_any_element(),
            );
        }
        for (a, b) in [(u, v), (x, y)] {
            if picture && a == x {
                continue;
            }
            out.push(
                div()
                    .absolute()
                    .left(px(a - 5.))
                    .top(px(b - 5.))
                    .size(px(10.))
                    .rounded_full()
                    .bg(paper)
                    .border_2()
                    .border_color(accent)
                    .cursor_crosshair()
                    .into_any_element(),
            );
        }
        let label = if o.wrap { "Wrap: on" } else { "Wrap: off" };
        if drag.is_some() {
            bar = bar
                .child(button(label, o.wrap))
                .child(div().px_1().child("⇧ Shift to switch"));
        } else {
            bar = bar.child(button(label, o.wrap).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |doc, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(mut o) = page_object::read(&doc.source)
                        .into_iter()
                        .find(|o| o.id == id)
                    {
                        o.wrap = !o.wrap;
                        doc.snap_picture(&mut o, None);
                        doc.write_object(o, None, cx);
                    }
                }),
            ));
            if picture {
                bar = bar.child(button("Flow", false).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|doc, _, _, cx| {
                        cx.stop_propagation();
                        doc.remove_object(true, cx);
                    }),
                ));
            } else {
                bar = bar.child(button("Style", self.objects.style_open).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|doc, _, _, cx| {
                        cx.stop_propagation();
                        doc.objects.style_open = !doc.objects.style_open;
                        cx.notify();
                    }),
                ));
            }
            bar = bar.child(button("Delete", false).on_mouse_down(
                MouseButton::Left,
                cx.listener(|doc, _, _, cx| {
                    cx.stop_propagation();
                    doc.remove_object(false, cx);
                }),
            ));
        }
        if self.objects.style_open && drag.is_none() && !picture {
            let height = style_panel::HEIGHT + 36.;
            let top = if y.min(v) > height + 10. {
                y.min(v) - height - 10.
            } else {
                (y.max(v) + 10.).min(h - height - 3.).max(3.)
            };
            let left = x.min(u).clamp(3., (w - style_panel::WIDTH - 3.).max(3.));
            out.push(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(style_panel::WIDTH))
                    .h(px(height))
                    .rounded_md()
                    .bg(cx.theme().background)
                    .shadow_md()
                    .child(bar.top_0().left_0())
                    .child(
                        div()
                            .absolute()
                            .top(px(36.))
                            .left_0()
                            .child(style_panel::panel(o, cx)),
                    )
                    .into_any_element(),
            );
        } else if picture && u - x >= w * 0.6 && v - y >= 54. {
            // A floating bar above a wide table can hide an entire heading
            // just as it clears the table. Keep it on the selection instead.
            out.push(bar.left(px(x + 4.)).top(px(y + 4.)).into_any_element());
        } else {
            out.push(place(bar, x.min(u), y.min(v), y.max(v)));
        }
        out
    }
}
