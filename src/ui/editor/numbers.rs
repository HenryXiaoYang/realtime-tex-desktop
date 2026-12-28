// The numbers that only a full LaTeX run gives: that of a label just written, and how a source not
// cited before is cited. rtex typesets the paragraph by itself at once, with ?? in their place, and
// starts no run for them, so this does. Until it is done, a number that is known already is drawn
// over the ??; the source never has it.
use super::*;

/// The number of a new label, until the pages have it.
pub(super) struct Awaited {
    key: String,
    number: String,
    /// The source revision with the label.
    need: u64,
}

/// Whether `text`, put into `before`, has a label, or cites what was not cited there.
pub(super) fn brings_numbers(text: &str, before: &str) -> bool {
    if text.contains("\\label{") {
        return true;
    }
    text.match_indices('\\').any(|(at, _)| {
        let rest = &text[at + 1..];
        let end = rest.find(|c: char| !c.is_ascii_alphabetic());
        let (name, rest) = rest.split_at(end.unwrap_or(rest.len()));
        let keys = rest.split_once('{').and_then(|(_, r)| r.split_once('}'));
        let mut keys = keys.into_iter().flat_map(|(keys, _)| keys.split(','));
        name.contains("cite") && keys.any(|k| !before.contains(k.trim()))
    })
}

impl Doc {
    /// A full run once the edits being made are all sent.
    pub(super) fn run_after_edits(&mut self, cx: &mut Context<Self>) {
        if self.rtex.is_none() {
            return;
        }
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |d, cx| {
                d.run_now();
                cx.notify();
            });
        });
    }

    /// Another file of the document reads `text` now, saved or not: rtex has its own copy, which
    /// it reads but once.
    pub fn set_other_file(&mut self, path: &str, text: &str) {
        if let Some(r) = self.rtex.as_mut() {
            r.set_document(path, text);
            self.edits_sent += 1;
        }
    }

    /// `number` is what `key`, a label just written, is to print.
    pub fn await_number(&mut self, key: &str, number: &str, cx: &mut Context<Self>) {
        self.awaited = (!number.is_empty()).then(|| Awaited {
            key: key.into(),
            number: number.into(),
            need: self.expected_revision(),
        });
        self.run_after_edits(cx);
    }

    /// A full run has the source of revision `rev`.
    pub(super) fn numbers_came(&mut self, rev: u64) {
        self.awaited.take_if(|a| rev >= a.need);
    }

    /// The number awaited, over the ?? that page `n` has for it.
    pub(super) fn render_awaited(&self, n: u32, cx: &App) -> Option<AnyElement> {
        let a = self.awaited.as_ref()?;
        let at = self.source.find(&format!("\\ref{{{}}}", a.key))?;
        let map = self.map_of(self.block_of(at)?, n)?;
        // the text before it, then two marks that no source prints
        let before = |c: &document::caret::Char| c.src.as_ref().is_some_and(|r| r.end <= at);
        let from = map.chars.iter().rposition(before)?;
        let mark = |c: &document::caret::Char| c.ch == '?' && c.src.is_none();
        let marks = map.chars[from..].windows(2).take(3);
        let marks = marks.into_iter().find(|w| w.iter().all(mark))?;
        let ([x, y, _, size], [end, _, width, _]) = (marks[0].bbox, marks[1].bbox);
        // in the font of the text: LaTeX sets the marks in bold, and a space has none
        let fs = page_px(size, self.zoom);
        let face = map.chars[..=from]
            .iter()
            .rev()
            .find_map(|c| c.font.as_ref());
        let face = self.doc_font(face, cx).unwrap_or_else(|| font(MONO));
        let ts = cx.text_system();
        let id = ts.resolve_font(&face);
        let (up, down) = (ts.ascent(id, px(fs)), ts.descent(id, px(fs)).abs());
        let line = fs * 1.25;
        let baseline = (line - f32::from(up) - f32::from(down)) / 2.0 + f32::from(up);
        let dark = self.dark_pages(cx);
        let cover = div()
            .absolute()
            .left(px(page_px(x, self.zoom)))
            .top(px(page_px(y, self.zoom) - baseline))
            .min_w(px(page_px(end + width - x, self.zoom)))
            .h(px(line))
            .line_height(px(line))
            .whitespace_nowrap()
            .font_family(face.family.clone())
            .font_weight(face.weight)
            .when(face.style == FontStyle::Italic, |d| d.italic())
            .text_size(px(fs))
            .text_color(palette::ink(dark))
            .bg(palette::paper(dark))
            .child(a.number.clone());
        Some(cover.debug_selector(|| "awaited".into()).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::brings_numbers;

    #[test]
    fn what_only_a_full_run_can_number() {
        let before = "\\cite{a} text";
        for (text, does) in [
            ("\\caption{A}\n  \\label{fig:a}", true),
            ("\\citep[p.~3]{a, b}", true),
            ("\\textcite{b}", true),
            ("\\cite{a}", false),
            ("Figure~\\ref{fig:a}", false),
            ("plain text", false),
        ] {
            assert_eq!(brings_numbers(text, before), does, "{text}");
        }
    }
}
