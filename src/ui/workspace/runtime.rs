// The tabs opened again with the project, rtex stopped in those not used for a while, and the dialogs
// of View → Performance: run times, engine settings, packages.
use super::*;
use crate::engine::project::{self, Profile};
use beui::animated_badge::{AnimatedBadge, AnimatedBadgeSize, AnimatedBadgeStatus};
use beui::sparkline::Sparkline;
use beui::switch::Switch;
use serde::{Deserialize, Serialize};
use std::cell::Cell;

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
use crate::ui::dialog::WindowExt;
type Action = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);
fn action(label: &'static str, c: &Context<Workspace>, f: Action) -> Button {
    let weak = c.entity().downgrade();
    Button::new(label)
        .small()
        .outline()
        .label(label)
        .on_click(move |_, w, c| {
            w.close_dialog(c);
            let weak = weak.clone();
            w.defer(c, move |w, c| {
                let _ = weak.update(c, |s, c| f(s, w, c));
            });
        })
}

/// How many inactive engines can stay warm.
const WARM: [(&str, Option<&str>, &str); 5] = [
    ("0", None, "0"),
    ("1", None, "1"),
    ("2", None, "2"),
    ("3", None, "3"),
    ("4", None, "4"),
];

/// The time for a fast layout as typed: empty, the one in Settings; None when it is no such time.
fn fast_budget(typed: &str) -> Option<Option<u32>> {
    match typed.trim() {
        "" => Some(None),
        ms => ms.parse().ok().filter(|ms| *ms <= 60000).map(Some),
    }
}

/// The page images a tab keeps, in MiB.
fn image_budget(typed: &str) -> Option<usize> {
    typed.trim().parse().ok().filter(|n| (32..=512).contains(n))
}

/// A row of segments and what they are for.
fn choice(label: &'static str, segments: AnyElement) -> impl IntoElement {
    div()
        .id(label)
        .role(Role::Group)
        .aria_label(label)
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .px_1()
        .child(div().min_w_0().font_weight(FontWeight::MEDIUM).child(label))
        .child(segments)
}

/// A line of a report as a row: what it is about, then after `gap` what is said of it.
fn entry(line: &str, gap: &str, c: &App) -> Div {
    let theme = c.theme();
    let (name, said) = line.split_once(gap).unwrap_or((line, ""));
    let bad = said == "Missing" || said.ends_with("slow load");
    div()
        .flex()
        .justify_between()
        .gap_4()
        .py_1p5()
        .border_b_1()
        .border_color(theme.border)
        .child(div().min_w_0().child(name.to_owned()))
        .child(
            div()
                .flex_none()
                .text_color(if bad {
                    theme.warning
                } else {
                    theme.muted_foreground
                })
                .child(said.trim().to_owned()),
        )
}

impl Workspace {
    pub(super) fn dashboard(&self, c: &Context<Self>) -> impl IntoElement + use<> {
        let muted = c.theme().muted_foreground;
        let mut rows = div().id("timings").max_h(px(156.)).overflow_y_scroll();
        for (i, tab) in self.tabs.iter().enumerate() {
            let d = tab.read(c);
            if !d.tex {
                continue;
            }
            let (state, status) = if d.compiling {
                ("Compiling", AnimatedBadgeStatus::Loading)
            } else if d.engine_live() {
                ("Ready", AnimatedBadgeStatus::Success)
            } else {
                ("Idle", AnimatedBadgeStatus::Neutral)
            };
            let series = d.compile_series();
            let line = (series.len() > 1).then(|| {
                Sparkline::new(
                    "times",
                    format!("Compile times of {}", d.path),
                    series.iter().map(|&ms| ms as f64),
                )
                .height(px(28.))
                .format_value(|ms| format!("{ms} ms"))
            });
            rows = rows.child(
                div()
                    .id(("timing", i))
                    .flex()
                    .items_center()
                    .gap_4()
                    .py_2()
                    .border_b_1()
                    .border_color(c.theme().border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(d.path.clone()))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(muted)
                                    .child(d.timing_label()),
                            ),
                    )
                    .child(div().flex_none().w(px(140.)).children(line))
                    .child(
                        AnimatedBadge::new("state")
                            .size(AnimatedBadgeSize::Sm)
                            .status(status)
                            .label(state)
                            // (its own green is 3.3:1 in the light)
                            .text_color(if status == AnimatedBadgeStatus::Success {
                                c.theme().foreground
                            } else {
                                muted
                            })
                            .flex_none(),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .tools("engine", 1)
                    .child(action("Project Engine", c, Self::engine_settings))
                    .child(action("Offline Packages", c, Self::dependencies))
                    .child(action("Profile Packages", c, Self::profile_packages)),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(muted)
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
        let (fast, budget) = (
            p.fast_ms.map(|v| v.to_string()).unwrap_or_default(),
            if p.budget == 0 { 96 } else { p.budget }.to_string(),
        );
        // what is picked: the picture cache, and how many inactive engines stay warm
        let picked = Rc::new(Cell::new((
            p.cache
                .map_or("inherit", |on| if on { "on" } else { "off" }),
            WARM[p.background()].0,
        )));
        let fast = c.new(|c| {
            TextField::new(w, c)
                .with_text(fast)
                .placeholder("As in Settings")
        });
        let budget = c.new(|c| TextField::new(w, c).with_text(budget));
        // (told off only once they ask to save)
        let asked = Rc::new(Cell::new(false));
        let weak = c.entity().downgrade();
        let save = {
            let (fast, budget, picked, asked) =
                (fast.clone(), budget.clone(), picked.clone(), asked.clone());
            Rc::new(move |w: &mut Window, c: &mut App| {
                let (Some(fast_ms), Some(budget)) = (
                    fast_budget(fast.read(c).text()),
                    image_budget(budget.read(c).text()),
                ) else {
                    asked.set(true);
                    w.refresh();
                    return;
                };
                let (cache, inactive) = picked.get();
                let profile = Profile {
                    fast_ms,
                    cache: match cache {
                        "on" => Some(true),
                        "off" => Some(false),
                        _ => None,
                    },
                    inactive: inactive.parse().ok(),
                    budget,
                };
                w.close_dialog(c);
                let _ = weak.update(c, |s, c| {
                    match profile.save(&s.root) {
                        Ok(()) => {
                            s.runtime.profile = profile;
                            s.reconfigure(w, c);
                            s.status = "Project preferences saved".into()
                        }
                        Err(e) => s.status = e,
                    }
                    c.notify();
                });
            })
        };
        w.open_dialog(c, move |dialog, _, c| {
            let asked = asked.get();
            let wrong = |bad: bool, what: &'static str| (asked && bad).then_some(what);
            let (cache, warm) = picked.get();
            let (pick_cache, pick_warm) = (picked.clone(), picked.clone());
            let [enter, also_enter, save] = [(); 3].map(|_| save.clone());
            dialog
                .title("Project Engine")
                .w(px(460.))
                .child(
                    text_input(&fast)
                        .label("Fast layout budget (ms)")
                        .on_submit(move |_, w, c| enter(w, c))
                        .error(wrong(
                            fast_budget(fast.read(c).text()).is_none(),
                            "0 to 60000, or empty to use the one in Settings",
                        )),
                )
                .child(
                    text_input(&budget)
                        .label("Page images per tab (MiB)")
                        .on_submit(move |_, w, c| also_enter(w, c))
                        .error(wrong(
                            image_budget(budget.read(c).text()).is_none(),
                            "32 to 512",
                        )),
                )
                .child(choice(
                    "Picture cache",
                    widgets::segmented(
                        "engine-cache",
                        &[
                            ("inherit", None, "As in Settings"),
                            ("on", None, "On"),
                            ("off", None, "Off"),
                        ],
                        cache,
                        Rc::new(move |cache, w, _| {
                            pick_cache.set((cache, pick_cache.get().1));
                            w.refresh();
                        }),
                    ),
                ))
                .child(choice(
                    "Inactive engines to keep warm",
                    widgets::segmented(
                        "engine-warm",
                        &WARM,
                        warm,
                        Rc::new(move |warm, w, _| {
                            pick_warm.set((pick_warm.get().0, warm));
                            w.refresh();
                        }),
                    ),
                ))
                .action(dialog::cancel("engine-cancel"))
                .action(
                    Button::new("engine-save")
                        .primary()
                        .label("Save and Restart")
                        .on_click(move |_, w, c| save(w, c)),
                )
        });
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
        self.academic_job(w, c, move || packages::profile(&names), Self::show_profile);
    }

    /// What `packages::profile` found.
    pub(super) fn show_profile(
        &mut self,
        report: Vec<String>,
        w: &mut Window,
        c: &mut Context<Self>,
    ) {
        widgets::open_dialog(w, c, move |d, _, c| {
            let list = div()
                .id("slow-packages")
                .max_h(px(330.))
                .overflow_y_scroll()
                .children(report.iter().map(|r| entry(r, "    ", c)));
            d.title("Package startup · CPU time")
                .w(px(540.))
                .description(
                    "Isolated LuaLaTeX article, default options, in declaration order. \
                     Includes dependencies first loaded by each package. Loads over 100 ms are marked.",
                )
                .child(list)
        });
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
                        .overflow_y_scroll();
                    for (i, file) in local.iter().enumerate() {
                        let (file, weak) = (file.clone(), weak.clone());
                        let label = file.trim_end_matches(".disabled").to_owned();
                        let on = !file.ends_with(".disabled");
                        let row = div()
                            .flex()
                            .items_center()
                            .gap_4()
                            .py_1p5()
                            .child(div().flex_1().min_w_0().child(label.clone()))
                            .child(crate::ui::controls::OwnSize(
                                Switch::new(("package-toggle", i))
                                    .aria_label(label)
                                    .checked(on)
                                    .on_change(move |_, w, c| {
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
                                    })
                                    .into_any_element(),
                            ));
                        list = list.child(row);
                    }
                    list = list
                        .child(
                            div()
                                .pt_3()
                                .pb_1()
                                .text_size(px(12.))
                                .text_color(c.theme().muted_foreground)
                                .child("Direct dependencies in the main file"),
                        )
                        .children(report.iter().map(|r| entry(r, "   ·   ", c)));
                    let owner = weak.clone();
                    d.title("Offline Packages")
                        .w(px(560.))
                        .description(
                            "Local copies are private to this project. Enable only trusted TeX \
                             files. Changes restart running engines.",
                        )
                        .child(list)
                        .action(
                            Button::new("close-packages")
                                .outline()
                                .label("Close")
                                .on_click(|_, w, c| w.close_dialog(c)),
                        )
                        .action(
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
                        )
                });
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::search::tests::{project as fixture, untouched};
    use crate::engine::project;
    #[test]
    fn budgets_in_range() {
        use super::{fast_budget, image_budget};
        assert_eq!(fast_budget(" "), Some(None));
        assert_eq!(fast_budget("35"), Some(Some(35)));
        assert_eq!(
            [fast_budget("60001"), fast_budget("-1"), fast_budget("x")],
            [None; 3]
        );
        assert_eq!(image_budget("32"), Some(32));
        assert_eq!(
            [image_budget("31"), image_budget("513"), image_budget("")],
            [None; 3]
        );
    }

    /// The Performance dialog shows what the workspace it lies over holds.
    #[gpui_kit::test]
    fn performance_dialog_reads_its_workspace(cx: &mut gpui_kit::TestAppContext) {
        use crate::ui::dialog::WindowExt;
        let root = fixture(
            "performance",
            &[("one.tex", b"\\begin{document}\\end{document}")],
        );
        crate::engine::configure(root.join("no-rtex").to_str().unwrap(), "");
        let (ws, cx) = untouched(&root, Some("one.tex"), cx);
        ws.update_in(cx, |s, w, c| s.performance_dialog(w, c));
        cx.run_until_parked();
        assert!(cx.update(|w, cx| w.has_active_dialog(cx)));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The tabs of last time come back in their order, the one last in view in view, without what
    /// is outside the project or gone.
    #[gpui_kit::test]
    fn restores_open_tabs(cx: &mut gpui_kit::TestAppContext) {
        let tex = b"\\documentclass{article}\n\\begin{document}\nA test.\n\\end{document}";
        let root = fixture(
            "tabs14",
            &[("one.tex", tex), ("two.tex", tex), ("three.tex", tex)],
        );
        let out = fixture("tabs14-out", &[("theirs.tex", tex)]);
        crate::engine::configure(root.join("no-rtex").to_str().unwrap(), "");
        let theirs = format!("../{}/theirs.tex", out.file_name().unwrap().display());
        assert!(root.join(&theirs).is_file());
        let prev = super::Session {
            tabs: vec![
                ("two.tex".into(), true),
                ("one.tex".into(), false),
                (theirs, false),
                ("gone.tex".into(), false),
                ("three.tex".into(), false),
            ],
            active: "two.tex".into(),
            history: [("one.tex".into(), vec![50, 60, 70, 250])].into(),
        };
        let dir = project::directory(&root);
        project::write(&dir.join("tabs.json"), &prev).unwrap();
        let (ws, cx) = untouched(&root, Some("one.tex"), cx);
        ws.update_in(cx, |s, w, c| {
            s.restore_tabs(false, w, c);
            let tabs = s.tabs.iter().map(|d| d.read(c));
            let tabs: Vec<_> = tabs.map(|d| (d.path.as_str(), d.source_mode)).collect();
            assert_eq!(
                tabs,
                [("two.tex", true), ("one.tex", false), ("three.tex", false)]
            );
            assert_eq!(s.active, 0);
            assert!(s.tabs[1].read(c).timing_label().contains("slower"));
        });
        for d in [root, out, dir] {
            std::fs::remove_dir_all(d).unwrap();
        }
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
