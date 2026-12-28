// The ribbon's side of a document: what the text at the caret is set in (for the buttons'
// state) and the formatting operations, applied to the selection or the caret's word or blocks
// as one undo step, with the packages they need added to the preamble.
use super::*;
use document::format::{self, Align, Fmt, Font, Size, Style};

/// A formatting operation from the ribbon or a shortcut.
#[derive(Clone, Debug, PartialEq)]
pub enum FormatOp {
    /// An inline command toggled: `textbf`, `textit`, `underline`…
    Inline(&'static str),
    Size(Size),
    /// One named size up (1) or down (-1).
    Grow(i32),
    Font(Font),
    Color(String),
    /// `itemize` or `enumerate`.
    List(&'static str),
    /// A list item one level in (true) or out.
    Indent(bool),
    Align(Align),
    Style(Style),
}

/// What the ribbon shows as on at the caret.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RibbonState {
    /// The inline commands open at the caret (`textbf`, `emph`…).
    pub formats: Vec<String>,
    pub size: Size,
    pub align: Option<Align>,
    /// The list the caret is in: `itemize`, `enumerate`.
    pub list: Option<String>,
    pub style: Option<Style>,
    /// The heading levels the document class has.
    pub headings: Vec<&'static str>,
    /// There is text to format: a caret or a selection on the pages.
    pub enabled: bool,
    /// The named font (fontspec) and the colour of the text at the caret.
    pub font: Option<String>,
    pub color: Option<String>,
}

impl RibbonState {
    pub fn has(&self, cmd: &str) -> bool {
        self.formats
            .iter()
            .any(|f| f == cmd || (cmd == "textit" && f == "emph"))
    }
}

impl Doc {
    /// The selection, or the caret as an empty one; with whole blocks selected, their text.
    pub(super) fn format_target(&self) -> Option<Range<usize>> {
        let Some(c) = self.caret.as_ref() else {
            let (lo, hi) = self.selection()?;
            return Some(self.blocks.get(lo)?.range.start..self.blocks.get(hi)?.range.end);
        };
        Some(self.selection_range().unwrap_or(c.off..c.off))
    }

    /// Each block the target touches.
    fn target_block_ranges(&self, t: &Range<usize>) -> Vec<Range<usize>> {
        self.blocks
            .iter()
            .filter(|b| b.range.start <= t.end && b.range.end >= t.start)
            .map(|b| b.range.clone())
            .collect()
    }

    /// The blocks the target touches, from the first's start to the last's end.
    fn target_blocks(&self, t: &Range<usize>) -> Option<Range<usize>> {
        let hit: Vec<&document::Block> = self
            .blocks
            .iter()
            .filter(|b| b.range.start <= t.end && b.range.end >= t.start)
            .collect();
        Some(hit.first()?.range.start..hit.last()?.range.end)
    }

    /// Tabs that only need to enable tools can skip scanning the preamble and styles.
    pub fn can_format(&self) -> bool {
        self.active.is_none() && self.format_target().is_some()
    }

    /// Whether nothing is open in a box: what goes into the text finds itself a caret.
    pub fn can_insert(&self) -> bool {
        self.active.is_none()
    }

    /// Whether [`Doc::ready_caret`] has somewhere to put one.
    pub fn has_text_block(&self) -> bool {
        self.caret.is_some() || (0..self.blocks.len()).any(|bi| self.is_text_block(bi))
    }

    /// What the ribbon shows for the caret.
    pub fn ribbon_state(&self) -> RibbonState {
        let headings = format::heading_levels(&self.source);
        let Some(t) = self.format_target().filter(|_| self.active.is_none()) else {
            return RibbonState {
                headings,
                ..Default::default()
            };
        };
        let Some(blocks) = self.target_blocks(&t) else {
            return RibbonState {
                headings,
                enabled: true,
                ..Default::default()
            };
        };
        if let Some(b) = self.caret.as_ref().and_then(|c| c.blank.as_ref()) {
            return RibbonState {
                headings,
                enabled: true,
                ..b.item.shown()
            };
        }
        let item = document::caret::item_at(&self.source, t.start);
        let (font, color) = format::font_and_color_at(&self.source, blocks.clone(), t.start);
        RibbonState {
            font,
            color,
            formats: format::formats_at(&self.source, blocks.clone(), t.start),
            size: format::size_at(&self.source, blocks.clone(), t.start),
            align: Some(format::alignment_of(&self.source, blocks.clone())),
            list: item.map(|it| it.env),
            style: Some(format::style_of(&self.source, blocks)),
            headings,
            enabled: true,
        }
    }

    /// Apply `op` to the selection (or the caret's word, or the caret's blocks), as one undo
    /// step; the packages it needs go in the preamble, with a note in the status bar.
    pub fn format(&mut self, op: FormatOp, window: &mut Window, cx: &mut Context<Self>) {
        self.format_with_author(op, "", window, cx);
    }

    pub fn format_with_author(
        &mut self,
        op: FormatOp,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave(window, cx);
        self.focus.focus(window, cx);
        let attributed = !id.is_empty() && matches!(op, FormatOp::Inline("added" | "deleted"));
        if self.in_blank() {
            return self.format_blank(&op, cx);
        }
        let define = if attributed {
            let def = format!("\\definechangesauthor{{{id}}}");
            let pre = document::preamble::begin_document(&self.source);
            let declared = |s: &str| {
                s.lines().any(|line| {
                    let line = &line[..document::scan::comment_start(line).unwrap_or(line.len())];
                    line.contains("\\definechangesauthor") && line.contains(&format!("{{{id}}}"))
                })
            };
            if let Some(at) = pre {
                (!declared(&self.source[..at])).then_some(def)
            } else if self.files(cx).others().iter().any(|s| declared(s)) {
                None
            } else {
                self.status =
                    format!("Declare {def} in the main preamble before marking this chapter");
                cx.notify();
                return;
            }
        } else {
            None
        };
        let Some(t) = self.format_target() else {
            self.status = "Click in the text, or select some, to format it".into();
            cx.notify();
            return;
        };
        let blocks = self.target_blocks(&t);
        let src = &self.source;
        let inline_block = blocks.clone().unwrap_or(t.clone());
        let fmt: Option<Fmt> = match &op {
            FormatOp::Inline(cmd) if attributed => {
                format::toggle_inline(src, inline_block, t, &format!("{cmd}[id={id}]")).map(
                    |mut f| {
                        f.packages.push("changes");
                        f
                    },
                )
            }
            FormatOp::Inline(cmd) => format::toggle_inline(src, inline_block, t, cmd),
            FormatOp::Size(s) => format::set_size(src, inline_block, t, *s),
            FormatOp::Grow(step) => format::step_size(src, inline_block, t, *step),
            FormatOp::Font(f) => format::set_font(src, inline_block, t, f),
            FormatOp::Color(c) => format::set_color(src, inline_block, t, c),
            FormatOp::List(env) => blocks.and_then(|b| format::toggle_list(src, b, t.start, env)),
            FormatOp::Align(a) => blocks.and_then(|b| format::align(src, b, *a)),
            FormatOp::Style(s) => format::set_style_each(src, &self.target_block_ranges(&t), *s),
            FormatOp::Indent(inward) => {
                return self.tab(!*inward, cx);
            }
        };
        let Some(fmt) = fmt else {
            self.status = "Select some text, or put the caret in a word, to format it".into();
            cx.notify();
            return;
        };
        // a format that would leave the source crossing its own \begin{..}/\end{..} (the text
        // runs into a list's start, say) is not done: better nothing than a document that no
        // longer typesets
        if document::scan::balanced(&self.source) {
            let mut after = self.source.clone();
            after.replace_range(fmt.range.clone(), &fmt.text);
            if !document::scan::balanced(&after) {
                self.status = "That text cannot be formatted this way".into();
                cx.notify();
                return;
            }
        }
        self.checkpoint();
        self.typing = None;
        self.overlay = None;
        self.replace(fmt.range.clone(), &fmt.text, cx);
        // the selection over what was formatted (the caret inside an empty group)
        if let Some(c) = self.caret.as_mut() {
            c.off = fmt.select.end;
            c.anchor = (!fmt.select.is_empty()).then_some(fmt.select.start);
            c.goal_x = None;
        }
        self.add_packages(&fmt.packages, cx);
        if let Some(def) = define
            && let Some(at) = document::preamble::begin_document(&self.source)
        {
            self.replace(at..at, &format!("{def}\n"), cx);
        }
        cx.notify();
    }

    /// The packages `packages` before `\begin{document}` when the preamble lacks them, with a
    /// note in the status bar (the caret and selection follow); fontspec also names LuaLaTeX.
    /// In a file with no preamble it says what the main one lacks.
    pub(super) fn add_packages(&mut self, packages: &[&str], cx: &mut Context<Self>) {
        if !packages.is_empty() && document::preamble::begin_document(&self.source).is_none() {
            let main = document::main_for(&self.root, &self.path);
            let text = std::fs::read_to_string(self.root.join(&main)).unwrap_or_default();
            let missing = packages
                .iter()
                .filter(|p| !document::preamble::loads(&text, p))
                .map(|p| format!("\\usepackage{{{p}}}"))
                .collect::<Vec<_>>();
            if main != self.path && !missing.is_empty() {
                self.status = format!("Needs {} in {main}", missing.join(" and "));
            }
            return;
        }
        let mut added = vec![];
        for p in packages {
            if let Some((at, text)) = format::add_package(&self.source, p) {
                self.replace(at..at, &text, cx);
                added.push(*p);
            }
        }
        if packages.contains(&"fontspec")
            && let Some((at, text)) = format::add_lualatex(&self.source)
        {
            self.replace(at..at, &text, cx);
        }
        if !added.is_empty() {
            self.status = format!(
                "Added {} to the preamble",
                added
                    .iter()
                    .map(|p| format!("\\usepackage{{{p}}}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
}
