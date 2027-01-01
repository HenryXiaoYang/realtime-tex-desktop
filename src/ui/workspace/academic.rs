// Changes to the whole project, each shown before it is made (Replace in Project, a label renamed),
// the lists of equations and symbols, and the bibliography: sources, their .bib file, a DOI.
use super::{
    authoring::{Answer, done},
    git_review::{code_box, patch_line},
    insert_tab::MatchMode,
    navigate::row,
    *,
};
use crate::document::{
    academic::{self, Operation, Revision},
    classes::{self, Class, Front},
    element::{self, Kind},
    front::{self, Part},
    insert, preamble, refer, scan,
};
use crate::ui::dialog::WindowExt;
use crate::ui::editor::read_text;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    ops::Range,
};

/// The .aux files of the most recent LaTeX run, as one text: the main file's, and those of the
/// files it includes.
pub(super) fn aux(root: &Path, path: &str) -> String {
    let main = crate::document::main_for(root, path);
    let name = PathBuf::from(&main).with_extension("aux");
    let Some(name) = name.file_name() else {
        return String::new();
    };
    let mut dirs = vec![crate::engine::build_dir(root, path).join("bg")];
    if main != path {
        dirs.push(crate::engine::build_dir(root, &main).join("bg"));
    }
    let newest = dirs
        .into_iter()
        .flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter_map(|d| Some((d.join(name).metadata().ok()?.modified().ok()?, d)))
        .max_by_key(|(time, _)| *time);
    let Some((_, dir)) = newest else {
        return String::new();
    };
    let mut text = fs::read_to_string(dir.join(name)).unwrap_or_default();
    let parts: Vec<_> = text
        .lines()
        .filter_map(|l| l.strip_prefix("\\@input{")?.strip_suffix('}'))
        .filter_map(|part| fs::read_to_string(dir.join(part)).ok())
        .collect();
    for part in parts {
        text += &part;
    }
    text
}

fn project_path(root: &Path, name: &str) -> Result<PathBuf, String> {
    let path = root.join(name);
    if path.is_symlink()
        || !path.is_file()
        || !path
            .canonicalize()
            .is_ok_and(|p| root.canonicalize().is_ok_and(|r| p.starts_with(r)))
    {
        return Err(format!("Cannot safely edit {name} in this project"));
    }
    Ok(path)
}

/// The project's files and their text. A file that cannot be read safely is an error, or with
/// `skip` (a list only looked at) left out.
fn read_project(
    root: &Path,
    s: &settings::AppSettings,
    mut open: BTreeMap<String, String>,
    bib: bool,
    skip: bool,
) -> Result<Vec<(String, String)>, String> {
    let (files, stopped) = if bib {
        search::project_files(root, s, |p| p.to_ascii_lowercase().ends_with(".bib"))
    } else {
        search::tex_files(root, s)
    };
    if stopped && !skip {
        return Err("Project scan incomplete. Open a smaller project folder.".into());
    }
    let mut result = vec![];
    let mut seen = HashSet::new();
    for path in files {
        let text = (|| {
            let file = project_path(root, &path)?;
            if !seen.insert(file.canonicalize().map_err(|e| e.to_string())?) {
                return Err(format!("Duplicate path to {path}"));
            }
            match open.remove(&path) {
                Some(text) => Ok(text),
                None => read_text(&file, path.ends_with(".tex"))
                    .map(|t| t.0)
                    .map_err(|e| format!("Cannot read {path}. {e}")),
            }
        })();
        match text {
            Ok(text) => result.push((path, text)),
            Err(_) if skip => {}
            Err(e) => return Err(e),
        }
    }
    Ok(result)
}

/// The changed lines of a file, those put in and those taken out.
fn excerpt(path: &str, count: &str, lines: &[(bool, String)], cx: &App) -> Div {
    let theme = cx.theme();
    let muted = theme.muted_foreground;
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap_1p5()
        .child(
            div()
                .px_1()
                .flex()
                .gap_2()
                .text_sm()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(path.to_owned()),
                )
                .child(div().flex_none().text_color(muted).child(count.to_owned())),
        )
        .child(code_box(cx).children(lines.iter().map(|(added, line)| {
            let sign = if *added { '+' } else { '-' };
            patch_line(format!("{sign}{line}").into(), theme)
        })))
}

impl Workspace {
    pub(super) fn academic_job<T: Send + 'static>(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.status = "Preparing…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move { job() });
        cx.spawn_in(w, async move |this, cx| {
            let r = task.await;
            let _ = this.update_in(cx, |s, w, cx| {
                s.status.clear();
                match r {
                    Ok(data) => done(s, data, w, cx),
                    Err(e) => s.status = e,
                }
                cx.notify();
            });
        })
        .detach()
    }
    fn snapshots(&self, cx: &App) -> BTreeMap<String, String> {
        self.tabs
            .iter()
            .filter_map(|d| d.read(cx).open_text())
            .collect()
    }
    pub(super) fn replace_project(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.form(
            "Replace Across Project",
            vec![
                ("Printed text · case sensitive", String::new()),
                ("Replace with", String::new()),
            ],
            false,
            "Preview Changes",
            Rc::new(|s, v, _, c| s.plan(Operation::Replace(v[0].clone(), v[1].clone()), 0, c)),
            w,
            cx,
        );
    }

    /// What `op` changes in the project's files, then its preview; or what is wrong with the
    /// value in field `at`.
    fn plan(&mut self, op: Operation, at: usize, cx: &mut Context<Self>) -> Task<Answer> {
        let (root, settings, open) = (
            self.root.clone(),
            settings::AppSettings::get(cx).clone(),
            self.snapshots(cx),
        );
        Self::form_job(
            at,
            cx,
            move || op.plan(read_project(&root, &settings, open, false, false)?),
            Self::preview,
        )
    }

    /// Shows `plan`, to apply it or not.
    fn preview(&mut self, plan: Vec<Revision>, w: &mut Window, cx: &mut Context<Self>) {
        let preview: Vec<_> = plan
            .iter()
            .map(|r| {
                let diff = similar::TextDiff::from_lines(&r.before, &r.after);
                let lines: Vec<(bool, String)> = diff
                    .iter_all_changes()
                    .filter(|ch| ch.tag() != similar::ChangeTag::Equal)
                    .take(18)
                    .map(|ch| {
                        (
                            ch.tag() == similar::ChangeTag::Insert,
                            ch.value().trim().chars().take(220).collect(),
                        )
                    })
                    .collect();
                (r.path.clone(), count(r.count, "match", "matches"), lines)
            })
            .collect();
        let weak = cx.entity().downgrade();
        let plan = Rc::new(plan);
        widgets::open_dialog(w, cx, move |dialog, w, cx| {
            let (weak, plan) = (weak.clone(), plan.clone());
            dialog
                .title(format!("Review Changes · {}", count(plan.len(), "file", "files")))
                .w(px(660.))
                .description("Excerpts show up to 18 changed lines per file. Each tab has its own undo. Auto-save settings apply.")
                .child(
                    div()
                        .id("project-diff")
                        .max_h((w.viewport_size().height - px(290.)).clamp(px(96.), px(340.)))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .children(
                            preview
                                .iter()
                                .map(|(path, count, lines)| excerpt(path, count, lines, cx)),
                        ),
                )
                .action(dialog::cancel("cancel-project"))
                .action(
                    Button::new("apply-project")
                        .debug_selector(|| "apply-project".into())
                        .primary()
                        .label("Apply to All Listed Files")
                        .on_click(move |_, w, cx| {
                            w.close_dialog(cx);
                            let _ = weak.update(cx, |s, cx| {
                                s.apply_plan(&plan, w, cx);
                            });
                        }),
                )
        });
    }

    /// Makes the changes of `plan`, each in its file's tab: whether all of them were made.
    pub(super) fn apply_plan(
        &mut self,
        plan: &[Revision],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let original = self.doc().cloned();
        let mut ready = vec![];
        // Preflight every buffer before editing any. Opening 100 chapters must
        // not start 100 engines. Start each one when its tab is first shown.
        for change in plan {
            let path = &change.path;
            if project_path(&self.root, path).is_err() {
                self.status = format!("Cannot edit {path}");
                cx.notify();
                return false;
            }
            self.open_tab(path.clone(), true, w, cx);
            let Some(doc) = self.doc().cloned().filter(|d| d.read(cx).path == *path) else {
                return false;
            };
            let valid = doc.update(cx, |d, cx| {
                d.leave(w, cx);
                d.check_disk(w, cx);
                d.conflict.is_none() && d.source == change.before
            });
            if !valid {
                self.status = format!("{path} changed. Nothing applied. Run the preview again.");
                cx.notify();
                return false;
            }
            ready.push(doc);
        }
        let mut done = 0;
        for (change, doc) in plan.iter().zip(ready) {
            doc.update(cx, |d, cx| {
                d.review_edit(&change.before, &change.after, w, cx)
            });
            if doc.read(cx).source != change.after {
                break;
            }
            done += 1;
        }
        if let Some(ix) = self.tabs.iter().position(|d| Some(d) == original.as_ref()) {
            self.activate(ix, cx);
        }
        self.status = format!(
            "Updated {done} of {} · Undo in each tab",
            count(plan.len(), "file", "files")
        );
        cx.notify();
        done == plan.len()
    }

    /// The files `doc`'s document is made of and their text, as the tabs have it.
    fn document_files(&self, doc: &Entity<Doc>, cx: &App) -> Vec<(String, String)> {
        let mut open = self.snapshots(cx);
        let root = self.root.canonicalize();
        let root = root.as_ref().unwrap_or(&self.root);
        let files = doc
            .read(cx)
            .files(cx)
            .tree()
            .into_iter()
            .map(|(path, text)| {
                let file = path.canonicalize().unwrap_or(path);
                let path = crate::ui::slashed(file.strip_prefix(root).unwrap_or(&file));
                // (as a tab reads it: its line ends too)
                let read = || Some(read_text(&file, true).ok()?.0);
                let text = open.remove(&path).or_else(read).unwrap_or(text);
                (path, text)
            });
        files.collect()
    }

    /// Gives the element of `kind` at `start` of `doc` the label `new`, and the references to its
    /// old one with it: at once while they are all in its file, else through the preview. An
    /// error says why it keeps the old one.
    pub(super) fn set_label(
        &mut self,
        doc: &Entity<Doc>,
        (kind, start): (Kind, usize),
        new: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), SharedString> {
        let new = new.trim();
        if let Some(why) = element::hint(kind, "label", new) {
            return Err(why.into());
        }
        let d = doc.read(cx);
        let old = d
            .element_from(kind, start)
            .and_then(|el| {
                let mut fields = element::fields(&d.source, &el).into_iter();
                Some(fields.find(|f| f.key == "label")?.value)
            })
            .ok_or("What it labels has moved. Select it again.")?;
        if old == new {
            return Ok(());
        }
        let files = self.document_files(doc, cx);
        let (mut defined, mut used) = (0, 0);
        for (path, text) in &files {
            for (definition, r) in academic::label_keys(text) {
                let key = &text[r];
                if definition && key == new {
                    return Err(format!("Already used in {path}").into());
                }
                if key == old {
                    *(if definition { &mut defined } else { &mut used }) += 1;
                }
            }
        }
        // none is about it alone: with its label twice, they go to the other one
        if old.is_empty() || used == 0 || defined > 1 {
            doc.update(cx, |d, cx| d.set_field_at(kind, start, "label", new, cx));
            return Ok(());
        }
        let references = count(used, "reference", "references");
        if new.is_empty() {
            return Err(format!("Needed by {references}").into());
        }
        let plan = Operation::Rename(old.clone(), new.into()).plan(files)?;
        let path = doc.read(cx).path.clone();
        if plan.iter().any(|change| change.path != path) {
            self.preview(plan, w, cx);
            return Ok(());
        }
        doc.update(cx, |d, cx| {
            let keys = academic::label_keys(&d.source).into_iter().map(|k| k.1);
            let keys: Vec<_> = keys.filter(|r| d.source[r.clone()] == old).collect();
            d.replace_ranges(&keys, new, cx);
            d.status = format!("Renamed the label and {references} to it");
        });
        Ok(())
    }

    pub(super) fn rename_form(&mut self, key: String, w: &mut Window, c: &mut Context<Self>) {
        self.form(
            "Rename Label",
            vec![("New key", key.clone())],
            false,
            "Preview References",
            Rc::new(move |s, v, _, c| {
                s.plan(Operation::Rename(key.clone(), v[0].trim().into()), 0, c)
            }),
            w,
            c,
        );
    }

    pub(super) fn rename_label(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (root, settings, open) = (
            self.root.clone(),
            settings::AppSettings::get(cx).clone(),
            self.snapshots(cx),
        );
        let pick = Self::chosen(cx, |s, k, w, c| s.rename_form(k.to_string(), w, c));
        Self::show_picker(
            ("Rename Label", "No labels found"),
            MatchMode::Words,
            move || {
                let mut list = vec![];
                for (path, src) in
                    read_project(&root, &settings, open, false, true).unwrap_or_default()
                {
                    for (def, r) in academic::label_keys(&src) {
                        if def {
                            list.push(row(
                                "Label",
                                src[r.clone()].into(),
                                path.clone(),
                                src[r].into(),
                            ))
                        }
                    }
                }
                list
            },
            pick,
            w,
            cx,
        );
    }

    pub(super) fn equations(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (root, settings, open) = (
            self.root.clone(),
            settings::AppSettings::get(cx).clone(),
            self.snapshots(cx),
        );
        let pick = Self::chosen(cx, |s, key, w, c| {
            if let Some((at, path)) = key.split_once(':')
                && let Ok(at) = at.parse()
            {
                s.remember(c);
                s.open(path.to_string(), w, c);
                if let Some(d) = s.doc().filter(|d| d.read(c).path == path) {
                    d.update(c, |d, c| d.visit_offset(at, w, c));
                }
            }
        });
        Self::show_picker(
            ("Go to Equation", "No display equations found"),
            MatchMode::Words,
            move || {
                let mut list = vec![];
                for (path, src) in
                    read_project(&root, &settings, open, false, true).unwrap_or_default()
                {
                    let numbers = refer::label_numbers(&aux(&root, &path));
                    let mut regions = scan::display_math_regions(&src);
                    regions.sort_by_key(|r| r.start);
                    for (i, r) in regions.iter().enumerate() {
                        let body = &src[r.clone()];
                        let keys = insert::labels(body)
                            .into_iter()
                            .map(|l| l.key)
                            .collect::<Vec<_>>()
                            .join(", ");
                        let math = body.split_whitespace().collect::<Vec<_>>().join(" ");
                        list.push(row(
                            "Equation",
                            format!(
                                "{} · {}  {}",
                                keys.split(", ")
                                    .find_map(|k| numbers.get(k))
                                    .map(|n| format!("({n})"))
                                    .unwrap_or_else(|| format!("Display {}", i + 1)),
                                path,
                                keys
                            ),
                            math,
                            format!("{}:{path}", r.start),
                        ));
                    }
                }
                list
            },
            pick,
            w,
            cx,
        )
    }

    pub(super) fn symbols(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ready_doc(w, cx).is_none() {
            return;
        }
        let pick = Self::chosen(cx, |s, k, _, c| {
            s.with_doc(c, |d, c| {
                d.insert_inline(
                    k,
                    if k.contains("\\therefore") {
                        &["amssymb"]
                    } else {
                        &[]
                    },
                    c,
                )
            })
        });
        Self::show_picker(
            ("Insert Symbol", "No matching symbol"),
            MatchMode::Words,
            || {
                let mut list = vec![];
                let mut seen = HashSet::new();
                for (symbols, commands) in [
                    (
                        "αβγδεζηθικλμνξπρστυφχψω",
                        "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi pi rho sigma tau upsilon phi chi psi omega",
                    ),
                    (
                        "ΓΔΘΛΞΠΣΥΦΨΩ",
                        "Gamma Delta Theta Lambda Xi Pi Sigma Upsilon Phi Psi Omega",
                    ),
                    (
                        "∑∏∫∮∞∇∂√±×÷·≈≠≤≥≡∝∈∉⊂⊆∪∩∅∀∃→←↔⇒⇔∴",
                        "sum prod int oint infty nabla partial sqrt pm times div cdot approx neq leq geq equiv propto in notin subset subseteq cup cap emptyset forall exists rightarrow leftarrow leftrightarrow Rightarrow Leftrightarrow therefore",
                    ),
                ] {
                    for (glyph, cmd) in symbols.chars().zip(commands.split_whitespace()) {
                        let tex = if cmd == "sqrt" {
                            "$\\sqrt{}$".into()
                        } else {
                            format!("$\\{cmd}$")
                        };
                        seen.insert(glyph.to_string());
                        list.push(row("Math", format!("{glyph}    {cmd}"), tex.clone(), tex));
                    }
                }
                for &(glyph, tex) in insert_tab::SYMBOLS {
                    if seen.insert(glyph.to_owned()) {
                        list.push(row("Symbol", glyph.into(), tex.into(), tex.into()))
                    }
                }
                list
            },
            pick,
            w,
            cx,
        );
    }
}

fn definition(src: &str, bib: bool) -> Vec<(String, Range<usize>)> {
    if bib {
        academic::entries(src)
            .into_iter()
            .map(|(e, r)| (e.key, r))
            .collect()
    } else {
        academic::macros(src)
    }
}

fn revise(src: &str, range: Range<usize>, text: &str, bib: bool) -> Result<String, String> {
    let text = text.trim();
    let found = definition(text, bib);
    let [(name, r)] = found.as_slice() else {
        return Err("Enter one complete definition".into());
    };
    if r.start != 0 || r.end != text.len() || name.is_empty() {
        return Err("Check the definition and delimiters".into());
    }
    let allow_override = !bib && text.starts_with("\\renewcommand");
    if !allow_override
        && definition(src, bib)
            .iter()
            .any(|(key, r)| key == name && *r != range)
    {
        return Err(format!("{name} already exists in this file"));
    }
    let mut out = src.to_owned();
    if range.is_empty() {
        out.replace_range(range, &format!("\n{text}\n"));
    } else {
        out.replace_range(range, text)
    }
    Ok(out)
}

/// `new` in place of `old` in `doc`; not when the file has changed since `old`.
pub(super) fn write(
    doc: &Entity<Doc>,
    old: &str,
    new: &str,
    w: &mut Window,
    c: &mut App,
) -> Result<(), String> {
    doc.update(c, |d, c| {
        d.review_edit(old, new, w, c);
        if d.source == new {
            Ok(())
        } else {
            Err("The file changed on disk or in its tab. Copy this, close and try again.".into())
        }
    })
}

fn fetch_doi(input: &str) -> Result<String, String> {
    use std::process::Stdio;
    let url = academic::doi_url(input).ok_or("Enter a DOI like 10.1038/nphys1170")?;
    let response = crate::engine::command("curl")
        .args([
            "-q",
            "-gfsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--max-time",
            "12",
            "--max-filesize",
            "262144",
            "-H",
            "Accept: application/x-bibtex",
            "--url",
            &url,
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Cannot start curl. {e}"))?;
    if !response.status.success() {
        return Err("DOI lookup failed. Check the DOI and connection.".into());
    }
    let text = String::from_utf8(response.stdout).map_err(|_| "Invalid DOI response")?;
    let text = text.trim();
    if text.len() > 262144 || revise("", 0..0, text, true).is_err() {
        return Err("The publisher did not return one BibTeX record".into());
    }
    Ok(text.to_owned())
}

/// `file` as a document in `dir` names it.
fn named_from(dir: &Path, file: &Path) -> String {
    let real = |p: &Path| p.canonicalize().unwrap_or(p.to_path_buf());
    let (dir, file) = (real(dir), real(file));
    let up = dir.ancestors().position(|d| file.starts_with(d));
    let up = up.unwrap_or(0);
    let shared = dir.ancestors().nth(up).unwrap_or(&dir);
    let rest = file.strip_prefix(shared).unwrap_or(&file);
    "../".repeat(up) + &crate::ui::slashed(rest)
}

/// The text of the class of the document `main` in `dir`, and of the packages beside it.
fn house_text(dir: &Path, main: &str) -> String {
    let packages = preamble::packages(main).into_iter();
    let mut names: Vec<_> = packages.map(|p| dir.join(format!("{p}.sty"))).collect();
    if let Some(class) = preamble::class(main) {
        let class = format!("{class}.cls");
        let own = dir.join(&class);
        names.extend(if own.is_file() {
            Some(own)
        } else {
            crate::engine::kpsewhich(&class)
        });
    }
    let text = |p: &PathBuf| Some(String::from_utf8_lossy(&fs::read(p).ok()?).into_owned());
    names.iter().filter_map(text).collect()
}

impl Workspace {
    /// Cites `keys` (`a,b`) by `\command` at the caret of `doc`, whose document then prints them.
    pub(super) fn cite(
        &mut self,
        doc: &Entity<Doc>,
        (keys, command): (&str, &str),
        w: &mut Window,
        c: &mut Context<Self>,
    ) {
        // the first file that has each
        let mut left: Vec<_> = keys.split(',').collect();
        let mut bibs = doc.read(c).files(c).bib_files();
        bibs.retain(|p| {
            let before = left.len();
            let entries = insert::bib_entries(&fs::read_to_string(p).unwrap_or_default());
            left.retain(|k| !entries.iter().any(|e| e.key == *k));
            left.len() < before
        });
        let before = doc.read(c).source.len();
        doc.update(c, |d, c| d.insert_citation(keys, command, c));
        if doc.read(c).source.len() != before {
            self.link_bibliography(doc, bibs, true, "", w, c);
        }
    }

    pub(super) fn print_bibliography(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        let files = self.document_files(&doc, c);
        let has = |token: &str| {
            let live = |t: &String| {
                scan::find_live_token(t, 0..t.len(), token, &scan::verbatim_regions(t)).is_some()
            };
            files.iter().any(|(_, t)| live(t))
        };
        if insert::has_bibliography(&files.iter().map(|f| f.1.as_str()).collect::<Vec<_>>()) {
            if has("\\addbibresource") && !has("\\printbibliography") {
                self.insert_block("\\printbibliography", c);
            } else {
                self.status = "The document has its bibliography already".into();
            }
            return c.notify();
        }
        // of several, those with something cited
        let mut bibs = doc.read(c).files(c).bib_files();
        let cited = |p: &PathBuf| {
            let text = fs::read_to_string(p).unwrap_or_default();
            let entries = insert::bib_entries(&text);
            entries
                .iter()
                .any(|e| files.iter().any(|(_, t)| t.contains(&e.key)))
        };
        if bibs.iter().any(cited) {
            bibs.retain(cited);
        }
        if bibs.is_empty() {
            self.status = "No .bib file beside the document yet. New Entry makes one".into();
            return c.notify();
        }
        self.link_bibliography(&doc, bibs, false, "", w, c);
    }

    /// Has the main file of `doc`'s document print what is cited from `bibs`, when it has no
    /// bibliography yet, and says so after `said`. In the undo step of the edit just made to
    /// `doc` with `joined`, when that is the main file.
    fn link_bibliography(
        &mut self,
        doc: &Entity<Doc>,
        bibs: Vec<PathBuf>,
        joined: bool,
        said: &str,
        w: &mut Window,
        c: &mut Context<Self>,
    ) {
        self.status = said.to_string();
        c.notify();
        let dir = doc.read(c).dir();
        let main = crate::document::main_for(&self.root, &doc.read(c).path);
        let files = self.document_files(doc, c);
        let texts: Vec<_> = files.iter().map(|f| f.1.as_str()).collect();
        let Some((_, text)) = files.iter().find(|f| f.0 == main) else {
            return;
        };
        if bibs.is_empty()
            || insert::has_bibliography(&texts)
            || preamble::begin_document(text).is_none()
        {
            return;
        }
        let bibs: Vec<_> = bibs.iter().map(|p| named_from(&dir, p)).collect();
        if let Some(bib) = bibs.iter().find(|b| b.contains([' ', ',', '%', '#', '~'])) {
            self.status = format!("{said}Rename {bib}, with no spaces or signs, to cite from it");
            return;
        }
        let (doc, said, text) = (doc.clone(), said.to_string(), text.clone());
        let source = doc.read(c).source.clone();
        let house = c
            .background_executor()
            .spawn(async move { house_text(&dir, &text) });
        c.spawn_in(w, async move |this, c| {
            let house = house.await;
            let _ = this.update_in(c, |s, w, c| {
                let files = s.document_files(&doc, c);
                let (own, others): (Vec<_>, Vec<_>) = files.iter().partition(|f| f.0 == main);
                let others: Vec<_> = others.iter().map(|f| f.1.as_str()).collect();
                let linked = own
                    .first()
                    .and_then(|(_, text)| insert::link_bibliography(text, &others, &bibs, &house));
                let Some((parts, added)) = linked else {
                    return;
                };
                let shown = s.active;
                if doc.read(c).path != main {
                    s.open_tab(main.clone(), true, w, c);
                }
                let target = s.tabs.iter().find(|d| d.read(c).path == main).cloned();
                s.activate(shown, c);
                let done = target.is_some_and(|d| {
                    d.update(c, |d, c| {
                        d.leave(w, c);
                        d.check_disk(w, c);
                        if d.conflict.is_some() || d.source != own[0].1 {
                            return false;
                        }
                        let joined = joined && d.source == source;
                        d.insert_parts(&parts, joined, w, c);
                        true
                    })
                });
                let what = added.join(" and ");
                s.status = if done {
                    format!("{said}Added {what} to {main}. Undo there takes it out")
                } else {
                    format!("{said}{main} changed: put {what} in it")
                };
                c.notify();
            });
        })
        .detach();
    }

    pub(super) fn add_abstract(&mut self, w: &mut Window, c: &mut Context<Self>) {
        self.add_front(Part::Abstract, w, c)
    }

    pub(super) fn add_keywords(&mut self, w: &mut Window, c: &mut Context<Self>) {
        self.add_front(Part::Keywords, w, c)
    }

    /// The caret in the paper's abstract or its keywords, in whichever of its files has them, else
    /// in an empty one where its class wants it, in the main file.
    fn add_front(&mut self, part: Part, w: &mut Window, c: &mut Context<Self>) {
        if !self.visual_ready(c) {
            return;
        }
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        let files = self.document_files(&doc, c);
        if let Some((file, _)) = files.iter().find(|f| front::find(&f.1, part).is_some()) {
            return self.go_front(file.clone(), part, classes::named(""), w, c);
        }
        let main = crate::document::main_for(&self.root, &doc.read(c).path);
        let text = files.into_iter().find(|f| f.0 == main).map(|f| f.1);
        let text = text.unwrap_or_default();
        let class = classes::of(&text);
        if class.front != Front::Unsure || preamble::begin_document(&text).is_none() {
            return self.new_front(main, &text, part, class, w, c);
        }
        // what the class says of itself
        let (dir, main_text) = (doc.read(c).dir(), text.clone());
        let house = c
            .background_executor()
            .spawn(async move { house_text(&dir, &main_text) });
        c.spawn_in(w, async move |this, c| {
            let house = house.await;
            let _ = this.update_in(c, |s, w, c| {
                // (not over what was turned to meanwhile)
                if s.doc() == Some(&doc) {
                    s.new_front(main, &text, part, front::made_from(&house), w, c)
                }
            });
        })
        .detach();
    }

    fn new_front(
        &mut self,
        main: String,
        text: &str,
        part: Part,
        class: &'static Class,
        w: &mut Window,
        c: &mut Context<Self>,
    ) {
        match front::opening(text, part, class) {
            Ok(_) => self.go_front(main, part, class, w, c),
            Err(why) => {
                self.status = why;
                c.notify();
            }
        }
    }

    fn go_front(
        &mut self,
        file: String,
        part: Part,
        class: &'static Class,
        w: &mut Window,
        c: &mut Context<Self>,
    ) {
        if self.doc().is_none_or(|d| d.read(c).path != file) {
            self.remember(c);
            self.open(file, w, c);
        }
        if let Some(doc) = self.doc().cloned() {
            doc.update(c, |d, c| d.go_front(part, class, w, c));
        }
    }

    pub(super) fn import_doi(&mut self, w: &mut Window, c: &mut Context<Self>) {
        self.form(
            "Import DOI",
            vec![("DOI · sent to doi.org", String::new())],
            false,
            "Look Up",
            Rc::new(|_, v, _, c| {
                Self::form_job(0, c, move || fetch_doi(&v[0]), Self::new_bib_entry)
            }),
            w,
            c,
        );
    }

    pub(super) fn add_entry(&mut self, w: &mut Window, c: &mut Context<Self>) {
        self.new_bib_entry(
            "@article{key,\n  author = {},\n  title = {},\n  year = {}\n}".into(),
            w,
            c,
        );
    }

    fn new_bib_entry(&mut self, text: String, w: &mut Window, c: &mut Context<Self>) {
        let root = self.root.clone();
        let settings = settings::AppSettings::get(c).clone();
        let own = self.doc().map(|d| d.read(c));
        let active = own
            .map(|d| d.path.clone())
            .filter(|p| p.to_lowercase().ends_with(".bib"));
        let (files, dir) = own.map(|d| (d.files(c), d.dir())).unzip();
        self.academic_job(
            w,
            c,
            move || {
                // where the document has its references, or else its main file
                let its = files.and_then(|f| f.bib_files().into_iter().next());
                let new = dir.unwrap_or(root.clone()).join("references.bib");
                let inside = |p: PathBuf| Some(crate::ui::slashed(p.strip_prefix(&root).ok()?));
                Ok(active
                    .or_else(|| inside(its?))
                    .or_else(|| {
                        search::project_files(&root, &settings, |p| p.ends_with(".bib"))
                            .0
                            .into_iter()
                            .next()
                    })
                    .or_else(|| inside(new))
                    .unwrap_or_else(|| "references.bib".into()))
            },
            move |s, path, w, c| {
                s.form(
                    "Add Bibliography Entry",
                    vec![
                        ("Project .bib file (created if missing)", path),
                        ("Review BibTeX before adding", text),
                    ],
                    true,
                    "Add Entry",
                    Rc::new(|s, v, w, c| {
                        c.notify();
                        Task::ready(s.append_entry(v[0].trim(), &v[1], w, c))
                    }),
                    w,
                    c,
                );
            },
        );
    }

    fn append_entry(
        &mut self,
        path: &str,
        text: &str,
        w: &mut Window,
        c: &mut Context<Self>,
    ) -> Answer {
        use std::io::Write;
        let cited_in = self.doc().cloned();
        let mut said = String::new();
        let file = self.root.join(path);
        if !path.to_lowercase().ends_with(".bib")
            || !Path::new(path)
                .components()
                .all(|p| matches!(p, std::path::Component::Normal(_)))
            || !file
                .parent()
                .and_then(|p| p.canonicalize().ok())
                .is_some_and(|p| self.root.canonicalize().is_ok_and(|r| p.starts_with(r)))
        {
            return Err((0, "Choose a .bib file inside this project".into()));
        }
        if !file.exists() {
            revise("", 0..0, text, true).map_err(|e| (1, e))?;
            fs::File::create_new(&file)
                .and_then(|mut f| writeln!(f, "{}", text.trim()))
                .map_err(|e| (0, format!("Cannot write {path}. {e}")))?;
            self.open(path.into(), w, c);
            said = format!("Created {path}. ");
        } else {
            project_path(&self.root, path).map_err(|e| (0, e))?;
            self.open(path.into(), w, c);
            let doc = self
                .doc()
                .filter(|d| d.read(c).path == path)
                .cloned()
                .ok_or((0, format!("Cannot open {path}")))?;
            doc.update(c, |d, c| d.leave(w, c));
            let old = doc.read(c).source.clone();
            revise(&old, old.len()..old.len(), text, true)
                .and_then(|new| write(&doc, &old, &new, w, c))
                .map_err(|e| (1, e))?;
        }
        Ok(Box::new(move |s, w, c| {
            s.take_keys(w, c);
            let Some(doc) = cited_in.or_else(|| s.doc().cloned()) else {
                return;
            };
            let files = s.document_files(&doc, c);
            let texts: Vec<_> = files.iter().map(|f| f.1.as_str()).collect();
            let named = insert::bib_files(&texts.join("\n"), &doc.read(c).dir());
            let real = |p: &Path| p.canonicalize().ok();
            if insert::has_bibliography(&texts)
                && !named.is_empty()
                && named.iter().all(|p| real(p) != real(&file))
            {
                let named = named_from(&s.root, &named[0]);
                said += &format!("The document cites from {named}: name this file there too");
            }
            s.link_bibliography(&doc, vec![file], false, &said, w, c);
        }))
    }
    pub(super) fn bibliography(&mut self, w: &mut Window, c: &mut Context<Self>) {
        self.definitions(true, w, c)
    }
    pub(super) fn macro_manager(&mut self, w: &mut Window, c: &mut Context<Self>) {
        self.definitions(false, w, c)
    }

    pub(super) fn new_command(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let Some(doc) = self.review_doc(w, c) else {
            return;
        };
        let Some(at) = preamble::begin_document(&doc.read(c).source) else {
            self.status = "Open the main document to create a command".into();
            c.notify();
            return;
        };
        let example = "\\newcommand{\\example}[1]{#1}".into();
        self.definition_form(false, doc, at..at, example, w, c);
    }

    /// Edits the definition at `range` of `doc`, or puts a new one there.
    fn definition_form(
        &mut self,
        bib: bool,
        doc: Entity<Doc>,
        range: Range<usize>,
        value: String,
        w: &mut Window,
        c: &mut Context<Self>,
    ) {
        let src = doc.read(c).source.clone();
        self.form(
            if bib {
                "Edit Bibliography Entry"
            } else {
                "Custom Command"
            },
            vec![(if bib { "BibTeX" } else { "LaTeX definition" }, value)],
            true,
            "Apply",
            Rc::new(move |_, v, w, c| {
                let new = revise(&src, range.clone(), &v[0], bib);
                Task::ready(match new.and_then(|new| write(&doc, &src, &new, w, c)) {
                    Ok(()) => done(),
                    Err(e) => Err((0, e)),
                })
            }),
            w,
            c,
        );
    }

    fn definitions(&mut self, bib: bool, w: &mut Window, c: &mut Context<Self>) {
        let (root, settings, open) = (
            self.root.clone(),
            settings::AppSettings::get(c).clone(),
            self.snapshots(c),
        );
        let pick = Self::chosen(c, move |s, key, w, c| {
            let Some((at, path)) = key.split_once(':') else {
                return if bib {
                    s.add_entry(w, c)
                } else {
                    s.new_command(w, c)
                };
            };
            if project_path(&s.root, path).is_err() {
                s.status = "File unavailable".into();
                c.notify();
                return;
            }
            s.open(path.to_owned(), w, c);
            if s.doc().is_none_or(|d| d.read(c).path != path) {
                return;
            }
            let Some(doc) = s.review_doc(w, c) else {
                return;
            };
            let src = doc.read(c).source.clone();
            let Some((_, range)) = definition(&src, bib)
                .into_iter()
                .find(|(_, r)| Some(r.start) == at.parse().ok())
            else {
                s.status = "Definition moved. Reopen the picker.".into();
                c.notify();
                return;
            };
            let value = src[range.clone()].to_owned();
            s.definition_form(bib, doc, range, value, w, c);
        });
        self.academic_job(
            w,
            c,
            move || {
                let mut items = vec![row(
                    "New",
                    if bib { "Add Entry" } else { "New Command" }.into(),
                    String::new(),
                    "new".into(),
                )];
                for (path, src) in read_project(&root, &settings, open, bib, false)? {
                    if bib {
                        for (e, r) in academic::entries(&src) {
                            items.push(row(
                                "BibTeX",
                                e.key.clone(),
                                format!("{} · {path}", insert::bib_line(&e)),
                                format!("{}:{path}", r.start),
                            ))
                        }
                    } else {
                        for (name, r) in academic::macros(&src) {
                            items.push(row(
                                "Macro",
                                name,
                                format!(
                                    "{path} · {}",
                                    src[r.clone()].chars().take(100).collect::<String>()
                                ),
                                format!("{}:{path}", r.start),
                            ))
                        }
                    }
                }
                Ok(items)
            },
            move |_, items, w, c| {
                Self::show_picker(
                    (
                        if bib {
                            "Bibliography"
                        } else {
                            "Custom Commands"
                        },
                        "No matches",
                    ),
                    MatchMode::Words,
                    move || items,
                    pick,
                    w,
                    c,
                )
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::revise;
    #[test]
    fn revise_only_selected_record() {
        let src = "@book{a,title={A}}\n@book{b,title={B}}";
        let r = 0..src.find('\n').unwrap();
        assert!(revise(src, r.clone(), "@book{b,title={C}}", true).is_err());
        assert_eq!(
            revise(src, r, "@book{a,title={C}}", true).unwrap(),
            src.replace("{A}", "{C}")
        );
        assert!(revise("", 0..0, "\\newcommand{\\abc}{x} extra", false).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn a_linked_or_unreadable_file_is_only_left_out_of_lists() {
        use super::read_project;
        let root = std::env::temp_dir().join(format!("rtd-lists-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("main.tex"), "\\label{a}").unwrap();
        std::fs::write(root.join("bad.tex"), [0xff, 0xfe, 0x00, 0x80]).unwrap();
        std::os::unix::fs::symlink(root.join("main.tex"), root.join("link.tex")).unwrap();
        let read = |skip| read_project(&root, &Default::default(), Default::default(), false, skip);
        assert_eq!(
            read(true).unwrap(),
            [("main.tex".into(), "\\label{a}".into())]
        );
        // what edits the files still stops
        assert!(read(false).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    /// One of the files, in a tab or not, changed since the preview: none of them is changed.
    #[gpui_kit::test]
    fn a_change_over_files_is_made_in_all_or_none(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::{project, untouched};
        use crate::document::academic::Operation;
        let main = "\\label{fig:b} \\ref{fig:b}\n";
        let files = [("main.tex", main), ("part.tex", "See \\ref{fig:b}.\n")];
        let rename = Operation::Rename("fig:b".into(), "fig:second".into());
        let plan = rename.plan(files.map(|(f, text)| (f.into(), text.into())).into());
        let plan = plan.unwrap();
        assert_eq!(plan.len(), 2);
        let newer = "See \\ref{fig:b}. Added since.\n";
        for open in [false, true] {
            let dir = project("all-or-none", &files.map(|(f, text)| (f, text.as_bytes())));
            crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
            let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
            ws.update_in(cx, |ws, w, cx| {
                if open {
                    ws.open("part.tex".into(), w, cx);
                    ws.activate(0, cx);
                }
                std::fs::write(dir.join("part.tex"), newer).unwrap();
                assert!(!ws.apply_plan(&plan, w, cx));
                assert!(ws.status.contains("Nothing applied"), "{}", ws.status);
                let source = |i: usize| ws.tabs[i].read(cx).source.clone();
                assert_eq!([source(0), source(1)], [main, newer]);
            });
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    /// Citing from a .bib file the document does not name links it, in the undo step of the
    /// citation and in the main file, in the way that is set up; a second time adds nothing.
    #[gpui_kit::test]
    fn citing_links_the_bib_file(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::{project, untouched};
        let bib = b"@book{a,author={Fourier},title={Heat}}\n";
        let doc = |pre: &str, body: &str, end: &str| {
            format!(
                "\\documentclass{{report}}\n{pre}\\begin{{document}}\n{body}\n{end}\\end{{document}}\n"
            )
        };
        let plain = "\n\\bibliographystyle{plain}\n\\bibliography{refs}\n";
        let nat = ("\\usepackage{natbib}\n", plain.replace("plain", "plainnat"));
        let tex = (
            "\\usepackage{biblatex}\n",
            "\n\\printbibliography\n".to_string(),
        );
        // what is before and after in the main file
        for (pre, after_pre, end) in [
            ("", "", plain),
            (nat.0, nat.0, &nat.1),
            (
                tex.0,
                "\\usepackage{biblatex}\n\\addbibresource{refs.bib}\n",
                &tex.1,
            ),
        ] {
            for chapter in [false, true] {
                let body = if chapter {
                    "\\include{one}"
                } else {
                    "Words here."
                };
                let main = doc(pre, body, "");
                let dir = project(
                    "cite",
                    &[
                        // (as Windows writes it)
                        ("main.tex", main.replace('\n', "\r\n").as_bytes()),
                        ("one.tex", b"\\chapter{One}\n\nWords here.\n"),
                        ("refs.bib", bib),
                    ],
                );
                let shown = if chapter { "one.tex" } else { "main.tex" };
                let (ws, cx) = untouched(&dir, Some(shown), cx);
                let own = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
                let source = |cx: &mut gpui_kit::VisualTestContext, path: &str| {
                    cx.run_until_parked();
                    cx.read(|cx| {
                        let ws = ws.read(cx);
                        let tab = ws.tabs.iter().find(|d| d.read(cx).path == path);
                        tab.unwrap().read(cx).source.clone()
                    })
                };
                let cite = |cx: &mut gpui_kit::VisualTestContext| {
                    ws.update_in(cx, |s, w, c| {
                        own.update(c, |d, c| {
                            d.visit_offset(d.source.find("here").unwrap(), w, c)
                        });
                        s.cite(&own, ("a", "cite"), w, c)
                    });
                    cx.run_until_parked();
                };
                cite(cx);
                let cited = |text: &str| text.replace("here", "\\cite{a}here");
                let linked = cited(&doc(after_pre, body, end));
                assert_eq!(source(cx, "main.tex"), linked);
                assert!(cx.read(|cx| ws.read(cx).doc() == Some(&own)));
                assert!(cx.read(|cx| ws.read(cx).status.contains("Added \\")));
                if chapter {
                    assert_eq!(
                        source(cx, "one.tex"),
                        "\\chapter{One}\n\nWords \\cite{a}here.\n"
                    );
                }
                // one step back
                let changed = cx.read(|cx| {
                    let ws = ws.read(cx);
                    ws.tabs
                        .iter()
                        .find(|d| d.read(cx).path == "main.tex")
                        .unwrap()
                        .clone()
                });
                changed.update_in(cx, |d, w, c| d.undo(w, c));
                assert_eq!(source(cx, "main.tex"), main);
                changed.update_in(cx, |d, w, c| d.redo(w, c));
                cite(cx);
                assert_eq!(source(cx, "main.tex").replace("{a,a}", "{a}"), linked);
                std::fs::remove_dir_all(dir).unwrap();
            }
        }
    }

    /// What is linked prints, with LaTeX and BibTeX (biber) themselves, in each class.
    /// `cargo test linked_references_print -- --ignored`.
    #[test]
    #[ignore]
    fn linked_references_print() {
        use super::super::search::tests::project;
        crate::engine::configure("", "/Library/TeX/texbin");
        let bib = "@article{a,author={Fourier, Joseph},title={Heat},journal={J},volume={1},pages={1--2},year={1822}}\n";
        for (class, pre) in [
            ("{article}", ""),
            ("{article}", "\\usepackage{natbib}\n"),
            // (without biber, which some machines cannot run)
            (
                "{report}",
                "\\usepackage[style=authoryear,backend=bibtex]{biblatex}\n",
            ),
            ("[conference]{IEEEtran}", ""),
            ("{IEEEtran}", "\\usepackage{natbib}\n"),
            ("[prl]{revtex4-2}", ""),
            ("{elsarticle}", ""),
            ("[authoryear]{elsarticle}", ""),
            ("{amsart}", ""),
            ("{llncs}", ""),
            ("{mnras}", ""),
            ("[usenatbib]{mnras}", ""),
            ("{achemso}", ""),
            ("{aastex701}", ""),
            ("{beamer}", ""),
        ] {
            let main = format!(
                "\\documentclass{class}\n{pre}{}\\begin{{document}}\n{}\\end{{document}}\n",
                if class == "{achemso}" {
                    "\\title{T}\n\\author{A}\n\\email{a@b.c}\n\\affiliation{X}\n"
                } else {
                    ""
                },
                if class == "{beamer}" {
                    "\\begin{frame}\nWords \\cite{a}.\n\\end{frame}\n"
                } else {
                    "Words \\cite{a}.\n"
                },
            );
            let dir = project("print", &[("refs.bib", bib.as_bytes())]);
            let house = super::house_text(&dir, &main);
            let linked = super::insert::link_bibliography(&main, &[], &["refs.bib".into()], &house);
            let mut out = main.clone();
            for (at, text) in linked.unwrap().0.iter().rev() {
                out.insert_str(*at, text);
            }
            std::fs::write(dir.join("main.tex"), &out).unwrap();
            crate::engine::command("latexmk")
                .args(["-pdf", "-interaction=nonstopmode", "main.tex"])
                .current_dir(&dir)
                .output()
                .unwrap();
            let read = |name| {
                String::from_utf8_lossy(&std::fs::read(dir.join(name)).unwrap()).into_owned()
            };
            let log = read("main.log");
            println!("{class} {pre:?}");
            let bad = |l: &&str| l.starts_with('!') || l.contains("undefined");
            assert_eq!(log.lines().find(bad), None, "{out}");
            assert!(read("main.bbl").contains("Fourier"), "{out}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    /// The first entry of a paper makes its .bib file and links it; one more only goes in.
    #[gpui_kit::test]
    fn a_new_bib_file_is_linked(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::{project, untouched};
        let main = "\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n";
        let dir = project("newbib", &[("main.tex", main.as_bytes())]);
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        let linked = main.replace(
            "Text.\n",
            "Text.\n\n\\bibliographystyle{plain}\n\\bibliography{references}\n",
        );
        for (path, key, said) in [
            (
                "references.bib",
                "a",
                "Created references.bib. Added \\bibliographystyle{plain} and \\bibliography{references} to main.tex. Undo there takes it out",
            ),
            ("references.bib", "b", ""),
            (
                "more.bib",
                "c",
                "Created more.bib. The document cites from references.bib: name this file there too",
            ),
        ] {
            ws.update_in(cx, |s, w, c| {
                let entry = format!("@book{{{key},title={{T}}}}");
                let next = s.append_entry(path, &entry, w, c).unwrap();
                next(s, w, c);
            });
            cx.run_until_parked();
            cx.read(|cx| {
                let ws = ws.read(cx);
                assert_eq!(ws.status, said);
                assert_eq!(ws.doc().unwrap().read(cx).path, path);
                assert_eq!(ws.tabs[0].read(cx).source, linked);
            });
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore]
    fn live_doi_import() {
        assert!(
            super::fetch_doi("10.1038/nphys1170")
                .unwrap()
                .contains("1170")
        );
    }
}
