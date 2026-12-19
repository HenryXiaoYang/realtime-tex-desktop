use super::*;
use sha2::{Digest, Sha256};
use std::{fs, io};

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
        for path in versions(dir)
            .into_iter()
            .filter(|p| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.get(29..))
                    == Some(" Automatic.tex")
            })
            .skip(30)
        {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

impl Doc {
    pub fn history_dir(&self) -> PathBuf {
        let key = Sha256::digest(self.root.join(&self.path).as_os_str().as_encoded_bytes());
        disk::kept_dir()
            .join("History")
            .join(key.iter().map(|b| format!("{b:02x}")).collect::<String>())
    }
    fn history_error(&mut self, e: io::Error) {
        self.notices.push(Notice::Failed {
            what: "Couldn’t save local version".into(),
            why: e.to_string(),
        });
    }
    pub(super) fn keep_previous(&mut self) {
        if self.source != self.disk.text
            && let Err(e) = snapshot(&self.history_dir(), "Automatic", &self.disk.text)
        {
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
            .and_then(|_| fs::write(&tmp, &self.source))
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
            if draft != self.source {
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
            if let Err(e) = snapshot(&self.history_dir(), "Before restore", &self.source) {
                self.history_error(e);
            } else {
                self.checkpoint();
                self.typing = None;
                self.overlay = None;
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
    use super::{snapshot, versions};
    #[gpui_kit::test]
    fn recovering_preserves_disk_and_restore_is_undoable(cx: &mut gpui_kit::TestAppContext) {
        use super::Doc;
        use std::fs;
        let root = super::disk::kept_dir().join("project");
        fs::create_dir_all(&root).unwrap();
        let file = root.join("chapter.txt");
        fs::write(&file, "original").unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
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
            d.source = "original".into();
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
