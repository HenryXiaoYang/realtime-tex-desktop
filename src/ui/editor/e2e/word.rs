// Export for Word: a document converted to .odt by TeX4ht, with its picture and its text, and the
// project left as it was: `cargo test --release a_document_is_exported_for_word -- --ignored
// --nocapture`.
// The tests export as the app does, with the real TeX tools.
use super::super::word::export as to_odt;
use super::scratch;
use std::path::Path;

/// The text of an .odt.
fn content(out: &Path) -> String {
    let xml = std::process::Command::new("unzip")
        .arg("-p")
        .arg(out)
        .arg("content.xml")
        .output()
        .unwrap();
    String::from_utf8_lossy(&xml.stdout).to_string()
}

/// A LuaLaTeX document with a space in its name is exported; one with an error says make4ht's own,
/// and an earlier .odt in the project is not taken for it.
#[test]
#[ignore]
fn a_lualatex_document_with_a_space_in_its_name_is_exported_for_word() {
    let tex = "% !TEX program = lualatex\n\\documentclass{article}\n\\usepackage{fontspec}\n\\begin{document}\nHello naïve world.\n\\end{document}\n";
    let dir = scratch("word-space", tex);
    std::fs::rename(dir.join("main.tex"), dir.join("my paper.tex")).unwrap();
    let out = dir.join("out.odt");
    to_odt(&dir, "my paper.tex", &[], &out).unwrap();
    assert!(content(&out).contains("naïve"));
    std::fs::write(
        dir.join("bad.tex"),
        "\\documentclass{article}\n\\begin{document}\nx \\nosuch\n\\end{document}\n",
    )
    .unwrap();
    std::fs::copy(&out, dir.join("bad.odt")).unwrap();
    let e = to_odt(&dir, "bad.tex", &[], &dir.join("b.odt")).unwrap_err();
    assert_eq!(e, "bad.tex, line 3: Undefined control sequence.");
    assert!(!dir.join("b.odt").exists());
}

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
    to_odt(&dir, "main.tex", &[], &out).unwrap();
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
    let xml = content(&out);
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
    let bad = to_odt(&dir, "none.tex", &[], &dir.join("x.odt"));
    assert!(bad.is_err());
}

/// The text open in the editor, saved or not, is what is exported; the file on disk is left alone.
#[test]
#[ignore]
fn the_text_open_here_is_what_is_exported() {
    let dir = scratch(
        "word-open",
        "\\documentclass{article}\n\\begin{document}\n\\input{ch}\n\\end{document}\n",
    );
    std::fs::write(dir.join("ch.tex"), "Words on disk.\n").unwrap();
    let out = dir.join("out.odt");
    let open = ("ch.tex".to_string(), "Words typed here.\n".to_string());
    to_odt(&dir, "main.tex", &[open], &out).unwrap();
    let xml = content(&out);
    assert!(
        xml.contains("typed here") && !xml.contains("on disk"),
        "{xml}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("ch.tex")).unwrap(),
        "Words on disk.\n"
    );
}

/// Nothing a document asks for is run, and no file is written but the conversion's: each of these
/// leaves a mark when make4ht is run on its own (asserted, for those that do here), and none does
/// in an export: `cargo test --release an_export_runs_nothing -- --ignored --nocapture`.
#[test]
#[ignore]
fn an_export_runs_nothing_a_document_asks_for() {
    let mark = std::env::temp_dir().join(format!("rtd-word-mark-{}", std::process::id()));
    let m = mark.display();
    let body = |b: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\nHi\n\\ifdefined\\Needs {b}\\fi\n\\end{{document}}\n"
        )
    };
    let lua = |f: &str, text: &str| {
        format!(
            "\\documentclass{{article}}\n\\directlua{{local f=io.open('{f}','w') f:write('{text}') f:close()}}\n\\begin{{document}}\nHi\n\\end{{document}}\n"
        )
    };
    let cases = [
        (body(&format!("\\Needs{{\"touch {m}\"}}")), true),
        (
            body(&format!(
                "\\HCode{{<draw:image xlink:href=\"x;touch {m};.png\" />}}"
            )),
            true,
        ),
        (
            body(&format!(
                "\\special{{t4ht>{m}}}\\special{{t4ht=x}}\\special{{t4ht<{m}}}"
            )),
            true,
        ),
        (body(&format!("\\special{{t4ht*!touch {m}}}")), false),
        (
            body(&format!(
                "\\special{{t4ht+@File: x\\string\";touch {m};\\string\".4og}}"
            )),
            false,
        ),
        // a drawing's name, which goes into the command that draws it
        (
            body(&format!(
                "\\special{{t4ht+@--- needs --- main.idv[1] ==> x\\string\";touch {m};\\string\".svg ---}}"
            )),
            false,
        ),
        (lua("main.mk4", &format!("os.execute[[touch {m}]]")), false),
        (
            lua("luaxml-cssquery.lua", &format!("os.execute[[touch {m}]]")),
            false,
        ),
        (lua("tex4ht.env", "S*"), false),
    ];
    for (i, (tex, alone)) in cases.iter().enumerate() {
        let dir = scratch(&format!("word-runs-{i}"), tex);
        let _ = std::fs::remove_file(&mark);
        let own = dir.join("own");
        std::fs::create_dir(&own).unwrap();
        std::fs::write(own.join("main.tex"), tex).unwrap();
        if *alone {
            std::process::Command::new("make4ht")
                .args(["-l", "-f", "odt", "main.tex"])
                .current_dir(&own)
                .env("PATH", crate::engine::tex_path())
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            assert!(mark.exists(), "{i} does nothing to be kept from");
            std::fs::remove_file(&mark).unwrap();
        }
        std::fs::remove_dir_all(&own).unwrap();
        let done = to_odt(&dir, "main.tex", &[], &dir.join("out.odt"));
        assert!(!mark.exists(), "{i}: {done:?}");
        eprintln!("{i}: {done:?}");
    }
}

/// What an ordinary document has is in the .odt: letters LuaLaTeX reads, bold text, a drawing, a
/// picture with its size, a formula.
#[test]
#[ignore]
fn an_ordinary_document_is_exported_whole() {
    let tex = "\\documentclass{article}\n\\usepackage{graphicx,tikz}\n\\begin{document}\nIf α ≥ β then \\textbf{bold} $x^2$.\n\n\\begin{tikzpicture}\\draw (0,0)--(1,1);\\end{tikzpicture}\n\n\\includegraphics{pic.png}\n\\end{document}\n";
    let dir = scratch("word-plain", tex);
    let out = dir.join("out.odt");
    to_odt(&dir, "main.tex", &[], &out).unwrap();
    let xml = content(&out);
    assert!(xml.contains("α ≥ β") && xml.contains("bold"), "{xml}");
    let list = std::process::Command::new("unzip")
        .arg("-l")
        .arg(&out)
        .output()
        .unwrap();
    let list = String::from_utf8_lossy(&list.stdout);
    for part in [
        "Pictures/main0x.svg",
        "Pictures/pic.png",
        "main-m1/content.xml",
    ] {
        assert!(
            list.contains(part) || part.contains("-m1") && list.contains("main-m"),
            "{part}: {list}"
        );
    }
}
