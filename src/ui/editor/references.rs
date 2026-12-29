// Visual-mode references. A macro's printed glyphs have no editable source
// bytes. Only follow an unambiguous reference between the surrounding text.
use super::*;
use document::insert;

/// To go to a place in a file of the project.
#[derive(Clone, Debug, PartialEq)]
pub struct Follow {
    pub file: String,
    pub at: usize,
    /// How far down the view it stays, in px.
    pub down: Option<f32>,
}
impl EventEmitter<Follow> for Doc {}

struct Target {
    file: String,
    at: usize,
    title: String,
}
pub(super) struct Preview {
    key: String,
    origin: u32,
    target: Option<Target>,
    pending: bool,
    follow: bool,
    _task: Task<()>,
}

fn reference(src: &str) -> Option<String> {
    let mut keys = src.match_indices('\\').filter_map(|(i, _)| {
        let cmd = src[i + 1..].split_once('{')?;
        if !matches!(
            cmd.0.trim_end_matches('*'),
            "ref" | "eqref" | "pageref" | "autoref" | "cref" | "Cref" | "nameref"
        ) {
            return None;
        }
        let key = cmd.1.split_once('}')?.0.trim();
        (!key.is_empty() && !key.contains([',', '{', '\\'])).then_some(key)
    });
    let first = keys.next()?;
    keys.next().is_none().then(|| first.to_string())
}

fn target(file: String, text: &str, key: &str) -> Option<Target> {
    let (at, label) = insert::label_at_key(text, key)?;
    let title = if label.title.is_empty() {
        label.kind.into()
    } else {
        format!("{} · {}", label.kind, label.title)
    };
    Some(Target { file, at, title })
}

impl Doc {
    fn reference_under(&self, n: u32, pos: Point<Pixels>) -> Option<String> {
        let (x, y, Some(bi)) = self.hit(n, pos)? else {
            return None;
        };
        let b = &self.blocks[bi];
        if !self.source.get(b.range.clone())?.contains("ref") {
            return None;
        }
        let map = self.map_of(bi, n)?;
        let i = map.chars.iter().position(|c| {
            let [left, base, width, size] = c.bbox;
            c.glyph
                && c.src.is_none()
                && x >= left
                && x <= left + width
                && y >= base - size
                && y <= base + size * 0.25
        })?;
        // Spaces on either side of a macro may align to the same source
        // space. Use actual glyphs to bound its source.
        let start = map.chars[..i]
            .iter()
            .rev()
            .filter(|c| c.glyph && !c.ch.is_whitespace())
            .find_map(|c| c.src.as_ref().map(|r| r.end))
            .unwrap_or(b.range.start);
        let end = map.chars[i + 1..]
            .iter()
            .filter(|c| c.glyph && !c.ch.is_whitespace())
            .find_map(|c| c.src.as_ref().map(|r| r.start))
            .unwrap_or(b.range.end);
        reference(self.source.get(start..end)?)
    }
    pub(super) fn point_reference(
        &mut self,
        n: u32,
        pos: Point<Pixels>,
        follow: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(key) = self.reference_under(n, pos) else {
            self.clear_reference(n, cx);
            return false;
        };
        if let Some(p) = &mut self.reference
            && p.key == key
            && p.origin == n
        {
            if follow {
                p.follow = true;
                self.follow_ready(cx);
            }
            return true;
        }
        let files = self.files(cx);
        let wanted = key.clone();
        let task = cx.spawn(async move |this, cx| {
            if !follow {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(220))
                    .await;
            }
            let result = cx
                .background_executor()
                .spawn(async move {
                    target(files.path.clone(), &files.source, &wanted).or_else(|| {
                        let root = files.root.canonicalize().ok()?;
                        files.tree().into_iter().find_map(|(path, text)| {
                            let rel = crate::ui::slashed(path.strip_prefix(&root).ok()?);
                            target(rel, &text, &wanted)
                        })
                    })
                })
                .await;
            let _ = this.update(cx, |d, cx| {
                if let Some(p) = &mut d.reference {
                    p.pending = false;
                    p.target = result;
                    d.follow_ready(cx);
                    cx.notify()
                }
            });
        });
        self.reference = Some(Preview {
            key,
            origin: n,
            target: None,
            pending: true,
            follow,
            _task: task,
        });
        cx.notify();
        true
    }
    fn follow_ready(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = &self.reference
            && p.follow
            && let Some(t) = &p.target
        {
            cx.emit(Follow {
                file: t.file.clone(),
                at: t.at,
                down: None,
            });
            self.reference = None;
            cx.notify();
        }
    }
    pub(super) fn clear_reference(&mut self, n: u32, cx: &mut Context<Self>) {
        if self
            .reference
            .as_ref()
            .is_some_and(|p| p.origin == n && !(p.follow && p.pending))
        {
            self.reference = None;
            cx.notify()
        }
    }
    fn reference_row(&self) -> Option<(u32, f64, f64)> {
        let t = self.reference.as_ref()?.target.as_ref()?;
        if t.file != self.path {
            return None;
        }
        let block = self.blocks.iter().find(|b| b.range.contains(&t.at))?;
        let r = block.rows.first()?;
        let bottom = block
            .rows
            .iter()
            .take_while(|row| row.page == r.page)
            .map(|r| r.bbox[3])
            .fold(r.bbox[3], f64::max);
        Some((r.page, r.bbox[1], bottom))
    }
    pub(super) fn reference_page(&self) -> Option<u32> {
        self.reference_row().map(|r| r.0)
    }
    pub(super) fn reference_card(&self, cx: &App) -> Option<AnyElement> {
        let p = self.reference.as_ref()?;
        if p.pending {
            return None;
        }
        let theme = cx.theme();
        let title = p
            .target
            .as_ref()
            .map(|t| t.title.clone())
            .unwrap_or_else(|| "Unresolved reference".into());
        let row = self.reference_row();
        let crop = row.and_then(|(page, top, bottom)| {
            let dl = self.preview.pages.get(&page)?;
            let image = self.images.get(&page)?.img.clone();
            let scale = 380. / dl.page_width?;
            let h = dl.page_height? * scale;
            let y = (top * scale - 12.).max(0.);
            let height = (bottom * scale - y + 12.).clamp(54., 200.);
            Some(
                div()
                    .relative()
                    .overflow_hidden()
                    .w(px(380.))
                    .h(px(height as f32))
                    .child(
                        img(image)
                            .absolute()
                            .top(px(-y as f32))
                            .left_0()
                            .w(px(380.))
                            .h(px(h as f32)),
                    ),
            )
        });
        let detail = match (&p.target, row) {
            (Some(_), Some((n, ..))) => format!("{} · Page {n}", p.key),
            (Some(t), _) => format!("{} · {}", p.key, t.file),
            _ => p.key.clone(),
        };
        Some(
            div()
                .absolute()
                .right_4()
                .bottom_4()
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .rounded(px(16.0))
                .shadow_lg()
                .bg(theme.background)
                .border_1()
                .border_color(theme.border)
                .child(
                    div()
                        .w(px(380.))
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .children(crop)
                .child(
                    div()
                        .w(px(380.))
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(detail),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{e2e, page_px, reference, target};
    use gpui_kit::{Modifiers, TestAppContext, point, px, size};
    #[test]
    fn references_require_a_single_key_and_a_real_label() {
        assert_eq!(reference(r"~\eqref{eq:x}."), Some("eq:x".into()));
        assert_eq!(reference(r"\cref{x,y}"), None);
        assert_eq!(reference(r"\ref{x}\ref{y}"), None);
        let s = "% \\label{x}\n\\section{Heading}\\label{x}";
        assert_eq!(
            target("doc.tex".into(), s, "x").unwrap().at,
            s.rfind("\\label").unwrap()
        );
    }

    #[gpui_kit::test]
    #[ignore]
    fn reference_preview_and_page_jump(cx: &mut TestAppContext) {
        let src = r"\documentclass{article}
\begin{document}
See equation \ref{eq:energy} below.

First page text.

\newpage

\begin{equation}\label{eq:energy}E=mc^2\end{equation}

\newpage

Last page.
\end{document}";
        let root = e2e::scratch("reference-preview", src);
        let (doc, cx) = e2e::open(cx, root, "main.tex", 0);
        cx.simulate_resize(size(px(1000.), px(700.)));
        cx.run_until_parked();
        let pos = cx.read(|cx| {
            let d = doc.read(cx);
            assert_eq!(d.status_position().1, 3);
            let bounds = d.page_bounds.take();
            let origin = bounds.iter().find(|b| b.0 == 1).unwrap().1.origin;
            d.page_bounds.set(bounds);
            let i = d
                .blocks
                .iter()
                .position(|b| src[b.range.clone()].contains("See equation"))
                .unwrap();
            let m = d.map_of(i, 1).unwrap();

            m.chars
                .iter()
                .find_map(|c| {
                    let [x, y, w, h] = c.bbox;
                    let pos = origin
                        + point(
                            px(page_px(x + w * 0.5, d.zoom)),
                            px(page_px(y - h * 0.4, d.zoom)),
                        );
                    (d.reference_under(1, pos).as_deref() == Some("eq:energy")).then_some(pos)
                })
                .expect("printed reference")
        });
        cx.simulate_mouse_move(pos, None, Modifiers::default());
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        e2e::wait(cx, &doc, "equation preview", |d| {
            d.reference_page() == Some(2) && d.images.contains_key(&2)
        });
        let followed = std::rc::Rc::new(std::cell::Cell::new(None));
        let captured = followed.clone();
        let _sub = cx.update(|_, cx| {
            cx.subscribe(&doc, move |_, event: &super::Follow, _| {
                captured.set(Some(event.at))
            })
        });
        cx.simulate_click(
            pos,
            Modifiers {
                platform: cfg!(target_os = "macos"),
                control: !cfg!(target_os = "macos"),
                ..Default::default()
            },
        );
        cx.run_until_parked();
        assert_eq!(followed.get(), src.find("\\label"));
        doc.update_in(cx, |d, w, cx| d.visit_page(3, w, cx));
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| doc.read(cx).status_position().0), 3);
    }
}
