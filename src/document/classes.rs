// What the app knows of the classes papers are written in, one row for each: whose the page is, how
// the references print, where the abstract and the keywords go, and how a table looks.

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
    pub tables: Tables,
}

pub const BOOKTABS: [&str; 3] = ["\\toprule", "\\midrule", "\\bottomrule"];

/// A class not known here.
const OTHER: Class = Class {
    names: &[],
    plain: false,
    sizes: false,
    columns: false,
    bib: None,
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
    ..OTHER
};
const AMS: Class = Class {
    bib: Some(("amsplain", "plainnat")),
    tables: ROOMY,
    ..PLAIN
};
const CAS: Class = Class {
    names: &["cas-sc"],
    tables: ROOMY,
    ..OTHER
};
const AASTEX: Class = Class {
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
        ..PLAIN
    },
    Class {
        names: &["IEEEtran"],
        sizes: true,
        columns: true,
        bib: Some(("IEEEtran", "IEEEtranN")),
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
        tables: ROOMY,
        ..OTHER
    },
    Class {
        names: &["llncs"],
        bib: Some(("splncs04", "plainnat")),
        tables: ROOMY,
        ..OTHER
    },
    Class {
        names: &["mnras"],
        columns: true,
        bib: Some(("plain", "mnras")),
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
