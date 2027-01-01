// Rasterizing rtex display lists (realtime-tex docs/DISPLAY_LIST.md, "Rendering rules"); a port of
// realtime-tex-vsc-plugin webview/render.ts onto skrifa outlines and tiny-skia.
mod reflow;
mod resources;
pub mod viewer;

pub use reflow::*;
pub use resources::*;

use crate::engine::{DisplayList, FontDesc, ImageInfo, kpsewhich, kpsewhich_all};
use serde_json::Value;
use skrifa::font::Kind;
use skrifa::{DrawMemory, Font, GlyphId, PathSink, ScalerFont};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Transform};

/// Affine map [a, b, c, d, e, f]: x' = a·x + c·y + e, y' = b·x + d·y + f.
type Mat = [f64; 6];
const IDENTITY: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn mul(m: Mat, n: Mat) -> Mat {
    [
        m[0] * n[0] + m[2] * n[1],
        m[1] * n[0] + m[3] * n[1],
        m[0] * n[2] + m[2] * n[3],
        m[1] * n[2] + m[3] * n[3],
        m[0] * n[4] + m[2] * n[5] + m[4],
        m[1] * n[4] + m[3] * n[5] + m[5],
    ]
}

fn transform(m: Mat) -> Transform {
    Transform::from_row(
        m[0] as f32,
        m[1] as f32,
        m[2] as f32,
        m[3] as f32,
        m[4] as f32,
        m[5] as f32,
    )
}

/// One display-list line drawn translated by (dx, dy) sp.
#[derive(Clone)]
pub struct Row {
    pub dl: Arc<DisplayList>,
    pub line: usize,
    pub dx: f64,
    pub dy: f64,
}

/// What a page (or a crop of one) is made of.
pub struct Job {
    pub rows: Vec<Row>,
    /// Items outside lines (page number, headers), with their display list.
    pub other: Option<Arc<DisplayList>>,
    /// The region drawn, in sp: x, y, w, h.
    pub region: [f64; 4],
    /// Device pixels per sp.
    pub scale: f64,
    /// Draw this PDF page (from 0) first, for pages the display list cannot draw; then whiten
    /// `clear` (sp boxes of lines replaced by live rows) and draw `rows` over it.
    pub pdf: Option<(PathBuf, usize)>,
    pub clear: Vec<[f64; 4]>,
    /// Dark paper with light ink, for the dark theme; included graphics keep their colours.
    /// None: white paper, black ink.
    pub dark: Option<DarkPaper>,
    /// Vertical reflow shifts for `other` items (images, rules) below a live-edited
    /// paragraph whose line count changed before the background pass caught up.
    pub other_reflow: Vec<ReflowShift>,
}

/// Dark pages' paper, and the ink black text turns into on it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DarkPaper {
    pub paper: [u8; 3],
    pub ink: [u8; 3],
}

/// The dark pages unless the settings name others.
pub const DARK: DarkPaper = DarkPaper {
    paper: [0, 0, 0],
    ink: [224, 224, 224],
};

/// The ink for a colour on dark paper: black and near-black text turn light, colours stay,
/// blue ones lighter.
fn on_paper(c: [u8; 3], dark: Option<DarkPaper>) -> [u8; 3] {
    match dark {
        Some(d) if c.iter().all(|&v| v < 40) => d.ink,
        Some(_) => lift_blue(c.map(i32::from)).map(|v| v as u8),
        None => c,
    }
}

/// Blue is the one hue too dark to read on dark paper (the `changes` package's insertions are
/// it): half of what a colour has of blue over the rest is lent to the others.
fn lift_blue([r, g, b]: [i32; 3]) -> [i32; 3] {
    let more = (b - r.max(g)).max(0) / 2;
    [r + more, g + more, b]
}

/// RGBA pixels of a white page turned onto dark paper: white to the paper, black to the ink,
/// greys in between on the line from one to the other. A colour keeps its hue and only its
/// lightness is turned over (inverted, then turned half way round the colour wheel), so a red
/// curve stays red rather than going cyan.
fn onto_dark(px: &mut [u8], d: DarkPaper) {
    for px in px.as_chunks_mut::<4>().0 {
        let rgb = [px[0], px[1], px[2]].map(i32::from);
        let (hi, lo) = (rgb.into_iter().max(), rgb.into_iter().min());
        let turn = 255 - hi.unwrap_or(0) - lo.unwrap_or(0);
        // (between 255 - hi and 255 - lo, lifted towards the most of them: never out of range)
        let turned = lift_blue(rgb.map(|v| v + turn));
        for ((c, v), (p, i)) in px[..3]
            .iter_mut()
            .zip(turned)
            .zip(d.paper.into_iter().zip(d.ink))
        {
            let (p, i) = (i32::from(p), i32::from(i));
            *c = (p + (i - p) * v / 255) as u8;
        }
    }
}

/// The `areas` of the RGBA pixels `px`, rows `w` wide, as `clear` (the same page with no
/// background) shows them on `paper`. `clear` can be a pixel narrower or shorter than `px`
/// (the PDF's scaled size is truncated): what lies outside either is left alone.
fn keep_pictures(
    px: &mut [u8],
    w: u32,
    clear: &Pixmap,
    areas: &[hayro::kurbo::Rect],
    paper: [u8; 3],
) {
    let cw = clear.width();
    let h = (px.len() / 4 / w.max(1) as usize) as u32;
    let (xe, ye) = (w.min(cw), h.min(clear.height()));
    for a in areas {
        let (x0, x1) = (a.x0.floor().max(0.0) as u32, (a.x1.ceil() as u32).min(xe));
        let (y0, y1) = (a.y0.floor().max(0.0) as u32, (a.y1.ceil() as u32).min(ye));
        for y in y0..y1 {
            for x in x0..x1 {
                let (i, j) = ((y * w + x) as usize * 4, (y * cw + x) as usize * 4);
                // premultiplied: what is not covered is left to the paper
                let c = &clear.data()[j..j + 4];
                for k in 0..3 {
                    px[i + k] = c[k] + (u32::from(paper[k]) * u32::from(255 - c[3]) / 255) as u8;
                }
            }
        }
    }
}

/// Rasterize `job` on its paper: (width, height, BGRA pixels).
/// The display lists `job` draws glyphs from, each once (a page's rows are nearly all of
/// one): under a PDF, only the live rows' (the rest of the list is pictures).
fn glyph_lists(job: &Job) -> Vec<&Arc<DisplayList>> {
    let other = job.other.iter().filter(|_| job.pdf.is_none());
    let mut lists: Vec<&Arc<DisplayList>> = vec![];
    for dl in job.rows.iter().map(|r| &r.dl).chain(other) {
        if !lists.iter().any(|l| Arc::ptr_eq(l, dl)) {
            lists.push(dl);
        }
    }
    lists
}

pub fn render(fonts: &mut Resources, job: &Job) -> (u32, u32, Vec<u8>) {
    fonts.prepare(
        glyph_lists(job)
            .into_iter()
            .flat_map(|dl| dl.fonts.values()),
    );
    let [x0, y0, w, h] = job.region;
    let (pw, ph) = (
        ((w * job.scale).ceil() as u32).max(1),
        ((h * job.scale).ceil() as u32).max(1),
    );
    let paper = job.dark.map_or([255, 255, 255], |d| d.paper);
    // an impossible size: blank paper, one pixel stretched over the page
    let Some(mut pix) = Pixmap::new(pw, ph) else {
        return (1, 1, vec![paper[2], paper[1], paper[0], 255]);
    };
    pix.fill(tiny_skia::Color::from_rgba8(
        paper[0], paper[1], paper[2], 255,
    ));
    let base = [
        job.scale,
        0.0,
        0.0,
        job.scale,
        -x0 * job.scale,
        -y0 * job.scale,
    ];
    // the PDF can be caught mid-write by the next pass; a parser panic then falls back to the
    // display list instead of leaving the page blank
    let from_pdf = job.pdf.as_ref().and_then(|(f, n)| {
        // (a layout the parser panicked on is left out of what is kept, and read again)
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let page = fonts.layout_page(f, *n, pw, ph)?;
            // a PDF page on its own (a saved one) has no list to draw its pictures again from
            let pictures = (job.dark.is_some() && job.other.is_none())
                .then(|| fonts.layout_pictures(f, *n, pw, ph))
                .flatten();
            Some((page, pictures))
        }))
        .ok()
        .flatten()
    });
    if let Some((pdf, pictures)) = &from_pdf {
        // the page's own size and opaque: copied, which is many times quicker than drawn
        if (pdf.width(), pdf.height()) == (pw, ph) {
            pix.data_mut().copy_from_slice(pdf.data());
        } else {
            pix.draw_pixmap(
                0,
                0,
                pdf.as_ref().as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
        if let Some(d) = job.dark {
            // a PDF-drawn page (TikZ, a saved page) is turned onto dark paper, its colours
            // keeping their hue (the included pictures are drawn again below, as they were);
            // draw such pages from their display list when that can render TikZ
            onto_dark(pix.data_mut(), d);
            if let Some((clear, areas)) = pictures {
                keep_pictures(pix.data_mut(), pw, clear, areas, d.paper);
            }
        }
        let mut white = Paint::default();
        white.set_color_rgba8(paper[0], paper[1], paper[2], 255);
        for b in &job.clear {
            let pt = 65536.0;
            let r = Rect::from_ltrb(
                ((b[0] - x0 - pt) * job.scale) as f32,
                ((b[1] - y0 - pt) * job.scale) as f32,
                ((b[2] - x0 + pt) * job.scale) as f32,
                ((b[3] - y0 + pt) * job.scale) as f32,
            );
            if let Some(r) = r {
                pix.fill_rect(r, &white, Transform::identity(), None);
            }
        }
    }
    // A PDF-backed page omits ordinary rows from the job. If its PDF was
    // replaced mid-read, draw the display list rather than just the live rows.
    let fallback = job
        .other
        .as_ref()
        .filter(|_| job.pdf.is_some() && from_pdf.is_none());
    if let Some(dl) = fallback {
        fonts.prepare(dl.fonts.values());
    }
    let mut p = Painter {
        fonts,
        pix: &mut pix,
        base,
        cur: IDENTITY,
        mstack: vec![],
        stacks: HashMap::new(),
        color: on_paper([0, 0, 0], job.dark),
        dark: job.dark,
    };
    match job.other.as_ref() {
        Some(dl) if from_pdf.is_none() => p.draw_items(dl, &dl.other, 0.0, 0.0, &job.other_reflow),
        // included graphics keep their colours on dark paper: the inversion flipped them
        Some(dl) if job.dark.is_some() => p.draw_items(dl, &pictures(dl), 0.0, 0.0, &[]),
        _ => {}
    }
    if let Some(dl) = fallback {
        for l in &dl.lines {
            if !job
                .clear
                .iter()
                .any(|b| b[0] == l.x && b[1] == l.y - l.h && b[2] == l.x + l.w && b[3] == l.y + l.d)
            {
                p.draw_items(
                    dl,
                    &l.items,
                    0.,
                    reflow_dy(&job.other_reflow, l.x, l.x + l.w, l.y),
                    &[],
                );
            }
        }
    }
    for r in &job.rows {
        p.draw_items(&r.dl, &r.dl.lines[r.line].items, r.dx, r.dy, &[]);
    }
    let mut data = pix.take();
    for px in data.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    (pw, ph, data)
}

/// The page's included pictures, with the matrix changes that place them; not the ones rtex
/// draws itself (`cached_picture`), which have no file to draw from.
fn pictures(dl: &DisplayList) -> Vec<Value> {
    let lines = dl.lines.iter().flat_map(|l| &l.items);
    dl.other
        .iter()
        .chain(lines)
        .filter(|it| {
            let a = it.as_array().map_or(&[][..], Vec::as_slice);
            match a.first().and_then(Value::as_str) {
                Some("M") => true,
                Some("i") => a
                    .get(1)
                    .and_then(Value::as_i64)
                    .and_then(|ix| image_info(dl, ix))
                    .is_some_and(|i| !i.cached_picture),
                _ => false,
            }
        })
        .cloned()
        .collect()
}

struct Painter<'a> {
    fonts: &'a mut Resources,
    pix: &'a mut Pixmap,
    base: Mat,
    cur: Mat,
    mstack: Vec<Mat>,
    stacks: HashMap<i64, Vec<String>>,
    color: [u8; 3],
    dark: Option<DarkPaper>,
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

impl Painter<'_> {
    fn paint(&self) -> Paint<'static> {
        let mut paint = Paint::default();
        paint.set_color_rgba8(self.color[0], self.color[1], self.color[2], 255);
        paint.anti_alias = true;
        paint
    }

    fn draw_items(
        &mut self,
        dl: &DisplayList,
        items: &[Value],
        dx: f64,
        dy: f64,
        shifts: &[ReflowShift],
    ) {
        // `cur` moved with the text around an item at `y`; None when the item waits undrawn
        let shift_mat = |cur: Mat, x0: f64, x1: f64, y: f64, top: f64, bottom: f64| {
            if shifts.is_empty() {
                return Some(cur);
            }
            let px0 = cur[0] * x0 + cur[2] * y + cur[4];
            let px1 = cur[0] * x1 + cur[2] * y + cur[4];
            let (x0, x1, py) = (px0.min(px1), px0.max(px1), |v: f64| {
                cur[1] * x0 + cur[3] * v + cur[5]
            });
            if waits(shifts, [x0, x1], py(y), py(top), py(bottom)) {
                return None;
            }
            let extra = reflow_dy(shifts, x0, x1, py(y));
            Some(mul([1.0, 0.0, 0.0, 1.0, 0.0, extra], cur))
        };
        let font_by_id: HashMap<i64, &FontDesc> = dl
            .fonts
            .iter()
            .filter_map(|(k, v)| k.parse::<i64>().ok().map(|id| (id, v)))
            .collect();
        for it in items {
            let Some(a) = it.as_array() else { continue };
            match a.first().and_then(Value::as_str) {
                Some("g") if a.len() >= 6 => {
                    let Some(&desc) = a[1].as_i64().and_then(|id| font_by_id.get(&id)) else {
                        continue;
                    };
                    let size = desc.size.unwrap_or(655360.0);
                    let char = num(&a[2]) as u32;
                    let index = a[3].as_u64().map(|i| i as u32);
                    let ef = a.get(7).map(num).unwrap_or(0.0);
                    let (desc_slant, desc_extend) =
                        (desc.slant.unwrap_or(0.0), desc.extend.unwrap_or(0.0));
                    let paint = self.paint();
                    let (gx, gy) = (num(&a[4]) + dx, num(&a[5]) + dy);
                    let Some(cur) = shift_mat(self.cur, gx, gx, gy, gy - size, gy) else {
                        continue;
                    };
                    let m0 = mul(self.base, cur);
                    let Some(f) = self.fonts.load(desc) else {
                        continue;
                    };
                    let s = size / f.upem;
                    let mut hx = (1.0 + ef / 1_000_000.0)
                        * if desc_extend != 0.0 {
                            desc_extend / 1000.0
                        } else {
                            1.0
                        };
                    let mut slant = desc_slant / 1000.0;
                    if f.type1 {
                        hx *= f.extend;
                        if slant == 0.0 {
                            slant = f.slant;
                        }
                    }
                    let m = mul(m0, [s * hx, 0.0, s * slant, -s, gx, gy]);
                    if let Some(path) = f.path(char, index) {
                        self.pix
                            .fill_path(path, &paint, FillRule::Winding, transform(m), None);
                    }
                }
                Some("r") if a.len() >= 5 => {
                    let (rx, ry, rw, rh) =
                        (num(&a[1]) + dx, num(&a[2]) + dy, num(&a[3]), num(&a[4]));
                    let Some(cur) = shift_mat(self.cur, rx, rx + rw, ry, ry, ry + rh) else {
                        continue;
                    };
                    let m = mul(self.base, cur);
                    // keep hairlines visible: at least 0.75 device px
                    let min_w = 0.75 / m[0].hypot(m[1]);
                    let min_h = 0.75 / m[2].hypot(m[3]);
                    let (x, y, w, h) = (rx, ry, rw.max(min_w), rh.max(min_h));
                    // device-space rect for axis-aligned transforms keeps f32 precision
                    let t = |px: f64, py: f64| {
                        (m[0] * px + m[2] * py + m[4], m[1] * px + m[3] * py + m[5])
                    };
                    let (ax, ay) = t(x, y);
                    let (bx, by) = t(x + w, y + h);
                    if let Some(r) = Rect::from_ltrb(
                        ax.min(bx) as f32,
                        ay.min(by) as f32,
                        ax.max(bx) as f32,
                        ay.max(by) as f32,
                    ) {
                        self.pix
                            .fill_rect(r, &self.paint(), Transform::identity(), None);
                    }
                }
                Some("i") if a.len() >= 6 => {
                    let (x, y, iw_sp) = (num(&a[2]) + dx, num(&a[3]) + dy, num(&a[4]));
                    let ih_sp = num(&a[5]);
                    let Some(cur) = shift_mat(self.cur, x, x + iw_sp, y, y, y + ih_sp) else {
                        continue;
                    };
                    let m = mul(self.base, cur);
                    let (ax, ay, aw, ah) =
                        (m[0] * x + m[4], m[3] * y + m[5], iw_sp * m[0], ih_sp * m[3]);
                    // (a mirrored or turned picture goes left or up from there)
                    let px = |v: f64| v.abs().round().max(1.0) as u32;
                    let (iw, ih) = (px(aw), px(ah));
                    let img = image_info(dl, a[1].as_i64().unwrap_or(0))
                        .filter(|i| !i.cached_picture)
                        .and_then(|i| self.fonts.image(i, iw, ih));
                    if let Some(img) = img {
                        let t = Transform::from_row(
                            (aw / img.width() as f64) as f32,
                            0.0,
                            0.0,
                            (ah / img.height() as f64) as f32,
                            ax as f32,
                            ay as f32,
                        );
                        let paint = PixmapPaint {
                            quality: tiny_skia::FilterQuality::Bilinear,
                            ..Default::default()
                        };
                        self.pix.draw_pixmap(0, 0, img.as_ref(), &paint, t, None);
                    } else if let Some(r) = Rect::from_ltrb(
                        ax.min(ax + aw) as f32,
                        ay.min(ay + ah) as f32,
                        ax.max(ax + aw) as f32,
                        ay.max(ay + ah) as f32,
                    ) {
                        // missing or unreadable file: a grey box where it goes
                        let mut paint = Paint::default();
                        paint.set_color_rgba8(128, 128, 128, 40);
                        self.pix.fill_rect(r, &paint, Transform::identity(), None);
                    }
                }
                Some("c") if a.len() >= 4 => {
                    let data = a[3].as_str().unwrap_or("").to_string();
                    let st = self.stacks.entry(a[1].as_i64().unwrap_or(0)).or_default();
                    // LuaTeX's colorstack command: 0 set, 1 push, 2 pop, 3 current; when absent, a
                    // non-empty string is a push and an empty one a pop
                    let op = a[2]
                        .as_i64()
                        .filter(|c| *c <= 3)
                        .unwrap_or(if data.trim().is_empty() { 2 } else { 1 });
                    match op {
                        0 => match st.last_mut() {
                            Some(top) => *top = data,
                            None => st.push(data),
                        },
                        1 => st.push(data),
                        2 => {
                            st.pop();
                        }
                        _ => continue,
                    }
                    self.color = on_paper(
                        st.last().and_then(|t| pdf_color(t)).unwrap_or([0, 0, 0]),
                        self.dark,
                    );
                }
                Some("M") if a.len() >= 4 => match a[1].as_str() {
                    Some("save") => self.mstack.push(self.cur),
                    Some("restore") => self.cur = self.mstack.pop().unwrap_or(IDENTITY),
                    _ => {
                        let v: Vec<f64> = a
                            .get(4)
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .split_whitespace()
                            .filter_map(|t| t.parse().ok())
                            .collect();
                        if v.len() == 4 {
                            // PDF matrices are y-up; display lists are y-down: conjugate by the flip
                            let (ma, mb, mc, md) = (v[0], -v[1], -v[2], v[3]);
                            let (px, py) = (num(&a[2]) + dx, num(&a[3]) + dy);
                            self.cur = mul(
                                self.cur,
                                [
                                    ma,
                                    mb,
                                    mc,
                                    md,
                                    px - (ma * px + mc * py),
                                    py - (mb * px + md * py),
                                ],
                            );
                        }
                    }
                },
                _ => {}
            }
        }
    }
}

/// Fill color (else stroke color) of a PDF color string such as "1 0 0 rg 1 0 0 RG".
fn pdf_color(data: &str) -> Option<[u8; 3]> {
    let t: Vec<&str> = data.split_whitespace().collect();
    let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (mut fill, mut stroke) = (None, None);
    for (i, op) in t.iter().enumerate() {
        let n = |k: usize| -> Option<Vec<f64>> {
            (i >= k).then(|| {
                t[i - k..i]
                    .iter()
                    .map(|s| s.parse().unwrap_or(0.0))
                    .collect()
            })
        };
        let rgb = match *op {
            "g" | "G" => n(1).map(|v| [c(v[0]), c(v[0]), c(v[0])]),
            "rg" | "RG" => n(3).map(|v| [c(v[0]), c(v[1]), c(v[2])]),
            "k" | "K" => n(4).map(|v| {
                [
                    c((1.0 - v[0]) * (1.0 - v[3])),
                    c((1.0 - v[1]) * (1.0 - v[3])),
                    c((1.0 - v[2]) * (1.0 - v[3])),
                ]
            }),
            _ => None,
        };
        let Some(rgb) = rgb else { continue };
        if op.chars().all(|ch| ch.is_lowercase()) {
            fill.get_or_insert(rgb);
        } else {
            stroke.get_or_insert(rgb);
        }
    }
    fill.or(stroke)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_impossible_page_is_blank_paper() {
        let job = Job {
            rows: vec![],
            other: None,
            region: [0.0, 0.0, 1e9, 1e9],
            scale: 1e3,
            pdf: None,
            clear: vec![],
            dark: None,
            other_reflow: vec![],
        };
        let (w, h, px) = render(&mut Resources::default(), &job);
        assert_eq!((w, h, px), (1, 1, vec![255; 4]));
    }

    #[test]
    fn a_page_from_the_pdf_asks_for_no_fonts_of_its_own() {
        let list = || -> Arc<DisplayList> {
            Arc::new(serde_json::from_value(serde_json::json!({"lines": []})).unwrap())
        };
        let (page, live) = (list(), list());
        let mut job = Job {
            rows: vec![],
            other: Some(page),
            region: [0.0, 0.0, 1.0, 1.0],
            scale: 1.0,
            pdf: Some(("layout.pdf".into(), 0)),
            clear: vec![],
            dark: None,
            other_reflow: vec![],
        };
        assert!(glyph_lists(&job).is_empty());
        // a line typed on it is drawn from glyphs, its list once however many rows it has
        let row = Row {
            dl: live.clone(),
            line: 0,
            dx: 0.0,
            dy: 0.0,
        };
        job.rows = vec![row.clone(), row];
        let got = glyph_lists(&job);
        assert!(got.len() == 1 && Arc::ptr_eq(got[0], &live));
        job.pdf = None;
        assert_eq!(glyph_lists(&job).len(), 2);
    }

    #[test]
    fn parses_colors() {
        assert_eq!(pdf_color("1 0 0 rg 0 0 1 RG"), Some([255, 0, 0]));
    }

    /// A one-page 40×20 PDF at a path of its own: `content` drawn with a 2×1 picture `/P`,
    /// red and then fully clear.
    fn picture_pdf(name: &str, content: &str) -> PathBuf {
        let stream = |dict: &str, data: &str| {
            format!(
                "<< {dict} /Length {} >>\nstream\n{data}\nendstream",
                data.len()
            )
        };
        let image = "/Type /XObject /Subtype /Image /Width 2 /Height 1 /BitsPerComponent 8 /Filter /ASCIIHexDecode";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 40 20] /Contents 4 0 R /Resources << /XObject << /P 5 0 R >> >> >>".to_string(),
            stream("", content),
            stream(&format!("{image} /ColorSpace /DeviceRGB /SMask 6 0 R"), "ff0000ff0000>"),
            stream(&format!("{image} /ColorSpace /DeviceGray"), "ff00>"),
        ];
        let mut out = "%PDF-1.5\n".to_string();
        let mut at = vec![];
        for (i, o) in objects.iter().enumerate() {
            at.push(out.len());
            out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let xref = out.len();
        let n = objects.len() + 1;
        out += &format!("xref\n0 {n}\n0000000000 65535 f \n");
        for a in at {
            out += &format!("{a:010} 00000 n \n");
        }
        out += &format!("trailer\n<< /Size {n} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
        let file =
            std::env::temp_dir().join(format!("rtd-picture-{name}-{}.pdf", std::process::id()));
        std::fs::write(&file, out).unwrap();
        file
    }

    #[test]
    fn a_pdf_page_on_its_own_keeps_its_pictures_colours_on_dark_paper() {
        // the picture at the left (red half, clear half), a black square right of it
        let whole = picture_pdf("whole", "q 20 0 0 20 0 0 cm /P Do Q 30 0 10 20 re f");
        // the picture over the whole page but cut to its left quarter: the square is outside it
        let cut = picture_pdf(
            "cut",
            "q 0 0 10 20 re W n 40 0 0 20 0 0 cm /P Do Q 30 0 10 20 re f",
        );
        let at = |file: &Path, x: usize| {
            let job = Job {
                rows: vec![],
                other: None,
                region: [0.0, 0.0, 40.0, 20.0],
                scale: 1.0,
                pdf: Some((file.to_path_buf(), 0)),
                clear: vec![],
                dark: Some(DARK),
                other_reflow: vec![],
            };
            let (w, _, px) = render(&mut Resources::default(), &job);
            let i = (10 * w as usize + x) * 4;
            [px[i + 2], px[i + 1], px[i]]
        };
        assert_eq!(at(&whole, 5), [255, 0, 0], "the picture");
        assert_eq!(at(&whole, 15), [0, 0, 0], "clear in the picture: paper");
        assert_eq!(at(&whole, 25), [0, 0, 0], "paper");
        assert_eq!(at(&whole, 35), [224, 224, 224], "ink");
        assert_eq!(at(&cut, 5), [255, 0, 0], "what is left of the picture");
        assert_eq!(
            at(&cut, 35),
            [224, 224, 224],
            "ink outside the picture's clip"
        );
        let _ = std::fs::remove_file(whole);
        let _ = std::fs::remove_file(cut);
    }

    /// `file` drawn over a page `size` px wide and high.
    fn figure_job(file: &Path, size: f64) -> Job {
        let pt = 65536.0;
        let dl: DisplayList = serde_json::from_value(serde_json::json!({
            "other": [["i", 1, 0, 0, size * pt, size * pt]],
            "images_info": {"1": {"file": file}},
        }))
        .unwrap();
        Job {
            rows: vec![],
            other: Some(Arc::new(dl)),
            region: [0.0, 0.0, size * pt, size * pt],
            scale: 1.0 / pt,
            pdf: None,
            clear: vec![],
            dark: None,
            other_reflow: vec![],
        }
    }

    #[test]
    fn a_figure_written_again_is_drawn_as_it_is_now() {
        let mut res = Resources::default();
        // the middle of the page, as RGB
        let mut shown = |file: &Path| {
            let (w, h, px) = render(&mut res, &figure_job(file, 40.0));
            let i = ((h / 2 * w + w / 2) * 4) as usize;
            [px[i + 2], px[i + 1], px[i]]
        };
        for kind in ["png", "jpg"] {
            let file =
                std::env::temp_dir().join(format!("rtd-again-{}.{kind}", std::process::id()));
            for grey in [255, 0, 255] {
                let dot = image::RgbImage::from_pixel(8, 8, image::Rgb([grey; 3]));
                dot.save(&file).unwrap();
                assert_eq!(shown(&file), [grey; 3], "{kind}");
                assert_eq!(shown(&file), [grey; 3], "{kind}, drawn again as it was");
            }
            std::fs::remove_file(&file).unwrap();
            assert_ne!(shown(&file), [255; 3], "{kind}: a grey box when it is gone");
        }
        let black = picture_pdf("again", "0 0 40 20 re f");
        assert_eq!(shown(&black), [0; 3]);
        assert_eq!(picture_pdf("again", "1 g 0 0 40 20 re f"), black);
        assert_eq!(shown(&black), [255; 3], "pdf");
        std::fs::remove_file(black).unwrap();
    }

    /// A picture mirrored (`\reflectbox`) or turned over (`angle=180`) has all its pixels, the other
    /// way round; one that cannot be read has its grey box.
    #[test]
    fn a_mirrored_picture_is_drawn_in_full() {
        let file = std::env::temp_dir().join(format!("rtd-mirror-{}.png", std::process::id()));
        let left_red_top_dark = |x: u32, y: u32| {
            let light = if y < 40 { 0 } else { 200 };
            image::Rgb(if x < 40 {
                [255, light, 0]
            } else {
                [0, light, 255]
            })
        };
        let picture = image::RgbImage::from_fn(80, 80, left_red_top_dark);
        picture.save(&file).unwrap();
        let pt = 65536.0;
        let shown = |matrix: &str, file: &Path| {
            let mut job = figure_job(file, 80.0);
            // about the middle of the page
            let dl: DisplayList = serde_json::from_value(serde_json::json!({
                "other": [["M", "save", 0, 0], ["M", "set", 40.0 * pt, 40.0 * pt, matrix],
                    ["i", 1, 0, 0, 80.0 * pt, 80.0 * pt], ["M", "restore", 0, 0]],
                "images_info": {"1": {"file": file}},
            }))
            .unwrap();
            job.other = Some(Arc::new(dl));
            let (w, _, px) = render(&mut Resources::default(), &job);
            [(20, 20), (60, 20), (20, 60), (60, 60)].map(|(x, y): (usize, usize)| {
                let i = (y * w as usize + x) * 4;
                [px[i + 2], px[i + 1], px[i]]
            })
        };
        let (a, b, c, d) = ([255, 0, 0], [0, 0, 255], [255, 200, 0], [0, 200, 255]);
        assert_eq!(shown("1 0 0 1", &file), [a, b, c, d]);
        assert_eq!(shown("-1 0 0 1", &file), [b, a, d, c]);
        assert_eq!(shown("-1 0 0 -1", &file), [d, c, b, a]);
        assert_eq!(shown("1 0 0 -1", &file), [c, d, a, b]);
        std::fs::remove_file(&file).unwrap();
        let grey = shown("1 0 0 1", &file);
        assert_ne!(grey[0], [255; 3]);
        assert_eq!(shown("-1 0 0 -1", &file), grey);
    }

    #[test]
    fn a_shrunk_photo_is_even_and_an_enlarged_one_has_all_its_pixels() {
        let file = std::env::temp_dir().join(format!("rtd-shrunk-{}.png", std::process::id()));
        // stripes a pixel wide, black and white: grey from afar, stripes from near
        let stripes =
            image::GrayImage::from_fn(800, 800, |x, _| image::Luma([(x % 2) as u8 * 255]));
        stripes.save(&file).unwrap();
        let mut res = Resources::default();
        // from the darkest to the lightest of the page's middle row
        let mut range = |size: f64| {
            let (w, h, px) = render(&mut res, &figure_job(&file, size));
            let row = &px[(h / 2 * w * 4) as usize..][..(w * 4) as usize];
            let middle = row.chunks(4).skip(4).take(w as usize - 8).map(|p| p[0]);
            (middle.clone().min().unwrap(), middle.max().unwrap())
        };
        let (dark, light) = range(90.0);
        assert!(dark > 110 && light < 145, "{dark} to {light}: not even");
        // drawn small first, it is as sharp as it is once zoomed in on, and even again after
        assert_eq!(range(800.0), (0, 255));
        assert_eq!(range(90.0), (dark, light));
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_page_of_large_photos_is_not_read_again_for_each_letter() {
        use std::time::{Duration, Instant};
        // six of 9 megapixels, 36 MB each as they are
        let files: Vec<PathBuf> = (0..6)
            .map(|i| std::env::temp_dir().join(format!("rtd-large-{i}-{}.png", std::process::id())))
            .collect();
        let photo = image::RgbImage::from_fn(3000, 3000, |x, y| {
            image::Rgb([(x / 12) as u8, (y / 12) as u8, 90])
        });
        photo.save(&files[0]).unwrap();
        for f in &files[1..] {
            std::fs::copy(&files[0], f).unwrap();
        }
        let mut res = Resources::default();
        let mut page = || {
            let t = Instant::now();
            for f in &files {
                render(&mut res, &figure_job(f, 500.0));
            }
            t.elapsed()
        };
        let first = page();
        let again = (0..3).map(|_| page()).min().unwrap_or(Duration::MAX);
        assert!(again * 4 < first, "{first:?}, then {again:?}");
        for f in files {
            std::fs::remove_file(f).unwrap();
        }
    }

    #[test]
    fn dark_paper_draws_light_ink() {
        let pt = 65536.0;
        let dl: DisplayList = serde_json::from_value(serde_json::json!({
            "lines": [{"x": 0, "y": 10.0 * pt, "w": 10.0 * pt, "h": 10.0 * pt, "d": 0, "items": [["r", 0, 0, 10.0 * pt, 10.0 * pt]]}],
        }))
        .unwrap();
        let dl = Arc::new(dl);
        let job = |dark| Job {
            rows: vec![Row {
                dl: dl.clone(),
                line: 0,
                dx: 0.0,
                dy: 0.0,
            }],
            other: None,
            region: [0.0, 0.0, 20.0 * pt, 20.0 * pt],
            scale: 1.0 / pt,
            pdf: None,
            clear: vec![],
            dark,
            other_reflow: vec![],
        };
        // BGRA
        let at = |dark, x: usize, y: usize| {
            let (w, _, px) = render(&mut Resources::default(), &job(dark));
            let i = (y * w as usize + x) * 4;
            [px[i + 2], px[i + 1], px[i]]
        };
        assert_eq!(at(Some(DARK), 15, 15), [0, 0, 0]);
        assert_eq!(at(Some(DARK), 5, 5), [224, 224, 224]);
        assert_eq!(at(None, 15, 15), [255, 255, 255]);
        assert_eq!(at(None, 5, 5), [0, 0, 0]);
        // paper and ink of one's own
        let navy = DarkPaper {
            paper: [16, 24, 48],
            ink: [250, 240, 200],
        };
        assert_eq!(at(Some(navy), 15, 15), navy.paper);
        assert_eq!(at(Some(navy), 5, 5), navy.ink);
    }

    #[test]
    fn a_picture_pushed_onto_the_foot_waits() {
        let pt = 65536.0;
        // two pictures without a file, so grey boxes, and the rule of a footnote
        let dl: DisplayList = serde_json::from_value(serde_json::json!({
            "other": [
                ["i", 1, 0, 20.0 * pt, 20.0 * pt, 20.0 * pt],
                ["i", 1, 60.0 * pt, 50.0 * pt, 20.0 * pt, 20.0 * pt],
                ["r", 0, 85.0 * pt, 50.0 * pt, 2.0 * pt],
            ],
        }))
        .unwrap();
        let job = Job {
            rows: vec![],
            other: Some(Arc::new(dl)),
            region: [0.0, 0.0, 100.0 * pt, 100.0 * pt],
            scale: 1.0 / pt,
            pdf: None,
            clear: vec![],
            dark: None,
            // 20pt down, over a foot that starts at 80pt
            other_reflow: vec![ReflowShift {
                after_y: 10.0 * pt,
                foot_y: 80.0 * pt,
                live_y: 15.0 * pt,
                col_x0: 0.0,
                col_x1: 100.0 * pt,
                dy: 20.0 * pt,
            }],
        };
        let (w, _, px) = render(&mut Resources::default(), &job);
        let white = |x: usize, y: usize| px[(y * w as usize + x) * 4] == 255;
        assert!(white(5, 30) && !white(5, 50), "the one that fits moves");
        assert!(
            white(65, 60) && white(65, 75),
            "the one that does not waits"
        );
        assert!(!white(5, 86), "the rule stays");
    }

    #[test]
    fn a_pdf_drawn_page_draws_its_pictures_again() {
        let pt = 65536.0;
        let dl: DisplayList = serde_json::from_value(serde_json::json!({
            "other": [["M", "save"], ["i", 1, 0, 0, pt, pt], ["g", 1, 65, 0, 0, 0], ["M", "restore"]],
            "lines": [{"x": 0, "y": 0, "w": pt, "h": pt, "d": 0, "items": [["i", 2, 0, 0, pt, pt], ["r", 0, 0, pt, pt]]}],
            "images_info": {"1": {"file": "pic.png"}, "2": {"file": "tikz.pdf", "page": 1, "cached_picture": true}},
        }))
        .unwrap();
        let kinds: Vec<String> = pictures(&dl)
            .iter()
            .map(|it| it[0].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            kinds,
            ["M", "i", "M"],
            "the picture and its placing, no glyph, rule or cached picture"
        );
    }

    #[test]
    fn a_pdf_drawn_page_turns_onto_the_dark_paper() {
        let navy = DarkPaper {
            paper: [16, 24, 48],
            ink: [250, 240, 200],
        };
        // white, black, mid gray, as RGBA
        let mut px = [255, 255, 255, 255, 0, 0, 0, 255, 128, 128, 128, 255];
        onto_dark(&mut px, navy);
        assert_eq!(px[..3], navy.paper);
        assert_eq!(px[4..7], navy.ink);
        assert_eq!(px[8..11], [132, 131, 123]);
        // the default dark paper as before: black paper, ink 224
        let mut px = [255, 255, 255, 255, 0, 0, 0, 255, 128, 128, 128, 255];
        onto_dark(&mut px, DARK);
        assert_eq!(px[..11], [0, 0, 0, 255, 224, 224, 224, 255, 111, 111, 111]);
    }

    #[test]
    fn a_pdf_drawn_page_keeps_its_colours_on_the_dark_paper() {
        // red, blue, a light yellow fill, as RGBA: each keeps its hue, its lightness turned over
        let mut px = [255, 0, 0, 255, 0, 0, 255, 255, 255, 255, 200, 255];
        onto_dark(&mut px, DARK);
        assert_eq!(px[..3], [224, 0, 0], "red stays red, not cyan");
        assert_eq!(
            px[4..7],
            [111, 111, 224],
            "blue stays blue, light enough to read"
        );
        assert_eq!(on_paper([0, 0, 255], Some(DARK)), [127, 127, 255]);
        assert_eq!(on_paper([0, 0, 255], None), [0, 0, 255]);
        assert_eq!(
            px[8..11],
            [48, 48, 0],
            "a pale fill turns dark, still yellow"
        );
    }

    #[test]
    fn pictures_are_kept_when_the_clear_page_is_a_pixel_smaller() {
        // 595 pt drawn 1623 px wide: the clear page comes out truncated, 1622 × 3
        let (w, h) = (1623u32, 4u32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        let mut clear = Pixmap::new(w - 1, h - 1).unwrap();
        clear.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        // a picture over the whole page, reaching its last column and row
        let all = hayro::kurbo::Rect::new(0.0, 0.0, f64::from(w), f64::from(h));
        keep_pictures(&mut px, w, &clear, &[all], [0, 0, 0]);
        let at = |x: u32, y: u32| &px[((y * w + x) * 4) as usize..][..3];
        // each row of the clear page lands on its own row, not sheared
        assert_eq!(at(0, 1), [255, 0, 0]);
        assert_eq!(at(w - 2, 2), [255, 0, 0]);
        // what the clear page does not reach is left as it was
        assert_eq!(at(w - 1, 0), [0, 0, 0]);
        assert_eq!(at(0, h - 1), [0, 0, 0]);
    }
}
