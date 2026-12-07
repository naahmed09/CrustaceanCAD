//! Geometric modify commands on lines, circles and arcs (P5.7, partial).
//!
//! OFFSET (lines, circles, arcs), FILLET and CHAMFER between two lines, TRIM and
//! EXTEND of a line to a boundary line, and BREAK of a line are implemented with
//! exact geometry.
//!
//! Choice of kept side: for FILLET and CHAMFER, the kept part of each line is
//! the part from the corner toward its far endpoint. This is our rule and needs
//! checking against a reference application. Polyline and spline offsets, PEDIT
//! and SPLINEDIT need entity types the model does not have yet.

use std::f64::consts::{PI, TAU};

use mcad_db::Entity;
use mcad_geom::{Arc2, LineSeg, Point2};

/// Why a geometric modify could not be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeomError {
    /// The two lines are parallel, so they do not meet.
    Parallel,
    /// The offset or fillet would give a zero or negative radius.
    BadRadius,
    /// A fillet or chamfer is longer than the line it trims.
    TooLong,
    /// The point is not on the line it should split or trim.
    NotOnLine,
    /// The entity kind is not supported by this command.
    Unsupported,
}

impl std::fmt::Display for GeomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Parallel => "the lines are parallel",
            Self::BadRadius => "the radius would not be positive",
            Self::TooLong => "the fillet or chamfer is longer than the line",
            Self::NotOnLine => "the point is not on the line",
            Self::Unsupported => "this entity type is not supported yet",
        };
        write!(f, "{text}")
    }
}

impl std::error::Error for GeomError {}

fn sub(a: Point2, b: Point2) -> (f64, f64) {
    (a.x - b.x, a.y - b.y)
}

fn len(v: (f64, f64)) -> f64 {
    v.0.hypot(v.1)
}

fn unit(v: (f64, f64)) -> Option<(f64, f64)> {
    let l = len(v);
    (l > 1e-12).then(|| (v.0 / l, v.1 / l))
}

fn at(p: Point2, v: (f64, f64), t: f64) -> Point2 {
    Point2::new(p.x + v.0 * t, p.y + v.1 * t)
}

/// Where the infinite lines through two segments meet.
#[must_use]
pub fn intersect_infinite(a: LineSeg, b: LineSeg) -> Option<Point2> {
    let d1 = sub(a.b, a.a);
    let d2 = sub(b.b, b.a);
    let denom = d1.0 * d2.1 - d1.1 * d2.0;
    if denom.abs() < 1e-12 {
        return None;
    }
    let w = sub(b.a, a.a);
    let t = (w.0 * d2.1 - w.1 * d2.0) / denom;
    Some(at(a.a, d1, t))
}

/// OFFSET of a line by `distance`, on the side that `side` lies on.
#[must_use]
pub fn offset_line(seg: LineSeg, distance: f64, side: Point2) -> Option<LineSeg> {
    let d = sub(seg.b, seg.a);
    let n = unit((-d.1, d.0))?;
    let s = sub(side, seg.a);
    let sign = if s.0 * n.0 + s.1 * n.1 < 0.0 {
        -1.0
    } else {
        1.0
    };
    let shift = (n.0 * distance * sign, n.1 * distance * sign);
    Some(LineSeg {
        a: Point2::new(seg.a.x + shift.0, seg.a.y + shift.1),
        b: Point2::new(seg.b.x + shift.0, seg.b.y + shift.1),
    })
}

/// OFFSET of a circle or arc: the radius grows when `side` is outside it, and shrinks otherwise.
///
/// # Errors
/// [`GeomError::BadRadius`] if the result would not be positive, [`GeomError::Unsupported`] for other entities.
pub fn offset_round(entity: &Entity, distance: f64, side: Point2) -> Result<Entity, GeomError> {
    let (center, radius) = match entity {
        Entity::Circle(c) => (c.center, c.radius),
        Entity::Arc { arc, .. } => (arc.center, arc.radius),
        _ => return Err(GeomError::Unsupported),
    };
    let outside = len(sub(side, center)) > radius;
    let r = if outside {
        radius + distance
    } else {
        radius - distance
    };
    if !(r.is_finite() && r > 0.0) {
        return Err(GeomError::BadRadius);
    }
    Ok(match entity {
        Entity::Circle(_) => Entity::Circle(mcad_geom::Circle2 { center, radius: r }),
        Entity::Arc {
            arc,
            start_deg,
            end_deg,
        } => Entity::Arc {
            arc: Arc2 {
                center,
                radius: r,
                start: arc.start,
                end: arc.end,
            },
            start_deg: *start_deg,
            end_deg: *end_deg,
        },
        _ => return Err(GeomError::Unsupported),
    })
}

/// The corner geometry of two lines: the corner point, the unit directions toward their far
/// endpoints, the kept segments, and the angle between the two directions.
struct Corner {
    p: Point2,
    u1: (f64, f64),
    u2: (f64, f64),
    keep1: LineSeg,
    keep2: LineSeg,
    theta: f64,
}

fn corner(l1: LineSeg, l2: LineSeg) -> Result<Corner, GeomError> {
    let p = intersect_infinite(l1, l2).ok_or(GeomError::Parallel)?;
    let far = |seg: LineSeg| {
        if len(sub(seg.a, p)) >= len(sub(seg.b, p)) {
            seg.a
        } else {
            seg.b
        }
    };
    let f1 = far(l1);
    let f2 = far(l2);
    let u1 = unit(sub(f1, p)).ok_or(GeomError::TooLong)?;
    let u2 = unit(sub(f2, p)).ok_or(GeomError::TooLong)?;
    let theta = (u1.0 * u2.0 + u1.1 * u2.1).clamp(-1.0, 1.0).acos();
    Ok(Corner {
        p,
        u1,
        u2,
        keep1: LineSeg { a: p, b: f1 },
        keep2: LineSeg { a: p, b: f2 },
        theta,
    })
}

/// FILLET of two lines with radius `r`. Returns the two trimmed lines and the connecting arc.
///
/// # Errors
/// See [`GeomError`].
pub fn fillet(l1: LineSeg, l2: LineSeg, r: f64) -> Result<(LineSeg, LineSeg, Entity), GeomError> {
    if !(r.is_finite() && r > 0.0) {
        return Err(GeomError::BadRadius);
    }
    let c = corner(l1, l2)?;
    let half = c.theta / 2.0;
    let t = r / half.tan();
    if !(t.is_finite() && t > 0.0) {
        return Err(GeomError::BadRadius);
    }
    if t > len(sub(c.keep1.b, c.p)) || t > len(sub(c.keep2.b, c.p)) {
        return Err(GeomError::TooLong);
    }
    let t1 = at(c.p, c.u1, t);
    let t2 = at(c.p, c.u2, t);
    let bis = unit((c.u1.0 + c.u2.0, c.u1.1 + c.u2.1)).ok_or(GeomError::Parallel)?;
    let centre = at(c.p, bis, r / half.sin());
    let a1 = (t1.y - centre.y).atan2(t1.x - centre.x).rem_euclid(TAU);
    let a2 = (t2.y - centre.y).atan2(t2.x - centre.x).rem_euclid(TAU);
    // The fillet sweeps the short way round, which is less than pi.
    let (start, end) = if (a2 - a1).rem_euclid(TAU) <= PI {
        (a1, a2)
    } else {
        (a2, a1)
    };
    let arc = Entity::Arc {
        arc: Arc2 {
            center: centre,
            radius: r,
            start,
            end,
        },
        start_deg: start.to_degrees(),
        end_deg: end.to_degrees(),
    };
    Ok((
        LineSeg {
            a: t1,
            b: c.keep1.b,
        },
        LineSeg {
            a: t2,
            b: c.keep2.b,
        },
        arc,
    ))
}

/// CHAMFER of two lines, cutting `d1` along the first and `d2` along the second.
/// Returns the two trimmed lines and the chamfer line.
///
/// # Errors
/// See [`GeomError`].
pub fn chamfer(
    l1: LineSeg,
    l2: LineSeg,
    d1: f64,
    d2: f64,
) -> Result<(LineSeg, LineSeg, LineSeg), GeomError> {
    if !(d1.is_finite() && d2.is_finite() && d1 >= 0.0 && d2 >= 0.0) {
        return Err(GeomError::BadRadius);
    }
    let c = corner(l1, l2)?;
    if d1 > len(sub(c.keep1.b, c.p)) || d2 > len(sub(c.keep2.b, c.p)) {
        return Err(GeomError::TooLong);
    }
    let t1 = at(c.p, c.u1, d1);
    let t2 = at(c.p, c.u2, d2);
    Ok((
        LineSeg {
            a: t1,
            b: c.keep1.b,
        },
        LineSeg {
            a: t2,
            b: c.keep2.b,
        },
        LineSeg { a: t1, b: t2 },
    ))
}

/// TRIM or EXTEND: moves the end of `seg` nearest to `pick` onto the infinite line of `boundary`.
///
/// # Errors
/// [`GeomError::Parallel`] when the lines do not meet.
pub fn trim_to(seg: LineSeg, boundary: LineSeg, pick: Point2) -> Result<LineSeg, GeomError> {
    let hit = intersect_infinite(seg, boundary).ok_or(GeomError::Parallel)?;
    if len(sub(seg.a, pick)) <= len(sub(seg.b, pick)) {
        Ok(LineSeg { a: hit, b: seg.b })
    } else {
        Ok(LineSeg { a: seg.a, b: hit })
    }
}

/// BREAK: removes the part of `seg` between `p1` and `p2`, which must lie on it. Returns the two remaining pieces.
///
/// # Errors
/// [`GeomError::NotOnLine`] if either point is off the segment.
pub fn break_line(seg: LineSeg, p1: Point2, p2: Point2) -> Result<(LineSeg, LineSeg), GeomError> {
    let d = sub(seg.b, seg.a);
    let l2 = d.0 * d.0 + d.1 * d.1;
    if l2 == 0.0 {
        return Err(GeomError::NotOnLine);
    }
    let param = |p: Point2| {
        let w = sub(p, seg.a);
        let t = (w.0 * d.0 + w.1 * d.1) / l2;
        let on = len(sub(at(seg.a, d, t), p)) < 1e-9;
        (on && (0.0..=1.0).contains(&t)).then_some(t)
    };
    let (Some(t1), Some(t2)) = (param(p1), param(p2)) else {
        return Err(GeomError::NotOnLine);
    };
    let (lo, hi) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
    let q_lo = at(seg.a, d, lo);
    let q_hi = at(seg.a, d, hi);
    Ok((LineSeg { a: seg.a, b: q_lo }, LineSeg { a: q_hi, b: seg.b }))
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use mcad_geom::Circle2;

    fn p(x: f64, y: f64) -> Point2 {
        Point2::new(x, y)
    }

    fn seg(a: (f64, f64), b: (f64, f64)) -> LineSeg {
        LineSeg {
            a: p(a.0, a.1),
            b: p(b.0, b.1),
        }
    }

    fn near(a: Point2, b: Point2) -> bool {
        (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9
    }

    #[test]
    fn offset_line_moves_to_the_side_picked() {
        let out = offset_line(seg((0.0, 0.0), (10.0, 0.0)), 2.0, p(5.0, 1.0)).expect("offsets");
        assert!(near(out.a, p(0.0, 2.0)) && near(out.b, p(10.0, 2.0)));
        let below = offset_line(seg((0.0, 0.0), (10.0, 0.0)), 2.0, p(5.0, -1.0)).expect("offsets");
        assert!(near(below.a, p(0.0, -2.0)));
    }

    #[test]
    fn offset_circle_grows_outside_and_shrinks_inside() {
        let c = Entity::Circle(Circle2 {
            center: p(0.0, 0.0),
            radius: 5.0,
        });
        match offset_round(&c, 1.0, p(10.0, 0.0)).expect("outside") {
            Entity::Circle(out) => assert_eq!(out.radius, 6.0),
            _ => panic!("expected a circle"),
        }
        match offset_round(&c, 1.0, p(0.0, 0.0)).expect("inside") {
            Entity::Circle(out) => assert_eq!(out.radius, 4.0),
            _ => panic!("expected a circle"),
        }
        assert_eq!(
            offset_round(&c, 5.0, p(0.0, 0.0)),
            Err(GeomError::BadRadius)
        );
    }

    #[test]
    fn fillet_of_a_right_angle_is_a_quarter_arc() {
        // Corner at the origin: one line along +x, one along +y.
        let (a, b, arc) = fillet(
            seg((0.0, 0.0), (10.0, 0.0)),
            seg((0.0, 0.0), (0.0, 10.0)),
            2.0,
        )
        .expect("fillets");
        // Tangent points sit 2 units from the corner on each line.
        assert!(near(a.a, p(2.0, 0.0)) && near(b.a, p(0.0, 2.0)));
        match arc {
            Entity::Arc { arc, .. } => {
                assert!(near(arc.center, p(2.0, 2.0)));
                assert!((arc.radius - 2.0).abs() < 1e-9);
                let sweep = (arc.end - arc.start).rem_euclid(TAU);
                assert!((sweep - PI / 2.0).abs() < 1e-9, "sweep {sweep}");
            }
            _ => panic!("expected an arc"),
        }
    }

    #[test]
    fn chamfer_cuts_the_corner_with_a_line() {
        let (a, b, cut) = chamfer(
            seg((0.0, 0.0), (10.0, 0.0)),
            seg((0.0, 0.0), (0.0, 10.0)),
            3.0,
            4.0,
        )
        .expect("chamfers");
        assert!(near(a.a, p(3.0, 0.0)) && near(b.a, p(0.0, 4.0)));
        assert!(near(cut.a, p(3.0, 0.0)) && near(cut.b, p(0.0, 4.0)));
    }

    #[test]
    fn fillet_too_big_for_the_lines_is_an_error() {
        assert_eq!(
            fillet(
                seg((0.0, 0.0), (1.0, 0.0)),
                seg((0.0, 0.0), (0.0, 1.0)),
                50.0
            )
            .err(),
            Some(GeomError::TooLong)
        );
    }

    #[test]
    fn trim_moves_the_picked_end_to_the_boundary() {
        let boundary = seg((5.0, -1.0), (5.0, 1.0));
        let out = trim_to(seg((0.0, 0.0), (10.0, 0.0)), boundary, p(9.0, 0.0)).expect("trims");
        assert!(near(out.a, p(0.0, 0.0)) && near(out.b, p(5.0, 0.0)));
        // Extending: the boundary is past the line's end, so the same rule extends the nearer end.
        let extended =
            trim_to(seg((0.0, 0.0), (3.0, 0.0)), boundary, p(3.0, 0.0)).expect("extends");
        assert!(near(extended.b, p(5.0, 0.0)));
    }

    #[test]
    fn break_removes_the_middle() {
        let (a, b) =
            break_line(seg((0.0, 0.0), (10.0, 0.0)), p(3.0, 0.0), p(7.0, 0.0)).expect("breaks");
        assert!(near(a.b, p(3.0, 0.0)) && near(b.a, p(7.0, 0.0)));
        assert_eq!(
            break_line(seg((0.0, 0.0), (10.0, 0.0)), p(3.0, 1.0), p(7.0, 0.0)).err(),
            Some(GeomError::NotOnLine)
        );
    }
}
