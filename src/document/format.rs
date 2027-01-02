// Formatting as source edits, apart from any UI: what the ribbon's buttons do to the TeX.
// Inline formatting wraps the selection in commands (split where a paragraph, an item or an
// environment begins or ends, so the TeX stays whole) and toggles off by splitting the group it
// is in; sizes, colours and fonts rewrite a group that holds exactly the selection instead of
// nesting another; lists, alignment and paragraph styles rewrite whole blocks. Each edit says
// which packages it needs.
use super::caret::{self, item_at, open_groups};
use super::glyphmap::has_visible;
use super::scan::{Tok, envs_at, group_close, opts_close};
use std::ops::Range;

/// A formatting edit: `range` becomes `text`; the selection after it, and the packages it needs.
#[derive(Debug, PartialEq)]
pub struct Fmt {
    pub range: Range<usize>,
    pub text: String,
    pub select: Range<usize>,
    pub packages: Vec<&'static str>,
}

/// LaTeX's named sizes, smallest first.
pub const SIZES: &[&str] = &[
    "tiny",
    "scriptsize",
    "footnotesize",
    "small",
    "normalsize",
    "large",
    "Large",
    "LARGE",
    "huge",
    "Huge",
];

/// Inline commands, with the package each needs.
pub fn inline_package(cmd: &str) -> Option<&'static str> {
    match cmd {
        "textcolor" => Some("xcolor"),
        "sout" | "uline" => Some("ulem"),
        "added" | "deleted" => Some("changes"),
        _ => None,
    }
}

/// The formatting open at `off` in `block`: each enclosing group's command (`textbf`), and for a
/// bare group the declaration it starts with (`large`, `fontspec`), outermost first.
pub fn formats_at(src: &str, block: Range<usize>, off: usize) -> Vec<String> {
    let text = &src[block.clone()];
    open_groups(text, block.start, off)
        .into_iter()
        .map(|(name, _, open)| {
            if !name.is_empty() {
                return name;
            }
            declaration(src, open).map_or(String::new(), |(d, _)| d.to_string())
        })
        .collect()
}

/// The named font (`\\fontspec{Name}`) and the colour (an xcolor name, or HTML hex) the text
/// at `off` is set in, innermost first.
pub fn font_and_color_at(
    src: &str,
    block: Range<usize>,
    off: usize,
) -> (Option<String>, Option<String>) {
    let (mut font, mut color) = (None, None);
    // innermost first
    for (name, start, open) in open_groups(&src[block.clone()], block.start, off)
        .into_iter()
        .rev()
    {
        if font.is_none() && name.is_empty() && src[open + 1..].starts_with("\\fontspec{") {
            let b = open + 1 + "\\fontspec".len();
            font = group_close(src, b).map(|e| src[b + 1..e].to_string());
        }
        if color.is_none() && name == "textcolor" {
            let spec = &src[start + "\\textcolor".len()..open];
            let spec = spec.strip_prefix("[HTML]").unwrap_or(spec);
            color = spec
                .strip_prefix('{')
                .and_then(|s| s.split('}').next())
                .map(str::to_string);
        }
    }
    (font, color)
}

/// The declaration a bare group opening at `open` starts with (`{\large …`), and where it ends.
fn declaration(src: &str, open: usize) -> Option<(&str, usize)> {
    let rest = src.get(open + 1..)?;
    let name = rest.strip_prefix('\\')?;
    let len = name
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(name.len());
    let mut end = open + 2 + len;
    // \fontsize{13}{15.6}\selectfont, \fontspec{Name}: their arguments belong to it
    let d = &name[..len];
    if d == "fontsize" || d == "fontspec" || d == "color" {
        let s = src.as_bytes();
        while s.get(end) == Some(&b'{') {
            end = group_close(src, end)? + 1;
        }
        if d == "fontsize" && src[end..].starts_with("\\selectfont") {
            end += "\\selectfont".len();
        }
    }
    let end = end + src[end..].len() - src[end..].trim_start_matches(' ').len();
    Some((d, end))
}

/// The innermost group enclosing all of `sel` in `block` whose command (or declaration) `is`
/// accepts: its command's start, its `{`, and its `}`.
fn enclosing(
    src: &str,
    block: Range<usize>,
    sel: Range<usize>,
    is: impl Fn(&str) -> bool,
) -> Option<(usize, usize, usize)> {
    let text = &src[block.clone()];
    open_groups(text, block.start, sel.start)
        .into_iter()
        .rev()
        .find_map(|(name, start, open)| {
            let close = group_close(src, open)?;
            let named = if name.is_empty() {
                declaration(src, open).map(|(d, _)| d.to_string())
            } else {
                Some(name)
            };
            (named.is_some_and(|n| is(&n)) && close >= sel.end).then_some((start, open, close))
        })
}

/// Commands that stand between runs of text rather than in one, and what they are given with them.
/// First those that take no `{…}`, so that a group after one is text.
const BETWEEN: [&[&str]; 2] = [
    &[
        "par",
        "newline",
        "linebreak",
        "nopagebreak",
        "pagebreak",
        "newpage",
        "clearpage",
        "cleardoublepage",
        "smallskip",
        "medskip",
        "bigskip",
        "vfill",
        "noindent",
        "indent",
        "centering",
        "raggedright",
        "raggedleft",
        "maketitle",
        "tableofcontents",
        "listoffigures",
        "listoftables",
        "appendix",
        "frontmatter",
        "mainmatter",
        "backmatter",
        "onecolumn",
        "twocolumn",
        "hline",
        "toprule",
        "midrule",
        "bottomrule",
        "colrule",
        "botrule",
        "tabularnewline",
        "endhead",
        "endfirsthead",
        "endfoot",
        "endlastfoot",
        "item",
    ],
    &[
        "cline",
        "cmidrule",
        "hhline",
        "specialrule",
        "addlinespace",
        "rowcolor",
        "cellcolor",
        "vspace",
        "title",
        "subtitle",
        "author",
        "date",
        "affil",
        "affiliation",
        "institute",
        "address",
        "email",
        "keywords",
        "markboth",
        "markright",
        "input",
        "include",
        "subfile",
        "bibitem",
        "bibliography",
        "bibliographystyle",
        "printbibliography",
        "setlength",
        "addtolength",
        "setcounter",
        "addtocounter",
        "pagestyle",
        "thispagestyle",
        "pagenumbering",
        "addcontentsline",
        "hypersetup",
        "usepackage",
        "lstinputlisting",
        "inputminted",
    ],
];

/// What holds until the group it is in ends: in a new group it would hold for less.
const DECLARATIONS: &[&str] = &[
    "bfseries",
    "mdseries",
    "itshape",
    "slshape",
    "scshape",
    "upshape",
    "ttfamily",
    "sffamily",
    "rmfamily",
    "normalfont",
    "em",
    "bf",
    "it",
    "color",
    "fontsize",
    "selectfont",
    "fontspec",
];

/// Commands that draw a line under or through their text, which break on what `UNLINED` lists.
const LINES: &[&str] = &["\\uline", "\\sout", "\\underline", "\\added", "\\deleted"];

const UNLINED: &[&str] = &[
    "footnote",
    "footnotemark",
    "footnotetext",
    "marginpar",
    "todo",
    "SI",
    "si",
    "qty",
    "unit",
    "num",
    "parencite",
    "autocite",
    "textcite",
];

/// Environments that are not text and that the readers of formulas, pictures and verbatim text
/// do not know.
const NOT_TEXT: &[&str] = &[
    "IEEEeqnarray",
    "tikzcd",
    "algorithm",
    "algorithmic",
    "algorithm2e",
    "frontmatter",
    "CCSXML",
];

/// How many `{…}` command `name` has before the one that is text of its own, which a command
/// around `name` would break.
fn before_own_text(name: &str) -> Option<usize> {
    match name {
        "caption" => Some(0),
        "captionof" => Some(1),
        "multicolumn" | "multirow" => Some(2),
        _ => caret::HEADINGS.contains(&name).then_some(0),
    }
}

/// Where the `*`, the options and up to `n` `{…}` right after `at` end.
fn arguments(src: &str, at: usize, mut n: usize) -> usize {
    let mut end = at + usize::from(src[at..].starts_with('*'));
    loop {
        let open = src.len() - src[end..].trim_start_matches([' ', '\t']).len();
        let close = match src.as_bytes().get(open) {
            Some(b'[') => super::scan::opts_close(src, open),
            // (`\cmidrule(lr){2-3}`)
            Some(b'(') => src[open..].find("){").map(|i| open + i),
            Some(b'{') if n > 0 => {
                n -= 1;
                group_close(src, open)
            }
            _ => None,
        };
        match close {
            Some(close) => end = close + 1,
            None => return end,
        }
    }
}

/// Where the formula in a line that opens at `at` ends; None when its paragraph does first.
fn formula_end(src: &str, at: usize) -> Option<usize> {
    let close = if src[at..].starts_with('$') {
        "$"
    } else {
        "\\)"
    };
    let mut i = at + close.len();
    while !src.get(i..)?.starts_with(close) {
        let rest = &src[i..];
        if rest.starts_with("\n\n") {
            return None;
        }
        let escaped = usize::from(rest.starts_with('\\'));
        i += rest
            .chars()
            .take(1 + escaped)
            .map(char::len_utf8)
            .sum::<usize>()
            .max(1);
    }
    Some(i + close.len())
}

/// The runs of `sel` a command can wrap: split where a paragraph, an item, an environment, a
/// table's cell or a group from outside the selection begins or ends, and around what is no text
/// (a formula on its own, a picture) or does not work in an argument (`\verb`); in a heading or a
/// caption, its own text. `open` is how the command begins. Runs that print nothing are dropped.
fn segments(src: &str, sel: Range<usize>, open: &str) -> Vec<Range<usize>> {
    use super::scan;
    struct Group {
        /// Where the command it is an argument of starts, and its `{`; None when that is in
        /// `between` already.
        opening: Option<Range<usize>>,
        /// How much was between runs before it.
        before: usize,
        /// The declarations in it, which part runs only when the group itself is parted.
        declared: Vec<Range<usize>>,
    }
    impl Group {
        fn new(opening: Option<Range<usize>>, before: usize) -> Self {
            let declared = vec![];
            Self {
                opening,
                before,
                declared,
            }
        }
    }
    let lined = LINES.iter().any(|l| open.starts_with(l));
    let text = &src[sel.clone()];
    let s = text.as_bytes();
    let mut whole = scan::display_math_regions(text);
    whole.extend(scan::picture_regions(text));
    whole.extend(scan::verbatim_regions(text));
    whole.extend(scan::env_regions(text, |n| NOT_TEXT.contains(&n)));
    whole.sort_by_key(|r| r.start);
    let mut whole = whole.into_iter().peekable();
    let mut between: Vec<Range<usize>> = vec![];
    let mut openings: Vec<Range<usize>> = vec![];
    let mut groups: Vec<Group> = vec![];
    // the command whose argument a `{` here would open
    let mut command: Option<usize> = None;
    let mut i = 0;
    while i < s.len() {
        while whole.next_if(|r| r.start < i).is_some() {}
        if let Some(r) = whole.next_if(|r| r.start == i) {
            (i, command) = (r.end, None);
            between.push(r);
            continue;
        }
        let at = i;
        i += 1;
        match s[at] {
            b' ' | b'\t' => {}
            b'\n' => {
                let rest = text[i..].trim_start_matches([' ', '\t', '\r']);
                if rest.starts_with('\n') {
                    i = text.len() - rest.trim_start().len();
                    between.push(at..i);
                    command = None;
                }
            }
            b'%' => i += text[i..].find('\n').unwrap_or(text.len() - i),
            b'&' => {
                between.push(at..i);
                command = None;
            }
            b'$' => {
                i = formula_end(text, at).unwrap_or(i);
                command = None;
                // (nor does a line go under a matrix)
                if lined && text[at..i].contains('&') {
                    between.push(at..i);
                }
            }
            b'{' => {
                let opening = command.take().unwrap_or(at)..i;
                groups.push(Group::new(Some(opening), between.len()));
            }
            b'}' => {
                let group = groups.pop();
                command = None;
                if let Some(g) = &group
                    && let Some(opening) = &g.opening
                    && g.before == between.len()
                {
                    let name = text[opening.clone()].trim_matches(['\\', '{', ' ']);
                    let more = !name.is_empty() && !caret::takes_one(name);
                    command = more.then_some(opening.start);
                    continue;
                }
                let group = group.map(|g| (g.opening, g.declared));
                let (opening, declared) = group.unwrap_or_default();
                openings.extend(opening);
                openings.extend(declared);
                if s.get(i) == Some(&b'{') {
                    i += 1;
                    groups.push(Group::new(None, between.len()));
                }
                between.push(at..i);
            }
            b'\\' => {
                let rest = &text[i..];
                let letters = rest.trim_start_matches(|c: char| c.is_ascii_alphabetic());
                let name = &rest[..rest.len() - letters.len()];
                i += name.len();
                let mut own = before_own_text(name).map(|n| arguments(text, i, n));
                if let Some(Some(end)) = super::preamble::literal_end(text, at) {
                    i = end;
                    // a `%` in an address in an argument is a comment
                    if !text[at..end].contains('%') {
                        command = Some(at);
                        continue;
                    }
                    own = Some(end);
                }
                if let Some(end) = own {
                    i = end;
                    if s.get(i) == Some(&b'{') {
                        i += 1;
                        groups.push(Group::new(None, between.len()));
                    }
                    between.push(at..i);
                    command = None;
                    continue;
                }
                let end = match name {
                    "" if rest.starts_with('\\') => {
                        let end = arguments(text, i + 1, 0);
                        let next = text.len() - text[end..].trim_start().len();
                        let looks = !text[end..next].contains("\n\n");
                        match looks && text[next..].starts_with('[') {
                            true => arguments(text, next, 0),
                            false => end,
                        }
                    }
                    "" => {
                        let formula = rest.starts_with('(').then(|| formula_end(text, at));
                        let next = i + rest.chars().next().map_or(0, char::len_utf8);
                        i = formula.flatten().unwrap_or(next);
                        command = None;
                        continue;
                    }
                    "begin" => {
                        let end = arguments(text, i, 1);
                        // (a group after these is text)
                        let env = text[i..end].trim_matches(['{', '}']);
                        let takes = !caret::BLOCKS_INSIDE.contains(&env);
                        arguments(text, end, if takes { usize::MAX } else { 0 })
                    }
                    "end" => arguments(text, i, 1),
                    _ if BETWEEN[0].contains(&name) => arguments(text, i, 0),
                    _ if BETWEEN[1].contains(&name) => arguments(text, i, usize::MAX),
                    _ if lined && (UNLINED.contains(&name) || name.starts_with("cite")) => {
                        arguments(text, i, usize::MAX)
                    }
                    _ if caret::defines(name).is_some() => arguments(text, i, usize::MAX),
                    _ if is_size(name) || DECLARATIONS.contains(&name) => {
                        let takes = ["color", "fontsize", "fontspec"].contains(&name);
                        i = arguments(text, i, if takes { 2 } else { 0 });
                        match groups.last_mut() {
                            Some(g) => g.declared.push(at..i),
                            None => between.push(at..i),
                        }
                        command = None;
                        continue;
                    }
                    _ => {
                        command = Some(at);
                        continue;
                    }
                };
                i = end;
                between.push(at..i);
                command = None;
            }
            _ => command = None,
        }
    }
    // the groups that go on past the selection
    for g in groups {
        openings.extend(g.opening);
        openings.extend(g.declared);
    }
    between.extend(openings);
    between.sort_by_key(|r| r.start);
    between.push(s.len()..s.len());
    let (mut out, mut from) = (vec![], 0);
    for b in between {
        if from < b.start {
            let run = &text[from..b.start];
            // (a comment at its end would take the `}`)
            let run = &run[..scan::last(run)];
            // (a label before the text prints no space after it while it is outside)
            let mut start = run.len() - run.trim_start().len();
            while run[start..].starts_with("\\label{") {
                let end = arguments(run, start + "\\label".len(), 1);
                start = run.len() - run[end..].trim_start().len();
            }
            if has_visible(&run[start..]) {
                out.push(sel.start + from + start..sel.start + from + run.len());
            }
        }
        from = from.max(b.end);
    }
    out
}

/// Wrap the runs of `sel` in `open`…`close`: the range replaced, its text, and the selection
/// after, on the text inside the new groups.
fn wrap(
    src: &str,
    sel: Range<usize>,
    open: &str,
    close: &str,
) -> Option<(Range<usize>, String, Range<usize>)> {
    wrap_with(src, sel, open, close, |s| s.to_string())
}

/// `wrap`, with `inside` made of each wrapped piece first.
fn wrap_with(
    src: &str,
    sel: Range<usize>,
    open: &str,
    close: &str,
    inside: impl Fn(&str) -> String,
) -> Option<(Range<usize>, String, Range<usize>)> {
    let mut segs = segments(src, sel, open);
    // REVTeX puts headings in capitals: it never finishes one that sets a size or a font, and asks
    // for a colour named RED
    let revtex = || super::preamble::class(src).is_some_and(|c| c.starts_with("revtex"));
    if (open.starts_with('{') || open.starts_with("\\textcolor")) && revtex() {
        segs.retain(|r| {
            let line = src[..r.start].rfind('\n').map_or(0, |i| i + 1);
            let groups = open_groups(&src[line..], line, r.start);
            let heading = |name: &str| caret::HEADINGS.contains(&name);
            !groups.iter().any(|(name, ..)| heading(name))
        });
    }
    let (first, last) = (segs.first()?.start, segs.last()?.end);
    let mut text = String::new();
    let mut at = first;
    for r in segs {
        text.push_str(&src[at..r.start]);
        text.push_str(open);
        text.push_str(&inside(&src[r.clone()]));
        text.push_str(close);
        at = r.end;
    }
    let select = first + open.len()..first + text.len() - close.len();
    Some((first..last, text, select))
}

/// The word around `off` in `src` (letters and digits, no markup), if `off` is inside one.
fn word_at(src: &str, off: usize) -> Option<Range<usize>> {
    let wordy = |c: char| c.is_alphanumeric();
    let before = src[..off]
        .chars()
        .rev()
        .take_while(|c| wordy(*c))
        .map(char::len_utf8)
        .sum::<usize>();
    let after = src[off..]
        .chars()
        .take_while(|c| wordy(*c))
        .map(char::len_utf8)
        .sum::<usize>();
    // a command's name is no word
    let start = off - before;
    if before == 0 || after == 0 || src[..start].ends_with('\\') {
        return None;
    }
    Some(start..off + after)
}

/// `src[r]` without `cuts`, which are in order and apart, and with `gap` for each.
fn without(src: &str, r: Range<usize>, cuts: &[Range<usize>], gap: &str) -> String {
    let (mut out, mut at) = (String::new(), r.start);
    let from = cuts.partition_point(|c| c.end <= r.start);
    for c in cuts[from..].iter().take_while(|c| c.start < r.end) {
        out.push_str(&src[at..c.start.max(at)]);
        out.push_str(gap);
        at = c.end;
    }
    out.push_str(&src[at.min(r.end)..r.end]);
    out
}

/// `text` taken out of its command, which `before` and `after` are beside: still apart from a
/// command's name there, or from the one it ends in (`\LaTeX\textbf{s}` is not `\LaTeXs`).
fn bared(before: &str, text: &str, after: &str) -> String {
    let start = caret::apart(before, text);
    let last = if text.is_empty() { before } else { text };
    [start, text, caret::apart(last, after)].concat()
}

/// Take commands `names` off `sel` when all of its text is in their groups: what of those is outside
/// `sel` is wrapped again.
fn take_off(src: &str, block: Range<usize>, sel: Range<usize>, names: &[&str]) -> Option<Fmt> {
    struct Group {
        start: usize,
        open: usize,
        close: usize,
    }
    let verbatim = super::scan::verbatim_regions(&src[block.clone()]);
    let mut verbatim = verbatim.into_iter().peekable();
    let mut found = vec![];
    let mut i = block.start;
    while i < sel.end {
        if let Some(v) = verbatim.next_if(|v| block.start + v.start <= i) {
            i = i.max(block.start + v.end);
            continue;
        }
        let start = i;
        i += 1;
        if src.as_bytes()[start] == b'%' {
            i += src[i..].find('\n').unwrap_or(src.len() - i);
        }
        if src.as_bytes()[start] != b'\\' {
            continue;
        }
        if let Some(Some(end)) = super::preamble::literal_end(src, start) {
            i = end;
            continue;
        }
        let letters = src.as_bytes()[i..].iter();
        let name = letters.take_while(|c| c.is_ascii_alphabetic()).count();
        let name = &src[i..i + name];
        i += name.len().max(1);
        if !names.contains(&name) {
            continue;
        }
        let open = src.len() - src[i..].trim_start().len();
        let group = src[open..].starts_with('{').then(|| group_close(src, open));
        if let Some(close) = group.flatten() {
            let around = open < sel.start && sel.end <= close;
            if around || sel.start.max(open + 1) < sel.end.min(close) {
                found.push(Group { start, open, close });
            }
        }
    }
    // one in another goes too, but an `\emph` in an `\textit` was there before it
    let (mut groups, mut markup) = (Vec::<Group>::new(), vec![]);
    for g in found {
        let outer = groups.last().is_none_or(|o| o.close < g.start);
        if outer || src[g.start + 1..].starts_with(names[0]) {
            markup.extend([g.start..g.open + 1, g.close..g.close + 1]);
        }
        if outer {
            groups.push(g);
        }
    }
    markup.sort_by_key(|m| m.start);
    let (first, last) = (groups.first()?, groups.last()?);
    // where markup went, and the ends of the selection
    const GONE: char = caret::MARK;
    const EDGE: char = '\u{E002}';
    let plain = |r: Range<usize>| without(src, r, &markup, &GONE.to_string());
    let sel = match first.start < sel.start {
        true => sel.start.max(first.open + 1)..sel.end,
        false => sel,
    };
    let command = |g: &Group| &src[g.start..=g.open];
    if !(first.open < sel.start && sel.end <= first.close) {
        let runs = segments(src, sel.clone(), command(first));
        let whole: Vec<_> = groups.iter().map(|g| g.start..g.close + 1).collect();
        let bare = |r: &Range<usize>| has_visible(&without(src, r.clone(), &whole, ""));
        if runs.is_empty() || runs.iter().any(bare) {
            return None;
        }
    }
    let again = |g: &Group, r: Range<usize>| {
        let mut runs = segments(src, r.clone(), command(g));
        let blank = |r: Range<usize>| src[r].bytes().all(|c| c == b' ');
        if let Some(run) = runs.first_mut().filter(|run| blank(r.start..run.start)) {
            run.start = r.start;
        }
        if let Some(run) = runs.last_mut().filter(|run| blank(run.end..r.end)) {
            run.end = r.end;
        }
        let (mut out, mut at) = (String::new(), r.start);
        for run in runs {
            out += &plain(at..run.start);
            out += &[command(g), &src[run.clone()], "}"].concat();
            at = run.end;
        }
        out + &plain(at..r.end)
    };
    let (mut range, mut text) = (sel.clone(), String::new());
    if first.start < sel.start {
        range.start = first.start;
        text = format!("{GONE}{}", again(first, first.open + 1..sel.start));
    }
    text += &format!("{EDGE}{}{EDGE}", plain(sel.clone()));
    if last.close >= sel.end {
        range.end = last.close + 1;
        text += &format!("{}{GONE}", again(last, sel.end..last.close));
    }
    // what stood beside the markup is not to be read as one command
    let (mut out, mut edges) = (String::new(), vec![]);
    for (i, c) in text.char_indices() {
        let at = range.start + out.len();
        match c {
            EDGE => edges.push(at),
            GONE => {
                let next = text[i..].trim_start_matches([GONE, EDGE]);
                let next = if next.is_empty() {
                    &src[range.end..]
                } else {
                    next
                };
                let before = if out.is_empty() {
                    &src[..range.start]
                } else {
                    &out
                };
                out += caret::apart(before, next);
                if edges == [at] {
                    edges = vec![range.start + out.len()];
                }
            }
            c => out.push(c),
        }
    }
    Some(Fmt {
        range,
        text: out,
        select: edges[0]..edges[1],
        packages: vec![],
    })
}

/// Toggle inline command `cmd` (`textbf`…) over `sel` in `block`: off, by splitting the groups of
/// it that hold all of the selection; else on, wrapping it. With no selection: the word at the caret,
/// else an empty group to type into (or, inside such a group, a split there to type out of it).
pub fn toggle_inline(src: &str, block: Range<usize>, sel: Range<usize>, cmd: &str) -> Option<Fmt> {
    let names: &[&str] = match cmd {
        "textit" => &["textit", "emph"],
        _ => &[cmd],
    };
    if let Some(off) = take_off(src, block, sel.clone(), names) {
        return Some(off);
    }
    let packages: Vec<&'static str> = inline_package(cmd).into_iter().collect();
    let sel = if sel.is_empty() {
        match word_at(src, sel.start) {
            Some(w) => w,
            None => {
                let open = format!("\\{cmd}{{");
                let at = sel.start;
                return Some(Fmt {
                    range: at..at,
                    text: format!("{open}}}"),
                    select: at + open.len()..at + open.len(),
                    packages,
                });
            }
        }
    } else {
        sel
    };
    let open = format!("\\{cmd}{{");
    let (range, text, select) = wrap(src, sel, &open, "}")?;
    Some(Fmt {
        range,
        text,
        select,
        packages,
    })
}

/// Set a group declaration over `sel` (a size `\large`, `\fontsize{13}{15.6}\selectfont`, a font
/// `\fontspec{Name}`): rewriting the declaration of a group of that kind holding exactly the
/// selection, else wrapping the selection in a new group.
fn declare(
    src: &str,
    block: Range<usize>,
    sel: Range<usize>,
    kind: impl Fn(&str) -> bool,
    decl: &str,
    packages: Vec<&'static str>,
) -> Option<Fmt> {
    let sel = if sel.is_empty() {
        word_at(src, sel.start)?
    } else {
        sel
    };
    if let Some((start, open, close)) = enclosing(src, block, sel.clone(), &kind)
        && start == open
        && let Some((_, end)) = declaration(src, open)
        && !has_visible(&src[end..sel.start])
        && !has_visible(&src[sel.end..close])
    {
        let text = format!("{{{decl} {}}}", &src[end..close]);
        let select = start + decl.len() + 2..start + text.len() - 1;
        return Some(Fmt {
            range: start..close + 1,
            text,
            select,
            packages,
        });
    }
    let (range, text, select) = wrap(src, sel, &format!("{{{decl} "), "}")?;
    Some(Fmt {
        range,
        text,
        select,
        packages,
    })
}

/// A size for the selection: one of SIZES, or points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Named(&'static str),
    Pt(f32),
}

impl Default for Size {
    fn default() -> Self {
        Self::Named("normalsize")
    }
}

fn is_size(d: &str) -> bool {
    SIZES.contains(&d) || d == "fontsize"
}

pub fn set_size(src: &str, block: Range<usize>, sel: Range<usize>, size: Size) -> Option<Fmt> {
    let decl = match size {
        Size::Named(n) => format!("\\{n}"),
        Size::Pt(p) => format!(
            "\\fontsize{{{p}}}{{{}}}\\selectfont",
            (p * 1.2 * 10.0).round() / 10.0
        ),
    };
    declare(src, block, sel, is_size, &decl, vec![])
}

/// The point sizes the menu offers.
pub const POINTS: &[f32] = &[
    8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 36.0,
];

/// The size set at `off`; None when it is one only TeX can read (`\fontsize{\big}…`).
fn read_size(src: &str, block: Range<usize>, off: usize) -> Option<Size> {
    let groups = open_groups(&src[block.clone()], block.start, off);
    for (name, _, open) in groups.into_iter().rev() {
        let set = match declaration(src, open) {
            Some((d, _)) if name.is_empty() => d,
            _ => &name,
        };
        if let Some(named) = SIZES.iter().find(|s| **s == set) {
            return Some(Size::Named(named));
        }
        if set == "fontsize" {
            let arg = open + 1 + "\\fontsize".len();
            let arg = src[arg + 1..group_close(src, arg)?].trim();
            let length = |mm: f32| (mm * 722.7 / 25.4).round() / 10.0;
            let points = arg.parse().ok();
            let points = points.or_else(|| super::preamble::length_mm(arg).map(length));
            return points.filter(|p| (1.0..=2000.0).contains(p)).map(Size::Pt);
        }
    }
    Some(Size::default())
}

/// The size at `off`, normalsize when none is set there.
pub fn size_at(src: &str, block: Range<usize>, off: usize) -> Size {
    read_size(src, block, off).unwrap_or_default()
}

/// One size up (`step` 1) or down (-1) from the one at the selection: named after a named one,
/// in points after points.
pub fn step_size(src: &str, block: Range<usize>, sel: Range<usize>, step: i32) -> Option<Fmt> {
    let next = match read_size(src, block.clone(), sel.start)? {
        Size::Named(now) => {
            let i = SIZES.iter().position(|s| *s == now)? as i32 + step;
            Size::Named(SIZES.get(usize::try_from(i).ok()?)?)
        }
        Size::Pt(mut p) => {
            let (least, most) = (POINTS[0], POINTS[POINTS.len() - 1]);
            for _ in 0..step.abs() {
                p = match step > 0 {
                    true if p >= most => (p / 10.0).floor() * 10.0 + 10.0,
                    true if p < least => p.floor() + 1.0,
                    true => *POINTS.iter().find(|q| **q > p)?,
                    false if p > most => ((p / 10.0).ceil() * 10.0 - 10.0).max(most),
                    false if p <= least => (p.ceil() - 1.0).max(1.0),
                    false => *POINTS.iter().rfind(|q| **q < p)?,
                };
            }
            Size::Pt(p)
        }
    };
    set_size(src, block, sel, next)
}

/// A font for the selection: the document's serif, sans or monospaced family, or an installed
/// font by name (fontspec, so LuaLaTeX).
#[derive(Clone, Debug, PartialEq)]
pub enum Font {
    Serif,
    Sans,
    Mono,
    Named(String),
}

pub fn set_font(src: &str, block: Range<usize>, sel: Range<usize>, font: &Font) -> Option<Fmt> {
    let cmd = match font {
        Font::Serif => "textrm",
        Font::Sans => "textsf",
        Font::Mono => "texttt",
        Font::Named(n) => {
            return declare(
                src,
                block,
                sel,
                |d| d == "fontspec",
                &format!("\\fontspec{{{n}}}"),
                vec!["fontspec"],
            );
        }
    };
    // on, never toggled off: choosing a family sets it
    let families = |n: &str| ["textrm", "textsf", "texttt"].contains(&n);
    let sel = if sel.is_empty() {
        word_at(src, sel.start)?
    } else {
        sel
    };
    if let Some((start, open, close)) = enclosing(src, block, sel.clone(), families)
        && !has_visible(&src[open + 1..sel.start])
        && !has_visible(&src[sel.end..close])
    {
        let text = format!("\\{cmd}{{{}}}", &src[open + 1..close]);
        let select = start + cmd.len() + 2..start + text.len() - 1;
        return Some(Fmt {
            range: start..close + 1,
            text,
            select,
            packages: vec![],
        });
    }
    // a family set over text that has one of its own replaces it, as in Word
    let (range, text, select) = wrap_with(src, sel, &format!("\\{cmd}{{"), "}", |t| {
        unwrap_commands(t, &["textrm", "textsf", "texttt"])
    })?;
    Some(Fmt {
        range,
        text,
        select,
        packages: vec![],
    })
}

/// `text` with the commands `names` (`\textsf{x}`) replaced by their argument.
fn unwrap_commands(text: &str, names: &[&str]) -> String {
    let mut out = String::new();
    let mut i = 0;
    'scan: while i < text.len() {
        let rest = &text[i..];
        for n in names {
            let head = format!("\\{n}{{");
            if rest.starts_with(&head) {
                let open = i + head.len() - 1;
                if let Some(close) = group_close(text, open) {
                    let inner = unwrap_commands(&text[open + 1..close], names);
                    let inner = bared(&out, &inner, &text[close + 1..]);
                    out.push_str(&inner);
                    i = close + 1;
                    continue 'scan;
                }
            }
        }
        let c = rest.chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// The colour taken off the selection (Automatic): the `\\textcolor` around it unwrapped.
fn clear_color(src: &str, block: Range<usize>, sel: Range<usize>) -> Option<Fmt> {
    let sel = if sel.is_empty() {
        word_at(src, sel.start)?
    } else {
        sel
    };
    let (start, open, close) = enclosing(src, block, sel, |n| n == "textcolor")?;
    let inner = &src[open + 1..close];
    let text = bared(&src[..start], inner, &src[close + 1..]);
    let from = start + caret::apart(&src[..start], inner).len();
    Some(Fmt {
        range: start..close + 1,
        text,
        select: from..from + inner.len(),
        packages: vec![],
    })
}

/// The colours of `src` besides xcolor's names, by what a text is given of them: a name that the
/// preamble defines, or a hex code; each with its hex code, in the order they come.
pub fn colors(src: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for (at, _) in src.match_indices("HTML") {
        let after = src[at + 4..].trim_start_matches([']', '}']);
        let hex = after.strip_prefix('{').and_then(|a| a.get(..6));
        let Some(hex) = hex.filter(|h| h.chars().all(|c| c.is_ascii_hexdigit())) else {
            continue;
        };
        let hex = hex.to_ascii_uppercase();
        // \definecolor{accent}{HTML}{1F77B4}
        let line = src[..at].rfind('\n').map_or(0, |i| i + 1);
        let name = src[line..at]
            .rsplit_once("\\definecolor{")
            .and_then(|(_, n)| n.strip_suffix("}{"));
        let spec = name.map_or(hex.clone(), String::from);
        if !out.iter().any(|(s, _)| *s == spec) {
            out.push((spec, hex));
        }
    }
    out
}

/// Colour the selection (an xcolor name or `HTML` hex): rewriting the colour of a
/// `\textcolor` holding exactly it.
pub fn set_color(src: &str, block: Range<usize>, sel: Range<usize>, color: &str) -> Option<Fmt> {
    if color.is_empty() {
        return clear_color(src, block, sel);
    }
    let spec = if color.len() == 6 && color.chars().all(|c| c.is_ascii_hexdigit()) {
        format!("[HTML]{{{}}}", color.to_ascii_uppercase())
    } else {
        format!("{{{color}}}")
    };
    // the caret in a word: the word; between words, an empty group to type into (in an empty
    // one already, its colour changes)
    let sel = if sel.is_empty() {
        word_at(src, sel.start).unwrap_or(sel)
    } else {
        sel
    };
    if let Some((start, open, close)) = enclosing(src, block, sel.clone(), |n| n == "textcolor")
        && !has_visible(&src[open + 1..sel.start])
        && !has_visible(&src[sel.end..close])
    {
        let text = format!("\\textcolor{spec}{{{}}}", &src[open + 1..close]);
        let select = start + "\\textcolor".len() + spec.len() + 1..start + text.len() - 1;
        return Some(Fmt {
            range: start..close + 1,
            text,
            select,
            packages: vec!["xcolor"],
        });
    }
    let open = format!("\\textcolor{spec}{{");
    if sel.is_empty() {
        let at = sel.start;
        return Some(Fmt {
            range: at..at,
            text: format!("{open}}}"),
            select: at + open.len()..at + open.len(),
            packages: vec!["xcolor"],
        });
    }
    let (range, text, select) = wrap(src, sel, &open, "}")?;
    Some(Fmt {
        range,
        text,
        select,
        packages: vec!["xcolor"],
    })
}

/// The paragraphs of `blocks` (their source), split at blank lines; an environment is not split.
fn paragraphs(src: &str, blocks: Range<usize>) -> Vec<&str> {
    let mut out = vec![];
    let mut para_start = None;
    let mut last_end = blocks.start;
    let text = &src[blocks.clone()];
    let mut off = 0;
    for line in text.split_inclusive('\n') {
        if line.trim().is_empty() {
            let ends = |s: &mut usize| envs_at(&text[*s..off], off - *s).is_empty();
            if let Some(s) = para_start.take_if(ends) {
                out.push(src[blocks.start + s..blocks.start + last_end].trim());
            }
        } else {
            para_start.get_or_insert(off);
            last_end = off + line.len();
        }
        off += line.len();
    }
    if let Some(s) = para_start {
        out.push(src[blocks.start + s..blocks.end].trim());
    }
    out
}

/// The bulleted (`itemize`) or numbered (`enumerate`) list button on blocks `blocks`, the caret
/// at `at`: in a list of that kind, its items become paragraphs again; in the other kind, it
/// becomes this kind; on paragraphs, each becomes an item of a new list.
pub fn toggle_list(src: &str, blocks: Range<usize>, at: usize, env: &str) -> Option<Fmt> {
    if let Some(it) = item_at(src, at) {
        let list = it.list.clone();
        let (b, e) = (
            format!("\\begin{{{}}}", it.env),
            format!("\\end{{{}}}", it.env),
        );
        let body = &src[list.start + b.len()..list.end - e.len()];
        if it.env != env {
            use super::element::{Element, Kind};
            let el = Element {
                kind: Kind::List,
                range: list.clone(),
            };
            let text = super::element::list_as(src, &el, env)?;
            let select = list.start..list.start + text.len();
            return Some(Fmt {
                range: list,
                text,
                select,
                packages: vec![],
            });
        }
        // the items, each a paragraph (a [label] dropped)
        let body = body.trim_start();
        let body = if body.starts_with('[') {
            body.find(']').map_or(body, |i| &body[i + 1..])
        } else {
            body
        };
        // (of what stands before the first, the comments stay)
        let mut items = split_items(body).into_iter();
        let text = std::iter::once(caret::notes(items.next().unwrap()))
            .chain(items.map(|t| t.trim().to_string()))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let select = list.start..list.start + text.len();
        return Some(Fmt {
            range: list,
            text,
            select,
            packages: vec![],
        });
    }
    let paras = paragraphs(src, blocks.clone());
    if paras.is_empty() {
        return None;
    }
    let items: String = paras.iter().map(|p| format!("  \\item {p}\n")).collect();
    let text = format!("\\begin{{{env}}}\n{items}\\end{{{env}}}");
    let select = blocks.start..blocks.start + text.len();
    Some(Fmt {
        range: blocks,
        text,
        select,
        packages: vec![],
    })
}

/// A list's body split at its own `\item`s (not those of lists nested in it, nor in a comment):
/// what stands before the first, then each item.
fn split_items(body: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (vec![], 0, 0);
    for (at, end, tok) in super::scan::tokens(body) {
        match tok {
            Tok::Begin(_) => depth += 1,
            Tok::End(_) => depth -= 1,
            Tok::Item if depth == 0 => {
                out.push(&body[start..at]);
                let label = body[end..].starts_with('[').then(|| opts_close(body, end));
                start = label.flatten().map_or(end, |close| close + 1);
            }
            Tok::Item => {}
        }
    }
    out.push(&body[start..]);
    out
}

/// Paragraph alignment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

const ALIGN_ENVS: &[&str] = &["flushleft", "center", "flushright"];

/// The alignment of blocks `blocks`: the alignment environment holding exactly them changes (or,
/// to justify, goes); else one wraps them.
pub fn align(src: &str, blocks: Range<usize>, a: Align) -> Option<Fmt> {
    let env = match a {
        Align::Left => Some("flushleft"),
        Align::Center => Some("center"),
        Align::Right => Some("flushright"),
        Align::Justify => None,
    };
    // the blocks are an alignment environment's whole body, or the environment itself
    let around = alignment_env(src, blocks.clone());
    if let Some((outer, _, inner)) = around {
        // an alignment set inside it would still win
        let body = strip_alignment(&src[inner]);
        let text = match env {
            Some(e) => format!("\\begin{{{e}}}{body}\\end{{{e}}}"),
            None => body.trim().to_string(),
        };
        let select = outer.start..outer.start + text.len();
        return Some(Fmt {
            range: outer,
            text,
            select,
            packages: vec![],
        });
    }
    let e = env?;
    let text = format!(
        "\\begin{{{e}}}\n{}\n\\end{{{e}}}",
        strip_alignment(&src[blocks.clone()]).trim()
    );
    let select = blocks.start..blocks.start + text.len();
    Some(Fmt {
        range: blocks,
        text,
        select,
        packages: vec![],
    })
}

/// `text` without alignment of its own: the environments and declarations that would win over
/// one set around it.
fn strip_alignment(text: &str) -> String {
    let mut t = text.to_string();
    for env in ALIGN_ENVS {
        for tag in [format!("\\begin{{{env}}}"), format!("\\end{{{env}}}")] {
            t = t.replace(&tag, "");
        }
    }
    for decl in ["\\centering", "\\raggedright", "\\raggedleft"] {
        let mut out = String::with_capacity(t.len());
        let mut rest = t.as_str();
        while let Some(i) = rest.find(decl) {
            let after = &rest[i + decl.len()..];
            // a table column's own (`>{\raggedright\arraybackslash}p{3cm}`) or a longer name stays
            let keep =
                rest[..i].ends_with(">{") || after.starts_with(|c: char| c.is_ascii_alphabetic());
            out.push_str(&rest[..i]);
            if keep {
                out.push_str(decl);
            }
            rest = after;
        }
        out.push_str(rest);
        t = out;
    }
    // the blank lines the removed tags leave
    while t.contains("\n\n\n") {
        t = t.replace("\n\n\n", "\n\n");
    }
    t
}

/// The alignment environment `blocks` are: itself (when they begin with it) or its body: the
/// whole environment, its name, its body.
fn alignment_env(src: &str, blocks: Range<usize>) -> Option<(Range<usize>, String, Range<usize>)> {
    let t = &src[blocks.clone()];
    for env in ALIGN_ENVS {
        let (b, e) = (format!("\\begin{{{env}}}"), format!("\\end{{{env}}}"));
        if t.starts_with(&b) && t.ends_with(&e) {
            return Some((
                blocks.clone(),
                env.to_string(),
                blocks.start + b.len()..blocks.end - e.len(),
            ));
        }
        let before = src[..blocks.start].trim_end();
        let after = src[blocks.end..].trim_start();
        if before.ends_with(&b) && after.starts_with(&e) {
            let start = before.len() - b.len();
            let end = blocks.end + (src[blocks.end..].len() - after.len()) + e.len();
            return Some((start..end, env.to_string(), start + b.len()..end - e.len()));
        }
    }
    None
}

/// The current alignment of blocks `blocks`.
pub fn alignment_of(src: &str, blocks: Range<usize>) -> Align {
    match alignment_env(src, blocks).map(|(_, n, _)| n).as_deref() {
        Some("flushleft") => Align::Left,
        Some("center") => Align::Center,
        Some("flushright") => Align::Right,
        _ => Align::Justify,
    }
}

/// Paragraph styles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Style {
    Normal,
    Heading(&'static str),
    Quote,
    Title,
}

/// The heading levels the document class has, largest first.
pub fn heading_levels(src: &str) -> Vec<&'static str> {
    let class = super::command::find_cmd(src, 0..src.len(), "documentclass")
        .and_then(|c| c.arg)
        .map_or("article", |a| src[a].trim());
    let chapters = ["book", "report", "memoir", "scrbook", "scrreprt"].contains(&class);
    let mut out = vec!["part"];
    if chapters {
        out.push("chapter");
    }
    out.extend(["section", "subsection", "subsubsection", "paragraph"]);
    out
}

/// The style of block `block`.
pub fn style_of(src: &str, block: Range<usize>) -> Style {
    let t = &src[block];
    if t.starts_with("\\begin{quote}") || t.starts_with("\\begin{quotation}") {
        return Style::Quote;
    }
    if t.starts_with("\\maketitle") {
        return Style::Title;
    }
    heading_levels(src)
        .into_iter()
        .chain(["subparagraph"])
        .find(|h| {
            t.strip_prefix('\\')
                .and_then(|r| r.strip_prefix(h))
                .is_some_and(|r| r.starts_with(['{', '*', '[']))
        })
        .map_or(Style::Normal, Style::Heading)
}

/// The text of block `block` without its style: a heading's title, a quote's body, or itself; before
/// it a heading's star and short title, and after it what follows a heading in its block: its label,
/// and the paragraph that a `\paragraph` runs into. With `unalign`, an alignment around it goes too
/// (a heading or quote carries no `center` of its own).
fn bare_text(src: &str, block: Range<usize>, unalign: bool) -> [&str; 3] {
    let mut t = &src[block];
    loop {
        if let Some(title) = caret::heading_title(t, 0) {
            let head = &t[1..title.start - 1];
            let head = head.trim_start_matches(|c: char| c.is_ascii_alphabetic());
            return [head, &t[title.clone()], &t[title.end + 1..]];
        }
        let wrapped = ["quote", "quotation"]
            .into_iter()
            .chain(ALIGN_ENVS.iter().copied().filter(|_| unalign))
            .find_map(|env| {
                t.trim()
                    .strip_prefix(&format!("\\begin{{{env}}}"))
                    .and_then(|r| r.strip_suffix(&format!("\\end{{{env}}}")))
            });
        match wrapped {
            // (a quote ends it: what is inside is the text)
            Some(inner) if unalign => t = inner.trim(),
            Some(inner) => return ["", inner.trim(), ""],
            None => {
                let decl = ["\\centering", "\\raggedright", "\\raggedleft"]
                    .into_iter()
                    .filter(|_| unalign)
                    .find_map(|d| {
                        t.trim_start()
                            .strip_prefix(d)
                            .filter(|r| !r.starts_with(|c: char| c.is_ascii_alphabetic()))
                    });
                match decl {
                    Some(rest) => t = rest.trim_start(),
                    None => break,
                }
            }
        }
    }
    ["", t, ""]
}

/// Give block `block` style `style`. A title goes into the preamble (`\title{…}`) and the block
/// becomes `\maketitle` (or goes, when the document already makes its title).
pub fn set_style(src: &str, block: Range<usize>, style: Style) -> Option<Fmt> {
    let [head, title, after] = bare_text(src, block.clone(), style != Style::Normal);
    // (a word right after the heading stays apart from its title, a full stop does not)
    let joined = after.is_empty()
        || after.starts_with(|c: char| c.is_whitespace() || "%~.,;:!?)]’”…".contains(c))
        || after.starts_with("\\label");
    let text = [title, if joined { "" } else { " " }, after].concat();
    // a heading, a quote or a title holds running text: an environment (a list, a figure, a
    // table) does not go inside one
    let held = match style {
        Style::Quote => text.as_str(),
        _ => title,
    };
    if style != Style::Normal && (held.contains("\\begin{") || held.contains("\\end{")) {
        return None;
    }
    // a heading's title is one paragraph
    // (a comment ending a paragraph keeps its line break, or it would take what comes next with it)
    let one_line = |t: &str| {
        let noted = |t: &str| super::preamble::commented(t, t.len());
        let mut out = String::new();
        for p in t.split("\n\n").map(str::trim) {
            if !out.is_empty() {
                out.push(if noted(&out) { '\n' } else { ' ' });
            }
            out.push_str(p);
        }
        if noted(&out) {
            out.push('\n');
        }
        out
    };
    let new = match style {
        Style::Normal => text,
        Style::Heading(h) => format!("\\{h}{head}{{{}}}{after}", one_line(title)),
        Style::Quote => format!("\\begin{{quote}}\n{text}\n\\end{{quote}}"),
        Style::Title => return set_title(src, block, &one_line(title), after),
    };
    let select = block.start..block.start + new.len();
    Some(Fmt {
        range: block,
        text: new,
        select,
        packages: vec![],
    })
}

/// `set_style` for each of `blocks` (paragraphs selected together): each becomes the style, and
/// what is not running text (a list, a figure) stays as it is; one edit from the first block's
/// start to the last one's end. A title can be one only.
pub fn set_style_each(src: &str, blocks: &[Range<usize>], style: Style) -> Option<Fmt> {
    if style == Style::Title || blocks.len() < 2 {
        return blocks.iter().find_map(|b| set_style(src, b.clone(), style));
    }
    let (first, last) = (blocks.first()?.start, blocks.last()?.end);
    let (mut text, mut at, mut any) = (String::new(), first, false);
    for b in blocks {
        text.push_str(&src[at..b.start]);
        match set_style(src, b.clone(), style) {
            Some(f) if f.range == *b => {
                any = true;
                text.push_str(&f.text);
            }
            _ => text.push_str(&src[b.clone()]),
        }
        at = b.end;
    }
    any.then(|| Fmt {
        range: first..last,
        select: first..first + text.len(),
        text,
        packages: vec![],
    })
}

/// `\title{text}` in the preamble (replacing one there), and the block made `\maketitle`, with what
/// is `after` the title in it.
fn set_title(src: &str, block: Range<usize>, text: &str, after: &str) -> Option<Fmt> {
    let begin = super::preamble::begin_document(src)?;
    let has_make = super::preamble::find_live(&src[begin..], "\\maketitle").is_some();
    let title = format!("\\title{{{text}}}");
    // one edit from the preamble's \title (or \begin{document}) to the block's end
    let (from, old_title) = match super::preamble::find_live(&src[..begin], "\\title{") {
        Some(i) => (i, group_close(src, i + 6).map(|c| i..c + 1)?),
        None => (begin, begin..begin),
    };
    let mut text_out = String::new();
    text_out.push_str(&title);
    if old_title.is_empty() {
        text_out.push('\n');
    }
    text_out.push_str(&src[old_title.end..block.start]);
    if !has_make {
        text_out.push_str("\\maketitle");
    }
    text_out.push_str(caret::apart(&text_out, after));
    text_out.push_str(after);
    let select = from..from + text_out.len();
    let range = from..if has_make && after.is_empty() {
        // the block goes, with the blank line after it
        block.end + src[block.end..].len() - src[block.end..].trim_start().len()
    } else {
        block.end
    };
    Some(Fmt {
        range,
        text: text_out,
        select,
        packages: vec![],
    })
}

/// Where `\usepackage{name}` goes when the preamble does not load `name` yet: after its last
/// `\usepackage` and what else is on its line, else before `\begin{document}`. None when it is
/// loaded already.
pub fn add_package(src: &str, name: &str) -> Option<(usize, String)> {
    let begin = super::preamble::begin_document(src)?;
    let uses = super::preamble::uses(src);
    if uses
        .iter()
        .any(|(_, names)| names.iter().any(|n| n == name))
    {
        return None;
    }
    let last = uses.last().map(|(c, _)| {
        // (a group that opens there may go on over more lines)
        let rest = &src[c.end..begin];
        let mut lines = rest.match_indices('\n').map(|(j, _)| j);
        let whole = lines.find(|j| super::scan::depth(&rest[..*j]) <= 0);
        whole.map_or(begin, |j| c.end + j + 1)
    });
    let at = last.unwrap_or(begin);
    // (`changes` has a \comment of its own, which the comment and verbatim packages have too)
    let opts = match name {
        "changes" => "[commandnameprefix=ifneeded]",
        _ => "",
    };
    Some((at, format!("\\usepackage{opts}{{{name}}}\n")))
}

/// LuaLaTeX named for the document (`% !TEX program = lualatex` on its first line), as fontspec
/// needs, unless it names an engine already.
pub fn add_lualatex(src: &str) -> Option<(usize, String)> {
    (!src.lines().take(5).any(|l| l.contains("!TEX program")))
        .then(|| (0, "% !TEX program = lualatex\n".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::scan::uncommented;

    #[test]
    fn the_colours_of_a_paper() {
        let s = "\\definecolor{accent}{HTML}{1f77b4}\n\\begin{document}\n\\textcolor[HTML]{D62728}{a} \\textcolor{red}{b} \\textcolor[HTML]{D62728}{c} \\textcolor{accent}{d}";
        let got = colors(s);
        let got: Vec<_> = got.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(got, [("accent", "1F77B4"), ("D62728", "D62728")]);
    }

    #[test]
    fn a_style_goes_on_each_paragraph_and_not_on_what_is_not_text() {
        let src =
            "First one.\n\n\\begin{itemize}\n\\item A\n\\end{itemize}\n\n\\centering Last one.";
        let list = src.find("\\begin{itemize}").unwrap();
        let list_end = src.find("\\end{itemize}").unwrap() + "\\end{itemize}".len();
        let last = src.find("\\centering").unwrap();
        let blocks = [0..10, list..list_end, last..src.len()];
        let e = set_style_each(src, &blocks, Style::Heading("section")).unwrap();
        assert_eq!(
            e.text,
            "\\section{First one.}\n\n\\begin{itemize}\n\\item A\n\\end{itemize}\n\n\\section{Last one.}"
        );
        // a list or a figure alone is no heading
        assert!(set_style(src, list..list_end, Style::Heading("section")).is_none());
        assert!(set_style(src, list..list_end, Style::Quote).is_none());
        // but its style can be put back to normal
        assert!(set_style(src, list..list_end, Style::Normal).is_some());
    }

    #[test]
    fn a_heading_over_an_aligned_paragraph_leaves_the_alignment_behind() {
        let style = |src: &str, st| set_style(src, 0..src.len(), st).unwrap().text;
        let src = "\\begin{center}\nSome text\n\\end{center}";
        assert_eq!(
            style(src, Style::Heading("section")),
            "\\section{Some text}"
        );
        assert_eq!(style(src, Style::Normal), src, "plain keeps its alignment");
        let src = "\\begin{flushleft}\n\\section{Intro}\n\\end{flushleft}";
        assert_eq!(
            style(src, Style::Heading("subsection")),
            "\\subsection{Intro}"
        );
    }

    /// Run `f` on `src` with the selection between its `[` `]` (or the caret at `|`), as the
    /// source after, the selection marked again.
    fn run(src: &str, f: impl Fn(&str, Range<usize>, Range<usize>) -> Option<Fmt>) -> String {
        let (s, sel) = if let Some(a) = src.find('[').filter(|_| src.contains(']')) {
            let b = src.find(']').unwrap() - 1;
            (src.replacen('[', "", 1).replacen(']', "", 1), a..b)
        } else {
            let a = src.find('|').unwrap();
            (src.replacen('|', "", 1), a..a)
        };
        let e = f(&s, 0..s.len(), sel).expect("an edit");
        let mut out = s;
        out.replace_range(e.range.clone(), &e.text);
        out.insert(e.select.end, ']');
        out.insert(e.select.start, '[');
        out
    }

    #[test]
    fn a_group_beside_a_command_group_is_not_inside_it() {
        // the caret in the second group: nothing of the first one is split or copied
        let out = run("\\emph{AB }{\\large CD |EF }", |s, b, r| {
            toggle_inline(s, b, r, "textit")
        });
        assert_eq!(out.matches("AB").count(), 1, "{out}");
        assert_eq!(out.matches("EF").count(), 1, "{out}");
        let out = run("\\textbf{AB }{\\large [CD ]}", |s, b, r| {
            toggle_inline(s, b, r, "textbf")
        });
        assert_eq!(out.matches("AB").count(), 1, "{out}");
        assert_eq!(out.matches("CD").count(), 1, "{out}");
    }

    #[test]
    fn a_heading_keeps_the_line_break_after_a_comment() {
        let src = "first % note\n\nsecond";
        let e = set_style(src, 0..src.len(), Style::Heading("section")).expect("an edit");
        assert!(e.text.contains("% note\nsecond"), "{}", e.text);
    }

    #[test]
    fn bold_wraps_and_unwraps() {
        let bold = |s: &str, b, r| toggle_inline(s, b, r, "textbf");
        assert_eq!(
            run("some [plain] text", bold),
            "some \\textbf{[plain]} text"
        );
        // across paragraphs: each wrapped on its own
        assert_eq!(
            run("one [two\n\nthree] four", bold),
            "one \\textbf{[two}\n\n\\textbf{three]} four"
        );
        // inside bold: off, the bold split around it
        assert_eq!(
            run("\\textbf{ab[cd]ef}", bold),
            "\\textbf{ab}[cd]\\textbf{ef}"
        );
        assert_eq!(run("\\textbf{[abcd]}", bold), "[abcd]");
        // the caret in a word: the word
        assert_eq!(run("a wo|rd here", bold), "a \\textbf{[word]} here");
        // the caret between words: an empty group to type into
        assert_eq!(run("a | b", bold), "a \\textbf{[]} b");
        // emphasis counts as italic
        assert_eq!(
            run("\\emph{[x]}", |s, b, r| toggle_inline(s, b, r, "textit")),
            "[x]"
        );
    }

    const PAPERS: [&str; 4] = [
        r"\documentclass{article}
\usepackage{amsmath,amsthm,booktabs,multirow,graphicx,listings,tikz,siunitx,enumitem,hyperref}
\newtheorem{theorem}{Theorem}
\title{A Paper}\author{A. Writer}
\begin{document}
\maketitle
\begin{abstract}
We measure $k_{cat}$, \emph{twice}.
\end{abstract}
\tableofcontents
\section{Heat \emph{flow} and $x^2$}\label{sec:heat}
Text before, with a cost of 5\% and \verb|x{%$| in it.\footnote{A note, \emph{too}.} See \url{https://a.org/b%20c}.
\begin{equation}\label{eq:a}
  E = mc^2
\end{equation}
Text after \eqref{eq:a}, \href{https://a.org/a%20b}{the site} and more. % a note {
\[ a \text{ if } b \]
\begin{align*}
  a &= b \\[2pt]
  c &= \begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix}
\end{align*}
\noindent So $\begin{pmatrix} 1 & 2 \end{pmatrix}$ is \(y\). \\[4pt]
And {\large larger} text, {\small a small one

in two paragraphs}. % the end

\subsection*{Results}
\begin{table}[ht]
  \centering
  \caption[Short]{The \emph{rates}, all}\label{tab:r}
  \begin{tabular}{@{}lrr@{}}
    \toprule
    Name & \multicolumn{2}{c}{Rates \& more} \\
    \cmidrule(lr){2-3}
     & A & $B$ \\
    \midrule
    \multirow{2}{*}{Enzyme} & 1.5 & 2 \\ [2pt]
     & \textbf{3} & \\
    \bottomrule
  \end{tabular}
\end{table}
\begin{tabular}{lS[table-format=1.2]}
  One & {Two} \\ \hline
  a & 1.25 \\
\end{tabular}
\begin{figure}[ht]
  \centering
  \begin{tikzpicture}\draw (0,0) -- (1,1) node {A \& B};\end{tikzpicture}
  \begin{minipage}[t]{0.4\textwidth}Beside it\end{minipage}
  \includegraphics[width=2cm]{example-image}
  \caption{A picture}\label{fig:p}
\end{figure}
\begin{enumerate}[label=(\alph*)]
  \item First \cite{one}
  \item[(x)] Second
  \begin{itemize}
    \item {\bfseries Nested} one
  \end{itemize}
\end{enumerate}
\begin{theorem}[Name]\label{th} All is well. \[ x \qedhere \] \end{theorem}
\begin{proof} By Theorem~\ref{th}. \end{proof}
\begin{lstlisting}
if a & b { % {
\end{lstlisting}
\begin{center}{\Large Thanks}\end{center}
\paragraph{Last.} The end.
\begin{thebibliography}{9}
  \bibitem{one} A. Writer, \emph{A Book}, 2020.
\end{thebibliography}
\end{document}
",
        r"\documentclass[aps,prl,reprint]{revtex4-2}
\usepackage{graphicx}
\begin{document}
\title{A Letter}
\author{A. Writer}
\email{a@b.org}
\affiliation{A Place, A \& B}
\date{\today}
\begin{abstract}
Short.
\end{abstract}
\keywords{one, two}
\maketitle
\section{One}
Text, with $x$.
\begin{table}
\caption{Rates}
\begin{ruledtabular}
\begin{tabular}{lc}
A & B \\
\colrule
1 & 2
\end{tabular}
\end{ruledtabular}
\end{table}
\end{document}
",
        r"\documentclass[preprint]{elsarticle}
\begin{document}
\begin{frontmatter}
\title{An Article}
\author[a]{A. Writer}
\affiliation[a]{organization={A Place}, city={C}}
\begin{abstract}
Short.
\end{abstract}
\begin{keyword}
one \sep two
\end{keyword}
\end{frontmatter}
\section{One}
Text.
\end{document}
",
        r"\documentclass[conference]{IEEEtran}
\usepackage{algorithmic}
\begin{document}
\title{A Talk}
\author{\IEEEauthorblockN{A. Writer}\IEEEauthorblockA{A Place\\C}}
\maketitle
\begin{abstract}
Short.
\end{abstract}
\begin{IEEEkeywords}
one, two
\end{IEEEkeywords}
\section{One}
\IEEEPARstart{T}{ext} is here.
\begin{IEEEeqnarray}{rCl}
a &=& b \\
c &=& d
\end{IEEEeqnarray}
\begin{algorithmic}
\STATE $x \gets 1$
\IF{$x$} \STATE go \ENDIF
\end{algorithmic}
\end{document}
",
    ];

    type Op = fn(&str, Range<usize>, Range<usize>) -> Option<Fmt>;
    const OPS: [(&str, Op); 11] = [
        ("bold", |s, b, r| toggle_inline(s, b, r, "textbf")),
        ("italic", |s, b, r| toggle_inline(s, b, r, "textit")),
        ("underline", |s, b, r| toggle_inline(s, b, r, "underline")),
        ("uline", |s, b, r| toggle_inline(s, b, r, "uline")),
        ("sout", |s, b, r| toggle_inline(s, b, r, "sout")),
        ("size", |s, b, r| set_size(s, b, r, Size::Named("large"))),
        ("points", |s, b, r| set_size(s, b, r, Size::Pt(13.0))),
        ("colour", |s, b, r| set_color(s, b, r, "red")),
        ("sans", |s, b, r| set_font(s, b, r, &Font::Sans)),
        ("mono", |s, b, r| set_font(s, b, r, &Font::Mono)),
        ("font", |s, b, r| {
            set_font(s, b, r, &Font::Named("Latin Modern Sans".into()))
        }),
    ];

    /// `src` with all of its text formatted, the packages for it loaded.
    fn all_formatted(src: &str, op: Op) -> String {
        let body =
            src.find("\\begin{document}").unwrap() + 17..src.find("\\end{document}").unwrap();
        let body = super::super::trim(src, body);
        let e = op(src, body.clone(), body).unwrap();
        let mut out = src.to_string();
        out.replace_range(e.range, &e.text);
        for p in e.packages {
            if let Some((at, text)) = add_package(&out, p) {
                out.insert_str(at, &text);
            }
        }
        out
    }

    #[test]
    fn a_format_over_everything_goes_on_the_text_alone() {
        let bold = |s: &str| {
            let e = toggle_inline(s, 0..s.len(), 0..s.len(), "textbf").unwrap();
            let mut out = s.to_string();
            out.replace_range(e.range, &e.text);
            out
        };
        for (src, want) in [
            // formulas on their own, and what is in them
            (
                "One $a$:\n\\begin{equation}\\label{e}\n  a &= b\n\\end{equation}\n\\[ c \\] two.",
                "\\textbf{One $a$:}\n\\begin{equation}\\label{e}\n  a &= b\n\\end{equation}\n\\[ c \\] \\textbf{two.}",
            ),
            // a heading's own text, a caption's, a cell's
            (
                "\\section[A]{A \\emph{b}}\\label{s}\nText.",
                "\\section[A]{\\textbf{A \\emph{b}}}\\label{s}\n\\textbf{Text.}",
            ),
            (
                "\\begin{table}[h]\n\\centering\n\\caption{T}\\label{t}\n\\begin{tabular}{lr}\n\\toprule\na & \\multicolumn{1}{c}{b \\& c} \\\\[2pt]\n\\cmidrule(lr){1-2}\n & 5\\% \\\\\n\\bottomrule\n\\end{tabular}\n\\end{table}",
                "\\begin{table}[h]\n\\centering\n\\caption{\\textbf{T}}\\label{t}\n\\begin{tabular}{lr}\n\\toprule\n\\textbf{a} & \\multicolumn{1}{c}{\\textbf{b \\& c}} \\\\[2pt]\n\\cmidrule(lr){1-2}\n & \\textbf{5\\%} \\\\\n\\bottomrule\n\\end{tabular}\n\\end{table}",
            ),
            // an address with a percent sign, verbatim text, a comment at the end
            (
                "See \\href{a%20b}{it}, \\verb|x%| and \\url{c} now % {",
                "\\textbf{See} \\href{a%20b}{\\textbf{it}}\\textbf{,} \\verb|x%| \\textbf{and \\url{c} now} % {",
            ),
            // a group over two paragraphs keeps its size
            (
                "{\\small One\n\ntwo} {\\large three}",
                "{\\small \\textbf{One}\n\n\\textbf{two}} \\textbf{{\\large three}}",
            ),
            (
                "{\\large One} {\\small two\n\nthree}",
                "\\textbf{{\\large One}} {\\small \\textbf{two}\n\n\\textbf{three}}",
            ),
            // and what is beside it is not left out
            (
                "\\emph{One} {\\small two\n\nthree}",
                "\\textbf{\\emph{One}} {\\small \\textbf{two}\n\n\\textbf{three}}",
            ),
        ] {
            assert_eq!(bold(src), want);
        }
        // part of a cell to part of the next row's
        let bold = |s: &str, b, r| toggle_inline(s, b, r, "textbf");
        assert_eq!(
            run("a on[e & b \\\\ \\hline\nc & d] e", bold),
            "a on\\textbf{[e} & \\textbf{b} \\\\ \\hline\n\\textbf{c} & \\textbf{d]} e"
        );
        // nothing but a formula
        let src = "\\[ a \\]";
        assert_eq!(bold(src, 0..src.len(), 0..src.len()), None);
    }

    #[test]
    fn a_second_press_takes_a_format_off_every_paragraph() {
        let bold = |s: &str, b, r| toggle_inline(s, b, r, "textbf");
        let it = |s: &str, b, r| toggle_inline(s, b, r, "textit");
        let on = "one \\textbf{[two}\n\n\\textbf{three]} four";
        assert_eq!(run(on, bold), "one [two\n\nthree] four");
        // selected from outside, or only a part of the first and the last
        let on = "[\\textbf{one}\n\n\\section{\\textbf{two}}\\label{a}\n$$ x $$\n\\textbf{three}]";
        assert_eq!(
            run(on, bold),
            "[one\n\n\\section{two}\\label{a}\n$$ x $$\nthree]"
        );
        assert_eq!(
            run(
                "\\textbf{one t[wo}\n\n\\textbf{three}\n\n\\textbf{fo]ur}",
                bold
            ),
            "\\textbf{one t}[wo\n\nthree\n\nfo]\\textbf{ur}"
        );
        // one paragraph is not bold yet: all of them are made so
        assert_eq!(
            run("[\\textbf{one}\n\ntwo]", bold),
            "\\textbf{[\\textbf{one}}\n\n\\textbf{two]}"
        );
        // bold in bold goes as well, and other formats stay
        assert_eq!(
            run("\\textbf{[a \\textbf{b} \\emph{c}]}", bold),
            "[a b \\emph{c}]"
        );
        assert_eq!(
            run("[\\emph{\\textbf{a}}\n\nb]", it)
                .matches("emph")
                .count(),
            1
        );
        assert_eq!(
            run("[\\emph{a}\n\n\\textit{b \\emph{c}}]", it),
            "[a\n\nb \\emph{c}]"
        );
        // a group that is only begun before the selection
        assert_eq!(
            run("\\textbf{a \\emph{b [c} d]}", bold),
            "\\textbf{a} \\emph{\\textbf{b }[c} d]"
        );
        // a comment's or a listing's is not a format
        let src = "% \\textbf{a}\n[\\textbf{b}\n\n\\verb|\\textbf{c}|]";
        assert_eq!(run(src, bold), "% \\textbf{a}\n[b\n\n\\verb|\\textbf{c}|]");
    }

    /// Pressed again, over what it left selected or over everything, a format leaves each paper as
    /// it was.
    #[test]
    fn a_format_put_on_a_paper_and_taken_off_changes_nothing() {
        for src in PAPERS {
            for cmd in ["textbf", "textit", "underline", "uline", "sout"] {
                // (with none of it before)
                let own = ["\\textbf{", "\\emph{"];
                let src = own
                    .iter()
                    .fold(src.to_string(), |s, c| s.replace(c, "\\textsf{"));
                let begin = src.find("\\begin{document}").unwrap() + 17;
                let end = src.find("\\end{document}").unwrap();
                let body = super::super::trim(&src, begin..end);
                let on = toggle_inline(&src, body.clone(), body.clone(), cmd).unwrap();
                let mut out = src.clone();
                out.replace_range(on.range, &on.text);
                let all = body.start..body.end + out.len() - src.len();
                for sel in [on.select, all.clone()] {
                    let off = toggle_inline(&out, all.clone(), sel, cmd).unwrap();
                    let mut back = out.clone();
                    back.replace_range(off.range, &off.text);
                    assert_eq!(back, src, "{cmd}");
                }
            }
        }
    }

    /// Every paper compiles with all of its text formatted:
    /// `cargo test all_formatted_compiles -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn all_formatted_compiles() {
        let only = std::env::var("RTD_ONLY").unwrap_or_default();
        let dir = std::env::temp_dir().join(format!("rtd-formatted-{}", std::process::id()));
        let compile = |n: usize, name: &str, src: &str| {
            let dir = dir.join(format!("{n}-{name}"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("m.tex"), src).unwrap();
            let out = std::process::Command::new("lualatex")
                .args(["-interaction=nonstopmode", "-halt-on-error", "m.tex"])
                .current_dir(&dir)
                .env("PATH", crate::engine::tex_path())
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&out.stdout).to_string();
            let lines = log.lines().skip_while(|l| !l.starts_with('!')).take(8);
            let error = lines.collect::<Vec<_>>().join("\n");
            (!out.status.success() || !error.is_empty()).then(|| format!("{n} {name}: {error}"))
        };
        let (compile, only) = (&compile, only.as_str());
        let failed: Vec<String> = std::thread::scope(|scope| {
            let runs = PAPERS.iter().enumerate().map(|(n, src)| {
                scope.spawn(move || {
                    // (IEEEtran's abstract takes the braces off a group it begins with)
                    let ops = OPS
                        .iter()
                        .filter(|(name, _)| n != 3 || !["points", "font"].contains(name));
                    let formatted = ops.map(|(name, op)| (*name, all_formatted(src, *op)));
                    [("plain", src.to_string())]
                        .into_iter()
                        .chain(formatted)
                        .filter(|(name, _)| name.contains(only))
                        .filter_map(|(name, src)| compile(n, name, &src))
                        .collect::<Vec<_>>()
                })
            });
            let runs: Vec<_> = runs.collect();
            runs.into_iter().flat_map(|r| r.join().unwrap()).collect()
        });
        assert!(failed.is_empty(), "{}", failed.join("\n\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrapping_never_breaks_a_group_or_an_item() {
        let it = |s: &str, b, r| toggle_inline(s, b, r, "textit");
        // a group from outside: its end stays out of the new one
        assert_eq!(
            run("\\textbf{a[b} c]d", it),
            "\\textbf{a\\textit{[b}} \\textit{c]}d"
        );
        assert_eq!(
            run(
                "\\begin{itemize}\n  \\item [one\n  \\item two]\n\\end{itemize}",
                it
            ),
            "\\begin{itemize}\n  \\item \\textit{[one}\n  \\item \\textit{two]}\n\\end{itemize}"
        );
    }

    #[test]
    fn numbers_made_bullets_leave_their_label() {
        let src = "\\begin{enumerate}[label=(\\alph*), nosep]\n  \\item one\n\\end{enumerate}";
        let at = src.find("one").unwrap();
        let fmt = toggle_list(src, 0..src.len(), at, "itemize").unwrap();
        assert_eq!(fmt.range, 0..src.len());
        assert_eq!(
            fmt.text,
            "\\begin{itemize}[nosep]\n  \\item one\n\\end{itemize}"
        );
    }

    #[test]
    fn sizes_and_colours_rewrite_rather_than_nest() {
        let large = |s: &str, b, r| set_size(s, b, r, Size::Named("large"));
        assert_eq!(run("a [big] b", large), "a {\\large [big]} b");
        assert_eq!(
            run("a {\\large [big]} b", |s, b, r| set_size(
                s,
                b,
                r,
                Size::Named("Huge")
            )),
            "a {\\Huge [big]} b"
        );
        assert_eq!(
            run("a [big] b", |s, b, r| set_size(s, b, r, Size::Pt(13.0))),
            "a {\\fontsize{13}{15.6}\\selectfont [big]} b"
        );
        assert_eq!(size_at("x {\\large ab} y", 0..15, 10), Size::Named("large"));
        assert_eq!(
            run("{\\large [big]}", |s, b, r| step_size(s, b, r, 1)),
            "{\\Large [big]}"
        );
        // in points, from the points there are; the outer size is not this text's
        for (now, bigger, smaller) in [
            ("36}{43.2", "40}{48", "28}{33.6"),
            ("13pt}{15pt", "14}{16.8", "12}{14.4"),
            ("8}{9.6", "9}{10.8", "7}{8.4"),
            ("48}{57.6", "50}{60", "40}{48"),
        ] {
            let of = |s: &str| format!("{{\\large a {{\\fontsize{{{s}}}\\selectfont [big]}}}}");
            assert_eq!(run(&of(now), |s, b, r| step_size(s, b, r, 1)), of(bigger));
            assert_eq!(run(&of(now), |s, b, r| step_size(s, b, r, -1)), of(smaller));
        }
        let points = "a {\\fontsize{36}{43.2}\\selectfont big}";
        assert_eq!(size_at(points, 0..points.len(), 35), Size::Pt(36.0));
        let red = |s: &str, b, r| set_color(s, b, r, "red");
        assert_eq!(run("a [hot] b", red), "a \\textcolor{red}{[hot]} b");
        // between words: a group to type into; in it, another colour changes it
        assert_eq!(run("a | b", red), "a \\textcolor{red}{[]} b");
        assert_eq!(
            run("a \\textcolor{red}{|} b", |s, b, r| set_color(
                s, b, r, "blue"
            )),
            "a \\textcolor{blue}{[]} b"
        );
        assert_eq!(
            run("a \\textcolor{red}{[hot]} b", |s, b, r| set_color(
                s, b, r, "1f77b4"
            )),
            "a \\textcolor[HTML]{1F77B4}{[hot]} b"
        );
        assert_eq!(
            set_color("a b", 0..3, 0..1, "red").unwrap().packages,
            vec!["xcolor"]
        );
        // a family replaces a family
        assert_eq!(
            run("\\textsf{[code]}", |s, b, r| set_font(s, b, r, &Font::Mono)),
            "\\texttt{[code]}"
        );
        let named = set_font("a word b", 0..8, 2..6, &Font::Named("Avenir".into())).unwrap();
        assert_eq!(named.text, "{\\fontspec{Avenir} word}");
        assert_eq!(named.packages, vec!["fontspec"]);
    }

    #[test]
    fn a_comment_at_the_end_of_a_sized_group_keeps_its_line_end() {
        let huge = run("{\\large [AB] % c\n}", |s, b, r| {
            set_size(s, b, r, Size::Named("Huge"))
        });
        assert_eq!(huge.replace(['[', ']'], ""), "{\\Huge AB % c\n}");
    }

    #[test]
    fn each_format_brings_its_package() {
        for (cmd, package) in [
            ("sout", Some("ulem")),
            ("added", Some("changes")),
            ("deleted", Some("changes")),
            ("textbf", None),
        ] {
            let e = toggle_inline("a word", 0..6, 2..6, cmd).unwrap();
            assert_eq!(e.packages, Vec::from_iter(package), "{cmd}");
        }
    }

    #[test]
    fn a_list_taken_off_keeps_the_list_in_it() {
        let src = "\\begin{itemize}\n  \\item one\n  \\begin{itemize}\n    \\item two\n  \\end{itemize}\n  \\item three\n\\end{itemize}";
        let off = toggle_list(src, 0..src.len(), src.find("one").unwrap(), "itemize").unwrap();
        assert_eq!(
            off.text,
            "one\n  \\begin{itemize}\n    \\item two\n  \\end{itemize}\n\nthree"
        );
    }

    #[test]
    fn lists_toggle() {
        let src = "First para.\n\nSecond para.";
        let e = toggle_list(src, 0..src.len(), 3, "itemize").unwrap();
        assert_eq!(
            e.text,
            "\\begin{itemize}\n  \\item First para.\n  \\item Second para.\n\\end{itemize}"
        );
        let list = e.text;
        let mid = list.find("Second").unwrap();
        let back = toggle_list(&list, 0..list.len(), mid, "itemize").unwrap();
        assert_eq!(back.text, "First para.\n\nSecond para.");
        let num = toggle_list(&list, 0..list.len(), mid, "enumerate").unwrap();
        assert!(
            num.text.starts_with("\\begin{enumerate}") && num.text.ends_with("\\end{enumerate}")
        );
    }

    #[test]
    fn alignment_wraps_changes_and_removes() {
        let src = "Some text.";
        let c = align(src, 0..src.len(), Align::Center).unwrap();
        assert_eq!(c.text, "\\begin{center}\nSome text.\n\\end{center}");
        let centred = format!("x\n\n{}\n\ny", c.text);
        let body = centred.find("Some").unwrap();
        let blk = body..body + "Some text.".len();
        assert_eq!(alignment_of(&centred, blk.clone()), Align::Center);
        let r = align(&centred, blk.clone(), Align::Right).unwrap();
        assert_eq!(r.text, "\\begin{flushright}\nSome text.\n\\end{flushright}");
        let j = align(&centred, blk, Align::Justify).unwrap();
        assert_eq!(j.text, "Some text.");
    }

    #[test]
    fn alignment_over_text_that_has_its_own_replaces_it() {
        let src = "One.\n\n\\begin{center}\nTwo.\n\\end{center}\n\nThree. \\centering";
        let r = align(src, 0..src.len(), Align::Right).unwrap();
        assert_eq!(
            r.text,
            "\\begin{flushright}\nOne.\n\nTwo.\n\nThree.\n\\end{flushright}"
        );
        assert!(!r.text.contains("center") && !r.text.contains("centering"));
    }

    #[test]
    fn alignment_leaves_a_table_columns_own_alignment() {
        let src =
            "One.\n\n\\begin{tabular}{>{\\raggedright\\arraybackslash}p{3cm}}\nA\n\\end{tabular}";
        let r = align(src, 0..src.len(), Align::Right).unwrap();
        assert!(
            r.text.contains(">{\\raggedright\\arraybackslash}p{3cm}"),
            "{}",
            r.text
        );
    }

    #[test]
    fn a_family_over_text_that_has_one_replaces_it() {
        let src = "Plain \\textsf{sans \\emph{in {braces}}} and \\texttt{mono} end";
        let f = set_font(src, 0..src.len(), 0..src.len(), &Font::Serif).unwrap();
        assert_eq!(
            f.text,
            "\\textrm{Plain sans \\emph{in {braces}} and mono end}"
        );
    }

    #[test]
    fn styles() {
        let src = "\\documentclass{article}\n\\begin{document}\nIntro text\n\\end{document}";
        let b = src.find("Intro").unwrap()..src.find("text").unwrap() + 4;
        let h = set_style(src, b.clone(), Style::Heading("section")).unwrap();
        assert_eq!(h.text, "\\section{Intro text}");
        let mut s = src.to_string();
        s.replace_range(h.range.clone(), &h.text);
        let hb = s.find("\\section").unwrap()..s.find("\\end{document}").unwrap() - 1;
        assert_eq!(style_of(&s, hb.clone()), Style::Heading("section"));
        assert_eq!(
            set_style(&s, hb.clone(), Style::Normal).unwrap().text,
            "Intro text"
        );
        assert_eq!(
            set_style(&s, hb, Style::Heading("subsection"))
                .unwrap()
                .text,
            "\\subsection{Intro text}"
        );
        assert!(!heading_levels(src).contains(&"chapter"));
        assert!(heading_levels("\\documentclass[12pt]{report}").contains(&"chapter"));
        // a title goes to the preamble; the block becomes \maketitle
        let t = set_style(src, b, Style::Title).unwrap();
        let mut out = src.to_string();
        out.replace_range(t.range.clone(), &t.text);
        assert_eq!(
            out,
            "\\documentclass{article}\n\\title{Intro text}\n\\begin{document}\n\\maketitle\n\\end{document}"
        );
    }

    #[test]
    fn a_title_for_a_paper_that_makes_one_changes_it() {
        let src = "\\documentclass{article}\n\\title{Old}\n\\begin{document}\n\\maketitle\n\nNew name\n\nText.\n\\end{document}";
        let b = src.find("New name").unwrap();
        let t = set_style(src, b..b + 8, Style::Title).unwrap();
        let mut out = src.to_string();
        out.replace_range(t.range, &t.text);
        assert_eq!(
            out,
            "\\documentclass{article}\n\\title{New name}\n\\begin{document}\n\\maketitle\n\nText.\n\\end{document}"
        );
    }

    #[test]
    fn packages_are_added_once() {
        let src = "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\usepackage{amsmath,xcolor}\n\\begin{document}\nx\n\\end{document}";
        assert_eq!(add_package(src, "xcolor"), None);
        let (at, text) = add_package(src, "graphicx").unwrap();
        assert_eq!(
            &src[..at],
            "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\usepackage{amsmath,xcolor}\n"
        );
        assert_eq!(text, "\\usepackage{graphicx}\n");
        assert!(add_lualatex(src).is_some());
        assert!(add_lualatex("% !TEX program = xelatex\nx").is_none());
    }
    #[test]
    fn changes_is_loaded_so_that_comment_and_verbatim_can_be_too() {
        let src = "\\documentclass{article}\n\\usepackage{comment}\n\\begin{document}\nx\n\\end{document}";
        let (at, text) = add_package(src, "changes").unwrap();
        assert_eq!(text, "\\usepackage[commandnameprefix=ifneeded]{changes}\n");
        let mut s = src.to_string();
        s.insert_str(at, &text);
        assert_eq!(add_package(&s, "changes"), None);
    }

    #[test]
    fn a_package_or_title_in_a_comment_is_not_there() {
        // % \usepackage{xcolor} loads nothing: xcolor is added, after the live line
        let src = "\\documentclass{article}\n% \\usepackage{xcolor}\n\\usepackage{amsmath}\n\\begin{document}\nx\n\\end{document}";
        let (at, text) = add_package(src, "xcolor").unwrap();
        assert_eq!(
            &src[..at],
            "\\documentclass{article}\n% \\usepackage{xcolor}\n\\usepackage{amsmath}\n"
        );
        assert_eq!(text, "\\usepackage{xcolor}\n");
        assert_eq!(add_package(src, "amsmath"), None);
        // a title toggled off above the real one: the real one is replaced, the note stays
        let src = "\\documentclass{article}\n%\\title{Old}\n\\title{Live}\n\\begin{document}\n% \\maketitle\nNew name\n\\end{document}";
        let b = src.find("New name").unwrap();
        let t = set_style(src, b..b + 8, Style::Title).unwrap();
        let mut out = src.to_string();
        out.replace_range(t.range.clone(), &t.text);
        assert_eq!(
            out,
            "\\documentclass{article}\n%\\title{Old}\n\\title{New name}\n\\begin{document}\n% \\maketitle\n\\maketitle\n\\end{document}"
        );
    }

    #[test]
    fn the_font_and_colour_at_the_caret() {
        let s = "a {\\fontspec{Avenir Next} b \\textcolor[HTML]{1A2B3C}{c \\textcolor{red}{d}}}";
        let at = |w: &str| s.find(w).unwrap();
        let fc = |w| font_and_color_at(s, 0..s.len(), at(w));
        assert_eq!(fc("a "), (None, None));
        assert_eq!(fc("b "), (Some("Avenir Next".into()), None));
        assert_eq!(
            fc("c "),
            (Some("Avenir Next".into()), Some("1A2B3C".into()))
        );
        assert_eq!(fc("d}}"), (Some("Avenir Next".into()), Some("red".into())));
    }

    #[test]
    fn automatic_takes_the_colour_off() {
        let s = "a \\textcolor{red}{word} b";
        let at = s.find("word").unwrap();
        let f = set_color(s, 0..s.len(), at..at + 4, "").unwrap();
        let mut t = s.to_string();
        t.replace_range(f.range.clone(), &f.text);
        assert_eq!(t, "a word b");
        assert_eq!(set_color("plain", 0..5, 0..5, ""), None);
    }

    /// A heading's block as rtex gives it: its whole line, and the paragraph after a run-in one.
    #[test]
    fn a_heading_keeps_its_label_and_its_run_in_text() {
        let sub = Style::Heading("subsection");
        let text = "We ran it twice on each machine\nand kept the faster time.";
        let run_in = &format!("\\paragraph{{Setup.}} {text}");
        for (src, style, want) in [
            ("\\section{Intro}", sub, "\\subsection{Intro}"),
            ("\\section[In]{Intro}", Style::Normal, "Intro"),
            (
                "\\section{Intro}\\label{sec:intro}",
                sub,
                "\\subsection{Intro}\\label{sec:intro}",
            ),
            (
                "\\section{Intro}\\label{sec:intro}",
                Style::Normal,
                "Intro\\label{sec:intro}",
            ),
            ("\\section[In]{Intro}", sub, "\\subsection[In]{Intro}"),
            (run_in, sub, &format!("\\subsection{{Setup.}} {text}")),
            (run_in, Style::Normal, &format!("Setup. {text}")),
            (
                run_in,
                Style::Quote,
                &format!("\\begin{{quote}}\nSetup. {text}\n\\end{{quote}}"),
            ),
        ] {
            let new = set_style(src, 0..src.len(), style).unwrap();
            assert_eq!(new.text, want, "{src} as {style:?}");
        }
        // (the paper's title, or no change)
        let src = format!("\\begin{{document}}\n{run_in}\n\\end{{document}}");
        let at = src.find(run_in).unwrap();
        let title = set_style(&src, at..at + run_in.len(), Style::Title);
        assert!(title.is_none_or(|t| t.text.contains(text)));
    }

    #[test]
    fn a_heading_made_text_has_no_space_before_a_sign() {
        for (after, want) in [
            (". We ran it.", "Setup. We ran it."),
            (": we ran it.", "Setup: we ran it."),
            ("We ran it.", "Setup We ran it."),
            ("(we ran it)", "Setup (we ran it)"),
        ] {
            let src = format!("\\paragraph{{Setup}}{after}");
            let f = set_style(&src, 0..src.len(), Style::Normal).unwrap();
            assert_eq!(f.text, want);
        }
    }

    #[test]
    fn a_title_made_of_a_run_in_heading_leaves_its_paragraph() {
        for (makes, want) in [
            ("", "\\maketitle We ran it."),
            ("\\maketitle\n\n", "We ran it."),
        ] {
            let src = format!(
                "\\begin{{document}}\n{makes}\\paragraph{{Setup.}}We ran it.\n\nMore.\n\\end{{document}}"
            );
            let (at, to) = (src.find("\\para").unwrap(), src.find("\n\nMore").unwrap());
            let mut out = src.clone();
            let title = set_style(&src, at..to, Style::Title).unwrap();
            out.replace_range(title.range, &title.text);
            assert_eq!(
                out,
                format!(
                    "\\title{{Setup.}}\n\\begin{{document}}\n{makes}{want}\n\nMore.\n\\end{{document}}"
                )
            );
        }
    }

    #[test]
    fn a_format_taken_off_beside_a_command_leaves_its_name() {
        for cmd in ["textbf", "textit", "uline", "sout", "added", "keyterm"] {
            let off = |marked: &str| {
                let marked = marked.replace("CMD", cmd);
                run(&marked, |s, b, r| toggle_inline(s, b, r, cmd)).replace(['[', ']'], "")
            };
            for (marked, want) in [
                ("\\item\\CMD{[heat]}", "\\item heat"),
                ("\\LaTeX\\CMD{[s]}", "\\LaTeX s"),
                ("\\CMD{[\\LaTeX]}s", "\\LaTeX s"),
                ("\\CMD{[\\LaTeX]} is", "\\LaTeX{} is"),
                ("\\LaTeX\\CMD{\\LARGE [s]}", "\\LaTeX\\LARGE s"),
                ("a\\CMD{[b]}c", "abc"),
                ("[\\CMD{\\LaTeX}\\CMD{s}]", "\\LaTeX s"),
            ] {
                assert_eq!(off(marked), want, "{marked} with {cmd}");
            }
        }
        // (nor does a colour, or a family in another)
        let marked = "\\LaTeX\\textcolor{red}{[s]}";
        assert_eq!(run(marked, |s, b, r| set_color(s, b, r, "")), "\\LaTeX [s]");
        assert_eq!(
            unwrap_commands("\\LaTeX\\textsf{s}", &["textsf"]),
            "\\LaTeX s"
        );
    }

    #[test]
    fn a_heading_closes_outside_a_comment() {
        for (style, want) in [
            (
                Style::Heading("section"),
                "\\begin{document}\\section{Results}\\end{document}",
            ),
            (
                Style::Title,
                "\\title{Results}\\begin{document}\\maketitle\\end{document}",
            ),
        ] {
            for text in ["Results", "Results % check"] {
                let mut out = format!("\\begin{{document}}\n{text}\n\\end{{document}}");
                let at = out.find(text).unwrap();
                let e = set_style(&out, at..at + text.len(), style).unwrap();
                out.replace_range(e.range, &e.text);
                let read: String = uncommented(&out).split_whitespace().collect();
                assert_eq!(read, want, "{out}");
                assert_eq!(out.contains("% check"), text.contains("% check"), "{out}");
            }
        }
    }

    #[test]
    fn a_commented_item_stays_out() {
        for note in ["% Old", "% \\item Old"] {
            let src =
                format!("\\begin{{itemize}}\n\\item One\n{note}\n\\item Two\n\\end{{itemize}}");
            let at = src.find("One").unwrap();
            let off = toggle_list(&src, 0..src.len(), at, "itemize").unwrap();
            assert_eq!(off.text, format!("One\n{note}\n\nTwo"));
        }
    }

    #[test]
    fn a_package_is_not_added_inside_another_commands_group() {
        let setup = "\\hypersetup{\n  colorlinks=true,\n}\n";
        for between in ["\n", ""] {
            let mut src =
                format!("\\usepackage{{hyperref}}{between}{setup}\\begin{{document}}\nx\n");
            let (at, text) = add_package(&src, "xcolor").unwrap();
            src.insert_str(at, &text);
            assert!(src.contains(setup), "{src}");
        }
    }

    #[test]
    fn bullets_keep_a_quote_whole() {
        for quote in [
            "\\begin{quote}\nOne.\n\\end{quote}",
            "\\begin{quote}\nOne.\n\nTwo.\n\\end{quote}",
        ] {
            let src = format!("First.\n\n{quote}\n\nLast.");
            let list = toggle_list(&src, 0..src.len(), 0, "itemize").unwrap();
            assert_eq!(
                list.text,
                format!(
                    "\\begin{{itemize}}\n  \\item First.\n  \\item {quote}\n  \\item Last.\n\\end{{itemize}}"
                )
            );
        }
    }
}
