//! One vector layer per page. All geometry stays in fractional page pixels;
//! GPUI applies the window's device scale when it paints the paths.
use super::*;

pub(super) fn lines<'a>(
    objects: impl Iterator<Item = &'a Object>,
    page: u32,
    zoom: f32,
    dark: bool,
) -> Option<AnyElement> {
    let lines: Vec<_> = objects
        .filter(|o| o.page == page && o.picture.is_none())
        .filter_map(|o| {
            let [x, y, u, v] = o.points.map(|n| page_px(n as f64, zoom));
            let width = o.style.width as f32 * zoom / 10.;
            let shape = geometry(point(x, y), point(u, v), width, zoom, o.tips)?;
            // Match render::on_paper: lift near-black ink, not saturated colours.
            let [_, r, g, b] = o.style.color.to_be_bytes();
            let color = if dark && r.max(g).max(b) < 40 {
                palette::ink(true)
            } else {
                rgb(o.style.color).into()
            };
            Some((shape, width, o.style.pattern, color))
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(
        canvas(
            |_, _, _| {},
            move |bounds, _, win, _| {
                let at = |p: Point<f32>| bounds.origin + p.map(px);
                let visible = win.content_mask().bounds - bounds.origin;
                for (shape, width, pattern, color) in lines {
                    if !shape.bounds.map(px).intersects(&visible) {
                        continue;
                    }
                    if let Some((a, b, length)) = shape.shaft {
                        let (dash, opacity) = dashes(pattern, width, length, win.scale_factor());
                        let mut stroke =
                            PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                                line_width: width,
                                line_cap: LineCap::Round,
                                ..Default::default()
                            }));
                        if !dash.is_empty() {
                            let mut lengths = [px(0.); 4];
                            for (slot, multiple) in lengths.iter_mut().zip(dash) {
                                *slot = px(width * multiple);
                            }
                            stroke = stroke.dash_array(&lengths[..dash.len()]);
                        }
                        stroke.move_to(at(a));
                        stroke.line_to(at(b));
                        if let Ok(path) = stroke.build() {
                            win.paint_path(path, color.opacity(opacity));
                        }
                    }
                    if shape.heads.iter().any(Option::is_some) {
                        // Same winding + nonzero fill keeps overlapping short arrows solid.
                        let mut fill =
                            PathBuilder::fill().with_style(PathStyle::Fill(FillOptions {
                                fill_rule: FillRule::NonZero,
                            }));
                        for [tip, left, right] in shape.heads.into_iter().flatten() {
                            fill.move_to(at(tip));
                            fill.line_to(at(left));
                            fill.line_to(at(right));
                            fill.close();
                        }
                        if let Ok(path) = fill.build() {
                            win.paint_path(path, color);
                        }
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
        .into_any_element(),
    )
}

struct Geometry {
    bounds: Bounds<f32>,
    shaft: Option<(Point<f32>, Point<f32>, f32)>,
    heads: [Option<[Point<f32>; 3]>; 2],
}

fn geometry(a: Point<f32>, b: Point<f32>, width: f32, zoom: f32, tips: u8) -> Option<Geometry> {
    let delta = b - a;
    let length = delta.x.hypot(delta.y);
    if length == 0. || !length.is_finite() || width <= 0. {
        return None;
    }
    let along = delta / length;
    let depth = (4.5 * width + 2. * zoom).min(length * 0.45);
    let half = 1.5 * width + zoom;
    let side = point(-along.y, along.x) * half;
    let start = if matches!(tips, 2 | 3) { depth } else { 0. };
    let end = if matches!(tips, 1 | 2) { depth } else { 0. };
    let from = a + along * start;
    let to = b - along * end;
    // The shaft (including dash phase) starts at the base of a start tip.
    let remaining = length - start - end;
    let bounds = Bounds::from_corners(
        point(a.x.min(b.x), a.y.min(b.y)),
        point(a.x.max(b.x), a.y.max(b.y)),
    );
    Some(Geometry {
        bounds: bounds.dilate(if tips == 0 { width / 2. } else { depth + half }),
        shaft: (remaining > 0.).then_some((from, to, remaining)),
        heads: [
            (start > 0.).then_some([a, from + side, from - side]),
            (end > 0.).then_some([b, to - side, to + side]),
        ],
    })
}

/// Dash lengths in stroke widths, and the shaft opacity. Average out repeats
/// below device resolution and bound the work GPUI spends outlining huge paths.
fn dashes(pattern: u8, width: f32, length: f32, scale: f32) -> (&'static [f32], f32) {
    let dash: &[f32] = match pattern {
        1 => &[5., 3.],
        2 => &[0.1, 2.5],
        3 => &[5., 2.5, 0.1, 2.5],
        _ => return (&[], 1.),
    };
    let period: f32 = dash.iter().sum();
    let marks = (dash.len() / 2) as f32;
    let repeats = length / (period * width);
    if repeats * marks > 4096. || (repeats > 1. && period * width * scale < 2.) {
        // Each pair of semicircular caps adds a disk to the painted area.
        let on: f32 = dash.iter().step_by(2).sum();
        return (&[], (on + marks * std::f32::consts::FRAC_PI_4) / period);
    }
    (dash, 1.)
}

#[cfg(test)]
mod tests {
    use super::{Point, dashes, geometry, point};

    #[test]
    fn tip_modes_trim_only_the_enabled_ends() {
        let (a, b) = (point(1., 3.), point(101., 3.));
        for (tips, start, end) in [(0, 0., 0.), (1, 0., 13.), (2, 13., 13.), (3, 13., 0.)] {
            let g = geometry(a, b, 2., 2., tips).unwrap();
            assert_eq!(g.heads[0].map(|h| h[0]), (start > 0.).then_some(a));
            assert_eq!(g.heads[1].map(|h| h[0]), (end > 0.).then_some(b));
            assert_eq!(
                g.shaft,
                Some((
                    point(1. + start, 3.),
                    point(101. - end, 3.),
                    100. - start - end
                ))
            );
        }
    }

    #[test]
    fn diagonal_head_is_centered_perpendicular_and_scales_with_zoom() {
        for zoom in [0.75, 1., 2.5] {
            let a = point(30., 40.) * zoom;
            let b = point(0., 0.);
            let g = geometry(a, b, zoom, zoom, 1).unwrap();
            let [tip, p, q] = g.heads[1].unwrap();
            let base = g.shaft.unwrap().1;
            assert_eq!(tip, b);
            let near = |v: Point<f32>| assert!(v.x.hypot(v.y) < 1e-5);
            near(base - point(3.9, 5.2) * zoom);
            near(p - base - point(-2., 1.5) * zoom);
            near(q - base - point(2., -1.5) * zoom);
        }
    }

    #[test]
    fn coincident_endpoints_and_overlapping_heads_do_not_make_a_backwards_line() {
        let a = point(0., 0.);
        assert!(geometry(a, a, 1., 1., 1).is_none());
        let g = geometry(a, point(0., 4.), 1., 1., 2).unwrap();
        assert!(g.shaft.unwrap().2 > 0.);
        assert!(g.heads.iter().all(Option::is_some));
    }

    #[test]
    fn dash_guard_uses_device_period_not_the_short_dot_length() {
        for (pattern, expected) in [
            (1, &[5., 3.][..]),
            (2, &[0.1, 2.5]),
            (3, &[5., 2.5, 0.1, 2.5]),
        ] {
            assert_eq!(dashes(pattern, 0.4, 100., 2.), (expected, 1.));
            let (dash, opacity) = dashes(pattern, 1., 100_000., 2.);
            assert!(dash.is_empty() && opacity > 0. && opacity < 1.);
        }
        assert!(dashes(2, 0.4, 100., 1.).0.is_empty());
        assert_eq!(dashes(0, 0.1, 100_000., 1.), (&[][..], 1.));
    }
}
