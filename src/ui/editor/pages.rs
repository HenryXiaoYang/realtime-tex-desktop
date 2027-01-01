// Drawing a typeset page: its image, split around the source box, with the selection outline,
// the room for a new block and the compile spinner.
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
    pub(crate) fn text_of_page(&self, n: u32) -> SharedString {
        let pages = self.preview.pages.keys().copied();
        self.blocks.text_of_page(n, pages)
    }

    pub(super) fn render_page(
        &self,
        n: u32,
        dl: &engine::DisplayList,
        at: Option<&BoxPlace>,
        spot: Option<&CaretSpot>,
        bands: &page_objects::bands::Bands,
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
        // a page that waits for LaTeX to place what is typed on it stays as it was
        let was = self.room.as_ref().filter(|r| r.page == n);
        let image = was.and_then(|r| r.was.clone()).or(image);
        let muted = cx.theme().muted_foreground;
        let spinner = compiling.then(|| {
            div().absolute().top_2().right_2().child(
                crate::ui::controls::waiting(("compiling", n as usize))
                    .size(px(16.0))
                    .text_color(muted),
            )
        });
        let dark = self.dark_pages(cx);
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
                .when(height == h, |d| {
                    d.children(self.reordered_page(n, w, h))
                        .children(self.moving_pictures(n, w, h, dark, bands))
                })
                .children(self.object_ink(n, dark).map(|ink| {
                    div()
                        .absolute()
                        .left_0()
                        .top(px(-top))
                        .w(px(w))
                        .h(px(h))
                        .child(ink)
                }))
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
                .bg(palette::paper(self.dark_pages(cx)))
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
            .bg(palette::paper(self.dark_pages(cx)))
            .shadow_md()
            .cursor_text()
            .when(self.drawing_object(), |d| d.cursor_crosshair())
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
                    this.hold = None;
                    if this.object_down(n, ev.position, window, cx) {
                        cx.stop_propagation();
                        return;
                    }
                    let modifier = if cfg!(target_os = "macos") {
                        ev.modifiers.platform
                    } else {
                        ev.modifiers.control
                    };
                    if modifier && this.point_reference(n, ev.position, true, cx) {
                        cx.stop_propagation();
                        return;
                    }
                    if this.grab_selected(n, ev, cx) {
                        this.focus.focus(window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    // Other double-clicks act on release: no half click in a new editor.
                    if ev.click_count < 2 {
                        this.drag_from = Some(ev.position);
                        this.schedule_heading(n, ev, cx);
                        this.on_page_click(n, ev.position, 1, ev.modifiers.shift, window, cx);
                        // a press on a figure's picture selects it and can carry on as a drag
                        if !ev.modifiers.shift
                            && (ev.modifiers.alt || !this.grab_free_picture(n, ev.position))
                        {
                            this.grab_picture_at(n, ev.position);
                        }
                    }
                    cx.stop_propagation();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseUpEvent, window, cx| {
                    if this.dragging_object() {
                        this.object_to(n, ev.position, ev.modifiers.shift, cx);
                        let cell_click = ev.click_count == 1 && this.clicked_selected_table();
                        this.object_end(true, cx);
                        if cell_click {
                            this.on_page_click(n, ev.position, 1, false, window, cx);
                            this.dragging = false;
                        }
                        cx.stop_propagation();
                        return;
                    }
                    this.hold = None;
                    if this.moving.as_ref().is_some_and(|m| m.held.is_some()) {
                        this.move_to(n, ev.position, cx);
                        let cell_click = ev.click_count == 1
                            && this.moving.as_ref().is_some_and(|m| {
                                !m.began()
                                    && matches!(m.held, Some(hold_move::Held::Block("table")))
                            });
                        this.move_end(cx);
                        if cell_click {
                            this.on_page_click(n, ev.position, 1, false, window, cx);
                            this.dragging = false;
                        }
                        cx.stop_propagation();
                        return;
                    }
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
                if let Some(pending) = &this.hold {
                    let dx = (ev.position.x - pending.from.x).abs();
                    let dy = (ev.position.y - pending.from.y).abs();
                    if ev.pressed_button == Some(MouseButton::Left) && dy >= px(8.) && dy > dx {
                        this.take_heading(cx);
                    } else if ev.pressed_button == Some(MouseButton::Left) && dx.max(dy) < px(10.) {
                        return;
                    } else {
                        this.hold = None;
                    }
                }
                if this.dragging_object() {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.object_to(n, ev.position, ev.modifiers.shift, cx);
                        this.drag_pointer(ev.position, cx);
                    } else {
                        this.object_end(false, cx);
                    }
                    return;
                }
                if this.drawing_object() {
                    return;
                }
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
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                if !hovered {
                    this.clear_reference(n, cx);
                }
                if !hovered {
                    this.leave_page(n, window.mouse_position(), cx);
                }
            }))
            // runs before the context menu (on the page column) builds its items
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev, window, cx| this.right_click(n, ev, window, cx)),
            );
        // the selected block's outline, while no box is open
        let pad = 3.0 * self.zoom;
        let accent = palette::marks(self.dark_pages(cx), cx).accent;
        let bounds_of = |(lo, hi): (usize, usize)| {
            if lo == hi && self.picked() == Some(lo) {
                return self.block_bounds(lo, n);
            }
            let rows = self.blocks[lo..=hi].iter().flat_map(|b| &b.rows);
            union(rows.filter(|r| r.page == n).map(|r| r.bbox))
        };
        let outline = self
            .selection()
            .or_else(|| self.outlined_by_menu())
            .filter(|_| self.active.is_none() && self.reordered.is_none())
            .and_then(bounds_of)
            .map(|r| {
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
                    .when(self.picked().is_some(), |d| {
                        d.cursor_grab().bg(accent.opacity(0.055))
                    })
            });
        // text being edited that went on over a page break: its source is all in the box on the
        // first page, so its typeset rest is blanked here
        let paper = palette::paper(self.dark_pages(cx));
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
            let room = self.render_room(n, image.clone(), cx);
            let parted = room.is_some();
            return page
                .h(px(h))
                .child(slice(0.0, h))
                .children(room)
                .children(blank)
                .children(outline)
                .children(self.render_edit_button(n, cx))
                .children(self.render_image_handle(n, cx))
                .children(self.render_image_move(n, cx))
                .children(self.render_block_grip(n, cx))
                .children(self.section_grips(n, cx))
                .children(self.render_table_handles(n, cx))
                .children(self.render_table_insert(n, cx))
                .children(self.render_plus(n, window, cx))
                // (what is marked under a new block is not where the marks are)
                .when(!parted, |d| {
                    d.children(self.render_spelling(n, cx))
                        .children(self.render_matches(n, h, cx))
                })
                .children(self.render_selection(n, cx))
                .children(self.render_awaited(n, cx))
                .children(self.render_caret(n, spot, window, cx))
                .children(self.render_formula(n, dl, cx))
                .children(self.render_insert_menu(n))
                .children(self.render_objects(n, w, h, cx))
                .children(spinner)
                .into_any_element();
        };
        // the source box replaces the block's lines; the rest of the page moves down
        let (editor, top, bottom) = self.render_box(at, dl, cx);
        self.box_cut.set(Some((n, bottom - top)));
        let rest = (h - bottom).max(0.0);
        page.child(slice(0.0, top))
            .child(editor)
            .child(slice(bottom, rest))
            .children(spinner)
            .into_any_element()
    }

    /// The button over the selected blocks' top right corner that opens them. A table and a
    /// picture have handles there.
    fn render_edit_button(&self, n: u32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (lo, hi) = self.selection().filter(|_| self.active.is_none())?;
        let blocks = &self.blocks[lo..=hi];
        let rows = || blocks.iter().flat_map(|b| &b.rows);
        let one = blocks[0].range.clone();
        if rows().map(|r| r.page).min()? != n
            || (lo == hi && document::table::find(&self.source, one.clone()).is_some())
            || self.image_box().is_some()
        {
            return None;
        }
        let r = union(rows().filter(|r| r.page == n).map(|r| r.bbox))?;
        let is_math = lo == hi && self.source.get(one).is_some_and(document::is_display_math);
        let pad = 3.0 * self.zoom;
        let width = page_px(
            self.preview.pages.get(&n)?.page_width.unwrap_or(40258437.0),
            self.zoom,
        );
        let edit = Button::new("edit-selected-block")
            .label(if is_math {
                "Edit Formula"
            } else {
                "Edit LaTeX"
            })
            .height(20.0)
            .primary()
            .own_press()
            .aside()
            .on_click(cx.listener(move |this, _, window, cx| {
                let Some(b) = this.blocks.get(lo).filter(|_| hi < this.blocks.len()) else {
                    return;
                };
                let off = b.range.start;
                if !(is_math && this.open_formula(off, off, false, window, cx)
                    || lo == hi && this.open_source_panel(lo, window, cx))
                {
                    this.activate_range(lo, hi, window, cx);
                }
            }));
        Some(
            div()
                .absolute()
                .right(px((width - page_px(r[2], self.zoom) - pad).max(0.0)))
                .top(px((page_px(r[1], self.zoom) - pad - 22.0).max(2.0)))
                .child(edit)
                .into_any_element(),
        )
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
}
