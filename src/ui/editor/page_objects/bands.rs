//! Whole-line fallback for a wide obstacle or a paragraph that cannot fit in its column.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Default)]
pub(super) struct Body {
    width: f32,
    height: f32,
    lines: Vec<(f32, f32)>,
    top: f32,
    limit: f32,
}

impl Body {
    // Use ink gaps for the cuts: display-list boxes can omit descenders, rules,
    // or entire diagrams. A protected block must cross a page break intact.
    pub(super) fn index(
        size: [f32; 2],
        scale: f32,
        ink: &[(u32, u32)],
        protected: &[[f64; 4]],
        text: Option<(f32, f32)>,
    ) -> Self {
        let [width, height] = size;
        let (mut start, mut end) = text.unwrap_or((height, 0.));
        if scale <= 0. || !scale.is_finite() {
            return Self::default();
        }
        let mut spans = Vec::new();
        for &[_, t, _, b] in protected {
            let (t, b) = ((t / SP_PER_BP) as f32, (b / SP_PER_BP) as f32);
            start = start.min(t);
            end = end.max(b);
            spans.push((t, b));
        }
        if start >= end {
            return Self::default();
        }
        let mut i = 0;
        while i < ink.len() {
            if ink[i].1 == 0 {
                i += 1;
                continue;
            }
            let a = i;
            while i < ink.len() && ink[i].1 != 0 {
                i += 1;
            }
            let (t, b) = (a as f32 / scale, i as f32 / scale);
            if b >= start - 2. && t <= end + 2. {
                spans.push((t, b));
            }
        }
        spans.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut lines: Vec<(f32, f32)> = vec![];
        for (t, b) in spans {
            if let Some(last) = lines.last_mut()
                && t <= last.1 + 1.5
            {
                last.1 = last.1.max(b);
            } else {
                lines.push(((t - 0.5).max(0.), (b + 0.5).min(height)));
            }
        }
        let top = start.clamp(0., height * 0.2);
        let limit = (height - top.min(72.)).max(end + 1.).min(height);
        Self {
            width,
            height,
            lines,
            top,
            limit,
        }
    }
    pub(super) fn hits(&self, o: &Placement) -> bool {
        let [_, top, _, bottom] = o.points.map(|v| (v as f64 / SP_PER_BP) as f32);
        self.lines
            .iter()
            .any(|&(a, b)| b > top - 5. && a < bottom + 5.)
    }
}

#[derive(Clone)]
struct Slice {
    texture: Arc<RenderImage>,
    size: [f32; 2],
    from: f32,
    to: f32,
    height: f32,
    masks: Arc<Vec<[f32; 4]>>,
}

#[derive(Default)]
struct Sheet {
    clear: Vec<(f32, f32)>,
    slices: Vec<Slice>,
}

#[derive(Default)]
pub(in crate::ui::editor) struct Bands {
    sheets: BTreeMap<u32, Sheet>,
    pub(super) words: BTreeMap<u32, Arc<Vec<wrap_preview::Blit>>>,
}

impl Bands {
    pub(in crate::ui::editor) fn layer(
        &self,
        page: u32,
        zoom: f32,
        dark: bool,
    ) -> Option<AnyElement> {
        let sheet = self.sheets.get(&page)?;
        let (clear, slices) = (sheet.clear.clone(), sheet.slices.clone());
        Some(
            canvas(
                |_, _, _| {},
                move |bounds, _, w, _| {
                    let paper = palette::paper(dark);
                    let at = |x: f32, y: f32| bounds.origin + point(px(x * zoom), px(y * zoom));
                    for (top, bottom) in clear {
                        w.paint_quad(fill(
                            Bounds::new(
                                at(0., top),
                                size(bounds.size.width, px((bottom - top) * zoom)),
                            ),
                            paper,
                        ));
                    }
                    for s in slices {
                        let [width, height] = s.size;
                        let target =
                            Bounds::new(at(0., s.to), size(px(width * zoom), px(s.height * zoom)));
                        let source = Bounds::new(
                            at(0., s.to - s.from),
                            size(px(width * zoom), px(height * zoom)),
                        );
                        let _ =
                            w.paint_image(target, source, Default::default(), s.texture, 0, false);
                        // A slice can include a lifted object, already painted by the drag layer.
                        for &[l, t, r, b] in s.masks.iter() {
                            let a = (t - 0.7).max(s.from);
                            let z = (b + 0.7).min(s.from + s.height);
                            if z > a {
                                w.paint_quad(fill(
                                    Bounds::new(
                                        at(l - 0.7, s.to + a - s.from),
                                        size(px((r - l + 1.4) * zoom), px((z - a) * zoom)),
                                    ),
                                    paper,
                                ));
                            }
                        }
                    }
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }

    pub(in crate::ui::editor) fn extra(&self, last: u32, zoom: f32, dark: bool) -> Vec<AnyElement> {
        self.sheets
            .range((last + 1)..)
            .filter_map(|(&n, s)| {
                let [w, h] = s.slices.first()?.size;
                Some(
                    div()
                        .relative()
                        .flex_none()
                        .w(px(w * zoom))
                        .h(px(h * zoom))
                        .bg(palette::paper(dark))
                        .shadow_md()
                        .overflow_hidden()
                        .children(self.layer(n, zoom, dark))
                        .into_any_element(),
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn keep_protected_blocks_together_and_exclude_running_heads() {
        let mut ink = vec![(0, 0); 400];
        for range in [10..16, 50..65, 90..98, 125..130, 280..290, 370..380] {
            ink[range].fill((10, 25));
        }
        let block = [[5., 42., 80., 70.].map(|v| v * SP_PER_BP)];
        let body = Body::index([100., 200.], 2., &ink, &block, Some((25., 145.)));
        assert_eq!(body.lines, [(24.5, 33.), (41.5, 70.5), (139.5, 145.5)]);
        let only_block = Body::index([100., 200.], 2., &ink, &block, None);
        assert_eq!(only_block.lines, [(41.5, 70.5)]);
    }
}

impl Doc {
    // Build one plan per frame from the immutable rasters. The next sheet can
    // already contain text, so incoming lines must displace its contents too.
    pub(in crate::ui::editor) fn band_preview(&self) -> Bands {
        let mut result = Bands::default();
        let mut now: BTreeMap<u32, Vec<Placement>> = BTreeMap::new();
        for o in self
            .visible_objects()
            .filter(|o| (o.wrap || o.picture.is_some()) && o.points[..2] != o.points[2..])
        {
            now.entry(o.page).or_default().push(o.into());
        }
        let mut target = None;
        for (&page, items) in &now {
            let Some(im) = self.images.get(&page) else {
                continue;
            };
            match im.wrap.preview(items) {
                Ok(words) if !words.is_empty() => {
                    result.words.insert(page, Arc::new(words));
                }
                Err(o) if target.is_none() => target = Some(o),
                _ => {}
            }
        }
        let Some(target) = target else {
            return result;
        };
        let obstacles: Vec<_> = self
            .visible_objects()
            .filter(|o| o.picture.is_some())
            .map(|o| {
                let [_, top, _, bottom] = o.points.map(|v| (v as f64 / SP_PER_BP) as f32);
                (o.page, top - 5., bottom + 5.)
            })
            .collect();
        let mut page = target.page;
        let mut floor = 0f32;
        let mut src = page;
        while let Some(im) = self.images.get(&src) {
            let body = &im.wrap.body;
            if body.lines.is_empty() {
                break;
            }
            let masks = Arc::new(
                im.pictures
                    .iter()
                    .map(|p| p.points.map(|x| (x as f64 / SP_PER_BP) as f32))
                    .collect::<Vec<_>>(),
            );
            // A lifted full-width block already consumed space in this raster.
            // Close that gap before reserving the new position, including when
            // the last rule touches the first line of the next paragraph.
            let lifted = im
                .pictures
                .iter()
                .find(|p| p.id == target.id && p.points != target.points)
                .map(|p| p.points.map(|v| (v as f64 / SP_PER_BP) as f32))
                .filter(|&[l, _, r, _]| r - l > body.width * 0.65);
            let mut prev = body.top;
            for &(mut top, bottom) in &body.lines {
                let mut removed = 0.;
                if let Some([_, a, _, b]) = lifted {
                    if top >= a - 2. && bottom <= b + 2. {
                        prev = bottom;
                        continue;
                    }
                    if top >= a - 2. && top < b && bottom > b + 2. {
                        top = b;
                    }
                    if top >= b {
                        removed = b - a;
                    }
                }
                let h = bottom - top;
                let gap = (top - prev).clamp(0., 16.);
                prev = bottom;
                let mut y = if page == src {
                    (top - removed).max(floor + gap)
                } else {
                    floor + gap
                };
                loop {
                    let dest = self
                        .images
                        .get(&page)
                        .map(|im| &im.wrap.body)
                        .filter(|b| b.height > 0.)
                        .unwrap_or(body);
                    let mut next = y;
                    for &(_, a, b) in obstacles.iter().filter(|o| o.0 == page) {
                        if y + h > a && y < b {
                            next = next.max(b);
                        }
                    }
                    if next > y {
                        y = next;
                        continue;
                    }
                    if y + h <= dest.limit
                        || (page > src && y <= dest.top && h > dest.limit - dest.top)
                    {
                        break;
                    }
                    page += 1;
                    y = self
                        .images
                        .get(&page)
                        .map_or(body.top, |im| im.wrap.body.top);
                }
                floor = y + h;
                if page == src && (y - top).abs() < 0.01 {
                    continue;
                }
                result
                    .sheets
                    .entry(src)
                    .or_default()
                    .clear
                    .push((top, bottom));
                let sheet = result.sheets.entry(page).or_default();
                if let Some(last) = sheet.slices.last_mut()
                    && last.texture.id == im.img.id
                    && (last.to - last.from - (y - top)).abs() < 0.01
                    && top - last.from - last.height < 16.
                {
                    last.height = bottom - last.from;
                } else {
                    sheet.slices.push(Slice {
                        texture: im.img.clone(),
                        size: [body.width, body.height],
                        from: top,
                        to: y,
                        height: h,
                        masks: masks.clone(),
                    });
                }
            }
            if page == src {
                break;
            }
            src += 1;
        }
        result
    }
}
