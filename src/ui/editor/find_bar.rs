// Find and Replace on the pages (⌘F, ⌘⌥F): a bar over the pages' top right, every match
// highlighted (the current one stronger), Enter / ⌘G to the next, ⇧Enter / ⌘⇧G to the one
// before, and the replacement put in as typed, keeping the markup a match runs through.
use super::*;
use crate::ui::controls::{focus, small_input};
use crate::ui::tab::{self, TabExt as _};
use beui::field::{Field as TextField, FieldEvent};
use document::find;

pub(super) struct Find {
    pub(super) query: Entity<TextField>,
    pub(super) with: Entity<TextField>,
    /// The replace row shows.
    replacing: bool,
    case: bool,
    pub(super) matches: Vec<Range<usize>>,
    current: Option<usize>,
    _subs: Vec<Subscription>,
}

impl Doc {
    /// The selection's text, as printed, when it is within a line: what a search starts from.
    pub fn picked_text(&self) -> Option<String> {
        self.selection_range()
            .map(|r| glyphmap::plain_text(&self.source[r]))
            .filter(|t| !t.contains('\n'))
    }

    /// This file and its text as open here, unless it is a picture or a PDF.
    pub fn open_text(&self) -> Option<(String, String)> {
        self.view
            .is_none()
            .then(|| (self.path.clone(), self.source.clone()))
    }

    /// Is the find bar up?
    #[cfg(test)]
    pub fn finding(&self) -> bool {
        self.find.is_some()
    }

    /// Is this a file read as text, with somewhere for the keys to go (not a picture or a PDF)?
    pub fn has_text(&self) -> bool {
        self.view.is_none()
    }

    /// Select `r` of the source and show it: in the source editor, or on the pages, where the
    /// view moves to it once its page is there.
    pub fn show_match(&mut self, r: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tex || self.source_mode {
            self.code.update(cx, |s, cx| s.set_selected_range(r, cx));
            return self.take_focus(window, cx);
        }
        self.leave(window, cx);
        self.take_focus(window, cx);
        self.select_match(r.clone(), cx);
        self.reveal = Some((r.start, None));
        self.reveal_waiting(cx);
    }

    /// Where the caret is on the pages.
    #[cfg(test)]
    pub fn caret_offset(&self) -> Option<usize> {
        self.caret.as_ref().map(|c| c.off)
    }

    /// The selected source, and whether the pages have it in view.
    #[cfg(test)]
    pub fn shown_selection(&self) -> Option<(String, bool)> {
        let r = self.selection_range()?;
        let b = self.blocks.iter().find(|b| b.range.contains(&r.start));
        let in_view = b.and_then(|b| b.rows.first()).is_some_and(|row| {
            let at = self.page_y(row.page) + page_px(row.bbox[1], self.zoom);
            let top = -f32::from(self.scroll.offset().y);
            let height = f32::from(self.scroll.bounds().size.height);
            self.reveal.is_none() && top > 0.0 && at >= top && at < top + height
        });
        Some((self.source[r].to_string(), in_view))
    }

    /// ⌘F (with `replace`, ⌘⌥F): the bar opens, its query on the selection's text if any.
    pub(super) fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.picked_text();
        if self.find.is_none() {
            let query = cx.new(|cx| TextField::new(window, cx).placeholder("Find"));
            let with = cx.new(|cx| TextField::new(window, cx).placeholder("Replace with"));
            let subs = vec![
                cx.subscribe_in(
                    &query,
                    window,
                    |this, _, ev: &FieldEvent, window, cx| match ev {
                        FieldEvent::Change => this.refind(cx),
                        FieldEvent::Submit => {
                            let back = window.modifiers().shift;
                            this.find_step(if back { -1 } else { 1 }, window, cx)
                        }
                        _ => {}
                    },
                ),
                cx.subscribe_in(&with, window, |this, _, ev: &FieldEvent, window, cx| {
                    if let FieldEvent::Submit = ev {
                        this.replace_current(window, cx);
                    }
                }),
            ];
            self.find = Some(Find {
                query,
                with,
                replacing: replace,
                case: AppSettings::get(cx).find_match_case,
                matches: vec![],
                current: None,
                _subs: subs,
            });
        }
        let f = self.find.as_mut().expect("just made");
        f.replacing |= replace;
        let query = f.query.clone();
        if let Some(t) = picked {
            query.update(cx, |s, cx| s.set_text(t, cx));
        }
        focus(&query, window, cx);
        self.refind(cx);
    }

    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// The matches again, for the query as it is (after it or the source changed).
    pub(super) fn refind(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.find.as_ref() else { return };
        let q = f.query.read(cx).text().to_string();
        let blocks: Vec<Range<usize>> = self.blocks.iter().map(|b| b.range.clone()).collect();
        let matches = find::find(&self.source, &blocks, &q, f.case);
        let at = self
            .caret
            .as_ref()
            .map_or(0, |c| c.anchor.unwrap_or(c.off).min(c.off));
        if let Some(f) = self.find.as_mut() {
            // the current one: the match the selection is, else the first after the caret
            f.current = matches
                .iter()
                .position(|m| m.start >= at)
                .or((!matches.is_empty()).then_some(0));
            f.matches = matches;
        }
        cx.notify();
    }

    /// To the next (`dir` 1) or previous (-1) match, selected.
    pub(super) fn find_step(&mut self, dir: i32, _: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.find.as_mut() else { return };
        if f.matches.is_empty() {
            return;
        }
        let n = f.matches.len() as i64;
        let sel = self
            .caret
            .as_ref()
            .map(|c| c.anchor.unwrap_or(c.off).min(c.off)..c.off.max(c.anchor.unwrap_or(c.off)));
        // from the match that is selected; else the current one is the next to go to
        let i = match (f.current, sel) {
            (Some(i), Some(s)) if f.matches[i] == s => {
                (i as i64 + dir as i64).rem_euclid(n) as usize
            }
            (Some(i), _) => i,
            (None, _) => 0,
        };
        f.current = Some(i);
        let m = f.matches[i].clone();
        self.select_match(m, cx);
    }

    fn select_match(&mut self, m: Range<usize>, cx: &mut Context<Self>) {
        self.set_caret(m.start, cx);
        self.extending(cx, |d, cx| {
            d.set_caret(m.end, cx);
        });
    }

    /// Replace the selected match (selecting it first when it is not) and go to the next.
    pub(super) fn replace_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.find.as_ref() else { return };
        let Some(i) = f.current else { return };
        let m = f.matches[i].clone();
        if self.selection_range() != Some(m.clone()) {
            return self.select_match(m, cx);
        }
        let with = f.with.read(cx).text().to_string();
        let (r, text) = find::replace(&self.source, m, &with);
        self.checkpoint();
        self.replace(r.clone(), &text, cx);
        self.set_caret(r.start + text.len(), cx);
        self.refind(cx);
        self.find_step(1, window, cx);
    }

    /// Replace every match, as one undo step and one O(N) edit instead of O(M·N).
    pub(super) fn replace_all(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.find.as_ref() else { return };
        let with = f.with.read(cx).text().to_string();
        let matches = f.matches.clone();
        if matches.is_empty() {
            return;
        }
        self.checkpoint();
        let edits: Vec<_> = matches
            .iter()
            .map(|m| find::replace(&self.source, m.clone(), &with))
            .collect();
        let lo = edits.iter().map(|(r, _)| r.start).min().unwrap_or(0);
        let hi = edits.iter().map(|(r, _)| r.end).max().unwrap_or(lo);
        let Some(src_slice) = self.source.get(lo..hi) else {
            return;
        };
        let mut out = src_slice.to_owned();
        let mut prev_start = usize::MAX;
        for (r, text) in edits.into_iter().rev() {
            if r.end > prev_start || r.start < lo || r.end > hi {
                continue;
            }
            let local = r.start - lo..r.end - lo;
            if out.get(local.clone()).is_some() {
                out.replace_range(local, &text);
                prev_start = r.start;
            }
        }
        self.replace(lo..hi, &out, cx);
        self.status = match matches.len() {
            1 => "Replaced 1 match. Undo (⌘Z) puts it back".to_string(),
            n => format!("Replaced {n} matches. Undo (⌘Z) puts them all back"),
        };
    }

    /// The matches on page `n`, `h` px tall, when it is near the view, the current one stronger
    /// (`matches` are in source order).
    pub(super) fn render_matches(&self, n: u32, h: f32, cx: &App) -> Vec<AnyElement> {
        let Some(f) = self.find.as_ref() else {
            return vec![];
        };
        if !self.near_view(self.page_y(n), h).0 {
            return vec![];
        }
        let marks = palette::marks(self.dark_pages(cx), cx);
        self.blocks
            .iter()
            .filter(|b| b.rows.iter().any(|r| r.page == n))
            .flat_map(|b| {
                let from = f.matches.partition_point(|m| m.start < b.range.start);
                (from..f.matches.len()).take_while(|&i| f.matches[i].end <= b.range.end)
            })
            .flat_map(|i| {
                let color = if f.current == Some(i) {
                    marks.match_current
                } else {
                    marks.match_other
                };
                self.highlights(n, f.matches[i].clone(), color)
            })
            .collect()
    }

    /// The bar, over the pages' top right.
    pub(super) fn render_find_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = self.find.as_ref()?;
        let theme = cx.theme().clone();
        let count = match (f.current, f.matches.len()) {
            (_, 0) if f.query.read(cx).text().is_empty() => String::new(),
            (_, 0) => "No matches".to_string(),
            (Some(i), n) => format!("{} of {n}", i + 1),
            (None, n) => format!("{n}"),
        };
        let tool = |id: &'static str, icon: &'static str, tip: &'static str| {
            Button::new(id)
                .icon(Icon::default().path(icon))
                .ghost()
                .xsmall()
                .tip(tip)
        };
        let row = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .w(px(220.0))
                    .child(small_input(&f.query).aria_label("Find")),
            )
            .child(
                div()
                    .w(px(70.0))
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(count),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    // after the fields and their buttons
                    .tools("find", 1)
                    .tab_index(3)
                    .tab_group()
                    .child(
                        tool("find-prev", "icons/chevron-up.svg", "Previous (⌘⇧G)")
                            .on_click(cx.listener(|d, _, w, cx| d.find_step(-1, w, cx))),
                    )
                    .child(
                        tool("find-next", "icons/chevron-down.svg", "Next (⌘G)")
                            .on_click(cx.listener(|d, _, w, cx| d.find_step(1, w, cx))),
                    )
                    .child(
                        tool("find-case", "icons/case-sensitive.svg", "Match case")
                            .selected(f.case)
                            .on_click(cx.listener(|d, _, _, cx| {
                                if let Some(f) = d.find.as_mut() {
                                    f.case = !f.case;
                                }
                                d.refind(cx);
                            })),
                    )
                    .child(
                        tool("find-replace", "icons/replace.svg", "Replace (⌘⌥F)")
                            .selected(f.replacing)
                            .on_click(cx.listener(|d, _, _, cx| {
                                if let Some(f) = d.find.as_mut() {
                                    f.replacing = !f.replacing;
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(
                tool("find-close", "icons/x.svg", "Close (Esc)")
                    .aside()
                    .on_click(cx.listener(|d, _, w, cx| d.close_find(w, cx))),
            );
        let replace = f.replacing.then(|| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .w(px(220.0))
                        .child(small_input(&f.with).aria_label("Replace with")),
                )
                .child(
                    Button::new("replace-one")
                        .label("Replace")
                        .main()
                        .small()
                        .text_xs()
                        .outline()
                        .on_click(cx.listener(|d, _, w, cx| d.replace_current(w, cx))),
                )
                .child(
                    Button::new("replace-all")
                        .label("All")
                        .accessibility_label("Replace All")
                        .after_main()
                        .small()
                        .text_xs()
                        .outline()
                        .on_click(cx.listener(|d, _, _, cx| d.replace_all(cx))),
                )
        });
        Some(
            div()
                .id("find-bar")
                .key_context("FindBar")
                .on_action(cx.listener(|d, _: &CloseFind, w, cx| d.close_find(w, cx)))
                .absolute()
                .top_2()
                .right_6()
                .p_2()
                .rounded(px(16.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow_md()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    tab::region("find")
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(row)
                        .children(replace),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::insert_menu::tests::doc;
    use gpui_kit::TestAppContext;

    /// Replace, one match at a time, goes on after what it wrote, which may hold the word again;
    /// each is an undo step.
    #[gpui_kit::test]
    fn replace_goes_on_to_the_next_match(cx: &mut TestAppContext) {
        let (doc, cx) = doc("replace", "A cat, a cat.", cx);
        doc.update_in(cx, |d, window, cx| {
            let base = d.source.clone();
            d.open_find(true, window, cx);
            let f = d.find.as_ref().unwrap();
            let (query, with) = (f.query.clone(), f.with.clone());
            query.update(cx, |s, cx| s.set_text("cat", cx));
            with.update(cx, |s, cx| s.set_text("cats", cx));
            d.refind(cx);
            d.replace_current(window, cx);
            assert_eq!(d.source, base, "the first is only shown");
            d.replace_current(window, cx);
            assert_eq!(d.source, base.replacen("cat", "cats", 1));
            d.replace_current(window, cx);
            assert_eq!(d.source, base.replace("cat", "cats"));
            d.undo(window, cx);
            assert_eq!(d.source, base.replacen("cat", "cats", 1));
            d.undo(window, cx);
            assert_eq!(d.source, base);
        });
    }
}
