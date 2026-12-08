//! A small built-in pattern set, in `.pat` text, so HATCH works without a pattern file.
//!
//! The names are the common ones that DXF files from other programs use. `SOLID` is not here: it
//! is a fill, not a line pattern.

use crate::pat::{PatDef, parse};

const PATTERNS: &str = "\
*ANSI31,Diagonal lines
45, 0,0, 0,3.175
*ANSI32,Diagonal lines, paired
45, 0,0, 0,9.525
45, 4.490,0, 0,9.525
*ANSI37,Crossed diagonals
45, 0,0, 0,3.175
135, 0,0, 0,3.175
*LINE,Horizontal lines
0, 0,0, 0,3.175
*NET,Square grid
0, 0,0, 0,3.175
90, 0,0, 0,3.175
*NET3,Triangle grid
0, 0,0, 0,3.175
60, 0,0, 0,3.175
120, 0,0, 0,3.175
*DOTS,Dotted grid
0, 0,0, 0,3.175, 0,-3.175
";

/// The names of the built-in patterns, plus `SOLID`.
pub const NAMES: &[&str] = &[
    "SOLID", "ANSI31", "ANSI32", "ANSI37", "LINE", "NET", "NET3", "DOTS",
];

/// The built-in pattern with this name (any case), or `None` for `SOLID` and unknown names.
#[must_use]
pub fn builtin(name: &str) -> Option<PatDef> {
    let up = name.trim().to_ascii_uppercase();
    parse(PATTERNS).ok()?.into_iter().find(|p| p.name == up)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_name_but_solid_parses() {
        for n in NAMES.iter().filter(|n| **n != "SOLID") {
            assert!(builtin(n).is_some(), "{n}");
        }
        assert!(builtin("solid").is_none());
        assert_eq!(builtin("ansi37").map(|p| p.lines.len()), Some(2));
    }
}
