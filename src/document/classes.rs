// What the app knows of the classes papers are written in, one row for each: whose the page is, how
// the references print, where the abstract and the keywords go, and how a table looks.

/// Where a class wants the abstract and the keywords.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Front {
    /// After `\maketitle`.
    After,
    /// Before `\maketitle` (or the end of `frontmatter`), which prints them.
    Before,
    /// It has no place for them.
    None,
    /// Not known here.
    Unsure,
}

/// Where the keywords go beside an abstract.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Beside {
    After,
    /// In it, at its end.
    Inside,
    /// Before it: it prints those it has met.
    Before,
}

/// The source around the keywords, what a comma typed between two of them is, and the class option
/// without which they do not print.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keywords {
    pub around: (&'static str, &'static str),
    pub comma: &'static str,
    pub beside: Beside,
    /// The abstract prints them: without one they are lost.
    pub with_abstract: bool,
    pub option: Option<&'static str>,
}

/// How the journal's own tables are set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tables {
    /// The lines over a table, under its header and under it.
    pub rules: [&'static str; 3],
    /// The environment around the cells that draws the outer lines.
    pub within: Option<&'static str>,
    pub place: &'static str,
    /// The class leaves no room between a caption and a table under it.
    pub tight: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Class {
    names: &'static [&'static str],
    /// It leaves the page to the document: LaTeX's own, and those made like them.
    pub plain: bool,
    /// It sets the page itself, but takes LaTeX's own font sizes and papers as options.
    pub sizes: bool,
    /// It has two columns without being asked.
    pub columns: bool,
    /// The style of references its instructions name, and the one that goes with natbib.
    pub bib: Option<(&'static str, &'static str)>,
    pub front: Front,
    /// The source around the abstract.
    pub abstracts: (&'static str, &'static str),
    pub keywords: Keywords,
    pub tables: Tables,
}

pub const BOOKTABS: [&str; 3] = ["\\toprule", "\\midrule", "\\bottomrule"];

const LINE: Keywords = Keywords {
    around: ("\\noindent\\textbf{Keywords:} ", ""),
    comma: ",",
    beside: Beside::After,
    with_abstract: false,
    option: None,
};
const COMMAND: Keywords = Keywords {
    around: ("\\keywords{", "}"),
    ..LINE
};

/// A class not known here.
const OTHER: Class = Class {
    names: &[],
    plain: false,
    sizes: false,
    columns: false,
    bib: None,
    front: Front::Unsure,
    abstracts: ("\\begin{abstract}\n", "\n\\end{abstract}"),
    keywords: LINE,
    tables: Tables {
        rules: BOOKTABS,
        within: None,
        place: "htbp",
        tight: true,
    },
};
const ROOMY: Tables = Tables {
    tight: false,
    ..OTHER.tables
};
const HLINES: Tables = Tables {
    rules: ["\\hline"; 3],
    ..ROOMY
};

const PLAIN: Class = Class {
    plain: true,
    front: Front::After,
    ..OTHER
};
const AMS: Class = Class {
    bib: Some(("amsplain", "plainnat")),
    front: Front::Before,
    keywords: COMMAND,
    tables: ROOMY,
    ..PLAIN
};
const CAS: Class = Class {
    names: &["cas-sc"],
    front: Front::Before,
    keywords: Keywords {
        around: ("\\begin{keywords}\n", "\n\\end{keywords}"),
        comma: " \\sep",
        ..LINE
    },
    tables: ROOMY,
    ..OTHER
};
const AASTEX: Class = Class {
    front: Front::After,
    keywords: Keywords {
        comma: " ---",
        ..COMMAND
    },
    tables: ROOMY,
    ..OTHER
};

/// Each as its own guide or template has it.
const CLASSES: &[Class] = &[
    Class {
        names: &[
            "article",
            "report",
            "proc",
            "extarticle",
            "extreport",
            "scrartcl",
            "scrreprt",
            "ctexart",
            "ctexrep",
        ],
        ..PLAIN
    },
    Class {
        names: &["memoir"],
        tables: ROOMY,
        ..PLAIN
    },
    Class {
        names: &["amsart", "amsproc"],
        ..AMS
    },
    Class {
        names: &["amsbook"],
        front: Front::None,
        ..AMS
    },
    Class {
        names: &[
            "book",
            "extbook",
            "scrbook",
            "ctexbook",
            "letter",
            "scrlttr2",
            "beamer",
            "slides",
            "minimal",
            "standalone",
            "subfiles",
        ],
        front: Front::None,
        ..PLAIN
    },
    Class {
        names: &["IEEEtran"],
        sizes: true,
        columns: true,
        bib: Some(("IEEEtran", "IEEEtranN")),
        front: Front::After,
        keywords: Keywords {
            around: ("\\begin{IEEEkeywords}\n", "\n\\end{IEEEkeywords}"),
            ..LINE
        },
        tables: Tables {
            place: "!t",
            ..HLINES
        },
        ..OTHER
    },
    Class {
        names: &["ieeeconf"],
        sizes: true,
        columns: true,
        tables: HLINES,
        ..OTHER
    },
    Class {
        names: &["elsarticle"],
        sizes: true,
        bib: Some(("elsarticle-num", "elsarticle-num")),
        front: Front::Before,
        keywords: Keywords {
            around: ("\\begin{keyword}\n", "\n\\end{keyword}"),
            comma: " \\sep",
            ..LINE
        },
        ..OTHER
    },
    CAS,
    Class {
        names: &["cas-dc"],
        columns: true,
        ..CAS
    },
    Class {
        names: &["revtex4-1", "revtex4-2"],
        sizes: true,
        front: Front::Before,
        keywords: Keywords {
            option: Some("showkeys"),
            ..COMMAND
        },
        tables: Tables {
            rules: ["", "\\hline", ""],
            within: Some("ruledtabular"),
            ..ROOMY
        },
        ..OTHER
    },
    Class {
        names: &["acmart"],
        bib: Some(("ACM-Reference-Format", "ACM-Reference-Format")),
        front: Front::Before,
        keywords: COMMAND,
        tables: ROOMY,
        ..OTHER
    },
    Class {
        names: &["llncs"],
        bib: Some(("splncs04", "plainnat")),
        front: Front::After,
        keywords: Keywords {
            comma: " \\and",
            beside: Beside::Inside,
            ..COMMAND
        },
        tables: ROOMY,
        ..OTHER
    },
    Class {
        names: &["mnras"],
        columns: true,
        bib: Some(("plain", "mnras")),
        front: Front::After,
        keywords: Keywords {
            around: ("\\begin{keywords}\n", "\n\\end{keywords}"),
            comma: " --",
            ..LINE
        },
        // (it prints the letters of a placement)
        tables: Tables {
            place: "",
            ..HLINES
        },
        ..OTHER
    },
    Class {
        names: &["aastex631"],
        bib: Some(("aasjournal", "aasjournal")),
        ..AASTEX
    },
    Class {
        names: &["aastex701"],
        bib: Some(("aasjournalv7", "aasjournalv7")),
        ..AASTEX
    },
    Class {
        names: &["quantumarticle"],
        columns: true,
        front: Front::After,
        ..OTHER
    },
    // They keep the abstract or take it as an argument, as those do that lose it after the title, yet
    // print it there: typeset in one column and in two
    Class {
        names: &[
            "jsarticle",
            "jsreport",
            "kiyou",
            "ltjsarticle",
            "ltjsreport",
            "ltjskiyou",
            "bxjsarticle",
            "bxjsreport",
            "bxjsslide",
            "jlreq",
            "asmeconf",
            "imsproc",
            "iscram",
            "mitthesis",
            "tudapub",
            "ua-thesis",
        ],
        front: Front::After,
        ..OTHER
    },
    Class {
        names: &["apa6", "apa7"],
        front: Front::Before,
        // (the environment would take its first letter alone)
        abstracts: ("\\abstract{", "}"),
        keywords: Keywords {
            with_abstract: true,
            ..COMMAND
        },
        ..OTHER
    },
    Class {
        names: &["asmejour"],
        front: Front::Before,
        keywords: Keywords {
            beside: Beside::Before,
            with_abstract: true,
            ..COMMAND
        },
        ..OTHER
    },
];

impl Class {
    /// The packages its tables take.
    pub fn table_packages(&self) -> &'static [&'static str] {
        match self.tables.rules == BOOKTABS {
            true => &["booktabs"],
            false => &[],
        }
    }
}

/// What is known of the class called `name`.
pub fn named(name: &str) -> &'static Class {
    CLASSES
        .iter()
        .find(|c| c.names.contains(&name))
        .unwrap_or(&OTHER)
}

/// What is known of the class of the document `src`.
pub fn of(src: &str) -> &'static Class {
    super::preamble::class(src).map_or(&OTHER, named)
}
