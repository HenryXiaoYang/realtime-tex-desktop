// The file's older versions, kept beside the settings and not in the project: automatic ones, named
// ones, and the draft that is recovered after a crash.
use super::*;
use sha2::{Digest, Sha256};
use std::{fs, io};

/// The least time between automatic versions: auto-save saves at each pause in typing, and a
/// version for each would fill the 30 kept in minutes.
const APART: Duration = Duration::from_secs(5 * 60);

/// The folder with the versions of `file`.
fn dir_of(file: &Path) -> PathBuf {
    let key = Sha256::digest(file.as_os_str().as_encoded_bytes());
    disk::kept_dir()
        .join("History")
        .join(key.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

/// The versions of `old`, now at `new`, taken along (of every file under it, for a folder), to
/// join any `new` has already.
pub(crate) fn follow(root: &Path, old: &str, new: &str) -> io::Result<()> {
    let at = root.join(new);
    let mut result = Ok(());
    // shortcut: linked folders are not entered, so they cannot loop; their files' versions stay
    if at.is_dir() && !at.is_symlink() {
        for entry in fs::read_dir(at)?.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            result = result.and(follow(
                root,
                &format!("{old}/{name}"),
                &format!("{new}/{name}"),
            ));
        }
        return result;
    }
    let (from, to) = (dir_of(&root.join(old)), dir_of(&root.join(new)));
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(&to)?;
    for entry in fs::read_dir(&from)?.flatten() {
        let to = to.join(entry.file_name());
        // (never over one of the same name, which leaves both where they are)
        if !to.exists() {
            result = result.and(fs::rename(entry.path(), to));
        }
    }
    let _ = fs::remove_dir(from);
    result
}

fn versions(dir: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "tex"))
        .collect();
    entries.sort_unstable_by(|a, b| b.cmp(a));
    entries
}

fn automatic(version: &Path) -> bool {
    version
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.get(29..))
        == Some(" Automatic.tex")
}

/// Does `dir` have an automatic version too new for another?
fn just_kept(dir: &Path) -> bool {
    versions(dir).iter().filter(|p| automatic(p)).any(|p| {
        fs::metadata(p)
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age < APART))
    })
}

fn snapshot(dir: &Path, kind: &str, text: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let file = dir.join(format!(
        "{} {kind}.tex",
        chrono::Local::now().format("%Y-%m-%d %H.%M.%S.%9f")
    ));
    let temp = file.with_extension("tmp");
    fs::write(&temp, text)?;
    fs::rename(temp, file)?;
    if kind == "Automatic" {
        for path in versions(dir).into_iter().filter(|p| automatic(p)).skip(30) {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

impl Doc {
    pub fn history_dir(&self) -> PathBuf {
        dir_of(&self.root.join(&self.path))
    }
    fn history_error(&mut self, e: io::Error) {
        self.notices.push(Notice::Failed {
            what: "Couldn’t save local version".into(),
            why: e.to_string(),
        });
    }
    pub(super) fn keep_previous(&mut self) {
        if self.source != self.disk.text && !just_kept(&self.history_dir()) {
            self.keep_automatic(&self.disk.text.clone());
        }
    }
    pub(super) fn keep_automatic(&mut self, text: &str) {
        if let Err(e) = snapshot(&self.history_dir(), "Automatic", text) {
            self.history_error(e);
        }
    }
    pub fn named_version(&mut self, name: &str, cx: &mut Context<Self>) {
        let name: String = name
            .chars()
            .map(|c| {
                if c.is_control() || matches!(c, '/' | '\\' | ':') {
                    '_'
                } else {
                    c
                }
            })
            .take(48)
            .collect();
        match snapshot(
            &self.history_dir(),
            &format!("Checkpoint — {name}"),
            &self.source,
        ) {
            Ok(()) => self.status = format!("Saved checkpoint “{name}”"),
            Err(e) => self.history_error(e),
        }
        cx.notify();
    }
    pub(super) fn clear_draft(&mut self) {
        self.recovery_due = None;
        let _ = fs::remove_file(self.history_dir().join("draft"));
    }
    pub(super) fn flush_draft(&mut self, cx: &mut Context<Self>) {
        if !self.dirty
            || !self
                .recovery_due
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(1))
        {
            return;
        }
        self.recovery_due = None;
        let dir = self.history_dir();
        let tmp = dir.join("draft.tmp");
        if let Err(e) = fs::create_dir_all(&dir)
            .and_then(|_| fs::write(&tmp, self.source.as_str()))
            .and_then(|_| fs::rename(tmp, dir.join("draft")))
        {
            self.history_error(e);
            cx.notify();
        }
    }
    pub(super) fn recover(&mut self) {
        let dir = self.history_dir();
        let path = dir.join("draft");
        if let Ok(draft) = fs::read_to_string(&path) {
            if self.source != draft {
                if let Err(e) = snapshot(&dir, "Recovered", &draft) {
                    self.history_error(e);
                    return;
                }
                self.notices.push(Notice::Recovery);
            }
            self.clear_draft();
        }
    }
    pub fn restore_version(
        &mut self,
        expected: &str,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave(w, cx);
        self.check_disk(w, cx);
        if self.source != expected || self.conflict.is_some() {
            self.status = "File changed. Review the latest version before restoring.".into();
        } else if self.source != text {
            if let Err(e) = snapshot(&self.history_dir(), "Before restore", self.source.as_str()) {
                self.history_error(e);
            } else {
                self.new_step();
                self.code
                    .update(cx, |s, cx| s.set_value(text.to_string(), w, cx));
                self.replace(0..self.source.len(), text, cx);
                self.status = "Restored local version".into();
            }
        }
        cx.notify();
    }
}

pub(crate) fn list(dir: &Path) -> Vec<PathBuf> {
    versions(dir)
}

#[cfg(test)]
mod tests {
    use super::{dir_of, follow, snapshot, versions};
    #[gpui_kit::test]
    fn recovering_preserves_disk_and_restore_is_undoable(cx: &mut gpui_kit::TestAppContext) {
        use super::Doc;
        use std::fs;
        let root = super::disk::kept_dir().join("project");
        fs::create_dir_all(&root).unwrap();
        let file = root.join("chapter.txt");
        fs::write(&file, "original").unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(super::AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|w, cx| {
            Doc::new(root, "chapter.txt".into(), Default::default(), w, cx)
        });
        doc.update_in(cx, |d, w, cx| {
            d.type_at_start("edited ", cx);
            d.recovery_due = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
            d.flush_draft(cx);
            let dir = d.history_dir();
            assert_eq!(
                fs::read_to_string(dir.join("draft")).unwrap(),
                "edited original"
            );
            d.source = super::text::Source::opened("original".into());
            d.dirty = false;
            d.recover();
            assert!(!dir.join("draft").exists());
            let text = fs::read_to_string(&versions(&dir)[0]).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), "original");
            d.restore_version("stale", &text, w, cx);
            assert_eq!(d.source, "original");
            d.restore_version("original", &text, w, cx);
            assert_eq!(d.source, "edited original");
            d.undo(w, cx);
            assert_eq!(d.source, "original");
        });
    }

    /// With Auto-save off the draft is all there is of what was typed when the app dies.
    #[gpui_kit::test]
    fn a_crash_leaves_the_draft_to_the_next_opening(cx: &mut gpui_kit::TestAppContext) {
        use super::{Doc, Notice};
        use std::{fs, time::Duration};
        let root = super::disk::kept_dir().join("crash");
        fs::create_dir_all(&root).unwrap();
        let file = root.join("chapter.txt");
        fs::write(&file, "original").unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(super::AppSettings {
                autosave: false,
                ..Default::default()
            });
        });
        let open = |cx: &mut gpui_kit::TestAppContext| {
            let root = root.clone();
            let (doc, _) = cx.add_window_view(|w, cx| {
                Doc::new(root, "chapter.txt".into(), Default::default(), w, cx)
            });
            doc
        };
        let doc = open(cx);
        let dir = doc.update(cx, |d, cx| {
            d.type_at_start("edited ", cx);
            // (it waits by the real clock)
            *d.recovery_due.as_mut().expect("a draft is due") -= Duration::from_secs(2);
            d.history_dir()
        });
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        let text = |p: &std::path::Path| fs::read_to_string(p).unwrap();
        assert_eq!(text(&dir.join("draft")), "edited original");
        // the file opened anew, nothing having been saved or closed
        let again = open(cx);
        cx.read(|cx| {
            let d = again.read(cx);
            assert!(d.notices.contains(&Notice::Recovery));
            assert_eq!(d.source, "original");
        });
        let recovered = &versions(&dir)[0];
        assert!(recovered.to_string_lossy().contains("Recovered"));
        assert_eq!(text(recovered), "edited original");
        assert_eq!(text(&file), "original");
        fs::remove_dir_all(&root).unwrap();
    }

    #[gpui_kit::test]
    fn saves_close_together_keep_one_automatic_version(cx: &mut gpui_kit::TestAppContext) {
        use super::Doc;
        use std::fs;
        let root = super::disk::kept_dir().join("spaced");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.txt"), "0").unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(super::AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|w, cx| {
            Doc::new(root.clone(), "a.txt".into(), Default::default(), w, cx)
        });
        doc.update_in(cx, |d, w, cx| {
            let dir = d.history_dir();
            let texts = || -> Vec<String> {
                let read = |p| fs::read_to_string(p).unwrap();
                versions(&dir).iter().map(read).collect()
            };
            let save = |d: &mut Doc, cx: &mut _| {
                d.type_at_start("+", cx);
                d.save(cx);
                assert!(!d.dirty);
            };
            for _ in 0..4 {
                save(d, cx);
            }
            assert_eq!(texts(), ["0"], "the text before the first of them");
            // a named one is made whenever asked, and holds no automatic one back
            d.named_version("mine", cx);
            assert_eq!(texts(), ["++++0", "0"]);
            let old = std::time::SystemTime::now() - super::APART;
            let first = versions(&dir).pop().unwrap();
            let file = fs::File::options().write(true).open(first).unwrap();
            file.set_modified(old).unwrap();
            save(d, cx);
            save(d, cx);
            assert_eq!(texts(), ["++++0", "++++0", "0"]);
            // another program's text given up for the one here is kept, however soon
            d.type_at_start("+", cx);
            fs::write(root.join("a.txt"), "theirs").unwrap();
            d.save(cx);
            d.resolve_conflict(true, w, cx);
            d.save(cx);
            assert_eq!(texts()[0], "theirs");
            assert_eq!(texts().len(), 4);
        });
    }

    #[test]
    fn versions_follow_a_renamed_file_and_folder() {
        use std::fs;
        let root = super::disk::kept_dir().join("renamed");
        fs::create_dir_all(root.join("new/deep")).unwrap();
        for file in ["b.tex", "new/one.tex", "new/deep/two.tex"] {
            fs::write(root.join(file), "").unwrap();
        }
        let at = |file: &str| dir_of(&root.join(file));
        let keep = |file: &str, text: &str| {
            snapshot(&at(file), "Checkpoint — named", text).unwrap();
        };
        let texts = |file: &str| -> Vec<String> {
            let read = |p| fs::read_to_string(p).unwrap();
            versions(&at(file)).iter().map(read).collect()
        };
        keep("b.tex", "already there");
        keep("a.tex", "taken along");
        // the same name at both: neither is lost
        fs::write(at("a.tex").join("draft"), "a").unwrap();
        fs::write(at("b.tex").join("draft"), "b").unwrap();
        follow(&root, "a.tex", "b.tex").unwrap();
        assert_eq!(texts("b.tex"), ["taken along", "already there"]);
        assert!(texts("a.tex").is_empty());
        assert_eq!(fs::read(at("a.tex").join("draft")).unwrap(), b"a");
        assert_eq!(fs::read(at("b.tex").join("draft")).unwrap(), b"b");
        // a folder: every file under it, and none beside it
        keep("old/one.tex", "1");
        keep("old/deep/two.tex", "2");
        keep("older.tex", "beside");
        follow(&root, "old", "new").unwrap();
        assert_eq!(texts("new/one.tex"), ["1"]);
        assert_eq!(texts("new/deep/two.tex"), ["2"]);
        assert!(!at("old/one.tex").exists());
        assert_eq!(texts("older.tex"), ["beside"]);
    }

    #[test]
    fn checkpoints_survive_rotation() {
        let dir = super::disk::kept_dir().join("rotate");
        snapshot(&dir, "Checkpoint — 開始", "first").unwrap();
        for i in 0..35 {
            snapshot(&dir, "Automatic", &i.to_string()).unwrap();
        }
        let files = versions(&dir);
        assert_eq!(files.len(), 31);
        assert_eq!(
            std::fs::read_to_string(files.last().unwrap()).unwrap(),
            "first"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
