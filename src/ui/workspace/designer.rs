// The Diagram and Graph dialogs: shapes and arrows drawn by hand as TikZ, functions and points as a
// pgfplots graph, and one made here before opened again.
mod function;
mod points;
use super::*;
use crate::document::scan::escape;
use crate::ui::controls::{focus, keep_focus};
use crate::ui::dialog::WindowExt;
use function::Function;
use serde::{Deserialize, Serialize};
use std::cell::Cell;

const HEIGHT: f32 = 260.;
type XY = (f32, f32);
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Tool {
    Box,
    Circle,
    Round,
    Arrow,
    Line,
    Scatter,
    Bars,
}
use Tool::*;
impl Tool {
    fn name(self) -> &'static str {
        match self {
            Box => "Rectangle",
            Circle => "Circle",
            Round => "Rounded",
            Arrow => "Connect",
            Line => "Line",
            Scatter => "Scatter",
            Bars => "Bars",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Shape {
    pos: XY,
    kind: Tool,
    label: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Drawing {
    plot: bool,
    tool: Tool,
    nodes: Vec<Shape>,
    edges: Vec<(usize, usize)>,
    x: String,
    y: String,
    grid: bool,
    /// A graph of this in place of its points. Drawings from before there were any are written as
    /// they were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    function: Option<Function>,
}
impl Drawing {
    fn new(plot: bool) -> Self {
        Self {
            plot,
            tool: if plot { Line } else { Box },
            nodes: if plot {
                [(0., 1.), (1., 3.), (2., 2.), (3., 5.), (4., 4.)]
                    .into_iter()
                    .map(|pos| Shape {
                        pos,
                        kind: Line,
                        label: String::new(),
                    })
                    .collect()
            } else {
                vec![]
            },
            edges: vec![],
            x: "x".into(),
            y: "y".into(),
            grid: true,
            function: None,
        }
    }
    /// How wide it is drawn: a table of points stands beside it.
    fn width(&self) -> f32 {
        match self.plot && self.function.is_none() {
            true => 470.,
            false => 560.,
        }
    }
    fn remove(&mut self, i: usize) {
        self.nodes.remove(i);
        self.edges.retain(|&(a, b)| a != i && b != i);
        for (a, b) in &mut self.edges {
            *a -= usize::from(*a > i);
            *b -= usize::from(*b > i);
        }
    }
    fn limits(&self) -> [f32; 4] {
        if !self.plot {
            return [0., 10., 0., 5.];
        }
        if let Some(f) = &self.function {
            return f.curve().map_or([-1., 1., -1., 1.], |c| {
                let ends = [c.points[0].0, c.points[c.points.len() - 1].0];
                let [a, b] = ends.map(|v| v as f32);
                let [low, high] = [&c.low, &c.high].map(|v| v.parse().unwrap_or(0.));
                [a, b, low, high]
            });
        }
        let mut r = [0f32; 4];
        for n in &self.nodes {
            let (x, y) = n.pos;
            r = [r[0].min(x), r[1].max(x), r[2].min(y), r[3].max(y)]
        }
        for i in [0, 2] {
            let pad = ((r[i + 1] - r[i]) * 0.1).max(0.1);
            r[i] -= pad;
            r[i + 1] += pad
        }
        r
    }
    fn tex(&self) -> String {
        let mut out = String::from("\\begin{tikzpicture}\n");
        if self.plot {
            let style = match self.tool {
                Scatter => "only marks",
                Bars => "ybar,bar width=6pt,mark=none",
                _ => "mark=*",
            };
            let grid = if self.grid { "major" } else { "none" };
            let (range, plot) = match &self.function {
                Some(f) => f.tex().unwrap_or_default(),
                None => {
                    let [a, b, c, d] = self.limits();
                    let mut plot = format!("\\addplot[blue,thick,{style}] coordinates {{\n");
                    for n in &self.nodes {
                        plot += &format!("  ({},{})\n", n.pos.0, n.pos.1)
                    }
                    (
                        format!("xmin={a},xmax={b},ymin={c},ymax={d}"),
                        plot + "};\n",
                    )
                }
            };
            out += &format!(
                "\\begin{{axis}}[width=10cm,height=6cm,xlabel={{{}}},ylabel={{{}}},grid={grid},{range}]\n{plot}\\end{{axis}}\n",
                escape(&self.x),
                escape(&self.y)
            );
        } else {
            for (i, n) in self.nodes.iter().enumerate() {
                let shape = match n.kind {
                    Circle => "circle,minimum size=1cm",
                    Round => "rounded corners=5pt,minimum width=1.5cm",
                    _ => "rectangle,minimum width=1.5cm",
                };
                out += &format!(
                    "\\node[draw=blue!70!black,fill=blue!6,minimum height=0.8cm,{shape}] (v{i}) at ({},{}) {{{}}};\n",
                    n.pos.0,
                    n.pos.1,
                    escape(&n.label)
                );
            }
            for (a, b) in &self.edges {
                out += &format!("\\draw[->,thick] (v{a}) -- (v{b});\n")
            }
        }
        out += "\\end{tikzpicture}";
        out
    }
}

fn screen([a, b, c, d]: [f32; 4], width: f32, (x, y): XY) -> XY {
    ((x - a) / (b - a) * width, (d - y) / (d - c) * HEIGHT)
}
fn world([a, b, c, d]: [f32; 4], width: f32, (x, y): XY) -> XY {
    let round = |v: f32| (v * 100.).round() / 100.;
    (
        round(a + (b - a) * (x / width).clamp(0., 1.)),
        round(d - (d - c) * (y / HEIGHT).clamp(0., 1.)),
    )
}

struct Designer {
    doc: Entity<Doc>,
    model: Drawing,
    limits: [f32; 4],
    selected: Option<usize>,
    drag: Option<usize>,
    drag_saved: bool,
    deselect_on_click: bool,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The label of the shape, on the canvas.
    entry: Entity<TextField>,
    points: points::Points,
    /// y, from and to of the function.
    function: [Entity<TextField>; 3],
    /// The step that takes back what is being typed is kept.
    typed: bool,
    /// The last curve that could be drawn, for while the formula is not whole.
    curve: Vec<(f64, f64)>,
    x: Entity<TextField>,
    y: Entity<TextField>,
    error: String,
    past: Vec<Drawing>,
    target: Option<(std::ops::Range<usize>, String)>,
    _subs: Vec<Subscription>,
}

// Only offer updates for our own unmodified output. Hand edits must survive.
fn stored(d: &Drawing) -> String {
    let meta = serde_json::to_string(d)
        .unwrap_or_default()
        .replace('^', "\\u005e");
    format!("{}\n% RTD drawing {meta}", d.tex())
}
fn existing(src: &str, at: usize, plot: bool) -> Option<(Drawing, std::ops::Range<usize>)> {
    let after = src.get(at..)?;
    let start = if after.starts_with("\\begin{tikzpicture}") {
        at
    } else {
        src.get(..at)?.rfind("\\begin{tikzpicture}")?
    };
    let marker = "\n% RTD drawing ";
    let pos = src[start..].find(marker)? + start + marker.len();
    let end = pos + src[pos..].lines().next()?.len();
    if at > end || end - start > 150000 {
        return None;
    }
    let d: Drawing = serde_json::from_str(&src[pos..end]).ok()?;
    if d.plot != plot
        || d.nodes.len() > points::MOST
        || d.nodes.is_empty() == d.function.is_none()
        || d.function.as_ref().is_some_and(|f| f.curve().is_err())
        || d.edges
            .iter()
            .any(|&(a, b)| a >= d.nodes.len() || b >= d.nodes.len() || a == b)
        || d.nodes
            .iter()
            .any(|n| n.pos.0.abs() > 10000. || n.pos.1.abs() > 10000.)
        || stored(&d) != src[start..end]
    {
        return None;
    }
    Some((d, start..end))
}
impl Workspace {
    pub(super) fn designer(&mut self, plot: bool, w: &mut Window, c: &mut Context<Self>) {
        let source_box = self.doc().and_then(|doc| doc.read(c).box_at());
        let Some(doc) = self.review_doc(w, c) else {
            return;
        };
        let d = doc.read(c);
        let at = source_box.unwrap_or_else(|| d.review_anchor(c).start);
        let (model, target) =
            if let Some((m, r)) = existing(&d.source, at, plot).filter(|_| !d.in_blank()) {
                (m, Some((r.clone(), d.source[r].to_string())))
            } else {
                (Drawing::new(plot), None)
            };
        let design = c.new(|c| Designer::new(doc, model, target, w, c));
        // the function, or the first point
        let first = {
            let d = design.read(c);
            let row = d.points.rows.first().map(|row| &row[0]);
            let field = d.model.function.as_ref().map(|_| &d.function[0]);
            field.or(row).filter(|_| plot).cloned()
        };
        w.open_dialog(c, move |dialog, _, _| {
            let dialog = match &first {
                Some(field) => dialog.opens_on(field),
                None => dialog,
            };
            dialog
                .title(if plot { "Graph · PGFPlots" } else { "Diagram" })
                .w(px(694.))
                .child(design.clone())
        });
    }
}
impl Designer {
    fn new(
        doc: Entity<Doc>,
        mut model: Drawing,
        target: Option<(std::ops::Range<usize>, String)>,
        w: &mut Window,
        c: &mut Context<Self>,
    ) -> Self {
        let input = |value: String, w: &mut Window, c: &mut Context<Self>| {
            c.new(|c| TextField::new(w, c).with_text(value))
        };
        let limits = model.limits();
        let given = model.function.clone().unwrap_or(Function {
            y: "sin(x)".into(),
            from: "-6".into(),
            to: "6".into(),
        });
        let function = [given.y, given.from, given.to].map(|v| input(v, w, c));
        let (entry, x, y) = (
            input("A".into(), w, c),
            input(model.x.clone(), w, c),
            input(model.y.clone(), w, c),
        );
        // (the points to go on with, should it be made one of points)
        if model.function.is_some() {
            model.nodes = Drawing::new(true).nodes;
        }
        let mut subs = vec![];
        if model.plot {
            for (i, field) in function.iter().chain([&x, &y]).enumerate() {
                subs.push(c.subscribe_in(
                    field,
                    w,
                    move |s, field, ev: &FieldEvent, w, c| match ev {
                        FieldEvent::Focus => s.typed = false,
                        FieldEvent::Submit => s.insert(w, c),
                        FieldEvent::Change => {
                            let text = field.read(c).text().to_string();
                            s.set_text(i, text);
                            c.notify();
                        }
                        _ => {}
                    },
                ));
            }
        }
        let mut designer = Self {
            doc,
            limits,
            model,
            entry,
            points: Default::default(),
            function,
            typed: false,
            curve: vec![],
            x,
            y,
            target,
            selected: None,
            drag: None,
            drag_saved: false,
            deselect_on_click: false,
            bounds: Default::default(),
            past: vec![],
            error: String::new(),
            _subs: subs,
        };
        if designer.model.plot {
            designer.fill_points(w, c);
        }
        designer.fit();
        designer
    }
    /// What the fields y, from, to, x axis and y axis (`i`) set, made `text`.
    fn set_text(&mut self, i: usize, text: String) {
        let mut new = self.model.clone();
        match (i, &mut new.function) {
            (3, _) => new.x = text,
            (4, _) => new.y = text,
            (_, Some(f)) => *f.field(i) = text,
            _ => return,
        }
        if (&new.x, &new.y, &new.function) == (&self.model.x, &self.model.y, &self.model.function) {
            return;
        }
        if !std::mem::replace(&mut self.typed, true) {
            self.checkpoint();
        }
        self.model = new;
        self.fit();
    }
    /// The axes made to hold what is drawn. A formula that is not right yet leaves the last ones.
    fn fit(&mut self) {
        match self.model.function.as_ref().map(Function::curve) {
            Some(Ok(curve)) => self.curve = curve.points,
            Some(Err(_)) => return,
            None => {}
        }
        self.limits = self.model.limits();
    }
    /// A graph of points, or of a function.
    fn set_kind(&mut self, function: bool, w: &mut Window, c: &mut Context<Self>) {
        if function == self.model.function.is_some() {
            return;
        }
        self.checkpoint();
        self.selected = None;
        self.model.function = function.then(|| {
            let [y, from, to] = self
                .function
                .each_ref()
                .map(|f| f.read(c).text().to_string());
            Function { y, from, to }
        });
        self.fit();
        if function {
            let y = self.function[0].clone();
            w.defer(c, move |w, c| {
                focus(&y, w, c);
                y.update(c, |y, c| y.select_all(c));
            });
        }
        c.notify();
    }
    fn undo(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let Some(model) = self.past.pop() else { return };
        self.model = model;
        self.selected = None;
        self.drag = None;
        self.typed = false;
        self.fit();
        self.error.clear();
        if self.model.plot {
            self.fill_points(w, c);
            let f = self.model.function.clone();
            let texts = f.map(|f| [f.y, f.from, f.to]);
            let fields = self.function.iter().zip(texts.into_iter().flatten());
            let axes = [&self.x, &self.y]
                .into_iter()
                .zip([&self.model.x, &self.model.y]);
            for (field, text) in fields.chain(axes.map(|(f, t)| (f, t.clone()))) {
                field.update(c, |i, c| i.set_text(text, c));
            }
        }
        c.notify()
    }
    fn checkpoint(&mut self) {
        if self.past.len() == 40 {
            self.past.remove(0);
        }
        self.past.push(self.model.clone());
        self.error.clear();
    }
    fn local(&self, p: Point<Pixels>) -> XY {
        let o = self.bounds.get().origin;
        (f32::from(p.x - o.x), f32::from(p.y - o.y))
    }
    /// What the canvas changed, in the table or the label.
    fn sync(&mut self, w: &mut Window, c: &mut Context<Self>) {
        let Some(i) = self.selected else { return };
        if self.model.plot {
            return self.show_point(i, w, c);
        }
        let text = self.model.nodes[i].label.clone();
        self.entry.update(c, |s, c| s.set_text(text, c));
    }
    fn press(&mut self, e: &MouseDownEvent, w: &mut Window, c: &mut Context<Self>) {
        if self.model.function.is_some() {
            return;
        }
        let (x, y) = self.local(e.position);
        let width = self.model.width();
        let hit = self.model.nodes.iter().rposition(|n| {
            let (a, b) = screen(self.limits, width, n.pos);
            if self.model.plot {
                (a - x).hypot(b - y) < 10.
            } else {
                (a - x).abs() < 40. && (b - y).abs() < 22.
            }
        });
        self.error.clear();
        self.deselect_on_click = false;
        if self.model.tool == Arrow {
            match (self.selected.take(), hit) {
                (None, start) => self.selected = start,
                (Some(a), Some(b)) if a != b && !self.model.edges.contains(&(a, b)) => {
                    self.checkpoint();
                    self.model.edges.push((a, b));
                }
                _ => {}
            }
        } else if let Some(i) = hit {
            // Defer checkpoint until the node actually moves so plain selection clicks don't pollute Undo.
            self.deselect_on_click = !self.model.plot && self.selected == Some(i);
            self.selected = Some(i);
            self.drag = Some(i);
            self.drag_saved = false;
        } else if self.model.nodes.len() < points::MOST {
            self.checkpoint();
            let label = if self.model.plot {
                String::new()
            } else {
                self.entry.read(c).text().chars().take(64).collect()
            };
            self.model.nodes.push(Shape {
                pos: world(self.limits, width, (x, y)),
                kind: self.model.tool,
                label,
            });
            self.selected = Some(self.model.nodes.len() - 1);
            self.drag = self.selected;
            self.drag_saved = true;
        }
        self.sync(w, c);
        c.notify()
    }
    /// The label in the field, on the shape selected.
    fn apply(&mut self, c: &mut Context<Self>) {
        if let Some(i) = self.selected {
            self.checkpoint();
            let text = self.entry.read(c).text();
            self.model.nodes[i].label = text.chars().take(64).collect();
        }
        c.notify();
    }
    /// Whether it can go in as it is.
    fn ready(&self, c: &App) -> bool {
        match &self.model.function {
            Some(f) => f.curve().is_ok(),
            None if self.model.plot => {
                !self.model.nodes.is_empty() && self.points.wrong(c).is_none()
            }
            None => !self.model.nodes.is_empty(),
        }
    }
    fn insert(&mut self, w: &mut Window, c: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.sync(w, c);
        }
        if !self.model.plot {
            self.apply(c);
        }
        if !self.ready(c) {
            return;
        }
        // (a function is what is drawn, not the points it could go back to)
        if self.model.function.is_some() {
            self.model.nodes.clear();
        }
        let tex = stored(&self.model);
        let ok = self.doc.update(c, |d, c| {
            if let Some((r, expected)) = &self.target {
                if d.source.get(r.clone()) != Some(expected) {
                    return false;
                }
                let old = d.source.clone();
                let mut new = old.clone();
                new.replace_range(r.clone(), &tex);
                d.review_edit(&old, &new, w, c);
                d.source == new
            } else {
                d.insert_block(
                    &tex,
                    if self.model.plot {
                        &["pgfplots"]
                    } else {
                        &["tikz"]
                    },
                    c,
                );
                true
            }
        });
        if ok {
            w.close_dialog(c)
        } else {
            self.error = "Document changed. Reopen the designer.".into();
            c.notify()
        }
    }
}
impl Render for Designer {
    fn render(&mut self, w: &mut Window, c: &mut Context<Self>) -> impl IntoElement {
        self.follow_keys(w, c);
        let table =
            (self.model.plot && self.model.function.is_none()).then(|| self.points_table(w, c));
        let d = &self.model;
        let theme = c.theme();
        let width = d.width();
        let curve = d.function.as_ref().map(Function::curve);
        let tools: &[Tool] = if d.plot {
            &[Line, Scatter, Bars]
        } else {
            &[Box, Circle, Round, Arrow]
        };
        let names: Vec<_> = tools.iter().map(|t| (t.name(), None, t.name())).collect();
        let weak = c.entity().downgrade();
        let pick = move |name, _: &mut Window, c: &mut App| {
            let _ = weak.update(c, |s, c| {
                let Some(tool) = tools.iter().find(|t| t.name() == name) else {
                    return;
                };
                s.model.tool = *tool;
                s.selected = None;
                s.drag = None;
                c.notify()
            });
        };
        let tools = widgets::segmented("drawing-tool", &names, d.tool.name(), Rc::new(pick));
        let weak = c.entity().downgrade();
        let kinds = d.plot.then(|| {
            let kind = move |kind, w: &mut Window, c: &mut App| {
                let _ = weak.update(c, |s, c| s.set_kind(kind == "Function", w, c));
            };
            let now = if d.function.is_some() {
                "Function"
            } else {
                "Points"
            };
            let kinds = [("Points", None, "Points"), ("Function", None, "Function")];
            keep_focus(div().child(widgets::segmented(
                "drawing-kind",
                &kinds,
                now,
                Rc::new(kind),
            )))
        });
        let mut actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .children(kinds)
            // (a function is a line)
            .when(d.function.is_none(), |a| {
                a.child(keep_focus(div().child(tools)))
            });
        actions = actions
            .child(
                Button::new("drawing-grid")
                    .small()
                    .label(if d.plot { "Grid" } else { "Preview Grid" })
                    .selected(d.grid)
                    .on_click(c.listener(|s, _, _, c| {
                        s.model.grid = !s.model.grid;
                        c.notify()
                    })),
            )
            .when(!d.plot, |a| {
                a.child(
                    Button::new("drawing-clear-edges")
                        .small()
                        .label("Clear Arrows")
                        .disabled(d.edges.is_empty())
                        .on_click(c.listener(|s, _, _, c| {
                            if !s.model.edges.is_empty() {
                                s.checkpoint();
                                s.model.edges.clear();
                                c.notify();
                            }
                        })),
                )
            })
            .child(div().flex_1())
            .child(
                // icons: the row has to fit the smallest window
                Button::new("drawing-undo")
                    .small()
                    .icon(Icon::default().path("icons/undo.svg"))
                    .tip("Undo")
                    .disabled(self.past.is_empty())
                    .on_click(c.listener(|s, _, w, c| s.undo(w, c))),
            )
            // (a function has no points to take out)
            .when(d.function.is_none(), |a| {
                a.child(
                    Button::new("drawing-delete")
                        .small()
                        .icon(Icon::default().path("icons/trash.svg"))
                        .tip("Remove")
                        .disabled(self.selected.is_none())
                        .on_click(c.listener(|s, _, _, c| {
                            if let Some(i) = s.selected.take() {
                                s.drag = None;
                                s.checkpoint();
                                s.model.remove(i);
                                if s.model.plot {
                                    s.remove_row(i);
                                }
                                c.notify()
                            }
                        })),
                )
            });
        let points: Vec<_> = match &curve {
            Some(_) => {
                let points = self.curve.iter().map(|p| (p.0 as f32, p.1 as f32));
                points.map(|p| screen(self.limits, width, p)).collect()
            }
            None => {
                let nodes = d.nodes.iter();
                nodes.map(|n| screen(self.limits, width, n.pos)).collect()
            }
        };
        let mut segments = Vec::new();
        let mut background = Vec::new();
        if d.grid {
            for i in 0..=10 {
                let x = i as f32 * width / 10.;
                background.push(((x, 0.), (x, HEIGHT)))
            }
            for i in 0..=5 {
                let y = i as f32 * HEIGHT / 5.;
                background.push(((0., y), (width, y)))
            }
        }
        let mut axes = Vec::new();
        if d.plot {
            let (x, y) = screen(self.limits, width, (0., 0.));
            if (0. ..=HEIGHT).contains(&y) {
                axes.push(((0., y), (width, y)))
            }
            if (0. ..=width).contains(&x) {
                axes.push(((x, 0.), (x, HEIGHT)))
            }
            if d.tool == Line || curve.is_some() {
                segments.extend(points.windows(2).map(|p| (p[0], p[1])))
            }
            if d.tool == Bars && curve.is_none() {
                segments.extend(points.iter().map(|&(a, b)| ((a, y), (a, b))))
            }
        } else {
            for &(a, b) in &d.edges {
                let ((x, y), (u, v)) = (points[a], points[b]);
                let len = (u - x).hypot(v - y);
                if len < 1. {
                    continue;
                }
                let (dx, dy) = ((u - x) / len, (v - y) / len);
                let end = if d.nodes[b].kind == Circle {
                    23.
                } else {
                    (39. / dx.abs()).min(21. / dy.abs())
                };
                let tip = (u - end * dx, v - end * dy);
                segments.push(((x, y), tip));
                for side in [-5., 5.] {
                    segments.push((
                        tip,
                        (tip.0 - 10. * dx + side * dy, tip.1 - 10. * dy - side * dx),
                    ))
                }
            }
        }
        let bounds = self.bounds.clone();
        let (line, grid, axis) = (theme.foreground, theme.border, theme.muted_foreground);
        let picked = crate::ui::palette::marks(theme.mode.is_dark(), c).accent;
        let weight = if d.tool == Bars { 8. } else { 2. };
        let mut sheet = div()
            .id("drawing-sheet")
            .debug_selector(|| "drawing-sheet".into())
            .relative()
            .w(px(width))
            .h(px(HEIGHT))
            .bg(theme.background)
            .when(curve.is_none(), |s| s.cursor_crosshair())
            .child(
                canvas(
                    move |b, _, _| bounds.set(b),
                    move |b, _, win, _| {
                        for (lines, color, stroke) in [
                            (background, grid, 1.),
                            (axes, axis, 1.),
                            (segments, line, weight),
                        ] {
                            if lines.is_empty() {
                                continue;
                            }
                            let mut path = PathBuilder::stroke(px(stroke));
                            for ((x, y), (u, v)) in lines {
                                path.move_to(b.origin + point(px(x), px(y)));
                                path.line_to(b.origin + point(px(u), px(v)));
                            }
                            if let Ok(path) = path.build() {
                                win.paint_path(path, color)
                            }
                        }
                    },
                )
                .size_full()
                .absolute(),
            )
            .on_mouse_down(MouseButton::Left, c.listener(Self::press))
            .on_mouse_move(c.listener(|s, e: &MouseMoveEvent, w, c| {
                if let Some(i) = s.drag {
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.drag = None;
                        s.sync(w, c);
                        return;
                    }
                    let p = world(s.limits, s.model.width(), s.local(e.position));
                    if let Some(node) = s.model.nodes.get_mut(i) {
                        if node.pos != p {
                            if !s.drag_saved {
                                s.checkpoint();
                                s.drag_saved = true;
                            }
                            s.model.nodes[i].pos = p;
                            if s.model.plot {
                                s.show_point(i, w, c);
                            }
                            c.notify()
                        }
                    } else {
                        s.drag = None;
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                c.listener(|s, _, w, c| {
                    if s.drag.take().is_some() {
                        if s.deselect_on_click && !s.drag_saved {
                            s.selected = None;
                        }
                        s.sync(w, c);
                        c.notify()
                    }
                }),
            );
        for (i, (n, &(x, y))) in d.nodes.iter().zip(&points).enumerate() {
            if curve.is_some() {
                break;
            }
            let selected = self.selected == Some(i);
            let (width, height) = if d.plot {
                (10., 10.)
            } else if n.kind == Circle {
                (46., 46.)
            } else {
                (78., 42.)
            };
            sheet = sheet.child(
                div()
                    .absolute()
                    .left(px(x - width / 2.))
                    .top(px(y - height / 2.))
                    .w(px(width))
                    .h(px(height))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_2()
                    .border_color(if selected { picked } else { line })
                    .bg(match (d.plot, selected) {
                        (true, true) => picked,
                        (true, false) => line,
                        _ => theme.secondary,
                    })
                    .when(d.plot || n.kind == Circle, |v| v.rounded_full())
                    .when(n.kind == Round, |v| v.rounded_lg())
                    .child(div().text_xs().truncate().child(n.label.clone())),
            );
        }
        let fields = div().flex().gap_2().items_center();
        let fields = if d.plot {
            let axis = |name, field| {
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap_2()
                    .child(div().flex_none().text_xs().child(name))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(small_input(field).aria_label(name)),
                    )
            };
            fields
                .child(axis("x axis", &self.x))
                .child(axis("y axis", &self.y))
        } else {
            fields
                .child("Label")
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(text_input(&self.entry).aria_label("Label")),
                )
                .child(
                    Button::new("drawing-apply")
                        .label("Apply")
                        .on_click(c.listener(|s, _, _, c| s.apply(c))),
                )
        };
        let wrong = curve.as_ref().and_then(|c| c.as_ref().err());
        let function = curve.is_some().then(|| {
            let names = ["y =", "From", "To"];
            let fields = self.function.iter().zip(names).enumerate();
            div()
                .flex()
                .gap_3()
                .children(fields.map(|(i, (field, name))| {
                    let why = wrong.filter(|(at, _)| *at == i).map(|(_, why)| why.clone());
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .map(|d| match i {
                            0 => d.flex_1(),
                            _ => d.w(px(120.)).flex_none(),
                        })
                        .child(text_input(field).label(name).invalid(why.is_some()))
                        // (always there, so that the graph stays where it is)
                        .child(
                            div()
                                .min_h(rems(1.0))
                                .px_1()
                                .text_xs()
                                .text_color(theme.danger)
                                .children(why),
                        )
                }))
        });
        let hint = if !self.error.is_empty() {
            self.error.clone()
        } else if curve.is_some() {
            String::new()
        } else if let Some((row, _)) = self.points.wrong(c).filter(|_| d.plot) {
            format!("Row {} needs a number between −10000 and 10000", row + 1)
        } else if d.tool == Arrow {
            if self.selected.is_some() {
                "Click a destination. Click the start again or empty space to cancel.".into()
            } else {
                "Click two shapes for each arrow. Each pair starts a new arrow.".into()
            }
        } else if let Some(i) = self.selected {
            let (x, y) = d.nodes[i].pos;
            format!("Selected {}   ·   ({x}, {y})", i + 1)
        } else if d.plot {
            "Drag a point, click to add one, or paste two columns into the table.".into()
        } else {
            "Click to place a shape. Drag to move it. Choose Connect to draw arrows.".into()
        };
        let [a, b, l, h] = self.limits;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .text_sm()
            .child(actions)
            .children(function)
            .child(
                div().flex().gap_3().h(px(312.)).children(table).child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border)
                        .rounded(px(14.))
                        .overflow_hidden()
                        .when(!d.plot, |v| {
                            v.on_mouse_down(
                                MouseButton::Left,
                                c.listener(|s, e: &MouseDownEvent, _, c| {
                                    if !s.bounds.get().contains(&e.position) {
                                        s.selected = None;
                                        s.drag = None;
                                        c.notify();
                                    }
                                }),
                            )
                        })
                        .child(sheet),
                ),
            )
            .when(d.plot, |v| {
                v.child(div().px_1().text_xs().text_color(axis).child(format!(
                    "{}   {a:.2} … {b:.2}        {}   {l:.2} … {h:.2}",
                    d.x, d.y
                )))
            })
            .child(fields)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px_1()
                            .text_xs()
                            .text_color(
                                match self.error.is_empty() && self.points.wrong(c).is_none() {
                                    true => axis,
                                    false => theme.danger,
                                },
                            )
                            .child(hint),
                    )
                    .child(dialog::cancel("drawing-cancel"))
                    .child(
                        Button::new("drawing-save")
                            .debug_selector(|| "drawing-save".into())
                            .main()
                            .primary()
                            .disabled(!self.ready(c))
                            .label(if self.target.is_some() {
                                "Update"
                            } else {
                                "Insert"
                            })
                            .on_click(c.listener(|s, _, w, c| s.insert(w, c))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Drawing, Shape, Tool, existing, screen, stored, world};
    fn diagram() -> Drawing {
        let mut m = Drawing::new(false);
        for (i, kind) in [Tool::Circle, Tool::Box, Tool::Round]
            .into_iter()
            .enumerate()
        {
            m.nodes.push(Shape {
                kind,
                pos: (i as f32 * 3., 2.),
                label: format!("A_{i}%"),
            });
        }
        m.edges = vec![(0, 1), (1, 2), (0, 2)];
        m
    }
    #[gpui_kit::test]
    fn diagram_connect_uses_independent_pairs(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::{project, untouched};
        use crate::ui::dialog::WindowExt;
        use gpui_kit::prelude::*;
        use gpui_kit::{point, px};
        let dir = project("diagram-pairs", &[("notes.txt", b"words")]);
        let (ws, cx) = untouched(&dir, Some("notes.txt"), cx);
        let design = ws.update_in(cx, |ws, w, c| {
            let doc = ws.doc().unwrap();
            let mut model = Drawing::new(false);
            model.tool = Tool::Arrow;
            for (i, label) in ["A", "B", "C", "D"].into_iter().enumerate() {
                model.nodes.push(Shape {
                    kind: Tool::Box,
                    pos: (1. + i as f32 * 2.5, 2.),
                    label: label.into(),
                });
            }
            let design = c.new(|c| super::Designer::new(doc.clone(), model, None, w, c));
            let view = design.clone();
            w.open_dialog(c, move |dialog, _, _| {
                dialog.title("Diagram").w(px(694.)).child(view.clone())
            });
            design
        });
        cx.run_until_parked();
        let (nodes, empty) = cx.read(|c| {
            let d = design.read(c);
            let origin = d.bounds.get().origin;
            let nodes = d
                .model
                .nodes
                .iter()
                .map(|node| {
                    let (x, y) = screen(d.limits, d.model.width(), node.pos);
                    origin + point(px(x), px(y))
                })
                .collect::<Vec<_>>();
            (nodes, origin + point(px(12.), px(12.)))
        });
        let click = |cx: &mut gpui_kit::VisualTestContext, pos| {
            cx.simulate_click(pos, Default::default());
            cx.run_until_parked();
            cx.read(|c| design.read(c).selected)
        };
        assert_eq!(click(cx, nodes[0]), Some(0));
        assert_eq!(click(cx, nodes[1]), None);
        assert_eq!(click(cx, nodes[2]), Some(2));
        assert_eq!(click(cx, nodes[3]), None);
        for end in [nodes[1], empty] {
            assert_eq!(click(cx, nodes[1]), Some(1));
            assert_eq!(click(cx, end), None);
        }
        click(cx, nodes[0]);
        assert_eq!(click(cx, nodes[1]), None);
        cx.read(|c| {
            let d = design.read(c);
            assert_eq!(d.past.len(), 2);
            let text = stored(&d.model);
            assert_eq!(existing(&text, 0, false).unwrap().0.edges, [(0, 1), (2, 3)]);
            assert!(!text.contains("(v1) -- (v2)"));
        });
        design.update_in(cx, |d, w, c| {
            d.undo(w, c);
            d.model.tool = Tool::Box;
        });
        assert_eq!(click(cx, nodes[2]), Some(2));
        assert_eq!(click(cx, nodes[2]), None);
        cx.read(|c| {
            let d = design.read(c);
            assert_eq!(d.model.nodes.len(), 4);
            assert_eq!(d.model.edges, [(0, 1)]);
            assert_eq!(d.past.len(), 1);
        });
    }
    #[test]
    fn editing_keeps_edges_and_preserves_handwritten_changes() {
        let mut m = diagram();
        m.remove(1);
        assert_eq!(m.edges, [(0, 1)]);
        let src = stored(&m);
        assert!(src.contains(r"\draw[->,thick] (v0) -- (v1);"));
        assert!(src.contains(r"A\_0\%"));
        assert!(existing(&src, 0, false).is_some());
        assert!(existing(&src.replace("thick", "thin"), 10, false).is_none());
        assert!(existing(&src, 20, true).is_none());
    }
    fn function(y: &str, from: &str, to: &str) -> Drawing {
        let mut m = Drawing::new(true);
        m.nodes.clear();
        m.function = Some(super::Function {
            y: y.into(),
            from: from.into(),
            to: to.into(),
        });
        m
    }
    #[test]
    fn a_function_is_written_as_it_was_typed() {
        let src = stored(&function("sin(x)", "-2pi", "2pi"));
        assert_eq!(
            src,
            r#"\begin{tikzpicture}
\begin{axis}[width=10cm,height=6cm,xlabel={x},ylabel={y},grid=major,xmin=-2*pi,xmax=2*pi,ymin=-1.2,ymax=1.2,trig format plots=rad]
\addplot[blue,thick,domain=-2*pi:2*pi,samples=101] {sin(x)};
\end{axis}
\end{tikzpicture}
% RTD drawing {"plot":true,"tool":"Line","nodes":[],"edges":[],"x":"x","y":"y","grid":true,"function":{"y":"sin(x)","from":"-2pi","to":"2pi"}}"#
        );
        let (again, _) = existing(&src, 0, true).unwrap();
        assert_eq!(again.function.unwrap().from, "-2pi");
        assert!(existing(&src.replace("sin(x)", "\\input{x}"), 0, true).is_none());
    }
    #[test]
    fn a_drawing_made_before_functions_opens_and_is_written_the_same() {
        let old = r#"\begin{tikzpicture}
\begin{axis}[width=10cm,height=6cm,xlabel={x},ylabel={a\_b},grid=none,xmin=-0.2,xmax=2.2,ymin=-3.5,ymax=2.5]
\addplot[blue,thick,only marks] coordinates {
  (0,1)
  (1.5,-3)
  (2,2)
};
\end{axis}
\end{tikzpicture}
% RTD drawing {"plot":true,"tool":"Scatter","nodes":[{"pos":[0.0,1.0],"kind":"Line","label":""},{"pos":[1.5,-3.0],"kind":"Line","label":""},{"pos":[2.0,2.0],"kind":"Line","label":""}],"edges":[],"x":"x","y":"a_b","grid":false}"#;
        let (drawing, range) = existing(old, 0, true).unwrap();
        assert_eq!((stored(&drawing).as_str(), range), (old, 0..old.len()));
        for p in &drawing.nodes {
            let (limits, width) = (drawing.limits(), drawing.width());
            assert_eq!(world(limits, width, screen(limits, width, p.pos)), p.pos)
        }
    }
    #[test]
    #[ignore]
    fn generated_figures_typeset() {
        let dir = super::super::search::tests::project("designer-tex", &[]);
        let mut text = String::from(
            "\\documentclass{article}\n\\usepackage{tikz,pgfplots}\n\\begin{document}\n",
        );
        text += &stored(&diagram());
        for tool in [Tool::Line, Tool::Bars, Tool::Scatter] {
            let mut plot = Drawing::new(true);
            plot.tool = tool;
            text += "\n\n";
            text += &stored(&plot);
        }
        for (y, from, to) in [
            ("sin(x)", "-2pi", "2pi"),
            ("-x^2/20 + 3 sin(x)exp(-x/10)", "-6", "6"),
            ("log10(x) + ln(x) + sqrt(abs(x)) + e^-x", "0.1", "1000"),
            ("5", "0", "1"),
            ("100000 x^3", "0", "10"),
        ] {
            text += "\n\n";
            text += &stored(&function(y, from, to));
        }
        text += "\n\\end{document}\n";
        std::fs::write(dir.join("main.tex"), text).unwrap();
        let out = std::process::Command::new("pdflatex")
            .current_dir(&dir)
            .args([
                "-no-shell-escape",
                "-halt-on-error",
                "-interaction=nonstopmode",
                "main.tex",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(debug_assertions)]
    #[gpui_kit::test]
    #[ignore]
    fn reader_and_designer_window(cx: &mut gpui_kit::TestAppContext) {
        use super::super::search::tests::{project, untouched};
        let root=project("reader-canvas",&[("main.tex",b"\\documentclass{article}\n\\begin{document}\n\\section{One}\nHello\n\\subsection{Two}\nMore\n\\end{document}\n")]);
        let (ws, cx) = untouched(&root, Some("main.tex"), cx);
        let click = |cx: &mut gpui_kit::VisualTestContext, id: &'static str| {
            cx.run_until_parked();
            let b = cx
                .debug_bounds(id)
                .unwrap_or_else(|| panic!("Missing {id}"));
            cx.simulate_click(b.center(), Default::default());
            cx.run_until_parked();
            // the frame that hands a dialog the keys
            cx.update(|window, cx| window.simulate_next_frame(cx));
        };
        ws.update_in(cx, |s, w, c| s.read_mode(w, c));
        click(cx, "reader-outline");
        assert!(!cx.read(|c| ws.read(c).reader_outline));
        click(cx, "reader-note");
        cx.simulate_input("Interesting");
        click(cx, "thread-Comment");
        click(cx, "reader-exit");
        assert!(cx.read(|c| ws.read(c).doc().unwrap().read(c).reading.is_none()));
        for plot in [false, true] {
            ws.update_in(cx, |s, w, c| s.designer(plot, w, c));
            click(cx, "drawing-sheet");
            click(cx, "drawing-save");
        }
        let text = cx.read(|c| ws.read(c).doc().unwrap().read(c).source.clone());
        assert!(
            text.contains("\\addplot") && text.contains("\\node") && !text.contains("Interesting"),
            "{text}"
        );
    }
}
