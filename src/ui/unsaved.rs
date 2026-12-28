// Closing a tab or a window, or quitting, with edits not saved: Save, Don't Save or Cancel. With
// Auto-save on nothing is asked: the edits are saved, as they would have been a moment later.
use crate::ui::dialog;
use crate::ui::settings::AppSettings;
use gpui_kit::*;
use std::future::Future;

/// What the user answered.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Answer {
    Save,
    DontSave,
    Cancel,
}

/// The buttons, in the order their answers come back.
const BUTTONS: [&str; 3] = ["Save", "Don’t Save", "Cancel"];

/// Whether closing saves without asking (Auto-save is on).
pub fn silent(cx: &App) -> bool {
    AppSettings::get(cx).autosave
}

/// The question about `files` (their paths in the project), asked over `window`; Cancel when
/// the question goes away unanswered, or while another one waits there.
pub fn ask(
    files: &[String],
    window: &mut Window,
    cx: &mut App,
) -> impl Future<Output = Answer> + 'static + use<> {
    let (message, detail) = question(files);
    let answer = (!dialog::asking(window, cx))
        .then(|| dialog::prompt(&message, Some(&detail), &BUTTONS, window, cx));
    async move {
        let pressed = match answer {
            Some(answer) => answer.await,
            None => None,
        };
        match pressed {
            Some(0) => Answer::Save,
            Some(1) => Answer::DontSave,
            _ => Answer::Cancel,
        }
    }
}

/// The question and what it says under it: the file by name, or how many and which.
pub fn question(files: &[String]) -> (String, String) {
    let lost = "If you don’t save, your changes are lost.";
    match files {
        [one] => (format!("Save your changes to “{one}”?"), lost.into()),
        _ => {
            let names = match files {
                [rest @ .., last] if files.len() <= 4 => {
                    format!("{} and {last}", rest.join(", "))
                }
                _ => format!("{}, and {} more", files[..3].join(", "), files.len() - 3),
            };
            (
                format!("Save your changes to {} files?", files.len()),
                format!("{names}. {lost}"),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::question;

    fn files(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_question_names_the_files() {
        let (q, d) = question(&files(&["main.tex"]));
        assert_eq!(q, "Save your changes to “main.tex”?");
        assert_eq!(d, "If you don’t save, your changes are lost.");
        let (q, d) = question(&files(&["main.tex", "refs.bib"]));
        assert_eq!(q, "Save your changes to 2 files?");
        assert!(d.starts_with("main.tex and refs.bib. If"));
        let (_, d) = question(&files(&["a", "b", "c", "d"]));
        assert!(d.starts_with("a, b, c and d. "));
        let (q, d) = question(&files(&["a", "b", "c", "d", "e", "f"]));
        assert_eq!(q, "Save your changes to 6 files?");
        assert!(d.starts_with("a, b, c, and 3 more. "));
    }
}
