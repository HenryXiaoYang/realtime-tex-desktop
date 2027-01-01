// Rich text pasted from another app (a web page, Word, Pages) as TeX: the basics carry over —
// bold, italic, underline, links, headings, paragraphs, line breaks, lists, code, super- and
// subscripts, and the inline styles editors write them with — and everything else becomes
// plain text. No HTML library: the clipboard's HTML is small and only these tags matter.
use super::caret::apart;
use super::scan::escape;

/// An open tag.
struct Tag {
    name: String,
    /// What ends its block in the TeX, when it is one.
    close: Option<&'static str>,
    /// What begins each command its text is in.
    formats: Vec<String>,
}

/// Text in commands that each take one paragraph only: they begin where there is text, and where a
/// block begins or ends within them they end, and begin again after it.
#[derive(Default)]
struct Out {
    tex: String,
    /// How many of the open formats, from the outermost, have begun.
    begun: usize,
}

impl Out {
    /// The formats begun end, but for the first `keep`.
    fn end_formats(&mut self, keep: usize) {
        let ends = self.begun.saturating_sub(keep);
        self.tex.push_str(&"}".repeat(ends));
        self.begun -= ends;
    }

    /// The edge of a block.
    fn edge(&mut self, tex: &str) {
        self.end_formats(0);
        self.tex.push_str(tex);
    }

    fn text(&mut self, tex: &str, open: &[Tag]) {
        if !tex.trim().is_empty() {
            let formats: Vec<_> = open.iter().flat_map(|t| &t.formats).collect();
            for f in &formats[self.begun..] {
                self.tex.push_str(f);
            }
            self.begun = formats.len();
            // (`\\` and `\item` take a `[` for theirs)
            self.tex.push_str(apart(&self.tex, tex));
        }
        self.tex.push_str(tex);
    }

    /// A line break, where there is a line to end.
    fn line_break(&mut self) {
        let text = self.tex.trim_end();
        let starts =
            text.is_empty() || self.tex[text.len()..].contains("\n\n") || text.ends_with("\\item");
        if !starts {
            self.tex.push_str("\\\\\n");
        }
    }
}

/// `html` as TeX, with the packages it needs (hyperref for links).
pub fn html_to_tex(html: &str) -> (String, Vec<&'static str>) {
    let mut out = Out::default();
    let mut packages = vec![];
    let mut open: Vec<Tag> = vec![];
    let mut pre = false;
    let mut i = 0;
    let b = html.as_bytes();
    while i < html.len() {
        if html[i..].starts_with("<!--") {
            i = html[i..].find("-->").map_or(html.len(), |j| i + j + 3);
            continue;
        }
        if b[i] == b'<' {
            let Some(end) = html[i..].find('>').map(|j| i + j) else {
                break;
            };
            let tag = &html[i + 1..end];
            i = end + 1;
            let closing = tag.starts_with('/');
            let tag = tag.trim_start_matches('/').trim_end_matches('/');
            let (name, attrs) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
            let name = name.to_ascii_lowercase();
            // preformatted text is shown as it is: a tag in it is not markup (`<pre><code>`), but
            // a line break, and `</pre>` ends it
            if pre && !(closing && name == "pre") {
                if name == "br" && !closing {
                    out.tex.push('\n');
                }
                continue;
            }
            // what these hold is not text
            if !closing && ["style", "script", "head", "title", "xml"].contains(&name.as_str()) {
                let close = format!("</{name}");
                i = html[i..]
                    .to_ascii_lowercase()
                    .find(&close)
                    .map_or(html.len(), |j| {
                        let k = i + j;
                        html[k..].find('>').map_or(html.len(), |e| k + e + 1)
                    });
                continue;
            }
            if closing {
                if let Some(k) = open.iter().rposition(|t| t.name == name) {
                    close_tags(&mut out, &mut open, k);
                    pre &= name != "pre";
                }
                continue;
            }
            let style = attr(attrs, "style")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let has = |k: &str, vs: &[&str]| {
                style.split(';').any(|d| {
                    d.split_once(':').is_some_and(|(p, v)| {
                        p.trim() == k && vs.iter().any(|x| v.trim().starts_with(x))
                    })
                })
            };
            // what a heading is in takes one paragraph: a block in it is none of its own
            let in_heading = open.iter().any(|t| t.close == Some(HEADING_END));
            let mut formats: Vec<String> = vec![];
            let mut block = None;
            let mut format = |f: &str| formats.push(f.into());
            match name.as_str() {
                // (Google Docs has all that it copies in a `<b>` of normal weight)
                "b" | "strong" if has("font-weight", LIGHT) => {}
                "b" | "strong" => format("\\textbf{"),
                "i" | "em" | "cite" if has("font-style", &["normal"]) => {}
                "i" | "em" | "cite" => format("\\textit{"),
                "u" | "ins" => format("\\underline{"),
                "code" | "tt" | "kbd" | "samp" => format("\\texttt{"),
                // (verbatim cannot stand in another command's argument: there, plain monospace)
                "pre" if in_heading || open.iter().any(|t| !t.formats.is_empty()) => {
                    format("\\texttt{")
                }
                "pre" => {
                    pre = true;
                    block = Some(("\n\n\\begin{verbatim}\n", "\n\\end{verbatim}\n\n"));
                }
                "sup" => format("\\textsuperscript{"),
                "sub" => format("\\textsubscript{"),
                "a" => {
                    if let Some(h) = attr(attrs, "href").filter(|h| !h.starts_with('#')) {
                        if !packages.contains(&"hyperref") {
                            packages.push("hyperref");
                        }
                        let h = h.replace('%', "\\%").replace('#', "\\#");
                        format(&format!("\\href{{{h}}}{{"));
                    }
                }
                "h1" => block = Some(("\n\n\\section{", HEADING_END)),
                "h2" => block = Some(("\n\n\\subsection{", HEADING_END)),
                "h3" => block = Some(("\n\n\\subsubsection{", HEADING_END)),
                "h4" | "h5" | "h6" => block = Some(("\n\n\\paragraph{", HEADING_END)),
                "p" | "div" | "blockquote" | "tr" => block = Some(("\n\n", "\n\n")),
                "ul" => block = Some(("\n\n\\begin{itemize}", "\n\\end{itemize}\n\n")),
                "ol" => block = Some(("\n\n\\begin{enumerate}", "\n\\end{enumerate}\n\n")),
                "li" => block = Some(("\n  \\item ", "")),
                "td" | "th" => out.tex.push(' '),
                "br" => {
                    out.line_break();
                    continue;
                }
                _ => {}
            };
            // bold, italic and underline written as styles (Word, Google Docs, browsers)
            if !matches!(
                name.as_str(),
                "b" | "strong" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
            ) && has("font-weight", &["bold", "600", "700", "800", "900"])
            {
                format("\\textbf{");
            }
            if !matches!(name.as_str(), "i" | "em") && has("font-style", &["italic"]) {
                format("\\textit{");
            }
            if name != "u" && has("text-decoration", &["underline"]) {
                format("\\underline{");
            }
            if in_heading && block.is_some() {
                block = Some((" ", " "));
            }
            if let Some((begin, _)) = block {
                out.edge(begin);
            }
            // (void elements close at once, with no text)
            if !["img", "hr", "meta", "link", "input", "col", "wbr"].contains(&name.as_str()) {
                let close = block.map(|b| b.1);
                open.push(Tag {
                    name,
                    close,
                    formats,
                });
            }
            continue;
        }
        // text up to the next tag
        let next = html[i..].find('<').map_or(html.len(), |j| i + j);
        let text = decode(&html[i..next]);
        if pre {
            // (the one line verbatim cannot hold)
            out.tex
                .push_str(&text.replace("\\end{verbatim}", "\\end{verbatim }"));
        } else {
            let squashed: String = text
                .split(|c: char| c.is_whitespace() && c != '\u{a0}')
                .collect::<Vec<_>>()
                .join(" ");
            out.text(&escape(&squashed), &open);
        }
        i = next;
    }
    close_tags(&mut out, &mut open, 0);
    (tidy(&out.tex), packages)
}

const HEADING_END: &str = "}\n\n";

/// Weights that are not bold.
const LIGHT: &[&str] = &["normal", "lighter", "1", "2", "3", "4", "5"];

/// The tags from the `from`th on closed.
fn close_tags(out: &mut Out, open: &mut Vec<Tag>, from: usize) {
    while open.len() > from
        && let Some(tag) = open.pop()
    {
        out.end_formats(open.iter().map(|t| t.formats.len()).sum());
        if let Some(close) = tag.close {
            out.edge(close);
        }
    }
}

/// The value of attribute `name` in a tag's attributes.
fn attr(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name).map(|i| i + from) {
        let before_ok = i == 0 || !lower.as_bytes()[i - 1].is_ascii_alphanumeric();
        let rest = attrs[i + name.len()..].trim_start();
        if before_ok && let Some(v) = rest.strip_prefix('=') {
            let v = v.trim_start();
            let (q, body) = match v.chars().next() {
                Some(q @ ('"' | '\'')) => (Some(q), &v[1..]),
                _ => (None, v),
            };
            let end = match q {
                Some(q) => body.find(q).unwrap_or(body.len()),
                None => body.find(char::is_whitespace).unwrap_or(body.len()),
            };
            return Some(decode(&body[..end]));
        }
        from = i + name.len();
    }
    None
}

/// HTML entities decoded.
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(semi) = tail.find(';').filter(|&j| j <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..semi];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "ndash" => Some('–'),
            "mdash" => Some('—'),
            "lsquo" => Some('‘'),
            "rsquo" => Some('’'),
            "ldquo" => Some('“'),
            "rdquo" => Some('”'),
            "hellip" => Some('…'),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &tail[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Blank lines at most one in a row, no spaces at line ends.
fn tidy(tex: &str) -> String {
    let lines: Vec<&str> = tex.lines().map(str::trim_end).collect();
    let mut out = String::new();
    let mut blank = 0;
    for l in lines {
        if l.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(l.trim_start_matches(' '));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::html_to_tex;

    fn tex(html: &str) -> String {
        html_to_tex(html).0
    }

    #[test]
    fn inline_formatting_carries_over() {
        assert_eq!(
            tex("Some <b>bold</b> and <em>italic</em> text"),
            "Some \\textbf{bold} and \\textit{italic} text"
        );
        assert_eq!(
            tex("<span style=\"font-weight:700\">x</span> y"),
            "\\textbf{x} y"
        );
        assert_eq!(
            tex("<span style='font-style: italic; color:red'>x</span>"),
            "\\textit{x}"
        );
        assert_eq!(
            tex("a &amp; b &lt;3 50% $5 &#233;"),
            "a \\& b <3 50\\% \\$5 é"
        );
        let (t, p) = html_to_tex("<a href=\"https://x.org/a#b\">site</a>");
        assert_eq!(t, "\\href{https://x.org/a\\#b}{site}");
        assert_eq!(p, vec!["hyperref"]);
    }

    #[test]
    fn blocks_become_paragraphs_headings_and_lists() {
        assert_eq!(tex("<p>One</p><p>Two</p>"), "One\n\nTwo");
        assert_eq!(
            tex("<h2>Title</h2><p>Body</p>"),
            "\\subsection{Title}\n\nBody"
        );
        assert_eq!(
            tex("<ul><li>a</li><li><b>b</b></li></ul>"),
            "\\begin{itemize}\n\\item a\n\\item \\textbf{b}\n\\end{itemize}"
        );
        assert_eq!(tex("line<br>next"), "line\\\\\nnext");
    }

    #[test]
    fn preformatted_text_is_verbatim_whatever_tags_it_holds() {
        // GitHub and most editors write code as <pre><code>: no \texttt in what is shown as is
        assert_eq!(
            tex("<pre><code>let x = 1;<br>y</code></pre>"),
            "\\begin{verbatim}\nlet x = 1;\ny\n\\end{verbatim}"
        );
        assert_eq!(
            tex("<pre><b>a</b> % # &amp; <i>b</i></pre>after"),
            "\\begin{verbatim}\na % # & b\n\\end{verbatim}\n\nafter"
        );
        // the one line verbatim cannot hold
        assert!(!tex("<pre>\\end{verbatim} x</pre>").contains("\\end{verbatim} x"));
        // not inside another command's argument, where verbatim does not typeset
        let t = tex("<b><pre>a_b</pre></b><h1><pre>c</pre></h1>");
        assert!(!t.contains("verbatim"), "{t}");
        assert!(crate::document::scan::balanced(&t), "{t}");
    }

    #[test]
    fn what_is_not_text_goes() {
        let word = "<html><head><style>p{color:red}</style></head><body><!--[if gte mso 9]><xml>junk</xml><![endif]--><p class=MsoNormal><b><span lang=EN>Bold</span></b> plain<o:p></o:p></p></body></html>";
        assert_eq!(tex(word), "\\textbf{Bold} plain");
        assert_eq!(tex("<meta charset='utf-8'><span>plain</span>"), "plain");
    }

    #[test]
    fn a_format_over_blocks_is_on_the_text_of_each() {
        for (html, want) in [
            (
                "<b><p>One</p>\n<p>Two</p></b> three",
                "\\textbf{One}\n\n\\textbf{Two}\n\nthree",
            ),
            (
                "<i>a <b>b</b><ul><li>c</li><li><br>d</li></ul></i>",
                "\\textit{a \\textbf{b}}\n\n\\begin{itemize}\n\\item \\textit{c}\n\\item \\textit{d}\n\\end{itemize}",
            ),
            (
                "<p style='font-weight:bold'>A</p><p>B</p>",
                "\\textbf{A}\n\nB",
            ),
            ("<h1><p>One</p><p>two</p></h1>", "\\section{ One  two }"),
            ("<p>a<br>[1] b</p><p><br>c</p>", "a\\\\\n{}[1] b\n\nc"),
            (
                "<ul><li>[1] b</li></ul>",
                "\\begin{itemize}\n\\item {}[1] b\n\\end{itemize}",
            ),
        ] {
            assert_eq!(tex(html), want, "{html}");
        }
    }

    /// Google Docs wraps what it copies in a `<b>` that is not bold.
    #[test]
    fn a_paste_from_docs_is_not_all_bold() {
        let docs = |inner: &str| {
            format!(
                "<meta charset=\"utf-8\"><b style=\"font-weight:normal;\" id=\"docs-internal-guid-1a2b\">{inner}</b>"
            )
        };
        let par = |weight: &str, text: &str| {
            format!("<p dir=\"ltr\"><span style=\"font-weight:{weight};\">{text}</span></p>")
        };
        let (one, two) = (par("400", "One here."), par("700", "Two here."));
        assert_eq!(tex(&one), "One here.");
        assert_eq!(tex(&docs("<span>plain words</span>")), "plain words");
        // (an empty line is no paragraph, and no `\\` of its own)
        for gap in ["", "<br />", "<p><br></p>"] {
            assert_eq!(
                tex(&docs(&format!("{one}{gap}{two}"))),
                "One here.\n\n\\textbf{Two here.}"
            );
            assert_eq!(
                tex(&format!("{one}{gap}{two}")),
                "One here.\n\n\\textbf{Two here.}"
            );
        }
    }
}
