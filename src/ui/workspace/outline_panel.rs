// The document's headings, under the files: the whole document's, whichever of its files is open.
// The section being read is marked; a click goes to one, a drag moves it with all under it, and a
// name is typed in its row.
use super::headings::{self, Entry, HeadingRow, Kept, Shows, Way, Whole};
use super::rows::{self, Look, Rows, Side};
use super::*;
use crate::engine::project;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

actions!(
    outline_panel,
    [
        PromoteHeading,
        DemoteHeading,
        MoveSectionUp,
        MoveSectionDown
    ]
);

/// Where the keys go to the headings, for the commands only they have.
pub const HEADINGS: &str = "Outline && !Input";

/// How long the edits rest before the headings are looked at again.
const SETTLE: Duration = Duration::from_millis(100);

pub(super) struct Headings {
    pub list: Rows,
    pub open: bool,
    pub shown: Rc<[HeadingRow]>,
    whole: Arc<Whole>,
    /// Those folded away; and those folded among what the filter finds.
    folded: HashSet<SharedString>,
    closed: HashSet<SharedString>,
    /// Whether figures, tables and equations are listed.
    pub floats: bool,
    /// The setting the rows were made with.
    depth: settings::OutlineDepth,
    /// The heading last marked as the one the pages are under.
    pub seen: Option<SharedString>,
    /// The row that was right-clicked.
    target: Rc<RefCell<Option<SharedString>>>,
    rename: Option<Retitle>,
    /// The file and the open texts the headings were last looked for in; none before the first
    /// look, and so nothing to say of there being no headings.
    asked: Option<Asked>,
    /// When a text was last seen to be another.
    edited: Option<SystemTime>,
    looking: Option<Task<()>>,
    /// Something was drawn again meanwhile: the texts may be others.
    again: bool,
}

/// The file shown, the open ones with their texts, and when the contents file was written.
type Asked = (Option<String>, Vec<(String, String)>, Option<SystemTime>);

/// The title being typed for the heading `id`.
struct Retitle {
    id: SharedString,
    was: String,
    field: Entity<TextField>,
    error: Option<String>,
    /// Tab went on from a title that cannot be: the field shows why, without the keys.
    left: bool,
    _sub: Subscription,
}

/// A section being dragged.
struct Section(SharedString, SharedString);

impl Headings {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self {
            list: Rows::new(Side::Outline, window, cx),
            open: true,
            shown: Rc::new([]),
            whole: Default::default(),
            folded: HashSet::new(),
            closed: HashSet::new(),
            floats: false,
            depth: Default::default(),
            seen: None,
            target: Default::default(),
            rename: None,
            asked: None,
            edited: None,
            looking: None,
            again: false,
        }
    }

    fn rebuild(&mut self, cx: &App) {
        self.depth = settings::AppSettings::get(cx).outline_depth;
        let query = self.list.query(cx);
        let shows = Shows {
            depth: self.depth,
            floats: self.floats,
            folded: match query {
                Some(_) => &self.closed,
                None => &self.folded,
            },
            query: query.as_deref(),
        };
        self.shown = headings::rows_of(&self.whole.entries, &shows).into();
    }

    /// Whether a section is unfolded, for the button that folds them all.
    pub fn unfolded(&self) -> bool {
        self.shown.iter().any(|r| r.open == Some(true))
    }

    fn find(&self, id: &SharedString) -> Option<usize> {
        self.whole.entries.iter().position(|e| e.id == *id)
    }

    /// The entry with the keys.
    fn at(&self) -> Option<usize> {
        Some(self.shown[self.list.at(&self.shown)?].data)
    }
}

/// Where the heading `e` is in `doc` now, which may have been edited since it was looked at.
fn place(e: &Entry, doc: &Doc) -> Option<usize> {
    if e.kind.is_none() {
        return Some(e.offset);
    }
    let same = |h: &&crate::document::Heading| h.title == *e.title;
    let there = doc.outline.get(e.nth).filter(same);
    there
        .or_else(|| doc.outline.iter().find(same))
        .map(|h| h.offset)
}

impl Workspace {
    /// Looks for the document's headings again, off the main thread and once the edits rest, if
    /// a text is another; `disk`: also when none open is, as those that are not may be.
    pub(super) fn look_at_headings(&mut self, disk: bool, cx: &mut Context<Self>) {
        if self.headings.looking.is_some() {
            self.headings.again = true;
            return;
        }
        self.headings.again = false;
        let first = self.headings.asked.is_none();
        self.headings.looking = Some(cx.spawn(async move |this, cx| {
            if !first {
                cx.background_executor().timer(SETTLE).await;
            }
            let look = this.update(cx, |this, cx| this.headings_look(disk, cx));
            if let Ok(Some(look)) = look {
                let (whole, kept) = look.await;
                let _ = this.update(cx, |this, cx| this.headings_found(whole, kept, cx));
            }
            let _ = this.update(cx, |this, cx| {
                this.headings.looking = None;
                if this.headings.again {
                    this.look_at_headings(false, cx);
                }
            });
        }));
    }

    fn headings_look(
        &mut self,
        disk: bool,
        cx: &mut Context<Self>,
    ) -> Option<Task<(Whole, Option<Kept>)>> {
        let tex = |d: &&Entity<Doc>| d.read(cx).tex;
        let file = self.doc().filter(tex).map(|d| d.read(cx).path.clone());
        let docs: Vec<&Doc> = self
            .tabs
            .iter()
            .map(|d| d.read(cx))
            .filter(|d| d.tex)
            .collect();
        let toc = self.doc().and_then(|d| d.read(cx).toc.clone());
        let when = toc.as_ref().map(|t| t.0);
        if let Some((asked, texts, toc)) = &self.headings.asked {
            let same = |(d, t): (&&Doc, &(String, String))| d.path == t.0 && d.source == t.1;
            let same = docs.len() == texts.len() && docs.iter().zip(texts).all(same);
            if same && *asked == file && *toc == when && !disk {
                return None;
            }
            let edited = |d: &&Doc| texts.iter().any(|t| t.0 == d.path && t.1 != d.source);
            if docs.iter().any(edited) {
                self.headings.edited = Some(SystemTime::now());
            }
        }
        // (one of a run before the edits has the numbers of other headings)
        let toc = toc.filter(|t| self.headings.edited.is_none_or(|e| t.0 > e));
        let first = self.headings.asked.is_none();
        let open: Vec<_> = docs.iter().filter_map(|d| d.open_text()).collect();
        self.headings.asked = Some((file.clone(), open.clone(), when));
        let (root, last) = (self.root.clone(), self.headings.whole.clone());
        Some(cx.background_executor().spawn(async move {
            let kept = first.then(|| project::read(&headings::kept_file(&root)));
            let whole = headings::look(&root, file.as_deref(), &open, toc.as_ref(), &last);
            (whole, kept)
        }))
    }

    fn headings_found(&mut self, whole: Whole, kept: Option<Kept>, cx: &mut Context<Self>) {
        let state = &mut self.headings;
        let same = state.whole.entries == whole.entries;
        let others = headings::renamed(&state.whole.entries, &whole.entries);
        state.whole = Arc::new(whole);
        if let Some(kept) = kept {
            state.folded = kept.folded.into_iter().map(Into::into).collect();
            state.floats = kept.floats;
        } else if same {
            return;
        }
        // the same heading by another title: still folded, still with the keys
        for (was, is) in others {
            for set in [&mut state.folded, &mut state.closed] {
                if set.remove(&was) {
                    set.insert(is.clone());
                }
            }
            let rename = state.rename.as_mut().map(|r| &mut r.id);
            for id in [state.list.cursor.as_mut(), state.seen.as_mut(), rename] {
                if let Some(id) = id.filter(|id| **id == was) {
                    *id = is.clone();
                }
            }
        }
        state.rebuild(cx);
        cx.notify();
    }

    /// What is folded, kept for the next time the project opens.
    fn keep_folds(&self, cx: &mut Context<Self>) {
        let kept = Kept {
            folded: self.headings.folded.iter().map(|f| f.to_string()).collect(),
            floats: self.headings.floats,
        };
        let file = headings::kept_file(&self.root);
        cx.background_executor()
            .spawn(async move {
                // (only the folds are lost)
                let _ = project::write(&file, &kept);
            })
            .detach();
    }

    pub(super) fn toggle_heading(&mut self, i: usize, cx: &mut Context<Self>) {
        let state = &mut self.headings;
        let Some(id) = state.shown.get(i).map(|r| r.id.clone()) else {
            return;
        };
        let filtered = state.list.query(cx).is_some();
        let folds = if filtered {
            &mut state.closed
        } else {
            &mut state.folded
        };
        if !folds.remove(&id) {
            folds.insert(id);
        }
        state.rebuild(cx);
        if !filtered {
            self.keep_folds(cx);
        }
        cx.notify();
    }

    /// Every section folded away, or all shown again when none is unfolded.
    pub(super) fn fold_headings(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.headings;
        if state.unfolded() {
            // (without a filter: the whole document's, not only what it finds)
            let ids = state.whole.entries.iter().map(|e| e.id.clone());
            state.folded = ids.collect();
            let top = state.at().and_then(|i| {
                let entries = &state.whole.entries;
                headings::above(entries, i).last()
            });
            if let Some(top) = top {
                state.list.cursor = Some(state.whole.entries[top].id.clone());
            }
        } else {
            state.folded.clear();
        }
        state.closed = state.folded.clone();
        state.rebuild(cx);
        self.keep_folds(cx);
        cx.notify();
    }

    pub(super) fn toggle_floats(&mut self, cx: &mut Context<Self>) {
        self.headings.floats = !self.headings.floats;
        self.headings.rebuild(cx);
        self.keep_folds(cx);
        cx.notify();
    }

    /// The filter's words are others: what it finds, with the keys to go to the first.
    pub(super) fn filter_headings(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.headings;
        state.closed.clear();
        state.rebuild(cx);
        if let Some(query) = state.list.query(cx) {
            let fits = |r: &&HeadingRow| state.whole.entries[r.data].fits(&query);
            let first = state.shown.iter().find(fits).or(state.shown.first());
            if let Some(id) = first.map(|r| r.id.clone()) {
                state.list.cursor = Some(id.clone());
                state.list.show(id);
            }
        }
        cx.notify();
    }

    /// Unfolds the sections that the row `id` is in.
    pub(super) fn reveal_heading(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let state = &mut self.headings;
        let Some(i) = state.find(id) else { return };
        let mut opened = false;
        for a in headings::above(&state.whole.entries, i) {
            opened |= state.folded.remove(&state.whole.entries[a].id);
        }
        if opened {
            state.rebuild(cx);
            self.keep_folds(cx);
        }
    }

    pub(super) fn go_to_heading(&mut self, i: usize, cx: &mut Context<Self>) {
        let state = &mut self.headings;
        if state.rename.as_ref().is_some_and(|r| r.left) {
            state.rename = None;
        }
        if let Some(row) = state.shown.get(i) {
            state.list.cursor = Some(row.id.clone());
            state.list.show(row.id.clone());
            cx.notify();
        }
    }

    /// `act` on the file that the entry `i` is in, opened if it is not, and the place it has there.
    fn on_heading(
        &mut self,
        i: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Doc, usize, &mut Window, &mut Context<Doc>),
    ) {
        let Some(e) = self.headings.whole.entries.get(i).cloned() else {
            return;
        };
        self.remember(cx);
        if self.shown_file(cx).as_deref() != Some(&*e.file) {
            self.open(e.file.to_string(), window, cx);
        }
        let doc = self.doc().filter(|d| d.read(cx).path == *e.file).cloned();
        // (a file that cannot be opened has said so)
        let Some(doc) = doc else { return };
        doc.update(cx, |d, cx| match place(&e, d) {
            Some(at) => act(d, at, window, cx),
            None => {
                d.status = format!("“{}” is no longer in {}", e.title, e.file);
                cx.notify();
            }
        });
    }

    pub(super) fn open_heading_row(
        &mut self,
        i: usize,
        keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self.headings.shown.get(i).map(|r| r.data) else {
            return;
        };
        self.on_heading(at, window, cx, |d, at, _, cx| d.show_at(at, cx));
        if keys {
            self.take_keys(window, cx);
        }
    }

    /// The heading with the keys, with all under it, a level up or `deeper`.
    fn shift_heading(&mut self, deeper: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.headings.at() else { return };
        let entries = &self.headings.whole.entries;
        if entries[i].kind.is_none() {
            return;
        }
        let file = &entries[i].file;
        let part = &entries[i..headings::end_of(entries, i)];
        if let Some(e) = part.iter().find(|e| e.file != *file) {
            self.status = format!("Part of it is in {}: change its level there first", e.file);
            return cx.notify();
        }
        let chapters = self.headings.whole.chapters;
        self.on_heading(i, window, cx, |d, at, w, cx| {
            d.leave(w, cx);
            match crate::document::shift(&d.source, at, deeper, chapters) {
                Ok(new) => d.review_edit(&d.source.clone(), &new, w, cx),
                Err(why) => {
                    d.status = why.into();
                    cx.notify();
                }
            }
        });
        self.back_to_headings(window, cx);
    }

    /// The section with the keys goes before the one above it of its level, or after the one below.
    fn move_heading(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let entries = &self.headings.whole.entries;
        let i = self.headings.at();
        if let Some(i) = i
            && let Some(to) = headings::beside(entries, i, up)
        {
            self.move_section(i, to, window, cx);
        }
    }

    /// The section `a`, all under it included, to the place of `b`.
    fn move_section(&mut self, a: usize, b: usize, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.headings.whole.entries.clone();
        match headings::way(&entries, a, b) {
            Ok(Way::Text) => self.on_heading(a, window, cx, |d, from, w, cx| {
                d.leave(w, cx);
                let to = place(&entries[b], d);
                match to.and_then(|to| authoring::reorder(&d.source, from, to)) {
                    Some((new, at)) => {
                        d.review_edit(&d.source.clone(), &new, w, cx);
                        d.show_at(at, cx);
                    }
                    None => {
                        d.status = "The appendix or the end of the document is between them".into();
                        cx.notify();
                    }
                }
            }),
            Ok(Way::Commands(file, from, to)) => {
                self.remember(cx);
                self.open(file.to_string(), window, cx);
                let doc = self.doc().filter(|d| d.read(cx).path == *file).cloned();
                let Some(doc) = doc else { return };
                doc.update(cx, |d, cx| {
                    d.leave(window, cx);
                    let there = |at: usize| d.source.get(at..).is_some_and(|s| s.starts_with('\\'));
                    let new = (there(from) && there(to))
                        .then(|| crate::document::move_include(&d.source, from, to));
                    match new.flatten() {
                        Some(new) => d.review_edit(&d.source.clone(), &new, window, cx),
                        None => {
                            d.status = "These files can’t change places here: move their \\include in the text".into();
                            cx.notify();
                        }
                    }
                });
            }
            Err(why) => {
                self.status = why.into();
                return cx.notify();
            }
        }
        self.headings.list.cursor = Some(entries[a].id.clone());
        self.headings.list.show(entries[a].id.clone());
        self.back_to_headings(window, cx);
    }

    /// The keys stay on the list after an edit made from it.
    fn back_to_headings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.headings.list.focus, cx);
        cx.notify();
    }

    /// The field for a title, in its row.
    pub(super) fn start_retitle(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entry = self.headings.find(&id);
        let entry = entry.map(|i| &self.headings.whole.entries[i]);
        let Some(entry) = entry.filter(|e| e.kind.is_some()) else {
            return;
        };
        let was = entry.tex.split_whitespace().collect::<Vec<_>>().join(" ");
        let field = cx.new(|cx| TextField::new(window, cx).with_text(was.clone()));
        window.focus(&field.focus_handle(cx), cx);
        let _sub = cx.subscribe_in(
            &field,
            window,
            |this, _, ev: &FieldEvent, window, cx| match ev {
                FieldEvent::Submit => this.commit_retitle(true, window, cx),
                // left by Tab: taken as by Enter, and the list is next
                FieldEvent::Blur if window.last_input_was_keyboard() => {
                    this.commit_retitle(true, window, cx);
                    if let Some(r) = &mut this.headings.rename {
                        r.left = true;
                        window.focus(&this.headings.list.focus, cx);
                    }
                }
                FieldEvent::Blur => this.commit_retitle(false, window, cx),
                FieldEvent::Change => {
                    if let Some(r) = &mut this.headings.rename {
                        (r.error, r.left) = (None, false);
                        cx.notify();
                    }
                }
                FieldEvent::Focus => {}
            },
        );
        self.headings.list.cursor = Some(id.clone());
        self.headings.rename = Some(Retitle {
            id,
            was,
            field,
            error: None,
            left: false,
            _sub,
        });
        cx.notify();
    }

    /// Escape on the headings: a title being typed is given up.
    pub(super) fn cancel_retitle(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let was = self.headings.rename.take().is_some();
        if was {
            self.back_to_headings(window, cx);
        }
        was
    }

    /// The title typed taken; one that cannot be keeps the field after Enter (`enter`), with why
    /// under it.
    fn commit_retitle(&mut self, enter: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.headings.rename.take() else {
            return;
        };
        let typed = rename.field.read(cx).text().trim().to_string();
        let mut wrong = None;
        if typed != rename.was
            && let Some(i) = self.headings.find(&rename.id)
        {
            self.on_heading(i, window, cx, |d, at, w, cx| {
                d.leave(w, cx);
                match crate::document::retitle(&d.source, at, &typed) {
                    Ok(new) => d.review_edit(&d.source.clone(), &new, w, cx),
                    Err(why) => wrong = Some(why),
                }
            });
        }
        if let Some(why) = wrong.filter(|_| enter) {
            window.focus(&rename.field.focus_handle(cx), cx);
            self.headings.rename = Some(Retitle {
                error: Some(why.into()),
                ..rename
            });
            return cx.notify();
        }
        if enter {
            self.back_to_headings(window, cx);
        }
        cx.notify();
    }

    pub(super) fn render_headings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        self.look_at_headings(false, cx);
        if self.headings.depth != settings::AppSettings::get(cx).outline_depth {
            self.headings.rebuild(cx);
        }
        let rows = self.headings.shown.clone();
        // the heading the pages are under is marked, or the one it is folded away in, and the
        // outline scrolls to it when the reader moves on to another
        let doc = self.doc().map(|d| d.read(cx));
        let file: SharedString = doc.map_or("".into(), |d| d.path.clone().into());
        let whole = self.headings.whole.clone();
        let entries = &whole.entries;
        let reading = doc.and_then(|d| d.reading_offset());
        let current = reading.and_then(|at| whole.heading_at(&file, at));
        let current = current.and_then(|i| {
            let mut up = std::iter::once(i).chain(headings::above(entries, i));
            up.find_map(|i| rows.iter().find(|r| r.data == i))
        });
        let current = current.map(|r| r.id.clone());
        if current != self.headings.seen {
            self.headings.seen = current.clone();
            if let Some(id) = current.clone() {
                self.headings.list.show(id);
            }
        }
        // the headings of other files are fainter, when the open one has some of its own
        let own = entries.iter().any(|e| e.file == file);
        let width = self.fit.left_w.get() - 2.0 * rows::MARGIN;
        let rename = self.headings.rename.as_ref().map(|r| r.id.clone());
        let rename = rename.and_then(|id| rows.iter().position(|r| r.id == id));
        let nothing = self.no_headings(cx);
        let list = self
            .draw_rows(
                (Side::Outline, "Outline"),
                &rows.clone(),
                rename,
                move |this, i, look, window, cx| {
                    let row = &rows[i];
                    let entry = &whole.entries[row.data];
                    let about = About {
                        current: current.as_ref() == Some(&row.id),
                        faint: own && entry.file != file,
                        width,
                    };
                    this.heading_row((i, row), entry, look, about, window, cx)
                },
                window,
                cx,
            )
            .on_action(
                cx.listener(|this, _: &PromoteHeading, w, cx| this.shift_heading(false, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &DemoteHeading, w, cx| this.shift_heading(true, w, cx)),
            )
            .on_action(cx.listener(|this, _: &MoveSectionUp, w, cx| this.move_heading(true, w, cx)))
            .on_action(
                cx.listener(|this, _: &MoveSectionDown, w, cx| this.move_heading(false, w, cx)),
            );
        let target = self.headings.target.clone();
        div()
            .relative()
            .size_full()
            .capture_any_mouse_down(move |_, _, _| *target.borrow_mut() = None)
            .child(self.heading_menu(cx))
            .child(rows::scrolls(list, &self.headings.list.scroll))
            .children(nothing)
    }

    /// What the list says when it has no rows.
    fn no_headings(&self, cx: &App) -> Option<Div> {
        let state = &self.headings;
        if !state.shown.is_empty() || state.asked.is_none() {
            return None;
        }
        Some(match state.list.query(cx) {
            Some(query) => rows::nothing(format!("No heading with “{query}”"), cx),
            None if state.looking.is_some() => return None,
            None => rows::nothing("No headings in this document yet", cx),
        })
    }

    fn heading_row(
        &mut self,
        (i, row): (usize, &HeadingRow),
        entry: &Entry,
        look: Look,
        about: About,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let About { current, .. } = about;
        let id = row.id.clone();
        let target = self.headings.target.clone();
        let sign = match entry.what {
            "Figure" => Some("icons/image.svg"),
            "Table" => Some("icons/table.svg"),
            "Equation" => Some("icons/sigma.svg"),
            _ => None,
        };
        let full: SharedString = match (&entry.number, sign) {
            (Some(n), _) => format!("{n} {}", entry.title).into(),
            (None, Some(_)) => format!("{}: {}", entry.what, entry.title).into(),
            _ => entry.title.clone(),
        };
        let body = self
            .row_box(Side::Outline, i, row, &look, cx)
            .gap_1p5()
            .aria_label(full.clone())
            .aria_selected(current)
            .when(current, |d| {
                d.bg(theme.list_active)
                    .font_weight(FontWeight::MEDIUM)
                    .child(rows::here(cx))
            })
            .when(about.faint && !current, |d| {
                d.text_color(theme.muted_foreground)
            })
            .child({
                let id = id.clone();
                rows::arrow(&id.clone(), row.open, window, cx).when(row.open.is_some(), |d| {
                    // (its own press: it folds and goes nowhere; as tall as the row to hit)
                    d.h_full().items_center().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            window.focus(&this.headings.list.focus, cx);
                            let shown = &this.headings.shown;
                            if let Some(i) = shown.iter().position(|r| r.id == id) {
                                this.toggle_heading(i, cx);
                            }
                            cx.stop_propagation();
                        }),
                    )
                })
            });
        if let Some(r) = self.headings.rename.as_ref().filter(|r| r.id == id) {
            let field = rows::field(&r.field, r.error.clone(), "Title", cx);
            return body
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        // Escape cancels before the field's own bindings see it
                        .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                            if ev.keystroke.key == "escape" {
                                this.cancel_retitle(window, cx);
                                cx.stop_propagation();
                            }
                        }))
                        .child(field),
                )
                .into_any_element();
        }
        let extra = if sign.is_some() { 24.0 } else { 6.0 };
        let shown = if sign.is_some() { &entry.title } else { &full };
        let room = rows::room(about.width, row.depth) - extra;
        let cut = rows::cut(shown, &[], room, current, window);
        // what does not show, or shows as a sign only
        let tip = match cut.is_some() || sign.is_some() {
            true => full,
            false => "".into(),
        };
        let heading = entry.kind.is_some();
        let whole = self.headings.whole.clone();
        let body = body
            .children(sign.map(|path| {
                Icon::default()
                    .path(path)
                    .size(px(12.0))
                    .flex_none()
                    .text_color(theme.muted_foreground)
            }))
            .children(entry.number.clone().map(|n| {
                div()
                    .flex_none()
                    .text_color(theme.muted_foreground)
                    .child(n)
            }))
            .child(div().flex_1().min_w_0().truncate().child(row.name.clone()))
            .when(heading, |d| {
                let (id, to) = (id.clone(), id.clone());
                d.on_drag(Section(id, entry.title.clone()), |drag, pointer, _, cx| {
                    let label = drag.1.to_string();
                    cx.new(|_| authoring::DragLabel::beside(label, pointer))
                })
                .drag_over::<Section>(move |s, drag, _, cx| {
                    // a line where it would go; none where it cannot
                    let at = |id: &SharedString| whole.entries.iter().position(|e| e.id == *id);
                    let color = cx.theme().ring;
                    match (at(&drag.0), at(&to)) {
                        (Some(a), Some(b)) if headings::way(&whole.entries, a, b).is_ok() => {
                            let s = s.rounded(px(0.0)).border_color(color);
                            if a < b {
                                s.border_b_2()
                            } else {
                                s.border_t_2()
                            }
                        }
                        _ => s,
                    }
                })
            })
            .on_drop(cx.listener({
                let id = id.clone();
                move |this, drag: &Section, window, cx| {
                    let (a, b) = (this.headings.find(&drag.0), this.headings.find(&id));
                    if let (Some(a), Some(b)) = (a, b) {
                        this.move_section(a, b, window, cx)
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener({
                    let id = id.clone();
                    move |this, _, _, cx| {
                        this.go_to_heading(i, cx);
                        *target.borrow_mut() = Some(id.clone());
                    }
                }),
            )
            .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                this.go_to_heading(i, cx);
                this.open_heading_row(i, ev.click_count() > 1, window, cx)
            }));
        rows::tipped(id, tip, body)
    }

    fn heading_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (weak, target) = (cx.entity().downgrade(), self.headings.target.clone());
        crate::ui::controls::context_menu("outline-menu", move |_, cx| {
            let entry = target.borrow().clone().and_then(|id| {
                let this = weak.upgrade()?;
                let state = &this.read(cx).headings;
                Some(state.whole.entries[state.find(&id)?].clone())
            });
            let Some(entry) = entry else {
                return vec![];
            };
            type Act = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);
            // (the row that was clicked has the keys, so each acts on that one)
            let item = |label: &'static str, act: Act| {
                let weak = weak.clone();
                MenuItem::new(label)
                    .label(label)
                    .on_select(move |window, cx| {
                        let weak = weak.clone();
                        // once the menu has closed: that gives the keys back to the list
                        window.defer(cx, move |window, cx| {
                            let _ = weak.update(cx, |this, cx| act(this, window, cx));
                        });
                    })
            };
            fn on(
                this: &mut Workspace,
                window: &mut Window,
                cx: &mut Context<Workspace>,
                act: fn(&mut Doc, usize, &mut Window, &mut Context<Doc>),
            ) {
                if let Some(i) = this.headings.at() {
                    this.on_heading(i, window, cx, act)
                }
            }
            let title = entry.title.to_string();
            let copy = MenuItem::new("Copy Title")
                .label("Copy Title")
                .on_select(move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(title.clone()))
                });
            let source = item("Show in Source", |this, w, cx| {
                on(this, w, cx, |d, at, w, cx| match d.box_ready(at) {
                    true => d.source_at(at, w, cx),
                    false => {
                        d.set_source_mode(true, w, cx);
                        d.visit_offset(at, w, cx)
                    }
                })
            });
            if entry.kind.is_none() {
                let go = match entry.what {
                    "Table" => "Go to Table",
                    "Equation" => "Go to Equation",
                    _ => "Go to Picture",
                };
                let go = item(go, |this, w, cx| {
                    on(this, w, cx, |d, at, _, cx| d.show_at(at, cx))
                });
                return vec![
                    go.into(),
                    source.into(),
                    MenuSeparator::new().into(),
                    copy.into(),
                ];
            }
            vec![
                item("Go to Section", |this, w, cx| {
                    on(this, w, cx, |d, at, _, cx| d.show_at(at, cx))
                })
                .into(),
                item("Edit Heading", |this, w, cx| {
                    on(this, w, cx, |d, at, w, cx| match d.box_ready(at) {
                        true => d.edit_at(at, w, cx),
                        false => d.visit_offset(at, w, cx),
                    })
                })
                .into(),
                source.into(),
                MenuSeparator::new().into(),
                item("Rename", |this, w, cx| {
                    if let Some(id) = this.headings.list.cursor.clone() {
                        this.start_retitle(id, w, cx)
                    }
                })
                .into(),
                item("Promote", |this, w, cx| this.shift_heading(false, w, cx)).into(),
                item("Demote", |this, w, cx| this.shift_heading(true, w, cx)).into(),
                item("Move Up", |this, w, cx| this.move_heading(true, w, cx)).into(),
                item("Move Down", |this, w, cx| this.move_heading(false, w, cx)).into(),
                MenuSeparator::new().into(),
                copy.into(),
            ]
        })
    }
}

/// What a heading's row has to know besides the heading.
struct About {
    /// It is the section being read, or that is folded away in it.
    current: bool,
    /// It is in another file than the open one.
    faint: bool,
    width: f32,
}

// it finds rows by `debug_selector`, which gpui records in debug builds only
#[cfg(all(test, debug_assertions))]
mod tests {
    use super::super::Workspace;
    use super::super::rows::{ROW, Side};
    use super::super::search::tests::{project, untouched};
    use super::headings;
    use crate::ui::keymap::platform_key;
    use gpui_kit::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};
    use std::path::PathBuf;
    use std::time::Duration;

    const MAIN: &str = "\\documentclass{report}\n\\begin{document}\n\\include{one}\n\\include{two}\n\\end{document}\n";
    const ONE: &str = "\\chapter{One}\n% \\section{old}\n\\section{Rods}\\label{s}\n\\subsection{Thin}\n\\section{Plates}\n\\begin{figure}\\caption{A plate}\\end{figure}\n";
    const TWO: &str = "\\chapter{Two}\nText.\n";

    fn press(keys: &str, cx: &mut VisualTestContext) {
        cx.simulate_keystrokes(keys);
        settle(cx);
    }

    fn settle(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(150));
        cx.run_until_parked();
    }

    /// A thesis of two chapters with the first open and the keys on the outline.
    fn thesis<'a>(
        name: &str,
        cx: &'a mut TestAppContext,
    ) -> (PathBuf, Entity<Workspace>, &'a mut VisualTestContext) {
        let files = [("main.tex", MAIN), ("one.tex", ONE), ("two.tex", TWO)];
        let dir = project(name, &files.map(|(f, t)| (f, t.as_bytes())));
        let _ = std::fs::remove_file(headings::kept_file(&dir));
        let (ws, cx) = untouched(&dir, Some("one.tex"), cx);
        ws.update_in(cx, |ws, window, cx| {
            window.activate_window();
            ws.headings.list.focus.focus(window, cx);
        });
        settle(cx);
        (dir, ws, cx)
    }

    fn rows(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
        cx.read(|cx| {
            let state = &ws.read(cx).headings;
            let row = |r: &super::HeadingRow| {
                let number = state.whole.entries[r.data].number.clone();
                format!("{} {}", number.unwrap_or_default(), r.name)
            };
            state.shown.iter().map(row).collect()
        })
    }

    fn cursor(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
        let id = cx.read(|cx| ws.read(cx).headings.list.cursor.clone());
        id.unwrap_or_default().to_string()
    }

    fn text(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (String, String) {
        cx.read(|cx| {
            let doc = ws.read(cx).doc().unwrap().read(cx);
            (doc.path.clone(), doc.source.clone())
        })
    }

    #[gpui_kit::test]
    fn the_keys_go_through_the_whole_document(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("outline-keys", cx);
        let all = ["1 One", "1.1 Rods", "1.1.1 Thin", "1.2 Plates", "2 Two"];
        assert_eq!(rows(&ws, cx), all);
        press("home right", cx);
        assert_eq!(cursor(&ws, cx), "one.tex#Rods");
        press("left", cx);
        assert_eq!(
            rows(&ws, cx),
            ["1 One", "1.1 Rods", "1.2 Plates", "2 Two"],
            "folded"
        );
        press("end", cx);
        assert_eq!(cursor(&ws, cx), "two.tex#Two");
        // a click's work by the keys: the other file, and the keys stay
        press("space", cx);
        assert_eq!(text(&ws, cx).0, "two.tex");
        assert_eq!(rows(&ws, cx).len(), 4, "the same outline from there");
        press("up", cx);
        assert_eq!(cursor(&ws, cx), "one.tex#Plates");
        press("enter", cx);
        assert_eq!(text(&ws, cx).0, "one.tex");
        press("up", cx);
        assert_eq!(
            cursor(&ws, cx),
            "one.tex#Plates",
            "the file has the keys now"
        );
        // the fold is there when the project opens again
        let kept = std::fs::read_to_string(headings::kept_file(&dir)).unwrap();
        assert!(kept.contains("one.tex#Rods"), "{kept}");
        let (again, cx) = untouched(&dir, Some("main.tex"), cx);
        settle(cx);
        assert_eq!(
            rows(&again, cx),
            ["1 One", "1.1 Rods", "1.2 Plates", "2 Two"]
        );
        // all at once, and back
        again.update(cx, |ws, cx| ws.fold_headings(cx));
        assert_eq!(rows(&again, cx), ["1 One", "2 Two"]);
        again.update(cx, |ws, cx| ws.fold_headings(cx));
        assert_eq!(rows(&again, cx).len(), 5);
        again.update(cx, |ws, cx| ws.toggle_floats(cx));
        assert_eq!(rows(&again, cx)[4], " A plate");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Promote, demote and move from the keys: one step back in the file each, and nothing but
    /// the commands is another.
    #[gpui_kit::test]
    fn headings_change_level_and_place_in_one_step(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("outline-edit", cx);
        let undo = |cx: &mut VisualTestContext| {
            ws.update_in(cx, |ws, w, cx| {
                let doc = ws.doc().unwrap().clone();
                doc.update(cx, |d, cx| d.undo(w, cx));
            });
            settle(cx);
        };
        press("r o d s", cx);
        press("alt-shift-right", cx);
        let down = ONE
            .replace("\\section{Rods}", "\\subsection{Rods}")
            .replace("\\subsection{Thin}", "\\subsubsection{Thin}");
        assert_eq!(text(&ws, cx).1, down);
        assert_eq!(cursor(&ws, cx), "one.tex#Rods", "the keys stay on it");
        press("alt-shift-left", cx);
        assert_eq!(text(&ws, cx).1, ONE);
        undo(cx);
        assert_eq!(text(&ws, cx).1, down, "one step");
        undo(cx);
        press("alt-shift-down", cx);
        let (rods, plates) = (
            ONE.find("\\section{Rods}").unwrap(),
            ONE.find("\\section{Plates}").unwrap(),
        );
        let moved = [&ONE[..rods], &ONE[plates..], &ONE[rods..plates]].concat();
        assert_eq!(text(&ws, cx).1, moved);
        undo(cx);
        assert_eq!(text(&ws, cx).1, ONE);
        // a chapter with a file of its own: its command moves, in the main file
        press("home alt-shift-down", cx);
        let (file, main) = text(&ws, cx);
        assert_eq!(file, "main.tex");
        assert_eq!(
            main,
            MAIN.replace(
                "\\include{one}\n\\include{two}",
                "\\include{two}\n\\include{one}"
            )
        );
        assert_eq!(rows(&ws, cx)[..2], ["1 Two", "2 One"]);
        undo(cx);
        assert_eq!(text(&ws, cx).1, MAIN);
        // a chapter is the highest there is
        press("alt-shift-left", cx);
        assert_eq!(text(&ws, cx), ("one.tex".into(), ONE.into()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui_kit::test]
    fn a_title_is_typed_in_its_row(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("outline-rename", cx);
        let type_title = |title: &str, end: &str, cx: &mut VisualTestContext| {
            press("f2", cx);
            ws.update(cx, |ws, cx| {
                let field = ws.headings.rename.as_ref().unwrap().field.clone();
                field.update(cx, |f, cx| f.set_text(title, cx));
            });
            press(end, cx);
        };
        let error = |cx: &mut VisualTestContext| {
            cx.read(|cx| {
                ws.read(cx)
                    .headings
                    .rename
                    .as_ref()
                    .and_then(|r| r.error.clone())
            })
        };
        // folded: so it stays by its new name
        press("r o d s left", cx);
        type_title("Rods & bars", "enter", cx);
        assert_eq!(text(&ws, cx).1, ONE.replace("{Rods}", "{Rods \\& bars}"));
        assert_eq!(cursor(&ws, cx), "one.tex#Rods & bars");
        assert_eq!(rows(&ws, cx).len(), 4);
        // one that cannot be: why, and Tab goes on
        type_title("a}", "enter", cx);
        assert!(error(cx).unwrap().contains("braces"));
        press("tab", cx);
        assert!(error(cx).is_some());
        press("escape", cx);
        assert!(cx.read(|cx| ws.read(cx).headings.rename.is_none()));
        type_title("Rods", "tab", cx);
        assert_eq!(text(&ws, cx).1, ONE);
        let focus = cx.read(|cx| ws.read(cx).headings.list.focus.clone());
        assert!(cx.update(|window, _| focus.is_focused(window)));
        // the field's own keys
        press("f2 end alt-shift-left x escape", cx);
        assert_eq!(text(&ws, cx).1, ONE);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What a row of the right-click menu opens keeps the keys after the menu has closed, for a
    /// heading of a file that is not open too.
    #[gpui_kit::test]
    fn the_menu_gives_the_keys_on(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("outline-menu-keys", cx);
        cx.update(|_, cx| cx.set_reduce_motion(false));
        for (row, downs, file) in [(1, 1, "one.tex"), (4, 1, "two.tex"), (1, 3, "two.tex")] {
            let name: &'static str = Box::leak(format!("heading-{row}").into_boxed_str());
            let at = cx.debug_bounds(name).unwrap().center();
            cx.simulate_mouse_move(at, None, Modifiers::default());
            cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
            for _ in 0..3 {
                settle(cx);
                cx.update(|window, cx| {
                    window.simulate_next_frame(cx);
                    window.draw(cx).clear(cx);
                });
            }
            press("home", cx);
            (0..downs).for_each(|_| press("down", cx));
            press("enter", cx);
            for _ in 0..3 {
                cx.executor().advance_clock(Duration::from_secs(1));
                settle(cx);
                cx.update(|window, cx| {
                    window.simulate_next_frame(cx);
                    window.draw(cx).clear(cx);
                });
            }
            assert_eq!(text(&ws, cx).0, file);
            // Edit Heading: the text of the heading; Rename: its field
            let part = cx.update(|window, cx| {
                let field = ws
                    .read(cx)
                    .headings
                    .rename
                    .as_ref()
                    .map(|r| r.field.clone());
                match field {
                    Some(field) => format!("field {}", field.read(cx).is_focused(window)),
                    None => crate::ui::tab::region_of(window).unwrap().to_string(),
                }
            });
            assert_eq!(part, if downs == 1 { "pages" } else { "field true" });
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui_kit::test]
    fn the_filter_finds_a_heading(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("outline-filter", cx);
        press("r o d s left", cx);
        press(&platform_key("cmd-f"), cx);
        assert!(cx.debug_bounds("outline-filter").is_some());
        press("t h i n", cx);
        assert_eq!(rows(&ws, cx), ["1 One", "1.1 Rods", "1.1.1 Thin"]);
        assert_eq!(cursor(&ws, cx), "one.tex#Thin", "folded away or not");
        press("escape", cx);
        assert_eq!(rows(&ws, cx).len(), 5, "unfolded to what was found");
        press(&platform_key("cmd-f"), cx);
        press("t w o enter", cx);
        assert_eq!(text(&ws, cx).0, "two.tex");
        ws.update_in(cx, |ws, w, cx| ws.open_filter(Side::Outline, w, cx));
        press("z z", cx);
        assert!(rows(&ws, cx).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Dragged by the pointer to one of its level; elsewhere nothing moves.
    #[gpui_kit::test]
    fn a_drag_moves_a_section(cx: &mut TestAppContext) {
        let (dir, ws, cx) = thesis("outline-drag", cx);
        let list = cx.debug_bounds("outline").unwrap();
        let row = |row: usize| list.origin + point(px(80.0), px((row as f32 + 0.5) * ROW));
        let none = Modifiers::default();
        let drag = |from: usize, to: usize, cx: &mut VisualTestContext| {
            cx.simulate_mouse_move(row(from), None, none);
            cx.simulate_mouse_down(row(from), MouseButton::Left, none);
            for at in [from + 1, to] {
                cx.simulate_mouse_move(row(at), MouseButton::Left, none);
                cx.run_until_parked();
            }
            cx.simulate_mouse_up(row(to), MouseButton::Left, none);
            settle(cx);
        };
        drag(1, 2, cx);
        assert_eq!(text(&ws, cx).1, ONE, "not into its own subsection");
        drag(3, 1, cx);
        assert_eq!(
            rows(&ws, cx),
            ["1 One", "1.1 Plates", "1.2 Rods", "1.2.1 Thin", "2 Two"]
        );
        // the arrow folds and goes nowhere
        cx.simulate_click(list.origin + point(px(14.0), px(ROW * 0.5)), none);
        settle(cx);
        assert_eq!(rows(&ws, cx), ["1 One", "2 Two"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
