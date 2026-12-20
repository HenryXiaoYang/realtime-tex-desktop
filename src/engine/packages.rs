use super::{find_lualatex, kpsewhich_all, project::directory, tex_path};
use crate::document::preamble::is_package_name;
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn valid(name: &str) -> bool {
    name.len() < 150
        && name.split_once('.').is_some_and(|(base, ext)| {
            is_package_name(base)
                && !base.starts_with('-')
                && matches!(ext, "sty" | "cls" | "def" | "cfg" | "tex" | "ldf")
        })
}
pub fn install(root: &Path, path: &Path) -> Result<String, String> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|n| valid(n))
        .ok_or("Choose a .sty, .cls, .def, .cfg, .ldf or .tex file with a simple name")?;
    if !path.is_absolute()
        || !path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 16_777_216)
    {
        return Err("Choose an absolute path to a regular file up to 16 MiB".into());
    }
    let dir = directory(root).join("packages");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(name);
    if dir.join(format!("{name}.disabled")).exists() {
        return Err("A disabled copy exists. Enable it first.".into());
    }
    let mut src = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut out =
        fs::File::create_new(&dest).map_err(|e| format!("Cannot install {name} · {e}"))?;
    if let Err(e) = std::io::copy(&mut src, &mut out) {
        let _ = fs::remove_file(dest);
        return Err(e.to_string());
    }
    Ok(format!("Installed {name} for this project"))
}
pub fn toggle(root: &Path, file: &str) -> Result<String, String> {
    let name = file.strip_suffix(".disabled").unwrap_or(file);
    if !valid(name) {
        return Err("Invalid package filename".into());
    }
    let dir = directory(root).join("packages");
    let dest = dir.join(if name == file {
        format!("{name}.disabled")
    } else {
        name.into()
    });
    if dest.exists() {
        return Err("Another copy already exists".into());
    }
    fs::rename(dir.join(file), dest).map_err(|e| e.to_string())?;
    Ok(format!(
        "{} {name}",
        if name == file { "Disabled" } else { "Enabled" }
    ))
}
pub fn inspect(root: &Path, packages: &[String]) -> (Vec<String>, Vec<String>) {
    let dir = directory(root).join("packages");
    let mut local: Vec<_> = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| f.file_name().into_string().ok())
        .filter(|f| valid(f.strip_suffix(".disabled").unwrap_or(f)))
        .collect();
    local.sort();
    let files: Vec<_> = packages
        .iter()
        .map(|n| format!("{n}.sty"))
        .filter(|n| valid(n))
        .collect();
    let mut paths = kpsewhich_all(&files.iter().map(String::as_str).collect::<Vec<_>>());
    let list = files
        .iter()
        .map(|n| {
            let source = if root.join(n).is_file() {
                "Project"
            } else if dir.join(n).is_file() {
                "Offline copy"
            } else if paths.remove(n).is_some() {
                "TeX installation"
            } else {
                "Missing"
            };
            format!("{n}   ·   {source}")
        })
        .collect();
    (list, local)
}

// Measure package startup, not document execution. Never interpolate source,
// package options or file paths into the probe. Use a disposable directory.
pub fn profile(packages: &[String]) -> Result<Vec<String>, String> {
    let mut tex = String::from("\\documentclass{article}\n");
    let mut names = vec![];
    for name in packages
        .iter()
        .filter(|s| valid(&format!("{s}.sty")))
        .take(60)
    {
        let i = names.len();
        names.push(name);
        tex += &format!(
            "\\directlua{{rtdstart=os.clock()}}\n\\usepackage{{{name}}}\n\\directlua{{texio.write_nl('RTDTIME {i} '..math.floor((os.clock()-rtdstart)*1000))}}\n"
        );
    }
    if names.is_empty() {
        return Err("No directly declared packages to profile".into());
    }
    tex += "\\begin{document}Probe\\end{document}\n";
    let bin = find_lualatex().ok_or("LuaLaTeX is unavailable")?;
    let dir = std::env::temp_dir().join(format!(
        "rtd-probe-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let run = || -> std::io::Result<String> {
        fs::write(dir.join("probe.tex"), tex)?;
        let mut child = Command::new(bin)
            .current_dir(&dir)
            .env("PATH", tex_path())
            .env_remove("TEXINPUTS")
            .args(["-no-shell-escape", "-interaction=nonstopmode", "probe.tex"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let start = Instant::now();
        while child.try_wait()?.is_none() {
            if start.elapsed() > Duration::from_secs(30) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::other("Package probe timed out"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(String::from_utf8_lossy(&fs::read(dir.join("probe.log"))?).into_owned())
    };
    let log = run();
    let _ = fs::remove_dir_all(dir);
    let log = log.map_err(|e| e.to_string())?;
    let mut timings = vec![];
    for line in log.lines() {
        if let Some((ix, ms)) = line
            .strip_prefix("RTDTIME ")
            .and_then(|s| s.split_once(' '))
            && let Ok(ix) = ix.parse::<usize>()
            && let Some(name) = names.get(ix)
            && let Ok(ms) = ms.split_whitespace().next().unwrap_or("").parse::<u64>()
        {
            timings.push((ms, name.as_str()));
        }
    }
    timings.sort_by_key(|t| std::cmp::Reverse(t.0));
    let mut report: Vec<_> = timings
        .into_iter()
        .map(|(ms, n)| {
            format!(
                "{n}    {ms} ms{}",
                if ms >= 100 { "    · slow load" } else { "" }
            )
        })
        .collect();
    if log.contains("\n!") || report.len() != names.len() || packages.len() != names.len() {
        report.push("Partial results · Some packages failed or were skipped.".into())
    }
    Ok(report)
}
#[cfg(test)]
mod tests {
    #[test]
    #[ignore]
    fn package_probe() {
        let rows = super::profile(&["amsmath".into(), "graphicx".into()]).unwrap();
        assert!(rows.iter().any(|r| r.starts_with("amsmath ")), "{rows:?}");
        assert!(rows.iter().any(|r| r.starts_with("graphicx ")), "{rows:?}");
    }
    #[test]
    fn package_names_are_files() {
        assert!(super::valid("xcolor.sty"));
        for s in ["../a.sty", "-a.sty", "a.sty/evil", "evil.lua", "a}.sty"] {
            assert!(!super::valid(s))
        }
    }
}
