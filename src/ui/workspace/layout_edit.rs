use super::*;
use crate::document::{self, format, pagelayout, preamble, scan};
use gpui_kit::component::WindowExt;
use std::cell::Cell;

fn package(src: &mut String, name: &str) {
    if let Some((at, text)) = format::add_package(src, name) {
        src.insert_str(at, &text)
    }
}
fn headers(src: &str, header: &str, footer: &str, number: &str) -> Option<String> {
    preamble::begin_document(src)?;
    let mut out = src.to_owned();
    for (key, value) in [
        ("header", header),
        ("footer", footer),
        ("pagenumber", number),
    ] {
        if !scan::balanced(value) || scan::comment_start(value).is_some() {
            return None;
        }
        if let Some(change) = pagelayout::set_head_foot(&out, key, value) {
            out.replace_range(change.range, &change.text);
            for p in change.packages {
                package(&mut out, p)
            }
        }
    }
    Some(out)
}
const BEGIN: &str = "\\begin{landscape}\n";
const END: &str = "\\end{landscape}\n";
fn section(src: &str, at: usize, mode: &str) -> Option<String> {
    let outline = document::outline(src);
    let i = outline.iter().position(|h| h.offset == at)?;
    let h = &outline[i];
    let mut out = src.to_owned();
    let mut end = outline[i + 1..]
        .iter()
        .find(|other| other.level <= h.level)
        .map_or(src.len(), |other| other.offset);
    for stop in [
        "\\end{document}",
        "\\appendix",
        "\\backmatter",
        "\\printbibliography",
        "\\bibliography{",
    ] {
        if let Some(n) = src[at..end].find(stop) {
            end = at + n
        }
    }
    if !src[..at].rsplit('\n').next()?.trim().is_empty() {
        return None;
    }
    // Leave the following heading's page controls with that heading.
    let breaks = ["\\clearpage\n", "\\cleardoublepage\n"];
    if let Some(prefix) = src[at..end].strip_suffix(BEGIN) {
        end = at + prefix.len();
    }
    for line in breaks {
        if src[at..end].ends_with(line) {
            end -= line.len();
            break;
        }
    }
    match mode {
        "wide" => {
            if src[..at].ends_with(BEGIN) {
                let close = src[at..end].rfind(END)? + at;
                if !src[close + END.len()..end].trim().is_empty() {
                    return None;
                }
                out.replace_range(close..close + END.len(), "");
                out.replace_range(at - BEGIN.len()..at, "");
            } else {
                let text = &src[at..end];
                if !scan::balanced(text)
                    || text.contains(BEGIN)
                    || scan::envs_at(src, at).iter().any(|n| n == "landscape")
                {
                    return None;
                }
                out.insert_str(
                    end,
                    &format!("{}{END}", if text.ends_with('\n') { "" } else { "\n" }),
                );
                out.insert_str(at, BEGIN);
                package(&mut out, "pdflscape");
            }
        }
        "clear" | "odd" => {
            let line = if mode == "clear" {
                "\\clearpage\n"
            } else {
                "\\cleardoublepage\n"
            };
            let pos = src[..at].strip_suffix(BEGIN).map_or(at, str::len);
            let old = breaks.into_iter().find(|b| src[..pos].ends_with(b));
            let start = pos - old.map_or(0, str::len);
            out.replace_range(start..pos, if old == Some(line) { "" } else { line });
        }
        _ => return None,
    }
    Some(out)
}
impl Workspace {
    pub(super) fn header_editor(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let Some(doc) = self.review_doc(w, c) else {
            return;
        };
        let old = doc.read(c).source.clone();
        if preamble::begin_document(&old).is_none() {
            self.status = "Open the main file to edit page headers".into();
            c.notify();
            return;
        }
        let values = pagelayout::head_foot(&old);
        let header = c.new(|c| {
            InputState::new(w, c)
                .placeholder("Centred header")
                .default_value(values.header)
        });
        let footer = c.new(|c| {
            InputState::new(w, c)
                .placeholder("Left footer")
                .default_value(values.footer)
        });
        let number = Rc::new(Cell::new(values.number));
        w.open_dialog(c, move |dialog, _, c| {
            let mut choices = div().flex().gap_1();
            for (id, label) in [
                ("center", "Bottom centre"),
                ("right", "Bottom right"),
                ("headright", "Top right"),
                ("none", "None"),
            ] {
                let selected = number.clone();
                choices = choices.child(
                    Button::new(id)
                        .small()
                        .selected(number.get() == id)
                        .label(label)
                        .on_click(move |_, w, _| {
                            selected.set(id);
                            w.refresh()
                        }),
                );
            }
            let page = div()
                .rounded_md()
                .border_1()
                .border_color(c.theme().border)
                .bg(c.theme().background)
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(div().w(px(280.)).child(Input::new(&header)))
                        .when(number.get() == "headright", |d| d.child("1")),
                )
                .children([100., 100., 83., 95., 63.].map(|width| {
                    div()
                        .rounded_sm()
                        .bg(c.theme().border)
                        .h(px(5.))
                        .w(relative(width / 100.))
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().w(px(180.)).child(Input::new(&footer)))
                        .when(number.get() == "center", |d| d.child("1"))
                        .child(div().flex_1())
                        .when(number.get() == "right", |d| d.child("1")),
                );
            let (header, footer, number, doc, old) = (
                header.clone(),
                footer.clone(),
                number.clone(),
                doc.clone(),
                old.clone(),
            );
            dialog
                .title("Header and Footer")
                .w(px(540.))
                .child(page)
                .child("Page number")
                .child(choices)
                .child("Enter LaTeX text. Escape special characters such as % with a backslash.")
                .child(
                    Button::new("apply-headers")
                        .primary()
                        .label("Apply")
                        .on_click(move |_, w, c| {
                            if let Some(new) = headers(
                                &old,
                                &header.read(c).value(),
                                &footer.read(c).value(),
                                number.get(),
                            ) {
                                doc.update(c, |d, c| d.review_edit(&old, &new, w, c));
                                w.close_dialog(c);
                            } else {
                                doc.update(c, |d, c| {
                                    d.status = "Check braces and unescaped percent signs".into();
                                    c.notify()
                                })
                            }
                        }),
                )
        });
    }
    pub(super) fn section_layout(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let Some(doc) = self.review_doc(w, c) else {
            return;
        };
        let old = doc.read(c).source.clone();
        let list = document::outline(&old);
        let pick = Self::chosen(c, move |s, key, w, c| {
            let Some((mode, offset)) = key.split_once(':') else {
                return;
            };
            if let Ok(at) = offset.parse()
                && let Some(new) = section(&old, at, mode)
            {
                doc.update(c, |d, c| d.review_edit(&old, &new, w, c))
            } else {
                s.status = "Choose a complete section outside other landscape environments".into();
                c.notify()
            }
        });
        Self::show_picker(
            ("Section Layout", "Add a section heading first"),
            insert_tab::MatchMode::Words,
            move || {
                let mut items = vec![];
                for h in list {
                    for (mode, title) in [
                        ("wide", "Toggle landscape pages"),
                        ("clear", "Toggle page break"),
                        ("odd", "Toggle odd-page break"),
                    ] {
                        items.push(navigate::row(
                            "Section",
                            h.title.clone(),
                            title.into(),
                            format!("{mode}:{}", h.offset),
                        ));
                    }
                }
                items
            },
            pick,
            w,
            c,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const SRC: &str = "\\documentclass{article}\n\\begin{document}\n\\section{A}\nText\n\\subsection{B}\nText\n\\section{C}\nText\n\\end{document}";
    #[::core::prelude::v1::test]
    fn section_orientation_and_breaks() {
        let at = SRC.find("\\section").unwrap();
        let wide = section(SRC, at, "wide").unwrap();
        assert!(wide.contains("\\usepackage{pdflscape}"));
        assert!(wide.contains("\\end{landscape}\n\\section{C}"));
        let plain = section(&wide, wide.find("\\section").unwrap(), "wide").unwrap();
        assert!(!plain.contains(BEGIN));
        let odd = section(SRC, at, "odd").unwrap();
        assert_eq!(
            section(&odd, odd.find("\\section").unwrap(), "odd").unwrap(),
            SRC
        );
    }
    #[::core::prelude::v1::test]
    fn adjacent_sections_keep_their_own_breaks() {
        let change = |s: &str, title: &str, mode| section(s, s.find(title).unwrap(), mode).unwrap();
        let a = "\\section{A}";
        let c = "\\section{C}";
        let both = change(&change(&change(SRC, c, "wide"), c, "odd"), a, "wide");
        let second = change(&both, a, "wide");
        assert!(second.contains("\\cleardoublepage\n\\begin{landscape}\n\\section{C}"));
        let plain = change(&change(&second, c, "clear"), c, "wide");
        assert!(plain.contains("\\clearpage\n\\section{C}"));
        assert!(!plain.contains("\\cleardoublepage"));
    }
    #[::core::prelude::v1::test]
    fn header_fields_share_the_same_package() {
        let new = headers(SRC, "Title", "Notes", "right").unwrap();
        assert_eq!(new.matches("\\usepackage{fancyhdr}").count(), 1);
        assert_eq!(pagelayout::head_foot(&new).footer, "Notes");
        assert!(headers(SRC, "Bad{", "", "center").is_none());
    }
}
