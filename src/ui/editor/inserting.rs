// The Insert tab's edits at the caret: a block (a figure, a table, a display formula, a page break,
// space, the contents) goes beside the paragraph there; a reference, a citation or a link goes in
// as text; a footnote opens the source box to be written in. Pictures (chosen, pasted or dropped)
// are copied into figures/ beside the document.
use super::*;
use document::caret::{self, Edit, MARK};
use document::classes::{self, Class};
use document::front;
use document::insert::{self, BibEntry, IMAGE_TYPES, Label, Place};
use document::scan;

/// A document's files: those open in a tab with the text they have there, unsaved edits too, and
/// the others as they are on disk.
pub struct Files {
    pub(super) root: PathBuf,
    pub(super) path: String,
    pub(super) source: String,
    /// The file it is of.
    pub(super) file: PathBuf,
    /// The other open files.
    pub(super) open: HashMap<PathBuf, String>,
}

impl Files {
    /// The text of each file of the document, in the order LaTeX reads them: the main file and
    /// the files it brings in. A file the main one does not bring in is the document of its own.
    fn texts(&self) -> Vec<String> {
        self.each().into_iter().map(|(_, t)| t).collect()
    }

    /// The texts of the files that are not the one open here.
    pub fn others(&self) -> Vec<String> {
        let others = self.each().into_iter().filter(|(own, _)| !own);
        others.map(|(_, t)| t).collect()
    }

    /// Each file's text, and whether it is the one open here.
    fn each(&self) -> Vec<(bool, String)> {
        self.tree()
            .into_iter()
            .map(|(p, t)| (p == self.file, t))
            .collect()
    }

    /// The text of the file at `path`, which is not the one open here.
    fn text(&self, path: &Path) -> Option<String> {
        let open = path.canonicalize().ok().and_then(|p| self.open.get(&p));
        open.cloned().or_else(|| std::fs::read_to_string(path).ok())
    }

    pub(crate) fn tree(&self) -> Vec<(PathBuf, String)> {
        let main = crate::document::main_for(&self.root, &self.path);
        let main_path = self.root.join(&main);
        let main_text = if main == self.path {
            self.source.clone()
        } else if let Some(text) = self.text(&main_path) {
            text
        } else {
            return vec![(self.file.clone(), self.source.clone())];
        };
        let dir = self.dir();
        let mut files = insert::tex_tree(&main_path, &main_text, &dir, &|p| self.text(p));
        if !files.iter().any(|(p, _)| *p == self.file) {
            files.push((self.file.clone(), self.source.clone()));
        }
        for (p, t) in &mut files {
            if *p == self.file {
                t.clone_from(&self.source);
            }
        }
        files
    }

    /// How many words the file open here has with those it brings in, and of what that is, said
    /// after it: the main file's are the whole document's.
    pub(super) fn words(&self) -> (usize, &'static str) {
        let dir = crate::document::main_dir(&self.root, &self.path);
        let texts = insert::tex_tree(&self.file, &self.source, &dir, &|p| self.text(p));
        let words = texts.iter().map(|(_, t)| document::spell::count_in(t));
        let main = crate::document::main_for(&self.root, &self.path) == self.path;
        let of = match (main, texts.len()) {
            (false, _) => " in this chapter",
            (true, 0 | 1) => "",
            (true, _) => " in all",
        };
        (words.sum(), of)
    }

    /// The labels in the document (all its files), for a cross-reference.
    pub fn labels(&self) -> Vec<Label> {
        let mut seen = std::collections::HashSet::new();
        self.texts()
            .iter()
            .flat_map(|t| insert::labels(t))
            .filter(|l| seen.insert(l.key.clone()))
            .collect()
    }

    /// The entries of the .bib files the document cites from.
    pub fn bib_entries(&self) -> Vec<BibEntry> {
        self.bib_files()
            .iter()
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .flat_map(|t| insert::bib_entries(&t))
            .collect()
    }

    /// The same files with their texts.
    pub(super) fn bibs(&self) -> Vec<(PathBuf, String)> {
        let files = self.bib_files().into_iter();
        files
            .filter_map(|p| Some((p.canonicalize().ok()?, self.text(&p)?)))
            .collect()
    }

    /// The folder LaTeX runs in, from which the names in the document count.
    pub(super) fn dir(&self) -> PathBuf {
        crate::document::main_dir(&self.root, &self.path)
    }

    /// The .bib files the document names, else those beside its main file.
    pub fn bib_files(&self) -> Vec<PathBuf> {
        // a chapter has its bibliography named in the document it is part of
        let main = crate::document::main_for(&self.root, &self.path);
        let named = if main == self.path {
            self.source.clone()
        } else {
            let text = self.text(&self.root.join(&main)).unwrap_or_default();
            format!("{text}\n{}", self.source)
        };
        insert::bib_files(&named, &self.dir())
    }
}

impl Doc {
    /// The folder paths in the document are relative to: the main document's (a chapter in
    /// chapters/ names its pictures from where the main file is, not from chapters/).
    pub fn dir(&self) -> PathBuf {
        crate::document::main_dir(&self.root, &self.path)
    }

    /// Where a new block goes: in the empty block at the caret, beside the caret's paragraph, after
    /// the selected blocks, or (a picture dropped beside the text) at the document's end.
    fn new_place(&mut self) -> Place {
        if let Some(blank) = self.take_blank().filter(|b| b.front.is_none()) {
            return blank.place;
        }
        let src = &self.source;
        if let Some(off) = self.caret.as_ref().map(|c| c.off) {
            let block = self.block_of(off).map(|bi| self.blocks[bi].range.clone());
            return caret::block_place(src, block.unwrap_or(off..off), off);
        }
        let end = match self.selection() {
            Some((_, last)) => self.blocks[last].range.end,
            None => {
                let end = src.rfind("\\end{document}").unwrap_or(src.len());
                src[..end].trim_end().len()
            }
        };
        Place::at(src, end, false)
    }

    /// `tex` (its caret at MARK, else after it) as a block of its own, its packages added.
    pub fn insert_block(&mut self, tex: &str, packages: &[&str], cx: &mut Context<Self>) {
        let e = self.new_place().for_tex(&self.source, tex).edit(tex);
        self.selected = None;
        if self.caret.is_none() {
            self.caret = Some(Caret::at(e.caret));
        }
        if let Some(c) = self.caret.as_mut() {
            c.anchor = None;
        }
        self.apply(e, cx);
        self.add_packages(packages, cx);
    }

    /// A caret for what goes into the text: the one there is, else one at the end of the block
    /// being edited or selected (of the text nearest to a picture or a formula), else of the
    /// first text in view. False, and it says so, with no text to put it in.
    pub fn ready_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let edited = self.active_block().map(|b| b.range.start);
        if let Some(after) = self.close_box(window, cx) {
            self.set_caret(after, cx);
        }
        if self.caret.is_none() {
            let text = |bi: &usize| self.is_text_block(*bi);
            let prose = |bi: &usize| caret::is_prose(&self.source[self.blocks[*bi].range.clone()]);
            let near = edited
                .and_then(|at| self.block_of(at))
                .or_else(|| self.selection().map(|(_, last)| last));
            let at = match near {
                Some(near) => (0..=near)
                    .rev()
                    .chain(near + 1..self.blocks.len())
                    .find(text),
                None => {
                    let seen = |bi: &usize| self.block_in_view(*bi) && text(bi);
                    let mut seen = (0..self.blocks.len()).filter(seen).peekable();
                    let first = seen.peek().copied();
                    seen.find(prose).or(first)
                }
            };
            let end = at.and_then(|bi| self.edge_stop(bi, self.pages_of(bi).last()?, true));
            let Some(end) = end else {
                self.status = "Click in the text first".into();
                cx.notify();
                return false;
            };
            self.set_caret(end, cx);
        }
        self.take_focus(window, cx);
        true
    }

    /// Whether some of block `bi` is in view.
    fn block_in_view(&self, bi: usize) -> bool {
        let top = -f32::from(self.scroll.offset().y);
        let bottom = top + f32::from(self.scroll.bounds().size.height);
        self.blocks[bi].rows.iter().any(|r| {
            let y = |sp| self.page_y(r.page) + page_px(sp, self.zoom);
            y(r.bbox[3]) > top && y(r.bbox[1]) < bottom
        })
    }

    /// `tex` at the caret, over the selection, the caret after it.
    pub fn insert_inline(&mut self, tex: &str, packages: &[&str], cx: &mut Context<Self>) {
        if self.caret.is_none() {
            self.status = "Click in the text first".into();
            cx.notify();
            return;
        }
        // one undo step with the selection it replaces, or the empty block it fills
        let filled = self.fill_blank(cx);
        match self.delete_selection_checked(cx) {
            _ if filled => {}
            None => return,
            Some(false) => self.checkpoint(),
            Some(true) => {}
        }
        self.typing = None;
        self.overlay = None;
        let Some(off) = self.caret.as_ref().map(|c| c.off) else {
            return;
        };
        let tex = &front::commas(&self.source, off, tex).unwrap_or(tex.into());
        if self.replace(off..off, tex, cx)
            && let Some(c) = self.caret.as_mut()
        {
            c.off = off + tex.len();
            c.goal_x = None;
        }
        self.add_packages(packages, cx);
        cx.notify();
    }

    /// A citation or a cross-reference `tex` at the caret, or at the end of the word that is inside.
    pub fn insert_reference(&mut self, tex: &str, cx: &mut Context<Self>) {
        self.past_word();
        self.insert_inline(tex, &[], cx);
    }

    /// The caret out of the word it is inside of, at its end.
    fn past_word(&mut self) {
        if let Some(c) = self.caret.as_mut().filter(|c| c.anchor.is_none()) {
            c.off = caret::word_end(&self.source, c.off);
        }
    }

    /// `tex` at the caret and `label` where it is for (the text it was found in, the place, the
    /// label), as one undo step.
    pub fn insert_labelled(
        &mut self,
        (found_in, at, label): (&str, usize, &str),
        tex: &str,
        cx: &mut Context<Self>,
    ) {
        if self.caret.is_none() {
            return;
        }
        if self.source != found_in {
            self.status = "File changed. Open the list again.".into();
            return cx.notify();
        }
        // (the place moves by what an empty block with the caret takes)
        let blank = self.caret.as_ref().and_then(|c| c.blank.as_ref());
        let after = blank.is_some_and(|b| at > b.place.range.start);
        let before = self.source.len();
        if !self.fill_blank(cx) {
            self.checkpoint();
        }
        let at = if after {
            at + self.source.len() - before
        } else {
            at
        };
        self.replace(at..at, label, cx);
        let with_label = self.source.clone();
        self.insert_reference(tex, cx);
        if self.undo.last() == Some(&with_label) {
            self.undo.pop();
        }
    }

    /// Whether `file` (its real path) is the one open here.
    pub fn is_file(&self, file: &Path) -> bool {
        self.root
            .join(&self.path)
            .canonicalize()
            .is_ok_and(|p| p == file)
    }

    /// The caret moved to where a footnote can go (out of a caption, a table's cell: after the
    /// block). It may stay in a heading, protected from the contents' moving argument; whether it
    /// did.
    fn caret_for_box(&mut self) -> bool {
        // (an empty block is a place of its own)
        if self.in_blank() {
            return false;
        }
        self.past_word();
        let Some(off) = self.caret.as_ref().map(|c| c.off) else {
            return false;
        };
        let Some(b) = self.block_of(off).map(|bi| self.blocks[bi].range.clone()) else {
            return false;
        };
        let heading = caret::heading_title(&self.source[b.clone()], b.start)
            .is_some_and(|t| t.start <= off && off <= t.end);
        if heading {
            return true;
        }
        if let Some(c) = self.caret.as_mut() {
            c.off = caret::box_spot(&self.source, b, off);
            c.anchor = None;
        }
        false
    }

    /// A footnote at the caret, written in the source box.
    pub fn insert_footnote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready_caret(window, cx) {
            return;
        }
        let p = if self.caret_for_box() {
            "\\protect"
        } else {
            ""
        };
        self.edit_tex_at_caret(&format!("{p}\\footnote{{{}}}", complete::MARK), window, cx);
    }

    /// A comment at the caret (a note to yourself or a co-author, shown in a box in the text by
    /// `todonotes`), written in the source box.
    pub fn insert_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready_caret(window, cx) {
            return;
        }
        // one undo step, the package with it
        let filled = self.fill_blank(cx);
        if !filled {
            self.checkpoint();
        }
        // the package first: the box opened below keeps offsets into the source as it is then
        self.add_packages(&["todonotes"], cx);
        let p = if !filled && self.caret_for_box() {
            "\\protect"
        } else {
            ""
        };
        let with_package = self.source.clone();
        self.edit_tex_at_caret(
            &format!("{p}\\todo[inline]{{{}}}", complete::MARK),
            window,
            cx,
        );
        // (the box's own step would be one with the package alone)
        let step = self.undo.len();
        if step > 1 && self.undo[step - 1] == with_package && self.undo[step - 2] != with_package {
            self.undo.pop();
        }
        let text = self.input.read(cx).value().replace(complete::MARK, "");
        self.new_comment = self.active.is_some().then_some(text);
    }

    /// A numbered display formula at the caret, or in the empty block there.
    pub fn insert_display_math(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ready_caret(window, cx) {
            self.insert_formula(insert_menu::EQUATION, window, cx);
        }
    }

    /// A new formula, `open` and `close` its source around it, written in the formula editor;
    /// nothing goes into the source before its first character.
    pub(super) fn insert_formula(
        &mut self,
        (open, close): (&str, &str),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spot = self.blank_room().map(|r| (r.page, r.cut + 0.5 * r.size));
        let inline = open == "$";
        let place = if inline {
            match (self.take_blank(), &self.caret) {
                (Some(b), _) => b.filled(),
                (None, Some(c)) => Place {
                    range: c.off..c.off,
                    before: String::new(),
                    after: String::new(),
                },
                (None, None) => return,
            }
        } else {
            let mut place = self.new_place();
            // (a blank line over a display would print as one more line)
            place.before.truncate(1);
            place
        };
        // what it is set apart by goes with it, where it took no blank lines away
        let pads = match place.range.is_empty() {
            true => [place.before.len(), place.after.len()],
            false => [0; 2],
        };
        let at = spot.or_else(|| {
            let (page, _, y, size) = self.caret_at()?;
            Some((page, y + 0.3 * size))
        });
        let (page, y) = at.unwrap_or((1, 0.0));
        self.sync_box(true, cx);
        let place = Place {
            before: format!("{}{open}", place.before),
            after: format!("{close}{}", place.after),
            ..place
        };
        self.typing = None;
        self.overlay = None;
        self.selected = None;
        self.caret = None;
        let range = place.range.clone();
        let gap = Gap::new(page, y, &self.source, place);
        let mut active = Active::new(u64::MAX, range, false, Some(gap));
        active.panel = Some(Panel::Formula);
        active.pads = pads;
        self.active = Some(active);
        self.edit_in_box(String::new(), 0, window, cx);
    }

    /// A `rows` × `cols` table at the caret, as the document's class has its own.
    pub fn insert_table(&mut self, rows: usize, cols: usize, cx: &mut Context<Self>) {
        let (label, class) = self.new_table(cx);
        let tex = insert::table(rows, cols, &label, class);
        self.insert_block(&tex, class.table_packages(), cx);
    }

    /// The label of a new table, and the class of the document it goes in.
    pub(super) fn new_table(&self, cx: &App) -> (String, &'static Class) {
        let texts = self.document_texts(cx);
        let stem = (self.labels(cx).len() + 1).to_string();
        let label = insert::new_label(&texts.join("\n"), "tab", &stem);
        // (the main file is the first)
        (label, classes::of(texts.first().map_or("", String::as_str)))
    }

    /// A link to `url` at the caret: over the selection, the selection becomes its text; else
    /// `text` (or the URL itself).
    pub fn insert_link(&mut self, url: &str, text: &str, cx: &mut Context<Self>) {
        if url.trim().is_empty() {
            return;
        }
        let sel = self.selection_range();
        // the selection becomes the link's text when it is still what the text field holds
        let wrap = sel.clone().filter(|r| {
            let t = &self.source[r.clone()];
            scan::balanced(t)
                && !t.contains("\n\n")
                && !t.contains("\\href")
                && !t.contains("\\url")
                && (text.trim().is_empty() || text.trim() == self.selected_text().trim())
        });
        if sel.is_some() && wrap.is_none() && text.trim().is_empty() {
            self.status = "A link cannot span paragraphs: select text within one".into();
            cx.notify();
            return;
        }
        match wrap {
            Some(r) => {
                let tex = insert::link(url, &self.source[r.clone()]);
                let end = r.start + tex.len();
                self.apply(
                    Edit {
                        range: r,
                        text: tex,
                        caret: end,
                    },
                    cx,
                );
                if let Some(c) = self.caret.as_mut() {
                    c.anchor = None;
                }
                self.add_packages(&["hyperref"], cx);
            }
            _ => self.insert_inline(&insert::link(url, &scan::escape(text)), &["hyperref"], cx),
        }
    }

    /// The selection's text, for a link's.
    pub fn selected_text(&self) -> String {
        self.selection_range()
            .map(|r| glyphmap::plain_text(&self.source[r]))
            .unwrap_or_default()
    }

    /// What the document's files are read with, off the UI thread too.
    pub fn files(&self, cx: &App) -> Files {
        Files {
            root: self.root.clone(),
            path: self.path.clone(),
            source: self.source.clone(),
            file: self.file.clone(),
            open: self.open_elsewhere(cx),
        }
    }

    fn document_texts(&self, cx: &App) -> Vec<String> {
        self.files(cx).texts()
    }

    /// The labels in the document (all its files).
    pub fn labels(&self, cx: &App) -> Vec<Label> {
        self.files(cx).labels()
    }

    /// A citation of `keys` (`a,b`) by `\command` at the caret, or in the citation of that kind
    /// just before it.
    pub fn insert_citation(&mut self, keys: &str, command: &str, cx: &mut Context<Self>) {
        // (author, year) and author (year)
        const KINDS: [&[&str]; 2] = [
            &["cite", "citep", "parencite", "autocite"],
            &["citet", "textcite"],
        ];
        // right after `\cite{a}`: one citation of them all
        if let Some(off) = self.caret.as_ref().map(|c| c.off)
            && self.selection_range().is_none()
            && !self.in_blank()
            && let Some(before) = self.source[..off].strip_suffix('}')
            && let Some(open) = before.rfind('{')
            && let Some(name) = before[..open].rfind('\\').map(|i| &before[i + 1..open])
            && KINDS
                .iter()
                .any(|k| k.contains(&name) && k.contains(&command))
        {
            let text = format!(",{keys}");
            let caret = off + text.len();
            self.apply(
                Edit {
                    range: off - 1..off - 1,
                    text,
                    caret,
                },
                cx,
            );
            return;
        }
        self.insert_reference(&format!("\\{command}{{{keys}}}"), cx);
    }

    /// Text put in at each place of `parts` (in their order), as one undo step, or in the last
    /// one (`joined`).
    pub fn insert_parts(
        &mut self,
        parts: &[(usize, String)],
        joined: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !joined {
            self.checkpoint();
        }
        self.typing = None;
        self.overlay = None;
        for (at, text) in parts.iter().rev() {
            self.replace(*at..*at, text, cx);
        }
        if !self.tex || self.source_mode {
            let text = self.source.clone();
            self.code.update(cx, |s, cx| s.set_value(text, window, cx));
        }
    }

    /// Pictures as figures at the caret (or where they were dropped), copied into figures/.
    pub fn insert_pictures(&mut self, files: &[PathBuf], cx: &mut Context<Self>) {
        let new = self.in_blank();
        for f in files {
            let name = f
                .file_name()
                .map_or("image.png".into(), |n| n.to_string_lossy().to_string());
            match self.picture_path(f, &name) {
                Ok(rel) => self.insert_figure(&rel, cx),
                Err(e) => {
                    self.status = format!("Couldn’t insert {name}: {e}");
                    self.notices.push(Notice::Failed {
                        what: format!("Couldn’t insert {name}"),
                        why: e,
                    });
                }
            }
            cx.notify();
        }
        // one added as a block lands selected, with its handles, once it has a place
        if let Some(at) = self.caret.as_ref().map(|c| c.off).filter(|_| new) {
            let edited = self.edited_at;
            self.held = Some(Box::new(move |d, _, cx| {
                let still = d.caret.as_ref().is_some_and(|c| c.off == at) && d.edited_at == edited;
                if let Some(bi) = d.block_of(at).filter(|_| still) {
                    d.set_selection(bi, bi, cx);
                }
            }));
        }
    }

    /// A pasted picture (`bytes` in format `ext`) as a figure at the caret.
    pub fn insert_picture_bytes(&mut self, bytes: &[u8], ext: &str, cx: &mut Context<Self>) {
        let tmp = std::env::temp_dir().join(format!("realtime-tex-paste.{ext}"));
        let res = std::fs::write(&tmp, bytes)
            .map_err(|e| e.to_string())
            .and_then(|_| self.picture_path(&tmp, &format!("pasted.{ext}")));
        let _ = std::fs::remove_file(&tmp);
        match res {
            Ok(rel) => self.insert_figure(&rel, cx),
            Err(e) => {
                self.status = format!("Couldn’t paste the picture: {e}");
                self.notices.push(Notice::Failed {
                    what: "Couldn’t paste the picture".into(),
                    why: e,
                });
            }
        }
        cx.notify();
    }

    /// How the document names picture `file` (called `name`): where it is when it is in the
    /// document's folder already, else its copy in figures/ (as PNG when LaTeX cannot read it).
    pub(super) fn picture_path(&self, file: &Path, name: &str) -> Result<String, String> {
        let dir = self.dir();
        let ext = file
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let readable = IMAGE_TYPES.contains(&ext.as_str());
        if readable
            && let (Ok(f), Ok(d)) = (file.canonicalize(), dir.canonicalize())
            && let Ok(rel) = f.strip_prefix(&d)
            && let rel = crate::ui::slashed(rel)
            // a name \includegraphics cannot take as it is gets a copy that it can
            && !rel.contains(['%', '#', '{', '}', '~', '$', '&', '^', '\\'])
            && Path::new(&rel).file_stem().is_some_and(|s| !s.to_string_lossy().contains('.'))
        {
            return Ok(rel);
        }
        let (bytes, name) = if readable {
            (
                std::fs::read(file).map_err(|e| e.to_string())?,
                name.to_string(),
            )
        } else {
            let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
            (to_png(file)?, format!("{stem}.png"))
        };
        insert::save_into_figures(&dir, &name, &bytes).map_err(|e| e.to_string())
    }

    /// A figure of picture `rel`, its caption from the file's name, the caret in the caption.
    fn insert_figure(&mut self, rel: &str, cx: &mut Context<Self>) {
        let stem = Path::new(rel)
            .file_stem()
            .map_or(String::new(), |s| s.to_string_lossy().to_string());
        let label = insert::new_label(&self.document_texts(cx).join("\n"), "fig", &stem);
        let caption = scan::escape(&stem.replace(['-', '_'], " "));
        // `rel` has no TeX specials (picture_path saw to it)
        let tex = insert::figure(rel, &label, &caption);
        debug_assert!(tex.contains(MARK));
        self.insert_block(&tex, &["graphicx"], cx);
    }
}

/// Whether `file` is a picture that can go in (as it is, or converted).
pub(super) fn is_picture(file: &Path) -> bool {
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    IMAGE_TYPES.contains(&ext.as_str())
        || ["gif", "tif", "tiff", "heic", "webp", "bmp"].contains(&ext.as_str())
}

/// A picture LaTeX cannot read (GIF, TIFF, BMP, WebP, HEIC…) as PNG.
fn to_png(file: &Path) -> Result<Vec<u8>, String> {
    // what the image crate reads (a GIF's first frame) needs no helper program, on any system
    if let Ok(img) = image::open(file) {
        let mut png = std::io::Cursor::new(Vec::new());
        if img.write_to(&mut png, image::ImageFormat::Png).is_ok() {
            return Ok(png.into_inner());
        }
    }
    // the rest (HEIC, odd TIFFs) by macOS's `sips`; elsewhere that is a refusal
    let out = std::env::temp_dir().join(format!("realtime-tex-{}.png", std::process::id()));
    let ok = std::process::Command::new("sips")
        .args(["-s", "format", "png"])
        .arg(file)
        .arg("--out")
        .arg(&out)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    let bytes = std::fs::read(&out).ok().filter(|_| ok);
    let _ = std::fs::remove_file(&out);
    bytes.ok_or_else(|| "LaTeX cannot use this kind of picture; use PNG, JPEG or PDF".into())
}

impl Doc {
    pub fn selected_tex(&self, cx: &App) -> String {
        if self.source_mode {
            return self
                .source
                .get(self.code.read(cx).selected_range())
                .unwrap_or_default()
                .to_string();
        }
        if let Some((lo, hi)) = self.selection()
            && let Some((_, text)) = self.blocks_source(lo, hi)
        {
            return text;
        }
        self.selection_range()
            .and_then(|r| self.source.get(r))
            .unwrap_or_default()
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::to_png;
    use image::{ImageFormat, RgbaImage};

    #[test]
    fn pictures_latex_cannot_read_become_png_without_a_helper_program() {
        let dir = std::env::temp_dir().join(format!("rtd-topng-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = RgbaImage::from_pixel(3, 2, image::Rgba([200, 30, 30, 255]));
        for (name, format) in [
            ("a.gif", ImageFormat::Gif),
            ("a.bmp", ImageFormat::Bmp),
            ("a.tiff", ImageFormat::Tiff),
        ] {
            let path = dir.join(name);
            img.save_with_format(&path, format).unwrap();
            let png = to_png(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "{name}");
            let back = image::load_from_memory(&png).unwrap();
            assert_eq!((back.width(), back.height()), (3, 2), "{name}");
        }
        std::fs::write(dir.join("x.heic"), b"not a picture").unwrap();
        assert!(to_png(&dir.join("x.heic")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
