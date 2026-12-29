// The Layout tab's dialogs: header and footer, and a section on landscape pages or a page of its own.
use super::*;
use crate::document::element::{Kind, hint, tex_text};
use crate::document::{self, format, pagelayout, preamble, scan};
use crate::ui::controls::{self, keep_focus};
use crate::ui::dialog::WindowExt;
use insert_tab::field_label;
use std::cell::{Cell, RefCell};

fn package(src: &mut String, name: &str) {
    if let Some((at, text)) = format::add_package(src, name) {
        src.insert_str(at, &text)
    }
}
/// `header` and `footer` as typed, or which of the two TeX could not take.
fn headers(src: &str, header: &str, footer: &str, number: &str) -> Result<String, usize> {
    let mut out = src.to_owned();
    for (i, (key, value)) in [
        ("header", header),
        ("footer", footer),
        ("pagenumber", number),
    ]
    .into_iter()
    .enumerate()
    {
        let value = &tex_text(value.trim()).ok_or(i)?;
        if value.contains('\n')
            || !scan::balanced(value)
            || scan::comment_start(value).is_some()
            || scan::group_close(&format!("{{{value}}}"), 0) != Some(value.len() + 1)
        {
            return Err(i);
        }
        if let Some(change) = pagelayout::set_head_foot(&out, key, value) {
            out.replace_range(change.range, &change.text);
            for p in change.packages {
                package(&mut out, p)
            }
        }
    }
    Ok(out)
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
    let verbatim = scan::verbatim_regions(src);
    for stop in [
        "\\end{document}",
        "\\appendix",
        "\\backmatter",
        "\\printbibliography",
        "\\bibliography{",
    ] {
        if let Some(pos) = scan::find_live_token(src, at..end, stop, &verbatim) {
            end = pos;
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
            TextField::new(w, c)
                .placeholder("Centered header")
                .with_text(values.header)
        });
        let footer = c.new(|c| {
            TextField::new(w, c)
                .placeholder("Left footer")
                .with_text(values.footer)
        });
        let number = Rc::new(Cell::new(values.number));
        // which of the two is wrong, and why
        let err: Rc<RefCell<Option<(usize, String)>>> = Default::default();
        type DialogFire = Rc<dyn Fn(&mut Window, &mut App)>;
        let apply_fn: DialogFire = {
            let (header, footer, number, doc, old, err) = (
                header.clone(),
                footer.clone(),
                number.clone(),
                doc,
                old,
                err.clone(),
            );
            Rc::new(move |w: &mut Window, c: &mut App| {
                let [head, foot] = [&header, &footer].map(|f| f.read(c).text().to_owned());
                let done = headers(&old, &head, &foot, number.get())
                    .map_err(|field| {
                        let why = hint(Kind::Document, "header", "{").unwrap_or_default();
                        (field.min(1), why.to_string())
                    })
                    .and_then(|new| {
                        academic::write(&doc, &old, &new, w, c).map_err(|why| (0, why))
                    });
                match done {
                    Ok(()) => w.close_dialog(c),
                    Err((field, why)) => {
                        controls::focus([&header, &footer][field], w, c);
                        *err.borrow_mut() = Some((field, why));
                        w.refresh();
                    }
                }
            })
        };
        self._dialog_subs.clear();
        for field in [&header, &footer] {
            let fire = apply_fn.clone();
            let err_c = err.clone();
            self._dialog_subs.push(
                c.subscribe_in(field, w, move |_, _, ev: &FieldEvent, w, c| match ev {
                    FieldEvent::Submit => fire(w, c),
                    FieldEvent::Change if err_c.take().is_some() => {
                        w.refresh();
                    }
                    _ => {}
                }),
            );
        }
        w.open_dialog(c, move |dialog, _, c| {
            let selected = number.clone();
            let choices = widgets::segmented(
                "page-number",
                &[
                    ("center", None, "Bottom center"),
                    ("right", None, "Bottom right"),
                    ("headright", None, "Top right"),
                    ("none", None, "None"),
                ],
                number.get(),
                Rc::new(move |id, w, _| {
                    selected.set(id);
                    w.refresh()
                }),
            );
            let (wrong, error_text) = err.borrow().clone().unzip();
            let field = |i, field| text_input(field).invalid(wrong == Some(i));
            let page = div()
                .rounded(px(14.))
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
                        .gap_2()
                        .child(div().flex_1())
                        .child(
                            div()
                                .w(px(280.))
                                .child(field(0, &header).aria_label("Header")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .justify_end()
                                .text_xs()
                                .text_color(c.theme().muted_foreground)
                                .when(number.get() == "headright", |d| d.child("1")),
                        ),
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
                        .gap_2()
                        .child(div().flex_1().child(field(1, &footer).aria_label("Footer")))
                        .child(
                            div()
                                .flex_none()
                                .w(px(24.))
                                .flex()
                                .justify_center()
                                .text_xs()
                                .text_color(c.theme().muted_foreground)
                                .when(number.get() == "center", |d| d.child("1")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .justify_end()
                                .text_xs()
                                .text_color(c.theme().muted_foreground)
                                .when(number.get() == "right", |d| d.child("1")),
                        ),
                );
            let fire = apply_fn.clone();
            dialog
                .title("Header and Footer")
                .w(px(540.))
                .child(page)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(field_label("Page number"))
                        .child(keep_focus(div().flex().child(choices)))
                        .children(error_text.map(|text| {
                            div()
                                .px_1()
                                .text_xs()
                                .text_color(c.theme().danger)
                                .child(text)
                        })),
                )
                .action(dialog::cancel("cancel-headers"))
                .action(
                    Button::new("apply-headers")
                        .primary()
                        .label("Apply")
                        .on_click(move |_, w, c| fire(w, c)),
                )
        });
    }
    pub(super) fn section_layout(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let Some(doc) = self.review_doc(w, c) else {
            return;
        };
        let old = doc.read(c).source.clone();
        let list = document::outline(&old);
        let snap = old.clone();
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
                    let prefix = snap.get(..h.offset).unwrap_or("");
                    let is_wide = prefix.ends_with(BEGIN);
                    let pos = prefix.strip_suffix(BEGIN).map_or(h.offset, str::len);
                    let before = snap.get(..pos).unwrap_or("");
                    let is_clear = before.ends_with("\\clearpage\n");
                    let is_odd = before.ends_with("\\cleardoublepage\n");
                    for (mode, title, active) in [
                        ("wide", "Landscape pages", is_wide),
                        ("clear", "Page break before section", is_clear),
                        ("odd", "Odd-page break before section", is_odd),
                    ] {
                        let desc = if active {
                            format!("{title} · Active (click to turn off)")
                        } else {
                            format!("Enable {title}")
                        };
                        items.push(navigate::row(
                            "Section",
                            h.title.clone(),
                            desc,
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
        assert_eq!(headers(SRC, "Bad{", "", "center"), Err(0));
        assert_eq!(headers(SRC, "", "Trailing\\", "center"), Err(1));
        assert_eq!(headers(SRC, "Line\nbreak", "", "center"), Err(0));
    }
    /// What TeX would take for its own is escaped; commands, formulas and what is escaped stay.
    #[::core::prelude::v1::test]
    fn header_text_is_escaped() {
        for (typed, tex) in [
            ("50%", "50\\%"),
            ("R&D #1_a", "R\\&D \\#1\\_a"),
            ("Head \\& tail", "Head \\& tail"),
            ("\\leftmark", "\\leftmark"),
            ("\\textit{Draft} $x_1$", "\\textit{Draft} $x_1$"),
        ] {
            let new = headers(SRC, typed, typed, "center").unwrap();
            assert!(new.contains(&format!("\\fancyhead[C]{{{tex}}}\n")), "{new}");
            assert!(new.contains(&format!("\\fancyfoot[L]{{{tex}}}\n")), "{new}");
            assert_eq!(pagelayout::head_foot(&new).header, tex);
            // opened and applied again, it is the same
            assert_eq!(headers(&new, tex, tex, "center").unwrap(), new);
        }
    }
    #[::core::prelude::v1::test]
    fn commented_stop_tokens_do_not_split_sections() {
        let src = "\\documentclass{article}\n\\begin{document}\n\\section{A}\n% TODO: add \\printbibliography and \\end{document}\nBody text\n\\section{C}\nText\n\\end{document}";
        let at = src.find("\\section{A}").unwrap();
        let wide = section(src, at, "wide").unwrap();
        assert!(wide.contains("% TODO: add \\printbibliography and \\end{document}\nBody text\n\\end{landscape}\n\\section{C}"));
    }
}
