//! Object snaps that depend on the cursor or the last point: intersection, perpendicular,
//! tangent and nearest. The fixed ones (endpoint, midpoint, centre, quadrant) are in `vp`.
//!
//! Curves are checked against the same flattened outline that picking uses, so an arc or circle
//! snaps to within the outline's tolerance rather than exactly.

use super::pick;
use super::vp::SnapKind;
use mcad_db::Entity;

type P = [f64; 2];

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn segments(e: &Entity) -> Vec<(P, P)> {
    match e {
        Entity::Ray { .. } | Entity::Xline { .. } => Vec::new(),
        _ => pick::outline(e)
            .windows(2)
            .filter_map(|w| Some((*w.first()?, *w.get(1)?)))
            .collect(),
    }
}

/// Where segments `a` and `b` cross, if they do.
fn cross(a: (P, P), b: (P, P)) -> Option<P> {
    let (r, s) = (
        [a.1[0] - a.0[0], a.1[1] - a.0[1]],
        [b.1[0] - b.0[0], b.1[1] - b.0[1]],
    );
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let q = [b.0[0] - a.0[0], b.0[1] - a.0[1]];
    let t = (q[0] * s[1] - q[1] * s[0]) / den;
    let u = (q[0] * r[1] - q[1] * r[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u))
        .then(|| [a.0[0] + t * r[0], a.0[1] + t * r[1]])
}

/// The point on segment `s` closest to `p`.
fn closest(s: (P, P), p: P) -> P {
    let d = [s.1[0] - s.0[0], s.1[1] - s.0[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 == 0.0 {
        0.0
    } else {
        (((p[0] - s.0[0]) * d[0] + (p[1] - s.0[1]) * d[1]) / l2).clamp(0.0, 1.0)
    };
    [s.0[0] + t * d[0], s.0[1] + t * d[1]]
}

/// The foot of the perpendicular from `from` onto segment `s`, if it falls within the segment.
fn foot(s: (P, P), from: P) -> Option<P> {
    let d = [s.1[0] - s.0[0], s.1[1] - s.0[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    if l2 == 0.0 {
        return None;
    }
    let t = ((from[0] - s.0[0]) * d[0] + (from[1] - s.0[1]) * d[1]) / l2;
    (0.0..=1.0)
        .contains(&t)
        .then(|| [s.0[0] + t * d[0], s.0[1] + t * d[1]])
}

/// The tangent points of a circle or arc seen from `from`.
fn tangents(e: &Entity, from: P) -> Vec<P> {
    let (c, r, range) = match e {
        Entity::Circle(c) => ([c.center.x, c.center.y], c.radius, None),
        Entity::Arc { arc, .. } => (
            [arc.center.x, arc.center.y],
            arc.radius,
            Some((arc.start, arc.end)),
        ),
        _ => return Vec::new(),
    };
    let d = dist(from, c);
    if d <= r {
        return Vec::new();
    }
    let base = (from[1] - c[1]).atan2(from[0] - c[0]);
    let off = (r / d).acos();
    [base + off, base - off]
        .into_iter()
        .filter(|a| {
            range.is_none_or(|(s, e)| {
                let sweep = e - s;
                (a - s).rem_euclid(std::f64::consts::TAU) <= sweep + 1e-9
            })
        })
        .map(|a| [c[0] + r * a.cos(), c[1] + r * a.sin()])
        .collect()
}

/// The snaps near `cursor` (within `tol` world units) that depend on the cursor or on `from`,
/// the last point entered. Intersections come first, then perpendicular and tangent points, then
/// the nearest point on an object.
#[must_use]
pub(crate) fn dynamic_snaps(
    entities: &[Entity],
    cursor: P,
    from: Option<P>,
    tol: f64,
) -> Vec<(P, SnapKind)> {
    // Only objects near the cursor matter.
    let near: Vec<&Entity> = entities
        .iter()
        .filter(|e| pick::distance(e, cursor).is_some_and(|d| d <= tol * 6.0))
        .collect();
    let mut out: Vec<(P, SnapKind)> = Vec::new();
    for (i, a) in near.iter().enumerate() {
        let sa = segments(a);
        for b in near.iter().skip(i + 1) {
            for x in &sa {
                for y in segments(b) {
                    if let Some(p) = cross(*x, y) {
                        if dist(p, cursor) <= tol {
                            out.push((p, SnapKind::Intersection));
                        }
                    }
                }
            }
        }
    }
    if let Some(f) = from {
        for e in &near {
            for s in segments(e) {
                if let Some(p) = foot(s, f) {
                    if dist(p, cursor) <= tol {
                        out.push((p, SnapKind::Perpendicular));
                    }
                }
            }
            for p in tangents(e, f) {
                if dist(p, cursor) <= tol {
                    out.push((p, SnapKind::Tangent));
                }
            }
        }
    }
    let mut nearest: Option<(f64, P)> = None;
    for e in &near {
        for s in segments(e) {
            let p = closest(s, cursor);
            let d = dist(p, cursor);
            if d <= tol && nearest.is_none_or(|n| d < n.0) {
                nearest = Some((d, p));
            }
        }
    }
    if let Some((_, p)) = nearest {
        out.push((p, SnapKind::Nearest));
    }
    out.sort_by(|a, b| dist(a.0, cursor).total_cmp(&dist(b.0, cursor)));
    // Nearest is the last resort whatever the distance.
    out.sort_by_key(|(_, k)| matches!(k, SnapKind::Nearest));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_geom::{Circle2, LineSeg, Point2};

    fn line(a: P, b: P) -> Entity {
        Entity::Line(LineSeg {
            a: Point2::new(a[0], a[1]),
            b: Point2::new(b[0], b[1]),
        })
    }

    #[test]
    fn crossing_lines_snap_at_their_intersection() {
        let es = [
            line([0.0, 0.0], [10.0, 10.0]),
            line([0.0, 10.0], [10.0, 0.0]),
        ];
        let s = dynamic_snaps(&es, [5.1, 4.9], None, 0.5);
        assert_eq!(s.first().map(|p| p.1), Some(SnapKind::Intersection));
        let p = s[0].0;
        assert!((p[0] - 5.0).abs() < 1e-9 && (p[1] - 5.0).abs() < 1e-9);
    }

    #[test]
    fn perpendicular_and_tangent_use_the_last_point() {
        let es = [line([0.0, 0.0], [10.0, 0.0])];
        let s = dynamic_snaps(&es, [3.0, 0.2], Some([3.0, 5.0]), 0.5);
        assert!(
            s.iter()
                .any(|(p, k)| *k == SnapKind::Perpendicular && (p[0] - 3.0).abs() < 1e-9)
        );
        let c = [Entity::Circle(Circle2 {
            center: Point2::new(0.0, 0.0),
            radius: 1.0,
        })];
        // From (2,0) the tangent points are at x = 0.5, y = +-0.866.
        let s = dynamic_snaps(&c, [0.5, 0.87], Some([2.0, 0.0]), 0.2);
        assert!(
            s.iter()
                .any(|(p, k)| *k == SnapKind::Tangent && (p[0] - 0.5).abs() < 1e-9)
        );
    }

    #[test]
    fn nearest_is_the_last_resort() {
        let es = [line([0.0, 0.0], [10.0, 0.0])];
        let s = dynamic_snaps(&es, [4.0, 0.3], None, 0.5);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].1, SnapKind::Nearest);
        assert!((s[0].0[0] - 4.0).abs() < 1e-9);
    }
}

#[cfg(test)]
mod app_tests {
    use super::*;
    use crate::App;
    use mcad_geom::{LineSeg, Point2};

    #[test]
    fn a_typed_override_snaps_the_next_point_to_that_kind() {
        let mut a = App::new();
        a.add_entity(Entity::Line(LineSeg {
            a: Point2::new(0.0, 0.0),
            b: Point2::new(10.0, 0.0),
        }));
        a.view = crate::View {
            center: [5.0, 0.0],
            px_per_unit: 20.0,
            twist: 0.0,
        };
        a.submit("LINE");
        a.submit("3,5");
        a.submit("PER");
        assert_eq!(
            a.snap_override.get(),
            Some(SnapKind::Perpendicular),
            "{:?}",
            a.log
        );
        a.last_point = Some([3.0, 5.0]);
        let c = egui::pos2(400.0, 300.0);
        // The cursor is near (3.2, 0.3): the foot of the perpendicular from (3,5) is (3,0).
        let pos = crate::to_screen(&a.view, c, [3.2, 0.3]);
        let (p, k) = a.resolve_point(c, pos, false);
        assert_eq!(k, Some(SnapKind::Perpendicular));
        assert!((p[0] - 3.0).abs() < 1e-9 && p[1].abs() < 1e-9, "{p:?}");
    }
}
