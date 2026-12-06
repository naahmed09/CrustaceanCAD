//! mcad-plot: placeholder crate. See docs/ARCHITECTURE.md for its single responsibility.

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-plot";

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_is_set() {
        assert!(!super::CRATE_NAME.is_empty());
    }
}
