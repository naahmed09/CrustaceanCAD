//! Parser for AutoCAD `.pat` hatch pattern files (P3.5).
//!
//! A pattern starts with `*NAME,description`. Each following line describes
//! one line family: `angle, x, y, dx, dy, dash1, dash2, ...`. `angle` is in
//! degrees, `(x, y)` is the base point, `(dx, dy)` is the offset between
//! successive lines, and the dash values are positive dashes, negative gaps and
//! zero dots, in pattern units. Parsing never panics.

/// One line family of a pattern.
#[derive(Debug, Clone, PartialEq)]
pub struct PatLine {
    /// Angle in degrees.
    pub angle_deg: f64,
    /// Base point `(x, y)`.
    pub base: (f64, f64),
    /// Offset `(dx, dy)` between successive lines of the family.
    pub offset: (f64, f64),
    /// Dash lengths: positive dash, negative gap, zero dot.
    pub dashes: Vec<f64>,
}

/// A named hatch pattern.
#[derive(Debug, Clone, PartialEq)]
pub struct PatDef {
    /// Name as written after `*`, upper-cased.
    pub name: String,
    /// Description, possibly empty.
    pub description: String,
    /// Line families.
    pub lines: Vec<PatLine>,
}

/// A problem in a `.pat` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatError {
    /// One-based line number.
    pub line: usize,
    /// What went wrong.
    pub message: String,
}

impl std::fmt::Display for PatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for PatError {}

/// Parses the text of a `.pat` file.
///
/// # Errors
/// Returns the first [`PatError`] for a malformed header or family line.
pub fn parse(text: &str) -> Result<Vec<PatDef>, PatError> {
    let mut out: Vec<PatDef> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line_no = i + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(header) = line.strip_prefix('*') {
            let (name, description) = header.split_once(',').unwrap_or((header, ""));
            let name = name.trim().to_ascii_uppercase();
            if name.is_empty() {
                return Err(PatError {
                    line: line_no,
                    message: "pattern has no name".to_string(),
                });
            }
            out.push(PatDef {
                name,
                description: description.trim().to_string(),
                lines: Vec::new(),
            });
            continue;
        }
        let Some(current) = out.last_mut() else {
            return Err(PatError {
                line: line_no,
                message: "pattern line before any *NAME header".to_string(),
            });
        };
        current.lines.push(parse_family(line, line_no)?);
    }
    Ok(out)
}

fn parse_family(line: &str, line_no: usize) -> Result<PatLine, PatError> {
    let fields: Vec<&str> = line.split(',').map(str::trim).collect();
    if fields.len() < 5 {
        return Err(PatError {
            line: line_no,
            message: format!("expected at least 5 fields, found {}", fields.len()),
        });
    }
    let mut numbers = Vec::with_capacity(fields.len());
    for field in &fields {
        if field.is_empty() {
            numbers.push(0.0);
            continue;
        }
        let value: f64 = field.parse().map_err(|_| PatError {
            line: line_no,
            message: format!("not a number: {field:?}"),
        })?;
        if !value.is_finite() {
            return Err(PatError {
                line: line_no,
                message: format!("value is not finite: {field:?}"),
            });
        }
        numbers.push(value);
    }
    let get = |i: usize| numbers.get(i).copied().unwrap_or(0.0);
    Ok(PatLine {
        angle_deg: get(0),
        base: (get(1), get(2)),
        offset: (get(3), get(4)),
        dashes: numbers.iter().skip(5).copied().collect(),
    })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
; sample
*ANSI31, ANSI Iron, Brick
45, 0,0, 0,0.125
*DASHY,dashed
0, 0,0, 0,1, 0.5,-0.25
90, 0,0, 1,0
";

    #[test]
    fn parses_names_and_families() {
        let pats = parse(SAMPLE).expect("parses");
        assert_eq!(pats.len(), 2);
        assert_eq!(pats[0].name, "ANSI31");
        assert_eq!(pats[0].description, "ANSI Iron, Brick");
        assert_eq!(pats[0].lines[0].angle_deg, 45.0);
        assert_eq!(pats[0].lines[0].offset, (0.0, 0.125));
        assert!(pats[0].lines[0].dashes.is_empty());
        assert_eq!(pats[1].lines[0].dashes, vec![0.5, -0.25]);
    }

    #[test]
    fn bad_lines_report_line_numbers() {
        let err = parse("*X,x\n45,0,0\n").expect_err("too few fields");
        assert_eq!(err.line, 2);
        let err = parse("45,0,0,0,1\n").expect_err("no header");
        assert_eq!(err.line, 1);
        let err = parse("*X,x\n45,0,oops,0,1\n").expect_err("bad number");
        assert_eq!(err.line, 2);
    }

    #[test]
    fn empty_fields_read_as_zero() {
        let pats = parse("*E,e\n0,,,,1\n").expect("parses");
        assert_eq!(pats[0].lines[0].base, (0.0, 0.0));
        assert_eq!(pats[0].lines[0].offset, (0.0, 1.0));
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Arbitrary text never panics the parser.
        #[test]
        fn arbitrary_text_never_panics(text in "[ -~\n]{0,300}") {
            let _ = parse(&text);
        }
    }
}
