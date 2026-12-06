//! Explicit tolerances. Never global: callers pass the tolerance they need.

/// Distances at or below these values are treated as equal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tolerance {
    /// Largest distance between two points that still count as the same point.
    pub point: f64,
    /// Largest difference between two vector lengths that still counts as equal.
    pub vector: f64,
}

impl Default for Tolerance {
    /// Matches the common default of 1e-9 in drawing units.
    fn default() -> Self {
        Self {
            point: 1e-9,
            vector: 1e-9,
        }
    }
}

impl Tolerance {
    /// Returns true when two scalars differ by no more than the vector tolerance.
    pub fn scalars_equal(&self, a: f64, b: f64) -> bool {
        (a - b).abs() <= self.vector
    }
}
