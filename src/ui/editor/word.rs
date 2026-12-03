// Export for Word: the document converted to OpenDocument text (`.odt`, which Word, Pages and
// LibreOffice open) by TeX4ht's `make4ht`, which comes with a TeX distribution. It runs on a copy
// of the project in a folder of its own, so the project is not littered with its working files,
// and through word.lua, which starts nothing a document asks for.
use super::*;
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
                .spawn(async move { export(&root, &main, &texts, &out) })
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

/// The export as the app runs it.
pub(super) fn export(
    root: &Path,
    main: &str,
    texts: &[(String, String)],
    out: &Path,
) -> Result<(), String> {
    export_by("texlua".as_ref(), root, main, texts, out)
}

/// The export by `texlua`, in macOS's sandbox there.
fn export_by(
    texlua: &OsStr,
    root: &Path,
    main: &str,
    texts: &[(String, String)],
    out: &Path,
) -> Result<(), String> {
    let sandboxed = cfg!(target_os = "macos");
    convert(texlua, LIMIT, root, main, texts, out, sandboxed)
}

/// What runs make4ht.
const GUARD: &str = include_str!("word.lua");

/// macOS's own sandbox.
const SANDBOX: &str = "/usr/bin/sandbox-exec";

/// What the commands after LaTeX are run by on macOS: no network, no files written but in `dir`,
/// and no programs but the conversion's.
fn sandbox(dir: &Path) -> String {
    let dir = dir.display();
    format!(
        "(version 1)\n(allow default)\n(deny network*)\n(deny file-write*)\n\
         (allow file-write* (subpath \"{dir}\") (literal \"/dev/null\"))\n(deny process-exec*)\n\
         (allow process-exec* (regex #\"/(tex4ht|dvisvgm|zip|java|java_home)$\"))\n\
         (deny process-exec* (subpath \"{dir}\"))\n"
    )
}

/// The command that runs another in macOS's sandbox `tool`, with files written in `dir` only; its
/// profile is put in `work`.
fn sandbox_command(tool: &Path, dir: &Path, work: &Path) -> Result<String, String> {
    if !tool.exists() {
        return Err("macOS’s sandbox, which keeps the conversion to itself, is not there".into());
    }
    let profile = work.join("sandbox");
    std::fs::write(&profile, sandbox(dir)).map_err(|e| e.to_string())?;
    Ok(format!("{} -f '{}'", tool.display(), profile.display()))
}

/// `main` of the project `root` converted to `out` (an .odt) by `texlua`, which runs make4ht, in
/// no more than `limit`. `texts` are files of the project and their text as it is open, saved or
/// not: the copy has that text, the project's files are not touched. `sandboxed`: what comes after
/// LaTeX in macOS's sandbox, and not at all without it.
pub(super) fn convert(
    texlua: &OsStr,
    limit: Duration,
    root: &Path,
    main: &str,
    texts: &[(String, String)],
    out: &Path,
    sandboxed: bool,
) -> Result<(), String> {
    let work = engine::Scratch::new("rtd-odt").map_err(|e| e.to_string())?;
    let project = work.path().join("project");
    // the main file's folder, or all of the project when it reads what is outside that
    let folder = Path::new(main).parent().unwrap_or(Path::new(""));
    copy_project(root, folder, texts, &project)?;
    if folder != Path::new("") && reads_above(&project.join(folder)) {
        copy_project(root, Path::new(""), texts, &project)?;
    }
    let tex = project.join(main);
    std::fs::read_to_string(&tex).map_err(|e| crate::ui::plain_error(&e))?;
    let dir = tex.parent().ok_or("no folder")?;
    measure_pictures(&project, Instant::now() + limit / 4);
    let stem = plain_stem(&tex).map_err(|e| e.to_string())?;
    // (the guard makes it, when LaTeX is done)
    let stage = work.path().join("stage");
    let at = stage.join("a").join("b");
    let made = at.join(&stem).with_extension("odt");
    let guard = work.path().join("word.lua");
    std::fs::write(&guard, GUARD).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(texlua);
    cmd.current_dir(dir)
        .env("PATH", engine::tex_path())
        // LaTeX starts no programs, and writes nothing above its folder
        .env("shell_escape", "f")
        .env("openout_any", "p")
        // no scripts that make fonts
        .env("MKTEXTFM", "0")
        .env("MKTEXPK", "0")
        .env("MKTEXMF", "0")
        // Windows looks for programs in the working folder first
        .env("NoDefaultCurrentDirectoryInExePath", "1")
        .arg(&guard)
        .arg(format!("{stem}.tex"))
        .arg(at.to_string_lossy().replace('\\', "/"));
    if sandboxed {
        cmd.arg(sandbox_command(Path::new(SANDBOX), &stage, work.path())?);
    }
    let log = work.path().join("log");
    let ran = engine::run_bounded(&mut cmd, &log, limit)
        .map_err(|e| format!("texlua (part of TeX Live) did not start: {e}"))?;
    match ran {
        Some(status) if status.success() && made.is_file() => {
            put(&made, out).map_err(|e| crate::ui::plain_error(&e))
        }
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

/// `from` copied to `out` at once: an earlier file there is whole until it is replaced.
fn put(from: &Path, out: &Path) -> std::io::Result<()> {
    let part = out.with_file_name(format!(
        ".{}.part",
        out.file_name().unwrap_or_default().to_string_lossy()
    ));
    let done = std::fs::copy(from, &part).and_then(|_| std::fs::rename(&part, out));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// Folder `folder` of the project `root` copied into `project`, with the texts open in it.
fn copy_project(
    root: &Path,
    folder: &Path,
    texts: &[(String, String)],
    project: &Path,
) -> Result<(), String> {
    let real = root
        .canonicalize()
        .map_err(|e| crate::ui::plain_error(&e))?;
    copy_dir(
        &real,
        &root.join(folder),
        &project.join(folder),
        &mut vec![],
        &mut (MOST_BYTES, MOST_FILES),
    )?;
    for (file, text) in texts {
        // (a file of the project, and no other, has its copy here, if it was to be copied)
        let file = Path::new(file);
        let plain = |c| matches!(c, std::path::Component::Normal(_));
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if !file.components().all(plain) || !file.starts_with(folder) || left_out(&name) {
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
    Ok(())
}

/// The pictures in `project` given the sizes LaTeX asks a program for elsewhere (an .xbb beside
/// each), and the PDF ones that are used as the PNGs TeX4ht has another program make of them, as
/// far as there is time.
fn measure_pictures(project: &Path, until: Instant) {
    let files = files_in(project);
    let is = |f: &Path, kinds: &[&str]| {
        let ext = f.extension().unwrap_or_default().to_ascii_lowercase();
        kinds.iter().any(|k| ext == *k)
    };
    let tex: String = files
        .iter()
        .filter(|f| is(f, &["tex", "ltx", "sty", "cls"]))
        .filter_map(|f| std::fs::read(f).ok())
        .map(|t| String::from_utf8_lossy(&t).into_owned())
        .collect();
    // the pages of PDFs that are named (`page=2`), and the first
    let mut pages: Vec<usize> = tex
        .match_indices("page")
        .filter_map(|(i, p)| {
            let n = tex[i + p.len()..]
                .trim_start()
                .strip_prefix('=')?
                .trim_start();
            n[..n.len() - n.trim_start_matches(|c: char| c.is_ascii_digit()).len()]
                .parse()
                .ok()
        })
        .filter(|n| (1..=1000).contains(n))
        .collect();
    pages.sort_unstable();
    pages.dedup();
    for f in files {
        if Instant::now() > until {
            return;
        }
        let stem = f
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let size = if is(&f, &["png", "jpg", "jpeg"]) {
            picture_size(&f)
        } else if is(&f, &["pdf"]) && tex.contains(&stem) {
            for page in std::iter::once(None).chain(pages.iter().copied().map(Some)) {
                let shown = page.map_or(String::new(), |n| n.to_string());
                let png = f.with_file_name(format!("{stem}-{shown}.png"));
                if !png.exists() && Instant::now() < until {
                    let _ = pdf_to_png(&f, page.unwrap_or(1) - 1, &png);
                }
            }
            crate::render::pdf_size(&f, 0).map(|(w, h)| (f64::from(w), f64::from(h)))
        } else {
            continue;
        };
        let xbb = f.with_extension("xbb");
        if let Some((w, h)) = size
            && !xbb.exists()
        {
            let text = format!(
                "%%BoundingBox: 0 0 {w:.0} {h:.0}\n%%HiResBoundingBox: 0.000000 0.000000 {w:.6} {h:.6}\n"
            );
            let _ = std::fs::write(xbb, text);
        }
    }
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.is_dir() {
            out.extend(files_in(&path));
        } else {
            out.push(path);
        }
    }
    out
}

/// How large LaTeX takes a picture to be, in PostScript points: by the resolution the file says
/// it has, else a point to a pixel.
fn picture_size(file: &Path) -> Option<(f64, f64)> {
    let (w, h) = image::image_dimensions(file).ok()?;
    let data = std::fs::read(file).ok()?;
    let per = |pixels: u32, dots: f64, inch: f64| f64::from(pixels) * 72.0 * inch / dots;
    let at = |i: usize, n: usize| data.get(i..i + n);
    let number = |b: &[u8]| f64::from(b.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)));
    // PNG's pHYs: dots to the metre
    if let Some(i) = data.windows(4).take(4096).position(|w| w == b"pHYs")
        && let (Some(x), Some(y), Some([1])) = (at(i + 4, 4), at(i + 8, 4), at(i + 12, 1))
        && let (x, y) = (number(x), number(y))
        && x > 0.0
        && y > 0.0
    {
        return Some((per(w, x, 1.0 / 0.0254), per(h, y, 1.0 / 0.0254)));
    }
    // JPEG's JFIF: dots to the inch or the centimetre
    if let Some(b"JFIF\0") = at(6, 5)
        && let (Some([unit @ 1..=2]), Some(x), Some(y)) = (at(13, 1), at(14, 2), at(16, 2))
        && let (x, y) = (number(x), number(y))
        && x > 0.0
        && y > 0.0
    {
        let inch = if *unit == 1 { 1.0 } else { 1.0 / 2.54 };
        return Some((per(w, x, inch), per(h, y, inch)));
    }
    Some((f64::from(w), f64::from(h)))
}

/// Page `page` of `pdf` as a picture, at 200 dots to the inch or as many as 4000 pixels take.
fn pdf_to_png(pdf: &Path, page: usize, png: &Path) -> Option<()> {
    let (w, h) = crate::render::pdf_size(pdf, page)?;
    let scale = (200.0 / 72.0f32).min(4000.0 / w.max(h));
    let px = |v: f32| ((v * scale).round() as u32).max(1);
    let pix = std::panic::catch_unwind(|| crate::render::pdf_page(pdf, page, px(w), px(h), true));
    let pix = pix.ok().flatten()?;
    let (w, h) = (pix.width(), pix.height());
    image::RgbaImage::from_raw(w, h, pix.take())?.save(png).ok()
}

/// Whether a TeX file in `dir` names something above its folder (`../figures/a`).
fn reads_above(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            let path = e.path();
            if path.is_dir() {
                return reads_above(&path);
            }
            let ext = path.extension().unwrap_or_default();
            ["tex", "ltx", "sty", "cls"].iter().any(|t| ext == *t)
                && std::fs::read(&path).is_ok_and(|t| t.windows(3).any(|w| w == b"../"))
        })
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

/// Whether `name` is left out of the copy: hidden or a build folder, or something make4ht, its
/// tools or the system would run rather than read (a build file, a Lua module, a table of commands,
/// a program, which Windows looks for in the working folder).
/// shortcut: a document's own Lua modules are left out too; find them another way if one needs it
fn left_out(name: &str) -> bool {
    const RUN: [&str; 15] = [
        "mk4", "lua", "luc", "4xt", "class", "jar", "exe", "com", "bat", "cmd", "ps1", "vbs", "js",
        "dll", "so",
    ];
    // (folded as macOS and Windows match names: a long s is an s, a Kelvin sign a k)
    let name = name.to_uppercase().to_lowercase();
    let ext = Path::new(&name).extension().unwrap_or_default();
    name.starts_with('.')
        || ["target", "node_modules", "tex4ht.env"].contains(&name.as_str())
        || RUN.iter().any(|r| ext == *r)
}

/// `from` copied into `to`, folders and all and what links in it lead to inside `root`, the project
/// (hidden files, build folders and what make4ht would run are left out). `inside` are the folders
/// it is in, for links that lead back; `room` is how many bytes and files may still be copied.
fn copy_dir(
    root: &Path,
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
        if left_out(&shown) {
            continue;
        }
        let (src, dst) = (e.path(), to.join(&name));
        // a link to nothing, or out of the project, is left out
        let Ok(m) = std::fs::metadata(&src) else {
            continue;
        };
        if !src.canonicalize().is_ok_and(|real| real.starts_with(root)) {
            continue;
        }
        if m.is_dir() {
            copy_dir(root, &src, &dst, inside, room)?;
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
    use super::{convert, picture_size, why};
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
            // (where the .odt is to be, which word.lua makes)
            let odt = "mkdir -p \"$3\"; odt=\"$3/${2%.tex}.odt\"";
            std::fs::write(&tool, format!("#!/bin/sh\n{odt}\n{script}\n")).unwrap();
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
            convert(
                tool.as_os_str(),
                limit,
                &self.root(),
                main,
                texts,
                &out,
                false,
            )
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
            &format!("echo new > \"$odt\"; {ERRORS}"),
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
        let tool = "cat \"${2%.tex}.bbl\" > \"$odt\"";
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
            "ls main.mk4 mkutils.lua tex4ht.env zip.BAT > \"$odt\" 2>/dev/null; exit 0",
        );
        for f in ["main.mk4", "mkutils.lua", "tex4ht.env", "zip.BAT"] {
            case.put(f, "x");
        }
        assert_eq!(case.run("main.tex", &[]).unwrap(), "");
        // nor when its text is one open in another tab
        let open = [("main.mk4".to_string(), "x".to_string())];
        assert_eq!(case.run("main.tex", &open).unwrap(), "");
    }

    #[test]
    fn one_that_does_not_end_is_stopped() {
        let case = Case::new("hang", "main.tex", "sleep 30 & wait");
        let since = Instant::now();
        let e = case.run_in("main.tex", &[], 1).unwrap_err();
        assert!(e.contains("still going"), "{e}");
        assert!(since.elapsed() < Duration::from_secs(10));
        // nor does one that asks for input wait for it
        let case = Case::new("asks", "main.tex", "read x; echo done > \"$odt\"");
        assert_eq!(case.run("main.tex", &[]).unwrap(), "done\n");
    }

    #[test]
    fn the_copy_has_what_the_document_reads() {
        let case = Case::new(
            "copy",
            "paper/main.tex",
            "cat ../shared.tex ch.tex linked/a.tex a/b/c/d/e/f/deep.tex > \"$odt\"",
        );
        case.put("shared.tex", "shared,");
        case.put("paper/up.tex", "\\input{../shared}");
        case.put("paper/ch.tex", "on disk,");
        case.put("paper/a/b/c/d/e/f/deep.tex", "deep");
        case.put("common/a.tex", "linked,");
        symlink(case.root().join("common"), case.root().join("paper/linked")).unwrap();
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
    fn what_a_link_leads_to_outside_the_project_is_not_copied() {
        let case = Case::new("outside", "main.tex", "ls > \"$odt\"");
        let outside = case.0.join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("secret.txt"), "x").unwrap();
        symlink(&outside, case.root().join("folder")).unwrap();
        symlink(outside.join("secret.txt"), case.root().join("file.txt")).unwrap();
        case.put("own.txt", "x");
        symlink(case.root().join("own.txt"), case.root().join("also.txt")).unwrap();
        assert_eq!(
            case.run("main.tex", &[]).unwrap(),
            "also.txt\nmain.tex\nown.txt\n"
        );
    }

    #[test]
    fn without_the_sandbox_nothing_is_exported() {
        let work = std::env::temp_dir();
        let e = super::sandbox_command(Path::new("/nonexistent"), &work, &work).unwrap_err();
        assert!(e.contains("sandbox"), "{e}");
        // and the app asks for it, where there is one
        let case = Case::new("sandbox", "main.tex", "echo \"$4\" > \"$odt\"");
        let (tool, out) = (case.0.join("make4ht"), case.0.join("out.odt"));
        if cfg!(target_os = "macos") {
            super::export_by(tool.as_os_str(), &case.root(), "main.tex", &[], &out).unwrap();
            let given = std::fs::read_to_string(&out).unwrap();
            assert!(given.starts_with("/usr/bin/sandbox-exec -f "), "{given}");
        }
    }

    #[test]
    fn only_the_main_files_folder_is_copied_when_that_is_all_it_reads() {
        let case = Case::new("folder", "paper/main.tex", "ls .. > \"$odt\"");
        case.put("other/big.bin", "x");
        assert_eq!(case.run("paper/main.tex", &[]).unwrap(), "paper\n");
        case.put("paper/sub/ch.tex", "\\input{../../other/x}");
        assert_eq!(case.run("paper/main.tex", &[]).unwrap(), "other\npaper\n");
    }

    #[test]
    fn the_copy_goes_when_the_app_quits_and_the_odt_is_put_there_whole() {
        let scratch = crate::engine::Scratch::new("rtd-test").unwrap();
        let dir = scratch.path().to_path_buf();
        std::fs::write(dir.join("a"), "x").unwrap();
        // (what quitting does, for this one)
        drop(scratch);
        assert!(!dir.exists());
        // a file that cannot be replaced leaves nothing beside it
        let case = Case::new("put", "main.tex", "echo new > \"$odt\"");
        std::fs::create_dir(case.0.join("out.odt")).unwrap();
        assert!(case.run("main.tex", &[]).is_err());
        assert!(!case.0.join(".out.odt.part").exists());
        std::fs::remove_dir(case.0.join("out.odt")).unwrap();
        assert_eq!(case.run("main.tex", &[]).unwrap(), "new\n");
    }

    #[test]
    fn two_at_once_do_not_share_a_folder() {
        let case = Case::new("two", "main.tex", "sleep 0.3; cat main.tex > \"$odt\"");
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
                    false,
                )
                .map(|()| std::fs::read_to_string(&out).unwrap())
            });
            assert_eq!(case.run("main.tex", &texts("one")).unwrap(), "one");
            assert_eq!(other.join().unwrap().unwrap(), "two");
        });
    }

    #[test]
    fn a_name_that_only_looks_different_is_left_out() {
        // macOS opens `main.mk4` for one written with a Kelvin sign, `.class` for long s's
        for name in ["main.m\u{212a}4", "x.cla\u{17f}\u{17f}", "a.J\u{17f}"] {
            assert!(super::left_out(name), "{name}");
        }
        assert!(!super::left_out("Straße.tex"));
    }

    /// Cases for the check of what the Java step reads, which is Lua: `cargo test
    /// only_what_tex4ht_writes -- --ignored`.
    #[test]
    #[ignore]
    fn only_what_tex4ht_writes_is_given_to_java() {
        let from = super::GUARD.find("local function xml_fault").unwrap();
        let end = super::GUARD[from..].find("\nend\n").unwrap();
        let check = &super::GUARD[from..from + end + 5];
        let head = "<?xml version='1.0' encoding='UTF-8' ?> \n";
        let text = "<?xtpipes  file='oo-text.4xt'?> \n";
        let math = "<?xml version=\"1.0\" encoding=\"UTF-8\"?> \n<!DOCTYPE math PUBLIC \"-//W3C//DTD MathML 2.0//EN\" \"http://www.w3.org/Math/DTD/mathml2/mathml2.dtd\"> \n<?xtpipes file=\"oo-math.4xt\" ?> \n<!-- by TeX4ht --> <math/>";
        let good = [
            format!("{head}{text}<a>é 你 &lt;?x?&gt;</a><?tex4ht-lg  file='main.lg'?>"),
            format!("{head}<!--l. 3--><a/>"),
            math.to_string(),
        ];
        let bad = [
            // not first, not UTF-8, not whole
            format!(" {head}{text}<a/>"),
            format!("{text}<a/>"),
            "<?xml version='1.0' encoding='UTF-16' ?><a/>".into(),
            "<?xml version='1.0' encoding='utf-7'?><a/>".into(),
            format!("{head}<a>\0</a>"),
            // another instruction, another file, another form of an allowed one
            format!("{head}<?xtpipes  file='other.4xt'?><a/>"),
            format!("{head}<?xtpipes  file='oo-text.4xt' x='y'?><a/>"),
            format!("{head}<?xtpipes file='oo-text.4xt'?><a/>"),
            format!("{head}<?XTPIPES  file='oo-text.4xt'?><a/>"),
            format!("{head}{text}<a><?other?></a>"),
            format!("{head}<?tex4ht-lg  file='other.lg'?><a/>"),
            format!("{head}<?tex4ht-lg  file='main.lg' ?><a/>"),
            format!("{head}{head}<a/>"),
            format!("{head}<a/><?x"),
            // one inside another, or inside a comment
            format!("{head}<?x<?xtpipes  file='oo-text.4xt'?>tpipes  file='other.4xt'?><a/>"),
            format!("{head}<!--<?x?>--><a/>"),
            format!("{head}<!DOC<!DOCTYPE x>TYPE y><a/>"),
            // another declaration
            format!("{head}<!DOCTYPE x><a/>"),
            format!("{head}<!DOCTYPE x [<!ENTITY y 'z'>]><a/>"),
            format!("{head}<!doctype x><a/>"),
            format!("{head}<![CDATA[x]]><a/>"),
            math.replace("MathML 2.0", "MathML 3.0"),
            math.replace("mathml2.dtd\">", "mathml2.dtd\" [<!ENTITY a 'b'>]>"),
            math.replace("http://www.w3.org", "file://www.w3.org"),
        ];
        // (bytes as Lua escapes: the strings may have anything in them)
        let lua = |s: &str| s.bytes().map(|b| format!("\\x{b:02x}")).collect::<String>();
        let mut script = format!("{check}\n");
        for (want, cases) in [("nil", &good[..]), ("fault", &bad[..])] {
            for case in cases {
                script += &format!(
                    "do local f = xml_fault(\"{}\", \"main\") if (f == nil) ~= ({} == nil) then print(\"{want}\", \"{}\") end end\n",
                    lua(case),
                    if want == "nil" { "nil" } else { "1" },
                    lua(case)
                );
            }
        }
        // not UTF-8 at all
        script += "if xml_fault(\"<?xml version='1.0' encoding='UTF-8' ?><a>\\xc0\\xbc?x?></a>\", \"main\") == nil then print(\"overlong\") end\n";
        // a font's measures, whole and not
        let from = super::GUARD.find("local function is_tfm").unwrap();
        let end = super::GUARD[from..].find("\nend\n").unwrap();
        script += &super::GUARD[from..from + end + 5];
        let font = crate::engine::kpsewhich("cmr10.tfm").unwrap();
        script += &format!("local f = io.open([[{}]], 'rb')", font.display());
        script += "
            local tfm = f:read('a')
            assert(is_tfm(tfm))
            assert(not is_tfm('') and not is_tfm(tfm:sub(1, -5)) and not is_tfm(tfm .. 'more'))
            assert(not is_tfm(tfm:sub(1, 24 + 72) .. '\\xff' .. tfm:sub(24 + 74)))\n";
        script += "print(\"done\")\n";
        let case = Case::new("xml", "main.tex", "");
        let file = case.0.join("check.lua");
        std::fs::write(&file, script).unwrap();
        let out = std::process::Command::new("texlua")
            .arg(&file)
            .env("PATH", crate::engine::tex_path())
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "done\n", "{out:?}");
        // what is checked is what is kept: the .dvi is read once
        assert_eq!(
            super::GUARD.matches("contents(stem .. \".dvi\")").count(),
            1
        );
        // and it is what stands before the Java step
        assert!(
            super::GUARD
                .contains("local fault = xml_fault(xml, stem)\n  if fault then refuse(fault) end")
        );
        assert!(super::GUARD.contains("write(folder .. \"/document.tmp\", xml)"));
    }

    #[test]
    fn pictures_are_as_large_as_their_files_say() {
        let dir = std::env::temp_dir().join(format!("rtd-sizes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("a.png");
        image::RgbaImage::new(300, 150).save(&png).unwrap();
        assert_eq!(picture_size(&png), Some((300.0, 150.0)));
        // 300 dots to the inch: after the header, whose length is known
        let mut data = std::fs::read(&png).unwrap();
        let mut phys = vec![0, 0, 0, 9];
        phys.extend(b"pHYs");
        phys.extend(11811u32.to_be_bytes());
        phys.extend(11811u32.to_be_bytes());
        phys.extend([1, 0, 0, 0, 0]);
        data.splice(33..33, phys);
        let dense = dir.join("b.png");
        std::fs::write(&dense, data).unwrap();
        let (w, h) = picture_size(&dense).unwrap();
        assert!((w - 72.0).abs() < 0.1 && (h - 36.0).abs() < 0.1, "{w} {h}");
        std::fs::write(dir.join("x.png"), "no picture").unwrap();
        assert_eq!(picture_size(&dir.join("x.png")), None);
        // what LaTeX reads them from, and nothing over one that is there
        std::fs::write(dir.join("b.xbb"), "own").unwrap();
        super::measure_pictures(&dir, Instant::now() + Duration::from_secs(9));
        let xbb = std::fs::read_to_string(dir.join("a.xbb")).unwrap();
        assert!(xbb.contains("%%BoundingBox: 0 0 300 150\n"), "{xbb}");
        assert_eq!(std::fs::read_to_string(dir.join("b.xbb")).unwrap(), "own");
        assert!(!dir.join("x.xbb").exists());
        let _ = std::fs::remove_dir_all(&dir);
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
