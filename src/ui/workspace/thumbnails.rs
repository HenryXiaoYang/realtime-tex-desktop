// Small pictures of the document's pages in the project panel, drawn a few pages at a time.
use super::*;

const GROUP: u32 = 6;
type Page = (u32, Arc<RenderImage>, f32, f32);
#[derive(Default)]
pub(super) struct Panel {
    pub(super) shown: bool,
    first: u32,
    key: Option<(PathBuf, u32, u32)>,
    pages: Vec<Page>,
    task: Option<Task<()>>,
}

fn draw(path: PathBuf, first: u32, last: u32) -> Vec<Page> {
    let Some(pdf) = std::fs::read(path)
        .ok()
        .and_then(|data| hayro::hayro_syntax::Pdf::new(data).ok())
    else {
        return vec![];
    };
    (first..=last)
        .filter_map(|n| {
            let i = (n - 1) as usize;
            let (w, h) = pdf.pages().get(i)?.render_dimensions();
            if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
                return None;
            }
            let scale = (240. / w).min(320. / h);
            let pix = render::draw_page(&pdf, i, (w * scale) as u32, (h * scale) as u32, true)?;
            let (w, h) = (pix.width(), pix.height());
            let mut data = pix.take();
            for p in data.as_chunks_mut::<4>().0 {
                p.swap(0, 2)
            }
            Some((
                n,
                crate::ui::editor::to_image(w, h, data),
                w as f32 / 2.,
                h as f32 / 2.,
            ))
        })
        .collect()
}
impl Workspace {
    pub(super) fn thumbnails(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.thumbs.shown = !self.thumbs.shown || self.search.is_some() || !self.fit.left;
        if self.search.is_some() {
            self.close_search(w, cx)
        }
        self.sidebar = true;
        if !self.fit.left {
            self.fit.left_anyway = true;
        }
        self.thumbs.first = 0;
        cx.notify();
    }
    pub(super) fn render_thumbnails(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let show = self.thumbs.shown && self.search.is_none() && self.fit.left;
        let doc = self.doc().filter(|_| show).map(|d| d.read(cx));
        let (current, total) = doc.map_or((0, 0), Doc::status_position);
        let file = doc.and_then(Doc::thumbnail_pdf);
        let panel = &mut self.thumbs;
        if panel.first == 0
            || panel.first > total
            || panel
                .key
                .as_ref()
                .is_some_and(|(path, _, _)| file.as_ref() != Some(path))
        {
            panel.first = 1 + current.saturating_sub(1) / GROUP * GROUP;
        }
        let first = panel.first;
        let last = (first + GROUP - 1).min(total);
        let key = file.map(|p| (p, first, last));
        if panel.key != key {
            panel.task = None;
            panel.key = key.clone();
            for (_, img, _, _) in panel.pages.drain(..) {
                let _ = w.drop_image(img);
            }
            if let Some((path, _, _)) = key.clone() {
                let task = cx
                    .background_executor()
                    .spawn(async move { draw(path, first, last) });
                panel.task = Some(cx.spawn(async move |this, cx| {
                    let pages = task.await;
                    let _ = this.update(cx, |this, cx| {
                        if this.thumbs.key == key {
                            this.thumbs.pages = pages;
                            this.thumbs.task = None;
                            cx.notify();
                        }
                    });
                }));
            }
        }
        if !show {
            return None;
        }
        let theme = cx.theme().clone();
        let mut list = div()
            .id(("page-list", first as usize))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .items_center();
        if total == 0 {
            list = list.child("No pages available")
        }
        for n in first..=last {
            let page = panel.pages.iter().find(|(i, ..)| *i == n);
            let button = div()
                .id(("thumbnail", n as usize))
                .role(Role::Button)
                .aria_label(format!("Go to page {n}"))
                .cursor_pointer()
                .flex_none()
                .p_1p5()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .rounded(px(12.0))
                .border_1()
                .border_color(if n == current {
                    theme.ring
                } else {
                    theme.border
                })
                .hover(|s| s.bg(theme.sidebar_accent))
                .when_some(page, |d, (_, image, w, h)| {
                    d.child(img(image.clone()).w(px(*w)).h(px(*h)))
                })
                .child(format!("Page {n}"))
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.remember(cx);
                    this.with_doc(cx, |d, cx| d.visit_page(n, w, cx));
                    this.take_keys(w, cx);
                }));
            list = list.child(button);
        }
        Some(
            div()
                .size_full()
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .text_xs()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(format!("Pages · {total}"))
                        .child(
                            Button::new("back-files")
                                .ghost()
                                .xsmall()
                                .text_xs()
                                .label("Files")
                                .on_click(cx.listener(|this, _, w, cx| this.thumbnails(w, cx))),
                        ),
                )
                .when(panel.task.is_some(), |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_color(theme.muted_foreground)
                            .child(
                                crate::ui::controls::waiting("rendering")
                                    .size(px(12.0))
                                    .text_color(theme.muted_foreground),
                            )
                            .child("Rendering previews…"),
                    )
                })
                .child(list)
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(
                            Button::new("prev-pages")
                                .xsmall()
                                .text_xs()
                                .label("Previous")
                                .disabled(first <= 1)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.thumbs.first = first.saturating_sub(GROUP).max(1);
                                    cx.notify()
                                })),
                        )
                        .child(
                            Button::new("next-pages")
                                .xsmall()
                                .text_xs()
                                .label("Next")
                                .disabled(last >= total)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.thumbs.first = last + 1;
                                    cx.notify()
                                })),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::search::tests::{project, untouched};
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn thumbnail_sidebar_draws_one_group_and_returns_to_files(cx: &mut TestAppContext) {
        let dir = project(
            "thumbs",
            &[("sample.pdf", &crate::ui::editor::blank_pdf(9))],
        );
        let (ws, cx) = untouched(&dir, Some("sample.pdf"), cx);
        ws.update_in(cx, |ws, w, cx| ws.thumbnails(w, cx));
        cx.run_until_parked();
        cx.read(|cx| {
            let panel = &ws.read(cx).thumbs;
            assert_eq!(panel.pages.len(), 6);
            assert_eq!(panel.pages[0].0, 1);
        });
        ws.update_in(cx, |ws, w, cx| ws.thumbnails(w, cx));
        cx.run_until_parked();
        assert!(cx.read(|cx| ws.read(cx).thumbs.pages.is_empty()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
