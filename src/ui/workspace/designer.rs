use super::*;
use crate::document::scan::escape;
use crate::ui::controls::keep_focus;
use crate::ui::dialog::WindowExt;
use serde::{Deserialize, Serialize};
use std::cell::Cell;

const WIDTH: f32 = 560.;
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
}
// Parse a small numeric expression locally. No user expression is passed to TeX.
fn eval(s: &mut &str, x: f32, min: u8) -> Option<f32> {
    let mut left = if let Some(rest) = s.strip_prefix('-') {
        *s = rest;
        -eval(s, x, 3)?
    } else if let Some(rest) = s.strip_prefix('x') {
        *s = rest;
        x
    } else if let Some(rest) = s.strip_prefix("pi") {
        *s = rest;
        std::f32::consts::PI
    } else if s.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        let n = s
            .bytes()
            .take_while(|v| v.is_ascii_digit() || *v == b'.')
            .count();
        let num = s[..n].parse().ok()?;
        *s = &s[n..];
        num
    } else {
        let (name, rest) = s.split_once('(')?;
        *s = rest;
        let a = eval(s, x, 0)?;
        *s = s.strip_prefix(')')?;
        match name {
            "" => a,
            "sin" => a.sin(),
            "cos" => a.cos(),
            "exp" => a.exp(),
            "ln" => a.ln(),
            "sqrt" => a.sqrt(),
            "abs" => a.abs(),
            _ => return None,
        }
    };
    while let Some(op) = s.as_bytes().first().copied() {
        let prec = match op {
            b'+' | b'-' => 1,
            b'*' | b'/' => 2,
            b'^' => 4,
            _ => break,
        };
        if prec < min {
            break;
        }
        *s = &s[1..];
        let right = eval(s, x, prec + u8::from(op != b'^'))?;
        left = match op {
            b'+' => left + right,
            b'-' => left - right,
            b'*' => left * right,
            b'/' => left / right,
            _ => left.powf(right),
        };
        if !left.is_finite() {
            return None;
        }
    }
    Some(left)
}
fn sample(formula: &str) -> Option<Vec<Shape>> {
    if formula.len() > 128 {
        return None;
    }
    let mut args = formula.split(';').map(str::trim);
    let expr = args.next()?.replace(' ', "");
    let a = args.next()?.parse::<f32>().ok()?;
    let b = args.next()?.parse::<f32>().ok()?;
    if args.next().is_some()
        || a >= b
        || a.abs() > 10000.
        || b.abs() > 10000.
        || !a.is_finite()
        || !b.is_finite()
    {
        return None;
    }
    (0..=80)
        .map(|i| {
            let x = a + (b - a) * (i as f32 / 80.);
            let mut rest = expr.as_str();
            let y = eval(&mut rest, x, 0)?;
            (rest.is_empty() && y.abs() <= 10000.).then_some(Shape {
                pos: (x, y),
                kind: Line,
                label: String::new(),
            })
        })
        .collect()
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
    fn data(&mut self, text: &str) -> Result<(), String> {
        if let Some(expr) = text.trim().strip_prefix("y=") {
            self.nodes = sample(expr)
                .ok_or("Use y=sin(x); start; end with a finite domain and values within ±10000")?;
            return Ok(());
        }
        let mut points = Vec::new();
        for pair in text
            .split([';', '\n'])
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            let nums: Vec<_> = pair
                .split([',', ' ', '\t'])
                .filter(|s| !s.is_empty())
                .collect();
            let [x, y] = nums.as_slice() else {
                return Err("Use x,y pairs separated by semicolons".into());
            };
            let parse = |s: &str| {
                s.parse::<f32>()
                    .ok()
                    .filter(|v| v.abs() <= 10000.)
                    .ok_or("Enter numbers between −10000 and 10000")
            };
            points.push(Shape {
                pos: (parse(x)?, parse(y)?),
                kind: Line,
                label: String::new(),
            });
        }
        if !(1..=250).contains(&points.len()) {
            return Err("Enter 1–250 points".into());
        }
        self.nodes = points;
        Ok(())
    }
    fn limits(&self) -> [f32; 4] {
        if !self.plot {
            return [0., 10., 0., 5.];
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
            let [a, b, c, d] = self.limits();
            out += &format!(
                "\\begin{{axis}}[width=10cm,height=6cm,xlabel={{{}}},ylabel={{{}}},grid={grid},xmin={a},xmax={b},ymin={c},ymax={d}]\n\\addplot[blue,thick,{style}] coordinates {{\n",
                escape(&self.x),
                escape(&self.y)
            );
            for n in &self.nodes {
                out += &format!("  ({},{})\n", n.pos.0, n.pos.1)
            }
            out += "};\n\\end{axis}\n";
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

fn screen([a, b, c, d]: [f32; 4], (x, y): XY) -> XY {
    ((x - a) / (b - a) * WIDTH, (d - y) / (d - c) * HEIGHT)
}
fn world([a, b, c, d]: [f32; 4], (x, y): XY) -> XY {
    let round = |v: f32| (v * 100.).round() / 100.;
    (
        round(a + (b - a) * (x / WIDTH).clamp(0., 1.)),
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
    bounds: Rc<Cell<Bounds<Pixels>>>,
    entry: Entity<TextField>,
    x: Entity<TextField>,
    y: Entity<TextField>,
    error: String,
    hint: String,
    past: Vec<Drawing>,
    target: Option<(std::ops::Range<usize>, String)>,
}
fn pairs(d: &Drawing) -> String {
    d.nodes
        .iter()
        .map(|n| format!("{},{}", n.pos.0, n.pos.1))
        .collect::<Vec<_>>()
        .join("; ")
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
        || d.nodes.len() > 250
        || d.nodes.is_empty()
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
        let input = |value: String, w: &mut Window, c: &mut Context<Workspace>| {
            c.new(|c| TextField::new(w, c).with_text(value))
        };
        let entry = input(if plot { pairs(&model) } else { "A".into() }, w, c);
        let x = input(model.x.clone(), w, c);
        let y = input(model.y.clone(), w, c);
        let design = c.new(|_| Designer {
            doc,
            limits: model.limits(),
            model,
            entry,
            x,
            y,
            target,
            selected: None,
            drag: None,
            drag_saved: false,
            bounds: Default::default(),
            past: vec![],
            error: String::new(),
            hint: String::new(),
        });
        widgets::open_dialog(w, c, move |dialog, _, _| {
            dialog
                .title(if plot {
                    "Graph · PGFPlots"
                } else {
                    "TikZ Canvas"
                })
                .w(px(694.))
                .child(design.clone())
        });
    }
}
impl Designer {
    fn checkpoint(&mut self) {
        if self.past.len() == 40 {
            self.past.remove(0);
        }
        self.past.push(self.model.clone());
        self.error.clear();
        self.hint.clear();
    }
    fn local(&self, p: Point<Pixels>) -> XY {
        let o = self.bounds.get().origin;
        (f32::from(p.x - o.x), f32::from(p.y - o.y))
    }
    fn sync(&mut self, c: &mut Context<Self>) {
        let text = if self.model.plot {
            pairs(&self.model)
        } else if let Some(i) = self.selected {
            self.model.nodes[i].label.clone()
        } else {
            return;
        };
        self.entry.update(c, |s, c| s.set_text(text, c));
    }
    fn press(&mut self, e: &MouseDownEvent, _: &mut Window, c: &mut Context<Self>) {
        let (x, y) = self.local(e.position);
        let hit = self.model.nodes.iter().rposition(|n| {
            let (a, b) = screen(self.limits, n.pos);
            if self.model.plot {
                (a - x).hypot(b - y) < 10.
            } else {
                (a - x).abs() < 40. && (b - y).abs() < 22.
            }
        });
        self.error.clear();
        self.hint.clear();
        if self.model.tool == Arrow {
            if let (Some(a), Some(b)) = (self.selected, hit)
                && a != b
                && !self.model.edges.contains(&(a, b))
            {
                self.checkpoint();
                self.model.edges.push((a, b));
            }
            self.selected = hit;
        } else if let Some(i) = hit {
            // Defer checkpoint until the node actually moves so plain selection clicks don't pollute Undo.
            self.selected = Some(i);
            self.drag = Some(i);
            self.drag_saved = false;
        } else if self.model.nodes.len() < 250 {
            self.checkpoint();
            let label = if self.model.plot {
                String::new()
            } else {
                self.entry.read(c).text().chars().take(64).collect()
            };
            self.model.nodes.push(Shape {
                pos: world(self.limits, (x, y)),
                kind: self.model.tool,
                label,
            });
            self.selected = Some(self.model.nodes.len() - 1);
            self.drag = self.selected;
            self.drag_saved = true;
        }
        self.sync(c);
        c.notify()
    }
    fn apply(&mut self, c: &mut Context<Self>) -> bool {
        let text = self.entry.read(c).text().to_string();
        self.checkpoint();
        if self.model.plot {
            if let Err(e) = self.model.data(&text) {
                self.error = e;
                c.notify();
                return false;
            }
            self.model.x = self.x.read(c).text().to_string();
            self.model.y = self.y.read(c).text().to_string();
            self.limits = self.model.limits();
            self.selected = None;
        } else if let Some(i) = self.selected {
            self.model.nodes[i].label = text.chars().take(64).collect()
        }
        self.sync(c);
        c.notify();
        true
    }
    fn insert(&mut self, w: &mut Window, c: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.sync(c);
        }
        if !self.apply(c) || self.model.nodes.is_empty() {
            return;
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
    fn render(&mut self, _: &mut Window, c: &mut Context<Self>) -> impl IntoElement {
        let d = &self.model;
        let theme = c.theme();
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
        let mut actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .child(keep_focus(div().child(tools)));
        if d.plot {
            actions = actions.child(Button::new("function").small().label("Function").on_click(
                c.listener(|s, _, _, c| {
                    s.entry.update(c, |i, c| i.set_text("y=sin(x); -6; 6", c));
                    s.error.clear();
                    s.hint =
                        "Use y=expression; start; end. Click Apply to sample 81 points.".into();
                    c.notify();
                }),
            ));
        }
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
                    .on_click(c.listener(|s, _, _, c| {
                        if let Some(m) = s.past.pop() {
                            s.model = m;
                            s.selected = None;
                            s.drag = None;
                            s.limits = s.model.limits();
                            s.sync(c);
                            s.x.update(c, |i, c| i.set_text(s.model.x.clone(), c));
                            s.y.update(c, |i, c| i.set_text(s.model.y.clone(), c));
                            s.error.clear();
                            c.notify()
                        }
                    })),
            )
            .child(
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
                            s.sync(c);
                            c.notify()
                        }
                    })),
            );
        let points: Vec<_> = d.nodes.iter().map(|n| screen(self.limits, n.pos)).collect();
        let mut segments = Vec::new();
        let mut background = Vec::new();
        if d.grid {
            for i in 0..=10 {
                let x = i as f32 * WIDTH / 10.;
                background.push(((x, 0.), (x, HEIGHT)))
            }
            for i in 0..=5 {
                let y = i as f32 * HEIGHT / 5.;
                background.push(((0., y), (WIDTH, y)))
            }
        }
        let mut axes = Vec::new();
        if d.plot {
            let (x, y) = screen(self.limits, (0., 0.));
            axes.extend([((0., y), (WIDTH, y)), ((x, 0.), (x, HEIGHT))]);
            if d.tool == Line {
                segments.extend(points.windows(2).map(|p| (p[0], p[1])))
            }
            if d.tool == Bars {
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
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .bg(theme.background)
            .cursor_crosshair()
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
            .on_mouse_move(c.listener(|s, e: &MouseMoveEvent, _, c| {
                if let Some(i) = s.drag {
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.drag = None;
                        s.sync(c);
                        return;
                    }
                    let p = world(s.limits, s.local(e.position));
                    if let Some(node) = s.model.nodes.get_mut(i) {
                        if node.pos != p {
                            if !s.drag_saved {
                                s.checkpoint();
                                s.drag_saved = true;
                            }
                            s.model.nodes[i].pos = p;
                            c.notify()
                        }
                    } else {
                        s.drag = None;
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                c.listener(|s, _, _, c| {
                    if s.drag.take().is_some() {
                        s.sync(c);
                        c.notify()
                    }
                }),
            );
        for (i, &(x, y)) in points.iter().enumerate() {
            let n = &d.nodes[i];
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
        let mut fields =
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(if d.plot { "x,y" } else { "Label" })
                .child(div().flex_1().min_w_0().child(
                    text_input(&self.entry).aria_label(if d.plot { "Points" } else { "Label" }),
                ));
        if d.plot {
            fields = fields
                .child("X")
                .child(
                    div()
                        .w(px(84.))
                        .child(text_input(&self.x).aria_label("X axis")),
                )
                .child("Y")
                .child(
                    div()
                        .w(px(84.))
                        .child(text_input(&self.y).aria_label("Y axis")),
                )
        }
        fields = fields.child(
            Button::new("drawing-apply")
                .label("Apply")
                .on_click(c.listener(|s, _, _, c| {
                    s.apply(c);
                })),
        );
        let hint = if !self.error.is_empty() {
            self.error.clone()
        } else if !self.hint.is_empty() {
            self.hint.clone()
        } else if let Some(i) = self.selected {
            let (x, y) = d.nodes[i].pos;
            format!("Selected {}   ·   ({x}, {y})", i + 1)
        } else if d.plot {
            "Drag or click to add points. Separate x,y pairs with semicolons.".into()
        } else if d.tool == Arrow {
            "Click the start shape, then its destination. Click empty space to finish.".into()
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
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .py(px(25.))
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(px(14.))
                    .child(sheet),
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
                            .px_1()
                            .text_xs()
                            .text_color(if self.error.is_empty() {
                                axis
                            } else {
                                theme.danger
                            })
                            .child(hint),
                    )
                    .child(dialog::cancel("drawing-cancel"))
                    .child(
                        Button::new("drawing-save")
                            .debug_selector(|| "drawing-save".into())
                            .primary()
                            .disabled(d.nodes.is_empty())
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
    #[test]
    fn sample_functions() {
        let p = super::sample("-x^2+2*sin(pi/2); -2; 2").unwrap();
        assert_eq!(p[0].pos, (-2., -2.));
        assert_eq!(p[40].pos, (0., 2.));
        for bad in ["sqrt(x); -1; 1", "1/x; -1; 1", "x; 4; 1", "x+; 1; 2"] {
            assert!(super::sample(bad).is_none())
        }
    }
    #[test]
    fn graph_roundtrip_and_invalid_input() {
        let mut m = Drawing::new(true);
        m.data("-1.25,2; 0 1; 2,-3").unwrap();
        let src = stored(&m);
        assert!(existing(&src, 40, true).is_some());
        for bad in ["", "NaN,1", "a,2", "1,2,3", "inf,1", "1,10001"] {
            assert!(m.data(bad).is_err())
        }
        assert_eq!(src, stored(&m));
        for p in &m.nodes {
            assert_eq!(world(m.limits(), screen(m.limits(), p.pos)), p.pos)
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
