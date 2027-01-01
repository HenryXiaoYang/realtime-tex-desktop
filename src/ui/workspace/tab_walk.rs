// Tab through every dialog and panel of the workspace: a line for each, with how it opens and the
// names of its stops in order, the first of which has the keys as it opens.
use super::PAGES;
use super::Workspace;
use super::ribbon::RibbonTab;
use super::search::tests::{project, untouched};
use crate::ui::dialog::WindowExt;
use crate::ui::keymap::platform_key;
use crate::ui::settings::AppSettings;
use crate::ui::tab::walk::{at, press, settle, walk};
use crate::ui::tab::{region_of, step_region};
use beui::animated_toast_stack::Toast;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, TestAppContext, VisualTestContext, Window, px, size};
use std::process::Command;
use std::time::{Duration, Instant};

type Open = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

/// (a name that ends in `?` is of a stop that shows only sometimes)
const DIALOGS: &[(&str, Open, &[&str])] = &[
    (
        "Link",
        Workspace::open_link_dialog,
        &["Address", "Text", "Insert", "Cancel"],
    ),
    (
        "Cross-reference",
        Workspace::open_reference_picker,
        &["Search", "Insert", "Cancel"],
    ),
    (
        "Citation",
        Workspace::open_citation_picker,
        &["Search", "Insert", "New Entry", "Import DOI", "Cancel"],
    ),
    ("Symbols", Workspace::symbols, &["Search"]),
    (
        "New style",
        Workspace::open_style_dialog,
        &["Name", "bold", "Create", "Cancel"],
    ),
    (
        "Header and footer",
        Workspace::header_editor,
        &["Header", "Footer", "Bottom center", "Apply", "Cancel"],
    ),
    ("Section layout", Workspace::section_layout, &["Search"]),
    (
        "Performance",
        Workspace::performance_dialog,
        &["Project Engine", "96 MiB"],
    ),
    (
        "Engine",
        Workspace::engine_settings,
        &[
            "Fast layout budget (ms)",
            "Page images per tab (MiB)",
            "As in Settings",
            "1",
            "Save and Restart",
            "Cancel",
        ],
    ),
    // (its report without the run, which needs LuaLaTeX)
    (
        "Profile packages",
        |ws, w, c| ws.show_profile(vec!["amsmath    12 ms".into()], w, c),
        &[],
    ),
    (
        "Offline packages",
        Workspace::dependencies,
        &["Install Local File…", "Close"],
    ),
    (
        "Checkpoint",
        Workspace::save_checkpoint,
        &["Checkpoint name", "Save", "Cancel"],
    ),
    ("Versions", Workspace::versions, &["Search"]),
    ("Health", Workspace::health, &["Search"]),
    (
        "Save content",
        Workspace::save_content,
        &["Name", "LaTeX", "Packages", "Save to Library", "Cancel"],
    ),
    ("Library", Workspace::library, &["Search"]),
    (
        "Reviewer",
        Workspace::set_reviewer,
        &["Reviewer ID", "Apply", "Cancel"],
    ),
    ("Review changes", Workspace::review_changes, &["Search"]),
    (
        "New thread",
        Workspace::start_thread,
        &["Comment", "Comment"],
    ),
    ("Threads", Workspace::show_threads, &["Search"]),
    ("Git diff", Workspace::git_diff, &[]),
    ("Git history", Workspace::git_history, &["Search"]),
    ("Git conflicts", Workspace::git_conflicts, &["Search"]),
    ("Git stage", Workspace::git_stage, &["Stage File", "Cancel"]),
    ("Branches", Workspace::branches, &["Create"]),
    (
        "Cells",
        open_cells,
        &["Merge →", "Row 1, column 1: a", "Apply", "Cancel"],
    ),
    (
        "Replace in project",
        Workspace::replace_project,
        &[
            "Printed text · case sensitive",
            "Replace with",
            "Preview Changes",
            "Cancel",
        ],
    ),
    ("Rename label", Workspace::rename_label, &["Search"]),
    ("Equations", Workspace::equations, &["Search"]),
    (
        "Import DOI",
        Workspace::import_doi,
        &["DOI · sent to doi.org", "Look Up", "Cancel"],
    ),
    (
        "Add entry",
        Workspace::add_entry,
        &[
            "Project .bib file (created if missing)",
            "Review BibTeX before adding",
            "Add Entry",
            "Cancel",
        ],
    ),
    ("Bibliography", Workspace::bibliography, &["Search"]),
    ("Commands", Workspace::macro_manager, &["Search"]),
    ("Command palette", Workspace::commands, &["Search commands"]),
    ("Quick open", Workspace::quick_open, &["Search"]),
    ("Go to page", Workspace::go_page, &["Page number"]),
    ("Bookmarks", Workspace::bookmarks, &["Search"]),
    (
        "Names in the TeX",
        |ws, w, c| ws.rename_to("part.tex".into(), "piece.tex", w, c),
        &["Update", "Don’t Update", "Cancel"],
    ),
    (
        "Name taken",
        |ws, w, c| ws.move_into(vec!["notes.tex".into()], "sub".into(), w, c),
        &["Keep Both", "Cancel"],
    ),
    (
        "Diagram",
        |ws, w, c| ws.designer(false, w, c),
        &["Rectangle", "Preview Grid", "Label", "Apply", "Cancel"],
    ),
    ("Trash", trash_unsaved, &["Move to Trash", "Cancel"]),
];

/// The side panel with the document's settings, as F6 comes to it.
const DOCUMENT_PANEL: &[&str] = &[
    "Class",
    "Font size",
    "Paper",
    "Landscape",
    "Line spacing",
    "Title",
    "Author",
    "Date (none for no date)",
    "Headings",
    "Between paragraphs",
    "Page number",
    "Header",
    "Footer",
    "All sides",
    "Top",
    "Bottom",
    "Left",
    "Right",
    "Add a package",
    "Advanced",
];

const SRC: &str = "\\documentclass{article}\n\\usepackage{amsmath}\n\\newcommand{\\R}{\\mathbb{R}}\n\\begin{document}\nHello\n\n\\section{One}\\label{sec:one}\nWords\n\n\\begin{equation}\\label{eq:a}\na=b\n\\end{equation}\n\n\\begin{tabular}{ll}\na & b \\\\\nc & d\n\\end{tabular}\n\\end{document}\n";

fn fits(found: &[String], stops: &[&str]) -> bool {
    let mut found = found.iter().peekable();
    let all = stops.iter().all(|stop| {
        let name = stop.strip_suffix('?');
        found.next_if(|f| *f == name.unwrap_or(stop)).is_some() || name.is_some()
    });
    all && found.next().is_none()
}

/// The caret at `text`.
fn visit(text: &str, ws: &mut Workspace, w: &mut Window, c: &mut Context<Workspace>) {
    let doc = ws.doc().unwrap().clone();
    doc.update(c, |d, c| d.visit_offset(SRC.find(text).unwrap(), w, c));
}

/// The table's cells, which only its page, as rtex sets it, knows by the caret.
fn open_cells(ws: &mut Workspace, w: &mut Window, c: &mut Context<Workspace>) {
    let [from, to] = ["\\begin{tabular}", "\n\\end{document}"].map(|s| SRC.find(s).unwrap());
    Workspace::open_cells(ws.doc().unwrap().clone(), from..to, w, c)
}

/// A file with edits that are not saved.
fn trash_unsaved(ws: &mut Workspace, w: &mut Window, c: &mut Context<Workspace>) {
    AppSettings::set(c, |s| s.autosave = false);
    let doc = ws.doc().unwrap().clone();
    doc.update(c, |d, c| d.type_at_start("%", c));
    ws.trash(vec!["main.tex".into()], w, c)
}

#[gpui_kit::test]
fn tab_walks_through_every_dialog(cx: &mut TestAppContext) {
    let bib = "@book{a,author={Fourier}}\n@book{b,author={Euler}}\n";
    let dir = project(
        "walk",
        &[
            ("main.tex", SRC.as_bytes()),
            ("refs.bib", bib.as_bytes()),
            ("part.tex", b"Part"),
            ("notes.tex", b"\\input{part}"),
            ("sub/notes.tex", b""),
        ],
    );
    // no rtex: it would start for each
    crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
    let commit = [
        "-c",
        "user.name=a",
        "-c",
        "user.email=a@b",
        "commit",
        "-qm",
        "One",
    ];
    for args in [&["init", "-q"][..], &["add", "."], &commit] {
        let git = Command::new("git").arg("-C").arg(&dir).args(args).status();
        assert!(git.unwrap().success());
    }
    let mut wrong = vec![];
    for (name, open, stops) in DIALOGS {
        // (with Reduce Motion on in every other test, and here off once)
        for (motion, w, h) in [(false, 1460.0, 900.0), (true, 720.0, 480.0)] {
            let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
            cx.update(|_, cx| cx.set_reduce_motion(!motion));
            cx.simulate_resize(size(px(w), px(h)));
            settle(cx);
            ws.update_in(cx, |s, w, c| {
                visit("Hello", s, w, c);
                open(s, w, c)
            });
            for _ in 0..100 {
                settle(cx);
                if cx.update(|w, cx| w.has_active_dialog(cx)) {
                    break;
                }
                // (it is read in the background)
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(cx.update(|w, cx| w.has_active_dialog(cx)), "{name}");
            let found = walk(cx);
            if !found.as_deref().is_ok_and(|found| fits(found, stops)) {
                wrong.push(format!("{name} at {w} × {h}: {found:?}"));
            }
            cx.update(|window, _| window.remove_window());
        }
    }
    let _ = std::fs::remove_dir_all(dir);
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Tab stays in the side panel, applies what is typed at once, and leaves a wrong value there to
/// be put right.
#[gpui_kit::test]
fn tab_applies_a_field_of_the_side_panel(cx: &mut TestAppContext) {
    let dir = project("panel", &[("main.tex", SRC.as_bytes())]);
    crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
    let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
    // (a field hears of the keys going only in the window in front)
    cx.update(|window, _| window.activate_window());
    settle(cx);
    cx.update(|window, cx| step_region(false, window, cx));
    assert_eq!(walk(cx).unwrap(), DOCUMENT_PANEL);
    let source = |cx: &mut VisualTestContext| {
        cx.read(|cx| ws.read(cx).doc().unwrap().read(cx).source.clone())
    };
    for (name, typed, next, want) in [
        ("Title", "On Heat", "Author", Some("\\title{On Heat}")),
        ("Top", "wide", "Bottom", None),
    ] {
        while at(cx) != name {
            press("tab", cx);
        }
        let before = source(cx);
        cx.simulate_input(typed);
        // (no time goes by)
        cx.update(|window, cx| window.press("tab", cx));
        cx.run_until_parked();
        match want {
            Some(want) => assert!(source(cx).contains(want), "{}", source(cx)),
            None => assert_eq!(source(cx), before),
        }
        assert_eq!(at(cx), next);
        let field =
            |ws: &Workspace, cx: &gpui_kit::App| ws.inspector.typed(&name.to_lowercase(), cx);
        assert_eq!(ws.read_with(cx, field).as_deref(), Some(typed));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// The ribbon's tabs, each with a stop for the tabs and one for each group.
const RIBBON: &[(RibbonTab, &[&str])] = &[
    (
        RibbonTab::Home,
        &[
            "Home",
            "Paste",
            "Copy Format",
            "Font: Serif",
            "Bullets",
            "Style: Normal",
        ],
    ),
    (
        RibbonTab::Insert,
        &[
            "Insert",
            "Graph",
            "Page Break",
            "Table",
            "Styles",
            "Picture",
            "Formula",
            "Link",
            "Footnote",
        ],
    ),
    (
        RibbonTab::Layout,
        &["Layout", "Section Breaks", "Page Numbers"],
    ),
    (
        RibbonTab::References,
        &[
            "References",
            "Caption",
            "Bibliography",
            "Rename Label",
            "Table of Contents",
            "Health",
        ],
    ),
    (
        RibbonTab::Review,
        &[
            "Review",
            "Track Changes",
            "New Thread",
            "Health",
            "Branches",
        ],
    ),
    (
        RibbonTab::View,
        &[
            "View",
            "Reading",
            "Chapter Only",
            "Quick Open",
            "Go to Page",
            "Fit Width",
        ],
    ),
];

/// F6 goes through the parts of the window, and Tab stays in each; ⇧F6 goes back; Escape comes back
/// to the page.
#[gpui_kit::test]
fn f6_goes_from_part_to_part(cx: &mut TestAppContext) {
    let dir = project(
        "parts",
        &[("main.tex", SRC.as_bytes()), ("b.tex", b"Hello")],
    );
    crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
    let mut wrong = vec![];
    for (w, h) in [(1460.0, 900.0), (720.0, 480.0)] {
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        // the small one with motion
        cx.update(|_, cx| cx.set_reduce_motion(w > 1000.0));
        cx.simulate_resize(size(px(w), px(h)));
        ws.update_in(cx, |s, w, c| {
            s.open("b.tex".into(), w, c);
            s.activate(0, c);
            visit("Hello", s, w, c);
            s.take_keys(w, c);
        });
        settle(cx);
        // (that there is no rtex, over what is in that corner)
        cx.update(|_, cx| Toast::dismiss_all(cx));
        settle(cx);
        let part = |cx: &mut VisualTestContext| {
            cx.update(|window, _| region_of(window).unwrap().to_string())
        };
        let go = |to: &str, cx: &mut VisualTestContext| {
            let mut seen = vec![];
            for _ in 0..12 {
                seen.push(part(cx));
                if seen.last().unwrap() == to {
                    return;
                }
                press("f6", cx);
            }
            panic!("no {to}: {seen:?}");
        };
        let mut check = |what: &str, stops: &[&str], cx: &mut VisualTestContext| {
            let found = walk(cx);
            if !found.as_deref().is_ok_and(|found| fits(found, stops)) {
                wrong.push(format!("{what} at {w} × {h}: {found:?}"));
            }
        };
        let wide = w > 1000.0;
        let parts: &[(&str, &[&str])] = &[
            ("side panel", DOCUMENT_PANEL),
            // (its Tab is its own)
            ("preamble", &[]),
            ("status bar", &["Show or Hide Project Panel"]),
            (
                "title bar",
                &[
                    "main.tex",
                    "Recompile: run the full LaTeX compile now",
                    "Visual",
                    "Export PDF",
                ],
            ),
            (
                "project panel",
                &[
                    "Find a File",
                    "main.tex, Main file",
                    "Find a Heading",
                    "Outline",
                ],
            ),
            ("ribbon", RIBBON[0].1),
        ];
        let parts = parts.iter().filter(|(name, _)| {
            wide || !["side panel", "preamble", "project panel"].contains(name)
        });
        for (name, stops) in parts.clone() {
            press("f6", cx);
            assert_eq!(part(cx), *name);
            if !stops.is_empty() {
                check(name, stops, cx);
            }
        }
        press("f6", cx);
        assert_eq!(part(cx), "pages");
        for (name, _) in parts.rev() {
            press("shift-f6", cx);
            assert_eq!(part(cx), *name);
        }
        for (tab, stops) in RIBBON {
            press("escape", cx);
            assert_eq!(part(cx), "pages");
            ws.update(cx, |ws, cx| {
                ws.ribbon_tab = *tab;
                cx.notify();
            });
            go("ribbon", cx);
            check("ribbon", stops, cx);
            // the drawing tool has its name everywhere, and the code to start from another
            if *tab == RibbonTab::Insert {
                for (group, second) in [("Graph", "Diagram"), ("Picture", "TikZ Templates")] {
                    for _ in 0..stops.len() {
                        if at(cx) != group {
                            press("tab", cx);
                        }
                    }
                    press("right", cx);
                    assert_eq!(at(cx), second);
                    if group == "Graph" {
                        press("right", cx);
                        assert_eq!(at(cx), "Lines/Vector");
                        press("enter", cx);
                        let json = cx.update(|w, _| w.debug_a11y_tree_json().unwrap());
                        let tree: serde_json::Value = serde_json::from_str(&json).unwrap();
                        let nodes = tree["nodes"].as_object().unwrap();
                        for name in ["Line", "Arrow", "Double arrow"] {
                            assert!(nodes.values().any(|n| n["aria"]["label"] == name), "{name}");
                        }
                        press("escape", cx);
                        assert_eq!(at(cx), "Lines/Vector");
                        press("left", cx);
                        assert_eq!(at(cx), "Diagram");
                    }
                    press("left", cx);
                }
            }
        }
        press("escape", cx);
        press(&platform_key("cmd-alt-f"), cx);
        check(
            "find",
            &["Find", "Replace with", "Replace", "Replace All", "Previous"],
            cx,
        );
        press("escape", cx);
        assert_eq!(part(cx), "pages");
        press(&platform_key("cmd-shift-f"), cx);
        cx.simulate_input("l");
        for _ in 0..100 {
            settle(cx);
            if cx.debug_bounds("search-hit-0").is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        check("search", &["Search Project", "Match case", "b.tex"], cx);
        press("escape", cx);
        assert_eq!(part(cx), "pages");
        // what comes and goes: the lists under the pages, the notice over them, a notification
        let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
        doc.update(cx, |d, cx| {
            let problem = serde_json::json!({
                "severity": "error", "file": "./main.tex", "line": 3,
                "message": "Undefined control sequence", "context": null,
            });
            d.problems = vec![serde_json::from_value(problem).unwrap()];
            d.log = "ready".into();
            d.conflict = Some("Hello".into());
            cx.notify();
        });
        for (list, stops) in [
            (
                super::chrome::Bottom::Problems,
                &["Undefined control sequence, main.tex:3"][..],
            ),
            (super::chrome::Bottom::Logs, &["Copy Log"]),
        ] {
            ws.update(cx, |ws, cx| {
                ws.bottom = Some(list);
                cx.notify();
            });
            go("bottom", cx);
            check("bottom", stops, cx);
        }
        go("conflict", cx);
        check("conflict", &["Keep mine", "Load from disk"], cx);
        doc.update(cx, |d, _| d.conflict = None);
        ws.update_in(cx, |ws, w, cx| {
            ws.bottom = None;
            ws.notify_failed("Could not rename".into(), "There is one".into(), w, cx)
        });
        go("notices", cx);
        cx.update(|_, cx| Toast::dismiss_all(cx));
        settle(cx);
        ws.update_in(cx, |ws, w, cx| ws.tour_start(w, cx));
        go("tour", cx);
        check("tour", &["Next", "Skip Tour"], cx);
        cx.update(|window, _| window.remove_window());
    }
    std::fs::remove_dir_all(dir).unwrap();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The source, the preamble and the terminal keep Tab for themselves; F6 leaves them. A dialog gives
/// the keys back to the page, with its caret where it was.
#[gpui_kit::test]
fn what_has_its_own_tab_keeps_it(cx: &mut TestAppContext) {
    let dir = project("own", &[("main.tex", SRC.as_bytes())]);
    crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
    let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
    cx.update(|window, cx| {
        window.activate_window();
        cx.set_reduce_motion(false);
    });
    let part =
        |cx: &mut VisualTestContext| cx.update(|window, _| region_of(window).unwrap().to_string());
    let source = |cx: &mut VisualTestContext| {
        cx.read(|cx| ws.read(cx).doc().unwrap().read(cx).source.clone())
    };
    ws.update_in(cx, |s, w, c| {
        visit("Hello", s, w, c);
        s.take_keys(w, c);
    });
    settle(cx);
    let caret = |cx: &mut VisualTestContext| {
        cx.read(|cx| ws.read(cx).doc().unwrap().read(cx).caret_offset())
    };
    let before = caret(cx);
    assert!(before.is_some());
    for key in ["tab", "shift-tab"] {
        press(key, cx);
        assert_eq!(part(cx), "pages", "{key}");
    }
    ws.update_in(cx, |s, w, c| s.open_link_dialog(w, c));
    settle(cx);
    assert_eq!(at(cx), "Address");
    press("tab", cx);
    press("escape", cx);
    assert_eq!((part(cx).as_str(), caret(cx)), ("pages", before));

    press("f6", cx);
    press("f6", cx);
    assert_eq!(part(cx), "preamble");
    press("tab", cx);
    assert_eq!(part(cx), "preamble");
    press("escape", cx);
    assert_eq!((part(cx).as_str(), caret(cx)), ("pages", before));

    press(&platform_key("cmd-shift-e"), cx);
    let was = source(cx);
    press("tab", cx);
    assert_eq!(part(cx), "pages");
    assert_ne!(source(cx), was, "indented");

    ws.update_in(cx, |s, w, c| s.toggle_terminal(w, c));
    settle(cx);
    assert_eq!(part(cx), "terminal");
    let shell = cx.update(|window, cx| window.focused(cx));
    for key in ["tab", "shift-tab"] {
        press(key, cx);
        assert_eq!(cx.update(|window, cx| window.focused(cx)), shell);
    }
    press("f6", cx);
    assert_ne!(part(cx), "terminal");
    // the shell ends with the window: until then Windows keeps the folder that it runs in
    cx.update(|window, _| window.remove_window());
    drop(ws);
    // (what nothing holds goes at the app's next update)
    cx.cx.update(|_| ());
    let until = Instant::now() + Duration::from_secs(20);
    while let Err(e) = std::fs::remove_dir_all(&dir) {
        assert!(Instant::now() < until, "{e}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The graph dialog opens in its first field, the first of the points or the function, and Tab goes
/// cell by cell. (Remove is there while a point is chosen, so not on the way back.)
#[gpui_kit::test]
fn tab_walks_through_a_graph(cx: &mut TestAppContext) {
    let dir = project("graph-walk", &[("main.tex", SRC.as_bytes())]);
    crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
    let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
    cx.update(|window, _| window.activate_window());
    ws.update_in(cx, |s, w, c| {
        visit("Hello", s, w, c);
        s.designer(true, w, c)
    });
    settle(cx);
    let cells = (1..=6).flat_map(|row| ["x", "y"].map(|c| format!("{c}, row {row}")));
    let rest = [
        "x axis", "y axis", "Insert", "Cancel", "Points", "Line", "Grid",
    ];
    for name in cells.chain(rest.map(String::from)) {
        assert_eq!(at(cx), name);
        press("tab", cx);
    }
    assert_eq!(at(cx), "x, row 1");
    (0..4).for_each(|_| press("shift-tab", cx));
    press("right", cx);
    let function = [
        "y =", "From", "To", "x axis", "y axis", "Insert", "Cancel", "Function", "Grid", "Undo",
    ];
    assert_eq!(walk(cx).unwrap(), function);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The ribbon's two panels, opened by key: a grid of colours is one stop, with the arrow keys inside.
#[gpui_kit::test]
fn tab_walks_through_the_ribbons_panels(cx: &mut TestAppContext) {
    let dir = project("panels", &[("main.tex", SRC.as_bytes())]);
    crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
    let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
    settle(cx);
    ws.update_in(cx, |s, w, c| {
        visit("Hello", s, w, c);
        s.take_keys(w, c);
    });
    for (tab, button, stops) in [
        (
            RibbonTab::Home,
            "More colors",
            &[
                "Automatic",
                "Black",
                "Saturation and brightness",
                "Hue",
                "Hex code",
                "Apply",
            ][..],
        ),
        (RibbonTab::Insert, "Table", &["Rows", "Columns", "Insert"]),
    ] {
        ws.update(cx, |ws, cx| {
            ws.ribbon_tab = tab;
            cx.notify();
        });
        settle(cx);
        press("shift-f6", cx);
        // through the groups, and the tools of each
        let mut tries = 0..12;
        'found: loop {
            tries.next().expect(button);
            press("tab", cx);
            let first = at(cx);
            loop {
                if at(cx) == button {
                    break 'found;
                }
                press("right", cx);
                if at(cx) == first {
                    break;
                }
            }
        }
        press("enter", cx);
        assert_eq!(walk(cx).unwrap(), stops);
        press("escape", cx);
        assert_eq!(at(cx), button);
        // back to the page
        press("escape", cx);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Reading, F6 goes from the bar to the outline, and Escape ends it.
#[gpui_kit::test]
fn tab_walks_through_reading(cx: &mut TestAppContext) {
    let dir = project("reading", &[("main.tex", SRC.as_bytes())]);
    crate::engine::configure(dir.join("no-rtex").to_str().unwrap(), "");
    let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
    settle(cx);
    ws.update_in(cx, |s, w, c| s.read_mode(w, c));
    settle(cx);
    cx.update(|_, cx| Toast::dismiss_all(cx));
    let part =
        |cx: &mut VisualTestContext| cx.update(|window, _| region_of(window).unwrap().to_string());
    let bar = [
        "Outline",
        "Zoom Out",
        "Zoom In",
        "Annotate",
        "Notes",
        "Exit Reading",
    ];
    for (name, stops) in [("reader", &bar[..]), ("reader outline", &["One"])] {
        press("f6", cx);
        assert_eq!(part(cx), name);
        assert_eq!(walk(cx).unwrap(), stops);
    }
    press("escape", cx);
    assert_eq!(part(cx), PAGES);
    std::fs::remove_dir_all(dir).unwrap();
}
