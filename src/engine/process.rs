// The `rtex serve` child process: JSON commands on its stdin, a reader thread turning its stdout
// into messages. Also where rtex, its build files and TeX are found.
use super::protocol::{Msg, parse};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// The process groups of the rtex runs going now (each rtex with the LaTeX runs it starts).
static RUNNING: Mutex<Vec<u32>> = Mutex::new(vec![]);

/// The build folders whose rtex is shutting down: no other starts there until it has ended.
static CLOSING: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
static CLOSED: Condvar = Condvar::new();

/// A folder in `CLOSING`, out of it once dropped.
struct Closing(PathBuf);

impl Drop for Closing {
    fn drop(&mut self) {
        let mut closing = CLOSING.lock().unwrap();
        if let Some(i) = closing.iter().position(|b| *b == self.0) {
            closing.swap_remove(i);
        }
        CLOSED.notify_all();
    }
}

/// No rtex starts in `build` from now on: one launched there waits, and `sent` has what it is told.
#[cfg(test)]
pub fn hold(build: PathBuf) {
    CLOSING.lock().unwrap().push(build);
}

/// Every rtex stopped, with its LaTeX runs (the app is quitting, and its documents may not be
/// dropped before it exits).
pub fn stop_all() {
    for pgid in RUNNING.lock().unwrap().drain(..) {
        kill_group(pgid);
    }
}

/// Process group `pgid` ended: rtex and any lualatex it left running.
#[cfg(unix)]
pub(super) fn kill_group(pgid: u32) {
    let _ = Command::new("/bin/kill")
        .args(["-KILL", "--", &format!("-{pgid}")])
        .stderr(Stdio::null())
        .status();
}

/// Whether anything in process group `pgid` still runs.
#[cfg(unix)]
fn group_alive(pgid: u32) -> bool {
    Command::new("/bin/kill")
        .args(["-0", "--", &format!("-{pgid}")])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// (taskkill has ended the whole tree by the time it returns)
#[cfg(windows)]
fn group_alive(_: u32) -> bool {
    false
}

/// Windows has no process groups to signal: rtex's process tree ended instead.
#[cfg(windows)]
pub(super) fn kill_group(pid: u32) {
    let _ = command("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Sends `v` as one line in one write: straight into the pipe each of its pieces is a system call.
fn write_command(stdin: &mut impl Write, v: &Value) {
    if std::env::var_os("RTD_LOG").is_some() {
        eprintln!("-> {v}");
    }
    let _ = stdin.write_all(format!("{v}\n").as_bytes());
}

/// What sends commands to an engine's `stdin`, in the order given: from a thread, for the engine
/// takes a moment to start reading, and the pipe holds less than a paper.
fn commands(mut stdin: impl Write + Send + 'static) -> Sender<Value> {
    let (to, given) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for v in given {
            write_command(&mut stdin, &v);
        }
    });
    to
}

enum Proc {
    /// An older rtex is still ending in the build folder: the commands for when this one starts.
    Waiting(Vec<Value>),
    Running(Child, Sender<Value>),
    Ended,
}

pub struct Rtex {
    proc: Arc<Mutex<Proc>>,
    build: PathBuf,
    /// The file edited (relative to the root): the main file, or one it \input's.
    file: String,
    /// The main file's folder (relative to the root).
    main_dir: PathBuf,
    /// The other files as they were last given.
    given: HashMap<String, String>,
}

impl Rtex {
    /// Start `rtex serve` for editing `file` (relative to `root`) through `main`, the document
    /// that typesets it: `file` itself, or the main file that \input's it. Messages go to `tx`
    /// from a reader thread.
    pub fn start(
        root: &Path,
        main: &str,
        file: &str,
        tx: futures::channel::mpsc::UnboundedSender<Msg>,
    ) -> Result<Self, String> {
        Self::launch(root, main, file, tx, &build_dir(root, file), None)
    }

    /// While an older rtex is shutting down in `build`, this one starts (on a thread) once that
    /// has ended; what it is sent until then waits, and a failure to start comes as `Exited`.
    pub fn launch(
        root: &Path,
        main: &str,
        file: &str,
        tx: futures::channel::mpsc::UnboundedSender<Msg>,
        build: &Path,
        inputs: Option<&Path>,
    ) -> Result<Self, String> {
        let proc = if CLOSING.lock().unwrap().iter().any(|b| b == build) {
            let proc = Arc::new(Mutex::new(Proc::Waiting(vec![])));
            let (root, main, build) = (root.to_owned(), main.to_owned(), build.to_owned());
            let (inputs, shared) = (inputs.map(Path::to_owned), proc.clone());
            std::thread::spawn(move || {
                let closing = CLOSING.lock().unwrap();
                drop(CLOSED.wait_while(closing, |c| c.contains(&build)).unwrap());
                let mut proc = shared.lock().unwrap();
                // stopped before it started: nothing to run
                let Proc::Waiting(queued) = &*proc else {
                    return;
                };
                match Self::spawn(&root, &main, tx.clone(), &build, inputs.as_deref()) {
                    Ok((child, to)) => {
                        for v in queued {
                            let _ = to.send(v.clone());
                        }
                        *proc = Proc::Running(child, to);
                    }
                    Err(e) => {
                        *proc = Proc::Ended;
                        let _ = tx.unbounded_send(Msg::Exited(e));
                    }
                }
            });
            proc
        } else {
            let (child, to) = Self::spawn(root, main, tx, build, inputs)?;
            Arc::new(Mutex::new(Proc::Running(child, to)))
        };
        Ok(Self {
            proc,
            build: build.to_owned(),
            file: file.to_string(),
            main_dir: Path::new(main).parent().unwrap_or(Path::new("")).into(),
            given: HashMap::new(),
        })
    }

    /// The process itself, started now.
    fn spawn(
        root: &Path,
        main: &str,
        tx: futures::channel::mpsc::UnboundedSender<Msg>,
        build: &Path,
        inputs: Option<&Path>,
    ) -> Result<(Child, Sender<Value>), String> {
        let bin = find_binary().ok_or("rtex isn’t downloaded yet: the app gets it when it starts and is online. Or choose an rtex binary in Settings › Typesetting")?;
        let mut cmd = Command::new(&bin);
        let project = inputs.unwrap_or(root);
        let settings = super::project::Profile::load(project);
        let deps = super::project::directory(project).join("packages");
        if inputs.is_some() || deps.is_dir() {
            // A chapter wrapper lives outside the user's project. Keep the original
            // search path for packages, graphics and nested inputs.
            let mut paths = vec![PathBuf::from("."), project.to_owned()];
            if deps.is_dir() {
                paths.push(deps)
            }
            paths.extend(std::env::split_paths(
                &std::env::var_os("TEXINPUTS").unwrap_or_default(),
            ));
            paths.push(PathBuf::new());
            cmd.env(
                "TEXINPUTS",
                std::env::join_paths(paths).map_err(|e| e.to_string())?,
            );
        }
        // its own process group, so that rtex and its LaTeX runs end together
        #[cfg(unix)]
        cmd.process_group(0);
        let mut child = cmd
            .args(["serve", "--project"])
            .arg(root)
            .args(["--main", main])
            .arg("--build")
            .arg(build)
            .args(settings.args(SERVE_ARGS.read().unwrap().clone()))
            .current_dir(root)
            .env("PATH", tex_path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                format!(
                    "{} didn’t run ({e}). Choose another rtex binary in Settings › Typesetting",
                    bin.display()
                )
            })?;
        RUNNING.lock().unwrap().push(child.id());
        let to = commands(child.stdin.take().unwrap());
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let tail = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let tail2 = tail.clone();
        let log_tx = tx.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(stderr).lines().map_while(Result::ok) {
                let _ = log_tx.unbounded_send(Msg::Log(l.clone()));
                *tail2.lock().unwrap() = l;
            }
        });
        std::thread::spawn(move || {
            let log = std::env::var_os("RTD_LOG").is_some();
            for l in BufReader::new(stdout).lines().map_while(Result::ok) {
                // shortcut: an event cut at 1000 bytes (a layout's display lists run to megabytes),
                // a long diagnostic too; summarise per event if that hides errors
                let short = &l[..l.floor_char_boundary(1000)];
                if log {
                    eprintln!("<- {short}");
                }
                let _ = tx.unbounded_send(Msg::Log(short.to_string()));
                if let Some(m) = parse(&l)
                    && tx.unbounded_send(m).is_err()
                {
                    return;
                }
            }
            let _ = tx.unbounded_send(Msg::Exited(tail.lock().unwrap().clone()));
        });
        Ok((child, to))
    }

    /// Whether it has yet to start, the older rtex in its build folder still ending.
    #[cfg(test)]
    pub fn waiting(&self) -> bool {
        matches!(*self.proc.lock().unwrap(), Proc::Waiting(_))
    }

    /// What it was sent since this was last asked, its build folder being on `hold`.
    #[cfg(test)]
    pub fn sent(&mut self) -> Vec<Value> {
        match &mut *self.proc.lock().unwrap() {
            Proc::Waiting(queued) => std::mem::take(queued),
            _ => panic!("no rtex on hold"),
        }
    }

    fn send(&mut self, v: Value) {
        match &mut *self.proc.lock().unwrap() {
            Proc::Waiting(queued) => queued.push(v),
            Proc::Running(_, to) => {
                let _ = to.send(v);
            }
            Proc::Ended => {}
        }
    }

    /// Replace bytes [start, end) of the main file.
    pub fn edit(&mut self, start: usize, end: usize, text: &str) {
        let path = self.file.clone();
        self.send(json!({"cmd": "edit", "path": path, "start": start, "end": end, "text": text}));
    }

    /// The file edited made to read `text`, whatever it has on disk.
    pub fn set_edited(&mut self, text: &str) {
        self.make_output(&self.file);
        self.send(json!({"cmd": "set_document", "path": self.file, "text": text}));
    }

    /// The folder LaTeX writes the `.aux` of `path` in, once it is \include'd: the one it is in,
    /// as seen from the main file. rtex makes those seen from the project's top, which are others
    /// when the main file is in a folder, and the run fails.
    fn make_output(&self, path: &str) {
        let dir = Path::new(path).strip_prefix(&self.main_dir).ok();
        if let Some(dir) = dir.and_then(Path::parent) {
            for out in ["bg/pass-0", "bg/pass-1", "export"] {
                let _ = std::fs::create_dir_all(self.build.join(out).join(dir));
            }
        }
    }

    /// Another file of the document made to read `text`, whatever it has on disk: rtex keeps a copy
    /// of each, which it reads but once. False when that is what it was last given.
    pub fn give(&mut self, path: String, text: String) -> bool {
        if self.given.get(&path) == Some(&text) {
            return false;
        }
        self.make_output(&path);
        self.send(json!({"cmd": "set_document", "path": path, "text": text}));
        self.given.insert(path, text);
        true
    }

    /// Typeset the whole document to a PDF at `out`; answered by a PdfExported event.
    pub fn export_pdf(&mut self, out: &Path) {
        self.send(json!({"cmd": "export_pdf", "out": out}));
    }

    /// Run the full LaTeX compile now; answered by a LayoutUpdate.
    pub fn request_layout(&mut self) {
        self.send(json!({"cmd": "request_layout"}));
    }

    pub fn request_spans(&mut self) {
        let path = self.file.clone();
        self.send(json!({"cmd": "spans", "path": path}));
    }

    /// Shut down an `Rtex` session off the UI thread so its 300ms graceful-quit wait never stalls
    /// rendering. Its build folder is `CLOSING` from now until it and its LaTeX runs are gone.
    pub fn shutdown_async(rtex: Option<Self>) {
        let Some(rtex) = rtex else { return };
        CLOSING.lock().unwrap().push(rtex.build.clone());
        let closing = Closing(rtex.build.clone());
        let _ = std::thread::Builder::new()
            .name("rtex-shutdown".into())
            .spawn(move || {
                let _closing = closing;
                let pgid = match &*rtex.proc.lock().unwrap() {
                    Proc::Running(child, _) => Some(child.id()),
                    _ => None,
                };
                drop(rtex);
                // a killed LaTeX run can take a moment to go
                let until = Instant::now() + Duration::from_secs(1);
                while pgid.is_some_and(group_alive) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(10));
                }
            });
    }
}

impl Drop for Rtex {
    /// rtex asked to quit, given a moment to, then ended with whatever it started (a killed rtex
    /// used to leave its lualatex runs behind).
    fn drop(&mut self) {
        let proc = std::mem::replace(&mut *self.proc.lock().unwrap(), Proc::Ended);
        let Proc::Running(mut child, to) = proc else {
            return;
        };
        let _ = to.send(json!({"cmd": "quit"}));
        let until = Instant::now() + Duration::from_millis(300);
        while Instant::now() < until && matches!(child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let pgid = child.id();
        kill_group(pgid);
        let _ = child.kill();
        let _ = child.wait();
        RUNNING.lock().unwrap().retain(|p| *p != pgid);
    }
}

/// The rtex binary and the TeX folders from the settings (read from background threads too).
static CONFIG: std::sync::RwLock<(String, String)> =
    std::sync::RwLock::new((String::new(), String::new()));

pub fn configure(rtex_path: &str, tex_bin: &str) {
    *CONFIG.write().unwrap() = (rtex_path.to_string(), tex_bin.to_string());
}

/// More options for `rtex serve` (its fast-path budget, picture cache, diagnostics folder).
static SERVE_ARGS: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(vec![]);

pub fn configure_serve(args: Vec<String>) {
    *SERVE_ARGS.write().unwrap() = args;
}

/// The binary from the settings, else $RTEX_BIN, else `rtex` on PATH, else the copy inside the
/// app, else the newest one the app downloaded.
pub(super) fn find_binary() -> Option<PathBuf> {
    let configured = CONFIG.read().unwrap().0.clone();
    if !configured.is_empty() {
        return Some(configured.into());
    }
    if let Some(p) = std::env::var_os("RTEX_BIN") {
        return Some(p.into());
    }
    let exe = format!("rtex{}", std::env::consts::EXE_SUFFIX);
    if let Some(p) = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join(&exe))
            .find(|p| p.is_file())
    }) {
        return Some(p);
    }
    // the copy inside the app (scripts/dmg.sh puts it in Contents/Resources)
    if let Some(p) = std::env::current_exe()
        .ok()
        .and_then(|e| Some(e.parent()?.join("../Resources/rtex/bin").join(&exe)))
        .filter(|p| p.is_file())
    {
        return Some(p);
    }
    super::download::downloaded()
}

/// rtex's build files for one main file, kept out of the user's folder:
/// <cache>/realtime-tex-desktop/<hash>. Each open file has its own session, so its own folder.
pub fn build_dir(root: &Path, main: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (root, main).hash(&mut h);
    cache_dir().join(format!("realtime-tex-desktop/{:016x}", h.finish()))
}

/// Every build folder removed but those in `keep` (the open documents', in use by their rtex).
pub fn clear_build_cache(keep: &[PathBuf]) {
    clear_builds(&cache_dir().join("realtime-tex-desktop"), keep);
}

fn clear_builds(dir: &Path, keep: &[PathBuf]) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        // only what build_dir names: nothing else that may share the folder
        let build = name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit());
        if build && !keep.contains(&e.path()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

pub(super) fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

/// The home folder that all the app's own folders are in. The tests of a process have one of
/// their own, so that none writes, or tidies up, in the folders of the app the person uses.
#[cfg(not(test))]
pub(super) use home as own_home;

#[cfg(test)]
pub(super) fn own_home() -> PathBuf {
    static HOME: std::sync::LazyLock<(PathBuf, std::fs::File)> = std::sync::LazyLock::new(|| {
        let temp = std::env::temp_dir();
        // those of processes that have ended
        for e in std::fs::read_dir(&temp).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with("rtd-home-")
                && try_lock(&e.path().join("lock")).is_some()
            {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        let home = temp.join(format!("rtd-home-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let lock = try_lock(&home.join("lock")).expect("a home of its own");
        (home, lock)
    });
    HOME.0.clone()
}

/// A folder the environment names for apps' files, which in the tests is not theirs.
pub(super) fn own_env(name: &str) -> Option<PathBuf> {
    let dir = std::env::var_os(name).filter(|_| !cfg!(test));
    dir.map(PathBuf::from)
}

/// The app's own folder: its settings, its projects list, the rtex it downloaded.
pub fn app_dir() -> PathBuf {
    app_dir_in(own_home())
}

/// The same in `home`: in ~/Library/Application Support, %APPDATA%, ~/.config.
pub(super) fn app_dir_in(home: PathBuf) -> PathBuf {
    let data = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        own_env("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming"))
    } else {
        own_env("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"))
    };
    data.join("Realtime Tex Desktop")
}

/// Where apps keep files they can make again: ~/Library/Caches, %LOCALAPPDATA%, ~/.cache.
fn cache_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        own_home().join("Library/Caches")
    } else if cfg!(windows) {
        own_env("LOCALAPPDATA").unwrap_or_else(|| own_home().join("AppData/Local"))
    } else {
        own_env("XDG_CACHE_HOME").unwrap_or_else(|| own_home().join(".cache"))
    }
}

/// Where a TeX distribution puts lualatex when it is not on PATH (an app started from the
/// Finder or the desktop does not get the shell's PATH).
pub fn default_tex_bin() -> &'static str {
    if cfg!(target_os = "macos") {
        "/Library/TeX/texbin"
    } else {
        ""
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Os {
    Mac,
    Windows,
    Linux,
}

impl Os {
    pub(super) const THIS: Os = if cfg!(target_os = "macos") {
        Os::Mac
    } else if cfg!(windows) {
        Os::Windows
    } else {
        Os::Linux
    };
}

/// `name` as this system names a program: lualatex, lualatex.exe.
pub(super) fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// `program`, without a console window of its own on Windows.
pub(crate) fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// `path` (created if need be) locked for this process alone while the file is kept; none while
/// another holds it. The system frees it when the holder dies, so a crash leaves no stale lock.
pub(super) fn try_lock(path: &Path) -> Option<std::fs::File> {
    let file = std::fs::File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .ok()?;
    // a program this process is starting holds a copy of every open file until it runs, so a
    // lock just let go can look held for a moment: that is waited out, another holder is not
    let until = Instant::now() + Duration::from_millis(250);
    loop {
        match file.try_lock() {
            Ok(()) => return Some(file),
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(2))
            }
            Err(_) => return None,
        }
    }
}

/// Where the TeX in use came from, in the order they are preferred.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TexSource {
    /// A folder chosen in the settings.
    Settings,
    Path,
    /// Where a distribution installs itself (MacTeX, TeX Live, MiKTeX, TinyTeX, Homebrew…).
    Usual,
    /// The TeX Live the app installed.
    App,
}

/// A folder with both lualatex and kpsewhich: one TeX, whose programs agree on its files.
#[derive(Clone, Debug, PartialEq)]
pub struct TexCandidate {
    pub bin_dir: PathBuf,
    pub source: TexSource,
}

/// The TeX the pages typeset with: the first folder of the settings, PATH, the usual places and
/// the app's own TeX Live with both lualatex and kpsewhich.
pub fn find_tex() -> Option<TexCandidate> {
    let settings = CONFIG.read().unwrap().1.clone();
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    candidates([
        (
            TexSource::Settings,
            std::env::split_paths(&settings).collect(),
        ),
        (
            TexSource::Path,
            std::env::split_paths(&search_path()).collect(),
        ),
        (
            TexSource::Usual,
            usual_bins(Os::THIS, Path::new("/"), &home(), env),
        ),
        (
            TexSource::App,
            super::tex_install::own_tex_bin().into_iter().collect(),
        ),
    ])
    .into_iter()
    .next()
}

/// The folders of `groups` with both lualatex and kpsewhich, in order, each once.
fn candidates(groups: impl IntoIterator<Item = (TexSource, Vec<PathBuf>)>) -> Vec<TexCandidate> {
    let mut seen = std::collections::HashSet::new();
    groups
        .into_iter()
        .flat_map(|(source, dirs)| dirs.into_iter().map(move |d| (source, d)))
        .filter(|(_, d)| {
            !d.as_os_str().is_empty()
                && d.join(exe("lualatex")).is_file()
                && d.join(exe("kpsewhich")).is_file()
                && seen.insert(d.clone())
        })
        .map(|(source, bin_dir)| TexCandidate { bin_dir, source })
        .collect()
}

/// Where distributions put their programs when PATH does not say (an app started from the Finder
/// or the Start menu has a PATH of its own), newest TeX Live first. Absolute paths are under
/// `sys`, `/` but in tests.
fn usual_bins(
    os: Os,
    sys: &Path,
    home: &Path,
    env: impl Fn(&str) -> Option<PathBuf>,
) -> Vec<PathBuf> {
    let texlive = || expand(&sys.join("usr/local/texlive/*/bin/*"));
    match os {
        Os::Mac => [vec![sys.join("Library/TeX/texbin")], texlive()]
            .concat()
            .into_iter()
            .chain(expand(&home.join("Library/TinyTeX/bin/*")))
            .chain(["opt/homebrew/bin", "usr/local/bin", "opt/local/bin"].map(|d| sys.join(d)))
            .collect(),
        Os::Linux => [texlive(), expand(&home.join(".TinyTeX/bin/*"))].concat(),
        Os::Windows => {
            let miktex = |root: Option<PathBuf>| root.map(|r| r.join("MiKTeX/miktex/bin/x64"));
            // C: names the drive's current folder, C:\ its top
            let drive = env("SystemDrive").map(|d| {
                let mut d = d.into_os_string();
                d.push(std::path::MAIN_SEPARATOR_STR);
                PathBuf::from(d)
            });
            [
                miktex(env("LOCALAPPDATA").map(|d| d.join("Programs"))),
                miktex(env("ProgramFiles")),
            ]
            .into_iter()
            .flatten()
            .chain(
                drive
                    .into_iter()
                    .flat_map(|d| expand(&d.join("texlive/*/bin/*"))),
            )
            .chain(
                env("APPDATA")
                    .into_iter()
                    .flat_map(|d| expand(&d.join("TinyTeX/bin/*"))),
            )
            .collect()
        }
    }
}

/// The folders `pattern` names, a `*` standing for any name there; a `*`'s names from the last
/// (2026 before 2025).
fn expand(pattern: &Path) -> Vec<PathBuf> {
    pattern
        .components()
        .fold(vec![PathBuf::new()], |found, part| {
            if part.as_os_str() != "*" {
                return found.into_iter().map(|d| d.join(part)).collect();
            }
            found
                .iter()
                .flat_map(|d| {
                    let mut names: Vec<PathBuf> = std::fs::read_dir(d)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path())
                        .collect();
                    names.sort_by(|a, b| b.cmp(a));
                    names
                })
                .collect()
        })
}

/// PATH as the app got it, and on Windows as it is now: a TeX installed while the app runs puts
/// itself on the PATH in the registry, which the app's own PATH, fixed at launch, never sees.
fn search_path() -> std::ffi::OsString {
    #[allow(unused_mut)]
    let mut path = std::env::var_os("PATH").unwrap_or_default();
    #[cfg(windows)]
    for p in registry_paths() {
        path.push(";");
        path.push(p);
    }
    path
}

/// The system's PATH and the user's, from the registry, with their %VARIABLES% expanded.
#[cfg(windows)]
fn registry_paths() -> Vec<std::ffi::OsString> {
    use std::os::windows::ffi::OsStringExt;
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            key: isize,
            sub_key: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut u16,
            len: *mut u32,
        ) -> i32;
    }
    // HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER: sign-extended, as the system's headers make them
    const MACHINE: isize = 0x8000_0002u32 as i32 as isize;
    const USER: isize = 0x8000_0001u32 as i32 as isize;
    // any type; REG_EXPAND_SZ comes back expanded
    const RRF_RT_ANY: u32 = 0xffff;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    [
        (
            MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        ),
        (USER, "Environment"),
    ]
    .into_iter()
    .filter_map(|(key, sub)| {
        let (sub, name) = (wide(sub), wide("Path"));
        // an environment variable's longest
        let mut buf = vec![0u16; 32768];
        let mut len = (buf.len() * 2) as u32;
        let read = unsafe {
            RegGetValueW(
                key,
                sub.as_ptr(),
                name.as_ptr(),
                RRF_RT_ANY,
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                &mut len,
            )
        };
        (read == 0).then(|| {
            buf.truncate(len as usize / 2);
            while buf.last() == Some(&0) {
                buf.pop();
            }
            std::ffi::OsString::from_wide(&buf)
        })
    })
    .collect()
}

/// lualatex of the TeX in use.
pub fn find_lualatex() -> Option<PathBuf> {
    find_tex().map(|t| t.bin_dir.join(exe("lualatex")))
}

/// Whether rtex is where the app looks.
pub fn rtex_found() -> bool {
    find_binary().is_some_and(|p| p.is_file())
}

/// `kpsewhich <name>`: where TeX finds a file.
pub fn kpsewhich(name: &str) -> Option<PathBuf> {
    kpsewhich_all(&[name]).remove(name)
}

/// Where TeX keeps each of `names` that it has, by name, asked in one run: each run takes some
/// half a second, and a document's fonts need a score of files.
pub fn kpsewhich_all(names: &[&str]) -> std::collections::HashMap<String, PathBuf> {
    let run = || {
        command(find_tex()?.bin_dir.join(exe("kpsewhich")))
            .args(names)
            .stdin(Stdio::null())
            .output()
            .ok()
    };
    // (it fails when any name is not found, and still prints the others)
    let out = run().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    out.iter()
        .flat_map(|s| s.lines())
        .filter_map(|l| {
            let path = PathBuf::from(l.trim());
            let name = path.file_name()?.to_str()?.to_string();
            names.contains(&name.as_str()).then_some((name, path))
        })
        .collect()
}

/// PATH for rtex and its LaTeX runs: the TeX in use first, so that every TeX program is its
/// own, then the settings' folders (several: separated as PATH separates them), PATH, and on the
/// Mac MacTeX's and Homebrew's, which an app launched from the Finder does not inherit.
pub fn tex_path() -> std::ffi::OsString {
    let extra = CONFIG.read().unwrap().1.clone();
    let mut dirs: Vec<PathBuf> = find_tex().map(|t| t.bin_dir).into_iter().collect();
    dirs.extend(std::env::split_paths(&extra));
    dirs.extend(std::env::split_paths(&search_path()));
    if cfg!(target_os = "macos") {
        dirs.extend(
            ["/Library/TeX/texbin", "/usr/local/bin", "/opt/homebrew/bin"].map(PathBuf::from),
        );
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| !d.as_os_str().is_empty() && seen.insert(d.clone()));
    std::env::join_paths(dirs).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{Os, TexCandidate, TexSource, candidates, clear_builds, try_lock, usual_bins};
    use std::path::{Path, PathBuf};

    #[test]
    fn a_command_goes_to_the_engine_as_one_line_in_one_write() {
        struct Pipe(Vec<Vec<u8>>);
        impl std::io::Write for Pipe {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.push(bytes.to_vec());
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut pipe = Pipe(vec![]);
        let text = "a \"quoted\" word\n\\section{é}\n".repeat(100);
        let v = serde_json::json!({"cmd": "set_document", "text": text});
        super::write_command(&mut pipe, &v);
        assert_eq!(pipe.0.len(), 1);
        let line = pipe.0[0].strip_suffix(b"\n").expect("a whole line");
        assert!(!line.contains(&b'\n'));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(line).unwrap(),
            v
        );
    }

    #[test]
    fn commands_do_not_wait_for_an_engine_that_is_not_reading() {
        let (mut reads, stdin) = std::io::pipe().unwrap();
        let to = super::commands(stdin);
        // more than any pipe holds
        let text = "x".repeat(1 << 20);
        for n in 0..3 {
            to.send(serde_json::json!({"n": n, "text": text})).unwrap();
        }
        // (they were taken with nothing read of them yet: a write here would not have come back)
        drop(to);
        let mut got = String::new();
        std::io::Read::read_to_string(&mut reads, &mut got).unwrap();
        let order: Vec<i64> = got
            .lines()
            .map(|l| {
                let v: serde_json::Value = serde_json::from_str(l).unwrap();
                assert_eq!(v["text"], *text);
                v["n"].as_i64().unwrap()
            })
            .collect();
        assert_eq!(order, [0, 1, 2]);
    }

    /// A stand-in for rtex that will not quit, with a run of its own going.
    #[cfg(unix)]
    #[test]
    fn a_new_engine_waits_for_the_old_one_and_its_runs() {
        use super::{CLOSED, CLOSING, Proc, Rtex, commands, group_alive, kill_group};
        use std::io::BufRead;
        use std::os::unix::process::CommandExt;
        use std::time::{Duration, Instant};
        /// Nothing started here outlives the test, however it ends.
        struct Group(u32);
        impl Drop for Group {
            fn drop(&mut self) {
                kill_group(self.0);
            }
        }
        const LONG: Duration = Duration::from_secs(20);
        let build = scratch("closing");
        let mut child = std::process::Command::new("sh")
            .args(["-c", "sleep 60 & echo started; wait"])
            .process_group(0)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let group = Group(child.id());
        let mut started = String::new();
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        out.read_line(&mut started).unwrap();
        assert_eq!(started, "started\n");

        let to = commands(child.stdin.take().unwrap());
        let old = Rtex {
            proc: std::sync::Arc::new(std::sync::Mutex::new(Proc::Running(child, to))),
            build: build.clone(),
            file: "main.tex".into(),
            main_dir: PathBuf::new(),
            given: Default::default(),
        };
        // held, the old engine cannot end before the new one is asked for
        let proc = old.proc.clone();
        let held = proc.lock().unwrap();
        Rtex::shutdown_async(Some(old));
        let (tx, _rx) = futures::channel::mpsc::unbounded();
        let waits = Rtex::launch(&build, "main.tex", "main.tex", tx, &build, None)
            .is_ok_and(|new| new.waiting());
        drop(held);
        assert!(waits, "two engines in one build folder");

        let closing = CLOSING.lock().unwrap();
        let (closing, limit) = CLOSED
            .wait_timeout_while(closing, LONG, |c| c.contains(&build))
            .unwrap();
        drop(closing);
        assert!(!limit.timed_out(), "no engine can start here any more");
        let ended = unsafe { libc::kill(group.0 as i32, 0) } != 0;
        assert!(ended, "a new engine could start beside the old one");
        let until = Instant::now() + LONG;
        while group_alive(group.0) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!group_alive(group.0), "its run is still going");
        let _ = std::fs::remove_dir_all(&build);
    }

    /// A TeX's bin folder under `root`: lualatex, and kpsewhich unless `half`.
    fn tex_at(root: &Path, dir: &str, half: bool) -> PathBuf {
        let d = root.join(dir);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(super::exe("lualatex")), "").unwrap();
        if !half {
            std::fs::write(d.join(super::exe("kpsewhich")), "").unwrap();
        }
        d
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rtd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn found(os: Os, root: &Path, env: &[(&str, &str)]) -> Vec<PathBuf> {
        let env: Vec<(String, PathBuf)> = env
            .iter()
            .map(|(k, v)| (k.to_string(), root.join(v)))
            .collect();
        let dirs = usual_bins(os, root, &root.join("home"), |k| {
            env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        });
        candidates([(TexSource::Usual, dirs)])
            .into_iter()
            .map(|c| c.bin_dir)
            .collect()
    }

    #[test]
    fn the_mac_finds_mactex_then_tex_live_newest_first_then_tinytex_and_the_package_managers() {
        let r = scratch("mac-tex");
        let texbin = tex_at(&r, "Library/TeX/texbin", false);
        let tl2025 = tex_at(&r, "usr/local/texlive/2025/bin/universal-darwin", false);
        let tl2026 = tex_at(&r, "usr/local/texlive/2026/bin/universal-darwin", false);
        let tiny = tex_at(&r, "home/Library/TinyTeX/bin/universal-darwin", false);
        let ports = tex_at(&r, "opt/local/bin", false);
        tex_at(&r, "opt/homebrew/bin", true);
        assert_eq!(
            found(Os::Mac, &r, &[]),
            [texbin, tl2026, tl2025, tiny, ports],
            "a folder with lualatex but no kpsewhich is not a TeX"
        );
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn linux_finds_tex_live_newest_first_then_tinytex() {
        let r = scratch("linux-tex");
        let tl2024 = tex_at(&r, "usr/local/texlive/2024/bin/x86_64-linux", false);
        let tl2026 = tex_at(&r, "usr/local/texlive/2026/bin/x86_64-linux", false);
        let tiny = tex_at(&r, "home/.TinyTeX/bin/x86_64-linux", false);
        assert_eq!(found(Os::Linux, &r, &[]), [tl2026, tl2024, tiny]);
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn windows_finds_miktex_for_the_user_and_for_all_then_tex_live_then_tinytex() {
        let r = scratch("windows-tex");
        let env = [
            ("LOCALAPPDATA", "local"),
            ("ProgramFiles", "programs"),
            ("SystemDrive", "c"),
            ("APPDATA", "roaming"),
        ];
        let user = tex_at(&r, "local/Programs/MiKTeX/miktex/bin/x64", false);
        let all = tex_at(&r, "programs/MiKTeX/miktex/bin/x64", false);
        let tl2025 = tex_at(&r, "c/texlive/2025/bin/windows", false);
        let tl2026 = tex_at(&r, "c/texlive/2026/bin/windows", false);
        let tiny = tex_at(&r, "roaming/TinyTeX/bin/windows", false);
        assert_eq!(
            found(Os::Windows, &r, &env),
            [user, all, tl2026, tl2025, tiny]
        );
        assert_eq!(found(Os::Windows, &r, &[]), Vec::<PathBuf>::new());
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn the_settings_win_over_path_and_path_over_the_usual_places_each_folder_once() {
        let r = scratch("tex-order");
        let (mine, on_path, usual) = (
            tex_at(&r, "mine", false),
            tex_at(&r, "path", false),
            tex_at(&r, "usual", false),
        );
        let half = tex_at(&r, "half", true);
        let got = candidates([
            (TexSource::Settings, vec![half, mine.clone()]),
            (TexSource::Path, vec![on_path.clone(), mine.clone()]),
            (TexSource::Usual, vec![usual.clone()]),
        ]);
        assert_eq!(
            got,
            [
                TexCandidate {
                    bin_dir: mine,
                    source: TexSource::Settings
                },
                TexCandidate {
                    bin_dir: on_path,
                    source: TexSource::Path
                },
                TexCandidate {
                    bin_dir: usual,
                    source: TexSource::Usual
                },
            ]
        );
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn a_lock_is_one_holders_until_dropped_and_a_leftover_file_is_no_lock() {
        let r = scratch("lock");
        let path = r.join("texlive.lock");
        std::fs::write(&path, "4242").unwrap();
        let held = try_lock(&path).expect("a lock file nobody holds is free");
        assert!(try_lock(&path).is_none(), "held, it is not given twice");
        drop(held);
        assert!(
            try_lock(&path).is_some(),
            "free again once its holder is gone"
        );
        let _ = std::fs::remove_dir_all(&r);
    }

    /// As the copy of it that a program being started has for a moment.
    #[test]
    fn a_lock_let_go_a_moment_later_is_waited_for() {
        let r = scratch("lock-wait");
        let path = r.join("texlive.lock");
        let waited_for = || {
            let held = try_lock(&path).unwrap();
            let holder = std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(20));
                drop(held);
            });
            let got = try_lock(&path).is_some();
            holder.join().unwrap();
            got
        };
        // (again should the holder's thread stall for longer than a lock is waited for)
        assert!((0..5).any(|_| waited_for()), "taken for held");
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn clearing_keeps_the_open_documents_builds_and_what_is_not_a_build() {
        let dir = std::env::temp_dir().join(format!("rtd-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["0123456789abcdef", "fedcba9876543210", "texlive"] {
            std::fs::create_dir_all(dir.join(d).join("bg")).unwrap();
        }
        clear_builds(&dir, &[dir.join("fedcba9876543210")]);
        assert!(
            !dir.join("0123456789abcdef").exists(),
            "a closed document's build goes"
        );
        assert!(dir.join("fedcba9876543210").exists(), "an open one's stays");
        assert!(dir.join("texlive").exists(), "not a build folder");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
