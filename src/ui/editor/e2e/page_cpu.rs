//! CPU replay of the GPUI primitives used for page compositing. This is a test
//! backend, not a window renderer: it checks page pixels, clips and overlays,
//! not platform chrome, shadows, antialiasing or presentation timing.
use gpui_kit::*;
use image::RgbaImage;
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{Arc, Mutex},
};

#[derive(Default)]
pub(super) struct Pages(Arc<Atlas>);

pub(super) fn context() -> HeadlessAppContext {
    HeadlessAppContext::with_platform(
        Arc::new(NoopTextSystem::new()),
        Arc::new(gpui_kit::assets::AllAssets),
        || Ok(Some(Box::new(Pages::default()))),
    )
}

// Also run on the normal OS matrix, without a display, rtex or TeX installed.
#[::core::prelude::v1::test]
fn cpu_page_crop_respects_source_and_clip() {
    struct Crop;
    impl Render for Crop {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            canvas(
                |_, _, _| {},
                |bounds, _, w, _| {
                    let pixels = super::super::to_image(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]);
                    w.paint_quad(fill(bounds, rgb(0xffffff)));
                    let crop = Bounds::new(point(px(4.), px(0.)), size(px(4.), px(4.)));
                    w.paint_image(crop, bounds, Default::default(), pixels, 0, false)
                        .unwrap();
                },
            )
            .size_full()
        }
    }
    let mut cx = context();
    let win = cx
        .open_window(size(px(8.), px(4.)), |_, cx| cx.new(|_| Crop))
        .unwrap()
        .into();
    for scale in [1, 2] {
        cx.simulate_window_scale_factor_change(win, scale as f32);
        cx.update_window(win, |_, w, c| w.draw(c).clear(c)).unwrap();
        let frame = cx.capture_screenshot(win).unwrap();
        assert_eq!(frame.dimensions(), (8 * scale, 4 * scale));
        for (x, _, pixel) in frame.enumerate_pixels() {
            let expected = if x < 4 * scale {
                [255; 4]
            } else {
                [255, 0, 0, 255]
            };
            assert_eq!(pixel.0, expected, "scale {scale}, column {x}");
        }
    }
}

// GPUI's headless atlas assigns one texture per tile but discards the pixels.
// Keep only the page images, with the very same IDs used in the draw list.
#[derive(Default)]
struct Atlas {
    ids: HeadlessAtlas,
    images: Mutex<HashMap<AtlasTextureId, (AtlasKey, RgbaImage)>>,
}
impl PlatformAtlas for Atlas {
    fn get_or_insert_with<'a>(
        &self,
        key: AtlasKey,
        build: &mut dyn FnMut() -> anyhow::Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
    ) -> anyhow::Result<Option<AtlasTile>> {
        if !matches!(key, AtlasKey::Image(_)) {
            return self.ids.get_or_insert_with(key, build);
        }
        let mut pixels = None;
        let tile = self.ids.get_or_insert_with(key.clone(), &mut || {
            let data = build()?;
            if let Some((size, bytes)) = &data {
                let mut rgba = bytes.to_vec();
                for px in rgba.chunks_exact_mut(4) {
                    px.swap(0, 2);
                }
                pixels = RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, rgba);
            }
            Ok(data)
        })?;
        if let (Some(t), Some(img)) = (&tile, pixels) {
            self.images.lock().unwrap().insert(t.texture_id, (key, img));
        }
        Ok(tile)
    }
    fn remove(&self, key: &AtlasKey) {
        self.ids.remove(key);
        self.images.lock().unwrap().retain(|_, (k, _)| k != key);
    }
    fn remove_where(&self, predicate: &mut dyn FnMut(&AtlasKey) -> bool) {
        self.ids.remove_where(predicate);
        self.images
            .lock()
            .unwrap()
            .retain(|_, (k, _)| self.ids.contains(k));
    }
    fn contains(&self, key: &AtlasKey) -> bool {
        self.ids.contains(key)
    }
    fn texture_bytes(&self, id: AtlasTextureId) -> usize {
        self.ids.texture_bytes(id)
    }
    fn take_glyphs_invalidated(&self) -> bool {
        self.ids.take_glyphs_invalidated()
    }
}

impl PlatformHeadlessRenderer for Pages {
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.0.clone()
    }
    // Only requested captures need to materialize the frame.
    fn render_scene(&mut self, _: &Scene, _: Size<DevicePixels>) -> anyhow::Result<()> {
        Ok(())
    }
    fn render_scene_to_image(
        &mut self,
        scene: &Scene,
        size: Size<DevicePixels>,
    ) -> anyhow::Result<RgbaImage> {
        let (w, h) = (size.width.0 as u32, size.height.0 as u32);
        let mut frame = RgbaImage::new(w, h);
        let (pixels, _) = frame.as_chunks_mut::<4>();
        let images = self.0.images.lock().unwrap();
        let span = |y: u32, xs: &std::ops::Range<u32>| {
            let row = y as usize * w as usize;
            row + xs.start as usize..row + xs.end as usize
        };
        let clip = |b: Bounds<ScaledPixels>, m: ContentMask<ScaledPixels>| {
            let r = b.intersect(&m.bounds);
            let x = |v: ScaledPixels| (v.0.round() as u32).min(w);
            let y = |v: ScaledPixels| (v.0.round() as u32).min(h);
            (x(r.left())..x(r.right()), y(r.top())..y(r.bottom()))
        };
        for batch in scene.batches() {
            match batch {
                PrimitiveBatch::Quads(range) => {
                    for q in &scene.quads[range] {
                        let Some(color) = q.background.as_solid().filter(|c| c.a == 1.) else {
                            continue;
                        };
                        let c = color.to_rgb();
                        let pixel = [
                            (255. * c.r) as u8,
                            (255. * c.g) as u8,
                            (255. * c.b) as u8,
                            255,
                        ];
                        let (xs, ys) = clip(q.bounds, q.content_mask);
                        if !xs.is_empty() {
                            for y in ys {
                                pixels[span(y, &xs)].fill(pixel);
                            }
                        }
                    }
                }
                PrimitiveBatch::PolychromeSprites { texture_id, range } => {
                    let Some((_, src)) = images.get(&texture_id) else {
                        continue;
                    };
                    for s in &scene.polychrome_sprites[range] {
                        let (xs, ys) = clip(s.bounds, s.content_mask);
                        let tile = s.tile.bounds;
                        let source = |p: u32,
                                      origin: ScaledPixels,
                                      length: ScaledPixels,
                                      start: DevicePixels,
                                      count: DevicePixels| {
                            let t = (p as f32 + 0.5 - origin.0) / length.0;
                            start.0 as u32
                                + ((t * count.0 as f32) as u32)
                                    .min(count.0.saturating_sub(1) as u32)
                        };
                        if xs.is_empty()
                            || ys.is_empty()
                            || tile.size.width.0 <= 0
                            || tile.size.height.0 <= 0
                        {
                            continue;
                        }
                        let (texels, _) = src.as_raw().as_chunks::<4>();
                        let stride = src.width() as usize;
                        let columns: Vec<_> = xs
                            .clone()
                            .map(|x| {
                                source(
                                    x,
                                    s.bounds.left(),
                                    s.bounds.size.width,
                                    tile.left(),
                                    tile.size.width,
                                ) as usize
                            })
                            .collect();
                        let copy_row =
                            s.opacity == 1. && columns.windows(2).all(|p| p[1] == p[0] + 1);
                        for y in ys {
                            let sy = source(
                                y,
                                s.bounds.top(),
                                s.bounds.size.height,
                                tile.top(),
                                tile.size.height,
                            ) as usize;
                            let row = &texels[sy * stride..][..stride];
                            let dest = &mut pixels[span(y, &xs)];
                            if copy_row {
                                dest.copy_from_slice(&row[columns[0]..][..columns.len()]);
                            } else {
                                for (dst, &sx) in dest.iter_mut().zip(&columns) {
                                    let mut pixel = row[sx];
                                    if s.opacity < 1. {
                                        for k in 0..3 {
                                            pixel[k] = (pixel[k] as f32 * s.opacity
                                                + dst[k] as f32 * (1. - s.opacity))
                                                as u8;
                                        }
                                    }
                                    *dst = pixel;
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(frame)
    }
}
