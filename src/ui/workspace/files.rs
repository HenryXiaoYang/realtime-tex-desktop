// The project's files: the project panel's tree, opening files in tabs, and the file commands
// (new, rename, duplicate, trash).
use super::files_panel::Rename;
use super::*;
use crate::ui::unsaved;
use unicode_segmentation::UnicodeSegmentation as _;

/// A file command on a project path.
type FileAction = dyn Fn(&mut Workspace, String, &mut Window, &mut Context<Workspace>);

pub(super) fn can_open(path: &str) -> bool {
    const BINARY: &[&str] = &["gif", "eps", "svg", "zip", "gz", "synctex"];
    let binary = Path::new(path)
        .extension()
        .is_some_and(|e| BINARY.iter().any(|b| e.eq_ignore_ascii_case(b)));
    viewer::can_view(path) || !binary
}

impl Workspace {
    /// Show `path` in a tab, opening it if needed. Binary files (images, PDFs) do not open.
    pub(crate) fn open(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab(path, false, window, cx)
    }
    pub(super) fn open_tab(
        &mut self,
        path: String,
        deferred: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.tabs.iter().position(|d| d.read(cx).path == path) {
            self.activate(ix, cx);
            return;
        }
        // PDFs and images open in a viewer; other binary files do not open
        let why = if viewer::can_view(&path) {
            None
        } else if !can_open(&path) {
            Some(NOT_TEXT.to_string())
        } else {
            unreadable(&self.root.join(&path))
        };
        if let Some(why) = why {
            self.status = format!("Can’t open {path}: {why}");
            cx.notify();
            return;
        }
        let (root, resources) = (self.root.clone(), self.resources.clone());
        let doc = cx.new(|cx| {
            if deferred {
                Doc::load(root, path, resources, true, window, cx)
            } else {
                Doc::new(root, path, resources, window, cx)
            }
        });
        // the tour's files are what it explains: pages, whatever new files open in
        if self.root == tour::dir() {
            doc.update(cx, |d, cx| d.set_source_mode(false, window, cx));
        }
        // what it has to tell (also from opening: rtex not found)
        self.show_notices(&doc, window, cx);
        self._subs
            .push(cx.observe_in(&doc, window, |this, doc, window, cx| {
                this.show_notices(&doc, window, cx);
                cx.notify();
            }));
        self._subs.push(cx.subscribe_in(
            &doc,
            window,
            |this, from, ev: &crate::ui::editor::Follow, w, cx| {
                if this.doc() != Some(from) {
                    return;
                }
                this.remember(cx);
                this.open(ev.file.clone(), w, cx);
                if let Some(d) = this.doc().filter(|d| d.read(cx).path == ev.file) {
                    d.update(cx, |d, cx| d.visit_offset(ev.at, w, cx));
                }
            },
        ));
        if self.runtime.profile.budget != 0 {
            doc.update(cx, |d, c| {
                d.apply_profile(self.runtime.profile.budget, false, window, c)
            });
        }
        self.tabs.push(doc);
        self.activate(self.tabs.len() - 1, cx);
    }

    pub(super) fn activate(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.active = ix;
        if let Some(doc) = self.doc() {
            doc.update(cx, |d, _| d.touch_tab());
        }
        self.checkpoint_tabs(cx);
        self.status.clear();
        if let Some(path) = self.shown_file(cx) {
            self.reveal(&path, cx);
            // (a selection of several is the user's, for what comes next)
            if self.files.selected.len() < 2 {
                self.files.pick(&path);
            }
            self.files.list.show(path);
        }
        cx.notify();
    }

    /// Close a tab. Edits not saved are asked about first (Save, Don’t Save, Cancel); with
    /// Auto-save on they are saved.
    pub(super) fn close(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs.get(ix).cloned() else {
            return;
        };
        // (the tour's scratch copy is not asked about)
        if !doc.read(cx).dirty || unsaved::silent(cx) || self.root == tour::dir() {
            return self.close_now(ix, window, cx);
        }
        let answer = unsaved::ask(&[doc.read(cx).path.clone()], window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // the tabs may have moved while the question was open
                let Some(ix) = this.tabs.iter().position(|d| d == &doc) else {
                    return;
                };
                match answer {
                    unsaved::Answer::Cancel => {}
                    unsaved::Answer::Save => this.close_now(ix, window, cx),
                    unsaved::Answer::DontSave => {
                        doc.update(cx, |d, cx| d.discard(window, cx));
                        this.close_now(ix, window, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// The open files with edits not saved, by their paths in the project.
    pub fn unsaved(&self, cx: &App) -> Vec<String> {
        self.tabs
            .iter()
            .map(|d| d.read(cx))
            .filter(|d| d.dirty)
            .map(|d| d.path.clone())
            .collect()
    }

    /// Every open file's edits not saved thrown away ("Don’t Save").
    pub fn discard_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for d in &self.tabs {
            d.update(cx, |d, cx| d.discard(window, cx));
        }
    }

    /// Close a tab now; its unsaved edits are saved first, so nothing is lost.
    fn close_now(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        let doc = self.tabs.remove(ix);
        let kept = doc.update(cx, |d, cx| {
            d.release_images(window);
            d.save_closing(cx)
        });
        if self.active > ix || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        let active = self.active;
        self.activate(active, cx);
        if let Some(kept) = kept {
            self.status = kept.message.clone();
            self.show_kept(kept, window, cx);
        }
    }

    pub fn save_all(&mut self, cx: &mut Context<Self>) {
        for d in &self.tabs {
            d.update(cx, |d, cx| d.save(cx));
        }
    }

    /// The window or app closing: every tab saved, or its edits kept aside, which the next window
    /// tells.
    pub fn save_closing(&mut self, cx: &mut Context<Self>) {
        let kept = self
            .tabs
            .iter()
            .filter_map(|d| d.update(cx, |d, cx| d.save_closing(cx)));
        crate::ui::editor::tell_later(kept.collect());
    }

    /// A new file or folder in `dir` (relative; "" is the project root), then its name is
    /// edited in place.
    pub(super) fn new_entry(
        &mut self,
        dir: &str,
        folder: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (stem, ext) = if folder {
            ("New Folder", "")
        } else {
            ("untitled", ".tex")
        };
        let parent = self.root.join(dir);
        let path = (1..)
            .map(|n| {
                parent.join(if n == 1 {
                    format!("{stem}{ext}")
                } else {
                    format!("{stem} {n}{ext}")
                })
            })
            .find(|p| !p.exists())
            .unwrap();
        let res = if folder {
            std::fs::create_dir(&path)
        } else {
            std::fs::write(&path, "")
        };
        if !dir.is_empty() {
            self.files.expanded.insert(dir.to_string());
        }
        let look = self.look_at_disk(cx);
        match res {
            Err(e) => {
                self.status = format!("Couldn’t create {}: {e}", path.display());
                let name = path
                    .file_name()
                    .map_or(String::new(), |n| n.to_string_lossy().to_string());
                self.notify_failed(
                    format!("Couldn’t create {name}"),
                    crate::ui::plain_error(&e),
                    window,
                    cx,
                );
            }
            Ok(()) => {
                if let Some(rel) = self.rel(&path) {
                    self.rename_after(look, rel, window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Edit the name of `rel`, made just now, once `look` has it in the tree.
    fn rename_after(
        &mut self,
        look: Task<()>,
        rel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            look.await;
            let _ = this.update_in(cx, |this, window, cx| this.start_rename(rel, window, cx));
        })
        .detach();
    }

    pub(super) fn rel(&self, path: &Path) -> Option<String> {
        Some(crate::ui::slashed(path.strip_prefix(&self.root).ok()?))
    }

    /// Edit the name of the tree entry at `rel` in place; Enter or a click away renames it,
    /// Escape cancels.
    pub(super) fn start_rename(
        &mut self,
        rel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = Path::new(&rel)
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().to_string());
        // the name without its extension is selected, as in Finder
        let stem = Path::new(&name)
            .file_stem()
            .map_or(0, |s| s.to_string_lossy().graphemes(true).count());
        let state = cx.new(|cx| TextField::new(window, cx).with_text(name));
        state.update(cx, |s, cx| s.move_to(0, cx));
        window.focus(&state.focus_handle(cx), cx);
        // (by its keys, once it is there: a field tells its selection but does not take one)
        let field = state.downgrade();
        window.on_next_frame(move |window, cx| {
            let select = Keystroke::parse("shift-right").expect("a key");
            for _ in 0..stem {
                let there = field
                    .upgrade()
                    .is_some_and(|f| f.focus_handle(cx).is_focused(window));
                if there {
                    window.dispatch_keystroke(select.clone(), cx);
                }
            }
        });
        let _sub = cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &FieldEvent, window, cx| match ev {
                FieldEvent::Submit => this.commit_rename(true, window, cx),
                // left by Tab: the name is taken as by Enter, and the list is next
                FieldEvent::Blur if window.last_input_was_keyboard() => {
                    this.commit_rename(true, window, cx);
                    if let Some(r) = &mut this.files.rename {
                        r.left = true;
                        window.focus(&this.files.list.focus, cx);
                    }
                }
                FieldEvent::Blur => this.commit_rename(false, window, cx),
                // typing again: the error under the field goes
                FieldEvent::Change => {
                    if let Some(r) = &mut this.files.rename {
                        (r.error, r.left) = (None, false);
                        cx.notify();
                    }
                }
                FieldEvent::Focus => {}
            },
        );
        self.files.pick(&rel);
        self.files.rename = Some(Rename {
            rel,
            field: state,
            error: None,
            left: false,
            _sub,
        });
        cx.notify();
    }

    pub(super) fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.files.rename = None;
        window.focus(&self.files.list.focus, cx);
        cx.notify();
    }

    /// The name typed taken (Enter: `enter`; else the field was left). A name that cannot be
    /// keeps the field open after Enter, with why under it and the name as typed; leaving the
    /// field then gives the rename up.
    pub(super) fn commit_rename(
        &mut self,
        enter: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(rename) = &self.files.rename else {
            return;
        };
        let rel = rename.rel.clone();
        let name = rename.field.read(cx).text().trim().to_string();
        let old = self.root.join(&rel);
        let new = old.with_file_name(&name);
        let invalid = if name.contains('/') || name.starts_with('.') {
            Some("A name can’t contain / or start with a dot".to_string())
        } else if new != old && new.exists() {
            Some(format!("{name} is already in this folder"))
        } else {
            None
        };
        if let Some(why) = invalid.clone().filter(|_| enter && !name.is_empty()) {
            if let Some(r) = &mut self.files.rename {
                r.error = Some(why);
            }
            cx.notify();
            return;
        }
        self.files.rename = None;
        if enter {
            window.focus(&self.files.list.focus, cx);
        }
        if name.is_empty() || new == old || invalid.is_some() {
        } else if let Some(new_rel) = self.rel(&new) {
            // open files under it are saved, closed, and reopened under the new name
            let moved = self.close_under(&rel, true, window, cx);
            match std::fs::rename(&old, &new) {
                Ok(()) => {
                    // (before they open: opening looks for a draft among the versions)
                    self.move_places(&rel, &new_rel);
                    for p in moved {
                        self.open(format!("{new_rel}{}", &p[rel.len()..]), window, cx);
                    }
                }
                Err(e) => {
                    self.status = format!("Couldn’t rename {rel}: {e}");
                    self.notify_failed(
                        format!("Couldn’t rename {rel}"),
                        crate::ui::plain_error(&e),
                        window,
                        cx,
                    );
                    for p in moved {
                        self.open(p, window, cx);
                    }
                }
            }
        }
        self.refresh_tree(cx);
        cx.notify();
    }

    /// Close the tabs of `rel` and everything under it (saving them, or dropping their edits);
    /// returns their paths.
    pub(super) fn close_under(
        &mut self,
        rel: &str,
        save: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<String> {
        let under = |p: &str| p == rel || p.starts_with(&format!("{rel}/"));
        let mut closed = vec![];
        while let Some(ix) = self.tabs.iter().position(|d| under(&d.read(cx).path)) {
            let doc = self.tabs[ix].clone();
            closed.push(doc.read(cx).path.clone());
            if save {
                // a rename or move: the edits go with the file, nothing to ask
                self.close_now(ix, window, cx);
            } else {
                self.tabs.remove(ix);
                doc.update(cx, |d, _| d.release_images(window));
                self.active = self.active.min(self.tabs.len().saturating_sub(1));
            }
        }
        let active = self.active;
        self.activate(active, cx);
        closed
    }

    /// Move to the Trash (recoverable), closing its tabs without saving.
    pub(super) fn trash(&mut self, rel: String, window: &mut Window, cx: &mut Context<Self>) {
        self.close_under(&rel, false, window, cx);
        let path = self.root.join(&rel);
        let task = cx.background_executor().spawn(async move {
            match trash_command(&path).output() {
                Ok(o) if o.status.success() => None,
                Ok(o) => Some(String::from_utf8_lossy(&o.stderr).trim().to_string()),
                Err(e) => Some(e.to_string()),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let failed = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.status = match &failed {
                    None => format!("Moved {rel} to the Trash"),
                    Some(why) => format!("Couldn’t move {rel} to the Trash: {why}"),
                };
                if let Some(why) = failed {
                    this.notify_failed(
                        format!("Couldn’t move {rel} to the Trash"),
                        why,
                        window,
                        cx,
                    );
                }
                this.refresh_tree(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// A copy next to the file: “name copy.ext”, “name copy 2.ext”…
    pub(super) fn duplicate(&mut self, rel: String, window: &mut Window, cx: &mut Context<Self>) {
        self.save_all(cx);
        let path = self.root.join(&rel);
        let stem = path
            .file_stem()
            .map_or(String::new(), |s| s.to_string_lossy().to_string());
        let ext = path
            .extension()
            .map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
        let copy = (1..)
            .map(|n| {
                path.with_file_name(if n == 1 {
                    format!("{stem} copy{ext}")
                } else {
                    format!("{stem} copy {n}{ext}")
                })
            })
            .find(|p| !p.exists())
            .unwrap();
        if let Err(e) = std::fs::copy(&path, &copy) {
            self.status = format!("Couldn’t duplicate {rel}: {e}");
            self.notify_failed(
                format!("Couldn’t duplicate {rel}"),
                crate::ui::plain_error(&e),
                window,
                cx,
            );
        }
        let look = self.look_at_disk(cx);
        if let Some(r) = self.rel(&copy) {
            self.rename_after(look, r, window, cx);
        }
    }

    /// The right-click menu of a tree entry.
    pub(super) fn tree_menu(
        weak: &WeakEntity<Self>,
        root: &Path,
        rel: &str,
        folder: bool,
    ) -> Vec<MenuEntry> {
        let item = |label: &'static str, f: Rc<FileAction>| {
            let (weak, rel) = (weak.clone(), rel.to_string());
            MenuItem::new(label)
                .label(label)
                .on_select(move |window, cx| {
                    let rel = rel.clone();
                    let _ = weak.update(cx, |this, cx| f(this, rel, window, cx));
                })
        };
        let abs = root.join(rel);
        let shell = |label: &'static str, reveal: bool| {
            let abs = abs.clone();
            item(
                label,
                Rc::new(move |_, _, _, cx| {
                    if reveal {
                        cx.reveal_path(&abs)
                    } else {
                        cx.open_with_system(&abs)
                    }
                }),
            )
        };
        let copy = |label: &'static str, text: String| {
            item(
                label,
                Rc::new(move |_, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
                }),
            )
        };
        // new entries go into a folder, or next to a file
        let dir = if folder {
            rel.to_string()
        } else {
            Path::new(rel)
                .parent()
                .map_or(String::new(), |p| p.to_string_lossy().to_string())
        };
        let (d1, d2) = (dir.clone(), dir);
        let mut menu: Vec<MenuEntry> = vec![];
        if !folder {
            menu.extend([
                item("Open", Rc::new(|this, rel, w, cx| this.open(rel, w, cx))).into(),
                shell("Open in Default App", false).into(),
                MenuSeparator::new().into(),
            ]);
        }
        menu.extend([
            item(
                "New File",
                Rc::new(move |this, _, w, cx| this.new_entry(&d1, false, w, cx)),
            )
            .into(),
            item(
                "New Folder",
                Rc::new(move |this, _, w, cx| this.new_entry(&d2, true, w, cx)),
            )
            .into(),
            MenuSeparator::new().into(),
            shell(REVEAL, true).into(),
            copy("Copy Path", abs.to_string_lossy().to_string()).into(),
            copy("Copy Relative Path", rel.to_string()).into(),
            MenuSeparator::new().into(),
            item(
                "Rename…",
                Rc::new(|this, rel, w, cx| this.start_rename(rel, w, cx)),
            )
            .into(),
            item(
                "Duplicate",
                Rc::new(|this, rel, w, cx| this.duplicate(rel, w, cx)),
            )
            .disabled(folder)
            .into(),
            item(
                "Move to Trash",
                Rc::new(|this, rel, w, cx| this.trash(rel, w, cx)),
            )
            .tone(beui::dropdown_menu::MenuTone::Destructive)
            .into(),
        ]);
        menu
    }
}

const NOT_TEXT: &str = "it isn’t a text file";

/// Why the file cannot open as text, if it cannot: a document in another encoding is text all
/// the same, and says what to do about it.
fn unreadable(path: &Path) -> Option<String> {
    let e = std::fs::read_to_string(path).err()?;
    let binary = e.kind() == std::io::ErrorKind::InvalidData
        && path.extension().is_none_or(|e| e != "tex")
        && std::fs::read(path).is_ok_and(|b| b.contains(&0));
    Some(if binary {
        NOT_TEXT.into()
    } else {
        crate::ui::plain_error(&e)
    })
}

/// Whether the file tree leaves `name` out: a dot file (unless they show), or a name matching
/// one of the comma-separated patterns.
pub(super) fn hidden(name: &str, s: &settings::AppSettings) -> bool {
    let name: Vec<char> = name.chars().collect();
    (name.first() == Some(&'.') && !s.show_hidden_files)
        || s.hide_files
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .any(|p| glob(&p.chars().collect::<Vec<_>>(), &name))
}

/// `name` matches `pat`, where `*` stands for any run of characters and `?` for one.
fn glob(pat: &[char], name: &[char]) -> bool {
    match pat.split_first() {
        None => name.is_empty(),
        Some(('*', rest)) => (0..=name.len()).any(|i| glob(rest, &name[i..])),
        Some((p, rest)) => name
            .split_first()
            .is_some_and(|(n, name)| (*p == '?' || p == n) && glob(rest, name)),
    }
}

/// What the file manager is called here.
const REVEAL: &str = if cfg!(target_os = "macos") {
    "Reveal in Finder"
} else if cfg!(windows) {
    "Show in Explorer"
} else {
    "Show in File Manager"
};

/// The command that moves `path` to the Trash (the Recycle Bin on Windows), recoverably.
fn trash_command(path: &Path) -> std::process::Command {
    if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("/usr/bin/trash");
        c.arg(path);
        c
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("powershell");
        let kind = if path.is_dir() { "Directory" } else { "File" };
        // a quoted PowerShell string: a ' inside is written ''
        let quoted = path.to_string_lossy().replace('\'', "''");
        c.args([
            "-NoProfile",
            "-Command",
            &format!(
                "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::Delete{kind}('{quoted}', 'OnlyErrorDialogs', 'SendToRecycleBin')"
            ),
        ]);
        c
    } else {
        let mut c = std::process::Command::new("gio");
        c.arg("trash").arg(path);
        c
    }
}

#[cfg(test)]
mod tests {
    use super::{NOT_TEXT, hidden, unreadable};
    use crate::ui::workspace::Workspace;
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext, Entity, TestAppContext, VisualTestContext, Window, px, size};

    /// A window on `file` of a project holding it, nothing clicked in.
    pub(crate) fn window_on<'a>(
        name: &str,
        file: &str,
        text: &str,
        settings: AppSettings,
        cx: &'a mut TestAppContext,
    ) -> (
        std::path::PathBuf,
        Entity<Workspace>,
        &'a mut VisualTestContext,
    ) {
        let dir = std::env::temp_dir().join(format!("rtd-unsaved-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(file), text).unwrap();
        cx.executor().allow_parking();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(settings);
        });
        let mut made = None;
        let (_, cx) = cx.add_window_view(|window: &mut Window, cx| {
            let ws = cx.new(|cx| Workspace::new(dir.clone(), Some(file.into()), window, cx));
            made = Some(ws.clone());
            Root::new(ws, window, cx)
        });
        cx.simulate_resize(size(px(1200.0), px(800.0)));
        cx.run_until_parked();
        (dir, made.unwrap(), cx)
    }

    /// Auto-save off, so closing or quitting with edits asks.
    fn asking() -> AppSettings {
        AppSettings {
            autosave: false,
            ..AppSettings::default()
        }
    }

    /// Something typed in the open file, not saved.
    pub(crate) fn type_in(ws: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext) {
        let doc = cx
            .read(|cx| ws.read(cx).doc().cloned())
            .expect("a file open");
        doc.update(cx, |d, cx| d.type_at_start(text, cx));
        cx.run_until_parked();
        assert!(cx.read(|cx| doc.read(cx).dirty));
    }

    /// Whether the question about edits not saved waits.
    fn asked(cx: &mut VisualTestContext) -> bool {
        cx.update(|window, cx| crate::ui::dialog::asking(window, cx))
    }

    /// The question answered with `keys`: Save has them as it opens, then Don’t Save, then Cancel.
    fn answer(keys: &[&str], cx: &mut VisualTestContext) {
        // the frame that hands it the keys
        cx.update(|window, cx| window.simulate_next_frame(cx));
        for key in keys {
            cx.update(|window, cx| window.press(key, cx));
            cx.run_until_parked();
        }
    }

    /// Cancel is the third button; whatever else closes the question cancels too, and asking
    /// again while it waits asks nothing new.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn nothing_but_save_and_dont_save_closes_a_tab_with_edits(cx: &mut TestAppContext) {
        use crate::ui::dialog::WindowExt as _;
        let (dir, ws, cx) = window_on("cancel", "a.txt", "words\n", asking(), cx);
        type_in(&ws, "more ", cx);
        let keys: [&[&str]; 3] = [
            &["tab", "tab", "enter"],
            &["tab", "tab", "tab", "enter"],
            &[],
        ];
        for keys in keys {
            for _ in 0..2 {
                ws.update_in(cx, |ws, window, cx| ws.close(0, window, cx));
                cx.run_until_parked();
            }
            assert!(asked(cx));
            answer(keys, cx);
            if keys.is_empty() {
                cx.simulate_click(gpui_kit::point(px(4.0), px(400.0)), Default::default());
                cx.run_until_parked();
            }
            assert!(!asked(cx), "{keys:?}");
            assert!(
                !cx.update(|window, cx| window.has_active_dialog(cx)),
                "one question"
            );
            assert_eq!(cx.read(|cx| ws.read(cx).unsaved(cx)), ["a.txt"], "{keys:?}");
        }
        // a press on the question itself leaves Save the default
        ws.update_in(cx, |ws, window, cx| ws.close(0, window, cx));
        cx.run_until_parked();
        answer(&[], cx);
        let save = cx.debug_bounds("answer-0").unwrap();
        cx.simulate_click(
            save.origin - gpui_kit::point(px(20.0), px(20.0)),
            Default::default(),
        );
        answer(&["enter"], cx);
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "more words\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A window gone with its question open answers it: quitting does not wait for ever.
    #[gpui_kit::test]
    fn a_question_goes_with_its_window(cx: &mut TestAppContext) {
        let (dir, _ws, cx) = window_on("gone", "a.txt", "words\n", asking(), cx);
        let answer = cx.update(|window, cx| {
            let answer = crate::ui::unsaved::ask(&["a.txt".into()], window, cx);
            window.remove_window();
            answer
        });
        cx.run_until_parked();
        let answer = cx.foreground_executor().block_test(answer);
        assert_eq!(answer, crate::ui::unsaved::Answer::Cancel);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn closing_a_tab_with_edits_not_saved_asks_first(cx: &mut TestAppContext) {
        let (dir, ws, cx) = window_on("tab", "a.txt", "words\n", asking(), cx);
        let file = dir.join("a.txt");
        let tabs = |cx: &mut VisualTestContext| cx.read(|cx| ws.read(cx).tabs.len());
        let close = |cx: &mut VisualTestContext| {
            ws.update_in(cx, |ws, window, cx| ws.close(0, window, cx));
            cx.run_until_parked();
        };
        type_in(&ws, "more ", cx);
        assert_eq!(cx.read(|cx| ws.read(cx).unsaved(cx)), ["a.txt"]);
        // Cancel: the tab stays, with its edits
        close(cx);
        assert!(asked(cx), "asked");
        answer(&["escape"], cx);
        cx.run_until_parked();
        assert_eq!(tabs(cx), 1);
        assert_eq!(cx.read(|cx| ws.read(cx).unsaved(cx)), ["a.txt"]);
        // Don't Save: closed, the file as it was
        close(cx);
        answer(&["tab", "enter"], cx);
        cx.run_until_parked();
        assert_eq!(tabs(cx), 0);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "words\n");
        // Save: closed, the edits in the file
        ws.update_in(cx, |ws, window, cx| ws.open("a.txt".into(), window, cx));
        cx.run_until_parked();
        type_in(&ws, "more ", cx);
        close(cx);
        answer(&["enter"], cx);
        cx.run_until_parked();
        assert_eq!(tabs(cx), 0);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "more words\n");
        // nothing to save: nothing asked
        ws.update_in(cx, |ws, window, cx| ws.open("a.txt".into(), window, cx));
        cx.run_until_parked();
        close(cx);
        assert!(!asked(cx));
        assert_eq!(tabs(cx), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn closing_a_window_with_edits_not_saved_asks_first(cx: &mut TestAppContext) {
        let (dir, ws, cx) = window_on("window", "a.txt", "words\n", asking(), cx);
        cx.update(|_, cx| cx.set_global(crate::ui::projects::Projects::default()));
        let this = cx.update(|window, _| window.window_handle());
        let file = dir.join("a.txt");
        let close = |cx: &mut VisualTestContext| {
            let weak = ws.downgrade();
            let now =
                cx.update(|window, cx| crate::ui::projects::should_close(&dir, &weak, window, cx));
            cx.run_until_parked();
            now
        };
        type_in(&ws, "more ", cx);
        // asked, and it stays open until answered; Cancel keeps it and its edits
        assert!(!close(cx));
        assert!(asked(cx));
        answer(&["escape"], cx);
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| ws.read(cx).unsaved(cx)), ["a.txt"]);
        assert!(cx.read(|cx| cx.windows().contains(&this)), "still open");
        // Don't Save: it closes, and the file is as it was
        assert!(!close(cx));
        answer(&["tab", "enter"], cx);
        cx.run_until_parked();
        // (the welcome window takes its place, the last project window being gone)
        assert!(!cx.read(|cx| cx.windows().contains(&this)), "closed");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "words\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn quitting_with_edits_not_saved_asks_first(cx: &mut TestAppContext) {
        use crate::ui::projects;
        let (dir, ws, cx) = window_on("quit", "a.txt", "words\n", asking(), cx);
        let file = dir.join("a.txt");
        cx.update(|window, cx| {
            cx.set_global(projects::Projects::default());
            cx.on_action(|_: &crate::ui::workspace::Quit, cx| projects::quit(cx));
            projects::track(dir.clone(), window.window_handle(), ws.downgrade(), cx);
        });
        type_in(&ws, "more ", cx);
        // as the menu and ⌘Q send it
        let quit = |cx: &mut VisualTestContext| {
            cx.dispatch_action(crate::ui::workspace::Quit);
            cx.run_until_parked();
        };
        quit(cx);
        assert!(asked(cx), "asked before quitting");
        answer(&["escape"], cx);
        cx.run_until_parked();
        assert!(!cx.read(projects::quitting), "Cancel: no quitting");
        assert_eq!(cx.read(|cx| ws.read(cx).unsaved(cx)), ["a.txt"]);
        // Don't Save: the file as it was, and the app quits
        quit(cx);
        answer(&["tab", "enter"], cx);
        cx.run_until_parked();
        assert!(cx.read(projects::quitting));
        assert!(cx.read(|cx| ws.read(cx).unsaved(cx)).is_empty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "words\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn saving_when_a_window_closes_keeps_the_edits(cx: &mut TestAppContext) {
        let (dir, ws, cx) = window_on("window-save", "a.txt", "words\n", asking(), cx);
        cx.update(|_, cx| cx.set_global(crate::ui::projects::Projects::default()));
        let this = cx.update(|window, _| window.window_handle());
        type_in(&ws, "more ", cx);
        let weak = ws.downgrade();
        assert!(
            !cx.update(|window, cx| crate::ui::projects::should_close(&dir, &weak, window, cx))
        );
        cx.run_until_parked();
        answer(&["enter"], cx);
        cx.run_until_parked();
        assert!(!cx.read(|cx| cx.windows().contains(&this)), "closed");
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "more words\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn saving_when_quitting_keeps_the_edits(cx: &mut TestAppContext) {
        use crate::ui::projects;
        let (dir, ws, cx) = window_on("quit-save", "a.txt", "words\n", asking(), cx);
        cx.update(|window, cx| {
            cx.set_global(projects::Projects::default());
            cx.on_action(|_: &crate::ui::workspace::Quit, cx| projects::quit(cx));
            projects::track(dir.clone(), window.window_handle(), ws.downgrade(), cx);
        });
        type_in(&ws, "more ", cx);
        cx.dispatch_action(crate::ui::workspace::Quit);
        cx.run_until_parked();
        answer(&["enter"], cx);
        cx.run_until_parked();
        assert!(cx.read(projects::quitting));
        assert!(cx.read(|cx| ws.read(cx).unsaved(cx)).is_empty());
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "more words\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn with_auto_save_on_closing_saves_without_asking(cx: &mut TestAppContext) {
        let (dir, ws, cx) = window_on("auto", "a.txt", "words\n", AppSettings::default(), cx);
        type_in(&ws, "more ", cx);
        ws.update_in(cx, |ws, window, cx| ws.close(0, window, cx));
        cx.run_until_parked();
        assert!(!asked(cx));
        assert_eq!(cx.read(|cx| ws.read(cx).tabs.len()), 0);
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "more words\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    use crate::ui::settings::AppSettings;

    #[test]
    fn a_document_in_another_encoding_says_what_to_do() {
        let dir = std::env::temp_dir().join(format!("rtd-encoding-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let why = |name: &str, bytes: &[u8]| {
            std::fs::write(dir.join(name), bytes).unwrap();
            unreadable(&dir.join(name))
        };
        assert!(why("gbk.tex", b"\xc4\xe3").unwrap().contains("not UTF-8"));
        assert!(why("notes.txt", b"caf\xe9").unwrap().contains("not UTF-8"));
        assert_eq!(why("data.bin", b"\0\xff\x01").as_deref(), Some(NOT_TEXT));
        assert_eq!(why("fine.tex", "é".as_bytes()), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_settings_hide_dot_files_and_names_matching_patterns() {
        let d = AppSettings::default();
        assert!(hidden(".git", &d));
        assert!(!hidden("main.aux", &d), "nothing else by default");
        let s = AppSettings {
            show_hidden_files: true,
            hide_files: " *.aux, build ,f?g.*, ".into(),
            ..d
        };
        assert!(!hidden(".git", &s), "dot files shown");
        assert!(hidden("main.aux", &s));
        assert!(hidden("build", &s), "a folder by its name");
        assert!(!hidden("build2", &s), "a pattern matches the whole name");
        assert!(
            hidden("fig.pdf", &s) && hidden("fög.png", &s),
            "? is one character"
        );
        assert!(!hidden("main.tex", &s) && !hidden("figs.pdf", &s));
    }
}

#[cfg(test)]
mod e2e {
    use super::super::Workspace;
    use crate::ui::settings::AppSettings;
    use gpui_kit::{AppContext, TestAppContext, WindowOptions};

    /// A name that cannot be keeps the rename field open after Enter, with why under it; leaving
    /// the field then gives the rename up, and nothing is renamed.
    #[gpui_kit::test]
    fn a_bad_name_is_said_at_the_field(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let d = dir.clone();
        let opening = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| {
                cx.new(|cx| Workspace::new(d, Some("a.txt".into()), window, cx))
            })
        });
        let (window, ws) = cx.foreground_executor().block_test(opening).unwrap();
        cx.update_window(window, |_, window, cx| {
            ws.update(cx, |this, cx| {
                this.start_rename("a.txt".into(), window, cx);
                let field = this.files.rename.as_ref().unwrap().field.clone();
                field.update(cx, |s, cx| s.set_text("b.txt", cx));
                this.commit_rename(true, window, cx);
                let left = this.files.rename.as_ref().expect("the field stays open");
                let why = left.error.clone().unwrap_or_default();
                assert!(why.contains("already"), "{why}");
                this.commit_rename(false, window, cx);
                assert!(this.files.rename.is_none(), "given up");
            });
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "b");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// A file renamed, or the folder it is in, keeps its version history.
    #[gpui_kit::test]
    fn versions_follow_a_rename(cx: &mut TestAppContext) {
        use super::super::search::tests::{project, untouched};
        use crate::ui::editor::history::list;
        let dir = project("rename-versions", &[("parts/a.txt", b"a")]);
        let (ws, cx) = untouched(&dir, Some("parts/a.txt"), cx);
        ws.update_in(cx, |this, window, cx| {
            let doc = this.doc().unwrap().clone();
            doc.update(cx, |d, cx| d.named_version("first", cx));
            for (old, name, now) in [
                ("parts/a.txt", "b.txt", "parts/b.txt"),
                ("parts", "chapters", "chapters/b.txt"),
            ] {
                this.start_rename(old.into(), window, cx);
                let field = this.files.rename.as_ref().unwrap().field.clone();
                field.update(cx, |s, cx| s.set_text(name, cx));
                this.commit_rename(true, window, cx);
                let doc = this.doc().unwrap().read(cx);
                assert_eq!(doc.path, now);
                let versions = list(&doc.history_dir());
                assert_eq!(versions.len(), 1, "{now}");
                assert!(versions[0].to_string_lossy().contains("first"));
            }
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
