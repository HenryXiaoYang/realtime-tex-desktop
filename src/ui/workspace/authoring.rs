use super::*;
use crate::document::{
    self,
    element::{self, Kind},
    preamble,
};
use crate::ui::controls::text_area;

/// What a drag has beside the pointer, which is this far into what is dragged.
pub(super) struct DragLabel(String, Point<Pixels>);

impl DragLabel {
    /// Below the pointer and to its right, clear of the row it points at.
    pub fn beside(label: String, pointer: Point<Pixels>) -> Self {
        Self(label, pointer + point(px(10.0), px(rows::ROW)))
    }
}

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = div()
            .rounded_full()
            .bg(cx.theme().popover)
            .border_1()
            .border_color(cx.theme().input)
            .shadow_md()
            .px_3()
            .py_1()
            .font_family(beui::font::SANS)
            .text_size(px(13.0))
            .text_color(cx.theme().foreground)
            .child(self.0.clone());
        div().pl(self.1.x).pt(self.1.y).child(label)
    }
}

pub(super) struct Section(pub EntityId, pub usize, pub String);
pub(super) fn section_drag(
    s: &Section,
    pointer: Point<Pixels>,
    _: &mut Window,
    cx: &mut App,
) -> Entity<DragLabel> {
    cx.new(|_| DragLabel::beside(s.2.clone(), pointer))
}

// Move the complete subtree before an earlier sibling or after a later one.
// Never cross a parent boundary, the appendix or the document terminator.
fn reorder(src: &str, from: usize, to: usize) -> Option<(String, usize)> {
    let hs = document::outline(src);
    let a = hs.iter().position(|h| h.offset == from)?;
    let b = hs.iter().position(|h| h.offset == to)?;
    let level = hs[a].level;
    if a == b || hs[b].level != level || hs[a.min(b)..a.max(b)].iter().any(|h| h.level < level) {
        return None;
    }
    let verbatim = document::scan::verbatim_regions(src);
    let end = |i: usize| {
        let next = hs[i + 1..]
            .iter()
            .find(|h| h.level <= level)
            .map_or(src.len(), |h| h.offset);
        let mut stop = next;
        for token in [
            "\\end{document}",
            "\\appendix",
            "\\backmatter",
            "\\bibliography{",
            "\\printbibliography",
        ] {
            if let Some(at) =
                document::scan::find_live_token(src, hs[i].offset..stop, token, &verbatim)
            {
                stop = stop.min(at);
            }
        }
        stop
    };
    let cut = end(a);
    let place = if a < b { end(b) } else { to };
    let region_range = from.min(place)..cut.max(place);
    if ["\\appendix", "\\backmatter", "\\end{document}"]
        .iter()
        .any(|tok| {
            document::scan::find_live_token(src, region_range.clone(), tok, &verbatim).is_some()
        })
    {
        return None;
    }
    let mut part = src[from..cut].to_owned();
    if !part.ends_with('\n') {
        part.push('\n');
    }
    let mut new = src.to_string();
    new.replace_range(from..cut, "");
    let mut at = if a < b { place - (cut - from) } else { place };
    if at > 0 && !new[..at].ends_with('\n') {
        new.insert(at, '\n');
        at += 1;
    }
    new.insert_str(at, &part);
    document::scan::balanced(&new).then_some((new, at))
}

pub(super) type Submit =
    Rc<dyn Fn(&mut Workspace, Vec<String>, &mut Window, &mut Context<Workspace>)>;
impl Workspace {
    pub(super) fn move_section(
        &mut self,
        drag: &Section,
        to: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.doc().cloned().filter(|d| d.entity_id() == drag.0) else {
            return;
        };
        doc.update(cx, |d, cx| {
            d.leave(w, cx);
            if !d
                .outline
                .iter()
                .any(|h| h.offset == drag.1 && h.title == drag.2)
            {
                return;
            }
            if let Some((new, at)) = reorder(&d.source, drag.1, to) {
                let old = d.source.clone();
                d.review_edit(&old, &new, w, cx);
                if d.source == new {
                    d.visit_offset(at, w, cx);
                }
            } else {
                d.status = "Drop onto a different heading at the same level in this section".into();
                cx.notify();
            }
        });
    }

    /// Hand focus back before dispatch so a submit action can open a preview.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn form(
        &mut self,
        title: &'static str,
        fields: Vec<(&'static str, String)>,
        long: bool,
        button: &'static str,
        submit: Submit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut fields = fields;
        let area = if long {
            fields.pop().map(|(name, s)| {
                (
                    name,
                    cx.new(|cx| TextField::new(w, cx).multiline(true).with_text(s)),
                )
            })
        } else {
            None
        };
        let inputs: Vec<_> = fields
            .into_iter()
            .map(|(name, s)| (name, cx.new(|cx| TextField::new(w, cx).with_text(s))))
            .collect();
        let weak = cx.entity().downgrade();
        type DialogFire = Rc<dyn Fn(&mut Window, &mut App)>;
        let run_submit: DialogFire = {
            let (inputs, area, weak, submit) = (inputs.clone(), area.clone(), weak, submit.clone());
            Rc::new(move |w: &mut Window, cx: &mut App| {
                let mut values: Vec<_> = inputs
                    .iter()
                    .map(|(_, i)| i.read(cx).text().to_string())
                    .collect();
                if let Some((_, i)) = &area {
                    values.push(i.read(cx).text().to_string())
                }
                let (weak, submit) = (weak.clone(), submit.clone());
                w.close_dialog(cx);
                w.defer(cx, move |w, cx| {
                    let _ = weak.update(cx, |this, cx| submit(this, values, w, cx));
                });
            })
        };
        self._dialog_subs.clear();
        if !long {
            for (_, input) in &inputs {
                let fire = run_submit.clone();
                self._dialog_subs.push(cx.subscribe_in(
                    input,
                    w,
                    move |_, _, ev: &FieldEvent, w, cx| {
                        if matches!(ev, FieldEvent::Submit) {
                            fire(w, cx);
                        }
                    },
                ));
            }
        }
        w.open_dialog(cx, move |dialog, _, _| {
            let mut body = div().flex().flex_col().gap_4();
            for (name, input) in &inputs {
                body = body.child(text_input(input).label(*name));
            }
            if let Some((name, input)) = &area {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        // as an Input's own label
                        .child(div().px_1().font_weight(FontWeight::MEDIUM).child(*name))
                        .child(
                            div()
                                .font_family(beui::font::MONO)
                                .child(text_area(input, 7, *name)),
                        ),
                );
            }
            let fire = run_submit.clone();
            dialog
                .title(title)
                .w(px(520.))
                .child(body)
                .action(dialog::cancel("cancel-tool"))
                .action(
                    Button::new("submit-tool")
                        .primary()
                        .label(button)
                        .on_click(move |_, w, cx| fire(w, cx)),
                )
        });
    }
    pub(super) fn field_dialog(
        &mut self,
        key: &'static str,
        title: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        let d = doc.read(cx);
        let (el, fields) = d.element_fields();
        let Some(f) = fields.iter().find(|f| f.key == key) else {
            return;
        };
        let old = d.source.clone();
        self.form(
            title,
            vec![(f.label, f.value.clone())],
            false,
            "Apply",
            Rc::new(move |_, v, _, cx| {
                doc.update(cx, |d, cx| {
                    if d.source == old && d.element() == el {
                        d.set_element_field(key, &v[0], cx);
                    } else {
                        d.status = "Selection changed. Reopen the field.".into();
                        cx.notify();
                    }
                })
            }),
            w,
            cx,
        );
    }

    pub(super) fn page_choices(
        &self,
        key: &'static str,
        title: &'static str,
        options: &'static [(&'static str, &'static str)],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pick = Self::chosen(cx, move |this, v, _, cx| {
            this.with_doc(cx, |d, cx| d.page_field(key, v, cx))
        });
        Self::show_picker(
            (title, "No matching setting"),
            insert_tab::MatchMode::Words,
            move || {
                options
                    .iter()
                    .map(|(name, value)| {
                        navigate::row(title, (*name).into(), (*value).into(), (*value).into())
                    })
                    .collect()
            },
            pick,
            w,
            cx,
        )
    }

    pub(super) fn render_ruler(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.ruler || self.focus_mode || !self.visual(cx) {
            return None;
        }
        let d = self.doc()?.read(cx);
        let src = &d.source[..preamble::begin_document(&d.source)?];
        let el = element::Element {
            kind: Kind::Document,
            range: 0..src.len(),
        };
        let fields = element::fields(src, &el);
        let shape = preamble::page_shape(&fields);
        let left = shape.margins[2];
        let right = shape.width - shape.margins[3];
        let indent = src
            .lines()
            .find_map(|l| {
                preamble::length_mm(
                    l.strip_prefix("\\setlength{\\parindent}{")?
                        .strip_suffix('}')?,
                )
            })
            .unwrap_or(0.);
        let color = cx.theme().link;
        let muted = cx.theme().muted_foreground;
        let bg = cx.theme().sidebar_accent;
        let ticks = (shape.width / 5.).round() as usize;
        let marks = [(left, "Left"), (right, "Right"), (left + indent, "Indent")];
        Some(
            div()
                .h(px(35.))
                .bg(cx.theme().background)
                .flex()
                .items_center()
                .px_3()
                .gap_1()
                .text_xs()
                .child("cm")
                .children((0..=ticks).map(|i| {
                    let mm = (5 * i) as f32;
                    let mut tick = div()
                        .id(("ruler", i))
                        .flex_1()
                        .h(px(32.))
                        .relative()
                        .text_color(muted)
                        .when(mm < left || mm > right, |s| s.bg(bg))
                        .child(if i % 2 == 0 {
                            format!("{}", i / 2)
                        } else {
                            "·".into()
                        })
                        .hover(|s| s.bg(bg))
                        .on_drop(cx.listener(move |this, drag: &RulerDrag, w, cx| {
                            this.with_doc(cx, |d, cx| match drag.0 {
                                "Left" if mm > 0. && mm < right - 20. => {
                                    d.page_field("left", &format!("{mm}mm"), cx)
                                }
                                "Right" if mm > left + 20. && mm < shape.width => {
                                    let right_mm = ((shape.width - mm) * 10.).round() / 10.;
                                    d.page_field("right", &format!("{right_mm}mm"), cx)
                                }
                                "Indent" if mm >= left - 2.5 && mm < right => {
                                    let old = d.source.clone();
                                    let Some(at) = preamble::begin_document(&old) else {
                                        return;
                                    };
                                    let mut new = old.clone();
                                    let cmd = format!(
                                        "\\setlength{{\\parindent}}{{{}mm}}",
                                        (mm - left).max(0.).round()
                                    );
                                    let mut offset = 0;
                                    let mut found = None;
                                    for raw in old[..at].split_inclusive('\n') {
                                        let line = raw.trim_end_matches(['\r', '\n']);
                                        if line.starts_with("\\setlength{\\parindent}{")
                                            && line.ends_with('}')
                                        {
                                            found = Some(offset..offset + line.len());
                                            break;
                                        }
                                        offset += raw.len();
                                    }
                                    if let Some(range) = found {
                                        new.replace_range(range, &cmd);
                                    } else {
                                        new.insert_str(at, &format!("{cmd}\n"))
                                    }
                                    d.review_edit(&old, &new, w, cx);
                                }
                                _ => {}
                            });
                        }));
                    for (at, name) in marks {
                        if (at / 5.).round() as usize == i {
                            tick = tick.child(
                                div()
                                    .id(name)
                                    .absolute()
                                    .bottom_0()
                                    .left(px(if name == "Indent" { 10. } else { 0. }))
                                    .text_color(color)
                                    .cursor_pointer()
                                    .child(if name == "Indent" { "◆" } else { "▲" })
                                    .on_drag(RulerDrag(name), |h, _, _, cx| {
                                        cx.new(|_| DragLabel(h.0.to_owned(), Point::default()))
                                    }),
                            );
                        }
                    }
                    tick
                }))
                .child("▲ Margins  ◆ Indent")
                .into_any_element(),
        )
    }
}
struct RulerDrag(&'static str);

#[cfg(test)]
mod tests {
    #[test]
    fn moves_children_without_moving_the_end() {
        let s = "\\begin{document}\n\\section{A}\n\\subsection{X}\n\\section{B}\n\\end{document}";
        let a = s.find("\\section{A}").unwrap();
        let b = s.find("\\section{B}").unwrap();
        let (n, _) = super::reorder(s, a, b).unwrap();
        assert!(n.contains("\\section{B}\n\\section{A}\n\\subsection{X}\n\\end{document}"));
        assert!(super::reorder(s, a, s.find("\\subsection").unwrap()).is_none());
    }
}
