// The project's files as a tree: what is on disk in the folders that are open (read off the main
// thread), the rows made of it, and what a click, the keys and a right-click do on them.
use super::file_ops::{Clip, Done, is_in, outermost};
use super::marks::{GitMarks, OpenMarks, git_marks};
use super::rows::{self, Look, Row, Rows, Side};
use super::*;
use crate::ui::keymap;
use gpui_kit::component::input::{Copy, Cut, Paste, SelectAll};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub(super) type FileRow = Row<()>;

actions!(project_panel, [TrashFiles, DuplicateFiles]);

/// Where the keys go to the files.
pub const FILES: &str = "Files && !Input";

pub(super) fn bind_keys(cx: &mut App) {
    let on = Some(FILES);
    cx.bind_keys([
        KeyBinding::new(keymap::fixed_key("cmd-a"), SelectAll, on),
        KeyBinding::new(keymap::fixed_key("cmd-c"), Copy, on),
        KeyBinding::new(keymap::fixed_key("cmd-x"), Cut, on),
        KeyBinding::new(keymap::fixed_key("cmd-v"), Paste, on),
    ]);
}

/// The icon's room, and the gaps beside it.
const ICON: f32 = 15.0 + 2.0 * 6.0;

/// A file or folder on disk.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Item {
    name: String,
    folder: bool,
}

/// What is in each folder read, by its path in the project ("" is the project's own).
pub(super) type Dirs = HashMap<String, Vec<Item>>;

/// A name being typed in a row's place, and why it cannot be (said under the field).
pub(super) struct Rename {
    pub rel: String,
    pub field: Entity<TextField>,
    pub error: Option<String>,
    /// Tab left the field although the name cannot be: it stays, with why, but keeps no one in.
    pub left: bool,
    pub _sub: Subscription,
}

/// What a right-click was on: files, or none beside the rows; and what else the menu offers.
#[derive(Clone)]
pub(super) struct Target {
    pub paths: Vec<String>,
    /// Whether it is one folder.
    folder: bool,
    paste: bool,
    /// What there is to undo.
    undo: Option<&'static str>,
}

/// Files dragged out of the tree.
struct Dragged(Rc<[String]>);

/// The folder that what is dragged would go to, and whether the pointer is on its own row (it
/// opens then).
#[derive(Clone, PartialEq)]
pub(super) struct Over {
    dir: String,
    on_row: bool,
}

pub(super) struct Files {
    pub list: Rows,
    /// Whether the panel shows more of it than its title.
    pub open: bool,
    /// Folders open in the tree (paths): only they are read from disk, so a large folder
    /// (node_modules) costs nothing until it is opened.
    pub expanded: HashSet<String>,
    dirs: Dirs,
    pub shown: Rc<[FileRow]>,
    pub selected: HashSet<SharedString>,
    /// Where a selection of several begins.
    anchor: Option<SharedString>,
    pub rename: Option<Rename>,
    pub target: Rc<RefCell<Option<Target>>>,
    pub undo: Vec<Done>,
    pub clip: Option<Clip>,
    pub over: Option<Over>,
    /// The wait before a closed folder under a drag opens.
    opening: Option<Task<()>>,
    /// What Git says of the files, and the document's main file, as last looked at.
    pub git: GitMarks,
    pub main: Option<String>,
    /// All the project's files, while the filter shows; and the folders closed in what it finds.
    all: Rc<[String]>,
    closed: HashSet<String>,
    /// The looks at the disk asked for, and the last one taken in: a slow one does not undo a
    /// later one.
    asked: usize,
    taken: usize,
}

impl Files {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self {
            list: Rows::new(Side::Files, window, cx),
            open: true,
            expanded: HashSet::new(),
            dirs: Dirs::new(),
            shown: Rc::new([]),
            selected: HashSet::new(),
            anchor: None,
            rename: None,
            target: Default::default(),
            undo: vec![],
            clip: None,
            over: None,
            opening: None,
            git: GitMarks::default(),
            main: None,
            all: Rc::new([]),
            closed: HashSet::new(),
            asked: 0,
            taken: 0,
        }
    }

    /// The files a command is about, in the tree's order: those selected, else the one with the
    /// keys.
    pub fn picked(&self) -> Vec<String> {
        let rows = self.shown.iter().map(|r| &r.id);
        let picked: Vec<String> = rows
            .filter(|id| self.selected.contains(*id))
            .map(|id| id.to_string())
            .collect();
        match &self.list.cursor {
            Some(id) if picked.is_empty() => vec![id.to_string()],
            _ => picked,
        }
    }

    /// Only `rel` selected, with the keys on it, and in view.
    pub fn pick(&mut self, rel: &str) {
        let id = SharedString::from(rel.to_string());
        self.selected = [id.clone()].into();
        self.anchor = Some(id.clone());
        self.list.cursor = Some(id.clone());
        self.list.show(id);
    }

    /// `paths` selected, with the keys on the first.
    pub fn select(&mut self, paths: impl IntoIterator<Item = String>) {
        let ids: Vec<SharedString> = paths.into_iter().map(SharedString::from).collect();
        if let Some(first) = ids.first() {
            self.pick(first);
            self.selected.extend(ids);
        }
    }

    /// The row that has the keys when `paths` are gone: the one after them, or before.
    pub fn after(&self, paths: &[String]) -> Option<String> {
        let gone = |r: &FileRow| paths.iter().any(|p| is_in(&r.id, p));
        let last = self.shown.iter().rposition(gone)?;
        let next = self.shown[last + 1..].iter().find(|r| !gone(r));
        let before = || self.shown[..last].iter().rfind(|r| !gone(r));
        next.or_else(before).map(|r| r.id.to_string())
    }

    /// Whether something but `rel` has the name `name` in the folder `dir`, as last read; on most
    /// Macs and on Windows capitals make no other name.
    pub fn has_other(&self, dir: &str, name: &str, rel: &str) -> bool {
        let same = |other: &str| match cfg!(any(target_os = "macos", windows)) {
            true => other.to_lowercase() == name.to_lowercase(),
            false => other == name,
        };
        let items = self.dirs.get(dir).into_iter().flatten();
        items.filter(|i| i.name != base(rel)).any(|i| same(&i.name))
    }

    pub fn is_folder(&self, rel: &str) -> bool {
        if let Some(row) = self.shown.iter().find(|r| *r.id == *rel) {
            return row.open.is_some();
        }
        let items = self.dirs.get(parent(rel)).into_iter().flatten();
        items.filter(|i| i.name == base(rel)).any(|i| i.folder)
    }

    /// The rows made again, of the folders that are open or of what the filter finds.
    fn rebuild(&mut self, cx: &App) {
        let mut rows = vec![];
        match self.list.query(cx) {
            Some(query) => found(&self.all, &query, &self.closed, &mut rows),
            None => flatten(&self.dirs, "", 0, &self.expanded, &mut rows),
        }
        self.shown = rows.into();
    }
}

/// What a file's row has to know besides the file.
struct About {
    /// A folder that is open with nothing in it shown.
    empty: bool,
    /// The file is the one in view.
    is_open: bool,
    /// The names before and after it in its folder.
    siblings: [Option<SharedString>; 2],
    width: f32,
}

/// How long a closed folder has something held over it before it opens.
const OPENS: std::time::Duration = std::time::Duration::from_millis(700);

/// `dir` and `name` as one path in the project.
pub(super) fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// The folder `rel` is in ("" is the project's own).
pub(super) fn parent(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

pub(super) fn base(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn flatten(
    dirs: &Dirs,
    dir: &str,
    depth: usize,
    expanded: &HashSet<String>,
    rows: &mut Vec<FileRow>,
) {
    for item in dirs.get(dir).into_iter().flatten() {
        let path = join(dir, &item.name);
        let open = item.folder.then(|| expanded.contains(&path));
        rows.push(Row {
            id: path.clone().into(),
            name: item.name.clone().into(),
            depth,
            open,
            data: (),
        });
        if open == Some(true) {
            flatten(dirs, &path, depth + 1, expanded, rows);
        }
    }
}

/// The rows of the files in `all` (in the tree's order) whose name has the words of `query`, or
/// whose path has when it is one; each in its folders, open but for those in `closed`.
fn found(all: &[String], query: &str, closed: &HashSet<String>, rows: &mut Vec<FileRow>) {
    let path = query.contains('/');
    let mut inside: Vec<&str> = vec![];
    for file in all {
        let name = if path { file } else { base(file) };
        if !rows::matches(&name.to_lowercase(), query) {
            continue;
        }
        let row = |rel: &str, depth: usize, open: Option<bool>| Row {
            id: rel.to_string().into(),
            name: base(rel).to_string().into(),
            depth,
            open,
            data: (),
        };
        let folders = file.match_indices('/').map(|(i, _)| &file[..i]);
        let folders: Vec<&str> = folders.collect();
        let hidden = folders.iter().position(|f| closed.contains(*f));
        for (depth, folder) in folders.iter().enumerate() {
            let shown = hidden.is_none_or(|h| depth <= h);
            if shown && inside.get(depth) != Some(folder) {
                rows.push(row(folder, depth, Some(!closed.contains(*folder))));
            }
        }
        if hidden.is_none() {
            rows.push(row(file, folders.len(), None));
        }
        inside = folders;
    }
}

/// The names as a reader orders them: capitals like small letters, and 2 before 10.
pub(super) fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    let number = |it: &mut std::iter::Peekable<std::str::Chars>| {
        let digits: String = std::iter::from_fn(|| it.next_if(char::is_ascii_digit)).collect();
        let digits = digits.trim_start_matches('0').to_string();
        (digits.len(), digits)
    };
    loop {
        let order = match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                number(&mut x).cmp(&number(&mut y))
            }
            (Some(c), Some(d)) => {
                x.next();
                y.next();
                c.to_lowercase().cmp(d.to_lowercase())
            }
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

/// Folders first, then by name: `a` and `b` are whether each is one, and its name.
pub(super) fn in_order(a: (bool, &str), b: (bool, &str)) -> Ordering {
    b.0.cmp(&a.0).then_with(|| natural(a.1, b.1))
}

/// What is in the project's folder and in each of `expanded` that shows, but what the settings
/// hide.
fn read_dirs(root: &Path, expanded: &HashSet<String>, s: &settings::AppSettings) -> Dirs {
    let shows = |dir: &&String| {
        let mut up = parent(dir);
        while !up.is_empty() && expanded.contains(up) {
            up = parent(up);
        }
        up.is_empty()
    };
    let open = expanded.iter().filter(shows).cloned();
    std::iter::once(String::new())
        .chain(open)
        .filter_map(|dir| {
            let mut items: Vec<Item> = std::fs::read_dir(root.join(&dir))
                .ok()?
                .flatten()
                .map(|e| Item {
                    name: e.file_name().to_string_lossy().to_string(),
                    folder: match e.file_type() {
                        Ok(t) if t.is_symlink() => e.path().is_dir(),
                        t => t.is_ok_and(|t| t.is_dir()),
                    },
                })
                .filter(|i| !hidden(&i.name, s))
                .collect();
            items.sort_by(|a, b| in_order((a.folder, &a.name), (b.folder, &b.name)));
            Some((dir, items))
        })
        .collect()
}

impl Workspace {
    /// The tree looked at now and then: a file made or removed by something else (an agent in
    /// the terminal, git) shows up without the user asking.
    pub(super) fn watch_tree(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            for tick in 0usize.. {
                // Git less often, and only for a window that is looked at
                let look = this.update_in(cx, |this, window, cx| {
                    let looked_at = tick == 0 || window.is_window_active();
                    let due = tick.is_multiple_of(3) && looked_at;
                    due.then(|| {
                        this.look_at_headings(true, cx);
                        this.look_at_git(cx)
                    })
                });
                match look {
                    Ok(Some(look)) => look.await,
                    Ok(None) => {}
                    Err(_) => break,
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1000))
                    .await;
                let tabs = this.update_in(cx, |s, w, c| {
                    s.maintain_tabs(w, c);
                    s.with_doc(c, |d, c| d.keep_up(c));
                });
                if tabs.is_err() {
                    break;
                }
                let Ok(look) = this.update(cx, |this, cx| this.look_at_disk(cx)) else {
                    break;
                };
                look.await;
            }
        })
    }

    /// What Git says of the files and which is the main one, off the main thread.
    fn look_at_git(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let (root, file) = (self.root.clone(), self.doc().map(|d| d.read(cx)));
        let file = file.filter(|d| d.tex).map(|d| d.path.clone());
        let look = cx.background_executor().spawn(async move {
            let main = match file {
                Some(file) => Some(crate::document::main_for(&root, &file)),
                None => crate::document::find_main(&root),
            };
            (git_marks(&root).unwrap_or_default(), main)
        });
        cx.spawn(async move |this, cx| {
            let (git, main) = look.await;
            let _ = this.update(cx, |this, cx| {
                let files = &mut this.files;
                if files.git != git || files.main != main {
                    (files.git, files.main) = (git, main);
                    cx.notify();
                }
            });
        })
    }

    /// The filter's words are others: what it finds, with the keys to go to the first file.
    pub(super) fn filter_files(&mut self, cx: &mut Context<Self>) {
        let files = &mut self.files;
        files.closed.clear();
        files.rebuild(cx);
        if files.list.query(cx).is_some()
            && let Some(first) = files.shown.iter().find(|r| r.open.is_none())
        {
            files.pick(&first.id.clone());
        }
        cx.notify();
    }

    /// The names of all the project's files read for the filter, off the main thread.
    pub(super) fn look_at_all(&mut self, cx: &mut Context<Self>) {
        let (root, settings) = (self.root.clone(), settings::AppSettings::get(cx).clone());
        let look = cx
            .background_executor()
            .spawn(async move { search::project_files(&root, &settings, |_| true).0 });
        cx.spawn(async move |this, cx| {
            let all = look.await;
            let _ = this.update(cx, |this, cx| {
                if this.files.all[..] != all[..] {
                    let first = this.files.all.is_empty();
                    this.files.all = all.into();
                    match first {
                        true => this.filter_files(cx),
                        false => this.files.rebuild(cx),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The folders that show read again, off the main thread: the task ends when the tree has
    /// what is there.
    pub(super) fn look_at_disk(&mut self, cx: &mut Context<Self>) -> Task<()> {
        self.files.asked += 1;
        let look = self.files.asked;
        let (root, expanded) = (self.root.clone(), self.files.expanded.clone());
        let settings = settings::AppSettings::get(cx).clone();
        let read = cx
            .background_executor()
            .spawn(async move { read_dirs(&root, &expanded, &settings) });
        cx.spawn(async move |this, cx| {
            let dirs = read.await;
            let _ = this.update(cx, |this, cx| {
                let files = &mut this.files;
                if look > files.taken {
                    files.taken = look;
                    if files.dirs != dirs {
                        files.dirs = dirs;
                        files.rebuild(cx);
                        if files.list.filtering {
                            this.look_at_all(cx);
                        }
                        cx.notify();
                    }
                }
            });
        })
    }

    pub(super) fn refresh_tree(&mut self, cx: &mut Context<Self>) {
        self.look_at_disk(cx).detach();
    }

    pub(super) fn collapse_tree(&mut self, cx: &mut Context<Self>) {
        self.files.expanded.clear();
        self.files.rebuild(cx);
        cx.notify();
    }

    /// Open the folders on the way to `rel`, so its entry shows.
    pub(super) fn reveal(&mut self, rel: &str, cx: &mut Context<Self>) {
        let mut dir = parent(rel);
        let mut added = false;
        while !dir.is_empty() {
            added |= self.files.expanded.insert(dir.to_string());
            dir = parent(dir);
        }
        if added {
            self.files.rebuild(cx);
            self.refresh_tree(cx);
        }
    }

    fn toggle_folder(&mut self, rel: &str, cx: &mut Context<Self>) {
        let files = &mut self.files;
        if files.list.query(cx).is_some() {
            if !files.closed.remove(rel) {
                files.closed.insert(rel.to_string());
            }
            files.rebuild(cx);
            return cx.notify();
        }
        let opened = !files.expanded.remove(rel);
        if opened {
            files.expanded.insert(rel.to_string());
        }
        files.rebuild(cx);
        if opened {
            self.refresh_tree(cx);
        }
        cx.notify();
    }

    /// The keys to row `i`; with `extend`, the rows from where the selection begins to it
    /// selected.
    pub(super) fn go_to_file(&mut self, i: usize, extend: bool, cx: &mut Context<Self>) {
        let files = &mut self.files;
        let Some(row) = files.shown.get(i) else {
            return;
        };
        let id = row.id.clone();
        if files.rename.as_ref().is_some_and(|r| r.left) {
            files.rename = None;
        }
        if extend {
            let anchor = files.anchor.clone().or(files.list.cursor.clone());
            let from = anchor
                .and_then(|a| files.shown.iter().position(|r| r.id == a))
                .unwrap_or(i);
            files.anchor = Some(files.shown[from].id.clone());
            let range = files.shown[rows::between(from, i)].iter();
            files.selected = range.map(|r| r.id.clone()).collect();
            files.list.cursor = Some(id.clone());
            files.list.show(id);
        } else {
            files.pick(&id);
        }
        cx.notify();
    }

    fn click_file(
        &mut self,
        i: usize,
        ev: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = ev.modifiers();
        if m.shift {
            return self.go_to_file(i, true, cx);
        }
        if m.secondary(cx) {
            let files = &mut self.files;
            let id = files.shown[i].id.clone();
            if !files.selected.remove(&id) {
                files.selected.insert(id.clone());
            }
            files.anchor = Some(id.clone());
            files.list.cursor = Some(id);
            return cx.notify();
        }
        self.go_to_file(i, false, cx);
        self.open_file_row(i, ev.click_count() > 1, window, cx);
    }

    /// The folder in row `i` opened or closed, the file opened; `keys` go to it, or stay here.
    pub(super) fn open_file_row(
        &mut self,
        i: usize,
        keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.files.shown.get(i) else {
            return;
        };
        let rel = row.id.to_string();
        if row.open.is_some() {
            return self.toggle_folder(&rel, cx);
        }
        if self.shown_file(cx).as_ref() != Some(&rel) {
            self.remember(cx);
            self.open(rel, window, cx);
        }
        if keys {
            self.take_keys(window, cx);
        }
    }

    /// Escape on the files: a selection of several is let go of, down to the row with the keys.
    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) -> bool {
        let files = &mut self.files;
        if files.rename.is_some() {
            files.rename = None;
        } else if files.selected.len() > 1 {
            files.selected = files.list.cursor.iter().cloned().collect();
        } else {
            return false;
        }
        cx.notify();
        true
    }

    pub(super) fn render_files(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rows = self.files.shown.clone();
        let renaming = self.files.rename.as_ref().map(|r| r.rel.clone());
        let pinned = renaming.and_then(|rel| rows.iter().position(|r| *r.id == *rel));
        let open = self.shown_file(cx);
        let width = self.fit.left_w.get() - 2.0 * rows::MARGIN;
        let marks = self.open_marks(cx);
        let nothing = self.no_files(cx);
        let list = self
            .draw_rows(
                (Side::Files, "Files"),
                &rows.clone(),
                pinned,
                move |this, i, look, window, cx| {
                    let row = &rows[i];
                    let within = rows.get(i + 1).is_some_and(|r| r.depth > row.depth);
                    let about = About {
                        empty: row.open == Some(true) && !within,
                        is_open: open.as_deref() == Some(&*row.id),
                        siblings: rows::siblings(&rows, i),
                        width,
                    };
                    this.file_row(i, row, look, about, &marks, window, cx)
                },
                window,
                cx,
            )
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                let files = &mut this.files;
                files.selected = files.shown.iter().map(|r| r.id.clone()).collect();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &TrashFiles, window, cx| {
                this.trash(this.files.picked(), window, cx)
            }))
            .on_action(cx.listener(|this, _: &DuplicateFiles, window, cx| {
                this.duplicate(this.files.picked(), window, cx)
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.clip_files(false, cx)))
            .on_action(cx.listener(|this, _: &Cut, _, cx| this.clip_files(true, cx)))
            .on_action(cx.listener(|this, _: &Paste, window, cx| {
                this.paste_files(this.target_folder(), window, cx)
            }))
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo_files(window, cx)))
            // (the pages' redo is not what the keys mean here)
            .on_action(cx.listener(|this, _: &Redo, _, cx| {
                this.status = "Files have no redo: do it again instead".into();
                cx.notify();
            }));
        let list = self.takes_drops(list, window, cx);
        let (weak, root, target) = (
            cx.entity().downgrade(),
            self.root.clone(),
            self.files.target.clone(),
        );
        let menu = crate::ui::controls::context_menu("tree-menu", {
            let target = target.clone();
            move |_, cx| match &*target.borrow() {
                Some(target) => tree_menu(&weak, &root, target, cx),
                None => vec![],
            }
        });
        let beside = cx.listener({
            let target = target.clone();
            move |this, _: &MouseDownEvent, _, cx| {
                *target.borrow_mut() = Some(this.target_of(vec![], cx))
            }
        });
        div()
            .relative()
            .size_full()
            .capture_any_mouse_down(move |_, _, _| *target.borrow_mut() = None)
            .child(menu)
            // (a press beside the rows: theirs come first)
            .on_mouse_down(MouseButton::Right, beside)
            .child(rows::scrolls(list, &self.files.list.scroll))
            .children(nothing)
    }

    #[allow(clippy::too_many_arguments)]
    fn file_row(
        &mut self,
        i: usize,
        row: &FileRow,
        look: Look,
        about: About,
        marks: &OpenMarks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let rel = row.id.clone();
        let selected = self.files.selected.contains(&rel);
        let rename = self.files.rename.as_ref().filter(|r| *r.rel == *rel);
        let rename = rename.map(|r| (r.field.clone(), r.error.clone()));
        let clip = self.files.clip.as_ref().filter(|c| c.cut);
        let going = clip.is_some_and(|c| c.paths.iter().any(|p| is_in(&rel, p)));
        let over = self.files.over.as_ref().map(|o| o.dir.clone());
        // what is dragged would go in here
        let into = over
            .as_ref()
            .is_some_and(|dir| !dir.is_empty() && is_in(&rel, dir));
        let About { is_open, .. } = about;
        let empty = about.empty && self.files.dirs.contains_key(&*rel);
        let marks = self.marks_of(&rel, marks);
        let icon = match row.open {
            Some(true) => "icons/folder-open.svg",
            Some(false) => "icons/folder.svg",
            // the file LaTeX starts from
            None if marks.main => "icons/book-open-text.svg",
            None => file_icon(&rel),
        };
        let mut words = marks.words(row.open.is_some());
        if empty {
            words.push("Empty folder".into());
        }
        let said = [vec![row.name.to_string()], words.clone()]
            .concat()
            .join(", ");
        let (signs, signs_wide) = marks.draw(cx);
        let gaps = signs.len() as f32 * 6.0;
        let room = rows::room(about.width, row.depth) - ICON - signs_wide - gaps;
        let room = room - if empty { 44.0 } else { 0.0 };
        let cut = rows::cut(&row.name, &about.siblings, room, is_open, window);
        // what does not show, or shows as a sign only
        let tip = match cut.is_some() || !words.is_empty() {
            true => [vec![row.name.to_string()], words].concat().join(" · "),
            false => String::new(),
        };
        let arrow = rows::arrow(&rel, row.open, window, cx);
        let body = self
            .row_box(Side::Files, i, row, &look, cx)
            .gap_1p5()
            .aria_label(said)
            .aria_selected(selected)
            .when(selected, |d| d.bg(theme.list_active))
            .when(going, |d| d.opacity(0.5))
            .when(into, |d| d.bg(theme.list_active))
            .when(into && over.as_deref() == Some(&*rel), |d| {
                d.child(rows::ring(cx))
            })
            // the file in view: a bar at its start, which no other state of a row has
            .when(is_open, |d| {
                d.font_weight(FontWeight::MEDIUM).child(rows::here(cx))
            })
            .child(arrow)
            .child(
                Icon::default()
                    .path(icon)
                    .size(px(15.0))
                    .flex_none()
                    .text_color(if is_open {
                        theme.sidebar_foreground
                    } else {
                        theme.muted_foreground
                    }),
            );
        if let Some((field, error)) = rename {
            return body
                .child(self.name_field(&field, error, cx))
                .into_any_element();
        }
        let target = self.files.target.clone();
        // a press on one of those selected drags them all
        let dragged: Rc<[String]> = if selected {
            outermost(self.files.picked()).into()
        } else {
            Rc::new([rel.to_string()])
        };
        let body = body
            .child(
                div()
                    .debug_selector(move || format!("name-{i}"))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(cut.unwrap_or(row.name.clone())),
            )
            .children(empty.then(|| {
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("empty")
            }))
            .children(signs)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    if !this.files.selected.contains(&rel) {
                        this.files.pick(&rel);
                        cx.notify();
                    }
                    *target.borrow_mut() = Some(this.target_of(this.files.picked(), cx));
                }),
            )
            .on_click(cx.listener(move |this, ev, window, cx| this.click_file(i, ev, window, cx)))
            .on_drag(Dragged(dragged), |dragged, pointer, _, cx| {
                let label = match &dragged.0[..] {
                    [one] => base(one).to_string(),
                    all => format!("{} items", all.len()),
                };
                cx.new(|_| authoring::DragLabel::beside(label, pointer))
            });
        rows::tipped(row.id.clone(), tip.into(), body)
    }

    /// What the list says when it has no rows.
    fn no_files(&self, cx: &mut Context<Self>) -> Option<Div> {
        let files = &self.files;
        if !files.shown.is_empty() || files.taken == 0 {
            return None;
        }
        if let Some(query) = files.list.query(cx) {
            // (none yet: they are being read)
            return (!files.all.is_empty())
                .then(|| rows::nothing(format!("No file named “{query}”"), cx));
        }
        let new = Button::new("first-file")
            .small()
            .outline()
            .label("New File");
        let new = new.on_click(cx.listener(|this, _, w, cx| this.new_entry("", false, w, cx)));
        Some(rows::nothing("No files in this project yet", cx).child(new))
    }

    fn target_of(&self, paths: Vec<String>, cx: &App) -> Target {
        Target {
            folder: paths.len() == 1 && self.files.is_folder(&paths[0]),
            paths,
            paste: self.can_paste(cx),
            undo: self.files.undo.last().map(|d| d.what),
        }
    }

    /// `list` taking files dragged in it and from other apps, into the folder under the pointer.
    fn takes_drops(
        &mut self,
        list: Stateful<Div>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if !cx.has_active_drag() {
            self.files.over = None;
        }
        self.scroll_at_edges(window, cx);
        let all = self.files.over.as_ref().is_some_and(|o| o.dir.is_empty());
        list.on_drag_move(cx.listener(|this, ev: &DragMoveEvent<Dragged>, _, cx| {
            let paths = ev.drag(cx).0.clone();
            this.aim(ev.event.position, ev.bounds, &paths, cx)
        }))
        .on_drag_move(
            cx.listener(|this, ev: &DragMoveEvent<ExternalPaths>, _, cx| {
                this.aim(ev.event.position, ev.bounds, &[], cx)
            }),
        )
        .on_drop(cx.listener(|this, dragged: &Dragged, window, cx| {
            if let Some(over) = this.files.over.take() {
                this.move_into(dragged.0.to_vec(), over.dir, window, cx);
            }
        }))
        .on_drop(cx.listener(|this, dropped: &ExternalPaths, window, cx| {
            if let Some(over) = this.files.over.take() {
                this.copy_into(dropped.paths().to_vec(), over.dir, "Copy", window, cx);
            }
        }))
        // (the project's own folder: all of the list)
        .when(all, |d| {
            d.rounded(px(rows::ROW / 2.0)).bg(cx.theme().list_active)
        })
    }

    /// Something dragged is `at` a place: the folder it would go to is lit, and opens after a
    /// moment. `paths` are the tree's own files: they do not go where they are, nor into
    /// themselves.
    fn aim(
        &mut self,
        at: Point<Pixels>,
        list: Bounds<Pixels>,
        paths: &[String],
        cx: &mut Context<Self>,
    ) {
        let files = &self.files;
        let over = list.contains(&at).then(|| {
            let row = files.shown.get(files.list.row_at(at.y));
            let on_row = row.is_some_and(|r| r.open.is_some());
            let dir = row.map_or("", |r| if on_row { &*r.id } else { parent(&r.id) });
            Over {
                dir: dir.to_string(),
                on_row,
            }
        });
        let goes = |o: &Over| {
            paths.is_empty()
                || !paths.iter().any(|p| is_in(&o.dir, p))
                    && paths.iter().any(|p| parent(p) != o.dir)
        };
        let over = over.filter(goes);
        if self.files.over == over {
            return;
        }
        self.files.opening = over
            .clone()
            .filter(|o| o.on_row && !self.files.expanded.contains(&o.dir))
            .map(|over| {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(OPENS).await;
                    let _ = this.update(cx, |this, cx| {
                        if this.files.over.as_ref() == Some(&over) && cx.has_active_drag() {
                            this.toggle_folder(&over.dir, cx);
                        }
                    });
                })
            });
        self.files.over = over;
        cx.notify();
    }

    /// While something is dragged near an edge of the list, it scrolls that way.
    fn scroll_at_edges(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const EDGE: f32 = 24.0;
        let scroll = self.files.list.scroll.clone();
        let (at, view) = (window.mouse_position(), scroll.bounds());
        if !cx.has_active_drag() || !view.contains(&at) {
            return;
        }
        let (above, below) = (
            f32::from(at.y - view.top()),
            f32::from(view.bottom() - at.y),
        );
        let by = (EDGE - above).max(0.0) - (EDGE - below).max(0.0);
        let from = scroll.offset().y;
        let to = (from + px(by / 2.0)).clamp(-scroll.max_offset().y, px(0.0));
        if to != from {
            scroll.set_offset(point(px(0.0), to));
            window.request_animation_frame();
        }
    }

    /// The field a name is typed in, in the name's place; why it cannot be is under it, over the
    /// rows there.
    fn name_field(
        &self,
        field: &Entity<TextField>,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .flex_1()
            .min_w_0()
            // Escape cancels before the field's own bindings see it
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    this.cancel_rename(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(rows::field(field, error, "Name", cx))
    }
}

fn file_icon(rel: &str) -> &'static str {
    let ext = Path::new(rel)
        .extension()
        .map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
    match ext.as_str() {
        "pdf" | "png" | "jpg" | "jpeg" | "gif" | "svg" | "eps" => "icons/file-image.svg",
        "tex" | "ltx" => "icons/file-text.svg",
        "bib" => "icons/book-marked.svg",
        _ => "icons/file.svg",
    }
}

/// What the file manager is called here.
pub(in crate::ui) const REVEAL: &str = if cfg!(target_os = "macos") {
    "Reveal in Finder"
} else if cfg!(windows) {
    "Show in Explorer"
} else {
    "Show in File Manager"
};

/// A file command of the menu, on the files it is about.
type FileAction = fn(&mut Workspace, Vec<String>, &mut Window, &mut Context<Workspace>);

/// The right-click menu of files, or of the project's folder beside them.
fn tree_menu(
    weak: &WeakEntity<Workspace>,
    root: &Path,
    target: &Target,
    cx: &mut App,
) -> Vec<MenuEntry> {
    let key = |id: &str| {
        let all = keymap::commands();
        let key = all
            .iter()
            .find(|c| c.id == id)
            .map(|c| keymap::key_of(c, cx));
        key.unwrap_or_default()
    };
    let fixed = |k: &str| keymap::platform_key(k);
    let item = |label: String, key: String, f: FileAction| {
        let (weak, paths) = (weak.clone(), target.paths.clone());
        let item = MenuItem::new(label.clone()).label(label);
        let item = if key.is_empty() {
            item
        } else {
            item.shortcut(keymap::display(&key))
        };
        item.on_select(move |window, cx| {
            let (weak, paths) = (weak.clone(), paths.clone());
            // once the menu has closed: that gives the keys back to the list
            window.defer(cx, move |window, cx| {
                let _ = weak.update(cx, |this, cx| f(this, paths, window, cx));
            });
        })
    };
    let plain = |label: &str, f: FileAction| item(label.into(), String::new(), f);
    let copied = |label: &str, texts: Vec<String>| {
        MenuItem::new(label.to_string())
            .label(label.to_string())
            .on_select(move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(texts.join("\n")))
            })
    };
    let line = || MenuEntry::from(MenuSeparator::new());
    let one = target.paths.len() == 1;
    let paste = item("Paste".into(), fixed("cmd-v"), |this, paths, window, cx| {
        // into the folder, or beside the file
        let dir = match &paths[..] {
            [one] if this.files.is_folder(one) => one.clone(),
            [first, ..] => parent(first).to_string(),
            [] => String::new(),
        };
        this.paste_files(dir, window, cx)
    })
    .disabled(!target.paste);
    let undo = target.undo.map(|what| {
        item(
            format!("Undo {what}"),
            fixed("cmd-z"),
            |this, _, window, cx| this.undo_files(window, cx),
        )
    });
    let mut menu: Vec<MenuEntry> = vec![];
    if one && !target.folder {
        menu.extend([
            item("Open".into(), "enter".into(), |this, paths, window, cx| {
                this.open(paths[0].clone(), window, cx);
                this.take_keys(window, cx);
            })
            .into(),
            plain("Open in Default App", |this, paths, _, cx| {
                cx.open_with_system(&this.root.join(&paths[0]))
            })
            .into(),
            line(),
        ]);
    }
    if target.paths.len() < 2 {
        menu.extend([
            plain("New File", |this, _, window, cx| {
                this.new_entry(&this.target_folder(), false, window, cx)
            })
            .into(),
            plain("New Folder", |this, _, window, cx| {
                this.new_entry(&this.target_folder(), true, window, cx)
            })
            .into(),
            line(),
        ]);
    }
    if target.paths.is_empty() {
        menu.push(paste.into());
        menu.extend(undo.map(MenuEntry::from));
        menu.push(line());
        menu.push(plain(REVEAL, |this, _, _, cx| cx.reveal_path(&this.root)).into());
        return menu;
    }
    menu.extend([
        item("Cut".into(), fixed("cmd-x"), |this, _, _, cx| {
            this.clip_files(true, cx)
        })
        .into(),
        item("Copy".into(), fixed("cmd-c"), |this, _, _, cx| {
            this.clip_files(false, cx)
        })
        .into(),
        paste.into(),
        line(),
    ]);
    if one {
        menu.push(
            plain(REVEAL, |this, paths, _, cx| {
                cx.reveal_path(&this.root.join(&paths[0]))
            })
            .into(),
        );
    }
    let absolute = target.paths.iter().map(|p| root.join(p));
    let absolute = absolute.map(|p| p.to_string_lossy().to_string()).collect();
    let (full, relative) = if one {
        ("Copy Path", "Copy Relative Path")
    } else {
        ("Copy Paths", "Copy Relative Paths")
    };
    menu.extend([
        copied(full, absolute).into(),
        copied(relative, target.paths.clone()).into(),
        line(),
    ]);
    if one {
        menu.push(
            item(
                "Rename…".into(),
                key("panel-rename"),
                |this, paths, window, cx| this.start_rename(paths[0].clone(), window, cx),
            )
            .into(),
        );
    }
    menu.push(
        item(
            "Duplicate".into(),
            key("files-duplicate"),
            |this, paths, window, cx| this.duplicate(paths, window, cx),
        )
        .into(),
    );
    menu.extend(undo.map(MenuEntry::from));
    menu.push(
        item(
            "Move to Trash".into(),
            key("files-trash"),
            |this, paths, window, cx| this.trash(paths, window, cx),
        )
        .tone(beui::dropdown_menu::MenuTone::Destructive)
        .into(),
    );
    menu
}

#[cfg(test)]
mod tests {
    use super::{flatten, found, read_dirs};
    use crate::ui::settings::AppSettings;
    use std::collections::HashSet;

    #[test]
    fn folders_are_read_only_when_open() {
        let root = std::env::temp_dir().join("rtd-tree-test");
        let _ = std::fs::remove_dir_all(&root);
        for dir in ["node_modules/pkg", "figures/raw", "empty"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        for file in ["figures/a10.png", "figures/A2.png", "main.tex"] {
            std::fs::write(root.join(file), "").unwrap();
        }
        let d = AppSettings::default();
        let tree = |open: &[&str]| {
            let open: HashSet<String> = open.iter().map(|s| s.to_string()).collect();
            let dirs = read_dirs(&root, &open, &d);
            let mut rows = vec![];
            flatten(&dirs, "", 0, &open, &mut rows);
            let rows: Vec<_> = rows.iter().map(|r| (r.id.to_string(), r.depth)).collect();
            let mut read: Vec<_> = dirs.into_keys().collect();
            read.sort();
            (rows, read)
        };
        let row = |p: &str, d| (p.to_string(), d);
        let closed = [
            row("empty", 0),
            row("figures", 0),
            row("node_modules", 0),
            row("main.tex", 0),
        ];
        assert_eq!(tree(&[]), (closed.to_vec(), vec!["".to_string()]));
        let (rows, read) = tree(&["figures", "node_modules/pkg", "empty"]);
        let names: Vec<_> = rows.iter().map(|r| r.0.as_str()).collect();
        // 2 before 10, whatever the capitals; the folder in a closed one stays closed
        assert_eq!(
            names,
            [
                "empty",
                "figures",
                "figures/raw",
                "figures/A2.png",
                "figures/a10.png",
                "node_modules",
                "main.tex"
            ]
        );
        assert_eq!(read, ["", "empty", "figures"], "only what shows is read");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_filter_finds_files_in_folders_that_are_closed() {
        let all = [
            "a/b/fig 2.png",
            "a/b/fig 10.png",
            "a/x.tex",
            "figs/rod.png",
            "Fig.tex",
            "main.tex",
        ];
        let all: Vec<String> = all.iter().map(|s| s.to_string()).collect();
        let rows = |query: &str, closed: &[&str]| {
            let closed = closed.iter().map(|s| s.to_string()).collect();
            let mut rows = vec![];
            found(&all, query, &closed, &mut rows);
            rows.iter()
                .map(|r| format!("{}{}", " ".repeat(r.depth), r.id))
                .collect::<Vec<_>>()
        };
        // each folder once, on the way to what is found
        assert_eq!(
            rows("fig", &[]),
            [
                "a",
                " a/b",
                "  a/b/fig 2.png",
                "  a/b/fig 10.png",
                "Fig.tex"
            ]
        );
        assert_eq!(
            rows("png 1", &[]),
            ["a", " a/b", "  a/b/fig 10.png"],
            "each word"
        );
        assert_eq!(rows("fig", &["a/b"]), ["a", " a/b", "Fig.tex"]);
        assert_eq!(rows("fig", &["a"]), ["a", "Fig.tex"]);
        assert_eq!(rows("figs/", &[]), ["figs", " figs/rod.png"], "a path");
        assert!(rows("nothing", &[]).is_empty());
    }
}
