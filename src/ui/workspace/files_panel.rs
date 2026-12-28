// The project's files as a tree: what is on disk in the folders that are open (read off the main
// thread), the rows made of it, and what a click, the keys and a right-click do on them.
use super::rows::{self, Look, Row, Rows, Side};
use super::*;
use gpui_kit::component::input::SelectAll;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub(super) type FileRow = Row<()>;

actions!(project_panel, [TrashFiles, DuplicateFiles]);

/// Where the keys go to the files.
pub const FILES: &str = "Files && !Input";

pub(super) fn bind_keys(cx: &mut App) {
    use crate::ui::keymap::fixed_key;
    cx.bind_keys([KeyBinding::new(fixed_key("cmd-a"), SelectAll, Some(FILES))]);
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

/// What a right-click was on: the files, and whether it is one folder.
#[derive(Clone)]
pub(super) struct Target {
    pub paths: Vec<String>,
    pub folder: bool,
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
    /// The looks at the disk asked for, and the last one taken in: a slow one does not undo a
    /// later one.
    asked: usize,
    taken: usize,
}

impl Files {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self {
            list: Rows::new("Find a file", window, cx),
            open: true,
            expanded: HashSet::new(),
            dirs: Dirs::new(),
            shown: Rc::new([]),
            selected: HashSet::new(),
            anchor: None,
            rename: None,
            target: Default::default(),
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

    pub fn is_folder(&self, rel: &str) -> bool {
        let items = self.dirs.get(parent(rel)).into_iter().flatten();
        items.filter(|i| i.name == base(rel)).any(|i| i.folder)
    }

    fn rebuild(&mut self) {
        let mut rows = vec![];
        flatten(&self.dirs, "", 0, &self.expanded, &mut rows);
        self.shown = rows.into();
    }
}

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
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1000))
                    .await;
                if this.update_in(cx, |s, w, c| s.maintain_tabs(w, c)).is_err() {
                    break;
                }
                let Ok(look) = this.update(cx, |this, cx| this.look_at_disk(cx)) else {
                    break;
                };
                look.await;
            }
        })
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
                        files.rebuild();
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
        self.files.rebuild();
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
            self.files.rebuild();
            self.refresh_tree(cx);
        }
    }

    fn toggle_folder(&mut self, rel: &str, cx: &mut Context<Self>) {
        let files = &mut self.files;
        let opened = !files.expanded.remove(rel);
        if opened {
            files.expanded.insert(rel.to_string());
        }
        files.rebuild();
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
        let list = self
            .draw_rows(
                (Side::Files, "Files"),
                &rows.clone(),
                pinned,
                move |this, i, look, window, cx| {
                    let row = &rows[i];
                    let within = rows.get(i + 1).is_some_and(|r| r.depth > row.depth);
                    let is_open = open.as_deref() == Some(&*row.id);
                    this.file_row(i, row, look, (within, is_open), width, window, cx)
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
                if let [rel] = &this.files.picked()[..] {
                    this.trash(rel.clone(), window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &DuplicateFiles, window, cx| {
                if let [rel] = &this.files.picked()[..] {
                    this.duplicate(rel.clone(), window, cx)
                }
            }));
        let (weak, root, target) = (
            cx.entity().downgrade(),
            self.root.clone(),
            self.files.target.clone(),
        );
        let menu = crate::ui::controls::context_menu("tree-menu", {
            let target = target.clone();
            move |_, _| match &*target.borrow() {
                Some(target) => Self::tree_menu(&weak, &root, &target.paths[0], target.folder),
                None => vec![],
            }
        });
        div()
            .relative()
            .size_full()
            // (a press beside the rows is on none)
            .capture_any_mouse_down(move |_, _, _| *target.borrow_mut() = None)
            .child(menu)
            .child(rows::scrolls(list, &self.files.list.scroll))
    }

    #[allow(clippy::too_many_arguments)]
    fn file_row(
        &mut self,
        i: usize,
        row: &FileRow,
        look: Look,
        (within, is_open): (bool, bool),
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let rel = row.id.clone();
        let selected = self.files.selected.contains(&rel);
        let rename = self.files.rename.as_ref().filter(|r| *r.rel == *rel);
        let rename = rename.map(|r| (r.field.clone(), r.error.clone()));
        let empty = row.open == Some(true) && !within && self.files.dirs.contains_key(&*rel);
        let icon = match row.open {
            Some(true) => "icons/folder-open.svg",
            Some(false) => "icons/folder.svg",
            None => file_icon(&rel),
        };
        let said = if empty {
            format!("{}, empty folder", row.name)
        } else {
            row.name.to_string()
        };
        let room = rows::room(width, row.depth) - ICON - if empty { 44.0 } else { 0.0 };
        let cut = rows::cut(&row.name, room, is_open, window);
        let tip = cut.as_ref().map_or("".into(), |_| row.name.clone());
        let arrow = rows::arrow(&rel, row.open, window, cx);
        let body = self
            .row_box(Side::Files, i, row, &look, cx)
            .gap_1p5()
            .aria_label(said)
            .aria_selected(selected)
            .when(selected, |d| d.bg(theme.list_active))
            // the file in view: a bar at its start, which no other state of a row has
            .when(is_open, |d| {
                d.font_weight(FontWeight::MEDIUM)
                    .child(rows::here(&look, cx))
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
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    if !this.files.selected.contains(&rel) {
                        this.files.pick(&rel);
                        cx.notify();
                    }
                    let paths = this.files.picked();
                    let folder = paths.len() == 1 && this.files.is_folder(&paths[0]);
                    *target.borrow_mut() = Some(Target { paths, folder });
                }),
            )
            .on_click(cx.listener(move |this, ev, window, cx| this.click_file(i, ev, window, cx)));
        rows::tipped(row.id.clone(), tip, body)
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
            .child(rows::field(field, error, cx))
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

#[cfg(test)]
mod tests {
    use super::{flatten, read_dirs};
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
}
