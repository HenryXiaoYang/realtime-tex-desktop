// Local preferences never come from downloaded project files.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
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
    // a linked file (settings kept with dotfiles) stays a link: what it points to is replaced
    let target = fs::canonicalize(path);
    let path = target.as_deref().unwrap_or(path);
    let seq = WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}-{seq}.tmp", std::process::id()));
    let mk_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or(Ok(()), fs::create_dir_all);
    let res = mk_dir
        .and_then(|_| fs::write(&tmp, text))
        .and_then(|_| fs::rename(&tmp, path));
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res.map_err(|e| e.to_string())
}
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
}
