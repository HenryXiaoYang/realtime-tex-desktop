// The points of a graph as a table of x and y, as a spreadsheet has them: Tab goes to the next
// cell, Enter to the one below, and two copied columns go in at the cell with the caret.
use super::*;
use crate::ui::tab::TabExt as _;

/// The most points a graph has.
pub(super) const MOST: usize = 250;
const ROW: f32 = 28.0;

/// The rows, the last one empty for the next point. What a cell holds may not be a number yet.
#[derive(Default)]
pub(super) struct Points {
    pub(super) rows: Vec<[Entity<TextField>; 2]>,
    scroll: ScrollHandle,
    /// The row of each point of the drawing.
    of: Vec<usize>,
    /// The cell that had the keys when it was last drawn.
    at: Option<(usize, usize)>,
    _subs: Vec<Subscription>,
}

/// A coordinate as it is typed or copied: `1.5`, `−2`, and `1,5` where a comma is the point.
fn number(text: &str) -> Option<f32> {
    let text = text.trim().replace('−', "-");
    let text = match text.contains('.') {
        false if text.matches(',').count() == 1 => text.replace(',', "."),
        _ => text,
    };
    let number = text.parse::<f32>().ok()?;
    (number.abs() <= 10000.0).then_some(number)
}

/// The rows of `text`, two numbers each, split as a spreadsheet, a CSV file or a list splits them.
/// A first row of names is left out.
fn columns(text: &str) -> Option<Vec<XY>> {
    let row = |line: &str| {
        let split = |by: fn(char) -> bool| {
            let cells = line.split(by).map(str::trim).filter(|c| !c.is_empty());
            let cells: Option<Vec<_>> = cells.map(number).collect();
            match cells?.as_slice() {
                [x, y] => Some((*x, *y)),
                _ => None,
            }
        };
        split(|c| c == '\t')
            .or_else(|| split(|c| c == ';'))
            .or_else(|| split(|c| c == ','))
            .or_else(|| split(char::is_whitespace))
    };
    let mut lines = text.lines().filter(|l| !l.trim().is_empty()).peekable();
    if lines.peek().is_some_and(|l| row(l).is_none()) {
        lines.next();
    }
    let rows: Vec<XY> = lines.map(row).collect::<Option<_>>()?;
    (!rows.is_empty()).then_some(rows)
}

impl Points {
    /// The row and the column of the cell that has the keys.
    fn at(&self, window: &Window, cx: &App) -> Option<(usize, usize)> {
        self.rows.iter().enumerate().find_map(|(r, row)| {
            let c = row.iter().position(|f| f.read(cx).is_focused(window))?;
            Some((r, c))
        })
    }

    fn texts(&self, row: usize, cx: &App) -> [String; 2] {
        let text = |f: &Entity<TextField>| f.read(cx).text().trim().to_string();
        self.rows[row].each_ref().map(text)
    }

    /// The first cell whose text is no number, or missing: its row and column.
    pub(super) fn wrong(&self, cx: &App) -> Option<(usize, usize)> {
        (0..self.rows.len()).find_map(|r| {
            let texts = self.texts(r, cx);
            if texts.iter().all(|t| t.is_empty()) {
                return None;
            }
            Some((r, texts.iter().position(|t| number(t).is_none())?))
        })
    }
}

impl Designer {
    /// The table made to hold the drawing's points.
    pub(super) fn fill_points(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nodes: Vec<XY> = self.model.nodes.iter().map(|n| n.pos).collect();
        self.points.rows.truncate(nodes.len());
        self.points._subs.truncate(2 * nodes.len());
        for r in 0..=nodes.len() {
            if r == self.points.rows.len() {
                self.new_row(window, cx);
            }
            if let Some((x, y)) = nodes.get(r) {
                self.set_row(r, (*x, *y), cx);
            }
        }
        self.points.of = (0..nodes.len()).collect();
    }

    fn set_row(&mut self, row: usize, (x, y): XY, cx: &mut Context<Self>) {
        for (field, v) in self.points.rows[row].iter().zip([x, y]) {
            // (`1.` and `1,0` stay as they were typed)
            if number(field.read(cx).text()) != Some(v) {
                field.update(cx, |f, cx| f.set_text(v.to_string(), cx));
            }
        }
    }

    fn new_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let row = [(); 2].map(|()| cx.new(|cx| TextField::new(window, cx)));
        for field in &row {
            let sub = cx.subscribe_in(field, window, |s, field, ev: &FieldEvent, window, cx| {
                if *ev == FieldEvent::Change && field.read(cx).is_focused(window) {
                    s.read_points(window, cx)
                }
            });
            self.points._subs.push(sub);
        }
        self.points.rows.push(row);
    }

    /// The drawing made of the rows that hold two numbers.
    fn read_points(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (mut nodes, mut of) = (vec![], vec![]);
        for r in 0..self.points.rows.len() {
            if let [Some(x), Some(y)] = self.points.texts(r, cx).map(|t| number(&t)) {
                nodes.push(Shape {
                    pos: (x, y),
                    kind: Line,
                    label: String::new(),
                });
                of.push(r);
            }
        }
        nodes.truncate(MOST);
        let now = |nodes: &[Shape]| nodes.iter().map(|n| n.pos).collect::<Vec<_>>();
        if now(&nodes) != now(&self.model.nodes) {
            // one step for what is typed in one cell
            if !std::mem::replace(&mut self.typed, true) {
                self.checkpoint();
            }
            self.model.nodes = nodes;
            self.fit();
        }
        self.points.of = of;
        let last = self.points.rows.len() - 1;
        if self.points.texts(last, cx).iter().any(|t| !t.is_empty())
            && self.points.rows.len() <= MOST
        {
            self.new_row(window, cx);
        }
        self.select_row(window, cx);
        cx.notify();
    }

    /// The point of the cell that has the keys is the one selected.
    fn select_row(&mut self, window: &Window, cx: &App) {
        if let Some((row, _)) = self.points.at(window, cx) {
            self.selected = self.points.of.iter().position(|r| *r == row);
        }
    }

    /// As it is drawn: whether the keys have come to another cell.
    pub(super) fn follow_keys(&mut self, window: &Window, cx: &App) {
        let at = self.points.at(window, cx);
        if std::mem::replace(&mut self.points.at, at) != at
            && let Some((row, _)) = at
        {
            self.typed = false;
            self.select_row(window, cx);
            self.points.scroll.scroll_to_item(row);
        }
    }

    /// The point `node`, moved or put on the canvas, in its row.
    pub(super) fn show_point(&mut self, node: usize, window: &mut Window, cx: &mut Context<Self>) {
        if node == self.points.of.len() {
            let empty = |r: &usize| self.points.texts(*r, cx).iter().all(|t| t.is_empty());
            let row = (0..self.points.rows.len()).find(empty);
            let row = row.unwrap_or_else(|| {
                self.new_row(window, cx);
                self.points.rows.len() - 1
            });
            self.points.of.push(row);
            if row + 1 == self.points.rows.len() {
                self.new_row(window, cx);
            }
        }
        let row = self.points.of[node];
        self.set_row(row, self.model.nodes[node].pos, cx);
        self.points.scroll.scroll_to_item(row);
    }

    /// The row of `node` taken out.
    pub(super) fn remove_row(&mut self, node: usize) {
        let row = self.points.of.remove(node);
        self.points.rows.remove(row);
        self.points._subs.drain(2 * row..2 * row + 2);
        for r in self.points.of.iter_mut().filter(|r| **r > row) {
            *r -= 1;
        }
    }

    /// Copied columns put in from the caret's row down. False: it is not columns.
    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((row, _)) = self.points.at(window, cx) else {
            return false;
        };
        let text = cx.read_from_clipboard().and_then(|c| c.text());
        let Some(columns) = text.as_deref().and_then(columns) else {
            return false;
        };
        for (r, pos) in (row..=MOST).zip(columns) {
            if r == self.points.rows.len() {
                self.new_row(window, cx);
            }
            self.set_row(r, pos, cx);
        }
        self.typed = false;
        self.read_points(window, cx);
        self.typed = false;
        true
    }

    fn table_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((row, column)) = self.points.at(window, cx) else {
            return;
        };
        let to = match ev.keystroke.key.as_str() {
            "v" if ev.keystroke.modifiers.secondary(cx) && self.paste(window, cx) => row,
            "enter" if ev.keystroke.modifiers.secondary(cx) => {
                cx.stop_propagation();
                return self.insert(window, cx);
            }
            "enter" | "down" => (row + 1).min(self.points.rows.len() - 1),
            "up" => row.saturating_sub(1),
            _ => return,
        };
        cx.stop_propagation();
        let field = self.points.rows[to][column].clone();
        focus(&field, window, cx);
        field.update(cx, |f, cx| f.select_all(cx));
    }

    pub(super) fn points_table(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let at = self.points.at(window, cx);
        let selected = self.selected.map(|n| self.points.of[n]);
        let head = |name: &'static str| div().flex_1().px_2().child(name);
        let rows = self.points.rows.iter().enumerate().map(|(r, row)| {
            let texts = self.points.texts(r, cx);
            let empty = texts.iter().all(|t| t.is_empty());
            div()
                .flex()
                .flex_none()
                .h(px(ROW))
                .border_b_1()
                .border_color(theme.border)
                .when(selected == Some(r), |d| {
                    d.bg(theme.foreground.opacity(0.05))
                })
                .children(row.iter().enumerate().map(|(c, field)| {
                    let here = at == Some((r, c));
                    // (one still to come is not wrong yet)
                    let wrong = !empty
                        && number(&texts[c]).is_none()
                        && (!texts[c].is_empty() || at.is_none_or(|(row, _)| row != r));
                    let pressed = field.clone();
                    div()
                        .debug_selector(move || format!("point-{r}-{c}"))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .px_2()
                        .when(c == 1, |d| d.border_l_1().border_color(theme.border))
                        .when(here || wrong, |d| {
                            d.relative().child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded(px(5.0))
                                    .border_1()
                                    .border_color(match wrong {
                                        true => theme.danger,
                                        false => theme.foreground.opacity(0.6),
                                    }),
                            )
                        })
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                            if !window.default_prevented() {
                                window.prevent_default();
                                pressed.update(cx, |f, cx| f.press(ev, window, cx));
                            }
                        })
                        .child(div().w_full().overflow_hidden().child(crate::ui::tab::seen(
                            ("point", r * 2 + c),
                            beui::field::field(field).aria_label(format!(
                                "{}, row {}",
                                ["x", "y"][c],
                                r + 1
                            )),
                        )))
                }))
        });
        div()
            .w(px(156.0))
            .flex_none()
            .flex()
            .flex_col()
            .rounded(px(12.0))
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .text_xs()
            .capture_key_down(cx.listener(Self::table_key))
            .child(
                div()
                    .flex()
                    .py_1p5()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_color(theme.muted_foreground)
                    .child(head("x"))
                    .child(head("y")),
            )
            .child(
                div()
                    .id("points")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.points.scroll)
                    .reveals_in(&self.points.scroll)
                    .children(rows),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{columns, number};

    #[test]
    fn columns_are_read_as_they_are_copied() {
        let two = Some(vec![(1.0, 2.5), (3.0, -4.0)]);
        for text in [
            "1\t2.5\n3\t-4\n",
            "x\ty\n1\t2,5\r\n3\t−4",
            "1;2,5\n3;-4",
            "1,2.5\n3,-4",
            "1 2.5\n\n3 -4",
        ] {
            assert_eq!(columns(text), two, "{text}");
        }
        for text in ["", "5", "1\t2\t3", "1\t2\nx\t3", "a b"] {
            assert_eq!(columns(text), None, "{text}");
        }
        assert_eq!(number("10001"), None);
        assert_eq!(number("NaN"), None);
    }
}
