// What a tab costs, and what keeps that down: the budget its page images are kept within, the times
// runs took, one chapter typeset alone, and rtex stopped in a tab not used.
use super::*;
use std::fs;

#[derive(Default)]
pub(crate) struct Performance {
    pub(super) chapter: Option<PathBuf>,
    pub(super) generation: u64,
    pub(super) wanted: BTreeSet<u32>,
    pub(super) coalesced: u64,
    pub(super) spans_again: bool,
    pub(super) hits: u64,
    /// The figures each page was last drawn with, and their files as they were then.
    pub(super) figures: HashMap<u32, Vec<(PathBuf, Option<render::Stamp>)>>,
    pub budget_mb: usize,
    pub(super) raster_key: Option<(u32, Option<render::DarkPaper>)>,
    pub(super) samples: std::collections::VecDeque<u64>,
    pub(super) last_used: Option<Instant>,
    pub(super) suspended: bool,
    latency: Option<Duration>,
    answered: u64,
}

impl Performance {
    pub(super) fn budget(&self) -> usize {
        self.limit() * 1024 * 1024
    }
    pub fn limit(&self) -> usize {
        if self.budget_mb == 0 {
            96
        } else {
            self.budget_mb
        }
    }
    pub(super) fn answer(&mut self, at: Instant, sent: u64, expected: u64, revision: u64) {
        if sent != 0 && sent != self.answered && revision >= expected {
            self.latency = Some(at.elapsed());
            self.answered = sent;
        }
    }
}

impl Doc {
    pub fn chapter_only(&self) -> bool {
        self.performance.chapter.is_some()
    }
    pub fn toggle_chapter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.leave(w, cx);
        let error = |d: &mut Doc, msg: &str, cx: &mut Context<Doc>| {
            d.status = msg.to_owned();
            cx.notify();
        };
        if !self.tex || self.exporting.is_some() {
            return error(self, "Finish exporting or open a TeX chapter first", cx);
        }
        let old = self.performance.chapter.take();
        if old.is_none() {
            let main = document::main_for(&self.root, &self.path);
            if main == self.path || document::preamble::begin_document(&self.source).is_some() {
                return error(self, "Open an included chapter to use Chapter Only", cx);
            }
            let Ok(text) = fs::read_to_string(self.root.join(main)) else {
                return error(self, "Cannot read the main file", cx);
            };
            let Some(wrapper) = chapters::wrapper(&text) else {
                return error(self, "Cannot find the main preamble", cx);
            };
            let base = engine::build_dir(&self.root, &self.path);
            let dir = base.join(format!(
                "chapter-{}-{}",
                std::process::id(),
                self.performance.generation
            ));
            if let Err(e) = fs::create_dir_all(base)
                .and_then(|_| fs::create_dir(&dir))
                .and_then(|_| fs::write(dir.join("preview.tex"), wrapper))
                .and_then(|_| fs::write(dir.join("chapter.tex"), self.source.as_str()))
            {
                return error(self, &format!("Could not prepare chapter preview. {e}"), cx);
            }
            self.performance.chapter = Some(dir);
        }
        engine::Rtex::shutdown_async(self.rtex.take());
        self._tasks.clear();
        if let Some(dir) = old {
            cx.background_executor()
                .spawn(async move {
                    let _ = fs::remove_dir_all(dir);
                })
                .detach();
        }
        self.performance.generation += 1;
        self.performance.answered = 0;
        self.refresh_task = None;
        self.toc_task = None;
        self.release_images(w);
        self.inflight.clear();
        self.preview = Default::default();
        self.saved = None;
        self.blocks = Default::default();
        self.layout_version = 0;
        self.full_since = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.start_engine(w, cx);
        cx.notify();
    }
    pub fn metrics(&self) -> Vec<String> {
        let bytes: u64 = self
            .images
            .values()
            .map(|i| {
                let s = i.img.size(0);
                s.width.0 as u64 * s.height.0 as u64 * 4
            })
            .sum();
        let time = |d: Option<Duration>| {
            d.map_or("Waiting for a result".into(), |t| {
                format!("{:.1} ms", t.as_secs_f64() * 1000.)
            })
        };
        vec![
            format!(
                "{}   ·   {}",
                self.name(),
                crate::ui::count(self.status_position().1 as usize, "page", "pages")
            ),
            format!("Last full compile    {}", time(self.last_full)),
            format!(
                "Last edit to engine reply    {}",
                time(self.performance.latency)
            ),
            format!(
                "Page images    {}   ·   {:.1} MiB",
                self.images.len(),
                bytes as f64 / 1048576.
            ),
            format!(
                "Pending renders    {}   ·   Disk hits    {}",
                self.inflight.len(),
                self.performance.hits
            ),
            format!(
                "Redundant span requests avoided    {}",
                self.performance.coalesced
            ),
        ]
    }
}

impl Drop for Performance {
    fn drop(&mut self) {
        if let Some(dir) = self.chapter.take() {
            let _ = std::thread::Builder::new().spawn(move || {
                let _ = fs::remove_dir_all(dir);
            });
        }
    }
}

impl Doc {
    pub fn touch_tab(&mut self) {
        self.performance.last_used = Some(Instant::now())
    }
    pub fn engine_live(&self) -> bool {
        self.rtex.is_some()
    }
    pub fn idle_order(&self) -> Option<Instant> {
        self.performance.last_used
    }
    pub fn can_pause(&self) -> bool {
        !self.dirty
            && !self.compiling
            && self.exporting.is_none()
            && self.quit_runs == 0
            && self.active.is_none()
            && self.spans_pending == 0
            && !self.chapter_only()
    }
    pub fn park(&mut self, keep: bool, w: &mut Window, c: &mut Context<Self>) {
        if !self.tex {
            return;
        }
        if !self.images.is_empty() || !self.inflight.is_empty() || self.live.is_some() {
            self.performance.generation += 1;
            self.inflight.clear();
            self.performance.wanted.clear();
            self.release_images(w);
        }
        if !keep && self.engine_live() && self.can_pause() {
            self._tasks.clear();
            engine::Rtex::shutdown_async(self.rtex.take());
            self.refresh_task = None;
            self.performance.suspended = true;
            self.status = "Paused while inactive".into();
            c.notify();
        }
    }
    pub fn resume_warm(&mut self, w: &mut Window, c: &mut Context<Self>) {
        if (self.deferred || self.performance.suspended)
            && self.tex
            && !self.engine_live()
            && !self.engine_failed
        {
            self.start_engine(w, c);
            c.notify();
        }
    }
    pub fn apply_profile(
        &mut self,
        budget: usize,
        restart: bool,
        w: &mut Window,
        c: &mut Context<Self>,
    ) {
        self.performance.budget_mb = budget;
        if restart && self.tex && self.engine_live() && self.exporting.is_none() {
            engine::Rtex::shutdown_async(self.rtex.take());
            self.start_engine(w, c);
        }
        c.notify();
    }
    pub fn restore_series(&mut self, values: &[u64]) {
        self.performance.samples = values
            .iter()
            .copied()
            .filter(|v| (1..=86400000).contains(v))
            .take(30)
            .collect();
    }
    pub fn compile_series(&self) -> Vec<u64> {
        self.performance.samples.iter().copied().collect()
    }
    pub fn timing_label(&self) -> String {
        let series = self.compile_series();
        let Some((&last, previous)) = series.split_last() else {
            return "Waiting for a complete run".into();
        };
        if previous.len() < 3 {
            return format!("{last} ms · collecting baseline");
        }
        let mut earlier = previous.to_vec();
        earlier.sort_unstable();
        let median = earlier[earlier.len() / 2].max(1);
        let delta = (last as f64 / median as f64 - 1.) * 100.;
        let flag = if delta > 25. && last > median + 100 {
            " · slower than baseline"
        } else {
            ""
        };
        format!("{last} ms · median {median} ms · {delta:+.0}%{flag}")
    }
}
