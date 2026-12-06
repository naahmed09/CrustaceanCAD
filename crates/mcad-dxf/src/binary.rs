//! Binary DXF tokenizer (P1.8). Produces the same group pairs as the ASCII reader, so one
//! reader serves both.
//!
//! Layout as implemented: the 22-byte sentinel `AutoCAD Binary DXF\r\n\x1a\0`, then for each
//! group a 2-byte little-endian code, then a value: a null-terminated string, a 8-byte
//! little-endian real, a 2-byte or 4-byte little-endian integer (by code range), or for codes
//! 310–319 a 1-byte length followed by that many bytes (kept as hex text). The code width and
//! ranges come from the DXF Reference; a binary corpus fixture is still needed to confirm them.

use crate::pairs::{Pair, ValueKind, value_kind};
use mcad_db::RawValue;

/// The sentinel that starts every binary DXF file.
pub const SENTINEL: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\0";

/// Errors from reading binary DXF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BinaryError {
    /// The file does not start with the binary DXF sentinel.
    NoSentinel,
    /// The data ended in the middle of a group.
    Truncated {
        /// Byte offset where the data ended.
        offset: usize,
    },
    /// A string value had no terminating zero byte.
    Unterminated {
        /// Byte offset of the string start.
        offset: usize,
    },
}

impl std::fmt::Display for BinaryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BinaryError::NoSentinel => write!(f, "not a binary DXF file"),
            BinaryError::Truncated { offset } => write!(f, "binary DXF truncated at byte {offset}"),
            BinaryError::Unterminated { offset } => {
                write!(f, "unterminated string at byte {offset}")
            }
        }
    }
}

impl std::error::Error for BinaryError {}

/// Parses binary DXF bytes into group pairs.
pub fn parse(bytes: &[u8]) -> Result<Vec<Pair>, BinaryError> {
    let body = bytes
        .strip_prefix(SENTINEL)
        .ok_or(BinaryError::NoSentinel)?;
    let mut pos = 0usize;
    let mut out = Vec::new();
    while pos < body.len() {
        let code = read_u16(body, &mut pos)? as i32;
        let value = match value_kind(code) {
            ValueKind::Str if (310..=319).contains(&code) => {
                let len = read_u8(body, &mut pos)? as usize;
                let bytes = take(body, &mut pos, len)?;
                RawValue::Str(bytes.iter().map(|b| format!("{b:02X}")).collect())
            }
            ValueKind::Str => {
                let start = pos;
                let end = body
                    .get(pos..)
                    .and_then(|rest| rest.iter().position(|b| *b == 0))
                    .ok_or(BinaryError::Unterminated { offset: start })?;
                let text = body
                    .get(pos..pos + end)
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .unwrap_or_default();
                pos += end + 1;
                RawValue::Str(text)
            }
            ValueKind::Real => {
                let raw = take(body, &mut pos, 8)?;
                let mut buf = [0u8; 8];
                buf.copy_from_slice(raw);
                RawValue::Real(f64::from_le_bytes(buf))
            }
            ValueKind::Int => {
                if int_is_32_bit(code) {
                    let raw = take(body, &mut pos, 4)?;
                    let mut buf = [0u8; 4];
                    buf.copy_from_slice(raw);
                    RawValue::Int(i64::from(i32::from_le_bytes(buf)))
                } else {
                    RawValue::Int(i64::from(read_i16(body, &mut pos)?))
                }
            }
        };
        out.push(Pair { code, value });
    }
    Ok(out)
}

/// Whether an integer group code is stored in 4 bytes (otherwise 2).
pub fn int_is_32_bit(code: i32) -> bool {
    matches!(code, 90..=99 | 1071)
}

fn take<'a>(body: &'a [u8], pos: &mut usize, n: usize) -> Result<&'a [u8], BinaryError> {
    let start = *pos;
    let slice = body
        .get(start..start + n)
        .ok_or(BinaryError::Truncated { offset: start })?;
    *pos = start + n;
    Ok(slice)
}

fn read_u8(body: &[u8], pos: &mut usize) -> Result<u8, BinaryError> {
    Ok(take(body, pos, 1)?.first().copied().unwrap_or(0))
}

fn read_u16(body: &[u8], pos: &mut usize) -> Result<u16, BinaryError> {
    let raw = take(body, pos, 2)?;
    let mut buf = [0u8; 2];
    buf.copy_from_slice(raw);
    Ok(u16::from_le_bytes(buf))
}

fn read_i16(body: &[u8], pos: &mut usize) -> Result<i16, BinaryError> {
    let raw = take(body, pos, 2)?;
    let mut buf = [0u8; 2];
    buf.copy_from_slice(raw);
    Ok(i16::from_le_bytes(buf))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn group_str(code: u16, s: &str) -> Vec<u8> {
        let mut v = code.to_le_bytes().to_vec();
        v.extend_from_slice(s.as_bytes());
        v.push(0);
        v
    }

    #[test]
    fn reads_strings_reals_and_ints() {
        let mut data = SENTINEL.to_vec();
        data.extend(group_str(0, "SECTION"));
        data.extend(10u16.to_le_bytes());
        data.extend(2.5f64.to_le_bytes());
        data.extend(70u16.to_le_bytes());
        data.extend(7i16.to_le_bytes());
        let pairs = parse(&data).expect("parse");
        assert_eq!(
            pairs.first().map(|p| p.value.clone()),
            Some(RawValue::Str("SECTION".into()))
        );
        assert_eq!(
            pairs.get(1).map(|p| p.value.clone()),
            Some(RawValue::Real(2.5))
        );
        assert_eq!(
            pairs.get(2).map(|p| p.value.clone()),
            Some(RawValue::Int(7))
        );
    }

    #[test]
    fn missing_sentinel_is_rejected() {
        assert_eq!(parse(b"0\nSECTION\n"), Err(BinaryError::NoSentinel));
    }

    #[test]
    fn truncation_is_an_error_not_a_panic() {
        let mut data = SENTINEL.to_vec();
        data.extend(10u16.to_le_bytes());
        data.extend([0u8, 1, 2]);
        assert!(matches!(parse(&data), Err(BinaryError::Truncated { .. })));
    }
}
