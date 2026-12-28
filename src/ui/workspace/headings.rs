// What the outline lists: the sections of the whole document in the order LaTeX reads them, also
// those in the files the main one brings in, with the figures, tables and equations under them.
// Found off the main thread; and what follows from where they stand: the rows, and which section
// can change places with which.
use super::rows::{self, Row};
use crate::document::{self, Joined, Printed};
use gpui_kit::SharedString;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// A heading, or a figure, table or equation.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Entry {
    /// Its file and title: the same after an edit elsewhere, and when the project opens again.
    pub id: SharedString,
    /// The file it is in, and where.
    pub file: SharedString,
    pub offset: usize,
    /// Where in the whole document's text.
    at: usize,
    /// Which of its file's headings it is.
    pub nth: usize,
    /// How large a heading: 0 is a chapter, 1 a section. None for a figure and the like.
    pub kind: Option<usize>,
    /// What else it is: Figure, Table, Equation; or empty.
    pub what: &'static str,
    /// How deep it stands, and how far below a section (for the setting).
    pub level: usize,
    depth: usize,
    pub number: Option<String>,
    pub title: SharedString,
    /// Its title's TeX.
    pub tex: String,
    /// The commands that bring its file in, the outermost first: their file and place.
    via: Vec<(SharedString, usize)>,
}

impl Entry {
    /// Whether its number, its title as it reads or in TeX, or what it is has the words of `query`.
    pub fn fits(&self, query: &str) -> bool {
        let number = self.number.as_deref().unwrap_or_default();
        let text = format!("{number} {} {} {}", self.title, self.tex, self.what);
        rows::matches(&text.to_lowercase(), query)
    }
}

/// The document as last looked at.
#[derive(Default)]
pub(super) struct Whole {
    pub entries: Arc<[Entry]>,
    /// Whether it has chapters.
    pub chapters: bool,
    main: String,
    joined: Option<Joined>,
    names: Vec<Option<SharedString>>,
    /// The numbers LaTeX printed at the last run, and when it wrote them.
    printed: Vec<Printed>,
    toc: Option<SystemTime>,
}

impl Whole {
    /// The last heading at or before `at` of `file`, wherever that is brought in.
    pub fn heading_at(&self, file: &str, at: usize) -> Option<usize> {
        let file = |n: &Option<SharedString>| n.as_ref().is_some_and(|n| *n == *file);
        let file = self.names.iter().position(file)?;
        let at = self.joined.as_ref()?.at(file, at)?;
        self.entries
            .iter()
            .rposition(|e| e.kind.is_some() && e.at <= at)
    }
}

/// The document that `file` of the project at `root` is part of (none: the project's own), with
/// the text of the files that are `open`. `toc` is the contents file LaTeX wrote for these texts, if it
/// did, and when. `last` is what it was before.
pub(super) fn look(
    root: &Path,
    file: Option<&str>,
    open: &[(String, String)],
    toc: Option<&(SystemTime, Arc<str>)>,
    last: &Whole,
) -> Whole {
    let main = match file {
        Some(file) => Some(document::main_for(root, file)),
        None => document::find_main(root),
    };
    let Some(mut main) = main else {
        return Whole::default();
    };
    let real = root.canonicalize().unwrap_or(root.to_path_buf());
    let name = |p: &Path| p.strip_prefix(&real).ok().map(crate::ui::slashed);
    let read = |p: &Path| {
        let name = name(p);
        let text = open.iter().find(|(f, _)| Some(f) == name.as_ref());
        text.map(|(_, t)| t.clone())
            .or_else(|| std::fs::read_to_string(p).ok())
    };
    let whole = |f: &str| {
        let path = real.join(f);
        let dir = path.parent().unwrap_or(&real).to_path_buf();
        let text = read(&path).unwrap_or_default();
        (document::insert::tex_tree(&path, &text, &dir, &read), dir)
    };
    let (mut files, mut dir) = whole(&main);
    if let Some(file) = file
        && !files.iter().any(|(p, _)| name(p).as_deref() == Some(file))
    {
        // not brought in by the main file: a document of its own
        main = file.to_string();
        (files, dir) = whole(file);
    }
    let mut joined = Joined::new(&files, &dir);
    let names: Vec<Option<SharedString>> =
        files.iter().map(|(p, _)| Some(name(p)?.into())).collect();
    let chapters = document::format::heading_levels(&joined.text).contains(&"chapter");

    let mut headings = document::outline(&joined.text);
    let own: Vec<_> = headings
        .iter()
        .map(|h| (h.level, h.number.clone()))
        .collect();
    let same = last.main == main;
    let newer = toc.filter(|(t, _)| !same || last.toc.is_none_or(|last| *t > last));
    let mut printed = if same { last.printed.clone() } else { vec![] };
    if let Some((_, text)) = newer {
        document::reconcile(&mut headings, text, true);
        let numbers = headings.iter().map(|h| h.number.clone());
        let pairs = own.into_iter().zip(numbers);
        printed = pairs.map(|((l, own), n)| (l, own, n)).collect();
    } else {
        document::keep_printed(&mut headings, &printed);
    }
    let toc = newer.map(|t| t.0).or(last.toc.filter(|_| same));

    let mut floats = document::floats(&joined.text).into_iter().peekable();
    let mut found = vec![];
    let mut under = 0;
    for h in headings {
        while let Some(f) = floats.next_if(|f| f.offset < h.offset) {
            found.push((Err(f), under));
        }
        under = h.level + 1;
        found.push((Ok(h), under - 1));
    }
    found.extend(floats.map(|f| (Err(f), under)));

    let mut nths: HashMap<SharedString, usize> = HashMap::new();
    let mut ids: HashMap<String, usize> = HashMap::new();
    let mut entries = vec![];
    for (found, level) in found {
        let at = match &found {
            Ok(h) => h.offset,
            Err(f) => f.offset,
        };
        let (file, offset, via) = joined.place(at);
        // shortcut: a file linked from outside the project is left out, until one can be opened
        let Some(file) = names[file].clone() else {
            continue;
        };
        let via = via
            .iter()
            .filter_map(|&(f, at)| Some((names[f].clone()?, at)));
        let via = via.collect();
        let nth = nths.entry(file.clone()).or_default();
        let place = *nth;
        let (kind, what, depth, number, title, tex) = match found {
            Ok(h) => {
                *nth += 1;
                let tex = joined.text[h.text].to_string();
                (Some(h.kind), "", h.depth, h.number, h.title, tex)
            }
            Err(f) => (None, f.kind, 0, None, f.title, String::new()),
        };
        let id = format!("{file}#{what}{title}");
        let twice = ids.entry(id.clone()).or_default();
        *twice += 1;
        let id = if *twice > 1 {
            format!("{id}#{twice}")
        } else {
            id
        };
        entries.push(Entry {
            id: id.into(),
            file,
            offset,
            at,
            nth: place,
            kind,
            what,
            level,
            depth,
            number,
            title: title.into(),
            tex,
            via,
        });
    }
    let chapters = chapters || entries.iter().any(|e| e.kind == Some(0));
    joined.text = String::new();
    Whole {
        entries: entries.into(),
        chapters,
        main,
        joined: Some(joined),
        names,
        printed,
        toc,
    }
}

/// The headings of `new` that are ones of `old` with another title, by their ids: those in the
/// same place of a file that has as many as before.
pub(super) fn renamed(old: &[Entry], new: &[Entry]) -> HashMap<SharedString, SharedString> {
    fn of(entries: &[Entry]) -> HashMap<&SharedString, Vec<&SharedString>> {
        let mut files: HashMap<_, Vec<_>> = HashMap::new();
        for e in entries.iter().filter(|e| e.kind.is_some()) {
            files.entry(&e.file).or_default().push(&e.id);
        }
        files
    }
    let (old, new) = (of(old), of(new));
    let mut out = HashMap::new();
    for (file, was) in old {
        let Some(is) = new.get(file).filter(|is| is.len() == was.len()) else {
            continue;
        };
        for (was, is) in was.iter().zip(is) {
            if was != is && !new[file].contains(was) {
                out.insert((*was).clone(), (*is).clone());
            }
        }
    }
    out
}

/// A row of the outline: which entry it is.
pub(super) type HeadingRow = Row<usize>;

/// Which entries the outline lists.
pub(super) struct Shows<'a> {
    pub depth: crate::ui::settings::OutlineDepth,
    pub floats: bool,
    pub folded: &'a HashSet<SharedString>,
    /// What the filter has; then `folded` are those folded among what it finds.
    pub query: Option<&'a str>,
}

pub(super) fn rows_of(entries: &[Entry], shows: &Shows) -> Vec<HeadingRow> {
    let listed = |e: &Entry| match e.kind {
        Some(_) => shows.depth.shows(e.depth),
        None => shows.floats,
    };
    let mut list: Vec<usize> = (0..entries.len())
        .filter(|&i| listed(&entries[i]))
        .collect();
    if let Some(query) = shows.query {
        let mut kept = HashSet::new();
        let mut above: Vec<usize> = vec![];
        for &i in &list {
            let e = &entries[i];
            above.retain(|&a| entries[a].level < e.level);
            above.push(i);
            if e.fits(query) {
                kept.extend(above.iter().copied());
            }
        }
        list.retain(|i| kept.contains(i));
    }
    let mut out: Vec<HeadingRow> = vec![];
    let mut hidden = None;
    for (n, &i) in list.iter().enumerate() {
        let e = &entries[i];
        if hidden.is_some_and(|level| e.level > level) {
            continue;
        }
        let holds = list.get(n + 1).is_some_and(|&n| entries[n].level > e.level);
        let folded = holds && shows.folded.contains(&e.id);
        hidden = folded.then_some(e.level);
        out.push(Row {
            id: e.id.clone(),
            name: e.title.clone(),
            depth: e.level,
            open: holds.then_some(!folded),
            data: i,
        });
    }
    out
}

/// The entries that `i` is under, the nearest first.
pub(super) fn above(entries: &[Entry], i: usize) -> impl Iterator<Item = usize> {
    let mut level = entries[i].level;
    (0..i).rev().filter(move |&a| {
        let up = entries[a].level < level;
        if up {
            level = entries[a].level;
        }
        up
    })
}

/// Where the entries under `i` end.
pub(super) fn end_of(entries: &[Entry], i: usize) -> usize {
    let next = entries[i + 1..].iter();
    let next = next.take_while(|e| e.kind.is_none_or(|k| Some(k) > entries[i].kind));
    i + 1 + next.count()
}

/// How one section takes the place of another.
#[derive(Debug, PartialEq)]
pub(super) enum Way {
    /// Within a file, that of both.
    Text,
    /// Each has a file of its own: the commands that bring them in change places, in this file.
    Commands(SharedString, usize, usize),
}

/// How the section `a` can go to the place of `b`, or why it cannot.
pub(super) fn way(entries: &[Entry], a: usize, b: usize) -> Result<Way, &'static str> {
    const LEVEL: &str = "Drop onto a different heading at the same level in this section";
    let (from, to) = (&entries[a], &entries[b]);
    let parent = |i| above(entries, i).next();
    if a == b || from.kind.is_none() || from.kind != to.kind || parent(a) != parent(b) {
        return Err(LEVEL);
    }
    if from.file == to.file && from.via == to.via {
        // a file brought in after the section but not under it would go along with it
        let alone = |i: usize| {
            entries.get(end_of(entries, i)).is_none_or(|next| {
                let file = &entries[i].file;
                next.file == *file || !next.via.iter().any(|v| v.0 == *file)
            })
        };
        return match alone(a) && alone(b) {
            true => Ok(Way::Text),
            false => Err("The sections are in several files: move them in the text"),
        };
    }
    // where the two ways down from the main file part
    let d = from.via.iter().zip(&to.via).take_while(|(a, b)| a == b);
    let d = d.count();
    // the command that brings in all of a section, and nothing else
    let command = |i: usize| {
        let by = entries[i].via.get(d)?;
        let brought = |e: &&Entry| e.via.get(d) == Some(by);
        let first = entries.iter().position(|e| brought(&e))?;
        let all = entries.iter().filter(brought).count();
        let whole = first == i && end_of(entries, i) == i + all;
        whole.then_some(by)
    };
    match (command(a), command(b)) {
        (Some(a), Some(b)) if a.0 == b.0 => Ok(Way::Commands(a.0.clone(), a.1, b.1)),
        _ => Err("The sections are in several files: move them in the text"),
    }
}

/// The section of the same level next to `i`, before or after it.
pub(super) fn beside(entries: &[Entry], i: usize, before: bool) -> Option<usize> {
    let kind = entries[i].kind?;
    let past = |e: &Entry| e.kind.is_some_and(|k| k <= kind);
    let next = if before {
        entries[..i].iter().rposition(past)?
    } else {
        i + 1 + entries[i + 1..].iter().position(past)?
    };
    (entries[next].kind == Some(kind)).then_some(next)
}

/// What is kept of a project's outline: the sections folded away, and whether it lists figures.
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Kept {
    pub folded: Vec<String>,
    pub floats: bool,
}

pub(super) fn kept_file(root: &Path) -> PathBuf {
    let dir = crate::engine::project::directory(root);
    // (a test keeps out of the user's own)
    let dir = match dir.file_name() {
        Some(name) if cfg!(test) => std::env::temp_dir().join("rtd-test-outline").join(name),
        _ => dir,
    };
    dir.join("outline.json")
}

#[cfg(test)]
mod tests {
    use super::super::search::tests::project;
    use super::{Shows, Way, Whole, beside, look, renamed, rows_of, way};
    use crate::ui::settings::OutlineDepth;
    use std::collections::HashSet;

    /// A thesis: chapters in files of their own, one of them in parts.
    fn thesis(name: &str) -> std::path::PathBuf {
        let main = b"\\documentclass{report}\n\\begin{document}\n\\chapter{Preface}\n\\include{ch/one}\n\\include{ch/two}\n\\appendix\n\\include{ch/app}\n\\end{document}\n";
        project(
            name,
            &[
                ("main.tex", main),
                ("ch/one.tex", b"\\chapter{One}\n\\section{Rods}\n\\begin{figure}\\caption{A rod}\\end{figure}\n\\input{ch/part}\n\\section{Summary}\n"),
                ("ch/part.tex", b"\\section{Parts}\n\\subsection{Small}\n"),
                ("ch/two.tex", b"\\chapter{Two}\n\\section{Summary}\n"),
                ("ch/app.tex", b"\\chapter{Data}\n"),
                ("alone.tex", b"\\section{Alone}\n"),
            ],
        )
    }

    fn told(all: &Whole) -> Vec<String> {
        let number = |n: &Option<String>| n.clone().unwrap_or_default();
        let told = |e: &super::Entry| {
            let pad = " ".repeat(e.level);
            format!(
                "{pad}{}{} {} @{}",
                number(&e.number),
                e.what,
                e.title,
                e.file
            )
        };
        all.entries.iter().map(told).collect()
    }

    #[test]
    fn any_file_of_the_document_shows_all_of_it() {
        let dir = thesis("outline-whole");
        let whole =
            |file, open: &[(String, String)]| look(&dir, file, open, None, &Whole::default());
        let all = whole(Some("main.tex"), &[]);
        let want = [
            "1 Preface @main.tex",
            "2 One @ch/one.tex",
            " 2.1 Rods @ch/one.tex",
            "  Figure A rod @ch/one.tex",
            " 2.2 Parts @ch/part.tex",
            "  2.2.1 Small @ch/part.tex",
            " 2.3 Summary @ch/one.tex",
            "3 Two @ch/two.tex",
            " 3.1 Summary @ch/two.tex",
            "A Data @ch/app.tex",
        ];
        assert_eq!(told(&all), want);
        assert!(all.chapters);
        for file in [Some("ch/two.tex"), Some("ch/part.tex"), None] {
            assert_eq!(told(&whole(file, &[])), want, "{file:?}");
        }
        assert_eq!(told(&whole(Some("alone.tex"), &[])), ["1 Alone @alone.tex"]);
        // edits that are not saved are in it
        let open = [("ch/two.tex".to_string(), "\\chapter{Second}".to_string())];
        assert_eq!(
            told(&whole(Some("main.tex"), &open))[7],
            "3 Second @ch/two.tex"
        );
        // a place in a file is under a heading of any
        let one = std::fs::read_to_string(dir.join("ch/one.tex")).unwrap();
        let at = |file: &str, off| {
            all.entries[all.heading_at(file, off).unwrap()]
                .title
                .clone()
        };
        assert_eq!(at("ch/one.tex", one.find("figure").unwrap()), "Rods");
        assert_eq!(
            at("ch/one.tex", one.find("\\section{Sum").unwrap()),
            "Summary"
        );
        assert_eq!(
            at("ch/one.tex", one.find("\\section{Sum").unwrap() - 1),
            "Small"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rows_fold_and_filter() {
        let dir = thesis("outline-rows");
        let all = look(&dir, Some("main.tex"), &[], None, &Whole::default());
        let rows = |folded: &[&str], floats, query, depth| {
            let folded: HashSet<_> = folded.iter().map(|f| f.to_string().into()).collect();
            let shows = Shows {
                depth,
                floats,
                folded: &folded,
                query,
            };
            let rows = rows_of(&all.entries, &shows);
            let sign = |open| match open {
                Some(true) => "v",
                Some(false) => ">",
                None => "",
            };
            rows.iter()
                .map(|r| format!("{}{}{}", " ".repeat(r.depth), sign(r.open), r.name))
                .collect::<Vec<_>>()
        };
        let deep = OutlineDepth::Paragraphs;
        assert_eq!(
            rows(&["ch/one.tex#One"], false, None, deep),
            ["Preface", ">One", "vTwo", " Summary", "Data"]
        );
        assert_eq!(
            rows(&["ch/one.tex#Rods"], true, None, OutlineDepth::Sections),
            [
                "Preface", "vOne", " >Rods", " Parts", " Summary", "vTwo", " Summary", "Data"
            ]
        );
        // with what it is in; by its number too
        assert_eq!(
            rows(&[], false, Some("small"), deep),
            ["vOne", " vParts", "  Small"]
        );
        assert_eq!(rows(&[], false, Some("3.1"), deep), ["vTwo", " Summary"]);
        assert_eq!(
            rows(&[], true, Some("figure"), deep),
            ["vOne", " vRods", "  A rod"]
        );
        assert!(rows(&[], false, Some("nothing"), deep).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_section_finds_its_way() {
        let dir = thesis("outline-way");
        let all = look(&dir, Some("main.tex"), &[], None, &Whole::default());
        let at = |id: &str| all.entries.iter().position(|e| e.id == *id).unwrap();
        let main = std::fs::read_to_string(dir.join("main.tex")).unwrap();
        let command = |f: &str| main.find(&format!("\\include{{{f}}}")).unwrap();
        let go = |a, b| way(&all.entries, at(a), at(b));
        assert_eq!(
            go("ch/two.tex#Two", "ch/one.tex#One"),
            Ok(Way::Commands(
                "main.tex".into(),
                command("ch/two"),
                command("ch/one")
            ))
        );
        // “Rods” ends where another file is brought in, which must not go with it
        assert!(go("ch/one.tex#Rods", "ch/one.tex#Summary").is_err());
        assert!(go("ch/part.tex#Parts", "ch/one.tex#Summary").is_err());
        assert!(
            go("ch/one.tex#Rods", "ch/two.tex#Summary").is_err(),
            "another chapter's"
        );
        assert!(go("main.tex#Preface", "ch/one.tex#One").is_err());
        assert!(go("ch/one.tex#One", "ch/one.tex#One").is_err());
        let next = |id, up| beside(&all.entries, at(id), up).map(|i| all.entries[i].id.to_string());
        assert_eq!(
            next("ch/one.tex#Summary", true).unwrap(),
            "ch/part.tex#Parts"
        );
        assert_eq!(next("ch/one.tex#Summary", false), None);
        assert_eq!(next("ch/one.tex#One", false).unwrap(), "ch/two.tex#Two");
        let text = [("alone.tex".into(), "\\section{A}\n\\section{B}".into())];
        let own = look(&dir, Some("alone.tex"), &text, None, &Whole::default());
        assert_eq!(way(&own.entries, 0, 1), Ok(Way::Text));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_heading_is_the_same_with_another_title() {
        let dir = thesis("outline-renamed");
        let of = |text: &str| {
            let open = [("alone.tex".to_string(), text.to_string())];
            look(&dir, Some("alone.tex"), &open, None, &Whole::default()).entries
        };
        let old = of("\\section{A}\n\\section{B}\n\\section{C}");
        let map = renamed(&old, &of("\\section{A}\n\\section{New}\n\\section{C}"));
        assert_eq!(map.len(), 1);
        assert_eq!(map["alone.tex#B"], "alone.tex#New");
        assert!(
            renamed(&old, &of("\\section{C}\n\\section{A}\n\\section{B}")).is_empty(),
            "moved"
        );
        assert!(
            renamed(&old, &of("\\section{A}\n\\section{C}")).is_empty(),
            "one is gone"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn printed_numbers_stay_until_an_edit() {
        let dir = thesis("outline-toc");
        let line = |n: &str, t: &str| {
            format!("\\contentsline {{section}}{{\\numberline {{{n}}}{t}}}{{1}}{{x}}%\n")
        };
        let toc = (
            std::time::SystemTime::now(),
            (line("7", "A") + &line("8", "B")).into(),
        );
        let of = |text: &str, toc: Option<&_>, last: &Whole| {
            let open = [("alone.tex".to_string(), text.to_string())];
            look(&dir, Some("alone.tex"), &open, toc, last)
        };
        let numbers = |w: &Whole| {
            w.entries
                .iter()
                .map(|e| e.number.clone().unwrap())
                .collect::<Vec<_>>()
        };
        let run = of("\\section{A}\n\\section{B}", Some(&toc), &Whole::default());
        assert_eq!(numbers(&run), ["7", "8"]);
        // “B” is a level down since: the same contents file says nothing of it
        let now = of("\\section{A}\n\\subsection{B}", Some(&toc), &run);
        assert_eq!(numbers(&now), ["7", "1.1"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
