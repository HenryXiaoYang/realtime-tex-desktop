// The file on disk and the file here. Something else (an agent in the terminal, git, another
// editor) may write the file while it is open: when nothing here is unsaved, what it wrote
// appears on the pages at once (and rtex typesets it as an edit); when there are unsaved
// edits, the two are kept apart and the user decides which stays. Saving never overwrites a
// change that has not been seen.
use super::*;
use std::time::SystemTime;

/// How often the file is looked at: a stat is all it costs while nothing changed.
const POLL: Duration = Duration::from_millis(250);

type Stamp = (Option<SystemTime>, u64);

/// What the file on disk was when last read or written here.
#[derive(Default)]
pub(super) struct Disk {
    /// Its text.
    pub(super) text: String,
    /// It has Windows line endings, which it keeps when it is saved.
    crlf: bool,
    pub(super) stamp: Option<Stamp>,
    /// Notify once for a missing file, including a clean tab.
    missing: bool,
    /// A change seen once: taken in when the next look finds it as it was, so a write still going
    /// on (a file emptied and filled again) is not taken half done.
    pending: Option<Stamp>,
}

impl Disk {
    pub(super) fn of(text: &str, crlf: bool, root: &Path, path: &str) -> Self {
        Self {
            text: text.to_string(),
            crlf,
            stamp: stamp(&root.join(path)),
            missing: false,
            pending: None,
        }
    }
}

/// Stage beside the destination so publication is a single rename. Never
/// truncate an existing document, replace a symlink, or overwrite a file
/// created by someone else while a new document was being prepared.
pub(crate) fn write_document(path: &Path, bytes: &[u8], new: bool) -> std::io::Result<()> {
    use std::io::Write;
    let target = if !new && path.is_symlink() {
        path.canonicalize()?
    } else {
        path.to_owned()
    };
    let parent = target.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix(".rtd-save-");
    #[cfg(unix)]
    if new {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o666));
    }
    let permissions = if new {
        None
    } else {
        // Check write access without truncating a read-only destination.
        let file = std::fs::OpenOptions::new().write(true).open(&target)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        Some(meta.permissions())
    };
    let mut staged = builder.tempfile_in(parent)?;
    staged.write_all(bytes)?;
    if let Some(permissions) = permissions {
        staged.as_file().set_permissions(permissions)?;
    }
    staged.as_file().sync_all()?;
    if new {
        staged.persist_noclobber(&target)?;
    } else {
        staged.persist(&target)?;
    }
    Ok(())
}

/// A TeX file's text with Unix line endings, and whether most of the file's are Windows ones: the
/// editor looks for blank lines as `\n\n`, and a `\r\n` file would have no paragraphs to
/// it. The file itself is left as it is. Other files are read as they are.
pub(crate) fn read(path: &Path, tex: bool) -> std::io::Result<(String, bool)> {
    Ok(normalize(std::fs::read_to_string(path)?, tex))
}

pub(super) fn normalize(text: String, tex: bool) -> (String, bool) {
    if !tex {
        return (text, false);
    }
    let windows = text.matches("\r\n").count();
    let crlf = windows > 0 && windows > text.matches('\n').count() - windows;
    let text = if windows > 0 {
        text.replace("\r\n", "\n")
    } else {
        text
    };
    (
        document::page_object::upgrade_section(&text).unwrap_or(text),
        crlf,
    )
}

/// Edits put aside when their file could not be saved: what to say of them, and where they are.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Kept {
    pub message: String,
    pub path: Option<PathBuf>,
}

/// The app's folder (a test's own in a test).
pub(super) fn kept_dir() -> PathBuf {
    if cfg!(test) {
        // (and each test's thread its own)
        let of = (std::process::id(), std::thread::current().id());
        return std::env::temp_dir().join(format!("rtd-kept-{of:?}"));
    }
    engine::app_dir()
}

/// `text` in a new file of `dir` named after `name`: never over one kept before.
fn keep_copy(dir: &Path, name: &str, text: &str) -> std::io::Result<PathBuf> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    for n in 1.. {
        let path = dir.join(match n {
            1 => format!("{name}.mine"),
            n => format!("{name}.mine-{n}"),
        });
        match std::fs::File::create_new(&path) {
            Ok(mut f) => {
                f.write_all(text.as_bytes()).inspect_err(|_| {
                    let _ = std::fs::remove_file(&path);
                })?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!("a name is free")
}

fn told_file() -> PathBuf {
    kept_dir().join("kept.json")
}

/// `kept` to be told in the next project window: the one it was in is closing.
pub fn tell_later(kept: Vec<Kept>) {
    if kept.is_empty() {
        return;
    }
    let all: Vec<Kept> = waiting().into_iter().chain(kept).collect();
    let _ = std::fs::create_dir_all(kept_dir());
    let _ = std::fs::write(told_file(), serde_json::to_string(&all).unwrap_or_default());
}

fn waiting() -> Vec<Kept> {
    std::fs::read_to_string(told_file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// What is waiting to be told, told now.
pub fn take_told() -> Vec<Kept> {
    let all = waiting();
    let _ = std::fs::remove_file(told_file());
    all
}

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok(), m.len()))
}

/// How many lines differ between two texts, ignoring what they share at the start and the end.
fn lines_apart(a: &str, b: &str) -> usize {
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    (a.len() - head - tail).max(b.len() - head - tail)
}

impl Doc {
    /// The task that looks at the file now and then.
    pub(super) fn watch_disk(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                if this
                    .update_in(cx, |this, window, cx| this.poll_disk(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
    }

    /// A look for the watch: a change is let settle for one look first.
    fn poll_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_draft(cx);
        self.run_if_due(cx);
        let now = stamp(&self.root.join(&self.path));
        if now.is_some() && now != self.disk.stamp && self.disk.pending != now {
            self.disk.pending = now;
            return;
        }
        self.disk.pending = None;
        self.check_disk(window, cx);
    }

    /// The file looked at: a change someone else made is taken in, or asked about.
    pub fn check_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.root.join(&self.path);
        let now = stamp(&path);
        if now.is_none() {
            if !self.disk.missing
                && self.disk.stamp.is_some()
                && std::fs::symlink_metadata(&path)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                self.disk.missing = true;
                self.status = format!(
                    "{} was deleted on disk. The open copy is still here.",
                    self.path
                );
                self.save_failed = true;
                self.notices.push(Notice::Missing);
                cx.notify();
            }
            return;
        }
        if now == self.disk.stamp && !self.disk.missing {
            return;
        }
        // Gone or half written: the next look sees it whole.
        let Ok((text, crlf)) = read(&path, self.tex) else {
            return;
        };
        self.disk.stamp = now;
        self.disk.crlf = crlf;
        if std::mem::take(&mut self.disk.missing) {
            self.status = format!("{} is back on disk", self.path);
            if std::mem::take(&mut self.save_failed) {
                self.notices.push(Notice::Saved);
            }
            cx.notify();
        }
        if text == self.disk.text {
            return;
        }
        self.disk.text = text.clone();
        // what is typed in an open box is part of what is here
        self.leave(window, cx);
        if self.source == text {
            self.dirty = false;
            self.clear_draft();
            self.conflict = None;
            cx.notify();
            return;
        }
        if self.dirty {
            // unsaved edits here, a different file there: the user chooses
            self.conflict = Some(text);
            self.status = format!(
                "{} changed on disk; see the notice above the pages",
                self.path
            );
            cx.notify();
        } else {
            self.take_disk(text, window, cx);
            self.status = format!("{} updated from disk", self.path);
        }
    }

    /// The pages made to show `text`: one undo step takes the old text back.
    fn take_disk(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.new_step();
        if self.code.read(cx).value().as_ref() != text {
            self.code
                .update(cx, |s, cx| s.set_value(text.clone(), window, cx));
        }
        self.replace(0..self.source.len(), &text, cx);
        self.dirty = false;
        self.clear_draft();
        self.conflict = None;
        cx.notify();
    }

    /// `text` typed at the start of the file, for the tests of what closing does with it.
    #[cfg(test)]
    pub fn type_at_start(&mut self, text: &str, cx: &mut Context<Self>) {
        self.replace(0..0, text, cx);
    }

    /// The edits not saved thrown away ("Don’t Save"): the file as it is on disk, here and on
    /// the pages.
    pub fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dirty {
            return;
        }
        // the file as last read; a change on disk not taken in yet is the newer one
        let text = self
            .conflict
            .take()
            .unwrap_or_else(|| self.disk.text.clone());
        self.leave(window, cx);
        self.take_disk(text, window, cx);
    }

    /// The unsaved edits kept (the file is theirs to overwrite at the next save), or the file's
    /// text taken in their place (one undo step brings the edits back).
    pub fn resolve_conflict(
        &mut self,
        keep_mine: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(disk) = self.conflict.take() else {
            return;
        };
        if keep_mine {
            // saving writes over a version never saved here: kept however new the last one is
            self.keep_automatic(&disk);
            self.status = format!(
                "Keeping your version of {}; saving replaces the file",
                self.path
            );
            cx.notify();
        } else {
            self.take_disk(disk, window, cx);
            self.status = format!("{} loaded from disk", self.path);
        }
    }

    /// What the conflict is about, for the notice: how many lines the two versions differ by.
    pub fn conflict_summary(&self) -> Option<String> {
        let disk = self.conflict.as_ref()?;
        let n = lines_apart(&self.source, disk);
        Some(format!(
            "{} changed on disk while you have unsaved edits ({n} line{} differ).",
            self.path,
            if n == 1 { "" } else { "s" }
        ))
    }

    /// Right before a save: a change on disk the poll has not taken in yet (it lets one settle)
    /// becomes a conflict instead of being written over. True when it did.
    pub(super) fn disk_moved_on(&mut self) -> bool {
        let path = self.root.join(&self.path);
        // A writer can preserve both the length and the modification time.
        // The stamp is a polling hint, not permission to overwrite the file.
        let now = stamp(&path);
        let (text, crlf) = match read(&path, self.tex) {
            Ok(data) => data,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() => {
                if self.disk.stamp.is_none() {
                    return false;
                }
                self.status = format!("{} was deleted on disk. Edits remain unsaved.", self.path);
                self.save_failed = true;
                self.notices.push(Notice::Deleted);
                return true;
            }
            Err(e) => {
                self.status = format!(
                    "Cannot verify {} on disk. Edits remain unsaved. {e}",
                    self.path
                );
                self.save_failed = true;
                self.notices.push(Notice::SaveFailed(self.status.clone()));
                return true;
            }
        };
        self.disk.stamp = now;
        self.disk.crlf = crlf;
        // only touched, or already what is here: nothing to lose
        if text == self.disk.text || self.committed_source() == text {
            self.disk.text = text;
            return false;
        }
        self.disk.text = text.clone();
        self.conflict = Some(text);
        self.status = format!(
            "{} changed on disk; see the notice above the pages",
            self.path
        );
        true
    }

    /// The file deleted on disk written again, with its folder, as the author asked. One that is
    /// there after all is looked at first, as at any save.
    pub fn write_again(&mut self, cx: &mut Context<Self>) {
        let path = self.root.join(&self.path);
        if std::fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            self.disk.stamp = None;
            // (a folder that cannot be made fails the save, which says so)
            let _ = path.parent().map(std::fs::create_dir_all);
            if self.disk.missing {
                self.dirty = true;
            }
        }
        // The file may already have returned since the warning was shown.
        if !self.dirty {
            return;
        }
        self.save(cx);
        if !self.dirty {
            self.status = format!("{} written again", self.path);
        }
    }

    /// The tab, window or app closing: saved, or with a conflict not decided or a save that failed,
    /// the edits put in `<file>.mine` beside it (the file keeps what was written there) or, where
    /// nothing can be written, in the app's own folder: nothing is lost unasked. Where they went.
    pub fn save_closing(&mut self, cx: &mut Context<Self>) -> Option<Kept> {
        if !self.dirty {
            return None;
        }
        if self.conflict.is_none() {
            self.save(cx);
            if !self.dirty {
                return None;
            }
        }
        let file = self.root.join(&self.path);
        let project = self.root.file_name().unwrap_or_default().to_string_lossy();
        // (two projects may have a file of the same name)
        let apart = format!("{project}-{}", self.path.replace(['/', '\\'], "-"));
        let kept = file
            .parent()
            .ok_or(std::io::ErrorKind::NotFound.into())
            .and_then(|dir| keep_copy(dir, self.name(), self.committed_source()))
            .or_else(|_| keep_copy(&kept_dir().join("Unsaved"), &apart, self.committed_source()));
        Some(match kept {
            Ok(path) => Kept {
                message: format!(
                    "{} couldn’t be saved when it closed: your edits are in {}",
                    self.path,
                    path.display()
                ),
                path: Some(path),
            },
            Err(e) => Kept {
                message: format!(
                    "Couldn’t keep your edits of {}: {}",
                    self.path,
                    crate::ui::plain_error(&e)
                ),
                path: None,
            },
        })
    }

    /// The text as it is saved: with the line endings the file has.
    pub(super) fn to_write(&self) -> std::borrow::Cow<'_, str> {
        if self.disk.crlf {
            (self
                .committed_source()
                .replace("\r\n", "\n")
                .replace('\n', "\r\n"))
            .into()
        } else {
            self.committed_source().into()
        }
    }

    /// The text just written is what the disk has.
    pub(super) fn written(&mut self) {
        self.disk = Disk::of(
            self.committed_source(),
            self.disk.crlf,
            &self.root,
            &self.path,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::Doc;
    use super::{lines_apart, read};
    use crate::engine;
    use crate::ui::settings::AppSettings;
    use gpui_kit::TestAppContext;

    #[test]
    fn lines_apart_counts_the_middle() {
        assert_eq!(lines_apart("a\nb\nc", "a\nb\nc"), 0);
        assert_eq!(lines_apart("a\nb\nc", "a\nX\nc"), 1);
        assert_eq!(lines_apart("a\nb\nc", "a\nX\nY\nZ\nc"), 3);
        assert_eq!(lines_apart("a", "a\nb"), 1);
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rtd-disk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn windows_endings_are_read_as_unix_ones_in_a_tex_file() {
        let d = dir("crlf");
        let f = d.join("main.tex");
        let reads = |text: &str, tex: bool| {
            std::fs::write(&f, text).unwrap();
            read(&f, tex).unwrap()
        };
        assert_eq!(reads("a\r\n\r\nb\r\n", true), ("a\n\nb\n".into(), true));
        assert_eq!(reads("a\n\nb\n", true), ("a\n\nb\n".into(), false));
        // one stray ending does not make it another kind of file
        assert_eq!(reads("a\r\nb\r\nc\n", true), ("a\nb\nc\n".into(), true));
        assert_eq!(reads("a\nb\nc\r\n", true), ("a\nb\nc\n".into(), false));
        // a lone carriage return is not a line ending here
        assert_eq!(reads("a\rb\r\nc\n", true), ("a\rb\nc\n".into(), false));
        // other files are read as they are
        assert_eq!(reads("a\r\nb\r\n", false), ("a\r\nb\r\n".into(), false));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[gpui_kit::test]
    fn opening_a_windows_file_leaves_it_and_saving_keeps_its_endings(cx: &mut TestAppContext) {
        let d = dir("crlf-open");
        let f = d.join("main.tex");
        let disk = "\\documentclass{article}\r\n\\begin{document}\r\nOne\r\n\\end{document}\r\n";
        std::fs::write(&f, disk).unwrap();
        // no rtex: the file alone
        engine::configure("/nonexistent/rtex", "");
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let root = d.clone();
        let (doc, cx) = cx.add_window_view(|window, cx| {
            Doc::new(root, "main.tex".into(), Default::default(), window, cx)
        });
        cx.run_until_parked();
        let on_disk = || std::fs::read_to_string(&f).unwrap();
        doc.update(cx, |d, cx| {
            assert!(!d.source.contains('\r'));
            assert!(!d.dirty);
            d.save(cx);
        });
        assert_eq!(on_disk(), disk, "nothing edited, nothing written");
        doc.update(cx, |d, cx| {
            let at = d.source.find("One").unwrap();
            d.replace(at..at, "Only\n", cx);
            d.save(cx);
            assert!(!d.dirty);
        });
        assert_eq!(on_disk(), disk.replace("One", "Only\r\nOne"));
        // another program's write, with Windows endings too, is the same text
        std::fs::write(&f, disk.replace("One", "Their line\r\nOne")).unwrap();
        doc.update_in(cx, |d, window, cx| d.check_disk(window, cx));
        doc.update(cx, |d, _| {
            assert!(d.source.contains("Their line\nOne") && !d.source.contains('\r'));
            assert!(!d.dirty);
        });
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn creating_a_document_never_replaces_a_concurrent_creation() {
        let root = dir("no-clobber");
        let path = root.join("untitled.tex");
        super::write_document(&path, b"someone else's file", true).unwrap();
        assert!(super::write_document(&path, b"starter", true).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"someone else's file");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[gpui_kit::test]
    fn a_clean_tab_reports_deletion_once_and_saving_checks_the_content(cx: &mut TestAppContext) {
        let root = dir("same-stamp");
        let path = root.join("notes.txt");
        std::fs::write(&path, "original").unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|w, cx| {
            Doc::new(root.clone(), "notes.txt".into(), Default::default(), w, cx)
        });
        doc.update_in(cx, |d, w, cx| {
            std::fs::remove_file(&path).unwrap();
            d.check_disk(w, cx);
            d.check_disk(w, cx);
            assert_eq!(d.notices, [super::Notice::Missing]);
            assert!(!d.dirty && !path.exists());
            d.write_again(cx);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "original");
            d.type_at_start("mine ", cx);
            let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
            std::fs::write(&path, "external").unwrap();
            std::fs::File::open(&path)
                .unwrap()
                .set_modified(modified)
                .unwrap();
            assert_eq!(super::stamp(&path), d.disk.stamp);
            d.save(cx);
            assert!(d.dirty && d.conflict.as_deref() == Some("external"));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "external");
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    #[gpui_kit::test]
    fn saving_preserves_deleted_or_unreadable_external_changes(cx: &mut TestAppContext) {
        let root = dir("external");
        let path = root.join("notes.txt");
        std::fs::write(&path, "original").unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|w, cx| {
            Doc::new(root.clone(), "notes.txt".into(), Default::default(), w, cx)
        });
        doc.update(cx, |d, cx| {
            d.type_at_start("mine ", cx);
            std::fs::write(&path, [0xff, 0xfe]).unwrap();
            d.save(cx);
            assert!(d.dirty);
            assert_eq!(std::fs::read(&path).unwrap(), [0xff, 0xfe]);
            std::fs::remove_file(&path).unwrap();
            d.save(cx);
            assert!(d.dirty && !path.exists());
            let saved = d.save_closing(cx).unwrap().path.unwrap();
            assert_eq!(std::fs::read_to_string(saved).unwrap(), "mine original");
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    #[gpui_kit::test]
    fn a_deleted_file_is_written_again_only_when_asked(cx: &mut TestAppContext) {
        let root = dir("again");
        let path = root.join("parts/notes.txt");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "original").unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|w, cx| {
            Doc::new(
                root.clone(),
                "parts/notes.txt".into(),
                Default::default(),
                w,
                cx,
            )
        });
        doc.update(cx, |d, cx| {
            let text = || std::fs::read_to_string(&path).unwrap();
            d.type_at_start("mine ", cx);
            // gone with its folder, as another branch checked out leaves it
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
            for _ in 0..2 {
                d.notices.clear();
                d.save(cx);
                assert!(d.dirty && !path.exists(), "no save writes it unasked");
                assert_eq!(d.notices, [super::Notice::Deleted], "each says so");
            }
            d.write_again(cx);
            assert!(!d.dirty);
            assert_eq!(text(), "mine original");
            // and it saves as before
            d.type_at_start("more ", cx);
            d.save(cx);
            assert_eq!(text(), "more mine original");
            // back, but not as text that can be read: not written over, even when asked
            d.type_at_start("last ", cx);
            std::fs::remove_file(&path).unwrap();
            d.save(cx);
            std::fs::write(&path, [0xff, 0xfe]).unwrap();
            d.write_again(cx);
            assert!(d.dirty);
            assert_eq!(std::fs::read(&path).unwrap(), [0xff, 0xfe]);
            // back as someone else's text: the author chooses
            std::fs::write(&path, "theirs").unwrap();
            d.write_again(cx);
            assert!(d.dirty && d.conflict.is_some());
            assert_eq!(text(), "theirs");
        });
        std::fs::remove_dir_all(root).unwrap();
    }

    // unix: the test takes write permission away with a Unix mode
    #[cfg(unix)]
    #[gpui_kit::test]
    fn closing_after_a_save_that_failed_keeps_the_edits(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("close");
        let f = d.join("notes.txt");
        std::fs::write(&f, "notes\n").unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let root = d.clone();
        let (doc, cx) = cx.add_window_view(|window, cx| {
            Doc::new(root, "notes.txt".into(), Default::default(), window, cx)
        });
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o444)).unwrap();
        let close = |cx: &mut gpui_kit::VisualTestContext| {
            let kept = doc.update(cx, |d, cx| d.save_closing(cx)).expect("told");
            let path = kept.path.expect("kept");
            assert!(kept.message.contains(&path.display().to_string()));
            path
        };
        doc.update(cx, |d, cx| d.replace(0..0, "more ", cx));
        // beside the file, and not over the edits kept the time before
        std::fs::write(d.join("notes.txt.mine"), "earlier").unwrap();
        let text = |p: &std::path::Path| std::fs::read_to_string(p).unwrap();
        let path = close(cx);
        assert_eq!(path, d.join("notes.txt.mine-2"));
        assert_eq!(text(&path), "more notes\n");
        assert_eq!(text(&d.join("notes.txt.mine")), "earlier");
        assert_eq!(text(&f), "notes\n");
        // where nothing can be written: the app's folder, and each project's apart
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o555)).unwrap();
        let spare = close(cx);
        let again = close(cx);
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
        let project = d.file_name().unwrap().to_string_lossy().to_string();
        assert!(
            spare
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(&project)
        );
        assert!(spare != again && text(&spare) == text(&again));
        // told in the next window, once
        let kept = super::Kept {
            message: "kept".into(),
            path: Some(spare),
        };
        super::take_told();
        super::tell_later(vec![kept.clone()]);
        super::tell_later(vec![kept.clone()]);
        assert_eq!(super::take_told(), [kept.clone(), kept]);
        assert_eq!(super::take_told(), []);
        let _ = std::fs::remove_dir_all(super::kept_dir());
        let _ = std::fs::remove_dir_all(&d);
    }
}
