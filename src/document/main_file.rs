// Which file of a project is the document LaTeX runs, read from the TeX of its files.
use super::preamble::begin_document;
use super::scan::verbatim_regions;
use std::path::{Path, PathBuf};

/// The project's main file: main.tex, else the first .tex at its top with \documentclass.
pub fn find_main(root: &Path) -> Option<String> {
    if root.join("main.tex").is_file() {
        return Some("main.tex".into());
    }
    let mut names: Vec<String> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".tex"))
        .collect();
    names.sort();
    names.into_iter().find(|n| is_document(&root.join(n)))
}

fn is_document(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|t| has_documentclass(&t))
}

/// Whether `text` has a `\documentclass` at the start of a line or after other commands on it
/// (`\RequirePackage{nag} \documentclass{beamer}`): not one in a comment (a chapter that has its
/// standalone setup commented out), in a sentence or in a command's argument.
pub(super) fn has_documentclass(text: &str) -> bool {
    const NAME: &str = "\\documentclass";
    if !text.contains(NAME) {
        return false;
    }
    let verbatim = verbatim_regions(text);
    text.match_indices(NAME).any(|(i, _)| {
        let line = text[..i].rfind('\n').map_or(0, |n| n + 1);
        let before = text[line..i].trim_start_matches(['\u{feff}', ' ', '\t']);
        let commands = before.starts_with('\\')
            && !before.contains('%')
            && before.matches('{').count() == before.matches('}').count();
        (before.is_empty() || commands)
            && !text[i + NAME.len()..].starts_with(|c: char| c.is_ascii_alphabetic())
            && !verbatim.iter().any(|v| v.contains(&i))
    })
}

/// Whether `text` has a `\begin{document}` that is not in a comment or verbatim.
fn begins_document(text: &str) -> bool {
    let verbatim = verbatim_regions(text);
    let at = begin_document(text);
    at.is_some_and(|i| !verbatim.iter().any(|v| v.contains(&i)))
}

/// The file LaTeX runs to typeset `file`: itself when it is a document, else the main file of
/// its own folder when that brings it in (or the project has none at its top), else the project's.
/// shortcut: matches only `\input{name}`/`\include{name}`; walk the \input tree if that misses
pub fn main_for(root: &Path, file: &str) -> String {
    if is_document(&root.join(file)) {
        return file.to_string();
    }
    if let Some(m) = tex_root(root, file) {
        return m;
    }
    fragment_main(root, file)
}

/// The document a fragment would run through, ignoring any standalone setup of its own.
fn fragment_main(root: &Path, file: &str) -> String {
    let dir = file.rfind('/').map_or("", |i| &file[..=i]);
    let name = &file[dir.len()..];
    let stem = name.strip_suffix(".tex").unwrap_or(name);
    let brings_in = |m: &String| {
        std::fs::read_to_string(root.join(m)).is_ok_and(|t| {
            ["input", "include"].iter().any(|c| {
                [stem, name]
                    .iter()
                    .any(|n| t.contains(&format!("\\{c}{{{n}}}")))
            })
        })
    };
    let top = find_main(root);
    find_main(&root.join(dir))
        .map(|m| format!("{dir}{m}"))
        .filter(|m| top.is_none() || brings_in(m))
        .or(top)
        .unwrap_or_else(|| file.to_string())
}

/// A new .tex file needs a document of its own unless it is already part of one. The
/// fallback in `main_for` alone is not evidence of an inclusion. Check the actual input
/// tree, including nested inputs, against the file just created or renamed.
pub fn new_tex_source(
    root: &Path,
    file: &str,
    read: &dyn Fn(&Path) -> Option<String>,
) -> &'static str {
    const BLANK: &str = "\\documentclass{article}\n\\begin{document}\n\n\\end{document}\n";
    let main = fragment_main(root, file);
    if main == file {
        return BLANK;
    }
    let path = root.join(main);
    let (Some(dir), Some(text)) = (path.parent(), read(&path)) else {
        return "";
    };
    let target = root.join(file);
    let (tree, complete) = super::insert::checked_tex_tree(&path, &text, dir, read, Some(&target));
    let target = target.canonicalize().unwrap_or(target);
    if !complete || tree.iter().any(|(p, _)| *p == target) {
        return "";
    }
    BLANK
}

/// The folder LaTeX runs `file`'s document in: the main file's, which the document's paths
/// (`\\includegraphics`, `\\bibliography`, `\\input`) are relative to, whichever file they are in.
pub fn main_dir(root: &Path, file: &str) -> PathBuf {
    let main = root.join(main_for(root, file));
    main.parent().map_or(root.to_path_buf(), Path::to_path_buf)
}

/// The document a fragment names in its `% !TEX root = ../main.tex` comment (TeXShop, TeXstudio and
/// LaTeX Workshop write it): within the first lines, relative to the fragment's folder, and a
/// document of the project.
fn tex_root(root: &Path, file: &str) -> Option<String> {
    let text = std::fs::read_to_string(root.join(file)).ok()?;
    let value = text.lines().take(20).find_map(|l| {
        let l = l.trim_start_matches('\u{feff}').trim_start();
        let rest = l.strip_prefix('%')?.trim_start().strip_prefix('!')?;
        let (key, value) = rest.split_once('=')?;
        let mut words = key.split_whitespace();
        let (tex, name) = (words.next()?, words.next()?);
        (tex.eq_ignore_ascii_case("tex")
            && name.eq_ignore_ascii_case("root")
            && words.next().is_none())
        .then(|| value.trim().replace('\\', "/"))
    })?;
    let mut parts: Vec<&str> = file.split('/').collect();
    parts.pop();
    for p in value.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    let main = parts.join("/");
    // (the `.tex` may be left out; a file that is no document is not what it belongs to, though
    // its class may be named in a file it \inputs)
    let whole = |m: &String| {
        std::fs::read_to_string(root.join(m))
            .is_ok_and(|t| has_documentclass(&t) || m.ends_with(".tex") && begins_document(&t))
    };
    [format!("{main}.tex"), main]
        .into_iter()
        .find(|m| m != file && whole(m))
}

#[cfg(test)]
mod tests {
    use super::{main_dir, main_for};
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rtd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn incomplete_input_trees_never_add_a_document_inside_a_chapter() {
        let dir = scratch("uncertain-inputs");
        let main = dir.join("main.tex");
        std::fs::write(dir.join("new.tex"), "").unwrap();
        let starter =
            || super::new_tex_source(&dir, "new.tex", &|p| std::fs::read_to_string(p).ok());
        for input in [
            r"\input{\chapterfile}",
            r"\input \chapterfile",
            r"\input{unfinished",
            r"\include{new}",
        ] {
            std::fs::write(&main, format!("\\documentclass{{article}}\n{input}")).unwrap();
            assert_eq!(starter(), "", "{input}");
        }
        std::fs::write(&main, r"\include{missing}").unwrap();
        assert!(starter().contains("\\documentclass"));
        assert_eq!(
            super::new_tex_source(&dir, "missing.tex", &|p| std::fs::read_to_string(p).ok()),
            ""
        );
        let mut inputs = String::new();
        for i in 0..199 {
            std::fs::write(dir.join(format!("p{i}.tex")), "").unwrap();
            inputs.push_str(&format!("\\input{{p{i}}}\n"));
        }
        std::fs::write(&main, &inputs).unwrap();
        assert!(starter().contains("\\documentclass"));
        inputs.push_str("\\input{new}\n");
        std::fs::write(&main, &inputs).unwrap();
        assert_eq!(starter(), "");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_documentclass_in_a_comment_does_not_make_a_document() {
        use super::has_documentclass as has;
        assert!(has("\\documentclass{article}\n\\begin{document}"));
        assert!(has("\u{feff}\\documentclass[12pt]{article}\r\n"));
        assert!(has("% a note\n  \\documentclass{article}"));
        assert!(!has("%\\documentclass[../main]{subfiles}\nText"));
        assert!(!has("% \\documentclass{article}\nText"));
        assert!(!has("The \\documentclass command starts a file."));
        // after another command on its line
        assert!(has("\\RequirePackage{nag} \\documentclass{beamer}"));
        assert!(has("\\PassOptionsToPackage{a}{b}\\documentclass{beamer}"));
        assert!(!has("\\RequirePackage{nag} % \\documentclass{beamer}"));
        assert!(!has("\\texttt{\\documentclass{x}}"));
        assert!(!has("\\verb|\\documentclass{x}|"));
        assert!(!has("\\lstinline|\\documentclass{x}|"));
        assert!(!has("\\Verb|\\documentclass{x}|"));
        assert!(!has("\\path|\\documentclass{x}|"));
        assert!(!has("\\path{\\documentclass{x}}"));
        assert!(!has(
            "\\begin{verbatim}\n\\documentclass{x}\n\\end{verbatim}"
        ));
        assert!(!has("\\begin{luacode}\n\\documentclass{x}\n\\end{luacode}"));
        assert!(has("\\verb|a| \\documentclass{x}"));
        assert!(!has("\\mintinline{tex}|\\documentclass{x}|"));
    }

    #[test]
    fn a_fragment_runs_on_the_document_in_its_folder_else_at_the_top() {
        let r = scratch("main-for");
        let doc = "\\documentclass{article}\n\\begin{document}\n\\input{frag}\n\\end{document}\n";
        std::fs::create_dir_all(r.join("notes")).unwrap();
        std::fs::write(r.join("notes/main.tex"), doc).unwrap();
        std::fs::write(r.join("notes/frag.tex"), "Some words.\n").unwrap();
        assert_eq!(main_for(&r, "notes/frag.tex"), "notes/main.tex");
        assert_eq!(main_for(&r, "notes/main.tex"), "notes/main.tex");
        std::fs::write(r.join("top.tex"), doc).unwrap();
        std::fs::write(r.join("frag.tex"), "Some words.\n").unwrap();
        assert_eq!(
            main_for(&r, "frag.tex"),
            "top.tex",
            "a root-level fragment as before"
        );
        std::fs::create_dir_all(r.join("parts")).unwrap();
        std::fs::write(r.join("parts/frag.tex"), "Some words.\n").unwrap();
        assert_eq!(
            main_for(&r, "parts/frag.tex"),
            "top.tex",
            "no document in its folder"
        );
        std::fs::write(r.join("main.tex"), doc.replace("frag", "parts/frag")).unwrap();
        std::fs::write(r.join("parts/fig.tex"), "\\documentclass{standalone}\n").unwrap();
        assert_eq!(
            main_for(&r, "parts/frag.tex"),
            "main.tex",
            "a standalone figure beside it does not bring it in"
        );
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn a_tex_root_comment_names_the_document_a_fragment_belongs_to() {
        let r = scratch("tex-root");
        let doc =
            "\\documentclass{article}\n\\begin{document}\n\\input{chapters/one}\n\\end{document}\n";
        std::fs::create_dir_all(r.join("chapters")).unwrap();
        std::fs::write(r.join("main.tex"), doc).unwrap();
        std::fs::write(r.join("other.tex"), doc).unwrap();
        let frag = |first: &str| format!("{first}\nSome words.\n");
        let run = |first: &str| {
            std::fs::write(r.join("chapters/one.tex"), frag(first)).unwrap();
            main_for(&r, "chapters/one.tex")
        };
        // the usual spellings, a Windows path and a root in the fragment's own folder
        assert_eq!(run("%!TEX root = ../other.tex"), "other.tex");
        assert_eq!(run("% !TeX root=../other.tex"), "other.tex");
        assert_eq!(run("% !TEX root = ..\\other.tex"), "other.tex");
        std::fs::write(r.join("chapters/book.tex"), doc).unwrap();
        assert_eq!(run("% !TEX root = book.tex"), "chapters/book.tex");
        // the `.tex` left out; and a file that is no document is not one
        assert_eq!(run("% !TEX root = ../other"), "other.tex");
        std::fs::write(
            r.join("thin.tex"),
            "\\input{preamble}\n\\begin{document}\n\\input{chapters/one}\n\\end{document}\n",
        )
        .unwrap();
        assert_eq!(run("% !TEX root = ../thin"), "thin.tex");
        // one that only notes or shows a \begin{document} is no document
        for text in [
            "% \\begin{document}\nWords.\n",
            "\\begin{verbatim}\n\\begin{document}\n\\end{verbatim}\n",
        ] {
            std::fs::write(r.join("notes.tex"), text).unwrap();
            assert_eq!(run("% !TEX root = ../notes"), "main.tex");
        }
        std::fs::write(r.join("refs.bib"), "@book{a}").unwrap();
        std::fs::write(r.join("chapters/two.tex"), "Words.").unwrap();
        assert_eq!(run("% !TEX root = ../refs.bib"), "main.tex");
        assert_eq!(run("% !TEX root = two"), "main.tex");
        // a root that is not there, one outside the project, or another magic comment: as before
        assert_eq!(run("% !TEX root = ../gone.tex"), "main.tex");
        assert_eq!(run("% !TEX root = ../../x.tex"), "main.tex");
        assert_eq!(run("% !TEX program = lualatex"), "main.tex");
        assert_eq!(run("% !TEX root = one.tex"), "main.tex", "not itself");
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn paths_in_a_chapter_start_from_the_main_documents_folder() {
        let r = scratch("main-dir");
        let doc = "\\documentclass{article}\n\\begin{document}\n\\input{ch/one}\n\\end{document}\n";
        std::fs::create_dir_all(r.join("ch")).unwrap();
        std::fs::write(r.join("main.tex"), doc).unwrap();
        std::fs::write(r.join("ch/one.tex"), "Words.\n").unwrap();
        assert_eq!(main_dir(&r, "ch/one.tex"), r);
        assert_eq!(main_dir(&r, "main.tex"), r);
        // a document in a folder of its own is its own base
        std::fs::create_dir_all(r.join("notes")).unwrap();
        std::fs::write(r.join("notes/n.tex"), doc).unwrap();
        assert_eq!(main_dir(&r, "notes/n.tex"), r.join("notes"));
        let _ = std::fs::remove_dir_all(&r);
    }
}
