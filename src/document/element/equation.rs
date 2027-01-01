// The settings of a displayed formula: whether it is numbered, its label, and the environment it is
// in.
use super::caption::{set_cmd_arg, text_of};
use super::{Change, Element, Field, Input, field};

const EQUATIONS: &[(&str, &str)] = &[
    ("equation", "Equation"),
    ("align", "Aligned (align)"),
    ("gather", "Centered lines (gather)"),
    ("multline", "Long equation (multline)"),
];

pub(super) fn equation_fields(src: &str, el: &Element) -> Vec<Field> {
    let (env, starred) = equation_env(src, el);
    vec![
        field(
            "numbered",
            "Numbered",
            Input::Toggle,
            false,
            (!starred).to_string(),
        ),
        field(
            "label",
            "Label",
            Input::Text,
            false,
            text_of(src, el, "label"),
        ),
        field(
            "env",
            "Environment",
            Input::Choice(equation_choices(src, el, &env)),
            true,
            env,
        ),
    ]
}

pub(super) fn set_equation(src: &str, el: &Element, key: &str, v: &str) -> Option<Change> {
    match key {
        "numbered" => {
            let (env, starred) = equation_env(src, el);
            set_equation_env(src, el, &env, v != "true" || (v.is_empty() && starred))
        }
        "env" => {
            let (_, starred) = equation_env(src, el);
            set_equation_env(src, el, v, starred)
        }
        "label" => set_cmd_arg(src, el, key, v),
        _ => None,
    }
}

fn equation_env(src: &str, el: &Element) -> (String, bool) {
    let t = &src[el.range.clone()];
    if t.starts_with("\\[") || t.starts_with("$$") {
        return ("equation".into(), true);
    }
    let name = t
        .strip_prefix("\\begin{")
        .and_then(|r| r.split('}').next())
        .unwrap_or("equation");
    if name == "displaymath" {
        return ("equation".into(), true);
    }
    (name.trim_end_matches('*').to_string(), name.ends_with('*'))
}

/// The environments an equation's body can be in: `&` needs align, `\\\\` more than one line.
fn equation_choices(src: &str, el: &Element, now: &str) -> Vec<(&'static str, &'static str)> {
    let t = &src[el.range.clone()];
    let amp = t.match_indices('&').any(|(i, _)| !t[..i].ends_with('\\'));
    let lines = t.contains("\\\\");
    EQUATIONS
        .iter()
        .filter(|(e, _)| {
            *e == now
                || match *e {
                    "align" => true,
                    "equation" => !amp && !lines,
                    _ => !amp,
                }
        })
        .copied()
        .collect()
}

/// An equation as `env` (numbered unless `starred`), keeping its body; `\[…\]` and `$$…$$` turn
/// into an environment when numbered or given a name.
fn set_equation_env(src: &str, el: &Element, env: &str, starred: bool) -> Option<Change> {
    let t = &src[el.range.clone()];
    let body = if let Some(b) = t.strip_prefix("\\[").and_then(|r| r.strip_suffix("\\]")) {
        b
    } else if let Some(b) = t.strip_prefix("$$").and_then(|r| r.strip_suffix("$$")) {
        b
    } else {
        let name = t.strip_prefix("\\begin{")?.split('}').next()?;
        let inner = &t["\\begin{".len() + name.len() + 1..];
        let inner = inner.strip_suffix(&format!("\\end{{{name}}}"))?;
        // alignat's {columns} belongs to it alone
        match inner
            .strip_prefix('{')
            .filter(|_| name.starts_with("alignat") && env != "alignat")
        {
            Some(r) => r.split_once('}').map_or(inner, |(_, b)| b),
            None => inner,
        }
    };
    if !equation_choices(src, el, "").iter().any(|(e, _)| *e == env)
        && !t.contains(&format!("{{{env}"))
    {
        return None;
    }
    let name = if starred {
        format!("{env}*")
    } else {
        env.to_string()
    };
    // equation* is amsmath's too
    let packages = if env == "equation" && !starred {
        vec![]
    } else {
        vec!["amsmath"]
    };
    let display =
        t.starts_with("\\[") || t.starts_with("$$") || t.starts_with("\\begin{displaymath}");
    let text = if env == "equation" && starred && display {
        // unnumbered and already a display: keep it
        return None;
    } else {
        format!("\\begin{{{name}}}{body}\\end{{{name}}}")
    };
    Some(Change {
        range: el.range.clone(),
        text,
        packages,
    })
}

#[cfg(test)]
mod tests {
    use super::super::{element_at, set, tests::apply};

    #[test]
    fn alignat_keeps_its_columns() {
        let body = "\na &= b & c &= d\n";
        let of =
            |env: &str, columns: &str| format!("\\begin{{{env}}}{columns}{body}\\end{{{env}}}");
        let (on, off) = (of("alignat", "{2}"), of("alignat*", "{2}"));
        for (src, key, v, want) in [
            (&on, "env", "align", &of("align", "")),
            (&on, "numbered", "", &off),
            (&off, "numbered", "true", &on),
            (
                &on,
                "label",
                "eq:a",
                &on.replace("{2}", "{2}\n  \\label{eq:a}"),
            ),
        ] {
            let el = element_at(src, Some(0..src.len()), 0);
            assert_eq!(&apply(src, set(src, &el, key, v).unwrap()), want);
        }
    }
}
