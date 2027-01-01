// The project panel: the file tree and the section outline, one above the other, each under a title
// that folds it.
use super::rows::Side;
use super::*;
use crate::ui::tab::TabExt as _;

impl Workspace {
    pub(super) fn render_sidebar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (files_open, outline_open) = (self.files.open, self.headings.open);
        let files = div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.panel_header(Side::Files, cx))
            .when(files_open, |d| {
                let filter = self.filter_bar(Side::Files, cx);
                let list = self.render_files(window, cx);
                d.children(filter)
                    .child(div().flex_1().min_h_0().child(list))
            });
        let outline = div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.panel_header(Side::Outline, cx))
            .when(outline_open, |d| {
                let filter = self.filter_bar(Side::Outline, cx);
                let list = self.render_headings(window, cx);
                d.children(filter)
                    .child(div().flex_1().min_h_0().child(list))
            });
        // files above, outline below, with a divider to drag between them; when one is folded
        // the other takes the room (its title alone stays)
        let sections = if files_open && outline_open {
            v_resizable("sidebar-split")
                .child(
                    resizable_panel()
                        .size_range(px(80.0)..px(4000.0))
                        .child(files),
                )
                .child(
                    resizable_panel()
                        .size(px(320.0))
                        .size_range(px(60.0)..px(4000.0))
                        .child(outline),
                )
                .into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .when(files_open, |d| d.flex_1().min_h_0())
                        .child(files),
                )
                .child(
                    div()
                        .when(outline_open, |d| d.flex_1().min_h_0())
                        .child(outline),
                )
                .into_any_element()
        };
        // a search of the project shows in their place
        let pages = self.render_thumbnails(window, cx);
        let sections = self.render_search(cx).or(pages).unwrap_or(sections);
        div()
            .size_full()
            .text_color(cx.theme().sidebar_foreground)
            .child(sections)
    }

    /// A list's title bar: the arrow and the title fold it, the buttons beside are its own.
    fn panel_header(&mut self, side: Side, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let (id, title, open) = match side {
            Side::Files => ("fold-files", "Project", self.files.open),
            Side::Outline => ("fold-outline", "Outline", self.headings.open),
        };
        let fold = div()
            .id(id)
            .debug_selector(move || id.into())
            .role(Role::Button)
            .aria_label(format!(
                "{} {title}",
                if open { "Collapse" } else { "Expand" }
            ))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap_1()
            .h_6()
            .px_1()
            .cursor_pointer()
            .child(
                Icon::default()
                    .path(if open {
                        "icons/chevron-down.svg"
                    } else {
                        "icons/chevron-right.svg"
                    })
                    .flex_none()
                    .size_3(),
            )
            .child(div().min_w_0().truncate().child(title))
            .on_click(cx.listener(move |this, _, _, cx| {
                let open = match side {
                    Side::Files => &mut this.files.open,
                    Side::Outline => &mut this.headings.open,
                };
                *open = !*open;
                cx.notify();
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .h_8()
            .px_1p5()
            .debug_selector(move || format!("{id}-header"))
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.muted_foreground)
            .child(fold)
            .when(open, |d| {
                d.child(match side {
                    Side::Files => self.file_tools(cx),
                    Side::Outline => self.outline_tools(cx),
                })
            })
    }

    fn file_tools(&mut self, cx: &mut Context<Self>) -> Div {
        let acts = vec![
            Tool(
                "new-file",
                "icons/file-plus.svg",
                "New File",
                |this, w, cx| this.new_entry(&this.target_folder(), false, w, cx),
            ),
            Tool(
                "new-folder",
                "icons/folder-plus.svg",
                "New Folder",
                |this, w, cx| this.new_entry(&this.target_folder(), true, w, cx),
            ),
            Tool(
                "collapse",
                "icons/list-collapse.svg",
                "Collapse All",
                |this, _, cx| this.collapse_tree(cx),
            ),
        ];
        self.list_tools(Side::Files, ("find-file", "Find a File"), acts, cx)
    }

    fn outline_tools(&mut self, cx: &mut Context<Self>) -> Div {
        let floats = match self.headings.floats {
            true => "Hide Pictures, Tables and Equations",
            false => "Show Pictures, Tables and Equations",
        };
        let fold = match self.headings.unfolded() {
            true => ("icons/list-collapse.svg", "Collapse All"),
            false => ("icons/list-tree.svg", "Expand All"),
        };
        let acts = vec![
            Tool("floats", "icons/image.svg", floats, |this, _, cx| {
                this.toggle_floats(cx)
            }),
            Tool("fold-headings", fold.0, fold.1, |this, _, cx| {
                this.fold_headings(cx)
            }),
        ];
        self.list_tools(Side::Outline, ("find-heading", "Find a Heading"), acts, cx)
    }

    /// The buttons beside a list's title: its filter, and others, which go in a menu of their own
    /// where there is no room for them.
    fn list_tools(
        &mut self,
        side: Side,
        (find, tip): (&'static str, &'static str),
        acts: Vec<Tool>,
        cx: &mut Context<Self>,
    ) -> Div {
        let filtering = self.rows(side).filtering;
        let find = tool(find, "icons/search.svg", tip)
            .selected(filtering)
            .on_click(cx.listener(move |this, _, w, cx| match filtering {
                true => this.close_filter(side, true, w, cx),
                false => this.open_filter(side, w, cx),
            }));
        let tools = div().flex().flex_none().gap_0p5();
        let tools = match side {
            Side::Files => tools.tools("file tools", 1),
            Side::Outline => tools.tools("outline tools", 1),
        };
        let tools = tools.child(find);
        // (0: not measured yet)
        if !(1.0..185.0).contains(&self.fit.left_w.get()) {
            let floats = self.headings.floats;
            return tools.children(acts.into_iter().map(|Tool(id, icon, tip, act)| {
                tool(id, icon, tip)
                    .when(id == "floats", |b| b.selected(floats))
                    .on_click(cx.listener(move |this, _, w, cx| act(this, w, cx)))
            }));
        }
        let weak = cx.entity().downgrade();
        let id = match side {
            Side::Files => "more-files",
            Side::Outline => "more-headings",
        };
        let more = tool(id, "icons/ellipsis.svg", "More");
        tools.child(crate::ui::controls::menu(more, move |_, _| {
            let item = |Tool(id, _, label, act): &Tool| {
                let (weak, act) = (weak.clone(), *act);
                let item = MenuItem::new(*id).label(*label);
                let item = item.on_select(move |w, cx| {
                    let _ = weak.update(cx, |this, cx| act(this, w, cx));
                });
                MenuEntry::from(item)
            };
            acts.iter().map(item).collect()
        }))
    }
}

/// A button of a list, or an item of its menu: id, icon, words and what it does.
struct Tool(
    &'static str,
    &'static str,
    &'static str,
    fn(&mut Workspace, &mut Window, &mut Context<Workspace>),
);

fn tool(id: &'static str, icon: &'static str, tip: &'static str) -> Button {
    Button::new(id)
        .icon(Icon::default().path(icon))
        .ghost()
        .xsmall()
        .tip(tip)
        .debug_selector(move || id.into())
}

#[cfg(test)]
mod e2e {
    use super::super::Workspace;
    use super::super::rows::ROW;
    use crate::engine;
    use crate::ui::settings::AppSettings;
    use gpui_kit::{TestAppContext, Window, px, size};

    /// The outline marks the heading the pages are under and scrolls to it as they move: a
    /// jump to a section far down brings its row into view. `cargo test --release
    /// outline_follows_the_pages -- --ignored --nocapture`.
    #[gpui_kit::test]
    #[ignore]
    fn outline_follows_the_pages(cx: &mut TestAppContext) {
        let mut main = String::from("\\documentclass{article}\n\\begin{document}\n");
        for i in 0..40 {
            main.push_str(&format!(
                "\\section{{Part {i}}}\n{}\n\n",
                "Some text. ".repeat(60)
            ));
        }
        main.push_str("\\end{document}\n");
        let dir = std::env::temp_dir().join(format!("rtd-outline-follow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.tex"), &main).unwrap();
        cx.executor().allow_parking();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        engine::configure("", "/Library/TeX/texbin");
        let (ws, cx) = cx.add_window_view(|window: &mut Window, cx| {
            Workspace::new(dir.clone(), Some("main.tex".into()), window, cx)
        });
        cx.simulate_resize(size(px(1460.0), px(900.0)));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let doc = loop {
            cx.run_until_parked();
            let doc = cx.read(|cx| ws.read(cx).doc().cloned());
            if let Some(d) = doc
                && cx.read(|cx| d.read(cx).page_position().1 >= 3)
            {
                break d;
            }
            assert!(
                std::time::Instant::now() < until,
                "timed out waiting for the layout"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let heading = |cx: &mut gpui_kit::VisualTestContext, i: usize| {
            cx.read(|cx| doc.read(cx).outline[i].offset)
        };
        let seen = |cx: &mut gpui_kit::VisualTestContext| {
            cx.read(|cx| {
                let headings = &ws.read(cx).headings;
                headings
                    .shown
                    .iter()
                    .position(|r| Some(&r.id) == headings.seen.as_ref())
            })
            .expect("a heading marked")
        };
        for _ in 0..3 {
            cx.run_until_parked();
        }
        assert_eq!(seen(cx), 0);

        let target = heading(cx, 30);
        doc.update(cx, |d, cx| d.jump_to(target, cx));
        for _ in 0..3 {
            cx.run_until_parked();
        }
        assert_eq!(seen(cx), 30, "marked");
        cx.read(|cx| {
            let scroll = &ws.read(cx).headings.list.scroll;
            let (y, h) = (
                -f32::from(scroll.offset().y),
                f32::from(scroll.bounds().size.height),
            );
            assert!(
                y <= 30.0 * ROW && 31.0 * ROW <= y + h,
                "row 30 in view: scrolled {y} of {h}"
            );
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// it finds elements by `debug_selector`, which gpui records in debug builds only
#[cfg(all(test, debug_assertions))]
mod tests {
    use super::super::Workspace;
    use super::super::rows::ROW;
    use super::super::search::tests::{project, untouched};
    use super::Side;
    use crate::ui::keymap::platform_key;
    use crate::ui::tab::walk::settle;
    use gpui_kit::{
        Entity, ExternalPaths, FileDropEvent, Modifiers, MouseButton, TestAppContext,
        VisualTestContext, point, px, size,
    };

    #[gpui_kit::test]
    #[ignore]
    fn new_file_button_opens_an_editable_sheet_of_its_own(app: &mut TestAppContext) {
        let main = "\\documentclass{article}\n\\begin{document}\nOriginal.\n\\end{document}\n";
        let dir = project("new-sheet", &[("main.tex", main.as_bytes())]);
        crate::engine::configure("", "/Library/TeX/texbin");
        let (ws, cx) = untouched(&dir, Some("main.tex"), app);
        cx.update(|window, _| window.activate_window());
        settle(cx);
        let button = cx.debug_bounds("new-file").unwrap();
        cx.simulate_click(button.center(), Modifiers::default());
        settle(cx);
        cx.simulate_input("second");
        cx.simulate_keystrokes("enter");
        settle(cx);
        let doc = cx.read(|c| ws.read(c).active_doc().unwrap());
        assert_eq!(cx.read(|c| doc.read(c).path.clone()), "second.tex");
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            cx.run_until_parked();
            if cx.read(|c| doc.read(c).in_blank() && doc.read(c).page_position().1 == 1) {
                break;
            }
            assert!(
                std::time::Instant::now() < until,
                "no blank page: {}",
                cx.read(|c| doc.read(c).status.clone())
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        cx.simulate_input("New words");
        cx.read(|c| {
            let d = doc.read(c);
            assert!(d.source.contains("New words") && !d.source.contains("Original."));
            assert_eq!(ws.read(c).tabs[0].read(c).source.as_str(), main);
        });
        doc.update(cx, |d, c| d.save(c));
        cx.run_until_parked();
        assert!(
            std::fs::read_to_string(dir.join("second.tex"))
                .unwrap()
                .contains("New words")
        );
        assert_eq!(std::fs::read_to_string(dir.join("main.tex")).unwrap(), main);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A right-click on a file opens the menu about that file.
    #[gpui_kit::test]
    fn a_right_click_is_about_its_file(cx: &mut TestAppContext) {
        let dir = project("tree-menu", &[("a.txt", b"one"), ("b.txt", b"two")]);
        let (ws, cx) = untouched(&dir, Some("a.txt"), cx);
        let header = cx.debug_bounds("fold-files-header").unwrap();
        let first = point(header.left() + px(60.0), header.bottom() + px(ROW / 2.0));
        for (y, want) in [(0.0, &["a.txt"][..]), (ROW, &["b.txt"]), (200.0, &[])] {
            let at = first + point(px(0.0), px(y));
            cx.simulate_mouse_move(at, None, Modifiers::default());
            cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
            let on = cx.read(|cx| ws.read(cx).files.target.borrow().clone());
            assert_eq!(on.unwrap().paths, want);
            cx.simulate_keystrokes("escape");
        }
        // its first command, by the keys
        let at = first + point(px(0.0), px(ROW));
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
        }
        cx.simulate_keystrokes("home enter");
        let shown = cx.read(|cx| ws.read(cx).doc().map(|d| d.read(cx).name().to_string()));
        assert_eq!(shown.as_deref(), Some("b.txt"));
        // Rename, from the last one: its field has the keys after the menu has closed
        cx.update(|_, cx| cx.set_reduce_motion(false));
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        for keys in ["", "end up up enter", "", ""] {
            cx.simulate_keystrokes(keys);
            settle(cx);
        }
        cx.simulate_input("c");
        cx.simulate_keystrokes("enter");
        settle(cx);
        assert!(dir.join("c.txt").exists() && !dir.join("b.txt").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A right-click beside the rows is about the project's folder, whatever is selected.
    #[gpui_kit::test]
    fn a_right_click_beside_the_files_is_about_the_folder(cx: &mut TestAppContext) {
        let dir = project("tree-beside", &[("sub/a.txt", b"one")]);
        let (ws, cx) = untouched(&dir, None, cx);
        let header = cx.debug_bounds("fold-files-header").unwrap();
        let first = point(header.left() + px(60.0), header.bottom() + px(ROW / 2.0));
        cx.simulate_click(first, Modifiers::default());
        settle(cx);
        assert_eq!(cx.read(|cx| ws.read(cx).files.picked()), ["sub"]);
        let at = first + point(px(0.0), px(200.0));
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        // New File
        for keys in ["", "home enter", "", ""] {
            cx.simulate_keystrokes(keys);
            settle(cx);
        }
        cx.simulate_input("new");
        cx.simulate_keystrokes("enter");
        settle(cx);
        assert!(dir.join("new.tex").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn press(keys: &str, cx: &mut VisualTestContext) {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
    }

    /// The tree with folders, files enough to scroll, and `main.tex` open, the keys on the tree.
    fn tree<'a>(
        name: &str,
        cx: &'a mut TestAppContext,
    ) -> (
        std::path::PathBuf,
        Entity<Workspace>,
        &'a mut VisualTestContext,
    ) {
        let mut files: Vec<(String, &[u8])> = (0..40)
            .map(|i| (format!("note {i}.txt"), &b"words"[..]))
            .collect();
        for f in [
            "chapters/intro.txt",
            "chapters/end.txt",
            "figures/rod.png",
            "a.txt",
        ] {
            files.push((f.into(), b"words"));
        }
        let files: Vec<_> = files.iter().map(|(f, t)| (f.as_str(), *t)).collect();
        let dir = project(name, &files);
        let (ws, cx) = untouched(&dir, Some("a.txt"), cx);
        ws.update_in(cx, |ws, window, cx| {
            // (leaving a field is told in a window that is in front)
            window.activate_window();
            ws.files.list.focus.focus(window, cx);
        });
        cx.run_until_parked();
        (dir, ws, cx)
    }

    /// The row with the keys and those selected.
    fn state(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (String, Vec<String>) {
        cx.read(|cx| {
            let files = &ws.read(cx).files;
            let cursor = files.list.cursor.clone().unwrap_or_default();
            (cursor.to_string(), files.picked())
        })
    }

    #[gpui_kit::test]
    fn the_keys_go_through_the_tree(cx: &mut TestAppContext) {
        let (dir, ws, cx) = tree("tree-keys", cx);
        let at = |cx: &mut VisualTestContext| state(&ws, cx).0;
        let shown = |cx: &mut VisualTestContext| cx.read(|cx| ws.read(cx).shown_file(cx).unwrap());
        assert_eq!(at(cx), "a.txt", "the open file has them first");
        press("home", cx);
        assert_eq!(at(cx), "chapters");
        press("right", cx);
        press("right", cx);
        assert_eq!(at(cx), "chapters/end.txt", "unfolded, then into it");
        press("space", cx);
        assert_eq!(shown(cx), "chapters/end.txt");
        press("left", cx);
        assert_eq!(at(cx), "chapters", "to the folder: the keys had stayed");
        press("left", cx);
        assert!(
            cx.read(|cx| ws.read(cx).files.expanded.is_empty()),
            "folded"
        );
        press("end", cx);
        assert_eq!(at(cx), "note 39.txt");
        cx.read(|cx| {
            let list = &ws.read(cx).files.list.scroll;
            assert!(list.offset().y < px(0.0), "scrolled to it");
        });
        press("n o t e space 1 2", cx);
        assert_eq!(at(cx), "note 12.txt");
        assert_eq!(
            shown(cx),
            "chapters/end.txt",
            "a space in a name opens nothing"
        );
        press("shift-down shift-down shift-up", cx);
        assert_eq!(state(&ws, cx).1, ["note 12.txt", "note 13.txt"]);
        press("escape", cx);
        assert_eq!(state(&ws, cx).1, ["note 13.txt"]);
        press("enter", cx);
        assert_eq!(shown(cx), "note 13.txt");
        // Enter gave the file the keys: they are no longer the tree's
        press("up", cx);
        assert_eq!(at(cx), "note 13.txt");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui_kit::test]
    fn clicks_select_one_a_range_or_each(cx: &mut TestAppContext) {
        let (dir, ws, cx) = tree("tree-select", cx);
        let list = cx.debug_bounds("files").unwrap();
        let click = |row: usize, m: Modifiers, cx: &mut VisualTestContext| {
            let y = (row as f32 + 0.5) * ROW;
            cx.simulate_click(list.origin + point(px(60.0), px(y)), m);
            cx.run_until_parked();
        };
        let only = Modifiers::default();
        let each = cx.update(|_, cx| Modifiers::secondary_key(cx));
        // chapters, figures, a.txt, note 0.txt…
        click(3, only, cx);
        assert_eq!(state(&ws, cx).1, ["note 0.txt"]);
        click(5, Modifiers::shift(), cx);
        assert_eq!(state(&ws, cx).1, ["note 0.txt", "note 1.txt", "note 2.txt"]);
        let open = cx.read(|cx| ws.read(cx).tabs.len());
        click(4, each, cx);
        click(2, each, cx);
        assert_eq!(state(&ws, cx).1, ["a.txt", "note 0.txt", "note 2.txt"]);
        assert_eq!(
            cx.read(|cx| ws.read(cx).tabs.len()),
            open,
            "selecting opens nothing"
        );
        press(&platform_key("cmd-a"), cx);
        assert_eq!(state(&ws, cx).1.len(), 43);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The tree's keys while a file, or the field of a name, has them.
    #[gpui_kit::test]
    fn the_trees_keys_are_not_taken_from_a_file_or_a_field(cx: &mut TestAppContext) {
        let (dir, ws, cx) = tree("tree-not", cx);
        let before = std::fs::read_dir(&dir).unwrap().count();
        let keys = [
            "down",
            "home",
            "enter",
            "f2",
            "delete",
            "backspace",
            "cmd-backspace",
            "cmd-d",
            "n",
        ];
        let keys = keys.map(platform_key).join(" ");
        ws.update_in(cx, |ws, window, cx| ws.take_keys(window, cx));
        press(&keys, cx);
        assert_eq!(state(&ws, cx), ("a.txt".into(), vec!["a.txt".to_string()]));
        assert!(cx.read(|cx| ws.read(cx).files.rename.is_none()));
        // in the field of a name: the same row, and the keys are the field's
        ws.update_in(cx, |ws, window, cx| ws.files.list.focus.focus(window, cx));
        press("f2", cx);
        press("home delete z end", cx);
        cx.read(|cx| {
            let field = &ws.read(cx).files.rename.as_ref().expect("the field").field;
            assert_eq!(field.read(cx).text(), "z.txt");
        });
        press("escape", cx);
        assert!(cx.read(|cx| ws.read(cx).files.rename.is_none()));
        press("down", cx);
        assert_eq!(
            state(&ws, cx).0,
            "note 0.txt",
            "the list has the keys again"
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Tab takes a new name as Enter does; one that cannot be stays with why, and lets go.
    #[gpui_kit::test]
    fn tab_takes_a_new_name_and_goes_on_to_the_list(cx: &mut TestAppContext) {
        let (dir, ws, cx) = tree("tree-tab", cx);
        let on_list = |cx: &mut VisualTestContext| {
            let focus = cx.read(|cx| ws.read(cx).files.list.focus.clone());
            cx.update(|window, _| focus.is_focused(window))
        };
        let name = |to: &str, cx: &mut VisualTestContext| {
            press("f2", cx);
            ws.update(cx, |ws, cx| {
                let field = ws.files.rename.as_ref().unwrap().field.clone();
                field.update(cx, |f, cx| f.set_text(to, cx));
            });
            press("tab", cx);
        };
        name("note 1.txt", cx);
        let why = cx.read(|cx| {
            ws.read(cx)
                .files
                .rename
                .as_ref()
                .and_then(|r| r.error.clone())
        });
        assert!(why.as_ref().is_some_and(|w| w.contains("already")));
        assert!(on_list(cx), "no one is kept in");
        press("escape", cx);
        name("b.txt", cx);
        assert!(on_list(cx));
        assert!(dir.join("b.txt").exists() && !dir.join("a.txt").exists());
        assert_eq!(state(&ws, cx).0, "b.txt");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// At the panel's narrowest each row is in it, long names cut, whatever their depth.
    #[gpui_kit::test]
    fn rows_fit_the_narrowest_panel(cx: &mut TestAppContext) {
        let long = "figures/raw/temperature-of-the-rod-after-ten-minutes.png";
        let dir = project("tree-narrow", &[(long, b""), ("a.txt", b"")]);
        let (ws, cx) = untouched(&dir, Some("a.txt"), cx);
        ws.update(cx, |ws, cx| {
            ws.reveal(long, cx);
            ws.fit.left_anyway = true;
        });
        cx.simulate_resize(size(px(720.0), px(480.0)));
        let grip = cx.debug_bounds("card").unwrap().left();
        cx.simulate_mouse_move(point(grip, px(200.0)), None, Modifiers::default());
        cx.simulate_mouse_down(
            point(grip, px(200.0)),
            MouseButton::Left,
            Modifiers::default(),
        );
        for x in [150.0, 100.0, 40.0] {
            cx.simulate_mouse_move(
                point(px(x), px(200.0)),
                MouseButton::Left,
                Modifiers::default(),
            );
        }
        cx.simulate_mouse_up(
            point(px(40.0), px(200.0)),
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.run_until_parked();
        let list = cx.debug_bounds("files").unwrap();
        assert!(list.size.width <= px(160.0), "{list:?}");
        assert_eq!(cx.read(|cx| ws.read(cx).files.shown.len()), 4);
        for (row, name) in [("row-2", long), ("row-0", "figures")] {
            let row = cx
                .debug_bounds(row)
                .unwrap_or_else(|| panic!("no row of {name}"));
            assert!(
                row.left() >= list.left() && row.right() <= list.right(),
                "{row:?}"
            );
        }
        let cut = |name: &str, others: [&str; 2], room, cx: &mut VisualTestContext| {
            let others = others.map(|o| Some(o.to_string().into()));
            let cut = cx.update(|w, _| super::super::rows::cut(name, &others, room, false, w));
            cut.unwrap().to_string()
        };
        // two that would read the same show where they differ
        let pair = ["rod-after-ten-minutes.png", "rod-after-twenty-minutes.png"];
        let (a, b) = (
            cut(pair[0], [pair[1], "x"], 110.0, cx),
            cut(pair[1], [pair[0], "x"], 110.0, cx),
        );
        assert!(
            a.contains("ten") && b.contains("tw") && a.ends_with(".png"),
            "{a} {b}"
        );
        // hardly any room at all
        for room in [70.0, 50.0, 30.0] {
            let name = cut(
                "experiments.tex",
                ["chapters", "introduction.tex"],
                room,
                cx,
            );
            assert!(
                name.starts_with("ex") && name.matches('…').count() == 1,
                "{name}"
            );
        }
        let name = cx.debug_bounds("name-2").unwrap();
        assert!(
            name.size.width > px(40.0) && name.right() <= list.right(),
            "{name:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Files dragged onto a folder go in it; it opens when they are held over it, and the list
    /// scrolls at its edge.
    #[gpui_kit::test]
    fn a_drag_moves_files_and_opens_folders(cx: &mut TestAppContext) {
        let (dir, ws, cx) = tree("tree-drag", cx);
        let list = cx.debug_bounds("files").unwrap();
        let row = |row: usize| list.origin + point(px(60.0), px((row as f32 + 0.5) * ROW));
        let none = Modifiers::default();
        let press = |at, cx: &mut VisualTestContext| {
            cx.simulate_mouse_move(at, None, none);
            cx.simulate_mouse_down(at, MouseButton::Left, none);
        };
        let to = |at, cx: &mut VisualTestContext| {
            cx.simulate_mouse_move(at, MouseButton::Left, none);
            cx.run_until_parked();
        };
        let wait = |ms: u64, cx: &mut VisualTestContext| {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(ms));
            cx.run_until_parked();
        };
        // two selected, dragged by one of them, held over “figures”
        cx.simulate_click(row(2), none);
        cx.simulate_click(row(3), Modifiers::shift());
        press(row(3), cx);
        to(row(4), cx);
        to(row(1), cx);
        wait(400, cx);
        assert!(cx.read(|cx| ws.read(cx).files.expanded.is_empty()));
        wait(400, cx);
        assert!(
            cx.read(|cx| ws.read(cx).files.expanded.contains("figures")),
            "opened"
        );
        // on a file in it: beside that
        to(row(2), cx);
        cx.simulate_mouse_up(row(2), MouseButton::Left, none);
        wait(10, cx);
        for f in ["a.txt", "note 0.txt"] {
            assert!(
                dir.join("figures").join(f).exists() && !dir.join(f).exists(),
                "{f}"
            );
        }
        // back with one, let go of under the rows' end: the project's own folder
        cx.simulate_keystrokes("escape");
        press(row(2), cx);
        let edge = point(row(0).x, list.bottom() - px(10.0));
        to(row(3), cx);
        to(edge, cx);
        let scrolled =
            |cx: &mut VisualTestContext| cx.read(|cx| -ws.read(cx).files.list.scroll.offset().y);
        let before = scrolled(cx);
        for _ in 0..5 {
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        assert!(scrolled(cx) > before, "scrolls at the edge");
        cx.simulate_mouse_up(edge, MouseButton::Left, none);
        wait(10, cx);
        assert!(cx.read(|cx| ws.read(cx).files.over.is_none()));
        assert!(dir.join("a.txt").exists());
        // from another app
        let from = project("tree-drop", &[("theirs.txt", b"theirs")]);
        cx.update(|window, cx| {
            ws.update(cx, |ws, _| {
                ws.files.list.scroll.set_offset(point(px(0.0), px(0.0)))
            });
            window.refresh();
        });
        cx.run_until_parked();
        let paths = ExternalPaths([from.join("theirs.txt")].into_iter().collect());
        cx.simulate_event(FileDropEvent::Entered {
            position: row(0),
            paths,
        });
        cx.simulate_event(FileDropEvent::Pending { position: row(0) });
        cx.run_until_parked();
        cx.simulate_event(FileDropEvent::Submit { position: row(0) });
        wait(10, cx);
        assert!(dir.join("chapters/theirs.txt").exists() && from.join("theirs.txt").exists());
        for d in [dir, from] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    /// The filter finds a file in a closed folder; Escape takes it away, the file still picked, and
    /// Enter opens the file.
    #[gpui_kit::test]
    fn the_filter_finds_and_opens_a_file(cx: &mut TestAppContext) {
        let (dir, ws, cx) = tree("tree-filter", cx);
        let rows = |cx: &mut VisualTestContext| {
            cx.read(|cx| {
                let rows = ws.read(cx).files.shown.iter();
                rows.map(|r| r.id.to_string()).collect::<Vec<_>>()
            })
        };
        let shown = |cx: &mut VisualTestContext| cx.read(|cx| ws.read(cx).shown_file(cx).unwrap());
        press(&platform_key("cmd-f"), cx);
        press("i n t", cx);
        assert_eq!(rows(cx), ["chapters", "chapters/intro.txt"]);
        assert_eq!(state(&ws, cx).0, "chapters/intro.txt");
        // Tab goes to the list, and its keys are the list's
        press("tab", cx);
        press("left", cx);
        assert_eq!(state(&ws, cx).0, "chapters");
        press("left", cx);
        assert_eq!(rows(cx), ["chapters"], "folded among what is found");
        press("right", cx);
        press(&platform_key("cmd-f"), cx);
        press("escape", cx);
        assert_eq!(rows(cx).len(), 43);
        assert_eq!(shown(cx), "a.txt");
        press(&platform_key("cmd-f"), cx);
        press("e n d enter", cx);
        assert_eq!(shown(cx), "chapters/end.txt");
        assert!(
            cx.debug_bounds("files-filter").is_none(),
            "its work is done"
        );
        assert_eq!(
            rows(cx).len(),
            45,
            "its folder is open, all the rows are back"
        );
        // nothing found: said
        ws.update_in(cx, |ws, w, cx| ws.open_filter(Side::Files, w, cx));
        press("z z z", cx);
        assert!(rows(cx).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Tab goes from the filter to its list, past the outline's tools to the outline, and back.
    #[gpui_kit::test]
    fn tab_goes_from_the_filter_to_the_lists(cx: &mut TestAppContext) {
        let (dir, ws, cx) = tree("tree-stops", cx);
        let stop = |cx: &mut VisualTestContext| {
            let (files, outline) = cx.read(|cx| {
                let ws = ws.read(cx);
                (ws.files.list.focus.clone(), ws.headings.list.focus.clone())
            });
            cx.update(|window, _| {
                let in_field = window.context_stack().iter().any(|c| c.contains("Input"));
                match () {
                    _ if files.is_focused(window) => "files",
                    _ if outline.is_focused(window) => "outline",
                    _ if in_field => "filter",
                    _ => "tool",
                }
            })
        };
        press(&platform_key("cmd-f"), cx);
        let mut stops = vec![stop(cx)];
        for key in ["tab"; 3].into_iter().chain(["shift-tab"; 3]) {
            press(key, cx);
            stops.push(stop(cx));
        }
        let there = ["filter", "files", "tool", "outline"];
        let back = there.iter().rev().skip(1);
        assert_eq!(stops, there.iter().chain(back).copied().collect::<Vec<_>>());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// How long the panel takes in a project of 5,000 files and a thesis of 500 headings.
    #[gpui_kit::test]
    #[ignore = "a measurement: run it alone, with --nocapture"]
    fn a_large_project_stays_quick(cx: &mut TestAppContext) {
        use std::time::Instant;
        let mut files: Vec<(String, String)> = (0..4_980)
            .map(|i| {
                (
                    format!("figures/run {}/plot {i}.png", i / 100),
                    String::new(),
                )
            })
            .collect();
        let mut main = "\\documentclass{report}\n\\begin{document}\n".to_string();
        for c in 0..20 {
            main += &format!("\\include{{ch/{c}}}\n");
            let mut text = format!("\\chapter{{Chapter {c}}}\n");
            for s in 0..24 {
                text += &format!("\\section{{Part {s} of $\\lambda_{c}$}}\n");
                text += &"A line of the thesis, as long as most of them are.\n".repeat(40);
            }
            files.push((format!("ch/{c}.tex"), text));
        }
        files.push(("main.tex".into(), main));
        files.push(("a.txt".into(), "words".into()));
        let files: Vec<_> = files
            .iter()
            .map(|(f, t)| (f.as_str(), t.as_bytes()))
            .collect();
        let dir = project("tree-large", &files);
        let (ws, cx) = untouched(&dir, Some("a.txt"), cx);
        let time =
            |what: &str, cx: &mut VisualTestContext, f: &mut dyn FnMut(&mut VisualTestContext)| {
                let start = Instant::now();
                for _ in 0..20 {
                    f(cx);
                }
                eprintln!("{what}: {:.2} ms", start.elapsed().as_secs_f64() * 50.0);
            };
        let draw = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
        };
        time("a frame, folded", cx, &mut |cx| draw(cx));
        let before = Instant::now();
        ws.update(cx, |ws, cx| {
            for run in 0..50 {
                ws.reveal(&format!("figures/run {run}/x"), cx);
            }
        });
        eprintln!(
            "50 folders opened, on the main thread: {:.2?}",
            before.elapsed()
        );
        cx.run_until_parked();
        assert!(cx.read(|cx| ws.read(cx).files.shown.len()) > 5_000);
        assert_eq!(cx.read(|cx| ws.read(cx).headings.shown.len()), 500);
        time("a frame, 5,000 rows", cx, &mut |cx| draw(cx));
        let mut at = 0.0;
        time("a frame, scrolled", cx, &mut |cx| {
            at -= 900.0;
            ws.update(cx, |ws, _| {
                ws.files.list.scroll.set_offset(point(px(0.0), px(at)))
            });
            draw(cx)
        });
        ws.update_in(cx, |ws, w, cx| ws.files.list.focus.focus(w, cx));
        time("the down key", cx, &mut |cx| cx.simulate_keystrokes("down"));
        let before = Instant::now();
        ws.update_in(cx, |ws, w, cx| ws.open_filter(Side::Files, w, cx));
        cx.run_until_parked();
        eprintln!(
            "all names read for the filter, off the main thread: {:.2?}",
            before.elapsed()
        );
        time("a letter in the filter", cx, &mut |cx| {
            ws.update(cx, |ws, cx| {
                let field = ws.files.list.filter.clone();
                field.update(cx, |f, cx| f.set_text("9", cx));
                ws.filter_files(cx);
            });
            draw(cx)
        });
        time(
            "the outline of 500 headings, off the main thread",
            cx,
            &mut |_| {
                let whole = super::super::headings::look(
                    &dir,
                    Some("main.tex"),
                    &[],
                    None,
                    &Default::default(),
                );
                assert_eq!(whole.entries.len(), 500);
            },
        );
        ws.update_in(cx, |ws, w, cx| ws.headings.list.focus.focus(w, cx));
        time("an outline fold", cx, &mut |cx| {
            ws.update(cx, |ws, cx| ws.toggle_heading(0, cx));
            draw(cx)
        });
        std::fs::remove_dir_all(dir).unwrap();
    }
}
