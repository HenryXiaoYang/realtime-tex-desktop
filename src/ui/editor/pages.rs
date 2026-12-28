// Drawing a typeset page: its image, split around the source box, with the selection outline,
// the insert line and the compile spinner.
use super::*;
use std::collections::BTreeMap;

pub(super) fn printed_pages(blocks: &[document::Block]) -> BTreeMap<u32, Vec<String>> {
    // every page's in one pass over the blocks: every page is asked for, and each going
    // through all the blocks by itself took longer than typesetting the line typed
    let mut pages: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for b in blocks {
        let mut rows: BTreeMap<u32, Vec<&render::Row>> = BTreeMap::new();
        for r in &b.rows {
            rows.entry(r.page).or_default().push(&r.row);
        }
        for (page, rows) in rows {
            pages
                .entry(page)
                .or_default()
                .push(glyphmap::plain_text_of(&rows));
        }
    }
    pages
}

impl Doc {
    /// The text printed on page `n`, block by block, for VoiceOver.
    pub(super) fn text_of_page(&self, n: u32) -> SharedString {
        if let Some(t) = self.page_text.borrow().get(&n) {
            return t.clone();
        }
        let pages = printed_pages(&self.blocks);
        let mut kept = self.page_text.borrow_mut();
        for &page in self.preview.pages.keys().chain([&n]) {
            let text = pages.get(&page).map_or(String::new(), |t| t.join("\n"));
            kept.insert(page, text.into());
        }
        kept[&n].clone()
    }

    pub(super) fn render_page(
        &self,
        n: u32,
        dl: &engine::DisplayList,
        at: Option<&BoxPlace>,
        spot: Option<&CaretSpot>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (w, h) = (
            page_px(dl.page_width.unwrap_or(40258437.0), self.zoom),
            page_px(dl.page_height.unwrap_or(52099153.0), self.zoom),
        );
        // a full LaTeX run is under way: the last pages stay (with what was typed drawn over
        // them) and a small spinner in the corner says they are out of date
        let compiling = self.compiling;
        let image = self.images.get(&n).map(|im| im.img.clone());
        let muted = cx.theme().muted_foreground;
        let spinner = compiling.then(|| {
            div().absolute().top_2().right_2().child(
                Spinner::new()
                    .icon(Icon::default().path("icons/loader-circle.svg"))
                    .ease(|t| t)
                    .with_size(Size::Small)
                    .color(muted),
            )
        });
        let slice = |top: f32, height: f32| {
            div()
                .relative()
                .w(px(w))
                .h(px(height))
                .overflow_hidden()
                .children(
                    image
                        .clone()
                        .map(|i| img(i).absolute().top(px(-top)).left_0().w(px(w)).h(px(h))),
                )
        };
        let bounds = self.page_bounds.clone();
        // the page is a picture: its text, for VoiceOver, in a layer over it
        let spoken = div()
            .id(("page-text", n as usize))
            .absolute()
            .inset_0()
            .role(Role::Document)
            .aria_label(format!("Page {n}"))
            // only a screen reader reads it, and it is every page's text worked out again after
            // every keystroke: built while one is listening (switching one on redraws)
            .when(window.is_a11y_active(), |d| {
                d.aria_description(self.text_of_page(n))
            });
        if self.source_mode || self.reading.is_some() {
            // a preview of the code editor's text: a click jumps there, nothing is edited here
            return div()
                .id(("page", n as usize))
                .relative()
                .flex_none()
                .w(px(w))
                .h(px(h))
                .bg(palette::paper(self.dark_pages(cx), cx))
                .shadow_md()
                .cursor_pointer()
                .child(spoken)
                .child(
                    canvas(
                        move |b, _, _| {
                            let mut v = bounds.take();
                            v.retain(|(p, _)| *p != n);
                            v.push((n, b));
                            bounds.set(v);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        if this.reading.is_some() {
                            if let Some((_, _, Some(i))) = this.hit(n, ev.position) {
                                this.reading = Some(this.blocks[i].range.clone());
                                cx.notify();
                            }
                        } else {
                            this.jump_to_source(n, ev.position, window, cx);
                        }
                        cx.stop_propagation();
                    }),
                )
                .child(slice(0.0, h))
                .children(self.render_flash(n, cx))
                .children(self.render_caret(n, spot, window, cx))
                .children(spinner)
                .into_any_element();
        }
        let page = div()
            .id(("page", n as usize))
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(w))
            // the paper, under the page image while it loads
            .bg(palette::paper(self.dark_pages(cx), cx))
            .shadow_md()
            .cursor_text()
            .child(spoken)
            .child(
                canvas(
                    move |b, _, _| {
                        let mut v = bounds.take();
                        v.retain(|(p, _)| *p != n);
                        v.push((n, b));
                        bounds.set(v);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    let modifier = if cfg!(target_os = "macos") {
                        ev.modifiers.platform
                    } else {
                        ev.modifiers.control
                    };
                    if modifier && this.point_reference(n, ev.position, true, cx) {
                        cx.stop_propagation();
                        return;
                    }
                    // a double-click edits on its release, so the new box gets no half a click
                    // (which it would take as selecting a word)
                    if ev.click_count < 2 {
                        this.drag_from = Some(ev.position);
                        this.on_page_click(n, ev.position, 1, ev.modifiers.shift, window, cx);
                        // a press on a figure's picture selects it and can carry on as a drag
                        if !ev.modifiers.shift {
                            this.grab_picture_at(n, ev.position);
                        }
                    }
                    cx.stop_propagation();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseUpEvent, window, cx| {
                    this.move_end(cx);
                    this.resize_end(cx);
                    this.turn_end(cx);
                    // a table's line taken and let go unmoved was a click on the text under it
                    let unmoved = this.line_drag.as_ref().is_some_and(|d| !d.began);
                    this.line_drag_end(cx);
                    if unmoved && ev.click_count < 2 {
                        this.on_page_click(n, ev.position, 1, ev.modifiers.shift, window, cx);
                    }
                    this.dragging = false;
                    if ev.click_count >= 2 && this.active.is_none() {
                        let clicks = ev.click_count;
                        this.on_page_click(n, ev.position, clicks, ev.modifiers.shift, window, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if this.line_drag.is_some() {
                    match ev.pressed_button {
                        Some(MouseButton::Left) => this.line_drag_to(n, ev.position, cx),
                        _ => this.line_drag_end(cx),
                    }
                    return;
                }
                if this.moving.is_some() {
                    match ev.pressed_button {
                        Some(MouseButton::Left) => {
                            this.move_to(n, ev.position, cx);
                            this.drag_pointer(ev.position, cx);
                        }
                        // a release that was not seen is no drop
                        _ => this.drag_over(cx),
                    }
                    return;
                }
                if this.turning.is_some() {
                    match ev.pressed_button {
                        Some(MouseButton::Left) => this.turn_to(n, ev.position, cx),
                        _ => this.turn_end(cx),
                    }
                    return;
                }
                if this.resizing.is_some() {
                    // a release off the page was not seen: the drag ends with the next move
                    match ev.pressed_button {
                        Some(MouseButton::Left) => this.resize_to(n, ev.position, cx),
                        _ => this.resize_end(cx),
                    }
                    return;
                }
                if ev.pressed_button == Some(MouseButton::Left) {
                    this.drag_to(n, ev.position, cx);
                    this.drag_pointer(ev.position, cx);
                } else {
                    this.dragging = false;
                    this.point_reference(n, ev.position, false, cx);
                    this.on_page_hover(n, ev.position, cx)
                }
            }))
            // pictures dropped from the Finder: figures where they fall
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                let files: Vec<PathBuf> = paths
                    .paths()
                    .iter()
                    .filter(|p| inserting::is_picture(p))
                    .cloned()
                    .collect();
                if files.is_empty() || this.active.is_some() {
                    return;
                }
                this.on_page_click(n, window.mouse_position(), 1, false, window, cx);
                this.insert_pictures(&files, cx);
            }))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if !hovered {
                    this.clear_reference(n, cx);
                }
                if !hovered && this.hover_gap.is_some_and(|g| g.0 == n) {
                    this.hover_gap = None;
                    cx.notify();
                }
                if !hovered && this.table_insert.is_some_and(|t| t.1 == n) {
                    this.table_insert = None;
                    cx.notify();
                }
            }))
            // runs before the context menu (on the page column) builds its items
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    let hit = this.hit(n, ev.position);
                    let off = hit
                        .and_then(|(_, _, bi)| bi)
                        .map(|i| this.blocks[i].range.start);
                    let word = hit.and_then(|(x, y, _)| this.misspelled_under(n, x, y));
                    this.menu_target
                        .set(hit.map(|(x, y, _)| (n, x, y, off, word)));
                    if this.active.is_none() {
                        this.caret = None;
                        let ix = off.and_then(|o| this.block_at(o));
                        let inside = ix.is_some_and(|i| this.selection_with(i) != (i, i));
                        match (ix, this.selected) {
                            (Some(i), Some((a, _))) if ev.modifiers.shift => {
                                if let Some(a) = this.block_at(a) {
                                    this.set_selection(a, i, cx)
                                }
                            }
                            // a menu on one of several selected blocks keeps them all
                            (Some(_), _) if inside => {}
                            _ => this.selected = off.map(|o| (o, o)),
                        }
                        this.focus.focus(window, cx);
                        cx.notify();
                    }
                }),
            );
        // the selected block's outline, while no box is open
        let pad = 3.0 * self.zoom;
        let marks = palette::marks(self.dark_pages(cx), cx);
        let accent = marks.accent;
        let on_accent = marks.on_accent;
        let sel = self.selection().filter(|_| self.active.is_none());
        let outline_rect = sel.and_then(|(lo, hi)| {
            union(
                self.blocks[lo..=hi]
                    .iter()
                    .flat_map(|b| &b.rows)
                    .filter(|r| r.page == n)
                    .map(|r| r.bbox),
            )
        });
        let outline = outline_rect.map(|r| {
            let (x, y) = (
                page_px(r[0], self.zoom) - pad,
                page_px(r[1], self.zoom) - pad,
            );
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(page_px(r[2], self.zoom) + pad - x))
                .h(px(page_px(r[3], self.zoom) + pad - y))
                .border_2()
                .border_color(accent)
        });
        let edit_badge = sel.zip(outline_rect).and_then(|((lo, hi), r)| {
            let first_page = self.blocks[lo..=hi]
                .iter()
                .flat_map(|b| &b.rows)
                .map(|row| row.page)
                .min()?;
            let has_table = lo == hi
                && document::table::find(&self.source, self.blocks[lo].range.clone()).is_some();
            if first_page != n || has_table || self.image_box().is_some() {
                return None;
            }
            let is_math = lo == hi
                && self
                    .source
                    .get(self.blocks[lo].range.clone())
                    .is_some_and(document::is_display_math);
            let label = if is_math { "Edit formula" } else { "Edit TeX" };
            let right = page_px(r[2], self.zoom) + pad;
            let top = (page_px(r[1], self.zoom) - pad - 20.0).max(2.0);
            Some(
                div()
                    .id("edit-selected-block")
                    .role(Role::Button)
                    .aria_label(label)
                    .absolute()
                    .left(px((right - 68.0).max(4.0)))
                    .top(px(top))
                    .h(px(18.0))
                    .px(px(6.0))
                    .rounded_sm()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(accent)
                    .text_color(on_accent)
                    .text_xs()
                    .cursor_pointer()
                    .hover(|s| s.bg(accent.opacity(0.88)))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            let off = this.blocks[lo].range.start;
                            if is_math && this.open_formula(off, off, false, window, cx) {
                                return;
                            }
                            if lo == hi && this.open_source_panel(lo, window, cx) {
                                return;
                            }
                            this.activate_range(lo, hi, window, cx);
                        }),
                    )
                    .into_any_element(),
            )
        });
        let insert = self
            .hover_gap
            .filter(|g| g.0 == n && self.active.is_none())
            .map(|(_, y, spot)| self.render_insert_line(dl, y, spot, cx));
        // text being edited that went on over a page break: its source is all in the box on the
        // first page, so its typeset rest is blanked here
        let paper = palette::paper(self.dark_pages(cx), cx);
        let blank = self.edited_rows_after(at.map(|a| a.page), n).map(|r| {
            let pad = 2.0 * self.zoom;
            // from the text column's left edge: list labels hang left of their line's box
            let left = dl.lines.iter().map(|l| l.x).fold(r[0], f64::min);
            let (x, y) = (
                page_px(left, self.zoom) - pad,
                page_px(r[1], self.zoom) - pad,
            );
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(page_px(r[2], self.zoom) + pad - x))
                .h(px(page_px(r[3], self.zoom) + pad - y))
                .bg(paper)
        });
        let Some(at) = at else {
            self.box_cut.set(None);
            return page
                .h(px(h))
                .child(slice(0.0, h))
                .children(blank)
                .children(outline)
                .children(edit_badge)
                .children(self.render_image_handle(n, cx))
                .children(self.render_image_move(n, cx))
                .children(self.render_block_grip(n, cx))
                .children(self.render_table_handles(n, cx))
                .children(self.render_table_insert(n, cx))
                .children(insert)
                .children(self.render_spelling(n, cx))
                .children(self.render_matches(n, h, cx))
                .children(self.render_selection(n, cx))
                .children(self.render_caret(n, spot, window, cx))
                .children(self.render_formula(n, dl, cx))
                .children(spinner)
                .into_any_element();
        };
        // the source box replaces the block's lines; the rest of the page moves down
        let (editor, top, bottom) = self.render_box(at, dl, cx);
        self.box_cut.set(Some((n, bottom - top)));
        let rest = (h - bottom).max(0.0);
        page.child(slice(0.0, top))
            .child(editor)
            .child(
                div()
                    .relative()
                    .w(px(w))
                    .h(px(rest))
                    .overflow_hidden()
                    .children(image.map(|i| {
                        img(i)
                            .absolute()
                            .top(px(-bottom))
                            .left_0()
                            .w(px(w))
                            .h(px(h))
                    })),
            )
            .children(spinner)
            .into_any_element()
    }

    /// The box of the edited text's rows on page `n` when the box itself is on an earlier page.
    pub(super) fn edited_rows_after(&self, box_page: Option<u32>, n: u32) -> Option<[f64; 4]> {
        let a = self.active.as_ref().filter(|a| !a.frame)?;
        let box_page = box_page.or_else(|| self.box_place().map(|p| p.page))?;
        if n <= box_page {
            return None;
        }
        let overlap =
            |b: &document::Block| b.range.end.min(a.range.end) > b.range.start.max(a.range.start);
        union(
            self.blocks
                .iter()
                .filter(|b| overlap(b))
                .flat_map(|b| &b.rows)
                .filter(|r| r.page == n)
                .map(|r| r.bbox),
        )
    }

    /// The insert line at `y` (sp): a thin rule across the text column with a + in the middle,
    /// which adds a block there.
    pub(super) fn render_insert_line(
        &self,
        dl: &engine::DisplayList,
        y: f64,
        spot: Spot,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pw = dl.page_width.unwrap_or(40258437.0);
        let (l, r) = dl.lines.iter().fold((f64::MAX, f64::MIN), |(l, r), x| {
            (l.min(x.x), r.max(x.x + x.w))
        });
        let (l, r) = if l < r { (l, r) } else { (pw * 0.2, pw * 0.8) };
        let (left, right) = (page_px(l, self.zoom), page_px(r, self.zoom));
        let size = 11.0;
        let marks = palette::marks(self.dark_pages(cx), cx);
        let accent = marks.accent;
        let rule = || div().flex_1().h(px(1.0)).bg(accent.opacity(0.6));
        div()
            .absolute()
            .left(px(left))
            .w(px(right - left))
            .top(px(page_px(y, self.zoom) - size / 2.0))
            .h(px(size))
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(rule())
            .child(
                div()
                    .id("insert-block")
                    .role(Role::Button)
                    .aria_label("Insert a paragraph here")
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new("Insert a paragraph here")
                            .build(window, cx)
                    })
                    .size(px(size))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(accent)
                    .text_color(marks.on_accent)
                    .cursor_pointer()
                    .hover(|s| s.bg(accent.opacity(0.85)))
                    .child(Icon::default().path("icons/plus.svg").size(px(8.0)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.hover_gap = None;
                            this.insert_at(spot, "", window, cx);
                        }),
                    ),
            )
            .child(rule())
            .into_any_element()
    }
}
