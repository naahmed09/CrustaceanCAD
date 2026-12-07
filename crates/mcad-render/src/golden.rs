//! Golden-image comparison with a tolerance (P3.9, harness only).
//!
//! Compares two RGBA buffers pixel by pixel. A pixel fails when any channel
//! differs by more than `tolerance`. A comparison passes when the share of
//! failing pixels is within `max_failing_fraction`. No golden images exist yet:
//! they need reference renders from a CAD application (ADR-0012).

/// Settings for one comparison.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GoldenTolerance {
    /// Largest allowed difference per channel, 0 to 255.
    pub per_channel: u8,
    /// Largest share of failing pixels that still passes, from 0.0 to 1.0.
    pub max_failing_fraction: f64,
}

/// The outcome of a comparison.
#[derive(Debug, Clone, PartialEq)]
pub struct GoldenReport {
    /// Pixels compared.
    pub pixels: usize,
    /// Pixels with a channel difference above the tolerance.
    pub failing: usize,
    /// Largest channel difference found anywhere.
    pub max_delta: u8,
    /// Whether the comparison passed.
    pub passed: bool,
}

/// Why two images cannot be compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoldenError {
    /// The images differ in size, or a buffer is not a whole number of RGBA pixels.
    SizeMismatch,
}

impl std::fmt::Display for GoldenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "images differ in size or are not whole RGBA buffers")
    }
}

impl std::error::Error for GoldenError {}

/// Compares two RGBA buffers of the same length.
///
/// # Errors
/// [`GoldenError::SizeMismatch`] when the lengths differ or are not a multiple of 4.
pub fn compare_rgba(
    actual: &[u8],
    expected: &[u8],
    tol: GoldenTolerance,
) -> Result<GoldenReport, GoldenError> {
    if actual.len() != expected.len() || actual.len() % 4 != 0 {
        return Err(GoldenError::SizeMismatch);
    }
    let pixels = actual.len() / 4;
    let mut failing = 0usize;
    let mut max_delta = 0u8;
    for (a, e) in actual.chunks_exact(4).zip(expected.chunks_exact(4)) {
        let mut worst = 0u8;
        for (x, y) in a.iter().zip(e.iter()) {
            worst = worst.max(x.abs_diff(*y));
        }
        max_delta = max_delta.max(worst);
        if worst > tol.per_channel {
            failing += 1;
        }
    }
    let fraction = if pixels == 0 {
        0.0
    } else {
        failing as f64 / pixels as f64
    };
    Ok(GoldenReport {
        pixels,
        failing,
        max_delta,
        passed: fraction <= tol.max_failing_fraction,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const STRICT: GoldenTolerance = GoldenTolerance {
        per_channel: 0,
        max_failing_fraction: 0.0,
    };

    #[test]
    fn identical_images_pass() {
        let img = vec![10u8; 16];
        let r = compare_rgba(&img, &img, STRICT).expect("same size");
        assert!(r.passed);
        assert_eq!((r.failing, r.max_delta, r.pixels), (0, 0, 4));
    }

    #[test]
    fn differences_within_tolerance_pass() {
        let a = vec![100u8; 8];
        let mut b = a.clone();
        b[0] = 103;
        let loose = GoldenTolerance {
            per_channel: 3,
            max_failing_fraction: 0.0,
        };
        let r = compare_rgba(&a, &b, loose).expect("same size");
        assert!(r.passed);
        assert_eq!(r.max_delta, 3);
    }

    #[test]
    fn failing_fraction_decides_the_result() {
        let a = vec![0u8; 16]; // four pixels
        let mut b = a.clone();
        b[0] = 255;
        let one_in_four = GoldenTolerance {
            per_channel: 0,
            max_failing_fraction: 0.25,
        };
        let r = compare_rgba(&a, &b, one_in_four).expect("same size");
        assert_eq!(r.failing, 1);
        assert!(r.passed);
        assert!(!compare_rgba(&a, &b, STRICT).expect("same size").passed);
    }

    #[test]
    fn mismatched_sizes_are_errors() {
        assert_eq!(
            compare_rgba(&[0; 8], &[0; 4], STRICT),
            Err(GoldenError::SizeMismatch)
        );
        assert_eq!(
            compare_rgba(&[0; 5], &[0; 5], STRICT),
            Err(GoldenError::SizeMismatch)
        );
    }
}
