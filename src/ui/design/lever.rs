// The design check: the literal radii, text sizes, colours, shadows and animation durations left
// in the interface's code, counted against a baseline that only goes down. Each is to become a
// token of `design` or a colour of the theme; allow.txt lists those that stay, and why.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Radius,
    TextSize,
    Colour,
    Shadow,
    Motion,
}

impl Kind {
    const ALL: [Kind; 5] = [
        Kind::Radius,
        Kind::TextSize,
        Kind::Colour,
        Kind::Shadow,
        Kind::Motion,
    ];

    /// How a literal of the kind starts.
    fn patterns(self) -> &'static [&'static str] {
        match self {
            Kind::Radius => &[".rounded_", ".rounded(px("],
            Kind::TextSize => &[
                ".text_xs(",
                ".text_sm(",
                ".text_base(",
                ".text_lg(",
                ".text_xl(",
                ".text_2xl(",
                ".text_3xl(",
                ".text_size(px(",
            ],
            Kind::Colour => &["rgb(0x", "rgba(0x", "hsla(", "::white()", "::black()"],
            Kind::Shadow => &[".shadow_"],
            Kind::Motion => &["Duration::from_millis("],
        }
    }

    /// The count the design units start from. Lower it when the count falls; it never rises.
    fn baseline(self) -> usize {
        match self {
            Kind::Radius => 27,
            Kind::TextSize => 107,
            Kind::Colour => 3,
            Kind::Shadow => 3,
            Kind::Motion => 0,
        }
    }
}

/// The patterns that are a literal only with a digit after them: `hsla(h, …)` and
/// `from_millis(delay)` are worked out.
const DIGIT_AFTER: [&str; 2] = ["hsla(", "Duration::from_millis("];

/// A line where a timer waits: its duration is no motion.
fn on_a_timer(line: &str) -> bool {
    ["timer(", "sleep(", "elapsed()", "advance_clock("]
        .iter()
        .any(|t| line.contains(t))
}

fn hits(kind: Kind, line: &str) -> usize {
    if kind == Kind::Motion && on_a_timer(line) {
        return 0;
    }
    (kind.patterns().iter())
        .map(|pat| {
            (line.match_indices(pat))
                .filter(|(at, _)| {
                    let rest = &line[at + pat.len()..];
                    !DIGIT_AFTER.contains(pat) || rest.starts_with(|c: char| c.is_ascii_digit())
                })
                .count()
        })
        .sum()
}

/// An allow.txt entry: the lines of files under `path` that hold `text`.
struct Allowed {
    path: String,
    text: Option<String>,
}

fn allowed() -> Vec<Allowed> {
    let entries = include_str!("allow.txt").lines();
    (entries.filter(|l| !l.trim().is_empty() && !l.starts_with('#')))
        .map(|l| {
            let parts: Vec<&str> = l.split(" | ").map(str::trim).collect();
            let [path, text, why] = parts[..] else {
                panic!("allow.txt: `path | text | why`, not {l:?}");
            };
            assert!(!why.is_empty(), "allow.txt: {l:?} says why not");
            Allowed {
                path: path.into(),
                text: (!text.is_empty()).then(|| text.into()),
            }
        })
        .collect()
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = (std::fs::read_dir(dir).unwrap().flatten())
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// A file's lines that are not tests: none in an e2e folder or a tests.rs, and in any other file
/// those before its first test module.
fn code_lines<'a>(rel: &str, text: &'a str) -> Vec<&'a str> {
    if rel.contains("/e2e/") || rel.ends_with("/tests.rs") {
        return Vec::new();
    }
    let lines: Vec<&str> = text.lines().collect();
    let is_test = |l: &str| l.starts_with("#[cfg(") && l.contains("test");
    let test_mod = (0..lines.len()).find(|&i| {
        is_test(lines[i])
            && (lines[i + 1..].iter().map(|l| l.trim()))
                .find(|l| !l.starts_with("#["))
                .is_some_and(|l| l.contains("mod ") && l.ends_with('{'))
    });
    lines[..test_mod.unwrap_or(lines.len())].to_vec()
}

/// Per kind, per file under src/ui, the literals not allowed.
type Found = BTreeMap<Kind, BTreeMap<String, usize>>;

/// The literals in the interface's code, and how many lines each allow.txt entry let stand.
fn scan() -> (Found, Vec<usize>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rs_files(&root.join("src/ui"), &mut files);
    let allow = allowed();
    let mut used = vec![0; allow.len()];
    let mut found = Found::new();
    for path in files {
        let rel = crate::ui::slashed(path.strip_prefix(root).unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        for line in code_lines(&rel, &text) {
            for kind in Kind::ALL {
                let n = hits(kind, line);
                if n == 0 {
                    continue;
                }
                let lets = (allow.iter().enumerate()).find(|(_, a)| {
                    rel.starts_with(&a.path) && a.text.as_ref().is_none_or(|t| line.contains(t))
                });
                match lets {
                    Some((i, _)) => used[i] += 1,
                    None => {
                        *found
                            .entry(kind)
                            .or_default()
                            .entry(rel.clone())
                            .or_default() += n
                    }
                }
            }
        }
    }
    (found, used)
}

/// The literals per kind are at the baseline: a new one fails, and so does one taken out until
/// the baseline comes down with it. `cargo test design_tokens -- --nocapture` lists them by file.
#[test]
fn design_tokens_only_go_down() {
    let (found, used) = scan();
    let stale: Vec<String> = (allowed().iter().zip(&used))
        .filter(|(_, n)| **n == 0)
        .map(|(a, _)| format!("{} | {}", a.path, a.text.as_deref().unwrap_or_default()))
        .collect();
    assert!(stale.is_empty(), "allow.txt lets nothing stand: {stale:?}");
    let mut off = Vec::new();
    for kind in Kind::ALL {
        let files = found.get(&kind).cloned().unwrap_or_default();
        let total: usize = files.values().sum();
        println!("{kind:?}: {total}");
        for (file, n) in &files {
            println!("  {n:4}  {file}");
        }
        if total != kind.baseline() {
            off.push(format!("{kind:?} {total}, baseline {}", kind.baseline()));
        }
    }
    assert!(
        off.is_empty(),
        "above the baseline: use a token of ui::design or a theme colour; below: lower the \
         baseline in design/lever.rs to the count. {off:?}"
    );
}

/// The check counts each literal on a line, and not a token, a worked-out value, a timer or a test.
#[test]
fn the_check_finds_literals_and_leaves_the_rest() {
    assert_eq!(hits(Kind::Radius, "d.rounded_md().rounded(px(4.))"), 2);
    assert_eq!(hits(Kind::Radius, "d.rounded(cx.theme().radius)"), 0);
    assert_eq!(hits(Kind::TextSize, ".text_sm().text_size(px(13.))"), 2);
    assert_eq!(hits(Kind::TextSize, ".text_size(fs)"), 0);
    assert_eq!(
        hits(Kind::Colour, "rgb(0xffffff), hsla(0.0, 0., 0., 0.4)"),
        2
    );
    assert_eq!(
        hits(Kind::Colour, "fn hsla(c: Rgb) -> Hsla { hsla(palette(c)) }"),
        0
    );
    assert_eq!(hits(Kind::Colour, ".bg(gpui::white())"), 1);
    assert_eq!(hits(Kind::Shadow, ".shadow_md()"), 1);
    assert_eq!(
        hits(Kind::Motion, "Animation::new(Duration::from_millis(200))"),
        1
    );
    assert_eq!(hits(Kind::Motion, ".timer(Duration::from_millis(100))"), 0);
    assert_eq!(hits(Kind::Motion, "Duration::from_millis(delay)"), 0);
    let file = "fn a() { d.rounded_md() }\n#[cfg(test)]\nmod tests {\n    d.rounded_md()\n}\n";
    assert_eq!(code_lines("src/ui/a.rs", file).len(), 1);
    assert!(code_lines("src/ui/editor/e2e/a.rs", file).is_empty());
}
