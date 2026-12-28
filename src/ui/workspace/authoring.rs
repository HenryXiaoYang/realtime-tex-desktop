use super::*;
use crate::document::{
    self,
    element::{self, Kind},
    preamble,
};
use crate::ui::controls::text_area;

pub(super) struct DragLabel(String);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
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
            .child(self.0.clone())
    }
}

pub(super) struct Section(pub EntityId, pub usize, pub String);
pub(super) fn section_drag(
    s: &Section,
    _: Point<Pixels>,
    _: &mut Window,
    cx: &mut App,
) -> Entity<DragLabel> {
    cx.new(|_| DragLabel(s.2.clone()))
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

/// What a form goes on to once it has closed, or which of its fields is wrong and why.
pub(super) type Answer = Result<Next, (usize, String)>;
pub(super) type Next = Box<dyn FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)>;
pub(super) type Submit =
    Rc<dyn Fn(&mut Workspace, Vec<String>, &mut Window, &mut Context<Workspace>) -> Task<Answer>>;

/// A form waiting for its answer, or told what is wrong.
#[derive(Default)]
struct Asked {
    job: Option<Task<()>>,
    wrong: Option<(usize, String)>,
}

/// The answer of a form that has done all it was to do.
pub(super) fn done() -> Answer {
    Ok(Box::new(|_, _, _| {}))
}

impl Workspace {
    /// A form's job off the UI thread: `then` follows, or its error shows at field `at`.
    pub(super) fn form_job<T: Send + 'static>(
        at: usize,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) -> Task<Answer> {
        let job = cx.background_executor().spawn(async move { job() });
        cx.foreground_executor().spawn(async move {
            match job.await {
                Ok(value) => Ok(Box::new(
                    move |s: &mut Self, w: &mut Window, c: &mut Context<Self>| then(s, value, w, c),
                ) as Next),
                Err(why) => Err((at, why)),
            }
        })
    }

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

    /// Text fields and a button, `submit`, which gets what they hold. It closes only on a right
    /// answer, before what that goes on to: a preview takes its place.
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
        let last = fields.len() - 1;
        let inputs: Rc<[_]> = fields
            .into_iter()
            .enumerate()
            .map(|(i, (name, s))| {
                let field = TextField::new;
                let area = long && i == last;
                (name, cx.new(|cx| field(w, cx).multiline(area).with_text(s)))
            })
            .collect();
        let asked: Rc<RefCell<Asked>> = Default::default();
        let weak = cx.entity().downgrade();
        type Fire = Rc<dyn Fn(&mut Window, &mut App)>;
        let run_submit: Fire = {
            let (inputs, asked) = (inputs.clone(), asked.clone());
            Rc::new(move |w, cx| {
                let front = w.front_dialog(cx);
                if asked.borrow().job.is_some() || front.is_none() {
                    return;
                }
                let values: Vec<_> = inputs
                    .iter()
                    .map(|(_, i)| i.read(cx).text().to_string())
                    .collect();
                let (weak, submit) = (weak.clone(), submit.clone());
                let (inputs, state) = (inputs.clone(), Rc::downgrade(&asked));
                let job = w.spawn(cx, async move |cx| {
                    let Ok(answer) = weak.update_in(cx, |s, w, cx| submit(s, values, w, cx)) else {
                        return;
                    };
                    let answer = answer.await;
                    let _ = weak.update_in(cx, |_, w, cx| {
                        let Some(state) = state.upgrade() else {
                            return;
                        };
                        w.refresh();
                        // cancelled while it was looked up
                        if w.front_dialog(cx) != front {
                            state.borrow_mut().job = None;
                            return;
                        }
                        match answer {
                            Ok(next) => {
                                w.close_dialog(cx);
                                cx.defer_in(w, next);
                            }
                            Err((at, why)) => {
                                *state.borrow_mut() = Asked {
                                    job: None,
                                    wrong: Some((at, why)),
                                };
                                crate::ui::controls::focus(&inputs[at].1, w, cx);
                            }
                        }
                    });
                });
                *asked.borrow_mut() = Asked {
                    job: Some(job),
                    wrong: None,
                };
                w.refresh();
            })
        };
        self._dialog_subs.clear();
        for (i, (_, input)) in inputs.iter().enumerate() {
            let (fire, asked) = (run_submit.clone(), asked.clone());
            self._dialog_subs.push(cx.subscribe_in(
                input,
                w,
                move |_, _, ev: &FieldEvent, w, cx| match ev {
                    FieldEvent::Submit => fire(w, cx),
                    FieldEvent::Change
                        if asked.borrow().wrong.as_ref().is_some_and(|w| w.0 == i) =>
                    {
                        asked.borrow_mut().wrong = None;
                        w.refresh();
                    }
                    _ => {}
                },
            ));
        }
        w.open_dialog(cx, move |dialog, _, cx| {
            let asked = asked.borrow();
            let mut body = div().flex().flex_col().gap_4();
            for (i, (name, input)) in inputs.iter().enumerate() {
                let wrong = asked.wrong.as_ref().filter(|w| w.0 == i);
                let field = div().flex().flex_col().gap_1p5();
                let field = if long && i == last {
                    field
                        // as an Input's own label
                        .child(div().px_1().font_weight(FontWeight::MEDIUM).child(*name))
                        .child(
                            div()
                                .font_family(beui::font::MONO)
                                .child(text_area(input, 7, *name)),
                        )
                } else {
                    field.child(text_input(input).label(*name).invalid(wrong.is_some()))
                };
                // (Input's own message reads under 4.5:1)
                body = body.child(field.children(wrong.map(|(_, why)| {
                    div()
                        .debug_selector(|| "form-error".into())
                        .px_1()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(why.clone())
                })));
            }
            let fire = run_submit.clone();
            dialog
                .title(title)
                .w(px(520.))
                .child(body)
                .action(dialog::cancel("cancel-tool"))
                .action(
                    Button::new("submit-tool")
                        .debug_selector(|| "submit-tool".into())
                        .primary()
                        .label(button)
                        .loading(asked.job.is_some())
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
            self.status = format!("Nothing here takes this: {title}");
            cx.notify();
            return;
        };
        let old = d.source.clone();
        self.form(
            title,
            vec![(f.label, f.value.clone())],
            false,
            "Apply",
            Rc::new(move |s, v, w, cx| {
                if key == "label" && el.kind != Kind::List {
                    let at = (el.kind, el.range.start);
                    let set = s.set_label(&doc, at, &v[0], w, cx);
                    return Task::ready(set.map_or_else(|why| Err((0, why.into())), |()| done()));
                }
                Task::ready(doc.update(cx, |d, cx| {
                    if d.source != old || d.element() != el {
                        return Err((0, "Selection changed. Reopen the field.".into()));
                    }
                    if let Some(why) = element::hint(el.kind, key, &v[0]) {
                        return Err((0, why.into()));
                    }
                    d.set_element_field(key, &v[0], cx);
                    done()
                }))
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
                                        cx.new(|_| DragLabel(h.0.to_owned()))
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

    /// A bad value for a figure stays in its dialog with what it should be, and changes nothing.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn a_field_dialog_says_what_it_takes(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::{project, untouched};
        use gpui_kit::test::TestWindowExt;
        const SRC: &str = "\\documentclass{report}\n\\usepackage{graphicx}\n\\begin{document}\n\\begin{figure}[t]\n  \\includegraphics[width=0.8\\linewidth]{a}\n  \\caption{A}\n  \\label{fig:a}\n\\end{figure}\n\nSee \\ref{fig:a}.\n\\end{document}\n";
        let dir = project("field", &[("main.tex", SRC.as_bytes())]);
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        let doc = cx.read(|cx| ws.read(cx).doc().unwrap().clone());
        for (key, bad, good, old, new) in [
            (
                "width",
                "6 centimetres",
                "50%",
                "0.8\\linewidth",
                "0.5\\linewidth",
            ),
            (
                "angle",
                "left",
                "90",
                "0.8\\linewidth",
                "0.8\\linewidth, angle=90",
            ),
            ("placement", "here", "htb", "[t]", "[htb]"),
            ("caption", "B}", "B & C", "{A}", "{B \\& C}"),
            ("label", "fig,a", "fig:b", "fig:a", "fig:b"),
        ] {
            doc.update_in(cx, |d, w, cx| {
                d.lay_paragraphs();
                d.visit_offset(SRC.find("graphics[").unwrap(), w, cx)
            });
            ws.update_in(cx, |s, w, cx| s.field_dialog(key, "Field", w, cx));
            for (typed, done) in [(bad, false), (good, true)] {
                for _ in 0..3 {
                    cx.run_until_parked();
                    cx.update(|w, cx| w.simulate_next_frame(cx));
                }
                cx.simulate_keystrokes(&crate::ui::keymap::platform_key("cmd-a"));
                cx.simulate_input(typed);
                cx.update(|w, cx| w.press("enter", cx));
                cx.run_until_parked();
                cx.update(|w, cx| w.draw(cx).clear(cx));
                assert_eq!(cx.debug_bounds("form-error").is_some(), !done, "{key}");
                let source = cx.read(|cx| doc.read(cx).source.clone());
                let want = if done {
                    SRC.replace(old, new)
                } else {
                    SRC.into()
                };
                assert_eq!(source, want, "{key} {typed}");
            }
            doc.update_in(cx, |d, w, cx| d.undo(w, cx));
            assert_eq!(cx.read(|cx| doc.read(cx).source.clone()), SRC);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A form with something wrong in it stays, with all that was typed, the reason under the
    /// field it is about and the keys in it; put right, it does what it is for.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn a_wrong_value_keeps_the_form(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::{project, untouched};
        use super::*;
        use gpui_kit::VisualTestContext;
        use gpui_kit::test::TestWindowExt;
        type Open = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);
        // what opens the form, what is typed in its fields (the last one is at fault), and what
        // puts that right
        type Case = (Open, &'static [&'static str], &'static str);
        const CASES: &[Case] = &[
            (
                Workspace::add_entry,
                &["refs.bib", "@book{b,title={B}"],
                "@book{b,title={B}}",
            ),
            (
                Workspace::add_entry,
                &["new.bib", "@book{b"],
                "@book{c,title={B}}",
            ),
            (
                Workspace::add_entry,
                &["", "@book{a,title={Taken}}"],
                "@book{c,title={B}}",
            ),
            (
                |s, w, c| s.new_command(w, c),
                &["\\newcommand{\\x}{1"],
                "\\newcommand{\\x}{1}",
            ),
            (
                |s, w, c| s.rename_form("sec:one".into(), w, c),
                &["sec:two"],
                "sec:three",
            ),
            (Workspace::replace_project, &["nowhere"], "Words"),
            (
                |s, w, c| s.branch_form("Create", w, c),
                &["no good"],
                "draft",
            ),
        ];
        const SRC: &str = "\\documentclass{report}\n\\begin{document}\n\\section{One}\\label{sec:one}\nWords\n\n\\section{Two}\\label{sec:two}\nSee \\ref{sec:one}\n\\end{document}\n";
        fn settle(cx: &mut VisualTestContext) {
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update(|w, cx| w.simulate_next_frame(cx));
            }
        }
        fn submit(cx: &mut VisualTestContext) {
            let at = cx.debug_bounds("submit-tool").unwrap().center();
            cx.simulate_click(at, Default::default());
            settle(cx);
        }
        for (i, (open, typed, right)) in CASES.iter().enumerate() {
            let dir = project(
                "forms",
                &[
                    ("main.tex", SRC.as_bytes()),
                    ("refs.bib", b"@book{a,title={A}}\n"),
                ],
            );
            let me = ["-c", "user.name=a", "-c", "user.email=a@b.c"];
            for args in [
                &["init", "-q"][..],
                &["commit", "-q", "--allow-empty", "-m", "x"],
            ] {
                let git = std::process::Command::new("git")
                    .arg("-C")
                    .arg(&dir)
                    .args(me)
                    .args(args)
                    .output();
                assert!(git.unwrap().status.success());
            }
            let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
            let [all, copy] = ["cmd-a", "cmd-c"].map(crate::ui::keymap::platform_key);
            ws.update_in(cx, open);
            settle(cx);
            for (n, text) in typed.iter().enumerate() {
                if n > 0 {
                    cx.update(|w, cx| w.press("tab", cx));
                }
                if !text.is_empty() {
                    cx.simulate_keystrokes(&all);
                    cx.simulate_input(text);
                }
            }
            submit(cx);
            assert!(
                cx.debug_bounds("submit-tool").is_some(),
                "form {i} closed with {typed:?}"
            );
            assert!(cx.debug_bounds("form-error").is_some(), "form {i} is mute");
            cx.simulate_keystrokes(&all);
            cx.simulate_keystrokes(&copy);
            let held = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
            assert_eq!(held.as_deref(), typed.last().copied(), "form {i}");
            cx.simulate_input(right);
            settle(cx);
            assert!(cx.debug_bounds("form-error").is_none(), "form {i} keeps on");
            submit(cx);
            // closed, or on to its preview
            assert!(cx.debug_bounds("submit-tool").is_none(), "form {i} is open");
            if right.starts_with(['@', '\\']) {
                let shown = cx.read(|cx| ws.read(cx).doc().unwrap().read(cx).source.clone());
                assert!(shown.contains(right), "form {i}: {shown}");
            }
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
