// Export for Word: the document converted to OpenDocument text (`.odt`, which Word, Pages and
// LibreOffice open) by TeX4ht's `make4ht`, which comes with a TeX distribution. It runs on a copy
// of the project in a folder of its own, so the project is not littered with its working files.
use super::*;
use crate::document::preamble;
use std::ffi::OsStr;
use std::process::Command;

/// How long a conversion may take.
const LIMIT: Duration = Duration::from_secs(300);
/// The most that is copied of a project.
const MOST_BYTES: u64 = 2_000_000_000;
const MOST_FILES: usize = 20_000;

impl Doc {
    /// This file and its text, when it has edits that are not saved.
    pub fn unsaved(&self) -> Option<(String, String)> {
        self.dirty.then(|| (self.path.clone(), self.source.clone()))
    }

    /// Ask where, then convert the document. `open` has the files open in other tabs with edits
    /// not saved yet, and their text.
    pub fn export_word(&mut self, open: Vec<(String, String)>, cx: &mut Context<Self>) {
        if !self.tex {
            return;
        }
        // a chapter is exported with the document it is part of, and the text as it is open
        // here (unsaved edits too) goes into the converted copy
        let main = engine::main_for(&self.root, &self.path);
        let mut texts = open;
        texts.push((self.path.clone(), self.source.clone()));
        let file = self.root.join(&main);
        let stem = file
            .file_stem()
            .map_or("document".into(), |s| s.to_string_lossy().to_string());
        let dir = file.parent().map_or(self.root.clone(), Path::to_path_buf);
        let rx = cx.prompt_for_new_path(&dir, Some(&format!("{stem}.odt")));
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(out))) = rx.await else {
                return;
            };
            let name = out
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().to_string());
            let _ = this.update(cx, |this, cx| {
                this.status = format!("Exporting {name}…");
                cx.notify();
            });
            let result = cx
                .background_executor()
                .spawn(
                    async move { convert("make4ht".as_ref(), LIMIT, &root, &main, &texts, &out) },
                )
                .await;
            let _ = this.update(cx, |this, cx| {
                this.status = match result {
                    Ok(()) => format!("Exported {name}"),
                    Err(e) => format!("Could not export {name}: {e}"),
                };
                cx.notify();
            });
        })
        .detach();
    }
}

/// A folder of its own, gone with this.
struct Work(PathBuf);

impl Work {
    fn new() -> std::io::Result<Self> {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        loop {
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("rtd-odt-{}-{n}", std::process::id()));
            match std::fs::create_dir(&dir) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                made => return made.map(|()| Self(dir)),
            }
        }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `main` of the project `root` converted to `out` (an .odt) by `make4ht`, in no more than
/// `limit`. `texts` are files of the project and their text as it is open, saved or not: the copy
/// has that text, the project's files are not touched.
pub(super) fn convert(
    make4ht: &OsStr,
    limit: Duration,
    root: &Path,
    main: &str,
    texts: &[(String, String)],
    out: &Path,
) -> Result<(), String> {
    let work = Work::new().map_err(|e| e.to_string())?;
    let project = work.0.join("project");
    copy_dir(root, &project, &mut vec![], &mut (MOST_BYTES, MOST_FILES))?;
    for (file, text) in texts {
        // (a file of the project, and no other, has its copy here)
        let plain = |c| matches!(c, std::path::Component::Normal(_));
        if !Path::new(file).components().all(plain) {
            continue;
        }
        let at = project.join(file);
        // (the copy of a read-only file is read-only)
        let _ = std::fs::remove_file(&at);
        if let Some(dir) = at.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(at, text).map_err(|e| e.to_string())?;
    }
    let tex = project.join(main);
    let text = std::fs::read_to_string(&tex).map_err(|e| crate::ui::plain_error(&e))?;
    let dir = tex.parent().ok_or("no folder")?;
    let stem = plain_stem(&tex).map_err(|e| e.to_string())?;
    let made = dir.join(&stem).with_extension("odt");
    // one that came with the project is not this run's
    let _ = std::fs::remove_file(&made);
    let mut cmd = Command::new(make4ht);
    cmd.current_dir(dir)
        .env("PATH", engine::tex_path())
        .args(["-f", "odt"]);
    if needs_lualatex(&text) {
        cmd.arg("-l");
    }
    cmd.arg(format!("{stem}.tex"));
    let log = work.0.join("log");
    let ran = engine::run_bounded(&mut cmd, &log, limit)
        .map_err(|e| format!("make4ht (part of TeX Live) did not start: {e}"))?;
    match ran {
        Some(status) if status.success() && made.is_file() => std::fs::copy(&made, out)
            .map(|_| ())
            .map_err(|e| crate::ui::plain_error(&e)),
        Some(_) => {
            let log = std::fs::read(&log).unwrap_or_default();
            Err(why(&String::from_utf8_lossy(&log)))
        }
        None => Err(format!(
            "it was still going after {} seconds, and was stopped",
            limit.as_secs()
        )),
    }
}

/// `tex` given a name make4ht keeps (letters, digits, `-` and `_`) if it has another, with the
/// files named after it (its .bbl); the name without `.tex`.
fn plain_stem(tex: &Path) -> std::io::Result<String> {
    let stem = tex.file_stem().unwrap_or_default().to_string_lossy();
    let mut plain: String = stem
        .chars()
        .map(|c| match c {
            '-' | '_' => c,
            c if c.is_ascii_alphanumeric() => c,
            _ => '_',
        })
        .collect();
    if plain.starts_with('-') {
        plain.insert(0, '_');
    }
    if plain == stem {
        return Ok(plain);
    }
    let dir = tex.parent().unwrap_or(Path::new("."));
    while dir.join(format!("{plain}.tex")).exists() {
        plain.push('_');
    }
    for e in std::fs::read_dir(dir)?.flatten() {
        let path = e.path();
        if path.file_stem() == tex.file_stem()
            && path.is_file()
            && let Some(ext) = path.extension()
        {
            std::fs::copy(&path, dir.join(&plain).with_extension(ext))?;
        }
    }
    Ok(plain)
}

/// Whether a document only typesets with LuaLaTeX (or XeLaTeX, which it stands in for): it says
/// so, or loads a package or class that needs one.
fn needs_lualatex(text: &str) -> bool {
    const PACKAGES: [&str; 9] = [
        "fontspec",
        "unicode-math",
        "mathspec",
        "polyglossia",
        "luacode",
        "luatexja",
        "xeCJK",
        "xltxtra",
        "ctex",
    ];
    let names_it = text.lines().take(20).any(|l| {
        let l = l.to_ascii_lowercase().replace(' ', "");
        l.trim_start_matches('\u{feff}').starts_with("%!tex")
            && ["=lualatex", "=xelatex"].iter().any(|e| l.contains(e))
    });
    let class = preamble::find_live(text, "\\documentclass").is_some_and(|i| {
        let line = text[i..].split('\n').next().unwrap_or("");
        line.contains("{ctex") || line.contains("{ltj")
    });
    names_it
        || class
        || preamble::find_live(text, "\\directlua").is_some()
        || preamble::packages(text)
            .iter()
            .any(|p| PACKAGES.contains(&p.as_str()))
}

/// What make4ht said went wrong, in its output: `[ERROR]   htlatex: ./main.tex  1  Undefined
/// control sequence.` as "main.tex, line 1: Undefined control sequence."
fn why(log: &str) -> String {
    let lines: Vec<String> = log.lines().map(without_colours).collect();
    let said = lines
        .iter()
        .filter_map(|l| {
            l.strip_prefix("[ERROR]")
                .or_else(|| l.strip_prefix("[FATAL]"))
        })
        .map(|l| l.trim().split_once(": ").map_or(l, |(_, m)| m).trim())
        .find(|m| !m.starts_with("Compilation errors") && !m.starts_with("Filename\t"));
    let Some(said) = said else {
        let last = lines.iter().rev().find(|l| !l.trim().is_empty());
        return last.map_or("the conversion made no file".into(), |l| {
            crate::ui::clip(l, 300)
        });
    };
    let parts: Vec<&str> = said.split('\t').map(str::trim).collect();
    let said = match parts[..] {
        [file, line, message] if file != "?" => {
            format!("{}, line {line}: {message}", file.trim_start_matches("./"))
        }
        [_, _, message] => message.to_string(),
        _ => said.to_string(),
    };
    crate::ui::clip(&said, 300)
}

/// `line` without the terminal's colour codes (`ESC[31m`).
fn without_colours(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, code)) = rest.split_once("\u{1b}[") {
        out.push_str(before);
        rest = code.find('m').map_or("", |i| &code[i + 1..]);
    }
    out + rest
}

/// Whether `name` is something make4ht or its tools would run rather than read: a build file, a
/// Lua module (looked for in the folder first), a table of commands.
/// shortcut: a document's own Lua modules are left out too; find them another way if one needs it
fn runs(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".mk4") || name.ends_with(".lua") || name == "tex4ht.env"
}

/// `from` copied into `to`, folders and all and what links in it lead to (hidden files, build
/// folders and what make4ht would run are left out). `inside` are the folders it is in, for links
/// that lead back; `room` is how many bytes and files may still be copied.
fn copy_dir(
    from: &Path,
    to: &Path,
    inside: &mut Vec<PathBuf>,
    room: &mut (u64, usize),
) -> Result<(), String> {
    let Ok(real) = from.canonicalize() else {
        return Err("the project's folder is no longer there".into());
    };
    if inside.contains(&real) {
        return Ok(());
    }
    std::fs::create_dir_all(to).map_err(|e| crate::ui::plain_error(&e))?;
    inside.push(real);
    // (a folder that cannot be read has nothing LaTeX could read)
    for e in std::fs::read_dir(from).into_iter().flatten().flatten() {
        let name = e.file_name();
        let shown = name.to_string_lossy();
        if shown.starts_with('.') || shown == "target" || shown == "node_modules" || runs(&shown) {
            continue;
        }
        let (src, dst) = (e.path(), to.join(&name));
        // a link to nothing is left out
        let Ok(m) = std::fs::metadata(&src) else {
            continue;
        };
        if m.is_dir() {
            copy_dir(&src, &dst, inside, room)?;
        } else if m.is_file() {
            let (bytes, files) = *room;
            let (Some(bytes), Some(files)) = (bytes.checked_sub(m.len()), files.checked_sub(1))
            else {
                return Err("the project's folder is too large to make a copy of".into());
            };
            *room = (bytes, files);
            match std::fs::copy(&src, &dst) {
                Err(e) if e.kind() != std::io::ErrorKind::PermissionDenied => {
                    return Err(crate::ui::plain_error(&e));
                }
                _ => {}
            }
        }
    }
    inside.pop();
    Ok(())
}

// unix: make4ht is a shell script here
#[cfg(all(test, unix))]
mod tests {
    use super::{convert, needs_lualatex, why};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// A project with `main` in it, and a `make4ht` that is the shell `script`, beside it.
    struct Case(PathBuf);

    impl Case {
        fn new(name: &str, main: &str, script: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("rtd-word-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("project")).unwrap();
            let case = Self(dir);
            case.put(
                main,
                "\\documentclass{article}\n\\begin{document}x\\end{document}\n",
            );
            let tool = case.0.join("make4ht");
            std::fs::write(&tool, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
            case
        }
        fn put(&self, file: &str, text: &str) {
            let at = self.root().join(file);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        fn root(&self) -> PathBuf {
            self.0.join("project")
        }
        fn run(&self, main: &str, texts: &[(String, String)]) -> Result<String, String> {
            self.run_in(main, texts, 20)
        }
        fn run_in(
            &self,
            main: &str,
            texts: &[(String, String)],
            secs: u64,
        ) -> Result<String, String> {
            let out = self.0.join("out.odt");
            let tool = self.0.join("make4ht");
            let limit = Duration::from_secs(secs);
            convert(tool.as_os_str(), limit, &self.root(), main, texts, &out)
                .map(|()| std::fs::read_to_string(&out).unwrap())
        }
    }

    impl Drop for Case {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const ERRORS: &str = r"printf '\033[31m[ERROR]   \033[0mhtlatex: Compilation errors in the htlatex run\n\033[31m[ERROR]   \033[0mhtlatex: Filename\tLine\tMessage\n\033[31m[ERROR]   \033[0mhtlatex: ./main.tex \t7\t Undefined control sequence.\n'; exit 1";

    #[test]
    fn a_file_of_an_earlier_run_is_not_this_ones() {
        // the run made nothing, whatever it says; and the project has an old one
        let case = Case::new("stale", "main.tex", "exit 0");
        case.put("main.odt", "old");
        assert!(case.run("main.tex", &[]).is_err());
        assert!(!case.0.join("out.odt").exists());
        // it made one, and failed
        let case = Case::new(
            "failed",
            "main.tex",
            &format!("echo new > main.odt; {ERRORS}"),
        );
        assert_eq!(
            case.run("main.tex", &[]).unwrap_err(),
            "main.tex, line 7: Undefined control sequence."
        );
        assert!(!case.0.join("out.odt").exists());
    }

    #[test]
    fn a_name_make4ht_would_change_is_found() {
        // as make4ht does: the name's spaces are underscores
        let tool = "for f in \"$@\"; do :; done; s=$(echo \"${f%.tex}\" | tr ' é' '_'); \
                    cat \"${f%.tex}.bbl\" > \"$s.odt\"";
        let case = Case::new("space", "my paper.tex", tool);
        case.put("my paper.bbl", "its references");
        case.put("my_paper.tex", "another one");
        assert_eq!(case.run("my paper.tex", &[]).unwrap(), "its references");
    }

    #[test]
    fn what_the_project_would_run_is_not_there() {
        let case = Case::new(
            "runs",
            "main.tex",
            "ls main.mk4 mkutils.lua tex4ht.env > main.odt 2>/dev/null; exit 0",
        );
        for f in ["main.mk4", "mkutils.lua", "tex4ht.env"] {
            case.put(f, "x");
        }
        assert_eq!(case.run("main.tex", &[]).unwrap(), "");
    }

    #[test]
    fn one_that_does_not_end_is_stopped() {
        let case = Case::new("hang", "main.tex", "sleep 30 & wait");
        let since = Instant::now();
        let e = case.run_in("main.tex", &[], 1).unwrap_err();
        assert!(e.contains("still going"), "{e}");
        assert!(since.elapsed() < Duration::from_secs(10));
        // nor does one that asks for input wait for it
        let case = Case::new("asks", "main.tex", "read x; echo done > main.odt");
        assert_eq!(case.run("main.tex", &[]).unwrap(), "done\n");
    }

    #[test]
    fn the_copy_has_what_the_document_reads() {
        let case = Case::new(
            "copy",
            "paper/main.tex",
            "cat ../shared.tex ch.tex linked/a.tex a/b/c/d/e/f/deep.tex > main.odt",
        );
        case.put("shared.tex", "shared,");
        case.put("paper/ch.tex", "on disk,");
        case.put("paper/a/b/c/d/e/f/deep.tex", "deep");
        let outside = case.0.join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("a.tex"), "linked,").unwrap();
        symlink(&outside, case.root().join("paper/linked")).unwrap();
        // links that lead nowhere, and back to where they are
        symlink(Path::new("/nonexistent/x"), case.root().join("broken")).unwrap();
        symlink(case.root(), case.root().join("paper/loop")).unwrap();
        let ch = case.root().join("paper/ch.tex");
        std::fs::set_permissions(&ch, std::fs::Permissions::from_mode(0o444)).unwrap();
        // a chapter open with edits that are not saved
        let open = [("paper/ch.tex".to_string(), "typed,".to_string())];
        assert_eq!(
            case.run("paper/main.tex", &open).unwrap(),
            "shared,typed,linked,deep"
        );
    }

    #[test]
    fn two_at_once_do_not_share_a_folder() {
        let case = Case::new("two", "main.tex", "sleep 0.3; cat main.tex > main.odt");
        let texts = |t: &str| [("main.tex".to_string(), t.to_string())];
        std::thread::scope(|s| {
            let other = s.spawn(|| {
                let (tool, out) = (case.0.join("make4ht"), case.0.join("two.odt"));
                let limit = Duration::from_secs(20);
                convert(
                    tool.as_os_str(),
                    limit,
                    &case.root(),
                    "main.tex",
                    &texts("two"),
                    &out,
                )
                .map(|()| std::fs::read_to_string(&out).unwrap())
            });
            assert_eq!(case.run("main.tex", &texts("one")).unwrap(), "one");
            assert_eq!(other.join().unwrap().unwrap(), "two");
        });
    }

    #[test]
    fn lualatex_documents_are_told() {
        let doc = |s: &str| format!("\\documentclass{{article}}\n{s}\n\\begin{{document}}\n");
        assert!(needs_lualatex(&doc("\\usepackage{fontspec}")));
        assert!(needs_lualatex(
            "% !TEX program = lualatex\n\\documentclass{article}"
        ));
        assert!(needs_lualatex(
            "%!TeX TS-program = xelatex\n\\documentclass{article}"
        ));
        assert!(needs_lualatex("\\documentclass[fontset=fandol]{ctexart}\n"));
        assert!(!needs_lualatex(&doc(
            "% \\usepackage{fontspec}\n\\usepackage[T1]{fontenc}"
        )));
        assert!(!needs_lualatex(
            "% !TEX program = pdflatex\n\\documentclass{article}"
        ));
        // and make4ht is
        let case = Case::new("lua", "main.tex", "echo \"$@\" > main.odt");
        assert_eq!(case.run("main.tex", &[]).unwrap(), "-f odt main.tex\n");
        case.put("main.tex", &doc("\\usepackage{fontspec}"));
        assert_eq!(case.run("main.tex", &[]).unwrap(), "-f odt -l main.tex\n");
    }

    #[test]
    fn what_make4ht_said_is_told() {
        assert_eq!(
            why(
                "[STATUS] x\n[ERROR]   htlatex: ?\t?\t LaTeX Error: File `a.sty' not found.\n[FATAL]   make4ht-lib: Fatal error.\n"
            ),
            "LaTeX Error: File `a.sty' not found."
        );
        assert_eq!(why("texlua: cannot open\n\n"), "texlua: cannot open");
        assert_eq!(why(""), "the conversion made no file");
    }
}
