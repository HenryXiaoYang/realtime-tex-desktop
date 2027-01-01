// The pages as images: drawn off the UI thread as they come near the view, let go of far from it to
// stay within a budget, and the first few kept on disk for the next time. The formula or paragraph
// being edited has one of its own.
use super::*;
use std::{
    fs,
    hash::{Hash, Hasher},
    io::Read,
};

#[derive(Clone)]
pub(super) struct PageImage {
    pub(super) img: Arc<RenderImage>,
    pub(super) pictures: Vec<page_objects::Placement>,
    pub(super) figures: Vec<(PathBuf, Option<render::Stamp>)>,
    pub(super) wrap: page_objects::wrap_preview::Map,
    pub(super) key: (u64, (u32, Option<render::DarkPaper>)),
}

// A deleted graphic can be embedded only in the previous PDF. Retain the
// immutable pixels and their matching geometry, never a PDF path that TeX reuses.
#[derive(Default)]
pub(super) struct PictureHistory(std::collections::VecDeque<(String, u32, PageImage)>);

impl Doc {
    pub(super) fn remember_picture_page(&mut self, page: u32) {
        let Some(im) = self.images.get(&page) else {
            return;
        };
        if self.wait_layout.is_some()
            || self.versions.get(&page).copied().unwrap_or_default() != im.key.0
        {
            return;
        }
        let frames = &mut self.picture_history.0;
        frames.retain(|(src, n, _)| *n != page || src != self.source.as_str());
        frames.push_front((self.source.clone(), page, im.clone()));
        // Always keep the last deletion even at a high zoom.
        let mut bytes = 0;
        for (i, (src, _, frame)) in frames.iter().enumerate() {
            bytes += src.len() + frame.img.as_bytes(0).map_or(0, |b| b.len());
            if i > 0 && (bytes > 32 * 1024 * 1024 || i >= 4) {
                frames.truncate(i);
                break;
            }
        }
    }

    pub(super) fn restore_picture_pages(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut restored = false;
        let dark = self.dark_pages(cx).then_some(crate::render::DARK);
        for (src, n, im) in &self.picture_history.0 {
            if src != self.source.as_str() || im.key.1.1 != dark {
                continue;
            }
            if let Some(old) = self.images.insert(*n, im.clone())
                && old.img.id != im.img.id
            {
                old.wrap.release(window);
                let _ = window.drop_image(old.img);
            }
            *self.versions.entry(*n).or_default() += 1;
            restored = true;
        }
        restored
    }

    pub(super) fn present_together(&mut self) {
        if self.rtex.is_some() {
            self.wait_layout = Some(self.expected_revision());
        }
    }

    pub(super) fn bump(&mut self, pages: BTreeSet<u32>) {
        for p in pages {
            *self.versions.entry(p).or_default() += 1;
        }
    }

    /// Draw again the pages whose figures' files changed since they were drawn (a plot made anew):
    /// to rtex, which has their names and sizes, such a page is the same. Asked after each full
    /// run, and off the UI thread.
    pub(super) fn check_figures(&mut self, cx: &mut Context<Self>) {
        let mut drawn: HashMap<_, _> = self
            .images
            .iter()
            .filter(|(_, im)| !im.figures.is_empty())
            .map(|(&n, im)| (n, im.figures.clone()))
            .collect();
        if drawn.is_empty() {
            return;
        }
        let check = cx.background_executor().spawn(async move {
            drawn.retain(|_, figures| figures.iter().any(|(f, was)| render::stamp(f) != *was));
            drawn.into_keys().collect::<BTreeSet<u32>>()
        });
        cx.spawn(async move |this, cx| {
            let changed = check.await;
            if !changed.is_empty() {
                let _ = this.update(cx, |this, cx| {
                    this.bump(changed);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Rasterize pages near the viewport whose image is missing, outdated or at another zoom;
    /// let go of those further out (a page each is megabytes). While a zoom goes on, only pages
    /// with no image at all are rasterized, and nothing is let go of.
    pub(super) fn ensure_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settling = self.settling.is_some();
        let scale = self.zoom as f64 * window.scale_factor() as f64 / SP_PER_BP;
        let dark = self.dark_pages(cx).then_some(crate::render::DARK);
        // the key holds the paper too, so a theme switch redraws every page
        let zkey = ((scale * 1e6) as u32, dark);
        self.performance.raster_key = Some(zkey);
        if self.live.as_ref().is_some_and(|l| l.2 != dark) {
            if let Some((old, ..)) = self.live.take() {
                let _ = window.drop_image(old);
            }
            self.render_live(window, cx);
        }
        let mut y = PAGES_TOP;
        let saved = self.saved_up().map(|s| s.pdf().to_path_buf());
        let preview_page = self.reference_page();
        let generation = self.performance.generation;
        let scale_factor = window.scale_factor();
        let mut wanted = BTreeSet::new();
        let mut ready = BTreeSet::new();
        let mut batch = false;
        for (n, height) in self.page_heights() {
            let h = page_px(height, self.zoom);
            let page_width = self
                .preview
                .pages
                .get(&n)
                .and_then(|dl| dl.page_width)
                .map(|v| page_px(v, self.zoom))
                .unwrap_or(h);
            let (near, kept) = self.page_window(y, h, page_width, scale_factor);
            if kept || preview_page == Some(n) {
                wanted.insert(n);
            }
            let pin = preview_page == Some(n);
            y += h + PAGE_GAP;
            // one job a page, whatever its zoom: the zoom is another on every frame
            if settling
                && (!near
                    || self.images.contains_key(&n)
                    || self.inflight.iter().any(|job| job.0 == n))
            {
                continue;
            }
            if !pin
                && !kept
                && let Some(old) = self.images.remove(&n)
            {
                old.wrap.release(window);
                let _ = window.drop_image(old.img);
            }
            if self.wait_layout.is_some() && self.images.contains_key(&n) {
                continue;
            }
            let v = self.versions.get(&n).copied().unwrap_or(0);
            if (!near && !pin) || self.images.get(&n).is_some_and(|im| im.key == (v, zkey)) {
                continue;
            }
            if let Some(im) = self.images.get(&n) {
                batch |= im.pictures != self.picture_layout.page(n);
            } else {
                batch |= self.picture_layout.has_page(n);
            }
            if self
                .staged_images
                .get(&n)
                .is_some_and(|im| im.key == (v, zkey))
            {
                ready.insert(n);
                continue;
            }
            if !self.inflight.insert((n, v, zkey)) {
                ready.insert(n);
                continue;
            }
            // Cap raster jobs waiting for the shared renderer. Retire stale jobs
            // before admitting more, including during rapid scrolling.
            if self.inflight.len() > 4 {
                self.inflight.remove(&(n, v, zkey));
                ready.insert(n);
                continue;
            }
            let job = match &saved {
                Some(pdf) => self.saved_job(n, pdf, scale, dark),
                None => self.page_job(n, scale, dark),
            };
            let Some(job) = job else {
                self.inflight.remove(&(n, v, zkey));
                continue;
            };
            ready.insert(n);
            let key = saved
                .as_ref()
                .and_then(|path| self.saved_up().map(|s| (path.clone(), s.fingerprint)));
            let pictures = self.picture_layout.page(n);
            let baked = self.picture_layout.wraps(n);
            let covered = pictures.clone();
            let mut last = None;
            let protected: Vec<_> = self
                .blocks
                .rows_on(n)
                .iter()
                .filter_map(|&(i, _)| {
                    if last == Some(i) {
                        return None;
                    }
                    last = Some(i);
                    let b = &self.blocks[i];
                    if self.movable_kind(i).is_none()
                        && !self
                            .source
                            .get(b.range.clone())?
                            .contains("\\includegraphics")
                    {
                        return None;
                    }
                    union(b.rows.iter().filter(|r| r.page == n).map(|r| r.bbox))
                })
                .collect();
            let (fonts, root) = (self.resources.clone(), self.root.clone());
            let task = cx.background_executor().spawn(async move {
                // Stamp before reading so a concurrent write still triggers a redraw.
                let figures = render::figures(&root, &job);
                let raster = raster(key, n, &job, || {
                    render::render(&mut fonts.lock().unwrap_or_else(|e| e.into_inner()), &job)
                });
                let mut map =
                    page_objects::wrap_preview::Map::build(&job, baked, &protected, &raster.0);
                if !covered.is_empty() {
                    map.prepare_underlay(
                        &job,
                        &covered,
                        &mut fonts.lock().unwrap_or_else(|e| e.into_inner()),
                    );
                }
                (raster, map, figures)
            });
            cx.spawn_in(window, async move |this, cx| {
                let (((w, h, data), hit), wrap, figures) = task.await;
                let _ = this.update_in(cx, |this, _, cx| {
                    if generation != this.performance.generation {
                        return;
                    }
                    this.inflight.remove(&(n, v, zkey));
                    if this.wait_layout.is_some() && this.images.contains_key(&n) {
                        return;
                    }
                    if !this.performance.wanted.contains(&n)
                        || this.performance.raster_key != Some(zkey)
                    {
                        cx.notify();
                        return;
                    }
                    if hit {
                        this.performance.hits += 1;
                    }
                    if this.versions.get(&n).copied().unwrap_or(0) != v {
                        // outdated: redraw, so the next frame asks for the current version
                        cx.notify();
                        return;
                    }
                    let img = to_image(w, h, data);
                    this.staged_images.insert(
                        n,
                        PageImage {
                            img,
                            key: (v, zkey),
                            pictures,
                            figures,
                            wrap,
                        },
                    );
                    cx.notify();
                });
            })
            .detach();
        }
        self.performance.wanted = wanted;
        self.staged_images.retain(|n, im| {
            ready.contains(n) && im.key == (self.versions.get(n).copied().unwrap_or(0), zkey)
        });
        // An incoming page may contain the continuation of the preceding one.
        // Keep the old set (and its live drag layers) until every requested
        // raster is ready. Do not wait on off-screen pages or stale workers.
        if batch && ready.iter().any(|n| !self.staged_images.contains_key(n)) {
            return;
        }
        for (n, image) in self.staged_images.drain() {
            if self.reordered.as_ref().is_some_and(|r| r.page == n) {
                self.reordered = None;
            }
            if let Some(old) = self.images.insert(n, image) {
                old.wrap.release(window);
                let _ = window.drop_image(old.img);
            }
        }
    }

    /// Like `near_view`, further bounded by the page-raster memory budget at high zoom/DPI
    /// while always keeping currently visible pages eligible.
    pub(super) fn page_window(
        &self,
        y: f32,
        h: f32,
        page_width: f32,
        scale_factor: f32,
    ) -> (bool, bool) {
        let (near, kept) = self.near_view(y, h);
        let view_h = f32::from(self.scroll.bounds().size.height).max(1000.);
        let top = -f32::from(self.scroll.offset().y);
        let estimate = h * page_width * scale_factor.powi(2) * 4.;
        let band = (self.performance.budget() as f32 / estimate.max(1.) * h - view_h).max(0.) / 2.;
        let inside = |extra: f32| y + h > top - extra && y < top + view_h + extra;
        let visible = inside(0.);
        (
            (near && inside(band * 0.6)) || visible,
            (kept && inside(band)) || visible,
        )
    }

    /// For a page `h` px tall at `y` in the scrolled pages: whether it is near enough to the
    /// view to be drawn (a viewport above, two below where reading goes), and to be kept once
    /// drawn (a viewport further, so a little scrolling back does not draw it again).
    pub(super) fn near_view(&self, y: f32, h: f32) -> (bool, bool) {
        let view_h = f32::from(self.scroll.bounds().size.height).max(1000.0);
        let view_top = -f32::from(self.scroll.offset().y);
        let within = |n: f32| y + h > view_top - n * view_h && y < view_top + (n + 1.0) * view_h;
        (within(1.0), within(2.0))
    }

    /// What draws live page `n`.
    pub(super) fn page_job(
        &self,
        n: u32,
        scale: f64,
        dark: Option<render::DarkPaper>,
    ) -> Option<render::Job> {
        let dl = self.preview.pages.get(&n)?;
        let (mut rows, live, clear) = self.preview.page_parts(n);
        // a degraded page (TikZ…) comes from the layout's PDF, with live rows drawn over it
        // Shipout pictures can reference a TeX staging path unavailable to
        // the display-list renderer. The layout PDF embeds the graphic.
        let pdf = (self.preview.inexact.contains(&n) || self.picture_layout.has_page(n))
            .then(|| self.layout_pdf())
            .flatten();
        let from_pdf = pdf.is_some();
        if from_pdf {
            rows.clear();
        }
        rows.extend(live);
        Some(render::Job {
            rows,
            other: Some(dl.clone()),
            region: [
                0.0,
                0.0,
                dl.page_width.unwrap_or(40258437.0),
                dl.page_height.unwrap_or(52099153.0),
            ],
            scale,
            clear: if from_pdf { clear } else { vec![] },
            pdf: pdf.zip(n.checked_sub(1).map(|i| i as usize)),
            dark,
            other_reflow: self.preview.reflow_for_page(n).to_vec(),
        })
    }

    /// The live typeset result of the block being edited, shown under its source.
    pub(super) fn render_live(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // the formula editor has no result under it: the page itself shows it
        if self.active.as_ref().is_some_and(|a| a.in_panel()) {
            return;
        }
        let Some(b) = self.active_block() else { return };
        let rows: Vec<render::Row> = b.rows.iter().map(|r| r.row.clone()).collect();
        let Some(bbox) = union(b.rows.iter().map(|r| r.bbox)) else {
            return;
        };
        let pad = 2.0 * 65536.0;
        let region = [
            bbox[0] - pad,
            bbox[1] - pad,
            bbox[2] - bbox[0] + 2.0 * pad,
            bbox[3] - bbox[1] + 2.0 * pad,
        ];
        let dark = self.dark_pages(cx).then_some(crate::render::DARK);
        let job = render::Job {
            rows,
            other: None,
            region,
            scale: self.zoom as f64 * window.scale_factor() as f64 / SP_PER_BP,
            pdf: None,
            clear: vec![],
            dark,
            other_reflow: vec![],
        };
        let fonts = self.resources.clone();
        let task = cx.background_executor().spawn(async move {
            render::render(&mut fonts.lock().unwrap_or_else(|e| e.into_inner()), &job)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (w, h, data) = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some((old, ..)) = this.live.replace((to_image(w, h, data), region, dark)) {
                    let _ = window.drop_image(old);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Pages on dark paper: the dark theme, unless the settings keep pages white.
    pub(super) fn dark_pages(&self, cx: &App) -> bool {
        palette::dark_pages(cx)
    }

    /// Free the page images in the window's texture atlas (when the tab closes).
    pub fn release_images(&mut self, window: &mut Window) {
        self.reordered = None;
        self.picture_history = Default::default();
        self.staged_images.clear();
        for (_, im) in self.images.drain() {
            im.wrap.release(window);
            let _ = window.drop_image(im.img);
        }
        for (_, (_, img)) in self.view_images.drain() {
            let _ = window.drop_image(img);
        }
        if let Some((img, ..)) = self.live.take() {
            let _ = window.drop_image(img);
        }
    }
}

// Cache only the first few saved PDF pages. A slot has a bounded size and
// includes the PDF identity, scale, renderer version and dark-paper colours.
pub(super) fn fingerprint(path: &Path) -> Option<u64> {
    let mut f = fs::File::open(path).ok()?;
    let mut hash = std::hash::DefaultHasher::new();
    let mut buf = [0; 65536];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hash.write(&buf[..n]);
    }
    Some(hash.finish())
}

type PixelsData = (u32, u32, Vec<u8>);
fn raster(
    key: Option<(PathBuf, u64)>,
    page: u32,
    job: &render::Job,
    draw: impl FnOnce() -> PixelsData,
) -> (PixelsData, bool) {
    let Some((pdf, id)) = key.filter(|_| page <= 4) else {
        return (draw(), false);
    };
    let mut h = std::hash::DefaultHasher::new();
    (1u8, id, page, job.scale.to_bits(), job.dark).hash(&mut h);
    let signature = h.finish().to_le_bytes();
    let path = pdf.with_extension(format!("raster-{page}"));
    let w = (job.region[2] * job.scale).ceil() as u32;
    let height = (job.region[3] * job.scale).ceil() as u32;
    let size = w as u64 * height as u64;
    if size == 0 || size > 4_000_000 {
        return (draw(), false);
    }
    if let Ok(mut input) = fs::File::open(&path)
        && input.metadata().is_ok_and(|m| m.len() == 8 + size * 4)
        && {
            let mut key = [0; 8];
            input.read_exact(&mut key).is_ok() && key == signature
        }
    {
        let mut bytes = vec![0; size as usize * 4];
        if input.read_exact(&mut bytes).is_ok() {
            return ((w, height, bytes), true);
        }
    }
    let data = draw();
    if (data.0, data.1) == (w, height) && fingerprint(&pdf) == Some(id) {
        use std::io::Write;
        let tmp = path.with_extension(format!("part-{}-{page}", std::process::id()));
        if let Ok(mut f) = fs::File::create_new(&tmp) {
            if f.write_all(&signature)
                .and_then(|_| f.write_all(&data.2))
                .is_ok()
            {
                drop(f);
                let _ = fs::rename(&tmp, &path);
            }
            let _ = fs::remove_file(tmp);
        }
    }
    (data, false)
}

#[cfg(test)]
mod tests {
    use super::{Doc, SP_PER_BP, fingerprint, fs, raster};
    use crate::ui::settings::AppSettings;
    use crate::{engine, render};
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::sync::{Arc, Mutex};

    /// The figure of a paper drawn anew by a plot script, and the full run after it: rtex, which
    /// has the figure's name and size, says no page changed.
    #[gpui_kit::test]
    fn a_figure_made_anew_shows_after_a_full_run(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-anew-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("main.tex"), "\\begin{document}\n\\end{document}\n").unwrap();
        engine::configure("/nonexistent/rtex", "");
        // that it is not there is told from another thread
        cx.executor().allow_parking();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let resources = Arc::new(Mutex::new(render::Resources::default()));
        resources.lock().unwrap().root = dir.clone();
        let root = dir.clone();
        let (doc, cx) = cx
            .add_window_view(|window, cx| Doc::new(root, "main.tex".into(), resources, window, cx));
        let plot = |grey: u8| {
            let dot = image::RgbImage::from_pixel(8, 8, image::Rgb([grey; 3]));
            dot.save(dir.join("plot.png")).unwrap();
        };
        let mut version = 0;
        // a full run ends; `pages` are those rtex says changed
        let mut run = |cx: &mut VisualTestContext, pages: serde_json::Value| {
            version += 1;
            let msg = engine::Msg::Layout {
                pages: serde_json::from_value(pages).unwrap(),
                pages_total: 2,
                placements: vec![],
                layout_version: version,
                stale_since: None,
                source_revision: version,
            };
            doc.update_in(cx, |d, window, cx| d.on_msg(msg, window, cx));
            cx.run_until_parked();
        };
        // the middle of a page, and its image
        let shown = |cx: &mut VisualTestContext, n: u32| {
            cx.read(|cx| {
                let img = doc.read(cx).images[&n].img.clone();
                let size = img.size(0);
                let at = (size.height.0 / 2 * size.width.0 + size.width.0 / 2) * 4;
                (img.as_bytes(0).unwrap()[at as usize], img)
            })
        };
        let side = 100.0 * SP_PER_BP;
        let page = |n: u32, file: &str| {
            serde_json::json!({"page": n, "dl": {
                "page_width": side, "page_height": side,
                "other": [["i", 1, 0, 0, side, side]],
                "images_info": {"1": {"file": file}},
            }})
        };
        plot(255);
        fs::copy(dir.join("plot.png"), dir.join("other.png")).unwrap();
        run(
            cx,
            serde_json::json!([page(1, "plot.png"), page(2, "other.png")]),
        );
        let other = shown(cx, 2);
        assert_eq!((shown(cx, 1).0, other.0), (255, 255));
        plot(0);
        run(cx, serde_json::json!([]));
        assert_eq!(shown(cx, 1).0, 0, "the old picture");
        // a page whose figure is as it was is not drawn again
        assert!(Arc::ptr_eq(&shown(cx, 2).1, &other.1));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn raster_cache_checks_source_and_scale() {
        let file = std::env::temp_dir().join(format!("rtd-raster-{}.pdf", std::process::id()));
        fs::write(&file, b"test").unwrap();
        let job = render::Job {
            rows: vec![],
            other: None,
            region: [0., 0., 2., 2.],
            scale: 1.,
            pdf: None,
            clear: vec![],
            dark: None,
            other_reflow: vec![],
        };
        let key = || Some((file.clone(), fingerprint(&file).unwrap()));
        let draw = || (2, 2, vec![1; 16]);
        let _ = fs::remove_file(file.with_extension("raster-1"));
        assert!(!raster(key(), 1, &job, draw).1);
        assert!(raster(key(), 1, &job, || panic!()).1);
        fs::write(&file, b"edit").unwrap();
        assert!(!raster(key(), 1, &job, draw).1);
        assert!(!raster(key(), 1, &render::Job { scale: 2., ..job }, draw).1);
        fs::remove_file(file.with_extension("raster-1")).unwrap();
        fs::remove_file(file).unwrap();
    }
}
