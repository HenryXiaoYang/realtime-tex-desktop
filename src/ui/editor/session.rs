// Keeping a Doc in step with its rtex session: what rtex says (layouts, live paragraphs, errors, its
// log), and what is known from that: the outline, the word count, the page in view.
use super::*;

/// How long a failed full run stays failed before the notification says so.
const TYPESET_NOTICE_AFTER: Duration = Duration::from_secs(2);
/// How long the pages stay as they are before the words are counted again.
const WORDS_AFTER: Duration = Duration::from_millis(500);

/// How long log lines wait to be shown together.
const LOG_REDRAW_AFTER: Duration = Duration::from_millis(120);

/// The most of rtex's log a Doc keeps (bytes); past it the older half goes.
const LOG_MAX: usize = 256 * 1024;

/// `line` added to `log`; a log past `max` bytes keeps only its newer half, from a line start.
fn push_log(log: &mut String, line: &str, max: usize) {
    log.push_str(line);
    log.push('\n');
    if log.len() > max {
        let cut = log.ceil_char_boundary(log.len() - max / 2);
        let cut = log[cut..].find('\n').map_or(cut, |i| cut + i + 1);
        log.drain(..cut);
    }
}

impl Doc {
    /// What rtex has sent since the last time. A large edit answers with a paragraph for each one
    /// it changed (Replace All in a long paper: thousands), and making the blocks takes the whole
    /// document, so a run of paragraphs has them made once.
    pub(super) fn on_msgs(
        &mut self,
        msgs: Vec<engine::Msg>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut due = false;
        for msg in msgs {
            match msg {
                engine::Msg::Paragraph { .. } => {
                    self.on_paragraph(msg);
                    due = true;
                }
                engine::Msg::Log(_) => self.on_msg(msg, window, cx),
                // the others find the pages as the paragraphs before them left them
                _ => {
                    if std::mem::take(&mut due) {
                        self.after_msg(true, true, window, cx);
                    }
                    self.on_msg(msg, window, cx);
                }
            }
        }
        if due {
            self.after_msg(true, true, window, cx);
        }
    }

    /// One changed paragraph typeset: onto the pages, whose blocks `after_msg` then makes.
    fn on_paragraph(&mut self, msg: engine::Msg) {
        let engine::Msg::Paragraph {
            par_id,
            removed,
            dl,
            fragments,
            source_revision,
        } = msg
        else {
            return;
        };
        self.performance.answer(
            self.edited_at,
            self.edits_sent,
            self.expected_revision(),
            source_revision,
        );
        let dirty = self.preview.apply_paragraph(
            par_id,
            dl,
            if removed { vec![] } else { fragments },
            source_revision,
        );
        self.bump(dirty);
        self.status.clear();
        self.overlay_seen(source_revision);
        // the fast path typesets a resized picture's paragraph with no full run after it
        self.image_typeset(source_revision);
    }

    pub(super) fn on_msg(&mut self, msg: engine::Msg, window: &mut Window, cx: &mut Context<Self>) {
        let updates_text = matches!(
            &msg,
            engine::Msg::Spans(_) | engine::Msg::Layout { .. } | engine::Msg::Paragraph { .. }
        );
        let mut rebuild = matches!(
            &msg,
            engine::Msg::Layout { .. } | engine::Msg::Paragraph { .. }
        );
        match msg {
            // these change nothing on the pages: kept, without redoing the blocks below.
            // One redraw for a burst of lines, after it: hundreds would each redraw everything.
            engine::Msg::Log(l) => {
                push_log(&mut self.log, &l, LOG_MAX);
                if self.log_redraw.is_none() {
                    self.log_redraw = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(LOG_REDRAW_AFTER).await;
                        let _ = this.update(cx, |this, cx| {
                            this.log_redraw = None;
                            cx.notify();
                        });
                    }));
                }
                return;
            }
            // underfull boxes and the like (info) would drown the errors
            engine::Msg::Diagnostics(d) => {
                self.problems = d.into_iter().filter(|d| d.severity != "info").collect();
                cx.notify();
                return;
            }
            engine::Msg::Layout {
                pages,
                pages_total,
                placements,
                stale_since,
                again,
                layout_version,
                source_revision,
            } => {
                self.performance.answer(
                    self.edited_at,
                    self.edits_sent,
                    self.expected_revision(),
                    source_revision,
                );
                self.layout_version = layout_version;
                let first = self.preview.pages.is_empty();
                let dirty = self
                    .preview
                    .apply_layout(pages, pages_total, placements, stale_since);
                // saved pages give way; the zoom fitted to them, or chosen over them, stays
                if first
                    && !self.preview.pages.is_empty()
                    && !self.drop_saved(window, cx)
                    && AppSettings::get(cx).default_zoom == Zoom::FitWidth
                {
                    self.fit_width(window, cx);
                }
                self.bump(dirty);
                self.check_figures(cx);
                self.find_fonts(cx);
                // a layout with the latest edit in it: kept for the next time the file is opened
                let done = stale_since.is_none() && !again;
                if done && source_revision >= self.expected_revision() {
                    self.keep_pages(cx);
                    self.kept_revision = Some(source_revision);
                }
                self.status.clear();
                self.compiling = !done;
                if self.compiling {
                    self.full_run_started();
                    self.numbers_left = stale_since.is_none();
                }
                // a full run that caught up with the source
                if done {
                    self.full_run_done();
                    self.numbers_came(source_revision);
                    self.read_toc(cx);
                    self.quit_run_done(cx);
                }
                if stale_since.is_none() {
                    self.image_pending = None;
                }
                if std::mem::take(&mut self.typeset_failed) {
                    self.typeset_notice = None;
                    self.notices.push(Notice::Typeset);
                }
                // (one behind the source has it only up to the edit it does not have yet)
                let has = stale_since.map_or(source_revision, |s| s.saturating_sub(1));
                self.room_seen(has, true);
                self.overlay_seen(has);
            }
            engine::Msg::Paragraph { .. } => self.on_paragraph(msg),
            engine::Msg::Spans(spans) => {
                if std::mem::take(&mut self.performance.spans_again)
                    && let Some(r) = self.rtex.as_mut()
                {
                    r.request_spans();
                    return;
                }
                self.spans_pending = self.spans_pending.saturating_sub(1);
                // a reply older than the last edit has stale ranges; the last request will answer
                if self.spans_pending != 0 {
                    return;
                }
                let moved = self.preview.set_order(spans.iter().map(|s| s.id).collect());
                self.bump(moved);
                rebuild = self.blocks.take_spans(spans);
            }
            engine::Msg::Status(s) => self.status = s,
            // no text, no pages: not an error, but a sheet to start on
            engine::Msg::Failed if Place::none_yet(&self.source) => self.empty_sheet(window, cx),
            engine::Msg::Taken {
                revision,
                background,
                given,
            } => {
                self.answered(Some(revision));
                if given {
                    // the preamble may split the text here anew; numbers and pages need a run
                    self.ask_spans();
                    self.run_now();
                } else if background {
                    self.compiling = true;
                    self.full_run_started();
                } else {
                    return;
                }
            }
            engine::Msg::Refused(why) => {
                self.answered(None);
                self.status = why;
            }
            engine::Msg::Failed => {
                self.status = "LaTeX couldn’t typeset your last change: the pages still show the document from before it. Undo (⌘Z) or fix the TeX".into();
                self.typeset_failed = true;
                // told once typing pauses: a run that fails mid-edit and works a moment later
                // (each failure restarts the wait) never flashes a warning beside the text
                self.typeset_notice = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(TYPESET_NOTICE_AFTER).await;
                    let _ = this.update(cx, |d, cx| {
                        if d.typeset_failed {
                            d.notices.push(Notice::TypesetFailed(d.first_error()));
                            cx.notify();
                        }
                    });
                }));
                self.compiling = false;
                self.awaited = None;
                self.full_since = None;
                self.quit_runs = 0;
                self.quit_without_pdf("LaTeX couldn’t typeset your last change");
                self.image_pending = None;
                self.clear_broken_aux();
            }
            engine::Msg::Compiling => {
                self.compiling = true;
                self.full_run_started();
            }
            engine::Msg::Exported { path, ok } => {
                let asked = self.answered_export(path.as_deref().map(Path::new));
                let out = asked.clone().or(path.as_ref().map(PathBuf::from));
                // an earlier export's answer leaves the bar of the one under way
                let earlier = !self.exports.is_empty()
                    || matches!((&out, &self.exporting), (Some(p), Some(e)) if *p != e.out);
                if !earlier {
                    self.export_ended(path.is_some());
                }
                // the export a quit asked for is no time to open a viewer
                let quitting = !earlier
                    && std::mem::replace(&mut self.quit_export, QuitExport::No)
                        == QuitExport::Asked;
                if let (Some(made), Some(out)) = (path, out) {
                    let open = !earlier && !quitting && AppSettings::get(cx).open_after_export;
                    if !earlier {
                        self.status = "Validating PDF…".into();
                    }
                    let generation = self.export_generation;
                    let before = self.placing.take();
                    self.placing = Some(cx.spawn(async move |this, cx| {
                        // (two exports to one place: the later one stays)
                        if let Some(before) = before {
                            before.await;
                        }
                        let to = out.clone();
                        let put = cx.background_executor().spawn(async move {
                            export_progress::put_in_place(Path::new(&made), &to, ok)
                        });
                        let result = put.await;
                        let why = match &result {
                            Ok(Some(_)) => None,
                            Ok(None) => Some("the new one has LaTeX errors"),
                            Err(why) => Some(why.as_str()),
                        };
                        if let Some(why) = why.filter(|_| quitting) {
                            export_progress::tell_not_replaced(&out, why);
                        }
                        let _ = this.update(cx, |d, cx| {
                            if d.export_generation != generation {
                                return;
                            }
                            let name = out.file_name().unwrap_or_default().to_string_lossy();
                            let path = out.to_string_lossy().to_string();
                            let status = match result {
                                Err(mut why) => {
                                    let what = format!("Couldn’t export {name}");
                                    if out.exists() {
                                        why += &format!(". The old {name} was kept");
                                    }
                                    d.notices.push(Notice::Failed {
                                        what: what.clone(),
                                        why,
                                    });
                                    what
                                }
                                Ok(None) => {
                                    d.notices.push(Notice::PdfKept(path));
                                    format!(
                                        "Kept the old {name}: the new one has LaTeX errors (see Problems)"
                                    )
                                }
                                Ok(Some(Err(why))) => {
                                    let what = format!("Couldn’t validate {name}");
                                    d.notices.push(Notice::Failed {
                                        what: what.clone(),
                                        why,
                                    });
                                    what
                                }
                                Ok(Some(Ok(n))) => {
                                    if open && d.exporting.is_none() {
                                        cx.open_with_system(&out);
                                    }
                                    d.notices.push(Notice::Exported {
                                        path: Some(path),
                                        ok,
                                    });
                                    if ok {
                                        format!(
                                            "Exported {name} · {}",
                                            crate::ui::count(n, "page", "pages")
                                        )
                                    } else {
                                        format!("Exported {name} with LaTeX errors (see Problems)")
                                    }
                                }
                            };
                            if !earlier && d.status == "Validating PDF…" {
                                d.status = status;
                            }
                            cx.notify();
                        });
                    }));
                } else {
                    if quitting && let Some(out) = asked {
                        export_progress::tell_not_replaced(&out, "LaTeX made no new PDF");
                    }
                    self.notices.push(Notice::Exported { path: None, ok });
                    self.status="Couldn’t export the PDF: LaTeX made none. Fix the errors in Problems, then export again".into();
                }
            }
            engine::Msg::Exited(tail) => {
                // rtex rarely says why (its stderr is usually empty)
                let why = match tail.trim() {
                    "" => String::new(),
                    t => format!(" ({t})"),
                };
                self.status = format!(
                    "rtex stopped{why}: the pages won’t update until it restarts (Recompile, ⌘⇧R)"
                );
                self.engine_failed = true;
                self.notices.push(Notice::EngineStopped(tail));
                engine::Rtex::shutdown_async(self.rtex.take());
                self.compiling = false;
                self.quit_runs = 0;
                self.quit_without_pdf("the typesetting engine stopped");
                self.export_ended(false);
                self.full_since = None;
                // no typeset is coming: the handles come back
                self.image_pending = None;
            }
        }
        self.after_msg(rebuild, updates_text, window, cx);
    }

    fn after_msg(
        &mut self,
        rebuild: bool,
        updates_text: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if rebuild {
            self.blocks.rebuild(&self.source, &self.preview);
        }
        if self.spans_pending == 0
            && let Some(held) = self.held.take()
        {
            held(self, window, cx);
        }
        self.reveal_waiting(cx);
        if updates_text {
            self.count_words_later(cx);
            self.check_spelling_later(cx);
            self.render_live(window, cx);
        }
        cx.notify();
    }

    /// The first error of the last LaTeX run, as "line 12: Undefined control sequence." (the
    /// line left out when LaTeX gave none, or it is in another file).
    pub fn first_error(&self) -> Option<String> {
        let p = self.problems.iter().find(|p| p.severity == "error")?;
        // a run that died is reported with the log's tail: the "! …" line says why
        let message = p
            .message
            .lines()
            .find_map(|l| l.strip_prefix("! "))
            .or_else(|| p.message.lines().next())
            .unwrap_or("")
            .trim()
            .trim_end_matches('.');
        Some(match self.problem_place(p) {
            Some((path, line)) if path == self.path => format!("Line {}: {message}.", line + 1),
            Some((path, line)) => format!("{path}, line {}: {message}.", line + 1),
            None => format!("{message}."),
        })
    }

    /// A `\label` half typed takes what follows it for its key, and LaTeX fails on the `.aux` that
    /// has it. rtex starts every later run from that file, so each would fail, and after a restart
    /// too: it is removed, and a run made without it, once for what the source is now.
    fn clear_broken_aux(&mut self) {
        let name = self.problems.iter().find_map(|p| {
            let path = p.message[..p.message.find(".aux:")? + 4].replace('\\', "/");
            let (_, path) = path.rsplit_once("/bg/pass-")?;
            Some(path.split_once('/')?.1.to_string())
        });
        let Some(name) = name else { return };
        for pass in ["bg/pass-0", "bg/pass-1"] {
            let _ = std::fs::remove_file(self.build().join(pass).join(&name));
        }
        let now = Some(self.expected_revision());
        if std::mem::replace(&mut self.aux_cleared, now) != now {
            self.run_now();
        }
    }

    /// rtex's folder for what it makes.
    pub(super) fn build(&self) -> PathBuf {
        match &self.performance.chapter {
            Some(dir) => dir.join("build"),
            None => engine::build_dir(&self.root, &self.path),
        }
    }

    /// The files of the pages' fonts looked up before they are needed: a page drawn from the
    /// PDF needs none until a line is typed on it, and what is typed is shown in their twins.
    fn find_fonts(&self, cx: &mut Context<Self>) {
        let pages: Vec<_> = self.preview.pages.values().cloned().collect();
        let fonts = self.resources.clone();
        cx.background_executor()
            .spawn(async move {
                render::prepare_ahead(&fonts, pages.iter().flat_map(|dl| dl.fonts.values()));
                find_twins(pages.iter().flat_map(|dl| dl.fonts.values()));
            })
            .detach();
    }

    /// The words recounted once the pages have stopped changing for a moment.
    fn count_words_later(&mut self, cx: &mut Context<Self>) {
        self.words_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WORDS_AFTER).await;
            let Ok(files) = this.update(cx, |d, cx| d.files(cx)) else {
                return;
            };
            // off the UI thread: a book's chapters are read from disk
            let count = async move { files.words() };
            let words = cx.background_executor().spawn(count).await;
            let _ = this.update(cx, |d, cx| {
                if words != d.words {
                    d.words = words;
                    cx.notify();
                }
            });
        }));
    }

    /// The headings with the numbers LaTeX printed: those worked out from the source, corrected
    /// by the last full run's where nothing above them changed since.
    pub(super) fn refresh_outline(&mut self) {
        let mut outline = document::outline(&self.source);
        document::keep_printed(&mut outline, &self.printed);
        self.outline = outline;
    }

    /// The `.toc` of the newest pass, if the document has a contents page: only the main file
    /// has one, named after it (a chapter is typeset through its main file: that one's).
    fn read_toc(&mut self, cx: &mut Context<Self>) {
        if self.chapter_only() {
            return;
        }
        let (root, path) = (self.root.clone(), self.path.clone());
        let edits = self.edits_sent;
        let read = cx.background_executor().spawn(async move {
            let main = document::main_for(&root, &path);
            let whole = main == path;
            let name = Path::new(&main).with_extension("toc");
            let name = name.file_name()?;
            let newest = std::fs::read_dir(engine::build_dir(&root, &path).join("bg"))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path().join(name))
                .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
                .max_by_key(|(t, _)| *t)?;
            let toc: Arc<str> = std::fs::read_to_string(newest.1).ok()?.into();
            Some((newest.0, toc, whole))
        });
        self.toc_task = Some(cx.spawn(async move |this, cx| {
            let toc = read.await;
            let _ = this.update(cx, |this, cx| {
                // edited meanwhile: the headings are not the ones the run had
                if this.edits_sent != edits {
                    return;
                }
                let mut outline = document::outline(&this.source);
                let was: Vec<_> = outline
                    .iter()
                    .map(|h| (h.level, h.number.clone()))
                    .collect();
                if let Some((when, toc, whole)) = toc {
                    document::reconcile(&mut outline, &toc, whole);
                    this.toc = Some((when, toc));
                }
                this.printed = was
                    .into_iter()
                    .zip(&outline)
                    .map(|((level, number), h)| (level, number, h.number.clone()))
                    .collect();
                this.outline = outline;
                cx.notify();
            });
        }));
    }

    /// rtex copies each installed layout to bg/layout-<version>.pdf; one still being written
    /// does not end with %%EOF yet. Once verified for `(layout_version, chapter)`, cache it so
    /// per-frame renders (e.g. thumbnails) avoid synchronous disk I/O.
    pub(super) fn layout_pdf(&self) -> Option<PathBuf> {
        if let Some((v, ch, p)) = &*self.cached_layout_pdf.borrow()
            && *v == self.layout_version
            && *ch == self.performance.chapter
        {
            return Some(p.clone());
        }
        let p = self
            .build()
            .join(format!("bg/layout-{}.pdf", self.layout_version));
        // only its end is read: this is on the UI thread, and a guide's PDF is tens of MB
        use std::io::{Read, Seek, SeekFrom};
        let mut file = std::fs::File::open(&p).ok()?;
        let len = file.metadata().ok()?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(1024))).ok()?;
        let mut tail = vec![];
        file.read_to_end(&mut tail).ok()?;
        if tail.windows(5).any(|w| w == b"%%EOF") {
            *self.cached_layout_pdf.borrow_mut() = Some((
                self.layout_version,
                self.performance.chapter.clone(),
                p.clone(),
            ));
            Some(p)
        } else {
            None
        }
    }

    /// The page at the top third of the view, and how many there are.
    pub fn page_position(&self) -> (u32, u32) {
        let heights = self
            .preview
            .pages
            .iter()
            .map(|(&n, dl)| (n, dl.page_height.unwrap_or(0.0)));
        (self.page_at(heights), self.preview.pages_total)
    }

    /// The PDF behind the pages on screen, including a saved preview.
    pub fn thumbnail_pdf(&self) -> Option<PathBuf> {
        if let Some(v) = &self.view {
            return v.pdf.then(|| v.file.clone());
        }
        if let Some(saved) = self.saved_up() {
            return Some(saved.pdf().to_owned());
        }
        self.tex.then(|| self.layout_pdf()).flatten()
    }

    /// `page_position` for what is on screen, which may be the saved pages.
    pub fn status_position(&self) -> (u32, u32) {
        if let Some(v) = self.view.as_ref().filter(|v| v.pdf) {
            let heights = (1..).zip(v.pages.iter().map(|(_, h)| *h as f64 * SP_PER_BP));
            return (self.page_at(heights), v.pages.len() as u32);
        }
        match self.saved_up() {
            Some(s) => {
                let total = s.sizes().len() as u32;
                (self.page_at(self.page_heights().into_iter()), total)
            }
            None => self.page_position(),
        }
    }

    /// The number and height (sp) of each page on screen.
    pub(super) fn page_heights(&self) -> Vec<(u32, f64)> {
        match self.saved_up() {
            Some(s) => (1..).zip(s.sizes().iter().map(|s| s.1)).collect(),
            None => self
                .preview
                .pages
                .iter()
                .map(|(&n, dl)| (n, dl.page_height.unwrap_or(0.0)))
                .collect(),
        }
    }

    /// The page of these (number, height in sp) at the top third of the view.
    fn page_at(&self, pages: impl Iterator<Item = (u32, f64)>) -> u32 {
        let mark =
            -f32::from(self.scroll.offset().y) + f32::from(self.scroll.bounds().size.height) / 3.0;
        let mut y = PAGES_TOP;
        let mut last = 0;
        for (n, height) in pages {
            y += self.page_h(height) + PAGE_GAP;
            last = n;
            if y > mark {
                break;
            }
        }
        last
    }
}

/// What a test sees of what rtex is told, with no rtex.
#[cfg(test)]
impl Doc {
    /// An rtex that never runs: it only takes what it is sent.
    pub(crate) fn start_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        engine::hold(self.build());
        self.rtex = None;
        self.start_engine(window, cx);
    }

    /// What it was sent since this was last asked, but for the blocks' places asked for.
    pub(crate) fn sent(&mut self) -> Vec<serde_json::Value> {
        let mut sent = self.rtex.as_mut().expect("an rtex").sent();
        sent.retain(|v| v["cmd"] != "spans");
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::{Doc, push_log};
    use crate::engine::{Diagnostic, Msg};
    use crate::ui::editor::{QuitExport, typing::tests::doc_of};
    use crate::{engine, ui::settings::AppSettings};
    use gpui_kit::TestAppContext;

    /// A layout that LaTeX runs again for (the numbers in it are not right yet) has the text, and
    /// is not the end of the run.
    #[gpui_kit::test]
    fn a_layout_to_be_run_again_is_not_the_last(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-again-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tex = "\\begin{document}\nSee \\ref{a}.\n\\end{document}\n";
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
        cx.run_until_parked();
        let layout = |layout_version, again| engine::Msg::Layout {
            pages: serde_json::from_str(r#"[{"page": 1, "dl": {}}]"#).unwrap(),
            pages_total: 1,
            placements: vec![],
            layout_version,
            stale_since: None,
            again,
            source_revision: 1,
        };
        doc.update_in(cx, |d, window, cx| {
            d.on_msg(engine::Msg::Compiling, window, cx);
            assert!(d.text_behind());
            d.on_msg(layout(1, true), window, cx);
            assert!(!d.text_behind(), "what waits for the text alone goes on");
            assert!(d.compiling && d.full_since.is_some() && d.kept_revision.is_none());
            d.on_msg(layout(2, false), window, cx);
            assert!(!d.compiling && d.full_since.is_none() && d.kept_revision.is_some());
            d.on_msg(layout(3, true), window, cx);
            d.on_msg(engine::Msg::Compiling, window, cx);
            assert!(d.text_behind(), "a run for a later edit");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_log_drops_its_older_half_at_whole_lines() {
        let mut log = String::new();
        for i in 0..10 {
            push_log(&mut log, &format!("line {i} é"), 40);
        }
        assert!(log.len() <= 40, "{log:?}");
        assert!(log.ends_with("line 9 é\n"));
        assert!(log.starts_with("line "), "cut at a line start: {log:?}");
    }

    /// A half-typed `\label` writes an `.aux` that fails every run that reads it: it goes, and the
    /// pages are made again.
    #[gpui_kit::test]
    fn a_run_an_aux_broke_starts_without_it(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-aux-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "Words.", cx);
        let bg = dir.join("build").join("bg");
        let files = ["ch/two.aux", "main.aux", "other.aux"];
        for (message, broken) in [
            ("Undefined control sequence.", None),
            (
                "/cache/0f/bg/pass-0/main.aux:3: Missing \\endcsname inserted.",
                Some("main.aux"),
            ),
            (
                r"C:\Users\me\AppData\Local\0f\bg\pass-1\main.aux:3: Missing \endcsname inserted.",
                Some("main.aux"),
            ),
            (
                "/cache/0f/bg/pass-1/ch/two.aux:1: Missing \\endcsname inserted.",
                Some("ch/two.aux"),
            ),
        ] {
            for pass in ["pass-0", "pass-1"] {
                std::fs::create_dir_all(bg.join(pass).join("ch")).unwrap();
                for f in files {
                    std::fs::write(bg.join(pass).join(f), "\\relax").unwrap();
                }
            }
            doc.update_in(cx, |d, window, cx| {
                d.performance.chapter = Some(dir.clone());
                d.start_held(window, cx);
                d.sent();
                let error = Diagnostic {
                    severity: "error".into(),
                    file: None,
                    line: None,
                    message: message.into(),
                    context: None,
                };
                d.on_msg(Msg::Diagnostics(vec![error]), window, cx);
                d.on_msg(Msg::Failed, window, cx);
                let sent = d.sent();
                let runs = sent.iter().filter(|v| v["cmd"] == "request_layout");
                assert_eq!(runs.count(), usize::from(broken.is_some()), "{message}");
            });
            for pass in ["pass-0", "pass-1"] {
                let gone = files.iter().filter(|f| !bg.join(pass).join(f).exists());
                let gone: Vec<&str> = gone.copied().collect();
                assert_eq!(gone, Vec::from_iter(broken), "{pass} after {message}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn the_layouts_pdf_is_the_newest_whole_one(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-layout-pdf-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "Words.", cx);
        let bg = dir.join("build").join("bg");
        std::fs::create_dir_all(&bg).unwrap();
        let (one, two) = (bg.join("layout-1.pdf"), bg.join("layout-2.pdf"));
        doc.update(cx, |d, _| {
            d.performance.chapter = Some(dir.clone());
            d.layout_version = 1;
            std::fs::write(&one, "%PDF-1.7\n%%EOF\n").unwrap();
            assert_eq!(d.layout_pdf(), Some(one));
            d.layout_version = 2;
            assert_eq!(d.layout_pdf(), None, "not there yet");
            std::fs::write(&two, "%PDF-1.7\n").unwrap();
            assert_eq!(d.layout_pdf(), None, "still being written");
            std::fs::write(&two, "%PDF-1.7\n%%EOF\n").unwrap();
            assert_eq!(d.layout_pdf(), Some(two));
            d.performance.chapter = Some(dir.join("another"));
            assert_eq!(d.layout_pdf(), None, "another chapter's pages");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn a_failed_run_ends_the_quit(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-quit-failed-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "Words.", cx);
        for msg in [Msg::Failed, Msg::Exited("gone".into())] {
            doc.update_in(cx, |d, window, cx| {
                (d.quit_runs, d.quit_export) = (2, QuitExport::Wanted);
                let after = format!("{msg:?}");
                d.on_msg(msg, window, cx);
                assert!(!d.quit_compiling(), "still waiting after {after}");
            });
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// LaTeX makes no page of it, which rtex tells as a failed run.
    #[gpui_kit::test]
    #[ignore = "bug A23: a failed run of an empty document leaves the quit waiting"]
    fn an_empty_document_does_not_hold_up_the_quit(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-quit-empty-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "", cx);
        doc.update_in(cx, |d, window, cx| {
            d.quit_runs = 2;
            d.on_msg(Msg::Failed, window, cx);
            assert!(!d.quit_compiling(), "the quit still waits for a run");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
