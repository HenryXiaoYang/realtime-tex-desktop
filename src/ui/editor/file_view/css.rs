// The static subset of CSS that maps to GPUI's own text and Taffy layout styles.
use gpui_kit::*;
use simplecss::Declaration;
use std::{borrow::Cow, collections::HashMap, sync::Arc};

/// simplecss does not recognize :root or the double dash on custom property names.
/// Leave class names such as .card--wide alone.
pub(super) fn normalize(css: &str) -> Cow<'_, str> {
    if !css.contains("--") && !css.contains(":root") {
        return Cow::Borrowed(css);
    }
    let mut out = String::with_capacity(css.len());
    for segment in css.split_inclusive(['{', ';']) {
        let rest = segment.trim_start();
        if let Some(name) = rest.strip_prefix("--") {
            out.push_str("-css-");
            out.push_str(name);
        } else {
            out.push_str(segment);
        }
    }
    Cow::Owned(out.replace(":root", "html"))
}

fn resolve<'a>(mut value: &'a str, vars: &'a HashMap<String, String>) -> &'a str {
    for _ in 0..8 {
        let Some(arg) = value.strip_prefix("var(").and_then(|s| s.strip_suffix(')')) else {
            break;
        };
        let (key, fallback) = arg.split_once(',').unwrap_or((arg, ""));
        let Some(name) = key.trim().strip_prefix("--") else {
            break;
        };
        value = vars.get(name).map_or(fallback.trim(), String::as_str);
    }
    value
}

pub(super) const DEFAULTS: &str = "
body { margin: 8px }
h1,h2,h3,h4,h5,h6,strong,b,th { font-weight: bold }
h1 { font-size: 2em; margin: .67em 0 }
h2 { font-size: 1.5em; margin: .83em 0 }
h3 { font-size: 1.17em; margin: 1em 0 }
h4,p,ul,ol,pre,blockquote,dl,figure { margin: 1em 0 }
h5,small { font-size: .83em }
h6 { font-size: .67em }
blockquote,figure { margin-left: 2em; margin-right: 2em }
ul,ol,dd { padding-left: 2em }
pre,code,kbd,samp { font-family: monospace }
pre { white-space: pre }
i,em,cite,var { font-style: italic }
u,ins,a { text-decoration: underline }
s,strike,del { text-decoration: line-through }
a { color: #1646ae }
mark { background: yellow; color: black }
center,th { text-align: center }
hr { margin: .5em 0; height: 1px; background: #aaa }
img,svg { max-width: 100% }
tr { display: flex }
td,th { flex: 1; padding: 4px; border: 1px solid #ddd }
button,input,select,textarea { padding: 4px 8px; border: 1px solid #999; border-radius: 4px }
button { background: #eee }
";

fn color(value: &str) -> Option<Hsla> {
    let [r, g, b, a] = color::parse_color(value)
        .ok()?
        .to_alpha_color::<color::Srgb>()
        .components;
    [r, g, b, a]
        .iter()
        .all(|x| x.is_finite())
        .then(|| Rgba { r, g, b, a }.into())
}

fn number(value: &str) -> Option<f32> {
    value
        .parse::<f32>()
        .ok()
        .filter(|x| x.is_finite())
        .map(|x| x.clamp(-32768., 32768.))
}

fn length(value: &str, em: f32) -> Option<DefiniteLength> {
    if let Some(n) = value.strip_suffix('%') {
        return Some(relative(number(n)? / 100.));
    }
    for (unit, factor) in [
        ("px", 1.),
        ("pt", 4. / 3.),
        ("rem", 16.),
        ("em", em),
        ("vw", 0.),
        ("vh", 0.),
    ] {
        if let Some(n) = value.strip_suffix(unit) {
            let n = number(n)?;
            return Some(if factor == 0. {
                relative(n / 100.)
            } else {
                px((n * factor).clamp(-32768., 32768.)).into()
            });
        }
    }
    number(value).map(|n| px(n).into())
}

fn sides(value: &str) -> Option<[&str; 4]> {
    let mut words = value.split_whitespace();
    let top = words.next()?;
    let right = words.next().unwrap_or(top);
    let bottom = words.next().unwrap_or(top);
    let left = words.next().unwrap_or(right);
    Some([top, right, bottom, left])
}

fn gradient(value: &str) -> Option<Background> {
    let args = value.strip_prefix("linear-gradient(")?.strip_suffix(')')?;
    let mut parts = args.split(',').map(str::trim);
    let first = parts.next()?;
    let angle = match first {
        "to right" => Some(90.),
        "to left" => Some(270.),
        "to top" => Some(0.),
        "to bottom" => Some(180.),
        "to bottom right" => Some(135.),
        "to top right" => Some(45.),
        v => v.strip_suffix("deg").and_then(number),
    };
    let from = if angle.is_some() {
        parts.next()?
    } else {
        first
    };
    let to = parts.next_back()?;
    Some(linear_gradient(
        angle.unwrap_or(180.),
        linear_color_stop(color(from)?, 0.),
        linear_color_stop(color(to)?, 1.),
    ))
}

fn shadow(value: &str, em: f32) -> Option<BoxShadow> {
    let mut lengths = value
        .split_whitespace()
        .filter_map(|v| length(v, em).map(|n| n.to_pixels(px(em).into(), px(16.))));
    let x = lengths.next()?;
    let y = lengths.next()?;
    let blur = lengths.next().unwrap_or_default().max(px(0.)).min(px(100.));
    let spread = lengths.next().unwrap_or_default();
    let tint = value
        .split_whitespace()
        .find_map(color)
        .or_else(|| value.find("rgb").and_then(|i| color(&value[i..])))
        .unwrap_or_else(|| black().opacity(0.2));
    Some(
        BoxShadow::new(x, y, tint)
            .blur_radius(blur)
            .spread_radius(spread),
    )
}

fn columns(value: &str) -> Option<u16> {
    let count = if let Some(args) = value.strip_prefix("repeat(") {
        args.split_once(',')?.0.trim().parse().ok()?
    } else {
        value.split_whitespace().count() as u16
    };
    (1..=32).contains(&count).then_some(count)
}

/// Inline text is grouped into runs so a sentence with spans wraps like a sentence, not a row of boxes.
pub(super) struct Style {
    pub layout: StyleRefinement,
    pub text: TextStyle,
    pub inline: bool,
    pub pre: bool,
    pub cover: bool,
    pub vars: Arc<HashMap<String, String>>,
}

impl Style {
    pub fn new(parent: &TextStyle, inline: bool, pre: bool) -> Self {
        let mut text = parent.clone();
        text.background_color = None;
        Self {
            layout: StyleRefinement::default().block(),
            text,
            inline,
            pre,
            cover: false,
            vars: Default::default(),
        }
    }

    pub fn apply(&mut self, declarations: &[Declaration<'_>]) {
        for d in declarations {
            if let Some(key) = d.name.strip_prefix("-css-") {
                Arc::make_mut(&mut self.vars).insert(key.to_owned(), d.value.to_owned());
            }
        }
        let value = |v| resolve(v, &self.vars);
        // em in font-size uses the parent's size; other lengths use the computed size.
        let parent = self.text.font_size.to_pixels(px(16.));
        if let Some(size) = declarations
            .iter()
            .rev()
            .find(|d| d.name == "font-size")
            .and_then(|d| length(value(d.value), parent.into()))
        {
            let size = f32::from(size.to_pixels(parent.into(), px(16.)));
            self.text.font_size = px(size.clamp(1., 512.)).into();
        }
        let em = f32::from(self.text.font_size.to_pixels(px(16.)));
        let len = |v| length(v, em);
        let dimension = |v| {
            if v == "auto" {
                Some(Length::Auto)
            } else {
                len(v).map(Into::into)
            }
        };
        let absolute =
            |v| len(v).map(|n| AbsoluteLength::from(n.to_pixels(px(em).into(), px(16.))));
        let s = &mut self.layout;
        let text = &mut self.text;
        for d in declarations {
            let v = value(d.value.trim());
            match d.name {
                "display" => {
                    self.inline = v == "inline";
                    s.display = Some(match v {
                        "none" => Display::None,
                        "flex" | "inline-flex" => Display::Flex,
                        "grid" | "inline-grid" => Display::Grid,
                        _ => Display::Block,
                    });
                }
                "color" => {
                    if let Some(c) = color(v) {
                        text.color = c
                    }
                }
                "background" | "background-color" | "background-image" => {
                    if let Some(c) = color(v) {
                        s.background = Some(c.into());
                        text.background_color = self.inline.then_some(c)
                    } else if let Some(g) = gradient(v) {
                        s.background = Some(g.into())
                    } else if v == "none" {
                        s.background = None;
                        text.background_color = None;
                    }
                }
                "font-family" => {
                    let face = v
                        .split(',')
                        .next()
                        .unwrap_or(v)
                        .trim()
                        .trim_matches(['\'', '"']);
                    text.font_family = match face {
                        "system-ui" | "sans-serif" | "-apple-system" => ".SystemUIFont".into(),
                        "monospace" => crate::ui::MONO.into(),
                        "serif" => "Times New Roman".into(),
                        _ => face.to_owned().into(),
                    };
                }
                "font-weight" => {
                    text.font_weight = match v {
                        "bold" | "bolder" => FontWeight::BOLD,
                        "normal" => FontWeight::NORMAL,
                        _ => FontWeight(number(v).unwrap_or(400.).clamp(100., 900.)),
                    }
                }
                "font-style" => {
                    text.font_style = if v == "normal" {
                        FontStyle::Normal
                    } else {
                        FontStyle::Italic
                    }
                }
                "text-align" => {
                    text.text_align = match v {
                        "center" => TextAlign::Center,
                        "right" | "end" => TextAlign::Right,
                        _ => TextAlign::Left,
                    }
                }
                "text-decoration" | "text-decoration-line" => {
                    text.underline = v.contains("underline").then(|| UnderlineStyle {
                        thickness: px(1.),
                        ..Default::default()
                    });
                    text.strikethrough = v.contains("line-through").then(|| StrikethroughStyle {
                        thickness: px(1.),
                        ..Default::default()
                    });
                }
                "line-height" => {
                    if let Some(h) = number(v).map(relative).or_else(|| len(v)) {
                        text.line_height = h
                    }
                }
                "white-space" => self.pre = matches!(v, "pre" | "pre-wrap" | "pre-line"),
                "width" => s.size.width = dimension(v),
                "height" => s.size.height = dimension(v),
                "max-width" => s.max_size.width = dimension(v),
                "max-height" => s.max_size.height = dimension(v),
                "min-width" => s.min_size.width = dimension(v),
                "min-height" => s.min_size.height = dimension(v),
                "margin" | "padding" => {
                    if let Some([t, r, b, l]) = sides(v) {
                        if d.name == "margin" {
                            (s.margin.top, s.margin.right, s.margin.bottom, s.margin.left) =
                                (dimension(t), dimension(r), dimension(b), dimension(l));
                        } else {
                            (
                                s.padding.top,
                                s.padding.right,
                                s.padding.bottom,
                                s.padding.left,
                            ) = (len(t), len(r), len(b), len(l));
                        }
                    }
                }
                "margin-top" => s.margin.top = dimension(v),
                "margin-right" => s.margin.right = dimension(v),
                "margin-bottom" => s.margin.bottom = dimension(v),
                "margin-left" => s.margin.left = dimension(v),
                "padding-top" => s.padding.top = len(v),
                "padding-right" => s.padding.right = len(v),
                "padding-bottom" => s.padding.bottom = len(v),
                "padding-left" => s.padding.left = len(v),
                "position" => {
                    s.position = Some(if v == "absolute" {
                        Position::Absolute
                    } else {
                        Position::Relative
                    })
                }
                "top" => s.inset.top = dimension(v),
                "bottom" => s.inset.bottom = dimension(v),
                "left" => s.inset.left = dimension(v),
                "right" => s.inset.right = dimension(v),
                "box-shadow" => s.box_shadow = Some(shadow(v, em).into_iter().collect()),
                "border" | "border-width" | "border-color" | "border-top" | "border-left"
                | "border-right" | "border-bottom" => {
                    let width = if v == "none" {
                        Some(px(0.).into())
                    } else {
                        v.split_whitespace().find_map(absolute)
                    };
                    if let Some(w) = width {
                        let b = &mut s.border_widths;
                        match d.name {
                            "border-top" => b.top = Some(w),
                            "border-right" => b.right = Some(w),
                            "border-bottom" => b.bottom = Some(w),
                            "border-left" => b.left = Some(w),
                            _ => {
                                (b.top, b.right, b.bottom, b.left) =
                                    (Some(w), Some(w), Some(w), Some(w))
                            }
                        }
                    }
                    if let Some(c) = v.split_whitespace().find_map(color) {
                        s.border_color = Some(c);
                    }
                }
                "border-radius" => {
                    if let Some(r) = absolute(v) {
                        let c = &mut s.corner_radii;
                        (c.top_left, c.top_right, c.bottom_right, c.bottom_left) =
                            (Some(r), Some(r), Some(r), Some(r));
                    }
                }
                "gap" => {
                    if let Some([y, x, ..]) = sides(v) {
                        s.gap.width = len(x);
                        s.gap.height = len(y);
                    }
                }
                "row-gap" => s.gap.height = len(v),
                "column-gap" => s.gap.width = len(v),
                "flex-direction" => {
                    s.flex_direction = Some(match v {
                        "column" => FlexDirection::Column,
                        "column-reverse" => FlexDirection::ColumnReverse,
                        "row-reverse" => FlexDirection::RowReverse,
                        _ => FlexDirection::Row,
                    })
                }
                "flex-wrap" => {
                    s.flex_wrap = Some(if v == "wrap" {
                        FlexWrap::Wrap
                    } else {
                        FlexWrap::NoWrap
                    })
                }
                "flex-grow" => s.flex_grow = number(v),
                "flex-shrink" => s.flex_shrink = number(v),
                "flex-basis" => s.flex_basis = dimension(v),
                "flex" => {
                    let mut parts = v.split_whitespace();
                    s.flex_grow = parts.next().and_then(number);
                    s.flex_shrink = parts.next().and_then(number).or(Some(1.));
                    s.flex_basis = parts.next().and_then(dimension).or(Some(px(0.).into()));
                }
                "align-items" | "align-self" | "place-items" => {
                    let align = Some(match v {
                        "center" => AlignItems::Center,
                        "start" | "flex-start" => AlignItems::Start,
                        "end" | "flex-end" => AlignItems::End,
                        "baseline" => AlignItems::Baseline,
                        _ => AlignItems::Stretch,
                    });
                    if d.name == "align-self" {
                        s.align_self = align
                    } else {
                        s.align_items = align
                    }
                }
                "justify-content" | "align-content" => {
                    let align = Some(match v {
                        "center" => AlignContent::Center,
                        "end" | "flex-end" => AlignContent::End,
                        "space-around" => AlignContent::SpaceAround,
                        "space-between" => AlignContent::SpaceBetween,
                        "space-evenly" => AlignContent::SpaceEvenly,
                        _ => AlignContent::Start,
                    });
                    if d.name == "align-content" {
                        s.align_content = align
                    } else {
                        s.justify_content = align
                    }
                }
                "grid-template-columns" => {
                    if let Some(n) = columns(v) {
                        s.grid_cols = Some(GridTemplate {
                            repeat: n,
                            ..Default::default()
                        })
                    }
                }
                "opacity" => s.opacity = number(v).map(|n| n.clamp(0., 1.)),
                "overflow" if v == "hidden" || v == "clip" => {
                    s.overflow.x = Some(Overflow::Hidden);
                    s.overflow.y = Some(Overflow::Hidden);
                }
                "object-fit" => self.cover = v == "cover",
                _ => {}
            }
        }
        s.text.font_family = Some(text.font_family.clone());
        s.text.font_size = Some(text.font_size);
        s.text.line_height = Some(text.line_height);
        s.text.text_align = Some(text.text_align);
        s.text.color = Some(text.color);
    }
}
