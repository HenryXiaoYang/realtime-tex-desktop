// One open file: for a .tex file, its typeset pages from `rtex serve`, where the block under the
// cursor (a paragraph, a heading, a display formula) turns into its TeX source in place and every
// keystroke goes to rtex, which re-typesets it in milliseconds. Other text files open as source.
mod authoring;
mod autoscroll;
mod blank;
mod blocks;
mod chapters;
mod complete;
mod disk;
#[cfg(test)]
mod e2e;
mod editing;
mod element_edit;
mod elsewhere;
mod export_progress;
mod file_view;
#[cfg(test)]
pub(crate) use file_view::tests::blank_pdf;
mod find_bar;
mod formatting;
mod formula;
mod gutter;
pub(crate) mod history;
mod hold_move;
mod image_move;
mod image_resize;
mod images;
mod insert_menu;
mod inserting;
mod menu;
mod navigation;
mod numbers;
mod references;
pub(crate) use complete::PACKAGES;
pub use references::Follow;
mod page_objects;
mod pages;
mod performance;
mod preamble_panel;
mod saved_pages;
mod selection;
mod session;
mod source_box;
mod spell;
mod table_handles;
mod text;
mod text_selection;
mod tikz_points;
mod typing;

use crate::document::{self, glyphmap, insert::Place};
use crate::engine;
use crate::render::{self, viewer};
use crate::ui::actions::*;
use crate::ui::controls::{Button, context_menu, tooltip};
use crate::ui::settings::{AppSettings, TexView, Zoom};
use crate::ui::{MONO, palette};
use blank::{Blank, Hover, Room};
use blocks::Blocks;
pub use disk::{Kept, take_told, tell_later};
pub(crate) use disk::{read as read_text, write_document};
pub use formatting::{FormatOp, RibbonState};
use futures::StreamExt;
use gpui_kit::component::input::{
    Copy, Cut, Editor, EditorState, InputEvent, Paste, RangeDecoration, RangeDecorationCollection,
    RangeDecorationStyle, SelectAll, highlight_characters,
};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis, ScrollbarMode};
use gpui_kit::component::{
    ActiveTheme, Icon, ResizableState, Sizable, Size, h_resizable, resizable_panel,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use images::PageImage;
use source_box::*;
use spell::Spelling;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use text::Source;
use typing::*;

pub(super) const SP_PER_BP: f64 = 65781.76;
pub const ZOOMS: [f32; 9] = [0.5, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
const PAGE_GAP: f32 = 24.0;
/// Above the first page: the desk's padding.
const PAGES_TOP: f32 = 32.0;
const FRAME_H: f32 = 26.0;

/// Something not to miss (the status bar shows it too, where it is easily missed): the
/// workspace shows each as a notification in the window's corner.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Recovery,
    /// Saving failed (why): the edits are only in the window; later, a save that worked again.
    SaveFailed(String),
    /// The watcher saw a deletion, before any attempt to save.
    Missing,
    /// Not saved: the file was deleted on disk, and is written again only if the author says so.
    Deleted,
    Saved,
    /// rtex could not start (why: not found, not runnable), or ended (its last words); later,
    /// running again.
    EngineMissing(String),
    EngineStopped(String),
    EngineRunning,
    /// The full run failed on the last change, with the first error LaTeX gave (if it gave
    /// one); later, one that worked again.
    TypesetFailed(Option<String>),
    Typeset,
    /// A PDF export ended: where (None: no PDF made) and whether LaTeX ran clean.
    Exported {
        path: Option<String>,
        ok: bool,
    },
    /// Anything else that failed: what, and why.
    Failed {
        what: String,
        why: String,
    },
}

actions!(
    doc,
    [
        EditBlock,
        DeleteBlock,
        SelectPrevBlock,
        SelectNextBlock,
        ExtendSelectionUp,
        ExtendSelectionDown,
        ClearSelection,
        CaretLeft,
        CaretRight,
        CaretUp,
        CaretDown,
        CaretWordLeft,
        CaretWordRight,
        CaretLineStart,
        CaretLineEnd,
        CaretDocStart,
        CaretDocEnd,
        Backspace,
        DeleteForward,
        NewParagraph,
        LineBreak,
        Indent,
        Outdent,
        SelectCaretBlock,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectLineStart,
        SelectLineEnd,
        SelectDocStart,
        SelectDocEnd,
        ShowMenu,
    ]
);

/// The fixed editing keys on the pages, while no source box is open: for the caret ("Caret"), or
/// for the selected blocks ("Pages"); commands' keys are in ui::keymap, which you can change. Inside a box the editor's own bindings win, so ⌘A, ⇧↑ and the rest act on
/// its text.
pub fn bind_keys(cx: &mut App) {
    let caret = Some("Caret");
    cx.bind_keys([
        KeyBinding::new(crate::ui::keymap::fixed_key("left"), CaretLeft, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("right"), CaretRight, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("up"), CaretUp, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("down"), CaretDown, caret),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("alt-left"),
            CaretWordLeft,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("alt-right"),
            CaretWordRight,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("cmd-left"),
            CaretLineStart,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("cmd-right"),
            CaretLineEnd,
            caret,
        ),
        KeyBinding::new(crate::ui::keymap::fixed_key("home"), CaretLineStart, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("end"), CaretLineEnd, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("cmd-up"), CaretDocStart, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("cmd-down"), CaretDocEnd, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("backspace"), Backspace, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("delete"), DeleteForward, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("enter"), NewParagraph, caret),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("shift-enter"),
            LineBreak,
            caret,
        ),
        KeyBinding::new(crate::ui::keymap::fixed_key("tab"), Indent, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("shift-tab"), Outdent, caret),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("escape"),
            SelectCaretBlock,
            caret,
        ),
        KeyBinding::new(crate::ui::keymap::fixed_key("cmd-v"), Paste, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("cmd-c"), Copy, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("cmd-x"), Cut, caret),
        KeyBinding::new(crate::ui::keymap::fixed_key("cmd-a"), SelectAll, caret),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("shift-left"),
            SelectLeft,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("shift-right"),
            SelectRight,
            caret,
        ),
        KeyBinding::new(crate::ui::keymap::fixed_key("shift-up"), SelectUp, caret),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("shift-down"),
            SelectDown,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("alt-shift-left"),
            SelectWordLeft,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("alt-shift-right"),
            SelectWordRight,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("cmd-shift-left"),
            SelectLineStart,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("cmd-shift-right"),
            SelectLineEnd,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("shift-home"),
            SelectLineStart,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("shift-end"),
            SelectLineEnd,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("cmd-shift-up"),
            SelectDocStart,
            caret,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("cmd-shift-down"),
            SelectDocEnd,
            caret,
        ),
    ]);
    cx.bind_keys([
        KeyBinding::new(
            crate::ui::keymap::fixed_key("escape"),
            CloseFind,
            Some("FindBar"),
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("cmd-g"),
            FindNext,
            Some("FindBar"),
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("cmd-shift-g"),
            FindPrev,
            Some("FindBar"),
        ),
    ]);
    cx.bind_keys([KeyBinding::new("tab", Indent, Some("InsertMenu"))]);
    let pages = Some("Pages");
    cx.bind_keys([
        KeyBinding::new(crate::ui::keymap::fixed_key("enter"), EditBlock, pages),
        // (a menu shows the last one)
        KeyBinding::new(crate::ui::keymap::fixed_key("delete"), DeleteBlock, pages),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("backspace"),
            DeleteBlock,
            pages,
        ),
        KeyBinding::new(crate::ui::keymap::fixed_key("up"), SelectPrevBlock, pages),
        KeyBinding::new(crate::ui::keymap::fixed_key("down"), SelectNextBlock, pages),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("shift-up"),
            ExtendSelectionUp,
            pages,
        ),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("shift-down"),
            ExtendSelectionDown,
            pages,
        ),
        KeyBinding::new(crate::ui::keymap::fixed_key("cmd-a"), SelectAll, pages),
        KeyBinding::new(
            crate::ui::keymap::fixed_key("escape"),
            ClearSelection,
            pages,
        ),
        KeyBinding::new(crate::ui::keymap::fixed_key("cmd-c"), Copy, pages),
        KeyBinding::new(crate::ui::keymap::fixed_key("cmd-x"), Cut, pages),
        KeyBinding::new(crate::ui::keymap::fixed_key("cmd-v"), Paste, pages),
    ]);
    for context in [caret, pages] {
        for key in ["shift-f10", "menu"] {
            cx.bind_keys([KeyBinding::new(key, ShowMenu, context)]);
        }
        // the Mac's own
        #[cfg(target_os = "macos")]
        cx.bind_keys([KeyBinding::new("ctrl-enter", ShowMenu, context)]);
    }
}

/// A page, a box on it in sp, and the font of the text there.
type BoxSpot = (u32, [f64; 4], Option<engine::FontDesc>);

/// Where the caret is drawn: page, x, baseline y, size (sp) and font.
type CaretSpot = (u32, f64, f64, f64, Option<engine::FontDesc>);
/// A page and where it was last drawn (window coordinates).
type PageBounds = (u32, Bounds<Pixels>);

/// What a panel under the page edits.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Panel {
    /// A formula's TeX, with symbols to click (`range` is inside its delimiters).
    Formula,
    /// A block's TeX (a TikZ picture) in an editor, the picture above it.
    Source,
}

/// The block being edited as source.
struct Active {
    span: u64,
    /// Its bytes in `source`, kept up to date as the user types.
    range: Range<usize>,
    /// The preamble or the trailer, which are edited in a strip off the page.
    frame: bool,
    /// New text typed into empty space on a page, until it typesets as a block of its own.
    gap: Option<Gap>,
    /// Edited in a panel under the page, which stays typeset, rather than a box in place of
    /// its lines.
    panel: Option<Panel>,
    /// How much a new formula was set apart by before and after it, which goes with it if it
    /// stays blank.
    pads: [usize; 2],
    /// Where the box was last drawn (page, box in sp): it stays there while the text has no
    /// typeset lines (a lone `\`, an error). A box that is not drawn loses focus and closes.
    last: Cell<Option<BoxSpot>>,
}

impl Active {
    fn new(span: u64, range: Range<usize>, frame: bool, gap: Option<Gap>) -> Self {
        Self {
            span,
            range,
            frame,
            gap,
            panel: None,
            pads: [0; 2],
            last: Cell::new(None),
        }
    }

    /// Edited in a panel under the page rather than a box in place of its lines.
    fn in_panel(&self) -> bool {
        self.panel.is_some()
    }
}

/// Where the source box is drawn: a page, its box in sp, and whether that is a block's lines
/// (else a spot without lines yet).
struct BoxPlace {
    page: u32,
    rect: [f64; 4],
    /// The font the text is typeset in: the source is shown in it, at its size.
    font: Option<engine::FontDesc>,
    /// How many typeset lines the box replaces on its page.
    count: usize,
    lines: bool,
    /// It holds several blocks' source (a multi-block selection being edited).
    multi: bool,
}

/// Where new text goes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spot {
    Above(usize),
    Below(usize),
    /// Empty space at y (sp) on a page.
    Gap(u32, f64),
}

struct Gap {
    page: u32,
    /// Where the box opens, in sp from the page top.
    y: f64,
    /// Where it goes in the source and what goes around it, and what is there while the box is
    /// empty.
    place: Place,
    was: String,
}

impl Gap {
    fn new(page: u32, y: f64, src: &str, place: Place) -> Self {
        Self {
            page,
            y,
            was: src.get(place.range.clone()).unwrap_or_default().into(),
            place,
        }
    }

    /// At `off`, a paragraph's own place already.
    fn at(page: u32, y: f64, off: usize) -> Self {
        let place = Place {
            range: off..off,
            before: String::new(),
            after: String::new(),
        };
        Self::new(page, y, "", place)
    }
}

/// Where the PDF exported as the app quits is.
#[derive(Clone, Copy, PartialEq)]
enum QuitExport {
    No,
    /// To be asked of rtex once the quit's compile runs are done.
    Wanted,
    /// Asked: the answer is awaited.
    Asked,
}

pub struct Doc {
    /// A PDF or image shown in the viewer instead of text.
    pub view: Option<viewer::View>,
    /// A tab with file details only, never an editable buffer.
    unsupported: bool,
    /// The viewer's rendered pages: page to (zoom key, image).
    view_images: HashMap<usize, (u64, Arc<RenderImage>)>,
    root: PathBuf,
    /// Relative to `root`.
    pub path: String,
    /// The file itself, as it was when opened: links followed, and the same once it is gone.
    file: PathBuf,
    /// Typeset with rtex (a .tex file); otherwise edited as plain source.
    pub tex: bool,
    deferred: bool,
    pub tracking: Option<String>,
    pub source: Source,
    pub dirty: bool,
    recovery_due: Option<Instant>,
    /// The file as last read or written here, to tell a change someone else made.
    disk: disk::Disk,
    /// The file's text after a change made on disk while there were unsaved edits here: the
    /// user has not chosen yet which version stays.
    pub conflict: Option<String>,
    _watch: Task<()>,
    pub status: String,
    /// A full compile is under way for an edit the live path could not take.
    pub compiling: bool,
    /// Full compile runs still to make before the app quits (see `compile_for_quit`).
    quit_runs: u32,
    /// The PDF exported as the app quits (see `export_for_quit`).
    quit_export: QuitExport,
    /// A PDF export under way, for its progress bar.
    export_generation: u64,
    exporting: Option<export_progress::Exporting>,
    /// When the full LaTeX run under way started, and how long the last one took: an
    /// export's estimate when there is none of its own.
    full_since: Option<Instant>,
    last_full: Option<Duration>,
    /// rtex's events and stderr, oldest first.
    pub log: String,
    /// The redraw that shows the latest log lines, while one is due.
    log_redraw: Option<Task<()>>,
    /// The last full run's errors and warnings.
    pub problems: Vec<engine::Diagnostic>,
    /// What the workspace is to show as notifications (it takes them).
    pub notices: Vec<Notice>,
    /// The last full run failed (a later good one says so), and the wait before saying it.
    typeset_failed: bool,
    /// A save failed, rtex is not running: told, so the next save that works, the next rtex
    /// that starts, takes the notification back (it would say what is no longer so).
    save_failed: bool,
    engine_failed: bool,
    typeset_notice: Option<Task<()>>,
    rtex: Option<engine::Rtex>,
    spans_pending: usize,
    pub(crate) performance: performance::Performance,
    preview: document::Preview,
    blocks: Blocks,
    pub outline: Vec<document::Heading>,
    /// The headings as the last full run numbered them, by its contents file (`.toc`).
    printed: Vec<document::Printed>,
    /// The contents file of the last full run that had all the edits, and when LaTeX wrote it.
    pub toc: Option<(std::time::SystemTime, Arc<str>)>,
    toc_task: Option<Task<()>>,
    outline_task: Option<Task<()>>,
    /// The words as of the last pages to come in, and of what that many are (see `Files::words`).
    pub words: (usize, &'static str),
    /// The recount waiting for typing to pause.
    words_task: Option<Task<()>>,
    /// The misspelled words (see `spell`) and the check in wait.
    spelling: Spelling,
    spell_task: Option<Task<()>>,
    /// Whether spell checking was on when last drawn: the settings switch is acted on once.
    spell_seen: bool,
    resources: Arc<Mutex<render::Resources>>,
    layout_version: u64,
    cached_layout_pdf: std::cell::RefCell<Option<(u64, Option<PathBuf>, PathBuf)>>,
    /// The last answer of [`Doc::item_at`]: the source it is of, the place, the item.
    last_item: RefCell<(String, usize, Option<document::caret::Item>)>,
    /// The last typeset pages, up until rtex's first layout (see `saved_pages`).
    saved: Option<saved_pages::Saved>,
    /// The source revision of the last layout kept for the next opening, since rtex started.
    kept_revision: Option<u64>,
    /// The full layout asked for once typing pauses, to keep the copy up to date.
    refresh_task: Option<Task<()>>,
    images: HashMap<u32, PageImage>,
    // A picture move can push text from one page to the next. Publish both
    // replacements together, not in raster worker completion order.
    staged_images: HashMap<u32, PageImage>,
    picture_history: images::PictureHistory,
    // Structural edits cannot be presented one paragraph at a time.
    wait_layout: Option<u64>,
    reordered: Option<image_move::Reordered>,
    versions: HashMap<u32, u64>,
    inflight: HashSet<(u32, u64, (u32, Option<render::DarkPaper>))>,
    /// With the region it shows and the paper it is on.
    live: Option<(Arc<RenderImage>, [f64; 4], Option<render::DarkPaper>)>,
    pub zoom: f32,
    /// Running while a zoom has not paused for long enough to rasterize at: the stretched old
    /// images show meanwhile, and its end redraws once.
    settling: Option<Task<()>>,
    scroll: ScrollHandle,
    page_bounds: Rc<Cell<Vec<PageBounds>>>,
    /// The source box's bounds (window coordinates) and the page and height of the lines it
    /// replaces: the page below it is shifted down by the difference.
    box_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    box_cut: Cell<Option<(u32, f32)>>,
    /// What the source box was last sized with.
    box_fit: Rc<Cell<BoxFit>>,
    /// The formula editor's symbol tab.
    formula_tab: usize,
    /// Document fonts registered for the source box: file to family (None: unusable).
    doc_fonts: std::cell::RefCell<HashMap<String, Option<Font>>>,
    /// Where the pointer shows the + that adds a block.
    hover: Option<Hover>,
    /// The menu of what can be added, open at the empty block the caret is in.
    insert_menu: Option<Entity<insert_menu::InsertMenu>>,
    /// The room made on a page for a block being typed, until the page has it.
    room: Option<Room>,
    /// A block asked for before rtex had told where the last edit's blocks are.
    held: Option<blank::Held>,
    /// The table grid line whose ⊕ is under the pointer: its block, page and line.
    table_insert: Option<(usize, u32, table_handles::Insert)>,
    /// The last single click's page, point (sp) and block: the first half of a double-click.
    first_click: Option<(u32, f64, f64, Option<usize>)>,
    /// The pages', so actions reach the workspace while no editor is focused.
    focus: FocusHandle,
    /// What the last right-click was on, for its menu.
    menu: Option<menu::Clicked>,
    /// The selected blocks (outlined) while no box is open: the anchor and head blocks, by the
    /// source offsets of their starts. Right-click selects one; Shift extends; ⌘A takes all.
    selected: Option<(usize, usize)>,
    input: Entity<EditorState>,
    /// The preamble as text in the sidebar's Document panel (see `preamble_panel`).
    preamble: Entity<EditorState>,
    /// A change to it has made this visit's undo step.
    preamble_step: bool,
    /// The source's preamble as the editor last had it: when the source's differs, something else
    /// (a control, undo, a reload) changed it, and the editor takes it even while typed in.
    preamble_seen: Option<String>,
    /// The whole file as source in a code editor: a .tex file's Source mode, any other text file.
    code: Entity<EditorState>,
    pub reading: Option<std::ops::Range<usize>>,
    /// Show the source instead of typeset pages or rendered HTML.
    pub source_mode: bool,
    /// Parse only when viewed; edits and disk reloads invalidate the preview.
    html_preview: Option<file_view::Preview>,
    flash: Option<editing::Flash>,
    /// A press reached the code editor's text: the scrollbar and fold chevrons keep theirs.
    code_pressed: bool,
    /// Where a flash in the code editor is drawn.
    code_flash: RangeDecorationCollection,
    /// Line numbers and soft wrap as last applied to `code`.
    code_opts: (bool, bool),
    /// Source mode's split between the code and the pages, kept while Visual mode is shown.
    source_split: Entity<ResizableState>,
    autosave: Option<Task<()>>,
    active: Option<Active>,
    /// Visual mode's text caret, while no source box is open.
    caret: Option<Caret>,
    /// What is being typed there.
    burst: Burst,
    /// How much more than a line it takes in the room for a new block (sp).
    wrapped: f64,
    awaited: Option<numbers::Awaited>,
    /// A full run is to number what was typed, once the key it was typed in is left.
    numbers_due: bool,
    /// The source revision a broken `.aux` was last cleared at.
    aux_cleared: Option<u64>,
    /// The document's other files being read for rtex.
    look: Option<Task<()>>,
    /// The packages that what was put into this file needs, which its main file is to load.
    pub wanted: Vec<String>,
    /// The caret's blink: shown now, and the timer that flips it.
    caret_on: bool,
    blink: Option<Task<()>>,
    /// Where the caret was last drawn (window coordinates), for an input method's window.
    caret_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// A drag that began on text is under way: moving the pointer selects.
    dragging: bool,
    /// Where the pointer is during a drag, and the scrolling it is making at an edge.
    drag_pos: Option<Point<Pixels>>,
    /// The source box's text as Insert Comment left it: Escape with nothing typed takes it back.
    new_comment: Option<String>,
    /// Where the button went down on the pages (window px).
    drag_from: Option<Point<Pixels>>,
    scroll_task: Option<Task<()>>,
    /// A drag of the selected figure's picture handle under way.
    resizing: Option<image_resize::Resizing>,
    /// The selected figure's picture held, being moved among the blocks.
    moving: Option<image_move::Moving>,
    hold: Option<hold_move::Pending>,
    /// Only a double-click arms a whole drawing or table for a long press.
    picked_block: Option<usize>,
    objects: page_objects::State,
    picture_layout: page_objects::PictureLayout,
    /// The round handle of the selected figure's picture held, turning it.
    turning: Option<image_resize::Turning>,
    /// The size last written to a picture, until the page is typeset with it.
    image_pending: Option<image_resize::Pending>,
    /// A line of the selected table's, held to size its column or row.
    line_drag: Option<table_handles::LineDrag>,
    /// A dot of the TikZ editor's canvas held, being dragged.
    pointing: Option<tikz_points::Pointing>,
    tikz_ui: tikz_points::Ui,
    /// The Find and Replace bar, while open.
    find: Option<find_bar::Find>,
    /// A place to scroll to once its page is there (a project search's match), and how far down the
    /// view its line goes, in px, if not to the top.
    reveal: Option<(usize, Option<f32>)>,
    /// A history jump to a reopened file may precede the first layout.
    pending_page: Option<u32>,
    reference: Option<references::Preview>,
    /// The note beside text clicked that is in another file.
    elsewhere: Option<elsewhere::Note>,
    /// Edits sent to rtex.
    edits_sent: u64,
    /// The source revision rtex last answered with, and the edits and files it has yet to answer.
    revision: u64,
    unanswered: u64,
    /// When the last edit was made.
    edited_at: Instant,
    _tasks: Vec<Task<()>>,
    _subs: [Subscription; 7],
}

/// A first run this long is taken for one that loops: longer than a cold start needs.
const FIRST_RUN_GRACE: Duration = Duration::from_secs(15);

/// Whether Recompile meets a run to restart. Until the first pages, a run asked for by an earlier
/// press says nothing: the first one is taken for stuck once it has gone on for a while, or once
/// the text it is of has been edited.
fn run_under_way(pages: bool, compiling: bool, edited: bool, since: Option<Duration>) -> bool {
    if pages {
        compiling
    } else {
        edited && compiling || since.is_some_and(|t| t >= FIRST_RUN_GRACE)
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn recompile_restarts_a_run_that_is_stuck_not_a_cold_start() {
    let secs = |s| Some(Duration::from_secs(s));
    // the first run: left alone while it may be a cold start, even when asked twice
    assert!(!run_under_way(false, false, false, secs(3)));
    assert!(!run_under_way(false, true, false, secs(3)));
    // restarted by the first press once it has gone on too long, or once the text is another
    assert!(run_under_way(false, false, false, secs(20)));
    assert!(run_under_way(false, true, true, secs(3)));
    // a first run that failed is over
    assert!(!run_under_way(false, false, false, None));
    assert!(run_under_way(true, true, false, secs(1)));
    assert!(!run_under_way(true, false, true, None));
}

impl Doc {
    #[cfg(test)]
    pub fn new(
        root: PathBuf,
        path: String,
        resources: Arc<Mutex<render::Resources>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::load(root, path, resources, false, window, cx)
    }

    #[cfg(test)]
    fn load(
        root: PathBuf,
        path: String,
        resources: Arc<Mutex<render::Resources>>,
        deferred: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let contents = file_view::Contents::read(&root, &path).unwrap();
        Self::from_file(root, path, contents, resources, deferred, window, cx)
    }

    pub(super) fn open(
        root: PathBuf,
        path: String,
        resources: Arc<Mutex<render::Resources>>,
        deferred: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> std::io::Result<Entity<Self>> {
        let contents = file_view::Contents::read(&root, &path)?;
        Ok(cx.new(|cx| Self::from_file(root, path, contents, resources, deferred, window, cx)))
    }

    fn from_file(
        root: PathBuf,
        path: String,
        contents: file_view::Contents,
        resources: Arc<Mutex<render::Resources>>,
        deferred: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tex = path.ends_with(".tex");
        let file = root.join(&path);
        let file = file.canonicalize().unwrap_or(file);
        // an editor (not a textarea) for its completion menu; it never scrolls: the box grows to
        // its text and the page below moves
        let input = cx.new(|cx| box_state(tex, window, cx));
        // syntect names LaTeX "tex" and BibTeX "bib"
        let language = if file_view::is_html(&path) {
            "html".into()
        } else {
            Path::new(&path)
                .extension()
                .map_or("text".into(), |e| e.to_string_lossy().to_string())
        };
        let code = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language)
                .line_number(true)
                .soft_wrap(true)
        });
        let latex = Rc::new(complete::Latex {
            root: root.clone(),
            doc: cx.entity().downgrade(),
        });
        let preamble = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("tex")
                .line_number(false)
                .soft_wrap(true)
        });
        if tex {
            for state in [&input, &code, &preamble] {
                state.update(cx, |s, _| {
                    let lsp = s.lsp_mut();
                    lsp.completion_provider = Some(latex.clone());
                    lsp.set_completion_highlighter(Rc::new(highlight_characters));
                });
            }
        }
        let code_sub = cx.subscribe_in(&code, window, |this, code, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::Change) && !place_caret(code, window, cx) {
                this.on_code(cx);
            }
        });
        // Source mode: the caret on the pages follows the code editor's cursor
        let code_moves = cx.observe(&code, |this, _, cx| this.follow_code(false, cx));
        let code_flash = code.update(cx, |s, cx| {
            s.create_range_decorations_collection(vec![], cx)
        });
        let preamble_sub = cx.subscribe_in(
            &preamble,
            window,
            |this, state, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change if !place_caret(state, window, cx) => {
                    this.on_preamble(false, cx)
                }
                InputEvent::Blur => this.preamble_left(cx),
                _ => {}
            },
        );
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change if !place_caret(input, window, cx) => this.on_input(window, cx),
                // a click anywhere else (project panel, tabs) closes the source box; switching apps does not
                InputEvent::Blur if this.tex && window.is_window_active() => this.leave(window, cx),
                _ => {}
            },
        );
        // key bindings run before key listeners, and the textarea binds the arrows: intercept first
        let weak = cx.entity().downgrade();
        let keys = cx.intercept_keystrokes(move |ev, window, cx| {
            let _ = weak.update(cx, |this, cx| this.on_box_key(&ev.keystroke, window, cx));
        });
        // (F6 comes to the pages; their Tab is their own)
        let focus = cx.focus_handle().tab_stop(true);
        // the caret's blink stops while nothing shows it; focus (again on reactivating the window)
        // starts it again
        let pages_focused = cx.on_focus(&focus, window, |this, _, cx| this.restart_blink(cx));
        let code_focused = cx.on_focus(&code.focus_handle(cx), window, |this, _, cx| {
            this.restart_blink(cx)
        });
        let mut this = Self {
            view: None,
            unsupported: matches!(contents, file_view::Contents::Unsupported),
            view_images: HashMap::new(),
            root,
            path,
            file,
            tex,
            source: Source::default(),
            dirty: false,
            recovery_due: None,
            disk: Default::default(),
            conflict: None,
            _watch: Task::ready(()),
            status: String::new(),
            compiling: false,
            quit_runs: 0,
            quit_export: QuitExport::No,
            export_generation: 0,
            exporting: None,
            full_since: None,
            last_full: None,
            log: String::new(),
            log_redraw: None,
            problems: vec![],
            notices: vec![],
            typeset_failed: false,
            save_failed: false,
            engine_failed: false,
            typeset_notice: None,
            rtex: None,
            spans_pending: 0,
            reading: None,
            deferred: false,
            tracking: None,
            performance: Default::default(),
            preview: Default::default(),
            blocks: Default::default(),
            outline: vec![],
            printed: vec![],
            toc: None,
            toc_task: None,
            outline_task: None,
            words: (0, ""),
            words_task: None,
            spelling: Spelling::default(),
            spell_task: None,
            spell_seen: true,
            resources,
            layout_version: 0,
            cached_layout_pdf: Default::default(),
            last_item: Default::default(),
            saved: None,
            kept_revision: None,
            refresh_task: None,
            images: HashMap::new(),
            staged_images: HashMap::new(),
            picture_history: Default::default(),
            wait_layout: None,
            reordered: None,
            versions: HashMap::new(),
            inflight: HashSet::new(),
            live: None,
            // fit width waits for the first pages
            zoom: match AppSettings::get(cx).default_zoom {
                Zoom::Percent(p) => (p / 100.0) as f32,
                Zoom::FitWidth => 1.0,
            },
            settling: None,
            scroll: ScrollHandle::new(),
            page_bounds: Default::default(),
            box_bounds: Default::default(),
            box_cut: Cell::new(None),
            first_click: None,
            hover: None,
            insert_menu: None,
            room: None,
            held: None,
            table_insert: None,
            doc_fonts: Default::default(),
            box_fit: Default::default(),
            formula_tab: 0,
            edits_sent: 0,
            revision: 0,
            unanswered: 0,
            edited_at: Instant::now(),
            menu: None,
            selected: None,
            focus,
            input,
            preamble,
            preamble_step: false,
            preamble_seen: None,
            code,
            html_preview: None,
            source_mode: tex && AppSettings::get(cx).open_tex_in == TexView::Source,
            flash: None,
            code_pressed: false,
            code_flash,
            code_opts: (true, true),
            source_split: cx.new(|_| ResizableState::default()),
            autosave: None,
            active: None,
            caret: None,
            burst: Default::default(),
            wrapped: 0.0,
            awaited: None,
            numbers_due: false,
            aux_cleared: None,
            look: None,
            wanted: vec![],
            caret_on: true,
            blink: None,
            caret_bounds: Default::default(),
            dragging: false,
            drag_pos: None,
            drag_from: None,
            new_comment: None,
            scroll_task: None,
            resizing: None,
            moving: None,
            hold: None,
            picked_block: None,
            objects: Default::default(),
            picture_layout: Default::default(),
            turning: None,
            image_pending: None,
            line_drag: None,
            pointing: None,
            tikz_ui: Default::default(),
            find: None,
            reveal: None,
            pending_page: None,
            reference: None,
            elsewhere: None,
            _tasks: vec![],
            _subs: [
                sub,
                keys,
                code_sub,
                code_moves,
                preamble_sub,
                pages_focused,
                code_focused,
            ],
        };
        let text = match contents {
            file_view::Contents::Text(text) => text,
            file_view::Contents::Unsupported => return this,
            file_view::Contents::Viewer => {
                match viewer::open(&this.root.join(&this.path)) {
                    Ok(v) => this.view = Some(v),
                    Err(e) => {
                        this.status = format!("Couldn’t show {}: {e}", this.path);
                        this.notices.push(Notice::Failed {
                            what: format!("Couldn’t show {}", this.path),
                            why: e,
                        });
                    }
                }
                return this;
            }
        };
        let (text, crlf) = disk::normalize(text, tex);
        this.source = Source::opened(text);
        this.now_open(cx);
        this.refresh_outline();
        this.disk = disk::Disk::of(&this.source, crlf, &this.root, &this.path);
        this.recover();
        this._watch = Self::watch_disk(window, cx);
        let text = this.source.clone();
        this.code.update(cx, |s, cx| s.set_value(text, window, cx));
        if !tex {
            return this;
        }
        if deferred {
            this.deferred = true;
            return this;
        }
        this.start_engine(window, cx);
        this.load_saved(window, cx);
        this
    }

    /// rtex started on the file (as saved) and listened to.
    fn start_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let main = document::main_for(&self.root, &self.path);
        let result = if let Some(folder) = &self.performance.chapter {
            engine::Rtex::launch(
                folder,
                "preview.tex",
                "chapter.tex",
                tx,
                &folder.join("build"),
                Some(&self.root),
            )
        } else {
            engine::Rtex::start(&self.root, &main, &self.path, tx)
        };
        let first_start = std::mem::take(&mut self.deferred);
        self.performance.suspended = false;
        self.performance.spans_again = false;
        match result {
            Ok(mut r) => {
                // rtex read the file itself: its offsets must be those of the text here
                // (which has Unix line endings whatever the file has)
                r.set_edited(&self.source);
                self.rtex = Some(r);
                // (its count starts at 1)
                (self.edits_sent, self.revision, self.unanswered) = (0, 1, 1);
                self.wait_layout = None;
                self.reordered = None;
                self.picture_layout = Default::default();
                self.picture_history = Default::default();
                self.picture_layout.record(0, self.source.objects());
                self.give_files(cx);
                self.spans_pending = 0;
                self.ask_spans();
                self.kept_revision = None;
                self.aux_cleared = None;
                // it deletes the layout PDFs of the one before, and counts its own from the start
                self.layout_version = 0;
                self.cached_layout_pdf.take();
                self.full_run_started();
                self.status = "Typesetting…".into();
                if std::mem::take(&mut self.engine_failed) {
                    self.notices.push(Notice::EngineRunning);
                }
            }
            Err(e) => {
                self.engine_ended();
                self.status = e.clone();
                self.engine_failed = true;
                self.notices.push(Notice::EngineMissing(e));
            }
        }
        // the last rtex's messages end here: its exit must not stop this one
        self._tasks = vec![cx.spawn_in(window, async move |this, cx| {
            while let Some(msg) = rx.next().await {
                // with all that came behind it: the pages' blocks are made once for them
                let mut msgs = vec![msg];
                while let Ok(msg) = rx.try_recv() {
                    msgs.push(msg);
                }
                if this
                    .update_in(cx, |this, window, cx| this.on_msgs(msgs, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })];
        // a tab restored in the background was opened without them
        if first_start {
            self.load_saved(window, cx);
        }
    }

    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        if !self.dirty {
            return;
        }
        // the file changed on disk and which version stays is not decided: nothing is
        // overwritten unseen
        if self.conflict.is_some() {
            self.status = format!(
                "{} changed on disk: choose which version to keep first",
                self.path
            );
            cx.notify();
            return;
        }
        if self.disk_moved_on() {
            cx.notify();
            return;
        }
        self.keep_previous();
        match disk::write_document(
            &self.root.join(&self.path),
            self.to_write().as_bytes(),
            self.disk.stamp.is_none(),
        ) {
            Ok(()) => {
                self.dirty = false;
                self.clear_draft();
                self.written();
                if std::mem::take(&mut self.save_failed) {
                    self.notices.push(Notice::Saved);
                }
            }
            Err(e) => {
                self.status = format!("Couldn’t save {}: {e}", self.path);
                self.save_failed = true;
                self.notices
                    .push(Notice::SaveFailed(crate::ui::plain_error(&e)));
            }
        }
        cx.notify();
    }

    /// A full LaTeX run now (references, a changed .bib or included file); the typesetting
    /// engine started again (on the file, saved first) if it had stopped.
    pub fn recompile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.rtex {
            Some(_) => {
                self.give_files(cx);
                self.run_now()
            }
            None if self.tex => {
                self.save(cx);
                self.start_engine(window, cx);
            }
            None => {}
        }
        cx.notify();
    }

    /// Recompile asked for by hand. With a run already under way it may be one that loops, which
    /// rtex never ends (realtime-tex#89) and which holds up every run after it: the engine is
    /// started again. Not while quitting, whose export the old engine would never answer.
    pub fn recompile_by_hand(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let under_way = run_under_way(
            !self.preview.pages.is_empty(),
            self.compiling,
            self.edits_sent > 0,
            self.full_since.map(|t| t.elapsed()),
        );
        if self.rtex.is_none() || !under_way || self.quit_compiling() {
            return self.recompile(window, cx);
        }
        if self.exporting.is_some() {
            self.notices.push(Notice::Failed {
                what: "Couldn’t export the PDF".into(),
                why: "Recompile restarted the typesetting engine. Export again.".into(),
            });
        }
        // the stuck run is not timed, and the new engine's first is not one to restart
        (self.compiling, self.full_since) = (false, None);
        self.restart_engine(window, cx);
        cx.notify();
    }

    /// Whether the engine's first run is under way: no pages of it yet.
    pub fn first_run(&self) -> bool {
        self.rtex.is_some() && self.preview.pages.is_empty() && self.full_since.is_some()
    }

    /// A full LaTeX run started now rather than when typing pauses.
    pub(super) fn run_now(&mut self) {
        if let Some(r) = self.rtex.as_mut() {
            r.request_layout();
            self.compiling = true;
            self.full_run_started();
        }
    }

    /// The app is quitting: the file saved, then `runs` full LaTeX runs made one after another
    /// (a failed run ends them). A paused tab, or one not shown yet, starts its engine for them.
    /// False when there is no engine to run them.
    pub fn compile_for_quit(
        &mut self,
        runs: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.tex {
            return false;
        }
        self.resume_warm(window, cx);
        if self.rtex.is_none() {
            return false;
        }
        self.save(cx);
        self.give_files(cx);
        self.run_now();
        self.quit_runs = runs;
        self.status = "Compiling before quitting… (⌘Q again quits now)".into();
        cx.notify();
        true
    }

    /// The app is quitting: this document's PDF exported beside its file, after the quit's
    /// compile runs if there are any. False for what is not a whole TeX document (an included
    /// chapter) or has no engine to typeset it.
    pub fn export_for_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.chapter_only() || !self.tex || !self.source.contains("\\begin{document}") {
            return false;
        }
        self.resume_warm(window, cx);
        if self.rtex.is_none() {
            return false;
        }
        self.save(cx);
        self.quit_export = QuitExport::Wanted;
        if self.quit_runs == 0 {
            self.export_now_for_quit(cx);
        }
        cx.notify();
        true
    }

    /// The export wanted for the quit asked of rtex, the compile runs being over.
    fn export_now_for_quit(&mut self, cx: &mut Context<Self>) {
        if self.quit_export != QuitExport::Wanted {
            return;
        }
        self.give_files(cx);
        let Some(r) = self.rtex.as_mut() else {
            self.quit_export = QuitExport::No;
            return;
        };
        // the PDF is of the whole document, named after its main file (a chapter's too)
        let main = document::main_for(&self.root, &self.path);
        let out = self.root.join(main).with_extension("pdf");
        r.export_pdf(&out);
        self.quit_export = QuitExport::Asked;
        self.export_started(&out, cx);
        let name = out
            .file_name()
            .map_or(String::new(), |n| n.to_string_lossy().to_string());
        self.status = format!("Exporting {name} before quitting… (⌘Q again quits now)");
    }

    /// Whether what the quit asked for (`compile_for_quit`'s runs, `export_for_quit`'s PDF) is
    /// not all done yet.
    pub fn quit_compiling(&self) -> bool {
        self.quit_runs > 0 || self.quit_export != QuitExport::No
    }

    /// A full run came back: the next of the quit's runs asked for, if there is one.
    fn quit_run_done(&mut self, cx: &mut Context<Self>) {
        if self.quit_runs == 0 {
            return;
        }
        self.quit_runs -= 1;
        match self.rtex.as_mut() {
            Some(r) if self.quit_runs > 0 => {
                r.request_layout();
                self.compiling = true;
                self.full_run_started();
            }
            _ => self.quit_runs = 0,
        }
        if self.quit_runs == 0 {
            self.export_now_for_quit(cx);
        }
    }

    /// rtex stopped and started again (a TeX file only), on the file saved first: rtex reads
    /// it from disk.
    pub fn restart_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tex {
            return;
        }
        self.save(cx);
        engine::Rtex::shutdown_async(self.rtex.take());
        // the old rtex's export never answers
        self.export_ended(false);
        self.start_if_stopped(window, cx);
    }

    /// rtex started if it is not running (a TeX file only).
    pub fn start_if_stopped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rtex.is_none() && self.tex {
            self.start_engine(window, cx);
            cx.notify();
        }
    }

    /// Ask where (from `into`, else the file's folder), then have rtex typeset the whole
    /// document into a PDF there.
    pub fn export(&mut self, into: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.chapter_only() {
            self.status =
                "Switch off Chapter Only in View before exporting the full document".into();
            cx.notify();
            return;
        }
        if self.rtex.is_none() {
            return;
        }
        // the PDF is of the whole document, so named after its main file (from a chapter too)
        let main = self.root.join(document::main_for(&self.root, &self.path));
        let stem = main
            .file_stem()
            .map_or("document".into(), |s| s.to_string_lossy().to_string());
        let dir =
            into.unwrap_or_else(|| main.parent().map_or(self.root.clone(), Path::to_path_buf));
        let rx = cx.prompt_for_new_path(&dir, Some(&format!("{stem}.pdf")));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(out))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    if this.chapter_only() {
                        return;
                    }
                    this.give_files(cx);
                    if let Some(r) = this.rtex.as_mut() {
                        r.export_pdf(&out);
                        this.export_started(&out, cx);
                        let name = out
                            .file_name()
                            .map_or(String::new(), |n| n.to_string_lossy().to_string());
                        this.status = format!("Exporting {name}…");
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
}

impl Render for Doc {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.deferred || self.performance.suspended {
            self.start_if_stopped(window, cx);
        }
        if self.unsupported {
            return self.render_unsupported(cx);
        }
        if self.view.is_some() {
            return self.render_view(window, cx);
        }
        if !self.source_mode && self.is_html() {
            return self.render_html(cx);
        }
        let theme = cx.theme().clone();
        let st = AppSettings::get(cx).clone();
        // the spelling switch in the settings takes effect at once: off clears the underlines,
        // on checks what is there
        if st.spell_check != self.spell_seen {
            self.spell_seen = st.spell_check;
            self.spell_changed(cx);
        }
        let fs = st.source_font_size as f32;
        if !self.tex || self.source_mode {
            let family = st.source_family();
            // follow the line-number and wrap settings (set only on change: setting them redraws)
            if self.code_opts != (st.line_numbers, st.soft_wrap) {
                self.code_opts = (st.line_numbers, st.soft_wrap);
                self.code.update(cx, |s, cx| {
                    s.set_line_number(st.line_numbers, window, cx);
                    s.set_soft_wrap(st.soft_wrap, window, cx);
                });
            }
            let code = div()
                .relative()
                .size_full()
                .bg(theme.background)
                .font_family(family.clone())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.code_pressed = true),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        // a click, not a drag that selected text
                        if std::mem::take(&mut this.code_pressed)
                            && this.code.read(cx).selected_range().is_empty()
                        {
                            this.follow_code(true, cx)
                        }
                    }),
                )
                .child(
                    Editor::new(&self.code)
                        .h_full()
                        .appearance(false)
                        .bordered(false)
                        .font_family(family)
                        .text_size(px(fs)),
                )
                .child(gutter::gutter(
                    self.code.clone(),
                    theme.border,
                    theme.muted_foreground,
                ));
            if !self.tex {
                return code.into_any_element();
            }
            // Source mode: the source on the left, its pages beside it
            return h_resizable("source-split")
                .with_state(&self.source_split)
                .child(
                    resizable_panel()
                        .size_range(px(200.0)..Pixels::MAX)
                        .child(code),
                )
                .child(
                    resizable_panel()
                        .size_range(px(200.0)..Pixels::MAX)
                        .child(self.render_pages(window, cx)),
                )
                .into_any_element();
        }
        self.render_pages(window, cx)
    }
}

impl Doc {
    /// The typeset pages, scrolled; in Source mode only a preview of the code editor's text.
    fn render_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let st = AppSettings::get(cx).clone();
        self.fit_saved(window, cx);
        self.check_note();
        self.visit_pending(cx);
        self.ensure_images(window, cx);
        let was = self.room.as_ref().and_then(|r| r.was.clone());
        self.settle_overlay();
        if let Some(was) = was.filter(|_| self.room.is_none())
            && !self.images.values().any(|im| Arc::ptr_eq(&im.img, &was))
        {
            let _ = window.drop_image(was);
        }
        // the source box's page, or the last one if the document got shorter
        let at = self.box_place();
        let box_page = at.as_ref().map(|at| {
            let last = self
                .preview
                .pages
                .keys()
                .next_back()
                .copied()
                .unwrap_or(at.page);
            if self.preview.pages.contains_key(&at.page) {
                at.page
            } else {
                last
            }
        });
        let spot = self.caret_spot();
        self.wrapped = self.more_room(spot.as_ref(), cx);
        let saved = self.saved_up().is_some();
        let mut pages: Vec<AnyElement> = if saved {
            self.render_saved_pages(cx)
        } else {
            let view_top = -f32::from(self.scroll.offset().y);
            let view_h = f32::from(self.scroll.bounds().size.height).max(1000.0);
            let lo = view_top - view_h;
            let hi = view_top + 2.0 * view_h;
            let caret_page = spot.as_ref().map(|s| s.0);
            let mut y = PAGES_TOP;
            let mut spacer = 0.0f32;
            let mut out = Vec::new();
            let push_spacer = |out: &mut Vec<AnyElement>, h: f32| {
                if h > 0.0 {
                    out.push(
                        div()
                            .flex_none()
                            .h(px((h - PAGE_GAP).max(0.0)))
                            .into_any_element(),
                    );
                }
            };
            let bands = self.band_preview();
            for (&n, dl) in &self.preview.pages {
                let h = page_px(dl.page_height.unwrap_or(52099153.0), self.zoom);
                let visible =
                    (y + h > lo && y < hi) || box_page == Some(n) || caret_page == Some(n);
                y += h + PAGE_GAP;
                if visible {
                    push_spacer(&mut out, spacer);
                    spacer = 0.0;
                    let here = at.as_ref().filter(|_| box_page == Some(n));
                    out.push(self.render_page(n, dl, here, spot.as_ref(), &bands, window, cx));
                } else {
                    spacer += h + PAGE_GAP;
                }
            }
            push_spacer(&mut out, spacer);
            out.extend(bands.extra(self.preview.pages_total, self.zoom, self.dark_pages(cx)));
            out
        };
        let width = |dl: Option<&Arc<engine::DisplayList>>| {
            page_px(
                dl.and_then(|d| d.page_width).unwrap_or(40258437.0),
                self.zoom,
            )
        };
        // nothing goes below saved pages: the end strip edits the document
        let tail = if saved {
            Below::Nothing
        } else {
            below_pages(
                !pages.is_empty(),
                self.source_mode || self.reading.is_some(),
                self.tex,
            )
        };
        if tail == Below::Trailer {
            // the preamble is edited in the Document panel; only the end strip is on the desk
            let w1 = width(self.preview.pages.values().last());
            pages.push(self.render_frame("Trailer", w1, cx));
        } else if tail == Below::Placeholder {
            // no pages yet: what is happening, rather than an empty desk
            let name = Path::new(&self.path)
                .file_name()
                .map_or(self.path.clone(), |n| n.to_string_lossy().to_string());
            let (title, detail) = if self.rtex.is_some() {
                (
                    format!("Typesetting {name}…"),
                    "The first time can take a minute, while LaTeX builds its font list.",
                )
            } else {
                (
                    "rtex isn’t running".to_string(),
                    "See the status bar for why. Recompile (⌘⇧R) tries again.",
                )
            };
            let muted = theme.muted_foreground;
            pages.push(
                div()
                    .mt(px(120.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .when(self.rtex.is_some(), |d| {
                        d.child(
                            crate::ui::controls::waiting("typesetting")
                                .size(px(24.0))
                                .text_color(muted),
                        )
                    })
                    .child(div().text_sm().child(title))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(crate::ui::keys_in(detail)),
                    )
                    .into_any_element(),
            );
        }
        if self.reading.is_some() {
            return div()
                .id("reading-pages")
                .size_full()
                .bg(palette::desk(&theme))
                .overflow_scroll()
                .track_scroll(&self.scroll)
                .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(PAGE_GAP))
                        .pt(px(PAGES_TOP))
                        .pb(px(48.))
                        .px_8()
                        .min_w(px(self.column_min_width()))
                        .children(pages),
                )
                .into_any_element();
        }
        // the selected blocks' keys; with no selection (or a box open) the key goes on
        type SelAct = fn(&mut Doc, usize, usize, &mut Window, &mut Context<Doc>);
        let on_sel = |f: SelAct| {
            move |this: &mut Doc, window: &mut Window, cx: &mut Context<Doc>| match this
                .selection()
                .filter(|_| this.active.is_none())
            {
                Some((lo, hi)) => f(this, lo, hi, window, cx),
                None => cx.propagate(),
            }
        };
        // (the menu of what can be added has the keys itself)
        let menu = self.insert_menu.is_some();
        let typing = self.caret.is_some() && self.active.is_none() && !menu;
        let view = caret_actions(div().id("pages"), cx)
            .on_action(cx.listener(|d, _: &OpenFind, w, cx| d.open_find(false, w, cx)))
            .on_action(cx.listener(|d, _: &PastePlain, _, cx| {
                if d.caret.is_some() && d.active.is_none() {
                    d.paste_at_caret(true, cx)
                }
            }))
            .on_action(cx.listener(|d, _: &ShowMenu, w, cx| d.menu_by_key(w, cx)))
            .on_action(cx.listener(|d, _: &AddBlock, w, cx| d.add_block(w, cx)))
            .on_action(cx.listener(|d, _: &OpenReplace, w, cx| d.open_find(true, w, cx)))
            .on_action(cx.listener(|d, _: &FindNext, w, cx| d.find_step(1, w, cx)))
            .on_action(cx.listener(|d, _: &NextMisspelling, _, cx| d.next_misspelling(cx)))
            .on_action(cx.listener(|d, _: &FindPrev, w, cx| d.find_step(-1, w, cx)));
        let view = view
            // (the right-click menu lies in them: their keys are its own then; the menu of what can
            // be added has the keys itself)
            .when(!self.menu_open(), |v| {
                v.key_context(if menu { "Menu" } else { self.keys() })
            })
            .track_focus(&self.focus)
            // ⌥ held on the +: its line goes over the block
            .on_modifiers_changed(cx.listener(|this, _, window, cx| {
                this.object_shift(window.modifiers().shift, cx);
                if this.hover.is_some() {
                    cx.notify();
                }
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, lo, hi, w, cx| d.activate_range(lo, hi, w, cx));
                move |this, _: &EditBlock, w, cx| {
                    if !this.edit_there(cx) {
                        f(this, w, cx)
                    }
                }
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, lo, hi, w, cx| d.delete_blocks(lo, hi, w, cx));
                move |this, _: &DeleteBlock, w, cx| {
                    if !this.remove_object(false, cx) {
                        f(this, w, cx)
                    }
                }
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, lo, hi, _, cx| d.duplicate_blocks(lo, hi, cx));
                move |this, _: &DuplicateBlock, w, cx| f(this, w, cx)
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, lo, hi, _, cx| d.move_blocks(lo, hi, true, cx));
                move |this, _: &MoveBlockUp, w, cx| f(this, w, cx)
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, lo, hi, _, cx| d.move_blocks(lo, hi, false, cx));
                move |this, _: &MoveBlockDown, w, cx| f(this, w, cx)
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, lo, _, _, cx| {
                    if lo > 0 {
                        d.set_selection(lo - 1, lo - 1, cx)
                    }
                });
                move |this, _: &SelectPrevBlock, w, cx| f(this, w, cx)
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, _, hi, _, cx| d.set_selection(hi + 1, hi + 1, cx));
                move |this, _: &SelectNextBlock, w, cx| f(this, w, cx)
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, _, _, _, cx| d.extend_selection(-1, cx));
                move |this, _: &ExtendSelectionUp, w, cx| f(this, w, cx)
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, _, _, _, cx| d.extend_selection(1, cx));
                move |this, _: &ExtendSelectionDown, w, cx| f(this, w, cx)
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, _, _, _, cx| d.clear_selection(cx));
                move |this, _: &ClearSelection, w, cx| {
                    if this.cancel_hold(cx) {
                        return;
                    }
                    if !this.cancel_objects(cx) && !this.close_note(cx) {
                        f(this, w, cx)
                    }
                }
            }))
            // ⌘A on the pages: every block (in a box, the box's text)
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                if this.caret.is_some() && this.active.is_none() {
                    return this.select_all_text(cx);
                }
                if this.active.is_some() || this.blocks.is_empty() {
                    cx.propagate();
                    return;
                }
                let last = this.blocks.len() - 1;
                this.selected = Some((this.blocks[0].range.start, this.blocks[last].range.start));
                cx.notify();
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, lo, hi, _, cx| d.copy_blocks(lo, hi, cx));
                move |this, _: &Copy, w, cx| {
                    if !(this.active.is_none() && this.copy_selection(cx)) {
                        f(this, w, cx)
                    }
                }
            }))
            .on_action(cx.listener({
                let f = on_sel(|d, lo, hi, w, cx| {
                    d.copy_blocks(lo, hi, cx);
                    d.delete_blocks(lo, hi, w, cx);
                });
                move |this, _: &Cut, w, cx| {
                    if this.active.is_none() && this.copy_selection(cx) {
                        this.delete_selection(cx);
                    } else {
                        f(this, w, cx)
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &Paste, _, cx| {
                let blocks = this.caret.is_none();
                if this.active.is_some() || (blocks && this.selection().is_none()) {
                    cx.propagate()
                } else {
                    this.paste(false, blocks, cx)
                }
            }))
            .size_full()
            // typing and input methods reach the caret through the pages' input handler
            .when(typing, |v| {
                let (focus, doc) = (self.focus.clone(), cx.entity());
                v.child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, cx| {
                            window.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, doc.clone()),
                                cx,
                            )
                        },
                    )
                    .absolute()
                    .size_full(),
                )
            })
            // the desk, from the theme: in the dark, between the panel and a black page
            .bg(palette::desk(&theme))
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .on_scroll(cx.listener(|_, _, _, cx| cx.notify()))
            // a click beside the pages closes the source box
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.leave(window, cx)),
            )
            // let go beside the pages or out of them (a page's own release has ended the drag)
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.drag_over(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.drag_over(cx)),
            )
            .when(st.pinch_zoom, |v| {
                v.on_pinch(cx.listener(|this, ev: &PinchEvent, window, cx| {
                    this.set_zoom(this.zoom * (1.0 + ev.delta), Some(ev.position), window, cx)
                }))
            })
            .child(
                div()
                    .id("page-column")
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(PAGE_GAP))
                    .pt(px(PAGES_TOP))
                    .pb(px(48.0))
                    .px_8()
                    .relative()
                    .min_w(px(self.column_min_width()))
                    // a right-click is about what it hits, which a page tells next: not about
                    // the block of the one before
                    .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, _, _| {
                        if ev.button == MouseButton::Right {
                            this.menu = None;
                        }
                    }))
                    .child(self.page_menu(cx))
                    .children(pages),
            );
        // the scrollbars sit over the scroll area as a sibling, so they do not scroll with the
        // pages; always shown, like an editor's
        div()
            .relative()
            .size_full()
            .child(view)
            .child(
                div().absolute().inset_0().child(
                    Scrollbar::new(&self.scroll)
                        .axis(ScrollbarAxis::Both)
                        .viewport_from_layout()
                        .mode(ScrollbarMode::Always),
                ),
            )
            .children(self.render_find_bar(cx))
            .children(self.render_saved_label(cx))
            .children(self.reference_card(cx))
            .children(self.render_note(cx))
            .into_any_element()
    }
}

/// What goes below the pages column.
#[derive(Debug, PartialEq)]
enum Below {
    /// The end strip under the last page (not in Source mode: the code editor has it).
    Trailer,
    /// No pages yet: what is happening, rather than an empty desk.
    Placeholder,
    Nothing,
}

fn below_pages(has_pages: bool, source_mode: bool, tex: bool) -> Below {
    match (has_pages, source_mode, tex) {
        (true, false, _) => Below::Trailer,
        (false, _, true) => Below::Placeholder,
        _ => Below::Nothing,
    }
}

fn page_px(sp: f64, zoom: f32) -> f32 {
    (sp / SP_PER_BP) as f32 * zoom
}

fn union(boxes: impl Iterator<Item = [f64; 4]>) -> Option<[f64; 4]> {
    boxes.reduce(|a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    })
}

pub(crate) fn to_image(w: u32, h: u32, bgra: Vec<u8>) -> Arc<RenderImage> {
    let buf = image::RgbaImage::from_raw(w, h, bgra).expect("buffer size matches");
    Arc::new(RenderImage::new(vec![image::Frame::new(buf)]))
}

#[cfg(test)]
mod tests {
    use super::{Below, Doc, below_pages};
    use crate::engine;
    use crate::ui::settings::AppSettings;
    use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px, size};

    #[gpui_kit::test]
    fn a_failed_restart_clears_the_previous_engines_progress(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("main.tex"),
            "\\documentclass{article}\n\\begin{document}\nOne.\n\\end{document}",
        )
        .unwrap();
        engine::configure("/nonexistent/rtex", "");
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|w, cx| {
            Doc::new(
                dir.path().into(),
                "main.tex".into(),
                Default::default(),
                w,
                cx,
            )
        });
        doc.update_in(cx, |d, w, cx| {
            d.compiling = true;
            d.full_run_started();
            d.spans_pending = 1;
            d.wait_layout = Some(1);
            d.quit_runs = 1;
            d.restart_engine(w, cx);
            assert!(d.engine_failed && !d.compiling && !d.quit_compiling());
            assert!(d.full_since.is_none() && d.wait_layout.is_none());
            assert_eq!(d.spans_pending, 0);
        });
    }

    #[gpui_kit::test]
    fn the_last_log_lines_of_a_burst_are_redrawn(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "One").unwrap();
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|window, cx| {
            Doc::new(dir.clone(), "a.txt".into(), Default::default(), window, cx)
        });
        cx.run_until_parked();
        let shown = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
        let seen = shown.clone();
        let _sub = cx.update(|_, cx| {
            cx.observe(&doc, move |d, cx| {
                seen.borrow_mut().push(d.read(cx).log.clone())
            })
        });
        doc.update_in(cx, |d, window, cx| {
            for l in ["one", "two", "three"] {
                d.on_msg(engine::Msg::Log(l.into()), window, cx);
            }
        });
        cx.executor().advance_clock(super::Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(
            *shown.borrow(),
            ["one\ntwo\nthree\n"],
            "one redraw, with all"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui_kit::test]
    fn source_modes_split_drags_and_stays_through_visual_mode(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("rtd-source-split-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tex = "\\documentclass{article}\n\\begin{document}\nOne\n\\end{document}\n";
        std::fs::write(dir.join("main.tex"), tex).unwrap();
        // no rtex: the split alone
        engine::configure("/nonexistent/rtex", "");
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(AppSettings::default());
        });
        let (doc, cx) = cx.add_window_view(|window, cx| {
            Doc::new(dir, "main.tex".into(), Default::default(), window, cx)
        });
        cx.simulate_resize(size(px(1200.0), px(800.0)));
        doc.update_in(cx, |d, window, cx| d.set_source_mode(true, window, cx));
        cx.run_until_parked();
        let panes = |cx: &mut VisualTestContext| {
            cx.read(|cx| {
                let d = doc.read(cx);
                (d.code.read(cx).input_bounds(), d.scroll.bounds())
            })
        };
        let (code, pages) = panes(cx);
        assert!(code.right() <= pages.left(), "{code:?} {pages:?}");

        // the handle is on the pages' left edge
        let (from, to) = (
            point(pages.left(), px(400.0)),
            point(pages.left() - px(200.0), px(400.0)),
        );
        let none = Modifiers::default();
        cx.simulate_mouse_down(from, MouseButton::Left, none);
        cx.simulate_mouse_move(from - point(px(5.0), px(0.0)), MouseButton::Left, none);
        cx.simulate_mouse_move(to, MouseButton::Left, none);
        cx.simulate_mouse_up(to, MouseButton::Left, none);
        cx.run_until_parked();
        let (narrow, wide) = panes(cx);
        let moved = |a: gpui_kit::Pixels, b: gpui_kit::Pixels| (a - b - px(200.0)).abs() < px(2.0);
        assert!(
            moved(code.size.width, narrow.size.width),
            "{code:?} -> {narrow:?}"
        );
        assert!(
            moved(wide.size.width, pages.size.width),
            "{pages:?} -> {wide:?}"
        );
        assert!(moved(pages.left(), wide.left()), "{pages:?} -> {wide:?}");

        doc.update_in(cx, |d, window, cx| d.set_source_mode(false, window, cx));
        cx.run_until_parked();
        doc.update_in(cx, |d, window, cx| d.set_source_mode(true, window, cx));
        cx.run_until_parked();
        assert_eq!(panes(cx), (narrow, wide), "back from Visual mode");
    }

    #[test]
    fn below_the_pages() {
        // typeset pages in Source mode: no "Typesetting…" spinner under them
        assert_eq!(below_pages(true, true, true), Below::Nothing);
        assert_eq!(below_pages(true, false, true), Below::Trailer);
        assert_eq!(below_pages(false, false, true), Below::Placeholder);
        assert_eq!(below_pages(false, true, true), Below::Placeholder);
        assert_eq!(below_pages(false, false, false), Below::Nothing);
    }
}
