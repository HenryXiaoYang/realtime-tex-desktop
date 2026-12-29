// What the source keeps to, as docs/development.md has it: each layer uses only those below it, and
// each file is in the map there. Both are read from the text of the source, comments and tests left
// out.
use std::path::{Path, PathBuf};

/// The layers, the lowest first: how a file's path in src/ starts, without `.rs`.
const LAYERS: &[&[&str]] = &[
    &["engine"],
    &["render"],
    &["document"],
    &["ui"], // what any window uses: all of ui/ but for what is named below
    &["ui/editor"],
    &["ui/workspace"],
    &["ui/mod", "ui/projects", "ui/welcome", "ui/about", "main"],
];

/// The uses there still are of a layer above: the file, and how the path it uses starts. An entry
/// goes once its use is gone; none is to be added.
const KNOWN: &[(&str, &str)] = &[
    ("engine/packages.rs", "document::preamble::is_package_name"),
    ("render/mod.rs", "document::ReflowShift"),
    ("render/mod.rs", "document::reflow_dy"),
    ("render/mod.rs", "document::waits"),
    ("ui/editor/insert_menu.rs", "ui::workspace::saved_blocks"),
    ("ui/editor/insert_menu.rs", "ui::workspace::self"),
    ("ui/editor/insert_menu.rs", "ui::workspace::table_size"),
    ("ui/editor/menu.rs", "ui::workspace::EditCells"),
    ("ui/editor/menu.rs", "ui::workspace::InsertLink"),
    ("ui/editor/menu.rs", "ui::workspace::REVEAL"),
    ("ui/editor/menu.rs", "ui::workspace::ShowSettings"),
    ("ui/editor/mod.rs", "ui::workspace::bind_row_keys"),
    ("ui/keymap.rs", "ui::editor::"),
    ("ui/keymap.rs", "ui::projects::NewProject"),
    ("ui/keymap.rs", "ui::projects::OpenProject"),
    ("ui/keymap.rs", "ui::workspace::"),
    ("ui/settings/fields.rs", "ui::projects::open_build_dirs"),
    ("ui/settings/model.rs", "ui::editor::MONO"),
    ("ui/settings/model.rs", "ui::projects::restart_engines"),
    ("ui/settings/pages.rs", "ui::editor::MONO"),
    ("ui/settings/pages.rs", "ui::editor::SPELL_AVAILABLE"),
    ("ui/settings/window.rs", "ui::workspace::CARD_RADIUS"),
    ("ui/settings/window.rs", "ui::workspace::CloseTab"),
    ("ui/settings/window.rs", "ui::workspace::bare_split"),
    ("ui/settings/window.rs", "ui::workspace::round_corners"),
    ("ui/tex_setup.rs", "ui::projects"),
    ("ui/workspace/tour.rs", "ui::projects::CloseProject"),
    ("ui/workspace/tour.rs", "ui::projects::new_project"),
];

/// Files that are tests as a whole.
const TESTS: &[&str] = &[
    "dev/",
    "document/fuzz.rs",
    "ui/editor/e2e/",
    "ui/workspace/chapters.rs",
    "ui/workspace/insets.rs",
    "ui/workspace/paper.rs",
    "ui/workspace/tab_walk.rs",
];

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Each source file by its path in src/, with its text.
fn files() -> Vec<(String, String)> {
    fn walk(dir: &Path, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let name = crate::ui::slashed(path.strip_prefix(src()).unwrap());
                found.push((name, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    let mut found = vec![];
    walk(&src(), &mut found);
    found.sort();
    found
}

/// Where `path` (`ui/editor/menu`) is in LAYERS; what is named later there is the exception.
fn layer(path: &str) -> usize {
    let is_in = |start: &&str| {
        let rest = path.strip_prefix(start);
        rest.is_some_and(|r| r.is_empty() || r.starts_with('/'))
    };
    let at = LAYERS.iter().rposition(|l| l.iter().any(is_in));
    at.unwrap_or_else(|| panic!("src/{path} is in no layer: put it in LAYERS"))
}

/// The code without its comments and what is only there in tests; the lines stay where they are.
fn shipped(text: &str) -> String {
    let mut out = String::new();
    // the indent of the test item being left out, and whether its body is still to come
    let mut test: Option<(usize, bool)> = None;
    for line in text.lines() {
        let code = line.trim_start();
        let indent = line.len() - code.len();
        if let Some((at, before_body)) = test {
            if indent <= at && (code.starts_with('}') || before_body && code.ends_with(';')) {
                test = None;
            } else {
                test = Some((at, before_body && !code.ends_with('{')));
            }
        } else if code.starts_with("#[cfg(test)]") || code.starts_with("#[cfg(all(test") {
            test = Some((indent, true));
        } else {
            out += line.split("//").next().unwrap();
        }
        out.push('\n');
    }
    out
}

/// Each `crate::` path in `code` with its line: `use crate::{a::b, c}` has `a::b` and `c`.
fn uses(code: &str) -> Vec<(usize, String)> {
    let mut found = vec![];
    for (at, start) in code.match_indices("crate::") {
        let line = code[..at].matches('\n').count() + 1;
        let mut paths = vec![];
        read_path(&code[at + start.len()..], "", &mut paths);
        found.extend(paths.into_iter().map(|p| (line, p)));
    }
    found
}

/// The path `text` begins with, or, in braces, each of those there, `before` in front.
/// Returns what comes after.
fn read_path<'a>(text: &'a str, before: &str, found: &mut Vec<String>) -> &'a str {
    let name = |c: char| c.is_alphanumeric() || c == '_' || c == ':';
    let end = text.find(|c| !name(c)).unwrap_or(text.len());
    let path = format!("{before}{}", &text[..end]);
    let mut rest = &text[end..];
    if !rest.starts_with('{') || !(path.is_empty() || path.ends_with("::")) {
        found.push(path);
        return rest;
    }
    while let Some(inner) = rest.strip_prefix(['{', ',']) {
        let inner = inner.trim_start();
        if inner.starts_with('}') {
            rest = inner;
            break;
        }
        rest = read_path(inner, &path, found).trim_start();
        // `a as b`
        rest = &rest[rest.find([',', '}']).unwrap_or(rest.len())..];
    }
    rest.strip_prefix('}').unwrap_or(rest)
}

/// The file of src/, without `.rs`, that `path` (`ui::editor::Doc`) leads to, as far as LAYERS
/// tells files apart.
fn file_of(path: &str) -> String {
    let mut names = path.split("::");
    let first = names.next().unwrap();
    match names.next().filter(|_| first == "ui") {
        Some(module) if src().join("ui").join(module).exists() => format!("ui/{module}"),
        Some(module) if src().join(format!("ui/{module}.rs")).exists() => format!("ui/{module}"),
        _ => first.into(),
    }
}

#[test]
fn each_layer_uses_only_those_below() {
    let mut breaks = vec![];
    for (file, text) in files() {
        if TESTS.iter().any(|t| file.starts_with(t)) {
            continue;
        }
        let own = layer(file.trim_end_matches(".rs"));
        for (line, path) in uses(&shipped(&text)) {
            if layer(&file_of(&path)) > own {
                breaks.push((file.clone(), line, path));
            }
        }
    }
    let is = |(file, path): &(&str, &str), (f, _, p): &(String, usize, String)| {
        f == file && p.starts_with(path)
    };
    let new: Vec<_> = breaks
        .iter()
        .filter(|b| !KNOWN.iter().any(|k| is(k, b)))
        .map(|(file, line, path)| format!("src/{file}:{line} uses crate::{path}"))
        .collect();
    assert!(
        new.is_empty(),
        "a layer uses one above it (LAYERS in src/dev/layers.rs has their order). Move what both \
         need to the lower one, or hand it in from above:\n{}",
        new.join("\n")
    );
    let gone: Vec<_> = KNOWN
        .iter()
        .filter(|k| !breaks.iter().any(|b| is(k, b)))
        .collect();
    assert!(
        gone.is_empty(),
        "no longer used: take them out of KNOWN in src/dev/layers.rs:\n{gone:#?}"
    );
}

/// What the tables of docs/development.md name: in a column headed by a folder (`src/document/`),
/// the files and folders in it.
fn mapped() -> Vec<String> {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/development.md");
    let docs = std::fs::read_to_string(docs).unwrap();
    let mut found = vec![];
    let mut folders: Option<Vec<Option<String>>> = None;
    for line in docs.lines() {
        if !line.starts_with('|') {
            folders = None;
            continue;
        }
        let names = |cell: &str| -> Vec<String> {
            let quoted = cell.split('`').skip(1).step_by(2);
            quoted.map(str::to_string).collect()
        };
        let cells: Vec<_> = line.split('|').map(names).collect();
        let Some(folders) = &folders else {
            let folder = |c: &Vec<String>| Some(c.first()?.strip_prefix("src/")?.to_string());
            folders = Some(cells.iter().map(folder).collect());
            continue;
        };
        for (folder, names) in folders.iter().zip(cells) {
            let Some(folder) = folder else { continue };
            found.extend(names.iter().map(|n| format!("{folder}{n}")));
        }
    }
    found
}

#[test]
fn each_file_is_in_the_map() {
    let (files, mapped) = (files(), mapped());
    let covers = |m: &String, file: &str| file == m || m.ends_with('/') && file.starts_with(m);
    let left_out: Vec<_> = files
        .iter()
        .filter(|(file, _)| !mapped.iter().any(|m| covers(m, file)))
        .map(|(file, _)| file)
        .collect();
    assert!(
        left_out.is_empty(),
        "put these in a table under \"Where things are\" in docs/development.md, by what the \
         writer does with them: {left_out:#?}"
    );
    let gone: Vec<_> = mapped
        .iter()
        .filter(|m| !files.iter().any(|(file, _)| covers(m, file)))
        .collect();
    assert!(
        gone.is_empty(),
        "docs/development.md names files that are not in src/: {gone:#?}"
    );
    let silent: Vec<_> = files
        .iter()
        .filter(|(_, text)| !text.starts_with("//"))
        .map(|(file, _)| file)
        .collect();
    assert!(
        silent.is_empty(),
        "begin these with a comment that says what they are about: {silent:#?}"
    );
}

#[test]
fn paths_are_read_out_of_braces_and_not_out_of_tests() {
    let all = |code: &str| {
        let found = uses(&shipped(code)).into_iter();
        found.map(|(_, path)| path).collect::<Vec<_>>()
    };
    assert_eq!(
        all(
            "use crate::{ui::{editor::Doc, count as n}, render};\nlet a = crate::engine::start(1);"
        ),
        ["ui::editor::Doc", "ui::count", "render", "engine::start"]
    );
    assert_eq!(
        all(
            "// crate::ui::x\n#[cfg(test)]\nmod tests {\n    use crate::ui::X;\n}\nuse crate::render;"
        ),
        ["render"]
    );
}
