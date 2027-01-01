// What must not be missed (a failed save, rtex stopping, an export done) as notifications in
// the pages' bottom-right corner, each with the action that answers it, and taken back once
// it is no longer so; the status bar keeps showing the same message, where it is easily missed.
// They never take focus from typing, except a file's first failed save: the edits are then only
// in the window, so it asks, as a Mac document app does.
use super::*;
use crate::ui::clip;
use crate::ui::dialog::WindowExt;
use crate::ui::editor::{Kept, Notice};
use beui::animated_toast_stack::{Toast, ToastId, ToastStatus};
use gpui_kit::component::scroll::ScrollableElement as _;
use std::cell::Cell;

/// Room above the status bar for the notifications, and from the pages' right edge.
const ABOVE_STATUS_BAR: f32 = STATUS_BAR_H + 12.0;
const EDGE: f32 = 16.0;

/// The longest message in the dialog about a failed save.
const MESSAGE_MAX: usize = 240;
/// How tall a message in the corner gets before it scrolls: LaTeX's errors can run on.
const MESSAGE_H: f32 = 180.0;

/// How the notices stand when there are more than the window is tall: the wheel over one brings
/// down those above its top.
#[derive(Default)]
pub(super) struct Stack {
    /// How far they are brought down.
    down: Cell<Pixels>,
    /// The highest one's top, as last drawn.
    top: Cell<Pixels>,
}

impl Stack {
    /// How far down to draw them: less than before if some have gone.
    pub(super) fn down(&self) -> Pixels {
        let free = (self.top.replace(Pixels::MAX) - px(EDGE)).max(px(0.0));
        self.down.set((self.down.get() - free).max(px(0.0)));
        self.down.get()
    }

    /// Whether the wheel moved them, or could have.
    fn wheel(&self, by: Pixels) -> bool {
        let (down, over) = (self.down.get(), px(EDGE) - self.top.get());
        let most = down + over.max(px(0.0));
        self.down.set((down + by).clamp(px(0.0), most));
        most > px(0.0)
    }
}

impl Workspace {
    /// Show what `doc` has to tell, emptying its queue.
    pub(super) fn show_notices(
        &mut self,
        doc: &Entity<Doc>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (path, notices) =
            doc.update(cx, |d, _| (d.path.clone(), std::mem::take(&mut d.notices)));
        for n in notices {
            // the tour's last step waits for a PDF made
            if let (Some(t), Notice::Exported { path: Some(_), .. } | Notice::PdfKept(_)) =
                (&mut self.tour, &n)
            {
                t.since.exported = true;
            }
            self.show_notice(doc.downgrade(), &path, n, window, cx);
        }
    }

    /// Edits that were kept aside when their file could not be saved, and where; or the PDF that
    /// an export as the app quit did not replace.
    pub(super) fn show_kept(&self, kept: Kept, window: &mut Window, cx: &mut App) {
        let pdf = |p: &PathBuf| p.extension().is_some_and(|e| e == "pdf");
        let title = match kept.path.as_ref().is_some_and(pdf) {
            true => "The old PDF was kept",
            false => "Unsaved edits kept",
        };
        let note = note(ToastStatus::Warning, kept.message.clone())
            .title(title)
            .id(notice_id(&kept.message, window));
        let label = if kept.path.is_some() {
            "Show"
        } else {
            "Dismiss"
        };
        let note = with_action(note, label, move |_, cx| {
            if let Some(path) = &kept.path {
                cx.reveal_path(path);
            }
        });
        self.push(note, window, cx);
    }

    fn show_notice(
        &mut self,
        doc: WeakEntity<Doc>,
        path: &str,
        n: Notice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file = file_name(path);
        let window_name = dialog::toaster_of(window);
        let key = |kind: &str| ToastId::from(format!("{window_name}:{kind}:{path}"));
        // the problems of this file: its tab first, which may not be the one shown
        let problems = {
            let (ws, doc) = (cx.entity().downgrade(), doc.clone());
            move |window: &mut Window, cx: &mut App| {
                let _ = ws.update(cx, |this, cx| {
                    if let Some(ix) = doc
                        .upgrade()
                        .and_then(|d| this.tabs.iter().position(|t| *t == d))
                    {
                        this.activate(ix, cx);
                    }
                    this.bottom = Some(chrome::Bottom::Problems);
                    cx.notify();
                });
                window.refresh();
            }
        };
        let note = match n {
            Notice::Recovery => note(
                ToastStatus::Warning,
                "Open File → Version History to compare and restore the draft.",
            )
            .title(format!("Recovered edits for {file}"))
            .id(key("recovery")),
            Notice::SaveFailed(_) | Notice::Deleted => {
                type Run = fn(&mut Doc, &mut Context<Doc>);
                let (why, label, run) = match n {
                    Notice::SaveFailed(why) => (why, "Try Again", Doc::save as Run),
                    _ => (
                        "The file was deleted on disk".to_string(),
                        "Write File Again",
                        Doc::write_again as Run,
                    ),
                };
                // asked once per file; after that (autosave fails again at each pause) the
                // corner says it, so a dialog never keeps coming back while typing
                if self.save_alerted.insert(path.to_string()) && !window.has_active_dialog(cx) {
                    return save_alert(doc, &file, &why, (label, run), window, cx);
                }
                with_action(
                    note(
                        ToastStatus::Error,
                        format!("{why}. Your edits are only in this window until the file saves."),
                    )
                    .title(format!("Couldn’t save {file}"))
                    .id(key("save")),
                    label,
                    move |_, cx| {
                        let _ = doc.update(cx, run);
                    },
                )
            }
            Notice::EngineMissing(why) => with_action(
                note(ToastStatus::Error, why)
                    .title("rtex couldn’t start")
                    .id(key("engine")),
                "Open Settings",
                |_, cx| open_settings_at(Some("Typesetting"), cx),
            ),
            Notice::EngineStopped(tail) => {
                let after = format!("{file}’s pages won’t update until it restarts.");
                let message = match tail.trim() {
                    "" => after,
                    last => format!("{after} Its last message: “{last}”"),
                };
                with_action(
                    note(ToastStatus::Error, message)
                        .title("rtex stopped")
                        .id(key("engine")),
                    "Restart",
                    move |window, cx| {
                        let _ = doc.update(cx, |d, cx| d.recompile(window, cx));
                    },
                )
            }
            Notice::TypesetFailed(why) => {
                let known = why.is_some();
                let why = why.map_or(String::new(), |why| format!("{why} "));
                let note = with_action(
                    note(
                        ToastStatus::Warning,
                        format!(
                            "{why}The pages still show the document from before it. Undo it, or fix the TeX."
                        ),
                    )
                    .title("LaTeX couldn’t typeset your last change")
                    .id(key("typeset")),
                    "Undo",
                    move |window, cx| {
                        let _ = doc.update(cx, |d, cx| d.undo(window, cx));
                    },
                );
                if known {
                    with_action(note, "Show Problems", problems)
                } else {
                    note
                }
            }
            // no longer so: what said it goes by itself (and a later failed save asks again)
            Notice::Typeset => return Toast::dismiss(key("typeset"), cx),
            Notice::EngineRunning => return Toast::dismiss(key("engine"), cx),
            Notice::Saved => {
                self.save_alerted.remove(path);
                return Toast::dismiss(key("save"), cx);
            }
            Notice::Exported {
                path: Some(pdf),
                ok,
            } => {
                let (name, folder) = (file_name(&pdf), folder_name(&pdf));
                let note = if ok {
                    note(ToastStatus::Success, format!("Saved in {folder}"))
                        .title(format!("Exported {name}"))
                } else {
                    note(ToastStatus::Warning, format!(
                        "Saved in {folder}. Parts may be wrong: Problems lists what LaTeX reported."
                    ))
                    .title(format!("Exported {name}, with LaTeX errors"))
                }
                .id(key("export"));
                if !ok {
                    with_action(note, "Show Problems", problems)
                } else if settings::AppSettings::get(cx).open_after_export {
                    // opened already: nothing more to offer
                    note
                } else {
                    // done, so it goes by itself; hovering it holds it for the button
                    with_action(note, "Open PDF", move |_, cx| {
                        cx.open_with_system(Path::new(&pdf))
                    })
                    .duration(DONE)
                }
            }
            Notice::Exported { path: None, .. } => with_action(
                note(
                    ToastStatus::Error,
                    "LaTeX made none. Fix the errors in Problems, then export again.",
                )
                .title("Couldn’t export the PDF")
                .id(key("export")),
                "Show Problems",
                problems,
            ),
            Notice::PdfKept(pdf) => with_action(
                note(
                    ToastStatus::Warning,
                    "The new one has LaTeX errors. Fix them in Problems, then export again, or export under another name.",
                )
                .title(format!("Kept the old {}", file_name(&pdf)))
                .id(key("export")),
                "Show Problems",
                problems,
            ),
            Notice::Failed { what, why } => failed(what, why, window),
        };
        self.push(note, window, cx);
    }

    /// A failure of the workspace's own (a file it could not create, rename, move…).
    pub(super) fn notify_failed(
        &mut self,
        what: String,
        why: String,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.push(failed(what, why, window), window, cx);
    }

    /// Files moved or renamed: said for a while, with a button that takes it back.
    pub(super) fn notify_undoable(
        &mut self,
        what: String,
        more: String,
        this: WeakEntity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let note = note(ToastStatus::Success, more)
            .id(notice_id("files", window))
            .title(what);
        let note = with_action(note, "Undo", move |window, cx| {
            let _ = this.update(cx, |this, cx| this.undo_files(window, cx));
        });
        self.push(note.duration(DONE), window, cx);
    }

    fn push(&self, note: Note, window: &mut Window, cx: &mut App) {
        #[cfg(test)]
        TOLD.with_borrow_mut(|told| *told += &format!("{}: {}\n", note.title, note.message));
        note.toast(self.fit.notices.clone())
            .toaster(dialog::toaster_of(window))
            .show(cx);
    }
}

// What the notices said in this test, a line each: a toast does not give its words back.
#[cfg(test)]
thread_local! {
    pub(super) static TOLD: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// A failure with nothing to do about it: it stays until dismissed, with a button for that.
fn failed(what: String, why: String, window: &Window) -> Note {
    with_action(
        note(ToastStatus::Error, why)
            .id(notice_id(&what, window))
            .title(what),
        "Dismiss",
        |_, _| {},
    )
}

/// A file's first failed save: a dialog, as a Mac document app asks, since the edits are only in
/// the window.
fn save_alert(
    doc: WeakEntity<Doc>,
    file: &str,
    why: &str,
    (label, run): (&'static str, fn(&mut Doc, &mut Context<Doc>)),
    window: &mut Window,
    cx: &mut App,
) {
    let (title, description) = (
        format!("Couldn’t save {file}"),
        clip(
            &format!("{why}. Your edits are still in this window, but not on disk."),
            MESSAGE_MAX,
        ),
    );
    window.open_dialog(cx, move |alert, _, _| {
        let doc = doc.clone();
        alert
            .title(title.clone())
            .description(description.clone())
            .question()
            .action(
                Button::new("save-alert-ok")
                    .label(label)
                    .primary()
                    .on_click(move |_, window, cx| {
                        let _ = doc.update(cx, run);
                        window.close_dialog(cx);
                    }),
            )
            .action(dialog::cancel("save-alert-cancel").label("Not Now"))
    });
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or(path.to_string(), |f| f.to_string_lossy().to_string())
}

/// The name of the folder `path` is in (the whole path would run past the notification).
fn folder_name(path: &str) -> String {
    Path::new(path)
        .parent()
        .and_then(|p| p.file_name())
        .map_or("the file’s folder".into(), |f| {
            f.to_string_lossy().to_string()
        })
}

/// How long a notice of something done stays.
const DONE: std::time::Duration = std::time::Duration::from_secs(8);

/// A notice: a toast that shows the whole of its message, which beui's own cuts to two lines, and
/// its title, which it cuts to one.
struct Note {
    id: ToastId,
    status: ToastStatus,
    title: SharedString,
    message: SharedString,
    duration: std::time::Duration,
    actions: Vec<Answer>,
}

type Answer = (&'static str, Rc<dyn Fn(&mut Window, &mut App)>);

fn note(status: ToastStatus, message: impl Into<SharedString>) -> Note {
    let stays = status != ToastStatus::Success;
    Note {
        id: "".into(),
        status,
        title: "".into(),
        message: message.into(),
        // zero: until it is dismissed
        duration: if stays {
            std::time::Duration::ZERO
        } else {
            DONE
        },
        actions: vec![],
    }
}

impl Note {
    fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    fn id(mut self, id: ToastId) -> Self {
        self.id = id;
        self
    }

    fn duration(mut self, duration: std::time::Duration) -> Self {
        self.duration = duration;
        self
    }

    fn toast(self, stack: Rc<Stack>) -> Toast {
        let (id, status, actions) = (self.id.clone(), self.status, self.actions);
        let (title, message) = (self.title.clone(), self.message.clone());
        // (its title and description are what VoiceOver announces)
        Toast::custom(move |window, cx| {
            // as wide as beui's own
            let width = px(360.0).min(window.viewport_size().width - px(32.0));
            let scroll = window.use_keyed_state("message", cx, |_, _| ScrollHandle::new());
            let scroll = scroll.read(cx).clone();
            let words = (title.clone(), message.clone());
            face(&id, status, words, &actions, scroll, stack.clone(), cx).w(width)
        })
        .id(self.id)
        .status(status)
        .title(self.title)
        .description(self.message)
        .duration(self.duration)
    }
}

/// What a notice looks like: beui's toast, as tall as its words need, its buttons under them.
fn face(
    id: &ToastId,
    status: ToastStatus,
    (title, message): (SharedString, SharedString),
    actions: &[Answer],
    scroll: ScrollHandle,
    stack: Rc<Stack>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let (icon, color) = match status {
        ToastStatus::Success => ("icons/circle-check.svg", theme.success),
        ToastStatus::Warning => ("icons/triangle-alert.svg", theme.warning),
        _ => ("icons/circle-x.svg", theme.danger),
    };
    let close = |id: &ToastId| {
        let id = id.clone();
        move |cx: &mut App| Toast::dismiss(&id, cx)
    };
    let buttons = actions
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, (label, run))| {
            let close = close(id);
            Button::new(("notice-action", i))
                .debug_selector(move || match i {
                    0 => "notice-action".into(),
                    i => format!("notice-action-{i}"),
                })
                .small()
                .label(label)
                .on_click(move |_, window, cx| {
                    run(window, cx);
                    close(cx);
                })
        });
    let close = close(id);
    let selector = format!("notice: {title}");
    let (long, highest) = (scroll.clone(), stack.clone());
    let measure = move |at: Bounds<Pixels>, _: &mut Window, _: &mut App| {
        highest.top.set(highest.top.get().min(at.top()));
    };
    // (the wheel comes here after the message has scrolled)
    let message = div()
        .relative()
        .on_scroll(move |_, _, cx| {
            if long.max_offset().y > px(0.0) {
                cx.stop_propagation();
            }
        })
        .child(
            div()
                .id("message")
                .max_h(px(MESSAGE_H))
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .text_color(theme.muted_foreground)
                .child(message),
        )
        .vertical_scrollbar(&scroll);
    div()
        .debug_selector(move || selector)
        .relative()
        // (its border's outer edge)
        .child(canvas(measure, |_, _, _, _| {}).absolute().inset(px(-1.0)))
        .on_scroll(move |event, window, cx| {
            if stack.wheel(event.delta.pixel_delta(window.line_height()).y) {
                window.refresh();
                cx.stop_propagation();
            }
        })
        .flex()
        .gap_2()
        .py(px(10.0))
        .pl_3()
        .pr_2()
        .rounded(px(16.0))
        .border_1()
        .border_color(theme.input)
        .bg(theme.background)
        .text_color(theme.foreground)
        .text_size(px(13.0))
        .line_height(px(18.0))
        .child(
            Icon::default()
                .path(icon)
                .size_4()
                .mt(px(1.0))
                .flex_none()
                .text_color(color),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(message)
                .when(!actions.is_empty(), |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1p5()
                            .pt_1p5()
                            .children(buttons),
                    )
                }),
        )
        .child(
            Button::new("notice-close")
                .ghost()
                .xsmall()
                .icon(Icon::default().path("icons/x.svg"))
                .accessibility_label("Dismiss notification")
                .on_click(move |_, _, cx| close(cx)),
        )
}

/// `note` with a button (one more) that runs `run` and closes it. It stays until answered or closed.
fn with_action(
    note: Note,
    label: &'static str,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> Note {
    let mut note = note.duration(std::time::Duration::ZERO);
    note.actions.push((label, Rc::new(run)));
    note
}

/// The name of a window's notice about `key`: a new one replaces the last.
fn notice_id(key: &str, window: &Window) -> ToastId {
    ToastId::from(format!("{}:{key}", dialog::toaster_of(window)))
}

/// Where the notices go: the corner of the pages, above the status bar and the panel under them
/// (`below` px tall) and left of the sidebar (`beside` px wide); never so far left that one runs
/// out of the window.
pub(super) fn corner(below: f32, beside: f32, window: &Window) -> Edges<Pixels> {
    const WIDTH: f32 = 380.0;
    let room = f32::from(window.viewport_size().width) - WIDTH - 2.0 * EDGE;
    Edges {
        bottom: px(ABOVE_STATUS_BAR + below),
        right: px(EDGE + beside.min(room).max(0.0)),
        top: px(EDGE),
        left: px(EDGE),
    }
}

// unix: the test takes write permission away with a Unix mode
#[cfg(all(test, unix))]
mod e2e {
    use super::super::Workspace;
    use crate::ui::dialog::WindowExt;
    use crate::ui::settings::AppSettings;
    use beui::animated_toast_stack::Toast;
    use gpui_kit::{AppContext, TestAppContext, WindowOptions, px};
    use std::os::unix::fs::PermissionsExt;

    /// A failed save is not missed: the first time, a dialog asks to try again; after that (an
    /// autosave failing at each pause) a notification in the pages' bottom-right corner, clear of
    /// the status bar and the panel under the pages, says it instead of the dialog coming back. A plain-text file: no rtex needed.
    #[gpui_kit::test]
    fn a_failed_save_is_not_missed(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-notice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("notes.txt");
        std::fs::write(&file, "notes\n").unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        // as the app opens it: in a Root, which draws dialogs and notifications
        let d = dir.clone();
        let opening = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| {
                cx.new(|cx| Workspace::new(d, Some("notes.txt".into()), window, cx))
            })
        });
        let (window, ws) = cx.foreground_executor().block_test(opening).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
        // in front, as the window being worked in is (it sets where notifications go)
        cx.update_window(window, |_, window, _| window.activate_window())
            .unwrap();
        let fail_a_save = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let doc = ws.read(cx).tabs[0].clone();
                doc.update(cx, |d, cx| {
                    d.type_at_start("more ", cx);
                    d.save(cx);
                });
            });
            cx.run_until_parked();
        };
        fail_a_save(cx);
        let asked = cx
            .update_window(window, |_, window, cx| window.has_active_dialog(cx))
            .unwrap();
        assert!(asked, "the first failed save asks");
        cx.update_window(window, |_, window, cx| window.close_dialog(cx))
            .unwrap();
        // the panel under the pages open: the notification goes above it
        cx.update(|cx| {
            ws.update(cx, |this, cx| {
                this.bottom = Some(super::super::chrome::Bottom::Problems);
                cx.notify();
            })
        });
        cx.run_until_parked();
        fail_a_save(cx);
        // after its entrance (it slides in)
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, window, cx| {
            assert!(
                !window.has_active_dialog(cx),
                "the dialog does not come back"
            );
            assert_eq!(Toast::all(cx).len(), 1, "a notification says it");
            let fit = &ws.read(cx).fit;
            let panel = fit.bottom_h.get();
            assert!(panel > 50.0, "the panel was measured: {panel:?}");
            let corner = super::corner(panel, fit.right_w.get(), window);
            assert!(
                corner.bottom > px(super::super::STATUS_BAR_H + panel),
                "clear of the status bar and the panel ({panel:?}): {corner:?}"
            );
        })
        .unwrap();
        // fixed, and saved: the notification goes (it would say the edits are not on disk), and
        // a later failure asks again
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        cx.update(|cx| {
            let doc = ws.read(cx).tabs[0].clone();
            doc.update(cx, |d, cx| {
                d.dirty = true;
                d.save(cx);
            });
        });
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, _, cx| {
            assert!(Toast::all(cx).is_empty(), "taken back");
        })
        .unwrap();
        assert!(cx.read(|cx| ws.read(cx).save_alerted.is_empty()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::super::search::tests::{project, untouched};
    use crate::ui::dialog::WindowExt;
    #[cfg(debug_assertions)]
    use crate::ui::editor::Notice;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt;

    /// A file deleted while open: the dialog's button writes it again, and after Not Now the
    /// next save still offers it, in the corner.
    #[gpui_kit::test]
    fn a_deleted_file_can_be_written_again(cx: &mut TestAppContext) {
        let dir = project("deleted", &[("notes.txt", b"words")]);
        let file = dir.join("notes.txt");
        let (ws, cx) = untouched(&dir, Some("notes.txt"), cx);
        let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
        let save = |cx: &mut gpui_kit::VisualTestContext| {
            doc.update(cx, |d, cx| {
                d.type_at_start("more ", cx);
                d.save(cx);
            });
            cx.run_until_parked();
            assert!(!file.exists());
        };
        let asked = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| window.has_active_dialog(cx))
        };
        std::fs::remove_file(&file).unwrap();
        save(cx);
        assert!(asked(cx));
        cx.update(|window, cx| window.simulate_next_frame(cx));
        // the dialog's button takes Enter as a button does, when the key is let go
        cx.update(|window, cx| window.press("enter", cx));
        cx.run_until_parked();
        assert!(!asked(cx));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "more words");
        // once more, not now
        std::fs::remove_file(&file).unwrap();
        save(cx);
        assert!(asked(cx));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(!asked(cx) && !file.exists());
        save(cx);
        assert!(!asked(cx));
        let shown = cx.update(|_, cx| beui::animated_toast_stack::Toast::all(cx).len());
        assert_eq!(shown, 1, "the corner offers it");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The notice that LaTeX failed leads to the list of problems.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn a_failure_leads_to_the_problems(cx: &mut TestAppContext) {
        // (a file no rtex typesets, which would have its own say)
        let dir = project("failure", &[("notes.txt", b"words")]);
        let (ws, cx) = untouched(&dir, Some("notes.txt"), cx);
        ws.update_in(cx, |ws, window, cx| {
            let doc = ws.doc().unwrap().clone();
            let failed = Notice::TypesetFailed(Some("one.tex, line 4: Missing $.".into()));
            doc.update(cx, |d, _| d.notices.push(failed));
            ws.show_notices(&doc, window, cx);
        });
        cx.run_until_parked();
        let at = cx.debug_bounds("notice-action-1").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("close-problems").is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// An error in another file of the paper is named, and opens that file at its line, also from
    /// a chapter to the main file, in a folder of the project.
    #[gpui_kit::test]
    fn a_problem_opens_the_file_it_is_in(cx: &mut TestAppContext) {
        let main =
            "\\documentclass{report}\n\\begin{document}\n\\include{parts/one}\n\\end{document}\n";
        let dir = project(
            "problems",
            &[
                ("paper/main.tex", main.as_bytes()),
                (
                    "paper/parts/one.tex",
                    b"% !TEX root = ../main.tex\nOne\n\nTwo \\nosuch\n",
                ),
            ],
        );
        let [main, one] = ["paper/main.tex", "paper/parts/one.tex"];
        for (shown, file, line, path, text, said) in [
            (
                main,
                "./parts/one.tex",
                4,
                one,
                "Two",
                "paper/parts/one.tex, line 4: Bad.",
            ),
            (
                main,
                "./paper/parts/one.tex",
                2,
                one,
                "One",
                "paper/parts/one.tex, line 2: Bad.",
            ),
            (main, "./main.tex", 3, main, "", "Line 3: Bad."),
            (
                one,
                "./main.tex",
                2,
                main,
                "\\begin",
                "paper/main.tex, line 2: Bad.",
            ),
        ] {
            let (ws, cx) = untouched(&dir, Some(shown), cx);
            let problem = crate::engine::Diagnostic {
                severity: "error".into(),
                file: Some(file.into()),
                line: Some(line),
                message: "Bad.".into(),
                context: None,
            };
            ws.update_in(cx, |ws, window, cx| {
                let doc = ws.doc().unwrap().clone();
                doc.update(cx, |d, _| {
                    d.problems = vec![problem.clone()];
                    assert_eq!(d.first_error().as_deref(), Some(said));
                });
                ws.show_problem(&problem, window, cx);
                let d = ws.doc().unwrap().read(cx);
                assert_eq!(d.path, path);
                // (one already shown only scrolls there)
                let at = d.review_anchor(cx).start;
                assert!(d.source[at..].starts_with(text), "{at}");
            });
        }
        // a class of TeX's own is no file of the paper
        let (ws, cx) = untouched(&dir, Some(main), cx);
        ws.update_in(cx, |ws, window, cx| {
            let elsewhere = crate::engine::Diagnostic {
                severity: "error".into(),
                file: Some("/usr/share/x.cls".into()),
                line: Some(1),
                message: "Bad.".into(),
                context: None,
            };
            ws.show_problem(&elsewhere, window, cx);
            assert_eq!(ws.status, "/usr/share/x.cls is not a file of this project");
        });
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// With rtex: the names LaTeX gives are found. `cargo test the_names_latex -- --ignored`.
    #[gpui_kit::test]
    #[ignore]
    fn the_names_latex_gives_are_found(cx: &mut TestAppContext) {
        let main = "\\documentclass{report}\n\\begin{document}\nText.\n\n\\input{parts/one}\n\\end{document}\n";
        let dir = project(
            "names",
            &[
                ("paper/main.tex", main.as_bytes()),
                (
                    "paper/parts/one.tex",
                    b"% !TEX root = ../main.tex\nOne\n\nTwo \\nosuch\n",
                ),
            ],
        );
        crate::engine::configure("", "/Library/TeX/texbin");
        let (ws, cx) = untouched(&dir, Some("paper/main.tex"), cx);
        let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while cx.read(|cx| doc.read(cx).problems.is_empty()) {
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(20));
            cx.run_until_parked();
        }
        cx.read(|cx| {
            let d = doc.read(cx);
            assert_eq!(
                d.problem_place(&d.problems[0]),
                Some(("paper/parts/one.tex".into(), 3)),
                "{:?}",
                d.problems
            );
        });
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Several notices at once are all in view, the first too, and one that takes the place of
    /// another leaves nothing of it: no "Show Problems" on an export that went well.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn notices_all_show_and_replace_each_other_whole(cx: &mut TestAppContext) {
        let dir = project("notices", &[("notes.txt", b"words")]);
        let (ws, cx) = untouched(&dir, Some("notes.txt"), cx);
        cx.update(|_, cx| {
            crate::ui::settings::AppSettings::set(cx, |s| s.open_after_export = true)
        });
        let tell = |cx: &mut gpui_kit::VisualTestContext, notices: Vec<Notice>| {
            ws.update_in(cx, |ws, window, cx| {
                let doc = ws.doc().unwrap().clone();
                doc.update(cx, |d, _| d.notices.extend(notices));
                ws.show_notices(&doc, window, cx);
            });
            cx.run_until_parked();
        };
        let exported = |path: Option<&str>| Notice::Exported {
            path: path.map(String::from),
            ok: path.is_some(),
        };
        tell(cx, vec![exported(None)]);
        assert!(cx.debug_bounds("notice-action").is_some());
        tell(cx, vec![exported(Some("/tmp/notes.pdf"))]);
        assert!(cx.debug_bounds("notice: Exported notes.pdf").is_some());
        assert!(cx.debug_bounds("notice-action").is_none());
        let failed = |what: &str| Notice::Failed {
            what: what.into(),
            why: "The disk is full".into(),
        };
        tell(cx, ["a", "b", "c", "d"].map(failed).into());
        for notice in ["notice: a", "notice: b", "notice: c", "notice: d"] {
            assert!(cx.debug_bounds(notice).is_some(), "{notice} is not in view");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Of more notices than the window is tall the wheel brings down the oldest, whose words are
    /// all there; closing the others brings it back up.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn the_oldest_of_many_notices_is_reached(cx: &mut TestAppContext) {
        use beui::animated_toast_stack::Toast;
        use gpui_kit::{Pixels, ScrollDelta, ScrollEvent, VisualTestContext, point, px, size};
        const LONG: &str = "notice: long";
        let dir = project("many-notices", &[("notes.txt", b"words")]);
        let (ws, cx) = untouched(&dir, Some("notes.txt"), cx);
        cx.simulate_resize(size(px(720.0), px(480.0)));
        let frames = |cx: &mut VisualTestContext| {
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update(|window, cx| {
                    window.refresh();
                    window.draw(cx).clear(cx);
                });
            }
        };
        let wheel = |id: &'static str, by: f32, cx: &mut VisualTestContext| {
            let position = cx.debug_bounds(id).unwrap().center();
            cx.simulate_event(ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.0), px(by))),
                ..Default::default()
            });
            frames(cx);
        };
        let why = "Undefined control sequence. ".repeat(100);
        ws.update_in(cx, |ws, w, cx| {
            ws.notify_failed("long".into(), why.clone(), w, cx);
            for i in 0..11 {
                ws.notify_failed(format!("{i}"), "The disk is full".into(), w, cx);
            }
        });
        frames(cx);
        let top = |cx: &mut VisualTestContext| cx.debug_bounds(LONG).unwrap().top();
        assert!(top(cx) < px(0.0));
        wheel("notice: 10", 5000.0, cx);
        assert_eq!(top(cx), px(super::EDGE));
        // the wheel over a long message moves the message alone
        wheel(LONG, -100.0, cx);
        assert_eq!(top(cx), px(super::EDGE));
        assert!(cx.debug_bounds(LONG).unwrap().size.height < px(300.0));
        cx.update(|_, cx| {
            for toast in Toast::all(cx).iter().skip(1) {
                Toast::dismiss(toast.get_id().unwrap(), cx);
            }
        });
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        frames(cx);
        let bottom: Pixels = cx.debug_bounds(LONG).unwrap().bottom();
        assert_eq!(bottom, px(480.0 - super::ABOVE_STATUS_BAR));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
