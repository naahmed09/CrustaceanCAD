//! Group code and value pairs: the common form that ASCII and binary DXF both reduce to.

use mcad_db::RawValue;

/// One DXF group: its code and its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    /// Group code.
    pub code: i32,
    /// Value, typed by the code's range.
    pub value: RawValue,
}

/// Which value type a group code carries. Ranges follow the DXF Reference.
pub fn value_kind(code: i32) -> ValueKind {
    match code {
        0..=9
        | 100
        | 102
        | 105
        | 300..=369
        | 390..=399
        | 410..=419
        | 430..=439
        | 470..=479
        | 999
        | 1000..=1009 => ValueKind::Str,
        10..=59 | 140..=149 | 210..=239 | 1010..=1059 => ValueKind::Real,
        60..=79 | 170..=179 | 270..=279 | 280..=289 | 370..=379 | 380..=389 | 1060..=1070 => {
            ValueKind::Int
        }
        90..=99 | 290..=299 | 1071 => ValueKind::Int,
        _ => ValueKind::Str,
    }
}

/// The kind of value a group code carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    /// Text value.
    Str,
    /// Floating-point value.
    Real,
    /// Integer value.
    Int,
}

/// Parses a raw string value for a code, returning an error message when it does not parse.
pub fn parse_value(code: i32, text: &str) -> Result<RawValue, String> {
    match value_kind(code) {
        ValueKind::Str => Ok(RawValue::Str(text.to_string())),
        ValueKind::Real => text
            .trim()
            .parse::<f64>()
            .map(RawValue::Real)
            .map_err(|_| format!("code {code}: '{text}' is not a real")),
        ValueKind::Int => text
            .trim()
            .parse::<i64>()
            .map(RawValue::Int)
            .map_err(|_| format!("code {code}: '{text}' is not an integer")),
    }
}

/// Helper: the string form of a value, used by writers and diagnostics.
pub fn value_text(v: &RawValue) -> String {
    match v {
        RawValue::Str(s) => s.clone(),
        RawValue::Int(i) => i.to_string(),
        // Rust's Display for f64 is the shortest representation that parses back exactly.
        RawValue::Real(r) => format!("{r}"),
    }
}
