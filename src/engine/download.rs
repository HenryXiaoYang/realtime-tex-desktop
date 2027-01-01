// rtex fetched by the app for itself: one release of rtex's on GitHub, this system's build, checked
// against the SHA-256 the release published and unpacked into the app's own folder (curl and tar,
// which macOS, Windows 10+ and Linux all have). shortcut: the release is pinned; bump RTEX_TAG and
// BUILD from its SHA256SUMS when rtex changes.
use super::process::{app_dir, command, exe, find_binary, try_lock};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;

const RELEASES: &str = "https://github.com/HenryXiaoYang/realtime-tex/releases/download";
const RTEX_TAG: &str = "v0.0.12";

/// This system's build in that release, and its SHA-256 (scripts/dmg.sh reads the Mac's here).
const BUILD: Option<(&str, &str)> = match (
    std::env::consts::OS.as_bytes(),
    std::env::consts::ARCH.as_bytes(),
) {
    (b"macos", b"aarch64") => Some((
        "rtex-aarch64-apple-darwin.tar.gz",
        "fcbd61e7e362899bc65ee112e4bb4a6b6ac0037e757a9c85fc2b4de02976b6df",
    )),
    (b"macos", b"x86_64") => Some((
        "rtex-x86_64-apple-darwin.tar.gz",
        "92b13ed894041d7b60fc830817221d82dccbe5b98c1b9148fda42e8a84890c3d",
    )),
    (b"linux", b"aarch64") => Some((
        "rtex-aarch64-unknown-linux-gnu.tar.gz",
        "cde87d88ba176457aca5e2021e824248eada573b9167b5ac1992575fcffac8e1",
    )),
    (b"linux", b"x86_64") => Some((
        "rtex-x86_64-unknown-linux-gnu.tar.gz",
        "89a48e925c14430d6853d7f661dfa8713523c20ef12d5096fb900b269819d782",
    )),
    (b"windows", b"x86_64") => Some((
        "rtex-x86_64-pc-windows-msvc.zip",
        "16b39e1c326bd8252b438918b99c60df9248ff877b9360ac268521a5b7a01461",
    )),
    _ => None,
};

/// curl's options for every download: https only, redirects too (a proxy from https_proxy still
/// works), and a stalled connection given up rather than waited on for ever.
pub(super) const HTTPS_ONLY: [&str; 4] = ["--proto", "=https", "--proto-redir", "=https"];

/// curl, for a download that fails on an error page.
pub(super) fn curl() -> Command {
    let mut c = command("curl");
    c.args(HTTPS_ONLY).args([
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--retry",
        "2",
        "--connect-timeout",
        "15",
        "--speed-limit",
        "1024",
        "--speed-time",
        "60",
    ]);
    c
}

/// A file's SHA-256 or SHA-512, in hex.
pub(super) fn sha_hex<D: Digest>(file: &Path) -> std::io::Result<String> {
    Ok(D::digest(std::fs::read(file)?)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// What curl or tar said on failure, without its prefix: "Could not resolve host: github.com".
pub(super) fn said(stderr: &[u8]) -> String {
    String::from_utf8_lossy(stderr)
        .trim()
        .trim_start_matches("curl: ")
        .trim_start_matches(|c: char| c == '(' || c == ')' || c.is_ascii_digit() || c == ' ')
        .to_string()
}

fn dir() -> PathBuf {
    app_dir().join("rtex")
}

/// The app should fetch rtex: it finds none, or runs one of its own downloads that is older than
/// the pinned release (an rtex chosen in the settings, on PATH or in the app counts as is).
pub fn needs_download() -> bool {
    match find_binary() {
        None => true,
        Some(bin) => bin.starts_with(dir()) && pinned_in(&dir()).is_none(),
    }
}

/// The release the app pins, as its tag: `v0.0.12`.
pub fn rtex_tag() -> &'static str {
    RTEX_TAG
}

/// The pinned release's version: [0, 0, 12] for v0.0.12.
fn pinned() -> Vec<u32> {
    version(&format!("rtex-{}", RTEX_TAG.trim_start_matches('v'))).unwrap_or_default()
}

/// The pinned release's binary among the downloads in `dir`.
fn pinned_in(dir: &Path) -> Option<PathBuf> {
    versions_in(dir)
        .into_iter()
        .find(|(v, _)| *v == pinned())
        .map(|(_, bin)| bin)
}

/// The downloads in `dir` that have a binary, by version.
fn versions_in(dir: &Path) -> Vec<(Vec<u32>, PathBuf)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let v = version(&e.file_name().to_string_lossy())?;
            let bin = e.path().join("bin").join(exe("rtex"));
            bin.is_file().then_some((v, bin))
        })
        .collect()
}

/// Downloads other than the pinned release, removed once it is in (only the app's own folders,
/// rtex-<version>-<target>). At launch only: a running rtex reads its share/ beside its binary.
fn remove_older(dir: &Path) {
    for (v, bin) in versions_in(dir) {
        if v != pinned()
            && let Some(folder) = bin.parent().and_then(Path::parent)
        {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// The newest rtex downloaded (an older one serves while the pinned one downloads): each release
/// unpacks to rtex-<version>-<target>.
pub(super) fn downloaded() -> Option<PathBuf> {
    let found = versions_in(&dir());
    // the tests run the one the app has on this computer, and leave it as it is
    #[cfg(test)]
    let found = {
        let app = super::process::app_dir_in(super::process::home());
        [versions_in(&app.join("rtex")), found].concat()
    };
    found
        .into_iter()
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, bin)| bin)
}

/// 0.0.10 from rtex-0.0.10-aarch64-apple-darwin, as numbers (0.0.10 is newer than 0.0.9).
fn version(folder: &str) -> Option<Vec<u32>> {
    folder
        .strip_prefix("rtex-")?
        .split('-')
        .next()?
        .split('.')
        .map(|n| n.parse().ok())
        .collect()
}

/// Download and unpack rtex; its binary. Blocks: run it off the main thread.
pub fn download_rtex() -> Result<PathBuf, String> {
    let (asset, sha256) = BUILD.ok_or("rtex isn’t made for this kind of computer")?;
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    // another copy of the app getting it as well: this one waits, then finds it there
    let lock = std::fs::File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(lock_path())
        .map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    if let Some(bin) = pinned_in(&dir()) {
        return Ok(bin);
    }
    remove_partial();
    let work = dir().join(".download");
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let got = fetch(asset, sha256, &work);
    let _ = std::fs::remove_dir_all(&work);
    got
}

fn lock_path() -> PathBuf {
    dir().join(".download.lock")
}

/// Downloads a crash or a quit cut short, removed (not one another copy of the app is making).
pub(super) fn clean_leftovers() {
    if let Some(_lock) = try_lock(&lock_path()) {
        remove_partial();
        if pinned_in(&dir()).is_some() {
            remove_older(&dir());
        }
    }
}

/// A download now would replace an older rtex of the app's own (documents then restart on it).
pub fn upgrading() -> bool {
    needs_download() && downloaded().is_some()
}

fn remove_partial() {
    for e in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(".download") && e.path().is_dir() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

fn fetch(asset: &str, sha256: &str, work: &Path) -> Result<PathBuf, String> {
    let archive = work.join(asset);
    run(
        curl()
            .arg("-o")
            .arg(&archive)
            .arg(format!("{RELEASES}/{RTEX_TAG}/{asset}")),
        "download it",
    )?;
    unpack(&archive, sha256, work, &dir())
}

/// The rtex in `archive`, checked and unpacked through `work` into `into`; its binary.
fn unpack(archive: &Path, sha256: &str, work: &Path, into: &Path) -> Result<PathBuf, String> {
    if sha_hex::<Sha256>(archive).map_err(|e| e.to_string())? != sha256 {
        return Err("the download didn’t match rtex’s published checksum".into());
    }
    // tar reads zip files too (bsdtar, on macOS and Windows)
    run(
        command("tar").arg("-xf").arg(archive).arg("-C").arg(work),
        "unpack it",
    )?;
    let top = std::fs::read_dir(work)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.is_dir() && version(&p.file_name().unwrap_or_default().to_string_lossy()).is_some()
        })
        .ok_or("the download had no rtex in it")?;
    let dest = into.join(top.file_name().unwrap_or_default());
    if !dest.join("bin").join(exe("rtex")).is_file() {
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::rename(&top, &dest).map_err(|e| e.to_string())?;
    }
    let bin = dest.join("bin").join(exe("rtex"));
    if bin.is_file() {
        Ok(bin)
    } else {
        Err("the download had no rtex in it".into())
    }
}

/// `cmd` run to its end; what it said on failure.
fn run(cmd: &mut Command, what: &str) -> Result<(), String> {
    match cmd.stdin(std::process::Stdio::null()).output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(format!("couldn’t {what}: {}", said(&o.stderr))),
        Err(e) => Err(format!("couldn’t {what} ({e})")),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::path::Path;

    /// A downloads folder with rtex binaries for `versions` (and a partial download).
    fn downloads(name: &str, versions: &[&str]) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rtd-dl-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for v in versions {
            let bin = d.join(format!("rtex-{v}-aarch64-apple-darwin/bin"));
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join(super::exe("rtex")), "").unwrap();
        }
        std::fs::create_dir_all(d.join(".download")).unwrap();
        d
    }

    #[test]
    fn an_older_download_is_replaced_by_the_pinned_release() {
        let pinned = super::RTEX_TAG.trim_start_matches('v');
        let old = downloads("old", &["0.0.6"]);
        assert_eq!(
            super::pinned_in(&old),
            None,
            "0.0.6 alone: the pinned one is wanted"
        );
        let both = downloads("both", &["0.0.6", pinned]);
        let bin = super::pinned_in(&both).expect("the pinned one found");
        assert!(bin.to_string_lossy().contains(&format!("rtex-{pinned}-")));
        super::remove_older(&both);
        let left: Vec<String> = std::fs::read_dir(&both)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            left.iter().all(|f| !f.contains("0.0.6")),
            "older removed: {left:?}"
        );
        assert!(
            left.iter().any(|f| f.contains(pinned)),
            "pinned kept: {left:?}"
        );
        assert!(
            left.contains(&".download".to_string()),
            "nothing else touched: {left:?}"
        );
        for d in [old, both] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn versions_order_as_numbers() {
        let v = |s| super::version(s).unwrap();
        assert!(v("rtex-0.0.10-aarch64-apple-darwin") > v("rtex-0.0.9-aarch64-apple-darwin"));
        assert_eq!(v("rtex-1.2.3-x86_64-pc-windows-msvc"), vec![1, 2, 3]);
        assert!(super::version(".download-123").is_none());
    }

    /// Every pair of `args` consecutive in `cmd`'s arguments.
    pub(crate) fn has_args(cmd: &std::process::Command, args: &[[&str; 2]]) {
        let got: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        for pair in args {
            assert!(got.windows(2).any(|w| w == pair), "{pair:?} in {got:?}");
        }
    }

    #[test]
    fn every_download_is_https_only_and_gives_up_on_a_stalled_connection() {
        has_args(
            &super::curl(),
            &[
                ["--proto", "=https"],
                ["--proto-redir", "=https"],
                ["--connect-timeout", "15"],
                ["--speed-limit", "1024"],
                ["--speed-time", "60"],
            ],
        );
    }

    /// `archive` made, a tar.gz of the folder `top` with an empty `file` in it.
    pub(crate) fn pack(archive: &Path, top: &str, file: &str) {
        let from = archive.with_extension("from");
        let file = from.join(top).join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "").unwrap();
        let mut tar = super::command("tar");
        tar.arg("-czf").arg(archive).arg("-C").arg(&from).arg(top);
        assert!(tar.status().unwrap().success());
        std::fs::remove_dir_all(&from).unwrap();
    }

    #[test]
    fn a_download_that_does_not_match_is_not_unpacked() {
        let d = downloads("tampered", &[]);
        let (work, into) = (d.join(".download"), d.join("rtex"));
        std::fs::create_dir_all(&into).unwrap();
        let archive = work.join("rtex.tar.gz");
        let sum = || super::sha_hex::<sha2::Sha256>(&archive).unwrap();
        let in_dir = |d: &Path| std::fs::read_dir(d).unwrap().count();

        let bin = Path::new("bin").join(super::exe("rtex"));
        pack(&archive, "rtex-0.0.11-x", bin.to_str().unwrap());
        assert!(super::unpack(&archive, &"0".repeat(64), &work, &into).is_err());
        assert_eq!((in_dir(&work), in_dir(&into)), (1, 0), "unpacked");

        let got = super::unpack(&archive, &sum(), &work, &into).unwrap();
        assert_eq!(got, into.join("rtex-0.0.11-x").join(bin));
        assert!(got.is_file());

        pack(&archive, "rtex-0.0.12-x", "README");
        assert!(
            super::unpack(&archive, &sum(), &work, &into).is_err(),
            "no rtex in it"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_files_sha256_is_the_published_one() {
        let f = std::env::temp_dir().join(format!("rtd-sha256-{}", std::process::id()));
        std::fs::write(&f, "abc").unwrap();
        // FIPS 180-2's example
        assert_eq!(
            super::sha_hex::<sha2::Sha256>(&f).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_file(&f);
    }

    /// The pinned release fetched, checked and unpacked where the app looks, and it runs.
    /// `cargo test downloads_the_pinned_rtex -- --ignored` (online).
    #[test]
    #[ignore]
    fn downloads_the_pinned_rtex() {
        let bin = super::download_rtex().unwrap();
        assert_eq!(super::downloaded(), Some(bin.clone()));
        let out = std::process::Command::new(&bin)
            .arg("--help")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
