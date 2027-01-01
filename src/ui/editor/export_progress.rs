// How far a PDF export has got. rtex says nothing between being asked for a PDF and having
// written it, so the bar is an estimate: the time this document's last export took, else the
// time of its last full LaTeX run (an export is one), filled up to most of the way and left
// there until the PDF is written.
use super::*;
use std::sync::LazyLock;

/// How often the bar and its time move on.
const TICK: Duration = Duration::from_millis(250);
/// The bar stops here until the PDF is written: an estimate is never "done".
const MOST: f32 = 0.95;

/// What each document's last export took this session, by its main file: the next one goes
/// by it, whatever the PDF is called.
static TAKEN: LazyLock<Mutex<HashMap<PathBuf, Duration>>> = LazyLock::new(Default::default);

/// An export under way.
pub(super) struct Exporting {
    pub(super) out: PathBuf,
    /// The document's main file, its export timed under it.
    main: PathBuf,
    since: Instant,
    estimate: Option<Duration>,
    /// Redraws while it runs, so the bar moves on.
    _tick: Task<()>,
}

/// An export's place on the bar (None: no estimate, the bar only shows it is working) and the
/// words for the time: "about 3 s left" (at least 1 s while the estimate runs), "almost done"
/// past it, "4 s so far" with no estimate ("" in the first second).
pub fn progress(elapsed: Duration, estimate: Option<Duration>) -> (Option<f32>, String) {
    match estimate.filter(|e| !e.is_zero()) {
        Some(e) => {
            let part = (elapsed.as_secs_f32() / e.as_secs_f32()).min(MOST);
            let left = e.saturating_sub(elapsed);
            let words = if left.is_zero() {
                "almost done".into()
            } else {
                format!("about {} left", seconds(left.as_secs_f32().ceil() as u64))
            };
            (Some(part), words)
        }
        None => match elapsed.as_secs() {
            0 => (None, String::new()),
            s => (None, format!("{} so far", seconds(s))),
        },
    }
}

fn seconds(s: u64) -> String {
    match s {
        s if s >= 60 => format!("{} min {} s", s / 60, s % 60),
        s => format!("{s} s"),
    }
}

impl Doc {
    /// rtex was asked for a PDF at `out`: the bar starts.
    pub(super) fn export_started(&mut self, out: &Path, cx: &mut Context<Self>) {
        self.export_generation += 1;
        let main = self.root.join(document::main_for(&self.root, &self.path));
        let estimate = TAKEN
            .lock()
            .ok()
            .and_then(|t| t.get(&main).copied())
            .or(self.last_full);
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        self.exporting = Some(Exporting {
            out: out.to_path_buf(),
            main,
            since: Instant::now(),
            estimate,
            _tick: tick,
        });
    }

    /// The export is over (`written`: a PDF came of it, whose time the next export goes by).
    pub(super) fn export_ended(&mut self, written: bool) {
        let Some(e) = self.exporting.take() else {
            return;
        };
        if written && let Ok(mut t) = TAKEN.lock() {
            t.insert(e.main, e.since.elapsed());
        }
    }

    /// A full LaTeX run started (one already timed goes on).
    pub(super) fn full_run_started(&mut self) {
        self.full_since.get_or_insert_with(Instant::now);
        self.numbers_left = false;
    }

    /// Whether a full run is under way whose text the pages do not have yet.
    pub(super) fn text_behind(&self) -> bool {
        self.compiling && !self.numbers_left
    }

    /// The pages caught up with the source: the full run that did it is timed.
    pub(super) fn full_run_done(&mut self) {
        if let Some(since) = self.full_since.take() {
            let duration = since.elapsed();
            self.last_full = Some(duration);
            if !self.chapter_only() {
                let samples = &mut self.performance.samples;
                if samples.len() >= 30 {
                    samples.pop_front();
                }
                samples.push_back(duration.as_millis().max(1) as u64);
            }
        }
    }

    /// The export under way, for the status bar: its place on the bar (None while there is
    /// no estimate) and what to say, "Exporting main.pdf… about 3 s left".
    pub fn export_progress(&self) -> Option<(Option<f32>, String)> {
        let e = self.exporting.as_ref()?;
        let (part, time) = progress(e.since.elapsed(), e.estimate);
        let name = e
            .out
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().to_string());
        let time = if time.is_empty() {
            time
        } else {
            format!(" {time}")
        };
        let words = if self.quit_export == QuitExport::Asked {
            format!("Exporting {name} before quitting…{time} (⌘Q again quits now)")
        } else {
            format!("Exporting {name}…{time}")
        };
        Some((part, words))
    }
}

#[cfg(test)]
mod tests {
    use super::progress;
    use std::time::Duration;

    fn s(n: f32) -> Duration {
        Duration::from_secs_f32(n)
    }

    #[test]
    fn the_bar_goes_by_the_estimate_and_stops_short_of_the_end() {
        assert_eq!(
            progress(s(0.0), Some(s(8.0))),
            (Some(0.0), "about 8 s left".into())
        );
        assert_eq!(
            progress(s(2.0), Some(s(8.0))),
            (Some(0.25), "about 6 s left".into())
        );
        // a part of a second left counts as one
        assert_eq!(progress(s(5.5), Some(s(8.0))).1, "about 3 s left");
        // under a second left is still "about 1 s", however short the estimate
        assert_eq!(progress(s(7.5), Some(s(8.0))).1, "about 1 s left");
        assert_eq!(
            progress(s(0.0), Some(s(0.6))),
            (Some(0.0), "about 1 s left".into())
        );
        // past it
        assert_eq!(progress(s(8.0), Some(s(8.0))).1, "almost done");
        // longer than the estimate: most of the way, not done
        assert_eq!(
            progress(s(20.0), Some(s(8.0))),
            (Some(0.95), "almost done".into())
        );
        assert_eq!(progress(s(0.0), Some(s(130.0))).1, "about 2 min 10 s left");
    }

    #[gpui_kit::test]
    fn an_earlier_exports_answer_leaves_the_bar_of_the_one_under_way(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use super::Doc;
        use crate::ui::settings::AppSettings;
        let dir = std::env::temp_dir().join(format!("rtd-export-twice-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "words\n").unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|window, cx| {
            Doc::new(dir.clone(), "a.txt".into(), Default::default(), window, cx)
        });
        let (one, two) = (dir.join("one.pdf"), dir.join("two.pdf"));
        doc.update(cx, |d, cx| {
            d.export_started(&one, cx);
            d.export_started(&two, cx);
        });
        let exported = |p: &std::path::Path| crate::engine::Msg::Exported {
            path: Some(p.to_string_lossy().to_string()),
            ok: true,
        };
        doc.update_in(cx, |d, window, cx| d.on_msg(exported(&one), window, cx));
        let bar = cx.read(|cx| doc.read(cx).export_progress());
        assert!(
            bar.is_some_and(|b| b.1.contains("two.pdf")),
            "still exporting two.pdf"
        );
        doc.update_in(cx, |d, window, cx| d.on_msg(exported(&two), window, cx));
        assert!(cx.read(|cx| doc.read(cx).export_progress()).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn a_cut_short_pdf_is_not_announced(cx: &mut gpui_kit::TestAppContext) {
        use crate::ui::editor::{Notice, blank_pdf, typing::tests::doc_of};
        let dir = std::env::temp_dir().join(format!("rtd-export-cut-{}", std::process::id()));
        let (doc, cx) = doc_of(&dir, "Words.", cx);
        let out = dir.join("main.pdf");
        let whole = blank_pdf(2);
        // as a disk that fills up leaves it
        for (pdf, good) in [(&whole[..], true), (&whole[..whole.len() - 5], false)] {
            std::fs::write(&out, pdf).unwrap();
            let exported = crate::engine::Msg::Exported {
                path: Some(out.to_string_lossy().to_string()),
                ok: true,
            };
            doc.update_in(cx, |d, window, cx| {
                d.notices.clear();
                d.on_msg(exported, window, cx);
            });
            cx.run_until_parked();
            doc.update(cx, |d, _| match &d.notices[..] {
                [Notice::Exported { ok: true, .. }] if good => {}
                [Notice::Failed { .. }] if !good => {}
                _ => panic!("whole: {good}, said: {}", d.status),
            });
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_no_estimate_the_time_so_far() {
        assert_eq!(progress(s(0.4), None), (None, String::new()));
        assert_eq!(progress(s(4.2), None), (None, "4 s so far".into()));
        assert_eq!(progress(s(4.2), Some(Duration::ZERO)).1, "4 s so far");
    }
}
