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

/// The labels and citations that `edit` made, or whose key it is in: the name of each, and what is
/// between its braces.
fn keyed(src: &str, edit: Range<usize>) -> impl Iterator<Item = (&str, Range<usize>)> {
    let from = src[..edit.start].rfind("\n\n").unwrap_or(0);
    let commands = src[from..edit.end].match_indices('\\');
    commands.filter_map(move |(at, _)| {
        let at = from + at + 1;
        let name = &src[at..];
        let name = &name[..name.find(|c: char| !c.is_ascii_alphabetic())?];
        if name != "label" && !name.contains("cite") {
            return None;
        }
        let open = at + src[at..].find('{')? + 1;
        let key = open..open + src[open..].find('}')?;
        (key.start <= edit.end && edit.start <= key.end).then_some((name, key))
    })
}

/// Whether `edit`, just made in `src`, wrote a label, or cites what is not cited beside it.
pub(super) fn brings_numbers(src: &str, edit: Range<usize>) -> bool {
    keyed(src, edit).any(|(name, at)| {
        let new = |k: &str| !src[..at.start].contains(k) && !src[at.end..].contains(k);
        let mut keys = src[at.clone()].split(',').map(str::trim);
        keys.any(|k| !k.is_empty() && (name == "label" || new(k)))
    })
}

impl Doc {
    /// A full run once the edits being made are all sent, and the key being typed is left.
    pub(super) fn run_after_edits(&mut self, cx: &mut Context<Self>) {
        self.numbers_due = true;
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |d, cx| d.run_if_due(cx));
        });
    }

    pub(super) fn run_if_due(&mut self, cx: &mut Context<Self>) {
        // (past the end or inside a letter while the box has text it has not passed on)
        let at = self.source_focus(cx);
        let at = at.map(|at| self.source.floor_char_boundary(at));
        let typing = |at| keyed(&self.source, at..at).next().is_some();
        if self.numbers_due && !at.is_some_and(typing) {
            self.numbers_due = false;
            self.run_now();
            cx.notify();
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
        // the letters before it, then two marks that no source prints (a space typed on after it
        // is taken for the tie before it)
        let before =
            |c: &document::caret::Char| c.ch != ' ' && c.src.as_ref().is_some_and(|r| r.end <= at);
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
        // the edit is between the bars
        for (text, does) in [
            ("|\\caption{A}\n  \\label{fig:a}|", true),
            ("|\\citep[p.~3]{a, b}| \\cite{a}", true),
            ("|\\textcite{b}|", true),
            ("|\\cite{a}| \\cite{a}", false),
            ("|Figure~\\ref{fig:a}|", false),
            ("|plain text|", false),
            // a letter at a time
            ("\\label{fig:|a|}", true),
            ("\\label{fig:a|}|", true),
            ("\\cite[\\S 3]{a,|b|} \\cite{a}", true),
            ("\\label|{|}", false),
            ("\\label{fig:|a|", false),
            ("\\label{a}|b|", false),
            ("|b|\\label{a}", false),
            ("\\cite[p.~|3|]{a}", false),
            ("\\ref{|a|}", false),
        ] {
            let mut parts = text.split('|');
            let start = parts.next().unwrap().len();
            let edit = start..start + parts.next().unwrap().len();
            assert_eq!(brings_numbers(&text.replace('|', ""), edit), does, "{text}");
        }
    }
}
