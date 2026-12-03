// Export for Word: a document converted to .odt by TeX4ht, with its picture and its text, and the
// project left as it was: `cargo test --release a_document_is_exported_for_word -- --ignored
// --nocapture`.
// The tests export as the app does, with the real TeX tools.
use super::super::word::{convert, export as to_odt};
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

/// What the document writes while LaTeX runs is not what the tools after it read: the text is the
/// one a document that writes nothing has, with macOS's sandbox and without.
#[test]
#[ignore]
fn what_the_document_writes_is_not_read_by_the_tools() {
    let doc = |pre: &str| {
        format!(
            "\\documentclass{{article}}\n{pre}\\begin{{document}}\nPlain \\textbf{{bold}} \\emph{{words}} and $x^2$.\n\\begin{{verbatim}}\na\n\\end{{verbatim}}\n\\end{{document}}\n"
        )
    };
    let odt = |main: &str, tex: &str, sandboxed: bool| {
        let dir = scratch("word-writes", tex);
        std::fs::rename(dir.join("main.tex"), dir.join(main)).unwrap();
        let out = dir.join("out.odt");
        let limit = std::time::Duration::from_secs(120);
        convert("texlua".as_ref(), limit, &dir, main, &[], &out, sandboxed)
            .unwrap_or_else(|e| panic!("{tex}: {e}"));
        content(&out).replace(main.trim_end_matches(".tex"), "")
    };
    let tries: &[bool] = if cfg!(target_os = "macos") {
        &[true, false]
    } else {
        &[false]
    };
    for &sandboxed in tries {
        for main in ["main.tex", "oo.tex"] {
            let plain = odt(main, &doc(""), sandboxed);
            assert!(plain.contains("font-weight"), "the fonts' styles: {plain}");
            for name in [
                "oo-text.4xt",
                "OO-TEXT.4XT",
                "Oo-Math.4xt",
                "xtpipes.dtd",
                "XTPIPES-MAP.DTD",
                "tex4ht.env",
                "TEX4HT.ENV",
                "Xtpipes.class",
            ] {
                let pre = format!(
                    "\\directlua{{local f=io.open('{name}','w') f:write('<xtpipes></xtpipes>') f:close()}}\n"
                );
                let got = odt(main, &doc(&pre), sandboxed);
                // (the lines it comes from are named in comments)
                let words = |s: &str| {
                    let mut rest = s;
                    let mut out = String::new();
                    while let Some((before, after)) = rest.split_once("<!--") {
                        out.push_str(before);
                        rest = after.split_once("-->").map_or("", |a| a.1);
                    }
                    out + rest
                };
                assert_eq!(words(&got), words(&plain), "{name} {main} {sandboxed}");
            }
        }
    }
}

/// A picture in a folder of the project, or above the document's, is in the .odt.
#[test]
#[ignore]
fn pictures_in_folders_are_exported() {
    let tex = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\includegraphics{figs/one.png} \\includegraphics{../two.png}\n\\end{document}\n";
    let dir = scratch("word-figs", tex);
    std::fs::create_dir_all(dir.join("paper/figs")).unwrap();
    std::fs::rename(dir.join("main.tex"), dir.join("paper/main.tex")).unwrap();
    std::fs::copy(dir.join("pic.png"), dir.join("paper/figs/one.png")).unwrap();
    std::fs::copy(dir.join("pic.png"), dir.join("two.png")).unwrap();
    let out = dir.join("out.odt");
    to_odt(&dir, "paper/main.tex", &[], &out).unwrap();
    let list = std::process::Command::new("unzip")
        .arg("-l")
        .arg(&out)
        .output()
        .unwrap();
    let list = String::from_utf8_lossy(&list.stdout);
    for name in ["Pictures/one.png", "Pictures/two.png"] {
        assert!(list.contains(name), "{list}");
    }
}

/// Pictures have the size the document gives them or their own; two of one name are two; a PDF's
/// page is a picture; and a font's measures kept in the project are found.
#[test]
#[ignore]
fn pictures_are_shown_as_the_document_has_them() {
    let tex = "\\documentclass{article}\n\\usepackage{graphicx}\n\\font\\own=ownfont at 10pt\n\\begin{document}\n{\\own A}\\includegraphics{one/a.png} \\includegraphics[width=2cm]{two/a.png} \\includegraphics{one/a.png} \\includegraphics[width=3cm]{page.pdf} \\includegraphics{a-2.png} \\includegraphics[page = 2,width=1cm]{page.pdf}\n\\end{document}\n";
    let dir = scratch("word-sizes", tex);
    for (folder, colour) in [("one", 10u8), ("two", 200)] {
        std::fs::create_dir(dir.join(folder)).unwrap();
        image::RgbaImage::from_pixel(60, 30, image::Rgba([colour, 0, 0, 255]))
            .save(dir.join(folder).join("a.png"))
            .unwrap();
    }
    std::fs::copy(dir.join("two/a.png"), dir.join("a-2.png")).unwrap();
    let kpse = |name: &str| crate::engine::kpsewhich(name).unwrap_or_else(|| panic!("{name}"));
    std::fs::copy(kpse("cmr10.tfm"), dir.join("ownfont.tfm")).unwrap();
    std::fs::copy(kpse("example-image-a4-numbered.pdf"), dir.join("page.pdf")).unwrap();
    let out = dir.join("out.odt");
    to_odt(&dir, "main.tex", &[], &out).unwrap();
    let xml = content(&out);
    let frames: Vec<&str> = xml.split("<draw:frame").skip(1).collect();
    let shows = |i: usize, picture: &str, width: &str| {
        let frame = &frames[i][..frames[i].find("</draw:frame>").unwrap()];
        assert!(
            frame.contains(&format!("'Pictures/{picture}'"))
                && frame.contains(&format!("svg:width='{width}")),
            "{i}: {frame}"
        );
    };
    shows(0, "a.png", "60.2");
    shows(1, "a-2.png", "56.9");
    shows(2, "a.png", "60.2");
    shows(3, "page-.png", "85.3");
    shows(4, "a-2-2.png", "60.2");
    shows(5, "page-2.png", "28.4");
    let picture = |name: &str| {
        std::process::Command::new("unzip")
            .arg("-p")
            .arg(&out)
            .arg(name)
            .output()
            .unwrap()
            .stdout
    };
    assert_eq!(
        picture("Pictures/a.png"),
        std::fs::read(dir.join("one/a.png")).unwrap()
    );
    assert_eq!(
        picture("Pictures/a-2.png"),
        std::fs::read(dir.join("two/a.png")).unwrap()
    );
    assert!(picture("Pictures/page-.png").len() > 500);
    let manifest = String::from_utf8(picture("META-INF/manifest.xml")).unwrap();
    assert!(manifest.contains("Pictures/a-2.png"), "{manifest}");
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
