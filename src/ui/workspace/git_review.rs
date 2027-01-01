// Git from the Review tab: changes, history, conflicts, staging and branches.
use super::{discussions::decision, insert_tab::MatchMode, navigate::row, *};
use crate::ui::dialog::WindowExt;
use std::ops::Range;

pub(super) fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = crate::engine::command("git")
        .current_dir(root)
        .args([
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "color.ui=false",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("Cannot start Git · {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    String::from_utf8(out.stdout).map_err(|_| "Git output contains non-UTF-8 text".into())
}

fn diff(root: &Path, file: &str, source: &str) -> Result<String, String> {
    let base = match git(root, &["show", "--no-textconv", &format!("HEAD:./{file}")]) {
        Ok(s) => s,
        Err(e) => {
            git(root, &["rev-parse", "--show-toplevel"])?;
            if git(root, &["rev-parse", "--verify", "HEAD"]).is_ok()
                && !git(root, &["ls-tree", "HEAD", "--", file])?.is_empty()
            {
                return Err(e);
            }
            String::new()
        }
    };
    let before = base.replace("\r\n", "\n");
    let after = source.replace("\r\n", "\n");
    let patch = similar::TextDiff::from_lines(&before, &after)
        .unified_diff()
        .context_radius(3)
        .to_string();
    Ok(if patch.is_empty() {
        "No changes from HEAD".into()
    } else {
        patch
    })
}

fn log(root: &Path, file: &str) -> Result<Vec<(String, String, String)>, String> {
    let data = git(
        root,
        &[
            "log",
            "-n",
            "200",
            "--no-show-signature",
            "--format=%H%x00%as · %an%x00%s",
            "--",
            file,
        ],
    )?;
    Ok(data
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(3, '\0');
            Some((
                fields.next()?.into(),
                fields.next()?.into(),
                fields.next()?.into(),
            ))
        })
        .collect())
}

fn patch(root: &Path, file: &str, hash: &str) -> Result<String, String> {
    if hash.len() < 7 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid commit".into());
    }
    let mut args = vec![
        "show",
        "--no-ext-diff",
        "--no-textconv",
        "--no-show-signature",
        "--format=%h · %an · %as%n%s",
        "--diff-merges=first-parent",
        hash,
        "--",
    ];
    if !file.is_empty() {
        args.push(file)
    }
    git(root, &args)
}

#[derive(Debug)]
struct Conflict {
    range: Range<usize>,
    ours: String,
    theirs: String,
    line: usize,
}
fn marker(s: &str) -> Option<(char, usize)> {
    let c = s.chars().next()?;
    if !matches!(c, '<' | '>' | '=' | '|') {
        return None;
    }
    let n = s.chars().take_while(|v| *v == c).count();
    (n >= 7 && (s[n..].trim().is_empty() || (c != '=' && s[n..].starts_with(' '))))
        .then_some((c, n))
}
fn conflicts(text: &str) -> Result<Vec<Conflict>, String> {
    let mut result = vec![];
    let mut lines = text.split_inclusive('\n').enumerate();
    let mut offset = 0;
    let malformed = "Incomplete conflict markers. Check the source before resolving.";
    while let Some((number, line)) = lines.next() {
        let start = offset;
        offset += line.len();
        let Some((c, width)) = marker(line) else {
            continue;
        };
        match c {
            '<' => {}
            // outside a conflict a row of = is text, as under a Markdown heading
            '=' => continue,
            _ => return Err(malformed.into()),
        }
        let a = offset;
        let (mut base, mut b) = (None, None);
        loop {
            let (_, s) = lines.next().ok_or(malformed)?;
            let at = offset;
            offset += s.len();
            match marker(s) {
                None => continue,
                Some((_, n)) if n != width => return Err(malformed.into()),
                Some(('|', _)) if base.is_none() && b.is_none() => base = Some(at),
                Some(('=', _)) if b.is_none() => {
                    base.get_or_insert(at);
                    b = Some(offset);
                }
                Some(('>', _)) => {
                    result.push(Conflict {
                        range: start..offset,
                        ours: text[a..base.ok_or(malformed)?].into(),
                        theirs: text[b.ok_or(malformed)?..at].into(),
                        line: number + 1,
                    });
                    break;
                }
                _ => return Err(malformed.into()),
            }
        }
    }
    Ok(result)
}
fn stage(root: &Path, file: &str, source: &str) -> Result<String, String> {
    if !conflicts(source)?.is_empty() {
        return Err("Resolve all conflict markers first".into());
    }
    let path = root.join(file);
    if !Path::new(file)
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
        || !path.is_file()
        || path.is_symlink()
        || !path
            .canonicalize()
            .is_ok_and(|p| root.canonicalize().is_ok_and(|r| p.starts_with(r)))
    {
        return Err("Choose a regular project file".into());
    }
    if git(root, &["ls-files", "--unmerged", "--", file])?.is_empty() {
        return Err("Git has no unresolved merge for this file".into());
    }
    let disk = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    if disk.replace("\r\n", "\n") != source.replace("\r\n", "\n") {
        return Err("File changed on disk. Review it again before staging.".into());
    }
    git(root, &["add", "--", file])?;
    Ok(format!("Staged {file} as resolved"))
}

impl Workspace {
    fn git_job<T: Send + 'static>(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let task = cx.background_executor().spawn(async move { job() });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, w, cx| match result {
                Ok(value) => done(this, value, w, cx),
                Err(e) => {
                    this.status = format!("Git · {e}");
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A patch line by line, tinted as beui's File Diff is. (That one cuts a line off at its
    /// right edge, where a paragraph of LaTeX is often one line, and has no place for the commit
    /// and the several files that a patch can hold.)
    fn show_patch(title: String, text: String, w: &mut Window, cx: &mut App) {
        let lines: Rc<[SharedString]> = text.lines().map(|l| l.to_owned().into()).collect();
        let state = ListState::new(lines.len(), ListAlignment::Top, px(400.));
        widgets::open_dialog(w, cx, move |d, w, cx| {
            let height = room(w, 430.);
            let theme = cx.theme().clone();
            let lines = lines.clone();
            let count = lines.len();
            let row = move |i: usize| {
                let line = &lines[i];
                patch_line(line.clone(), &theme).when(line.starts_with("diff --git "), |d| {
                    d.font_weight(FontWeight::SEMIBOLD)
                })
            };
            // only a patch longer than the box is worth a list that draws what is in view
            let rows = if px(count as f32 * PATCH_LINE) > height {
                list(state.clone(), move |i, _, _| row(i).into_any_element())
                    .h(height)
                    .into_any_element()
            } else {
                div()
                    .id("git-patch")
                    .max_h(height)
                    .overflow_y_scroll()
                    .children((0..count).map(row))
                    .into_any_element()
            };
            d.title(title.clone())
                .w(px(740.))
                .child(code_box(cx).child(rows))
        });
    }
    pub(super) fn git_diff(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.review_doc(w, cx) else {
            return;
        };
        let Some((file, source)) = doc.read(cx).open_text() else {
            return;
        };
        let root = self.root.clone();
        let title = format!("{file} · HEAD → editor");
        self.git_job(
            w,
            cx,
            move || diff(&root, &file, &source),
            move |_, s, w, cx| Self::show_patch(title, s, w, cx),
        );
    }
    pub(super) fn git_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.review_doc(w, cx) else {
            return;
        };
        let file = doc.read(cx).path.clone();
        let root = self.root.clone();
        let path = file.clone();
        self.git_job(
            w,
            cx,
            move || log(&root, &path),
            move |_, commits, w, cx| {
                let pick = Self::chosen(cx, move |this, v, w, cx| {
                    let (root, path, hash) = (this.root.clone(), file.clone(), v.to_string());
                    let title = format!("Commit · {file}");
                    this.git_job(
                        w,
                        cx,
                        move || patch(&root, &path, &hash),
                        move |_, text, w, cx| Self::show_patch(title, text, w, cx),
                    );
                });
                Self::show_picker(
                    ("Git File History", "No commits for this path"),
                    MatchMode::Words,
                    move || {
                        commits
                            .into_iter()
                            .map(|(hash, who, subject)| {
                                row("Commits", subject, format!("{who} · {:.8}", hash), hash)
                            })
                            .collect()
                    },
                    pick,
                    w,
                    cx,
                );
            },
        );
    }
    pub(super) fn git_conflicts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.review_doc(w, cx) else {
            return;
        };
        let source = Rc::new(doc.read(cx).source.clone());
        let blocks = match conflicts(&source) {
            Ok(v) => v,
            Err(e) => {
                self.status = e;
                cx.notify();
                return;
            }
        };
        let items = blocks
            .iter()
            .enumerate()
            .map(|(i, c)| {
                row(
                    "Conflicts",
                    format!("Line {}", c.line),
                    c.ours
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .take(90)
                        .collect(),
                    i.to_string(),
                )
            })
            .collect();
        let pick = Self::chosen(cx, move |_, v, w, cx| {
            let Some(c) = v.parse::<usize>().ok().and_then(|i| blocks.get(i)) else {
                return;
            };
            let replace = |value: &str| {
                let mut s = source.as_ref().clone();
                s.replace_range(c.range.clone(), value);
                s
            };
            let opts = vec![
                ("Keep Current", replace(&c.ours)),
                ("Keep Incoming", replace(&c.theirs)),
                ("Keep Both", replace(&format!("{}{}", c.ours, c.theirs))),
            ];
            doc.update(cx, |d, cx| d.visit_offset(c.range.start, w, cx));
            decision(
                doc.clone(),
                source.clone(),
                format!("Conflict · line {}", c.line),
                [
                    ("Current (top)", c.ours.clone()),
                    ("Incoming (bottom)", c.theirs.clone()),
                ],
                opts,
                w,
                cx,
            );
        });
        Self::show_picker(
            ("Resolve Git Conflicts", "No conflict markers in this file"),
            MatchMode::Words,
            move || items,
            pick,
            w,
            cx,
        );
    }
    pub(super) fn git_stage(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.review_doc(w, cx) else {
            return;
        };
        let d = doc.read(cx);
        if d.dirty || d.conflict.is_some() {
            self.status = "Save and resolve disk changes before staging".into();
            cx.notify();
            return;
        }
        let Some((file, text)) = d.open_text() else {
            return;
        };
        let ws = cx.entity().downgrade();
        widgets::open_dialog(w, cx, move |dialog, _, _| {
            let (ws, doc, file, text) = (ws.clone(), doc.clone(), file.clone(), text.clone());
            let message = format!(
                "Stage all saved edits in {file} with git add? Other files stay untouched."
            );
            let dialog = dialog.title("Mark File Resolved").description(message);
            dialog.action(dialog::cancel("stage-cancel")).action(
                Button::new("stage")
                    .primary()
                    .label("Stage File")
                    .on_click(move |_, w, cx| {
                        w.close_dialog(cx);
                        let _ = ws.update(cx, |this, cx| {
                            let d = doc.read(cx);
                            if d.dirty || d.source != text || d.path != file || d.conflict.is_some()
                            {
                                this.status =
                                    "File changed. Review it again before staging.".into();
                                cx.notify();
                                return;
                            }
                            let (root, file, text) =
                                (this.root.clone(), file.clone(), text.clone());
                            this.git_job(
                                w,
                                cx,
                                move || stage(&root, &file, &text),
                                |this, s, _, cx| {
                                    this.status = s;
                                    cx.notify()
                                },
                            );
                        });
                    }),
            )
        });
    }
}

/// The height of a list in a dialog: `most`, less in a low window, so that the dialog fits it.
fn room(w: &Window, most: f32) -> Pixels {
    px(most)
        .min(w.viewport_size().height - px(250.))
        .max(px(120.))
}

const PATCH_LINE: f32 = 20.;

/// A line of a patch, tinted as put in or taken out by the sign it starts with.
pub(super) fn patch_line(line: SharedString, theme: &gpui_kit::component::Theme) -> Div {
    let (bar, fill) = match line.as_bytes() {
        [b'+', ..] => (theme.success, theme.success.opacity(0.12)),
        [b'-', ..] => (theme.danger, theme.danger.opacity(0.1)),
        [b'@', b'@', ..] => (transparent_black(), theme.muted),
        _ => (transparent_black(), transparent_black()),
    };
    div()
        .w_full()
        .min_h(px(PATCH_LINE))
        .px_3()
        .border_l_2()
        .border_color(bar)
        .bg(fill)
        .child(line)
}

/// A soft-edged box for lines of code.
pub(super) fn code_box(cx: &App) -> Div {
    div()
        .py_2()
        .rounded_xl()
        .border_1()
        .border_color(cx.theme().border)
        .font_family(beui::font::MONO)
        .text_size(px(12.))
        .line_height(px(PATCH_LINE))
        // -> and --- as they are typed
        .font_features(FontFeatures::disable_ligatures())
}

fn branch_change(root: &Path, op: &str, name: &str) -> Result<String, String> {
    if name.starts_with('-')
        || git(root, &["check-ref-format", &format!("refs/heads/{name}")]).is_err()
    {
        return Err("Invalid local branch name".into());
    }
    let safe = ["-c", "core.hooksPath=/dev/null"];
    let mut args = safe.to_vec();
    match op {
        "Switch" => {
            git(
                root,
                &["show-ref", "--verify", &format!("refs/heads/{name}")],
            )
            .map_err(|_| "Unknown local branch")?;
            if !git(root, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty() {
                return Err("Commit or stash working tree changes before switching".into());
            }
            args.extend(["switch", "--no-guess", "--no-overwrite-ignore", name]);
        }
        "Create" => args.extend(["branch", name]),
        "Delete merged" => args.extend(["branch", "-d", name]),
        "Rename current" => args.extend(["branch", "-m", name]),
        _ => return Err("Unknown branch operation".into()),
    }
    git(root, &args)?;
    Ok(format!("{op} · {name}"))
}

/// A line of git's graph: its lanes and, where there is a commit, its hash and what to show of it.
type GraphLine = (SharedString, Option<(String, SharedString)>);

fn graph_line(line: &str) -> GraphLine {
    let mut parts = line.splitn(3, '\0');
    let lanes = parts.next().unwrap_or("").replace('*', "●");
    let commit = parts.next().zip(parts.next());
    (
        lanes.into(),
        commit.map(|(hash, title)| (hash.to_owned(), title.to_owned().into())),
    )
}

impl Workspace {
    pub(super) fn branches(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let root = self.root.clone();
        self.git_job(
            w,
            c,
            move || {
                let current = git(&root, &["branch", "--show-current"])?;
                let names = git(
                    &root,
                    &["for-each-ref", "--format=%(refname:strip=2)", "refs/heads"],
                )?;
                let graph = git(
                    &root,
                    &[
                        "log",
                        "--graph",
                        "--all",
                        "-150",
                        "--no-show-signature",
                        "--decorate=short",
                        "--format=%x00%H%x00%h  %as  %s  %d",
                    ],
                )?;
                Ok((current.trim().to_string(), names, graph))
            },
            |_, (current, names, graph), w, c| {
                let ws = c.entity().downgrade();
                let commits: Rc<[GraphLine]> = graph.lines().map(graph_line).collect();
                let widest = (0..commits.len()).max_by_key(|&i| {
                    let commit = commits[i].1.as_ref();
                    commits[i].0.chars().count() + commit.map_or(0, |(_, t)| t.chars().count())
                });
                widgets::open_dialog(w, c, move |dialog, w, cx| {
                    let mut buttons = div().flex().flex_wrap().gap_2().tools("branch", 1);
                    for op in ["Create", "Switch", "Rename current", "Delete merged"] {
                        let (weak, names, current) = (ws.clone(), names.clone(), current.clone());
                        buttons = buttons.child(Button::new(op).small().label(op).on_click(
                            move |_, w, c| {
                                w.close_dialog(c);
                                let (weak, names, current) =
                                    (weak.clone(), names.clone(), current.clone());
                                w.defer(c, move |w, c| {
                                    let _ = weak.update(c, |s, c| {
                                        if op == "Create" || op == "Rename current" {
                                            s.branch_form(op, w, c);
                                            return;
                                        }
                                        let pick = Self::chosen(c, move |s, k, w, c| {
                                            s.confirm_branch(op, k.into(), w, c)
                                        });
                                        Self::show_picker(
                                            ("Choose Local Branch", "No other branches"),
                                            MatchMode::Words,
                                            move || {
                                                names
                                                    .lines()
                                                    .filter(|n| *n != current)
                                                    .map(|n| {
                                                        row("Local", n.into(), op.into(), n.into())
                                                    })
                                                    .collect()
                                            },
                                            pick,
                                            w,
                                            c,
                                        );
                                    });
                                });
                            },
                        ));
                    }
                    let (ws, shown) = (ws.clone(), commits.clone());
                    let list = uniform_list("commit-graph", commits.len(), move |range, _, cx| {
                        range
                            .map(|i| Self::commit_row(i, &shown[i], &ws, cx))
                            .collect()
                    })
                    .with_width_from_item(widest)
                    .with_sizing_behavior(ListSizingBehavior::Infer)
                    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                    .max_h(room(w, 380.));
                    dialog
                        .title(format!(
                            "Branches · {}",
                            if current.is_empty() {
                                "Detached HEAD"
                            } else {
                                &current
                            }
                        ))
                        .w(px(790.))
                        .child(buttons)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(cx.theme().muted_foreground)
                                        .child(
                                            "Recent commits across branches · Select a commit for \
                                             its diff",
                                        ),
                                )
                                .child(code_box(cx).px_2().child(list)),
                        )
                });
            },
        );
    }

    fn commit_row(
        i: usize,
        (lane, commit): &GraphLine,
        ws: &WeakEntity<Self>,
        cx: &App,
    ) -> Stateful<Div> {
        let row = div()
            .id(("commit", i))
            .flex()
            .items_center()
            .h(px(20.))
            .px_2()
            .rounded_md()
            .whitespace_nowrap()
            .child(
                div()
                    .flex_none()
                    .text_color(cx.theme().muted_foreground)
                    .child(lane.clone()),
            );
        let Some((hash, title)) = commit else {
            return row;
        };
        let (hash, weak, hover) = (hash.clone(), ws.clone(), cx.theme().list_hover);
        row.debug_selector(move || format!("commit-{i}"))
            .cursor_pointer()
            .hover(move |d| d.bg(hover))
            .child(div().flex_none().child(title.clone()))
            .on_click(move |_, w, c| {
                let hash = hash.clone();
                w.close_dialog(c);
                let _ = weak.update(c, |s, c| {
                    let root = s.root.clone();
                    s.git_job(
                        w,
                        c,
                        move || patch(&root, "", &hash),
                        |_, text, w, c| Self::show_patch("Commit Changes".into(), text, w, c),
                    );
                });
            })
    }

    /// Switches to a branch that was picked, or deletes it, once a button says so: an Enter too
    /// many must not.
    fn confirm_branch(
        &mut self,
        op: &'static str,
        name: String,
        w: &mut Window,
        c: &mut Context<Self>,
    ) {
        let ws = c.entity().downgrade();
        let switch = op == "Switch";
        widgets::open_dialog(w, c, move |dialog, _, _| {
            let (ws, name) = (ws.clone(), name.clone());
            let button = Button::new("branch-confirm").debug_selector(|| "branch-confirm".into());
            let (title, description, button) = if switch {
                (
                    format!("Switch to “{name}”?"),
                    "The project’s files become those of this branch.",
                    button.primary().label("Switch"),
                )
            } else {
                (
                    format!("Delete “{name}”?"),
                    "Git deletes it only if its commits are merged.",
                    button.danger().label("Delete"),
                )
            };
            dialog
                .title(title)
                .description(description)
                .action(dialog::cancel("branch-cancel"))
                .action(button.on_click(move |_, w, c| {
                    w.close_dialog(c);
                    let _ = ws.update(c, |s, c| s.change_branch(op, name.clone(), w, c));
                }))
        });
    }

    pub(super) fn branch_form(&mut self, op: &'static str, w: &mut Window, c: &mut Context<Self>) {
        self.form(
            "Local Branch",
            vec![("Branch name", String::new())],
            false,
            op,
            Rc::new(move |s, v, _, c| {
                let (root, name) = (s.root.clone(), v[0].trim().to_owned());
                Self::form_job(
                    0,
                    c,
                    move || branch_change(&root, op, &name),
                    |s, msg, _, c| {
                        s.status = msg;
                        c.notify();
                    },
                )
            }),
            w,
            c,
        );
    }

    fn change_branch(
        &mut self,
        op: &'static str,
        name: String,
        w: &mut Window,
        c: &mut Context<Self>,
    ) {
        if op == "Switch" {
            for doc in &self.tabs {
                doc.update(c, |d, c| d.leave(w, c));
                let d = doc.read(c);
                if d.dirty || d.conflict.is_some() {
                    self.status = "Save all tabs and resolve conflicts before switching".into();
                    c.notify();
                    return;
                }
            }
        }
        let root = self.root.clone();
        self.git_job(
            w,
            c,
            move || branch_change(&root, op, &name),
            move |s, msg, w, c| {
                s.status = msg;
                if op == "Switch" {
                    s.refresh_tree(c);
                    let mut missing = Vec::new();
                    for doc in &s.tabs {
                        doc.update(c, |d, c| d.check_disk(w, c));
                        let path = doc.read(c).path.clone();
                        if !s.root.join(&path).exists() {
                            missing.push(path);
                        }
                    }
                    if !missing.is_empty() {
                        s.status = format!(
                            "Absent on this branch: {}. Close old tabs before saving.",
                            missing.join(", ")
                        );
                    }
                    if let Some(doc) = s
                        .doc()
                        .filter(|d| d.read(c).tex && s.root.join(&d.read(c).path).is_file())
                    {
                        doc.update(c, |d, c| d.recompile(w, c));
                    }
                }
                c.notify();
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::search::tests::project;
    use super::{conflicts, diff, git, log, patch, stage};
    use std::fs;

    /// Keep Current, Keep Incoming and Keep Both, in this order after the list.
    #[gpui_kit::test]
    fn a_conflict_becomes_the_side_chosen_and_the_next_one_stays(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use super::super::search::tests::untouched;
        use gpui_kit::test::TestWindowExt as _;
        let marker = "<<<<<<< HEAD\ncurrent\n=======\nincoming\n>>>>>>> other\n";
        let source = format!("Intro\n{marker}Next\n{marker}");
        let root = project("conflict-ui", &[("notes.txt", source.as_bytes())]);
        let (ws, cx) = untouched(&root, Some("notes.txt"), cx);
        let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
        for (keys, kept) in [
            ("enter tab enter", "current\n"),
            ("enter tab tab enter", "incoming\n"),
            ("enter tab tab tab enter", "current\nincoming\n"),
        ] {
            ws.update_in(cx, |ws, w, cx| ws.git_conflicts(w, cx));
            cx.run_until_parked();
            for key in keys.split(' ') {
                cx.update(|w, cx| {
                    w.simulate_next_frame(cx);
                    w.press(key, cx)
                });
                cx.run_until_parked();
            }
            assert_eq!(
                cx.read(|cx| doc.read(cx).source.clone()),
                format!("Intro\n{kept}Next\n{marker}")
            );
            doc.update_in(cx, |d, w, cx| d.undo(w, cx));
            assert_eq!(cx.read(|cx| doc.read(cx).source.clone()), source);
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// Enter picks a branch; one more does not switch to it. Its button does.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn a_picked_branch_waits_for_its_button(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::untouched;
        let root = project("branch-ui", &[("notes.txt", b"words\n")]);
        for args in [
            &["init", "-b", "main"][..],
            &["config", "user.name", "Test Reviewer"],
            &["config", "user.email", "test@example.invalid"],
            &["config", "commit.gpgSign", "false"],
            &["add", "."],
            &["commit", "-m", "Start"],
            &["branch", "trial"],
        ] {
            git(&root, args).unwrap();
        }
        let branch = || git(&root, &["branch", "--show-current"]).unwrap();
        let (ws, cx) = untouched(&root, Some("notes.txt"), cx);
        let confirm = |cx: &mut gpui_kit::VisualTestContext| {
            ws.update_in(cx, |ws, w, cx| {
                ws.confirm_branch("Switch", "trial".into(), w, cx)
            });
            cx.run_until_parked();
            cx.update(|w, cx| w.simulate_next_frame(cx));
        };
        confirm(cx);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(branch().trim(), "main");
        confirm(cx);
        let button = cx.debug_bounds("branch-confirm").unwrap();
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
        assert_eq!(branch().trim(), "trial");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn diff3_preserves_unicode_and_finds_separate_conflicts() {
        let block =
            "<<<<<<< HEAD\r\nα\r\n||||||| base\r\noriginal\r\n=======\r\nβ\r\n>>>>>>> incoming\r\n";
        let text = format!("before\r\n{block}in between\r\n{block}");
        let found = conflicts(&text).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].ours, "α\r\n");
        assert_eq!(found[0].theirs, "β\r\n");
        assert_eq!(&text[found[1].range.clone()], block);
        assert!(conflicts("<<<<<<< HEAD\nkeep?\n=======\nmissing").is_err());
        assert!(conflicts("a << b\nx = y").unwrap().is_empty());
    }

    #[test]
    fn a_heading_underline_is_not_a_conflict_marker() {
        let heading = "Heading\n=======\n\nLonger heading\n==============\n";
        assert!(conflicts(heading).unwrap().is_empty());
        let block = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> other\n";
        let text = format!("{heading}{block}{heading}");
        let found = conflicts(&text).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(&text[found[0].range.clone()], block);
        // an end without its start is still one left over
        assert!(conflicts("=======\ntheirs\n>>>>>>> other\n").is_err());
    }

    #[test]
    fn review_git_diff_history_and_stage_only_resolved_path() {
        let file = "notes [1].tex";
        let root = project("git-review", &[(file, b"base\n"), ("unrelated", b"old\n")]);
        let run = |args: &[&str]| git(&root, args).unwrap();
        run(&["init", "-b", "main"]);
        // (Git for Windows would check the files out with \r\n)
        run(&["config", "core.autocrlf", "false"]);
        run(&["config", "core.hooksPath", "/dev/null"]);
        run(&["config", "commit.gpgSign", "false"]);
        run(&["config", "user.name", "Test Reviewer"]);
        run(&["config", "user.email", "test@example.invalid"]);
        run(&["add", "--", file, "unrelated"]);
        run(&["commit", "-m", "Initial"]);
        super::branch_change(&root, "Create", "test/branch").unwrap();
        super::branch_change(&root, "Switch", "test/branch").unwrap();
        super::branch_change(&root, "Rename current", "trial").unwrap();
        super::branch_change(&root, "Switch", "main").unwrap();
        super::branch_change(&root, "Delete merged", "trial").unwrap();
        assert!(super::branch_change(&root, "Create", "-bad").is_err());
        super::branch_change(&root, "Create", "protected").unwrap();
        std::fs::write(root.join("local.txt"), "local").unwrap();
        assert!(super::branch_change(&root, "Switch", "protected").is_err());
        std::fs::remove_file(root.join("local.txt")).unwrap();
        assert!(diff(&root, file, "unsaved\n").unwrap().contains("+unsaved"));
        let commits = log(&root, file).unwrap();
        assert_eq!(commits[0].2, "Initial");
        assert!(patch(&root, file, &commits[0].0).unwrap().contains("+base"));
        assert!(stage(&root, file, "base\n").is_err());
        run(&["checkout", "-b", "other"]);
        fs::write(root.join(file), "other\n").unwrap();
        run(&["commit", "-am", "Incoming"]);
        run(&["checkout", "main"]);
        fs::write(root.join(file), "current\n").unwrap();
        run(&["commit", "-am", "Local"]);
        assert!(git(&root, &["merge", "other"]).is_err());
        let text = fs::read_to_string(root.join(file)).unwrap();
        assert!(stage(&root, file, &text).is_err());
        let block = conflicts(&text).unwrap().pop().unwrap();
        assert_eq!(block.theirs, "other\n");
        assert!(stage(&root, "../notes.tex", &block.theirs).is_err());
        fs::write(root.join(file), &block.theirs).unwrap();
        fs::write(root.join("unrelated"), "leave alone\n").unwrap();
        assert!(stage(&root, file, "stale\n").is_err());
        stage(&root, file, &block.theirs).unwrap();
        assert!(run(&["ls-files", "--unmerged"]).is_empty());
        assert_eq!(run(&["diff", "--cached", "--name-only"]).trim(), file);
        assert_eq!(run(&["diff", "--name-only"]).trim(), "unrelated");
        assert!(stage(&root, file, &block.theirs).is_err());
        assert_eq!(run(&["diff", "--cached", "--name-only"]).trim(), file);
        fs::remove_dir_all(root).unwrap();
    }
}
