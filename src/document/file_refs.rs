// The files a project's TeX names (\input, \includegraphics, \bibliography…), and what the names
// become when files move. A name is changed only when it is certain which file it means, before
// and after: one in a comment, in verbatim text or made by a macro stays as it is.
use super::academic::{Revision, command, live, skip};
use super::main_file::has_documentclass;
use super::scan;
use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;

/// How a command looks for the file it names.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Input,
    Include,
    Picture,
    Bibliography,
    BibResource,
    /// A folder of \graphicspath, which pictures are looked for in.
    Folder,
}

/// The endings graphicx tries, in its order, for a picture named without one.
const PICTURES: [&str; 8] = ["pdf", "png", "jpg", "mps", "jpeg", "PDF", "PNG", "JPG"];

/// The names in `src`: how each is looked for, and where it stands.
fn names(src: &str) -> Vec<(Kind, Range<usize>)> {
    let verbatim = scan::verbatim_regions(src);
    let mut out = vec![];
    for (at, _) in src.match_indices('\\') {
        let (word, end) = command(src, at);
        let (kind, list) = match word {
            "input" | "subfile" => (Kind::Input, false),
            "include" => (Kind::Include, false),
            "includeonly" => (Kind::Include, true),
            "includegraphics" | "adjincludegraphics" => (Kind::Picture, false),
            "bibliography" => (Kind::Bibliography, true),
            "addbibresource" => (Kind::BibResource, false),
            "graphicspath" => (Kind::Folder, false),
            _ => continue,
        };
        if !live(src, at, &verbatim) {
            continue;
        }
        let mut open = skip(src, end + usize::from(src[end..].starts_with('*')));
        while src[open..].starts_with('[')
            && let Some(close) = scan::opts_close(src, open)
        {
            open = skip(src, close + 1);
        }
        let Some(close) = Some(open)
            .filter(|&o| src[o..].starts_with('{'))
            .and_then(|o| scan::group_close(src, o))
        else {
            continue;
        };
        if kind == Kind::Folder {
            let mut i = skip(src, open + 1);
            while i < close
                && src[i..].starts_with('{')
                && let Some(end) = scan::group_close(src, i)
            {
                out.push((kind, i + 1..end));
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
                out.push((kind, range));
            }
            from += part.len() + 1;
        }
    }
    out
}

/// A filesystem path written as an absolute graphicx filename on this platform.
pub(crate) fn absolute_picture_path(path: &Path) -> Result<String, String> {
    if !path.is_absolute() {
        return Err("The picture path is not absolute".into());
    }
    let path = path
        .to_str()
        .ok_or("The picture path is not valid Unicode")?;
    #[cfg(windows)]
    let path = {
        let path = if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else {
            path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
        };
        path.replace('\\', "/")
    };
    #[cfg(not(windows))]
    let path = path.to_owned();
    if path.contains(['%', '#', '{', '}', '\\', '\n', '\r', '"']) || path.contains("^^") {
        return Err("LaTeX cannot use this absolute picture path. Avoid % # { } \\, quotes, line breaks and ^^ in the folder name".into());
    }
    Ok(path)
}

/// Resolve only absolute filenames within this project. Never rewrite a path
/// into a neighbouring project or one containing a traversal component.
fn absolute_picture_move(
    root: &Path,
    name: &str,
    moves: &[(String, String)],
    is_file: &dyn Fn(&str) -> bool,
) -> Outcome {
    let Ok(base) = absolute_picture_path(root) else {
        return Outcome::Unsure;
    };
    let Some(rel) = within(name, base.trim_end_matches('/')).and_then(|r| r.strip_prefix('/'))
    else {
        return Outcome::Same;
    };
    if rel.split('/').any(|p| matches!(p, "" | "." | "..")) {
        return Outcome::Unsure;
    }
    let to = moved(moves, rel);
    if to == rel {
        return Outcome::Same;
    }
    if !is_file(rel) || !plain(&to) {
        return Outcome::Unsure;
    }
    absolute_picture_path(&root.join(to)).map_or(Outcome::Unsure, Outcome::To)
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
        Kind::Input => vec![with("tex"), name.to_string()],
        Kind::Include => vec![with("tex")],
        Kind::Bibliography => vec![with("bib"), name.to_string()],
        Kind::BibResource => vec![name.to_string(), with("bib")],
        Kind::Picture => std::iter::once(name.to_string())
            .chain(PICTURES.map(with))
            .collect(),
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
            if plain(new) && !new.contains([',', '"']) && means(new) {
                return Outcome::To(new.to_string());
            }
        }
    }
    Outcome::Unsure
}

/// Whether a name made by a macro has the name of `from` in it.
fn mentions(name: &str, from: &str) -> bool {
    let base = from.rsplit('/').next().unwrap_or(from);
    let stem = base.rsplit_once('.').map_or(base, |(stem, _)| stem);
    !stem.is_empty() && name.contains(stem)
}

/// What a move does to the names in a project.
#[derive(Default)]
pub struct Plan {
    /// Each file with names to change, under the path it had, and how many.
    pub revisions: Vec<Revision>,
    /// Names that may mean what moved, but not for certain: they stay as they are.
    pub unsure: usize,
}

/// The changes that keep `files` (their paths and text) naming the same files after `moves`.
/// `main_for` tells the document of a file that none brings in.
pub fn follow(
    root: &Path,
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
            for (kind, range) in &named[i] {
                let name = &files[i].1[range.clone()];
                match kind {
                    Kind::Folder => setting.pictures.push(name.to_string()),
                    Kind::Input | Kind::Include => {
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

    let root = root.canonicalize().unwrap_or_else(|_| root.to_owned());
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
        let mut changes = |text: &str, refs: &[(Kind, Range<usize>)]| {
            let mut edits: Vec<(Range<usize>, String)> = vec![];
            for (kind, range) in refs {
                let name = &text[range.clone()];
                if *kind == Kind::Picture && Path::new(name).is_absolute() {
                    match absolute_picture_move(&root, name, moves, is_file) {
                        Outcome::Same => (),
                        Outcome::To(new) => edits.push((range.clone(), new)),
                        Outcome::Unsure => plan.unsure += 1,
                    }
                    continue;
                }
                if !plain(name) {
                    plan.unsure += usize::from(moves.iter().any(|(from, _)| mentions(name, from)));
                    continue;
                }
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
                    [] | [Outcome::Same] => {}
                    [Outcome::To(new)] => edits.push((range.clone(), new.clone())),
                    _ => plan.unsure += 1,
                }
            }
            edits
        };
        let mut edits = changes(text, &named[i]);
        let mut count = edits.len();
        if let Some((region, replacement, pictures)) =
            super::page_object::rename_pictures(text, |picture| {
                let updates = changes(picture, &names(picture));
                let mut next = picture.to_owned();
                for (range, value) in updates.iter().rev() {
                    next.replace_range(range.clone(), value);
                }
                (next, updates.len())
            })
        {
            let before = edits.len();
            edits.retain(|(r, _)| !region.contains(&r.start));
            count -= before - edits.len();
            count += pictures;
            edits.push((region, replacement));
            edits.sort_by_key(|(r, _)| r.start);
        } else if let Some(start) = text.find("% <rtd-page-objects v1>") {
            // An edited hook cannot safely be regenerated. Leave it untouched and warn.
            let end = text[start..]
                .find("% </rtd-page-objects>")
                .map_or(text.len(), |n| start + n);
            edits.retain(|(r, _)| !(start..end).contains(&r.start));
            plan.unsure += count - edits.len();
            count = edits.len();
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
            count,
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
        follow(
            &std::env::temp_dir(),
            &tex,
            &moves,
            &|_| "main.tex".into(),
            &|p| all.contains(p),
        )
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
    fn a_moved_picture_keeps_the_flow_original_and_the_hook_in_step() {
        use super::super::page_object::{Object, change};
        let root = std::env::temp_dir().canonicalize().unwrap();
        let path = |name: &str| super::absolute_picture_path(&root.join(name)).unwrap();
        let picture = format!(r"\includegraphics[width=2cm]{{{}}}", path("pic.png"));
        let src = format!("{DOC}\\begin{{document}}\n{picture}\n\\end{{document}}\n");
        let pos = src.find(&picture).unwrap();
        let o = Object {
            id: 1,
            page: 1,
            points: [0, 0, 1000000, 1000000],
            tips: 0,
            style: Default::default(),
            wrap: true,
            picture: Some(picture.clone()),
        };
        let placed = change(&src, 1, Some(o), Some(pos..pos + picture.len()), false).unwrap();
        let rename = |text: String| {
            follow(
                &root,
                &[("main.tex".into(), text)],
                &[("pic.png".into(), "new photo.png".into())],
                &|_| "main.tex".into(),
                &|p| p == "pic.png",
            )
        };
        let updated = rename(placed.clone());
        assert_eq!(updated.revisions[0].count, 1);
        let after = &updated.revisions[0].after;
        assert!(after.contains(&path("new photo.png")));
        assert_eq!(
            change(after, 1, None, None, true).unwrap(),
            src.replace(&path("pic.png"), &path("new photo.png"))
        );
        let edited = rename(placed.replace("\\centering", "\\raggedright"));
        assert!(edited.revisions.is_empty() && edited.unsure > 0);
    }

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
