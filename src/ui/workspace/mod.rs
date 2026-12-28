// The window: title bar (with the tabs of open files), project panel (files and outline) and
// status bar, laid out like Zed.
mod academic;
mod authoring;
mod cells;
mod chrome;
mod files;
mod insert_tab;
mod inspector;
mod layout_edit;
mod reader;
mod runtime;
// it finds elements by `debug_selector`, which gpui records in debug builds only
#[cfg(all(test, debug_assertions))]
mod insets;
mod layout;
mod notices;
mod page_setup;
pub use layout::{MIN_WINDOW, bare_split, round_corners};
mod designer;
mod discussions;
mod git_review;
mod library;
mod navigate;
mod project_panel;
mod review;
mod ribbon;
mod ribbon_tools;
mod search;
mod thumbnails;
pub mod tour;
mod widgets;

use files::*;

use crate::render;
use crate::render::viewer;
use crate::ui::controls::{Button, small_input, text_input};
use crate::ui::dialog::{self, WindowExt};
use crate::ui::editor::{Doc, InsertMath, ZOOMS};
use crate::ui::{count, settings};
use beui::dropdown_menu::{MenuCheckboxItem, MenuEntry, MenuItem, MenuLabel, MenuSeparator};
use beui::field::{Field as TextField, FieldEvent};
use gpui_kit::component::input::{Redo, Undo};
use gpui_kit::component::tree::{TreeEvent, TreeItem, TreeState};
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable, TitleBar, h_resizable, resizable_panel, v_resizable,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

#[cfg(target_os = "macos")]
actions!(realtime_tex, [HideApp]);

actions!(
    realtime_tex,
    [
        Save,
        Quit,
        CloseTab,
        Export,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        ToggleSidebar,
        ToggleSource,
        Recompile,
        OpenSettings,
        ToggleInspector,
        ToggleTerminal,
        InsertLink,
        InsertPicture,
        InsertTable,
        InsertEquation,
        InsertFootnote,
        InsertCrossReference,
        InsertCitation,
        InsertPageBreak,
        InsertContents,
        FitWidth,
        MinimizeWindow,
        ZoomWindow,
        ToggleFullScreen,
        SearchProject,
        CommandPalette,
        QuickOpen,
        GoToPage,
        GoBack,
        GoForward,
        ToggleBookmark,
        ShowBookmarks,
        GitStage,
        GitConflicts,
        GitHistory,
        GitDiff,
        ShowThreads,
        StartThread,
        SetReviewer,
        ReviewChanges,
        PageThumbnails,
        ContentLibrary,
        SaveContent,
        PasteSpreadsheet,
        DocumentHealth,
        VersionHistory,
        SaveCheckpoint,
    ]
);

/// Taller than gpui-kit's 34px so the toolbar buttons have room; the traffic lights are centred in it.
pub const TITLE_BAR_H: f32 = 40.0;
/// The bar under the document's card.
const STATUS_BAR_H: f32 = 32.0;
/// The corners of the document's card, and the backdrop beside and under it.
pub const CARD_RADIUS: f32 = 16.0;
const CARD_GAP: f32 = 8.0;

pub struct Workspace {
    root: PathBuf,
    tree: Entity<TreeState>,
    tabs: Vec<Entity<Doc>>,
    active: usize,
    resources: Arc<Mutex<render::Resources>>,
    project_index: Arc<Mutex<crate::document::search::Index>>,
    runtime: runtime::Runtime,
    reader_outline: bool,
    folded: std::collections::BTreeSet<usize>,
    focus_mode: bool,
    ruler: bool,
    painter: Option<crate::ui::editor::RibbonState>,
    sidebar: bool,
    thumbs: thumbnails::Panel,
    /// The sidebar on the right, for the element at the caret.
    inspector: inspector::Inspector,
    /// The ribbon's open tab.
    ribbon_tab: ribbon::RibbonTab,
    /// What the window's width allows: which panels show, how wide the ribbon is.
    fit: layout::Fit,
    /// The colour palette's hex field.
    color_hex: Entity<TextField>,
    /// The colour the text colour button puts on (the last one picked), as Word's does.
    last_color: String,
    /// The table grid's size fields, for sizing a table from the keyboard.
    table_rows: Entity<TextField>,
    table_cols: Entity<TextField>,
    status: String,
    /// What shows under the pages (the problems or the rtex log); the log's scroll, and how
    /// long it was when last drawn (it follows new lines to the bottom).
    bottom: Option<chrome::Bottom>,
    terminal_open: bool,
    /// Keep the shell running when the right panel switches or closes.
    terminal: Option<Entity<crate::ui::terminal::Terminal>>,
    log_scroll: ScrollHandle,
    problems_scroll: ScrollHandle,
    log_seen: usize,
    /// Folders open in the project panel (paths): only they are read from disk, so a large
    /// folder (node_modules) costs nothing until it is opened.
    expanded: std::collections::HashSet<String>,
    /// The project panel's file tree and outline, scrolled sideways to names too long for it.
    files_scroll: ScrollHandle,
    outline_scroll: ScrollHandle,
    /// Which of the project panel's two sections are open (a closed one shows its title only).
    files_open: bool,
    outline_open: bool,
    /// The heading the outline last marked as the one the pages are under (its offset).
    outline_seen: Option<usize>,
    /// The tree entry being renamed in place (its path) and its name field, and why the name
    /// typed cannot be (shown under the field, which stays open).
    rename: Option<(String, Entity<TextField>)>,
    rename_error: Option<String>,
    /// What was right-clicked in the file tree (its path, and whether it is a folder) and in the
    /// outline (its place and title).
    tree_target: Rc<RefCell<Option<(String, bool)>>>,
    outline_target: Rc<RefCell<Option<(usize, String)>>>,
    /// Files whose failed save was asked about already (later failures only notify).
    save_alerted: std::collections::HashSet<String>,
    /// The tour, in its scratch project's window.
    tour: Option<tour::Tour>,
    nav: navigate::Navigation,
    reviewer: String,
    /// The project's search, while it shows in the project panel's place.
    search: Option<search::ProjectSearch>,
    /// Where the keys go while no file takes them: none open, or a picture or PDF in view.
    focus: FocusHandle,
    _subs: Vec<Subscription>,
    _rename_sub: Option<Subscription>,
    _tree_watch: Task<()>,
    _dialog_subs: Vec<Subscription>,
}

impl Workspace {
    pub fn new(
        root: PathBuf,
        main: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let resources: Arc<Mutex<render::Resources>> = Default::default();
        resources.lock().unwrap().root = root.clone();
        let mut this = Self {
            tree: cx.new(|cx| TreeState::new(cx)),
            root,
            tabs: vec![],
            active: 0,
            resources,
            project_index: Default::default(),
            runtime: Default::default(),
            reader_outline: true,
            folded: Default::default(),
            focus_mode: false,
            ruler: false,
            painter: None,
            sidebar: true,
            thumbs: Default::default(),
            inspector: Default::default(),
            ribbon_tab: Default::default(),
            fit: Default::default(),
            color_hex: cx.new(|cx| TextField::new(window, cx).placeholder("e.g. 1A2B3C")),
            last_color: "red".into(),
            table_rows: cx.new(|cx| TextField::new(window, cx).with_text("3")),
            table_cols: cx.new(|cx| TextField::new(window, cx).with_text("3")),
            status: String::new(),
            bottom: None,
            terminal_open: false,
            terminal: None,
            log_scroll: ScrollHandle::new(),
            problems_scroll: ScrollHandle::new(),
            log_seen: 0,
            rename: None,
            rename_error: None,
            tree_target: Default::default(),
            outline_target: Default::default(),
            save_alerted: Default::default(),
            tour: None,
            search: None,
            nav: Default::default(),
            reviewer: String::new(),
            focus: cx.focus_handle(),
            expanded: Default::default(),
            files_scroll: ScrollHandle::new(),
            outline_scroll: ScrollHandle::new(),
            files_open: true,
            outline_open: true,
            outline_seen: None,
            _subs: vec![],
            _rename_sub: None,
            _tree_watch: Task::ready(()),
            _dialog_subs: vec![],
        };
        crate::ui::warm_fonts(cx);
        this._tree_watch = Self::watch_tree(window, cx);
        for kept in crate::ui::editor::take_told() {
            this.show_kept(kept, window, cx);
        }
        // a colour typed in the palette's hex field, on Enter
        let hex = this.color_hex.clone();
        this._subs.push(cx.subscribe_in(
            &hex,
            window,
            |this, input, ev: &FieldEvent, window, cx| {
                if !matches!(ev, FieldEvent::Submit) {
                    return;
                }
                let v = input
                    .read(cx)
                    .text()
                    .trim()
                    .trim_start_matches('#')
                    .to_string();
                if v.len() == 6 && v.chars().all(|c| c.is_ascii_hexdigit()) {
                    this.pick_color(v.to_ascii_uppercase(), window, cx);
                    input.update(cx, |s, cx| s.set_text("", cx));
                    this.take_keys(window, cx);
                } else if !v.is_empty() {
                    this.status = "Enter a 6-digit hex colour such as 1A2B3C".into();
                    cx.notify();
                }
            },
        ));
        for field in [this.table_rows.clone(), this.table_cols.clone()] {
            this._subs.push(cx.subscribe_in(
                &field,
                window,
                |this, _, ev: &FieldEvent, window, cx| {
                    if !matches!(ev, FieldEvent::Submit) {
                        return;
                    }
                    let parse = |i: &Entity<TextField>, cx: &App| {
                        i.read(cx)
                            .text()
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .filter(|&n| (1..=50).contains(&n))
                    };
                    if let (Some(r), Some(c)) =
                        (parse(&this.table_rows, cx), parse(&this.table_cols, cx))
                    {
                        this.with_doc(cx, |d, cx| d.insert_table(r, c, cx));
                        this.take_keys(window, cx);
                    } else {
                        this.status = "Enter table dimensions between 1 and 50".into();
                        cx.notify();
                    }
                },
            ));
        }
        let sub = cx.subscribe(&this.tree, |this, _, ev: &TreeEvent, cx| {
            match ev {
                TreeEvent::Expanded(id) => this.expanded.insert(id.to_string()),
                TreeEvent::Collapsed(id) => this.expanded.remove(id.as_ref()),
            };
            // an opened folder is read now
            if matches!(ev, TreeEvent::Expanded(_)) {
                this.refresh_tree(cx);
            }
        });
        this._subs.push(sub);
        // the tree again when the settings change what it hides
        let filter = |cx: &App| {
            let s = settings::AppSettings::get(cx);
            (s.show_hidden_files, s.hide_files.clone())
        };
        let mut shown = filter(cx);
        this._subs
            .push(cx.observe_global::<settings::AppSettings>(move |this, cx| {
                if filter(cx) != shown {
                    shown = filter(cx);
                    this.refresh_tree(cx);
                }
            }));
        this.refresh_tree(cx);
        match main.or_else(|| crate::document::find_main(&this.root)) {
            Some(m) => this.open(m, window, cx),
            None => {
                this.status =
                    "No document here: this folder has no .tex file with \\documentclass. Open one from the project panel".into()
            }
        }
        // shortcuts go where the focus is, and with none they go nowhere: it is there from the
        // start, and comes back when what had it goes (a tab switched or closed)
        this.take_keys(window, cx);
        this._subs
            .push(cx.on_focus_lost(window, |this, window, cx| this.take_keys(window, cx)));
        if this.root == tour::dir() {
            this.tour_start(window, cx);
        }
        this
    }

    /// The keys go to the file in view, or with none that takes them to the window itself.
    fn take_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.doc().cloned() {
            Some(d) if d.read(cx).has_text() => d.update(cx, |d, cx| d.take_focus(window, cx)),
            _ => window.focus(&self.focus, cx),
        }
    }

    /// The file shown, relative to the folder.
    pub fn shown_file(&self, cx: &App) -> Option<String> {
        self.doc().map(|d| d.read(cx).path.clone())
    }

    fn doc(&self) -> Option<&Entity<Doc>> {
        self.tabs.get(self.active)
    }

    #[cfg(test)]
    pub(crate) fn active_doc(&self) -> Option<Entity<Doc>> {
        self.doc().cloned()
    }

    /// rtex started in the documents that could not start it (it was downloaded since).
    pub fn start_stopped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for d in &self.tabs {
            d.update(cx, |d, cx| d.start_if_stopped(window, cx));
        }
    }

    /// rtex started again in every document (a TeX installed since: its PATH has it).
    pub fn restart_engines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for d in &self.tabs {
            d.update(cx, |d, cx| d.restart_engine(window, cx));
        }
    }

    /// The app is quitting: every TeX document saved and compiled `runs` times (none when 0),
    /// then its PDF exported if `export`; whether any has work to wait for.
    pub fn prepare_quit(
        &mut self,
        runs: u32,
        export: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut any = false;
        for d in &self.tabs {
            any |= d.update(cx, |d, cx| {
                let mut busy = runs > 0 && d.compile_for_quit(runs, window, cx);
                if export {
                    busy |= d.export_for_quit(window, cx);
                }
                busy
            });
        }
        any
    }

    /// Whether a document is still making the compile runs of a quit.
    pub fn quit_compiling(&self, cx: &App) -> bool {
        self.tabs.iter().any(|d| d.read(cx).quit_compiling())
    }

    /// The open documents' build folders.
    pub fn build_dirs(&self, cx: &App) -> Vec<PathBuf> {
        self.tabs
            .iter()
            .map(|d| crate::engine::build_dir(&self.root, &d.read(cx).path))
            .collect()
    }

    /// The PDF exported (the tour's into Documents: its folder goes when its window closes).
    fn export(&mut self, cx: &mut Context<Self>) {
        let into = (self.root == tour::dir()).then(tour::export_dir);
        self.with_doc(cx, |d, cx| d.export(into, cx));
    }

    /// The full LaTeX run started now (the tour waits for it).
    fn recompile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(t) = &mut self.tour {
            t.since.recompiled = true;
        }
        self.with_doc(cx, |d, cx| d.recompile(window, cx));
    }

    fn with_doc(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut Doc, &mut Context<Doc>)) {
        if let Some(d) = self.doc() {
            d.update(cx, f);
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tour_check(window, cx);
        let theme = cx.theme().clone();
        let backdrop = crate::ui::palette::backdrop(&theme);
        window.set_window_edited(self.tabs.iter().any(|d| d.read(cx).dirty));
        let reading_doc = self
            .doc()
            .filter(|doc| doc.read(cx).reading.is_some())
            .cloned();
        // a click outside the page view (project panel, tabs, status bar) closes the source box
        let leave =
            |this: &mut Self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>| {
                this.with_doc(cx, |d, cx| d.leave(window, cx))
            };
        // the window's width decides which panels have room
        self.fit_panels(window, cx);
        let show_terminal = self.terminal_open && !self.focus_mode;
        let right = self.fit.right || show_terminal;
        // how far each side panel is open: it slides out of the window's edge and back
        let left_part = layout::slide("left-panel", self.fit.left, window, cx);
        let right_part = layout::slide("right-panel", right, window, cx);
        // the panel that closes is drawn until it is gone
        let terminal_side = show_terminal || !right && self.fit.last_right_terminal;
        self.fit.last_right_terminal = terminal_side;
        let inspector = if right_part > 0.0 {
            let body = if terminal_side {
                self.render_terminal(cx)
            } else {
                self.render_inspector(window, cx)
            };
            div()
                .relative()
                .size_full()
                .child(body)
                .children(self.tour_mark("sidebar"))
                .child(layout::measure(self.fit.right_w.clone()))
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let bottom = match self.bottom {
            Some(chrome::Bottom::Logs) => self.render_logs(cx).into_any_element(),
            Some(chrome::Bottom::Problems) => self.render_problems(cx).into_any_element(),
            None => div().into_any_element(),
        };
        let bottom = div()
            .relative()
            .size_full()
            .child(bottom)
            .child(layout::measure_height(self.fit.bottom_h.clone()))
            .children(self.tour_mark("bottom"));
        let pages = div()
            .relative()
            .size_full()
            .children(self.tour_mark("pages"))
            .children(self.doc().cloned())
            .children(self.render_conflict(cx))
            .when(self.tabs.is_empty(), |d| {
                d.flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("Open a file from the project panel")
            });
        // the ribbon across the whole width (the styles have room), the sidebar beside the pages
        // under it
        let center = div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .children(self.render_ribbon(window, cx))
                    .children(self.tour_mark("ribbon")),
            )
            .children(self.render_ruler(cx))
            .child(
                div().flex_1().min_h_0().child(
                    h_resizable(if terminal_side {
                        "pages-terminal"
                    } else {
                        "pages-sidebar"
                    })
                    .child(
                        resizable_panel()
                            .size_range(px(320.)..px(f32::MAX))
                            .child(pages),
                    )
                    .child(
                        resizable_panel()
                            .size(px(if terminal_side { 420. } else { 280. }))
                            .size_range(if terminal_side {
                                px(300.)..px(820.)
                            } else {
                                px(220.)..px(520.)
                            })
                            .visible(right_part > 0.0)
                            .mr(px((right_part - 1.0) * self.fit.right_w.get()))
                            .child(inspector),
                    ),
                ),
            );
        // the document's card: the ribbon, the pages and what shows beside and under them
        let card = div()
            .debug_selector(|| "card".into())
            .relative()
            .flex_1()
            .min_h_0()
            .mr(px(CARD_GAP))
            .when(left_part == 0.0, |d| d.ml(px(CARD_GAP)))
            .rounded(px(CARD_RADIUS))
            .bg(theme.background)
            .shadow_xs()
            .child(
                v_resizable("workspace-logs")
                    .child(resizable_panel().child(center))
                    .child(
                        resizable_panel()
                            .size(px(200.0))
                            .size_range(px(80.0)..px(800.0))
                            .visible(self.bottom.is_some())
                            .child(bottom),
                    ),
            )
            .child(layout::round_corners(backdrop, theme.border));
        let main = div()
            .relative()
            .key_context(crate::ui::keymap::WINDOW)
            .size_full()
            .flex()
            .flex_col()
            // of no size, so that no click lands on it: it only gives the window's own focus a
            // place under these actions
            .child(div().absolute().size_0().track_focus(&self.focus))
            .on_action(cx.listener(|this, _: &CommandPalette, w, cx| this.commands(w, cx)))
            .on_action(cx.listener(|this, _: &QuickOpen, w, cx| this.quick_open(w, cx)))
            .on_action(cx.listener(|this, _: &GoToPage, w, cx| this.go_page(w, cx)))
            .on_action(cx.listener(|this, _: &GoBack, w, cx| this.back(w, cx)))
            .on_action(cx.listener(|this, _: &GoForward, w, cx| this.forward(w, cx)))
            .on_action(cx.listener(|this, _: &ToggleBookmark, w, cx| this.bookmark(w, cx)))
            .on_action(cx.listener(|this, _: &ShowBookmarks, w, cx| this.bookmarks(w, cx)))
            .on_action(cx.listener(|this, _: &GitStage, w, cx| this.git_stage(w, cx)))
            .on_action(cx.listener(|this, _: &GitConflicts, w, cx| this.git_conflicts(w, cx)))
            .on_action(cx.listener(|this, _: &GitHistory, w, cx| this.git_history(w, cx)))
            .on_action(cx.listener(|this, _: &GitDiff, w, cx| this.git_diff(w, cx)))
            .on_action(cx.listener(|this, _: &ShowThreads, w, cx| this.show_threads(w, cx)))
            .on_action(cx.listener(|this, _: &StartThread, w, cx| this.start_thread(w, cx)))
            .on_action(cx.listener(|this, _: &SetReviewer, w, cx| this.set_reviewer(w, cx)))
            .on_action(cx.listener(|this, _: &ReviewChanges, w, cx| this.review_changes(w, cx)))
            .on_action(cx.listener(|this, _: &PageThumbnails, w, cx| this.thumbnails(w, cx)))
            .on_action(cx.listener(|this, _: &ContentLibrary, w, cx| this.library(w, cx)))
            .on_action(cx.listener(|this, _: &SaveContent, w, cx| this.save_content(w, cx)))
            .on_action(
                cx.listener(|this, _: &PasteSpreadsheet, w, cx| this.paste_spreadsheet(w, cx)),
            )
            .on_action(cx.listener(|this, _: &DocumentHealth, w, cx| this.health(w, cx)))
            .on_action(cx.listener(|this, _: &VersionHistory, w, cx| this.versions(w, cx)))
            .on_action(cx.listener(|this, _: &SaveCheckpoint, w, cx| this.save_checkpoint(w, cx)))
            .on_action(cx.listener(|this, _: &Save, window, cx| {
                this.apply_label(window, cx);
                this.with_doc(cx, |d, cx| d.save(cx))
            }))
            // (a text field has its own)
            .on_action(cx.listener(|this, _: &Undo, window, cx| {
                if dialog::in_field(window) {
                    return cx.propagate();
                }
                this.with_doc(cx, |d, cx| d.undo(window, cx))
            }))
            .on_action(cx.listener(|this, _: &Redo, window, cx| {
                if dialog::in_field(window) {
                    return cx.propagate();
                }
                this.with_doc(cx, |d, cx| d.redo(window, cx))
            }))
            .on_action(
                cx.listener(|this, _: &CloseTab, window, cx| this.close(this.active, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Export, _, cx| this.export(cx)))
            .on_action(cx.listener(|this, _: &Recompile, window, cx| this.recompile(window, cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                this.with_doc(cx, |d, cx| d.zoom_step(1, window, cx))
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                this.with_doc(cx, |d, cx| d.zoom_step(-1, window, cx))
            }))
            .on_action(cx.listener(|this, _: &ZoomReset, window, cx| {
                this.with_doc(cx, |d, cx| d.set_zoom(1.0, None, window, cx))
            }))
            .on_action(cx.listener(|this, _: &ToggleSource, window, cx| {
                this.with_doc(cx, |d, cx| {
                    let on = !d.source_mode;
                    d.set_source_mode(on, window, cx)
                })
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_left(cx)))
            .on_action(
                cx.listener(|this, _: &SearchProject, window, cx| this.open_search(window, cx)),
            )
            .on_action(cx.listener(|this, _: &FitWidth, window, cx| {
                this.with_doc(cx, |d, cx| {
                    d.fit_width(window, cx);
                })
            }))
            .on_action(
                cx.listener(|this, _: &InsertLink, window, cx| this.open_link_dialog(window, cx)),
            )
            // the Insert menu: what the Insert tab does, for the keyboard and the menu bar
            .on_action(cx.listener(|this, _: &InsertPicture, _, cx| this.choose_picture(cx)))
            .on_action(cx.listener(|this, _: &InsertTable, _, cx| {
                this.with_doc(cx, |d, cx| d.insert_table(3, 3, cx))
            }))
            .on_action(cx.listener(|this, _: &InsertMath, window, cx| {
                this.with_doc(cx, |d, cx| d.insert_math(window, cx))
            }))
            .on_action(cx.listener(|this, _: &InsertEquation, window, cx| {
                this.with_doc(cx, |d, cx| d.insert_display_math(window, cx))
            }))
            .on_action(cx.listener(|this, _: &InsertFootnote, window, cx| {
                this.with_doc(cx, |d, cx| d.insert_footnote(window, cx))
            }))
            .on_action(cx.listener(|this, _: &InsertCrossReference, window, cx| {
                this.open_reference_picker(window, cx)
            }))
            .on_action(cx.listener(|this, _: &InsertCitation, window, cx| {
                this.open_citation_picker(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &InsertPageBreak, _, cx| this.insert_block("\\newpage", cx)),
            )
            .on_action(cx.listener(|this, _: &InsertContents, _, cx| {
                this.insert_block("\\tableofcontents", cx)
            }))
            .on_action(|_: &MinimizeWindow, window, _| window.minimize_window())
            .on_action(|_: &ZoomWindow, window, _| window.zoom_window())
            .on_action(|_: &ToggleFullScreen, window, _| window.toggle_fullscreen())
            .on_action(cx.listener(|this, _: &ToggleInspector, w, cx| this.toggle_right(w, cx)))
            .on_action(
                cx.listener(|this, _: &ToggleTerminal, window, cx| {
                    this.toggle_terminal(window, cx)
                }),
            )
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, w, cx| {
                if ev.keystroke.key == "escape" {
                    if this.doc().is_some_and(|d| d.read(cx).reading.is_some()) {
                        this.exit_reader(w, cx);
                    } else if this.focus_mode {
                        this.focus_mode = false;
                        cx.notify();
                    }
                }
            }))
            .when_some(reading_doc.clone(), |d, doc| d.child(self.reader(&doc, cx)))
            .when(reading_doc.is_none(), |d| {
                d.child(self.render_title_bar(window, cx))
                    // the project panel on the backdrop, the document's card beside it with the
                    // status bar under it
                    .child(
                        div().flex_1().min_h_0().child(
                            layout::bare_split("workspace")
                                .child(
                                    resizable_panel()
                                        .size(px(260.0))
                                        .size_range(px(160.0)..px(640.0))
                                        .visible(left_part > 0.0)
                                        .ml(px((left_part - 1.0) * self.fit.left_w.get()))
                                        .child(
                                            div()
                                                .relative()
                                                .size_full()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(leave),
                                                )
                                                .child(self.render_sidebar(window, cx))
                                                .children(self.tour_mark("files"))
                                                .child(layout::measure(self.fit.left_w.clone())),
                                        ),
                                )
                                .child(
                                    resizable_panel().child(
                                        div().size_full().flex().flex_col().child(card).child(
                                            div()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(leave),
                                                )
                                                .child(self.render_status_bar(cx)),
                                        ),
                                    ),
                                ),
                        ),
                    )
                    .children(self.render_tour(window, cx))
            });
        // the notifications in the pages' corner, clear of the panel under them and the sidebar
        let below = if self.bottom.is_some() {
            self.fit.bottom_h.get()
        } else {
            0.0
        };
        let beside = if right { self.fit.right_w.get() } else { 0.0 };
        // a dialog may need the whole of a small window: what the notices say waits for it to close
        let notices = (!window.has_active_dialog(cx)).then(|| {
            let mut corner = notices::corner(below, beside, window);
            corner.bottom -= self.fit.notices.down();
            dialog::toaster(corner, window)
        });
        dialog::window_root(cx)
            .bg(backdrop)
            .child(main)
            .children(dialog::layers(window, cx))
            .children(notices)
    }
}

/// The Settings window, while it is open.
pub(crate) struct SettingsWindow(
    AnyWindowHandle,
    pub(crate) WeakEntity<settings::SettingsView>,
);

impl Global for SettingsWindow {}

/// The Settings window in front, opened if it is not.
pub fn open_settings(cx: &mut App) {
    open_settings_at(None, cx)
}

/// The same, on the page called `page`.
pub fn open_settings_at(page: Option<&'static str>, cx: &mut App) {
    if let Some(SettingsWindow(window, view)) = cx.try_global() {
        let (window, view) = (*window, view.clone());
        let shown = window.update(cx, |_, window, cx| {
            window.activate_window();
            view.update(cx, |view, cx| view.show(page, cx))
        });
        if matches!(shown, Ok(Ok(()))) {
            return;
        }
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(860.0), px(620.0)), cx)),
        ..TitleBar::window_options()
    };
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| {
            let mut view = settings::SettingsView::new(window, cx);
            view.show(page, cx);
            view
        })
    });
    cx.spawn(async move |cx| {
        if let Ok((window, view)) = opened.await {
            cx.update(|cx| cx.set_global(SettingsWindow(window, view.downgrade())));
        }
    })
    .detach();
}
