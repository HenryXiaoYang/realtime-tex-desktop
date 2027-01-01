// A static document, not a browser: parse on a worker and keep only the GPUI layout and text runs.
use super::css;
use gpui_kit::*;
use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom, SerializableHandle};
use simplecss::{AttributeOperator, Declaration, Element, PseudoClass, StyleSheet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) fn needs_layout(source: &str) -> bool {
    // Keep the virtualized rich-text path for large, unstyled documents. Do not copy the source.
    source.split('<').skip(1).any(|tag| {
        let tag = tag.split_once('>').map_or(tag, |(t, _)| t);
        let name = tag.split_whitespace().next().unwrap_or_default();
        [
            "style", "link", "svg", "button", "input", "textarea", "select", "details", "video",
            "picture",
        ]
        .iter()
        .any(|n| name.eq_ignore_ascii_case(n))
            || tag
                .as_bytes()
                .windows(5)
                .any(|w| w.eq_ignore_ascii_case(b"style"))
    })
}

pub(super) fn local_file(root: &Path, folder: &Path, url: &str) -> Option<PathBuf> {
    let url = url.split(['?', '#']).next()?;
    let path = percent_encoding::percent_decode_str(url)
        .decode_utf8()
        .ok()?;
    if path.contains([':', '\\']) || path.starts_with("//") {
        return None;
    }
    let file = if let Some(relative) = path.strip_prefix('/') {
        root.join(relative)
    } else {
        folder.join(path.as_ref())
    }
    .canonicalize()
    .ok()?;
    (file.starts_with(root) && file.is_file()).then_some(file)
}

pub(in crate::ui::editor) struct Page {
    content: Option<Block>,
    scroll: ScrollHandle,
    _load: Task<()>,
}

impl Page {
    pub fn new(source: String, root: PathBuf, path: PathBuf, cx: &mut Context<Self>) -> Self {
        let parse = cx.background_executor().spawn(async move {
            let root = root.canonicalize().unwrap_or(root);
            let folder = path.parent().unwrap_or(&root);
            build(&source, &root, folder)
        });
        let load = cx.spawn(async move |this, cx| {
            let content = parse.await;
            let _ = this.update(cx, |page, cx| {
                page.content = Some(content);
                cx.notify();
            });
        });
        Self {
            content: None,
            scroll: ScrollHandle::new(),
            _load: load,
        }
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let background = self.content.as_ref().and_then(|root| {
            let html = root.boxes().next()?;
            html.layout
                .background
                .clone()
                .or_else(|| html.boxes().next()?.layout.background.clone())
        });
        let mut page = div()
            .id("styled-html")
            .block()
            .size_full()
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .bg(white());
        if let Some(bg) = background {
            page.style().background = Some(bg);
        }
        page.children(self.content.as_ref().map(Block::draw))
    }
}

#[derive(Clone)]
struct Tag(Handle);

impl Tag {
    fn name(&self) -> &str {
        match &self.0.data {
            NodeData::Element { name, .. } => &name.local,
            _ => "",
        }
    }

    fn attr(&self, key: &str) -> Option<String> {
        let NodeData::Element { attrs, .. } = &self.0.data else {
            return None;
        };
        attrs
            .borrow()
            .iter()
            .find(|a| a.name.local.as_ref() == key)
            .map(|a| a.value.to_string())
    }
}

impl Element for Tag {
    fn parent_element(&self) -> Option<Self> {
        let parent = self.0.parent.take()?;
        let element = parent.upgrade().map(Self);
        self.0.parent.set(Some(parent));
        element.filter(|tag| !tag.name().is_empty())
    }
    fn prev_sibling_element(&self) -> Option<Self> {
        let parent = self.parent_element()?;
        let children = parent.0.children.borrow();
        children
            .iter()
            .take_while(|child| !std::rc::Rc::ptr_eq(child, &self.0))
            .filter(|child| matches!(child.data, NodeData::Element { .. }))
            .last()
            .cloned()
            .map(Self)
    }
    fn has_local_name(&self, name: &str) -> bool {
        self.name().eq_ignore_ascii_case(name)
    }
    fn attribute_matches(&self, name: &str, op: AttributeOperator<'_>) -> bool {
        self.attr(name).is_some_and(|v| op.matches(&v))
    }
    fn pseudo_class_matches(&self, class: PseudoClass<'_>) -> bool {
        match class {
            PseudoClass::FirstChild => self.prev_sibling_element().is_none(),
            PseudoClass::Link => self.name() == "a" && self.attr("href").is_some(),
            _ => false,
        }
    }
}

/// Read author sheets in document order, never @import, remote URLs or paths outside the project.
fn styles(node: &Handle, root: &Path, folder: &Path, css: &mut String, depth: usize) {
    if depth > 96 || css.len() > 512 * 1024 {
        return;
    }
    let tag = Tag(node.clone());
    match tag.name() {
        "style" => {
            for child in node.children.borrow().iter() {
                if let NodeData::Text { contents } = &child.data {
                    css.push_str(&contents.borrow());
                }
            }
        }
        "link"
            if tag
                .attr("rel")
                .is_some_and(|v| v.eq_ignore_ascii_case("stylesheet")) =>
        {
            if let Some(path) = tag
                .attr("href")
                .and_then(|url| local_file(root, folder, &url))
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("css"))
                && path.metadata().is_ok_and(|m| m.len() <= 512 * 1024)
                && let Ok(text) = std::fs::read_to_string(path)
            {
                css.push_str(&text);
            }
        }
        "script" | "template" | "iframe" => return,
        _ => {
            for child in node.children.borrow().iter() {
                styles(child, root, folder, css, depth + 1);
            }
        }
    }
}

fn image(tag: &Tag, root: &Path, folder: &Path) -> Option<Asset> {
    if tag.name() == "svg" {
        let mut data = Vec::new();
        let opts = html5ever::serialize::SerializeOpts {
            traversal_scope: html5ever::serialize::TraversalScope::IncludeNode,
            ..Default::default()
        };
        html5ever::serialize(&mut data, &SerializableHandle::from(tag.0.clone()), opts).ok()?;
        return Some(Asset::Inline(Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            data,
        ))));
    }
    let url = tag.attr(if tag.name() == "video" {
        "poster"
    } else {
        "src"
    })?;
    if url.starts_with("data:image/") {
        let data = data_url::DataUrl::process(&url).ok()?;
        let mime = data.mime_type();
        let format = ImageFormat::from_mime_type(&format!("{}/{}", mime.type_, mime.subtype))?;
        return Some(Asset::Inline(Arc::new(Image::from_bytes(
            format,
            data.decode_to_vec().ok()?.0,
        ))));
    }
    local_file(root, folder, &url).map(Asset::Local)
}

enum Asset {
    Inline(Arc<Image>),
    Local(PathBuf),
}

enum Part {
    Text(SharedString, Vec<TextRun>),
    Picture(Asset, bool),
    Box(Box<Block>),
}

struct Block {
    layout: StyleRefinement,
    parts: Vec<Part>,
}

impl Block {
    fn boxes(&self) -> impl Iterator<Item = &Block> {
        self.parts.iter().filter_map(|part| match part {
            Part::Box(block) => Some(block.as_ref()),
            _ => None,
        })
    }

    fn draw(&self) -> AnyElement {
        if let [Part::Picture(asset, cover)] = self.parts.as_slice() {
            let mut image = match asset {
                Asset::Inline(data) => img(data.clone()),
                Asset::Local(path) => img(path.clone()),
            }
            .object_fit(if *cover {
                ObjectFit::Cover
            } else {
                ObjectFit::Contain
            });
            *image.style() = self.layout.clone();
            return image.into_any_element();
        }
        let mut element = div();
        *element.style() = self.layout.clone();
        element
            .children(self.parts.iter().filter_map(|part| {
                match part {
                    Part::Text(text, runs) => Some(
                        StyledText::new(text.clone())
                            .with_runs(runs.clone())
                            .into_any_element(),
                    ),
                    Part::Box(child) => Some(child.draw()),
                    Part::Picture(..) => None,
                }
            }))
            .into_any_element()
    }
}

#[derive(Default)]
struct Flow {
    text: String,
    runs: Vec<TextRun>,
    parts: Vec<Part>,
}

impl Flow {
    fn push(&mut self, input: &str, style: &css::Style) {
        let start = self.text.len();
        if style.pre {
            self.text.push_str(input);
        } else {
            for ch in input.chars() {
                if ch.is_ascii_whitespace() {
                    if !self.text.is_empty() && !self.text.ends_with([' ', '\n']) {
                        self.text.push(' ');
                    }
                } else {
                    self.text.push(ch);
                }
            }
        }
        if self.text.len() > start {
            self.runs.push(style.text.to_run(self.text.len() - start));
        }
    }
    fn flush(&mut self) {
        if !self.text.is_empty() {
            self.parts.push(Part::Text(
                std::mem::take(&mut self.text).into(),
                std::mem::take(&mut self.runs),
            ));
        }
    }
}

struct Layout<'a> {
    root: &'a Path,
    folder: &'a Path,
    defaults: StyleSheet<'a>,
    author: StyleSheet<'a>,
    // A bounded number of selector checks prevents large generated stylesheets monopolizing a worker.
    checks: usize,
}

impl Layout<'_> {
    fn style(&mut self, tag: &Tag, parent: &css::Style) -> css::Style {
        let inline = matches!(
            tag.name(),
            "a" | "abbr"
                | "b"
                | "cite"
                | "code"
                | "del"
                | "em"
                | "i"
                | "ins"
                | "kbd"
                | "mark"
                | "q"
                | "s"
                | "samp"
                | "small"
                | "span"
                | "strong"
                | "sub"
                | "sup"
                | "u"
                | "var"
                | "label"
        );
        let mut style = css::Style::new(&parent.text, inline, parent.pre);
        style.vars = parent.vars.clone();
        let mut declarations = Vec::new();
        let attr = tag.attr("style").unwrap_or_default();
        let attr = css::normalize(&attr);
        let width = tag.attr("width");
        let height = tag.attr("height");
        for rule in &self.defaults.rules {
            if rule.selector.matches(tag) {
                declarations.extend(rule.declarations.iter().cloned());
            }
        }
        for (name, value) in [("width", &width), ("height", &height)] {
            if let Some(value) = value {
                declarations.push(Declaration {
                    name,
                    value,
                    important: false,
                });
            }
        }
        for rule in &self.author.rules {
            if self.checks == 0 {
                break;
            }
            self.checks -= 1;
            if rule.selector.matches(tag) {
                declarations.extend(rule.declarations.iter().cloned());
            }
        }
        declarations.extend(simplecss::DeclarationTokenizer::from(attr.as_ref()));
        declarations.sort_by_key(|d| d.important);
        style.apply(&declarations);
        style
    }

    fn children(&mut self, tag: &Tag, style: &css::Style, flow: &mut Flow, depth: usize) {
        let mut number = tag
            .attr("start")
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(1);
        let closed = tag.name() == "details" && tag.attr("open").is_none();
        for child in tag.0.children.borrow().iter() {
            if closed && Tag(child.clone()).name() != "summary" {
                continue;
            }
            if let NodeData::Text { contents } = &child.data {
                flow.push(&contents.borrow(), style);
            } else if matches!(child.data, NodeData::Element { .. }) {
                let child = Tag(child.clone());
                let marker = if child.name() == "li" && tag.name() == "ol" {
                    let n = number;
                    number = number.saturating_add(1);
                    Some(format!("{n}. "))
                } else {
                    None
                };
                self.node(&child, style, flow, depth + 1, marker.as_deref());
            }
        }
    }

    fn node(
        &mut self,
        tag: &Tag,
        parent: &css::Style,
        flow: &mut Flow,
        depth: usize,
        marker: Option<&str>,
    ) {
        if depth > 96 || tag.attr("hidden").is_some() {
            return;
        }
        let name = tag.name();
        match name {
            "head" | "title" | "script" | "style" | "link" | "meta" | "iframe" | "object"
            | "embed" | "template" | "source" => return,
            "br" => {
                flow.push("\n", &css::Style::new(&parent.text, true, true));
                return;
            }
            _ => {}
        }
        let style = self.style(tag, parent);
        if style.layout.display == Some(Display::None) {
            return;
        }
        if style.inline && parent.layout.display == Some(Display::Block) {
            self.children(tag, &style, flow, depth);
            return;
        }
        let mut inner = Flow::default();
        match name {
            "img" | "svg" | "video" => {
                if let Some(asset) = image(tag, self.root, self.folder) {
                    inner.parts.push(Part::Picture(asset, style.cover));
                } else if let Some(alt) = tag.attr("alt") {
                    inner.push(&alt, &style);
                }
            }
            "select" => {
                let options = tag.0.children.borrow();
                let mut options = options
                    .iter()
                    .cloned()
                    .map(Tag)
                    .filter(|t| t.name() == "option");
                let first = options.next();
                if let Some(option) = first
                    .iter()
                    .cloned()
                    .chain(options)
                    .find(|t| t.attr("selected").is_some())
                    .or(first)
                {
                    self.children(&option, &style, &mut inner, depth);
                }
            }
            "input" => {
                let kind = tag.attr("type").unwrap_or_default();
                if kind == "hidden" {
                    return;
                }
                let value = match kind.as_str() {
                    "password" => "••••".into(),
                    "checkbox" | "radio" => if tag.attr("checked").is_some() {
                        "☑"
                    } else {
                        "☐"
                    }
                    .into(),
                    _ => tag
                        .attr("value")
                        .or_else(|| tag.attr("placeholder"))
                        .unwrap_or_default(),
                };
                inner.push(&value, &style);
            }
            _ => {
                if name == "li" {
                    inner.push(marker.unwrap_or("• "), &style);
                }
                self.children(tag, &style, &mut inner, depth);
            }
        }
        inner.flush();
        flow.flush();
        flow.parts.push(Part::Box(Box::new(Block {
            layout: style.layout,
            parts: inner.parts,
        })));
    }
}

fn build(source: &str, root: &Path, folder: &Path) -> Block {
    let dom = parse_document(RcDom::default(), Default::default()).one(source);
    let mut css = String::new();
    styles(&dom.document, root, folder, &mut css, 0);
    let css = css::normalize(&css);
    let mut layout = Layout {
        root,
        folder,
        defaults: StyleSheet::parse(css::DEFAULTS),
        author: StyleSheet::parse(&css),
        checks: 2_000_000,
    };
    let style = css::Style::new(
        &TextStyle {
            font_size: px(16.).into(),
            line_height: relative(1.4),
            ..Default::default()
        },
        false,
        false,
    );
    let mut flow = Flow::default();
    layout.children(&Tag(dom.document), &style, &mut flow, 0);
    flow.flush();
    Block {
        layout: style.layout,
        parts: flow.parts,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Doc, Preview};
    use super::{Asset, Part, build};
    use gpui_kit::{AlignContent, Display, FontWeight, SvgRenderer, TestAppContext, px, rgb, size};
    use std::sync::Arc;

    #[test]
    fn html_cascade_and_layout() {
        let root = std::env::temp_dir().join(format!("rtd-css-{}", std::process::id()));
        let folder = root.join("pages");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            root.join("my theme.css"),
            "body {color: #174c88} .card { padding: 12px; color: red }",
        )
        .unwrap();
        let root = root.canonicalize().unwrap();
        let source = r#"<link rel="stylesheet" href="../my%20theme.css?v=1">
        <style>:root { --gap: 1rem; } .cards { display: grid; grid-template-columns: repeat(2, 1fr); gap: var(--gap) }
        .cards > .card { background: #eee; border-radius: 8px } #a { color: green !important }
        .hidden { display:none }</style>
        <main class="cards"><article id="a" class="card" style="color:blue">Hello <b>世界</b></article>
        <article class="card" style="display:flex;justify-content:space-between"><span>One</span><span>Two</span></article>
        <p class="hidden">hidden</p><script>hidden()</script></main>"#;
        let page = build(source, &root, &folder);
        let html = page.boxes().next().unwrap();
        let body = html.boxes().next().unwrap();
        assert_eq!(body.layout.text.color, Some(rgb(0x174c88).into()));
        let grid = body.boxes().next().unwrap();
        assert_eq!(grid.layout.display, Some(Display::Grid));
        assert_eq!(grid.layout.grid_cols.unwrap().repeat, 2);
        assert_eq!(grid.layout.gap.width, Some(px(16.).into()));
        let cards: Vec<_> = grid.boxes().collect();
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].layout.padding.left, Some(px(12.).into()));
        assert_eq!(cards[0].layout.text.color, Some(rgb(0x008000).into()));
        assert!(cards[0].layout.background.is_some());
        assert_eq!(cards[0].layout.corner_radii.top_left, Some(px(8.).into()));
        let [Part::Text(text, runs)] = cards[0].parts.as_slice() else {
            panic!("expected inline text")
        };
        assert_eq!(text.as_str(), "Hello 世界");
        assert_eq!(runs[1].font.weight, FontWeight::BOLD);
        assert_eq!(cards[1].layout.display, Some(Display::Flex));
        assert_eq!(
            cards[1].layout.justify_content,
            Some(AlignContent::SpaceBetween)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[ignore = "report timings, not a machine-dependent threshold"]
    fn html_parse_cost() {
        let root = std::env::temp_dir();
        let mut source = String::from(
            "<style>main{display:grid;grid-template-columns:repeat(3,1fr);gap:16px} .card {background:#eee;padding:12px;border-radius:6px} .card b {color:blue}</style><main>",
        );
        for i in 0..1000 {
            source.push_str(&format!("<article class='card'><h3>第 {i} 项</h3><p>A <b>formatted</b> description.</p></article>"));
        }
        let start = std::time::Instant::now();
        let page = build(&source, &root, &root);
        let elapsed = start.elapsed();
        let grid = page
            .boxes()
            .next()
            .unwrap()
            .boxes()
            .next()
            .unwrap()
            .boxes()
            .next()
            .unwrap();
        assert_eq!(grid.boxes().count(), 1000);
        eprintln!(
            "HTML: {} bytes, 1000 cards, parsed and styled in {elapsed:?}",
            source.len()
        );
    }

    #[gpui_kit::test]
    fn html_styled_page_draws_in_a_native_window(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::ui::init(cx);
            cx.set_global(crate::ui::settings::AppSettings::default());
        });
        let root = std::env::temp_dir().join(format!("rtd-styled-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let source = r#"<style>body {background:#ddd; margin:0} .row {display:flex; gap:12px; height:900px} .row > div {flex:1; padding:10px}</style>
            <div class="row"><div>Hi</div><div><svg width="20" height="20"><rect width="20" height="20" fill="red"/></svg></div></div>
            <form><input placeholder="Name"><button>Go</button></form>"#;
        std::fs::write(root.join("index.html"), source).unwrap();
        let (doc, cx) = cx.add_window_view(|window, cx| {
            Doc::new(
                root.clone(),
                "index.html".into(),
                Default::default(),
                window,
                cx,
            )
        });
        cx.simulate_resize(size(px(640.), px(480.)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.read(|cx| {
            let Some(Preview::Styled(page)) = &doc.read(cx).html_preview else {
                panic!("expected styled layout")
            };
            let page = page.read(cx);
            assert_eq!(page.scroll.bounds().size, size(px(640.), px(480.)));
            assert!(page.scroll.max_offset().y >= px(420.));
            let page = page.content.as_ref().unwrap();
            let body = page.boxes().next().unwrap().boxes().next().unwrap();
            let row = body.boxes().next().unwrap();
            let svg = row.boxes().nth(1).unwrap().boxes().next().unwrap();
            let [Part::Picture(Asset::Inline(image), _)] = svg.parts.as_slice() else {
                panic!("SVG was not decoded")
            };
            let rendered = image.to_image_data(SvgRenderer::new(Arc::new(()))).unwrap();
            assert_eq!(rendered.as_bytes(0).unwrap()[..4], [0, 0, 255, 255]);
            assert_eq!(body.boxes().nth(1).unwrap().boxes().count(), 2);
        });
        let _ = std::fs::remove_dir_all(&root);
    }
}
