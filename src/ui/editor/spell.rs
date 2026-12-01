// Spell checking: the system's checker (macOS's NSSpellChecker, so the user's own dictionaries,
// language and learnt words), asked about the words the pages print; the misspelled ones are
// underlined and the right-click menu offers its guesses. Elsewhere nothing is flagged.
use super::*;
use std::collections::{HashMap, HashSet};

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
}

impl Spelling {
    fn check(&mut self, source: &str, blocks: &[Range<usize>]) {
        let mut found = vec![];
        for (word, range) in document::spell::words(source, blocks) {
            if !self.ignored.contains(&word.to_lowercase()) && !known(&word, &mut self.cache) {
                found.push((range, word));
            }
        }
        self.found = found;
        self.of = source.to_string();
    }
}

const SPELL_AFTER: std::time::Duration = std::time::Duration::from_millis(900);

impl Doc {
    /// The words checked once the pages have stopped changing for a moment.
    pub(super) fn check_spelling_later(&mut self, cx: &mut Context<Self>) {
        if !AppSettings::get(cx).spell_check {
            if !self.spelling.found.is_empty() {
                self.spelling = Spelling::default();
            }
            return;
        }
        self.spell_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SPELL_AFTER).await;
            let _ = this.update(cx, |d, cx| {
                let ranges: Vec<Range<usize>> = d.blocks.iter().map(|b| b.range.clone()).collect();
                let mut spelling = std::mem::take(&mut d.spelling);
                spelling.check(&d.source, &ranges);
                d.spelling = spelling;
                cx.notify();
            });
        }));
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

    /// Red underlines under the misspelled words on page `n`.
    pub(super) fn render_spelling(&self, n: u32, cx: &App) -> Vec<AnyElement> {
        let s = &self.spelling;
        if s.of != self.source || s.found.is_empty() {
            return vec![];
        }
        let color = cx.theme().danger;
        s.found
            .iter()
            .flat_map(|(r, _)| self.underlines(n, r.clone(), color))
            .collect()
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
