// Text on the pages that is in another of the document's files: which one is said beside it, with a
// button that goes there. The file is looked for off the UI thread (see `document::whose`).
use super::*;
use crate::ui::controls::keep_focus;
use document::whose::{Click, whose};

/// Where the text clicked is.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct There {
    /// The file's name, with its folder when another has the same.
    pub(super) name: String,
    /// It is a source in a .bib file.
    source: bool,
    follow: Follow,
}

/// What a look for the file of a text found.
#[derive(Debug, PartialEq)]
pub(super) enum Look {
    There(There),
    /// The open file has it: a footnote or a table is in no block.
    Here,
    /// No file, or it is not certain.
    Nowhere,
}

/// The note beside a line clicked.
pub(super) struct Note {
    page: u32,
    line: Line,
    /// Where across the line (sp).
    x: f64,
    /// The edits made when it was clicked: with another, the typing goes on elsewhere.
    edits: u64,
    /// None until it is known.
    there: Option<There>,
    _look: Task<()>,
    _blur: Subscription,
}

/// A line of a page that is not of the open file: its place in the layout, and its box (sp).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Line {
    line: usize,
    pub(super) bbox: [f64; 4],
}

/// How high the note is, and how far from the line and from the edges of the view, in px.
const HEIGHT: f32 = 44.0;
/// How far from the left of the view it may go at least, for its text to fit.
const ROOM: f32 = 360.0;
const GAP: f32 = 6.0;
const EDGE: f32 = 8.0;

impl Doc {
    /// The line under (`x`, `y`) sp of `page`, when its text is not in the open file's blocks and
    /// may be in another.
    pub(super) fn line_elsewhere(&self, page: u32, x: f64, y: f64) -> Option<Line> {
        const BRING: [&str; 6] = [
            "\\bibliography{",
            "\\addbibresource",
            "\\printbibliography",
            "\\input",
            "\\include{",
            "\\subfile",
        ];
        let brings = |text: &str| BRING.iter().any(|c| text.contains(c));
        if self.source.contains("\\documentclass") && !brings(&self.source) {
            return None;
        }
        let dl = self.preview.pages.get(&page)?;
        let near = 2.0 * SP_PER_BP;
        let out = |v: f64, lo: f64, hi: f64| (lo - v).max(v - hi).max(0.0);
        let lines = self.preview.page_parts(page).0.into_iter().map(|r| {
            let l = &r.dl.lines[r.line];
            let y = l.y + r.dy;
            let bbox = [l.x, y - l.h, l.x + l.w, y + l.d];
            (r.line, bbox)
        });
        let (line, bbox) = lines
            .map(|(i, b)| ((out(y, b[1], b[3]), out(x, b[0], b[2])), (i, b)))
            .filter(|(d, _)| d.0 < near && d.1 < near)
            .min_by(|(a, _), (b, _)| a.partial_cmp(b).unwrap())?
            .1;
        let of = |b: &document::Block| {
            let mut rows = b.rows.iter().filter(|r| r.page == page);
            rows.any(|r| r.row.line == line && Arc::ptr_eq(&r.row.dl, dl))
        };
        if let Some(bi) = self.blocks.iter().position(of) {
            // (the list of references is printed where its command stands)
            let text = &self.source[self.blocks[bi].range.clone()];
            if !brings(text) || self.is_plain_text_at(bi, page, x, y) {
                return None;
            }
        }
        Some(Line { line, bbox })
    }

    /// Looks for whose text `line` of `page` is at (`x`, `y`), for `then`.
    pub(super) fn look_elsewhere(
        &self,
        (page, line): (u32, Line),
        (x, y): (f64, f64),
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Look) + 'static,
    ) -> Task<()> {
        // (an edit over the line may have moved it since the layout)
        let moved = line.bbox[3] - {
            let l = &self.preview.pages[&page].lines[line.line];
            l.y + l.d
        };
        let click = Click::new(&self.preview, page, line.line, (x, y - moved));
        let files = self.files(cx);
        let found = cx.background_executor().spawn(async move {
            let click = click?;
            let (tex, bibs) = (files.tree(), files.bibs());
            let place = whose(&click, &tex, &files.dir(), &bibs)?;
            let root = files.root.canonicalize().ok()?;
            let file = crate::ui::slashed(place.file.strip_prefix(root).ok()?);
            let name = place.file.file_name();
            let same = tex.iter().chain(&bibs).filter(|f| f.0.file_name() == name);
            if place.file == files.file {
                return Some(Look::Here);
            }
            Some(Look::There(There {
                name: match same.count() {
                    1 => name.unwrap_or_default().to_string_lossy().to_string(),
                    _ => file.clone(),
                },
                source: bibs.iter().any(|b| b.0 == place.file),
                follow: Follow {
                    file,
                    at: place.at,
                    down: None,
                },
            }))
        });
        cx.spawn(async move |this, cx| {
            let found = found.await.unwrap_or(Look::Nowhere);
            let _ = this.update(cx, |d, cx| {
                then(d, found);
                cx.notify();
            });
        })
    }

    /// The printed text of `line` of `page` and of its paragraph on that page.
    pub(super) fn printed_with(&self, page: u32, line: Line) -> String {
        let dl = &self.preview.pages[&page];
        let unit = dl.lines[line.line].unit;
        let of = |i: &usize| *i == line.line || unit.is_some() && dl.lines[*i].unit == unit;
        let lines = (0..dl.lines.len()).filter(of);
        let rows: Vec<_> = lines
            .map(|line| render::Row {
                dl: dl.clone(),
                line,
                dx: 0.0,
                dy: 0.0,
            })
            .collect();
        glyphmap::plain_text_of(&rows.iter().collect::<Vec<_>>())
    }

    /// The note for a click at (`x`, `y`) on `line` of `page`, once its file is known.
    pub(super) fn note_elsewhere(
        &mut self,
        page: u32,
        line: Line,
        (x, y): (f64, f64),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let look = self.look_elsewhere((page, line), (x, y), cx, |d, found| match found {
            Look::There(there) => {
                if let Some(note) = d.elsewhere.as_mut() {
                    note.there = Some(there);
                }
            }
            Look::Here | Look::Nowhere => d.elsewhere = None,
        });
        self.elsewhere = Some(Note {
            page,
            line,
            x,
            edits: self.edits_sent,
            there: None,
            _look: look,
            _blur: cx.on_blur(&self.focus, window, |d, _, cx| {
                d.close_note(cx);
            }),
        });
    }

    /// The note goes; whether one was shown.
    pub(super) fn close_note(&mut self, cx: &mut Context<Self>) -> bool {
        let shown = self.elsewhere.take().is_some_and(|n| n.there.is_some());
        if shown {
            cx.notify();
        }
        shown
    }

    /// Opens the file the note names, at the text clicked and as far down the view; whether there is
    /// a note.
    pub(super) fn edit_there(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(note) = self.elsewhere.take_if(|n| n.there.is_some()) else {
            return false;
        };
        if let Some(there) = note.there {
            self.go_there(there, (note.page, note.line), cx);
        }
        true
    }

    pub(super) fn go_there(
        &mut self,
        there: There,
        (page, line): (u32, Line),
        cx: &mut Context<Self>,
    ) {
        cx.emit(Follow {
            down: Some(self.line_in_view(page, line).0),
            ..there.follow
        });
        cx.notify();
    }

    /// The top and bottom of `line` of `page` in the view, in px.
    fn line_in_view(&self, page: u32, line: Line) -> (f32, f32) {
        let top = self.page_y(page) + f32::from(self.scroll.offset().y);
        let y = |sp| top + page_px(sp, self.zoom);
        (y(line.bbox[1]), y(line.bbox[3]))
    }

    /// The note goes when what it is beside is out of view, or the work goes on somewhere else.
    pub(super) fn check_note(&mut self) {
        let Some(note) = &self.elsewhere else { return };
        let (top, bottom) = self.line_in_view(note.page, note.line);
        let view = f32::from(self.scroll.bounds().size.height);
        let busy = self.caret.is_some() || self.active.is_some() || self.selected.is_some();
        if busy || note.edits != self.edits_sent || bottom < 0.0 || top > view {
            self.elsewhere = None;
        }
    }

    /// The note, under the line clicked, or over it with no room there.
    pub(super) fn render_note(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let note = self.elsewhere.as_ref()?;
        let there = note.there.as_ref()?;
        let view = self.scroll.bounds().size;
        let width = f32::from(view.width);
        let (top, bottom) = self.line_in_view(note.page, note.line);
        let under = bottom + GAP;
        let top = match under + HEIGHT + EDGE <= f32::from(view.height) {
            true => under,
            false => (top - GAP - HEIGHT).max(EDGE),
        };
        let column = self.column_min_width().max(width);
        let page = (column - self.page_size(note.page).0) / 2.0;
        let x = page + f32::from(self.scroll.offset().x) + page_px(note.x, self.zoom);
        let end = page + f32::from(self.scroll.offset().x) + page_px(note.line.bbox[2], self.zoom);
        let what = if there.source { "source" } else { "text" };
        let text = format!("This {what} is in {}", there.name);
        let theme = cx.theme();
        Some(
            keep_focus(div())
                .absolute()
                .top(px(top))
                .left(px(EDGE))
                // no further than the line, for the next column to stay in sight, but in the view
                .right(px((width - end.max(ROOM)).max(EDGE)))
                .flex()
                // (what is on its left gives way where the note would go out of that)
                .child(div().w(px((x - 32.0 - EDGE).max(0.0))))
                .child(
                    div()
                        .id("elsewhere")
                        .debug_selector(|| "elsewhere".into())
                        .role(Role::Status)
                        .aria_label(format!("{text}. Press Return to edit it there."))
                        .occlude()
                        .flex_shrink_0()
                        .max_w_full()
                        .h(px(HEIGHT))
                        .flex()
                        .items_center()
                        .gap_3()
                        .pl_4()
                        .pr_2()
                        .rounded_full()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.popover)
                        .text_color(theme.popover_foreground)
                        .text_sm()
                        .shadow_lg()
                        .child(div().min_w_0().truncate().child(text))
                        .child(
                            Button::new("edit-there")
                                .debug_selector(|| "edit-there".into())
                                .label("Edit There")
                                .primary()
                                .small()
                                .aside()
                                .on_click(cx.listener(|d, _, _, cx| {
                                    d.edit_there(cx);
                                })),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
impl Doc {
    /// The file the note names, and where it goes: the file, the place and how far down.
    pub(crate) fn noted(&self) -> Option<(String, Follow)> {
        let there = self.elsewhere.as_ref()?.there.as_ref()?;
        Some((there.name.clone(), there.follow.clone()))
    }

    /// Where the first printed `text` is, of whatever file: the page, and the letter in the middle.
    fn letter_of(&self, text: &str) -> (u32, [f64; 4]) {
        for (&page, dl) in &self.preview.pages {
            for line in 0..dl.lines.len() {
                let row = render::Row {
                    dl: dl.clone(),
                    line,
                    dx: 0.0,
                    dy: 0.0,
                };
                let gt = glyphmap::glyph_text_of(&[&row]);
                let printed: String = gt.text.iter().collect();
                if let Some(i) = printed.find(text) {
                    let at = printed[..i].chars().count() + text.chars().count() / 2;
                    return (page, glyphmap::char_boxes(&gt)[at].unwrap());
                }
            }
        }
        panic!("no {text:?} on the pages")
    }

    /// The printed `text` scrolled to the middle of the view.
    pub(crate) fn bring(&mut self, text: &str, cx: &mut Context<Self>) {
        let (page, [_, y, ..]) = self.letter_of(text);
        let y = self.page_y(page) + page_px(y, self.zoom);
        let down = f32::from(self.scroll.bounds().size.height) / 2.0;
        self.scroll
            .set_offset(point(px(0.0), px((down - y).min(0.0))));
        cx.notify();
    }

    /// The same in the window.
    pub(crate) fn printed_at(&self, text: &str) -> Point<Pixels> {
        let (page, [x, y, w, size]) = self.letter_of(text);
        let bounds = self.page_bounds.take();
        self.page_bounds.set(bounds.clone());
        let origin = bounds.iter().find(|b| b.0 == page).unwrap().1.origin;
        let sp = |v| px(page_px(v, self.zoom));
        origin + point(sp(x + 0.3 * w), sp(y - 0.3 * size))
    }

    pub(crate) fn scroll_by(&mut self, by: f32, cx: &mut Context<Self>) {
        self.scroll
            .set_offset(self.scroll.offset() - point(px(0.0), px(by)));
        cx.notify();
    }
}
