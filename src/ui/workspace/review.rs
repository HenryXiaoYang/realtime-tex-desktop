// Versions of a file: kept by name, compared with it now and brought back; and Document Health, which
// checks a project's labels, citations and files.
use super::{discussions::passage, insert_tab::MatchMode, navigate::row, *};
use crate::document::{insert, scan};
use crate::ui::dialog::WindowExt;
use std::collections::{HashMap, HashSet};

/// Where `old` starts to differ from `current`, and what each has there.
fn comparison(current: &str, old: &str) -> (String, Option<[(String, String); 2]>) {
    if current == old {
        return ("Identical to the editor".into(), None);
    }
    let a: Vec<_> = current.split_inclusive('\n').collect();
    let b: Vec<_> = old.split_inclusive('\n').collect();
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..]
        .iter()
        .rev()
        .zip(b[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let excerpt = |lines: &[&str]| {
        let mut text = lines
            .iter()
            .flat_map(|l| l.chars())
            .take(2001)
            .collect::<String>();
        if text.chars().count() > 2000 {
            text.push('…')
        }
        if text.is_empty() {
            text.push_str("(empty)")
        }
        text
    };
    let side = |name, lines: &[&str]| {
        let lines_in = count(lines.len(), "line", "lines");
        (format!("{name} · {lines_in}"), excerpt(lines))
    };
    (
        format!("First change at line {}", start + 1),
        Some([
            side("Current", &a[start..a.len() - end]),
            side("Selected", &b[start..b.len() - end]),
        ]),
    )
}

impl Workspace {
    pub(super) fn save_checkpoint(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().filter(|d| d.read(cx).has_text()).cloned() else {
            return;
        };
        doc.update(cx, |d, cx| d.leave(w, cx));
        // (its name when none is typed; a `:` cannot be in a file's)
        let now = chrono::Local::now().format("%-d %b %H.%M").to_string();
        let name = cx.new(|cx| TextField::new(w, cx).placeholder(now.clone()));
        w.open_dialog(cx, move |dialog, _, _| {
            let (field, doc, now) = (name.clone(), doc.clone(), now.clone());
            let save = Rc::new(move |w: &mut Window, cx: &mut App| {
                let typed = field.read(cx).text().trim().to_owned();
                let name = if typed.is_empty() { &now } else { &typed };
                doc.update(cx, |d, cx| d.named_version(name, cx));
                w.close_dialog(cx);
            });
            let enter = save.clone();
            dialog
                .title("Save Checkpoint")
                .child(
                    text_input(&name)
                        .aria_label("Checkpoint name")
                        .on_submit(move |_, w, cx| enter(w, cx)),
                )
                .action(dialog::cancel("checkpoint-cancel"))
                .action(
                    Button::new("save-version")
                        .primary()
                        .label("Save")
                        .on_click(move |_, w, cx| save(w, cx)),
                )
        });
    }
    pub(super) fn versions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().filter(|d| d.read(cx).has_text()).cloned() else {
            return;
        };
        doc.update(cx, |d, cx| d.leave(w, cx));
        let dir = doc.read(cx).history_dir();
        let list = move || {
            crate::ui::editor::history::list(&dir)
                .into_iter()
                .filter_map(|p| {
                    let stem = p.file_stem()?.to_str()?;
                    let (date, title) = stem.split_at_checked(29)?;
                    Some(row(
                        "Local versions",
                        title.trim().into(),
                        date.get(..19)?.replace('.', ":"),
                        p.to_str()?.into(),
                    ))
                })
                .collect()
        };
        let pick = Self::chosen(cx, move |this, v, w, cx| {
            let Ok(old) = std::fs::read_to_string(v) else {
                this.status = "Version unavailable".into();
                cx.notify();
                return;
            };
            let current = std::rc::Rc::new(doc.read(cx).source.clone());
            let old = std::rc::Rc::new(old);
            let identical = current == old;
            let (summary, sides) = comparison(&current, &old);
            let doc = doc.clone();
            widgets::open_dialog(w, cx, move |dialog, _, cx| {
                let (doc, current, old) = (doc.clone(), current.clone(), old.clone());
                let mut dialog = dialog
                    .title("Compare Version")
                    .description(summary.clone())
                    .w(px(560.));
                for (what, text) in sides.iter().flatten() {
                    dialog = dialog.child(passage(what, text, 150., cx));
                }
                dialog.action(dialog::cancel("version-cancel")).action(
                    Button::new("restore-version")
                        .primary()
                        .label("Restore Entire File")
                        .disabled(identical)
                        .on_click(move |_, w, cx| {
                            doc.update(cx, |d, cx| d.restore_version(&current, &old, w, cx));
                            w.close_dialog(cx);
                        }),
                )
            });
        });
        Self::show_picker(
            ("Version History", "No local versions yet"),
            MatchMode::Words,
            list,
            pick,
            w,
            cx,
        );
    }
    pub(super) fn health(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.doc().map(|d| d.read(cx)).filter(|d| d.tex) else {
            return;
        };
        let (root, files, path, problems) = (
            self.root.clone(),
            d.files(cx),
            d.path.clone(),
            d.problems.clone(),
        );
        let open: HashMap<_, _> = self
            .tabs
            .iter()
            .filter_map(|d| d.read(cx).open_text())
            .collect();
        let list = move || {
            let dir = crate::document::main_dir(&root, &path);
            let root = root.canonicalize().unwrap_or(root);
            let mut texts = HashMap::new();
            for (p, t) in files.tree() {
                if let Ok(rel) = p.strip_prefix(&root) {
                    let f = crate::ui::slashed(rel);
                    texts.insert(f.clone(), open.get(&f).cloned().unwrap_or(t));
                }
            }
            let mut findings = check(&texts, &dir, &root, &open);
            for problem in problems {
                let file = problem
                    .file
                    .as_deref()
                    .unwrap_or(&path)
                    .trim_start_matches("./");
                let line = problem.line.unwrap_or(1);
                findings.push((file.to_owned(), line, problem.message));
            }
            findings.sort();
            findings.dedup();
            findings
                .into_iter()
                .map(|(f, n, msg)| {
                    row(
                        "Findings",
                        msg,
                        format!("{f} · line {n}"),
                        if texts.contains_key(&f) {
                            format!("{n} {f}")
                        } else {
                            String::new()
                        },
                    )
                })
                .collect()
        };
        let pick = Self::chosen(cx, |this, v, w, cx| {
            let Some((n, path)) = v.split_once(' ') else {
                return;
            };
            this.remember(cx);
            this.open(path.to_string(), w, cx);
            this.with_doc(cx, |d, cx| {
                if d.path == path {
                    let at = d
                        .source
                        .split_inclusive('\n')
                        .take(n.parse::<usize>().unwrap_or(1).saturating_sub(1))
                        .map(str::len)
                        .sum();
                    d.visit_offset(at, w, cx);
                }
            });
            this.take_keys(w, cx);
        });
        Self::show_picker(
            ("Document Health", "No issues found in scanned files"),
            MatchMode::Words,
            list,
            pick,
            w,
            cx,
        );
    }
}

type Texts = HashMap<String, String>;
fn check(texts: &Texts, dir: &Path, root: &Path, open: &Texts) -> Vec<(String, usize, String)> {
    let mut labels = HashSet::new();
    let mut citations = HashSet::new();
    let mut issues = vec![];
    let mut uses = vec![];
    for bib in insert::bib_files(&texts.values().cloned().collect::<Vec<_>>().join("\n"), dir) {
        if let Ok(p) = bib.canonicalize()
            && let Ok(rel) = p.strip_prefix(root)
            && let Some(t) = open
                .get(&crate::ui::slashed(rel))
                .cloned()
                .or_else(|| std::fs::read_to_string(p).ok())
        {
            citations.extend(insert::bib_entries(&t).into_iter().map(|e| e.key));
        }
    }
    for (file, src) in texts {
        let skip = scan::verbatim_regions(src);
        let mut offset = 0;
        for (i, line) in src.split_inclusive('\n').enumerate() {
            let start = offset;
            offset += line.len();
            let line = &line[..scan::comment_start(line).unwrap_or(line.len())];
            for (at, _) in line.match_indices('\\') {
                if skip.iter().any(|r| r.contains(&(start + at)))
                    || line[..at].bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1
                {
                    continue;
                }
                let s = &line[at + 1..];
                let cmd = &s[..s.bytes().take_while(u8::is_ascii_alphabetic).count()];
                let mut rest = s[cmd.len()..].trim_start_matches('*').trim_start();
                while rest.starts_with('[')
                    && let Some(end) = scan::opts_close(rest, 0)
                {
                    rest = rest[end + 1..].trim_start();
                }
                if !rest.starts_with('{') {
                    continue;
                }
                let Some(end) = scan::group_close(rest, 0) else {
                    continue;
                };
                let key = rest[1..end].trim();
                if key.contains(['\\', '{', '#']) {
                    continue;
                }
                let loc = |msg| (file.clone(), i + 1, msg);
                match cmd {
                    "label" => {
                        if !labels.insert(key) {
                            issues.push(loc(format!("Duplicate label “{key}”")))
                        }
                    }
                    "bibitem" => {
                        citations.insert(key.to_owned());
                    }
                    "ref" | "eqref" | "pageref" | "autoref" | "cref" | "Cref" | "cite"
                    | "citet" | "citep" | "parencite" | "textcite" | "autocite" => {
                        for k in key.split(',') {
                            uses.push((file, i + 1, k.trim(), cmd.contains("cite")))
                        }
                    }
                    "includegraphics" | "input" | "include" | "addbibresource" | "bibliography" => {
                        let ext: &[&str] = match cmd {
                            "includegraphics" => &["pdf", "png", "jpg", "jpeg", "eps"],
                            "input" | "include" => &["tex"],
                            _ => &["bib"],
                        };
                        for name in key.split(',').map(str::trim) {
                            let p = dir.join(name);
                            if !p.is_file()
                                && !ext
                                    .iter()
                                    .any(|e| dir.join(format!("{name}.{e}")).is_file())
                            {
                                issues.push(loc(format!(
                                    "File not found beside main document “{name}”"
                                )))
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    for (file, n, key, cite) in uses {
        if !(if cite {
            citations.contains(key)
        } else {
            labels.contains(key)
        }) {
            let kind = if cite { "citation" } else { "reference" };
            issues.push((file.clone(), n, format!("Unresolved {kind} “{key}”")));
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::{Texts, check, comparison};

    /// A checkpoint with no name typed is saved under the time.
    #[gpui_kit::test]
    fn a_checkpoint_needs_no_name(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::{project, untouched};
        use crate::ui::dialog::WindowExt as _;
        use gpui_kit::test::TestWindowExt;
        let dir = project("checkpoint", &[("notes.txt", b"words")]);
        let (ws, cx) = untouched(&dir, Some("notes.txt"), cx);
        for (typed, named) in [
            ("", chrono::Local::now().format("%-d %b ").to_string()),
            ("Draft", "Draft”".into()),
        ] {
            ws.update_in(cx, |s, w, c| s.save_checkpoint(w, c));
            cx.run_until_parked();
            cx.update(|w, cx| w.simulate_next_frame(cx));
            cx.simulate_input(typed);
            cx.update(|w, cx| w.press("enter", cx));
            cx.run_until_parked();
            assert!(!cx.update(|w, cx| w.has_active_dialog(cx)));
            let status = cx.read(|cx| ws.read(cx).doc().unwrap().read(cx).status.clone());
            assert!(
                status.starts_with(&format!("Saved checkpoint “{named}")),
                "{status}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn checks_forward_references_comments_and_bibliography() {
        let dir = std::env::temp_dir().join("nonexistent-rtd-test-dir");
        let texts = Texts::from([(
            "a.tex".into(),
            r"\ref{ok} \citep[see]{book,bad} % \ref{ignored}
\label{ok}\label{ok}\bibitem{book}
\includegraphics[width=2cm]{absent}
\eqref{unknown}"
                .into(),
        )]);
        let v = check(&texts, &dir, &dir, &Texts::new());
        assert_eq!(v.len(), 4, "{v:?}");
        assert!(v.iter().any(|(_, n, m)| *n == 1 && m.contains("bad")));
        let (summary, sides) = comparison("α\nb\nc", "α\nd\nc");
        assert!(summary.contains("line 2"));
        assert_eq!(
            sides.unwrap()[1],
            ("Selected · 1 line".into(), "d\n".into())
        );
    }
}
