//! ASCII DXF tokenizer (P1.7): group code lines followed by value lines.

use crate::pairs::{Pair, parse_value};
use std::fmt;

/// A syntax error with the 1-based line number where it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// Line number of the problem (1-based).
    pub line: usize,
    /// What went wrong.
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

/// Parses ASCII DXF text into group pairs. Accepts LF and CRLF line endings and ignores
/// trailing blank lines. Unknown value types are kept as strings.
pub fn parse(text: &str) -> Result<Vec<Pair>, ParseError> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::with_capacity(lines.len() / 2);
    let mut i = 0;
    while i < lines.len() {
        let code_line = lines.get(i).map(|l| l.trim()).unwrap_or("");
        if code_line.is_empty()
            && lines
                .get(i..)
                .is_some_and(|rest| rest.iter().all(|l| l.trim().is_empty()))
        {
            break;
        }
        let code: i32 = code_line.parse().map_err(|_| ParseError {
            line: i + 1,
            message: format!("expected a group code, found '{code_line}'"),
        })?;
        let value_line = match lines.get(i + 1) {
            Some(v) => v.trim_end_matches('\r'),
            None => {
                return Err(ParseError {
                    line: i + 2,
                    message: format!("group code {code} has no value"),
                });
            }
        };
        let value = parse_value(code, value_line).map_err(|message| ParseError {
            line: i + 2,
            message,
        })?;
        out.push(Pair { code, value });
        i += 2;
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use mcad_db::RawValue;

    #[test]
    fn parses_pairs_with_crlf() {
        let pairs = parse("0\r\nSECTION\r\n2\r\nHEADER\r\n0\r\nEOF\r\n").expect("parse");
        assert_eq!(pairs.len(), 3);
        assert_eq!(
            pairs.get(1).map(|p| p.value.clone()),
            Some(RawValue::Str("HEADER".into()))
        );
    }

    #[test]
    fn numeric_values_are_typed_by_code() {
        let pairs = parse("10\n1.5\n70\n3\n").expect("parse");
        assert_eq!(
            pairs.first().map(|p| p.value.clone()),
            Some(RawValue::Real(1.5))
        );
        assert_eq!(
            pairs.get(1).map(|p| p.value.clone()),
            Some(RawValue::Int(3))
        );
    }

    #[test]
    fn odd_line_count_is_an_error_not_a_panic() {
        // The code 10 on line 3 has no value; the error points at where the value should be.
        let err = parse("0\nLINE\n10\n").expect_err("must fail");
        assert_eq!(err.line, 4);
    }

    #[test]
    fn bad_code_reports_its_line() {
        let err = parse("0\nLINE\nabc\nx\n").expect_err("must fail");
        assert_eq!(err.line, 3);
    }

    #[test]
    fn empty_input_is_empty() {
        assert!(parse("").expect("empty").is_empty());
    }
}
