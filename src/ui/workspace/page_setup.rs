// The sidebar's page setup, shown with the document's other settings when nothing is selected: the
// paper with its margins drawn to scale, and the packages the preamble loads, to remove or add.
// Below them, the preamble's source itself, for custom macros and what the controls do not cover.
use super::*;
use crate::document::element::Field;
use crate::document::preamble::{self, PageShape};
use crate::ui::editor::PACKAGES;
use crate::ui::tab;
use beui::combobox::{Combobox, ComboboxItem};
use gpui_kit::component::input::Editor;

/// What is known of the packages to add.
#[derive(Default)]
pub(super) struct Packages {
    query: String,
    /// Whether the TeX installation or the project has each asked for.
    there: std::collections::HashMap<String, bool>,
    task: Option<Task<()>>,
}

/// The box the paper is drawn in (px).
const DRAW_W: f32 = 132.0;
const DRAW_H: f32 = 150.0;

/// The margin fields the page setup shows itself, so the sidebar's field list leaves them out.
pub(super) const MARGIN_KEYS: [&str; 5] = ["margin", "top", "bottom", "left", "right"];

impl Workspace {
    /// The paper drawn to scale with its text area, then the margin fields.
    pub(super) fn page_setup(&self, fields: &[Field], cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let heading = div()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .child("Margins");
        let class = self
            .setup(cx)
            .and_then(|(_, src)| preamble::sets_margins(src));
        if let Some(class) = class {
            return div()
                .flex()
                .flex_col()
                .gap_1()
                .child(heading)
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(format!("Set by {class}")),
                )
                .into_any_element();
        }
        let PageShape {
            width,
            height,
            margins: [top, bottom, left, right],
        } = preamble::page_shape(fields);
        let scale = (DRAW_W / width).min(DRAW_H / height);
        let mm = |v: f32| px(v * scale);
        let field = |key: &str| fields.iter().find(|f| f.key == key);
        let cell = |key: &str, cx: &mut Context<Self>| {
            div()
                .flex_1()
                .min_w_0()
                .children(field(key).map(|f| self.inspector_field(f, fields, cx)))
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("page-shape")
                            .relative()
                            .w(mm(width))
                            .h(mm(height))
                            .bg(crate::ui::palette::paper(crate::ui::palette::dark_pages(
                                cx,
                            )))
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                div()
                                    .absolute()
                                    .left(mm(left))
                                    .right(mm(right))
                                    .top(mm(top))
                                    .bottom(mm(bottom))
                                    .border_1()
                                    .border_dashed()
                                    .border_color(theme.muted_foreground.opacity(0.7))
                                    .bg(theme.link.opacity(0.08)),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{width:.0} × {height:.0} mm")),
                    ),
            )
            .children(field("margin").map(|f| self.inspector_field(f, fields, cx)))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(cell("top", cx))
                    .child(cell("bottom", cx)),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(cell("left", cx))
                    .child(cell("right", cx)),
            )
            .into_any_element()
    }

    /// Asks the TeX installation, once each, which packages it has: those listed, `names` and the
    /// one typed.
    fn look_for_packages(&mut self, names: &[String], cx: &mut Context<Self>) {
        let packages = &self.inspector.packages;
        let listed = PACKAGES.iter().map(|p| p.to_string());
        let ask = listed.chain(names.iter().cloned());
        let ask = ask.chain(
            [packages.query.clone()]
                .into_iter()
                .filter(|q| crate::engine::packages::is_package_name(q)),
        );
        let ask: Vec<String> = ask.filter(|n| !packages.there.contains_key(n)).collect();
        if ask.is_empty() || packages.task.is_some() {
            return;
        }
        let dir = self.root.clone();
        let job = cx.background_executor().spawn(async move {
            let files: Vec<String> = ask.iter().map(|n| format!("{n}.sty")).collect();
            let files: Vec<&str> = files.iter().map(String::as_str).collect();
            let found = crate::engine::kpsewhich_all(&files);
            // (with no TeX there is nothing to say of any)
            let none = found.is_empty() && crate::engine::kpsewhich("article.cls").is_none();
            let there = |file: &str| none || found.contains_key(file) || dir.join(file).is_file();
            let there: Vec<bool> = files.iter().map(|f| there(f)).collect();
            ask.into_iter().zip(there).collect::<Vec<_>>()
        });
        self.inspector.packages.task = Some(cx.spawn(async move |this, cx| {
            let there = job.await;
            let _ = this.update(cx, |this, cx| {
                this.inspector.packages.task = None;
                this.inspector.packages.there.extend(there);
                cx.notify();
            });
        }));
    }

    /// The packages the preamble loads, each with a button to remove it, and a list to add one
    /// from, or any other by its name. Those that the TeX installation does not have say so.
    pub(super) fn package_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let names = self
            .setup(cx)
            .map_or(vec![], |(_, src)| preamble::packages(src));
        self.look_for_packages(&names, cx);
        let packages = &self.inspector.packages;
        let missing = |name: &str| packages.there.get(name) == Some(&false);
        let missing_note = || {
            div()
                .text_xs()
                .text_color(theme.danger)
                .child("Not installed")
        };
        let rows = names.iter().enumerate().map(|(i, name)| {
            let tip = format!("Stop loading {name}");
            let (package, name) = (name.clone(), name.clone());
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .truncate()
                        .child(name.clone()),
                )
                .when(missing(&name), |d| d.child(missing_note()))
                .child(
                    Button::new(("insp-package-remove", i))
                        .icon(Icon::default().path("icons/x.svg"))
                        .ghost()
                        .xsmall()
                        .aside()
                        .tip(tip)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(doc) = this.doc().cloned() {
                                this.change_setup(&doc, window, cx, |d, cx| {
                                    d.remove_package(&package, cx)
                                });
                            }
                        })),
                )
        });
        let typed = packages.query.trim().to_string();
        let other = crate::engine::packages::is_package_name(&typed)
            && !PACKAGES.contains(&typed.as_str())
            && !names.contains(&typed);
        let listed = PACKAGES.iter().map(|p| p.to_string());
        let listed = listed
            .filter(|p| !names.contains(p))
            .chain(other.then_some(typed));
        let entries = listed.map(|name| {
            let missing = missing(&name);
            let danger = theme.danger;
            ComboboxItem::new(name.clone()).content(move |_, _| {
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(div().truncate().child(name))
                    .when(missing, |d| {
                        d.child(div().text_xs().text_color(danger).child("Not installed"))
                    })
            })
        });
        let (weak, asked) = (cx.weak_entity(), cx.weak_entity());
        let add = Combobox::new("insp-package")
            .aria_label("Add a package")
            .placeholder("Add a package")
            .empty("Letters, digits, - and _ only")
            .entries(entries.collect::<Vec<_>>())
            .value(None::<SharedString>)
            .filter(|name, query, _| {
                name.contains(&query.trim().to_lowercase()) || name == query.trim()
            })
            .on_query_change(move |query, _, cx| {
                let _ = asked.update(cx, |this, cx| {
                    this.inspector.packages.query = query.to_string();
                    cx.notify();
                });
            })
            .on_change(move |name, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.inspector.packages.query.clear();
                    if let Some(doc) = this.doc().cloned() {
                        this.change_setup(&doc, window, cx, |d, cx| d.add_package(name, cx));
                    }
                });
            })
            .h(px(28.0))
            .min_w_0()
            .pl_3p5()
            .pr_3()
            .text_size(px(12.0));
        let field = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Packages"),
            )
            .children(rows)
            .child(self.wanted_field(
                "insp-package",
                div().child(tab::list("insp-package", add)),
                cx,
            ));
        field.into_any_element()
    }

    /// The preamble's source in an editor: the one place it is edited as text (the pages have no
    /// strip for it). What the controls above, undo or a reload change in the source goes back
    /// in, even while it is typed in.
    pub(super) fn preamble_source(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let doc = self.doc()?;
        let main = self.setup(cx)?.0.to_string();
        if main != doc.read(cx).path {
            return Some(
                Button::new("open-main")
                    .label(format!("Edit Preamble in {main}"))
                    .outline()
                    .small()
                    .debug_selector(|| "open-main".into())
                    .on_click(cx.listener(move |this, _, w, cx| this.open(main.clone(), w, cx)))
                    .into_any_element(),
            );
        }
        doc.update(cx, |d, cx| d.refresh_preamble_editor(window, cx));
        let state = doc.read(cx).preamble_editor().0;
        let theme = cx.theme().clone();
        let st = crate::ui::settings::AppSettings::get(cx);
        let (family, fs) = (st.source_family(), st.source_font_size as f32 * 0.9);
        Some(
            // (a Tab in it is the LaTeX's: F6 comes to it and goes on)
            tab::region("preamble")
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Preamble"),
                )
                .child(tab::seen("preamble",
                    div()
                        .h(px(220.0))
                        .border_1()
                        .border_color(theme.border)
                        .rounded(px(14.0))
                        .overflow_hidden()
                        .child(
                            Editor::new(&state)
                                .aria_label("Preamble")
                                .appearance(false)
                                .bordered(false)
                                .font_family(family)
                                .text_size(px(fs))
                                .h_full(),
                        ),
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("Everything before \\begin{document}: custom macros, and what the controls above do not cover."),
                )
                .into_any_element(),
        )
    }
}
