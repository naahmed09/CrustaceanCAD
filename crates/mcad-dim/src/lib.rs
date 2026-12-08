//! mcad-dim: dimension block generation (P6.2, partial).
//!
//! Each function returns a dimension as a block of pieces: lines, filled arrowheads
//! and a text label. The geometry is built from the public conventions for
//! dimensioning (extension lines start at an offset from the feature and run past the
//! dimension line; arrowheads sit on the dimension line ends; the label sits above the
//! middle of the dimension line). **None of it is validated against a reference application.** The
//! exact arrow shape, text placement and offsets must be checked against blocks from a
//! reference application, which needs reference files.
//!
//! Done: linear (horizontal, vertical, rotated and aligned), radial and diameter.
//! Associativity and baseline and continue are in [`chain`] (P6.3, partial).
//! Leaders and multileaders are in [`leader`] (P6.4, partial).
//! Not done: angular, ordinate, arc length and jogged; QDIM; reading the parameters
//! from `mcad-db::dimstyle`.

pub mod angular;
pub mod chain;
pub mod leader;

use mcad_geom::{LineSeg, Point2, Vector2};

/// Crate identifier, used by smoke tests and diagnostics.
pub const CRATE_NAME: &str = "mcad-dim";

/// Geometry parameters, in drawing units. Defaults are unverified (see the crate notes).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DimParams {
    /// Arrowhead length (DIMASZ).
    pub arrow_size: f64,
    /// Gap between the feature point and the start of an extension line (DIMEXO).
    pub ext_offset: f64,
    /// How far an extension line runs past the dimension line (DIMEXE).
    pub ext_extension: f64,
    /// Gap between the dimension line and the text (DIMGAP).
    pub text_gap: f64,
    /// Text height (DIMTXT).
    pub text_height: f64,
    /// Decimal places in the label (DIMDEC).
    pub decimals: usize,
}

impl Default for DimParams {
    fn default() -> Self {
        Self {
            arrow_size: 0.18,
            ext_offset: 0.0625,
            ext_extension: 0.18,
            text_gap: 0.09,
            text_height: 0.18,
            decimals: 4,
        }
    }
}

/// One piece of a dimension block.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// A straight line (dimension line, extension line, leader).
    Line(LineSeg),
    /// A filled arrowhead, as its three corners.
    Arrow([Point2; 3]),
    /// A text label: its anchor (middle of the text), its text and its rotation in degrees.
    Text {
        /// Anchor point at the middle of the text.
        at: Point2,
        /// The label.
        value: String,
        /// Text height.
        height: f64,
        /// Rotation in degrees, counter-clockwise.
        rotation_deg: f64,
    },
}

/// A generated dimension: its pieces and the value it measures.
#[derive(Debug, Clone, PartialEq)]
pub struct DimBlock {
    /// The pieces, in creation order.
    pub pieces: Vec<Piece>,
    /// The measured value (length or radius or diameter).
    pub measurement: f64,
}

/// Errors from dimension generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DimError {
    /// The two feature points are the same, so there is no direction to measure along.
    CoincidentPoints,
    /// The radius is not positive.
    BadRadius,
    /// Too few points for the leader kind.
    TooFewPoints,
}

impl std::fmt::Display for DimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CoincidentPoints => write!(f, "the two points coincide"),
            Self::BadRadius => write!(f, "the radius must be positive"),
            Self::TooFewPoints => write!(f, "too few points for this leader"),
        }
    }
}

impl std::error::Error for DimError {}

fn unit_perp(u: Vector2) -> Vector2 {
    Vector2::new(-u.y, u.x)
}

fn arrow(tip: Point2, inward: Vector2, params: &DimParams) -> Piece {
    let half = params.arrow_size / 6.0;
    let base = tip + inward * params.arrow_size;
    let side = unit_perp(inward);
    Piece::Arrow([tip, base + side * half, base + side * -half])
}

fn label(value: f64, decimals: usize, prefix: &str) -> String {
    format!("{prefix}{value:.decimals$}")
}

fn text_rotation(u: Vector2) -> f64 {
    let deg = u.y.atan2(u.x).to_degrees();
    // Keep text readable: never upside down.
    if deg > 90.0 {
        deg - 180.0
    } else if deg <= -90.0 {
        deg + 180.0
    } else {
        deg
    }
}

/// A linear dimension between two feature points, measured along `direction` (a
/// vector; pass the feature's own direction for an aligned dimension, or (1,0) or (0,1)
/// for horizontal or vertical). `dim_point` sets where the dimension line sits: its
/// perpendicular distance from the feature points.
///
/// # Errors
/// [`DimError::CoincidentPoints`] when the points coincide or the direction is zero.
pub fn linear(
    p1: Point2,
    p2: Point2,
    direction: Vector2,
    dim_point: Point2,
    params: &DimParams,
) -> Result<DimBlock, DimError> {
    if p1 == p2 {
        return Err(DimError::CoincidentPoints);
    }
    let len = direction.length();
    if len == 0.0 || !len.is_finite() {
        return Err(DimError::CoincidentPoints);
    }
    let u = Vector2::new(direction.x / len, direction.y / len);
    let n = unit_perp(u);
    let offset = (dim_point - p1).dot(n);
    let s1 = (p1 - Point2::new(0.0, 0.0)).dot(u);
    let s2 = (p2 - Point2::new(0.0, 0.0)).dot(u);
    let (lo, hi) = if s1 <= s2 { (s1, s2) } else { (s2, s1) };
    let measurement = hi - lo;

    let at = |s: f64, along: f64| {
        // Point at coordinate s along u and `along` along n, relative to the origin.
        Point2::new(0.0, 0.0) + u * s + n * along
    };
    let ext_start = |p: Point2| p + n * (offset.signum() * params.ext_offset);
    let ext_end = |p: Point2| p + n * (offset + offset.signum() * params.ext_extension);

    let dim_a = at(lo, offset);
    let dim_b = at(hi, offset);
    let mut pieces = Vec::with_capacity(6);
    pieces.push(Piece::Line(LineSeg {
        a: ext_start(p1),
        b: ext_end(p1),
    }));
    pieces.push(Piece::Line(LineSeg {
        a: ext_start(p2),
        b: ext_end(p2),
    }));
    pieces.push(Piece::Line(LineSeg { a: dim_a, b: dim_b }));
    pieces.push(arrow(dim_a, u, params));
    pieces.push(arrow(dim_b, u * -1.0, params));
    let mid = at((lo + hi) / 2.0, offset + params.text_gap);
    pieces.push(Piece::Text {
        at: mid,
        value: label(measurement, params.decimals, ""),
        height: params.text_height,
        rotation_deg: text_rotation(u),
    });
    Ok(DimBlock {
        pieces,
        measurement,
    })
}

/// A radius dimension: a leader from the centre to the circle at `angle_deg`, with an
/// arrowhead on the circle and the label "R" plus the radius.
///
/// # Errors
/// [`DimError::BadRadius`] when the radius is not positive.
pub fn radial(
    center: Point2,
    radius: f64,
    angle_deg: f64,
    params: &DimParams,
) -> Result<DimBlock, DimError> {
    if radius <= 0.0 || !radius.is_finite() {
        return Err(DimError::BadRadius);
    }
    let a = angle_deg.to_radians();
    let dir = Vector2::new(a.cos(), a.sin());
    let on_circle = center + dir * radius;
    let tip_out = on_circle + dir * params.arrow_size;
    let pieces = vec![
        Piece::Line(LineSeg {
            a: center,
            b: on_circle,
        }),
        arrow(on_circle, dir * -1.0, params),
        Piece::Text {
            at: tip_out + dir * params.text_gap,
            value: label(radius, params.decimals, "R"),
            height: params.text_height,
            rotation_deg: text_rotation(Vector2::new(dir.x, dir.y)),
        },
    ];
    Ok(DimBlock {
        pieces,
        measurement: radius,
    })
}

/// A diameter dimension: a line through the centre at `angle_deg`, arrowheads on both
/// circle ends, and the label "Ø" plus the diameter.
///
/// # Errors
/// [`DimError::BadRadius`] when the radius is not positive.
pub fn diameter(
    center: Point2,
    radius: f64,
    angle_deg: f64,
    params: &DimParams,
) -> Result<DimBlock, DimError> {
    if radius <= 0.0 || !radius.is_finite() {
        return Err(DimError::BadRadius);
    }
    let a = angle_deg.to_radians();
    let dir = Vector2::new(a.cos(), a.sin());
    let end_a = center + dir * radius;
    let end_b = center + dir * -radius;
    let pieces = vec![
        Piece::Line(LineSeg { a: end_b, b: end_a }),
        arrow(end_a, dir * -1.0, params),
        arrow(end_b, dir, params),
        Piece::Text {
            at: end_a + dir * (params.arrow_size + params.text_gap),
            value: label(2.0 * radius, params.decimals, "\u{00D8}"),
            height: params.text_height,
            rotation_deg: text_rotation(dir),
        },
    ];
    Ok(DimBlock {
        pieces,
        measurement: 2.0 * radius,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn near(a: Point2, b: Point2) -> bool {
        close(a.x, b.x) && close(a.y, b.y)
    }

    fn lines(block: &DimBlock) -> Vec<LineSeg> {
        block
            .pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Line(s) => Some(*s),
                _ => None,
            })
            .collect()
    }

    fn label_of(block: &DimBlock) -> String {
        block
            .pieces
            .iter()
            .find_map(|p| match p {
                Piece::Text { value, .. } => Some(value.clone()),
                _ => None,
            })
            .expect("a label")
    }

    #[test]
    fn horizontal_linear_has_extension_lines_a_dimension_line_and_two_arrows() {
        let p = DimParams::default();
        let b = linear(
            Point2::new(0.0, 0.0),
            Point2::new(10.0, 0.0),
            Vector2::new(1.0, 0.0),
            Point2::new(5.0, 3.0),
            &p,
        )
        .expect("block");
        assert!(close(b.measurement, 10.0));
        let ls = lines(&b);
        assert_eq!(ls.len(), 3);
        // Dimension line sits at y = 3 and spans the feature points.
        let dim = ls[2];
        assert!(near(dim.a, Point2::new(0.0, 3.0)));
        assert!(near(dim.b, Point2::new(10.0, 3.0)));
        // Extension lines start at the offset and run past the dimension line.
        assert!(near(ls[0].a, Point2::new(0.0, 0.0625)));
        assert!(near(ls[0].b, Point2::new(0.0, 3.18)));
        let arrows = b
            .pieces
            .iter()
            .filter(|p| matches!(p, Piece::Arrow(_)))
            .count();
        assert_eq!(arrows, 2);
        assert_eq!(label_of(&b), "10.0000");
    }

    #[test]
    fn a_dimension_on_the_other_side_flips_the_extension_lines() {
        let p = DimParams::default();
        let b = linear(
            Point2::new(0.0, 0.0),
            Point2::new(10.0, 0.0),
            Vector2::new(1.0, 0.0),
            Point2::new(5.0, -3.0),
            &p,
        )
        .expect("block");
        let ls = lines(&b);
        assert!(near(ls[2].a, Point2::new(0.0, -3.0)));
        assert!(near(ls[0].a, Point2::new(0.0, -0.0625)));
        assert!(near(ls[0].b, Point2::new(0.0, -3.18)));
    }

    #[test]
    fn an_aligned_dimension_measures_along_the_feature() {
        let p = DimParams::default();
        // A 3-4-5 feature: length 5, measured along its own direction.
        let p1 = Point2::new(0.0, 0.0);
        let p2 = Point2::new(3.0, 4.0);
        let b = linear(p1, p2, p2 - p1, Point2::new(0.0, 0.0), &p).expect("block");
        assert!(close(b.measurement, 5.0));
        assert_eq!(label_of(&b), "5.0000");
    }

    #[test]
    fn coincident_points_are_an_error() {
        let p = DimParams::default();
        let a = Point2::new(1.0, 1.0);
        assert_eq!(
            linear(a, a, Vector2::new(1.0, 0.0), a, &p),
            Err(DimError::CoincidentPoints)
        );
    }

    #[test]
    fn text_is_never_upside_down() {
        let p = DimParams::default();
        let b = linear(
            Point2::new(0.0, 0.0),
            Point2::new(-10.0, 0.0),
            Vector2::new(-1.0, 0.0),
            Point2::new(-5.0, 2.0),
            &p,
        )
        .expect("block");
        let rot = b
            .pieces
            .iter()
            .find_map(|p| match p {
                Piece::Text { rotation_deg, .. } => Some(*rotation_deg),
                _ => None,
            })
            .expect("text");
        assert!(close(rot, 0.0));
    }

    #[test]
    fn radius_leader_ends_on_the_circle_with_r_label() {
        let p = DimParams::default();
        let b = radial(Point2::new(1.0, 1.0), 2.0, 0.0, &p).expect("block");
        let leader = lines(&b)[0];
        assert!(near(leader.a, Point2::new(1.0, 1.0)));
        assert!(near(leader.b, Point2::new(3.0, 1.0)));
        assert_eq!(label_of(&b), "R2.0000");
        assert!(radial(Point2::new(0.0, 0.0), 0.0, 0.0, &p).is_err());
    }

    #[test]
    fn diameter_spans_the_circle_with_two_arrows() {
        let p = DimParams::default();
        let b = diameter(Point2::new(0.0, 0.0), 2.0, 90.0, &p).expect("block");
        assert!(close(b.measurement, 4.0));
        let line = lines(&b)[0];
        assert!(near(line.a, Point2::new(0.0, -2.0)));
        assert!(near(line.b, Point2::new(0.0, 2.0)));
        assert_eq!(
            b.pieces
                .iter()
                .filter(|p| matches!(p, Piece::Arrow(_)))
                .count(),
            2
        );
        assert!(label_of(&b).starts_with('\u{00D8}'));
    }

    #[test]
    fn crate_name_is_set() {
        assert!(!CRATE_NAME.is_empty());
    }
}
