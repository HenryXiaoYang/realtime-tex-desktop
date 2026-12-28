// Tab through every dialog and panel of the workspace: a line for each, with how it opens and the
// names of its stops in order, the first of which has the keys as it opens.
use super::Workspace;
use super::search::tests::{project, untouched};
use crate::ui::dialog::WindowExt;
use crate::ui::tab::step_region;
use crate::ui::tab::walk::{at, press, settle, walk};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, TestAppContext, VisualTestContext, Window, px, size};
use std::process::Command;
use std::time::Duration;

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
        &["Search"],
    ),
    ("Citation", Workspace::open_citation_picker, &["Search"]),
    ("Symbols", Workspace::symbols, &["Search"]),
    (
        "New style",
        Workspace::open_style_dialog,
        &["Name", "bold", "Create", "Cancel"],
    ),
    (
        "Header and footer",
        Workspace::header_editor,
        &[
            "Centred header",
            "Left footer",
            "Bottom centre",
            "Apply",
            "Cancel",
        ],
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
    ("Profile packages", Workspace::profile_packages, &[]),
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
    ("Cells", open_cells, &["Merge →", "Apply", "Cancel"]),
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
    "Stop loading amsmath",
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

#[gpui_kit::test]
fn tab_walks_through_every_dialog(cx: &mut TestAppContext) {
    let bib = "@book{a,author={Fourier}}\n@book{b,author={Euler}}\n";
    let dir = project(
        "walk",
        &[("main.tex", SRC.as_bytes()), ("refs.bib", bib.as_bytes())],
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
