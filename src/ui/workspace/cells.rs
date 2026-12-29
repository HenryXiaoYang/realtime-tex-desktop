// Edit Cells: a table's cells in a dialog, merged and split, made wider and taller.
use super::*;
use crate::document::{format, scan, table};
use crate::ui::dialog::WindowExt;
use std::ops::Range;

fn contents(text: &str) -> Option<Vec<String>> {
    if let Some((n, body)) = table::multicolumn(text) {
        if n > 256 {
            return None;
        }
        let mut cells = vec![];
        let mut rest = body.as_str();
        while rest.starts_with('{') && cells.len() < n {
            let end = scan::group_close(rest, 0)?;
            cells.push(rest[1..end].to_string());
            rest = &rest[end + 1..];
            if rest.is_empty() {
                break;
            }
            let Some(next) = rest.strip_prefix("\\quad ") else {
                break;
            };
            rest = next;
        }
        if cells.len() == n && rest.is_empty() {
            return Some(cells);
        }
        let mut plain = vec![body];
        plain.resize(n, String::new());
        return Some(plain);
    }
    (!text.contains("\\multicolumn")).then(|| vec![text.to_string()])
}
fn change(text: &str, row: usize, col: usize, action: &str) -> Option<(String, bool)> {
    let t = table::find(text, 0..text.len())?;
    let cells = &t.rows.get(row)?.cells;
    let a = cells.get(col)?.clone();
    let mut new = text.to_owned();
    let mut array = false;
    let column = t.col_of(text, row, col);
    match action {
        "Merge →" => {
            let b = cells.get(col + 1)?.clone();
            if text[a.end..b.start].trim() != "&" || text[a.start..b.end].contains("\\multirow") {
                return None;
            }
            let mut values = contents(&text[a.clone()])?;
            values.extend(contents(&text[b.clone()])?);
            if values.len() > 256
                || values
                    .iter()
                    .any(|s| !scan::balanced(s) || scan::comment_start(s).is_some())
            {
                return None;
            }
            let value = values
                .iter()
                .map(|s| format!("{{{s}}}"))
                .collect::<Vec<_>>()
                .join("\\quad ");
            new.replace_range(
                a.start..b.end,
                &format!("\\multicolumn{{{}}}{{c}}{{{value}}}", values.len()),
            );
        }
        "Split" => {
            let values = contents(&text[a.clone()])?;
            if values.len() < 2 {
                return None;
            }
            new.replace_range(a, &values.join(" & "));
        }
        "Wider" | "Narrower" => {
            let size = (t.col_width(text, column).unwrap_or(72.)
                + if action == "Wider" { 12. } else { -12. })
            .clamp(10., 500.);
            let (edit, packages) = t.set_col_width(text, column, size)?;
            array = packages.contains(&"array");
            new.replace_range(edit.range, &edit.text);
        }
        "Taller" | "Shorter" => {
            let height =
                (t.row_space(text, row) + if action == "Taller" { 3. } else { -3. }).clamp(0., 60.);
            let edit = t.set_row_space(text, row, height)?;
            new.replace_range(edit.range, &edit.text);
        }
        _ => return None,
    }
    let after = table::find(&new, 0..new.len())?;
    (after.rows.len() == t.rows.len() && after.width(&new) == t.width(text) && scan::balanced(&new))
        .then_some((new, array))
}

struct Grid {
    doc: Entity<Doc>,
    original: String,
    range: Range<usize>,
    text: String,
    past: Vec<(String, bool)>,
    selected: (usize, usize),
    array: bool,
    error: bool,
}
impl Workspace {
    pub(super) fn cells(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else {
            return;
        };
        let Some(range) = doc.read(c).tabular_range() else {
            self.status = "Select a tabular table first".into();
            c.notify();
            return;
        };
        Self::open_cells(doc, range, w, c)
    }

    pub(super) fn open_cells(
        doc: Entity<Doc>,
        range: Range<usize>,
        w: &mut Window,
        c: &mut Context<Self>,
    ) {
        let original = doc.read(c).source.clone();
        let text = original[range.clone()].to_string();
        let grid = c.new(|_| Grid {
            doc,
            original,
            range,
            text,
            past: vec![],
            selected: (0, 0),
            array: false,
            error: false,
        });
        widgets::open_dialog(w, c, move |d, _, _| {
            d.w(px(710.)).title("Table Cells").child(grid.clone())
        });
    }
}
/// Between two cells.
const GAP: f32 = 2.;

impl Render for Grid {
    fn render(&mut self, w: &mut Window, c: &mut Context<Self>) -> impl IntoElement {
        let scroll = w.use_keyed_state("cells-scroll", c, |_, _| ScrollHandle::new());
        let scroll = scroll.read(c).clone();
        let theme = c.theme();
        let mut view = div()
            .id("cell-view")
            .max_h((w.viewport_size().height - px(280.)).clamp(px(96.), px(315.)))
            .overflow_scroll()
            .track_scroll(&scroll)
            .reveals_in(&scroll)
            .flex()
            .flex_col()
            .gap(px(GAP));
        let mut info = String::new();
        if let Some(t) = table::find(&self.text, 0..self.text.len()) {
            // shortcut: ↑ and ↓ count cells, so they go aslant past a merged one, until a cell
            // says which column it is in
            let across = t.rows.iter().map(|r| r.cells.len()).max().unwrap_or(1);
            view = view.tools("grid", across);
            for (r, row) in t.rows.iter().enumerate() {
                let mut line = div()
                    .flex()
                    .flex_none()
                    .gap(px(GAP))
                    .h(px(32. + t.row_space(&self.text, r).clamp(0., 60.) as f32));
                for (i, cell) in row.cells.iter().enumerate() {
                    let selected = (r, i) == self.selected;
                    let value = &self.text[cell.clone()];
                    let (n, body) = table::multicolumn(value).unwrap_or((1, value.into()));
                    let col = t.col_of(&self.text, r, i);
                    let width = |j| t.col_width(&self.text, j).unwrap_or(72.).clamp(32., 350.);
                    let size = (0..n.min(256)).map(|k| width(col + k)).sum::<f64>() as f32 * 1.45
                        // a merged cell spans the gaps too
                        + n.saturating_sub(1).min(255) as f32 * GAP;
                    if selected {
                        info = format!(
                            "Row {} · Column {} · Width {} · Extra row space {:.0} pt",
                            r + 1,
                            col + 1,
                            t.col_width(&self.text, col)
                                .map_or("auto".into(), |w| format!("{w:.0} pt")),
                            t.row_space(&self.text, r)
                        )
                    }
                    let name = format!("Row {}, column {}: {body}", r + 1, col + 1);
                    let id = (SharedString::from(format!("cell-{r}")), i);
                    line = line.child(tab::pressable(
                        id,
                        name,
                        div()
                            .id((SharedString::from(format!("cell-{r}")), i))
                            .role(Role::Button)
                            .flex_none()
                            .flex()
                            .items_center()
                            .h_full()
                            .w(px(size))
                            .px_2()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.border)
                            .cursor_pointer()
                            .map(|d| match selected {
                                true => d
                                    .bg(theme.foreground.opacity(0.09))
                                    .border_color(theme.foreground),
                                false => d.hover(|d| d.bg(theme.foreground.opacity(0.04))),
                            })
                            .child(div().truncate().child(body.replace("\\quad ", " ")))
                            .on_click(c.listener(move |s, _, _, c| {
                                s.selected = (r, i);
                                s.error = false;
                                c.notify()
                            })),
                    ));
                }
                view = view.child(line)
            }
        }
        let mut controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .tools("cells", 1);
        for label in ["Merge →", "Split", "Wider", "Narrower", "Taller", "Shorter"] {
            let allowed = change(&self.text, self.selected.0, self.selected.1, label).is_some();
            controls = controls.child(
                Button::new(label)
                    .small()
                    .disabled(!allowed)
                    .label(label)
                    .debug_selector(|| label.into())
                    .on_click(c.listener(move |s, _, _, c| {
                        if let Some((text, array)) =
                            change(&s.text, s.selected.0, s.selected.1, label)
                        {
                            s.past.push((s.text.clone(), s.array));
                            s.text = text;
                            s.array |= array;
                            s.error = false
                        } else {
                            s.error = true
                        }
                        c.notify();
                    })),
            );
        }
        controls = controls.child(div().flex_1()).child(
            Button::new("cells-undo")
                .small()
                .label("Undo")
                .disabled(self.past.is_empty())
                .on_click(c.listener(|s, _, _, c| {
                    if let Some((text, array)) = s.past.pop() {
                        s.text = text;
                        s.array = array;
                        s.error = false;
                        c.notify();
                    }
                })),
        );
        div()
            .text_sm()
            .flex()
            .flex_col()
            .gap_4()
            .child(controls)
            .child(view)
            .child(div().px_1().text_xs().child(info))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .px_1()
                            .text_xs()
                            .text_color(if self.error {
                                theme.danger
                            } else {
                                theme.muted_foreground
                            })
                            .child(if self.error {
                                "This operation is unavailable for the selected cell."
                            } else {
                                "Merge joins the next cell. Sizes affect the column or row."
                            }),
                    )
                    .child(dialog::cancel("cancel-grid"))
                    .child(
                        Button::new("apply-grid")
                            .primary()
                            .label("Apply")
                            .debug_selector(|| "apply-grid".into())
                            .on_click(c.listener(|s, _, w, c| {
                                let mut new = s.original.clone();
                                new.replace_range(s.range.clone(), &s.text);
                                if s.array
                                    && let Some((at, pkg)) = format::add_package(&new, "array")
                                {
                                    new.insert_str(at, &pkg)
                                }
                                s.doc
                                    .update(c, |d, c| d.review_edit(&s.original, &new, w, c));
                                w.close_dialog(c)
                            })),
                    ),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::change;
    /// Merge, Taller, then Apply, in the dialog itself: what the document then holds.
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    fn the_dialog_writes_the_table(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::{project, untouched};
        let src = "\\documentclass{article}\n\\begin{document}\n\\begin{tabular}{lc}\nA & B \\\\\n1 & 2 \\\\\n\\end{tabular}\n\\end{document}\n";
        let dir = project("cells", &[("main.tex", src.as_bytes())]);
        let (ws, cx) = untouched(&dir, Some("main.tex"), cx);
        ws.update_in(cx, |s, w, c| {
            let doc = s.doc().unwrap().clone();
            let end = "\\end{tabular}";
            let range = src.find("\\begin{tabular}").unwrap()..src.find(end).unwrap() + end.len();
            super::Workspace::open_cells(doc, range, w, c)
        });
        for id in ["Merge →", "Taller", "apply-grid"] {
            cx.run_until_parked();
            let at = cx.debug_bounds(id).unwrap().center();
            cx.simulate_click(at, Default::default());
        }
        cx.run_until_parked();
        assert_eq!(
            cx.read(|c| ws.read(c).doc().unwrap().read(c).source.clone()),
            src.replace("A & B \\\\", "\\multicolumn{2}{c}{{A}\\quad {B}} \\\\[3pt]")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn grid_preserves_both_values() {
        let src = r"\begin{tabular}{lcr}A & \textbf{B} & C \\ 1 & 2 & 3 \\ \end{tabular}";
        let (new, _) = change(src, 0, 0, "Merge →").unwrap();
        let (three, _) = change(&new, 0, 0, "Merge →").unwrap();
        assert_eq!(change(&three, 0, 0, "Split").unwrap().0, src);
        assert!(change(src, 1, 2, "Merge →").is_none());
        assert!(change(src, 0, 1, "Wider").unwrap().0.contains("84pt"));
        assert!(change(src, 0, 1, "Taller").unwrap().0.contains("3pt"));
    }
}
