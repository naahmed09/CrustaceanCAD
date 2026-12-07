//! Pattern line generation clipped to a hatch boundary (P3.5).
//!
//! Each line family from a pattern is intersected with every boundary edge,
//! including island loops. Crossings are sorted along each line and paired up
//! by the even-odd rule, so islands are excluded without a separate pass.
//! Dash patterns are then applied along the inside intervals.

use mcad_geom::Point2;

/// Upper limit on generated segments, to keep a bad pattern from exhausting memory.
pub const MAX_SEGMENTS: usize = 5_000_000;

/// A generated segment in world coordinates.
pub type Segment = (Point2, Point2);

/// Why generation stopped early.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HatchError {
    /// The boundary has fewer than three vertices in a loop, or a non-finite coordinate.
    BadBoundary,
    /// The line spacing is zero, so the family never moves across the boundary.
    ZeroSpacing,
    /// The output would exceed [`MAX_SEGMENTS`].
    TooManySegments,
}

impl std::fmt::Display for HatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadBoundary => write!(f, "boundary loops need at least three finite vertices"),
            Self::ZeroSpacing => write!(f, "line family has zero spacing"),
            Self::TooManySegments => {
                write!(f, "hatch would produce more than {MAX_SEGMENTS} segments")
            }
        }
    }
}

impl std::error::Error for HatchError {}

/// Generates the clipped segments of one line family.
///
/// `loops` are closed polygons. Islands are simply more loops, and the even-odd rule handles them.
/// `angle_deg`, `base`, `offset` and `dashes` come from a [`crate::pat::PatLine`].
/// `scale` multiplies the offset and dash lengths (the HATCH scale).
///
/// # Errors
/// See [`HatchError`].
pub fn family_segments(
    loops: &[Vec<Point2>],
    angle_deg: f64,
    base: (f64, f64),
    offset: (f64, f64),
    dashes: &[f64],
    scale: f64,
) -> Result<Vec<Segment>, HatchError> {
    validate(loops)?;
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let theta = angle_deg.to_radians();
    let (sin, cos) = theta.sin_cos();
    let dir = (cos, sin);
    let normal = (-sin, cos);
    // Rotate the offset by the family angle, then scale it.
    let off = (
        (offset.0 * cos - offset.1 * sin) * scale,
        (offset.0 * sin + offset.1 * cos) * scale,
    );
    let row_step = off.0 * normal.0 + off.1 * normal.1;
    let along_shift = off.0 * dir.0 + off.1 * dir.1;
    if row_step.abs() < 1e-12 {
        return Err(HatchError::ZeroSpacing);
    }
    let base = (base.0 * scale, base.1 * scale);
    let base_n = base.0 * normal.0 + base.1 * normal.1;
    // Range of normal coordinates covered by the boundary.
    let (mut n_min, mut n_max) = (f64::INFINITY, f64::NEG_INFINITY);
    for lp in loops {
        for p in lp {
            let n = p.x * normal.0 + p.y * normal.1;
            n_min = n_min.min(n);
            n_max = n_max.max(n);
        }
    }
    let k_lo = ((n_min - base_n) / row_step).floor();
    let k_hi = ((n_max - base_n) / row_step).ceil();
    let rows = (k_hi - k_lo).abs();
    if !rows.is_finite() || rows > MAX_SEGMENTS as f64 {
        return Err(HatchError::TooManySegments);
    }

    let period: f64 = dashes.iter().map(|d| d.abs() * scale).sum();
    let mut out: Vec<Segment> = Vec::new();
    let mut k = k_lo;
    while k <= k_hi {
        // Origin of this row, in world coordinates.
        let row_n = base_n + k * row_step;
        // The point on this row nearest the world origin, shifted along the row by the base point.
        let base_t = base.0 * dir.0 + base.1 * dir.1;
        let origin = (
            normal.0 * row_n + dir.0 * base_t,
            normal.1 * row_n + dir.1 * base_t,
        );
        // Dash phase shift per row, from the offset's component along the line.
        let shift = k * along_shift;
        let intervals = crossings_along(loops, origin, dir);
        for pair in intervals.chunks(2) {
            let (Some(&a), Some(&b)) = (pair.first(), pair.get(1)) else {
                continue;
            };
            for (t0, t1) in dash_intervals(a, b, shift, dashes, scale, period) {
                let p0 = (origin.0 + dir.0 * t0, origin.1 + dir.1 * t0);
                let p1 = (origin.0 + dir.0 * t1, origin.1 + dir.1 * t1);
                out.push((Point2::new(p0.0, p0.1), Point2::new(p1.0, p1.1)));
                if out.len() > MAX_SEGMENTS {
                    return Err(HatchError::TooManySegments);
                }
            }
        }
        k += 1.0;
    }
    Ok(out)
}

fn validate(loops: &[Vec<Point2>]) -> Result<(), HatchError> {
    for lp in loops {
        if lp.len() < 3 {
            return Err(HatchError::BadBoundary);
        }
        if lp.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return Err(HatchError::BadBoundary);
        }
    }
    Ok(())
}

/// Parameters `t` along `dir` from `origin` where the infinite line crosses a loop edge, sorted.
fn crossings_along(loops: &[Vec<Point2>], origin: (f64, f64), dir: (f64, f64)) -> Vec<f64> {
    let mut ts = Vec::new();
    for lp in loops {
        let n = lp.len();
        for i in 0..n {
            let (Some(a), Some(b)) = (lp.get(i), lp.get((i + 1) % n)) else {
                continue;
            };
            // Solve origin + t*dir = a + s*(b - a) for t and s.
            let ex = b.x - a.x;
            let ey = b.y - a.y;
            let denom = dir.0 * ey - dir.1 * ex;
            if denom.abs() < 1e-15 {
                continue; // parallel: no proper crossing
            }
            let qx = a.x - origin.0;
            let qy = a.y - origin.1;
            // Solve t*dir - s*e = q, where q = a - origin. Cramer's rule gives
            // the determinant as -denom, which is why both results are negated.
            let s = -(dir.0 * qy - dir.1 * qx) / denom;
            // Half-open rule on s so a vertex shared by two edges is counted once.
            if (0.0..1.0).contains(&s) {
                let t = -(ex * qy - ey * qx) / denom;
                ts.push(t);
            }
        }
    }
    ts.sort_by(|x, y| x.total_cmp(y));
    ts
}

/// The dash-on intervals inside `[a, b]` for a dash cycle starting at `shift`.
fn dash_intervals(
    a: f64,
    b: f64,
    shift: f64,
    dashes: &[f64],
    scale: f64,
    period: f64,
) -> Vec<(f64, f64)> {
    if b <= a {
        return Vec::new();
    }
    if dashes.is_empty() || period <= 0.0 {
        return vec![(a, b)];
    }
    let mut out = Vec::new();
    let first = ((a - shift) / period).floor();
    let last = ((b - shift) / period).ceil();
    let mut cycle = first;
    while cycle <= last {
        let mut c = cycle * period + shift;
        for d in dashes {
            let len = d.abs() * scale;
            if *d > 0.0 {
                let lo = c.max(a);
                let hi = (c + len).min(b);
                if hi > lo {
                    out.push((lo, hi));
                }
            }
            c += len;
        }
        cycle += 1.0;
    }
    out
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Point2> {
        vec![
            Point2::new(x0, y0),
            Point2::new(x1, y0),
            Point2::new(x1, y1),
            Point2::new(x0, y1),
        ]
    }

    fn total_length(segs: &[Segment]) -> f64 {
        segs.iter()
            .map(|(a, b)| ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt())
            .sum()
    }

    #[test]
    fn horizontal_lines_fill_a_square() {
        // Rows at y = 0.5, 1.5, ..., 9.5 (off the edges, where crossings are degenerate).
        let loops = vec![square(0.0, 0.0, 10.0, 10.0)];
        let segs = family_segments(&loops, 0.0, (0.0, 0.5), (0.0, 1.0), &[], 1.0).expect("ok");
        assert_eq!(segs.len(), 10);
        assert!((total_length(&segs) - 100.0).abs() < 1e-9);
    }

    #[test]
    fn islands_are_excluded() {
        let loops = vec![square(0.0, 0.0, 10.0, 10.0), square(3.0, 3.0, 7.0, 7.0)];
        let segs = family_segments(&loops, 0.0, (0.0, 0.5), (0.0, 1.0), &[], 1.0).expect("ok");
        // Rows 3.5, 4.5, 5.5 and 6.5 cross the island (width 4); the other six rows span the full width of 10.
        let inside = 6.0 * 10.0 + 4.0 * (10.0 - 4.0);
        assert!((total_length(&segs) - inside).abs() < 1e-9);
    }

    #[test]
    fn dashes_split_the_lines() {
        // One row at y = 0.5 across a 10-unit strip. Dashes of 1 on, 1 off give five dashes.
        let loops = vec![square(0.0, 0.0, 10.0, 1.0)];
        let solid = family_segments(&loops, 0.0, (0.0, 0.5), (0.0, 5.0), &[], 1.0).expect("ok");
        let dashed =
            family_segments(&loops, 0.0, (0.0, 0.5), (0.0, 5.0), &[1.0, -1.0], 1.0).expect("ok");
        assert!((total_length(&solid) - 10.0).abs() < 1e-9);
        assert_eq!(dashed.len(), 5);
        assert!((total_length(&dashed) - 5.0).abs() < 1e-9);
    }

    #[test]
    fn zero_spacing_is_an_error() {
        let loops = vec![square(0.0, 0.0, 1.0, 1.0)];
        assert_eq!(
            family_segments(&loops, 45.0, (0.0, 0.0), (1.0, 0.0), &[], 1.0).err(),
            Some(HatchError::ZeroSpacing)
        );
    }

    #[test]
    fn short_loops_are_rejected() {
        let loops = vec![vec![Point2::new(0.0, 0.0), Point2::new(1.0, 1.0)]];
        assert_eq!(
            family_segments(&loops, 0.0, (0.0, 0.0), (0.0, 1.0), &[], 1.0).err(),
            Some(HatchError::BadBoundary)
        );
    }

    #[test]
    fn scale_changes_spacing() {
        let loops = vec![square(0.0, 0.0, 10.0, 10.0)];
        // Scale 2 doubles the spacing to 2 and the base to y = 1, so rows fall at 1, 3, 5, 7 and 9.
        let coarse = family_segments(&loops, 0.0, (0.0, 0.5), (0.0, 1.0), &[], 2.0).expect("ok");
        assert_eq!(coarse.len(), 5);
    }
}
