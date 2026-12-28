// The function of a graph: read, drawn and written as pgfplots takes it. Only what is read here
// goes into the TeX, so a formula cannot bring in commands.
use serde::{Deserialize, Serialize};

/// y = `y` from x = `from` to x = `to`, each as it was typed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Function {
    pub(super) y: String,
    pub(super) from: String,
    pub(super) to: String,
}

/// How many points it is drawn through.
const SAMPLES: usize = 101;
const MOST: f64 = 1e9;

type Apply = fn(f64) -> f64;
/// The functions pgfmath has under the same names, angles in radians.
const NAMES: &[(&str, Apply)] = &[
    ("sin", f64::sin),
    ("cos", f64::cos),
    ("tan", f64::tan),
    ("asin", f64::asin),
    ("acos", f64::acos),
    ("atan", f64::atan),
    ("sinh", f64::sinh),
    ("cosh", f64::cosh),
    ("tanh", f64::tanh),
    ("exp", f64::exp),
    ("ln", f64::ln),
    ("log10", f64::log10),
    ("log2", f64::log2),
    ("sqrt", f64::sqrt),
    ("abs", f64::abs),
];

struct Reader<'a> {
    rest: &'a str,
    /// None where there is no x.
    x: Option<f64>,
    /// What was read, with a `*` where one was left out.
    tex: String,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) {
        self.tex.push_str(&self.rest[..n]);
        self.rest = &self.rest[n..];
    }

    fn next(&mut self) -> Option<char> {
        let space = self.rest.len() - self.rest.trim_start_matches(' ').len();
        self.take(space);
        self.rest.chars().next()
    }

    fn unexpected(&mut self) -> String {
        match self.next() {
            Some(c) => format!("“{c}” does not belong here"),
            None => "Something is missing at the end".into(),
        }
    }

    fn value(&mut self) -> Result<f64, String> {
        match self.next() {
            Some('-') => {
                self.take(1);
                Ok(-self.sum(3)?)
            }
            Some('(') => self.group(),
            Some(c) if c.is_ascii_digit() || c == '.' => {
                let digit = |c: char| !(c.is_ascii_digit() || c == '.');
                let n = self.rest.find(digit).unwrap_or(self.rest.len());
                let number = self.rest[..n].parse();
                let number = number.map_err(|_| format!("“{}” is no number", &self.rest[..n]));
                self.take(n);
                number
            }
            Some(c) if c.is_alphabetic() => self.name(),
            _ => Err(self.unexpected()),
        }
    }

    fn group(&mut self) -> Result<f64, String> {
        self.take(1);
        let value = self.sum(0)?;
        match self.next() {
            Some(')') => self.take(1),
            None => return Err("A ) is missing".into()),
            Some(_) => return Err(self.unexpected()),
        }
        Ok(value)
    }

    fn name(&mut self) -> Result<f64, String> {
        let letters = self.rest.find(|c: char| !c.is_alphabetic());
        let word = &self.rest[..letters.unwrap_or(self.rest.len())];
        let call = |(name, _): &&(&str, Apply)| {
            let after = self.rest.strip_prefix(name);
            name.starts_with(word) && after.is_some_and(|r| r.trim_start().starts_with('('))
        };
        let known = match word {
            "pi" => Some(std::f64::consts::PI),
            "e" => Some(std::f64::consts::E),
            "x" => self.x,
            _ => None,
        };
        if let Some(value) = known {
            self.take(word.len());
            return Ok(value);
        }
        if let Some((name, apply)) = NAMES.iter().find(call) {
            self.take(name.len());
            self.next();
            return self.group().map(apply);
        }
        Err(match word {
            "x" => "A number, like -6 or 2pi".into(),
            "log" => "Write ln(…) or log10(…)".into(),
            _ if NAMES.iter().any(|(n, _)| *n == word) => format!("Write {word}(…)"),
            _ => format!("“{word}” is not known. Write y with x, like sin(x)"),
        })
    }

    /// What binds at least as tightly as `min`.
    fn sum(&mut self, min: u8) -> Result<f64, String> {
        let mut left = self.value()?;
        while let Some(c) = self.next() {
            let (op, binds) = match c {
                '+' | '-' => (c, 1),
                '*' | '/' => (c, 2),
                '^' => (c, 4),
                // `2x`, `3(x+1)`
                '(' => ('·', 2),
                c if c.is_alphanumeric() => ('·', 2),
                _ => break,
            };
            if binds < min {
                break;
            }
            match op {
                '·' => {
                    // (in the place of the space before it, if there is one)
                    self.tex.truncate(self.tex.trim_end().len());
                    self.tex.push('*');
                }
                _ => self.take(1),
            }
            let right = self.sum(binds + 1)?;
            left = match op {
                '+' => left + right,
                '-' => left - right,
                '*' | '·' => left * right,
                '/' => left / right,
                // pgfmath reads a^b^c from the left
                _ if self.next() == Some('^') => return Err("Write a^(b^c)".into()),
                _ => left.powf(right),
            };
        }
        Ok(left)
    }
}

/// The value of `text` at `x`, and `text` as pgfmath reads it.
fn read(text: &str, x: Option<f64>) -> Result<(f64, String), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Fill this in".into());
    }
    if text.len() > 200 {
        return Err("Too long".into());
    }
    let mut plain = text.replace("**", "^");
    for (c, ascii) in [
        ('−', "-"),
        ('·', "*"),
        ('×', "*"),
        ('π', "pi"),
        ('²', "^2"),
        ('³', "^3"),
    ] {
        plain = plain.replace(c, ascii);
    }
    let mut reader = Reader {
        rest: &plain,
        x,
        tex: String::new(),
    };
    let value = reader.sum(0)?;
    match reader.next() {
        None => Ok((value, reader.tex)),
        Some(_) => Err(reader.unexpected()),
    }
}

/// `v` as a person writes it, to three digits.
fn short(v: f64) -> String {
    let v = (v * 1000.0).round() / 1000.0;
    // (no −0)
    format!("{}", v + 0.0)
}

/// What a function draws.
#[derive(Debug, PartialEq)]
pub(super) struct Curve {
    pub(super) points: Vec<(f64, f64)>,
    /// The least and the most of y in sight, tidy numbers.
    pub(super) low: String,
    pub(super) high: String,
}

impl Function {
    pub(super) fn field(&mut self, i: usize) -> &mut String {
        [&mut self.y, &mut self.from, &mut self.to]
            .into_iter()
            .nth(i)
            .expect("one of three")
    }

    /// What it draws; else which field is wrong (y, from, to) and why.
    pub(super) fn curve(&self) -> Result<Curve, (usize, String)> {
        let end = |i, text| {
            let (v, _) = read(text, None).map_err(|e| (i, e))?;
            match v.is_finite() && v.abs() <= MOST {
                true => Ok(v),
                false => Err((i, "Too far out".to_string())),
            }
        };
        // (y first: it is the first one typed)
        read(&self.y, Some(1.0)).map_err(|e| (0, e))?;
        let (from, to) = (end(1, &self.from)?, end(2, &self.to)?);
        if from >= to {
            return Err((2, "This has to be more than From".into()));
        }
        let points = (0..SAMPLES).map(|i| {
            let x = from + (to - from) * (i as f64 / (SAMPLES - 1) as f64);
            let (y, _) = read(&self.y, Some(x)).map_err(|e| (0, e))?;
            match y.is_finite() && y.abs() <= MOST {
                true => Ok((x, y)),
                false => Err((0, format!("It has no value at x = {}", short(x)))),
            }
        });
        let points = points.collect::<Result<Vec<_>, _>>()?;
        let ys = points.iter().map(|p| p.1);
        let (low, high) = ys.fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
        let room = match (high - low) * 0.1 {
            // (a line that is level)
            r if r < 1e-9 => 1.0,
            r => r,
        };
        let digits = room.log10().floor();
        let step = 10f64.powf(digits);
        let places = (-digits).max(0.0) as usize;
        let tidy = |v: f64| format!("{:.places$}", v * step + 0.0);
        Ok(Curve {
            low: tidy(((low - room) / step).floor()),
            high: tidy(((high + room) / step).ceil()),
            points,
        })
    }

    /// The axis's options and its plot, for one that has a curve.
    pub(super) fn tex(&self) -> Option<(String, String)> {
        let curve = self.curve().ok()?;
        let tex = |text: &str, x| read(text, x).ok().map(|r| r.1);
        let (y, from, to) = (
            tex(&self.y, Some(1.0))?,
            tex(&self.from, None)?,
            tex(&self.to, None)?,
        );
        let angles = NAMES[..6]
            .iter()
            .any(|(name, _)| y.contains(name))
            .then_some(",trig format plots=rad");
        Some((
            format!(
                "xmin={from},xmax={to},ymin={},ymax={}{}",
                curve.low,
                curve.high,
                angles.unwrap_or_default()
            ),
            format!("\\addplot[blue,thick,domain={from}:{to},samples={SAMPLES}] {{{y}}};\n"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Function, read};

    fn function(y: &str, from: &str, to: &str) -> Function {
        Function {
            y: y.into(),
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn formulas_are_read_as_people_and_pgfmath_write_them() {
        let at = |text: &str, x| read(text, Some(x)).unwrap();
        assert_eq!(at("-x^2", 3.0), (-9.0, "-x^2".into()));
        assert_eq!(at("2x + 1", 3.0), (7.0, "2*x + 1".into()));
        assert_eq!(at("3 (x-1)²", 3.0), (12.0, "3*(x-1)^2".into()));
        assert_eq!(at("x sin(pi/2)", 3.0), (3.0, "x*sin(pi/2)".into()));
        assert_eq!(at("e^x", 0.0), (1.0, "e^x".into()));
        assert_eq!(at("log10(100)/2", 0.0), (1.0, "log10(100)/2".into()));
        assert_eq!(at("1/2x", 4.0), (2.0, "1/2*x".into()));
        for (bad, why) in [
            ("x+", "Something is missing at the end"),
            ("sin(x", "A ) is missing"),
            ("sin x", "Write sin(…)"),
            ("foo(x)", "“foo” is not known. Write y with x, like sin(x)"),
            ("x)", "“)” does not belong here"),
            ("x^2^3", "Write a^(b^c)"),
            ("\\input{a}", "“\\” does not belong here"),
            ("", "Fill this in"),
        ] {
            assert_eq!(read(bad, Some(1.0)), Err(why.to_string()), "{bad}");
        }
    }

    #[test]
    fn an_error_names_its_field() {
        let wrong = |y, from, to| function(y, from, to).curve().unwrap_err();
        assert_eq!(wrong("y", "-6", "6").0, 0);
        assert_eq!(wrong("x", "a", "6").0, 1);
        assert_eq!(wrong("x", "x", "6").1, "A number, like -6 or 2pi");
        assert_eq!(wrong("x", "6", "-6").0, 2);
        assert_eq!(wrong("1/x", "-1", "1").1, "It has no value at x = 0");
        assert_eq!(wrong("sqrt(x)", "-1", "1").1, "It has no value at x = -1");
        let c = function("sin(x)", "-2pi", "2pi").curve().unwrap();
        assert_eq!((c.low.as_str(), c.high.as_str()), ("-1.2", "1.2"));
        let c = function("5", "0", "1").curve().unwrap();
        assert_eq!((c.low.as_str(), c.high.as_str()), ("4", "6"));
    }
}
