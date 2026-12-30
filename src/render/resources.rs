// Fonts and images for drawing display lists: OpenType and Type1 fonts through skrifa (TFM fonts
// via pdftex.map and .enc files), PNG/JPEG through image, PDF pages through hayro.
use super::*;

pub(super) struct MapEntry {
    font_file: Option<String>,
    enc_file: Option<String>,
    pub(super) slant: f64,
    pub(super) extend: f64,
}

/// pdftex.map: which Type1 file (and encoding) draws a TFM font.
type FontMap = HashMap<String, Option<MapEntry>>;

// Remember missing fonts too. A TeX installation may have tens of thousands
// of entries, but the page typically uses just a handful.
fn parse_map(text: &str, wanted: &[String]) -> FontMap {
    let mut out: FontMap = wanted.iter().map(|name| (name.clone(), None)).collect();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('%') || line.starts_with('#') {
            continue;
        }
        let name = line.split_whitespace().next().unwrap_or_default();
        let Some(slot) = out.get_mut(name) else {
            continue;
        };
        if slot.is_some() {
            continue;
        }
        let mut tokens = Vec::new();
        let mut rest = line;
        while let Some(t) = rest.trim_start().chars().next() {
            rest = rest.trim_start();
            if t == '"' {
                let end = rest[1..].find('"').map_or(rest.len(), |i| i + 2);
                tokens.push(&rest[..end]);
                rest = &rest[end..];
            } else {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                tokens.push(&rest[..end]);
                rest = &rest[end..];
            }
        }
        let mut e = MapEntry {
            font_file: None,
            enc_file: None,
            slant: 0.0,
            extend: 1.0,
        };
        for t in &tokens[1..] {
            if let Some(ps) = t.strip_prefix('"') {
                let w: Vec<&str> = ps.trim_end_matches('"').split_whitespace().collect();
                for i in 1..w.len() {
                    if w[i] == "SlantFont" {
                        e.slant = w[i - 1].parse().unwrap_or(0.0);
                    }
                    if w[i] == "ExtendFont" {
                        e.extend = w[i - 1].parse().unwrap_or(1.0);
                    }
                }
            } else if t.starts_with('<') {
                let f = t.trim_start_matches(['<', '[']);
                if f.to_ascii_lowercase().ends_with(".enc") {
                    e.enc_file = Some(f.to_string());
                } else if !f.is_empty() {
                    e.font_file = Some(f.to_string());
                }
            }
        }
        *slot = Some(e);
    }
    out
}

/// Each of `files` with where TeX keeps it (None: TeX has it not), asked in one run.
fn look_up(files: &[String]) -> HashMap<String, Option<PathBuf>> {
    let names: Vec<&str> = files.iter().map(String::as_str).collect();
    let mut got = kpsewhich_all(&names);
    files.iter().map(|f| (f.clone(), got.remove(f))).collect()
}

/// `Resources::prepare`, ahead of the drawing: TeX is asked with the fonts unlocked, so that
/// pages can be drawn meanwhile.
pub fn prepare_ahead<'a>(
    resources: &std::sync::Mutex<Resources>,
    fonts: impl Iterator<Item = &'a FontDesc>,
) {
    let lock = || resources.lock().unwrap_or_else(|e| e.into_inner());
    let (wanted, missing) = {
        let r = lock();
        let wanted = r.unloaded(fonts);
        let missing = r.unmapped(&wanted);
        (wanted, missing)
    };
    if wanted.is_empty() {
        return;
    }
    if !missing.is_empty() {
        let map = font_map(&missing);
        lock().map.extend(map);
    }
    let files = lock().unfound(&wanted);
    if !files.is_empty() {
        let got = look_up(&files);
        lock().found.extend(got);
    }
}

/// Read only the requested entries from TeX's pdftex.map.
fn font_map(wanted: &[String]) -> FontMap {
    kpsewhich("pdftex.map")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| parse_map(&t, wanted))
        .unwrap_or_else(|| parse_map("", wanted))
}

/// Glyph names of an .enc file (`/Name [ /a /b … ] def`), indexed by code.
pub(super) fn parse_enc(text: &str) -> Vec<String> {
    let clean: String = text
        .lines()
        .map(|l| l.split('%').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" ");
    let (Some(a), Some(b)) = (clean.find('['), clean.rfind(']')) else {
        return vec![];
    };
    clean[a + 1..b.max(a + 1)]
        .split_whitespace()
        .filter_map(|t| t.strip_prefix('/'))
        .map(String::from)
        .collect()
}

pub(super) struct Loaded {
    font: Font,
    scaler: ScalerFont,
    pub(super) upem: f64,
    pub(super) type1: bool,
    enc: Option<Vec<String>>,
    pub(super) slant: f64,
    pub(super) extend: f64,
    paths: HashMap<u32, Option<tiny_skia::Path>>,
}

/// Fonts and images a display list draws with, loaded once.
#[derive(Default)]
pub struct Resources {
    /// The project folder, which image paths are relative to.
    pub root: PathBuf,
    map: FontMap,
    fonts: HashMap<String, Option<Loaded>>,
    /// The figures last drawn, the newest use last.
    pictures: Vec<Picture>,
    /// The layouts' PDFs last drawn from, the newest use last.
    layouts: Vec<LayoutPdf>,
    /// The font files TeX was asked for, and where each is.
    found: HashMap<String, Option<PathBuf>>,
}

/// A file's length and time of writing: one written again has another.
pub type Stamp = (u64, Option<std::time::SystemTime>);

/// `None` for a file that is not there.
pub fn stamp(file: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(file).ok()?;
    Some((meta.len(), meta.modified().ok()))
}

/// The files of the figures `job` shows, as they are now. The ones rtex draws itself
/// (`cached_picture`) are left out: it tells of those that change.
pub fn figures(root: &Path, job: &Job) -> Vec<(PathBuf, Option<Stamp>)> {
    let lists = job.rows.iter().map(|r| &r.dl).chain(&job.other);
    let mut files: Vec<PathBuf> = lists
        .flat_map(|dl| dl.images_info.values())
        .filter(|i| !i.cached_picture)
        .map(|i| root.join(&i.file))
        .collect();
    files.sort();
    files.dedup();
    files
        .into_iter()
        .map(|f| {
            let now = stamp(&f);
            (f, now)
        })
        .collect()
}

/// A figure as it was drawn.
struct Picture {
    file: PathBuf,
    stamp: Option<Stamp>,
    page: usize,
    /// The size it was asked for in, no larger than its `own`.
    size: (u32, u32),
    /// A bitmap's size in its file; a PDF is as large as it is asked for.
    own: (u32, u32),
    /// `None` when the file cannot be read.
    pixels: Option<Pixmap>,
}

/// The most the figures kept take.
const PICTURE_BYTES: usize = 96 * 1024 * 1024;

/// A page of a layout's PDF as it was rasterized: its number (from 0), width and height.
type Drawn = (usize, u32, u32);

/// A layout's PDF, parsed once, with the pages of it last drawn. A page of TikZ is drawn again
/// for every line typed on it, and only the line has changed: a guide's PDF is tens of MB, and
/// reading, parsing and rasterizing it each time took most of the wait for the line.
struct LayoutPdf {
    file: PathBuf,
    stamp: Stamp,
    pdf: hayro::hayro_syntax::Pdf,
    /// The newest use last.
    pages: Vec<(Drawn, Arc<Pixmap>)>,
}

/// How many layouts (one for each open document) and pages of each are kept.
const LAYOUTS: usize = 3;
const PAGES: usize = 8;

pub(super) struct Sink(PathBuilder);
impl PathSink for Sink {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y)
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, b, x, y)
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, b, c, d, x, y)
    }
    fn close(&mut self) {
        self.0.close()
    }
}

fn key(desc: &FontDesc) -> String {
    match &desc.filename {
        Some(f) => format!("file:{f}#{}", desc.subfont.unwrap_or(0)),
        None => format!("tfm:{}", desc.name.clone().unwrap_or_default()),
    }
}

/// The name a font without a file goes by in pdftex.map. Font 1 is preloaded in the LaTeX
/// format, and LuaTeX reports nothing about it: it is cmex10, the first font latex.ltx loads
/// (display-size integrals and sums).
fn tfm_name(desc: &FontDesc) -> Option<&str> {
    desc.name
        .as_deref()
        .or((desc.id == Some(1)).then_some("cmex10"))
}

impl Resources {
    /// The files `fonts` will need that are not found yet, looked up together: asked for one
    /// by one as glyphs are first drawn, they held up the first line typed by seconds.
    pub fn prepare<'a>(&mut self, fonts: impl Iterator<Item = &'a FontDesc>) {
        let wanted = self.unloaded(fonts);
        if wanted.is_empty() {
            return;
        }
        let missing = self.unmapped(&wanted);
        if !missing.is_empty() {
            self.map.extend(font_map(&missing));
        }
        let files = self.unfound(&wanted);
        if !files.is_empty() {
            let got = look_up(&files);
            self.found.extend(got);
        }
    }

    /// The pdftex.map names of those of `fonts` with no file that are not loaded yet.
    fn unloaded<'a>(&self, fonts: impl Iterator<Item = &'a FontDesc>) -> Vec<String> {
        fonts
            .filter(|d| d.filename.is_none() && !self.fonts.contains_key(&key(d)))
            .filter_map(tfm_name)
            .map(String::from)
            .collect()
    }

    fn unmapped(&self, wanted: &[String]) -> Vec<String> {
        wanted
            .iter()
            .filter(|name| !self.map.contains_key(*name))
            .cloned()
            .collect()
    }

    /// The files of `wanted` that TeX has not been asked for, each once.
    fn unfound(&self, wanted: &[String]) -> Vec<String> {
        let mut files: Vec<String> = wanted
            .iter()
            .filter_map(|name| self.map.get(name)?.as_ref())
            .flat_map(|e| [&e.font_file, &e.enc_file])
            .flatten()
            .filter(|f| !self.found.contains_key(*f))
            .cloned()
            .collect();
        files.sort();
        files.dedup();
        files
    }

    /// Where TeX keeps `file`, asked once.
    fn find(found: &mut HashMap<String, Option<PathBuf>>, file: &str) -> Option<PathBuf> {
        found
            .entry(file.to_string())
            .or_insert_with(|| kpsewhich(file))
            .clone()
    }

    pub(super) fn load(&mut self, desc: &FontDesc) -> Option<&mut Loaded> {
        let key = key(desc);
        if !self.fonts.contains_key(&key) {
            let loaded = self.open(desc);
            self.fonts.insert(key.clone(), loaded);
        }
        self.fonts.get_mut(&key).and_then(Option::as_mut)
    }

    fn open(&mut self, desc: &FontDesc) -> Option<Loaded> {
        let (file, index, entry) = match &desc.filename {
            Some(f) => (f.into(), desc.subfont.unwrap_or(1).saturating_sub(1), None),
            None => {
                let name = tfm_name(desc)?;
                if !self.map.contains_key(name) {
                    self.map.extend(font_map(&[name.into()]));
                }
                let e = self.map.get(name)?.as_ref()?;
                let file = Self::find(&mut self.found, e.font_file.as_deref()?)?;
                (file, 0, Some(e))
            }
        };
        let enc = entry
            .and_then(|e| e.enc_file.as_deref())
            .and_then(|f| Self::find(&mut self.found, f))
            .and_then(|p| std::fs::read(p).ok())
            .map(|b| parse_enc(&String::from_utf8_lossy(&b)));
        let (slant, extend) = entry.map_or((0.0, 1.0), |e| (e.slant, e.extend));
        let font = Font::new(std::fs::read(file).ok()?, index)?;
        let type1 = matches!(font.kind(), Kind::Type1(_));
        let upem = if type1 {
            1000.0
        } else {
            font.units_per_em() as f64
        };
        Some(Loaded {
            scaler: ScalerFont::unhinted(font.clone(), None),
            font,
            upem,
            type1,
            enc,
            slant,
            extend,
            paths: HashMap::new(),
        })
    }

    /// Page `page` (from 0) of a layout's PDF at `w`×`h` device pixels, on white: kept, so
    /// that asking again neither reads the file nor rasterizes the page.
    /// The pictures of a layout page `layout_page` has just drawn: the page on a clear
    /// background, and where on it they show. `None` when it has none.
    pub(super) fn layout_pictures(
        &self,
        file: &Path,
        page: usize,
        w: u32,
        h: u32,
    ) -> Option<(Pixmap, Vec<hayro::kurbo::Rect>)> {
        let pdf = &self.layouts.iter().find(|l| l.file == file)?.pdf;
        let areas = picture_areas(pdf, page, w, h);
        if areas.is_empty() {
            return None;
        }
        Some((draw_page(pdf, page, w, h, false)?, areas))
    }

    pub(super) fn layout_page(
        &mut self,
        file: &Path,
        page: usize,
        w: u32,
        h: u32,
    ) -> Option<Arc<Pixmap>> {
        let stamp = stamp(file)?;
        let mut layout = match self
            .layouts
            .iter()
            .position(|l| l.file == file && l.stamp == stamp)
        {
            Some(i) => self.layouts.remove(i),
            None => {
                let pdf = hayro::hayro_syntax::Pdf::new(std::fs::read(file).ok()?).ok()?;
                // one for each build folder: the next layout takes the last one's place
                self.layouts.retain(|l| l.file.parent() != file.parent());
                if self.layouts.len() == LAYOUTS {
                    self.layouts.remove(0);
                }
                LayoutPdf {
                    file: file.to_path_buf(),
                    stamp,
                    pdf,
                    pages: vec![],
                }
            }
        };
        let key = (page, w, h);
        let drawn = match layout.pages.iter().position(|p| p.0 == key) {
            Some(i) => Some(layout.pages.remove(i).1),
            None => draw_page(&layout.pdf, page, w, h, true).map(Arc::new),
        };
        if let Some(drawn) = &drawn {
            if layout.pages.len() == PAGES {
                layout.pages.remove(0);
            }
            layout.pages.push((key, drawn.clone()));
        }
        self.layouts.push(layout);
        drawn
    }

    /// What is kept of the layout `file` let go (its pages are tens of MB).
    pub fn forget_layout(&mut self, file: &Path) {
        self.layouts.retain(|l| l.file != file);
    }

    /// An included graphic, `w` device pixels wide: PDF pages are rasterized at that size.
    pub(super) fn image(&mut self, info: &ImageInfo, w: u32, h: u32) -> Option<&Pixmap> {
        let file = self.root.join(&info.file);
        let pdf = file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
        let page = info.page.unwrap_or(1).max(1) - 1;
        let stamp = stamp(&file);
        // what is left of the file was drawn from it as it is now
        self.pictures.retain(|p| p.file != file || p.stamp == stamp);
        // a bitmap goes between the page's pixels, which softens the thin lines of a plot with no
        // more pixels than its place; at half as many again they stay as sharp
        let (w, h) = if pdf { (w, h) } else { (w + w / 2, h + h / 2) };
        let size = |own: (u32, u32)| (w.min(own.0), h.min(own.1));
        let kept = |p: &Picture| p.file == file && p.page == page && p.size == size(p.own);
        let picture = match self.pictures.iter().position(kept) {
            Some(i) => self.pictures.remove(i),
            None => {
                let (own, pixels) = if pdf {
                    let drawn = pdf_page(&file, page, w, h, false);
                    ((u32::MAX, u32::MAX), drawn)
                } else {
                    // (one that cannot be read is not in any size)
                    bitmap(&file, w, h).map_or(((0, 0), None), |(own, pm)| (own, Some(pm)))
                };
                Picture {
                    file,
                    stamp,
                    page,
                    size: size(own),
                    own,
                    pixels,
                }
            }
        };
        self.pictures.push(picture);
        let bytes = |p: &Picture| p.pixels.as_ref().map_or(0, |pm| pm.data().len());
        let mut total: usize = self.pictures.iter().map(bytes).sum();
        while total > PICTURE_BYTES && self.pictures.len() > 1 {
            total -= bytes(&self.pictures.remove(0));
        }
        self.pictures.last()?.pixels.as_ref()
    }
}

/// How large each page of a PDF is, in points; None for a file that is not a PDF with pages.
pub fn pdf_sizes(file: &Path) -> Option<Vec<(f32, f32)>> {
    let data = std::fs::read(file).ok()?;
    std::panic::catch_unwind(|| {
        let pdf = hayro::hayro_syntax::Pdf::new(data).ok()?;
        let sizes: Vec<_> = pdf.pages().iter().map(|p| p.render_dimensions()).collect();
        (!sizes.is_empty()).then_some(sizes)
    })
    .ok()
    .flatten()
}

/// Page `page` (from 0) of a PDF at `w`×`h` device pixels, on white or transparent.
pub fn pdf_page(file: &Path, page: usize, w: u32, h: u32, white: bool) -> Option<Pixmap> {
    let data = std::fs::read(file).ok()?;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let pdf = hayro::hayro_syntax::Pdf::new(data).ok()?;
        draw_page(&pdf, page, w, h, white)
    }))
    .ok()
    .flatten()
}

/// Where a page's raster pictures show, in pixels of a `w`×`h` page: each one cut by the clips
/// around it. Vector graphics are not among them.
fn picture_areas(
    pdf: &hayro::hayro_syntax::Pdf,
    page: usize,
    w: u32,
    h: u32,
) -> Vec<hayro::kurbo::Rect> {
    use hayro::hayro_interpret::util::TransformExt;
    use hayro::hayro_interpret::{Context, InterpreterCache, interpret_page};
    let Some(p) = pdf.pages().get(page) else {
        return vec![];
    };
    let (pw, ph) = p.render_dimensions();
    let all = hayro::kurbo::Rect::new(0.0, 0.0, w as f64, h as f64);
    let at =
        hayro::kurbo::Affine::scale_non_uniform((w as f32 / pw) as f64, (h as f32 / ph) as f64)
            * p.initial_transform(true).to_kurbo();
    let cache = InterpreterCache::new();
    let mut context = Context::new(at, all, &cache, p.xref(), Default::default());
    let mut pictures = Pictures {
        clips: vec![all],
        found: vec![],
    };
    interpret_page(p, &mut context, &mut pictures);
    pictures.found
}

/// A device that only notes where pictures land.
struct Pictures {
    clips: Vec<hayro::kurbo::Rect>,
    found: Vec<hayro::kurbo::Rect>,
}

impl<'a> hayro::hayro_interpret::Device<'a> for Pictures {
    fn push_clip_path(&mut self, clip: &hayro::hayro_interpret::ClipPath) {
        use hayro::kurbo::Shape;
        let within = *self.clips.last().unwrap_or(&hayro::kurbo::Rect::ZERO);
        self.clips.push(clip.path.bounding_box().intersect(within));
    }
    fn pop_clip(&mut self) {
        self.clips.pop();
    }
    fn draw_image(
        &mut self,
        image: hayro::hayro_interpret::Image<'a, '_>,
        props: hayro::hayro_interpret::ImageDrawProps<'a>,
    ) {
        let own = hayro::kurbo::Rect::new(0.0, 0.0, image.width() as f64, image.height() as f64);
        let within = *self.clips.last().unwrap_or(&hayro::kurbo::Rect::ZERO);
        let shown = props.transform.transform_rect_bbox(own).intersect(within);
        if shown.area() > 0.0 {
            self.found.push(shown);
        }
    }
    fn draw_path(
        &mut self,
        _: &hayro::kurbo::BezPath,
        _: hayro::hayro_interpret::DrawProps<'a>,
        _: &hayro::hayro_interpret::DrawMode,
    ) {
    }
    fn draw_glyph_run(
        &mut self,
        _: &hayro::hayro_interpret::font::GlyphRun<'_, 'a>,
        _: hayro::hayro_interpret::DrawProps<'a>,
        _: &hayro::hayro_interpret::DrawMode,
    ) {
    }
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<hayro::hayro_interpret::SoftMask<'a>>,
        _: hayro::hayro_interpret::BlendMode,
    ) {
    }
    fn pop_transparency_group(&mut self) {}
}

pub(crate) fn draw_page(
    pdf: &hayro::hayro_syntax::Pdf,
    page: usize,
    w: u32,
    h: u32,
    white: bool,
) -> Option<Pixmap> {
    use hayro::vello_cpu::color::palette::css::{TRANSPARENT, WHITE};
    let p = pdf.pages().get(page)?;
    let (pw, ph) = p.render_dimensions();
    let settings = hayro::PixmapSettings {
        x_scale: w as f32 / pw,
        y_scale: h as f32 / ph,
        bg_color: if white { WHITE } else { TRANSPARENT },
    };
    let out = hayro::render(
        p,
        &hayro::RenderCache::new(),
        &Default::default(),
        &Default::default(),
        &settings,
    );
    let size = tiny_skia::IntSize::from_wh(out.width() as u32, out.height() as u32)?;
    Pixmap::from_vec(
        out.take_rgba8(hayro::vello_cpu::peniko::ImageAlphaType::AlphaPremultiplied),
        size,
    )
}

/// A PNG or JPEG at `w`×`h` pixels, or as it is where it is smaller, and its own size. A photo as it
/// is takes tens of MB: a few would not be kept from one letter typed beside them to the next.
fn bitmap(file: &Path, w: u32, h: u32) -> Option<((u32, u32), Pixmap)> {
    let mut img = image::open(file).ok()?.to_rgba8();
    for px in img.as_chunks_mut::<4>().0 {
        let a = px[3] as u16;
        for c in &mut px[..3] {
            *c = ((*c as u16 * a + 127) / 255) as u8;
        }
    }
    let own = img.dimensions();
    let (w, h) = (w.min(own.0), h.min(own.1));
    if (w, h) != own {
        img = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
    }
    let size = tiny_skia::IntSize::from_wh(w, h)?;
    Some((own, Pixmap::from_vec(img.into_raw(), size)?))
}

/// The image an IMAGE item refers to. Items carry LuaTeX's image index (1, 2, … in creation
/// order) while rtex keys `images_info` by object number; when the key does not match, map by
/// rank, both grow in creation order (plugin webview/render.ts `imageInfo`).
pub(super) fn image_info(dl: &DisplayList, index: i64) -> Option<&ImageInfo> {
    if let Some(i) = dl.images_info.get(&index.to_string()) {
        return Some(i);
    }
    let mut keys: Vec<i64> = dl
        .images_info
        .iter()
        .filter(|(_, i)| !i.cached_picture)
        .filter_map(|(k, _)| k.parse().ok())
        .collect();
    keys.sort();
    dl.images_info
        .get(&keys.get(usize::try_from(index - 1).ok()?)?.to_string())
}

impl Loaded {
    /// The glyph an item draws: by glyph index in OpenType fonts, by character code through the
    /// encoding in Type1 (TFM) fonts.
    pub(super) fn glyph(&self, char: u32, index: Option<u32>) -> Option<GlyphId> {
        if !self.type1 {
            return index
                .map(GlyphId::new)
                .or_else(|| self.font.charmap().map_unicode(char::from_u32(char)?));
        }
        if let Some(name) = self.enc.as_ref().and_then(|e| e.get(char as usize)) {
            return self.font.glyph_by_name(name);
        }
        match self.font.kind() {
            Kind::Type1(t) => t.encoding()?.map(u8::try_from(char).ok()?),
            _ => None,
        }
    }

    pub(super) fn path(&mut self, char: u32, index: Option<u32>) -> Option<&tiny_skia::Path> {
        let gid = self.glyph(char, index)?;
        let key = gid.to_u32();
        if !self.paths.contains_key(&key) {
            let mut sink = Sink(PathBuilder::new());
            let p = self
                .scaler
                .outline(gid)
                .and_then(|o| o.draw(DrawMemory::Scratch, &mut sink).ok())
                .and_then(|_| sink.0.finish());
            self.paths.insert(key, p);
        }
        self.paths.get(&key).and_then(Option::as_ref)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_map_and_encodings() {
        let m = parse_map(
            "unused CMR12 <cmr12.pfb\ncmr10 CMR10 <cmr10.pfb\nptmro8r NimbusRoman-Regular \" .167 SlantFont TeXBase1Encoding ReEncodeFont \" <8r.enc <utmr8a.pfb\n",
            &["cmr10".into(), "ptmro8r".into(), "absent".into()],
        );
        assert_eq!(m.len(), 3);
        assert!(m["absent"].is_none());
        assert!(!m.contains_key("unused"));
        assert_eq!(
            m["cmr10"].as_ref().unwrap().font_file.as_deref(),
            Some("cmr10.pfb")
        );
        assert_eq!(
            m["ptmro8r"].as_ref().unwrap().enc_file.as_deref(),
            Some("8r.enc")
        );
        assert_eq!(m["ptmro8r"].as_ref().unwrap().slant, 0.167);
        assert_eq!(parse_enc("/X [ /a /b % c\n /c ] def"), vec!["a", "b", "c"]);
    }

    /// Needs a TeX installation; skipped without one.
    #[test]
    fn a_pages_font_files_are_found_in_one_go() {
        if kpsewhich("cmex10.pfb").is_none() {
            return;
        }
        let tfm = |name: &str| FontDesc {
            id: Some(2),
            name: Some(name.into()),
            ..Default::default()
        };
        let fonts = [tfm("cmr10"), tfm("cmmi10"), tfm("cmsy10")];
        let res = std::sync::Mutex::new(Resources::default());
        prepare_ahead(&res, fonts.iter());
        let mut res = res.into_inner().unwrap();
        for name in ["cmr10.pfb", "cmmi10.pfb", "cmsy10.pfb"] {
            assert!(
                res.found.get(name).is_some_and(Option::is_some),
                "{name} not looked up: {:?}",
                res.found
            );
        }
        for f in &fonts {
            assert!(res.load(f).is_some(), "{:?} not loaded", f.name);
        }
        // one that TeX has not is left out, and the others are found all the same
        let got = kpsewhich_all(&["no-such-file.pfb", "cmr10.pfb"]);
        assert!(got.contains_key("cmr10.pfb") && !got.contains_key("no-such-file.pfb"));
    }

    /// A one-page PDF, 100bp square, with a black square `side`bp wide in its corner.
    fn square_pdf(side: u32) -> Vec<u8> {
        let ink = format!("0 0 {side} {side} re f");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R /Resources << >> >>"
                .to_string(),
            format!("<< /Length {} >>\nstream\n{ink}\nendstream", ink.len()),
        ];
        let mut out = String::from("%PDF-1.5\n");
        let mut at = vec![];
        for (i, o) in objects.iter().enumerate() {
            at.push(out.len());
            out += &format!("{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let xref = out.len();
        out += "xref\n0 5\n0000000000 65535 f \n";
        for a in at {
            out += &format!("{a:010} 00000 n \n");
        }
        out += &format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
        out.into_bytes()
    }

    #[test]
    fn a_layout_page_is_rasterized_once() {
        let dir = std::env::temp_dir().join(format!("rtd-layout-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("layout-1.pdf");
        std::fs::write(&first, square_pdf(50)).unwrap();
        let mut res = Resources::default();
        let a = res.layout_page(&first, 0, 100, 100).unwrap();
        let b = res.layout_page(&first, 0, 100, 100).unwrap();
        assert!(Arc::ptr_eq(&a, &b), "drawn again");
        assert_eq!(res.layout_page(&first, 0, 200, 200).unwrap().width(), 200);
        assert!(
            res.layout_page(&first, 1, 100, 100).is_none(),
            "one page only"
        );
        // the file written again is read again
        std::fs::write(&first, square_pdf(100)).unwrap();
        let c = res.layout_page(&first, 0, 100, 100).unwrap();
        assert_ne!(a.data(), c.data(), "the old drawing kept");
        // the next layout of the same document takes its place
        let second = dir.join("layout-2.pdf");
        std::fs::write(&second, square_pdf(10)).unwrap();
        res.layout_page(&second, 0, 100, 100).unwrap();
        assert_eq!(res.layouts.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Needs a TeX installation; skipped without one.
    #[test]
    fn draws_type1_math_glyphs() {
        if kpsewhich("cmex10.pfb").is_none() {
            return;
        }
        let mut res = Resources::default();
        for (name, code) in [(None, 90), (Some("cmmi10"), 69), (Some("cmsy10"), 0)] {
            let desc = FontDesc {
                id: Some(1),
                name: name.map(String::from),
                ..Default::default()
            };
            let name = name.unwrap_or("font 1");
            let f = res
                .load(&desc)
                .unwrap_or_else(|| panic!("{name} not loaded"));
            assert!(
                f.path(code, None).is_some(),
                "{name} char {code} has no outline"
            );
        }
    }
}
