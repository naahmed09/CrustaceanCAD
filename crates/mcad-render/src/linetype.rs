//! Parser for simple AutoCAD `.lin` linetype files (P3.3).
//!
//! Supported: `*NAME,description` headers followed by a pattern line with dash
//! lengths. Positive values are dashes, negative values are gaps, and zero is a
//! dot. Complex linetypes (shapes or text inside `[...]`) are reported as
//! unsupported and skipped; they are not drawn yet.
//!
//! Parsing never panics. Every problem becomes a [`LinError`] with its line number,
//! or a warning for skipped complex types.

/// One parsed linetype.
#[derive(Debug, Clone, PartialEq)]
pub struct Linetype {
    /// Name as written after `*`, upper-cased.
    pub name: String,
    /// Description after the comma in the header, possibly empty.
    pub description: String,
    /// Dash lengths in drawing units: positive dash, negative gap, zero dot.
    pub pattern: Vec<f64>,
}

/// A problem in a `.lin` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinError {
    /// One-based line number.
    pub line: usize,
    /// What went wrong.
    pub message: String,
}

impl std::fmt::Display for LinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for LinError {}

/// The result of parsing: the linetypes read, and the names skipped as complex.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LinFile {
    /// Simple linetypes that can be drawn with a dash pattern.
    pub types: Vec<Linetype>,
    /// Names of complex linetypes that were skipped.
    pub unsupported_complex: Vec<String>,
}

/// Parses the text of a `.lin` file.
///
/// # Errors
/// Returns the first [`LinError`] when a pattern line is malformed.
pub fn parse(text: &str) -> Result<LinFile, LinError> {
    let mut out = LinFile::default();
    let mut current: Option<(String, String, bool)> = None;
    let mut pattern: Vec<f64> = Vec::new();

    for (i, raw) in text.lines().enumerate() {
        let line_no = i + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(header) = line.strip_prefix('*') {
            finish(&mut out, current.take(), std::mem::take(&mut pattern));
            let (name, description) = header.split_once(',').unwrap_or((header, ""));
            let name = name.trim().to_ascii_uppercase();
            if name.is_empty() {
                return Err(LinError {
                    line: line_no,
                    message: "linetype has no name".to_string(),
                });
            }
            current = Some((name, description.trim().to_string(), false));
            continue;
        }
        let Some(state) = current.as_mut() else {
            return Err(LinError {
                line: line_no,
                message: "pattern line before any *NAME header".to_string(),
            });
        };
        if line.contains('[') {
            state.2 = true;
            continue;
        }
        pattern.extend(parse_pattern_line(line, line_no)?);
    }
    finish(&mut out, current.take(), pattern);
    Ok(out)
}

fn finish(out: &mut LinFile, current: Option<(String, String, bool)>, pattern: Vec<f64>) {
    let Some((name, description, complex)) = current else {
        return;
    };
    if complex {
        out.unsupported_complex.push(name);
    } else {
        out.types.push(Linetype {
            name,
            description,
            pattern,
        });
    }
}

/// Reads `A,v1,v2,...`. The alignment field `A` is ignored, and the rest are dash lengths.
fn parse_pattern_line(line: &str, line_no: usize) -> Result<Vec<f64>, LinError> {
    let mut parts = line.split(',');
    let first = parts.next().unwrap_or("");
    if !first.trim().eq_ignore_ascii_case("A") {
        return Err(LinError {
            line: line_no,
            message: format!("pattern line must start with A, found {first:?}"),
        });
    }
    let mut values = Vec::new();
    for part in parts {
        let token = part.trim();
        if token.is_empty() {
            continue;
        }
        let value: f64 = token.parse().map_err(|_| LinError {
            line: line_no,
            message: format!("not a number: {token:?}"),
        })?;
        if !value.is_finite() {
            return Err(LinError {
                line: line_no,
                message: format!("dash length is not finite: {token:?}"),
            });
        }
        values.push(value);
    }
    Ok(values)
}

/// Scales a pattern by a factor, such as the one from
/// [`crate::style::effective_linetype_scale`]. The result is returned as a new vector.
#[must_use]
pub fn scale_pattern(pattern: &[f64], factor: f64) -> Vec<f64> {
    pattern.iter().map(|v| v * factor).collect()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
; comment
*CONTINUOUS, Solid line
A,
*DASHED,__ __ __
A,.5,-.25
*DOTTED,. . .
A,0,-.2
";

    #[test]
    fn parses_simple_types() {
        let file = parse(SAMPLE).expect("sample parses");
        assert_eq!(file.types.len(), 3);
        assert_eq!(file.types[0].name, "CONTINUOUS");
        assert!(file.types[0].pattern.is_empty());
        assert_eq!(file.types[1].pattern, vec![0.5, -0.25]);
        assert_eq!(file.types[2].pattern, vec![0.0, -0.2]);
        assert_eq!(file.types[1].description, "__ __ __");
        assert!(file.unsupported_complex.is_empty());
    }

    #[test]
    fn complex_types_are_skipped_and_named() {
        let text = "*ZIG,zigzag\nA,.2,[ZIG,standard,s=.2,r=0,x=-.1,y=-.05],-.2\n";
        let file = parse(text).expect("parses");
        assert!(file.types.is_empty());
        assert_eq!(file.unsupported_complex, vec!["ZIG".to_string()]);
    }

    #[test]
    fn bad_lines_report_their_line_number() {
        let err = parse("*X,x\nA,1,oops\n").expect_err("bad number");
        assert_eq!(err.line, 2);
        let err = parse("A,1\n").expect_err("no header");
        assert_eq!(err.line, 1);
        let err = parse("*,nameless\n").expect_err("no name");
        assert_eq!(err.line, 1);
    }

    #[test]
    fn scaling_multiplies_each_length() {
        assert_eq!(scale_pattern(&[1.0, -0.5], 2.0), vec![2.0, -1.0]);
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
