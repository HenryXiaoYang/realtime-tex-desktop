// The command palette, and Quick Open, Go to Page and the bookmarks in the same look: beui's
// Command Palette, which cannot be used itself because it matches whole words and their starts
// only. These lists also find the middle of a word (Chinese has no spaces) and letters left out.
use super::*;
use beui::motion::{Ease, Transition, animated, reduced_motion};
use gpui_kit::component::Theme;

/// beui's measures.
const ROW: f32 = 36.0;
const HEADING: f32 = 26.0;
const HEADING_GAP: f32 = 8.0;
const PAD: f32 = 8.0;

fn icon(group: &str) -> &'static str {
    match group {
        "File" => "icons/file.svg",
        "Edit" => "icons/pencil.svg",
        "Insert" => "icons/plus.svg",
        "Format" => "icons/type.svg",
        "Go" => "icons/compass.svg",
        "View" => "icons/eye.svg",
        "Bookmarks" => "icons/bookmark.svg",
        "Pages" => "icons/file-text.svg",
        g if g.contains("iles") => "icons/file.svg",
        _ => "icons/command.svg",
    }
}

fn keycap(key: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h_5()
        .min_w_5()
        .px_1()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.background)
        .text_color(theme.muted_foreground)
        .text_size(px(11.0))
        .child(key.into())
}

impl Picker {
    pub(super) fn command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = cx.theme().clone();
        let searching = !self.input.read(cx).text().trim().is_empty();
        let commands = match self.mode {
            MatchMode::Commands { recent } => Some(if searching { 0 } else { recent }),
            _ => None,
        };
        let matches = self.matches(cx);
        let total = matches.len();
        let shown: Vec<PickItem> = matches.into_iter().take(PICKER_ROWS).cloned().collect();
        self.selected = self.selected.min(shown.len().saturating_sub(1));
        let selected = self.selected;
        let heading = |i: usize, it: &PickItem| -> SharedString {
            match commands {
                _ if searching => "Results".into(),
                Some(recent) if i < recent => "Recent".into(),
                Some(_) => "All commands".into(),
                None => it.group.clone(),
            }
        };
        // where the selected row is, for its fill to glide there
        let (mut at, mut selected_at, mut selected_child) = (PAD, PAD, 0);
        let mut rows: Vec<AnyElement> = vec![];
        let mut last: Option<SharedString> = None;
        for (i, it) in shown.iter().enumerate() {
            let head = heading(i, it);
            if last.as_ref() != Some(&head) {
                let gap = if last.is_some() { HEADING_GAP } else { 0.0 };
                rows.push(
                    div()
                        .flex_none()
                        .flex()
                        .items_end()
                        .h(px(HEADING + gap))
                        .px_3()
                        .pb_1()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.muted_foreground)
                        .child(head.clone())
                        .into_any_element(),
                );
                at += HEADING + gap;
                last = Some(head);
            }
            if i == selected {
                // the first row brings its heading into view
                (selected_at, selected_child) = (at, if i == 0 { 0 } else { rows.len() });
            }
            at += ROW;
            rows.push(self.palette_row(i, it, commands.is_some(), &t));
        }
        if total > PICKER_ROWS {
            rows.push(
                div()
                    .flex_none()
                    .p_3()
                    .text_xs()
                    .text_color(t.muted_foreground)
                    .child(format!(
                        "Showing {PICKER_ROWS} of {total}. Type to narrow them down"
                    ))
                    .into_any_element(),
            );
        }
        // the selected row in view as it changes, not at each redraw: the wheel scrolls away from it
        let seen = window.use_keyed_state("palette-seen", cx, |_, _| None);
        let now = Some((selected, total));
        if seen.read(cx) != &now {
            seen.update(cx, |seen, _| *seen = now);
            self.scroll.scroll_to_item(selected_child);
        }
        let glide = if reduced_motion(cx) {
            Transition::NONE
        } else {
            Transition::tween(0.15, Ease::OUT)
        };
        let fill_at = animated("palette-fill", selected_at, glide, window, cx);
        // as high as everything in it, and no lower while a search narrows it down
        let all = self.items.as_ref().map_or(0, Vec::len);
        let height = (2.0 * PAD + 2.0 * HEADING + all as f32 * ROW)
            .clamp(160.0, 352.0)
            .min(f32::from(window.viewport_size().height) * 0.55);
        let list = div()
            .id("command-results")
            .debug_selector(|| "palette-list".into())
            .role(Role::ListBox)
            .relative()
            .flex()
            .flex_col()
            .h(px(height))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px_2()
            .py(px(PAD));
        let list = if shown.is_empty() {
            list.child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .text_sm()
                    .text_color(t.muted_foreground)
                    .child(
                        div()
                            .flex()
                            .size_10()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(t.border)
                            .child(Icon::default().path("icons/search.svg").size_4()),
                    )
                    .child(match &self.items {
                        None => "Loading…",
                        Some(items) if items.is_empty() => self.empty,
                        Some(_) => "Nothing matches. Try fewer letters",
                    }),
            )
        } else {
            list.children(rows).child(
                div()
                    .absolute()
                    .left_2()
                    .right_2()
                    .top(px(fill_at))
                    .h(px(ROW))
                    .rounded_lg()
                    .bg(t.foreground.opacity(0.06)),
            )
        };
        let hint = |keys: &[&'static str], what: &'static str| {
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .children(keys.iter().map(|key| keycap(*key, &t)))
                .child(what)
        };
        let name = match self.mode {
            MatchMode::Commands { .. } => "Search commands",
            MatchMode::Page => "Page number",
            _ => "Search",
        };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .h_12()
                    .gap_3()
                    .px_4()
                    .border_b_1()
                    .border_color(t.border)
                    .text_color(t.muted_foreground)
                    .child(Icon::default().path("icons/search.svg").size_4())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(t.foreground)
                            .child(beui::field::field(&self.input).aria_label(name)),
                    )
                    .child(div().text_xs().child(total.to_string())),
            )
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .h_10()
                    .px_4()
                    .gap_4()
                    .debug_selector(|| "palette-footer".into())
                    .border_t_1()
                    .border_color(t.border)
                    .text_xs()
                    .text_color(t.muted_foreground)
                    .child(hint(&["↑", "↓"], "Navigate"))
                    .child(hint(
                        &["↵"],
                        if commands.is_some() { "Run" } else { "Open" },
                    ))
                    .child(div().flex_1())
                    .child(hint(&["Esc"], "Close")),
            )
    }

    /// A command with its group and shortcut, or a place with what tells it from the others.
    fn palette_row(&self, i: usize, it: &PickItem, command: bool, t: &Theme) -> AnyElement {
        let selected = i == self.selected;
        let (on_pick, value) = (self.on_pick.clone(), it.value.clone());
        let muted = |text: SharedString| {
            div()
                .min_w_0()
                .truncate()
                .text_xs()
                .text_color(t.muted_foreground)
                .child(text)
        };
        let name = match command {
            true => format!("{}, {} {}", it.title, it.group, it.detail),
            false => format!("{}, {}", it.title, it.detail),
        };
        div()
            .id(("command", i))
            .role(Role::ListBoxOption)
            .aria_label(name.trim_end_matches([',', ' ']).to_string())
            .aria_selected(selected)
            .when(selected, |b| b.debug_selector(|| "palette-selected".into()))
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .h(px(ROW))
            .px_3()
            .rounded_lg()
            .cursor_pointer()
            .text_sm()
            .text_color(if selected {
                t.foreground
            } else {
                t.muted_foreground
            })
            .hover(|d| d.text_color(t.foreground))
            .child(Icon::default().path(icon(&it.group)).size_4().flex_none())
            .child(
                div()
                    .flex_1()
                    .min_w(px(96.0))
                    .truncate()
                    .child(it.title.clone()),
            )
            .map(|row| match command {
                true => row
                    .child(muted(it.group.clone()).flex_none())
                    .when(!it.detail.is_empty(), |row| {
                        row.child(keycap(it.detail.clone(), t))
                    }),
                false => row.child(muted(it.detail.clone())),
            })
            .on_click(move |_, window, cx| {
                on_pick(&value, window, cx);
                window.close_dialog(cx);
            })
            .into_any_element()
    }
}
