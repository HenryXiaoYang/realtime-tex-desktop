// Files shown outside the TeX page editor.
mod css;
mod html;
use super::*;
use gpui_kit::component::text::{TextView, TextViewState};

pub(super) enum Preview {
    // Keep the selectable, virtualized rich-text view for plain documents.
    Plain(Entity<TextViewState>),
    Styled(Entity<html::Page>),
}

pub(super) enum Contents {
    Text(String),
    Viewer,
    Unsupported,
}

impl Contents {
    /// Read text once, keeping binary files out of the editor, its disk watcher and recovery.
    pub(super) fn read(root: &Path, path: &str) -> std::io::Result<Self> {
        if viewer::can_view(path) {
            return Ok(Self::Viewer);
        }
        let file = root.join(path);
        const BINARY: &[&str] = &[
            "gif", "eps", "svg", "zip", "gz", "synctex", "doc", "docx", "xls", "xlsx", "ppt",
            "pptx", "odt", "ods", "odp", "bin",
        ];
        if file
            .extension()
            .is_some_and(|ext| BINARY.iter().any(|b| ext.eq_ignore_ascii_case(b)))
        {
            std::fs::metadata(&file)?;
            return Ok(Self::Unsupported);
        }
        let bytes = std::fs::read(file)?;
        if !path.ends_with(".tex") && bytes.contains(&0) {
            return Ok(Self::Unsupported);
        }
        String::from_utf8(bytes)
            .map(Self::Text)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

pub(super) fn is_html(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
}

/// A preview must not fetch remote resources or follow links out of the project,
/// including through symlinks. Use the toolkit's decoder for embedded images.
fn html_image(root: &Path, folder: &Path, uri: &SharedUri) -> ImageSource {
    if uri.starts_with("data:image/") {
        return uri.clone().into();
    }
    if let Some(file) = html::local_file(root, folder, uri.as_str()) {
        return file.into();
    }
    ImageSource::Custom(Arc::new(|_, _| None))
}

/// The widest and highest image a window can show.
const TEXTURE: f32 = 16384.0;

impl Doc {
    pub(super) fn is_html(&self) -> bool {
        is_html(&self.path) && self.has_text()
    }

    pub fn has_modes(&self) -> bool {
        self.tex || self.is_html()
    }

    pub(super) fn render_html(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let preview = self.html_preview.get_or_insert_with(|| {
            if html::needs_layout(&self.source) {
                let root = self.root.clone();
                let path = root.join(&self.path);
                let source = self.source.clone();
                Preview::Styled(cx.new(|cx| html::Page::new(source, root, path, cx)))
            } else {
                Preview::Plain(cx.new(|cx| TextViewState::html(&self.source, cx)))
            }
        });
        let content = match preview {
            Preview::Styled(page) => page
                .clone()
                .cached(StyleRefinement::default().size_full())
                .into_any_element(),
            Preview::Plain(state) => {
                let root = self
                    .root
                    .canonicalize()
                    .unwrap_or_else(|_| self.root.clone());
                let folder = self
                    .root
                    .join(&self.path)
                    .parent()
                    .unwrap_or(&self.root)
                    .to_owned();
                div()
                    .p_6()
                    .child(
                        TextView::new(state)
                            .stream_fade(false)
                            .link(|_, _| None)
                            .image_source(move |uri| html_image(&root, &folder, uri)),
                    )
                    .into_any_element()
            }
        };
        let theme = cx.theme();
        div()
            .id("html-preview")
            .debug_selector(|| "html-preview".into())
            .track_focus(&self.focus)
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .when(matches!(preview, Preview::Plain(_)), |d| {
                d.overflow_scroll()
            })
            .child(content)
            .into_any_element()
    }

    pub(super) fn render_unsupported(&self, cx: &App) -> AnyElement {
        let theme = cx.theme();
        div()
            .debug_selector(|| "unsupported-file".into())
            .size_full()
            .bg(theme.background)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p_6()
            .gap_2()
            .text_center()
            .text_color(theme.foreground)
            .child(
                Icon::default()
                    .path("icons/file.svg")
                    .size(px(48.))
                    .text_color(theme.muted_foreground),
            )
            .child(
                div()
                    .w_full()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.name().to_owned()),
            )
            .child(
                div()
                    .w_full()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(self.root.join(&self.path).display().to_string()),
            )
            .child(div().mt_2().text_sm().child("File Not Supported"))
            .into_any_element()
    }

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
        let (file, pdf, pdf_doc, pages) = (v.file.clone(), v.pdf, v.doc.clone(), v.pages.clone());
        let scale = self.zoom * window.scale_factor();
        let settling = self.settling.is_some();
        let mut y = PAGES_TOP;
        for (ix, &(w, h)) in pages.iter().enumerate() {
            let (near, kept) = self.near_view(y, h * self.zoom);
            y += h * self.zoom + PAGE_GAP;
            // an image has no more to show than its own pixels, which the window enlarges
            let most = if pdf { scale } else { scale.min(1.0) };
            let scale = most.min(TEXTURE / w.max(h));
            let key = (scale * 1000.0) as u64;
            // as `ensure_images` does for the typeset pages
            if settling
                && (!near
                    || self.view_images.contains_key(&ix)
                    || self.inflight.iter().any(|job| job.2.0 == ix as u32))
            {
                continue;
            }
            if !kept && let Some((_, old)) = self.view_images.remove(&ix) {
                let _ = window.drop_image(old);
            }
            let stale = self.view_images.get(&ix).is_none_or(|(k, _)| *k != key);
            let id = (u32::MAX, key, (ix as u32, None));
            if !near || !stale || self.inflight.contains(&id) || self.inflight.len() >= 4 {
                continue;
            }
            self.inflight.insert(id);
            let (file, pdf_doc, pw, ph) = (
                file.clone(),
                pdf_doc.clone(),
                (w * scale) as u32,
                (h * scale) as u32,
            );
            let task = cx.background_executor().spawn(async move {
                viewer::raster(&file, pdf, pdf_doc.as_deref(), ix, pw.max(1), ph.max(1))
            });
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
        let theme = cx.theme().clone();
        let zoom = self.zoom;
        let pages = pages.into_iter().enumerate().map(|(ix, (w, h))| {
            let (w, h) = (w * zoom, h * zoom);
            div()
                .relative()
                .flex_none()
                .w(px(w))
                .h(px(h))
                .bg(palette::paper(false))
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
                    .py(px(PAGES_TOP))
                    .px_8()
                    .min_w(px(self.column_min_width()))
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
pub(super) mod tests {
    use super::{Contents, Doc, PAGE_GAP, PAGES_TOP, html_image, is_html};
    use crate::ui::settings::AppSettings;
    use gpui_kit::{
        Entity, ImageSource, Resource, TestAppContext, VisualTestContext, point, px, size,
    };
    use std::time::Duration;

    #[test]
    fn file_view_distinguishes_binary_files_from_text_in_another_encoding() {
        let dir = std::env::temp_dir().join(format!("rtd-encoding-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |name: &str, bytes: &[u8]| {
            std::fs::write(dir.join(name), bytes).unwrap();
            Contents::read(&dir, name)
        };
        for (name, bytes) in [
            ("gbk.tex", &b"\xc4\xe3"[..]),
            ("notes.txt", &b"caf\xe9"[..]),
        ] {
            let Err(e) = read(name, bytes) else {
                panic!("expected encoding error")
            };
            assert!(crate::ui::plain_error(&e).contains("not UTF-8"));
        }
        assert!(matches!(
            read("data.unknown", b"\0\xff\x01"),
            Ok(Contents::Unsupported)
        ));
        assert!(matches!(read("notes.DOCX", b""), Ok(Contents::Unsupported)));
        assert!(matches!(
            read("fine.tex", "é".as_bytes()),
            Ok(Contents::Text(_))
        ));
        assert!(matches!(read("figure.PNG", b"\0"), Ok(Contents::Viewer)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn html_images_are_relative_to_the_page_and_stay_in_the_project() {
        let root = std::env::temp_dir().join(format!("rtd-html-images-{}", std::process::id()));
        let folder = root.join("pages");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(root.join("logo.png"), b"").unwrap();
        let root = root.canonicalize().unwrap();
        let resolve = |url: &str| html_image(&root, &folder, &url.into());
        assert!(matches!(
            resolve("../logo.png"),
            ImageSource::Resource(Resource::Path(_))
        ));
        assert!(matches!(
            resolve("/logo.png"),
            ImageSource::Resource(Resource::Path(_))
        ));
        for url in [
            "https://example.org/logo.png",
            "file:///logo.png",
            "../../outside.png",
            "//example.org/logo.png",
            "%2e%2e/%2e%2e/outside.png",
        ] {
            assert!(matches!(resolve(url), ImageSource::Custom(_)));
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[gpui_kit::test]
    fn html_view_renders_the_current_source_without_saving(cx: &mut TestAppContext) {
        assert!(is_html("page.HTML") && is_html("index.htm") && !is_html("page.html.txt"));
        let dir = std::env::temp_dir().join(format!("rtd-html-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let original = "<h1>First &amp; second</h1><script>hidden()</script>";
        std::fs::write(dir.join("page.HTML"), original).unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|window, cx| {
            Doc::new(
                dir.clone(),
                "page.HTML".into(),
                Default::default(),
                window,
                cx,
            )
        });
        let rendered = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.read(|cx| {
                let Some(super::Preview::Plain(state)) = &doc.read(cx).html_preview else {
                    panic!("expected the rich-text preview")
                };
                state.read(cx).rendered_text().as_str().to_owned()
            })
        };
        assert_eq!(rendered(cx).trim(), "First & second");
        doc.update_in(cx, |d, w, c| {
            d.set_source_mode(true, w, c);
            assert!(d.source_mode);
            d.code
                .update(c, |s, c| s.replace_all("<p>Edited</p>", w, c));
        });
        cx.run_until_parked();
        doc.update_in(cx, |d, w, c| {
            assert!(d.dirty);
            d.set_source_mode(false, w, c);
        });
        assert_eq!(rendered(cx).trim(), "Edited");
        assert_eq!(
            std::fs::read_to_string(dir.join("page.HTML")).unwrap(),
            original
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn validates_export_structure() {
        use crate::render::viewer::validate_export;
        assert_eq!(validate_export(blank_pdf(3)), Ok(3));
        assert!(validate_export(blank_pdf(0)).is_err());
        let mut partial = blank_pdf(1);
        partial.truncate(partial.len() - 5);
        assert!(validate_export(partial).is_err());
    }

    /// A PDF of `n` blank letter pages.
    pub(crate) fn blank_pdf(n: usize) -> Vec<u8> {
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

    /// A PDF of `n` blank pages, open in a 1000 × 800 window.
    fn open_pdf<'a>(
        cx: &'a mut TestAppContext,
        name: &str,
        n: usize,
    ) -> (Entity<Doc>, &'a mut VisualTestContext) {
        let dir = std::env::temp_dir().join(format!("rtd-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("long.pdf"), blank_pdf(n)).unwrap();
        open_file(cx, dir, "long.pdf")
    }

    fn open_file<'a>(
        cx: &'a mut TestAppContext,
        dir: std::path::PathBuf,
        name: &str,
    ) -> (Entity<Doc>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|window, cx| {
            Doc::new(dir, name.into(), Default::default(), window, cx)
        });
        cx.simulate_resize(size(px(1000.0), px(800.0)));
        (doc, cx)
    }

    #[gpui_kit::test]
    fn an_image_is_never_drawn_above_its_own_pixels(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-photo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("one.pdf"), blank_pdf(1)).unwrap();
        for (name, w, h) in [("photo.png", 600, 400), ("strip.png", 20000, 10)] {
            let photo = image::GrayImage::from_fn(w, h, |x, _| image::Luma([(x % 251) as u8]));
            photo.save(dir.join(name)).unwrap();
        }
        // the size of what the window is given at each zoom
        let mut drawn = |name: &str, zooms: &[f32]| {
            let (doc, cx) = open_file(cx, dir.clone(), name);
            let mut sizes = vec![];
            for &zoom in zooms {
                doc.update_in(cx, |d, window, cx| d.set_zoom(zoom, None, window, cx));
                std::thread::sleep(Duration::from_millis(160));
                cx.executor().advance_clock(Duration::from_millis(300));
                cx.run_until_parked();
                let img = cx.read(|cx| doc.read(cx).view_images[&0].1.clone());
                let size = img.size(0);
                sizes.push((size.width.0, size.height.0));
            }
            sizes
        };
        // (the window has 2 device pixels a point)
        let photo = drawn("photo.png", &[1.0, 4.0, 0.25]);
        assert_eq!(photo, [(600, 400), (600, 400), (300, 200)]);
        assert_eq!(
            drawn("strip.png", &[1.0]),
            [(16384, 8)],
            "as wide as a texture can be"
        );
        // a PDF is drawn anew at each zoom, and stays sharp
        assert_eq!(drawn("one.pdf", &[1.0, 4.0]), [(1224, 1584), (4896, 6336)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn a_pinch_on_an_opened_pdf_holds_the_spot_and_shows_no_blank_page(cx: &mut TestAppContext) {
        let (doc, cx) = open_pdf(cx, "pinched-pdf", 40);
        doc.update_in(cx, |d, window, cx| d.set_zoom(4.0, None, window, cx));
        cx.run_until_parked();
        doc.update(cx, |d, cx| {
            let top = PAGES_TOP + 20.0 * (792.0 * d.zoom + PAGE_GAP);
            d.scroll.set_offset(point(px(0.0), px(-(top + 1200.0))));
            cx.notify();
        });
        cx.executor().advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
        let drawn = |cx: &mut VisualTestContext, ix: usize| {
            cx.read(|cx| doc.read(cx).view_images.contains_key(&ix))
        };
        // the page above is out of sight until the pinch
        assert!(drawn(cx, 20) && !drawn(cx, 19));
        // where the middle of the 21st page is on screen, by the height the layout gave the column
        let spot = |cx: &mut VisualTestContext| {
            cx.read(|cx| {
                let s = &doc.read(cx).scroll;
                let column = f32::from(s.max_offset().y + s.bounds().size.height);
                let page = (column - 2.0 * PAGES_TOP - 39.0 * PAGE_GAP) / 40.0;
                let middle = PAGES_TOP + 20.0 * (page + PAGE_GAP) + page / 2.0;
                f32::from(s.bounds().top() + s.offset().y) + middle
            })
        };
        // the column is as wide as its pages and the space beside them
        let sideways = cx.read(|cx| doc.read(cx).scroll.max_offset().x);
        assert_eq!(sideways, px(4.0 * 612.0 + 64.0 - 1000.0));
        let at = spot(cx);
        for _ in 0..30 {
            // two frames before any page is done
            for _ in 0..2 {
                doc.update_in(cx, |d, window, cx| {
                    d.set_zoom(d.zoom * 0.962, Some(point(px(500.0), px(at))), window, cx)
                });
            }
            let mut jobs: Vec<u32> =
                cx.read(|cx| doc.read(cx).inflight.iter().map(|job| job.2.0).collect());
            jobs.sort();
            assert!(
                jobs.is_sorted_by(|a, b| a < b),
                "two jobs for a page: {jobs:?}"
            );
            cx.run_until_parked();
            let off = spot(cx) - at;
            assert!(off.abs() <= 1.0, "off by {off} px");
        }
        assert!(drawn(cx, 19), "blank during the pinch");
    }

    #[gpui_kit::test]
    fn fit_width_fits_an_opened_pdf_when_asked(cx: &mut TestAppContext) {
        let (doc, cx) = open_pdf(cx, "fitted-pdf", 3);
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| doc.read(cx).zoom), 1.0);
        doc.update_in(cx, |d, window, cx| d.fit_width(window, cx));
        assert_eq!(
            cx.read(|cx| doc.read(cx).zoom),
            (1000.0 - 2.0 * PAGE_GAP) / 612.0
        );
    }

    #[gpui_kit::test]
    fn a_long_pdf_keeps_only_the_pages_near_the_view(cx: &mut TestAppContext) {
        let (doc, cx) = open_pdf(cx, "long-pdf", 60);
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
        doc.update_in(cx, |d, w, cx| d.visit_page(23, w, cx));
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| doc.read(cx).status_position()), (23, 60));
        doc.update_in(cx, |d, w, cx| d.visit_page(1, w, cx));
        assert_eq!(top.first(), Some(&0), "{top:?}");
        assert!(top.len() < 10, "{top:?}");
        doc.update(cx, |d, _| {
            let end = PAGES_TOP + 60.0 * (792.0 * d.zoom + PAGE_GAP);
            d.scroll.set_offset(point(px(0.0), px(-(end - 800.0))));
        });
        let bottom = held(cx);
        assert_eq!(bottom.last(), Some(&59), "{bottom:?}");
        assert!(bottom.len() < 10 && !bottom.contains(&0), "{bottom:?}");
    }
}
