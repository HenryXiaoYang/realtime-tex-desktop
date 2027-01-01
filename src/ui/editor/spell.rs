// Spell checking: the system's checker (macOS's NSSpellChecker, so the user's own dictionaries,
// language and learnt words), asked about the words the pages print; the misspelled ones are
// underlined and the right-click menu offers its guesses. Elsewhere nothing is flagged.
use super::*;
use std::collections::{HashMap, HashSet};

/// Whether the system's checker knows `word` in one of `languages` (in whichever language it
/// takes it for, when there are none: that lets most of a mistyped word through).
#[cfg(target_os = "macos")]
fn check(word: &str, languages: &[String]) -> bool {
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::NSString;
    let checker = NSSpellChecker::sharedSpellChecker();
    let text = NSString::from_str(word);
    // no misspelled range: NSNotFound
    let none = |wrong: objc2_foundation::NSRange| wrong.location == isize::MAX as usize;
    if languages.is_empty() {
        return none(checker.checkSpellingOfString_startingAt(&text, 0));
    }
    languages.iter().any(|l| {
        // SAFETY: no word count is asked for, so the pointer may be null
        none(unsafe {
            checker.checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                &text,
                0,
                Some(&NSString::from_str(l)),
                false,
                0,
                std::ptr::null_mut(),
            )
        })
    })
}

#[cfg(not(target_os = "macos"))]
fn check(_: &str, _: &[String]) -> bool {
    true
}

/// The language the user types in, as the system has it.
fn system_language() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        let checker = objc2_app_kit::NSSpellChecker::sharedSpellChecker();
        let first = checker.userPreferredLanguages().iter().next();
        first.map(|l| l.to_string()).into_iter().collect()
    }
    #[cfg(not(target_os = "macos"))]
    vec![]
}

/// Whether the system's checker knows `word`, remembered (it is asked about each word once).
fn known(word: &str, languages: &[String], cache: &mut HashMap<String, bool>) -> bool {
    if let Some(k) = cache.get(word) {
        return *k;
    }
    let k = check(word, languages);
    cache.insert(word.to_string(), k);
    k
}

/// The checker's guesses for `word`, best first.
#[cfg(target_os = "macos")]
pub(super) fn suggestions(word: &str, language: Option<&str>) -> Vec<String> {
    use objc2_app_kit::NSSpellChecker;
    use objc2_foundation::{NSRange, NSString};
    let s = NSString::from_str(word);
    let range = NSRange::new(0, s.length());
    let language = language.map(NSString::from_str);
    NSSpellChecker::sharedSpellChecker()
        .guessesForWordRange_inString_language_inSpellDocumentWithTag(
            range,
            &s,
            language.as_deref(),
            0,
        )
        .map(|a| a.iter().map(|g| g.to_string()).collect())
        .unwrap_or_default()
}

#[cfg(not(target_os = "macos"))]
pub(super) fn suggestions(_: &str, _: Option<&str>) -> Vec<String> {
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
    /// The same, asked in whichever language it takes the word for.
    cache_any: HashMap<String, bool>,
    /// What the document says it is in (`document::spell::languages`), once asked.
    declared: Option<Option<Vec<&'static str>>>,
    /// The languages words are checked in; none for whichever the checker takes each word for.
    languages: Vec<String>,
    /// Whether the last check found the document in none of `languages`.
    foreign: bool,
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
    /// The document is not in the user's language: each word is checked in whichever the checker
    /// takes it for.
    foreign: bool,
}

/// How many different words a document has before it can be told to be in another language: fewer
/// may be a title and its authors.
const TELLING: usize = 50;

impl Spelling {
    /// Check the document without stopping.
    #[cfg(test)]
    fn check(&mut self, source: &str, blocks: &[Range<usize>]) {
        self.start(source.into(), document::spell::words(source, blocks));
        while !self.step(usize::MAX) {}
    }

    /// Check in the languages the document says it is in, the user's own when it says nothing.
    fn speak(&mut self, declared: Option<Vec<&'static str>>) {
        if self.declared.as_ref() == Some(&declared) {
            return;
        }
        self.languages = match &declared {
            Some(codes) => codes.iter().map(|c| c.to_string()).collect(),
            None => system_language(),
        };
        self.declared = Some(declared);
        (self.cache, self.run) = Default::default();
    }

    /// The language the checker's guesses are asked in.
    pub fn language(&self) -> Option<&str> {
        let first = self.languages.first().filter(|_| !self.foreign);
        first.map(String::as_str)
    }

    /// Whether the user's language was taken for a document it is not in: more than a third of
    /// its words unknown, which no amount of mistyping does. Asked at every check, as what a paper
    /// starts with may not be what it goes on with.
    fn wrong_language(&self, run: &Run) -> bool {
        if run.foreign || self.declared != Some(None) || self.languages.is_empty() {
            return false;
        }
        let distinct: HashSet<&str> = run.words.iter().map(|w| w.0.as_str()).collect();
        let wrong: HashSet<&str> = run.found.iter().map(|f| f.1.as_str()).collect();
        distinct.len() >= TELLING && wrong.len() * 3 > distinct.len()
    }

    /// A check of `words`, which are those of the source `of`, to be done in steps.
    fn start(&mut self, of: String, words: Vec<(String, Range<usize>)>) {
        self.run = Some(Run {
            of,
            words,
            next: 0,
            found: vec![],
            foreign: false,
        });
    }

    /// Ask the checker about up to `budget` words it has not been asked about yet; true when the
    /// whole document is done (and `found` is its result).
    fn step(&mut self, budget: usize) -> bool {
        let Some(run) = self.run.as_mut() else {
            return true;
        };
        let (languages, cache) = match run.foreign {
            true => (&[][..], &mut self.cache_any),
            false => (&self.languages[..], &mut self.cache),
        };
        let (mut asked, mut looked) = (0, 0);
        while let Some((word, range)) = run.words.get(run.next) {
            // (one already asked about costs little, but a book has a hundred thousand)
            looked += 1;
            if looked > budget.saturating_mul(KNOWN) {
                return false;
            }
            if !self.ignored.contains(&word.to_lowercase()) {
                if !cache.contains_key(word) {
                    if asked >= budget {
                        return false;
                    }
                    asked += 1;
                }
                if !known(word, languages, cache) {
                    run.found.push((range.clone(), word.clone()));
                }
            }
            run.next += 1;
        }
        if let Some(mut run) = self.run.take() {
            if self.wrong_language(&run) {
                (run.next, run.found, run.foreign) = (0, vec![], true);
                self.run = Some(run);
                return false;
            }
            // words ignored while the check ran are not flagged
            let ignored = &self.ignored;
            self.found = run
                .found
                .into_iter()
                .filter(|(_, w)| !ignored.contains(&w.to_lowercase()))
                .collect();
            self.of = run.of;
            self.foreign = run.foreign;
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
/// How many words already asked about take as long as asking about one.
const KNOWN: usize = 50;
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
            let text = this.update(cx, |d, _| {
                let declared = d.declared_languages();
                d.spelling.speak(declared);
                let ranges: Vec<Range<usize>> = d.blocks.iter().map(|b| b.range.clone()).collect();
                (d.source.to_string(), ranges)
            });
            let Ok((of, ranges)) = text else { return };
            let words = cx.background_executor().spawn(async move {
                let words = document::spell::words(&of, &ranges);
                (of, words)
            });
            let (of, words) = words.await;
            let _ = this.update(cx, |d, _| d.spelling.start(of, words));
            loop {
                let done = this.update(cx, |d, cx| {
                    let done = d.spelling.step(SLICE);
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

    /// What the document's preamble says it is written in: a chapter's is its main file's.
    fn declared_languages(&self) -> Option<Vec<&'static str>> {
        if document::preamble::begin_document(&self.source).is_some() {
            return document::spell::languages(&self.source);
        }
        let main = document::main_for(&self.root, &self.path);
        let main = std::fs::read_to_string(self.root.join(main)).ok()?;
        document::spell::languages(&main)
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
        if self.source != s.of {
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
        let current = !s.found.is_empty() && self.source == s.of;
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
        let found = (self.source == s.of)
            .then(|| {
                s.found
                    .iter()
                    .find(|(r, _)| r.start >= from)
                    .or_else(|| s.found.first())
                    .map(|(r, _)| r.clone())
            })
            .flatten();
        let Some(r) = found else {
            let why = if !AppSettings::get(cx).spell_check {
                "Spell check is off: turn on Underline misspelled words in Settings"
            } else if self.source != s.of {
                "Still checking the spelling"
            } else {
                "No misspelled words"
            };
            self.status = why.to_string();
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
        self.spelling.cache_any.remove(word);
        self.ignore_word(word, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Spelling, near_view};
    use gpui_kit::{bounds, point, px, size};

    fn flagged(declared: Option<Vec<&'static str>>, text: &str) -> Vec<String> {
        let mut spelling = Spelling::default();
        spelling.speak(declared);
        spelling.check(text, std::slice::from_ref(&(0..text.len())));
        spelling.found.into_iter().map(|f| f.1).collect()
    }

    /// With the system's dictionaries.
    #[cfg(target_os = "macos")]
    #[test]
    fn words_are_checked_in_the_documents_language() {
        let english = Some(vec!["en_US"]);
        let typos = "We fix teh speling of this sentense.";
        assert_eq!(flagged(english, typos), ["teh", "speling", "sentense"]);
        let german = "Wir prüfen die Rechtschreibung dieser wenigen deutschen Wörter sehr genau.";
        assert!(flagged(Some(vec!["de"]), german).is_empty());
    }

    /// What is flagged in a paper that does not say its language, by a user of English, after each
    /// of `parts` is added to it.
    #[cfg(target_os = "macos")]
    fn flagged_growing(parts: &[&str]) -> Vec<Vec<String>> {
        let mut spelling = Spelling::default();
        spelling.speak(None);
        spelling.languages = vec!["en_US".into()];
        let mut text = String::new();
        let mut flagged = |part: &&str| {
            text.push_str(part);
            spelling.check(&text, std::slice::from_ref(&(0..text.len())));
            spelling.found.iter().map(|f| f.1.clone()).collect()
        };
        parts.iter().map(&mut flagged).collect()
    }

    #[cfg(target_os = "macos")]
    const TYPOS: &str = "We fix teh speling of this sentense. ";

    /// Names at the top of a paper do not make it one in another language.
    #[cfg(target_os = "macos")]
    #[test]
    fn typos_are_flagged_below_a_title_and_its_authors() {
        const NAMES: &str = "Heat in Thin Rods. Kowalczyk, Szymborska, Bhattacharyya, Venkataraman, \
            Papadopoulos, Georgiou, Takahashi, Wojciechowski, Nakagawa. ";
        let after = flagged_growing(&[NAMES, TYPOS]).pop().unwrap();
        assert!(
            after.ends_with(&["teh", "speling", "sentense"].map(String::from)),
            "{after:?}"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_paper_in_another_language_is_not_flagged_until_it_is_mostly_english() {
        const GERMAN: &str = "Wir prüfen die Rechtschreibung dieser wenigen deutschen Wörter sehr \
            genau. Zuerst beschreiben wir das Verfahren, danach zeigen wir einige Ergebnisse und \
            vergleichen sie mit früheren Arbeiten. Die Wärme breitet sich in dünnen Stäben langsam \
            aus, weil das Metall seine Umgebung kaum erwärmt. Schließlich fassen wir zusammen, welche \
            Fragen noch offen bleiben und wie man sie künftig beantworten könnte. ";
        const ENGLISH: &str = "The heat equation describes how temperature changes over time in a solid \
            body. When one end of the rod is held at a constant value, energy moves along its \
            length until every part reaches the same state. Our method divides the domain into \
            small cells and solves a linear system at each step. Results agree with known \
            solutions, and errors become smaller as more points are used. Because materials \
            differ, we also measure copper, iron, glass and wood under equal conditions, then \
            report which model fits best. Future work could consider curved shapes, moving \
            boundaries, or sources placed near an open surface where cooling dominates. Readers \
            who want further details should look at the appendix, which gives full proofs, tables \
            and program code for several related problems studied during recent years. ";
        let flagged = flagged_growing(&[GERMAN, ENGLISH, TYPOS]);
        assert!(flagged[0].len() < 5, "{:?}", flagged[0]);
        assert!(
            flagged[2].contains(&"speling".to_string()),
            "{:?}",
            flagged[2]
        );
    }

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
