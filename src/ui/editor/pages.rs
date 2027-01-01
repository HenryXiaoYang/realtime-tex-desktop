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
            let rows = self.blocks[lo..=hi].iter().flat_map(|b| &b.rows);
            union(rows.filter(|r| r.page == n).map(|r| r.bbox))
        };
        let outline = self
            .selection()
            .or_else(|| self.outlined_by_menu())
            .filter(|_| self.active.is_none())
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

#[cfg(test)]
mod tests {
    use super::{Doc, SP_PER_BP, Spot, engine};
    use crate::ui::settings::AppSettings;
    use gpui_kit::{TestAppContext, px, size};

    /// Deep in a long document the pages are drawn where the editor works them out to be, and the
    /// ones scrolled away from are not taken for what is in view.
    #[gpui_kit::test]
    fn pages_far_down_are_where_they_are_worked_out_to_be(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-column-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tex = "\\begin{document}\nText.\n\\end{document}\n";
        std::fs::write(dir.join("main.tex"), tex).unwrap();
        engine::configure("/nonexistent/rtex", "");
        // that it is not there is told from another thread
        cx.executor().allow_parking();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let root = dir.clone();
        let (doc, cx) = cx.add_window_view(|window, cx| {
            Doc::new(root, "main.tex".into(), Default::default(), window, cx)
        });
        cx.simulate_resize(size(px(1000.0), px(800.0)));
        doc.update_in(cx, |d, window, cx| {
            // no whole number of pixels high: A4, and one that is half a pixel over
            let page = |n: u32| {
                let height = if n.is_multiple_of(2) { 841.89 } else { 800.25 };
                serde_json::json!({"page": n, "dl": {
                    "page_width": 595.276 * SP_PER_BP, "page_height": height * SP_PER_BP,
                }})
            };
            let pages: Vec<_> = (1..=200).map(page).collect();
            let msg = engine::Msg::Layout {
                pages: serde_json::from_value(pages.into()).unwrap(),
                pages_total: 200,
                placements: vec![],
                layout_version: 1,
                stale_since: None,
                again: false,
                source_revision: 1,
            };
            d.on_msg(msg, window, cx);
        });
        for n in [3, 90, 180, 91] {
            doc.update_in(cx, |d, window, cx| d.visit_page(n, window, cx));
            cx.run_until_parked();
            cx.read(|cx| {
                let d = doc.read(cx);
                let drawn = d.page_bounds.take();
                d.page_bounds.set(drawn.clone());
                let top = f32::from(d.scroll.bounds().origin.y + d.scroll.offset().y);
                assert!(drawn.iter().any(|(p, _)| *p == n));
                for (p, b) in &drawn {
                    let off = f32::from(b.origin.y) - top - d.page_y(*p);
                    assert!(off.abs() < 0.3, "at {n}: page {p} is off by {off} px");
                }
                let middle = d.middle_of_view();
                assert!(matches!(middle, Some(Spot::Gap(p, _)) if p == n), "at {n}");
            });
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
