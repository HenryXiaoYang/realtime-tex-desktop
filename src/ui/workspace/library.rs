// Blocks of TeX saved by name to use in any project, with the packages they need; and cells copied from
// a spreadsheet pasted as a table.
use super::{
    insert_tab::{MatchMode, field_label},
    navigate::row,
    *,
};
use crate::ui::controls::text_area;
use crate::ui::tab;
use std::{fs, io};

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Block {
    name: String,
    tex: String,
    packages: Vec<String>,
}
fn library_path() -> PathBuf {
    crate::engine::app_dir().join("blocks.json")
}
fn read(path: &Path) -> io::Result<Vec<Block>> {
    match fs::read(path) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e),
    }
}
/// The user's saved blocks: name, source and packages. (A library that cannot be read is told of
/// where it is opened.)
pub(in crate::ui) fn saved_blocks() -> Vec<(String, String, Vec<String>)> {
    let blocks = read(&library_path()).unwrap_or_default();
    let parts = |b: Block| (b.name, b.tex, b.packages);
    blocks.into_iter().map(parts).collect()
}
fn save(path: &Path, block: Block) -> io::Result<()> {
    let mut blocks = read(path)?;
    if blocks.iter().any(|b| b.name == block.name) {
        return Err(io::Error::other("That name is already in use"));
    }
    blocks.push(block);
    blocks.sort_by_key(|b| b.name.to_lowercase());
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(&blocks)?)?;
    fs::rename(tmp, path)
}

impl Workspace {
    pub(super) fn save_content(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let selected = self
            .doc()
            .map(|d| d.read(cx).selected_tex(cx))
            .unwrap_or_default();
        let name = cx.new(|cx| TextField::new(w, cx).placeholder("Block name"));
        let tex = cx.new(|cx| TextField::new(w, cx).multiline(true).with_text(selected));
        let packages = cx.new(|cx| {
            TextField::new(w, cx).placeholder("Packages, separated by commas (optional)")
        });
        let error = Rc::new(std::cell::RefCell::new(String::new()));
        w.open_dialog(cx, move |dialog, _, cx| {
            let (name, tex, packages, error) =
                (name.clone(), tex.clone(), packages.clone(), error.clone());
            let message = error.borrow().clone();
            dialog
                .title("Save Content Block")
                .w(px(480.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(text_input(&name).label("Name").on_submit(tab::enter))
                        .child(field_label("LaTeX").mt_2())
                        .child(
                            div()
                                .font_family(beui::font::MONO)
                                .child(text_area(&tex, 6, "LaTeX")),
                        )
                        .child(
                            text_input(&packages)
                                .label("Packages")
                                .on_submit(tab::enter)
                                .mt_2(),
                        )
                        .when(!message.is_empty(), |d| {
                            d.child(
                                div()
                                    .px_1()
                                    .text_xs()
                                    .text_color(cx.theme().danger)
                                    .child(message),
                            )
                        }),
                )
                .action(dialog::cancel("cancel-content"))
                .action(
                    Button::new("save-content")
                        .primary()
                        .label("Save to Library")
                        .on_click(move |_, w, cx| {
                            let name = name.read(cx).text().trim().to_string();
                            let tex = tex.read(cx).text().to_string();
                            let packages: Vec<_> = packages
                                .read(cx)
                                .text()
                                .split(',')
                                .map(str::trim)
                                .filter(|p| !p.is_empty())
                                .map(str::to_owned)
                                .collect();
                            let message = if name.is_empty() || tex.trim().is_empty() {
                                "Enter a name and LaTeX content".into()
                            } else if packages.iter().any(|p| {
                                p.chars().any(|c| {
                                    !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.')
                                })
                            }) {
                                "Use plain package names".into()
                            } else if let Err(e) = save(
                                &library_path(),
                                Block {
                                    name,
                                    tex,
                                    packages,
                                },
                            ) {
                                e.to_string()
                            } else {
                                return w.close_dialog(cx);
                            };
                            *error.borrow_mut() = message;
                            w.refresh();
                        }),
                )
        });
    }

    pub(super) fn visual_ready(&mut self, cx: &mut Context<Self>) -> bool {
        if self.visual(cx) {
            return true;
        }
        self.status = "Open a TeX document in visual mode to insert content".into();
        cx.notify();
        false
    }
    pub(super) fn library(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.visual_ready(cx) {
            return;
        }
        let blocks = match read(&library_path()) {
            Ok(v) => v,
            Err(e) => {
                self.status = format!("Couldn’t read content library — {e}");
                cx.notify();
                return;
            }
        };
        let items = blocks
            .iter()
            .enumerate()
            .map(|(i, b)| {
                row(
                    "My blocks",
                    b.name.clone(),
                    b.tex
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .take(90)
                        .collect(),
                    i.to_string(),
                )
            })
            .collect();
        let pick = Self::chosen(cx, move |this, v, w, cx| {
            if let Some(b) = v.parse::<usize>().ok().and_then(|i| blocks.get(i)) {
                let packages: Vec<_> = b.packages.iter().map(String::as_str).collect();
                this.with_doc(cx, |d, cx| {
                    d.leave(w, cx);
                    d.insert_block(&b.tex, &packages, cx)
                });
                this.take_keys(w, cx);
            }
        });
        Self::show_picker(
            (
                "Content Library",
                "Use Save Content Block to add a selection",
            ),
            MatchMode::Words,
            move || items,
            pick,
            w,
            cx,
        )
    }
    pub(super) fn paste_spreadsheet(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.visual_ready(cx) {
            return;
        }
        let text = cx
            .read_from_clipboard()
            .and_then(|c| c.text())
            .unwrap_or_default();
        match crate::document::table::Grid::parse(&text) {
            Ok(grid) => self.with_doc(cx, |d, cx| d.paste_grid(grid, cx)),
            Err(e) => {
                self.status = e.into();
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Block, read, save};
    #[test]
    fn saves_tex_and_packages_without_overwriting_a_name() {
        let path = std::env::temp_dir().join(format!("rtd-library-{}.json", std::process::id()));
        let b = Block {
            name: "Diagram".into(),
            tex: r"\draw (0,0) -- (1,1);".into(),
            packages: vec!["tikz".into()],
        };
        save(&path, b.clone()).unwrap();
        assert!(save(&path, b.clone()).is_err());
        let got = read(&path).unwrap();
        assert_eq!(got[0].tex, b.tex);
        assert_eq!(got[0].packages, b.packages);
        std::fs::remove_file(path).unwrap();
    }
}
