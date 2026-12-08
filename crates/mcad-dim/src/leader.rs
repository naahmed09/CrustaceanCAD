//! Leaders and multileaders (P6.4, partial).
//!
//! - [`leader`] draws a LEADER: a polyline from a point on the feature, with an
//!   arrowhead at its first point, ending at the annotation.
//! - [`multileader`] draws a MLEADER: one or more arrow points, each with a straight
//!   leader to a shared landing, and a short horizontal landing beside the text.
//!
//! Geometry follows the public conventions and is **unvalidated against a reference application**. The
//! landing length, gap and arrow size must be checked against a reference application,
//! which needs reference files.
//!
//! Not done: LEADER and MLEADER command prompts, MLEADERSTYLE as stored style records
//! (see [`LeaderStyle`] for the parameters), spline leaders, block content in
//! multileaders, and collecting leader text from MTEXT.

use mcad_geom::{LineSeg, Point2, Vector2};

use crate::{DimBlock, DimError, Piece};

/// Leader parameters, in drawing units. Defaults are unverified.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LeaderStyle {
    /// Arrowhead length.
    pub arrow_size: f64,
    /// Length of the horizontal landing beside the text.
    pub landing: f64,
    /// Gap between the landing and the text.
    pub text_gap: f64,
    /// Text height.
    pub text_height: f64,
}

impl Default for LeaderStyle {
    fn default() -> Self {
        Self {
            arrow_size: 0.18,
            landing: 0.36,
            text_gap: 0.09,
            text_height: 0.18,
        }
    }
}

fn arrow_at(tip: Point2, toward: Point2, size: f64) -> Option<Piece> {
    let d = Vector2::new(toward.x - tip.x, toward.y - tip.y);
    let len = d.length();
    if len == 0.0 || !len.is_finite() {
        return None;
    }
    let u = Vector2::new(d.x / len, d.y / len);
    let half = size / 6.0;
    let side = Vector2::new(-u.y, u.x);
    let base = tip + u * size;
    Some(Piece::Arrow([tip, base + side * half, base + side * -half]))
}

/// A LEADER: the polyline through `points`, with an arrowhead on the first point.
///
/// # Errors
/// [`DimError::TooFewPoints`] for fewer than two points, or
/// [`DimError::CoincidentPoints`] when the first two points are the same.
pub fn leader(points: &[Point2], style: &LeaderStyle) -> Result<DimBlock, DimError> {
    if points.len() < 2 {
        return Err(DimError::TooFewPoints);
    }
    let mut pieces = Vec::with_capacity(points.len());
    for pair in points.windows(2) {
        if let [a, b] = pair {
            if a == b {
                return Err(DimError::CoincidentPoints);
            }
            pieces.push(Piece::Line(LineSeg { a: *a, b: *b }));
        }
    }
    let first = points.first().copied().ok_or(DimError::TooFewPoints)?;
    let second = points.get(1).copied().ok_or(DimError::TooFewPoints)?;
    if let Some(arrow) = arrow_at(first, second, style.arrow_size) {
        pieces.push(arrow);
    }
    Ok(DimBlock {
        pieces,
        measurement: 0.0,
    })
}

/// A MLEADER: each arrow point gets a straight leader to the landing point `anchor`.
/// A landing runs right from `anchor`, and the text sits after it.
///
/// # Errors
/// [`DimError::TooFewPoints`] when there are no arrow points.
pub fn multileader(
    arrows: &[Point2],
    anchor: Point2,
    text: &str,
    style: &LeaderStyle,
) -> Result<DimBlock, DimError> {
    if arrows.is_empty() {
        return Err(DimError::TooFewPoints);
    }
    let mut pieces = Vec::with_capacity(arrows.len() * 2 + 2);
    for &tip in arrows {
        if tip == anchor {
            return Err(DimError::CoincidentPoints);
        }
        pieces.push(Piece::Line(LineSeg { a: tip, b: anchor }));
        if let Some(arrow) = arrow_at(tip, anchor, style.arrow_size) {
            pieces.push(arrow);
        }
    }
    let landing_end = anchor + Vector2::new(style.landing, 0.0);
    pieces.push(Piece::Line(LineSeg {
        a: anchor,
        b: landing_end,
    }));
    pieces.push(Piece::Text {
        at: landing_end + Vector2::new(style.text_gap, style.text_height / 2.0),
        value: text.to_string(),
        height: style.text_height,
        rotation_deg: 0.0,
    });
    Ok(DimBlock {
        pieces,
        measurement: 0.0,
    })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn leader_has_one_segment_per_pair_and_an_arrow_on_the_first_point() {
        let s = LeaderStyle::default();
        let b = leader(
            &[
                Point2::new(0.0, 0.0),
                Point2::new(2.0, 0.0),
                Point2::new(2.0, 3.0),
            ],
            &s,
        )
        .expect("leader");
        let lines = b
            .pieces
            .iter()
            .filter(|p| matches!(p, Piece::Line(_)))
            .count();
        assert_eq!(lines, 2);
        let Some(Piece::Arrow(tri)) = b.pieces.last() else {
            panic!("arrow expected last");
        };
        assert_eq!(tri[0], Point2::new(0.0, 0.0));
        // The arrow body points back along the first segment, toward +x.
        assert!(tri[1].x > 0.0 && tri[2].x > 0.0);
    }

    #[test]
    fn leader_needs_two_distinct_points() {
        let s = LeaderStyle::default();
        assert_eq!(
            leader(&[Point2::new(0.0, 0.0)], &s),
            Err(DimError::TooFewPoints)
        );
        assert_eq!(
            leader(&[Point2::new(1.0, 1.0), Point2::new(1.0, 1.0)], &s),
            Err(DimError::CoincidentPoints)
        );
    }

    #[test]
    fn multileader_joins_every_arrow_to_one_landing_with_the_text() {
        let s = LeaderStyle::default();
        let anchor = Point2::new(10.0, 5.0);
        let b = multileader(
            &[Point2::new(0.0, 0.0), Point2::new(0.0, 10.0)],
            anchor,
            "SEE DETAIL 3",
            &s,
        )
        .expect("multileader");
        let lines: Vec<LineSeg> = b
            .pieces
            .iter()
            .filter_map(|p| match p {
                Piece::Line(l) => Some(*l),
                _ => None,
            })
            .collect();
        // Two leaders and the landing.
        assert_eq!(lines.len(), 3);
        assert!(lines[0].b == anchor && lines[1].b == anchor);
        assert!(close(lines[2].b.x - anchor.x, s.landing));
        let text = b
            .pieces
            .iter()
            .find_map(|p| match p {
                Piece::Text { value, at, .. } => Some((value.clone(), *at)),
                _ => None,
            })
            .expect("text");
        assert_eq!(text.0, "SEE DETAIL 3");
        assert!(text.1.x > anchor.x + s.landing);
    }

    #[test]
    fn multileader_needs_an_arrow_and_a_distinct_anchor() {
        let s = LeaderStyle::default();
        assert_eq!(
            multileader(&[], Point2::new(0.0, 0.0), "X", &s),
            Err(DimError::TooFewPoints)
        );
        assert_eq!(
            multileader(&[Point2::new(0.0, 0.0)], Point2::new(0.0, 0.0), "X", &s),
            Err(DimError::CoincidentPoints)
        );
    }
}
