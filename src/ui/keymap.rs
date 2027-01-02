// The keyboard shortcuts you can change: every command with its default key and where it
// works, the overrides from the settings applied over them, and recording a new key from the
// Settings window. Plain editing keys (arrows, Enter, Backspace, Delete, Tab, Escape, ⌘C ⌘X
// ⌘V ⌘A) stay fixed; they are bound with the editor, and with the project panel's lists.
use crate::ui::actions::*;
use crate::ui::settings::{AppSettings, SPELL_AVAILABLE};
use gpui_kit::component::input::{Redo, Undo};
use gpui_kit::*;

/// A command with a shortcut.
pub struct Command {
    /// Its name in the settings file.
    pub id: &'static str,
    pub group: &'static str,
    pub label: &'static str,
    /// The key contexts it is bound in (None: anywhere).
    pub contexts: &'static [Option<&'static str>],
    /// Its default key, as this platform has it.
    pub key: String,
    pub action: fn() -> Box<dyn Action>,
}

const ANY: &[Option<&str>] = &[None];
/// The key context around everything in a project window.
pub const WINDOW: &str = "Workspace";
/// Anywhere too, but a text field's own use of the key comes first (⌘[ and ⌘] indent there).
const UNDER_FIELDS: &[Option<&str>] = &[Some(WINDOW)];
const PAGES: &[Option<&str>] = &[Some("Caret")];
/// Among the rows of the project panel's lists, and of its file tree alone: a field there (a name
/// being typed) keeps its own keys.
pub const ROWS: &str = "Rows && !Input";
pub const FILES: &str = "Files && !Input";
const LISTS: &[Option<&str>] = &[Some(ROWS)];
const TREE: &[Option<&str>] = &[Some(FILES)];
const HEADINGS: &[Option<&str>] = &[Some("Outline && !Input")];
const BOTH: &[Option<&str>] = &[Some("Caret"), Some("Pages")];

macro_rules! cmd {
    ($id:literal, $group:literal, $label:literal, $ctx:expr, $key:expr, $action:expr) => {
        Command {
            id: $id,
            group: $group,
            label: $label,
            contexts: $ctx,
            key: default_key($key),
            action: || Box::new($action),
        }
    };
}

/// Every command you can give a shortcut, in the order the settings list them.
pub fn commands() -> Vec<Command> {
    let mut all = vec![
        cmd!(
            "new-project",
            "File",
            "New Project",
            ANY,
            "cmd-shift-n",
            NewProject
        ),
        cmd!("open", "File", "Open", ANY, "cmd-o", OpenProject),
        cmd!("save", "File", "Save", ANY, "cmd-s", Save),
        cmd!("close-tab", "File", "Close Tab", ANY, "cmd-w", CloseTab),
        cmd!("export", "File", "Export PDF", ANY, "cmd-alt-e", Export),
        cmd!(
            "recompile",
            "File",
            "Recompile",
            ANY,
            "cmd-shift-r",
            Recompile
        ),
        cmd!("settings", "File", "Settings", ANY, "cmd-,", OpenSettings),
        #[cfg(target_os = "macos")]
        cmd!(
            "hide-app",
            "File",
            "Hide Realtime Tex Desktop",
            ANY,
            "cmd-h",
            HideApp
        ),
        cmd!("quit", "File", "Quit", ANY, "cmd-q", Quit),
        cmd!("undo", "Edit", "Undo", ANY, "cmd-z", Undo),
        cmd!("redo", "Edit", "Redo", ANY, "cmd-shift-z", Redo),
        cmd!(
            "paste-plain",
            "Edit",
            "Paste as Plain Text",
            PAGES,
            "cmd-shift-v",
            PastePlain
        ),
        cmd!("find", "Edit", "Find", BOTH, "cmd-f", OpenFind),
        cmd!(
            "replace",
            "Edit",
            "Find and Replace",
            BOTH,
            "cmd-alt-f",
            OpenReplace
        ),
        cmd!("find-next", "Edit", "Find Next", BOTH, "cmd-g", FindNext),
        cmd!(
            "search-project",
            "Edit",
            "Search Project",
            ANY,
            "cmd-shift-f",
            SearchProject
        ),
        cmd!(
            "next-misspelling",
            "Edit",
            "Next Misspelled Word",
            BOTH,
            "cmd-;",
            NextMisspelling
        ),
        cmd!(
            "find-previous",
            "Edit",
            "Find Previous",
            BOTH,
            "cmd-shift-g",
            FindPrev
        ),
        cmd!("math", "Insert", "Formula", PAGES, "cmd-m", InsertMath),
        cmd!(
            "add-block",
            "Insert",
            "Add Below",
            BOTH,
            "cmd-enter",
            AddBlock
        ),
        cmd!("link", "Insert", "Link", PAGES, "cmd-k", InsertLink),
        cmd!("picture", "Insert", "Picture", PAGES, "", InsertPicture),
        cmd!("table", "Insert", "Table", PAGES, "", InsertTable),
        cmd!("equation", "Insert", "Equation", PAGES, "", InsertEquation),
        cmd!("footnote", "Insert", "Footnote", PAGES, "", InsertFootnote),
        cmd!(
            "cross-reference",
            "Insert",
            "Cross-reference",
            PAGES,
            "",
            InsertCrossReference
        ),
        cmd!("citation", "Insert", "Citation", PAGES, "", InsertCitation),
        cmd!(
            "page-break",
            "Insert",
            "Page Break",
            PAGES,
            "",
            InsertPageBreak
        ),
        cmd!(
            "move-up",
            "Edit",
            "Move Paragraph Up",
            PAGES,
            "ctrl-shift-up",
            MoveParagraphUp
        ),
        cmd!(
            "move-down",
            "Edit",
            "Move Paragraph Down",
            PAGES,
            "ctrl-shift-down",
            MoveParagraphDown
        ),
        cmd!(
            "move-block-up",
            "Edit",
            "Move Selected Blocks Up",
            &[Some("Pages")],
            "ctrl-shift-up",
            MoveBlockUp
        ),
        cmd!(
            "move-block-down",
            "Edit",
            "Move Selected Blocks Down",
            &[Some("Pages")],
            "ctrl-shift-down",
            MoveBlockDown
        ),
        cmd!(
            "duplicate",
            "Edit",
            "Duplicate Selected Blocks",
            &[Some("Pages")],
            "cmd-d",
            DuplicateBlock
        ),
        cmd!("bold", "Format", "Bold", PAGES, "cmd-b", FormatBold),
        cmd!("italic", "Format", "Italic", PAGES, "cmd-i", FormatItalic),
        cmd!(
            "underline",
            "Format",
            "Underline",
            PAGES,
            "cmd-u",
            FormatUnderline
        ),
        cmd!(
            "bigger",
            "Format",
            "Bigger Text",
            PAGES,
            "cmd-shift-.",
            FontBigger
        ),
        cmd!(
            "smaller",
            "Format",
            "Smaller Text",
            PAGES,
            "cmd-shift-,",
            FontSmaller
        ),
        cmd!(
            "heading-1",
            "Format",
            "Section",
            PAGES,
            "cmd-alt-1",
            Heading1
        ),
        cmd!(
            "heading-2",
            "Format",
            "Subsection",
            PAGES,
            "cmd-alt-2",
            Heading2
        ),
        cmd!(
            "heading-3",
            "Format",
            "Subsubsection",
            PAGES,
            "cmd-alt-3",
            Heading3
        ),
        cmd!(
            "align-left",
            "Format",
            "Align Left",
            PAGES,
            "cmd-l",
            AlignLeft
        ),
        cmd!(
            "align-center",
            "Format",
            "Center",
            PAGES,
            "cmd-e",
            AlignCenter
        ),
        cmd!(
            "align-right",
            "Format",
            "Align Right",
            PAGES,
            "cmd-r",
            AlignRight
        ),
        cmd!("justify", "Format", "Justify", PAGES, "cmd-j", AlignJustify),
        cmd!("zoom-in", "View", "Zoom In", ANY, "cmd-=", ZoomIn),
        cmd!("zoom-out", "View", "Zoom Out", ANY, "cmd--", ZoomOut),
        cmd!("zoom-reset", "View", "Actual Size", ANY, "cmd-0", ZoomReset),
        cmd!(
            "project-panel",
            "View",
            "Show or Hide Project Panel",
            ANY,
            "cmd-\\",
            ToggleSidebar
        ),
        cmd!(
            "inspector",
            "View",
            "Show or Hide Sidebar",
            ANY,
            "cmd-alt-\\",
            ToggleInspector
        ),
        cmd!(
            "terminal",
            "View",
            "Show or Hide Terminal",
            ANY,
            "ctrl-`",
            ToggleTerminal
        ),
        cmd!(
            "source",
            "View",
            "Switch Visual / Source",
            ANY,
            "cmd-shift-e",
            ToggleSource
        ),
        cmd!(
            "commands",
            "Go",
            "Command Palette",
            ANY,
            "cmd-shift-p",
            CommandPalette
        ),
        cmd!("quick-open", "Go", "Quick Open", ANY, "cmd-p", QuickOpen),
        cmd!("go-page", "Go", "Go to Page", ANY, "cmd-alt-g", GoToPage),
        cmd!(
            "next-part",
            "Go",
            "Next Part of the Window",
            ANY,
            "f6",
            NextRegion
        ),
        cmd!(
            "previous-part",
            "Go",
            "Previous Part of the Window",
            ANY,
            "shift-f6",
            PreviousRegion
        ),
        cmd!("back", "Go", "Go Back", UNDER_FIELDS, "cmd-[", GoBack),
        cmd!(
            "save-checkpoint",
            "File",
            "Save Checkpoint…",
            ANY,
            "",
            SaveCheckpoint
        ),
        cmd!(
            "versions",
            "File",
            "Version History…",
            ANY,
            "",
            VersionHistory
        ),
        cmd!(
            "health",
            "File",
            "Document Health…",
            ANY,
            "",
            DocumentHealth
        ),
        cmd!(
            "paste-spreadsheet",
            "Insert",
            "Paste Spreadsheet Cells",
            ANY,
            "",
            PasteSpreadsheet
        ),
        cmd!(
            "save-content",
            "Insert",
            "Save Content Block…",
            ANY,
            "",
            SaveContent
        ),
        cmd!(
            "library",
            "Insert",
            "Content Library…",
            ANY,
            "",
            ContentLibrary
        ),
        cmd!(
            "thumbnails",
            "View",
            "Page Thumbnails",
            ANY,
            "",
            PageThumbnails
        ),
        cmd!(
            "review-changes",
            "Edit",
            "Review Changes…",
            ANY,
            "",
            ReviewChanges
        ),
        cmd!(
            "set-reviewer",
            "Edit",
            "Set Reviewer ID…",
            ANY,
            "",
            SetReviewer
        ),
        cmd!(
            "start-thread",
            "Edit",
            "New Comment Thread…",
            ANY,
            "",
            StartThread
        ),
        cmd!(
            "show-threads",
            "Edit",
            "Comment Threads…",
            ANY,
            "",
            ShowThreads
        ),
        cmd!("git-diff", "File", "Git Diff…", ANY, "", GitDiff),
        cmd!(
            "git-history",
            "File",
            "Git File History…",
            ANY,
            "",
            GitHistory
        ),
        cmd!(
            "git-conflicts",
            "File",
            "Resolve Git Conflicts…",
            ANY,
            "",
            GitConflicts
        ),
        cmd!(
            "git-stage",
            "File",
            "Mark File Resolved…",
            ANY,
            "",
            GitStage
        ),
        cmd!(
            "forward",
            "Go",
            "Go Forward",
            UNDER_FIELDS,
            "cmd-]",
            GoForward
        ),
        cmd!(
            "bookmark",
            "Go",
            "Toggle Bookmark",
            ANY,
            "cmd-alt-b",
            ToggleBookmark
        ),
        cmd!(
            "bookmarks",
            "Go",
            "Show Bookmarks",
            ANY,
            "cmd-alt-shift-b",
            ShowBookmarks
        ),
        cmd!(
            "panel-filter",
            "Project Panel",
            "Find a File or Heading",
            LISTS,
            "cmd-f",
            FilterRows
        ),
        cmd!(
            "panel-rename",
            "Project Panel",
            "Rename",
            LISTS,
            "f2",
            RenameRow
        ),
        cmd!(
            "heading-promote",
            "Project Panel",
            "Promote Heading",
            HEADINGS,
            // as Word's outline
            "alt-shift-left",
            PromoteHeading
        ),
        cmd!(
            "heading-demote",
            "Project Panel",
            "Demote Heading",
            HEADINGS,
            "alt-shift-right",
            DemoteHeading
        ),
        cmd!(
            "section-up",
            "Project Panel",
            "Move Section Up",
            HEADINGS,
            "alt-shift-up",
            MoveSectionUp
        ),
        cmd!(
            "section-down",
            "Project Panel",
            "Move Section Down",
            HEADINGS,
            "alt-shift-down",
            MoveSectionDown
        ),
        cmd!(
            "files-duplicate",
            "Project Panel",
            "Duplicate Files",
            TREE,
            "cmd-d",
            DuplicateFiles
        ),
        cmd!(
            "files-trash",
            "Project Panel",
            "Move Files to Trash",
            TREE,
            // as Finder, and as Explorer and the Linux file managers
            if cfg!(target_os = "macos") {
                "cmd-backspace"
            } else {
                "delete"
            },
            TrashFiles
        ),
    ];
    // (the spelling command is for where there is a checker to ask)
    all.retain(|c| c.id != "next-misspelling" || SPELL_AVAILABLE);
    all
}

/// Does `c` work wherever the focus is in a project window?
pub fn anywhere(c: &Command) -> bool {
    c.contexts == ANY || c.contexts == UNDER_FIELDS
}

/// The key `c` has now: the settings' override (empty: none), else its default.
pub fn key_of(c: &Command, cx: &App) -> String {
    AppSettings::get(cx)
        .shortcuts
        .get(c.id)
        .cloned()
        .unwrap_or_else(|| c.key.clone())
}

/// `key` bound to `action` in each of `contexts` (a key that does not parse binds nothing).
fn bind_action(
    key: &str,
    contexts: &[Option<&str>],
    action: impl Fn() -> Box<dyn Action>,
    cx: &mut App,
) {
    if key.is_empty() {
        return;
    }
    let bindings: Vec<KeyBinding> = contexts
        .iter()
        .filter_map(|ctx| {
            let pred = match ctx {
                Some(c) => Some(std::rc::Rc::new(KeyBindingContextPredicate::parse(c).ok()?)),
                None => None,
            };
            KeyBinding::load(key, action(), pred, false, None, cx).ok()
        })
        .collect();
    cx.bind_keys(bindings);
}

fn bind(c: &Command, key: &str, cx: &mut App) {
    bind_action(key, c.contexts, c.action, cx);
}

/// `key` doing nothing where `c` works: what it was bound to there stops.
fn silence(c: &Command, key: &str, cx: &mut App) {
    bind_action(key, c.contexts, || Box::new(NoAction), cx);
}

/// Bind every command to its key (at launch, after the settings are read).
pub fn bind_all(cx: &mut App) {
    for c in commands() {
        bind(&c, &key_of(&c, cx), cx);
    }
    // the + beside = zooms in too
    cx.bind_keys([KeyBinding::new(fixed_key("cmd-+"), ZoomIn, None)]);
}

/// Give command `id` key `key` (empty: none), saved; its old key stops working at once and the
/// new one starts. Later bindings win, so this layers over what is bound.
pub fn set_key(id: &str, key: &str, cx: &mut App) {
    let Some(c) = commands().into_iter().find(|c| c.id == id) else {
        return;
    };
    let old = key_of(&c, cx);
    let key = key.to_string();
    AppSettings::set(cx, |s| {
        if key == c.key {
            s.shortcuts.remove(c.id);
        } else {
            s.shortcuts.insert(c.id.to_string(), key.clone());
        }
    });
    if old != key {
        silence(&c, &old, cx);
        // another command that kept the old key gets it back (it was shared, as the two
        // move-up commands share theirs in different contexts)
        let sharing: Vec<Command> = commands()
            .into_iter()
            .filter(|o| o.id != c.id && key_of(o, cx) == old)
            .collect();
        for other in &sharing {
            bind(other, &old, cx);
        }
    }
    bind(&c, &key, cx);
}

/// Every command its default key again.
pub fn reset_all(cx: &mut App) {
    let changed: Vec<String> = AppSettings::get(cx).shortcuts.keys().cloned().collect();
    for id in changed {
        if let Some(c) = commands().into_iter().find(|c| c.id == id) {
            set_key(&id, &c.key, cx);
        }
    }
}

/// The command other than `id` that has `key` where `id` works, if any.
pub fn clash<'a>(id: &str, key: &str, all: &'a [Command], cx: &App) -> Option<&'a Command> {
    let me = all.iter().find(|c| c.id == id)?;
    // where both work: the same context, or either anywhere (so the move-up commands for the
    // caret and for selected blocks share a key without clashing)
    let overlap = |o: &Command| {
        anywhere(o) || anywhere(me) || o.contexts.iter().any(|c| me.contexts.contains(c))
    };
    all.iter()
        .find(|o| o.id != id && !key.is_empty() && key_of(o, cx) == key && overlap(o))
}

/// The editing keys, which mean the same in every field and on the pages: no command takes them.
const FIXED: &[(&str, &str)] = &[
    ("cmd-c", "Copy"),
    ("cmd-x", "Cut"),
    ("cmd-v", "Paste"),
    ("cmd-a", "Select All"),
    ("cmd-z", "Undo"),
    ("cmd-shift-z", "Redo"),
    ("alt-left", "Back a Word"),
    ("alt-right", "On a Word"),
    ("cmd-left", "Line Start"),
    ("cmd-right", "Line End"),
    ("cmd-up", "Document Start"),
    ("cmd-down", "Document End"),
    ("alt-shift-left", "Select Back a Word"),
    ("alt-shift-right", "Select on a Word"),
    ("cmd-shift-left", "Select to Line Start"),
    ("cmd-shift-right", "Select to Line End"),
    ("cmd-shift-up", "Select to Document Start"),
    ("cmd-shift-down", "Select to Document End"),
];

/// Why `key` cannot be command `id`'s, if it cannot. (Undo and Redo may have theirs back.)
fn refusal(id: &str, key: &str) -> Option<String> {
    let (_, name) = FIXED
        .iter()
        .find(|(k, _)| platform_key(k) == key)
        .filter(|(_, name)| !name.eq_ignore_ascii_case(id))?;
    Some(format!("{} is {name} and can’t be changed", display(key)))
}

/// `key` (as GPUI writes it) for this platform: off the Mac ⌘ is Ctrl, and a word or the
/// document's ends are reached with Ctrl as Windows and Linux reach them.
pub fn platform_key(key: &str) -> String {
    if cfg!(target_os = "macos") {
        return key.to_string();
    }
    let moved = match key {
        "alt-left" => "ctrl-left",
        "alt-right" => "ctrl-right",
        "alt-shift-left" => "ctrl-shift-left",
        "alt-shift-right" => "ctrl-shift-right",
        "cmd-left" => "home",
        "cmd-right" => "end",
        "cmd-shift-left" => "shift-home",
        "cmd-shift-right" => "shift-end",
        "cmd-up" => "ctrl-home",
        "cmd-down" => "ctrl-end",
        "cmd-shift-up" => "ctrl-shift-home",
        "cmd-shift-down" => "ctrl-shift-end",
        k => k,
    };
    default_key(moved)
}

/// A command's default `key` for this platform, as recording it would write it: off the Mac ⌘ is
/// Ctrl. ⌥ stays Alt, where `platform_key` takes ⌥ and an arrow for a move by words.
fn default_key(key: &str) -> String {
    let key = if cfg!(target_os = "macos") {
        key.to_string()
    } else {
        key.replace("cmd-", "ctrl-")
    };
    let mac = OperatingSystem::Mac;
    Keystroke::parse_with_os(&key, mac).map_or(key, |k| k.unparse(mac))
}

/// `platform_key` for a key bound once at launch (GPUI keeps the text): kept for good off the
/// Mac, where it changed.
pub fn fixed_key(key: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        return key;
    }
    Box::leak(platform_key(key).into_boxed_str())
}

/// A key as this platform writes it: ⌃⌥⇧⌘ then the key on the Mac, Ctrl+Shift+Z elsewhere.
pub fn display(key: &str) -> String {
    if key.is_empty() {
        return "—".into();
    }
    let parts: Vec<&str> = key.split('-').collect();
    // "cmd--" is cmd and minus
    let (mods, k) = if key.ends_with("--") {
        (&parts[..parts.len() - 2], "-")
    } else {
        (&parts[..parts.len() - 1], parts[parts.len() - 1])
    };
    let mut out = String::new();
    for (m, sym) in [("ctrl", "⌃"), ("alt", "⌥"), ("shift", "⇧"), ("cmd", "⌘")] {
        if mods.contains(&m) {
            out.push_str(sym);
        }
    }
    let k = match k {
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "enter" => "↩".to_string(),
        "space" => "Space".to_string(),
        "backspace" => "⌫".to_string(),
        "tab" => "⇥".to_string(),
        k if k.chars().count() == 1 => k.to_uppercase(),
        k => {
            let mut c = k.chars();
            c.next().map_or(String::new(), |f| {
                f.to_uppercase().collect::<String>() + c.as_str()
            })
        }
    };
    crate::ui::keys_in(&(out + &k))
}

/// The command whose new key is being recorded in the Settings window, and a clash waiting for
/// Replace or Cancel: (command, key, the command that has it).
#[derive(Default)]
pub struct Recording {
    pub id: Option<&'static str>,
    pub clash: Option<(&'static str, String, &'static str)>,
    /// Why the key pressed last will not do, while another is waited for.
    pub refused: Option<String>,
    _keys: Option<Subscription>,
}

impl Global for Recording {}

/// Start recording a key for `id`: the next key pressed (with a modifier, or a function key)
/// becomes its shortcut, unless another command has it; Backspace leaves it none, Escape
/// cancels. A key pressed in another window ends it, and goes where it was pressed.
pub fn record(id: &'static str, window: &Window, cx: &mut App) {
    let from = window.window_handle();
    let sub = cx.intercept_keystrokes(move |ev, window, cx| {
        if window.window_handle() != from {
            return stop_recording(cx);
        }
        let Some(id) = cx.global::<Recording>().id else {
            return;
        };
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        if [
            "shift", "control", "alt", "platform", "function", "cmd", "ctrl",
        ]
        .contains(&key)
        {
            return;
        }
        cx.stop_propagation();
        if key == "escape" && !ks.modifiers.modified() {
            cx.set_global(Recording::default());
            window.refresh();
            return;
        }
        if ["backspace", "delete"].contains(&key) && !ks.modifiers.modified() {
            cx.set_global(Recording::default());
            set_key(id, "", cx);
            window.refresh();
            return;
        }
        let text = ks.unparse(OperatingSystem::Mac);
        // a plain letter would type: a shortcut needs ⌘, ⌃ or ⌥ (or is a function key)
        let m = &ks.modifiers;
        let types = !(m.platform || m.control || m.alt || key.starts_with('f') && key.len() > 1);
        let refused = if types {
            let mods = if cfg!(target_os = "macos") {
                "⌘, ⌃ or ⌥"
            } else {
                "Ctrl or Alt"
            };
            Some(format!("Press it with {mods}"))
        } else {
            refusal(id, &text)
        };
        if refused.is_some() {
            cx.global_mut::<Recording>().refused = refused;
            window.refresh();
            return;
        }
        let all = commands();
        let other = clash(id, &text, &all, cx).map(|o| o.id);
        match other {
            Some(o) => {
                let r = cx.global_mut::<Recording>();
                r.id = None;
                r.clash = Some((id, text, o));
                r._keys = None;
            }
            None => {
                cx.set_global(Recording::default());
                set_key(id, &text, cx);
            }
        }
        window.refresh();
    });
    cx.set_global(Recording {
        id: Some(id),
        clash: None,
        refused: None,
        _keys: Some(sub),
    });
}

/// No key is waited for any more; a question about a clash stays.
pub fn stop_recording(cx: &mut App) {
    if cx.try_global::<Recording>().is_some_and(|r| r.id.is_some()) {
        cx.set_global(Recording::default());
        cx.refresh_windows();
    }
}

#[cfg(test)]
mod default_tests {
    use super::{clash, commands, refusal};
    use crate::ui::settings::AppSettings;
    use gpui_kit::TestAppContext;

    /// The names actions go by, which key bindings and the menus find them by, and the command of
    /// each shortcut a settings file may have: they stay what they are. (A new one is added.)
    #[gpui_kit::test]
    fn names_stay_as_they_are(cx: &mut TestAppContext) {
        let named = |(module, names): (&str, &str)| -> Vec<String> {
            let names = names.split_whitespace();
            names.map(|n| format!("{module}::{n}")).collect()
        };
        let known: Vec<_> = ACTIONS.into_iter().flat_map(named).collect();
        let mut now: Vec<_> = cx.update(|cx| {
            let names = cx.all_action_names().iter();
            let of = |n: &str, module: &str| n.starts_with(&format!("{module}::"));
            let ours = names.filter(|n| ACTIONS.iter().any(|(m, _)| of(n, m)));
            ours.map(|n| n.to_string()).collect()
        });
        // (the Mac's alone)
        now.retain(|n| n != "realtime_tex::HideApp");
        now.sort();
        assert_eq!(now, known);
        let commands = commands().into_iter();
        let commands = commands.map(|c| format!("{}={}", c.id, (c.action)().name()));
        let mac = [
            "hide-app=realtime_tex::HideApp",
            "next-misspelling=doc::NextMisspelling",
        ];
        let commands: Vec<_> = commands.filter(|c| !mac.contains(&c.as_str())).collect();
        assert_eq!(commands.join(" "), COMMANDS);
    }

    const ACTIONS: [(&str, &str); 4] = [
        (
            "doc",
            "AddBlock AlignCenter AlignJustify AlignLeft AlignRight Backspace CaretDocEnd \
             CaretDocStart CaretDown CaretLeft CaretLineEnd CaretLineStart CaretRight CaretUp \
             CaretWordLeft CaretWordRight ClearSelection CloseFind DeleteBlock DeleteForward \
             DuplicateBlock EditBlock ExtendSelectionDown ExtendSelectionUp FindNext FindPrev \
             FontBigger FontSmaller FormatBold FormatItalic FormatUnderline Heading1 Heading2 \
             Heading3 Indent InsertMath LineBreak MoveBlockDown MoveBlockUp MoveParagraphDown \
             MoveParagraphUp NewParagraph NextMisspelling OpenFind OpenReplace Outdent PastePlain \
             SelectCaretBlock SelectDocEnd SelectDocStart SelectDown SelectLeft SelectLineEnd \
             SelectLineStart SelectNextBlock SelectPrevBlock SelectRight SelectUp SelectWordLeft \
             SelectWordRight ShowMenu",
        ),
        (
            "outline_panel",
            "DemoteHeading MoveSectionDown MoveSectionUp PromoteHeading",
        ),
        (
            "project_panel",
            "DuplicateFiles ExtendDown ExtendEnd ExtendHome ExtendUp FilterRows LeaveRows OpenRow \
             PreviewRow RenameRow RowDown RowEnd RowHome RowLeft RowPageDown RowPageUp RowRight \
             RowUp TrashFiles",
        ),
        (
            "realtime_tex",
            "CloseProject CloseTab CommandPalette ContentLibrary DocumentHealth EditCells Export \
             FitWidth GitConflicts GitDiff GitHistory GitStage GoBack GoForward GoToPage \
             InsertAbstract InsertCitation InsertContents InsertCrossReference InsertDiagram \
             InsertEquation InsertFootnote InsertGraph InsertKeywords InsertLink InsertPageBreak \
             InsertPicture InsertTable MinimizeWindow NewProject NextRegion OpenProject \
             OpenSettings PageThumbnails PasteSpreadsheet PreviousRegion QuickOpen Quit Recompile \
             ReviewChanges Save SaveCheckpoint SaveContent SearchProject SetReviewer ShowAbout \
             ShowBookmarks ShowSettings ShowThreads ShowTour StartThread ToggleBookmark \
             ToggleFullScreen ToggleInspector ToggleSidebar ToggleSource ToggleTerminal \
             VersionHistory ZoomIn ZoomOut ZoomReset ZoomWindow",
        ),
    ];
    const COMMANDS: &str = "new-project=realtime_tex::NewProject open=realtime_tex::OpenProject \
         save=realtime_tex::Save close-tab=realtime_tex::CloseTab export=realtime_tex::Export \
         recompile=realtime_tex::Recompile settings=realtime_tex::OpenSettings \
         quit=realtime_tex::Quit undo=input::Undo redo=input::Redo \
         paste-plain=doc::PastePlain find=doc::OpenFind replace=doc::OpenReplace \
         find-next=doc::FindNext search-project=realtime_tex::SearchProject \
         find-previous=doc::FindPrev math=doc::InsertMath add-block=doc::AddBlock \
         link=realtime_tex::InsertLink picture=realtime_tex::InsertPicture \
         table=realtime_tex::InsertTable equation=realtime_tex::InsertEquation \
         footnote=realtime_tex::InsertFootnote \
         cross-reference=realtime_tex::InsertCrossReference \
         citation=realtime_tex::InsertCitation page-break=realtime_tex::InsertPageBreak \
         move-up=doc::MoveParagraphUp move-down=doc::MoveParagraphDown \
         move-block-up=doc::MoveBlockUp move-block-down=doc::MoveBlockDown \
         duplicate=doc::DuplicateBlock bold=doc::FormatBold italic=doc::FormatItalic \
         underline=doc::FormatUnderline bigger=doc::FontBigger smaller=doc::FontSmaller \
         heading-1=doc::Heading1 heading-2=doc::Heading2 heading-3=doc::Heading3 \
         align-left=doc::AlignLeft align-center=doc::AlignCenter align-right=doc::AlignRight \
         justify=doc::AlignJustify zoom-in=realtime_tex::ZoomIn \
         zoom-out=realtime_tex::ZoomOut zoom-reset=realtime_tex::ZoomReset \
         project-panel=realtime_tex::ToggleSidebar inspector=realtime_tex::ToggleInspector \
         terminal=realtime_tex::ToggleTerminal source=realtime_tex::ToggleSource \
         commands=realtime_tex::CommandPalette quick-open=realtime_tex::QuickOpen \
         go-page=realtime_tex::GoToPage next-part=realtime_tex::NextRegion \
         previous-part=realtime_tex::PreviousRegion back=realtime_tex::GoBack \
         save-checkpoint=realtime_tex::SaveCheckpoint versions=realtime_tex::VersionHistory \
         health=realtime_tex::DocumentHealth paste-spreadsheet=realtime_tex::PasteSpreadsheet \
         save-content=realtime_tex::SaveContent library=realtime_tex::ContentLibrary \
         thumbnails=realtime_tex::PageThumbnails review-changes=realtime_tex::ReviewChanges \
         set-reviewer=realtime_tex::SetReviewer start-thread=realtime_tex::StartThread \
         show-threads=realtime_tex::ShowThreads git-diff=realtime_tex::GitDiff \
         git-history=realtime_tex::GitHistory git-conflicts=realtime_tex::GitConflicts \
         git-stage=realtime_tex::GitStage forward=realtime_tex::GoForward \
         bookmark=realtime_tex::ToggleBookmark bookmarks=realtime_tex::ShowBookmarks \
         panel-filter=project_panel::FilterRows panel-rename=project_panel::RenameRow \
         heading-promote=outline_panel::PromoteHeading \
         heading-demote=outline_panel::DemoteHeading section-up=outline_panel::MoveSectionUp \
         section-down=outline_panel::MoveSectionDown \
         files-duplicate=project_panel::DuplicateFiles files-trash=project_panel::TrashFiles";

    /// On this platform no command starts with another's key, or with an editing one.
    #[gpui_kit::test]
    fn every_default_is_free(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(AppSettings::default());
            let all = commands();
            for c in &all {
                let other = clash(c.id, &c.key, &all, cx).map(|c| c.id);
                assert_eq!(other, None, "{} has {}", c.id, c.key);
                // (in the outline the Mac's ⌥⇧← and ⌥⇧→ select no words)
                let headings = c.contexts == super::HEADINGS;
                assert!(headings || refusal(c.id, &c.key).is_none(), "{}", c.id);
            }
        });
    }
}

// the Mac: the tests press ⌘ keys
#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::{bind_all, display, reset_all, set_key};
    use crate::ui::actions::{FormatBold, InsertLink};
    use crate::ui::settings::AppSettings;
    use gpui_kit::{Action, App, KeyContext, Keystroke, TestAppContext};

    /// What `key` does in the caret's context: the action's name, if any.
    fn does(key: &'static str, cx: &App) -> Option<String> {
        let ctx = [KeyContext::parse("Caret").unwrap()];
        let (bindings, _) = cx
            .key_bindings()
            .borrow()
            .bindings_for_input(&[Keystroke::parse(key).unwrap()], &ctx);
        bindings.first().map(|b| b.action().name().to_string())
    }

    #[gpui_kit::test]
    fn command_h_hides_the_app_in_every_context(cx: &mut TestAppContext) {
        use crate::ui::actions::HideApp;
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
            crate::ui::bind_keys(cx);
            bind_all(cx);
            let key = Keystroke::parse("cmd-h").unwrap();
            for context in [None, Some("Caret"), Some("Pages"), Some("Input")] {
                let contexts: Vec<_> = context
                    .map(|s| KeyContext::parse(s).unwrap())
                    .into_iter()
                    .collect();
                let bindings = cx.key_bindings();
                let (matches, _) = bindings
                    .borrow()
                    .bindings_for_input(std::slice::from_ref(&key), &contexts);
                assert_eq!(
                    matches.first().map(|b| b.action().name()),
                    Some(HideApp.name())
                );
            }
        });
    }

    #[gpui_kit::test]
    fn going_back_clashes_with_the_pages_keys(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(AppSettings::default());
            let all = super::commands();
            let other = |id, key| super::clash(id, key, &all, cx).map(|c| c.id);
            assert_eq!(other("back", "cmd-b"), Some("bold"));
            assert_eq!(other("bold", "cmd-]"), Some("forward"));
            assert_eq!(other("move-up", "ctrl-shift-up"), None);
            // as the recorder writes ⌥⌘B
            assert_eq!(other("bold", "alt-cmd-b"), Some("bookmark"));
        });
    }

    #[gpui_kit::test]
    fn a_new_key_moves_its_command(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
            crate::ui::bind_keys(cx);
            bind_all(cx);
            let bold = FormatBold.name().to_string();
            assert_eq!(does("cmd-b", cx), Some(bold.clone()));
            assert_eq!(does("cmd-k", cx), Some(InsertLink.name().to_string()));
            set_key("bold", "cmd-shift-b", cx);
            assert_eq!(does("cmd-shift-b", cx), Some(bold.clone()));
            assert_ne!(
                does("cmd-b", cx),
                Some(bold.clone()),
                "the old key no longer bolds"
            );
            assert_eq!(
                AppSettings::get(cx)
                    .shortcuts
                    .get("bold")
                    .map(String::as_str),
                Some("cmd-shift-b")
            );
            reset_all(cx);
            assert_eq!(does("cmd-b", cx), Some(bold));
            assert!(AppSettings::get(cx).shortcuts.is_empty());
        });
    }

    #[test]
    fn keys_read_as_on_a_mac() {
        assert_eq!(display("cmd-shift-z"), "⇧⌘Z");
        assert_eq!(display("cmd--"), "⌘-");
        assert_eq!(display("ctrl-shift-up"), "⌃⇧↑");
        assert_eq!(display("cmd-alt-e"), "⌥⌘E");
        assert_eq!(display(""), "—");
    }
}
