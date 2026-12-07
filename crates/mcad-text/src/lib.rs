//! mcad-text: text parsing and layout helpers (P3.4, partial).
//!
//! Provides MTEXT inline code parsing and TEXT alignment offsets. SHX/SHP
//! fonts, TrueType shaping and MTEXT layout are not implemented yet. See the
//! P3.4 entry in `docs/STATUS.md`.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

pub mod align;
pub mod editor;
pub mod field;
pub mod mtext;
pub mod table;

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-text";

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert!(!super::CRATE_NAME.is_empty());
    }
}
