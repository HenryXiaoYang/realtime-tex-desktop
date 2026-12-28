// Setting up LaTeX: the pages are typeset by LuaLaTeX, which comes with a TeX distribution, and
// the way to one differs by system. The window offers TeX Live installed by the app (with how far
// it is, how fast and how long is left) or the system's own way; it may close while the install
// goes on, and comes back when it is done.
use crate::engine::{self, Stage, TexCandidate, TexProgress, TexSource};
use crate::ui::controls::{Button, progress};
use crate::ui::dialog;
use crate::ui::palette::backdrop;
use crate::ui::projects;
use crate::ui::tab::TabExt as _;
use beui::alert::{Alert, AlertVariant};
use beui::card::{Card, CardContent, CardFooter, CardHeader, CardSize, CardTitle};
use beui::loader::Loader;
use gpui_kit::component::{ActiveTheme, Icon, TitleBar};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

pub use crate::engine::TexInstall;

impl Global for TexInstall {}

/// The window, while it is open.
struct SetupWindow(Option<AnyWindowHandle>);

impl Global for SetupWindow {}

/// The setup window in front (opened if it is not).
pub fn open_tex_setup(cx: &mut App) {
    if let Some(w) = cx.try_global::<SetupWindow>().and_then(|w| w.0)
        && w.update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(620.0), px(560.0)), cx)),
        window_min_size: Some(size(px(480.0), px(420.0))),
        ..TitleBar::window_options()
    };
    let opened = gpui_kit::open_window(options, cx, |window, cx| {
        window.set_window_title("Set Up LaTeX");
        window.on_window_should_close(cx, |_, cx| {
            cx.set_global(SetupWindow(None));
            true
        });
        cx.new(TexSetup::new)
    });
    cx.spawn(async move |cx| {
        if let Ok((h, _)) = opened.await {
            cx.update(|cx| cx.set_global(SetupWindow(Some(h))));
        }
    })
    .detach();
}

/// Install TeX Live on a thread of its own; when it is done, the documents' rtex restarted on it
/// and the window back in front to say so.
pub fn install(cx: &mut App) {
    if matches!(
        cx.try_global::<TexInstall>(),
        Some(TexInstall::Running(_) | TexInstall::Cancelling)
    ) {
        return;
    }
    cx.set_global(TexInstall::Running(TexProgress::default()));
    let (tx, mut rx) = futures::channel::mpsc::unbounded();
    std::thread::spawn(move || {
        let progress = tx.clone();
        let end = engine::install_tex(|p| {
            let _ = progress.unbounded_send(TexInstall::Running(p));
        });
        let _ = tx.unbounded_send(end);
    });
    cx.spawn(async move |cx| {
        use futures::StreamExt;
        while let Some(m) = rx.next().await {
            cx.update(|cx| {
                // after Cancel, how far it was is late news; only how it ended counts
                if matches!(m, TexInstall::Running(_))
                    && !matches!(cx.global::<TexInstall>(), TexInstall::Running(_))
                {
                    return;
                }
                let done = matches!(m, TexInstall::Done(_));
                cx.set_global(m);
                if done {
                    projects::tex_installed(cx);
                    open_tex_setup(cx);
                }
            });
        }
    })
    .detach();
}

/// The install stopped, and what it put in removed: Install comes back once it has been.
fn cancel(cx: &mut App) {
    cx.set_global(TexInstall::Cancelling);
    engine::cancel_tex_install();
}

/// A distribution the system installs itself, and where to get it.
const OWN_WAY: &[(&str, &str)] = if cfg!(target_os = "macos") {
    &[("Get MacTeX", "https://tug.org/mactex/")]
} else if cfg!(windows) {
    &[
        ("Get MiKTeX", "https://miktex.org/download"),
        ("Get TeX Live", "https://tug.org/texlive/windows.html"),
    ]
} else {
    &[("TeX Live’s Page", "https://tug.org/texlive/")]
};

const OWN_WAY_TEXT: &str = if cfg!(target_os = "macos") {
    "MacTeX is TeX Live packaged for the Mac (about 6 GB; it asks for your password). Download it, open the .pkg, then check again."
} else if cfg!(windows) {
    "MiKTeX fetches each package the first time a document needs it; TeX Live’s Windows installer puts them all in at once. Install either, then check again."
} else {
    "From your distribution’s packages, in a terminal, then check again:"
};

/// Linux: the command for each family of distributions.
const LINUX_COMMANDS: &[(&str, &str)] = &[
    ("Debian, Ubuntu", "sudo apt install texlive-full"),
    ("Fedora", "sudo dnf install texlive-scheme-full"),
    ("Arch", "sudo pacman -S texlive"),
];

pub struct TexSetup {
    /// The TeX found, as of the last look.
    tex: Option<TexCandidate>,
    _subs: Vec<Subscription>,
}

impl TexSetup {
    fn new(cx: &mut Context<Self>) -> Self {
        let sub = cx.observe_global::<TexInstall>(|this, cx| {
            this.tex = engine::find_tex();
            cx.notify();
        });
        Self {
            tex: engine::find_tex(),
            _subs: vec![sub],
        }
    }

    fn progress(&self, p: &TexProgress, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let what = match p.stage {
            Stage::Installer => {
                "Finding a fast mirror and getting TeX Live’s installer…".to_string()
            }
            Stage::PackageList => "Getting the list of packages…".to_string(),
            Stage::Packages => format!("Installing {} of {} packages", p.done, p.total),
            Stage::Finishing => {
                "Finishing: building the fonts’ lists and the formats (a few minutes)…".into()
            }
            Stage::Verifying => "Checking that LuaLaTeX runs…".into(),
        };
        let mut facts = vec![];
        if p.stage == Stage::Packages {
            facts.push(format!("{:.0}%", p.fraction() * 100.0));
            if let Some(s) = p.speed() {
                facts.push(format!("{}/s", bytes(s)));
            }
            facts.push(format!("{} so far", bytes(p.bytes)));
            facts.push(match p.left() {
                Some(s) => format!("about {} left", duration(s)),
                None => "working out the time left".into(),
            });
        }
        let waiting = p.stage != Stage::Packages;
        let title = CardTitle::new(what);
        card("tex-running")
            .child(CardHeader::new().child(if waiting {
                title.icon(Loader::new("tex-waiting").size(px(16.0)))
            } else {
                title
            }))
            .child(
                CardContent::new()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_color(theme.muted_foreground)
                    .child(progress("tex-progress", p.fraction(), "TeX Live installed"))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_3()
                            .text_xs()
                            .child(facts.join(" · "))
                            .child(div().truncate().child(p.package.clone())),
                    )
                    .child("You can close this window and go on working: the install goes on, and this window comes back when it’s done."),
            )
            .child(
                CardFooter::new().justify_end().child(
                    Button::new("tex-cancel")
                        .label("Cancel")
                        .outline()
                        .small()
                        .on_click(|_, _, cx| cancel(cx)),
                ),
            )
    }

    fn own_way(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let mono = theme.mono_font_family.clone();
        card("tex-own-way")
            .child(
                CardHeader::new()
                    .title("Or install it yourself")
                    .description(OWN_WAY_TEXT),
            )
            .when(cfg!(target_os = "linux"), |d| {
                d.child(
                    CardContent::new().children(LINUX_COMMANDS.iter().map(|(who, cmd)| {
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(110.0))
                                    .text_color(theme.muted_foreground)
                                    .child(*who),
                            )
                            .child(div().font_family(mono.clone()).child(*cmd))
                    })),
                )
            })
            .child(
                CardFooter::new()
                    .children(OWN_WAY.iter().enumerate().map(|(i, (label, url))| {
                        Button::new(("tex-own", i))
                            .label(*label)
                            .outline()
                            .small()
                            .on_click(move |_, _, cx| cx.open_url(url))
                    }))
                    .child(
                        Button::new("tex-check")
                            .label("Check Again")
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.tex = engine::find_tex();
                                if this.tex.is_some() {
                                    projects::tex_installed(cx);
                                }
                                cx.notify();
                            })),
                    ),
            )
    }
}

fn card(id: &'static str) -> Card {
    Card::new(id).size(CardSize::Compact)
}

/// 5.2 MB, 830 KB.
fn bytes(b: u64) -> String {
    match b {
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1u64 << 20) as f64),
        b => format!("{} KB", b / 1024),
    }
}

/// 1 h 5 min, 12 min, 40 s.
fn duration(s: u64) -> String {
    match s {
        s if s >= 3600 => format!("{} h {} min", s / 3600, s % 3600 / 60),
        s if s >= 60 => format!("{} min", s.div_ceil(60)),
        s => format!("{s} s"),
    }
}

impl Render for TexSetup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let state = cx.try_global::<TexInstall>().cloned().unwrap_or_default();
        let body: AnyElement = match (&state, &self.tex) {
            (TexInstall::Running(p), _) => self.progress(p, cx).into_any_element(),
            (TexInstall::Cancelling, _) => card("tex-cancelling")
                .child(CardHeader::new().child(
                    CardTitle::new("Cancelling: removing what was installed…").icon(
                        Loader::new("tex-removing")
                            .size(px(16.0))
                            .aria_label("Cancelling"),
                    ),
                ))
                .into_any_element(),
            (_, Some(tex)) => card("tex-ready")
                .child(
                    CardHeader::new()
                        .child(
                            CardTitle::new("LuaLaTeX is ready").icon(
                                Icon::default()
                                    .path("icons/circle-check.svg")
                                    .text_color(theme.success),
                            ),
                        )
                        .description(match tex.source {
                            TexSource::App => "The pages typeset with the TeX Live this app installed. Open a project, or take the tour.".to_string(),
                            _ => format!(
                                "The pages typeset with the one in {}. Open a project, or take the tour.",
                                tex.bin_dir.display()
                            ),
                        }),
                )
                .when_some(
                    match &state {
                        TexInstall::Done(problems) if !problems.is_empty() => {
                            Some(problems.join("; "))
                        }
                        _ => None,
                    },
                    |d, problems| {
                        d.child(
                            CardContent::new().child(
                                Alert::new("tex-problems")
                                    .variant(AlertVariant::Warning)
                                    .show_icon(true)
                                    .title(format!(
                                        "TeX Live’s installer reported problems, which spared LuaLaTeX: {problems}."
                                    )),
                            ),
                        )
                    },
                )
                .into_any_element(),
            _ => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    card("tex-live")
                        .child(
                            CardHeader::new()
                                .title("Install TeX Live for this app")
                                .description("The complete TeX Live without its documentation: every LaTeX package, about 4,500 of them, in about 5 GB. No administrator password, and nothing changed outside the app. It takes 20 minutes to an hour, depending on the connection."),
                        )
                        .when_some(
                            match &state {
                                TexInstall::Failed(why) => Some(why.clone()),
                                _ => None,
                            },
                            |d, why| {
                                d.child(
                                    CardContent::new().child(
                                        Alert::new("tex-failed")
                                            .variant(AlertVariant::Destructive)
                                            .show_icon(true)
                                            // darker than the alert's own red, to read on its tint
                                            .text_color(theme.danger)
                                            .title(format!("Couldn’t install TeX Live: {why}.")),
                                    ),
                                )
                            },
                        )
                        .child(
                            CardFooter::new().child(
                                Button::new("tex-install")
                                    .label(if matches!(state, TexInstall::Failed(_)) {
                                        "Try Again"
                                    } else {
                                        "Install TeX Live"
                                    })
                                    .primary()
                                    .small()
                                    .on_click(|_, _, cx| install(cx)),
                            ),
                        ),
                )
                .child(self.own_way(cx))
                .into_any_element(),
        };
        let scroll = window.use_keyed_state("scroll", cx, |_, _| ScrollHandle::new());
        let scroll = scroll.read(cx).clone();
        dialog::window_root(cx)
            .flex()
            .flex_col()
            .bg(backdrop(&theme))
            .child(
                TitleBar::new()
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Set Up LaTeX"),
                    )
                    .border_b_0()
                    .bg(transparent_black()),
            )
            .child(
                div()
                    .id("tex-setup")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .reveals_in(&scroll)
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(div().text_sm().child(if self.tex.is_some() {
                        "The pages are typeset by LuaLaTeX, which comes with a TeX distribution."
                    } else {
                        "The pages are typeset by LuaLaTeX, which comes with a TeX distribution. This computer doesn’t have one yet."
                    }))
                    .child(body),
            )
            .children(dialog::layers(window, cx))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes_and_times_read_as_people_say_them() {
        assert_eq!(super::bytes(5 * 1024 * 1024 + 200 * 1024), "5.2 MB");
        assert_eq!(super::bytes(830 * 1024), "830 KB");
        assert_eq!(super::duration(3900), "1 h 5 min");
        assert_eq!(super::duration(700), "12 min");
        assert_eq!(super::duration(40), "40 s");
    }

    /// Tab goes through what installs LaTeX, which scrolls into sight in the smallest window.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn tab_walks_through_the_setup(cx: &mut gpui_kit::TestAppContext) {
        use crate::ui::tab::walk::{press, settle, walk};
        use gpui_kit::component::Root;
        use gpui_kit::{AppContext as _, px, size};
        cx.update(crate::ui::init);
        let (_, cx) = cx.add_window_view(|window, cx| {
            let setup = cx.new(|_| super::TexSetup {
                tex: None,
                _subs: vec![],
            });
            Root::new(setup, window, cx)
        });
        for (w, h) in [(620.0, 560.0), (480.0, 420.0)] {
            cx.simulate_resize(size(px(w), px(h)));
            settle(cx);
            // (from nothing, or from Install, round to it)
            while w == 620.0 && !cx.update(|window, cx| window.focused(cx).is_some()) {
                press("tab", cx);
            }
            assert_eq!(walk(cx).unwrap()[0], "Install TeX Live");
        }
    }
}
