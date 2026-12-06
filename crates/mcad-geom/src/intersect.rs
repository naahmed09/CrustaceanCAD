//! Intersections between 2D curves. Analytic solutions for lines and circles; a generic
//! tessellation-based method for every other pair (including NURBS and ellipses).

use crate::curve2::{Arc2, Circle2, Curve2, LineSeg};
use crate::vec::{Point2, Vector2};
use std::f64::consts::TAU;

/// One intersection point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// The intersection point.
    pub point: Point2,
    /// Parameter on the first curve (for analytic pairs), or the nearest parameter found by
    /// projection for generic pairs.
    pub t_a: f64,
    /// Parameter on the second curve, as for `t_a`.
    pub t_b: f64,
    /// True when the curves touch without crossing (the discriminant is zero).
    pub tangent: bool,
}

/// Tolerance used to decide that a discriminant or distance is zero.
const EPS: f64 = 1e-9;

fn cross(a: Vector2, b: Vector2) -> f64 {
    a.x * b.y - a.y * b.x
}

/// Line segment against line segment. Parallel or collinear pairs return no hits.
pub fn line_line(a: &LineSeg, b: &LineSeg) -> Vec<Hit> {
    let r = a.b - a.a;
    let s = b.b - b.a;
    let denom = cross(r, s);
    if denom.abs() < EPS {
        return Vec::new();
    }
    let qp = b.a - a.a;
    let t = cross(qp, s) / denom;
    let u = cross(qp, r) / denom;
    if !(-EPS..=1.0 + EPS).contains(&t) || !(-EPS..=1.0 + EPS).contains(&u) {
        return Vec::new();
    }
    vec![Hit {
        point: a.eval(t.clamp(0.0, 1.0)),
        t_a: t.clamp(0.0, 1.0),
        t_b: u.clamp(0.0, 1.0),
        tangent: false,
    }]
}

/// Intersections of a segment (as an infinite line, clipped to `[0, 1]`) with a circle.
pub fn line_circle(l: &LineSeg, c: &Circle2) -> Vec<Hit> {
    let d = l.b - l.a;
    let f = l.a - c.center;
    let a = d.dot(d);
    if a == 0.0 {
        return Vec::new();
    }
    let b = 2.0 * f.dot(d);
    let cc = f.dot(f) - c.radius * c.radius;
    let disc = b * b - 4.0 * a * cc;
    let scale = (b * b).max(4.0 * a * cc.abs()).max(1.0);
    if disc < -EPS * scale {
        return Vec::new();
    }
    let tangent = disc.abs() <= EPS * scale;
    let roots: Vec<f64> = if tangent {
        vec![-b / (2.0 * a)]
    } else {
        let sq = disc.sqrt();
        vec![(-b - sq) / (2.0 * a), (-b + sq) / (2.0 * a)]
    };
    roots
        .into_iter()
        .filter(|t| (-EPS..=1.0 + EPS).contains(t))
        .map(|t| {
            let t = t.clamp(0.0, 1.0);
            let p = l.eval(t);
            Hit {
                point: p,
                t_a: t,
                t_b: (p.y - c.center.y).atan2(p.x - c.center.x).rem_euclid(TAU),
                tangent,
            }
        })
        .collect()
}

/// Intersections of two circles.
pub fn circle_circle(a: &Circle2, b: &Circle2) -> Vec<Hit> {
    let d = b.center - a.center;
    let dist = d.length();
    if dist < EPS {
        // Concentric: either identical (infinitely many, none reported) or disjoint.
        return Vec::new();
    }
    if dist > a.radius + b.radius + EPS || dist < (a.radius - b.radius).abs() - EPS {
        return Vec::new();
    }
    let along = (a.radius * a.radius - b.radius * b.radius + dist * dist) / (2.0 * dist);
    let h2 = a.radius * a.radius - along * along;
    let h = h2.max(0.0).sqrt();
    let unit = Vector2::new(d.x / dist, d.y / dist);
    let base = a.center + unit * along;
    let perp = Vector2::new(-unit.y, unit.x);
    let tangent = h <= EPS * a.radius.max(1.0);
    let offsets: Vec<f64> = if tangent { vec![0.0] } else { vec![h, -h] };
    offsets
        .into_iter()
        .map(|o| {
            let p = base + perp * o;
            Hit {
                point: p,
                t_a: (p.y - a.center.y).atan2(p.x - a.center.x).rem_euclid(TAU),
                t_b: (p.y - b.center.y).atan2(p.x - b.center.x).rem_euclid(TAU),
                tangent,
            }
        })
        .collect()
}

/// Keeps only the hits whose angles on both arcs lie within their sweeps.
pub fn filter_arcs(hits: Vec<Hit>, a: &Arc2, b: &Arc2) -> Vec<Hit> {
    hits.into_iter()
        .filter(|h| in_sweep(h.t_a, a) && in_sweep(h.t_b, b))
        .collect()
}

fn in_sweep(angle: f64, arc: &Arc2) -> bool {
    if arc.sweep() >= TAU - 1e-12 {
        return true;
    }
    let rel = (angle - arc.start).rem_euclid(TAU);
    rel <= arc.sweep() + EPS
}

/// Generic intersection for any two curves: tessellate both, find crossing chord pairs,
/// then project each crossing onto both curves. Accuracy is bounded by `tol`.
pub fn generic<A: Curve2, B: Curve2>(a: &A, b: &B, tol: f64) -> Vec<Hit> {
    let pa = a.tessellate(tol);
    let pb = b.tessellate(tol);
    let mut found: Vec<Hit> = Vec::new();
    for wa in pa.windows(2) {
        let (a0, a1) = (wa[0], wa[1]);
        let ba = bbox2(a0, a1);
        for wb in pb.windows(2) {
            let (b0, b1) = (wb[0], wb[1]);
            if !boxes_overlap(ba, bbox2(b0, b1)) {
                continue;
            }
            let sa = LineSeg { a: a0, b: a1 };
            let sb = LineSeg { a: b0, b: b1 };
            for h in line_line(&sa, &sb) {
                let p = h.point;
                let (ta, qa) = a.closest_point(p);
                let (tb, qb) = b.closest_point(p);
                if (qa - p).length() <= tol.max(1e-7) * 10.0
                    && (qb - p).length() <= tol.max(1e-7) * 10.0
                {
                    let mid = Point2::new((qa.x + qb.x) / 2.0, (qa.y + qb.y) / 2.0);
                    if !found.iter().any(|f| (f.point - mid).length() < tol * 2.0) {
                        found.push(Hit {
                            point: mid,
                            t_a: ta,
                            t_b: tb,
                            tangent: false,
                        });
                    }
                }
            }
        }
    }
    found
}

fn bbox2(a: Point2, b: Point2) -> (Point2, Point2) {
    (
        Point2::new(a.x.min(b.x), a.y.min(b.y)),
        Point2::new(a.x.max(b.x), a.y.max(b.y)),
    )
}

fn boxes_overlap(a: (Point2, Point2), b: (Point2, Point2)) -> bool {
    let slack = 1e-9;
    a.0.x <= b.1.x + slack
        && b.0.x <= a.1.x + slack
        && a.0.y <= b.1.y + slack
        && b.0.y <= a.1.y + slack
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve2::Ellipse2;
    use crate::nurbs::NurbsCurve;

    fn p(x: f64, y: f64) -> Point2 {
        Point2::new(x, y)
    }

    #[test]
    fn line_line_crossing_and_miss() {
        let a = LineSeg {
            a: p(0.0, 0.0),
            b: p(2.0, 2.0),
        };
        let b = LineSeg {
            a: p(0.0, 2.0),
            b: p(2.0, 0.0),
        };
        let hits = line_line(&a, &b);
        assert_eq!(hits.len(), 1);
        assert!((hits[0].point - p(1.0, 1.0)).length() < 1e-12);
        let c = LineSeg {
            a: p(5.0, 0.0),
            b: p(6.0, 0.0),
        };
        assert!(line_line(&a, &c).is_empty());
    }

    #[test]
    fn line_circle_two_hits_and_tangent() {
        let c = Circle2 {
            center: p(0.0, 0.0),
            radius: 1.0,
        };
        let two = line_circle(
            &LineSeg {
                a: p(-2.0, 0.0),
                b: p(2.0, 0.0),
            },
            &c,
        );
        assert_eq!(two.len(), 2);
        let tan = line_circle(
            &LineSeg {
                a: p(-2.0, 1.0),
                b: p(2.0, 1.0),
            },
            &c,
        );
        assert_eq!(tan.len(), 1);
        assert!(tan[0].tangent);
        assert!(
            line_circle(
                &LineSeg {
                    a: p(-2.0, 3.0),
                    b: p(2.0, 3.0)
                },
                &c
            )
            .is_empty()
        );
    }

    #[test]
    fn circle_circle_two_hits() {
        let a = Circle2 {
            center: p(0.0, 0.0),
            radius: 1.0,
        };
        let b = Circle2 {
            center: p(1.0, 0.0),
            radius: 1.0,
        };
        let hits = circle_circle(&a, &b);
        assert_eq!(hits.len(), 2);
        for h in &hits {
            assert!(((h.point.x).powi(2) + h.point.y.powi(2) - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn circle_circle_external_tangent() {
        let a = Circle2 {
            center: p(0.0, 0.0),
            radius: 1.0,
        };
        let b = Circle2 {
            center: p(2.0, 0.0),
            radius: 1.0,
        };
        let hits = circle_circle(&a, &b);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].tangent);
        assert!((hits[0].point - p(1.0, 0.0)).length() < 1e-9);
    }

    #[test]
    fn arc_filter_removes_hits_outside_sweep() {
        let a = Circle2 {
            center: p(0.0, 0.0),
            radius: 1.0,
        };
        let b = Circle2 {
            center: p(1.0, 0.0),
            radius: 1.0,
        };
        let hits = circle_circle(&a, &b);
        // Hits sit at +/-60 degrees on the first circle; a 0..1.2 rad sweep keeps only +60.
        let arc = Arc2 {
            center: p(0.0, 0.0),
            radius: 1.0,
            start: 0.0,
            end: 1.2,
        };
        let other = Arc2 {
            center: p(1.0, 0.0),
            radius: 1.0,
            start: 0.0,
            end: TAU,
        };
        let kept = filter_arcs(hits, &arc, &other);
        assert_eq!(kept.len(), 1);
        assert!(kept[0].point.y > 0.0);
    }

    #[test]
    fn generic_line_against_ellipse_matches_analytic_answer() {
        // Ellipse x^2/9 + y^2/4 = 1 against the line y = 1: x = +/- 3*sqrt(3)/2.
        let e = Ellipse2::full(p(0.0, 0.0), Vector2::new(3.0, 0.0), 2.0 / 3.0);
        let l = LineSeg {
            a: p(-5.0, 1.0),
            b: p(5.0, 1.0),
        };
        let hits = generic(&e, &l, 1e-4);
        assert_eq!(hits.len(), 2);
        let want = 3.0 * 3f64.sqrt() / 2.0;
        for h in &hits {
            assert!((h.point.x.abs() - want).abs() < 1e-3, "{:?}", h.point);
        }
    }

    #[test]
    fn generic_nurbs_circle_against_circle() {
        let n = NurbsCurve::circle(p(0.0, 0.0), 1.0);
        let c = Circle2 {
            center: p(1.0, 0.0),
            radius: 1.0,
        };
        let hits = generic(&n, &c, 1e-4);
        assert_eq!(hits.len(), 2);
        for h in &hits {
            assert!((h.point.x.powi(2) + h.point.y.powi(2) - 1.0).abs() < 1e-3);
        }
    }
}
