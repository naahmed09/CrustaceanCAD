//! DIMANGULAR: the angle between two rays from a vertex, drawn as extension lines, an arc and a
//! label.

use mcad_geom::{LineSeg, Point2, Vector2};

use crate::{DimBlock, DimError, Piece};

/// Length of each short arc piece, in radians.
const STEP: f64 = std::f64::consts::PI / 36.0;

/// The angle at `vertex` from the ray through `first` to the ray through `second`, measured
/// counter-clockwise and always the smaller (at most 180 degrees) one. The dimension arc passes
/// through `arc_at`. `text_height` sizes the label and the arrowheads.
///
/// # Errors
/// [`DimError::CoincidentPoints`] when a ray has no direction or `arc_at` is the vertex, and
/// [`DimError::BadRadius`] when the rays are parallel.
pub fn angular(
    vertex: Point2,
    first: Point2,
    second: Point2,
    arc_at: Point2,
    text_height: f64,
    decimals: usize,
) -> Result<DimBlock, DimError> {
    let dir = |p: Point2| Vector2::new(p.x - vertex.x, p.y - vertex.y);
    let (d1, d2, da) = (dir(first), dir(second), dir(arc_at));
    let (l1, l2, radius) = (d1.length(), d2.length(), da.length());
    if l1 == 0.0 || l2 == 0.0 || radius == 0.0 {
        return Err(DimError::CoincidentPoints);
    }
    let mut a1 = d1.y.atan2(d1.x);
    let mut a2 = d2.y.atan2(d2.x);
    // Order the rays so the sweep from a1 to a2 is counter-clockwise and under 180 degrees.
    let mut sweep = (a2 - a1).rem_euclid(std::f64::consts::TAU);
    let (mut e1, mut e2) = (l1, l2);
    if sweep > std::f64::consts::PI {
        std::mem::swap(&mut a1, &mut a2);
        std::mem::swap(&mut e1, &mut e2);
        sweep = std::f64::consts::TAU - sweep;
    }
    if sweep < 1e-9 || (std::f64::consts::PI - sweep).abs() < 1e-9 {
        return Err(DimError::BadRadius);
    }
    let at = |a: f64, r: f64| Point2::new(vertex.x + r * a.cos(), vertex.y + r * a.sin());
    let gap = text_height * 0.25;
    let mut pieces = Vec::new();
    // Extension lines run from near the picked points to just past the arc.
    for (a, e) in [(a1, e1), (a2, e2)] {
        let from = at(a, if e < radius { e + gap } else { radius - gap });
        pieces.push(Piece::Line(LineSeg {
            a: from,
            b: at(a, radius + gap),
        }));
    }
    // The arc, as short straight pieces.
    let n = (sweep / STEP).ceil().max(2.0);
    let count = n as usize;
    let mut prev = at(a1, radius);
    for i in 1..=count {
        let next = at(a1 + sweep * (i as f64) / n, radius);
        pieces.push(Piece::Line(LineSeg { a: prev, b: next }));
        prev = next;
    }
    // Arrowheads at both ends, pointing along the arc.
    let size = text_height;
    let tang = |a: f64| Vector2::new(-a.sin(), a.cos());
    for (a, sign) in [(a1, 1.0), (a2, -1.0)] {
        let tip = at(a, radius);
        let t = tang(a);
        let inward = Vector2::new(t.x * sign, t.y * sign);
        let base = tip + inward * size;
        let side = Vector2::new(-inward.y, inward.x);
        let half = size / 6.0;
        pieces.push(Piece::Arrow([tip, base + side * half, base + side * -half]));
    }
    let mid = a1 + sweep / 2.0;
    let measurement = sweep.to_degrees();
    pieces.push(Piece::Text {
        at: at(mid, radius + gap + text_height * 0.6),
        value: format!("{measurement:.decimals$}\u{b0}"),
        height: text_height,
        rotation_deg: 0.0,
    });
    Ok(DimBlock {
        pieces,
        measurement,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point2 {
        Point2::new(x, y)
    }

    #[test]
    fn a_right_angle_measures_ninety() {
        let b = angular(p(0.0, 0.0), p(10.0, 0.0), p(0.0, 10.0), p(5.0, 5.0), 1.0, 0);
        assert!(b.is_ok_and(|b| (b.measurement - 90.0).abs() < 1e-9));
    }

    #[test]
    fn the_smaller_angle_is_taken_whichever_way_the_rays_are_given() {
        let b = angular(p(0.0, 0.0), p(0.0, 10.0), p(10.0, 0.0), p(5.0, 5.0), 1.0, 1);
        let has_label = b.is_ok_and(|b| {
            b.pieces
                .iter()
                .any(|pc| matches!(pc, Piece::Text { value, .. } if value == "90.0\u{b0}"))
        });
        assert!(has_label);
    }

    #[test]
    fn parallel_rays_and_a_coincident_point_are_errors() {
        assert_eq!(
            angular(p(0.0, 0.0), p(1.0, 0.0), p(2.0, 0.0), p(1.0, 1.0), 1.0, 1).err(),
            Some(DimError::BadRadius)
        );
        assert_eq!(
            angular(p(0.0, 0.0), p(1.0, 0.0), p(0.0, 1.0), p(0.0, 0.0), 1.0, 1).err(),
            Some(DimError::CoincidentPoints)
        );
    }
}
