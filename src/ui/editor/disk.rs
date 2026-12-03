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
    stamp: Option<Stamp>,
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
            pending: None,
        }
    }
}

/// A TeX file's text with Unix line endings, and whether most of the file's are Windows ones: the
/// editor looks for blank lines as `\n\n`, and a `\r\n` file would have no paragraphs to
/// it. The file itself is left as it is. Other files are read as they are.
pub(super) fn read(path: &Path, tex: bool) -> std::io::Result<(String, bool)> {
    let text = std::fs::read_to_string(path)?;
    if !tex || !text.contains("\r\n") {
        return Ok((text, false));
    }
    let windows = text.matches("\r\n").count();
    let crlf = windows > text.matches('\n').count() - windows;
    Ok((text.replace("\r\n", "\n"), crlf))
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
        if now.is_none() || now == self.disk.stamp {
            return;
        }
        // gone or half written: the next look sees it whole
        let Ok((text, crlf)) = read(&path, self.tex) else {
            return;
        };
        self.disk.stamp = now;
        self.disk.crlf = crlf;
        if text == self.disk.text {
            return;
        }
        self.disk.text = text.clone();
        // what is typed in an open box is part of what is here
        self.leave(window, cx);
        if text == self.source {
            self.dirty = false;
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
        self.checkpoint();
        self.typing = None;
        self.overlay = None;
        if self.code.read(cx).value().as_ref() != text {
            self.code
                .update(cx, |s, cx| s.set_value(text.clone(), window, cx));
        }
        self.replace(0..self.source.len(), &text, cx);
        self.dirty = false;
        self.conflict = None;
        cx.notify();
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
        let now = stamp(&path);
        if now.is_none() || now == self.disk.stamp {
            return false;
        }
        let Ok((text, crlf)) = read(&path, self.tex) else {
            return false;
        };
        self.disk.stamp = now;
        self.disk.crlf = crlf;
        // only touched, or already what is here: nothing to lose
        if text == self.disk.text || text == self.source {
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

    /// The tab, window or app closing: saved, or with a conflict not decided or a save that failed,
    /// the edits put in `<file>.mine` beside it (the file keeps what was written there): nothing is lost unasked.
    pub fn save_closing(&mut self, cx: &mut Context<Self>) {
        if !self.dirty {
            return;
        }
        if self.conflict.is_none() {
            self.save(cx);
            if !self.dirty {
                return;
            }
        }
        // (a folder that cannot be written to leaves the app's own)
        let side = self.root.join(format!("{}.mine", self.path));
        let spare = engine::app_dir().join("Unsaved");
        let kept = std::fs::write(&side, &self.source).or_else(|_| {
            std::fs::create_dir_all(&spare)?;
            std::fs::write(spare.join(format!("{}.mine", self.name())), &self.source)
        });
        if let Err(e) = kept {
            self.status = format!("Couldn’t keep your edits of {}: {e}", self.path);
        }
    }

    /// The text as it is saved: with the line endings the file has.
    pub(super) fn to_write(&self) -> std::borrow::Cow<'_, str> {
        if self.disk.crlf {
            (self.source.replace("\r\n", "\n").replace('\n', "\r\n")).into()
        } else {
            self.source.as_str().into()
        }
    }

    /// The text just written is what the disk has.
    pub(super) fn written(&mut self) {
        self.disk = Disk::of(&self.source, self.disk.crlf, &self.root, &self.path);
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
            gpui_kit::init(cx);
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

    // unix: the test takes write permission away with a Unix mode
    #[cfg(unix)]
    #[gpui_kit::test]
    fn closing_after_a_save_that_failed_keeps_the_edits(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("close");
        let f = d.join("notes.txt");
        std::fs::write(&f, "notes\n").unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_global(AppSettings::default());
        });
        let root = d.clone();
        let (doc, cx) = cx.add_window_view(|window, cx| {
            Doc::new(root, "notes.txt".into(), Default::default(), window, cx)
        });
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o444)).unwrap();
        doc.update(cx, |d, cx| {
            d.replace(0..0, "more ", cx);
            d.save_closing(cx);
        });
        let mine = std::fs::read_to_string(d.join("notes.txt.mine")).unwrap();
        assert_eq!(mine, "more notes\n");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "notes\n");
        let _ = std::fs::remove_dir_all(&d);
    }
}
