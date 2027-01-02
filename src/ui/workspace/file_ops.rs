// What is done to the project's files: moved, renamed, copied in, thrown away, and undone. The disk
// is used off the main thread. Nothing is ever written over, nothing is written outside the
// project's folder, and the TeX that names a file is asked about before it changes.
use super::files_panel::{base, join, parent};
use super::*;
use crate::document::academic::Revision;
use crate::document::file_refs;
use crate::ui::editor::read_text;
use std::collections::{BTreeMap, HashSet};
use std::io;

/// Files moved or renamed (from, to), files made, and the names in the TeX that changed with
/// them (each file under the path it has now): what undoing takes back.
#[derive(Clone)]
pub(super) struct Done {
    pub what: &'static str,
    moves: Vec<(String, String)>,
    made: Vec<String>,
    edits: Vec<Revision>,
}

/// The files cut or copied in the tree.
pub(super) struct Clip {
    pub paths: Vec<String>,
    pub cut: bool,
}

impl Clip {
    /// What stands for them on the clipboard: something else copied since takes their place.
    fn text(&self) -> String {
        self.paths.join("\n")
    }
}

/// `path`, or what it is in, is `folder`.
pub(super) fn is_in(path: &str, folder: &str) -> bool {
    folder.is_empty()
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// `paths` without those in another of them, which go with it.
pub(super) fn outermost(mut paths: Vec<String>) -> Vec<String> {
    let all = paths.clone();
    paths.retain(|p| !all.iter().any(|o| o != p && is_in(p, o)));
    paths
}

/// Whether something has this path, a link that leads nowhere too.
fn taken(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// The folder `dir` of the project, to write in; not one that a link leads out of it to.
fn writable(root: &Path, dir: &str) -> Result<PathBuf, String> {
    let path = root.join(dir);
    let real = path.canonicalize();
    let inside = root.canonicalize().and_then(|r| Ok(real?.starts_with(r)));
    match inside {
        Ok(true) => Ok(path),
        Ok(false) => Err(format!("“{dir}” is a link to a folder outside the project")),
        Err(e) => Err(crate::ui::plain_error(&e)),
    }
}

/// `name`, or “name copy.ext”, “name copy 2.ext”…: the first that is free in `dir` and not one
/// of `others`.
fn free_name(dir: &Path, name: &str, folder: bool, others: &HashSet<String>) -> String {
    let dot = name.rfind('.').filter(|&i| i > 0 && !folder);
    let (stem, ext) = name.split_at(dot.unwrap_or(name.len()));
    std::iter::once(name.to_string())
        .chain(std::iter::once(format!("{stem} copy{ext}")))
        .chain((2..).map(|n| format!("{stem} copy {n}{ext}")))
        .find(|n| !others.contains(n) && !taken(&dir.join(n)))
        .expect("a name that is free")
}

/// A file, or a folder with all in it, copied to a path that is free. Links in it stay links.
fn copy_all(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        // (`fs::copy` would write over one made meanwhile)
        fs_new(to)?;
        return std::fs::copy(from, to).map(drop);
    }
    std::fs::create_dir(to)?;
    for entry in std::fs::read_dir(from)? {
        let (from, to) = (entry?.path(), to);
        let to = to.join(from.file_name().unwrap_or_default());
        #[cfg(unix)]
        if from.is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(&from)?, to)?;
            continue;
        }
        copy_all(&from, &to)?;
    }
    Ok(())
}

/// An empty file at a path that is free.
fn fs_new(path: &Path) -> io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(drop)
}

/// Each file moved to a path that is free; when one cannot be, all are back where they were.
fn move_all(root: &Path, moves: &[(String, String)]) -> Result<(), String> {
    let mut done: Vec<&(String, String)> = vec![];
    for step in moves {
        let (from, to) = (root.join(&step.0), root.join(&step.1));
        let moved = (|| {
            writable(root, parent(&step.0))?;
            writable(root, parent(&step.1))?;
            // (the same file under another case, as `a.tex` and `A.tex` are on most Macs)
            let same = || Some(from.canonicalize().ok()? == to.canonicalize().ok()?);
            if taken(&to) && !(same() == Some(true) && !from.is_symlink()) {
                return Err(format!("“{}” is there already", step.1));
            }
            std::fs::rename(&from, &to).map_err(|e| crate::ui::plain_error(&e))
        })();
        if let Err(why) = moved {
            for (from, to) in done.into_iter().rev() {
                let _ = std::fs::rename(root.join(to), root.join(from));
            }
            return Err(why);
        }
        done.push(step);
    }
    Ok(())
}

/// What changes in the TeX of the project at `root` when `moves` are made; `open` has the text of
/// the files open in tabs. And the document of each of `tabs`.
fn names_after(
    root: &Path,
    open: &BTreeMap<String, String>,
    moves: &[(String, String)],
    tabs: Vec<String>,
) -> (file_refs::Plan, Vec<(String, String)>) {
    // (also those the tree hides: they are typeset all the same)
    let all = settings::AppSettings {
        hide_files: String::new(),
        ..Default::default()
    };
    let (paths, _) = search::tex_files(root, &all);
    // (pdfLaTeX also takes Latin-1, which is not written here: its names are only looked at)
    let mut odd = vec![];
    let files: Vec<_> = paths
        .into_iter()
        .map(|p| {
            let text = match open.get(&p) {
                Some(text) => text.clone(),
                None => match read_text(&root.join(&p), p.ends_with(".tex")) {
                    Ok((text, _)) => text,
                    Err(_) => {
                        odd.push(p.clone());
                        let bytes = std::fs::read(root.join(&p)).unwrap_or_default();
                        String::from_utf8_lossy(&bytes).into_owned()
                    }
                },
            };
            (p, text)
        })
        .collect();
    let main_for = |file: &str| crate::document::main_for(root, file);
    let is_file = |p: &str| root.join(p).is_file();
    let mut plan = file_refs::follow(&files, moves, &main_for, &is_file);
    let odd = plan.revisions.extract_if(.., |r| odd.contains(&r.path));
    plan.unread = odd.map(|r| r.path).collect();
    let mains = tabs.into_iter().map(|t| {
        let main = main_for(&t);
        (t, main)
    });
    (plan, mains.collect())
}

/// `text` written to a file whose text is still `before`, with the line endings it has.
fn write_after(path: &Path, tex: bool, before: &str, text: &str) -> Result<(), String> {
    let (now, crlf) = read_text(path, tex).map_err(|e| crate::ui::plain_error(&e))?;
    if now != before {
        return Err("it changed meanwhile".into());
    }
    let text = if crlf {
        text.replace('\n', "\r\n")
    } else {
        text.to_string()
    };
    crate::engine::project::write_whole(path, text.as_bytes())
        .map_err(|e| crate::ui::plain_error(&e))
}

/// “a.tex”, or “3 items”.
fn called(paths: &[String]) -> String {
    match paths {
        [one] => format!("“{}”", base(one)),
        _ => format!("{} items", paths.len()),
    }
}

/// `dir` as it is called.
fn folder_called(dir: &str) -> String {
    if dir.is_empty() {
        "the project’s folder".into()
    } else {
        format!("“{}”", base(dir))
    }
}

/// The question about the names in `revisions` of what `moves` move, and what it says under it.
fn names_question(revisions: &[Revision], moves: &[(String, String)]) -> (String, String) {
    let places: usize = revisions.iter().map(|r| r.count).sum();
    let (what, them) = match moves {
        [(one, _)] => (format!("“{}”", base(one)), "it"),
        _ => ("these files".into(), "them"),
    };
    let title = match places {
        1 => format!("Update the place that names {what}?"),
        n => format!("Update the {n} places that name {what}?"),
    };
    let mut files: Vec<String> = revisions
        .iter()
        .take(4)
        .map(|r| format!("{} ({})", r.path, r.count))
        .collect();
    if let (1, [one]) = (places, revisions) {
        files = vec![one.path.clone()];
    } else if revisions.len() > 4 {
        files.push(count(revisions.len() - 4, "more file", "more files"));
    }
    let last = files.pop().unwrap_or_default();
    let files = if files.is_empty() {
        last
    } else {
        format!("{} and {last}", files.join(", "))
    };
    let detail = format!("In {files}. Otherwise LaTeX no longer finds {them}.");
    (title, detail)
}

/// Whether the names in a closed file were written, or why not.
type Written = (Result<(), String>, Revision);

type Update<'a> = (&'a WeakEntity<Workspace>, &'a mut AsyncWindowContext);

/// Asks over the window; the number of the button pressed.
async fn ask(
    (this, cx): Update<'_>,
    title: String,
    detail: String,
    buttons: &'static [&'static str],
) -> Option<usize> {
    let (keys, answer) = this
        .update_in(cx, |_, window, cx| {
            let keys = window.focused(cx);
            (
                keys,
                dialog::prompt(&title, Some(&detail), buttons, window, cx),
            )
        })
        .ok()?;
    let answer = answer.await;
    // back to the list at once: once the question is gone the page would take them
    let _ = this.update_in(cx, |_, window, cx| {
        if let Some(keys) = keys {
            window.focus(&keys, cx);
        }
    });
    answer
}

impl Workspace {
    /// Something could not be done to the files: said, with why.
    fn failed(&mut self, what: String, why: String, window: &mut Window, cx: &mut Context<Self>) {
        self.status = format!("{what}: {why}");
        self.notify_failed(what, why, window, cx);
        cx.notify();
    }

    /// The folder that new files go to: the one selected, or that of the file selected.
    pub(super) fn target_folder(&self) -> String {
        self.folder_for(&self.files.picked())
    }

    /// Where what is added at `paths` goes: into the folder, or beside the file; the project's
    /// folder for none.
    pub(super) fn folder_for(&self, paths: &[String]) -> String {
        match paths {
            [one] if self.files.is_folder(one) => one.clone(),
            [first, ..] => parent(first).to_string(),
            [] => String::new(),
        }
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
        if !dir.is_empty() {
            self.reveal(&join(dir, "in it"), cx);
        }
        let (root, dir) = (self.root.clone(), dir.to_string());
        let made = cx.background_executor().spawn(async move {
            let path = writable(&root, &dir)?;
            let (stem, ext) = if folder {
                ("New Folder", "")
            } else {
                ("untitled", ".tex")
            };
            let name = std::iter::once(format!("{stem}{ext}"))
                .chain((2..).map(|n| format!("{stem} {n}{ext}")))
                .find(|n| !taken(&path.join(n)))
                .expect("a name that is free");
            let path = path.join(&name);
            let made = if folder {
                std::fs::create_dir(&path)
            } else {
                fs_new(&path)
            };
            made.map(|_| join(&dir, &name))
                .map_err(|e| crate::ui::plain_error(&e))
        });
        cx.spawn_in(window, async move |this, cx| match made.await {
            Ok(rel) => {
                if let Ok(look) = this.update(cx, |this, cx| this.look_at_disk(cx)) {
                    look.await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.start_rename(rel, window, cx);
                    });
                }
            }
            Err(why) => {
                let what = if folder { "a folder" } else { "a file" };
                let _ = this.update_in(cx, |this, window, cx| {
                    this.failed(format!("Couldn’t make {what}"), why, window, cx)
                });
            }
        })
        .detach();
    }

    /// `paths` moved into the folder `dir`. What is of the same name there is asked about.
    pub(super) fn move_into(
        &mut self,
        paths: Vec<String>,
        dir: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut paths = outermost(paths);
        if let Some(own) = paths.iter().find(|p| is_in(&dir, p)) {
            let what = format!("Couldn’t move “{}”", base(own));
            return self.failed(what, "A folder can’t go into itself".into(), window, cx);
        }
        paths.retain(|p| parent(p) != dir);
        if paths.is_empty() {
            return;
        }
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (at, into) = (paths.clone(), dir.clone());
            let named = cx
                .background_executor()
                .spawn(async move { free_places(&root, at, &into) })
                .await;
            let moves = match named {
                Ok(named) => named,
                Err(why) => {
                    let what = format!("Couldn’t move {}", called(&paths));
                    return drop(
                        this.update_in(cx, |this, window, cx| this.failed(what, why, window, cx)),
                    );
                }
            };
            if keep_both((&this, cx), &moves, &dir).await {
                Self::relocate((&this, cx), "Move", moves, vec![]).await;
            }
        })
        .detach();
    }

    /// `from` moved or renamed as `moves` say, all of them or none; what names them in the TeX is
    /// asked about, and changed with them. `known` are the names changed when these moves are
    /// undone: taken back without asking.
    async fn relocate(
        (this, cx): Update<'_>,
        what: &'static str,
        moves: Vec<(String, String)>,
        known: Vec<Revision>,
    ) -> Option<bool> {
        let undoing = what == "Undo";
        let old: Vec<String> = moves.iter().map(|m| m.0.clone()).collect();
        let (root, open, tabs) = this
            .update_in(cx, |this, window, cx| {
                this.with_doc(cx, |d, cx| d.leave(window, cx));
                let docs = this.tabs.iter().map(|d| d.read(cx));
                let tabs = docs.filter(|d| d.tex).map(|d| d.path.clone()).collect();
                let open = this.tabs.iter().filter_map(|d| d.read(cx).open_text());
                (this.root.clone(), open.collect::<BTreeMap<_, _>>(), tabs)
            })
            .ok()?;
        let plan = cx.background_executor().spawn({
            let (root, moves) = (root.clone(), moves.clone());
            async move { names_after(&root, &open, &moves, tabs) }
        });
        let (mut plan, mains) = plan.await;
        for r in &mut plan.revisions {
            let known = known
                .iter()
                .find(|k| k.path == r.path && k.after == r.before);
            if let Some(known) = known {
                r.after = known.before.clone();
            }
        }
        if !plan.revisions.is_empty() && !undoing {
            let (title, detail) = names_question(&plan.revisions, &moves);
            const BUTTONS: &[&str] = &["Update", "Don’t Update", "Cancel"];
            match ask((this, cx), title, detail, BUTTONS).await {
                Some(0) => {}
                Some(1) => plan.revisions.clear(),
                _ => return None,
            }
        }
        // the tabs of what moves: saved and closed, and open again where it went
        let closed = this
            .update_in(cx, |this, window, cx| this.close_moved(&old, window, cx))
            .ok()?;
        let closed = match closed {
            Ok(closed) => closed,
            Err(path) => {
                let why = "Its unsaved edits couldn’t be saved first".into();
                let what = format!("Couldn’t move “{}”", base(&path));
                let _ = this.update_in(cx, |this, window, cx| this.failed(what, why, window, cx));
                return Some(false);
            }
        };
        let still_open: HashSet<String> = this
            .update(cx, |this, cx| {
                this.tabs.iter().map(|d| d.read(cx).path.clone()).collect()
            })
            .ok()?;
        for r in &mut plan.revisions {
            r.path = file_refs::moved(&moves, &r.path);
        }
        let (in_tabs, on_disk): (Vec<_>, Vec<_>) = plan
            .revisions
            .into_iter()
            .partition(|r| still_open.contains(&r.path));
        let done = cx.background_executor().spawn({
            let moves = moves.clone();
            async move {
                move_all(&root, &moves)?;
                let write = |r: &Revision| {
                    let (path, tex) = (root.join(&r.path), r.path.ends_with(".tex"));
                    writable(&root, parent(&r.path))
                        .and_then(|_| write_after(&path, tex, &r.before, &r.after))
                };
                Ok(on_disk
                    .into_iter()
                    .map(|r| (write(&r), r))
                    .collect::<Vec<_>>())
            }
        });
        let done: Result<Vec<Written>, String> = done.await;
        let look = this
            .update_in(cx, |this, window, cx| {
                let written = match done {
                    Ok(written) => written,
                    Err(why) => {
                        this.open_moved(closed, &[], window, cx);
                        let what = format!("Couldn’t move {}", called(&old));
                        this.failed(what, why, window, cx);
                        return (false, this.look_at_disk(cx));
                    }
                };
                for (from, to) in &moves {
                    this.move_places(from, to);
                }
                this.move_expanded(&moves);
                this.reveal(&moves[0].1, cx);
                this.open_moved(closed, &moves, window, cx);
                let mut edits = vec![];
                for r in in_tabs {
                    match this.edit_tab(&r, window, cx) {
                        true => edits.push(r),
                        false => this.names_failed(&r.path, "it changed meanwhile", window, cx),
                    }
                }
                for (written, r) in written {
                    match written {
                        Ok(()) => edits.push(r),
                        Err(why) => this.names_failed(&r.path, &why, window, cx),
                    }
                }
                this.typeset_moved(&moves, &mains, !edits.is_empty(), window, cx);
                let left = (plan.unsure, &plan.unread[..]);
                this.say_moved(what, &moves, &edits, left, window, cx);
                if !undoing {
                    this.files.undo.push(Done {
                        what,
                        moves: moves.clone(),
                        made: vec![],
                        edits,
                    });
                }
                (true, this.look_at_disk(cx))
            })
            .ok()?;
        let (went, look) = look;
        look.await;
        if went {
            let _ = this.update(cx, |this, cx| {
                this.files.select(moves.iter().map(|m| m.1.clone()));
                cx.notify();
            });
        }
        Some(went)
    }

    fn names_failed(&mut self, path: &str, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        let what = format!("Couldn’t update the names in {path}");
        self.failed(what, why.to_string(), window, cx);
    }

    /// What was moved, with a way back.
    fn say_moved(
        &mut self,
        what: &'static str,
        moves: &[(String, String)],
        edits: &[Revision],
        (unsure, unread): (usize, &[String]),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let places = edits.iter().map(|r| r.count).sum::<usize>();
        let new: Vec<String> = moves.iter().map(|m| m.1.clone()).collect();
        let said = match what {
            "Undo" => format!("{} back in place", called(&new)),
            "Rename" => format!("Renamed to {}", called(&new)),
            _ => format!(
                "Moved {} to {}",
                called(&new),
                folder_called(parent(&new[0]))
            ),
        };
        let mut more = vec![];
        if places > 0 {
            let names = count(places, "name", "names");
            let files = count(edits.len(), "file", "files");
            more.push(format!("{names} updated in {files}."));
        }
        if unsure > 0 {
            let names = count(unsure, "name", "names");
            more.push(format!(
                "{names} in the TeX may mean it too and stayed as it was: look at them yourself."
            ));
        }
        if !unread.is_empty() {
            let files = unread.join(" and ");
            more.push(format!(
                "{files}: not in UTF-8 and stayed as it was. Update the name there yourself."
            ));
        }
        let more = more.join(" ");
        // a drag slips easily, and changed TeX is worth a look: both are said where they are seen
        if what == "Move" || !more.is_empty() {
            self.notify_undoable(said.clone(), more, cx.entity().downgrade(), window, cx);
        }
        self.status = said;
        cx.notify();
    }

    /// The tabs of `paths` and of what is in them, saved and closed: each one's place, its path
    /// and whether it was in view. A file that could not be saved keeps them all open.
    fn close_moved(
        &mut self,
        paths: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Vec<(usize, String, bool)>, String> {
        let under = |p: &str| paths.iter().any(|o| is_in(p, o));
        let mut found = vec![];
        for (ix, doc) in self.tabs.clone().into_iter().enumerate() {
            let path = doc.read(cx).path.clone();
            if under(&path) {
                doc.update(cx, |d, cx| {
                    d.leave(window, cx);
                    d.save(cx)
                });
                if doc.read(cx).dirty {
                    return Err(path);
                }
                found.push((ix, path, ix == self.active));
            }
        }
        for path in paths {
            self.close_under(path, window, cx);
        }
        Ok(found)
    }

    /// The tabs closed for a move open again in their places, under the paths they have now.
    fn open_moved(
        &mut self,
        closed: Vec<(usize, String, bool)>,
        moves: &[(String, String)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.doc().cloned();
        let mut active = None;
        for (ix, path, viewed) in closed {
            let (path, open) = (file_refs::moved(moves, &path), self.tabs.len());
            self.open_tab(path, !viewed, window, cx);
            if self.tabs.len() > open {
                let doc = self.tabs.pop().expect("the tab just opened");
                if viewed {
                    active = Some(doc.clone());
                }
                self.tabs.insert(ix.min(open), doc);
            }
        }
        let view = active.or(view);
        if let Some(ix) = self.tabs.iter().position(|d| Some(d) == view.as_ref()) {
            self.activate(ix, cx);
        }
    }

    /// The folders open in the tree stay so where they went.
    fn move_expanded(&mut self, moves: &[(String, String)]) {
        let open = std::mem::take(&mut self.files.expanded);
        self.files.expanded = open.iter().map(|d| file_refs::moved(moves, d)).collect();
    }

    /// The names changed in a file that is open: an undo step of its own there, saved if there was
    /// nothing else to save.
    fn edit_tab(&mut self, r: &Revision, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.tabs.iter().find(|d| d.read(cx).path == r.path) else {
            return false;
        };
        doc.update(cx, |d, cx| {
            let clean = !d.dirty;
            d.review_edit(&r.before, &r.after, window, cx);
            if clean {
                d.save(cx);
            }
            d.status.clear();
            d.source == r.after
        })
    }

    /// The open documents typeset again when files of theirs moved: from the start when the main
    /// file did, which rtex reads by its path.
    fn typeset_moved(
        &mut self,
        moves: &[(String, String)],
        mains: &[(String, String)],
        edited: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for doc in &self.tabs {
            let d = doc.read(cx);
            let main = mains.iter().find(|m| m.0 == d.path).map(|m| &m.1);
            let Some(main) = main.filter(|_| d.engine_live()) else {
                continue;
            };
            let gone = file_refs::moved(moves, main) != *main;
            doc.update(cx, |d, cx| match (gone, edited) {
                (true, _) => d.restart_engine(window, cx),
                (_, true) => d.recompile(window, cx),
                _ => {}
            });
        }
    }

    /// `from` (anywhere on disk) copied into the folder `dir`; `what` for undoing it. A copy beside
    /// its own original is named by itself, another of the same name is asked about.
    pub(super) fn copy_into(
        &mut self,
        from: Vec<PathBuf>,
        dir: String,
        what: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // (a copy has the edits too)
        for doc in &self.tabs {
            let path = self.root.join(&doc.read(cx).path);
            if from.iter().any(|f| path.starts_with(f)) {
                doc.update(cx, |d, cx| d.save(cx));
            }
        }
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (at, sources, into) = (root.clone(), from.clone(), dir.clone());
            let named = cx.background_executor().spawn(async move {
                let folder = writable(&at, &into)?;
                let real = folder.canonicalize().map_err(|e| e.to_string())?;
                let mut names = HashSet::new();
                let mut copies = vec![];
                for path in sources {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .ok_or("It has no name")?;
                    if path.is_dir() && path.canonicalize().is_ok_and(|p| real.starts_with(p)) {
                        return Err("A folder can’t go into itself".into());
                    }
                    let new = free_name(&folder, &name, path.is_dir(), &names);
                    let beside = path.parent().and_then(|p| p.canonicalize().ok());
                    // from, to, and whether the name is another's there
                    let asked = new != name && beside.as_ref() != Some(&real);
                    names.insert(new.clone());
                    copies.push((path, join(&into, &new), asked));
                }
                Ok(copies)
            });
            let copies: Result<Vec<(PathBuf, String, bool)>, String> = named.await;
            let copies = match copies {
                Ok(copies) => copies,
                Err(why) => {
                    return drop(this.update_in(cx, |this, window, cx| {
                        this.failed("Couldn’t copy here".into(), why, window, cx)
                    }));
                }
            };
            let clash: Vec<(String, String)> = copies
                .iter()
                .filter(|c| c.2)
                .map(|c| {
                    let name = c.0.file_name().unwrap_or_default();
                    (name.to_string_lossy().to_string(), c.1.clone())
                })
                .collect();
            if !keep_both((&this, cx), &clash, &dir).await {
                return;
            }
            let at = root.clone();
            let made = cx.background_executor().spawn(async move {
                let mut made = vec![];
                for (from, to, _) in copies {
                    if let Err(e) = copy_all(&from, &at.join(&to)) {
                        // (what is half there is not left behind: it is all ours)
                        let half = at.join(&to);
                        if e.kind() != io::ErrorKind::AlreadyExists {
                            let _ = std::fs::remove_file(&half)
                                .or_else(|_| std::fs::remove_dir_all(&half));
                        }
                        return (made, Some((from, crate::ui::plain_error(&e))));
                    }
                    made.push(to);
                }
                (made, None)
            });
            let (made, failed) = made.await;
            let Ok(look) = this.update_in(cx, |this, window, cx| {
                if let Some((path, why)) = failed {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    this.failed(format!("Couldn’t copy “{name}”"), why, window, cx);
                } else {
                    let to = folder_called(&dir);
                    this.status = format!("Copied {} to {to}", called(&made));
                }
                if !made.is_empty() {
                    this.reveal(&made[0], cx);
                    this.files.undo.push(Done {
                        what,
                        moves: vec![],
                        made: made.clone(),
                        edits: vec![],
                    });
                }
                this.look_at_disk(cx)
            }) else {
                return;
            };
            look.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.files.select(made.iter().cloned());
                if let ("Duplicate", [one]) = (what, &made[..]) {
                    this.start_rename(one.clone(), window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A copy next to each of `paths`: “name copy.ext”, “name copy 2.ext”…
    pub(super) fn duplicate(
        &mut self,
        paths: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = outermost(paths);
        let mut folders: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for p in &paths {
            let of = folders.entry(parent(p).to_string()).or_default();
            of.push(self.root.join(p));
        }
        for (dir, from) in folders {
            // (one name at a time can be typed)
            let what = if paths.len() == 1 {
                "Duplicate"
            } else {
                "Copy"
            };
            self.copy_into(from, dir, what, window, cx);
        }
    }

    /// The files selected put on the clipboard, to go or to be copied where they are pasted.
    pub(super) fn clip_files(&mut self, cut: bool, cx: &mut Context<Self>) {
        let paths = outermost(self.files.picked());
        if paths.is_empty() {
            return;
        }
        let clip = Clip { paths, cut };
        cx.write_to_clipboard(ClipboardItem::new_string(clip.text()));
        self.files.clip = Some(clip);
        cx.notify();
    }

    /// What the clipboard has for the tree: files of its own, to move or copy, or others'.
    fn clipped(&self, cx: &App) -> Option<(Vec<PathBuf>, bool)> {
        let item = cx.read_from_clipboard()?;
        let files = item.entries().iter().find_map(|e| match e {
            ClipboardEntry::ExternalPaths(p) => Some(p.paths().to_vec()),
            _ => None,
        });
        if let Some(files) = files.filter(|f| !f.is_empty()) {
            return Some((files, false));
        }
        let clip = self.files.clip.as_ref()?;
        let same = item.text().as_deref() == Some(&*clip.text());
        same.then(|| {
            let paths = clip.paths.iter().map(|p| self.root.join(p));
            (paths.collect(), clip.cut)
        })
    }

    pub(super) fn can_paste(&self, cx: &App) -> bool {
        self.clipped(cx).is_some()
    }

    pub(super) fn paste_files(&mut self, dir: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some((paths, cut)) = self.clipped(cx) else {
            self.status = "No files to paste".into();
            return cx.notify();
        };
        if cut {
            let paths = self.files.clip.take().map_or(vec![], |c| c.paths);
            self.move_into(paths, dir, window, cx);
        } else {
            self.copy_into(paths, dir, "Paste", window, cx);
        }
    }

    /// The last move, rename or copy taken back.
    pub(super) fn undo_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(done) = self.files.undo.pop() else {
            self.status = "Nothing to undo in the files".into();
            return cx.notify();
        };
        if !done.made.is_empty() {
            return self.trash(done.made, window, cx);
        }
        let moves = done.moves.iter().rev();
        let back: Vec<_> = moves.map(|(a, b)| (b.clone(), a.clone())).collect();
        cx.spawn_in(window, async move |this, cx| {
            let edits = done.edits.clone();
            if Self::relocate((&this, cx), "Undo", back, edits).await != Some(true) {
                let _ = this.update(cx, |this, _| this.files.undo.push(done));
            }
        })
        .detach();
    }

    /// `rel` given the name `name`.
    pub(super) fn rename_to(
        &mut self,
        rel: String,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to = join(parent(&rel), name);
        cx.spawn_in(window, async move |this, cx| {
            Self::relocate((&this, cx), "Rename", vec![(rel, to)], vec![]).await;
        })
        .detach();
    }

    /// Move to the Trash (recoverable), closing the tabs. Edits not saved are asked about and
    /// saved first: the file in the Trash has them.
    pub(super) fn trash(
        &mut self,
        paths: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = outermost(paths);
        if paths.is_empty() {
            return;
        }
        let unsaved: Vec<String> = self.unsaved(cx);
        let unsaved: Vec<String> = unsaved
            .into_iter()
            .filter(|u| paths.iter().any(|p| is_in(u, p)))
            .collect();
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            if !unsaved.is_empty() {
                let has = match &unsaved[..] {
                    [one] => format!("“{}” has edits that are not saved.", base(one)),
                    all => format!("{} files have edits that are not saved.", all.len()),
                };
                let title = format!("Move {} to the Trash?", called(&paths));
                let detail = format!("{has} They are saved first, and go to the Trash with it.");
                const BUTTONS: &[&str] = &["Move to Trash", "Cancel"];
                if ask((&this, cx), title, detail, BUTTONS).await != Some(0) {
                    return;
                }
            }
            let closed = this.update_in(cx, |this, window, cx| {
                let closed = this.close_moved(&paths, window, cx);
                if let Err(path) = &closed {
                    let what = format!("Couldn’t move “{}” to the Trash", base(path));
                    let why = "Its unsaved edits couldn’t be saved first".into();
                    this.failed(what, why, window, cx);
                }
                closed.ok()
            });
            let Ok(Some(closed)) = closed else {
                return;
            };
            let asked = paths.clone();
            let gone = cx.background_executor().spawn(async move {
                let one = |rel: &String| {
                    writable(&root, parent(rel)).and_then(|_| trash_one(&root.join(rel)))
                };
                asked.into_iter().map(|p| (one(&p), p)).collect::<Vec<_>>()
            });
            let gone = gone.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let next = this.files.after(&paths);
                let mut left = vec![];
                for (result, path) in gone {
                    if let Err(why) = result {
                        let what = format!("Couldn’t move “{}” to the Trash", base(&path));
                        this.failed(what, why, window, cx);
                        left.push(path);
                    }
                }
                if left.is_empty() {
                    this.status = format!("Moved {} to the Trash", called(&paths));
                }
                let back = closed.into_iter();
                let back = back.filter(|c| left.iter().any(|l| is_in(&c.1, l)));
                this.open_moved(back.collect(), &[], window, cx);
                if let Some(next) = next {
                    this.files.pick(&next);
                }
                this.refresh_tree(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

/// Where each of `paths` goes in the folder `dir`: under its own name, or the next that is free.
fn free_places(
    root: &Path,
    paths: Vec<String>,
    dir: &str,
) -> Result<Vec<(String, String)>, String> {
    let folder = writable(root, dir)?;
    let mut names = HashSet::new();
    Ok(paths
        .into_iter()
        .map(|p| {
            let name = free_name(&folder, base(&p), root.join(&p).is_dir(), &names);
            names.insert(name.clone());
            (p, join(dir, &name))
        })
        .collect())
}

/// Whether to go on with files whose names are taken in `dir`, which they get others for.
async fn keep_both((this, cx): Update<'_>, moves: &[(String, String)], dir: &str) -> bool {
    let clash: Vec<_> = moves.iter().filter(|(a, b)| base(a) != base(b)).collect();
    let (title, detail) = match &clash[..] {
        [] => return true,
        [(old, new)] => (
            format!("“{}” is already in {}", base(old), folder_called(dir)),
            format!("Keep both, and this one is named “{}”.", base(new)),
        ),
        _ => (
            format!(
                "{} names are already in {}",
                clash.len(),
                folder_called(dir)
            ),
            "Keep both, and these get “copy” after their names.".into(),
        ),
    };
    ask((this, cx), title, detail, &["Keep Both", "Cancel"]).await == Some(0)
}

/// `path` moved to the Trash (the Recycle Bin on Windows), recoverably. The tests have a folder of
/// their own for it.
fn trash_one(path: &Path) -> Result<(), String> {
    if cfg!(test) {
        let bin = std::env::temp_dir().join(format!("rtd-test-trash-{}", std::process::id()));
        std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let to = bin.join(free_name(&bin, &name, false, &HashSet::new()));
        return std::fs::rename(path, to).map_err(|e| e.to_string());
    }
    match trash_command(path).output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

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
    use super::super::search::tests::{project, untouched};
    use super::{Workspace, is_in, move_all, outermost};
    use crate::ui::keymap::platform_key;
    use crate::ui::workspace::notices::TOLD;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Entity, TestAppContext, VisualTestContext};
    use std::path::{Path, PathBuf};

    const MAIN: &str = "\\documentclass{report}\n\\begin{document}\n\\include{intro}\n% \\input{intro}\n\\includegraphics{rod}\n\\end{document}\n";

    /// A thesis with `main.tex` open, the keys on the tree, and no rtex.
    fn thesis<'a>(
        name: &str,
        cx: &'a mut TestAppContext,
    ) -> (PathBuf, Entity<Workspace>, &'a mut VisualTestContext) {
        let dir = project(
            name,
            &[
                ("main.tex", MAIN.as_bytes()),
                ("intro.tex", b"\\chapter{Intro}\n"),
                ("notes.tex", b"See\r\n\\input{intro}\r\n"),
                ("rod.png", b"picture"),
                ("chapters/end.txt", b"end"),
                ("chapters/rod.png", b"another"),
            ],
        );
        crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        ws.update_in(cx, |ws, window, cx| ws.files.list.focus.focus(window, cx));
        (dir, ws, cx)
    }

    fn run(
        ws: &Entity<Workspace>,
        cx: &mut VisualTestContext,
        f: impl FnOnce(&mut Workspace, &mut gpui_kit::Window, &mut gpui_kit::Context<Workspace>),
    ) {
        ws.update_in(cx, f);
        cx.run_until_parked();
    }

    fn asked(cx: &mut VisualTestContext) -> bool {
        cx.update(|window, cx| crate::ui::dialog::asking(window, cx))
    }

    /// A question answered with `keys`, its first button having them.
    fn answer(keys: &str, cx: &mut VisualTestContext) {
        assert!(asked(cx), "asked");
        cx.update(|window, cx| window.simulate_next_frame(cx));
        for key in keys.split(' ') {
            cx.update(|window, cx| window.press(key, cx));
            cx.run_until_parked();
        }
        // (the keys go back where they were on the next one)
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }

    fn read(dir: &Path, file: &str) -> String {
        std::fs::read_to_string(dir.join(file)).unwrap_or_else(|_| format!("no {file}"))
    }

    fn tabs(ws: &Entity<Workspace>, cx: &VisualTestContext) -> Vec<String> {
        cx.read(|cx| {
            let tabs = ws.read(cx).tabs.iter();
            tabs.map(|d| d.read(cx).path.clone()).collect()
        })
    }

    fn undo(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
        run(ws, cx, |ws, window, cx| ws.undo_files(window, cx));
    }

    #[gpui_kit::test]
    fn a_rename_asks_about_the_names_in_the_tex(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("ops-rename", cx);
        let rename = |cx: &mut VisualTestContext| {
            run(&ws, cx, |ws, window, cx| {
                ws.rename_to("intro.tex".into(), "start.tex", window, cx)
            })
        };
        let notes = read(&dir, "notes.tex");
        // Cancel is the last stop, after both answers: nothing is done
        for keys in ["tab tab enter", "escape"] {
            rename(cx);
            answer(keys, cx);
            assert!(dir.join("intro.tex").exists() && !dir.join("start.tex").exists());
        }
        // left as they are: renamed, the TeX not touched
        rename(cx);
        answer("tab enter", cx);
        assert!(dir.join("start.tex").exists());
        assert_eq!(
            (read(&dir, "main.tex"), read(&dir, "notes.tex")),
            (MAIN.into(), notes.clone())
        );
        undo(&ws, cx);
        assert!(dir.join("intro.tex").exists() && !asked(cx));
        // updated: in the open file as one undo step, in the closed one with its line endings;
        // the comment stays
        rename(cx);
        answer("enter", cx);
        let new = MAIN.replace("\\include{intro}", "\\include{start}");
        assert_eq!(read(&dir, "main.tex"), new);
        assert_eq!(read(&dir, "notes.tex"), "See\r\n\\input{start}\r\n");
        let source = |cx: &VisualTestContext| {
            cx.read(|cx| ws.read(cx).doc().unwrap().read(cx).source.clone())
        };
        assert_eq!(source(cx), new);
        // one undo takes back the file and both names, to the letter
        undo(&ws, cx);
        assert!(!asked(cx), "undoing asks nothing");
        assert!(dir.join("intro.tex").exists() && !dir.join("start.tex").exists());
        assert_eq!(
            (read(&dir, "main.tex"), read(&dir, "notes.tex")),
            (MAIN.into(), notes)
        );
        assert_eq!(source(cx), MAIN);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What was written in the files since a rename stays when the rename is undone.
    #[gpui_kit::test]
    fn undoing_a_rename_keeps_what_was_written_since(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("ops-undo-later", cx);
        run(&ws, cx, |ws, window, cx| {
            ws.rename_to("intro.tex".into(), "start.tex", window, cx)
        });
        answer("enter", cx);
        let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
        doc.update(cx, |d, cx| d.type_at_start("% more\n", cx));
        let notes = dir.join("notes.tex");
        std::fs::write(&notes, "See\r\n\\input{start}\r\nAdded.\r\n").unwrap();
        undo(&ws, cx);
        assert!(dir.join("intro.tex").exists());
        assert_eq!(
            cx.read(|cx| doc.read(cx).source.clone()),
            format!("% more\n{MAIN}")
        );
        assert_eq!(
            read(&dir, "notes.tex"),
            "See\r\n\\input{intro}\r\nAdded.\r\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The name alone changes in a closed file, and nothing in one that another program wrote
    /// while the question was up.
    #[gpui_kit::test]
    fn a_closed_file_is_changed_only_as_it_was_read(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("ops-closed", cx);
        let other = dir.join("other.tex");
        std::fs::write(&other, "One\n\\input{intro}\n").unwrap();
        let rename = |cx: &mut VisualTestContext| {
            run(&ws, cx, |ws, window, cx| {
                ws.rename_to("intro.tex".into(), "start.tex", window, cx)
            })
        };
        rename(cx);
        answer("enter", cx);
        assert_eq!(read(&dir, "other.tex"), "One\n\\input{start}\n");
        undo(&ws, cx);
        rename(cx);
        let newer = "One\nNew words.\n\\input{intro}\n";
        std::fs::write(&other, newer).unwrap();
        TOLD.take();
        answer("enter", cx);
        assert_eq!(read(&dir, "other.tex"), newer);
        assert!(
            TOLD.take()
                .contains("Couldn’t update the names in other.tex"),
            "and it is said"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A name that only running TeX would resolve stays as it is, and the writer is told.
    #[gpui_kit::test]
    fn a_name_that_may_mean_the_file_is_told_of(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("ops-unsure", cx);
        let odd = "\\newcommand\\here{.}\\input{\\here/intro}\n";
        std::fs::write(dir.join("odd.tex"), odd).unwrap();
        run(&ws, cx, |ws, window, cx| {
            ws.rename_to("intro.tex".into(), "start.tex", window, cx)
        });
        TOLD.take();
        answer("enter", cx);
        assert_eq!(read(&dir, "odd.tex"), odd);
        let told = TOLD.take();
        assert!(told.contains("1 name in the TeX may mean it too"), "{told}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A chapter that is not UTF-8 (pdfLaTeX takes Latin-1) has its name changed too, or the
    /// writer is told of the chapter.
    #[gpui_kit::test]
    fn a_rename_says_which_file_it_could_not_read(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("ops-latin", cx);
        let old = dir.join("old.tex");
        std::fs::write(&old, b"Caf\xe9 \\input{intro}\n").unwrap();
        run(&ws, cx, |ws, window, cx| {
            ws.rename_to("intro.tex".into(), "start.tex", window, cx)
        });
        TOLD.take();
        answer("enter", cx);
        assert!(read(&dir, "main.tex").contains("\\include{start}"));
        let told = TOLD.take();
        let now = std::fs::read(&old).unwrap();
        assert!(
            now == b"Caf\xe9 \\input{start}\n" || told.contains("old.tex"),
            "only said: {told}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A write that stops midway leaves the file as it was, in a tab or closed, and the next save
    /// with room is whole. (A limit on the size of files stands for a full disk. It holds for the
    /// whole process, so the test runs in one of its own.)
    #[cfg(unix)]
    #[gpui_kit::test]
    fn a_save_that_fails_leaves_the_file_whole(cx: &mut TestAppContext) {
        const ALONE: &str = "RTD_TEST_ALONE";
        if std::env::var_os(ALONE).is_none() {
            let test = "ui::workspace::file_ops::tests::a_save_that_fails_leaves_the_file_whole";
            let run = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--include-ignored", "--nocapture"])
                .env(ALONE, "1")
                .output()
                .unwrap();
            let said = [run.stdout, run.stderr].concat();
            let said = String::from_utf8_lossy(&said);
            assert!(said.contains("1 passed"), "{said}");
            return;
        }
        fn limit(bytes: Option<libc::rlim_t>) {
            unsafe {
                // (else the signal ends the process, where a full disk only gives an error)
                libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
                let mut l = std::mem::zeroed::<libc::rlimit>();
                assert_eq!(libc::getrlimit(libc::RLIMIT_FSIZE, &mut l), 0);
                l.rlim_cur = bytes.unwrap_or(l.rlim_max);
                assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &l), 0);
            }
        }
        let long = "% A line of the paper that is long enough.\n".repeat(500);
        let (main, notes) = (format!("{MAIN}{long}"), format!("\\input{{intro}}\n{long}"));
        let files = [
            ("main.tex", main.as_bytes()),
            ("intro.tex", b"\\chapter{Intro}\n"),
            ("notes.tex", notes.as_bytes()),
        ];
        let dir = project("ops-full", &files);
        crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        let rename = |cx: &mut VisualTestContext| {
            run(&ws, cx, |ws, window, cx| {
                ws.rename_to("intro.tex".into(), "start.tex", window, cx)
            });
            answer("enter", cx);
        };
        // with room both are written
        rename(cx);
        for file in ["main.tex", "notes.tex"] {
            assert!(read(&dir, file).contains("{start}"), "{file}");
        }
        undo(&ws, cx);
        limit(Some(8192));
        rename(cx);
        limit(None);
        for (file, was) in [("main.tex", &main), ("notes.tex", &notes)] {
            let now = read(&dir, file);
            let (is, of) = (now.len(), was.len());
            assert!(now == *was, "{file}: {is} of {of} bytes are left");
        }
        let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
        doc.update(cx, |d, cx| d.save(cx));
        // (the rename may have been put back, or the names in the tab wait for its next save)
        let now = read(&dir, "main.tex");
        let names = |name: &str| {
            now == main.replace("e{intro", &format!("e{{{name}"))
                && dir.join(name).with_extension("tex").exists()
        };
        assert!(names("intro") || names("start"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui_kit::test]
    fn files_move_with_their_tabs_and_back(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("ops-move", cx);
        for f in ["chapters/end.txt", "rod.png", "intro.tex"] {
            run(&ws, cx, |ws, window, cx| ws.open(f.into(), window, cx));
        }
        run(&ws, cx, |ws, _, cx| ws.activate(1, cx));
        run(&ws, cx, |ws, window, cx| {
            ws.move_into(
                vec!["chapters".into(), "chapters/end.txt".into()],
                "parts/a".into(),
                window,
                cx,
            )
        });
        assert!(
            dir.join("chapters/end.txt").exists(),
            "there is no such folder"
        );
        std::fs::create_dir_all(dir.join("parts/a")).unwrap();
        run(&ws, cx, |ws, window, cx| {
            // (a file of a folder that goes too goes with it)
            ws.move_into(
                vec!["chapters".into(), "chapters/end.txt".into()],
                "parts/a".into(),
                window,
                cx,
            )
        });
        assert_eq!(read(&dir, "parts/a/chapters/end.txt"), "end");
        assert_eq!(
            tabs(&ws, cx),
            [
                "main.tex",
                "parts/a/chapters/end.txt",
                "rod.png",
                "intro.tex"
            ]
        );
        assert_eq!(
            cx.read(|cx| ws.read(cx).active),
            1,
            "the one in view stays in view"
        );
        undo(&ws, cx);
        assert_eq!(read(&dir, "chapters/end.txt"), "end");
        assert_eq!(
            tabs(&ws, cx),
            ["main.tex", "chapters/end.txt", "rod.png", "intro.tex"]
        );
        // the same folder: nothing to do; into itself: refused
        for (paths, into) in [(["intro.tex"], ""), (["chapters"], "chapters")] {
            run(&ws, cx, |ws, window, cx| {
                ws.move_into(paths.map(String::from).to_vec(), into.into(), window, cx)
            });
            assert!(dir.join("intro.tex").exists() && dir.join("chapters/end.txt").exists());
        }
        assert!(cx.read(|cx| ws.read(cx).status.contains("into itself")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui_kit::test]
    fn nothing_is_written_over(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("ops-over", cx);
        let into = |cx: &mut VisualTestContext| {
            run(&ws, cx, |ws, window, cx| {
                ws.move_into(vec!["rod.png".into()], "chapters".into(), window, cx)
            })
        };
        into(cx);
        answer("tab enter", cx);
        assert_eq!(read(&dir, "rod.png"), "picture", "cancelled");
        into(cx);
        answer("enter", cx);
        // then the name in main.tex: it follows to the name the file got
        answer("enter", cx);
        assert_eq!(read(&dir, "chapters/rod.png"), "another");
        assert_eq!(read(&dir, "chapters/rod copy.png"), "picture");
        assert!(read(&dir, "main.tex").contains("\\includegraphics{chapters/rod copy}"));
        // something took the old place meanwhile: undoing leaves both, and can be tried again
        std::fs::write(dir.join("rod.png"), "a third").unwrap();
        undo(&ws, cx);
        assert_eq!(read(&dir, "rod.png"), "a third");
        assert_eq!(read(&dir, "chapters/rod copy.png"), "picture");
        std::fs::remove_file(dir.join("rod.png")).unwrap();
        undo(&ws, cx);
        assert_eq!(
            (read(&dir, "rod.png"), read(&dir, "main.tex")),
            ("picture".into(), MAIN.into())
        );
        // a rename onto another file's name, whatever the tree last saw
        run(&ws, cx, |ws, window, cx| {
            ws.rename_to("rod.png".into(), "main.tex", window, cx)
        });
        answer("tab enter", cx);
        assert_eq!(
            (read(&dir, "rod.png"), read(&dir, "main.tex")),
            ("picture".into(), MAIN.into())
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui_kit::test]
    fn copies_come_in_and_go_again(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("ops-copy", cx);
        let from = project(
            "ops-outside",
            &[("data/a.txt", b"a"), ("rod.png", b"theirs")],
        );
        // dropped from another app: a folder with what is in it, and a name that is taken
        let drop = |cx: &mut VisualTestContext| {
            let paths = vec![from.join("data"), from.join("rod.png")];
            run(&ws, cx, |ws, window, cx| {
                ws.copy_into(paths, "".into(), "Copy", window, cx)
            })
        };
        drop(cx);
        answer("tab enter", cx);
        assert!(!dir.join("data").exists(), "cancelled: none of it");
        drop(cx);
        answer("enter", cx);
        assert_eq!(read(&dir, "data/a.txt"), "a");
        assert_eq!(
            (read(&dir, "rod.png"), read(&dir, "rod copy.png")),
            ("picture".into(), "theirs".into())
        );
        assert!(from.join("data/a.txt").exists(), "copied, not moved");
        let picked = cx.read(|cx| ws.read(cx).files.picked());
        assert_eq!(picked, ["data", "rod copy.png"]);
        undo(&ws, cx);
        assert!(!dir.join("data").exists() && !dir.join("rod copy.png").exists());
        assert_eq!(read(&dir, "rod.png"), "picture");
        // a folder into itself
        run(&ws, cx, |ws, window, cx| {
            ws.copy_into(
                vec![ws.root.join("chapters")],
                "chapters".into(),
                "Paste",
                window,
                cx,
            )
        });
        assert!(!dir.join("chapters/chapters").exists());
        // duplicated, a folder too, beside the original without asking
        run(&ws, cx, |ws, window, cx| {
            ws.duplicate(vec!["chapters".into(), "intro.tex".into()], window, cx)
        });
        assert_eq!(read(&dir, "chapters copy/end.txt"), "end");
        assert_eq!(read(&dir, "intro copy.tex"), "\\chapter{Intro}\n");
        for d in [dir, from] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[gpui_kit::test]
    fn cut_copy_and_paste_by_the_keys(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("ops-clip", cx);
        let press = |keys: &str, cx: &mut VisualTestContext| {
            let keys: Vec<_> = keys.split(' ').map(platform_key).collect();
            cx.simulate_keystrokes(&keys.join(" "));
            cx.run_until_parked();
        };
        let pick = |rel: &str, cx: &mut VisualTestContext| {
            run(&ws, cx, |ws, _, _| ws.files.pick(rel));
        };
        pick("notes.tex", cx);
        press("cmd-c", cx);
        pick("chapters", cx);
        press("cmd-v", cx);
        assert_eq!(read(&dir, "chapters/notes.tex"), read(&dir, "notes.tex"));
        pick("notes.tex", cx);
        press("shift-down cmd-x", cx);
        assert_eq!(
            cx.read(|cx| ws.read(cx).files.picked()),
            ["notes.tex", "rod.png"]
        );
        // something else copied since: there is no file to paste
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("words".into()));
        pick("chapters", cx);
        press("cmd-v", cx);
        assert!(dir.join("rod.png").exists());
        pick("notes.tex", cx);
        press("cmd-x", cx);
        pick("chapters", cx);
        press("cmd-v", cx);
        answer("enter", cx);
        assert!(!dir.join("notes.tex").exists());
        assert!(dir.join("chapters/notes copy.tex").exists());
        let list = cx.read(|cx| ws.read(cx).files.list.focus.clone());
        assert!(
            cx.update(|w, _| list.is_focused(w)),
            "the keys are the tree's again"
        );
        press("cmd-z", cx);
        assert!(dir.join("notes.tex").exists());
        press("cmd-z", cx);
        assert!(
            !dir.join("chapters/notes.tex").exists(),
            "the copy goes to the Trash"
        );
        assert_eq!(
            cx.read(|cx| ws.read(cx).doc().unwrap().read(cx).source.clone()),
            MAIN
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui_kit::test]
    fn the_trash_takes_unsaved_edits_along_and_asks_first(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("ops-trash", cx);
        cx.update(|_, cx| {
            crate::ui::settings::AppSettings::set(cx, |s| s.autosave = false);
        });
        run(&ws, cx, |ws, window, cx| {
            ws.open("chapters/end.txt".into(), window, cx)
        });
        run(&ws, cx, |ws, _, cx| {
            let doc = ws.doc().unwrap().clone();
            doc.update(cx, |d, cx| d.type_at_start("the ", cx));
        });
        let trash = |cx: &mut VisualTestContext| {
            run(&ws, cx, |ws, window, cx| {
                ws.trash(vec!["chapters".into(), "rod.png".into()], window, cx)
            })
        };
        trash(cx);
        answer("tab enter", cx);
        assert!(dir.join("rod.png").exists());
        assert_eq!(cx.read(|cx| ws.read(cx).unsaved(cx)), ["chapters/end.txt"]);
        trash(cx);
        answer("enter", cx);
        assert!(!dir.join("chapters").exists() && !dir.join("rod.png").exists());
        assert_eq!(tabs(&ws, cx), ["main.tex"]);
        let bin = std::env::temp_dir().join(format!("rtd-test-trash-{}", std::process::id()));
        let found = std::fs::read_dir(bin).unwrap().flatten();
        let texts: Vec<_> = found.map(|e| read(&e.path(), "end.txt")).collect();
        assert!(texts.contains(&"the end".to_string()), "{texts:?}");
        assert_eq!(
            cx.read(|cx| ws.read(cx).files.list.cursor.clone())
                .as_deref(),
            Some("notes.tex")
        );
        // nothing unsaved: nothing asked
        run(&ws, cx, |ws, window, cx| {
            ws.trash(vec!["notes.tex".into()], window, cx)
        });
        assert!(!asked(cx) && !dir.join("notes.tex").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A folder that is a link out of the project: nothing is written, moved or thrown away there.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn links_out_of_the_project_are_not_followed(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("ops-link", cx);
        let out = project("ops-linked", &[("theirs.txt", b"theirs")]);
        std::os::unix::fs::symlink(&out, dir.join("shared")).unwrap();
        let into = "shared".to_string();
        run(&ws, cx, |ws, w, cx| {
            ws.move_into(vec!["intro.tex".into()], into.clone(), w, cx)
        });
        assert!(cx.read(|cx| ws.read(cx).status.contains("outside the project")));
        let source = vec![dir.join("intro.tex")];
        run(&ws, cx, |ws, w, cx| {
            ws.copy_into(source, into.clone(), "Paste", w, cx)
        });
        run(&ws, cx, |ws, w, cx| ws.new_entry(&into, false, w, cx));
        run(&ws, cx, |ws, w, cx| {
            ws.rename_to("shared/theirs.txt".into(), "x.txt", w, cx)
        });
        run(&ws, cx, |ws, w, cx| {
            ws.move_into(vec!["shared/theirs.txt".into()], "".into(), w, cx)
        });
        run(&ws, cx, |ws, w, cx| {
            ws.trash(vec!["shared/theirs.txt".into()], w, cx)
        });
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
        assert_eq!(
            (read(&out, "theirs.txt"), dir.join("intro.tex").exists()),
            ("theirs".into(), true)
        );
        // the link itself is the project's: it goes, and what it leads to stays
        run(&ws, cx, |ws, w, cx| ws.trash(vec!["shared".into()], w, cx));
        assert!(dir.join("shared").symlink_metadata().is_err() && out.join("theirs.txt").exists());
        for d in [dir, out] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn a_move_that_fails_leaves_every_file_where_it_was() {
        let files: [(&str, &[u8]); 3] = [("a.txt", b"a"), ("c.txt", b"c"), ("d/b.txt", b"b")];
        let dir = project("ops-part", &files);
        let to_d = |name: &str| (name.to_string(), format!("d/{name}"));
        assert!(move_all(&dir, &["a.txt", "c.txt", "gone.txt"].map(to_d)).is_err());
        for (file, text) in [("a.txt", "a"), ("c.txt", "c")] {
            assert_eq!(read(&dir, file), text);
            assert!(!dir.join("d").join(file).exists());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_goes_with_a_folder_is_not_moved_twice() {
        let paths = ["a", "a/b", "a.txt", "ab/c"].map(String::from).to_vec();
        assert_eq!(outermost(paths), ["a", "a.txt", "ab/c"]);
        assert!(is_in("a/b", "a") && is_in("a", "a") && is_in("a", "") && !is_in("ab", "a"));
    }
}
