// Export for Word: a document converted to .odt by TeX4ht, with its picture and its text, and the
// project left as it was: `cargo test --release a_document_is_exported_for_word -- --ignored
// --nocapture`.
use super::scratch;

const DOC: &str = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\section{Intro}\nHello \\textbf{bold} world.\n\n\\begin{itemize}\\item alpha\\item beta\\end{itemize}\n\\includegraphics[width=2cm]{pic.png}\n\\end{document}\n";

#[test]
#[ignore]
fn a_document_is_exported_for_word() {
    let dir = scratch("word", DOC);
    let out = dir.join("out.odt");
    let before: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    super::super::convert_to_odt(&dir.join("main.tex"), &out).unwrap();
    assert!(out.metadata().unwrap().len() > 1000);
    // the .odt is a zip whose text has the words and a picture
    let list = std::process::Command::new("unzip")
        .arg("-l")
        .arg(&out)
        .output()
        .unwrap();
    let list = String::from_utf8_lossy(&list.stdout);
    assert!(
        list.contains("content.xml") && list.contains("Pictures"),
        "{list}"
    );
    let xml = std::process::Command::new("unzip")
        .args(["-p"])
        .arg(&out)
        .arg("content.xml")
        .output()
        .unwrap();
    let xml = String::from_utf8_lossy(&xml.stdout);
    assert!(
        xml.contains("Hello") && xml.contains("alpha"),
        "text missing"
    );
    // no working files were left in the project (only the .odt we asked for was added)
    let mut after: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    after.retain(|n| n != "out.odt");
    let mut before = before;
    before.sort();
    after.sort();
    assert_eq!(before, after);
    // a document that does not exist says so
    let bad = super::super::convert_to_odt(&dir.join("none.tex"), &dir.join("x.odt"));
    assert!(bad.is_err());
}
