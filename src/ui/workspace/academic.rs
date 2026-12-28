use super::{
    authoring::{Answer, done},
    git_review::{code_box, patch_line},
    insert_tab::MatchMode,
    navigate::row,
    *,
};
use crate::document::{
    academic::{self, Operation, Revision},
    element::{self, Kind},
    insert, preamble, scan,
};
use crate::ui::dialog::WindowExt;
use crate::ui::editor::read_text;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    ops::Range,
};

// Use the most recent LaTeX run. Unlabelled displays only have a source order.
fn equation_numbers(root: &Path, path: &str) -> BTreeMap<String, String> {
    let main = crate::document::main_for(root, path);
    let name = PathBuf::from(&main).with_extension("aux");
    let mut numbers = BTreeMap::new();
    let Some(name) = name.file_name() else {
        return numbers;
    };
    let mut dirs = vec![crate::engine::build_dir(root, path).join("bg")];
    if main != path {
        dirs.push(crate::engine::build_dir(root, &main).join("bg"));
    }
    let newest = dirs
        .into_iter()
        .flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten())
        .map(|entry| entry.path().join(name))
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .max_by_key(|(time, _)| *time);
    if let Some(text) = newest.and_then(|(_, p)| fs::read_to_string(p).ok()) {
        for line in text.lines() {
            if let Some((key, rest)) = line
                .strip_prefix("\\newlabel{")
                .and_then(|s| s.split_once("}{"))
                && rest.starts_with('{')
                && let Some(end) = scan::group_close(rest, 0)
                && end > 1
            {
                numbers.insert(key.into(), rest[1..end].into());
            }
        }
    }
    numbers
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
                            let _ = weak.update(cx, |s, cx| s.apply_plan(&plan, w, cx));
                        }),
                )
        });
    }

    fn apply_plan(&mut self, plan: &[Revision], w: &mut Window, cx: &mut Context<Self>) {
        let original = self.doc().cloned();
        let mut ready = vec![];
        // Preflight every buffer before editing any. Opening 100 chapters must
        // not start 100 engines. Start each one when its tab is first shown.
        for change in plan {
            let path = &change.path;
            if project_path(&self.root, path).is_err() {
                self.status = format!("Cannot edit {path}");
                cx.notify();
                return;
            }
            self.open_tab(path.clone(), true, w, cx);
            let Some(doc) = self.doc().cloned().filter(|d| d.read(cx).path == *path) else {
                return;
            };
            let valid = doc.update(cx, |d, cx| {
                d.leave(w, cx);
                d.check_disk(w, cx);
                d.conflict.is_none() && d.source == change.before
            });
            if !valid {
                self.status = format!("{path} changed. Nothing applied. Run the preview again.");
                cx.notify();
                return;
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
        cx.notify()
    }

    /// The files `doc`'s document is made of and their text, as the tabs have it.
    fn document_files(&self, doc: &Entity<Doc>, cx: &App) -> Vec<(String, String)> {
        let mut open = self.snapshots(cx);
        let root = self.root.canonicalize();
        let root = root.as_ref().unwrap_or(&self.root);
        let files = doc.read(cx).files().tree().into_iter().map(|(path, text)| {
            let path = path.canonicalize().unwrap_or(path);
            let path = crate::ui::slashed(path.strip_prefix(root).unwrap_or(&path));
            let text = open.remove(&path).unwrap_or(text);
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
                    let numbers = equation_numbers(&root, &path);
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

impl Workspace {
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
        let active = self
            .doc()
            .map(|d| d.read(c).path.clone())
            .filter(|p| p.to_lowercase().ends_with(".bib"));
        self.academic_job(
            w,
            c,
            move || {
                Ok(active
                    .or_else(|| {
                        search::project_files(&root, &settings, |p| p.ends_with(".bib"))
                            .0
                            .into_iter()
                            .next()
                    })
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
            self.status = format!("Created {path}. Link this bibliography in your TeX document.");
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
        Ok(Box::new(|s, w, c| s.take_keys(w, c)))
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
