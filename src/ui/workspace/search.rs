// Search Project (⌘⇧F): the printed text of every TeX file of the project searched, the matches
// listed by file in the project panel's place; one chosen opens its file with the match selected.
use super::*;
use crate::document::search::{Hit, Index, search};
use crate::ui::editor::read_text;
use settings::AppSettings;
use std::collections::HashSet;
use std::time::Duration;

/// The most matches listed.
const MOST: usize = 500;
/// The most of a folder's entries looked at (a project panel can be opened on any folder).
const MOST_ENTRIES: usize = 50_000;
/// How long typing pauses before the search is made.
const AFTER_TYPING: Duration = Duration::from_millis(150);

/// What a search found.
#[derive(Default)]
pub(super) struct Found {
    /// The files with matches, in the project panel's order, with the matches listed.
    pub files: Vec<(String, Vec<Hit>)>,
    /// How many matches there are, listed or not.
    pub total: usize,
    /// How many files could not be read.
    pub unreadable: usize,
    /// Whether the folder had too many entries to look through them all.
    pub stopped: bool,
}

pub(super) struct ProjectSearch {
    query: Entity<TextField>,
    found: Found,
    /// The query and match case `found` answers.
    asked: (String, bool),
    searching: bool,
    folded: HashSet<String>,
    scroll: ScrollHandle,
    task: Task<()>,
    _sub: Subscription,
}

fn is_tex(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("tex") || e.eq_ignore_ascii_case("ltx"))
}

/// The project's TeX files, in the project panel's order: what it hides and build folders left
/// out; and whether there were too many entries to look through them all.
pub(super) fn tex_files(root: &Path, s: &AppSettings) -> (Vec<String>, bool) {
    project_files(root, s, is_tex)
}

pub(super) fn project_files(
    root: &Path,
    s: &AppSettings,
    accept: fn(&str) -> bool,
) -> (Vec<String>, bool) {
    let (mut out, mut seen) = (vec![], 0);
    walk(root, root, s, &mut vec![], &mut seen, &mut out, accept);
    (out, seen > MOST_ENTRIES)
}

/// `inside` are the folders `dir` is in, for links that lead back; `seen` counts the entries.
fn walk(
    root: &Path,
    dir: &Path,
    s: &AppSettings,
    inside: &mut Vec<PathBuf>,
    seen: &mut usize,
    out: &mut Vec<String>,
    accept: fn(&str) -> bool,
) {
    let Ok(real) = dir.canonicalize() else {
        return;
    };
    if inside.contains(&real) {
        return;
    }
    inside.push(real);
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.path(), e.file_name().to_string_lossy().to_string()))
        .map(|(path, name)| (path.is_dir(), name, path))
        .collect();
    entries.sort_by(|a, b| files_panel::in_order((a.0, &a.1), (b.0, &b.1)));
    for (folder, name, path) in entries {
        *seen += 1;
        if *seen > MOST_ENTRIES {
            break;
        }
        if files::hidden(&name, s) || ["target", "node_modules"].contains(&name.as_str()) {
            continue;
        }
        if folder {
            walk(root, &path, s, inside, seen, out, accept);
        } else if path.is_file() && accept(&name) {
            out.push(crate::ui::slashed(path.strip_prefix(root).unwrap_or(&path)));
        }
    }
    inside.pop();
}

/// `query` searched in `files` of the project at `root`. `open` has the files open in tabs and
/// their text, which is searched instead of the disk's (also for one no longer there).
#[cfg(test)]
pub(super) fn search_files(
    root: &Path,
    files: &[String],
    open: &[(String, String)],
    query: &str,
    case: bool,
) -> Found {
    indexed_search(root, files, open, query, case, &mut Index::default())
}
fn indexed_search(
    root: &Path,
    files: &[String],
    open: &[(String, String)],
    query: &str,
    case: bool,
    index: &mut Index,
) -> Found {
    let mut found = Found::default();
    let only_open = open
        .iter()
        .map(|o| &o.0)
        .filter(|p| is_tex(p) && !files.contains(p));
    for path in files.iter().chain(only_open) {
        let disk;
        let text = match open.iter().find(|o| o.0 == *path) {
            Some(o) => &o.1,
            // read as a tab would, so the matches' places are the same there
            None => match read_text(&root.join(path), path.ends_with(".tex")) {
                Ok((text, _)) => {
                    disk = text;
                    &disk
                }
                Err(_) => {
                    found.unreadable += 1;
                    continue;
                }
            },
        };
        let mut hits = index.search(text, query, case);
        let room = MOST.saturating_sub(found.total);
        found.total += hits.len();
        hits.truncate(room);
        if !hits.is_empty() {
            found.files.push((path.clone(), hits));
        }
    }
    found
}

/// What the view says under the query.
fn summary(found: &Found) -> String {
    let mut said = match found.total {
        0 => "No matches".to_string(),
        t if t > MOST => format!("The first {MOST} of {t} matches"),
        t => format!(
            "{} in {}",
            count(t, "match", "matches"),
            count(found.files.len(), "file", "files")
        ),
    };
    if found.unreadable > 0 {
        said += &format!(
            " · {} could not be read",
            count(found.unreadable, "file", "files")
        );
    }
    if found.stopped {
        said += " · the search stopped early: the folder has too many files";
    }
    said
}

impl Workspace {
    /// ⌘⇧F: the search shows in the project panel's place, its query on the selection's text if
    /// any.
    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.doc().and_then(|d| d.read(cx).picked_text());
        // the panel it is in shows, in a narrow window too
        self.sidebar = true;
        if !self.fit.left {
            self.fit.left_anyway = true;
        }
        if self.search.is_none() {
            let query = cx.new(|cx| TextField::new(window, cx).placeholder("Search the project"));
            let sub = cx.subscribe_in(&query, window, |this, _, ev: &FieldEvent, _, cx| {
                if matches!(ev, FieldEvent::Change) {
                    this.run_search(cx);
                }
            });
            self.search = Some(ProjectSearch {
                query,
                found: Default::default(),
                asked: Default::default(),
                searching: false,
                folded: Default::default(),
                scroll: ScrollHandle::new(),
                task: Task::ready(()),
                _sub: sub,
            });
        }
        if let Some(p) = &self.search {
            if let Some(t) = picked {
                p.query.update(cx, |s, cx| s.set_text(t, cx));
            }
            crate::ui::controls::focus(&p.query, window, cx);
        }
        self.run_search(cx);
        cx.notify();
    }

    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search = None;
        if let Some(d) = self.doc().cloned() {
            d.update(cx, |d, cx| d.take_focus(window, cx));
        }
        cx.notify();
    }

    /// Search again for the query as it is, once typing pauses; an earlier search still being
    /// made is dropped.
    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.search else { return };
        let query = p.query.read(cx).text().to_string();
        let settings = AppSettings::get(cx).clone();
        let case = settings.find_match_case;
        let open: Vec<(String, String)> = self
            .tabs
            .iter()
            .filter_map(|d| d.read(cx).open_text())
            .collect();
        let root = self.root.clone();
        let index = self.project_index.clone();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AFTER_TYPING).await;
            let asked = (query.clone(), case);
            let found = cx
                .background_executor()
                .spawn(async move {
                    if query.trim().is_empty() {
                        return Found::default();
                    }
                    let (files, stopped) = tex_files(&root, &settings);
                    Found {
                        stopped,
                        ..indexed_search(
                            &root,
                            &files,
                            &open,
                            &query,
                            case,
                            &mut index.lock().unwrap_or_else(|e| e.into_inner()),
                        )
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(p) = this.search.as_mut() {
                    p.found = found;
                    p.asked = asked;
                    p.searching = false;
                    cx.notify();
                }
            });
        });
        if let Some(p) = self.search.as_mut() {
            p.task = task;
            p.searching = true;
        }
        cx.notify();
    }

    /// Open the file of `hit` with the match selected. The text may have changed since the
    /// search: the match nearest to where it was is taken.
    pub(super) fn open_hit(
        &mut self,
        path: String,
        hit: Hit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((query, case)) = self.search.as_ref().map(|p| p.asked.clone()) else {
            return;
        };
        self.remember(cx);
        self.open(path.clone(), window, cx);
        let Some(doc) = self.doc().filter(|d| d.read(cx).path == path).cloned() else {
            return;
        };
        let src = &doc.read(cx).source;
        let hits = match self.project_index.try_lock() {
            Ok(mut index) => index.search(src, &query, case),
            // a search under way has it, for as long as it reads the project
            Err(_) => search(src, &query, case),
        };
        let now = hits
            .into_iter()
            .min_by_key(|h| h.range.start.abs_diff(hit.range.start));
        match now {
            Some(h) => doc.update(cx, |d, cx| d.show_match(h.range, window, cx)),
            None => {
                self.status = format!("“{query}” is no longer in {path}");
                cx.notify();
            }
        }
    }

    pub(super) fn render_search(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.search.as_ref()?;
        let theme = cx.theme().clone();
        let case = AppSettings::get(cx).find_match_case;
        let tool = |id: &'static str, icon: &'static str, tip: &'static str| {
            Button::new(id)
                .icon(Icon::default().path(icon))
                .ghost()
                .xsmall()
                .tip(tip)
                .debug_selector(move || id.into())
        };
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .h_8()
            .pl_2p5()
            .pr_1p5()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.muted_foreground)
            .child("Search Project")
            .child(
                tool("search-close", "icons/x.svg", "Close (Esc)")
                    .aside()
                    .on_click(cx.listener(|this, _, w, cx| this.close_search(w, cx))),
            );
        let query = div()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(small_input(&p.query).aria_label("Search Project")),
            )
            .child(
                tool("search-case", "icons/case-sensitive.svg", "Match case")
                    .selected(case)
                    .on_click(cx.listener(|this, _, _, cx| {
                        AppSettings::set(cx, |s| s.find_match_case = !s.find_match_case);
                        this.run_search(cx);
                    })),
            );
        let said = if p.query.read(cx).text().trim().is_empty() {
            String::new()
        } else if p.searching {
            "Searching…".into()
        } else {
            summary(&p.found)
        };
        let mut rows: Vec<AnyElement> = vec![];
        let mut n = 0;
        for (path, hits) in &p.found.files {
            let folded = p.folded.contains(path);
            let of = path.clone();
            let id = ElementId::Name(format!("search-file {path}").into());
            rows.push(
                tab::pressable(
                    id.clone(),
                    path.clone(),
                    div()
                        .id(id)
                        .role(Role::Button)
                        .aria_expanded(!folded)
                        .flex()
                        .items_center()
                        .gap_1()
                        .h(px(24.0))
                        .px_1p5()
                        .rounded_lg()
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.sidebar_accent))
                        .child(
                            Icon::default()
                                .path(if folded {
                                    "icons/chevron-right.svg"
                                } else {
                                    "icons/chevron-down.svg"
                                })
                                .size_3(),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(path.clone()))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(hits.len().to_string()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(p) = this.search.as_mut()
                                && !p.folded.remove(&of)
                            {
                                p.folded.insert(of.clone());
                            }
                            cx.notify();
                        })),
                )
                .into_any_element(),
            );
            if folded {
                n += hits.len();
                continue;
            }
            for hit in hits {
                let (of, to) = (path.clone(), hit.clone());
                let id = n;
                n += 1;
                let name = format!(
                    "Line {}: {}{}{}",
                    hit.line, hit.before, hit.found, hit.after
                );
                rows.push(
                    tab::pressable(
                        ("search-hit", id),
                        name,
                        div()
                            .id(("search-hit", id))
                            .role(Role::Button)
                            .debug_selector(move || format!("search-hit-{id}"))
                            .flex()
                            .items_center()
                            .gap_2()
                            .h(px(24.0))
                            .pl_6()
                            .pr_1p5()
                            .rounded_lg()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.sidebar_accent))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(hit.line.to_string()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(hit.before.clone())
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
                                            .bg(theme.selection)
                                            .child(hit.found.clone()),
                                    )
                                    .child(hit.after.clone()),
                            )
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.open_hit(of.clone(), to.clone(), w, cx)
                            })),
                    )
                    .into_any_element(),
                );
            }
        }
        Some(
            div()
                .size_full()
                .flex()
                .flex_col()
                .gap_1()
                .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, w, cx| {
                    if ev.keystroke.key == "escape" {
                        this.close_search(w, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(header)
                .child(query)
                .child(
                    div()
                        .px_2p5()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(said),
                )
                .child(
                    div()
                        .id("search-results")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&p.scroll)
                        .reveals_in(&p.scroll)
                        .tools("results", 1)
                        .px_1()
                        .text_sm()
                        .children(rows),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::{MOST, Workspace, search_files, settings::AppSettings, summary, tex_files};
    use crate::ui::keymap::platform_key;
    use gpui_kit::component::Root;
    use gpui_kit::{AppContext, TestAppContext, VisualTestContext, Window, px, size};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// Where `project` puts the files of `name`.
    pub(in crate::ui::workspace) fn project_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rtd-search-{name}-{}", std::process::id()))
    }

    /// A folder of its own with `files` in it.
    pub(in crate::ui::workspace) fn project(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let dir = project_dir(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (path, text) in files {
            let at = dir.join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        dir
    }

    #[test]
    fn the_tex_files_of_a_project_are_listed_as_the_panel_orders_them() {
        let dir = project(
            "list",
            &[
                ("main.tex", b""),
                ("a.LTX", b""),
                ("refs.bib", b""),
                ("parts/two.tex", b""),
                ("parts/one.tex", b""),
                (".git/x.tex", b""),
                ("target/x.tex", b""),
                ("node_modules/x.tex", b""),
            ],
        );
        // a link back to the project does not go round and round
        #[cfg(unix)]
        std::os::unix::fs::symlink(&dir, dir.join("parts/again")).unwrap();
        let (files, stopped) = tex_files(&dir, &AppSettings::default());
        assert_eq!(
            files,
            ["parts/one.tex", "parts/two.tex", "a.LTX", "main.tex"]
        );
        assert!(!stopped);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_text_is_what_is_searched_and_places_fit_what_a_tab_opens() {
        let dir = project(
            "open",
            &[
                ("a.tex", b"old words\n"),
                ("b.tex", b"\xef\xbb\xbfone\r\n\r\nthe word\r\n"),
                ("c.tex", b"\xff\xfeword"),
            ],
        );
        let files = ["a.tex", "b.tex", "c.tex"].map(String::from);
        let open = [
            ("a.tex".to_string(), "typed word\n".to_string()),
            ("gone.tex".to_string(), "a word kept open\n".to_string()),
        ];
        let found = search_files(&dir, &files, &open, "word", false);
        let names: Vec<&str> = found.files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["a.tex", "b.tex", "gone.tex"]);
        assert_eq!((found.total, found.unreadable), (3, 1));
        assert_eq!(
            summary(&found),
            "3 matches in 3 files · 1 file could not be read"
        );
        // a Windows file with a mark at its start: as a tab reads it
        let (text, _) = crate::ui::editor::read_text(&dir.join("b.tex"), true).unwrap();
        let hit = &found.files[1].1[0];
        assert_eq!((&text[hit.range.clone()], hit.line), ("word", 3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_so_many_matches_are_listed() {
        let many = "word ".repeat(MOST - 1);
        let dir = project(
            "many",
            &[
                ("a.tex", many.as_bytes()),
                ("b.tex", b"word word word"),
                ("c.tex", b"word"),
            ],
        );
        let files = ["a.tex", "b.tex", "c.tex"].map(String::from);
        let found = search_files(&dir, &files, &[], "word", false);
        let listed: Vec<usize> = found.files.iter().map(|f| f.1.len()).collect();
        assert_eq!(listed, [MOST - 1, 1]);
        assert_eq!(found.total, MOST + 3);
        assert_eq!(summary(&found), "The first 500 of 503 matches");
        // a folder too big to look through all of says so
        let found = super::Found {
            stopped: true,
            ..found
        };
        assert_eq!(
            summary(&found),
            "The first 500 of 503 matches · the search stopped early: the folder has too many files"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A window with no file open and no rtex, on a project whose a.tex is `tex`, and the matches
    /// of “needle” in it.
    fn found<'a>(
        name: &str,
        tex: &str,
        cx: &'a mut TestAppContext,
    ) -> (
        PathBuf,
        gpui_kit::Entity<Workspace>,
        Vec<super::Hit>,
        &'a mut VisualTestContext,
    ) {
        let dir = project(name, &[("a.tex", tex.as_bytes())]);
        crate::engine::configure("/nonexistent/rtex", "");
        let (ws, cx) = untouched(&dir, None, cx);
        ws.update_in(cx, |ws, window, cx| {
            ws.open_search(window, cx);
            let query = ws.search.as_ref().unwrap().query.clone();
            query.update(cx, |q, cx| q.set_text("needle", cx));
            ws.run_search(cx);
        });
        cx.executor().advance_clock(super::AFTER_TYPING * 2);
        cx.run_until_parked();
        let hits = cx.read(|cx| {
            ws.read(cx).search.as_ref().unwrap().found.files[0]
                .1
                .clone()
        });
        (dir, ws, hits, cx)
    }

    #[gpui_kit::test]
    fn a_result_is_opened_without_reading_its_file_through_again(cx: &mut TestAppContext) {
        use crate::document::search::READ;
        let tex = "Words.\n\nThe needle here.\n\nMore words.\n\nAnd a needle there.\n";
        let (dir, ws, hits, cx) = found("result", tex, cx);
        assert_eq!(hits.len(), 2);
        let mut click = |hit: &super::Hit| {
            let before = READ.get();
            ws.update_in(cx, |ws, window, cx| {
                ws.open_hit("a.tex".into(), hit.clone(), window, cx);
                let doc = ws.doc().unwrap().read(cx);
                assert_eq!(doc.path, "a.tex");
                assert_eq!(doc.picked_text().as_deref(), Some("needle"));
                assert_eq!(doc.caret_offset(), Some(hit.range.end));
            });
            READ.get() - before
        };
        assert_eq!([click(&hits[0]), click(&hits[1])], [0, 0]);
        // one is opened all the same while a search has the index, and the file read for it
        let index = cx.read(|cx| ws.read(cx).project_index.clone());
        let _busy = index.lock().unwrap();
        let hit = hits[0].clone();
        let before = READ.get();
        ws.update_in(cx, |ws, window, cx| {
            ws.open_hit("a.tex".into(), hit, window, cx);
            let doc = ws.doc().unwrap().read(cx);
            assert_eq!(doc.caret_offset(), Some(hits[0].range.end));
        });
        assert!(READ.get() > before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The text changed since the search: what is selected, and typed over next, is the match the
    /// result is of; with none left nothing is.
    #[gpui_kit::test]
    fn a_result_goes_to_the_match_nearest_to_where_it_was(cx: &mut TestAppContext) {
        let (dir, ws, hits, cx) = found("stale", "needle and needle\n", cx);
        ws.update_in(cx, |ws, window, cx| ws.open("a.tex".into(), window, cx));
        let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
        let click = |hit: &super::Hit, cx: &mut VisualTestContext| {
            ws.update_in(cx, |ws, window, cx| {
                ws.open_hit("a.tex".into(), hit.clone(), window, cx)
            });
            cx.read(|cx| (doc.read(cx).caret_offset(), doc.read(cx).picked_text()))
        };
        doc.update(cx, |d, cx| d.type_at_start("The ", cx));
        for (hit, before) in hits.iter().zip(["The needle", "The needle and needle"]) {
            let picked = (Some(before.len()), Some("needle".to_string()));
            assert_eq!(click(hit, cx), picked);
        }
        doc.update_in(cx, |d, window, cx| {
            d.review_edit(&d.source.clone(), "The pin and pin\n", window, cx)
        });
        assert_eq!(click(&hits[1], cx).1, None);
        let status = cx.read(|cx| ws.read(cx).status.clone());
        assert_eq!(status, "“needle” is no longer in a.tex");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A window as the app opens one, on `dir`, with the app's shortcuts; nothing clicked in it.
    pub(in crate::ui::workspace) fn untouched<'a>(
        dir: &std::path::Path,
        main: Option<&str>,
        cx: &'a mut TestAppContext,
    ) -> (gpui_kit::Entity<Workspace>, &'a mut VisualTestContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
            crate::ui::bind_keys(cx);
            crate::ui::keymap::bind_all(cx);
        });
        let mut made = None;
        let (_, cx) = cx.add_window_view(|window: &mut Window, cx| {
            let ws = cx.new(|cx| Workspace::new(dir.into(), main.map(String::from), window, cx));
            made = Some(ws.clone());
            Root::new(ws, window, cx)
        });
        cx.simulate_resize(size(px(1460.0), px(900.0)));
        cx.run_until_parked();
        (made.unwrap(), cx)
    }

    /// ⌘⇧F opens the search and Escape closes it again.
    fn search_answers(ws: &gpui_kit::Entity<Workspace>, cx: &mut VisualTestContext, when: &str) {
        cx.simulate_keystrokes(&platform_key("cmd-shift-f"));
        cx.run_until_parked();
        assert!(cx.read(|cx| ws.read(cx).search.is_some()), "⌘⇧F {when}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.read(|cx| ws.read(cx).search.is_none()), "Escape {when}");
    }

    #[gpui_kit::test]
    fn shortcuts_work_in_a_window_nothing_was_clicked_in(cx: &mut TestAppContext) {
        let dir = project("keys", &[("a.txt", b"words\n"), ("b.txt", b"more\n")]);
        image::RgbaImage::new(4, 4).save(dir.join("c.png")).unwrap();
        let (ws, cx) = untouched(&dir, None, cx);
        search_answers(&ws, cx, "with no file open");
        for file in ["a.txt", "b.txt"] {
            ws.update_in(cx, |ws, window, cx| ws.open(file.into(), window, cx));
            cx.run_until_parked();
        }
        search_answers(&ws, cx, "on a file just opened");
        ws.update_in(cx, |ws, _, cx| ws.activate(0, cx));
        cx.run_until_parked();
        search_answers(&ws, cx, "on the other tab");
        ws.update_in(cx, |ws, window, cx| ws.open("c.png".into(), window, cx));
        cx.run_until_parked();
        search_answers(&ws, cx, "with a picture in view");
        for _ in 0..3 {
            ws.update_in(cx, |ws, window, cx| ws.close(0, window, cx));
            cx.run_until_parked();
        }
        search_answers(&ws, cx, "with every tab closed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn shortcuts_work_when_the_window_opens_on_a_file(cx: &mut TestAppContext) {
        let dir = project("keys-main", &[("a.txt", b"words\n")]);
        let (ws, cx) = untouched(&dir, Some("a.txt"), cx);
        search_answers(&ws, cx, "in a window just opened");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ⌘F on the pages of a window nothing was clicked in, and after tabs change.
    #[gpui_kit::test]
    fn find_works_on_pages_nothing_was_clicked_in(cx: &mut TestAppContext) {
        let tex = b"\\documentclass{article}\n\\begin{document}\nWords.\n\\end{document}\n";
        let dir = project("keys-pages", &[("main.tex", tex), ("other.tex", tex)]);
        crate::engine::configure("/nonexistent/rtex", "");
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        let finds = |cx: &mut VisualTestContext, when: &str| {
            cx.simulate_keystrokes(&platform_key("cmd-f"));
            cx.run_until_parked();
            let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
            assert!(cx.read(|cx| doc.read(cx).finding()), "⌘F {when}");
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            assert!(!cx.read(|cx| doc.read(cx).finding()), "Escape {when}");
        };
        finds(cx, "in a window just opened");
        ws.update_in(cx, |ws, window, cx| ws.open("other.tex".into(), window, cx));
        cx.run_until_parked();
        finds(cx, "on a file just opened");
        ws.update_in(cx, |ws, window, cx| ws.close(1, window, cx));
        cx.run_until_parked();
        finds(cx, "after a tab is closed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ⌘⇧F, a query, the match in a file not open yet: its tab opens with the match selected and
    /// in view; Escape closes the search: `cargo test --release a_match_in_another_file -- --ignored
    /// --nocapture`.
    #[gpui_kit::test]
    #[ignore]
    fn a_match_in_another_file_of_the_project_is_opened_and_shown(cx: &mut TestAppContext) {
        let filler: String = (0..90)
            .map(|i| {
                format!("Filler paragraph {i}, with words enough to take a line of the page.\n\n")
            })
            .collect();
        let chapter = format!("{filler}Here is the needle.\n");
        let dir = project(
            "e2e",
            &[
                (
                    "main.tex",
                    b"\\documentclass{article}\n\\begin{document}\n\\input{chapter}\n\\end{document}\n",
                ),
                ("chapter.tex", chapter.as_bytes()),
            ],
        );
        cx.executor().allow_parking();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
            crate::ui::keymap::bind_all(cx);
        });
        crate::engine::configure("", "/Library/TeX/texbin");
        // (in a Root, as the app's windows are: its inputs ask for one)
        let mut made = None;
        let (_, cx) = cx.add_window_view(|window: &mut Window, cx| {
            let ws = cx.new(|cx| Workspace::new(dir.clone(), Some("main.tex".into()), window, cx));
            made = Some(ws.clone());
            Root::new(ws, window, cx)
        });
        let ws = made.unwrap();
        cx.simulate_resize(size(px(1460.0), px(900.0)));
        cx.run_until_parked();
        // with the pages in hand
        ws.update_in(cx, |ws, window, cx| {
            let d = ws.doc().unwrap().clone();
            d.update(cx, |d, cx| d.take_focus(window, cx));
        });
        cx.run_until_parked();
        cx.simulate_keystrokes(&platform_key("cmd-shift-f"));
        cx.run_until_parked();
        assert!(cx.read(|cx| ws.read(cx).search.is_some()), "⌘⇧F opens it");
        cx.simulate_input("needle");
        until(cx, "the search", |cx| {
            cx.executor().advance_clock(super::AFTER_TYPING);
            cx.read(|cx| ws.read(cx).search.as_ref().is_some_and(|p| !p.searching))
        });
        let (path, hit) = cx.read(|cx| {
            let found = &ws.read(cx).search.as_ref().unwrap().found;
            assert_eq!((found.total, found.files.len()), (1, 1));
            (found.files[0].0.clone(), found.files[0].1[0].clone())
        });
        assert_eq!((path.as_str(), hit.line), ("chapter.tex", 181));
        ws.update_in(cx, |ws, window, cx| {
            ws.open_hit(path.clone(), hit.clone(), window, cx)
        });
        until(cx, "the match in view", |cx| {
            cx.read(|cx| {
                let d = ws.read(cx).doc().unwrap().read(cx);
                d.path == "chapter.tex" && d.shown_selection() == Some(("needle".into(), true))
            })
        });
        // the keys go to the pages: typing takes the match's place
        cx.simulate_input("pin");
        cx.run_until_parked();
        ws.update_in(cx, |ws, window, cx| ws.open_hit(path, hit, window, cx));
        let status = cx.read(|cx| ws.read(cx).status.clone());
        assert_eq!(status, "“needle” is no longer in chapter.tex");
        // Escape in the search closes it
        cx.simulate_keystrokes(&platform_key("cmd-shift-f"));
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.read(|cx| ws.read(cx).search.is_none()));
        crate::engine::stop_all();
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn until(
        cx: &mut VisualTestContext,
        what: &str,
        mut done: impl FnMut(&mut VisualTestContext) -> bool,
    ) {
        let end = Instant::now() + Duration::from_secs(180);
        loop {
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            assert!(Instant::now() < end, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}
