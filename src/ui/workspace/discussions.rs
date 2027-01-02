// Discussions travel with the project without changing printed content.
use super::{insert_tab::MatchMode, navigate::row, *};
use crate::document::review;
use crate::ui::controls::text_area;
use beui::alert::{Alert, AlertVariant};
use beui::card::{Card, CardVariant};
use beui::message_bubble::{MessageBubble, MessageBubbleVariant, MessageSide};
use beui::text::text;
use std::{cell::Cell, fs, io, ops::Range};

#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug)]
struct Thread {
    file: String,
    at: usize,
    quote: String,
    left: String,
    right: String,
    resolved: bool,
    messages: Vec<Message>,
}
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug)]
struct Message {
    author: String,
    when: String,
    text: String,
}

impl Thread {
    fn new(file: String, src: &str, range: Range<usize>) -> Self {
        let at = src.floor_char_boundary(range.start.min(src.len()));
        let end = src.floor_char_boundary(range.end.clamp(at, src.len()));
        Self {
            file,
            at,
            quote: src[at..end].into(),
            left: src[src.ceil_char_boundary(at.saturating_sub(48))..at].into(),
            right: src[end..src.floor_char_boundary((end + 48).min(src.len()))].into(),
            resolved: false,
            messages: vec![],
        }
    }
    fn position(&self, src: &str) -> Option<Range<usize>> {
        let context = format!("{}{}{}", self.left, self.quote, self.right);
        let nearest = |s: &str, offset: usize| {
            src.match_indices(s)
                .map(|(i, _)| i + offset)
                .min_by_key(|i| i.abs_diff(self.at))
        };
        let start = nearest(&context, self.left.len()).or_else(|| {
            if !self.quote.is_empty() {
                nearest(&self.quote, 0)
            } else if !self.right.is_empty() {
                nearest(&self.right, 0)
            } else {
                nearest(&self.left, self.left.len())
            }
        })?;
        Some(start..start + self.quote.len())
    }
    fn summary(&self) -> String {
        if self.quote.is_empty() {
            format!("{}│{}", self.left, self.right)
        } else {
            self.quote.clone()
        }
    }
}
fn read(root: &Path) -> io::Result<Vec<Thread>> {
    let path = root.join(".rtex-review.json");
    if path.is_symlink() {
        return Err(io::Error::other("Review file is a symbolic link"));
    }
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e),
    }
}
fn update(root: &Path, edit: impl FnOnce(&mut Vec<Thread>) -> io::Result<()>) -> io::Result<()> {
    let path = root.join(".rtex-review.json");
    let tmp = root.join(format!(".rtex-review-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        let original = read(root)?;
        let mut threads = original.clone();
        edit(&mut threads)?;
        if threads == original {
            return Ok(());
        }
        serde_json::to_writer_pretty(&mut file, &threads)?;
        file.sync_all()?;
        if read(root)? != original {
            return Err(io::Error::other(
                "Discussion changed. Reopen it and try again.",
            ));
        }
        fs::rename(&tmp, path)
    })();
    let _ = fs::remove_file(tmp);
    result
}
fn store(root: &Path, old: &Thread, new: Thread) -> io::Result<()> {
    update(root, |ts| {
        if old.messages.is_empty() {
            ts.push(new)
        } else if let Some(t) = ts.iter_mut().find(|t| *t == old) {
            *t = new
        } else {
            return Err(io::Error::other(
                "Discussion changed. Reopen it and try again.",
            ));
        }
        Ok(())
    })
}
fn brief(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(96)
        .collect()
}

/// A passage to read under what it is, scrolling past `height`.
pub(super) fn passage(what: &str, body: &str, height: f32, cx: &App) -> Card {
    let what = SharedString::from(what.to_owned());
    Card::new(what.clone())
        .variant(CardVariant::Muted)
        .px_4()
        .py_3()
        .gap_1()
        .child(
            div()
                .text_size(px(12.0))
                .text_color(cx.theme().muted_foreground)
                .child(what),
        )
        .child(
            div()
                .id("passage")
                .max_h(px(height))
                .overflow_y_scroll()
                .text_size(px(13.0))
                .child(body.trim_end_matches(['\r', '\n']).to_owned()),
        )
}

pub(super) fn decision(
    doc: Entity<Doc>,
    source: Rc<String>,
    title: String,
    passages: [(&'static str, String); 2],
    options: Vec<(&'static str, String)>,
    w: &mut Window,
    cx: &mut App,
) {
    let choices = Rc::new(options);
    widgets::open_dialog(w, cx, move |dialog, _, cx| {
        let mut dialog = dialog.title(title.clone()).w(px(640.));
        for (what, body) in &passages {
            dialog = dialog.child(passage(what, body, 170., cx));
        }
        for (i, (label, _)) in choices.iter().enumerate() {
            let (doc, source, choices) = (doc.clone(), source.clone(), choices.clone());
            dialog = dialog.action(
                Button::new(("decision", i))
                    .debug_selector(move || format!("review-{i}"))
                    .label(*label)
                    .on_click(move |_, w, cx| {
                        doc.update(cx, |d, cx| d.review_edit(&source, &choices[i].1, w, cx));
                        w.close_dialog(cx);
                    }),
            );
        }
        dialog
    });
}

impl Workspace {
    pub(super) fn review_doc(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Doc>> {
        self.status.clear();
        let Some(doc) = self.doc().filter(|d| d.read(cx).has_text()).cloned() else {
            self.status = "Open a text file first".into();
            cx.notify();
            return None;
        };
        doc.update(cx, |d, cx| {
            d.take_typed(cx);
            d.leave(w, cx)
        });
        Some(doc)
    }
    pub(super) fn set_reviewer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let id = cx.new(|cx| {
            TextField::new(w, cx)
                .with_text(self.reviewer.clone())
                .placeholder("Reviewer ID")
        });
        let ws = cx.entity().downgrade();
        let wrong = Rc::new(Cell::new(false));
        w.open_dialog(cx, move |dialog, _, _| {
            let (id, ws, wrong_set) = (id.clone(), ws.clone(), wrong.clone());
            let field = text_input(&id).aria_label("Reviewer ID").error(
                wrong
                    .get()
                    .then_some("Enter only letters and digits, up to 32 characters."),
            );
            let apply = Rc::new(move |w: &mut Window, cx: &mut App| {
                let value = id.read(cx).text().trim().to_owned();
                if value.len() > 32 || !value.chars().all(|c| c.is_ascii_alphanumeric()) {
                    wrong_set.set(true);
                    w.refresh();
                    return;
                }
                let _ = ws.update(cx, |ws, cx| {
                    ws.reviewer = value;
                    cx.notify()
                });
                w.close_dialog(cx);
            });
            let enter = apply.clone();
            dialog
                .title("Set Reviewer ID")
                .description(
                    "Use up to 32 letters (A–Z) or digits in this window. Leave blank for \
                     anonymous edits.",
                )
                .child(field.on_submit(move |_, w, cx| enter(w, cx)))
                .action(dialog::cancel("reviewer-cancel"))
                .action(
                    Button::new("reviewer")
                        .debug_selector(|| "apply-id".into())
                        .primary()
                        .label("Apply")
                        .on_click(move |_, w, cx| apply(w, cx)),
                )
        });
    }
    pub(super) fn review_changes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.review_doc(w, cx) else {
            return;
        };
        let source = Rc::new(doc.read(cx).source.clone());
        let text = source.as_ref().clone();
        let list = move || {
            review::changes(&text)
                .into_iter()
                .map(|m| {
                    let line = text[..m.at].bytes().filter(|b| *b == b'\n').count() + 1;
                    let title = if m.before.is_empty() {
                        format!("Added · {}", brief(&m.after))
                    } else if m.after.is_empty() {
                        format!("Deleted · {}", brief(&m.before))
                    } else {
                        format!("{} → {}", brief(&m.before), brief(&m.after))
                    };
                    row(
                        "Changes",
                        title,
                        format!("{} · line {line}", m.author),
                        m.at.to_string(),
                    )
                })
                .collect()
        };
        let pick = Self::chosen(cx, move |_, v, w, cx| {
            let Ok(at) = v.parse() else { return };
            let Some(m) = review::changes(&source).into_iter().find(|m| m.at == at) else {
                return;
            };
            let (Some(yes), Some(no)) = (
                review::resolve_one(&source, at, true),
                review::resolve_one(&source, at, false),
            ) else {
                return;
            };
            doc.update(cx, |d, cx| d.visit_offset(at, w, cx));
            let show = |s: String| if s.is_empty() { "(empty)".into() } else { s };
            decision(
                doc.clone(),
                source.clone(),
                format!("Change by {}", m.author),
                [("Before", show(m.before)), ("After", show(m.after))],
                vec![("Accept", yes), ("Reject", no)],
                w,
                cx,
            );
        });
        Self::show_picker(
            ("Review Changes", "No tracked changes in this file"),
            MatchMode::Words,
            list,
            pick,
            w,
            cx,
        );
    }

    pub(super) fn start_thread(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.review_doc(w, cx) else {
            return;
        };
        let d = doc.read(cx);
        self.discussion(
            Thread::new(d.path.clone(), &d.source, d.review_anchor(cx)),
            w,
            cx,
        );
    }
    pub(super) fn show_threads(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut threads = match read(&self.root) {
            Ok(v) => v,
            Err(e) => {
                self.status = format!("Cannot read discussions · {e}");
                cx.notify();
                return;
            }
        };
        if let Some(d) = self
            .doc()
            .map(|d| d.read(cx))
            .filter(|d| d.reading.is_some())
        {
            threads.retain(|t| t.file == d.path)
        }
        threads.sort_by_key(|t| t.resolved);
        let items = threads
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let first = t.messages.first()?;
                let status = if t.resolved { "Resolved" } else { "Open" };
                Some(row(
                    status,
                    format!("{} · {}", first.author, brief(&first.text)),
                    format!(
                        "{status} · {} · {} · {}",
                        t.file,
                        crate::ui::count(t.messages.len(), "message", "messages"),
                        brief(&t.summary())
                    ),
                    i.to_string(),
                ))
            })
            .collect();
        let pick = Self::chosen(cx, move |this, v, w, cx| {
            let Some(t) = v.parse::<usize>().ok().and_then(|i| threads.get(i)) else {
                return;
            };
            let file = this.root.join(&t.file);
            if Path::new(&t.file)
                .components()
                .all(|p| matches!(p, std::path::Component::Normal(_)))
                && file.is_file()
                && file
                    .canonicalize()
                    .is_ok_and(|p| this.root.canonicalize().is_ok_and(|r| p.starts_with(r)))
                && !viewer::can_view(&t.file)
            {
                this.remember(cx);
                this.open(t.file.clone(), w, cx);
                this.with_doc(cx, |d, cx| {
                    if d.path == t.file
                        && let Some(r) = t.position(&d.source)
                    {
                        if d.reading.is_some() {
                            d.jump_to(r.start, cx);
                            d.reading = Some(r);
                            cx.notify()
                        } else {
                            d.show_match(r, w, cx)
                        }
                    }
                });
            }
            this.discussion(t.clone(), w, cx);
        });
        Self::show_picker(
            ("Comment Threads", "No discussions in this project"),
            MatchMode::Words,
            move || items,
            pick,
            w,
            cx,
        );
    }
    pub(super) fn move_threads(&mut self, old: &str, new: &str) {
        if !self.root.join(".rtex-review.json").exists() {
            return;
        }
        if let Err(e) = update(&self.root, |threads| {
            for t in threads {
                if let Some(rest) = t
                    .file
                    .strip_prefix(old)
                    .filter(|s| s.is_empty() || s.starts_with('/'))
                {
                    t.file = format!("{new}{rest}")
                }
            }
            Ok(())
        }) {
            self.status = format!("Couldn’t move threads · {e}")
        }
    }
    fn discussion(&self, thread: Thread, w: &mut Window, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let author = if self.reviewer.is_empty() {
            "Anonymous".to_string()
        } else {
            self.reviewer.clone()
        };
        let input = cx.new(|cx| {
            TextField::new(w, cx)
                .multiline(true)
                .placeholder("Write a comment")
        });
        let error = Rc::new(std::cell::RefCell::new(String::new()));
        let anchored = self.doc().is_some_and(|d| {
            d.read(cx).path == thread.file && thread.position(&d.read(cx).source).is_some()
        });
        let new = thread.messages.is_empty();
        let title = if new {
            "New Comment Thread"
        } else if thread.resolved {
            "Resolved Discussion"
        } else {
            "Discussion"
        };
        let location = if anchored {
            thread.file.clone()
        } else {
            format!("{} · original passage unavailable", thread.file)
        };
        // resolved, it has no field to take the keys: Enter must not reopen it
        let buttons_only = thread.resolved;
        let build = move |dialog: dialog::Dialog, w: &mut Window, cx: &mut App| {
            // in a low window the field and the buttons stay in view
            let log_height = px(250.)
                .min(w.viewport_size().height - px(430.))
                .max(px(100.));
            let muted = cx.theme().muted_foreground;
            let mut log = div().flex().flex_col().gap_3();
            for (i, m) in thread.messages.iter().enumerate() {
                let mine = m.author == author;
                let bubble = MessageBubble::new("bubble").child(text(m.text.clone()).id("text"));
                log = log.child(
                    div()
                        .id(("message", i))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .when(mine, |d| d.items_end())
                        .child(
                            div()
                                .px_1()
                                .text_size(px(12.0))
                                .text_color(muted)
                                .child(format!("{} · {}", m.author, m.when)),
                        )
                        .child(if mine {
                            bubble
                                .variant(MessageBubbleVariant::Solid)
                                .align(MessageSide::End)
                        } else {
                            bubble
                        }),
                );
            }
            let failed = error.borrow().clone();
            let mut dialog = dialog
                .title(title)
                .w(px(540.))
                .child(passage(&location, &brief(&thread.summary()), 80., cx))
                .when(!new, |d| {
                    d.child(
                        div()
                            .id("discussion-log")
                            .max_h(log_height)
                            .overflow_y_scroll()
                            .child(log),
                    )
                })
                .when(!thread.resolved, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(
                                div()
                                    .px_1()
                                    .text_size(px(12.0))
                                    .text_color(muted)
                                    .child(format!("Writing as {author}")),
                            )
                            .child(text_area(&input, 4, if new { "Comment" } else { "Reply" })),
                    )
                })
                .children((!failed.is_empty()).then(|| {
                    Alert::new("thread-error")
                        .variant(AlertVariant::Destructive)
                        .show_icon(true)
                        .text_color(cx.theme().danger)
                        .title(failed)
                }));
            for toggle in [true, false] {
                if (toggle && new) || (!toggle && thread.resolved) {
                    continue;
                }
                let label = if toggle {
                    if thread.resolved { "Reopen" } else { "Resolve" }
                } else if new {
                    "Comment"
                } else {
                    "Reply"
                };
                let (old, input, root, author, error) = (
                    thread.clone(),
                    input.clone(),
                    root.clone(),
                    author.clone(),
                    error.clone(),
                );
                dialog = dialog.action(
                    Button::new(label)
                        .debug_selector(move || format!("thread-{label}"))
                        .label(label)
                        .map(|b| if toggle { b.outline() } else { b.primary() })
                        .on_click(move |_, w, cx| {
                            let mut next = old.clone();
                            if toggle {
                                next.resolved = !old.resolved
                            } else {
                                let text = input.read(cx).text().trim().to_string();
                                if text.is_empty() {
                                    return;
                                }
                                next.messages.push(Message {
                                    author: author.clone(),
                                    when: chrono::Local::now()
                                        .format("%Y-%m-%d %H:%M %z")
                                        .to_string(),
                                    text,
                                });
                            }
                            match store(&root, &old, next) {
                                Ok(()) => w.close_dialog(cx),
                                Err(e) => {
                                    *error.borrow_mut() = e.to_string();
                                    w.refresh();
                                }
                            }
                        }),
                );
            }
            dialog
        };
        if buttons_only {
            widgets::open_dialog(w, cx, build)
        } else {
            w.open_dialog(cx, build)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::search::tests::project;
    use super::{Message, Thread, read, store};
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn review_dialogs_save_and_resolve_a_thread(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::untouched;
        use crate::ui::dialog::WindowExt;
        let root = project(
            "discussion-ui",
            &[("note.txt", br"First \added[id=Ana]{one} \deleted{two}")],
        );
        let (ws, cx) = untouched(&root, Some("note.txt"), cx);
        let click = |cx: &mut gpui_kit::VisualTestContext, id: &'static str| {
            cx.run_until_parked();
            let b = cx
                .debug_bounds(id)
                .unwrap_or_else(|| panic!("Missing {id}"));
            cx.simulate_click(b.center(), Default::default());
            cx.run_until_parked();
        };
        // a new dialog, and the frame that hands it the keys
        let opened = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|w, cx| w.simulate_next_frame(cx));
        };
        ws.update_in(cx, |ws, w, cx| ws.set_reviewer(w, cx));
        opened(cx);
        cx.simulate_input("Lin");
        click(cx, "apply-id");
        assert_eq!(cx.read(|cx| ws.read(cx).reviewer.clone()), "Lin");
        ws.update_in(cx, |ws, w, cx| ws.start_thread(w, cx));
        opened(cx);
        cx.simulate_input("Please check");
        click(cx, "thread-Comment");
        assert_eq!(read(&root).unwrap()[0].messages[0].author, "Lin");
        for action in ["thread-Reply", "thread-Resolve", "thread-Reopen"] {
            ws.update_in(cx, |ws, w, cx| ws.show_threads(w, cx));
            opened(cx);
            cx.simulate_keystrokes("enter");
            opened(cx);
            if action == "thread-Reply" {
                cx.simulate_input("Checked")
            }
            if action == "thread-Reopen" {
                // Enter as it opens closes it, and does not reopen the thread
                cx.simulate_keystrokes("enter");
                opened(cx);
                assert!(!cx.update(|w, cx| w.has_active_dialog(cx)));
                assert!(read(&root).unwrap()[0].resolved);
                ws.update_in(cx, |ws, w, cx| ws.show_threads(w, cx));
                opened(cx);
                cx.simulate_keystrokes("enter");
                opened(cx);
            }
            click(cx, action);
            assert_eq!(read(&root).unwrap()[0].resolved, action == "thread-Resolve");
        }
        assert_eq!(read(&root).unwrap()[0].messages.len(), 2);
        ws.update_in(cx, |ws, w, cx| ws.review_changes(w, cx));
        opened(cx);
        cx.simulate_keystrokes("enter");
        click(cx, "review-0");
        assert_eq!(
            cx.read(|cx| ws.read(cx).doc().unwrap().read(cx).source.clone()),
            r"First one \deleted{two}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn discussion_tracks_moved_passage_replies_and_reopens() {
        let root = project("discuss", &[]);
        let src = "One α two α";
        let pos = src.rfind('α').unwrap();
        let draft = Thread::new("main.tex".into(), src, pos..src.len());
        let moved = format!("Much longer introduction\n{src}");
        assert_eq!(
            draft.position(&moved).unwrap().start,
            moved.rfind('α').unwrap()
        );
        assert_eq!(draft.position("quote removed"), None);
        let mut first = draft.clone();
        first.messages.push(Message {
            author: "A".into(),
            when: "today".into(),
            text: "Why?".into(),
        });
        store(&root, &draft, first.clone()).unwrap();
        let mut reply = first.clone();
        reply.messages.push(Message {
            author: "B".into(),
            when: "later".into(),
            text: "See equation 2".into(),
        });
        store(&root, &first, reply.clone()).unwrap();
        assert!(store(&root, &first, first.clone()).is_err());
        let mut resolved = reply.clone();
        resolved.resolved = true;
        store(&root, &reply, resolved.clone()).unwrap();
        assert!(read(&root).unwrap()[0].resolved);
        store(&root, &resolved, reply.clone()).unwrap();
        assert_eq!(read(&root).unwrap(), vec![reply]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
