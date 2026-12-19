use super::*;

fn icon(group: &str) -> &'static str {
    match group {
        "File" => "icons/file.svg",
        "Edit" => "icons/pencil.svg",
        "Insert" => "icons/plus.svg",
        "Format" => "icons/type.svg",
        "Go" => "icons/compass.svg",
        "View" => "icons/eye.svg",
        _ => "icons/command.svg",
    }
}

fn keycap(key: impl Into<SharedString>, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex_none()
        .px_1p5()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .text_color(theme.foreground)
        .text_xs()
        .child(key.into())
}

impl Picker {
    pub(super) fn command_palette(
        &mut self,
        recent: usize,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let t = cx.theme();
        let searching = !self.input.read(cx).value().trim().is_empty();
        let recent = if searching { 0 } else { recent };
        let matches = self.matches(cx);
        let total = matches.len();
        let mut list = div()
            .id("command-results")
            .debug_selector(|| "palette-list".into())
            .flex()
            .flex_col()
            .h((window.viewport_size().height - px(200.)).clamp(px(96.), px(356.)))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px_2()
            .pb_2();
        if total == 0 {
            list = list.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .text_color(t.muted_foreground)
                    .text_sm()
                    .child(Icon::default().path("icons/search.svg"))
                    .child(if self.items.is_none() {
                        "Loading commands…"
                    } else if searching {
                        "No matching commands. Try a shorter search."
                    } else {
                        self.empty
                    }),
            );
        }
        let mut headings = 0;
        for (i, it) in matches.into_iter().take(PICKER_ROWS).enumerate() {
            if i == 0 || i == recent {
                let heading = if searching {
                    "Results"
                } else if i < recent {
                    "Recent"
                } else {
                    "All commands"
                };
                list = list.child(
                    div()
                        .flex_none()
                        .px_3()
                        .pt_2()
                        .pb_1()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.muted_foreground)
                        .child(heading),
                );
                headings += 1;
            }
            let selected = i == self.selected;
            if selected {
                self.scroll
                    .scroll_to_item(if i == 0 { 0 } else { i + headings });
            }
            let on_pick = self.on_pick.clone();
            let value = it.value.clone();
            list = list.child(
                Button::new(("command", i))
                    .ghost()
                    .tab_stop(false)
                    .when(selected, |b| b.debug_selector(|| "palette-selected".into()))
                    .accessibility_label(format!("{}, {} {}", it.title, it.group, it.detail))
                    .flex_none()
                    .w_full()
                    .h(px(40.))
                    .px_3()
                    .rounded_md()
                    .when(selected, |row| row.bg(t.primary.opacity(0.14)))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(if selected {
                                        t.primary
                                    } else {
                                        t.muted_foreground
                                    })
                                    .child(Icon::default().path(icon(&it.group)).small()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .text_color(t.foreground)
                                    .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                                    .child(it.title.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_xs()
                                    .text_color(t.muted_foreground)
                                    .child(it.group.clone()),
                            )
                            .when(!it.detail.is_empty(), |row| {
                                row.child(keycap(it.detail.clone(), cx))
                            }),
                    )
                    .on_click(move |_, window, cx| {
                        on_pick(&value, window, cx);
                        window.close_dialog(cx);
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(t.border)
                    .text_color(t.primary)
                    .child(Icon::default().path("icons/search.svg"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(t.foreground)
                            .child(Input::new(&self.input).appearance(false).cleanable(true)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.muted_foreground)
                            .child(total.to_string()),
                    ),
            )
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .px_4()
                    .py_2()
                    .gap_1()
                    .debug_selector(|| "palette-footer".into())
                    .border_t_1()
                    .border_color(t.border)
                    .text_xs()
                    .text_color(t.muted_foreground)
                    .child(keycap("↑", cx))
                    .child(keycap("↓", cx))
                    .child("Navigate")
                    .child(div().w_2())
                    .child(keycap("↵", cx))
                    .child("Run")
                    .child(div().flex_1())
                    .child(keycap("Esc", cx))
                    .child("Close"),
            )
    }
}
