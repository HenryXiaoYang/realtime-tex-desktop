// Spell checking: the system's checker (macOS's NSSpellChecker, so the user's own dictionaries,
// language and learnt words), asked about the words the pages print; the misspelled ones are
// underlined and the right-click menu offers its guesses. Elsewhere nothing is flagged.
use super::*;
use std::collections::{HashMap, HashSet};

/// Whether this system has a checker the app can ask.
pub const AVAILABLE: bool = cfg!(target_os = "macos");

/// Whether the system's checker knows `word`, remembered (it is asked about each word once).
#[cfg(target_os = "macos")]
fn known(word: &str, cache: &mut HashMap<String, bool>) -> bool {
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::NSString;
    if let Some(k) = cache.get(word) {
        return *k;
    }
    let checker = NSSpellChecker::sharedSpellChecker();
    let wrong = checker.checkSpellingOfString_startingAt(&NSString::from_str(word), 0);
    // no misspelled range: NSNotFound
    let k = wrong.location == isize::MAX as usize;
    cache.insert(word.to_string(), k);
    k
}

#[cfg(not(target_os = "macos"))]
fn known(_: &str, _: &mut HashMap<String, bool>) -> bool {
    true
}

/// The checker's guesses for `word`, best first.
#[cfg(target_os = "macos")]
pub(super) fn suggestions(word: &str) -> Vec<String> {
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::{NSRange, NSString};
    let s = NSString::from_str(word);
    let range = NSRange::new(0, s.length());
    NSSpellChecker::sharedSpellChecker()
        .guessesForWordRange_inString_language_inSpellDocumentWithTag(range, &s, None, 0)
        .map(|a| a.iter().map(|g| g.to_string()).collect())
        .unwrap_or_default()
}

#[cfg(not(target_os = "macos"))]
pub(super) fn suggestions(_: &str) -> Vec<String> {
    vec![]
}

/// `word` added to the user's dictionary, for every document.
pub(super) fn learn(word: &str) {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSSpellChecker;
        use objc2_foundation::NSString;
        NSSpellChecker::sharedSpellChecker().learnWord(&NSString::from_str(word));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = word;
}

/// The misspelled words of a document and the source they were found in.
#[derive(Default)]
pub(super) struct Spelling {
    /// Each misspelled word: its source range and the word.
    pub found: Vec<(Range<usize>, String)>,
    /// The source `found` is about: ranges of another source point at the wrong text.
    pub of: String,
    /// What the checker said about each word asked.
    cache: HashMap<String, bool>,
    /// Words left alone for this session (lower case).
    pub ignored: HashSet<String>,
    /// A check of a long document, done a few words at a time so the window stays alive.
    run: Option<Run>,
}

/// A check under way.
struct Run {
    /// The source it is of.
    of: String,
    words: Vec<(String, Range<usize>)>,
    next: usize,
    found: Vec<(Range<usize>, String)>,
}

impl Spelling {
    /// Check the document without stopping.
    #[cfg(test)]
    fn check(&mut self, source: &str, blocks: &[Range<usize>]) {
        while !self.step(source, blocks, usize::MAX) {}
    }

    /// Ask the checker about up to `budget` words it has not been asked about yet; true when the
    /// whole document is done (and `found` is its result).
    fn step(&mut self, source: &str, blocks: &[Range<usize>], budget: usize) -> bool {
        if self.run.as_ref().is_none_or(|r| r.of != source) {
            self.run = Some(Run {
                of: source.to_string(),
                words: document::spell::words(source, blocks),
                next: 0,
                found: vec![],
            });
        }
        let Some(run) = self.run.as_mut() else {
            return true;
        };
        let mut asked = 0;
        while let Some((word, range)) = run.words.get(run.next) {
            if !self.ignored.contains(&word.to_lowercase()) {
                if !self.cache.contains_key(word) {
                    if asked >= budget {
                        return false;
                    }
                    asked += 1;
                }
                if !known(word, &mut self.cache) {
                    run.found.push((range.clone(), word.clone()));
                }
            }
            run.next += 1;
        }
        if let Some(run) = self.run.take() {
            // words ignored while the check ran are not flagged
            let ignored = &self.ignored;
            self.found = run
                .found
                .into_iter()
                .filter(|(_, w)| !ignored.contains(&w.to_lowercase()))
                .collect();
            self.of = run.of;
        }
        true
    }
}

/// Whether a page drawn at `page` is in `view` or less than a view away from it.
fn near_view(page: Bounds<Pixels>, view: Bounds<Pixels>) -> bool {
    let h = view.size.height;
    page.bottom() >= view.top() - h && page.top() <= view.bottom() + h
}

const SPELL_AFTER: std::time::Duration = std::time::Duration::from_millis(900);
/// How many new words are asked about before the window gets a moment, and that moment.
const SLICE: usize = 40;
const BREATH: std::time::Duration = std::time::Duration::from_millis(2);

impl Doc {
    /// The words checked once the pages have stopped changing for a moment, a slice at a time.
    pub(super) fn check_spelling_later(&mut self, cx: &mut Context<Self>) {
        if !AppSettings::get(cx).spell_check {
            // (the words left alone stay so when it is turned on again)
            self.spelling = Spelling {
                ignored: std::mem::take(&mut self.spelling.ignored),
                cache: std::mem::take(&mut self.spelling.cache),
                ..Default::default()
            };
            return;
        }
        self.spell_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SPELL_AFTER).await;
            loop {
                let done = this.update(cx, |d, cx| {
                    let ranges: Vec<Range<usize>> =
                        d.blocks.iter().map(|b| b.range.clone()).collect();
                    let mut spelling = std::mem::take(&mut d.spelling);
                    let done = spelling.step(&d.source, &ranges, SLICE);
                    d.spelling = spelling;
                    if done {
                        cx.notify();
                    }
                    done
                });
                if done.unwrap_or(true) {
                    let _ = this.update(cx, |d, _| d.spell_task = None);
                    return;
                }
                cx.background_executor().timer(BREATH).await;
            }
        }));
    }

    /// The settings switch for spelling was turned on or off.
    pub(super) fn spell_changed(&mut self, cx: &mut Context<Self>) {
        self.spell_task = None;
        self.check_spelling_later(cx);
    }

    /// The misspelled word at source offset `off`, and where it is, when the check is of the
    /// source as it is now.
    pub(super) fn misspelled_at(&self, off: usize) -> Option<(Range<usize>, String)> {
        let s = &self.spelling;
        if s.of != self.source {
            return None;
        }
        s.found
            .iter()
            .find(|(r, _)| r.start <= off && off <= r.end)
            .cloned()
    }

    /// Where the misspelled word drawn at (`x`, `y`) sp on page `n` starts in the source.
    pub(super) fn misspelled_under(&self, n: u32, x: f64, y: f64) -> Option<usize> {
        self.misspelled_on(n)
            .find(|r| {
                let mut boxes = self.boxes_over(n, (*r).clone(), true).into_iter();
                boxes.any(|[l, t, r, b]| (l..=r).contains(&x) && (t..=b).contains(&y))
            })
            .map(|r| r.start)
    }

    /// The misspelled words in the blocks with lines on page `n` (`found` is in source order).
    fn misspelled_on(&self, n: u32) -> impl Iterator<Item = &Range<usize>> {
        let s = &self.spelling;
        let current = !s.found.is_empty() && s.of == self.source;
        self.blocks
            .iter()
            .filter(move |b| current && b.rows.iter().any(|r| r.page == n))
            .flat_map(|b| {
                let from = s.found.partition_point(|(r, _)| r.start < b.range.start);
                s.found[from..]
                    .iter()
                    .map(|(r, _)| r)
                    .take_while(|r| r.start < b.range.end)
            })
    }

    /// Select the next misspelled word after the caret (the first one past the end of the
    /// document), and bring it into view; a note says when there is none.
    pub(super) fn next_misspelling(&mut self, cx: &mut Context<Self>) {
        let from = self
            .caret
            .as_ref()
            .map_or(0, |c| c.off.max(c.anchor.unwrap_or(c.off)));
        let s = &self.spelling;
        let found = (s.of == self.source)
            .then(|| {
                s.found
                    .iter()
                    .find(|(r, _)| r.start >= from)
                    .or_else(|| s.found.first())
                    .map(|(r, _)| r.clone())
            })
            .flatten();
        let Some(r) = found else {
            self.status = "No misspelled words".to_string();
            cx.notify();
            return;
        };
        self.set_caret(r.start, cx);
        self.extending(cx, |d, cx| d.set_caret(r.end, cx));
        self.scroll_to(r.start, true, cx);
    }

    /// Red underlines under the misspelled words on page `n`, when it is in view.
    pub(super) fn render_spelling(&self, n: u32, cx: &App) -> Vec<AnyElement> {
        if self.spelling.found.is_empty() || !self.in_view(n) {
            return vec![];
        }
        let color = cx.theme().danger;
        self.misspelled_on(n)
            .flat_map(|r| self.underlines(n, r.clone(), color))
            .collect()
    }

    /// Whether page `n` was in the view, or near it, when last drawn (one not drawn yet may be).
    fn in_view(&self, n: u32) -> bool {
        let view = self.scroll.bounds();
        let bounds = self.page_bounds.take();
        let page = bounds.iter().find(|(p, _)| *p == n).map(|(_, b)| *b);
        self.page_bounds.set(bounds);
        page.is_none_or(|b| near_view(b, view))
    }

    /// `word` left alone until the app closes.
    pub(super) fn ignore_word(&mut self, word: &str, cx: &mut Context<Self>) {
        self.spelling.ignored.insert(word.to_lowercase());
        self.spelling
            .found
            .retain(|(_, w)| w.to_lowercase() != word.to_lowercase());
        cx.notify();
    }

    /// `word` kept in the user's dictionary from now on.
    pub(super) fn learn_word(&mut self, word: &str, cx: &mut Context<Self>) {
        learn(word);
        self.spelling.cache.remove(word);
        self.ignore_word(word, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Spelling, near_view};
    use gpui_kit::{bounds, point, px, size};

    #[test]
    fn pages_far_from_the_view_are_not_marked() {
        let at = |y: f32, h: f32| bounds(point(px(0.0), px(y)), size(px(100.0), px(h)));
        let view = at(50.0, 400.0);
        for (y, near) in [(0.0, true), (800.0, true), (900.0, false), (-1200.0, false)] {
            assert_eq!(near_view(at(y, 800.0), view), near, "{y}");
        }
    }

    /// A long document (about 100,000 printed words, 6,000 of them different) is checked in
    /// well under a second the second time round and a few seconds the first: `cargo test
    /// --release a_long_document_is_checked -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn a_long_document_is_checked() {
        let dict = std::fs::read_to_string("/usr/share/dict/words").unwrap_or_default();
        let vocab: Vec<&str> = dict
            .lines()
            .filter(|w| w.chars().all(|c| c.is_ascii_lowercase()) && w.len() > 2)
            .step_by(40)
            .take(6000)
            .collect();
        assert!(vocab.len() > 1000, "needs /usr/share/dict/words");
        let mut src = String::from("\\begin{document}\n");
        let mut blocks = vec![];
        let mut seed = 12345u64;
        for _ in 0..2000 {
            let start = src.len();
            for _ in 0..50 {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                src.push_str(vocab[(seed >> 33) as usize % vocab.len()]);
                src.push(' ');
            }
            blocks.push(start..src.len());
            src.push_str("\n\n");
        }
        let mut spelling = Spelling::default();
        let t = std::time::Instant::now();
        spelling.check(&src, &blocks);
        let first = t.elapsed();
        let t = std::time::Instant::now();
        spelling.check(&src, &blocks);
        let again = t.elapsed();
        eprintln!(
            "first {first:?}, again {again:?}, {} flagged of {} blocks",
            spelling.found.len(),
            blocks.len()
        );
    }
}
