// Track Changes as the writer types (text goes in as `\added`, `\deleted` or `\replaced`), the format
// painter, and the page's settings changed from the ruler and the Layout tab.
use super::*;
use document::{
    element::{self, Kind},
    front, preamble, scan,
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TrackOutcome {
    Off,
    Applied,
    Blocked,
}

fn author_declared(src: &str, author: &str) -> bool {
    if author.is_empty() {
        return true;
    }
    let needle = format!("{{{author}}}");
    src.lines().any(|line| {
        let live = &line[..scan::comment_start(line).unwrap_or(line.len())];
        live.contains("\\definechangesauthor") && live.contains(&needle)
    })
}

impl Doc {
    pub fn toggle_tracking(&mut self, author: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.leave(w, cx);
        if self.tracking.take().is_some() {
            self.status = "Tracking off".into();
            cx.notify();
            return;
        }
        let definition = format!("\\definechangesauthor{{{author}}}");
        if let Some(at) = preamble::begin_document(&self.source) {
            let needs = !author_declared(&self.source[..at], author);
            if needs || !self.packages().iter().any(|s| s == "changes") {
                self.checkpoint();
                self.add_packages(&["changes"], cx);
                if needs && let Some(at) = preamble::begin_document(&self.source) {
                    self.replace(at..at, &format!("{definition}\n"), cx);
                }
            }
        } else if !self.files(cx).others().iter().any(|s| {
            preamble::packages(s).iter().any(|p| p == "changes") && author_declared(s, author)
        }) {
            self.status =
                "Add the changes package and reviewer declaration to the main file first".into();
            cx.notify();
            return;
        }
        self.tracking = Some(author.to_owned());
        self.status = "Tracking visual text edits".into();
        cx.notify();
    }

    /// Limit automatic markup to contiguous prose. A structural delete must
    /// never silently erase a command or wrap half of a TeX argument.
    pub(super) fn track_prose(
        &mut self,
        input: Option<&str>,
        back: bool,
        cx: &mut Context<Self>,
    ) -> TrackOutcome {
        let Some(id) = self.tracking.as_deref() else {
            return TrackOutcome::Off;
        };
        let Some(c) = &self.caret else {
            return TrackOutcome::Off;
        };
        let at = c.off;
        let mut range = self.selection_range().unwrap_or(at..at);
        let id = if id.is_empty() {
            String::new()
        } else {
            format!("[id={id}]")
        };
        let src = &self.source;
        // what is typed, its commas between keywords as the class has them
        let tex = |typed: &str| {
            let tex = scan::escape(typed);
            front::commas(src, at, &tex).unwrap_or(tex)
        };
        let mut comma = false;
        let added = format!("\\added{id}{{");
        let last = src.get(self.source.last_edit()).unwrap_or("");
        let continuation = range.is_empty()
            && self.source.last_edit().end == at
            && last.starts_with(&added)
            && last.ends_with('}');
        let change = if continuation && (input.is_some() || back) {
            let mut value = last[added.len()..last.len() - 1].to_owned();
            if let Some(t) = input {
                if t.contains("\n\n") {
                    self.status = "Track Changes needs plain text within one paragraph".into();
                    cx.notify();
                    return TrackOutcome::Blocked;
                }
                let tex = tex(t);
                // (no letter goes on the name of a separator)
                if tex.starts_with(char::is_alphabetic) {
                    value.push_str(document::caret::apart(&value, &tex));
                }
                value.push_str(&tex);
            } else if let Some(comma) = front::comma_before(src, at - 1) {
                value.truncate(value.len() - comma.len());
            } else if let Some((i, _)) = value.grapheme_indices(true).next_back() {
                if value[i..].contains(['{', '}']) || value[..i].ends_with('\\') {
                    self.status = "Undo to remove the last escaped symbol".into();
                    cx.notify();
                    return TrackOutcome::Blocked;
                }
                value.truncate(i);
            }
            range = self.source.last_edit();
            if value.is_empty() {
                String::new()
            } else {
                format!("{added}{value}}}")
            }
        } else {
            if input.is_none() && range.is_empty() {
                if let Some(r) = back.then(|| front::comma_before(src, at)).flatten() {
                    (range, comma) = (r, true);
                } else if back {
                    let Some((i, _)) = src[..at].grapheme_indices(true).next_back() else {
                        return TrackOutcome::Blocked;
                    };
                    range.start = i;
                } else {
                    let Some(g) = src[at..].graphemes(true).next() else {
                        return TrackOutcome::Blocked;
                    };
                    range.end += g.len();
                }
            }
            let Some(old) = src.get(range.clone()) else {
                return TrackOutcome::Blocked;
            };
            let block = self
                .block_of(at)
                .and_then(|i| self.blocks.get(i))
                .map(|b| b.range.clone())
                .unwrap_or(0..src.len());
            let safe = src.get(block.clone()).is_some_and(|s| {
                range.start >= block.start
                    && range.end <= block.end
                    && !document::caret::open_groups(s, block.start, at).iter().any(
                        |(cmd, _, _)| {
                            matches!(
                                cmd.as_str(),
                                "added" | "deleted" | "replaced" | "label" | "ref" | "cite"
                            )
                        },
                    )
                    && !scan::math_regions(s).iter().any(|r| {
                        block.start + r.start < range.end && range.start < block.start + r.end
                    })
            });
            if !safe
                || !comma && old.contains(['\\', '{', '}', '%', '$', '\n', '&', '#', '^', '_', '~'])
                || src[..range.start].ends_with('\\')
                || input.is_some_and(|s| s.contains("\n\n"))
            {
                self.status = "Track Changes needs plain text within one paragraph".into();
                cx.notify();
                return TrackOutcome::Blocked;
            }
            let typed = input.map(tex).unwrap_or_default();
            if typed == old {
                return TrackOutcome::Applied;
            }
            if old.is_empty() {
                format!("{added}{typed}}}")
            } else if typed.is_empty() {
                format!("\\deleted{id}{{{old}}}")
            } else {
                format!("\\replaced{id}{{{typed}}}{{{old}}}")
            }
        };
        let end = range.start + change.len();
        if !continuation || input.is_none() {
            self.checkpoint();
        }
        self.burst.end();
        self.replace(range.clone(), &change, cx);
        self.source.wrote(range.start..end);
        self.set_caret(
            if back && !continuation {
                range.start
            } else {
                end
            },
            cx,
        );
        cx.notify();
        TrackOutcome::Applied
    }

    pub fn page_field(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        if preamble::begin_document(&self.source).is_none() {
            self.status = "Open the main document to change page layout".into();
            cx.notify();
            return;
        }
        let el = element::Element {
            kind: Kind::Document,
            range: 0..self.source.len(),
        };
        let margin = matches!(key, "margin" | "left" | "right" | "top" | "bottom");
        if let Some(class) = preamble::sets_margins(&self.source).filter(|_| margin) {
            self.status = format!("{class} sets the margins");
            cx.notify();
            return;
        }
        self.set_field_of(&el, key, value, cx);
    }

    pub fn paint_text(&mut self, style: &RibbonState, w: &mut Window, cx: &mut Context<Self>) {
        use document::format::Font;
        let Some(sel) = self.format_target().filter(|s| !s.is_empty()) else {
            self.status = "Select the text to format first".into();
            cx.notify();
            return;
        };
        if self.source.get(sel).is_none_or(|s| s.contains("\n\n")) {
            return;
        }
        let old = self.ribbon_state();
        self.one_step(|d| {
            for cmd in ["textbf", "textit", "underline", "sout", "textsc", "texttt"] {
                if old.has(cmd) != style.has(cmd) {
                    d.format(FormatOp::Inline(cmd), w, cx);
                }
            }
            if style.size != old.size {
                d.format(FormatOp::Size(style.size), w, cx);
            }
            if let Some(font) = style.font.clone().filter(|_| style.font != old.font) {
                d.format(FormatOp::Font(Font::Named(font)), w, cx);
            }
            if style.color != old.color {
                d.format(
                    FormatOp::Color(style.color.clone().unwrap_or_default()),
                    w,
                    cx,
                );
            }
        });
    }
}
