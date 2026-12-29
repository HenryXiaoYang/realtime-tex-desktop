// Window-local navigation history and command recency. Bookmarks survive a restart
// and stay outside the project, including when the project is read-only.
use super::insert_tab::{MatchMode, OnPick, PickItem};
use super::*;
use crate::ui::keymap;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Place {
    file: String,
    page: u32,
    offset: Option<usize>,
    context: String,
}

impl Place {
    fn resolve(&self, text: &str) -> Option<usize> {
        let at = self.offset?;
        let near = if self.context.is_empty() {
            None
        } else {
            text.match_indices(&self.context)
                .map(|(i, _)| i)
                .min_by_key(|i| i.abs_diff(at))
        };
        Some(near.unwrap_or_else(|| text.floor_char_boundary(at.min(text.len()))))
    }
}

#[derive(Default)]
pub(super) struct Navigation {
    back: Vec<Place>,
    forward: Vec<Place>,
    recent: Vec<String>,
}

pub(super) fn row(group: &str, title: String, detail: String, value: String) -> PickItem {
    PickItem {
        group: group.to_owned().into(),
        title: title.into(),
        detail: detail.into(),
        also: String::new(),
        value,
    }
}

// Prefer contiguous matches, then subsequences with small gaps. Stable ties keep recency.
pub(super) fn score(text: &str, q: &str) -> Option<usize> {
    if q.is_empty() {
        return Some(0);
    }
    let text = text.to_lowercase();
    if let Some(i) = text.find(q) {
        return Some(i.min(999));
    }
    let mut end = 0;
    for c in q.chars().filter(|c| !c.is_whitespace()) {
        end += text[end..].find(c)? + c.len_utf8();
    }
    Some(1000 + end)
}

impl Workspace {
    // Dispatch once the picker closes and focus has returned to the editor. In
    // particular, the selected command may itself open another dialog.
    pub(super) fn chosen(
        cx: &Context<Self>,
        f: impl Fn(&mut Self, &str, &mut Window, &mut Context<Self>) + 'static,
    ) -> OnPick {
        let weak = cx.entity().downgrade();
        let f = Rc::new(f);
        Rc::new(move |v, w, cx| {
            let (ws, v, f) = (weak.clone(), v.to_string(), f.clone());
            w.defer(cx, move |w, cx| {
                let _ = ws.update(cx, |this, cx| f(this, &v, w, cx));
            });
        })
    }

    pub(super) fn commands(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let available: std::collections::HashSet<_> = w
            .available_actions(cx)
            .iter()
            .map(|a| a.as_any().type_id())
            .collect();
        let mut items = keymap::commands()
            .into_iter()
            .filter(|c| {
                c.id != "commands"
                    && (keymap::anywhere(c) || self.visual(cx))
                    && available.contains(&(c.action)().as_any().type_id())
            })
            .map(|c| {
                let key = keymap::key_of(&c, cx);
                let shortcut = if key.is_empty() {
                    String::new()
                } else {
                    keymap::display(&key)
                };
                row(c.group, c.label.into(), shortcut, c.id.into())
            })
            .collect::<Vec<_>>();
        type Command = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);
        let extras: [(&str, Command); 12] = [
            ("Project Engine", Self::engine_settings),
            ("Offline Packages", Self::dependencies),
            ("Profile Packages", Self::profile_packages),
            ("Replace Across Project", Self::replace_project),
            ("Bibliography", Self::bibliography),
            ("New Bibliography Entry", Self::add_entry),
            ("Import DOI", Self::import_doi),
            ("Rename Label", Self::rename_label),
            ("Go to Equation", Self::equations),
            ("Insert Symbol", Self::symbols),
            ("Custom Commands", Self::macro_manager),
            ("Performance", Self::performance_dialog),
        ];
        if self.visual(cx) {
            items.extend(
                extras.iter().map(|(name, _)| {
                    row("Tools", name.to_string(), String::new(), name.to_string())
                }),
            );
        }
        items.sort_by_key(|i| {
            self.nav
                .recent
                .iter()
                .position(|s| s == &i.value)
                .unwrap_or(usize::MAX)
        });
        let focus = w.focused(cx);
        let pick = Self::chosen(cx, move |this, id, w, cx| {
            if let Some((_, command)) = extras.iter().find(|(name, _)| *name == id) {
                this.nav.recent.retain(|s| s != id);
                this.nav.recent.insert(0, id.into());
                command(this, w, cx);
                return;
            }
            if let Some(c) = keymap::commands().into_iter().find(|c| c.id == id) {
                this.nav.recent.retain(|s| s != id);
                this.nav.recent.insert(0, id.into());
                let action = (c.action)();
                let handle = focus.clone().unwrap_or_else(|| this.focus.clone());
                w.defer(cx, move |w, cx| {
                    handle.focus(w, cx);
                    handle.dispatch_action(action.as_ref(), w, cx);
                });
            }
        });
        Self::show_picker(
            ("Command Palette", "No commands available"),
            MatchMode::Commands {
                recent: items
                    .iter()
                    .take(4)
                    .take_while(|it| self.nav.recent.contains(&it.value))
                    .count(),
            },
            move || items,
            pick,
            w,
            cx,
        )
    }

    pub(super) fn quick_open(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let settings = settings::AppSettings::get(cx).clone();
        let items = move || {
            let (files, stopped) = search::project_files(&root, &settings, files::can_open);
            let group = if stopped {
                "Files · search limit reached"
            } else {
                "Project files"
            };
            files
                .into_iter()
                .map(|p| {
                    let (dir, name) = p.rsplit_once('/').unwrap_or(("", &p));
                    row(group, name.into(), dir.into(), p)
                })
                .collect()
        };
        let pick = Self::chosen(cx, |this, path, w, cx| {
            this.remember(cx);
            this.open(path.into(), w, cx);
            this.take_keys(w, cx);
        });
        Self::show_picker(
            ("Quick Open", "No visible files in this project"),
            MatchMode::Fuzzy,
            items,
            pick,
            w,
            cx,
        )
    }

    pub(super) fn go_page(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let total = self.doc().map_or(0, |d| d.read(cx).status_position().1);
        let items = move || {
            (1..=total)
                .map(|n| row("Pages", format!("Page {n}"), String::new(), n.to_string()))
                .collect()
        };
        let pick = Self::chosen(cx, |this, v, w, cx| {
            if let Ok(n) = v.parse() {
                this.remember(cx);
                this.with_doc(cx, |d, cx| d.visit_page(n, w, cx));
                this.take_keys(w, cx);
            }
        });
        Self::show_picker(
            ("Go to Page", "No typeset pages available"),
            MatchMode::Page,
            items,
            pick,
            w,
            cx,
        )
    }

    fn here(&self, cx: &App) -> Option<Place> {
        let d = self.doc()?.read(cx);
        let (page, offset) = d.location(cx);
        let context = offset
            .and_then(|i| d.source.get(i..))
            .unwrap_or("")
            .chars()
            .take(48)
            .collect();
        Some(Place {
            file: d.path.clone(),
            page,
            offset,
            context,
        })
    }

    pub(super) fn remember(&mut self, cx: &App) {
        if let Some(p) = self.here(cx) {
            self.nav.forward.clear();
            if self.nav.back.last() != Some(&p) {
                self.nav.back.push(p);
                if self.nav.back.len() > 100 {
                    self.nav.back.remove(0);
                }
            }
        }
    }
    fn visit(&mut self, p: &Place, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if Path::new(&p.file)
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
            || (!self.root.join(&p.file).is_file()
                && !self.tabs.iter().any(|d| d.read(cx).path == p.file))
        {
            self.status = "File no longer available".into();
            cx.notify();
            return false;
        }
        self.open(p.file.clone(), w, cx);
        let Some(d) = self.doc().filter(|d| d.read(cx).path == p.file) else {
            return false;
        };
        d.update(cx, |d, cx| {
            if let Some(at) = p.resolve(&d.source) {
                d.visit_offset(at, w, cx)
            } else if p.page > 0 {
                d.visit_page(p.page, w, cx)
            }
        });
        self.take_keys(w, cx);
        true
    }
    fn travel(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let here = self.here(cx);
        while let Some(p) = if back {
            self.nav.back.pop()
        } else {
            self.nav.forward.pop()
        } {
            if Some(&p) != here.as_ref() && self.visit(&p, w, cx) {
                if let Some(old) = here {
                    if back {
                        self.nav.forward.push(old)
                    } else {
                        self.nav.back.push(old)
                    }
                }
                break;
            }
        }
    }

    pub(super) fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.travel(true, w, cx)
    }

    pub(super) fn forward(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.travel(false, w, cx)
    }

    fn marks_file(&self) -> PathBuf {
        let id = Sha256::digest(self.root.as_os_str().as_encoded_bytes());
        let id: String = id.iter().map(|b| format!("{b:02x}")).collect();
        crate::engine::app_dir()
            .join("bookmarks")
            .join(format!("{id}.json"))
    }
    fn marks(&self) -> std::io::Result<Vec<Place>> {
        match std::fs::read(self.marks_file()) {
            Ok(b) => Ok(serde_json::from_slice(&b)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e),
        }
    }
    fn write_marks(&self, marks: &[Place]) -> std::io::Result<()> {
        let path = self.marks_file();
        std::fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(marks)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub(super) fn move_places(&mut self, old: &str, new: &str) {
        self.move_threads(old, new);
        if let Err(e) = crate::ui::editor::history::follow(&self.root, old, new) {
            self.status = format!("Couldn’t move versions · {e}");
        }
        let rename = |p: &mut Place| {
            if let Some(rest) = p
                .file
                .strip_prefix(old)
                .filter(|s| s.is_empty() || s.starts_with('/'))
            {
                p.file = format!("{new}{rest}");
                return true;
            }
            false
        };
        for p in self.nav.back.iter_mut().chain(&mut self.nav.forward) {
            rename(p);
        }
        if let Ok(mut marks) = self.marks() {
            let mut changed = false;
            for p in &mut marks {
                changed |= rename(p);
            }
            if changed && let Err(e) = self.write_marks(&marks) {
                self.status = format!("Couldn’t move bookmarks · {e}");
            }
        }
    }

    pub(super) fn bookmark(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.here(cx).filter(|p| p.page > 0 || p.offset.is_some()) else {
            return;
        };
        let save = || -> std::io::Result<&'static str> {
            let mut marks = self.marks()?;
            let source = &self.doc().unwrap().read(cx).source;
            let remove = marks.iter().position(|m| {
                m.file == p.file
                    && match p.offset {
                        Some(i) => m.resolve(source) == Some(i),
                        None => m.offset.is_none() && m.page == p.page,
                    }
            });
            let message = if let Some(i) = remove {
                marks.remove(i);
                "Bookmark removed"
            } else {
                marks.push(p);
                "Bookmark added"
            };
            self.write_marks(&marks)?;
            Ok(message)
        };
        self.status = save()
            .map(String::from)
            .unwrap_or_else(|e| format!("Couldn’t save bookmarks · {e}"));
        cx.notify()
    }

    pub(super) fn bookmarks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let marks = match self.marks() {
            Ok(m) => m,
            Err(e) => {
                self.status = e.to_string();
                cx.notify();
                return;
            }
        };
        let rows = marks
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let title = if m.context.trim().is_empty() {
                    m.file.clone()
                } else {
                    m.context.split_whitespace().collect::<Vec<_>>().join(" ")
                };
                let detail = if m.page > 0 {
                    format!("{} · Page {}", m.file, m.page)
                } else {
                    m.file.clone()
                };
                row("Bookmarks", title, detail, i.to_string())
            })
            .collect();
        let pick = Self::chosen(cx, move |this, v, w, cx| {
            if let Some(m) = v.parse::<usize>().ok().and_then(|i| marks.get(i)) {
                this.remember(cx);
                this.visit(m, w, cx);
            }
        });
        Self::show_picker(
            ("Show Bookmarks", "Use Toggle Bookmark to save your place"),
            MatchMode::Fuzzy,
            move || rows,
            pick,
            w,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::search::tests::{project, untouched};
    use super::{Place, keymap, score};
    use gpui_kit::{TestAppContext, VisualTestContext};

    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn palette_keeps_keyboard_selection_visible_in_a_small_window(cx: &mut TestAppContext) {
        use gpui_kit::{px, size};
        let dir = project("palette-small", &[("first.txt", b"one")]);
        let (_, cx) = untouched(&dir, Some("first.txt"), cx);
        cx.simulate_resize(size(px(720.), px(480.)));
        cx.simulate_keystrokes(&keymap::platform_key("cmd-shift-p"));
        let check = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let list = cx.debug_bounds("palette-list").unwrap();
            let selected = cx.debug_bounds("palette-selected").unwrap();
            let footer = cx.debug_bounds("palette-footer").unwrap();
            assert!(
                selected.top() >= list.top() && selected.bottom() <= list.bottom(),
                "{selected:?} outside {list:?}"
            );
            assert!(
                footer.top() >= list.bottom() && footer.bottom() <= px(480.),
                "{footer:?}"
            );
        };
        check(cx);
        // the frame that hands the field the keys
        cx.update(|w, cx| w.simulate_next_frame(cx));
        cx.simulate_keystrokes("down down down down down down down down down down down down");
        check(cx);
        // the wheel scrolls away from the selected row, which does not pull the list back
        let list = cx.debug_bounds("palette-list").unwrap();
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: list.center(),
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-400.))),
            ..Default::default()
        });
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("palette-selected").unwrap().bottom() < list.top());
        cx.simulate_input("showbookmarks");
        check(cx);
        let selected = cx.debug_bounds("palette-selected").unwrap();
        assert!(
            selected.top() > list.top(),
            "the first result, under its heading"
        );
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn navigation_matches_unicode_and_relocates_a_bookmark() {
        assert!(score("Notes / Physics", "ph") < score("Notes / Physics", "ps"));
        assert!(score("第三章 / 中文", "章文").is_some());
        assert_eq!(score("chapter", "chx"), None);
        let p = Place {
            file: "a.tex".into(),
            page: 1,
            offset: Some(1),
            context: "公式".into(),
        };
        assert_eq!(p.resolve("前言公式"), Some("前言".len()));
        assert_eq!(p.resolve("新"), Some(0));
    }

    #[gpui_kit::test]
    fn navigation_commands_open_files_and_return_to_bookmarks(cx: &mut TestAppContext) {
        let dir = project(
            "navigation",
            &[("first.txt", b"one"), ("notes/second.txt", b"two")],
        );
        let (ws, cx) = untouched(&dir, Some("first.txt"), cx);
        let press = |cx: &mut VisualTestContext, key: &str| {
            cx.simulate_keystrokes(&keymap::platform_key(key));
            cx.run_until_parked();
        };
        let pick = |cx: &mut VisualTestContext, key: &str, text: &str| {
            press(cx, key);
            cx.update(|w, cx| w.simulate_next_frame(cx));
            cx.simulate_input(text);
            cx.run_until_parked();
            press(cx, "enter");
        };
        let file = |cx: &mut VisualTestContext| cx.read(|cx| ws.read(cx).shown_file(cx).unwrap());
        let path = cx.read(|cx| ws.read(cx).marks_file());
        press(cx, "cmd-alt-b");
        assert!(path.is_file());
        pick(cx, "cmd-p", "notes/scnd");
        assert_eq!(file(cx), "notes/second.txt");
        // in the text ⌘] and ⌘[ indent and outdent the line, as a text editor does
        let text = |cx: &mut VisualTestContext| {
            cx.read(|cx| ws.read(cx).doc().unwrap().read(cx).source.clone())
        };
        press(cx, "cmd-]");
        assert!(text(cx).starts_with([' ', '\t']) && text(cx).ends_with("two"));
        press(cx, "cmd-[");
        assert_eq!(
            (file(cx).as_str(), text(cx).as_str()),
            ("notes/second.txt", "two")
        );
        // anywhere else they go back and forward
        let off_the_text = |cx: &mut VisualTestContext| {
            ws.update_in(cx, |ws, w, cx| ws.focus.focus(w, cx));
            cx.run_until_parked();
        };
        off_the_text(cx);
        press(cx, "cmd-[");
        assert_eq!(file(cx), "first.txt");
        off_the_text(cx);
        press(cx, "cmd-]");
        assert_eq!(file(cx), "notes/second.txt");
        // and a key the text has no use for does so from the text too
        cx.update(|_, cx| keymap::set_key("back", "ctrl-shift-j", cx));
        press(cx, "cmd-]");
        assert!(
            text(cx).starts_with([' ', '\t']),
            "the keys are in the text"
        );
        press(cx, "cmd-[");
        press(cx, "ctrl-shift-j");
        assert_eq!(file(cx), "first.txt");
        pick(cx, "cmd-p", "notes/scnd");
        pick(cx, "cmd-shift-p", "showbookmarks");
        cx.update(|w, cx| w.simulate_next_frame(cx));
        press(cx, "enter");
        assert_eq!(file(cx), "first.txt");
        press(cx, "cmd-alt-b");
        assert!(cx.read(|cx| ws.read(cx).marks().unwrap().is_empty()));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
