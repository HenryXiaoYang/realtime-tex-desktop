// Whose text a printed line is: the file and the place in it that a click on the pages is on. rtex
// tells the file of no line, so the line and those round it are looked for in the document's files.
use super::glyphmap::{GlyphText, char_at, glyph_text_of, visible_chars};
use super::{Preview, caret, outline, scan};
use crate::render::Row;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// A place in one of the document's files.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub file: PathBuf,
    /// The letter clicked, or the nearest text that is certain.
    pub at: usize,
}

/// Letters and digits as `letters` has them.
type Letters = Vec<char>;

/// A printed line that was clicked, and those round it.
pub struct Click {
    /// In the order of the source where rtex tells it (`ordered`), else in the page's.
    lines: Vec<Letters>,
    line: usize,
    /// How many letters are looked up together: a Chinese one says as much as two.
    gram: usize,
    ordered: bool,
    /// The lines of the same paragraph.
    mates: Range<usize>,
    /// The letter clicked, and whether the caret goes after it.
    letter: usize,
    after: bool,
    /// The letters of the word it is in.
    word: Range<usize>,
}

/// How many lines on each side tell the place.
const ROUND: usize = 25;
/// How far apart in the source, in letters, what is printed together may be.
const NEAR: usize = 3000;

/// The most letters that are looked up together.
const MOST: usize = 8;

/// A group of letters.
type Gram = [char; MOST];

/// The groups of `size` letters in `text`, one from each.
fn grams(text: &[char], size: usize) -> impl Iterator<Item = Gram> {
    text.windows(size).map(|w| {
        let mut gram = ['\0'; MOST];
        gram[..w.len()].copy_from_slice(w);
        gram
    })
}

/// The letters and digits of `text`: spaces, dashes, quotes and signs print in many ways.
fn letters(text: impl IntoIterator<Item = char>) -> Letters {
    text.into_iter().filter(|c| c.is_alphanumeric()).collect()
}

impl Click {
    /// The click at (`x`, `y`) sp on the layout's line `line` of `page`; none beside its letters.
    pub fn new(preview: &Preview, page: u32, line: usize, (x, y): (f64, f64)) -> Option<Self> {
        let dl = preview.pages.get(&page)?;
        let ordered = dl.lines.get(line)?.unit.is_some();
        // a line of the text has the number of its paragraph, in the order LaTeX read them; a
        // footnote or a table has none. rtex does not send a page again when only these numbers
        // moved, so they are in order on one page alone
        let mut round: Vec<(u32, Option<i64>, usize)> = vec![];
        for (&p, dl) in &preview.pages {
            if ordered || p == page {
                let lines = dl.lines.iter().enumerate();
                let lines = lines.filter(|(_, l)| !ordered || l.unit.is_some());
                round.extend(lines.map(|(i, l)| (p, l.unit.filter(|_| ordered), i)));
            }
        }
        round.sort_unstable();
        let at = round.iter().position(|r| (r.0, r.2) == (page, line))?;
        let from = at.saturating_sub(ROUND);
        let text = |&(page, _, line): &(u32, Option<i64>, usize)| -> GlyphText {
            let dl = preview.pages[&page].clone();
            let row = Row {
                dl,
                line,
                dx: 0.0,
                dy: 0.0,
            };
            glyph_text_of(&[&row])
        };
        let clicked = text(&round[at]);
        let (i, after) = char_at(&clicked, x, y)?;
        let printed = &clicked.text;
        let letter = |c: &char| c.is_alphanumeric();
        // (a sign or a space: the letter before it, else the first)
        let i = match (0..=i).rev().find(|&k| letter(&printed[k])) {
            Some(k) => k,
            None => printed.iter().position(letter)?,
        };
        let round = &round[from..(at + ROUND + 1).min(round.len())];
        let at = at - from;
        let mate = |k: &usize| ordered && round[*k].1 == round[at].1;
        let first = (0..at).rev().take_while(mate).last().unwrap_or(at);
        let last = (at..round.len()).take_while(mate).last().unwrap_or(at);
        let count = |to: usize| printed[..to].iter().filter(|c| letter(c)).count();
        let start = (0..i).rev().find(|&k| !letter(&printed[k]));
        let end = (i..printed.len()).find(|&k| !letter(&printed[k]));
        let lines: Vec<Letters> = round.iter().map(|r| letters(text(r).text)).collect();
        let all = || lines.iter().flatten();
        let dense = all().filter(|c| caret::spaceless(**c)).count() * 2 > all().count();
        Some(Self {
            gram: if dense { MOST / 2 } else { MOST },
            lines,
            line: at,
            ordered,
            mates: first..last + 1,
            letter: count(i),
            after,
            word: count(start.map_or(0, |k| k + 1))..count(end.unwrap_or(printed.len())),
        })
    }
}

/// The letters the files print, in the order of the document, the bibliography's after them.
#[derive(Default)]
struct Source {
    text: Letters,
    /// Where each stands in the joined text, or after its end in the .bib files', and whether a
    /// word begins there.
    at: Vec<(Range<usize>, bool)>,
    /// Where the bibliography's begin.
    bib: usize,
}

impl Source {
    fn add(&mut self, text: &str, base: usize, hidden: &[Range<usize>]) {
        let mut begins = true;
        let mut hidden = hidden.iter().peekable();
        for (c, r) in visible_chars(text) {
            while hidden.next_if(|h| h.end <= r.start).is_some() {}
            if !c.is_alphanumeric() || hidden.peek().is_some_and(|h| h.contains(&r.start)) {
                begins = true;
                continue;
            }
            self.text.push(c);
            self.at.push((base + r.start..base + r.end, begins));
            begins = false;
        }
    }

    /// The letters that stand in `range` of the texts.
    fn within(&self, range: &Range<usize>) -> Range<usize> {
        let of = |at: usize| self.at.partition_point(|a| a.0.start < at);
        of(range.start)..of(range.end)
    }

    /// Where `word` stands in `range`, if once: as a word, else in one (a formula has no spaces).
    fn only(&self, word: &[char], range: Range<usize>) -> Option<usize> {
        let n = word.len();
        if n == 0 || range.len() < n {
            return None;
        }
        let ends = |k: usize| self.at.get(k).is_none_or(|a| a.1);
        let mut there = (range.start..=range.end - n).filter(|&k| self.text[k..k + n] == *word);
        let mut whole = there.clone().filter(|&k| ends(k) && ends(k + n));
        let one = |first: usize, more: bool| (!more).then_some(first);
        match whole.next() {
            Some(first) => one(first, whole.next().is_some()),
            None => one(there.next()?, there.next().is_some()),
        }
    }
}

/// The commands of `text` that say what others print: their words are not where they are printed.
fn definitions(text: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    const COMMANDS: [&str; 5] = [
        "\\newcommand",
        "\\renewcommand",
        "\\providecommand",
        "\\newtheorem",
        "\\def",
    ];
    for cmd in COMMANDS {
        for (at, _) in text.match_indices(cmd) {
            let Some(open) = text[at..].find('{').map(|i| at + i) else {
                continue;
            };
            // `{\name}[n]{…}`
            let mut end = scan::group_close(text, open).unwrap_or(open);
            while let Some(next) = text[end + 1..].chars().next() {
                let close = match next {
                    '[' => scan::opts_close(text, end + 1),
                    '{' => scan::group_close(text, end + 1),
                    _ => None,
                };
                let Some(close) = close else { break };
                end = close;
            }
            out.push(at..end + 1);
        }
    }
    out.sort_by_key(|r| r.start);
    out
}

/// A run of the line's letters found in the source.
struct Found {
    /// Where each group of letters begins: in the line, and in the source.
    hits: Vec<(usize, usize)>,
}

impl Found {
    fn start(&self) -> usize {
        self.hits[0].1
    }

    fn end(&self, gram: usize) -> usize {
        self.hits[self.hits.len() - 1].1 + gram
    }

    /// Enough of a line of `len` letters to stand by itself.
    fn strong(&self, len: usize, gram: usize) -> bool {
        let mut to = 0;
        let mut covered = 0;
        for &(i, _) in &self.hits {
            covered += i + gram - i.max(to);
            to = i + gram;
        }
        self.hits.len() >= 3 && covered * 2 >= len
    }
}

/// Where the groups of letters stand in the source.
type Index = HashMap<Gram, Vec<usize>>;

/// The places where most of `line` stands, the most first.
fn found(line: &[char], gram: usize, index: &Index) -> Vec<Found> {
    let mut hits: Vec<(usize, usize)> = vec![];
    for (i, g) in grams(line, gram).enumerate() {
        let at = index.get(&g).filter(|at| at.len() <= 256);
        hits.extend(at.into_iter().flatten().map(|&j| (j, i)));
    }
    hits.sort_unstable();
    let mut out: Vec<Found> = vec![];
    // (a footnote or a macro may stand between two words)
    const APART: usize = 400;
    for _ in 0..8 {
        // the best run through the hits that goes on in both: a skip costs, the more the further
        const HIT: usize = 40;
        let mut best: Vec<(usize, Option<usize>)> = Vec::with_capacity(hits.len());
        for (n, &(j, i)) in hits.iter().enumerate() {
            let before = (0..n).rev().take_while(|&k| hits[k].0 + APART >= j);
            let before = before.filter(|&k| hits[k].0 < j && hits[k].1 < i);
            let after = |k: usize| {
                let skip = (j - hits[k].0).abs_diff(i - hits[k].1);
                let cost = if skip == 0 { 0 } else { 2 * HIT + skip };
                best[k].0.saturating_sub(cost)
            };
            let last = before.map(|k| (after(k), k)).max().filter(|l| l.0 > 0);
            best.push((HIT + last.map_or(0, |l| l.0), last.map(|l| l.1)));
        }
        let Some(mut n) = (0..hits.len()).max_by_key(|&n| (best[n].0, std::cmp::Reverse(n))) else {
            break;
        };
        let mut run = vec![(hits[n].1, hits[n].0)];
        while let Some(k) = best[n].1 {
            n = k;
            run.push((hits[n].1, hits[n].0));
        }
        run.reverse();
        let (from, to) = (run[0].1, run[run.len() - 1].1);
        hits.retain(|h| h.0 < from || h.0 > to);
        if out
            .first()
            .is_some_and(|f: &Found| run.len() * 5 < f.hits.len() * 3)
        {
            break;
        }
        out.push(Found { hits: run });
    }
    out
}

/// How much a line so many lines from the click says of its place.
fn weight(lines: usize) -> usize {
    match lines {
        0..3 => 4,
        3..7 => 2,
        _ => 1,
    }
}

/// How many of the groups of letters of the lines round the click agree with each place, by their
/// weights.
struct Votes {
    /// From where in the source, and how many.
    steps: Vec<(usize, usize)>,
    most: usize,
    all: usize,
    gram: usize,
}

impl Votes {
    fn new(click: &Click, index: &Index, source: &Source) -> Self {
        let (bib, end) = (source.bib, source.text.len() + 1);
        let mut ends: Vec<(usize, isize)> = vec![];
        let mut all = 0;
        for (n, line) in click.lines.iter().enumerate() {
            if n == click.line {
                continue;
            }
            // (a figure's caption may be printed over its paragraph)
            let ordered = click.ordered && !click.mates.contains(&n);
            let before = n < click.line;
            let weight = weight(n.abs_diff(click.line));
            for g in grams(line, click.gram) {
                all += weight;
                let Some(at) = index.get(&g).filter(|at| at.len() <= 64) else {
                    continue;
                };
                // where the click can be, as far as these letters say; the references are printed
                // in an order of their own, after the text
                let mut can: Vec<Range<usize>> = vec![];
                for &j in at {
                    let (from, to) = (j.saturating_sub(NEAR), (j + NEAR).min(bib));
                    let from = if ordered && before { j } else { from };
                    match (j < bib, before) {
                        (true, true) if click.ordered => can.extend([from..to, bib..end]),
                        (true, _) if !ordered => can.push(from..to),
                        (true, _) => can.push(from..j + 1),
                        (false, false) if ordered => can.push(0..end),
                        (false, _) => can.push(bib..end),
                    }
                }
                can.sort_unstable_by_key(|r| r.start);
                let mut to = 0;
                for r in can {
                    // (letters that stand twice in reach say so once)
                    let from = r.start.max(to);
                    if from < r.end {
                        ends.extend([(from, weight as isize), (r.end, -(weight as isize))]);
                        to = r.end;
                    }
                }
            }
        }
        ends.sort_unstable();
        let (mut now, mut steps) = (0isize, vec![(0, 0)]);
        for (at, by) in ends {
            now += by;
            match steps.last_mut() {
                Some(last) if last.0 == at => last.1 = now as usize,
                _ => steps.push((at, now as usize)),
            }
        }
        let most = steps.iter().map(|s| s.1).max().unwrap_or(0);
        let gram = click.gram;
        Self {
            steps,
            most,
            all,
            gram,
        }
    }

    /// The lines round the click are in the files, and together.
    fn known(&self) -> bool {
        self.most >= self.gram && self.most * 5 >= self.all
    }

    /// `run` is where these lines are, or tells more than the ones that are not there.
    fn agree(&self, run: &Found) -> bool {
        self.known() && self.with(run) >= self.most
    }

    /// How many agree with `run`, its own letters among them.
    fn with(&self, run: &Found) -> usize {
        let step = self.steps.partition_point(|s| s.0 <= run.start()) - 1;
        self.steps[step].1 + weight(0) * run.hits.len()
    }

    /// The stretch of the source that agrees most, unless another far off does nearly as well.
    fn between(&self) -> Option<Range<usize>> {
        let n = self.steps.iter().position(|s| s.1 == self.most)?;
        // (a few letters that also stand somewhere else do not end it)
        let less = |s: &(usize, usize)| s.1 + self.gram <= self.most;
        let end = self.steps[n..].iter().position(less)?;
        let start = self.steps[..n].iter().rposition(less).map_or(0, |k| k + 1);
        let range = self.steps[start].0..self.steps[n + end].0;
        let far = |s: &&(usize, usize)| s.0 + NEAR < range.start || s.0 > range.end + NEAR;
        let other = self.steps.iter().filter(far).map(|s| s.1).max();
        let alone = other.is_none_or(|o| o * 5 < self.most * 4);
        (self.known() && alone && range.len() < NEAR).then_some(range)
    }
}

/// The document's files: those LaTeX reads, joined, and the .bib files after them.
struct Files<'a> {
    tex: &'a [(PathBuf, String)],
    joined: outline::Joined,
    bibs: &'a [(PathBuf, String)],
}

impl Files<'_> {
    /// The file that `at` of the texts is in, and the place there.
    fn place(&self, at: usize) -> (&Path, usize) {
        let mut rest = at;
        let whole = self.joined.text.len();
        if at < whole {
            let (file, at, _) = self.joined.place(at);
            return (&self.tex[file].0, at);
        }
        rest -= whole;
        for (path, text) in self.bibs {
            if rest <= text.len() {
                return (path, rest);
            }
            rest -= text.len();
        }
        unreachable!("the texts end before {at}")
    }

    /// The .bib entry round `at` of the texts, as a place in them.
    fn entry(&self, at: usize) -> Option<Range<usize>> {
        let (file, there) = self.place(at);
        let text = &self.bibs.iter().find(|b| b.0 == file)?.1;
        let start = text[..there].rfind("\n@").map_or(0, |i| i + 1);
        let end = text[there..].find("\n@").map_or(text.len(), |i| there + i);
        Some(at - (there - start)..at + (end - there))
    }

    /// Whether `line` may be from `at` of the texts, though the lines round it are not: a title and
    /// the list of figures are printed on their own, a footnote and a table (which are in no order)
    /// where there is room.
    fn moves(&self, at: usize, line: &[char], ordered: bool) -> bool {
        let text = &self.joined.text;
        if at >= text.len() {
            return true;
        }
        const TITLE: [&str; 7] = [
            "title",
            "subtitle",
            "author",
            "date",
            "thanks",
            "affil",
            "institute",
        ];
        const NOTE: [&str; 2] = ["footnote", "footnotetext"];
        const BOXES: [&str; 4] = ["table", "table*", "figure", "figure*"];
        let from = text.floor_char_boundary(at.saturating_sub(4000));
        let part = &text[from..at];
        let groups = caret::open_groups(part, 0, part.len());
        let within = |names: &[&str]| groups.iter().any(|g| names.contains(&g.0.as_str()));
        let listed = line.last().is_some_and(char::is_ascii_digit);
        within(&TITLE)
            || listed && within(&["caption"])
            || !ordered
                && (within(&NOTE)
                    || scan::envs_at(part, part.len())
                        .iter()
                        .any(|e| BOXES.contains(&e.as_str())))
    }
}

/// Whose text the click is on, among the files LaTeX reads (`tex`, the main one first, their names
/// from `dir`) and the .bib files; none when it is not certain, or no file has it.
pub fn whose(
    click: &Click,
    tex: &[(PathBuf, String)],
    dir: &Path,
    bibs: &[(PathBuf, String)],
) -> Option<Place> {
    let joined = outline::Joined::new(tex, dir);
    let files = Files { tex, joined, bibs };
    let text = &files.joined.text;
    let mut source = Source::default();
    source.add(text, 0, &definitions(text));
    source.bib = source.text.len();
    let mut base = text.len();
    for (_, bib) in bibs {
        source.add(bib, base, &[]);
        base += bib.len();
    }
    let lines = click.lines.iter().flat_map(|l| grams(l, click.gram));
    let mut index: Index = lines.map(|g| (g, vec![])).collect();
    for (j, g) in grams(&source.text, click.gram).enumerate() {
        if let Some(at) = index.get_mut(&g) {
            at.push(j);
        }
    }
    let votes = Votes::new(click, &index, &source);
    let look = Look {
        click,
        files,
        source,
        index,
        votes,
    };
    let (file, at) = look.files.place(look.place()?);
    let file = file.to_path_buf();
    Some(Place { file, at })
}

struct Look<'a> {
    click: &'a Click,
    files: Files<'a>,
    source: Source,
    index: Index,
    votes: Votes,
}

/// The places these give are in the texts of `files`.
impl Look<'_> {
    fn place(&self) -> Option<usize> {
        if let Some(at) = self.heading() {
            return Some(at);
        }
        let runs = self.runs();
        match runs.is_empty() {
            false => self.within(&runs),
            true => self.between(),
        }
    }

    fn line(&self) -> &[char] {
        &self.click.lines[self.click.line]
    }

    fn word(&self) -> &[char] {
        &self.line()[self.click.word.clone()]
    }

    /// The caret at the letter clicked, which is the source's `k`th.
    fn letter(&self, k: usize) -> usize {
        let at = &self.source.at[k].0;
        if self.click.after { at.end } else { at.start }
    }

    /// The same, in its word, which begins at the `k`th.
    fn in_word(&self, k: usize) -> usize {
        self.letter(k + self.click.letter - self.click.word.start)
    }

    /// In a heading with its number, or its line in the table of contents, with the page.
    fn heading(&self) -> Option<usize> {
        let same = |h: &outline::Heading| {
            let title = letters(h.title.chars());
            let mut entry = letters(h.number.iter().flat_map(|n| n.chars()));
            let numbered = !entry.is_empty();
            entry.extend(&title);
            !title.is_empty()
                && self.line().strip_prefix(&entry[..]).is_some_and(|page| {
                    page.iter().all(char::is_ascii_digit) && (numbered || !page.is_empty())
                })
        };
        let heads = outline::outline(&self.files.joined.text);
        let mut heads = heads.into_iter().filter(|h| self.click.ordered && same(h));
        let (Some(h), None) = (heads.next(), heads.next()) else {
            return None;
        };
        let word = self.source.only(self.word(), self.source.within(&h.text));
        Some(word.map_or(h.text.start, |k| self.in_word(k)))
    }

    /// Where the line stands, as far as the lines round it allow: the likeliest first.
    fn runs(&self) -> Vec<Found> {
        let mut runs = found(self.line(), self.click.gram, &self.index);
        runs.retain(|f| {
            let at = self.source.at[f.start()].0.start;
            let alone = self.votes.all < 5 * self.click.gram;
            self.votes.agree(f)
                || f.strong(self.line().len(), self.click.gram)
                    && (alone || self.files.moves(at, self.line(), self.click.ordered))
        });
        // of those with most of the line, the one that its lines agree with (they say little of a
        // footnote)
        let most = runs.iter().map(|f| f.hits.len()).max().unwrap_or(0);
        let less = if self.click.ordered {
            self.click.gram
        } else {
            1
        };
        runs.retain(|f| f.hits.len() + less > most);
        runs.sort_by_key(|f| std::cmp::Reverse(self.votes.with(f)));
        runs
    }

    /// The letter clicked where the line stands, unless that may be in two files.
    fn within(&self, runs: &[Found]) -> Option<usize> {
        let (run, gram) = (&runs[0], self.click.gram);
        let (at, letter) = (&self.source.at, self.click.letter);
        let file = |f: &Found| self.files.place(at[f.start()].0.start).0;
        let near = |f: &&Found| self.votes.with(f) + gram * 3 / 8 > self.votes.with(run);
        if runs.iter().filter(near).any(|f| file(f) != file(run)) {
            return None;
        }
        let over = |h: &&(usize, usize)| (h.0..h.0 + gram).contains(&letter);
        if let Some(&(i, j)) = run.hits.iter().find(over) {
            return Some(self.letter(j + letter - i));
        }
        // between what was found on its left and on its right, no further than the line goes on
        let left = run.hits.iter().rfind(|h| h.0 + gram <= letter);
        let right = run.hits.iter().find(|h| h.0 > letter);
        let (from, more) = match left {
            Some(&(i, j)) => (j + gram, self.line().len() - i - gram),
            None => (run.start().saturating_sub(self.line().len() + gram), 0),
        };
        let to = right.map_or(from + more + gram, |h| h.1);
        let to = to.min(self.source.text.len());
        if let Some(k) = self.source.only(self.word(), from..to) {
            return Some(self.in_word(k));
        }
        let entry = self.files.entry(at[run.start()].0.start);
        Some(match (entry, left) {
            (Some(entry), _) => entry.start,
            (None, Some(_)) => at[from - 1].0.end,
            (None, None) => at[run.start()].0.start,
        })
    }

    /// A line that has too little to be found, or is all LaTeX's: by the lines on both sides.
    fn between(&self) -> Option<usize> {
        let (click, source) = (self.click, &self.source);
        let range = self.votes.between()?;
        if range.start >= source.bib {
            // a short line of a reference: it goes with the one before it
            let before = click.lines.get(click.line.checked_sub(1)?)?;
            let runs = found(before, click.gram, &self.index);
            let run = runs.iter().find(|f| f.start() >= source.bib)?;
            let entry = self.files.entry(source.at[run.start()].0.start)?;
            let k = source.only(self.word(), source.within(&entry))?;
            return Some(self.in_word(k));
        }
        // (its ends are the last letters that stand before it, and the first after it)
        let end = (range.end + click.gram).min(source.bib);
        let range = (range.start + click.gram).min(end)..end;
        if !click.ordered {
            // no telling where it stands: all of the line, or nothing
            let k = source.only(self.line(), range)?;
            return Some(self.letter(k + click.letter));
        }
        // where another line is; all of it, but for the number LaTeX gives it, when it is short
        let lies = |n: usize| {
            let line = click.lines.get(n)?;
            let run = found(line, click.gram, &self.index).into_iter().next();
            if let Some(run) = run.filter(|f| self.votes.agree(f)) {
                return Some(run.start()..run.end(click.gram));
            }
            let title = &line[line.iter().take_while(|c| c.is_numeric()).count()..];
            let k = source.only(title, range.clone())?;
            Some(k..k + title.len())
        };
        // (the line itself, when it is a title: its words may stand near it too)
        let itself = std::iter::once(click.line);
        let mates = click.mates.clone().filter(|&n| n != click.line);
        let mate = itself.chain(mates).find_map(lies);
        // between the two next to it, unless one is a figure's caption, printed elsewhere
        let before = click.line.checked_sub(1).and_then(lies);
        let gap = before
            .zip(lies(click.line + 1))
            .map(|(a, b)| a.end..b.start);
        // (as long as the line, near enough: else it is in a file that the app does not know)
        let gap = gap.filter(|gap| !gap.is_empty() && gap.len() * 2 >= self.line().len());
        let known = mate.iter().flat_map(|mate| [mate.clone(), range.clone()]);
        let there = gap.clone().into_iter().chain(known);
        if let Some(k) = there.into_iter().find_map(|r| source.only(self.word(), r)) {
            return Some(self.in_word(k));
        }
        // what LaTeX prints with a text goes with it: the number over a chapter's title
        let file = |k: usize| self.files.place(source.at[k].0.start).0;
        match gap.filter(|gap| file(gap.start - 1) == file(gap.end)) {
            Some(gap) => Some(source.at[gap.start - 1].0.end),
            None => Some(source.at[mate?.start].0.start),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PT: f64 = 65536.0;

    /// A page with a line for each text, `(paragraph, text)`, every letter 5 pt wide.
    fn page(lines: &[(Option<i64>, &str)]) -> Preview {
        pages(&[lines])
    }

    fn pages(pages: &[&[(Option<i64>, &str)]]) -> Preview {
        let updates = (1..).zip(pages).map(|(n, lines)| update(n, lines));
        let mut preview = Preview::default();
        preview.apply_layout(updates.collect(), pages.len() as u32, vec![], None);
        preview
    }

    fn update(n: u32, lines: &[(Option<i64>, &str)]) -> crate::engine::PageUpdate {
        let line = |(n, (unit, text)): (usize, &(Option<i64>, &str))| {
            let y = (n + 1) as f64 * 12.0 * PT;
            let letters = text.chars().enumerate().filter(|(_, c)| *c != ' ');
            let glyph = |(i, c): (usize, char)| {
                json!([
                    "g",
                    1,
                    c as u32,
                    1,
                    (i + 1) as f64 * 5.0 * PT,
                    y,
                    5.0 * PT,
                    0
                ])
            };
            let items: Vec<_> = letters.map(glyph).collect();
            json!({"unit": unit, "x": 0.0, "y": y, "w": 500.0 * PT, "h": 7.0 * PT, "d": 0.0, "items": items})
        };
        let lines: Vec<_> = lines.iter().enumerate().map(line).collect();
        let fonts = json!({"1": {"id": 1, "size": 10.0 * PT}});
        let page = json!({"page": n, "dl": {"fonts": fonts, "lines": lines}});
        serde_json::from_value(page).unwrap()
    }

    /// Paragraphs added on the first page moved the numbers of the second, which rtex did not send
    /// again.
    #[test]
    fn the_lines_round_a_click_come_as_the_pages_do() {
        let first = [(Some(7), "one"), (Some(8), "two"), (Some(9), "three")];
        let second = [(Some(6), "four"), (Some(7), "five"), (Some(8), "six")];
        let at = (6.0 * PT, 9.0 * PT);
        let click = Click::new(&pages(&[&first, &second]), 2, 0, at).unwrap();
        let lines: Vec<String> = click.lines.iter().map(|l| l.iter().collect()).collect();
        assert_eq!(lines, ["one", "two", "three", "four", "five", "six"]);
        assert_eq!((click.line, click.mates), (3, 3..4));
    }

    /// Where a click on the start of `word` in the `n`th line leads: the file, and what follows.
    fn click(
        lines: &[(Option<i64>, &str)],
        files: &[(&str, &str)],
        n: usize,
        word: &str,
    ) -> Option<(String, String)> {
        let dir = std::env::temp_dir().join(format!(
            "rtd-whose-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let all = files.iter().map(|(n, t)| (dir.join(n), t.to_string()));
        let (bibs, tex): (Vec<_>, Vec<_>) = all.partition(|f| f.0.extension().unwrap() == "bib");
        let x = lines[n].1[..lines[n].1.find(word).unwrap()].chars().count() + 1;
        let at = (
            (x as f64 * 5.0 + 1.0) * PT,
            ((n + 1) as f64 * 12.0 - 3.0) * PT,
        );
        let click = Click::new(&page(lines), 1, n, at).unwrap();
        let place = whose(&click, &tex, &dir, &bibs);
        let _ = std::fs::remove_dir_all(&dir);
        place.map(|p| {
            let name = p.file.file_name().unwrap().to_string_lossy().to_string();
            let text = files.iter().find(|f| f.0 == name).unwrap().1;
            (name, text[p.at..].chars().take(12).collect())
        })
    }

    const SAME: &str = "All samples were cut from the same bar.";

    #[test]
    fn the_same_sentence_twice_is_the_one_clicked() {
        let files = [
            (
                "main.tex",
                "\\begin{document}\nOpening words of it.\n\n\\input{a}\n\n\\input{b}\n\\end{document}\n",
            ),
            (
                "a.tex",
                "All samples were cut from the same bar.\n\nOnly the first file says this.\n",
            ),
            (
                "b.tex",
                "All samples were cut from the same bar.\n\nThe second file has that instead.\n",
            ),
        ];
        let lines = [
            (Some(1), "Opening words of it."),
            (Some(2), SAME),
            (Some(3), "Only the first file says this."),
            (Some(4), SAME),
            (Some(5), "The second file has that instead."),
        ];
        let at = |n, word| click(&lines, &files, n, word);
        let to = |file: &str, text: &str| Some((file.to_string(), text.to_string()));
        assert_eq!(at(0, "words"), to("main.tex", "words of it."));
        assert_eq!(at(1, "samples"), to("a.tex", "samples were"));
        assert_eq!(at(3, "samples"), to("b.tex", "samples were"));
    }

    #[test]
    fn what_no_file_has_is_nobodys() {
        let files = [
            (
                "main.tex",
                "\\newcommand{\\who}{Fourier heat model}\n\\newcommand{\\bring}[1]{\\input{#1}}\n\\begin{document}\n\\section{\\who}\nThe chapter says what \\who{} is, in its own words.\n\n\\bring{gone}\n\nThe closing words are these and no others.\n\\end{document}\n",
            ),
            ("a.tex", ""),
        ];
        let lines = [
            (Some(1), "1 Fourier heat model"),
            (
                Some(2),
                "The chapter says what Fourier heat model is, in its own words.",
            ),
            (Some(3), "Only LaTeX knows the file of this line."),
            (Some(4), "The closing words are these and no others."),
        ];
        // (by the macro: where it stands, not where it is defined)
        let (_, text) = click(&lines, &files, 1, "heat").unwrap();
        assert_eq!(text, " \\who{} is, ");
        assert_eq!(click(&lines, &files, 0, "Fourier"), None);
        for word in ["Only", "the", "line"] {
            assert_eq!(click(&lines, &files, 2, word), None, "{word}");
        }
    }

    #[test]
    fn a_reference_is_in_the_bib_file_and_a_footnote_where_it_is_written() {
        let files = [
            (
                "main.tex",
                "\\begin{document}\nHeat is old\\footnote{As The Analytical Theory of Heat has it.} and well known.\n\n\\bibliography{refs}\n\\end{document}\n",
            ),
            (
                "refs.bib",
                "@article{c,\n  author = {Crank, John},\n  title = {A practical method for solutions},\n}\n\n@book{f,\n  author = {Fourier, Joseph},\n  title = {The Analytical Theory of Heat},\n  publisher = {Dover},\n}\n",
            ),
        ];
        let lines = [
            (Some(1), "Heat is old1 and well known."),
            (Some(1), "References"),
            (Some(1), "John Crank. A practical method for solutions."),
            (Some(1), "Joseph Fourier. The Analytical Theory of Heat."),
            (Some(1), "Dover, 1822."),
            (None, "1As The Analytical Theory of Heat has it."),
        ];
        let at = |n, word| click(&lines, &files, n, word).map(|p| p.0);
        assert_eq!(at(3, "Analytical").as_deref(), Some("refs.bib"));
        assert_eq!(at(4, "Dover").as_deref(), Some("refs.bib"));
        assert_eq!(at(5, "Theory").as_deref(), Some("main.tex"));
        assert_eq!(at(1, "References"), None);
    }
}
