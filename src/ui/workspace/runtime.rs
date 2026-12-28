use super::*;
use crate::engine::project::{self, Profile};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize, PartialEq, Clone)]
pub(super) struct Session {
    tabs: Vec<(String, bool)>,
    #[serde(default)]
    history: std::collections::BTreeMap<String, Vec<u64>>,
    active: String,
}
#[derive(Default)]
pub(super) struct Runtime {
    pub profile: Profile,
    enabled: bool,
    last: Session,
}
fn safe_file(root: &Path, path: &str) -> bool {
    !path.is_empty()
        && Path::new(path)
            .components()
            .all(|p| matches!(p, std::path::Component::Normal(_)))
        && root
            .join(path)
            .canonicalize()
            .is_ok_and(|p| p.is_file() && root.canonicalize().is_ok_and(|r| p.starts_with(r)))
}
impl Workspace {
    pub(crate) fn restore_tabs(&mut self, explicit: bool, w: &mut Window, c: &mut Context<Self>) {
        if self.root == tour::dir() {
            return;
        }
        let dir = project::directory(&self.root);
        self.runtime.profile = Profile::load(&self.root);
        let previous: Session = project::read(&dir.join("tabs.json"));
        let focus = if explicit || !safe_file(&self.root, &previous.active) {
            self.shown_file(c)
        } else {
            Some(previous.active.clone())
        };
        for (file, source) in previous.tabs.iter().take(100) {
            if !safe_file(&self.root, file) {
                continue;
            }
            self.open_tab(file.clone(), true, w, c);
            if let Some(d) = self
                .doc()
                .filter(|d| d.read(c).path == *file && d.read(c).tex)
            {
                d.update(c, |d, c| d.set_source_mode(*source, w, c));
            }
        }
        if let Some(ix) = self
            .tabs
            .iter()
            .position(|d| Some(&d.read(c).path) == focus.as_ref())
        {
            self.activate(ix, c);
        }
        let active = self.doc().cloned();
        self.tabs.sort_by_key(|d| {
            previous
                .tabs
                .iter()
                .position(|(path, _)| *path == d.read(c).path)
                .unwrap_or(usize::MAX)
        });
        if let Some(index) = self.tabs.iter().position(|d| Some(d) == active.as_ref()) {
            self.active = index;
        }
        self.runtime.enabled = true;
        for d in &self.tabs {
            d.update(c, |d, c| {
                if let Some(times) = previous.history.get(&d.path) {
                    d.restore_series(times);
                }
                d.apply_profile(self.runtime.profile.budget, false, w, c)
            });
        }
        self.take_keys(w, c);
        self.checkpoint_tabs(c);
    }
    pub(super) fn checkpoint_tabs(&mut self, c: &App) {
        if !self.runtime.enabled {
            return;
        }
        let now = Session {
            tabs: self
                .tabs
                .iter()
                .map(|d| {
                    let d = d.read(c);
                    (d.path.clone(), d.source_mode)
                })
                .collect(),
            history: self
                .tabs
                .iter()
                .filter_map(|t| {
                    let d = t.read(c);
                    d.tex.then(|| (d.path.clone(), d.compile_series()))
                })
                .collect(),
            active: self.shown_file(c).unwrap_or_default(),
        };
        if self.runtime.last != now {
            match project::write(&project::directory(&self.root).join("tabs.json"), &now) {
                Ok(()) => self.runtime.last = now,
                Err(e) => self.status = format!("Session could not be saved · {e}"),
            }
        }
    }
    pub(super) fn maintain_tabs(&mut self, w: &mut Window, c: &mut Context<Self>) {
        if !self.runtime.enabled {
            return;
        }
        self.checkpoint_tabs(c);
        let mut idle: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, d)| *i != self.active && d.read(c).tex)
            .map(|(_, d)| d.clone())
            .collect();
        idle.sort_by_key(|d| std::cmp::Reverse(d.read(c).idle_order()));
        let limit = self.runtime.profile.background();
        let mut busy = self.tabs.iter().any(|d| d.read(c).compiling);
        for (i, doc) in idle.into_iter().enumerate() {
            doc.update(c, |d, c| {
                d.park(i < limit, w, c);
                if i < limit && !busy && !d.engine_live() {
                    d.resume_warm(w, c);
                    busy = d.engine_live();
                }
            });
        }
    }
}

use crate::engine::packages;
use gpui_kit::component::WindowExt;
type Action = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);
fn action(label: &'static str, c: &Context<Workspace>, f: Action) -> Button {
    let weak = c.entity().downgrade();
    Button::new(label)
        .small()
        .label(label)
        .on_click(move |_, w, c| {
            w.close_dialog(c);
            let weak = weak.clone();
            w.defer(c, move |w, c| {
                let _ = weak.update(c, |s, c| f(s, w, c));
            });
        })
}

impl Workspace {
    pub(super) fn dashboard(&self, c: &Context<Self>) -> impl IntoElement + use<> {
        let tabs = self.tabs.clone();
        let mut rows = div()
            .id("timings")
            .max_h(px(142.))
            .overflow_y_scroll()
            .text_sm();
        for tab in tabs {
            let d = tab.read(c);
            if !d.tex {
                continue;
            }
            let state = if d.compiling {
                "Compiling"
            } else if d.engine_live() {
                "Ready"
            } else {
                "Idle"
            };
            let series = d.compile_series();
            let max = series.iter().copied().max().unwrap_or(1).max(1);
            let bars = div()
                .flex()
                .items_end()
                .gap_0p5()
                .h(px(28.))
                .children(series.iter().map(|&v| {
                    div()
                        .bg(if v * 4 > max * 3 {
                            c.theme().link
                        } else {
                            c.theme().muted_foreground
                        })
                        .w(px(4.))
                        .h(px(2. + 25. * v as f32 / max as f32))
                }));
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(c.theme().border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(format!("{}   ·   {state}", d.path)))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c.theme().muted_foreground)
                                    .child(d.timing_label()),
                            ),
                    )
                    .child(bars),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(action("Project Engine", c, Self::engine_settings))
                    .child(action("Offline Packages", c, Self::dependencies))
                    .child(action("Profile Packages", c, Self::profile_packages)),
            )
            .child(
                div()
                    .text_sm()
                    .child("Full compile history · latest on the right"),
            )
            .child(rows)
    }
    fn reconfigure(&mut self, w: &mut Window, c: &mut Context<Self>) {
        for doc in &self.tabs {
            doc.update(c, |d, c| {
                d.apply_profile(self.runtime.profile.budget, true, w, c)
            });
        }
        self.maintain_tabs(w, c);
        c.notify()
    }
    pub(super) fn engine_settings(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let p = &self.runtime.profile;
        self.form(
            "Project Engine",
            vec![
                (
                    "Fast layout budget in ms · blank inherits Settings",
                    p.fast_ms.map(|v| v.to_string()).unwrap_or_default(),
                ),
                (
                    "Picture cache · on, off or inherit",
                    p.cache
                        .map_or("inherit", |b| if b { "on" } else { "off" })
                        .into(),
                ),
                (
                    "Inactive engines to keep warm · 0–4",
                    p.background().to_string(),
                ),
                (
                    "Page images per tab in MiB · 32–512",
                    if p.budget == 0 { 96 } else { p.budget }.to_string(),
                ),
            ],
            false,
            "Save and Restart",
            Rc::new(|s, v, w, c| {
                let parse = || -> Option<Profile> {
                    let fast = v[0].trim();
                    let fast_ms = if fast.is_empty() {
                        None
                    } else {
                        Some(fast.parse::<u32>().ok().filter(|n| *n <= 60000)?)
                    };
                    let cache = match v[1].trim().to_lowercase().as_str() {
                        "on" => Some(true),
                        "off" => Some(false),
                        "inherit" => None,
                        _ => return None,
                    };
                    let inactive = Some(v[2].trim().parse().ok().filter(|n| *n <= 4)?);
                    let budget = v[3]
                        .trim()
                        .parse()
                        .ok()
                        .filter(|n| (32..=512).contains(n))?;
                    Some(Profile {
                        fast_ms,
                        cache,
                        inactive,
                        budget,
                    })
                };
                if let Some(p) = parse() {
                    match p.save(&s.root) {
                        Ok(()) => {
                            s.runtime.profile = p;
                            s.reconfigure(w, c);
                            s.status = "Project preferences saved".into()
                        }
                        Err(e) => s.status = e,
                    }
                } else {
                    s.status =
                        "Use 0–60000 ms, on/off/inherit, 0–4 inactive engines and 32–512 MiB".into()
                }
                c.notify();
            }),
            w,
            c,
        );
    }
    pub(super) fn declared(&self, c: &App) -> Vec<String> {
        let Some(d) = self.doc().map(|d| d.read(c)) else {
            return vec![];
        };
        let main = crate::document::main_for(&self.root, &d.path);
        if let Some(tab) = self.tabs.iter().find(|t| t.read(c).path == main) {
            return tab.read(c).packages();
        }
        std::fs::read_to_string(self.root.join(main))
            .map(|s| crate::document::preamble::packages(&s))
            .unwrap_or_default()
    }
    pub(super) fn profile_packages(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let names = self.declared(c);
        self.academic_job(
            w,
            c,
            move || packages::profile(&names),
            |_, report, w, c| {
                widgets::open_dialog(w, c, move |d, _, _| {
                    let list = div()
                        .id("slow-packages")
                        .max_h(px(330.))
                        .overflow_y_scroll()
                        .children(report.iter().map(|r| div().py_1().child(r.clone())));
                    d.title("Package startup · CPU time")
                        .w(px(540.))
                        .child(
                            "Isolated LuaLaTeX article, default options, in declaration order. \
                             Includes dependencies first loaded by each package. Loads over 100 ms are marked.",
                        )
                        .child(list)
                });
            },
        );
    }

    pub(super) fn dependencies(&mut self, w: &mut Window, c: &mut Context<Self>) {
        self.dependencies_with_status(None, w, c);
    }

    fn dependencies_with_status(
        &mut self,
        note: Option<String>,
        w: &mut Window,
        c: &mut Context<Self>,
    ) {
        let names = self.declared(c);
        let root = self.root.clone();
        self.academic_job(
            w,
            c,
            move || Ok(packages::inspect(&root, &names)),
            move |s, (report, local), w, c| {
                if let Some(msg) = note {
                    s.status = msg;
                }
                let weak = c.entity().downgrade();
                widgets::open_dialog(w, c, move |d, _, c| {
                    let mut list = div()
                        .id("offline-files")
                        .max_h(px(325.))
                        .overflow_y_scroll()
                        .text_sm();
                    for (i, file) in local.iter().enumerate() {
                        let (file, weak) = (file.clone(), weak.clone());
                        let label = file.trim_end_matches(".disabled").to_owned();
                        let action = if file.ends_with(".disabled") {
                            "Enable"
                        } else {
                            "Disable"
                        };
                        let row = div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .py_1()
                            .child(div().flex_1().child(label))
                            .child(
                                Button::new(("package-toggle", i))
                                    .small()
                                    .label(action)
                                    .on_click(move |_, w, c| {
                                        w.close_dialog(c);
                                        let _ = weak.update(c, |s, c| {
                                            let root = s.root.clone();
                                            let file = file.clone();
                                            s.academic_job(
                                                w,
                                                c,
                                                move || packages::toggle(&root, &file),
                                                |s, msg, w, c| {
                                                    s.reconfigure(w, c);
                                                    s.dependencies_with_status(Some(msg), w, c);
                                                },
                                            );
                                        });
                                    }),
                            );
                        list = list.child(row);
                    }
                    list = list
                        .child(
                            div()
                                .py_2()
                                .text_color(c.theme().muted_foreground)
                                .child("Direct dependencies in the main file"),
                        )
                        .children(report.iter().map(|r| div().child(r.clone())));
                    let owner = weak.clone();
                    let footer = div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("close-packages")
                                .outline()
                                .label("Close")
                                .on_click(|_, w, c| w.close_dialog(c)),
                        )
                        .child(
                            Button::new("import-package")
                                .primary()
                                .label("Install Local File…")
                                .on_click(move |_, w, c| {
                                    w.close_dialog(c);
                                    let rx = c.prompt_for_paths(PathPromptOptions {
                                        files: true,
                                        directories: false,
                                        multiple: false,
                                        prompt: Some(
                                            "Choose a .sty, .cls, .def, .cfg, .ldf or .tex file"
                                                .into(),
                                        ),
                                    });
                                    let owner = owner.clone();
                                    w.spawn(c, async move |cx| {
                                        if let Ok(Ok(Some(mut paths))) = rx.await
                                            && let Some(chosen) = paths.pop()
                                        {
                                            let _ = cx.update(|w, c| {
                                                let _ = owner.update(c, |s, c| {
                                                    let root = s.root.clone();
                                                    s.academic_job(
                                                        w,
                                                        c,
                                                        move || packages::install(&root, &chosen),
                                                        |s, msg, w, c| {
                                                            s.reconfigure(w, c);
                                                            s.dependencies_with_status(
                                                                Some(msg),
                                                                w,
                                                                c,
                                                            );
                                                        },
                                                    );
                                                });
                                            });
                                        }
                                    })
                                    .detach();
                                }),
                        );
                    d.title("Offline Packages")
                        .w(px(560.))
                        .child(
                            "Local copies are private to this project. Enable only trusted TeX \
                             files. Changes restart running engines.",
                        )
                        .child(list)
                        .child(footer)
                });
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::search::tests::{project as fixture, untouched};
    use crate::engine::project;
    #[gpui_kit::test]
    #[ignore]
    fn restores_open_tabs_and_limits_inactive_engines(cx: &mut gpui_kit::TestAppContext) {
        let tex = b"\\documentclass{article}\n\\begin{document}\nA test.\n\\end{document}";
        let root = fixture(
            "tabs14",
            &[("one.tex", tex), ("two.tex", tex), ("three.tex", tex)],
        );
        let dir = project::directory(&root);
        let prev = super::Session {
            tabs: vec![
                ("two.tex".into(), true),
                ("one.tex".into(), false),
                ("../bad.tex".into(), false),
                ("three.tex".into(), false),
            ],
            active: "two.tex".into(),
            history: [("one.tex".into(), vec![50, 60, 70, 250])].into(),
        };
        project::write(&dir.join("tabs.json"), &prev).unwrap();
        let (ws, cx) = untouched(&root, Some("one.tex"), cx);
        ws.update_in(cx, |s, w, c| {
            s.restore_tabs(false, w, c);
            assert_eq!(s.tabs.len(), 3);
            assert_eq!(s.active, 0);
            assert!(s.tabs[0].read(c).source_mode);
            assert!(s.tabs[1].read(c).timing_label().contains("slower"));
            s.runtime.profile.inactive = Some(0);
            s.maintain_tabs(w, c);
            assert!(!s.tabs[2].read(c).engine_live());
            s.performance_dialog(w, c);
        });
        cx.run_until_parked();
        let file = root.join("rtdtest.sty");
        std::fs::write(&file, "\\ProvidesPackage{rtdtest}").unwrap();
        crate::engine::packages::install(&root, &file).unwrap();
        assert!(crate::engine::packages::install(&root, &file).is_err());
        crate::engine::packages::toggle(&root, "rtdtest.sty").unwrap();
        assert!(dir.join("packages/rtdtest.sty.disabled").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// ⌘Q with "Compile when quitting" and "Export the PDF when quitting" on: a paused tab and
    /// one restored but never shown are compiled and exported like the one on screen.
    #[gpui_kit::test]
    #[ignore]
    fn quitting_compiles_paused_and_unshown_tabs(cx: &mut gpui_kit::TestAppContext) {
        use crate::ui::{projects, settings::AppSettings, workspace::Quit};
        let tex = b"\\documentclass{article}\n\\begin{document}\nA test.\n\\end{document}\n";
        let names = ["shown", "paused", "unshown"];
        let files = names.map(|n| format!("{n}.tex"));
        let root = fixture("quit-tabs", &files.each_ref().map(|f| (&f[..], &tex[..])));
        let (ws, cx) = untouched(&root, Some("paused.tex"), cx);
        crate::engine::configure("", "/Library/TeX/texbin");
        let wait = |cx: &mut gpui_kit::VisualTestContext,
                    what: &str,
                    done: &dyn Fn(&super::Workspace, &gpui_kit::App) -> bool| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while !cx.read(|c| done(ws.read(c), c)) {
                assert!(std::time::Instant::now() < until, "timed out: {what}");
                std::thread::sleep(std::time::Duration::from_millis(20));
                cx.run_until_parked();
            }
        };
        wait(cx, "the first layout", &|s, c| {
            s.tabs[0].read(c).can_pause() && s.tabs[0].read(c).status_position().1 > 0
        });
        ws.update_in(cx, |s, w, c| {
            s.open_tab("unshown.tex".into(), true, w, c);
            s.open_tab("shown.tex".into(), false, w, c);
            s.tabs[0].update(c, |d, c| d.park(false, w, c));
            let live = s.tabs.iter().map(|d| d.read(c).engine_live());
            assert_eq!(live.collect::<Vec<_>>(), [false, false, true]);
        });
        cx.update(|window, cx| {
            AppSettings::set(cx, |s| {
                (s.compile_on_quit, s.export_on_quit, s.compile_runs) = (true, true, 1);
            });
            cx.set_global(projects::Projects::default());
            cx.on_action(|_: &Quit, cx| projects::quit(cx));
            projects::track(root.clone(), window.window_handle(), ws.downgrade(), cx);
        });
        // through the window, as the menu and ⌘Q send it
        cx.dispatch_action(Quit);
        ws.read_with(cx, |s, c| {
            assert!(s.tabs.iter().all(|d| d.read(c).quit_compiling()));
        });
        wait(cx, "the runs and exports", &|s, c| !s.quit_compiling(c));
        for name in names {
            let pdf = std::fs::read(root.join(format!("{name}.pdf"))).unwrap_or_default();
            assert!(pdf.starts_with(b"%PDF"), "{name} was not exported");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
