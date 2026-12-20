use super::*;

impl Workspace {
    pub(super) fn read_mode(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let Some(doc) = self.review_doc(w, c) else {
            return;
        };
        doc.update(c, |d, c| {
            let anchor = d.review_anchor(c);
            d.reading = Some(if anchor.is_empty() { 0..0 } else { anchor });
            c.notify();
        });
        self.focus.focus(w, c);
        c.notify();
    }

    pub(super) fn reader(&self, doc: &Entity<Doc>, c: &Context<Self>) -> Div {
        let d = doc.read(c);
        let theme = c.theme();
        let mut list = div()
            .id("reader-headings")
            .w(px(238.))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .bg(theme.background)
            .p_2();
        let mut hidden = None;
        for (i, h) in d.outline.iter().enumerate() {
            if hidden.is_some_and(|level| h.level > level) {
                continue;
            }
            hidden = None;
            let at = h.offset;
            let sub = d.outline.get(i + 1).is_some_and(|n| n.level > h.level);
            let folded = self.folded.contains(&at);
            if folded && sub {
                hidden = Some(h.level)
            }
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .pl(px(h.level as f32 * 10.))
                    .child(div().w(px(24.)).flex_none().when(sub, |div| {
                        div.child(
                            Button::new(("fold", i))
                                .ghost()
                                .small()
                                .label(if folded { "›" } else { "⌄" })
                                .on_click(c.listener(move |s, _, _, c| {
                                    if !s.folded.remove(&at) {
                                        s.folded.insert(at);
                                    }
                                    c.notify()
                                })),
                        )
                    }))
                    .child(
                        div()
                            .id(("jump", i))
                            .flex_1()
                            .min_w_0()
                            .p_1()
                            .rounded_md()
                            .hover(|v| v.bg(theme.secondary))
                            .cursor_pointer()
                            .child(h.title.clone())
                            .on_click(c.listener(move |s, _, _, c| {
                                s.with_doc(c, |d, c| {
                                    d.reading = Some(at..at);
                                    d.jump_to(at, c);
                                    c.notify()
                                });
                            })),
                    ),
            );
        }
        let quote = d
            .reading
            .clone()
            .and_then(|r| d.source.get(r))
            .unwrap_or("")
            .trim();
        let quote = if quote.starts_with("\\begin{tikzpicture}") {
            "Selected drawing".to_owned()
        } else if quote.starts_with("\\begin{") {
            "Selected block".to_owned()
        } else {
            quote
                .split_whitespace()
                .take(10)
                .collect::<Vec<_>>()
                .join(" ")
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_sm()
            .track_focus(&self.focus)
            .on_key_down(c.listener(|s, e: &KeyDownEvent, w, c| {
                if e.keystroke.key == "escape" {
                    s.exit_reader(w, c)
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .pr_4()
                    .pl(px(super::chrome::TRAFFIC_LIGHTS + 6.))
                    .child(
                        Button::new("reader-outline")
                            .debug_selector(|| "reader-outline".into())
                            .small()
                            .selected(self.reader_outline)
                            .label("Outline")
                            .on_click(c.listener(|s, _, _, c| {
                                s.reader_outline = !s.reader_outline;
                                c.notify()
                            })),
                    )
                    .child(Button::new("reader-minus").small().label("−").on_click(
                        c.listener(|s, _, w, c| s.with_doc(c, |d, c| d.zoom_step(-1, w, c))),
                    ))
                    .child(Button::new("reader-plus").small().label("+").on_click(
                        c.listener(|s, _, w, c| s.with_doc(c, |d, c| d.zoom_step(1, w, c))),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(theme.muted_foreground)
                            .child(if quote.is_empty() {
                                "Click a passage to annotate it".to_string()
                            } else {
                                quote
                            }),
                    )
                    .child(
                        Button::new("reader-note")
                            .debug_selector(|| "reader-note".into())
                            .small()
                            .label("Annotate")
                            .on_click(c.listener(|s, _, w, c| s.start_thread(w, c))),
                    )
                    .child(
                        Button::new("reader-notes")
                            .small()
                            .label("Notes")
                            .on_click(c.listener(|s, _, w, c| s.show_threads(w, c))),
                    )
                    .child(
                        Button::new("reader-exit")
                            .debug_selector(|| "reader-exit".into())
                            .primary()
                            .small()
                            .label("Exit Reading")
                            .on_click(c.listener(|s, _, w, c| s.exit_reader(w, c))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(self.reader_outline, |v| v.child(list))
                    .child(div().flex_1().min_w_0().h_full().child(doc.clone())),
            )
    }
    fn exit_reader(&mut self, w: &mut Window, c: &mut Context<Self>) {
        self.with_doc(c, |d, c| {
            d.reading = None;
            d.take_focus(w, c);
            c.notify()
        });
        self.folded.clear();
        c.notify()
    }
}
