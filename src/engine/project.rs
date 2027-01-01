// Local preferences never come from downloaded project files.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn directory(root: &Path) -> PathBuf {
    let key = Sha256::digest(root.as_os_str().as_encoded_bytes());
    super::app_dir()
        .join("projects")
        .join(key.iter().map(|b| format!("{b:02x}")).collect::<String>())
}
pub fn write<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|_| write_whole(path, &text))
        .map_err(|e| e.to_string())
}
/// `bytes` as the file at `path`: all of them, or the file stays as it was (a full disk, a crash).
/// They are written beside it and take its place.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // a linked file (settings kept with dotfiles) stays a link: what it points to is replaced
    let target = fs::canonicalize(path);
    let path = target.as_deref().unwrap_or(path);
    // one that may not be written is refused: taking its place asks only for the folder's leave
    let old = match fs::OpenOptions::new().write(true).open(path) {
        Ok(f) => Some(f.metadata()?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    #[cfg(target_os = "macos")]
    let was = fs::File::open(path);
    let seq = WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".rtd-{}-{seq}.tmp", std::process::id()));
    let made = match &old {
        // a copy, for what goes with the file: its permissions, on a Mac its tags too
        Some(old) => fs::copy(path, &tmp).map(|_| keep_group(&tmp, old)),
        None => fs::File::create_new(&tmp).map(drop),
    };
    let res = match made {
        // shortcut: a file in a folder that takes no new one is written in place, and can be cut
        // short; keep its old text elsewhere first if that is ever met
        Err(e) if old.is_some() && e.kind() == io::ErrorKind::PermissionDenied => {
            fs::write(path, bytes)
        }
        made => made.and_then(|_| {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(&tmp)?;
            f.write_all(bytes)?;
            flush(&f)?;
            drop(f);
            // (Windows replaces no file that another program has open; there is room for it now)
            fs::rename(&tmp, path).or_else(|e| {
                if cfg!(windows) || e.kind() == io::ErrorKind::PermissionDenied {
                    fs::write(path, bytes)
                } else {
                    Err(e)
                }
            })
        }),
    };
    let _ = fs::remove_file(&tmp);
    // its access rules are in no copy, and go on last: one may forbid that the file is moved
    #[cfg(target_os = "macos")]
    if let (Ok(()), Ok(was), Ok(now)) = (&res, was, fs::File::open(path)) {
        use std::os::fd::AsRawFd;
        let (was, now, state) = (was.as_raw_fd(), now.as_raw_fd(), std::ptr::null_mut());
        unsafe { libc::fcopyfile(was, now, state, libc::COPYFILE_ACL) };
    }
    res
}
/// All of `f` sent to the disk: a full one on the network may tell of it only then. A network share
/// may not know a Mac's full flush, and takes the plain one; one that knows neither loses nothing.
fn flush(f: &fs::File) -> io::Result<()> {
    #[cfg(unix)]
    const UNKNOWN: &[i32] = &[libc::EINVAL, libc::ENOTTY, libc::ENODEV];
    // ("incorrect function", "the request is not supported")
    #[cfg(not(unix))]
    const UNKNOWN: &[i32] = &[1, 50];
    let unless_unknown = |e: io::Error| {
        let code = e.raw_os_error().is_some_and(|c| UNKNOWN.contains(&c));
        match code || e.kind() == io::ErrorKind::Unsupported {
            true => Ok(()),
            false => Err(e),
        }
    };
    f.sync_all().or_else(|e| {
        unless_unknown(e)?;
        #[cfg(unix)]
        if unsafe { libc::fsync(std::os::fd::AsRawFd::as_raw_fd(f)) } != 0 {
            return unless_unknown(io::Error::last_os_error());
        }
        Ok(())
    })
}
/// The group of the file `old` given to `file`: co-authors may have their access by it.
#[cfg(unix)]
fn keep_group(file: &Path, old: &fs::Metadata) {
    use std::os::unix::fs::{MetadataExt, chown};
    let _ = chown(file, None, Some(old.gid()));
}
#[cfg(not(unix))]
fn keep_group(_: &Path, _: &fs::Metadata) {}
pub fn read<T: for<'a> Deserialize<'a> + Default>(path: &Path) -> T {
    fs::read(path)
        .ok()
        .and_then(|t| serde_json::from_slice(&t).ok())
        .unwrap_or_default()
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub fast_ms: Option<u32>,
    pub cache: Option<bool>,
    pub budget: usize,
    pub inactive: Option<usize>,
}
impl Profile {
    pub fn load(root: &Path) -> Self {
        read(&directory(root).join("engine.json"))
    }
    pub fn save(&self, root: &Path) -> Result<(), String> {
        write(&directory(root).join("engine.json"), self)
    }
    pub fn background(&self) -> usize {
        self.inactive.unwrap_or(1).min(4)
    }
    pub fn args(&self, mut args: Vec<String>) -> Vec<String> {
        if let Some(ms) = self.fast_ms {
            if let Some(i) = args.iter().position(|k| k == "--fast-budget-ms") {
                args.remove(i);
                if i < args.len() {
                    args.remove(i);
                }
            }
            args.extend(["--fast-budget-ms".into(), ms.min(60000).to_string()]);
        }
        if let Some(cache) = self.cache {
            args.retain(|s| s != "--no-picture-cache");
            if !cache {
                args.push("--no-picture-cache".into())
            }
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_overrides_only_selected_options() {
        let args = vec![
            "--fast-budget-ms".into(),
            "35".into(),
            "--debug-dir".into(),
            "logs".into(),
            "--no-picture-cache".into(),
        ];
        assert_eq!(Profile::default().args(args.clone()), args);
        let p = Profile {
            fast_ms: Some(42),
            cache: Some(true),
            ..Default::default()
        };
        assert_eq!(
            p.args(args),
            ["--debug-dir", "logs", "--fast-budget-ms", "42"]
        );
        assert_ne!(directory(Path::new("/a")), directory(Path::new("/b")));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_stays_a_link_and_is_written_indented() {
        let dir = std::env::temp_dir().join(format!("rtd-linked-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("dotfiles")).unwrap();
        let (real, link) = (
            dir.join("dotfiles/settings.json"),
            dir.join("settings.json"),
        );
        fs::write(&real, "{}").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write(&link, &serde_json::json!({"theme": "dark"})).unwrap();
        assert!(link.is_symlink());
        assert_eq!(
            fs::read_to_string(&real).unwrap(),
            "{\n  \"theme\": \"dark\"\n}"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    /// A file written anew is the file it was: its permissions stay, a read-only one is refused,
    /// and nothing else is left in the folder, which may be one that takes no new file.
    #[cfg(unix)]
    #[test]
    fn a_file_written_keeps_its_permissions_and_leaves_nothing_beside_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rtd-whole-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.tex");
        let mode = |p: &Path, m| fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
        let state = || {
            let names = fs::read_dir(&dir).unwrap().flatten();
            let names: Vec<_> = names.map(|e| e.file_name()).collect();
            assert_eq!(names, ["main.tex"]);
            let mode = file.metadata().unwrap().permissions().mode() & 0o777;
            (fs::read_to_string(&file).unwrap(), mode)
        };
        write_whole(&file, b"a new file").unwrap();
        assert_eq!(state().0, "a new file");
        mode(&file, 0o640);
        write_whole(&file, b"old").unwrap();
        assert_eq!(state(), ("old".into(), 0o640));
        mode(&file, 0o440);
        let refused = write_whole(&file, b"new").unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(state(), ("old".into(), 0o440));
        mode(&file, 0o640);
        mode(&dir, 0o500);
        let written = write_whole(&file, b"new");
        mode(&dir, 0o700);
        written.unwrap();
        assert_eq!(state(), ("new".into(), 0o640));
        fs::remove_dir_all(dir).unwrap();
    }

    /// Who may read and write a file goes by its access rules (ACL) too.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_written_keeps_its_access_rules() {
        let dir = std::env::temp_dir().join(format!("rtd-rules-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.tex");
        fs::write(&file, "old").unwrap();
        let run = |program: &str, args: &[&str]| {
            let mut c = std::process::Command::new(program);
            let out = c.args(args).arg(&file).output().unwrap();
            assert!(out.status.success(), "{out:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        // (one rule keeps the file from being moved over: it is written in place then)
        for rule in ["everyone allow read,write", "everyone deny delete"] {
            run("/bin/chmod", &["+a", rule]);
            write_whole(&file, rule.as_bytes()).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), rule);
            let listed = run("/bin/ls", &["-le"]);
            assert!(listed.contains(&format!("group:{rule}\n")), "{listed}");
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        }
        run("/bin/chmod", &["-N"]);
        fs::remove_dir_all(dir).unwrap();
    }

    /// A network share may not know the flush a save asks for: `/dev/null` does not know a Mac's.
    #[cfg(unix)]
    #[test]
    fn a_flush_the_disk_does_not_know_fails_no_save() {
        let null = fs::File::open("/dev/null").unwrap();
        null.sync_all().unwrap_err();
        flush(&null).unwrap();
    }
}
