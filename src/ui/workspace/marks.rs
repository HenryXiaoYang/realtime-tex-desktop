// What the file tree says of a file beside its name: edits not saved, its state in Git, errors
// LaTeX found in it, and which file LaTeX starts from. A folder has the marks of what is in it.
use super::file_ops::is_in;
use super::files_panel::{join, parent};
use super::git_review::git;
use super::*;
use std::collections::{HashMap, HashSet};

/// A file in Git, the more pressing the higher.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Git {
    New,
    Changed,
    Conflict,
}

/// The files Git has something to say of, and the folders they are in.
#[derive(Default, PartialEq, Debug)]
pub(super) struct GitMarks {
    of: HashMap<String, Git>,
    /// Folders that are new with all in them: Git names the folder only.
    new: HashSet<String>,
}

impl GitMarks {
    pub fn get(&self, rel: &str) -> Option<Git> {
        let new = || {
            let mut up = rel;
            while !up.is_empty() && !self.new.contains(up) {
                up = parent(up);
            }
            // ("" is the project's own folder)
            self.new.contains(up).then_some(Git::New)
        };
        self.of.get(rel).copied().or_else(new)
    }

    fn put(&mut self, rel: &str, git: Git) {
        let mut up = rel;
        while !up.is_empty() {
            let now = self.of.entry(up.to_string()).or_insert(git);
            *now = git.max(*now);
            up = parent(up);
        }
    }
}

/// The marks in the output of `git status --porcelain -z`; `prefix` is the project's folder in the
/// repository, which its paths begin with.
fn parse(status: &str, prefix: &str) -> GitMarks {
    let mut marks = GitMarks::default();
    let mut entries = status.split('\0');
    while let Some(entry) = entries.next() {
        let (Some(code), Some(path)) = (entry.get(..2), entry.get(3..)) else {
            continue;
        };
        if code.starts_with(['R', 'C']) {
            // the name it had comes after
            entries.next();
        }
        let Some(rel) = path.strip_prefix(prefix) else {
            continue;
        };
        let git = match code {
            "??" => Git::New,
            "DD" | "AA" => Git::Conflict,
            c if c.contains('U') => Git::Conflict,
            c if c.starts_with('A') => Git::New,
            _ => Git::Changed,
        };
        let name = rel.trim_end_matches('/');
        // (a folder; without a name, the project's own)
        if name.len() < rel.len() || rel.is_empty() {
            marks.new.insert(name.to_string());
        }
        marks.put(name, git);
    }
    marks
}

/// What Git says of the project at `root`; none when it is in no repository, or there is no Git.
pub(super) fn git_marks(root: &Path) -> Option<GitMarks> {
    let prefix = git(root, &["rev-parse", "--show-prefix"]).ok()?;
    // (it must not take the lock that a commit in the terminal wants)
    let status = [
        "--no-optional-locks",
        "status",
        "--porcelain=v1",
        "-z",
        "--",
        ".",
    ];
    Some(parse(
        &git(root, &status).ok()?,
        prefix.trim_end_matches('\n'),
    ))
}

/// What the open documents say of the project's files.
#[derive(Default)]
pub(super) struct OpenMarks {
    unsaved: Vec<String>,
    errors: Vec<(String, usize)>,
}

/// What stands beside a file's name.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub(super) struct Marks {
    pub main: bool,
    pub unsaved: bool,
    pub errors: usize,
    pub git: Option<Git>,
}

impl Marks {
    /// The marks in words, for the tooltip and VoiceOver.
    pub fn words(&self, folder: bool) -> Vec<String> {
        let mut words = vec![];
        if self.main {
            words.push("Main file".to_string());
        }
        if self.unsaved {
            words.push("Unsaved edits".into());
        }
        if self.errors > 0 {
            words.push(count(self.errors, "LaTeX error", "LaTeX errors"));
        }
        words.extend(self.git.map(|git| {
            match (git, folder) {
                (Git::Conflict, _) => "Git conflict",
                (Git::Changed, true) => "Changes since the last commit",
                (Git::Changed, false) => "Changed since the last commit",
                (Git::New, true) => "New files, not in Git yet",
                (Git::New, false) => "New, not in Git yet",
            }
            .into()
        }));
        words
    }

    /// The marks at the end of the row, each with a shape of its own, and how wide they are.
    pub fn draw(&self, cx: &App) -> (Vec<AnyElement>, f32) {
        let theme = cx.theme();
        let icon = |path: &'static str, color: Hsla| {
            let icon = Icon::default().path(path).size(px(12.0)).text_color(color);
            div().flex_none().child(icon).into_any_element()
        };
        let mut marks = vec![];
        let mut width = 0.0;
        if self.errors > 0 {
            marks.push(icon("icons/circle-x.svg", theme.danger));
            width += 12.0;
        }
        if let Some(git) = self.git {
            marks.push(match git {
                Git::Conflict => icon("icons/git-merge-conflict.svg", theme.warning),
                Git::Changed => icon("icons/pencil.svg", theme.muted_foreground),
                Git::New => icon("icons/plus.svg", theme.success),
            });
            width += 12.0;
        }
        if self.unsaved {
            let dot = div().size(px(7.0)).rounded_full();
            marks.push(
                dot.flex_none()
                    .mx(px(2.5))
                    .bg(theme.sidebar_foreground)
                    .into_any_element(),
            );
            width += 12.0;
        }
        (marks.into_iter().collect(), width)
    }
}

/// The path in the project that LaTeX means by `file`, run in the folder `dir` of it.
fn named(root: &Path, dir: &str, file: &str) -> Option<String> {
    let file = match Path::new(file).strip_prefix(root) {
        Ok(rel) => return Some(crate::ui::slashed(rel)),
        Err(_) => file.trim_start_matches("./"),
    };
    (!file.starts_with('/')).then(|| join(dir, file))
}

impl Workspace {
    pub(super) fn open_marks(&self, cx: &App) -> OpenMarks {
        let dir = self.files.main.as_deref().map_or("", parent);
        // (a chapter is typeset with its document: both tabs have the same errors)
        let mut seen = HashSet::new();
        let mut errors: Vec<(String, usize)> = vec![];
        for doc in &self.tabs {
            let doc = doc.read(cx);
            for p in doc.problems.iter().filter(|p| p.severity == "error") {
                let file = match &p.file {
                    Some(file) => named(&self.root, dir, file),
                    None => Some(doc.path.clone()),
                };
                let Some(file) = file else { continue };
                if !seen.insert((file.clone(), p.line, &p.message)) {
                    continue;
                }
                match errors.iter_mut().find(|e| e.0 == file) {
                    Some(e) => e.1 += 1,
                    None => errors.push((file, 1)),
                }
            }
        }
        OpenMarks {
            unsaved: self.unsaved(cx),
            errors,
        }
    }

    pub(super) fn marks_of(&self, rel: &str, open: &OpenMarks) -> Marks {
        Marks {
            main: self.files.main.as_deref() == Some(rel),
            unsaved: open.unsaved.iter().any(|p| is_in(p, rel)),
            errors: open
                .errors
                .iter()
                .filter(|(p, _)| is_in(p, rel))
                .map(|e| e.1)
                .sum(),
            git: self.files.git.get(rel),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Git, Marks, git_marks, named, parse};
    use std::path::Path;

    #[test]
    fn git_marks_go_up_to_the_folders() {
        let status = " M paper/a.tex\0R  paper/new name.tex\0paper/old.tex\0UU paper/refs.bib\0?? paper/figs/raw/\0A  paper/figs/b.png\0 M other/x.tex\0";
        let marks = parse(status, "paper/");
        let of = |rel| marks.get(rel);
        assert_eq!(of("a.tex"), Some(Git::Changed));
        assert_eq!(of("new name.tex"), Some(Git::Changed));
        assert_eq!(
            (of("old.tex"), of("x.tex"), of("other")),
            (None, None, None)
        );
        assert_eq!(of("refs.bib"), Some(Git::Conflict));
        // a new folder: named alone, all in it is new
        assert_eq!(
            (of("figs/raw"), of("figs/raw/deep/c.png")),
            (Some(Git::New), Some(Git::New))
        );
        assert_eq!((of("figs"), of("figs/old.png")), (Some(Git::New), None));
        let mut worst = parse(" M d/a\0UU d/b\0?? d/c\0", "");
        assert_eq!(worst.get("d"), Some(Git::Conflict));
        worst.put("d/e", Git::New);
        assert_eq!(worst.get("d"), Some(Git::Conflict));
    }

    #[test]
    fn git_is_asked_from_the_projects_folder() {
        let dir = std::env::temp_dir().join(format!("rtd-marks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("paper")).unwrap();
        std::fs::write(dir.join("paper/ä b.tex"), "x").unwrap();
        assert_eq!(git_marks(&dir), None, "no repository");
        let init = std::process::Command::new("git")
            .arg("init")
            .current_dir(&dir)
            .output();
        if init.is_ok_and(|o| o.status.success()) {
            let marks = git_marks(&dir.join("paper")).unwrap();
            assert_eq!(marks.get("ä b.tex"), Some(Git::New));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn latex_names_files_from_the_main_ones_folder() {
        let root = Path::new("/p");
        let of = |dir, file| named(root, dir, file);
        assert_eq!(
            of("", "./chapters/a.tex").as_deref(),
            Some("chapters/a.tex")
        );
        assert_eq!(of("paper", "a.tex").as_deref(), Some("paper/a.tex"));
        assert_eq!(of("paper", "/p/x/a.tex").as_deref(), Some("x/a.tex"));
        assert_eq!(of("", "/usr/share/x.sty"), None);
    }

    #[test]
    fn marks_are_said_in_words() {
        let marks = Marks {
            main: true,
            unsaved: true,
            errors: 2,
            git: Some(Git::Changed),
        };
        assert_eq!(
            marks.words(false),
            [
                "Main file",
                "Unsaved edits",
                "2 LaTeX errors",
                "Changed since the last commit"
            ]
        );
        assert!(Marks::default().words(true).is_empty());
    }

    /// A file with edits that are not saved is marked, and the folder it is in; so is the main one.
    #[gpui_kit::test]
    fn open_files_are_marked_with_their_folders(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::{project, untouched};
        let files: [(&str, &[u8]); 2] = [
            ("chapters/a.txt", b"words"),
            ("main.tex", b"\\documentclass{article}"),
        ];
        let dir = project("marks-open", &files);
        let (ws, cx) = untouched(&dir, Some("chapters/a.txt"), cx);
        let marks = |rel: &str, cx: &mut gpui_kit::VisualTestContext| {
            cx.read(|cx| {
                let ws = ws.read(cx);
                ws.marks_of(rel, &ws.open_marks(cx))
            })
        };
        assert!(!marks("chapters", cx).unsaved && marks("main.tex", cx).main);
        ws.update(cx, |ws, cx| {
            let doc = ws.doc().unwrap().clone();
            doc.update(cx, |d, cx| d.type_at_start("more ", cx));
        });
        assert!(marks("chapters", cx).unsaved && marks("chapters/a.txt", cx).unsaved);
        assert!(!marks("main.tex", cx).unsaved);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
