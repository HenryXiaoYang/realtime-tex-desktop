// Files that are not TeX source: a PDF or an image, shown page by page.
use super::*;

/// Above the first page.
const VIEW_TOP: f32 = 24.0;

impl Doc {
    /// A PDF's pages or an image, one under the other, at the zoom; each page near the view is
    /// rasterized in the background at the screen's resolution, the old image stretched
    /// meanwhile.
    pub(super) fn render_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(v) = self.view.as_ref() else {
            return div().into_any_element();
        };
        let (file, pdf, pages) = (v.file.clone(), v.pdf, v.pages.clone());
        let scale = self.zoom * window.scale_factor();
        let key = (scale * 1000.0) as u64;
        // after a pinch has paused, like the typeset pages
        let settled = self.zoomed_at.elapsed() > Duration::from_millis(150);
        let mut y = VIEW_TOP;
        for (ix, &(w, h)) in pages.iter().enumerate() {
            let (near, kept) = self.near_view(y, h * self.zoom);
            y += h * self.zoom + PAGE_GAP;
            if !kept && let Some((_, old)) = self.view_images.remove(&ix) {
                let _ = window.drop_image(old);
            }
            let stale = self.view_images.get(&ix).is_none_or(|(k, _)| *k != key);
            let id = (u32::MAX, key, (ix as u32, None));
            if !near || !stale || !settled || self.inflight.contains(&id) {
                continue;
            }
            self.inflight.insert(id);
            let (file, pw, ph) = (file.clone(), (w * scale) as u32, (h * scale) as u32);
            let task = cx
                .background_executor()
                .spawn(async move { viewer::raster(&file, pdf, ix, pw.max(1), ph.max(1)) });
            cx.spawn_in(window, async move |this, cx| {
                let out = task.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.inflight.remove(&id);
                    if let Some((w, h, data)) = out
                        && let Some((_, old)) =
                            this.view_images.insert(ix, (key, to_image(w, h, data)))
                    {
                        let _ = window.drop_image(old);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        if !settled {
            // check again once the pinch pauses
            let wait = cx.background_executor().timer(Duration::from_millis(160));
            cx.spawn(async move |this, cx| {
                wait.await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        let theme = cx.theme().clone();
        let zoom = self.zoom;
        let pages = pages.into_iter().enumerate().map(|(ix, (w, h))| {
            let (w, h) = (w * zoom, h * zoom);
            div()
                .relative()
                .flex_none()
                .w(px(w))
                .h(px(h))
                .bg(palette::paper(false, cx))
                .shadow_md()
                .children(
                    self.view_images
                        .get(&ix)
                        .map(|(_, i)| img(i.clone()).size_full()),
                )
        });
        let view = div()
            .id("viewer")
            .size_full()
            .bg(palette::desk(&theme))
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .when(AppSettings::get(cx).pinch_zoom, |v| {
                v.on_pinch(cx.listener(|this, ev: &PinchEvent, window, cx| {
                    this.set_zoom(this.zoom * (1.0 + ev.delta), Some(ev.position), window, cx)
                }))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(PAGE_GAP))
                    .py(px(VIEW_TOP))
                    .px_8()
                    .children(pages),
            );
        div()
            .relative()
            .size_full()
            .child(view)
            .child(
                div().absolute().inset_0().child(
                    Scrollbar::new(&self.scroll)
                        .axis(ScrollbarAxis::Both)
                        .viewport_from_layout()
                        .mode(ScrollbarMode::Always),
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Doc, PAGE_GAP, VIEW_TOP};
    use crate::ui::settings::AppSettings;
    use gpui_kit::{TestAppContext, VisualTestContext, point, px, size};
    use std::time::Duration;

    /// A PDF of `n` blank letter pages.
    fn blank_pdf(n: usize) -> Vec<u8> {
        let kids: String = (0..n).map(|i| format!("{} 0 R ", i + 3)).collect();
        let mut objs = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!("<< /Type /Pages /Kids [{kids}] /Count {n} >>"),
        ];
        objs.extend(
            (0..n).map(|_| "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>".to_string()),
        );
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut at = vec![];
        for (i, o) in objs.iter().enumerate() {
            at.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
        for a in at {
            out.extend(format!("{a:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objs.len() + 1
            )
            .bytes(),
        );
        out
    }

    #[gpui_kit::test]
    fn a_long_pdf_keeps_only_the_pages_near_the_view(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-long-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("long.pdf"), blank_pdf(60)).unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|window, cx| {
            Doc::new(dir, "long.pdf".into(), Default::default(), window, cx)
        });
        cx.simulate_resize(size(px(1000.0), px(800.0)));
        // rasterizing waits as after a pinch
        std::thread::sleep(Duration::from_millis(200));
        let held = |cx: &mut VisualTestContext| {
            doc.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
            let mut pages: Vec<usize> =
                cx.read(|cx| doc.read(cx).view_images.keys().copied().collect());
            pages.sort();
            pages
        };
        let top = held(cx);
        assert_eq!(top.first(), Some(&0), "{top:?}");
        assert!(top.len() < 10, "{top:?}");
        doc.update(cx, |d, _| {
            let end = VIEW_TOP + 60.0 * (792.0 * d.zoom + PAGE_GAP);
            d.scroll.set_offset(point(px(0.0), px(-(end - 800.0))));
        });
        let bottom = held(cx);
        assert_eq!(bottom.last(), Some(&59), "{bottom:?}");
        assert!(bottom.len() < 10 && !bottom.contains(&0), "{bottom:?}");
    }
}
