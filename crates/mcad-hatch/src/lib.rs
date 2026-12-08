//! mcad-hatch: hatch patterns and fills (P3.5, partial).
//!
//! Provides the `.pat` parser and pattern line generation clipped to boundaries,
//! with islands. Gradient fills are not implemented: [`Fill::Gradient`] is a
//! marker only, and the caller must handle it.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

pub mod builtin;
pub mod generate;
pub mod pat;

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-hatch";

/// How a hatch is filled.
#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    /// A named pattern from a `.pat` file.
    Pattern {
        /// Pattern name, upper-cased.
        name: String,
        /// Scale from the HATCH entity.
        scale: f64,
    },
    /// A solid fill in the current colour.
    Solid,
    /// A gradient fill. Not rendered yet; this marks the entity only.
    Gradient,
}

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert!(!super::CRATE_NAME.is_empty());
    }
}
