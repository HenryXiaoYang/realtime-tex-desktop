// Insert → Cross-reference: every heading, figure, table and equation with a number, and what else
// has a label. One without a label gets it with the reference to it.
use super::*;
use crate::document::{academic::Revision, refer};

impl Workspace {
    pub(in crate::ui::workspace) fn open_reference_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.doc().cloned().filter(|_| self.visual(cx)) else {
            return;
        };
        let (files, dir) = (doc.read(cx).files(), doc.read(cx).dir());
        let (root, path) = (self.root.clone(), doc.read(cx).path.clone());
        // what the rows are, for the one that is picked
        type Read = (Vec<(PathBuf, String)>, refer::Whole, Vec<refer::Target>);
        let read: Arc<Mutex<Option<Read>>> = Arc::default();
        let items = {
            let read = read.clone();
            move || {
                let files = files.tree();
                let whole = refer::Whole::new(&files, &dir);
                let aux = super::super::academic::aux(&root, &path);
                let found = refer::targets(&whole.text, &aux);
                let rows = found.iter().enumerate().map(|(i, t)| PickItem {
                    group: match t.kind {
                        "Chapter" | "Section" => "Headings",
                        "Figure" => "Figures",
                        "Table" => "Tables",
                        "Equation" => "Equations",
                        "Item" => "Numbered items",
                        _ => "Other labels",
                    }
                    .into(),
                    title: match (t.name(), t.title.as_str()) {
                        (name, "") if name.is_empty() => t.key.clone().unwrap_or_default(),
                        (name, title) => format!("{name}   {title}").trim().to_string(),
                    }
                    .into(),
                    detail: t.key.clone().unwrap_or_default().into(),
                    also: format!("{} {}", t.kind, t.number),
                    value: i.to_string(),
                });
                let rows = rows.collect();
                *read.lock().unwrap() = Some((files, whole, found));
                rows
            }
        };
        let pick = Self::chosen(cx, move |this, row, window, cx| {
            let read = read.lock().unwrap();
            let Some((files, whole, found)) = &*read else {
                return;
            };
            let Some(target) = row.parse::<usize>().ok().and_then(|i| found.get(i)) else {
                return;
            };
            if let Some(key) = &target.key {
                let tex = target.reference(key);
                return doc.update(cx, |d, cx| d.insert_inline(&tex, &[], cx));
            }
            let key = target.new_key(&whole.text);
            let (tex, label) = (target.reference(&key), target.labelled(&key));
            let (file, at) = whole.place(label.range.start);
            let (file, before) = &files[file];
            let mut after = before.clone();
            after.insert_str(at, &label.text);
            if doc.read(cx).is_file(file) {
                return doc.update(cx, |d, cx| {
                    d.insert_labelled((before, at, &label.text), &tex, cx);
                    d.await_number(&key, &target.number, cx);
                });
            }
            // a label in another file is a step of its own there
            let root = this.root.canonicalize().unwrap_or_default();
            let Ok(path) = file.strip_prefix(root).map(crate::ui::slashed) else {
                return;
            };
            let change = Revision {
                path,
                before: before.clone(),
                after,
                count: 1,
            };
            if !this.apply_plan(std::slice::from_ref(&change), window, cx) {
                return;
            }
            doc.update(cx, |d, cx| {
                d.set_other_file(&change.path, &change.after);
                d.insert_inline(&tex, &[], cx);
                d.await_number(&key, &target.number, cx);
            });
        });
        let picker = Picker::new(
            (
                "Number, caption, heading or label",
                "Nothing with a number yet. Headings, captions and equations have one.",
            ),
            MatchMode::Words,
            items,
            pick,
            window,
            cx,
        );
        window.open_dialog(cx, move |dialog, _, cx| {
            let take = picker.clone();
            dialog
                .title("Insert Cross-reference")
                .w(px(560.0))
                .child(picker.clone())
                .action(dialog::cancel("ref-cancel"))
                .action(
                    Button::new("ref-insert")
                        .primary()
                        .label("Insert")
                        .disabled(picker.read(cx).matches(cx).is_empty())
                        .on_click(move |_, window, cx| take.update(cx, |p, cx| p.take(window, cx))),
                )
        });
    }
}
