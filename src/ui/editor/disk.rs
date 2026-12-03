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
    stamp: Option<Stamp>,
    /// A change seen once: taken in when the next look finds it as it was, so a write still going
    /// on (a file emptied and filled again) is not taken half done.
    pending: Option<Stamp>,
}

impl Disk {
    pub(super) fn of(text: &str, root: &Path, path: &str) -> Self {
        Self {
            text: text.to_string(),
            stamp: stamp(&root.join(path)),
            pending: None,
        }
    }
}

/// A TeX file's text with Unix line endings: the editor looks for blank lines as `\n\n`, and
/// a `\r\n` file would have no paragraphs to it. Other files are read as they are.
pub(super) fn read(path: &Path, tex: bool) -> std::io::Result<String> {
    let text = std::fs::read_to_string(path)?;
    Ok(if tex { unix_endings(text) } else { text })
}

pub(super) fn unix_endings(text: String) -> String {
    if text.contains("\r\n") {
        text.replace("\r\n", "\n")
    } else {
        text
    }
}

/// A file as it is opened: a TeX file with Windows line endings is rewritten with Unix ones
/// first (rtex starts on the file, and its offsets must be the ones the editor counts). The
/// text, and whether the file was converted; one that cannot be written is used as it is.
pub(super) fn open(path: &Path, tex: bool) -> (std::io::Result<String>, bool) {
    let raw = match std::fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) => return (Err(e), false),
    };
    if !tex || !raw.contains("\r\n") {
        return (Ok(raw), false);
    }
    let unix = unix_endings(raw.clone());
    match std::fs::write(path, &unix) {
        Ok(()) => (Ok(unix), true),
        Err(_) => (Ok(raw), false),
    }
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
        let Ok(text) = read(&path, self.tex) else {
            return;
        };
        self.disk.stamp = now;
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
        let Ok(text) = read(&path, self.tex) else {
            return false;
        };
        self.disk.stamp = now;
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

    /// The tab, window or app closing: saved, or with a conflict not decided, the edits put in
    /// `<file>.mine` beside it (the file keeps what was written there): nothing is lost unasked.
    pub fn save_closing(&mut self, cx: &mut Context<Self>) {
        if !self.dirty {
            return;
        }
        if self.conflict.is_none() {
            self.save(cx);
            if self.conflict.is_none() {
                return;
            }
        }
        let side = self.root.join(format!("{}.mine", self.path));
        if let Err(e) = std::fs::write(&side, &self.source) {
            self.status = format!("Couldn’t keep your edits of {}: {e}", self.path);
        }
    }

    /// The text just written is what the disk has.
    pub(super) fn written(&mut self) {
        self.disk = Disk::of(&self.source, &self.root, &self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::{lines_apart, open, read, unix_endings};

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
    fn a_tex_file_with_windows_endings_is_rewritten_with_unix_ones() {
        let d = dir("crlf");
        let f = d.join("main.tex");
        std::fs::write(&f, "a\r\n\r\nb\r\n").unwrap();
        let (text, converted) = open(&f, true);
        assert_eq!((text.unwrap().as_str(), converted), ("a\n\nb\n", true));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "a\n\nb\n");
        // already Unix: left alone and not reported
        let (text, converted) = open(&f, true);
        assert_eq!((text.unwrap().as_str(), converted), ("a\n\nb\n", false));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn other_files_keep_their_endings() {
        let d = dir("other");
        let f = d.join("refs.bib");
        std::fs::write(&f, "a\r\nb\r\n").unwrap();
        let (text, converted) = open(&f, false);
        assert_eq!((text.unwrap().as_str(), converted), ("a\r\nb\r\n", false));
        assert_eq!(read(&f, false).unwrap(), "a\r\nb\r\n");
        assert_eq!(read(&f, true).unwrap(), "a\nb\n");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "a\r\nb\r\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_lone_carriage_return_is_not_a_line_ending_here() {
        assert_eq!(unix_endings("a\rb\r\n".into()), "a\rb\n");
    }
}
