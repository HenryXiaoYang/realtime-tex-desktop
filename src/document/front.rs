// The abstract and the keywords of a paper: where they are, and where its class wants new ones.
use super::classes::{self, Class, Front};
use super::element::{find_cmd, parse_opts};
use super::insert::Place;
use super::scan::{comment_start, find_live_token, group_close, verbatim_regions};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Abstract,
    Keywords,
}

impl Part {
    fn name(self) -> &'static str {
        match self {
            Part::Abstract => "an abstract",
            Part::Keywords => "keywords",
        }
    }
}

/// Where the text of one goes: `place` in the source, with the markup `around` it, and the place in
/// the source (`shown`) after whose lines the page has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    pub place: Place,
    pub around: (&'static str, &'static str),
    pub shown: usize,
    /// The class option without which it does not print.
    pub option: Option<&'static str>,
}

/// One that a file has.
#[derive(Clone, Debug, PartialEq)]
pub enum There {
    /// Its text begins here.
    Text(usize),
    /// It has none yet.
    Empty(Opening),
}

/// The environments and the command that hold each.
const HOLDERS: [(&[&str], &str); 2] = [
    (&["abstract"], "\\abstract"),
    (&["IEEEkeywords", "keyword", "keywords"], "\\keywords"),
];

/// The markup that holds one: from its first letter to its last, and what is in it.
struct Holder {
    all: Range<usize>,
    inner: Range<usize>,
    env: bool,
}

fn holder(src: &str, part: Part) -> Option<Holder> {
    let verbatim = verbatim_regions(src);
    let live = |from: usize, token: &str| find_live_token(src, from..src.len(), token, &verbatim);
    let (envs, command) = HOLDERS[part as usize];
    for env in envs {
        let (open, close) = (format!("\\begin{{{env}}}"), format!("\\end{{{env}}}"));
        if let Some(at) = live(0, &open)
            && let Some(end) = live(at, &close)
        {
            return Some(Holder {
                all: at..end + close.len(),
                inner: at + open.len()..end,
                env: true,
            });
        }
    }
    let mut from = 0;
    while let Some(at) = live(from, command) {
        from = at + command.len();
        // (`\def\abstract{…}` is what it does)
        let defined = src[..at].trim_end().ends_with("def");
        if !defined
            && src[from..].starts_with('{')
            && let Some(close) = group_close(src, from)
        {
            return Some(Holder {
                all: at..close + 1,
                inner: from + 1..close,
                env: false,
            });
        }
    }
    None
}

/// What is in the markup that holds it.
pub fn inside(src: &str, part: Part) -> Option<Range<usize>> {
    holder(src, part).map(|h| h.inner)
}

/// The abstract or the keywords that `at` is in.
pub fn around(src: &str, at: usize) -> Option<Range<usize>> {
    let holds = |r: &Range<usize>| r.start <= at && at <= r.end;
    let mut parts = [Part::Keywords, Part::Abstract].into_iter();
    parts.find_map(|part| inside(src, part).filter(holds))
}

/// Where `src`, a file of a paper, has one.
pub fn find(src: &str, part: Part) -> Option<There> {
    if let Some(h) = holder(src, part) {
        // past the comments of a template
        let mut at = h.inner.start;
        loop {
            let rest = &src[at..h.inner.end];
            let text = rest.trim_start();
            if !text.starts_with('%') {
                break;
            }
            let start = h.inner.end - text.len();
            at = text.find('\n').map_or(h.inner.end, |n| start + n + 1);
        }
        let rest = &src[at..h.inner.end];
        if !rest.trim().is_empty() {
            return Some(There::Text(h.inner.end - rest.trim_start().len()));
        }
        let line = |there: bool| if h.env && !there { "\n" } else { "" };
        return Some(There::Empty(Opening {
            place: Place {
                range: at..h.inner.end,
                before: line(src[..at].ends_with('\n')).into(),
                after: line(false).into(),
            },
            around: ("", ""),
            shown: h.all.end,
            option: None,
        }));
    }
    match part {
        // a heading of that name, in a class with none
        Part::Abstract => {
            let headings = super::outline(src);
            let own = |h: &&super::Heading| h.title.trim().eq_ignore_ascii_case("abstract");
            headings.iter().find(own).map(|h| There::Text(h.text.end))
        }
        Part::Keywords => typed(src).map(There::Text),
    }
}

/// Where the keywords of a line that says what they are begin: `\textbf{Keywords:} heat, copper`.
fn typed(src: &str) -> Option<usize> {
    let body = super::preamble::begin_document(src).unwrap_or(0);
    let verbatim = verbatim_regions(src);
    ["Keywords", "Key words", "Index Terms"]
        .iter()
        .find_map(|name| {
            let at = find_live_token(src, body..src.len(), name, &verbatim)?;
            // nothing printed before it on its line
            let line = src[..at].rfind('\n').map_or(0, |n| n + 1);
            let mut before = &src[line..at];
            while let Some(rest) = before.trim_start().strip_prefix('\\') {
                before = rest
                    .trim_start_matches(|c: char| c.is_ascii_alphabetic())
                    .trim_start_matches('{');
            }
            let after = src[at + name.len()..].trim_start_matches(['}', ' ']);
            let said = after.trim_start_matches([':', '.', '-', '—', '}', ' ', '~']);
            (before.trim().is_empty() && after.starts_with([':', '.', '-', '—']))
                .then_some(src.len() - said.len())
        })
}

/// Where the commands that say what a title page has end, in a body that has them.
fn title_end(src: &str, body: usize) -> Option<usize> {
    const TITLE: &[&str] = &[
        "title",
        "author",
        "affiliation",
        "affil",
        "email",
        "address",
        "institute",
        "date",
        "collaboration",
    ];
    let end = src[body..]
        .find("\\section")
        .map_or(src.len(), |n| body + n);
    let last = |name: &&str| {
        let (mut from, mut last) = (body, None);
        while let Some(c) = find_cmd(src, from..end, name).filter(|c| c.arg.is_some()) {
            (from, last) = (c.end, Some(c.end));
        }
        last
    };
    TITLE.iter().filter_map(last).max()
}

/// Where `main`, a paper of `class`, takes a new one; else why it does not, in a few words.
pub fn opening(main: &str, part: Part, class: &Class) -> Result<Opening, String> {
    let name = super::preamble::class(main).unwrap_or_default();
    let what = part.name();
    let begin = super::preamble::begin_document(main).ok_or("No main file found")?;
    let begin = begin + "\\begin{document}".len();
    let verbatim = verbatim_regions(main);
    let live = |token: &str| find_live_token(main, begin..main.len(), token, &verbatim);
    let ends = |token: &str| live(token).map(|at| at..at + token.len());
    let front = ends("\\end{frontmatter}");
    let title = front.clone().or_else(|| ends("\\maketitle"));
    let has = |part| holder(main, part).filter(|h| h.all.start > begin);
    let (at, above, mut shown) = match (class.front, title) {
        (Front::None | Front::Unsure, _) => {
            return Err(format!("The {name} class has no place for {what}"));
        }
        (Front::Before, None) => {
            return Err(format!("Add a title first: {name} prints {what} with it"));
        }
        (Front::Before, Some(title)) => (title.start, true, title.end),
        (Front::After, title) => {
            let at = title.map(|t| t.end).or_else(|| title_end(main, begin));
            let at = at.unwrap_or(begin);
            (at, false, at)
        }
    };
    let mut place = Place::at(main, at, above);
    // the keywords come after the abstract
    let around = match part {
        Part::Abstract => {
            let after = has(Part::Keywords).filter(|k| !above || k.all.start < at);
            if let Some(keywords) = after {
                place = Place::at(main, keywords.all.start, true);
            }
            ("\\begin{abstract}\n", "\n\\end{abstract}")
        }
        Part::Keywords => {
            if let Some(text) = has(Part::Abstract).filter(|a| !above || a.all.end <= at) {
                shown = front.map_or(text.all.end, |f| f.end);
                place = Place::at(main, text.all.end, false);
                let end = text.inner.end;
                if class.keywords.inside && text.env {
                    let line = if main[..end].ends_with('\n') {
                        ""
                    } else {
                        "\n"
                    };
                    place = Place {
                        range: end..end,
                        before: line.into(),
                        after: "\n".into(),
                    };
                }
            }
            class.keywords.around
        }
    };
    let option = class.keywords.option.filter(|_| part == Part::Keywords);
    Ok(Opening {
        place,
        around,
        shown,
        option,
    })
}

/// The row for a class not known by its name, from its own text `house`: that of the class it is
/// made from, or of `article` when it has an abstract of its own.
pub fn made_from(house: &str) -> &'static Class {
    let code = |l: &str| l[..comment_start(l).unwrap_or(l.len())].to_string();
    let house: Vec<String> = house.lines().map(code).collect();
    let house = house.join("\n");
    let loaded = house.match_indices("\\LoadClass").find_map(|(i, _)| {
        let open = i + house[i..].find('{')?;
        let class = classes::named(house[open + 1..group_close(&house, open)?].trim());
        (class.front != Front::Unsure).then_some(class)
    });
    let own = ["nvironment{abstract}", "nvironment*{abstract}"];
    let own = own.iter().any(|e| house.contains(e))
        || house.contains("\\def\\abstract") && house.contains("\\def\\endabstract");
    match loaded {
        Some(class) => class,
        None => classes::named(if own { "article" } else { "" }),
    }
}

/// The edit that gives the class `option`, when it has it not.
pub fn with_option(src: &str, option: &str) -> Option<(Range<usize>, String)> {
    let c = find_cmd(src, 0..src.len(), "documentclass")?;
    let Some(o) = c.opts else {
        return Some((c.after_name..c.after_name, format!("[{option}]")));
    };
    let has = parse_opts(&src[o.clone()]).iter().any(|(k, _)| k == option);
    let text = match src[o.clone()].trim() {
        "" => option.to_string(),
        _ => format!(",{option}"),
    };
    let end = o.start + src[o].trim_end_matches([',', ' ', '\n']).len();
    (!has).then_some((end..end, text))
}

/// What a comma typed right before `at` became, with the space after it, where that is no comma.
pub fn comma_before(src: &str, at: usize) -> Option<Range<usize>> {
    let comma = classes::of(src).keywords.comma;
    let end = src[..at].trim_end_matches(' ');
    let start = end.strip_suffix(comma.trim()).filter(|_| comma != ",")?;
    let inner = inside(src, Part::Keywords)?;
    let start = start.trim_end_matches(' ').len();
    (inner.start <= start && at <= inner.end).then_some(start..at)
}

/// What the commas of `text` are when it is typed at `at`: between two keywords, what the paper's
/// class has there.
pub fn commas(src: &str, at: usize, text: &str) -> Option<String> {
    let comma = classes::of(src).keywords.comma;
    if comma == "," || !text.contains(',') {
        return None;
    }
    holder(src, Part::Keywords).filter(|h| h.inner.start <= at && at <= h.inner.end)?;
    let mut parts = text.split(',');
    let mut out = parts.next()?.trim_end_matches(' ').to_string();
    for part in parts {
        out.push_str(comma);
        if !part.is_empty() && !part.starts_with(char::is_whitespace) {
            out.push(' ');
        }
        out.push_str(part);
    }
    Some(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::document::caret::MARK;

    /// `src` with the part added and `text` typed in it, at once.
    pub fn added(src: &str, part: Part, text: &str) -> Result<String, String> {
        let class = classes::of(src);
        let o = match find(src, part) {
            Some(There::Text(at)) => return Ok(format!("{}{text}{}", &src[..at], &src[at..])),
            Some(There::Empty(o)) => o,
            None => opening(src, part, class)?,
        };
        let (open, close) = o.around;
        let (before, after) = (&o.place.before, &o.place.after);
        let mut out = src.to_string();
        out.replace_range(
            o.place.range,
            &format!("{before}{open}{MARK}{close}{after}"),
        );
        let mut at = out.find(MARK).unwrap();
        out = out.replace(MARK, "");
        if let Some((range, option)) = o.option.and_then(|o| with_option(&out, o)) {
            at += option.len();
            out.replace_range(range, &option);
        }
        let text = commas(&out, at, text).unwrap_or(text.into());
        out.insert_str(at, &text);
        Ok(out)
    }

    const TITLE: &str = "\\title{Heat}\n\\author{Ada}\n";

    /// What each class gets, to the byte, by either being added first.
    #[test]
    fn each_class_has_its_own_abstract_and_keywords() {
        let after = "\\maketitle\n\n\\begin{abstract}\nA.\n\\end{abstract}\n\n";
        let before = "\\begin{abstract}\nA.\n\\end{abstract}\n\n";
        let cases = [
            (
                "{article}",
                "\\maketitle\n",
                format!("{after}\\noindent\\textbf{{Keywords:}} heat, rods\n"),
            ),
            (
                "[twocolumn]{report}",
                "\\maketitle\n",
                format!("{after}\\noindent\\textbf{{Keywords:}} heat, rods\n"),
            ),
            (
                "[conference]{IEEEtran}",
                "\\maketitle\n",
                format!("{after}\\begin{{IEEEkeywords}}\nheat, rods\n\\end{{IEEEkeywords}}\n"),
            ),
            (
                "{mnras}",
                "\\maketitle\n",
                format!("{after}\\begin{{keywords}}\nheat -- rods\n\\end{{keywords}}\n"),
            ),
            (
                "{elsarticle}",
                "\\begin{frontmatter}\n\\title{T}\n\\end{frontmatter}\n",
                format!(
                    "\\begin{{frontmatter}}\n\\title{{T}}\n\n{before}\\begin{{keyword}}\nheat \\sep rods\n\\end{{keyword}}\n\\end{{frontmatter}}\n"
                ),
            ),
            (
                "{cas-dc}",
                "\\maketitle\n",
                format!(
                    "{before}\\begin{{keywords}}\nheat \\sep rods\n\\end{{keywords}}\n\n\\maketitle\n"
                ),
            ),
            (
                "[aps,prl]{revtex4-2}",
                "\\maketitle\n",
                format!("{before}\\keywords{{heat, rods}}\n\n\\maketitle\n"),
            ),
            (
                "[sigconf]{acmart}",
                "\\maketitle\n",
                format!("{before}\\keywords{{heat, rods}}\n\n\\maketitle\n"),
            ),
            (
                "{amsart}",
                "\\maketitle\n",
                format!("{before}\\keywords{{heat, rods}}\n\n\\maketitle\n"),
            ),
            (
                "{aastex701}",
                "\\email{a@b.uk}\n",
                format!("\\email{{a@b.uk}}\n\n{before}\\keywords{{heat --- rods}}\n"),
            ),
        ];
        for (class, body, want) in cases {
            let src = format!(
                "\\documentclass{class}\n{TITLE}\\begin{{document}}\n{body}\n\\section{{One}}\n"
            );
            let class_line = class.replace("prl]", "prl,showkeys]");
            let want = src
                .replace(class, &class_line)
                .replace(&format!("{body}\n\\s"), &format!("{want}\n\\s"));
            let a = |s: &str| added(s, Part::Abstract, "A.").unwrap();
            let k = |s: &str| added(s, Part::Keywords, "heat, rods").unwrap();
            assert_eq!(k(&a(&src)), want, "{class}");
            assert_eq!(a(&k(&src)), want, "{class}, the keywords first");
            assert!(matches!(find(&want, Part::Abstract), Some(There::Text(_))));
            assert!(matches!(find(&want, Part::Keywords), Some(There::Text(_))));
        }
        // llncs has them inside its abstract
        let src = format!(
            "\\documentclass{{llncs}}\n{TITLE}\\begin{{document}}\n\\maketitle\n\\section{{One}}\n"
        );
        let whole = added(&src, Part::Abstract, "A.").unwrap();
        let whole = added(&whole, Part::Keywords, "heat, rods").unwrap();
        let want = "\\maketitle\n\n\\begin{abstract}\nA.\n\\keywords{heat \\and rods}\n\\end{abstract}\n\n\\section";
        assert_eq!(whole, src.replace("\\maketitle\n\\section", want));
    }

    /// Where there is no place for one, it says so, or what is missing first.
    #[test]
    fn a_class_with_no_place_for_one_says_so() {
        let doc = |class: &str| {
            format!("\\documentclass{{{class}}}\n\\begin{{document}}\nText.\n\\end{{document}}\n")
        };
        for (class, why) in [
            ("book", "The book class has no place for an abstract"),
            ("mystyle", "The mystyle class has no place for an abstract"),
            (
                "revtex4-2",
                "Add a title first: revtex4-2 prints an abstract with it",
            ),
        ] {
            let got = added(&doc(class), Part::Abstract, "A.");
            assert_eq!(got, Err(why.to_string()));
        }
        // with no title it opens the paper
        assert_eq!(
            added(&doc("article"), Part::Abstract, "A.").unwrap(),
            doc("article").replace("Text.", "\\begin{abstract}\nA.\n\\end{abstract}\n\nText.")
        );
        // a class not known here, by what it says of itself
        let front = |house: &str| made_from(house).front;
        assert_eq!(front("\\LoadClass[10pt]{article}"), Front::After);
        assert_eq!(front("\\LoadClassWithOptions{amsart}"), Front::Before);
        assert_eq!(front("\\newenvironment{abstract}{}{}"), Front::After);
        for none in ["", "% \\newenvironment{abstract}{}{}", "\\LoadClass{odd}"] {
            assert_eq!(front(none), Front::Unsure, "{none}");
        }
        assert_eq!(front("\\LoadClass{book}"), Front::None);
    }

    /// The one a paper has is found, however it is written, and an empty one is filled in place.
    #[test]
    fn the_one_there_is_found() {
        let doc = |front: &str| {
            format!("\\documentclass{{article}}\n\\begin{{document}}\n{front}\nText.\n")
        };
        for (part, front, at) in [
            (
                Part::Abstract,
                "\\begin{abstract}\n  Heat.\n\\end{abstract}",
                "Heat",
            ),
            (Part::Abstract, "\\abstract{Heat.}", "Heat"),
            (Part::Abstract, "\\section*{Abstract}\n\nHeat.", "}\n\nHeat"),
            (Part::Keywords, "\\keywords{heat}", "heat"),
            (
                Part::Keywords,
                "\\begin{keyword}\n%% here\nheat\n\\end{keyword}",
                "heat",
            ),
            (Part::Keywords, "\\textbf{Keywords:} heat", "heat"),
            (
                Part::Keywords,
                "\\noindent{\\bf Key words}: heat, rods",
                "heat",
            ),
            (Part::Keywords, "\\textit{Index Terms---}heat", "heat"),
        ] {
            let src = doc(front);
            assert_eq!(find(&src, part), Some(There::Text(src.find(at).unwrap())));
        }
        for front in [
            "% \\begin{abstract}x\\end{abstract}",
            "\\def\\abstract{x}",
            "The Keywords: a history",
            "\\verb|\\keywords{x}|",
        ] {
            assert_eq!(find(&doc(front), Part::Abstract), None, "{front}");
            assert_eq!(find(&doc(front), Part::Keywords), None, "{front}");
        }
        for (part, front, want) in [
            (
                Part::Abstract,
                "\\begin{abstract}\n\n\\end{abstract}",
                "\\begin{abstract}\nx\n\\end{abstract}",
            ),
            (
                Part::Abstract,
                "\\begin{abstract}\n%% Text of abstract\n\n\\end{abstract}",
                "\\begin{abstract}\n%% Text of abstract\nx\n\\end{abstract}",
            ),
            (Part::Keywords, "\\keywords{ }", "\\keywords{x}"),
        ] {
            assert_eq!(added(&doc(front), part, "x").unwrap(), doc(want));
        }
    }

    #[test]
    fn a_comma_is_what_the_class_has_between_keywords() {
        let src = "\\documentclass{elsarticle}\n\\begin{document}\n\\begin{keyword}\nheat\n\\end{keyword}\nText\n";
        let at = src.find("heat").unwrap() + 4;
        let typed = |at, text: &str| commas(src, at, text);
        assert_eq!(typed(at, ",").as_deref(), Some(" \\sep"));
        assert_eq!(typed(at, "a,b, c").as_deref(), Some("a \\sep b \\sep c"));
        assert_eq!(typed(at, "a"), None);
        for with in ["heat \\sep", "heat \\sep "] {
            let src = src.replace("heat", with);
            let end = at + with.len() - 4;
            assert_eq!(comma_before(&src, end), Some(at..end), "{with}");
        }
        assert_eq!(comma_before(src, at), None);
        assert_eq!(typed(src.len() - 2, ","), None);
        assert_eq!(
            commas(&src.replace("elsarticle", "IEEEtran"), at, ","),
            None
        );
    }
}
