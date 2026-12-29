// Clicks on text that is in another file of the paper: each printed word is clicked with each file
// open, and where the note leads is held against where the word was written. Real rtex:
// `cargo test --release elsewhere:: -- --ignored --nocapture`.
use super::*;
use crate::document::glyphmap;
use crate::render::Row;
use gpui_kit::{Modifiers, point, px, size};
use std::collections::BTreeMap;

/// What a piece of a paper is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Title,
    Heading,
    Paragraph,
    List,
    Table,
    Caption,
    Formula,
    Footnote,
    Reference,
    Contents,
    /// Printed by the class: in no file.
    Nobody,
}
use Kind::*;

/// A piece of a paper: its file, where it is written there and what it prints.
struct Piece {
    file: String,
    kind: Kind,
    source: std::ops::Range<usize>,
    prints: String,
}

#[derive(Default)]
struct Sample {
    files: BTreeMap<String, String>,
    pieces: Vec<Piece>,
}

fn letters(s: &str) -> Vec<char> {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

impl Sample {
    /// Text that prints nothing.
    fn raw(&mut self, file: &str, tex: &str) -> &mut Self {
        self.files.entry(file.into()).or_default().push_str(tex);
        self
    }

    /// `tex` at the end of `file`; the part of it between `‹` and `›` (or all) prints `prints`, or
    /// itself when that is empty.
    fn add(&mut self, file: &str, kind: Kind, tex: &str, prints: &str) -> &mut Self {
        let text = self.files.entry(file.into()).or_default();
        let at = text.len();
        let open = tex.find('‹');
        let whole = tex.replace(['‹', '›'], "");
        let from = open.unwrap_or(0);
        let to = tex.find('›').map_or(whole.len(), |i| i - '‹'.len_utf8());
        let shown = &whole[from..to];
        self.pieces.push(Piece {
            file: file.into(),
            kind,
            source: at + from..at + to,
            prints: if prints.is_empty() { shown } else { prints }.into(),
        });
        text.push_str(&whole);
        self
    }

    /// A paragraph of its own.
    fn par(&mut self, file: &str, text: &str) -> &mut Self {
        self.add(file, Paragraph, text, "").raw(file, "\n\n")
    }

    /// The same as the heading `n`th from the start of the paper's, on the contents page.
    fn contents(&mut self) {
        let heads: Vec<_> = self.pieces.iter().filter(|p| p.kind == Heading).collect();
        let lines = heads.iter().map(|h| Piece {
            file: h.file.clone(),
            kind: Contents,
            source: h.source.clone(),
            prints: h
                .prints
                .strip_prefix("Chapter")
                .map_or(h.prints.clone(), |p| {
                    // (“Chapter 2 Results” over the chapter)
                    p.trim().to_string()
                }),
        });
        let lines: Vec<_> = lines.collect();
        self.pieces.splice(0..0, lines);
    }

    fn write(&self, name: &str) -> PathBuf {
        let dir = scratch(&format!("elsewhere-{name}"), "");
        for (file, text) in &self.files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }
}

/// Text of `n` sentences out of few words, so that much of it stands in several places.
fn prose(seed: &mut usize, n: usize) -> String {
    const PARTS: [&[&str]; 4] = [
        &[
            "The copper rod",
            "A thin plate",
            "The outer wall",
            "Each sample",
            "The melting ice",
            "Our thermometer",
            "The first bath",
            "A longer bar",
        ],
        &[
            "cools",
            "loses heat",
            "is measured",
            "was kept still",
            "reaches the bath",
            "warms",
            "follows the theory",
            "changes little",
        ],
        &[
            "faster than expected",
            "in the same way",
            "after two hours",
            "at every point",
            "without any stirring",
            "as Table 1 of the older report says",
            "near its end",
            "over the whole length",
        ],
        &[
            "when the air is dry",
            "under the glass cover",
            "and stays there",
            "which nobody had seen before",
            "in all of the runs",
            "but only once",
            "at room temperature",
            "for the rest of the day",
        ],
    ];
    let mut out = vec![];
    for _ in 0..n {
        let mut words = vec![];
        for part in PARTS {
            // (a small generator: the same text each time)
            *seed = (*seed * 1_103_515_245 + 12_345) % 2_147_483_648;
            words.push(part[(*seed >> 16) % part.len()]);
        }
        out.push(format!("{}.", words.join(" ")));
    }
    out.join(" ")
}

const SAME: &str = "All samples were cut from the same bar and cleaned with alcohol by hand.";
const BIB: &str = "@book{fourier,\n  author = {Fourier, Joseph},\n  title = {The Analytical Theory of Heat},\n  publisher = {Dover},\n  year = 1822,\n}\n\n@article{crank,\n  author = {Crank, John and Nicolson, Phyllis},\n  title = {A practical method for numerical evaluation of solutions},\n  journal = {Proceedings of the Society},\n  year = 1947,\n}\n\n@article{unused,\n  author = {Nobody, Ann},\n  title = {Never cited here},\n  year = 1999,\n}\n";

impl Sample {
    fn references(&mut self) {
        self.files.insert("refs.bib".into(), BIB.into());
        for (key, prints) in [
            (
                "@article{crank",
                "John Crank and Phyllis Nicolson. A practical method for numerical evaluation of solutions. Proceedings of the Society, 1947.",
            ),
            (
                "@book{fourier",
                "Joseph Fourier. The Analytical Theory of Heat. Dover, 1822.",
            ),
        ] {
            let at = BIB.find(key).unwrap();
            let end = at + BIB[at..].find("\n}").unwrap();
            self.pieces.push(Piece {
                file: "refs.bib".into(),
                kind: Reference,
                source: at..end,
                prints: prints.into(),
            });
        }
    }

    /// A chapter with one of everything, its number `n`; `top` and `sub` are the headings' commands.
    fn chapter(&mut self, file: &str, n: usize, (top, sub): (&str, &str), seed: &mut usize) {
        const NAMES: [&str; 6] = [
            "Introduction",
            "Results",
            "The Second Set of Rods",
            "Method",
            "Outlook",
            "Heat Lost at the Side",
        ];
        let name = NAMES[(n - 1) % 6];
        let over = if top == "chapter" {
            format!("Chapter {n} {name}")
        } else {
            format!("{n} {name}")
        };
        // a report counts its floats by the chapter
        let of = |k: usize| {
            if top == "chapter" {
                format!("{n}.1")
            } else {
                k.to_string()
            }
        };
        self.add(file, Heading, &format!("\\{top}{{‹{name}›}}\n"), &over);
        let p = prose(seed, 4);
        self.par(file, &p);
        self.par(file, SAME);
        let mark = if top == "chapter" { 1 } else { n };
        let p = prose(seed, 2);
        self.add(
            file,
            Paragraph,
            &format!("‹{p} \\model{{}} says why›"),
            &format!("{p} Fourier heat model says why {mark}"),
        );
        let note = format!("The bath of run {n} is stirred by hand.");
        self.raw(file, "\\footnote{")
            .add(file, Footnote, &note, &format!("{mark} {note}"));
        self.raw(file, "}\n\n");
        self.add(
            file,
            Heading,
            &format!("\\{sub}{{‹Earlier work on part {n}›}}\n"),
            &format!("{n}.1 Earlier work on part {n}"),
        );
        let p = prose(seed, 3);
        self.add(
            file,
            Paragraph,
            &format!("‹{p} See \\cite{{fourier}} and~\\cite{{crank}}.›"),
            &format!("{p} See [2] and [1]"),
        );
        self.raw(file, "\n");
        self.raw(
            file,
            "\\begin{table}[ht]\n\\centering\n\\begin{tabular}{lr}\n",
        );
        self.add(
            file,
            Table,
            &format!(
                "‹Metal & Speed \\\\\nCopper & {}\\\\\nSteel & {}›",
                401 + n,
                50 + n
            ),
            &format!("Metal Speed Copper {} Steel {}", 401 + n, 50 + n),
        );
        self.raw(file, "\\\\\n\\end{tabular}\n");
        self.add(
            file,
            Caption,
            &format!("\\caption{{‹How well the metals of set {n} conduct›}}"),
            &format!("Table {}: How well the metals of set {n} conduct", of(n)),
        );
        self.raw(
            file,
            "\n\\end{table}\n\\begin{figure}[t]\n\\centering\n\\rule{3cm}{1cm}\n",
        );
        self.add(
            file,
            Caption,
            &format!("\\caption{{‹The rods of set {n} between their baths›}}"),
            &format!("Figure {}: The rods of set {n} between their baths", of(n)),
        );
        self.raw(file, "\n\\end{figure}\n\\begin{itemize}\n\\item ");
        self.add(
            file,
            List,
            &format!("First, the ends of rod {n} are cooled."),
            "",
        );
        self.raw(file, "\n\\item ");
        self.add(file, List, "Then the middle is heated.", "");
        self.raw(file, "\n\\end{itemize}\n\n");
        let p = prose(seed, 2);
        self.add(file, Paragraph, &p, "")
            .raw(file, "\n\\begin{equation}\n");
        self.add(
            file,
            Formula,
            "‹E = mc^2 + kT›",
            &format!("E = mc2 + kT ({})", of(n)),
        );
        self.raw(file, "\n\\end{equation}\n");
        let p = prose(seed, 3);
        self.par(file, &p);
    }

    fn front(&mut self, class: &str, extra: &str) {
        self.raw(
            "main.tex",
            &format!(
                "\\documentclass{class}\n{extra}\\newcommand{{\\model}}{{Fourier heat model}}\n"
            ),
        );
        self.add("main.tex", Title, "\\title{‹Heat in Long Rods›}\n", "");
        self.add("main.tex", Title, "\\author{‹Anna Writer›}\n", "");
        self.raw(
            "main.tex",
            "\\date{}\n\\begin{document}\n\\maketitle\n\\begin{abstract}\n",
        );
        self.add("main.tex", Paragraph, "‹We measure how fast heat moves along a rod and compare it with the old theory.›\n", "Abstract We measure how fast heat moves along a rod and compare it with the old theory.");
        self.raw("main.tex", "\\end{abstract}\n");
    }

    fn back(&mut self) {
        self.raw(
            "main.tex",
            "\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n",
        );
        self.references();
    }
}

fn article() -> Sample {
    let (mut s, mut seed) = (Sample::default(), 7);
    s.front("{article}", "");
    s.par("main.tex", "These opening words are in the main file.");
    for (n, f) in [(1, "ch/intro"), (2, "ch/results"), (3, "ch/more")] {
        s.raw("main.tex", &format!("\\input{{{f}}}\n\n"));
        s.chapter(&format!("{f}.tex"), n, ("section", "subsection"), &mut seed);
        if n == 2 {
            s.par(
                "main.tex",
                "Between two chapters the main file has a word to say.",
            );
        }
    }
    s.back();
    s
}

fn report() -> Sample {
    let (mut s, mut seed) = (Sample::default(), 11);
    s.front("{report}", "");
    s.raw("main.tex", "\\tableofcontents\n");
    for (n, f) in [(1, "one"), (2, "two"), (3, "three"), (4, "four")] {
        s.raw("main.tex", &format!("\\include{{ch/{f}}}\n"));
        s.chapter(&format!("ch/{f}.tex"), n, ("chapter", "section"), &mut seed);
    }
    s.contents();
    s.back();
    s
}

fn columns() -> Sample {
    let (mut s, mut seed) = (Sample::default(), 23);
    s.front("[twocolumn]{article}", "");
    s.par("main.tex", "These opening words are in the main file.");
    for (n, f) in [(1, "a"), (2, "b"), (3, "c")] {
        s.raw("main.tex", &format!("\\input{{{f}}}\n\n"));
        s.chapter(&format!("{f}.tex"), n, ("section", "subsection"), &mut seed);
    }
    s.par("main.tex", "The main file closes the paper with this line.");
    s.back();
    s
}

/// Files within files, some of a single paragraph, two of them alike; one is brought in by a macro
/// that the app does not know.
fn nested() -> Sample {
    let (mut s, mut seed) = (Sample::default(), 5);
    s.raw("main.tex", "\\documentclass{article}\n\\newcommand{\\bring}[1]{\\input{parts/#1}}\n\\newcommand{\\model}{Fourier heat model}\n\\begin{document}\n\\input{parts/first}\n\n");
    s.raw(
        "parts/first.tex",
        "\\input{parts/a}\n\n\\input{parts/b}\n\n",
    );
    s.par("parts/a.tex", SAME);
    s.par(
        "parts/a.tex",
        "Only the first of the small files says this.",
    );
    s.par("parts/b.tex", SAME);
    s.par(
        "parts/b.tex",
        "And only the second of them says that instead.",
    );
    let p = prose(&mut seed, 3);
    s.par("parts/first.tex", &p);
    s.raw("parts/first.tex", "\\input{parts/deep/c}\n");
    s.chapter("parts/deep/c.tex", 1, ("section", "subsection"), &mut seed);
    s.add(
        "parts/deep/c.tex",
        Heading,
        "\\section{‹\\model›}\n",
        "2 Fourier heat model",
    );
    s.par("parts/deep/c.tex", "A heading may be all macro.");
    let unknown = format!(
        "{SAME}\n\nThis sentence is in a file that only LaTeX finds. {}\n",
        prose(&mut seed, 1)
    );
    s.raw("parts/unknown.tex", &unknown)
        .raw("main.tex", "\\bring{unknown}\n\n");
    s.par("main.tex", "The Fourier heat model is named here in full.");
    s.back();
    s
}

fn chinese() -> Sample {
    let mut s = Sample::default();
    s.raw(
        "main.tex",
        "\\documentclass[fontset=fandol]{ctexart}\n\\begin{document}\n",
    );
    s.par("main.tex", "本文研究长杆中的热传导问题，并与理论结果比较。");
    for (n, f, name) in [
        (1, "ch/yi", "引言"),
        (2, "ch/er", "结果"),
        (3, "ch/san", "讨论"),
    ] {
        s.raw("main.tex", &format!("\\input{{{f}}}\n\n"));
        let file = format!("{f}.tex");
        s.add(
            &file,
            Heading,
            &format!("\\section{{‹{name}›}}\n"),
            &format!("{n} {name}"),
        );
        s.par(
            &file,
            [
                "铜的导热速度比钢快得多，这一点早已为人所知。实验在冰水浴中进行，温度保持不变。",
                "所有样品都取自同一根铜棒。测量结果表明，杆的中部冷却得最慢，两端则很快达到平衡。",
                "热量从杆的侧面流失，因此理论值略高于测量值。我们将在下一步工作中修正这一误差。",
            ][n - 1],
        );
        s.par(&file, "所有样品都取自同一根铜棒。");
        s.raw(&file, "\\begin{itemize}\n\\item ");
        s.add(
            &file,
            List,
            ["先冷却两端", "再加热中部", "最后记录温度"][n - 1],
            "",
        );
        s.raw(&file, "\n\\end{itemize}\n\n");
    }
    s.raw("main.tex", "\\end{document}\n");
    s
}

/// What papers have besides: theorems, aligned formulas, lists of several kinds, wide floats, a list
/// of figures, an appendix, references in the TeX itself, and text a package sets in a box.
fn mixed() -> Sample {
    let mut s = Sample::default();
    s.raw("main.tex", "\\documentclass[twocolumn]{article}\n\\usepackage{amsmath,amsthm,multicol}\n\\newtheorem{theorem}{Theorem}\n\\begin{document}\n\\listoffigures\n");
    for (n, f, word) in [(1, "sec/one", "copper"), (2, "sec/two", "steel")] {
        s.raw("main.tex", &format!("\\input{{{f}}}\n"));
        let f = &format!("{f}.tex");
        s.add(
            f,
            Heading,
            &format!("\\section{{‹On {word}›}}\n"),
            &format!("{n} On {word}"),
        );
        s.raw(f, "\\begin{theorem}\n");
        s.add(
            f,
            Paragraph,
            &format!("Every rod of {word} has one steady state."),
            &format!("Theorem {n}. Every rod of {word} has one steady state."),
        );
        s.raw(f, "\n\\end{theorem}\n\\begin{proof}\n");
        s.add(
            f,
            Paragraph,
            &format!("Take two of them in {word} and subtract."),
            &format!("Proof. Take two of them in {word} and subtract."),
        );
        s.raw(f, "\n\\end{proof}\n\\begin{align}\n");
        s.add(
            f,
            Formula,
            &format!("‹u_t &= \\alpha u_{{xx}} + f_{n}, \\\\ v_t &= \\beta v_{{yy}} + g_{n}›"),
            "",
        );
        let odd = 2 * n - 1;
        s.pieces.last_mut().unwrap().prints =
            format!("ut ffuxx f{n} {odd} vt fivyy g{n} {} h", odd + 1);
        s.raw(f, "\n\\end{align}\n\\begin{description}\n\\item[Bath] ");
        s.add(
            f,
            List,
            &format!("where the {word} end is cooled."),
            &format!("where the {word} end is cooled."),
        );
        s.raw(f, "\n\\item[Air] ");
        s.add(f, List, "what is around it.", "");
        s.raw(
            f,
            "\n\\end{description}\n\\begin{figure*}\n\\centering\\rule{4cm}{1cm}\n",
        );
        s.add(
            f,
            Caption,
            &format!("\\caption{{‹The {word} setup across both columns›}}"),
            &format!("Figure {n}: The {word} setup across both columns"),
        );
        s.raw(f, "\n\\end{figure*}\n\\begin{quote}\n");
        s.add(
            f,
            Paragraph,
            &format!("A quoted remark about {word} by someone else."),
            "",
        );
        s.raw(
            f,
            "\n\\end{quote}\n\\noindent\\fbox{\\begin{minipage}{0.8\\linewidth}\n",
        );
        s.add(f, Paragraph, &format!("This {word} note is in a box."), "");
        s.raw(f, "\n\\end{minipage}}\n\n\\begin{verbatim}\n");
        s.add(f, Paragraph, &format!("run --metal {word}"), "");
        s.raw(f, "\n\\end{verbatim}\n");
        s.par(
            f,
            &format!("In short, {word} is \\textbf{{done}} here, 100\\% of it."),
        );
        s.pieces.last_mut().unwrap().prints = format!("In short, {word} is done here, 100% of it.");
    }
    let captions = s.pieces.iter().filter(|p| p.kind == Caption);
    let listed: Vec<_> = captions
        .map(|p| Piece {
            file: p.file.clone(),
            kind: Contents,
            source: p.source.clone(),
            prints: p.prints.replace("Figure ", ""),
        })
        .collect();
    s.pieces.splice(0..0, listed);
    s.raw(
        "main.tex",
        "\\appendix\n\\input{app}\n\\input{bib}\n\\end{document}\n",
    );
    s.add("app.tex", Heading, "\\section{‹Data›}\n", "A Data");
    s.par("app.tex", "The readings are printed in full.");
    s.raw("bib.tex", "\\begin{thebibliography}{9}\n\\bibitem{a} ");
    s.add(
        "bib.tex",
        Reference,
        "J. Fourier. The Analytical Theory of Heat. Dover.",
        "References J. Fourier. The Analytical Theory of Heat. Dover.",
    );
    s.raw("bib.tex", "\n\\bibitem{b} ");
    s.add(
        "bib.tex",
        Reference,
        "J. Crank. Mathematics of Diffusion. Oxford.",
        "",
    );
    s.raw("bib.tex", "\n\\end{thebibliography}\n");
    s
}

/// Where a click led.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Landed {
    Word,
    /// In the file, at another place or not sure of it.
    File,
    Nothing,
    Wrong,
}

/// A printed word: its page and line, the middle of a letter of it (sp), and its letters.
struct Word {
    page: u32,
    line: usize,
    at: (f64, f64),
    text: String,
    /// Its piece, and how many letters of that are before the one clicked.
    piece: Option<(usize, usize)>,
}

/// The words on the pages, each with the piece it is of.
fn words(d: &Doc, sample: &Sample) -> Vec<Word> {
    // the lines of the text in the order of the source, then the others in the pages'
    let mut lines: Vec<(bool, u32, i64, usize)> = vec![];
    for (&page, dl) in &d.preview.pages {
        lines.extend(
            dl.lines
                .iter()
                .enumerate()
                .map(|(i, l)| (l.unit.is_none(), page, l.unit.unwrap_or(0), i)),
        );
    }
    lines.sort_unstable();
    let (mut all, mut stream): (Vec<Word>, Vec<char>) = (vec![], vec![]);
    let mut starts = vec![];
    for (_, page, _, line) in lines {
        let row = Row {
            dl: d.preview.pages[&page].clone(),
            line,
            dx: 0.0,
            dy: 0.0,
        };
        let gt = glyphmap::glyph_text_of(&[&row]);
        let boxes = glyphmap::char_boxes(&gt);
        let mut k = 0;
        while k < gt.text.len() {
            let len = gt.text[k..].iter().take_while(|c| **c != ' ').count();
            if len > 0 {
                let word: String = gt.text[k..k + len].iter().collect();
                // the letter in the middle
                let own: Vec<usize> = (k..k + len)
                    .filter(|&i| gt.text[i].is_alphanumeric())
                    .collect();
                if let Some(&mid) = own.get(own.len() / 2)
                    && let Some([x, y, w, size]) = boxes[mid]
                {
                    starts.push(stream.len() + own.len() / 2);
                    all.push(Word {
                        page,
                        line,
                        at: (x + 0.3 * w, y - 0.3 * size),
                        text: word.clone(),
                        piece: None,
                    });
                }
                stream.extend(letters(&word));
            }
            k += len + 1;
        }
    }
    // the long pieces first: a short one may stand in them too
    let mut pieces: Vec<(usize, Vec<char>)> = sample
        .pieces
        .iter()
        .map(|p| letters(&p.prints))
        .enumerate()
        .collect();
    pieces.sort_by_key(|p| std::cmp::Reverse(p.1.len()));
    let mut taken = vec![false; stream.len()];
    let mut missing = vec![];
    for (n, of) in pieces {
        let p = &sample.pieces[n];
        let found = (0..(stream.len() + 1).saturating_sub(of.len()))
            .find(|&k| stream[k..k + of.len()] == of[..] && !taken[k]);
        let Some(at) = found else {
            missing.push(format!("{} {:?}", p.file, p.prints));
            continue;
        };
        taken[at..at + of.len()].fill(true);
        for (w, &s) in all.iter_mut().zip(&starts) {
            if (at..at + of.len()).contains(&s) && w.piece.is_none() {
                w.piece = Some((n, s - at));
            }
        }
    }
    // (the page after an entry of the contents is of the entry)
    for k in 1..all.len() {
        let before = all[k - 1]
            .piece
            .filter(|p| sample.pieces[p.0].kind == Contents);
        if all[k].piece.is_none() && all[k - 1].line == all[k].line {
            all[k].piece = before.map(|p| (p.0, 0));
        }
    }
    assert!(
        missing.is_empty(),
        "not on the pages: {missing:#?}\n{}",
        stream.iter().collect::<String>()
    );
    all
}

/// Whether `at` of the piece's file is at the letter clicked: the `n`th of what it prints.
fn right(sample: &Sample, p: &Piece, n: usize, word: &str, at: usize) -> bool {
    let text = &sample.files[&p.file];
    if !p.source.contains(&at) {
        return false;
    }
    let source = &text[p.source.clone()];
    if p.kind == Reference {
        // (its fields are in another order: the word is there)
        return source.contains(word.trim_matches(|c: char| !c.is_alphanumeric()));
    }
    // the letters before it that both have, from the end of the piece or from its start
    let before = letters(&p.prints)[..n].to_vec();
    let after = letters(&p.prints)[n..].to_vec();
    let (a, b) = (
        letters(&source[..at - p.source.start]),
        letters(&source[at - p.source.start..]),
    );
    before.ends_with(&a[a.len().saturating_sub(12)..]) || after.starts_with(&b[..b.len().min(12)])
}

type Table = BTreeMap<(Kind, Landed), usize>;

/// Clicks the words of the paper with `file` open, every `step`th of them.
fn click(
    cx: &mut TestAppContext,
    sample: &Sample,
    dir: &std::path::Path,
    file: &str,
    step: usize,
) -> Table {
    let (doc, cx) = start(cx, dir.to_path_buf(), file);
    cx.simulate_resize(size(px(1100.0), px(900.0)));
    wait(cx, &doc, "the first layout", |d| {
        d.spans_pending == 0 && !d.blocks.is_empty() && !d.preview.pages.is_empty()
    });
    calm(cx, &doc);
    let words = cx.read(|cx| words(doc.read(cx), sample));
    let mut table = Table::new();
    for w in words.iter().step_by(step) {
        let kind = w.piece.map_or(Nobody, |p| sample.pieces[p.0].kind);
        let of = w.piece.map(|p| &sample.pieces[p.0]);
        // the open file's own text is none of this (its references are)
        let own = cx.read(|cx| {
            let d = doc.read(cx);
            of.is_some_and(|p| p.file == file) || d.line_elsewhere(w.page, w.at.0, w.at.1).is_none()
        });
        doc.update(cx, |d, cx| {
            // (the note before this one may be over the line)
            d.close_note(cx);
            let y = d.page_y(w.page) + super::super::page_px(w.at.1, d.zoom);
            d.scroll
                .set_offset(point(px(0.0), px((300.0 - y).min(0.0))));
            cx.notify();
        });
        cx.run_until_parked();
        let before = cx.read(|cx| doc.read(cx).source.clone());
        let at = cx.read(|cx| {
            let d = doc.read(cx);
            let bounds = d.page_bounds.take();
            d.page_bounds.set(bounds.clone());
            let origin = bounds.iter().find(|b| b.0 == w.page).unwrap().1.origin;
            let to = |v| px(super::super::page_px(v, d.zoom));
            origin + point(to(w.at.0), to(w.at.1))
        });
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        let noted = cx.read(|cx| doc.read(cx).noted());
        if own {
            if let Some((_, to)) = &noted {
                println!("  {file}: a note on its own {:?}: {to:?}", w.text);
                *table.entry((kind, Landed::Wrong)).or_default() += 1;
            }
            continue;
        }
        let caret = cx.read(|cx| doc.read(cx).caret.is_some());
        cx.simulate_input("x");
        assert_eq!(src(cx, &doc), before, "typed on {:?}", w.text);
        let exact = |to: &super::super::Follow| {
            of.is_some_and(|p| right(sample, p, w.piece.unwrap().1, &w.text, to.at))
        };
        let landed = match (&noted, of) {
            (None, _) if caret => Landed::Wrong,
            (None, _) => Landed::Nothing,
            (Some((_, to)), Some(p)) if to.file == p.file => match exact(to) {
                true => Landed::Word,
                false => Landed::File,
            },
            _ => Landed::Wrong,
        };
        if landed != Landed::Word && std::env::var("RTD_SHOW").is_ok() || landed == Landed::Wrong {
            println!(
                "  {file}: page {} line {} {:?} ({kind:?} of {:?}) {landed:?}: {:?}",
                w.page,
                w.line,
                w.text,
                of.map(|p| &p.file),
                noted.map(|n| (n.1.file, n.1.at))
            );
        }
        *table.entry((kind, landed)).or_default() += 1;
    }
    table
}

fn landings(cx: &mut TestAppContext, name: &str, sample: Sample) {
    let dir = sample.write(name);
    let step = std::env::var("RTD_STEP").map_or(3, |s| s.parse().unwrap());
    let mut all = Table::new();
    let only = std::env::var("RTD_ONLY").unwrap_or_default();
    let ours = |f: &&String| sample.pieces.iter().any(|p| p.file == **f) && f.ends_with(".tex");
    for file in sample
        .files
        .keys()
        .filter(ours)
        .filter(|f| f.contains(&only))
    {
        for (k, n) in click(cx, &sample, &dir, file, step) {
            *all.entry(k).or_default() += n;
        }
    }
    println!(
        "{name:<10} {:>8} {:>8} {:>8} {:>8}",
        "word", "file", "nothing", "WRONG"
    );
    let kinds: std::collections::BTreeSet<Kind> = all.keys().map(|k| k.0).collect();
    for kind in kinds {
        let n = |l| all.get(&(kind, l)).copied().unwrap_or(0);
        println!(
            "{:<10} {:>8} {:>8} {:>8} {:>8}",
            format!("{kind:?}"),
            n(Landed::Word),
            n(Landed::File),
            n(Landed::Nothing),
            n(Landed::Wrong)
        );
    }
    let wrong: usize = all
        .iter()
        .filter(|(k, _)| k.1 == Landed::Wrong)
        .map(|(_, n)| n)
        .sum();
    assert_eq!(wrong, 0, "{name}: led to a wrong file");
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
#[ignore]
fn an_article_with_inputs(cx: &mut TestAppContext) {
    landings(cx, "article", article());
}

#[gpui_kit::test]
#[ignore]
fn a_report_with_includes(cx: &mut TestAppContext) {
    landings(cx, "report", report());
}

#[gpui_kit::test]
#[ignore]
fn two_columns(cx: &mut TestAppContext) {
    landings(cx, "columns", columns());
}

#[gpui_kit::test]
#[ignore]
fn files_within_files(cx: &mut TestAppContext) {
    landings(cx, "nested", nested());
}

#[gpui_kit::test]
#[ignore]
fn chinese_text(cx: &mut TestAppContext) {
    landings(cx, "chinese", chinese());
}

#[gpui_kit::test]
#[ignore]
fn the_rest_of_what_papers_have(cx: &mut TestAppContext) {
    landings(cx, "mixed", mixed());
}

/// How long a click takes in a thesis of 30 chapters: what the click waits for, and the look for the
/// file, which it does not.
/// `cargo test --release a_click_in_a_thesis -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
fn a_click_in_a_thesis_is_quick(cx: &mut TestAppContext) {
    let (mut s, mut seed) = (Sample::default(), 3);
    s.front("{report}", "");
    for n in 1..=30 {
        s.raw("main.tex", &format!("\\include{{ch/c{n}}}\n"));
        let file = format!("ch/c{n}.tex");
        s.chapter(&file, n, ("chapter", "section"), &mut seed);
        for _ in 0..60 {
            let p = prose(&mut seed, 5);
            s.par(&file, &p);
        }
    }
    s.back();
    // as Zotero writes one
    let many: String = (0..5000)
        .map(|n| format!("\n@article{{k{n},\n  author = {{Writer, Number {n}}},\n  title = {{A paper that nobody cites, part {n}}},\n  journal = {{Annals}},\n  year = 1990,\n}}\n"))
        .collect();
    s.raw("refs.bib", &many);
    let bytes: usize = s.files.values().map(String::len).sum();
    let dir = s.write("thesis");
    let (doc, cx) = open(cx, dir.clone(), "main.tex", 1);
    let pages = cx.read(|cx| doc.read(cx).preview.pages.len());
    let (mut click, mut look) = (vec![], vec![]);
    for k in 0..15 {
        let page = 5 + k * (pages as u32 - 10) / 15;
        let at = cx.read(|cx| {
            let l = &doc.read(cx).preview.pages[&page].lines[8];
            (l.x + 0.4 * l.w, l.y - 0.3 * l.h)
        });
        let start = Instant::now();
        doc.update_in(cx, |d, window, cx| {
            let line = d.line_elsewhere(page, at.0, at.1).unwrap();
            d.note_elsewhere(page, line, at, window, cx);
        });
        click.push(start.elapsed());
        cx.run_until_parked();
        look.push(start.elapsed() - click[k as usize]);
    }
    click.sort();
    look.sort();
    println!(
        "{} KB in 30 chapters and a .bib, {pages} pages: the click {:?} (at most {:?}), the look {:?} (at most {:?})",
        bytes / 1000,
        click[7],
        click[14],
        look[7],
        look[14]
    );
    assert!(click[7] < Duration::from_millis(16), "{click:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
