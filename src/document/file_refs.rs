// The files a project's TeX names (\input, \includegraphics, \bibliography…), and what the names
// become when files move. A name is changed only when it is certain which file it means, before
// and after: one in a comment, in verbatim text or made by a macro stays as it is.
use super::academic::{Revision, command, live, skip};
use super::main_file::has_documentclass;
use super::scan;
use std::collections::HashSet;
use std::ops::Range;

/// How a command looks for the file it names.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Input,
    /// After `\input` without braces: as far as the next space.
    Bare,
    /// The document a subfile is part of, from the subfile's own folder.
    Main,
    /// By `\import` and its like, whose file looks for its own from another folder.
    Import,
    Include,
    Picture,
    Bibliography,
    BibResource,
    /// A folder of \graphicspath, which pictures are looked for in.
    Folder,
    /// A package, a class or a style of the project, always without its ending.
    Style(&'static str),
}

/// A name in the TeX.
struct Name {
    kind: Kind,
    /// The folder `\import` has for it, as it is written; empty for any other.
    dir: Range<usize>,
    at: Range<usize>,
}

/// The endings graphicx tries, in its order, for a picture named without one.
const PICTURES: [&str; 8] = ["pdf", "png", "jpg", "mps", "jpeg", "PDF", "PNG", "JPG"];

/// The names in `src`.
fn names(src: &str) -> Vec<Name> {
    let verbatim = scan::verbatim_regions(src);
    let mut out = vec![];
    let named = |kind, at| Name {
        kind,
        dir: 0..0,
        at,
    };
    for (at, _) in src.match_indices('\\') {
        let (word, end) = command(src, at);
        let (kind, list) = match word {
            "input" | "subfile" | "subfileinclude" | "includestandalone" | "lstinputlisting"
            | "verbatiminput" | "VerbatimInput" | "BVerbatimInput" | "LVerbatimInput"
            | "inputminted" => (Kind::Input, false),
            "import" | "subimport" | "includefrom" | "subincludefrom" | "inputfrom"
            | "subinputfrom" => (Kind::Import, false),
            "documentclass" | "LoadClass" => (Kind::Style("cls"), false),
            "usepackage" | "RequirePackage" => (Kind::Style("sty"), true),
            "bibliographystyle" => (Kind::Style("bst"), false),
            "include" => (Kind::Include, false),
            "includeonly" => (Kind::Include, true),
            "includegraphics" | "adjincludegraphics" | "includepdf" | "includesvg" => {
                (Kind::Picture, false)
            }
            "bibliography" => (Kind::Bibliography, true),
            "addbibresource" => (Kind::BibResource, false),
            "graphicspath" => (Kind::Folder, false),
            _ => continue,
        };
        if !live(src, at, &verbatim) {
            continue;
        }
        let mut open = skip(src, end + usize::from(src[end..].starts_with('*')));
        let mut opts = None;
        while src[open..].starts_with('[')
            && let Some(close) = scan::opts_close(src, open)
        {
            opts = Some(open + 1..close);
            open = skip(src, close + 1);
        }
        let group = |open: usize| {
            let close = src[open..]
                .starts_with('{')
                .then(|| scan::group_close(src, open));
            close.flatten()
        };
        let Some(mut close) = group(open) else {
            if word == "input" {
                out.push(bare(src, open));
            }
            continue;
        };
        // (the language comes first, or the folder)
        let mut dir = 0..0;
        if word == "inputminted" || kind == Kind::Import {
            let next = skip(src, close + 1);
            let Some(end) = group(next) else {
                continue;
            };
            if kind == Kind::Import {
                dir = open + 1..close;
            }
            (open, close) = (next, end);
        }
        if word == "documentclass" && &src[open + 1..close] == "subfiles" {
            out.extend(opts.map(|at| named(Kind::Main, at)));
            continue;
        }
        if kind == Kind::Folder {
            let mut i = skip(src, open + 1);
            while i < close
                && src[i..].starts_with('{')
                && let Some(end) = scan::group_close(src, i)
            {
                out.push(named(kind, i + 1..end));
                i = skip(src, end + 1);
            }
            continue;
        }
        let mut from = open + 1;
        for part in src[open + 1..close].split(|c| list && c == ',') {
            let start = from + part.len() - part.trim_start().len();
            let mut range = start..start + part.trim().len();
            let quoted = part.trim();
            if quoted.len() > 1 && quoted.starts_with('"') && quoted.ends_with('"') {
                range = range.start + 1..range.end - 1;
            }
            if !range.is_empty() {
                let (dir, at) = (dir.clone(), range);
                out.push(Name { kind, dir, at });
            }
            from += part.len() + 1;
        }
    }
    out
}

/// The name that `\input` without braces reads at `at`.
fn bare(src: &str, at: usize) -> Name {
    let rest = &src[at..];
    let quoted = rest.strip_prefix('"').and_then(|r| r.find('"'));
    let (kind, at) = match quoted {
        Some(len) => (Kind::Input, at + 1..at + 1 + len),
        None => {
            let ends = |c: char| c.is_whitespace() || ['{', '}', '%'].contains(&c);
            let len = rest.find(ends).unwrap_or(rest.len());
            (Kind::Bare, at..at + len)
        }
    };
    Name {
        kind,
        dir: 0..0,
        at,
    }
}

/// Whether TeX reads `name` as it stands.
fn plain(name: &str) -> bool {
    !name.contains(['\\', '#', '$', '%', '{', '}', '~', '&', '^'])
}

/// `name` from the folder `dir`, as a path in the project; none outside it.
fn from(dir: &str, name: &str) -> Option<String> {
    if name.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = vec![];
    for p in dir.split('/').chain(name.split('/')) {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

/// `path` as the folder `dir` names it.
fn relative(dir: &str, path: &str) -> String {
    let split = |s: &str| -> Vec<String> {
        s.split('/')
            .filter(|p| !p.is_empty())
            .map(String::from)
            .collect()
    };
    let (dir, path) = (split(dir), split(path));
    let same = dir.iter().zip(&path).take_while(|(a, b)| a == b).count();
    let up = std::iter::repeat_n("..".to_string(), dir.len() - same);
    up.chain(path[same..].iter().cloned())
        .collect::<Vec<_>>()
        .join("/")
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// What comes after `folder` in `path`, when it is the same or in it.
/// shortcut: on macOS and Windows names that differ in their capitals only are one file, as most
/// disks there have it; ask the disk if a project on one that tells them apart goes wrong
fn within<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let head = path.get(..folder.len())?;
    let same = if cfg!(any(target_os = "macos", windows)) {
        head.eq_ignore_ascii_case(folder)
    } else {
        head == folder
    };
    let rest = &path[folder.len()..];
    (same && (rest.is_empty() || rest.starts_with('/'))).then_some(rest)
}

/// Where `path` is after `moves` (from, to), each of a file or a folder with all in it.
pub fn moved(moves: &[(String, String)], path: &str) -> String {
    moves
        .iter()
        .find_map(|(from, to)| Some(format!("{to}{}", within(path, from)?)))
        .unwrap_or_else(|| path.to_string())
}

/// The folder LaTeX runs a document in, and those it looks for pictures in, as they are written.
#[derive(Clone, PartialEq)]
struct Setting {
    dir: String,
    pictures: Vec<String>,
}

/// The file `name` means in `setting`, and which of the picture folders it was found through.
fn find(
    kind: Kind,
    name: &str,
    setting: &Setting,
    is_file: &dyn Fn(&str) -> bool,
) -> Option<(String, Option<usize>)> {
    let with = |ext: &str| format!("{name}.{ext}");
    let tries = match kind {
        Kind::Input | Kind::Bare | Kind::Main | Kind::Import => {
            vec![with("tex"), name.to_string()]
        }
        Kind::Include => vec![with("tex")],
        Kind::Bibliography => vec![with("bib"), name.to_string()],
        Kind::BibResource => vec![name.to_string(), with("bib")],
        Kind::Picture => std::iter::once(name.to_string())
            .chain(PICTURES.map(with))
            .collect(),
        Kind::Style(ending) => vec![with(ending)],
        Kind::Folder => return None,
    };
    let folders = setting.pictures.iter().enumerate();
    let folders: Vec<_> = std::iter::once((None, String::new()))
        .chain(folders.map(|(i, f)| (Some(i), f.clone())))
        .take(if kind == Kind::Picture { usize::MAX } else { 1 })
        .collect();
    tries.iter().find_map(|t| {
        folders.iter().find_map(|(i, folder)| {
            let path = from(&setting.dir, &format!("{folder}{t}"))?;
            is_file(&path).then_some((path, *i))
        })
    })
}

/// What moves do to one name.
#[derive(Clone, PartialEq, Debug)]
enum Outcome {
    Same,
    To(String),
    /// No name was found that means the file for certain.
    Unsure,
}

/// The folder `name` of \graphicspath after `moves`, the document in `before` gone to `after`.
fn folder(name: &str, before: &str, after: &str, moves: &[(String, String)]) -> Outcome {
    let Some(path) = from(before, name) else {
        return Outcome::Same;
    };
    let to = moved(moves, &path);
    if to == path && before == after {
        return Outcome::Same;
    }
    let new = format!("{}/", relative(after, &to));
    match new.as_str() {
        "/" => Outcome::To("./".into()),
        n if n.trim_end_matches('/') == name.trim_end_matches('/') => Outcome::Same,
        n if plain(n) => Outcome::To(n.into()),
        _ => Outcome::Unsure,
    }
}

/// The name that means `to` in `after`, where `name` meant it before: as it was written, without
/// its ending or through the same picture folder, if that finds the file.
fn renamed(
    kind: Kind,
    name: &str,
    to: &str,
    through: Option<usize>,
    after: &Setting,
    is_file: &dyn Fn(&str) -> bool,
) -> Outcome {
    let means = |n: &str| find(kind, n, after, is_file).is_some_and(|f| f.0 == to);
    if means(name) {
        return Outcome::Same;
    }
    let folder = through.and_then(|i| from(&after.dir, &after.pictures[i]));
    let folder = folder.filter(|f| within(to, f).is_some());
    let dirs = folder.iter().chain(std::iter::once(&after.dir));
    let ending = to.rsplit_once('.').map_or("", |(_, e)| e);
    let ends = |n: &str| {
        n.to_lowercase()
            .ends_with(&format!(".{}", ending.to_lowercase()))
    };
    for dir in dirs {
        let mut full = relative(dir, to);
        if name.starts_with("./") && !full.starts_with("..") {
            full = format!("./{full}");
        }
        let short = full
            .strip_suffix(&format!(".{ending}"))
            .filter(|_| !ends(name));
        for new in short.into_iter().chain([full.as_str()]) {
            let ends = kind == Kind::Bare && new.contains(' ');
            if plain(new) && !new.contains([',', '"']) && !ends && means(new) {
                return Outcome::To(new.to_string());
            }
        }
    }
    Outcome::Unsure
}

/// The name of a file without its folder and its ending.
fn stem(path: &str) -> &str {
    let base = path.rsplit('/').next().unwrap_or(path);
    base.rsplit_once('.').map_or(base, |(stem, _)| stem)
}

/// Whether a name made by a macro has the name of `from` in it.
fn mentions(name: &str, from: &str) -> bool {
    !stem(from).is_empty() && name.contains(stem(from))
}

/// How often `text` has the name of `from` outside of `names`: a command that is not known here may
/// read it (`\addplot table {data.csv}`).
fn elsewhere(text: &str, names: &[Name], from: &str) -> usize {
    let base = from.rsplit('/').next().unwrap_or(from);
    // (a folder's, or a word of the text)
    let base = match base.contains('.') {
        true => base.to_string(),
        false => format!("{base}/"),
    };
    let part = |c: char| c.is_alphanumeric() || ['-', '_', '.'].contains(&c);
    let found = text.match_indices(&base).filter(|(at, _)| {
        let rest = &text[at + base.len()..];
        !names
            .iter()
            .any(|n| n.dir.contains(at) || n.at.contains(at))
            && !text[..*at].ends_with(part)
            && (base.ends_with('/') || !rest.starts_with(part))
            && live(text, *at, &scan::verbatim_regions(text))
    });
    found.count()
}

/// What a move does to the names in a project.
#[derive(Default)]
pub struct Plan {
    /// Each file with names to change, under the path it had, and how many.
    pub revisions: Vec<Revision>,
    /// Names that may mean what moved, but not for certain: they stay as they are.
    pub unsure: usize,
    /// Files that may name what moved but cannot be written here.
    pub unread: Vec<String>,
}

/// The changes that keep `files` (their paths and text) naming the same files after `moves`.
/// `main_for` tells the document of a file that none brings in.
pub fn follow(
    files: &[(String, String)],
    moves: &[(String, String)],
    main_for: &dyn Fn(&str) -> String,
    is_file: &dyn Fn(&str) -> bool,
) -> Plan {
    // what is where after the moves
    let is_file_after = |path: &str| {
        let came = moves
            .iter()
            .find_map(|(from, to)| Some(format!("{from}{}", within(path, to)?)));
        match came {
            Some(from) if is_file(&from) => true,
            _ => is_file(path) && !moves.iter().any(|(from, _)| within(path, from).is_some()),
        }
    };
    let text_of = |path: &str| files.iter().find(|f| f.0 == path).map(|f| f.1.as_str());
    let named: Vec<Vec<_>> = files.iter().map(|(_, text)| names(text)).collect();
    let imports = files.iter().zip(&named).flat_map(|((_, text), names)| {
        let names = names.iter().filter(|n| n.kind == Kind::Import);
        names.map(|n| format!("{}{}", &text[n.dir.clone()], &text[n.at.clone()]))
    });
    let imports: Vec<String> = imports.collect();
    let imported = |path: &str| {
        imports.iter().any(|name| {
            let name = name.trim_start_matches(['.', '/']);
            let file = path.strip_suffix(name.strip_suffix(".tex").map_or(".tex", |_| ""));
            let folder = file.and_then(|f| f.strip_suffix(name));
            folder.is_some_and(|f| f.is_empty() || f.ends_with('/'))
        })
    };

    // each document, with the files it brings in and its setting before and after
    let document = |main: &str| {
        let dir = parent(main).to_string();
        let mut setting = Setting {
            dir,
            pictures: vec![],
        };
        let (mut read, mut next) = (HashSet::new(), vec![main.to_string()]);
        while let Some(path) = next.pop() {
            let Some(i) = files.iter().position(|f| f.0 == path) else {
                continue;
            };
            if !read.insert(path) {
                continue;
            }
            for Name { kind, at, .. } in &named[i] {
                let name = &files[i].1[at.clone()];
                match kind {
                    Kind::Folder => setting.pictures.push(name.to_string()),
                    Kind::Input | Kind::Bare | Kind::Include => {
                        next.extend(find(*kind, name, &setting, is_file).map(|f| f.0))
                    }
                    _ => {}
                }
            }
        }
        let after = Setting {
            dir: parent(&moved(moves, main)).to_string(),
            pictures: vec![],
        };
        let pictures = setting.pictures.iter();
        let after = Setting {
            pictures: pictures
                .map(|f| match folder(f, &setting.dir, &after.dir, moves) {
                    Outcome::To(new) => new,
                    _ => f.clone(),
                })
                .collect(),
            ..after
        };
        (read, (setting, after))
    };
    let mains = files.iter().filter(|(_, text)| has_documentclass(text));
    let documents: Vec<_> = mains.map(|(path, _)| document(path)).collect();

    let mut plan = Plan::default();
    for (i, (path, text)) in files.iter().enumerate() {
        let mut settings: Vec<_> = documents
            .iter()
            .filter(|d| d.0.contains(path))
            .map(|d| d.1.clone())
            .collect();
        if settings.is_empty() {
            let main = main_for(path);
            let main = if text_of(&main).is_some() {
                &main
            } else {
                path
            };
            settings.push(document(main).1);
        }
        // (what it names is looked for from a folder that is not certain)
        if imported(path) {
            settings.clear();
        }
        let own = |path: &str| Setting {
            dir: parent(path).to_string(),
            pictures: vec![],
        };
        let own = [(own(path), own(&moved(moves, path)))];
        let any = |is: &dyn Fn(&str) -> bool| usize::from(moves.iter().any(|(from, _)| is(from)));
        for (from, _) in moves {
            plan.unsure += elsewhere(text, &named[i], from);
        }
        let mut edits: Vec<(Range<usize>, String)> = vec![];
        for Name { kind, dir, at } in &named[i] {
            let (folders, file) = (&text[dir.clone()], &text[at.clone()]);
            let name = &format!("{folders}{file}");
            if !plain(name) {
                plan.unsure += any(&|from| mentions(name, from));
                continue;
            }
            let settings = match kind {
                Kind::Main => &own[..],
                _ => &settings,
            };
            // the same in every document the file is part of, but where it means no file at all
            let mut outcomes: Vec<Outcome> = settings
                .iter()
                .filter_map(|(before, after)| {
                    if *kind == Kind::Folder {
                        return Some(folder(name, &before.dir, &after.dir, moves));
                    }
                    let (file, through) = find(*kind, name, before, is_file)?;
                    let to = moved(moves, &file);
                    Some(renamed(*kind, name, &to, through, after, &is_file_after))
                })
                .collect();
            outcomes.dedup();
            match &outcomes[..] {
                // (in a folder that only LaTeX knows of)
                [] if !matches!(kind, Kind::Style(_)) => {
                    plan.unsure += any(&|from| stem(from) == stem(name));
                }
                [] | [Outcome::Same] => {}
                [Outcome::To(new)] => {
                    let folder = || new.strip_suffix(file).filter(|f| f.ends_with('/'));
                    if let Some(file) = new.strip_prefix(folders) {
                        edits.push((at.clone(), file.to_string()));
                    } else if let Some(folder) = folder() {
                        edits.push((dir.clone(), folder.to_string()));
                    } else {
                        plan.unsure += 1;
                    }
                }
                _ => plan.unsure += 1,
            }
        }
        if edits.is_empty() {
            continue;
        }
        let mut after = text.clone();
        for (range, name) in edits.iter().rev() {
            after.replace_range(range.clone(), name);
        }
        plan.revisions.push(Revision {
            path: path.clone(),
            before: text.clone(),
            after,
            count: edits.len(),
        });
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::{Plan, follow, from, relative};
    use std::collections::HashSet;

    /// The files of a thesis: each path, with its text where TeX reads it.
    fn plan(files: &[(&str, &str)], moves: &[(&str, &str)]) -> Plan {
        let own = |(a, b): &(&str, &str)| (a.to_string(), b.to_string());
        let all: HashSet<String> = files.iter().map(|f| f.0.to_string()).collect();
        let tex: Vec<_> = files
            .iter()
            .filter(|f| f.0.ends_with(".tex"))
            .map(own)
            .collect();
        let moves: Vec<_> = moves.iter().map(own).collect();
        follow(&tex, &moves, &|_| "main.tex".into(), &|p| all.contains(p))
    }

    /// Each changed file with its new text.
    fn after(files: &[(&str, &str)], moves: &[(&str, &str)]) -> Vec<(String, String)> {
        let plan = plan(files, moves);
        assert_eq!(plan.unsure, 0);
        plan.revisions
            .into_iter()
            .map(|r| (r.path, r.after))
            .collect()
    }

    const DOC: &str = "\\documentclass{report}\n";

    #[test]
    fn a_moved_chapter_is_named_where_it_went() {
        let main = format!(
            "{DOC}\\includeonly{{intro, chapters/theory}}\n\\include{{intro}}\n\\input{{./chapters/theory.tex}}\n"
        );
        let files = [
            ("main.tex", main.as_str()),
            ("intro.tex", "\\input{chapters/theory}"),
            ("chapters/theory.tex", ""),
        ];
        let want = main
            .replace("{intro", "{parts/start")
            .replace("intro}", "parts/start}");
        assert_eq!(
            after(&files, &[("intro.tex", "parts/start.tex")]),
            [("main.tex".to_string(), want)]
        );
        // the folder, in both files: with and without the ending, and the ./ as they were
        let got = after(&files, &[("chapters", "text/body")]);
        assert_eq!(got[0].1, main.replace("chapters/", "text/body/"));
        assert_eq!(
            got[1],
            ("intro.tex".into(), "\\input{text/body/theory}".into())
        );
        // back again: to the letter
        let new = [
            ("main.tex", got[0].1.as_str()),
            ("intro.tex", got[1].1.as_str()),
            ("text/body/theory.tex", ""),
        ];
        let back = after(&new, &[("text/body", "chapters")]);
        assert_eq!(back[0].1, main);
        assert_eq!(back[1].1, "\\input{chapters/theory}");
    }

    #[test]
    fn what_tex_does_not_read_stays() {
        let main = format!(
            "{DOC}% \\input{{intro}}\n\\begin{{verbatim}}\n\\input{{intro}}\n\\end{{verbatim}}\n\\verb|\\input{{intro}}| \\input{{other}} \\\\input{{intro}}\n\\input{{intro}} % \\input{{intro}}\n"
        );
        let files = [
            ("main.tex", main.as_str()),
            ("intro.tex", ""),
            ("other.tex", ""),
        ];
        let got = after(&files, &[("intro.tex", "start.tex")]);
        let want = main.replace("\n\\input{intro} %", "\n\\input{start} %");
        assert_eq!(got, [("main.tex".to_string(), want)]);
    }

    #[test]
    fn pictures_are_found_through_graphicspath() {
        let main = format!(
            "{DOC}\\graphicspath{{{{figures/}}{{photos/}}}}\n\\include{{one}}\n\\includegraphics[width=2cm]{{rod}}\n"
        );
        let one = "\\includegraphics{plots/cooling.pdf}\\includegraphics*{lab}";
        let files = [
            ("main.tex", main.as_str()),
            ("one.tex", one),
            ("figures/rod.pdf", ""),
            ("figures/rod.png", ""),
            ("figures/plots/cooling.pdf", ""),
            ("photos/lab.jpg", ""),
        ];
        // within the folder: still through it, and without the ending
        let got = after(&files, &[("figures/rod.pdf", "figures/plots/bar.pdf")]);
        assert_eq!(
            got,
            [("main.tex".to_string(), main.replace("{rod}", "{plots/bar}"))]
        );
        // the .png beside it is not the one TeX takes
        assert!(after(&files, &[("figures/rod.png", "figures/x.png")]).is_empty());
        // out of the folder: from the document's
        let got = after(&files, &[("photos/lab.jpg", "lab/room.jpg")]);
        assert_eq!(got[0].1, one.replace("{lab}", "{lab/room}"));
        // the folder itself: its name there changes, the pictures' do not
        let got = after(&files, &[("figures", "images")]);
        assert_eq!(
            got,
            [("main.tex".to_string(), main.replace("figures/", "images/"))]
        );
        // two alike where it goes: the ending says which
        let files = [
            ("main.tex", "\\documentclass{article}\\includegraphics{rod}"),
            ("rod.png", ""),
            ("new/rod.pdf", ""),
        ];
        let got = after(&files, &[("rod.png", "new/rod.png")]);
        assert!(
            got[0].1.ends_with("\\includegraphics{new/rod.png}"),
            "{}",
            got[0].1
        );
    }

    #[test]
    fn bibliographies_are_followed() {
        let main = format!(
            "{DOC}\\bibliography{{refs, more}}\n\\addbibresource[location=local]{{refs.bib}}\n"
        );
        let files = [
            ("main.tex", main.as_str()),
            ("refs.bib", ""),
            ("more.bib", ""),
        ];
        let got = after(&files, &[("refs.bib", "bib/all refs.bib")]);
        let want = main
            .replace("{refs,", "{bib/all refs,")
            .replace("{refs.bib}", "{bib/all refs.bib}");
        assert_eq!(got[0].1, want);
    }

    #[test]
    fn a_document_that_moves_names_its_files_from_there() {
        let main = format!("{DOC}\\input{{parts/a}}\n\\includegraphics{{rod}}\n");
        let files = [
            ("main.tex", main.as_str()),
            ("parts/a.tex", "\\includegraphics{rod.png}"),
            ("rod.png", ""),
        ];
        let got = after(&files, &[("main.tex", "paper/main.tex")]);
        assert_eq!(
            got[0].1,
            format!("{DOC}\\input{{../parts/a}}\n\\includegraphics{{../rod}}\n")
        );
        assert_eq!(got[1].1, "\\includegraphics{../rod.png}");
        // with all it names: nothing to change
        let files = [
            ("p/main.tex", main.as_str()),
            ("p/parts/a.tex", "\\includegraphics{rod.png}"),
            ("p/rod.png", ""),
        ];
        assert!(after(&files, &[("p", "q")]).is_empty());
    }

    /// Whatever command names the file that moves, the name follows or is counted as one to look at;
    /// of another file's move nothing is said.
    #[test]
    fn a_rename_says_what_it_cannot_follow() {
        // the TeX, the file that moves in it, where to, and the TeX that follows it
        let cases = [
            ("\\input{intro}", "intro.tex", "start.tex", "\\input{start}"),
            (
                "\\input intro\n",
                "intro.tex",
                "start.tex",
                "\\input start\n",
            ),
            (
                "\\input intro.tex\n",
                "intro.tex",
                "start.tex",
                "\\input start.tex\n",
            ),
            (
                "\\lstinputlisting[language=Python]{code.py}",
                "code.py",
                "run.py",
                "\\lstinputlisting[language=Python]{run.py}",
            ),
            (
                "\\verbatiminput{code.py}",
                "code.py",
                "run.py",
                "\\verbatiminput{run.py}",
            ),
            (
                "\\includepdf[pages=-]{plan.pdf}",
                "plan.pdf",
                "map.pdf",
                "\\includepdf[pages=-]{map.pdf}",
            ),
            (
                "\\import{parts/}{one}",
                "parts/one.tex",
                "parts/two.tex",
                "\\import{parts/}{two}",
            ),
            (
                "\\documentclass[main.tex]{subfiles}",
                "main.tex",
                "thesis.tex",
                "\\documentclass[thesis.tex]{subfiles}",
            ),
        ];
        let mut missed = vec![];
        for (tex, old, new, followed) in cases {
            let files = [
                ("chapter.tex", tex),
                ("main.tex", DOC),
                ("intro.tex", ""),
                ("parts/one.tex", ""),
                ("code.py", ""),
                ("plan.pdf", ""),
                ("other.tex", ""),
            ];
            let other = plan(&files, &[("other.tex", "another.tex")]);
            assert_eq!((other.revisions.len(), other.unsure), (0, 0), "{tex}");
            let got = plan(&files, &[(old, new)]);
            match &got.revisions[..] {
                [r] => assert_eq!(r.after, followed),
                _ if got.unsure == 1 => {}
                _ => missed.push(tex),
            }
        }
        assert!(missed.is_empty(), "without a word: {missed:?}");
    }

    #[test]
    fn other_commands_that_name_a_file_are_followed() {
        for (tex, old, new, want) in [
            // (the folder that moves, and a name that braces alone could hold)
            (
                "\\import{parts/}{one}",
                "parts",
                "text",
                Some("\\import{text/}{one}"),
            ),
            ("\\import{parts/}{one}", "parts/one.tex", "one.tex", None),
            ("\\input intro", "intro.tex", "the intro.tex", None),
            (
                "\\input \"intro\"",
                "intro.tex",
                "the intro.tex",
                Some("\\input \"the intro\""),
            ),
            (
                "\\inputminted{python}{code.py}",
                "code.py",
                "run.py",
                Some("\\inputminted{python}{run.py}"),
            ),
            (
                "\\usepackage{mine, amsmath}",
                "mine.sty",
                "ours.sty",
                Some("\\usepackage{ours, amsmath}"),
            ),
            // no command known here, but the file's name
            ("\\addplot table {data/a.csv};", "data/a.csv", "b.csv", None),
            ("\\addplot table {data/a.csv};", "data", "numbers", None),
        ] {
            let main = format!("{DOC}{tex}");
            let files = [
                ("main.tex", main.as_str()),
                ("intro.tex", ""),
                ("parts/one.tex", ""),
                ("code.py", ""),
                ("mine.sty", ""),
                ("data/a.csv", ""),
            ];
            let got = plan(&files, &[(old, new)]);
            let now = got.revisions.first().map(|r| &r.after[DOC.len()..]);
            let unsure = usize::from(want.is_none());
            assert_eq!((now, got.unsure), (want, unsure), "{tex}, {old} to {new}");
        }
        // what an imported file names is looked for from its own folder first
        let files = [
            ("main.tex", "\\documentclass{book}\\import{parts/}{one}"),
            ("parts/one.tex", "\\input{two}"),
            ("parts/two.tex", ""),
            ("two.tex", ""),
        ];
        for moves in [
            ("parts/two.tex", "parts/three.tex"),
            ("two.tex", "three.tex"),
        ] {
            let got = plan(&files, &[moves]);
            assert_eq!((got.revisions.len(), got.unsure), (0, 1), "{moves:?}");
        }
        // a subfile names its document from its own folder, wherever that goes
        let files = [
            ("main.tex", "\\documentclass{book}\\subfile{ch/one}"),
            ("ch/one.tex", "\\documentclass[../main]{subfiles}"),
        ];
        let got = after(&files, &[("ch/one.tex", "ch/a/one.tex")]);
        assert_eq!(got[1].1, "\\documentclass[../../main]{subfiles}");
        // a word of the text, and a package of LaTeX's own
        let files = [
            (
                "main.tex",
                "\\documentclass{article}\\usepackage{color} See intro.",
            ),
            ("intro.tex", ""),
            ("color.tex", ""),
        ];
        for moves in [("intro.tex", "start.tex"), ("color.tex", "hue.tex")] {
            let got = plan(&files, &[moves]);
            assert_eq!((got.revisions.len(), got.unsure), (0, 0), "{moves:?}");
        }
    }

    #[test]
    fn what_is_not_certain_stays_and_is_counted() {
        let main = format!(
            "{DOC}\\newcommand{{\\fig}}[1]{{\\includegraphics{{figures/#1}}}}\n\\input{{\\jobname-rod}}\n\\input{{gone}}\n\\fig{{rod}}\n"
        );
        let files = [("main.tex", main.as_str()), ("figures/rod.png", "")];
        let got = plan(&files, &[("figures/rod.png", "rod.png")]);
        assert_eq!(
            (got.revisions.len(), got.unsure),
            (0, 1),
            "the one with its name in it"
        );
        let got = plan(&files, &[("figures", "images")]);
        assert_eq!((got.revisions.len(), got.unsure), (0, 1), "the macro's");
        // a name TeX cannot read as it stands
        let files = [("main.tex", "\\documentclass{a}\\input{a}"), ("a.tex", "")];
        let got = plan(&files, &[("a.tex", "50% done.tex")]);
        assert_eq!((got.revisions.len(), got.unsure), (0, 1));
        // two documents in different folders bring it in: each has its own name for it, and the
        // file's own names mean something in one of them only
        let files = [
            ("a/main.tex", "\\documentclass{a}\\input{../shared}"),
            ("b/x/main.tex", "\\documentclass{a}\\input{../../shared}"),
            ("shared.tex", "\\input{note}"),
            ("a/note.tex", ""),
            ("b/x/note.tex", ""),
        ];
        let got = plan(&files, &[("shared.tex", "a/shared.tex")]);
        let texts: Vec<_> = got.revisions.iter().map(|r| r.after.as_str()).collect();
        assert_eq!(
            texts,
            [
                "\\documentclass{a}\\input{shared}",
                "\\documentclass{a}\\input{../../a/shared}"
            ]
        );
        let got = plan(&files, &[("a/note.tex", "a/remark.tex")]);
        assert_eq!((got.revisions.len(), got.unsure), (0, 1));
    }

    #[test]
    fn paths_go_up_and_down() {
        assert_eq!(from("a/b", "../c/./d.tex").as_deref(), Some("a/c/d.tex"));
        assert_eq!(from("a", "../../d.tex"), None);
        assert_eq!(from("", "/etc/x"), None);
        assert_eq!(relative("a/b", "a/c/d.tex"), "../c/d.tex");
        assert_eq!(relative("", "a/d.tex"), "a/d.tex");
    }
}
