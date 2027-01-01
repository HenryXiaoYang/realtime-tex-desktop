// The last typeset pages, shown while a document reopens: rtex's first layout of a heavy document
// takes minutes, and the last layout's PDF is what it will most likely send again. rtex deletes
// its layout PDFs as it starts, so a copy is kept beside them with a note of what it was typeset
// from. The saved pages are drawn apart from the live preview, which stays empty until rtex
// answers: nothing that edits, selects or hit-tests can reach them.

use super::*;
use crate::engine;
use crate::render;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Error, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

/// The folder of the copy in a document's build folder, which rtex leaves alone.
pub(super) const DIR: &str = "last";
const PDF: &str = "pages.pdf";
const NOTE: &str = "pages.json";
/// The most of a project that is looked through: past it a copy counts as not matching.
const MOST_FILES: usize = 5000;
// Older records used an extension allowlist. They cannot prove that a data
// file, an extensionless input or a custom package has not changed.
const RECORD_VERSION: u8 = 1;

/// What a layout was typeset from.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(super) struct Record {
    #[serde(default)]
    version: u8,
    /// The edited file's text.
    source: u64,
    /// The project's other input files; None when there are too many to look at.
    inputs: Option<Vec<Input>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Input {
    path: PathBuf,
    len: u64,
    /// Nanoseconds since 1970.
    written: u128,
}

impl Record {
    pub(super) fn matches(&self, now: &Record) -> bool {
        self.inputs.is_some() && self == now
    }
}

/// The record of typesetting `file` (relative to `root`) as `source`, the project as it is now.
pub(super) fn record(root: &Path, file: &str, source: &str) -> Record {
    // FNV-1a: the same from one build of the app to the next
    let hash = source.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    Record {
        version: RECORD_VERSION,
        source: hash,
        inputs: inputs(root, file),
    }
}

/// The files of the project LaTeX may read, but the edited one (its text is told apart) and the
/// PDF an export writes beside the main file.
fn inputs(root: &Path, file: &str) -> Option<Vec<Input>> {
    let edited = root.join(file);
    let export = root
        .join(document::main_for(root, file))
        .with_extension("pdf");
    let (mut found, mut folders, mut seen) = (vec![], vec![root.to_path_buf()], 0);
    while let Some(folder) = folders.pop() {
        for e in std::fs::read_dir(folder).ok()? {
            let e = e.ok()?;
            seen += 1;
            if seen > MOST_FILES {
                return None;
            }
            let name = e.file_name();
            if name == ".git"
                || name == ".DS_Store"
                || name.to_string_lossy().starts_with(".rtd-save-")
            {
                continue;
            }
            let path = e.path();
            if path == edited || path == export {
                continue;
            }
            let kind = e.file_type().ok()?;
            if kind.is_dir() {
                folders.push(path);
                continue;
            }
            // A linked directory may itself contain inputs. Don't follow it
            // or claim a match when its contents could not be checked.
            let m = e.metadata().ok()?;
            if kind.is_symlink() || !m.is_file() {
                return None;
            }
            let written = m
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_nanos();
            found.push(Input {
                path,
                len: m.len(),
                written,
            });
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Some(found)
}

/// Whether the PDF at `path` has been written to its end.
pub(super) fn whole(path: &Path) -> bool {
    let tail = || -> std::io::Result<Vec<u8>> {
        let mut f = std::fs::File::open(path)?;
        let len = f.metadata()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(1024)))?;
        let mut tail = vec![];
        f.read_to_end(&mut tail)?;
        Ok(tail)
    };
    tail().is_ok_and(|t| t.windows(5).any(|w| w == b"%%EOF"))
}

/// Numbers saves in the order their layouts came (rtex's layout versions restart with it).
static NEXT: AtomicU64 = AtomicU64::new(1);

/// The layout `pdf` and its record put in `dir`, the `seq`th to come in (from `NEXT`): one
/// older than the copy already there is left out. A PDF still being written is an error, and
/// leaves what was there.
pub(super) fn save(dir: &Path, pdf: &Path, record: &Record, seq: u64) -> std::io::Result<()> {
    // two saves at once would share the temporary files and could mix their halves; and they
    // can finish out of order: each folder's newest written
    static SAVING: std::sync::Mutex<BTreeMap<PathBuf, u64>> =
        std::sync::Mutex::new(BTreeMap::new());
    let mut newest = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    if newest.get(dir).is_some_and(|&n| n > seq) {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let (part, note) = (dir.join("pages.part"), dir.join("note.part"));
    // (a new name, which APFS copies by sharing the blocks)
    let _ = std::fs::remove_file(&part);
    std::fs::copy(pdf, &part)?;
    if !whole(&part) {
        let _ = std::fs::remove_file(&part);
        return Err(Error::other("the PDF is still being written"));
    }
    std::fs::write(&note, serde_json::to_vec(record)?)?;
    // the record goes first and comes last, so it is never beside another layout's PDF
    let _ = std::fs::remove_file(dir.join(NOTE));
    std::fs::rename(part, dir.join(PDF))?;
    std::fs::rename(note, dir.join(NOTE))?;
    newest.insert(dir.to_path_buf(), seq);
    Ok(())
}

/// `save`, waiting for the PDF to be written to its end (rtex says a layout is in before that).
pub(super) fn save_when_written(dir: &Path, pdf: &Path, record: &Record, seq: u64) {
    for _ in 0..20 {
        if whole(pdf) {
            let _ = save(dir, pdf, record, seq);
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub(super) struct Loaded {
    pub(super) pdf: PathBuf,
    pub(super) record: Record,
    /// Each page's width and height in sp.
    pub(super) sizes: Vec<(f64, f64)>,
}

/// The copy in `dir`, if it is there and whole.
pub(super) fn load(dir: &Path) -> Option<Loaded> {
    let record = serde_json::from_slice(&std::fs::read(dir.join(NOTE)).ok()?).ok()?;
    let pdf = dir.join(PDF);
    if !whole(&pdf) {
        return None;
    }
    let sizes = render::pdf_sizes(&pdf)?
        .into_iter()
        .map(|(w, h)| (f64::from(w) * SP_PER_BP, f64::from(h) * SP_PER_BP))
        .collect();
    Some(Loaded { pdf, record, sizes })
}

/// How long typing has paused before an out-of-date copy is brought up to date. rtex sends no
/// full layout for an edit its fast path took, so after typing the copy would stay behind.
pub(super) const REFRESH_AFTER: Duration = Duration::from_secs(20);

/// Whether to ask rtex for a full layout to keep: `kept` is the revision of the last layout
/// kept, `latest` the last edit's; `live`, whether rtex's first layout is in; `failed`, whether
/// the last run failed.
pub(super) fn refresh_wanted(kept: Option<u64>, latest: u64, live: bool, failed: bool) -> bool {
    live && !failed && kept.is_none_or(|k| k < latest)
}

/// What the pages column holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shown {
    /// No pages: what is happening.
    Placeholder,
    /// The saved pages, typeset from the files as they are.
    Updating,
    /// The saved pages, typeset from other files: older ones, or unsaved text since thrown away.
    Outdated,
    /// The saved pages, with no new ones coming.
    Failed,
    Live,
}

/// `saved`: whether the saved copy, if there is one, matches the files.
pub(super) fn shown(saved: Option<bool>, live: bool, failed: bool) -> Shown {
    match (saved, live, failed) {
        (_, true, _) => Shown::Live,
        (None, ..) => Shown::Placeholder,
        (Some(_), _, true) => Shown::Failed,
        (Some(true), ..) => Shown::Updating,
        (Some(false), ..) => Shown::Outdated,
    }
}

impl Shown {
    pub(super) fn label(self) -> Option<&'static str> {
        match self {
            Shown::Updating => Some("Last typeset pages · updating…"),
            Shown::Outdated => Some("Saved pages that don’t match the file · updating…"),
            Shown::Failed => Some("Saved pages · couldn't be updated"),
            Shown::Placeholder | Shown::Live => None,
        }
    }
}

/// The saved pages, while they are up.
pub(super) struct Saved {
    pub(super) fingerprint: u64,
    pdf: PathBuf,
    /// Each page's width and height in sp.
    sizes: Vec<(f64, f64)>,
    /// The text as it was opened, when the copy was typeset from the files as they were then.
    matched: Option<String>,
    /// Still to be fitted to the view's width, which was not known when they came.
    fit: bool,
}

impl Saved {
    pub(super) fn pdf(&self) -> &Path {
        &self.pdf
    }

    pub(super) fn sizes(&self) -> &[(f64, f64)] {
        &self.sizes
    }
}

impl Doc {
    /// The saved copy read, away from the UI: it goes up unless rtex's layout beat it.
    pub(super) fn load_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (root, path, source) = (self.root.clone(), self.path.clone(), self.source.clone());
        let read = cx.background_executor().spawn(async move {
            let loaded = load(&engine::build_dir(&root, &path).join(DIR))?;
            let matches = loaded.record.matches(&record(&root, &path, &source));
            let fingerprint = images::fingerprint(&loaded.pdf)?;
            Some((loaded, matches.then_some(source), fingerprint))
        });
        cx.spawn_in(window, async move |this, cx| {
            let Some((loaded, matched, fingerprint)) = read.await else {
                return;
            };
            let _ = this.update(cx, |d, cx| {
                if !d.chapter_only() && d.preview.pages.is_empty() {
                    d.saved = Some(Saved {
                        fingerprint,
                        pdf: loaded.pdf,
                        sizes: loaded.sizes,
                        matched,
                        fit: AppSettings::get(cx).default_zoom == Zoom::FitWidth,
                    });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The layout just in, kept for the next time the file is opened.
    pub(super) fn keep_pages(&self, cx: &mut Context<Self>) {
        if self.chapter_only() {
            return;
        }
        let (root, path, source) = (self.root.clone(), self.path.clone(), self.source.clone());
        let (version, seq) = (self.layout_version, NEXT.fetch_add(1, Ordering::Relaxed));
        cx.background_executor()
            .spawn(async move {
                let build = engine::build_dir(&root, &path);
                let pdf = build.join(format!("bg/layout-{version}.pdf"));
                save_when_written(&build.join(DIR), &pdf, &record(&root, &path, &source), seq);
            })
            .detach();
    }

    /// After an edit: once typing has paused for `REFRESH_AFTER`, a full layout asked for if the
    /// kept one is behind, so the next opening shows the text as it is. Each edit starts the
    /// wait again; a run under way is waited out.
    pub(super) fn refresh_saved_later(&mut self, cx: &mut Context<Self>) {
        if self.chapter_only() {
            return;
        }
        let delay = self.last_full.map_or(REFRESH_AFTER, |d| {
            (d.saturating_mul(3)).clamp(Duration::from_secs(5), Duration::from_secs(90))
        });
        self.refresh_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(delay).await;
                let again = this.update(cx, |d, cx| {
                    if d.compiling {
                        return true;
                    }
                    let (live, latest) = (!d.preview.pages.is_empty(), d.expected_revision());
                    if refresh_wanted(d.kept_revision, latest, live, d.typeset_failed)
                        && let Some(r) = d.rtex.as_mut()
                    {
                        r.request_layout();
                        d.compiling = true;
                        d.full_run_started();
                        cx.notify();
                    }
                    false
                });
                if !again.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    /// The saved pages taken down for the live ones; true when their zoom is to stay.
    pub(super) fn drop_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(saved) = self.saved.take() else {
            return false;
        };
        // a picture stays until the live one is drawn, unless it is of other text: a click must
        // not land on what is not under it
        if saved.matched.as_deref() != Some(&self.source) {
            for (_, page) in self.images.drain() {
                let _ = window.drop_image(page.img);
            }
        }
        let (fonts, pdf) = (self.resources.clone(), saved.pdf);
        cx.background_executor()
            .spawn(async move {
                fonts
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .forget_layout(&pdf);
            })
            .detach();
        !saved.fit
    }

    /// The saved pages, when they are what is on screen.
    pub(super) fn saved_up(&self) -> Option<&Saved> {
        self.saved
            .as_ref()
            .filter(|_| self.preview.pages.is_empty())
    }

    pub(super) fn shown(&self) -> Shown {
        let matches = self
            .saved
            .as_ref()
            .map(|s| s.matched.as_deref() == Some(&self.source));
        let failed = self.typeset_failed || self.rtex.is_none();
        shown(matches, !self.preview.pages.is_empty(), failed)
    }

    /// Saved pages set to fit the width, once the view has one.
    pub(super) fn fit_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saved_up().is_some_and(|s| s.fit)
            && self.fit_width(window, cx)
            && let Some(s) = &mut self.saved
        {
            s.fit = false;
        }
    }

    /// What draws saved page `n`: the page of the PDF, and nothing over it.
    pub(super) fn saved_job(
        &self,
        n: u32,
        pdf: &Path,
        scale: f64,
        dark: Option<render::DarkPaper>,
    ) -> Option<render::Job> {
        let &(w, h) = self.saved.as_ref()?.sizes.get(n as usize - 1)?;
        Some(render::Job {
            rows: vec![],
            other: None,
            region: [0.0, 0.0, w, h],
            scale,
            pdf: Some((pdf.to_path_buf(), n as usize - 1)),
            clear: vec![],
            dark,
            other_reflow: vec![],
        })
    }

    /// The saved pages as pictures: no clicks, no drops, no caret.
    pub(super) fn render_saved_pages(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(saved) = self.saved_up() else {
            return vec![];
        };
        let paper = palette::paper(self.dark_pages(cx));
        (1..)
            .zip(&saved.sizes)
            .map(|(n, &(w, h))| {
                let image = self.images.get(&n).map(|im| im.img.clone());
                div()
                    .id(("saved-page", n as usize))
                    .debug_selector(move || format!("saved-page-{n}"))
                    .flex_none()
                    .w(px(page_px(w, self.zoom)))
                    .h(px(page_px(h, self.zoom)))
                    .bg(paper)
                    .shadow_md()
                    .role(Role::Document)
                    .aria_label(format!("Page {n}, saved"))
                    .relative()
                    .children(image.map(|i| img(i).size_full()))
                    .when(
                        saved.matched.as_deref() == Some(self.source.as_str()),
                        |d| d.children(self.object_ink(n, self.dark_pages(cx))),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// What says the pages are saved ones, over the top of the view.
    pub(super) fn render_saved_label(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // (while they are only being looked for, there is nothing to label)
        let shown = self.shown();
        let text = shown.label()?;
        let theme = cx.theme();
        let spinner = (shown != Shown::Failed).then(|| {
            crate::ui::controls::waiting("saved-loading")
                .size(px(14.0))
                .text_color(theme.muted_foreground)
        });
        Some(
            div()
                .absolute()
                .top_2()
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("saved-label")
                        .debug_selector(|| "saved-label".into())
                        .role(Role::Status)
                        .aria_label(text)
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.popover)
                        .text_color(theme.popover_foreground)
                        .shadow_md()
                        .text_xs()
                        .children(spinner)
                        .child(text),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Record, Shown, load, record, refresh_wanted, save, shown};
    use std::path::{Path, PathBuf};

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rtd-saved-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A PDF of `pages` empty A4 pages at `path`, ending as a whole file does.
    fn pdf(path: &Path, pages: usize) {
        let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", i + 3)).collect();
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!(
                "<< /Type /Pages /Kids [{}] /Count {pages} >>",
                kids.join(" ")
            ),
        ];
        objects.extend(
            (0..pages)
                .map(|_| "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] >>".to_string()),
        );
        let mut out = "%PDF-1.5\n".to_string();
        let mut at = vec![];
        for (i, o) in objects.iter().enumerate() {
            at.push(out.len());
            out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let xref = out.len();
        let n = objects.len() + 1;
        out += &format!("xref\n0 {n}\n0000000000 65535 f \n");
        for a in at {
            out += &format!("{a:010} 00000 n \n");
        }
        out += &format!("trailer\n<< /Size {n} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
        std::fs::write(path, out).unwrap();
    }

    /// A project of main.tex and a figure, and the record of typesetting `text`.
    fn project(name: &str, text: &str) -> (PathBuf, Record) {
        let root = folder(name);
        std::fs::write(root.join("main.tex"), text).unwrap();
        std::fs::write(root.join("fig.png"), "a picture").unwrap();
        let r = record(&root, "main.tex", text);
        (root, r)
    }

    #[test]
    fn a_saved_copy_comes_back() {
        let (root, r) = project("back", "One.");
        let (source, dir) = (root.join("layout.pdf"), root.join("last"));
        assert!(load(&dir).is_none(), "a first open has none");
        pdf(&source, 3);
        save(&dir, &source, &r, 1).unwrap();
        // rtex deletes its own as it starts
        std::fs::remove_file(&source).unwrap();
        let got = load(&dir).expect("the copy is whole");
        assert_eq!(got.record, r);
        assert_eq!(got.sizes.len(), 3);
        let (w, h) = got.sizes[0];
        assert!(
            (w / crate::ui::editor::SP_PER_BP - 595.0).abs() < 0.01,
            "{w}"
        );
        assert!(
            (h / crate::ui::editor::SP_PER_BP - 842.0).abs() < 0.01,
            "{h}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_changed_source_or_input_no_longer_matches() {
        let (root, then) = project("match", "One.");
        let now = |text: &str| record(&root, "main.tex", text);
        assert!(then.matches(&now("One.")));
        assert!(!then.matches(&now("Two.")), "the source changed");
        // what the app and the system write beside it is no input
        std::fs::write(root.join("main.pdf"), "an export").unwrap();
        std::fs::write(root.join(".DS_Store"), "x").unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/x.tex"), "x").unwrap();
        assert!(then.matches(&now("One.")));
        for file in ["notes.txt", "data.csv", "custom-input", ".data"] {
            let before = now("One.");
            std::fs::write(root.join(file), "x").unwrap();
            assert!(!before.matches(&now("One.")), "an input appeared: {file}");
            let before = now("One.");
            std::fs::write(root.join(file), "changed").unwrap();
            assert!(!before.matches(&now("One.")), "an input changed: {file}");
        }
        let then = now("One.");
        assert!(
            !Record {
                version: 0,
                ..then.clone()
            }
            .matches(&then)
        );
        std::fs::write(root.join("fig.png"), "another picture").unwrap();
        assert!(!then.matches(&now("One.")), "a picture changed");
        let then = now("One.");
        std::fs::create_dir_all(root.join("ch")).unwrap();
        std::fs::write(root.join("ch/two.tex"), "Two.").unwrap();
        assert!(!then.matches(&now("One.")), "a chapter appeared");
        // too many files to look at: it cannot be told, so it does not match
        let untold = Record {
            inputs: None,
            ..now("One.")
        };
        assert!(!untold.matches(&untold.clone()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_half_written_or_damaged_copy_is_not_used() {
        let (root, r) = project("half", "One.");
        let (source, dir) = (root.join("layout.pdf"), root.join("last"));
        pdf(&source, 2);
        save(&dir, &source, &r, 1).unwrap();
        // a PDF still being written leaves the older copy as it was
        std::fs::write(&source, "%PDF-1.5\n1 0 obj\n").unwrap();
        let newer = record(&root, "main.tex", "Two.");
        assert!(save(&dir, &source, &newer, 2).is_err());
        assert_eq!(load(&dir).expect("the older copy").record, r);
        // no record: the PDF alone is not used
        let note = std::fs::read(dir.join("pages.json")).unwrap();
        std::fs::remove_file(dir.join("pages.json")).unwrap();
        assert!(load(&dir).is_none());
        std::fs::write(dir.join("pages.json"), note).unwrap();
        std::fs::write(dir.join("pages.pdf"), "not a PDF").unwrap();
        assert!(load(&dir).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_older_layout_saved_last_leaves_the_newer_copy() {
        let (root, older) = project("order", "One.");
        let (source, dir) = (root.join("layout.pdf"), root.join("last"));
        pdf(&source, 1);
        let newer = record(&root, "main.tex", "Two.");
        save(&dir, &source, &newer, 2).unwrap();
        save(&dir, &source, &older, 1).unwrap();
        assert_eq!(load(&dir).expect("the newer copy").record, newer);
        let newest = record(&root, "main.tex", "Three.");
        save(&dir, &source, &newest, 3).unwrap();
        assert_eq!(load(&dir).expect("the newest copy").record, newest);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_is_shown() {
        // (the saved copy, if any: whether it matches), live pages there, typesetting failed
        assert_eq!(shown(None, false, false), Shown::Placeholder);
        assert_eq!(shown(None, false, true), Shown::Placeholder);
        assert_eq!(shown(Some(true), false, false), Shown::Updating);
        assert_eq!(shown(Some(false), false, false), Shown::Outdated);
        assert_eq!(shown(Some(true), false, true), Shown::Failed);
        assert_eq!(shown(Some(false), false, true), Shown::Failed);
        assert_eq!(shown(Some(true), true, false), Shown::Live);
        assert_eq!(shown(None, true, true), Shown::Live);
        assert_eq!(
            Shown::Updating.label(),
            Some("Last typeset pages · updating…")
        );
        assert_eq!(
            Shown::Outdated.label(),
            Some("Saved pages that don’t match the file · updating…")
        );
        assert_eq!(
            Shown::Failed.label(),
            Some("Saved pages · couldn't be updated")
        );
        assert_eq!(Shown::Placeholder.label(), None);
        assert_eq!(Shown::Live.label(), None);
    }

    #[test]
    fn a_copy_behind_the_edits_is_brought_up_to_date() {
        // (the revision last kept, the latest edit's, live pages up, the last run failed)
        assert!(refresh_wanted(Some(3), 5, true, false), "behind the edits");
        assert!(refresh_wanted(None, 5, true, false), "none kept yet");
        assert!(!refresh_wanted(Some(5), 5, true, false), "up to date");
        assert!(
            !refresh_wanted(Some(3), 5, false, false),
            "rtex's first layout is still coming"
        );
        assert!(
            !refresh_wanted(Some(3), 5, true, true),
            "a run that failed would fail again"
        );
    }
}
