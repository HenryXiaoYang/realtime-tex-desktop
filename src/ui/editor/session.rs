// Keeping a Doc in step with its rtex session: layouts and live paragraphs in, page images and
// the formula preview out.
use super::*;

/// How long a failed full run stays failed before the notification says so.
const TYPESET_NOTICE_AFTER: Duration = Duration::from_secs(2);
/// How long the pages stay as they are before the words on them are counted again.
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
                self.find_fonts(cx);
                // a layout with the latest edit in it: kept for the next time the file is opened
                if stale_since.is_none() && source_revision >= self.expected_revision() {
                    self.keep_pages(cx);
                    self.kept_revision = Some(source_revision);
                }
                self.status.clear();
                self.compiling = stale_since.is_some();
                if self.compiling {
                    self.full_run_started();
                }
                // a full run that caught up with the source
                if stale_since.is_none() {
                    self.full_run_done();
                    self.numbers_came(source_revision);
                    self.read_toc(cx);
                    self.quit_run_done(cx);
                    self.image_pending = None;
                }
                if std::mem::take(&mut self.typeset_failed) {
                    self.typeset_notice = None;
                    self.notices.push(Notice::Typeset);
                }
                self.room_seen(
                    stale_since.map_or(source_revision, |s| s.saturating_sub(1)),
                    true,
                );
                // behind the source, it has not the typed text yet
                if stale_since.is_none() {
                    self.overlay_seen(source_revision);
                }
            }
            engine::Msg::Paragraph {
                par_id,
                removed,
                dl,
                fragments,
                source_revision,
            } => {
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
                rebuild = self.spans != spans;
                if rebuild {
                    self.spans = spans;
                }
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
                self.quit_export = QuitExport::No;
                self.image_pending = None;
                self.clear_broken_aux();
            }
            engine::Msg::Compiling => {
                self.compiling = true;
                self.full_run_started();
            }
            engine::Msg::Exported { path, ok } => {
                // an earlier export's answer (rtex echoes the path asked for) leaves the bar
                // of the one under way
                let earlier = matches!((&path, &self.exporting),
                    (Some(p), Some(e)) if Path::new(p) != e.out);
                if !earlier {
                    self.export_ended(path.is_some());
                }
                // the export a quit asked for is no time to open a viewer
                let quitting = !earlier
                    && std::mem::replace(&mut self.quit_export, QuitExport::No)
                        == QuitExport::Asked;
                if let Some(p) = path {
                    let open = !earlier && !quitting && AppSettings::get(cx).open_after_export;
                    if !earlier {
                        self.status = "Validating PDF…".into();
                    }
                    let generation = self.export_generation;
                    let file = p.clone();
                    let check = cx.background_executor().spawn(async move {
                        std::fs::read(file)
                            .map_err(|e| e.to_string())
                            .and_then(viewer::validate_export)
                    });
                    cx.spawn(async move |this, cx| {
                        let result = check.await;
                        let _ = this.update(cx, |d, cx| {
                            if d.export_generation != generation {
                                return;
                            }
                            let name = Path::new(&p)
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy();
                            let status = match result {
                                Err(why) => {
                                    let what = format!("Couldn’t validate {name}");
                                    d.notices.push(Notice::Failed {
                                        what: what.clone(),
                                        why,
                                    });
                                    what
                                }
                                Ok(n) => {
                                    if open && d.exporting.is_none() {
                                        cx.open_with_system(Path::new(&p));
                                    }
                                    d.notices.push(Notice::Exported {
                                        path: Some(p.clone()),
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
                    })
                    .detach();
                } else {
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
                self.quit_export = QuitExport::No;
                self.export_ended(false);
                self.full_since = None;
                // no typeset is coming: the handles come back
                self.image_pending = None;
            }
        }
        if rebuild {
            self.blocks = document::blocks(&self.spans, &self.source, &self.preview);
            self.maps.borrow_mut().clear();
            self.blocks_changed();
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
            let path = &p.message[..p.message.find(".aux:")? + 4];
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
    fn build(&self) -> PathBuf {
        match &self.performance.chapter {
            Some(dir) => dir.join("build"),
            None => engine::build_dir(&self.root, &self.path),
        }
    }

    /// The files of the pages' fonts looked up before they are needed: a page drawn from the
    /// PDF needs none until a line is typed on it.
    fn find_fonts(&self, cx: &mut Context<Self>) {
        let pages: Vec<_> = self.preview.pages.values().cloned().collect();
        let fonts = self.resources.clone();
        cx.background_executor()
            .spawn(async move {
                render::prepare_ahead(&fonts, pages.iter().flat_map(|dl| dl.fonts.values()));
            })
            .detach();
    }

    /// The words recounted once the pages have stopped changing for a moment.
    fn count_words_later(&mut self, cx: &mut Context<Self>) {
        self.words_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WORDS_AFTER).await;
            // Rows share their display lists. Snapshot the references on the UI
            // thread and decode glyphs off it. A newer reply replaces this task.
            let Ok((blocks, total)) =
                this.update(cx, |d, _| (d.blocks.clone(), d.preview.pages_total))
            else {
                return;
            };
            let words = cx
                .background_executor()
                .spawn(async move {
                    pages::printed_pages(&blocks)
                        .iter()
                        .filter(|(page, _)| (1..=total).contains(page))
                        .flat_map(|(_, parts)| parts)
                        .map(|text| document::spell::count(text))
                        .sum::<usize>()
                })
                .await;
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

    pub(super) fn bump(&mut self, pages: BTreeSet<u32>) {
        for p in pages {
            *self.versions.entry(p).or_default() += 1;
        }
    }

    /// Rasterize pages near the viewport whose image is missing, outdated or at another zoom;
    /// let go of those further out (a page each is megabytes). While a zoom goes on, only pages
    /// with no image at all are rasterized, and nothing is let go of.
    pub(super) fn ensure_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settling = self.settling.is_some();
        let scale = self.zoom as f64 * window.scale_factor() as f64 / SP_PER_BP;
        let dark = self.dark_pages(cx).then_some(crate::render::DARK);
        // the key holds the paper too, so a theme switch redraws every page
        let zkey = ((scale * 1e6) as u32, dark);
        self.performance.raster_key = Some(zkey);
        if self.live.as_ref().is_some_and(|l| l.2 != dark) {
            if let Some((old, ..)) = self.live.take() {
                let _ = window.drop_image(old);
            }
            self.render_live(window, cx);
        }
        let mut y = PAGES_TOP;
        let saved = self.saved_up().map(|s| s.pdf().to_path_buf());
        let preview_page = self.reference_page();
        let generation = self.performance.generation;
        let scale_factor = window.scale_factor();
        let mut wanted = BTreeSet::new();
        for (n, height) in self.page_heights() {
            let h = page_px(height, self.zoom);
            let page_width = self
                .preview
                .pages
                .get(&n)
                .and_then(|dl| dl.page_width)
                .map(|v| page_px(v, self.zoom))
                .unwrap_or(h);
            let (near, kept) = self.page_window(y, h, page_width, scale_factor);
            if kept || preview_page == Some(n) {
                wanted.insert(n);
            }
            let pin = preview_page == Some(n);
            y += h + PAGE_GAP;
            // one job a page, whatever its zoom: the zoom is another on every frame
            if settling
                && (!near
                    || self.images.contains_key(&n)
                    || self.inflight.iter().any(|job| job.0 == n))
            {
                continue;
            }
            if !pin
                && !kept
                && let Some(old) = self.images.remove(&n)
            {
                let _ = window.drop_image(old.img);
            }
            let v = self.versions.get(&n).copied().unwrap_or(0);
            if (!near && !pin)
                || self.images.get(&n).is_some_and(|im| im.key == (v, zkey))
                || !self.inflight.insert((n, v, zkey))
            {
                continue;
            }
            // Cap raster jobs waiting for the shared renderer. Retire stale jobs
            // before admitting more, including during rapid scrolling.
            if self.inflight.len() > 4 {
                self.inflight.remove(&(n, v, zkey));
                continue;
            }
            let job = match &saved {
                Some(pdf) => self.saved_job(n, pdf, scale, dark),
                None => self.page_job(n, scale, dark),
            };
            let Some(job) = job else {
                self.inflight.remove(&(n, v, zkey));
                continue;
            };
            let key = saved
                .as_ref()
                .and_then(|path| self.saved_up().map(|s| (path.clone(), s.fingerprint)));
            let fonts = self.resources.clone();
            let task = cx.background_executor().spawn(async move {
                performance::raster(key, n, &job, || {
                    render::render(&mut fonts.lock().unwrap_or_else(|e| e.into_inner()), &job)
                })
            });
            cx.spawn_in(window, async move |this, cx| {
                let ((w, h, data), hit) = task.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if generation != this.performance.generation {
                        return;
                    }
                    this.inflight.remove(&(n, v, zkey));
                    if !this.performance.wanted.contains(&n)
                        || this.performance.raster_key != Some(zkey)
                    {
                        cx.notify();
                        return;
                    }
                    if hit {
                        this.performance.hits += 1;
                    }
                    if this.versions.get(&n).copied().unwrap_or(0) != v {
                        // outdated: redraw, so the next frame asks for the current version
                        cx.notify();
                        return;
                    }
                    let img = to_image(w, h, data);
                    if let Some(old) = this.images.insert(
                        n,
                        PageImage {
                            img,
                            key: (v, zkey),
                        },
                    ) {
                        let _ = window.drop_image(old.img);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        self.performance.wanted = wanted;
    }

    /// Like `near_view`, further bounded by the page-raster memory budget at high zoom/DPI
    /// while always keeping currently visible pages eligible.
    pub(super) fn page_window(
        &self,
        y: f32,
        h: f32,
        page_width: f32,
        scale_factor: f32,
    ) -> (bool, bool) {
        let (near, kept) = self.near_view(y, h);
        let view_h = f32::from(self.scroll.bounds().size.height).max(1000.);
        let top = -f32::from(self.scroll.offset().y);
        let estimate = h * page_width * scale_factor.powi(2) * 4.;
        let band = (self.performance.budget() as f32 / estimate.max(1.) * h - view_h).max(0.) / 2.;
        let inside = |extra: f32| y + h > top - extra && y < top + view_h + extra;
        let visible = inside(0.);
        (
            (near && inside(band * 0.6)) || visible,
            (kept && inside(band)) || visible,
        )
    }

    /// For a page `h` px tall at `y` in the scrolled pages: whether it is near enough to the
    /// view to be drawn (a viewport above, two below where reading goes), and to be kept once
    /// drawn (a viewport further, so a little scrolling back does not draw it again).
    pub(super) fn near_view(&self, y: f32, h: f32) -> (bool, bool) {
        let view_h = f32::from(self.scroll.bounds().size.height).max(1000.0);
        let view_top = -f32::from(self.scroll.offset().y);
        let within = |n: f32| y + h > view_top - n * view_h && y < view_top + (n + 1.0) * view_h;
        (within(1.0), within(2.0))
    }

    /// What draws live page `n`.
    pub(super) fn page_job(
        &self,
        n: u32,
        scale: f64,
        dark: Option<render::DarkPaper>,
    ) -> Option<render::Job> {
        let dl = self.preview.pages.get(&n)?;
        let (mut rows, live, clear) = self.preview.page_parts(n);
        // a degraded page (TikZ…) comes from the layout's PDF, with live rows drawn over it
        let pdf = self
            .preview
            .inexact
            .contains(&n)
            .then(|| self.layout_pdf())
            .flatten();
        if pdf.is_some() {
            rows.clear();
        }
        rows.extend(live);
        Some(render::Job {
            rows,
            other: Some(dl.clone()),
            region: [
                0.0,
                0.0,
                dl.page_width.unwrap_or(40258437.0),
                dl.page_height.unwrap_or(52099153.0),
            ],
            scale,
            clear: if pdf.is_some() { clear } else { vec![] },
            pdf: pdf.zip(n.checked_sub(1).map(|i| i as usize)),
            dark,
        })
    }

    /// The live typeset result of the block being edited, shown under its source.
    pub(super) fn render_live(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // the formula editor has no result under it: the page itself shows it
        if self.active.as_ref().is_some_and(|a| a.in_panel()) {
            return;
        }
        let Some(b) = self.active_block() else { return };
        let rows: Vec<render::Row> = b.rows.iter().map(|r| r.row.clone()).collect();
        let Some(bbox) = union(b.rows.iter().map(|r| r.bbox)) else {
            return;
        };
        let pad = 2.0 * 65536.0;
        let region = [
            bbox[0] - pad,
            bbox[1] - pad,
            bbox[2] - bbox[0] + 2.0 * pad,
            bbox[3] - bbox[1] + 2.0 * pad,
        ];
        let dark = self.dark_pages(cx).then_some(crate::render::DARK);
        let job = render::Job {
            rows,
            other: None,
            region,
            scale: self.zoom as f64 * window.scale_factor() as f64 / SP_PER_BP,
            pdf: None,
            clear: vec![],
            dark,
        };
        let fonts = self.resources.clone();
        let task = cx.background_executor().spawn(async move {
            render::render(&mut fonts.lock().unwrap_or_else(|e| e.into_inner()), &job)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (w, h, data) = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some((old, ..)) = this.live.replace((to_image(w, h, data), region, dark)) {
                    let _ = window.drop_image(old);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Pages on dark paper: the dark theme, unless the settings keep pages white.
    pub(super) fn dark_pages(&self, cx: &App) -> bool {
        palette::dark_pages(cx)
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
            y += page_px(height, self.zoom) + PAGE_GAP;
            last = n;
            if y > mark {
                break;
            }
        }
        last
    }
}

#[cfg(test)]
mod tests {
    use super::push_log;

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
}
